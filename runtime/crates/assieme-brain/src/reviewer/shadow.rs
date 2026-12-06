//! The closeout review of each finished work, in shadow mode: one call at a time, within the Claude plan's daily cap,
//! logged with ids, times and enums only. The answer is never shown to anyone, sent to an agent or acted on.
use super::admission;
use super::closeout::{self, Bundle, Plan};
use super::sources::{self, Source};
use crate::ladder::window::{self, What};
use crate::prelude::*;
use serde_json::json;
use std::time::Duration;

pub const PLAN_NEAR_LIMIT: f64 = 80.0; // percent used
const LOG_FILE: &str = "reviewer-shadow.jsonl";
const CAPS_FILE: &str = "reviewer-caps.json";
/// How long the review waits for the reporting turn to end, and how often it looks.
const TURN_WAIT_S: u64 = 900;
const POLL_S: u64 = 10;

/// One review call at a time in this process, whatever the source.
static ONE: Mutex<()> = Mutex::new(());

/// One line per finished work: {at, team, role, tip, source, model, outcome}. No text.
pub fn log_path() -> PathBuf {
    crate::quiet::state_dir().join(LOG_FILE)
}

/// What a review knows before it gathers the work.
struct Env<'a> {
    source: Source,
    /// The source's stored admission result passed and still holds.
    admitted: bool,
    /// Reviews a day on the person's Claude plan.
    cap: u64,
    /// Percent of the Claude plan's window used; 100 when it is reached.
    plan_used: f64,
    now: Timestamp,
    log: PathBuf,
    caps: PathBuf,
    ask: &'a (dyn Fn(&str, &str) -> Option<Value> + Sync),
    tip_now: &'a (dyn Fn() -> String + Sync),
}

/// The finished work: its branch tip, and its bundle or why there is none to review.
struct Work {
    team: String,
    role: String,
    tip: String,
    bundle: Result<Bundle, &'static str>,
}

/// Called when an agent reports "done": returns at once; the review runs on a background thread, one at a time.
/// `terminal` is the agent's terminal row, `note` its report: the agent's own account.
pub fn on_finished(team: &str, role: &str, note: &str, terminal: &Value, rt: &Runtime) {
    let (team, role, note, terminal, rt) =
        (team.to_string(), role.to_string(), note.to_string(), terminal.clone(), rt.clone());
    std::thread::spawn(move || {
        let settings = crate::settings::load(None);
        let source = sources::chosen(&settings);
        let home = PathBuf::from(crate::rules::home());
        let (claude_dir, codex_dir) = (home.join(".claude/projects"), home.join(".codex/sessions"));
        let now = Timestamp::now();
        let plan_used = if source == Source::Claude {
            let limits = crate::limits::read(&claude_dir, &codex_dir, now).unwrap_or_default();
            let c = &limits["claude"];
            if c["reached"] == true { 100.0 } else { c["used"].as_f64().unwrap_or(0.0) }
        } else {
            0.0
        };
        let reviews = Review::new(rt, crate::newteam::teams_dir());
        let tip_now = || {
            let found = reviews.worktree(&team, &role).ok();
            found.map_or_else(String::new, |(project, _, branch, _)| crate::review::tip(&project, &branch))
        };
        let ask = |system: &str, user: &str| admission::ask(&source, system, user);
        let env = Env {
            admitted: source != Source::None && admission::admitted(&source),
            source: source.clone(),
            cap: settings["reviewer"]["plan_cap"].as_u64().unwrap_or(crate::settings::PLAN_CAP),
            plan_used,
            now,
            log: log_path(),
            caps: crate::quiet::state_dir().join(CAPS_FILE),
            ask: &ask,
            tip_now: &tip_now,
        };
        review(&env, || {
            let rows = finished_turn(&terminal, &claude_dir, &codex_dir);
            let got = reviews.get(&team, &role, false).ok();
            let tip = got.as_ref().and_then(|g| g["tip"].as_str()).unwrap_or("").to_string();
            let bundle = match (got, rows) {
                (None, _) => Err("no branch"),
                (Some(g), _) if g["too_big"] == true => Err("diff too big"),
                (_, None) => Err("no finished turn"),
                (Some(g), Some((rows, source))) => admission::bundle(&rows, &source)
                    .map(|b| Bundle {
                        diff: window::scrub_secrets(g["diff"].as_str().unwrap_or("")),
                        account: window::scrub_secrets(&note),
                        ..b
                    })
                    .ok_or("no finished turn"),
            };
            Work { team: team.clone(), role: role.clone(), tip, bundle }
        });
    });
}

/// The agent's transcript rows and source once the turn that reported has ended; None when the transcript is not
/// found or the turn does not end within `TURN_WAIT_S`.
fn finished_turn(terminal: &Value, claude: &Path, codex: &Path) -> Option<(Vec<Map<String, Value>>, String)> {
    let address = terminal["address"].as_str()?;
    let now = crate::status::now_utc();
    let agents = crate::status::collect(claude, codex, now, 12.0, false, crate::status::running_cwds().as_ref(), None);
    let agent = crate::panes::matching(std::slice::from_ref(terminal), &agents).remove(address)?;
    let reported = crate::adapters::rows(&agent.path).len();
    for _ in 0..TURN_WAIT_S / POLL_S {
        std::thread::sleep(Duration::from_secs(POLL_S));
        // shortcut: reads the whole transcript each time; keep an offset if long sessions make this slow
        let rows = crate::adapters::rows(&agent.path);
        let end = window::steps(&rows).into_iter().rev().find(|s| s.what == What::End);
        if end.is_some_and(|s| s.row >= reported) {
            return Some((rows, agent.source));
        }
    }
    None
}

/// Gather and review one finished work, then log it. Nothing happens, and nothing is logged, without a chosen
/// source whose admission result holds. Returns the outcome logged.
fn review(env: &Env, gather: impl FnOnce() -> Work) -> Option<String> {
    if env.source == Source::None || !env.admitted {
        return None;
    }
    let w = gather();
    let outcome = decide(env, &w);
    let line = json!({"at": env.now.to_string(), "team": w.team, "role": w.role, "tip": w.tip,
                      "source": json!(env.source)["kind"], "model": admission::model_of(&env.source), "outcome": outcome});
    crate::ladder::shadow::append(&env.log, &line);
    Some(outcome)
}

fn decide(env: &Env, w: &Work) -> String {
    let skip = |why: &str| format!("skipped: {why}");
    let b = match &w.bundle {
        Ok(b) => b,
        Err(why) => return skip(why),
    };
    let (system, user) = match closeout::plan(b) {
        Plan::Skip => return skip("diff too big"),
        Plan::CannotTell => return "cannot_tell".into(),
        Plan::Ask { system, user } => (system, user),
    };
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    if env.source == Source::Claude {
        let day = crate::budget::day(env.now);
        let sent = sent_today(&env.caps, &day);
        if sent >= env.cap {
            return skip("cap");
        }
        if env.plan_used >= PLAN_NEAR_LIMIT {
            return skip("plan near its limit");
        }
        // counted once sent, whatever comes back; a failed write still sends: the cap is a courtesy, not a guard
        let _ = admission::write_private(&env.caps, &json!({"day": day, "plan": sent + 1}).to_string());
    }
    let Some(answer) = (env.ask)(system, &user) else { return "no answer: failed".into() };
    let Some(answer) = closeout::read(&answer) else { return "no answer: invalid".into() };
    if (env.tip_now)() != w.tip {
        return "stale".into();
    }
    json!(answer).as_str().unwrap_or("").to_string()
}

/// Reviews sent to the Claude plan on `day`.
fn sent_today(file: &Path, day: &str) -> u64 {
    let v: Value = std::fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    if v["day"] == day { v["plan"].as_u64().unwrap_or(0) } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ladder::evidence::Verdict;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    const TEXTS: [&str; 5] = ["C-COMMAND", "O-OUTPUT", "T-TASK", "D-DIFF", "A-ACCOUNT"];

    fn work() -> Work {
        let [test_command, test_output, task, diff, account] = TEXTS.map(String::from);
        let b =
            Bundle { evidence: Some(Verdict::Ran { passed: true }), test_command, test_output, task, diff, account };
        Work { team: "t".into(), role: "builder".into(), tip: "abc123".into(), bundle: Ok(b) }
    }

    fn server() -> Source {
        Source::Server { base: "http://127.0.0.1:1234".into(), model: "m".into() }
    }

    /// A review in `dir` with a stub source answering `likely_done`; returns the outcome and the calls made.
    fn stub(dir: &Path, source: Source, admitted: bool, plan_used: f64, tip_now: &str) -> (Option<String>, usize) {
        let calls = AtomicUsize::new(0);
        let ask = |_: &str, _: &str| {
            calls.fetch_add(1, Ordering::SeqCst);
            Some(json!({"verdict": "likely_done"}))
        };
        let tip = || tip_now.to_string();
        let env = Env {
            source,
            admitted,
            cap: 50,
            plan_used,
            now: Timestamp::now(),
            log: dir.join(LOG_FILE),
            caps: dir.join(CAPS_FILE),
            ask: &ask,
            tip_now: &tip,
        };
        let out = review(&env, work);
        (out, calls.load(Ordering::SeqCst))
    }

    fn lines(dir: &Path) -> Vec<Value> {
        crate::adapters::rows(&dir.join(LOG_FILE)).into_iter().map(Value::Object).collect()
    }

    #[test]
    fn a_finished_work_is_reviewed_once_and_logged_without_text() {
        let dir = tempfile::tempdir().unwrap();
        let (out, calls) = stub(dir.path(), server(), true, 0.0, "abc123");
        assert_eq!((out.as_deref(), calls), (Some("likely_done"), 1));
        let logged = lines(dir.path());
        assert_eq!(logged.len(), 1);
        let l = &logged[0];
        assert_eq!((&l["team"], &l["role"], &l["tip"]), (&json!("t"), &json!("builder"), &json!("abc123")));
        assert_eq!((&l["source"], &l["model"], &l["outcome"]), (&json!("server"), &json!("m"), &json!("likely_done")));
        let text = std::fs::read_to_string(dir.path().join(LOG_FILE)).unwrap();
        for t in TEXTS {
            assert!(!text.contains(t), "the log holds {t}");
        }
        // a server is not the person's plan: no daily count
        assert!(!dir.path().join(CAPS_FILE).exists());
    }

    #[test]
    fn no_call_past_a_cap_or_near_the_plan_limit() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let mut calls = 0;
        let mut last = None;
        for _ in 0..51 {
            let (out, n) = stub(dir.path(), Source::Claude, true, 0.0, "abc123");
            (calls, last) = (calls + n, out);
        }
        assert_eq!((calls, last.as_deref()), (50, Some("skipped: cap")));
        let caps = dir.path().join(CAPS_FILE);
        let day = crate::budget::day(Timestamp::now());
        assert_eq!(
            serde_json::from_slice::<Value>(&std::fs::read(&caps).unwrap()).unwrap(),
            json!({"day": day, "plan": 50})
        );
        assert_eq!(std::fs::metadata(&caps).unwrap().permissions().mode() & 0o777, 0o600);
        // on a model server the 51st of the day is reviewed, and the plan's count stays
        let (out, n) = stub(dir.path(), server(), true, 0.0, "abc123");
        assert_eq!((out.as_deref(), n), (Some("likely_done"), 1));
        assert_eq!(serde_json::from_slice::<Value>(&std::fs::read(&caps).unwrap()).unwrap()["plan"], 50);
        // a plan window at 85% sends nothing and counts nothing
        let fresh = tempfile::tempdir().unwrap();
        let (out, n) = stub(fresh.path(), Source::Claude, true, 85.0, "abc123");
        assert_eq!((out.as_deref(), n), (Some("skipped: plan near its limit"), 0));
        assert!(!fresh.path().join(CAPS_FILE).exists());
    }

    #[test]
    fn an_answer_for_a_moved_tip_is_logged_stale() {
        let dir = tempfile::tempdir().unwrap();
        let (out, calls) = stub(dir.path(), server(), true, 0.0, "def456");
        assert_eq!((out.as_deref(), calls), (Some("stale"), 1));
        assert_eq!(lines(dir.path())[0]["outcome"], "stale");
    }

    #[test]
    fn no_source_or_a_failed_admission_means_no_call() {
        for (source, admitted) in [(Source::None, true), (server(), false), (Source::Claude, false)] {
            let dir = tempfile::tempdir().unwrap();
            let (out, calls) = stub(dir.path(), source, admitted, 0.0, "abc123");
            assert_eq!((out, calls), (None, 0));
            assert!(lines(dir.path()).is_empty());
            assert!(!dir.path().join(CAPS_FILE).exists());
        }
    }

    #[test]
    fn calls_run_one_at_a_time() {
        let dir = tempfile::tempdir().unwrap();
        let (busy, overlapped, calls) = (AtomicBool::new(false), AtomicBool::new(false), AtomicUsize::new(0));
        let ask = |_: &str, _: &str| {
            if busy.swap(true, Ordering::SeqCst) {
                overlapped.store(true, Ordering::SeqCst);
            }
            std::thread::sleep(Duration::from_millis(200));
            calls.fetch_add(1, Ordering::SeqCst);
            busy.store(false, Ordering::SeqCst);
            Some(json!({"verdict": "likely_wrong"}))
        };
        let tip = || "abc123".to_string();
        let env = Env {
            source: server(),
            admitted: true,
            cap: 50,
            plan_used: 0.0,
            now: Timestamp::now(),
            log: dir.path().join(LOG_FILE),
            caps: dir.path().join(CAPS_FILE),
            ask: &ask,
            tip_now: &tip,
        };
        let outs = std::thread::scope(|s| {
            let a = s.spawn(|| review(&env, work));
            let b = s.spawn(|| review(&env, work));
            [a.join().unwrap(), b.join().unwrap()]
        });
        assert_eq!(outs, [Some("likely_wrong".to_string()), Some("likely_wrong".to_string())]);
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert!(!overlapped.load(Ordering::SeqCst), "two review calls overlapped");
        assert_eq!(lines(dir.path()).len(), 2);
    }
}
