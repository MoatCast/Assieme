//! Step 3 in shadow mode: at each loop alarm the stuck model's probability and the certified decision, logged to
//! `shadow-stuck.jsonl` beside the shadow log and never into it. Numbers and detector names only.
use super::certify::{self, Weights};
use super::counting::Alarm;
use super::events::Event;
use super::shadow::{Decision, SHADOW_MAX_BYTES, append_capped};
use super::stretches::{self, features};
use crate::prelude::*;
use crate::quiet;
use serde_json::json;

const KINDS: [&str; 2] = ["claude", "codex"];

pub fn log_path() -> PathBuf {
    quiet::state_dir().join("shadow-stuck.jsonl")
}

/// The stuck log beside the shadow log `file` (none: the state folder's).
pub fn log_beside(file: Option<&Path>) -> PathBuf {
    file.and_then(Path::parent).map_or_else(log_path, |d| d.join("shadow-stuck.jsonl"))
}

struct Model {
    weights: Weights,
    /// The certified threshold per kind; none: the alarm goes to the person.
    lambda: BTreeMap<&'static str, Option<f64>>,
}

/// The model, read once and lazily (weights or a threshold written after the first load need a brain restart); `None` when it can't be (one note per start, no decisions).
pub struct Stuck {
    dir: PathBuf,
    model: Mutex<Option<Option<Model>>>,
}

impl Stuck {
    pub fn new(dir: PathBuf) -> Stuck {
        Stuck { dir, model: Mutex::default() }
    }

    fn load(&self) -> Option<Model> {
        let weights = match Weights::load(&self.dir.join("weights.json")) {
            Ok(w) => w,
            Err(e) => {
                eprintln!("brain: no stuck model decisions: {e}");
                return None;
            }
        };
        // a missing or damaged threshold.json is the same as no certified threshold: p is logged, act is false
        let mut t = std::fs::read_to_string(self.dir.join("threshold.json"))
            .map_err(|e| e.to_string())
            .and_then(|s| serde_json::from_str::<Value>(&s).map_err(|e| e.to_string()))
            .inspect_err(|e| eprintln!("brain: stuck model threshold not read, no stuck decision acts: {e}"))
            .unwrap_or_default();
        // a threshold certified for other weights does not apply to these
        if t.is_object() && t["weights"].as_str() != certify::file_hash(&self.dir.join("weights.json")).ok().as_deref()
        {
            eprintln!(
                "brain: stuck model threshold was certified for other weights, no stuck decision acts: run ladder-stuck calibrate"
            );
            t = Value::Null;
        }
        Some(Model { weights, lambda: KINDS.into_iter().map(|k| (k, t[k].as_f64())).collect() })
    }

    /// The decision for a loop `alarm` that fired on the last event of `trail`. `source` is `status::Agent::source`.
    /// Only an alarm that `opens` a stretch may act: the threshold was certified on those alone.
    /// Features come from the trail alone: in the first turn after the brain starts, `steps_in_turn` and `secs_in_turn`
    /// may undercount when the turn began before the first read (the same limit as step 2's counters).
    pub fn decide(
        &self,
        agent: &str,
        source: &str,
        trail: &[Event],
        alarm: &Alarm,
        opens: bool,
        now: Timestamp,
    ) -> Option<Decision> {
        if !super::moments::LOOPS.contains(&alarm.detector) {
            return None;
        }
        let mut model = self.model.lock().unwrap_or_else(|e| e.into_inner());
        let model = model.get_or_insert_with(|| self.load()).as_ref()?;
        let codex = source == "codex";
        // polling is never trained or certified on (the export drops it): logged, never acted on
        let polling = super::moments::is_polling(alarm.detector, trail.last()?);
        let p = model.weights.p(&features(trail, trail.len().checked_sub(1)?, alarm, codex));
        let lambda = model.lambda[if codex { "codex" } else { "claude" }];
        let act = opens && !polling && lambda.is_some_and(|l| p >= l);
        let mut evidence = json!({"alarm": alarm.detector, "p": p, "lambda": lambda, "act": act});
        if polling {
            evidence["polling"] = json!(true);
        }
        if !opens {
            evidence["in_open_stretch"] = json!(true);
        }
        Some(Decision {
            at: alarm.at,
            logged: now,
            agent: agent.into(),
            step: 3,
            detector: "stuck_model".into(),
            since: alarm.since,
            evidence,
        })
    }
}

/// Append one decision to the stuck log, readable by the owner alone.
pub fn record(d: &Decision, log: &Path) -> bool {
    append_capped(log, &d.to_json().to_string(), SHADOW_MAX_BYTES, true)
}

/// `ladder-stuck realised`: for the stuck decisions logged since `since`, per kind, how the acted ones turned out
/// against the settled stretches of their transcripts. `stretches_of(path, source)` gives a transcript's stretches.
/// A decision joins the stretch with its agent and alarm time within a second; the stretch holds its first alarm
/// only, so a decision for a later alarm of the same stretch does not join.
pub fn realised(
    decisions: &[Decision],
    since: Timestamp,
    codex_dirs: &[PathBuf],
    stretches_of: impl Fn(&Path, &str) -> Vec<stretches::Stretch>,
) -> Value {
    let mut cache: BTreeMap<&str, Vec<stretches::Stretch>> = BTreeMap::new();
    let mut out: BTreeMap<&str, (usize, usize, usize)> = KINDS.into_iter().map(|k| (k, (0, 0, 0))).collect();
    for d in decisions.iter().filter(|d| d.step == 3 && d.detector == "stuck_model" && d.logged >= since) {
        if d.evidence["act"] != json!(true) {
            continue;
        }
        let path = Path::new(&d.agent);
        let codex = codex_dirs.iter().any(|c| path.starts_with(c));
        let (kind, source) = if codex { ("codex", "codex") } else { ("claude", "claude-code") };
        // an archived Codex thread moves to another of `codex_dirs` under the same file name
        let moved = || {
            let name = path.file_name()?;
            codex_dirs.iter().flat_map(|c| crate::adapters::glob_deep(c)).find(|p| p.file_name() == Some(name))
        };
        let rows = cache.entry(&d.agent).or_insert_with(|| {
            let found = if path.exists() || !codex { None } else { moved() };
            stretches_of(found.as_deref().unwrap_or(path), source)
        });
        let hit = rows.iter().find(|r| {
            r.label.is_some()
                && r.detector == d.evidence["alarm"]
                && (r.at - crate::adapters::seconds(d.at)).abs() <= 1.0
        });
        let cell = out.get_mut(kind).expect("both kinds");
        cell.0 += 1;
        if let Some(r) = hit {
            cell.1 += 1;
            cell.2 += usize::from(r.label.as_deref() == Some("false alarm"));
        }
    }
    let kinds: Map<String, Value> = out
        .into_iter()
        .map(|(k, (acted, joined, wrong))| {
            let bound = certify::upper_bound(wrong, joined, certify::DELTA);
            let over = joined >= 22 && bound > certify::EPS;
            let rate = (joined > 0).then(|| wrong as f64 / joined as f64);
            let v = json!({"acted": acted, "joined": joined, "wrong": wrong, "wrong_rate": rate, "upper_bound": (joined > 0).then_some(bound),
                "over bound": over, "note": certify::APPROX});
            (k.to_string(), v)
        })
        .collect();
    json!({"since": since.to_string(), "kinds": kinds,
        "note": "joined is at most acted: acted decisions on polling alarms and on later alarms of a stretch never join"})
}

/// `realised` over a stuck log and the transcripts it names, read from disk.
pub fn realised_from(log: &Path, since: Timestamp, codex_dirs: &[PathBuf]) -> Value {
    realised(&read(log), since, codex_dirs, |p, source| stretches::stretches(p, source, false))
}

/// The decisions in a stuck log; a line that doesn't parse is skipped.
pub fn read(file: &Path) -> Vec<Decision> {
    crate::adapters::rows(file).into_iter().filter_map(|row| Decision::from_json(&Value::Object(row))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ladder::counting::{Counting, Thresholds};
    use crate::ladder::events;
    use crate::ladder::shadow::{self, Runner};
    use crate::ladder::stretches::Features;
    use std::io::Write as _;

    fn at(t: i64) -> Timestamp {
        Timestamp::from_second(t).unwrap()
    }

    /// Claude Code rows, one a second.
    struct Log {
        path: PathBuf,
        rows: usize,
    }
    impl Log {
        fn add(&mut self, mut row: Value) {
            self.rows += 1;
            row["timestamp"] = json!(at(self.rows as i64).to_string());
            row["cwd"] = json!("/no/such/folder");
            let mut f = std::fs::OpenOptions::new().append(true).create(true).open(&self.path).unwrap();
            writeln!(f, "{row}").unwrap();
        }
        fn prompt(&mut self) {
            self.add(json!({"type": "user", "message": {"content": "go on"}}));
        }
        fn call(&mut self, command: &str) {
            self.call_with(command, false);
        }
        /// A call whose result is an error when `error`.
        fn call_with(&mut self, command: &str, error: bool) {
            let id = format!("t{}", self.rows);
            self.add(json!({"type": "assistant", "message":
                {"content": [{"type": "tool_use", "id": id, "name": "Bash", "input": {"command": command}}]}}));
            self.add(json!({"type": "user", "message":
                {"content": [{"type": "tool_result", "tool_use_id": id, "is_error": error, "content": "ok"}]}}));
        }
    }

    /// A folder with a log, a shadow log path, and the stuck model's weights (`coef`) and thresholds, if given.
    fn setup(coef: Option<[f64; 18]>, threshold: Option<Value>) -> (tempfile::TempDir, Log, Runner, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("stuck");
        std::fs::create_dir(&dir).unwrap();
        if let Some(coef) = coef {
            let n = Features::NAMES.len();
            let w = json!({"names": Features::NAMES, "transform": "log1p", "mean": vec![0.0; n], "scale": vec![10.0; n],
                "coef": coef, "intercept": 0.0});
            std::fs::write(dir.join("weights.json"), w.to_string()).unwrap();
        }
        if let Some(t) = threshold {
            let mut t = t;
            if let (true, Ok(h)) = (t.is_object(), certify::file_hash(&dir.join("weights.json"))) {
                t["weights"] = json!(h);
            }
            std::fs::write(dir.join("threshold.json"), t.to_string()).unwrap();
        }
        let mut r = Runner::new(Thresholds::default());
        r.stuck = Stuck::new(dir);
        let log = Log { path: tmp.path().join("agent.jsonl"), rows: 0 };
        let shadow = tmp.path().join("shadow.jsonl");
        (tmp, log, r, shadow)
    }
    fn agents(t: &Log) -> Vec<(PathBuf, String)> {
        vec![(t.path.clone(), "claude-code".into())]
    }
    /// A prompt seen, then four identical successful calls: one repeat_same alarm, which is polling.
    fn loop_once(t: &mut Log, r: &Runner, shadow: &Path) -> Vec<Decision> {
        loop_once_with(t, r, shadow, false)
    }
    /// As `loop_once`; `error` true makes the calls fail: a repeat_same and a repeat_error alarm, neither polling.
    fn loop_once_with(t: &mut Log, r: &Runner, shadow: &Path, error: bool) -> Vec<Decision> {
        t.prompt();
        r.tick(&agents(t), at(100), Some(shadow));
        t.prompt();
        (0..4).for_each(|_| t.call_with("ls", error));
        r.tick(&agents(t), at(100), Some(shadow))
    }
    fn stuck_log(shadow: &Path) -> Vec<Decision> {
        read(&log_beside(Some(shadow)))
    }

    #[test]
    fn each_loop_alarm_gets_one_stuck_model_decision() {
        use std::os::unix::fs::PermissionsExt;
        let (_tmp, mut t, r, shadow) = setup(Some([0.0; 18]), Some(json!({"claude": 0.4, "codex": null})));
        let step2 = loop_once_with(&mut t, &r, &shadow, true);
        let got = stuck_log(&shadow);
        assert_eq!(got.len(), step2.len());
        assert!(got.len() >= 2);
        // only the alarm that opens the stretch may act, as certified; later ones are logged in the open stretch
        for (i, (d, a)) in got.iter().zip(&step2).enumerate() {
            assert_eq!((d.step, d.detector.as_str(), d.at, d.since), (3, "stuck_model", a.at, a.since));
            let mut want = json!({"alarm": a.detector, "p": 0.5, "lambda": 0.4, "act": i == 0});
            if i > 0 {
                want["in_open_stretch"] = json!(true);
            }
            assert_eq!(d.evidence, want);
        }
        assert_eq!(std::fs::metadata(log_beside(Some(&shadow))).unwrap().permissions().mode() & 0o777, 0o600);
    }

    #[test]
    fn a_polling_alarm_is_logged_but_never_acted_on() {
        let (_tmp, mut t, r, shadow) = setup(Some([0.0; 18]), Some(json!({"claude": 0.4, "codex": null})));
        loop_once(&mut t, &r, &shadow);
        let got = stuck_log(&shadow);
        assert_eq!(got.len(), 1);
        assert_eq!(
            got[0].evidence,
            json!({"alarm": "repeat_same", "p": 0.5, "lambda": 0.4, "act": false, "polling": true})
        );
    }

    #[test]
    fn a_threshold_certified_for_other_weights_is_ignored() {
        let (_tmp, mut t, r, shadow) = setup(Some([0.0; 18]), Some(json!({"claude": 0.4, "codex": null})));
        let dir = r.stuck.dir.clone();
        let mut th: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("threshold.json")).unwrap()).unwrap();
        th["weights"] = json!("0000");
        std::fs::write(dir.join("threshold.json"), th.to_string()).unwrap();
        loop_once_with(&mut t, &r, &shadow, true);
        let got = stuck_log(&shadow);
        assert!(!got.is_empty());
        assert!(got.iter().all(|d| d.evidence["lambda"].is_null() && d.evidence["act"] == json!(false)));
    }

    #[test]
    fn without_weights_alarms_are_logged_as_before_and_no_stuck_decision_is_written() {
        let (_tmp, mut t, r, shadow) = setup(None, Some(json!({"claude": 0.4})));
        let step2 = loop_once(&mut t, &r, &shadow);
        assert_eq!(step2.iter().map(|d| d.detector.as_str()).collect::<Vec<_>>(), ["repeat_same"]);
        assert_eq!(shadow::read(Some(&shadow)), step2);
        assert!(!log_beside(Some(&shadow)).exists());
    }

    #[test]
    fn a_null_threshold_logs_act_false() {
        for threshold in [Some(json!({"claude": null, "codex": null})), None] {
            let (_tmp, mut t, r, shadow) = setup(Some([0.0; 18]), threshold);
            loop_once_with(&mut t, &r, &shadow, true);
            let got = stuck_log(&shadow);
            assert!(!got.is_empty());
            assert!(got.iter().all(|d| d.evidence["lambda"].is_null() && d.evidence["act"] == json!(false)));
        }
    }

    #[test]
    fn stuck_decisions_never_enter_shadow_jsonl() {
        let (_tmp, mut t, r, shadow) = setup(Some([0.0; 18]), Some(json!({"claude": 0.4})));
        let step2 = loop_once(&mut t, &r, &shadow);
        assert!(step2.iter().all(|d| d.step == 2));
        assert!(shadow::read(Some(&shadow)).iter().all(|d| d.step == 2 && d.detector != "stuck_model"));
        assert_eq!(stuck_log(&shadow).len(), 1);
    }

    #[test]
    fn a_first_sight_history_makes_no_stuck_decision() {
        let (_tmp, mut t, r, shadow) = setup(Some([0.0; 18]), Some(json!({"claude": 0.4})));
        t.prompt();
        (0..6).for_each(|_| t.call("ls"));
        r.tick(&agents(&t), at(100), Some(&shadow));
        assert!(!log_beside(Some(&shadow)).exists());
    }

    #[test]
    fn live_features_equal_replay_features() {
        // coefficients that tell every feature apart
        let coef: [f64; 18] = std::array::from_fn(|i| (i + 1) as f64 / 10.0);
        let (_tmp, mut t, r, shadow) = setup(Some(coef), Some(json!({"claude": null})));
        t.prompt();
        r.tick(&agents(&t), at(100), Some(&shadow));
        // three turns: the last 10 calls at the alarm reach back over two prompts
        (0..6).for_each(|i| t.call(&format!("a{i}")));
        t.prompt();
        (0..3).for_each(|i| t.call(&format!("b{i}")));
        t.prompt();
        (0..2).for_each(|i| t.call(&format!("c{i}")));
        (0..6).for_each(|_| t.call("same"));
        t.prompt();
        (0..3).for_each(|i| t.call(&format!("d{i}")));
        (0..6).for_each(|_| t.call("other"));
        r.tick(&agents(&t), at(100), Some(&shadow));
        let live = stuck_log(&shadow);
        let w = Weights::load(&r.stuck.dir.join("weights.json")).unwrap();
        let stream = events::read(&t.path, "claude-code", None).events;
        let mut counting = Counting::new(Thresholds::default());
        let mut replay = vec![];
        for (i, e) in stream.iter().enumerate() {
            for a in counting.push(e).iter().filter(|a| crate::ladder::moments::LOOPS.contains(&a.detector)) {
                replay.push(w.p(&features(&stream, i, a, false)));
            }
        }
        let live: Vec<f64> = live.iter().map(|d| d.evidence["p"].as_f64().unwrap()).collect();
        assert!(replay.len() >= 2, "{replay:?}");
        assert_eq!(live.len(), replay.len());
        assert!(live.iter().zip(&replay).all(|(a, b)| (a - b).abs() < 1e-12), "{live:?} {replay:?}");
    }

    fn decision(agent: &str, t: i64, act: bool) -> Decision {
        Decision {
            at: at(t),
            logged: at(t),
            agent: agent.into(),
            step: 3,
            detector: "stuck_model".into(),
            since: at(t),
            evidence: json!({"alarm": "repeat_same", "p": 0.9, "lambda": 0.8, "act": act}),
        }
    }

    #[test]
    fn realised_finds_an_archived_codex_thread() {
        let tmp = tempfile::tempdir().unwrap();
        let (live, archived) = (tmp.path().join("sessions"), tmp.path().join("archived"));
        std::fs::create_dir_all(archived.join("2026")).unwrap();
        std::fs::write(archived.join("2026/rollout-x.jsonl"), "").unwrap();
        let d = decision(&live.join("2026/rollout-x.jsonl").to_string_lossy(), 1000, true);
        let read = std::sync::Mutex::new(vec![]);
        realised(&[d], at(0), &[live, archived.clone()], |p, source| {
            read.lock().unwrap().push((p.to_path_buf(), source.to_string()));
            vec![]
        });
        assert_eq!(read.into_inner().unwrap(), [(archived.join("2026/rollout-x.jsonl"), "codex".to_string())]);
    }

    #[test]
    fn realised_flags_over_bound_only_from_22_joined() {
        // `joined` acted decisions on one agent, `wrong` of them settled as false alarms
        let run = |joined: i64, wrong: i64| {
            let ds: Vec<Decision> = (0..joined).map(|i| decision("/a.jsonl", 1000 + i * 100, true)).collect();
            let rows = |_: &Path, _: &str| -> Vec<stretches::Stretch> {
                (0..joined)
                    .map(|i| stretches::Stretch {
                        session: "s".into(),
                        kind: "claude".into(),
                        public: false,
                        staged: false,
                        at: (1000 + i * 100) as f64 + 0.5,
                        detector: "repeat_same".into(),
                        hours: 1.0,
                        label: Some(if i < wrong { "false alarm" } else { "stuck" }.into()),
                        features: Features::default(),
                    })
                    .collect()
            };
            realised(&ds, at(0), &[], rows)["kinds"]["claude"].clone()
        };
        let over = |v: &Value| v["over bound"] == json!(true);
        let few = run(21, 21);
        assert_eq!((few["joined"].as_u64(), few["wrong"].as_u64(), over(&few)), (Some(21), Some(21), false));
        assert!(over(&run(22, 5)));
        assert!(!over(&run(22, 0)));
        assert_eq!(run(0, 0)["acted"], json!(0));
        // two alarms on one call (same `at`, different detectors) join the one stretch once
        let mut two = decision("/a.jsonl", 1000, true);
        let mut other = two.clone();
        other.evidence["alarm"] = json!("cusum_failures");
        two.evidence["alarm"] = json!("repeat_same");
        let rows = |_: &Path, _: &str| {
            vec![stretches::Stretch {
                session: "s".into(),
                kind: "claude".into(),
                public: false,
                staged: false,
                at: 1000.0,
                detector: "repeat_same".into(),
                hours: 1.0,
                label: Some("false alarm".into()),
                features: Features::default(),
            }]
        };
        let v = realised(&[two, other], at(0), &[], rows)["kinds"]["claude"].clone();
        assert_eq!((v["acted"].as_u64(), v["joined"].as_u64(), v["wrong"].as_u64()), (Some(2), Some(1), Some(1)));
    }
}
