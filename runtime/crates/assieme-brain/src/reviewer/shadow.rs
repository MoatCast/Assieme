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
/// (team, role) of the finished works waiting for their review; another "done" for one of them is dropped.
static PENDING: Mutex<BTreeSet<(String, String)>> = Mutex::new(BTreeSet::new());

/// A finished work's place in `PENDING`, given up when its review ends, however it ends.
struct Pending((String, String));

impl Drop for Pending {
    fn drop(&mut self) {
        PENDING.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.0);
    }
}

/// None when a review of this team and role is already pending.
fn claim(team: &str, role: &str) -> Option<Pending> {
    let key = (team.to_string(), role.to_string());
    let new = PENDING.lock().unwrap_or_else(|e| e.into_inner()).insert(key.clone());
    new.then(|| Pending(key)) // lazily: a Pending dropped here would remove the review already waiting
}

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
    /// The Claude plan's window as `limits::read` gives it (`{used, reached, resets_at}`), read just before a call.
    plan: &'a (dyn Fn() -> Value + Sync),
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
    let Some(pending) = claim(team, role) else { return };
    let (team, role, note, terminal, rt) =
        (team.to_string(), role.to_string(), note.to_string(), terminal.clone(), rt.clone());
    std::thread::spawn(move || {
        let _pending = pending;
        let settings = crate::settings::load(None);
        let source = sources::chosen(&settings);
        let home = PathBuf::from(crate::rules::home());
        let (claude_dir, codex_dir) = (home.join(".claude/projects"), home.join(".codex/sessions"));
        let now = Timestamp::now();
        let plan =
            || crate::limits::read(&claude_dir, &codex_dir, Timestamp::now()).unwrap_or_default()["claude"].clone();
        let reviews = Review::new(rt, crate::newteam::teams_dir());
        let tip_now = || {
            let found = reviews.worktree(&team, &role).ok();
            // the tip alone: `Review::get` would start a test run of its own
            found.map_or_else(String::new, |(project, _, branch, _)| crate::review::tip(&project, &branch))
        };
        let ask = |system: &str, user: &str| admission::ask(&source, system, user);
        let env = Env {
            admitted: source != Source::None && admission::admitted(&source),
            source: source.clone(),
            cap: settings["reviewer"]["plan_cap"].as_u64().unwrap_or(crate::settings::PLAN_CAP),
            plan: &plan,
            now,
            log: log_path(),
            caps: crate::quiet::state_dir().join(CAPS_FILE),
            ask: &ask,
            tip_now: &tip_now,
        };
        review(&env, || {
            let rows = finished_turn(&terminal, &claude_dir, &codex_dir);
            // tip and diff only: `Review::get` would start a test run that could replace the Review screen's own
            let got = reviews.tip_and_diff(&team, &role).ok();
            let tip = got.as_ref().map_or("", |g| g.0.as_str()).to_string();
            let bundle = match (got, rows) {
                (None, _) => Err("no branch"),
                (Some((_, None)), _) => Err("diff too big"),
                (_, None) => Err("no finished turn"),
                (Some((_, Some(diff))), Some((rows, source))) => admission::bundle(&rows, &source)
                    .map(|b| Bundle { diff: window::scrub_secrets(&diff), account: window::scrub_secrets(&note), ..b })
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
    if reviewed(&env.log, w) {
        return skip("already reviewed");
    }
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
        // Claude Code currently logs no percentage, only a reached limit, so this acts at the limit itself
        let c = (env.plan)();
        if c["reached"] == true || c["used"].as_f64().is_some_and(|u| u >= PLAN_NEAR_LIMIT) {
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

/// Whether the last review logged for this team and role that got past its checks was of the same tip.
fn reviewed(log: &Path, w: &Work) -> bool {
    let rows = crate::adapters::rows(log);
    let mine = rows.iter().rev().find(|l| {
        l.get("team") == Some(&json!(w.team))
            && l.get("role") == Some(&json!(w.role))
            && l.get("outcome").and_then(Value::as_str).is_some_and(|o| !o.starts_with("skipped:"))
    });
    mine.is_some_and(|l| l.get("tip") == Some(&json!(w.tip)))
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
    fn stub(dir: &Path, source: Source, admitted: bool, plan: Value, tip_now: &str) -> (Option<String>, usize) {
        stub_tip(dir, source, admitted, plan, tip_now, "abc123")
    }

    fn stub_tip(
        dir: &Path,
        source: Source,
        admitted: bool,
        plan: Value,
        tip_now: &str,
        tip: &str,
    ) -> (Option<String>, usize) {
        let calls = AtomicUsize::new(0);
        let ask = |_: &str, _: &str| {
            calls.fetch_add(1, Ordering::SeqCst);
            Some(json!({"verdict": "likely_done"}))
        };
        let (now_tip, plan) = (|| tip_now.to_string(), || plan.clone());
        let env = Env {
            source,
            admitted,
            cap: 50,
            plan: &plan,
            now: Timestamp::now(),
            log: dir.join(LOG_FILE),
            caps: dir.join(CAPS_FILE),
            ask: &ask,
            tip_now: &now_tip,
        };
        let out = review(&env, || Work { tip: tip.into(), ..work() });
        (out, calls.load(Ordering::SeqCst))
    }

    fn lines(dir: &Path) -> Vec<Value> {
        crate::adapters::rows(&dir.join(LOG_FILE)).into_iter().map(Value::Object).collect()
    }

    #[test]
    fn a_finished_work_is_reviewed_once_and_logged_without_text() {
        let dir = tempfile::tempdir().unwrap();
        let (out, calls) = stub(dir.path(), server(), true, json!({}), "abc123");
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
        for i in 0..51 {
            let tip = format!("tip{i}");
            let (out, n) = stub_tip(dir.path(), Source::Claude, true, json!({}), &tip, &tip);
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
        let (out, n) = stub_tip(dir.path(), server(), true, json!({}), "tip51", "tip51");
        assert_eq!((out.as_deref(), n), (Some("likely_done"), 1));
        assert_eq!(serde_json::from_slice::<Value>(&std::fs::read(&caps).unwrap()).unwrap()["plan"], 50);
        // a plan window at 85% sends nothing and counts nothing
        let fresh = tempfile::tempdir().unwrap();
        let (out, n) = stub(fresh.path(), Source::Claude, true, json!({"used": 85.0, "reached": false}), "abc123");
        assert_eq!((out.as_deref(), n), (Some("skipped: plan near its limit"), 0));
        // nor does a reached limit, Claude Code's only signal today
        let (out, n) = stub(fresh.path(), Source::Claude, true, json!({"used": null, "reached": true}), "abc123");
        assert_eq!((out.as_deref(), n), (Some("skipped: plan near its limit"), 0));
        assert!(!fresh.path().join(CAPS_FILE).exists());
    }

    #[test]
    fn an_answer_for_a_moved_tip_is_logged_stale() {
        let dir = tempfile::tempdir().unwrap();
        let (out, calls) = stub(dir.path(), server(), true, json!({}), "def456");
        assert_eq!((out.as_deref(), calls), (Some("stale"), 1));
        assert_eq!(lines(dir.path())[0]["outcome"], "stale");
    }

    #[test]
    fn no_source_or_a_failed_admission_means_no_call() {
        for (source, admitted) in [(Source::None, true), (server(), false), (Source::Claude, false)] {
            let dir = tempfile::tempdir().unwrap();
            let (out, calls) = stub(dir.path(), source, admitted, json!({}), "abc123");
            assert_eq!((out, calls), (None, 0));
            assert!(lines(dir.path()).is_empty());
            assert!(!dir.path().join(CAPS_FILE).exists());
        }
    }

    #[test]
    fn a_finished_work_is_reviewed_once() {
        // a second "done" while the first is pending is dropped; the place is given up when the review ends
        let first = claim("t-once", "builder");
        assert!(first.is_some() && claim("t-once", "builder").is_none());
        assert!(claim("t-once", "tester").is_some());
        drop(first);
        assert!(claim("t-once", "builder").is_some());
        // a later "done" with the same tip is not reviewed again; a new tip is, and a skipped line does not count
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(stub(dir.path(), server(), true, json!({}), "abc123"), (Some("likely_done".into()), 1));
        assert_eq!(
            stub(dir.path(), server(), true, json!({}), "abc123"),
            (Some("skipped: already reviewed".into()), 0)
        );
        assert_eq!(
            stub(dir.path(), server(), true, json!({}), "abc123"),
            (Some("skipped: already reviewed".into()), 0)
        );
        let next = stub_tip(dir.path(), server(), true, json!({}), "def456", "def456");
        assert_eq!(next, (Some("likely_done".into()), 1));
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
        let (tip, plan) = (|| "abc123".to_string(), || json!({}));
        let env = Env {
            source: server(),
            admitted: true,
            cap: 50,
            plan: &plan,
            now: Timestamp::now(),
            log: dir.path().join(LOG_FILE),
            caps: dir.path().join(CAPS_FILE),
            ask: &ask,
            tip_now: &tip,
        };
        let outs = std::thread::scope(|s| {
            let a = s.spawn(|| review(&env, work));
            let b = s.spawn(|| review(&env, || Work { role: "tester".into(), ..work() }));
            [a.join().unwrap(), b.join().unwrap()]
        });
        assert_eq!(outs, [Some("likely_wrong".to_string()), Some("likely_wrong".to_string())]);
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert!(!overlapped.load(Ordering::SeqCst), "two review calls overlapped");
        assert_eq!(lines(dir.path()).len(), 2);
    }
}
