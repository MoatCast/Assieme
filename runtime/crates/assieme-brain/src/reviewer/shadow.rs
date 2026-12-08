//! The closeout review of each finished work, in shadow mode: one call at a time, within the Claude plan's daily cap,
//! logged with ids, times and enums only. The answer is never shown to anyone, sent to an agent or acted on.
use super::admission;
use super::closeout::{self, Answer, Bundle, Plan};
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
/// (team, role) of the finished works waiting for their review, with the account of a later "done" that came while
/// it waited: that one is reviewed once the first ends.
static PENDING: Mutex<BTreeMap<(String, String), Option<String>>> = Mutex::new(BTreeMap::new());

/// A finished work's place in `PENDING`, given up when its last review ends, however it ends.
struct Pending {
    key: (String, String),
    given_up: bool,
}

impl Pending {
    /// The account of a "done" that came during the review just ended; None gives up the place.
    fn next(&mut self) -> Option<String> {
        let mut pending = PENDING.lock().unwrap_or_else(|e| e.into_inner());
        let later = pending.get_mut(&self.key).and_then(Option::take);
        if later.is_none() {
            pending.remove(&self.key);
            self.given_up = true;
        }
        later
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        if !self.given_up {
            PENDING.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.key);
        }
    }
}

/// None when a review of this team and role is already pending: `note` is kept for a review once it ends.
fn claim(team: &str, role: &str, note: &str) -> Option<Pending> {
    let key = (team.to_string(), role.to_string());
    let mut pending = PENDING.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(later) = pending.get_mut(&key) {
        *later = Some(note.to_string());
        return None;
    }
    pending.insert(key.clone(), None);
    Some(Pending { key, given_up: false })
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
    let Some(mut pending) = claim(team, role, note) else { return };
    let (team, role, mut note, terminal, rt) =
        (team.to_string(), role.to_string(), note.to_string(), terminal.clone(), rt.clone());
    std::thread::spawn(move || {
        let mut later = false;
        loop {
            let settings = crate::settings::load(None);
            let source = sources::chosen(&settings);
            let home = PathBuf::from(crate::rules::home());
            let (claude_dir, codex_dir) = (home.join(".claude/projects"), home.join(".codex/sessions"));
            let now = Timestamp::now();
            let plan =
                || crate::limits::read(&claude_dir, &codex_dir, Timestamp::now()).unwrap_or_default()["claude"].clone();
            let reviews = Review::new(rt.clone(), crate::newteam::teams_dir());
            let tip_now = || {
                let found = reviews.worktree(&team, &role).ok();
                // the tip alone: `Review::get` would start a test run of its own
                found.map_or_else(String::new, |(project, _, branch, _)| crate::review::tip(&project, &branch))
            };
            let ask = |system: &str, user: &str| admission::ask(&source, system, user, closeout::schema());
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
                let rows = finished_turn(&terminal, &claude_dir, &codex_dir, later);
                // tip and diff only: `Review::get` would start a test run that could replace the Review screen's own
                let got = reviews.tip_and_diff(&team, &role).ok();
                let tip = got.as_ref().map_or("", |g| g.0.as_str()).to_string();
                let bundle = match (got, rows) {
                    (None, _) => Err("no branch"),
                    (Some((_, None)), _) => Err("diff too big"),
                    (_, None) => Err("no finished turn"),
                    (Some((_, Some(diff))), Some((rows, source))) => admission::bundle(&rows, &source)
                        .map(|b| Bundle {
                            diff: window::scrub_secrets(&diff),
                            account: window::scrub_secrets(&note),
                            ..b
                        })
                        .ok_or("no finished turn"),
                };
                Work { team: team.clone(), role: role.clone(), tip, bundle }
            });
            // a "done" that came during this review: its turn may have ended already
            let Some(next) = pending.next() else { break };
            (note, later) = (next, true);
        }
    });
}

/// The agent's transcript rows and source once the turn that reported has ended; None when the transcript is not
/// found or the turn does not end within `TURN_WAIT_S`. `ended` takes a turn that has ended already: a "done" that
/// came while another review ran.
fn finished_turn(
    terminal: &Value,
    claude: &Path,
    codex: &Path,
    ended: bool,
) -> Option<(Vec<Map<String, Value>>, String)> {
    let address = terminal["address"].as_str()?;
    let now = crate::status::now_utc();
    let agents = crate::status::collect(claude, codex, now, 12.0, false, crate::status::running_cwds().as_ref(), None);
    let agent = crate::panes::matching(std::slice::from_ref(terminal), &agents).remove(address)?;
    let len = |p: &Path| std::fs::metadata(p).map_or(0, |m| m.len());
    let (rows, start) = (crate::adapters::rows(&agent.path), len(&agent.path));
    if ended && window::steps(&rows).last().is_some_and(|s| s.what == What::End) {
        return Some((rows, agent.source));
    }
    let reported = rows.len();
    for _ in 0..TURN_WAIT_S / POLL_S {
        std::thread::sleep(Duration::from_secs(POLL_S));
        // only the rows written since the report, from the newline before them; the whole file once the turn ends
        let grown = len(&agent.path).saturating_sub(start);
        let tail =
            if grown == 0 { vec![] } else { crate::status::tail_rows(&agent.path, grown + 1).unwrap_or_default() };
        if !window::steps(&tail).iter().any(|s| s.what == What::End) {
            continue;
        }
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
    last_review(log, &w.team, &w.role, None).is_some_and(|l| l["tip"] == w.tip)
}

/// The last row for this team and role that got past its checks (not `skipped:`); given a tip, only a row of that tip.
fn last_review(log: &Path, team: &str, role: &str, tip: Option<&str>) -> Option<Map<String, Value>> {
    crate::adapters::rows(log).into_iter().rev().find(|l| {
        l["team"] == team
            && l["role"] == role
            && l["outcome"].as_str().is_some_and(|o| !o.starts_with("skipped:"))
            && tip.is_none_or(|t| l["tip"] == t)
    })
}

/// Reviews sent to the Claude plan on `day`.
fn sent_today(file: &Path, day: &str) -> u64 {
    let v: Value = std::fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    if v["day"] == day { v["plan"].as_u64().unwrap_or(0) } else { 0 }
}

/// The log's reviews against what the person did with each tip, as counts only. A flag is likely_wrong or
/// likely_unfinished; it is correct when its tip was discarded or merged and then undone. A flag with no outcome yet
/// counts as a flag but not in `flag_precision`. Merge rows match on `restore.tip`, undo-merge rows through `of`,
/// discard rows on `tip`; discard rows written before they carried a tip stay unmatched.
pub fn score(log: &Path, actions: &Path) -> Value {
    score_where(log, actions, |_| true)
}

/// `score` over the log rows `keep` accepts.
fn score_where(log: &Path, actions: &Path, keep: impl Fn(&Value) -> bool) -> Value {
    let key = |row: &Map<String, Value>, tip: &Value| {
        let s = |v: &Value| v.as_str().unwrap_or_default().to_string();
        (s(&row["team"]), s(if row.contains_key("agent") { &row["agent"] } else { &row["role"] }), s(tip))
    };
    // One state per (team, role, tip), the last row wins: an undone merge is discarded until it is merged again.
    let (mut kept, mut by_id) = (BTreeMap::new(), BTreeMap::new());
    for row in crate::adapters::rows(actions) {
        match row["action"].as_str() {
            Some("merge") => {
                let k = key(&row, &row["restore"]["tip"]);
                by_id.insert(row["id"].as_str().unwrap_or_default().to_string(), k.clone());
                kept.insert(k, true);
            }
            Some("discard") => {
                kept.insert(key(&row, &row["tip"]), false);
            }
            Some("undo-merge") => {
                if let Some(k) = row["of"].as_str().and_then(|id| by_id.get(id)) {
                    kept.insert(k.clone(), false);
                }
            }
            _ => {}
        }
    }
    let (mut reviews, mut answers) = (0, BTreeMap::<String, u64>::new());
    let (mut skipped, mut no_answer, mut stale) = (0, 0, 0);
    let (mut up, mut down, mut flags, mut with_outcome, mut correct) = (0, 0, 0, 0, 0);
    for row in crate::adapters::rows(log).into_iter().filter(|r| keep(&Value::Object(r.clone()))) {
        reviews += 1;
        let outcome = row["outcome"].as_str().unwrap_or_default();
        match outcome {
            o if o.starts_with("skipped") => skipped += 1,
            o if o.starts_with("no answer") => no_answer += 1,
            "stale" => stale += 1,
            o => *answers.entry(o.to_string()).or_default() += 1,
        }
        let k = key(&row, &row["tip"]);
        let (was_merged, was_discarded) = (kept.get(&k) == Some(&true), kept.get(&k) == Some(&false));
        up += usize::from(was_merged);
        down += usize::from(was_discarded);
        if matches!(outcome, "likely_wrong" | "likely_unfinished") {
            flags += 1;
            with_outcome += usize::from(was_discarded || was_merged);
            correct += usize::from(was_discarded);
        }
    }
    let lower = (with_outcome > 0).then(|| admission::lower_bound(correct, with_outcome));
    json!({"reviews": reviews, "answers": answers, "skipped": skipped, "no_answer": no_answer, "stale": stale,
           "outcomes": {"merged": up, "discarded": down}, "flags": flags,
           "flag_precision": (with_outcome > 0).then(|| correct as f64 / with_outcome as f64),
           "flag_lower_bound": lower, "flags_with_outcome": with_outcome,
           "floor_met": with_outcome >= admission::FLOOR_MIN_FLAGS
               && lower.is_some_and(|l| l >= admission::FLOOR_LOWER_BOUND)})
}

/// Live flags, once 20 or more have an outcome, must still meet the floor. Only the chosen source's rows made after
/// its admission run count, so a new admission run starts the record again.
fn live_floor_holds(since: Timestamp, source: &Source, log: &Path, actions: &Path) -> bool {
    let (kind, model) = (json!(source)["kind"].clone(), json!(admission::model_of(source)));
    let s = score_where(log, actions, |r| {
        r["source"] == kind
            && r["model"] == model
            && r["at"].as_str().and_then(|t| t.parse::<Timestamp>().ok()) > Some(since)
    });
    s["flags_with_outcome"].as_u64().unwrap_or(0) < admission::FLOOR_MIN_FLAGS as u64 || s["floor_met"] == true
}

/// The admission decision for a source, kept for a minute: it costs two version calls and maybe a server call.
static NOTES_OK: Mutex<Option<(std::time::Instant, Source, Option<Timestamp>)>> = Mutex::new(None);
const NOTES_OK_S: u64 = 60;

fn floor_cached(source: &Source) -> Option<Timestamp> {
    let mut cache = NOTES_OK.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, s, ok)) = &*cache
        && s == source
        && at.elapsed() < Duration::from_secs(NOTES_OK_S)
    {
        return *ok;
    }
    let ok = admission::floor_since(source);
    *cache = Some((std::time::Instant::now(), source.clone(), ok));
    ok
}

/// `live_floor_holds` for the brain's own logs, kept for a minute: it reads both logs whole, and the Review panel polls.
static LIVE_OK: Mutex<Option<(std::time::Instant, Source, Timestamp, bool)>> = Mutex::new(None);

fn live_floor_cached(since: Timestamp, source: &Source, log: &Path, actions: &Path) -> bool {
    if log != log_path() || actions != crate::live::log_path() {
        return live_floor_holds(since, source, log, actions);
    }
    let mut cache = LIVE_OK.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, s, t, ok)) = &*cache
        && s == source
        && *t == since
        && at.elapsed() < Duration::from_secs(NOTES_OK_S)
    {
        return *ok;
    }
    let ok = live_floor_holds(since, source, log, actions);
    *cache = Some((std::time::Instant::now(), source.clone(), since, ok));
    ok
}

/// The answer for this tip, if it is likely_unfinished or likely_wrong and notes are on. The source name is the
/// one that gave the answer. The log and the Activity log are the brain's own unless given.
pub fn note(log: Option<&Path>, actions: Option<&Path>, team: &str, role: &str, tip: &str) -> Option<(Answer, String)> {
    let (log, actions) =
        (log.map_or_else(log_path, Path::to_path_buf), actions.map_or_else(crate::live::log_path, Path::to_path_buf));
    note_with(&log, &actions, team, role, tip, &|| sources::chosen(&crate::settings::load(None)), &floor_cached)
}

fn note_with(
    log: &Path,
    actions: &Path,
    team: &str,
    role: &str,
    tip: &str,
    source: &dyn Fn() -> Source,
    admitted: &dyn Fn(&Source) -> Option<Timestamp>,
) -> Option<(Answer, String)> {
    // the cheap lookups first: this runs on every poll of the review panel
    let last = last_review(log, team, role, Some(tip))?;
    let answer: Answer = serde_json::from_value(last["outcome"].clone()).ok()?;
    if !matches!(answer, Answer::LikelyUnfinished | Answer::LikelyWrong) {
        return None;
    }
    let source = source();
    // an answer from another source or model was never judged by this source's admission
    if last["source"] != json!(source)["kind"] || last["model"] != json!(admission::model_of(&source)) {
        return None;
    }
    let since = admitted(&source)?;
    live_floor_cached(since, &source, log, actions).then(|| (answer, source.name().to_string()))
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
        // a "done" while one is pending waits for it; the place is given up when the last review ends
        let mut first = claim("t-once", "builder", "one").unwrap();
        assert!(claim("t-once", "builder", "two").is_none() && claim("t-once", "builder", "three").is_none());
        assert!(claim("t-once", "tester", "one").is_some());
        // the latest "done" that came while pending is reviewed next, then the place is given up
        assert_eq!(first.next().as_deref(), Some("three"));
        assert_eq!(first.next(), None);
        assert!(claim("t-once", "builder", "four").is_some());
        let second = claim("t-once", "reviewer", "one");
        drop(second);
        assert!(claim("t-once", "reviewer", "two").is_some());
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

    #[test]
    fn flags_are_scored_against_discards_and_undone_merges() {
        let dir = tempfile::tempdir().unwrap();
        let (log, actions) = (dir.path().join(LOG_FILE), dir.path().join("actions.jsonl"));
        let review = |role: &str, tip: &str, outcome: &str| {
            crate::ladder::shadow::append(&log, &json!({"team": "t", "role": role, "tip": tip, "outcome": outcome}));
        };
        review("a", "t1", "likely_wrong");
        review("b", "t2", "likely_unfinished");
        review("c", "t3", "likely_done");
        review("d", "t4", "skipped: no key");
        let act = |row: Value| crate::ladder::shadow::append(&actions, &row);
        act(json!({"team": "t", "agent": "a", "action": "discard", "tip": "t1"}));
        act(json!({"id": "m2", "team": "t", "agent": "b", "action": "merge", "restore": {"tip": "t2"}}));
        act(json!({"id": "m3", "team": "t", "agent": "c", "action": "merge", "restore": {"tip": "t3"}}));
        let s = score(&log, &actions);
        assert_eq!((&s["reviews"], &s["skipped"], &s["flags"]), (&json!(4), &json!(1), &json!(2)));
        assert_eq!((&s["outcomes"]["merged"], &s["outcomes"]["discarded"]), (&json!(2), &json!(1)));
        assert_eq!((&s["flag_precision"], &s["floor_met"]), (&json!(0.5), &json!(false)));
        act(json!({"team": "t", "agent": "b", "action": "undo-merge", "of": "m2"}));
        let s = score(&log, &actions);
        assert_eq!((&s["flag_precision"], &s["outcomes"]["discarded"]), (&json!(1.0), &json!(2)));
        // merged again after the undo: kept, so the flag is not correct
        act(json!({"id": "m2b", "team": "t", "agent": "b", "action": "merge", "restore": {"tip": "t2"}}));
        let s = score(&log, &actions);
        assert_eq!((&s["flag_precision"], &s["outcomes"]["merged"]), (&json!(0.5), &json!(2)));
    }

    fn logged(dir: &Path, rows: &[(&str, &str)]) -> (PathBuf, PathBuf) {
        let (log, actions) = (dir.join(LOG_FILE), dir.join("actions.jsonl"));
        for (tip, outcome) in rows {
            crate::ladder::shadow::append(
                &log,
                &json!({"team": "t", "role": "r", "tip": tip, "source": "server", "model": "m", "outcome": outcome}),
            );
        }
        (log, actions)
    }

    fn long_ago() -> Timestamp {
        "2000-01-01T00:00:00Z".parse().unwrap()
    }

    fn note_for(
        log: &Path,
        actions: &Path,
        ok: bool,
        s: &Source,
        team: &str,
        role: &str,
        tip: &str,
    ) -> Option<(Answer, String)> {
        note_with(log, actions, team, role, tip, &|| s.clone(), &|_| ok.then(long_ago))
    }

    #[test]
    fn a_tip_with_no_flag_never_reaches_the_slow_check() {
        let dir = tempfile::tempdir().unwrap();
        let (log, actions) = logged(dir.path(), &[("A", "likely_done"), ("B", "likely_wrong")]);
        let slow = |_: &Source| -> Option<Timestamp> { panic!("the admission check ran") };
        for tip in ["A", "none"] {
            assert_eq!(note_with(&log, &actions, "t", "r", tip, &server, &slow), None);
        }
    }

    #[test]
    fn a_note_from_another_source_or_model_is_not_shown() {
        let dir = tempfile::tempdir().unwrap();
        let (log, actions) = logged(dir.path(), &[("A", "likely_wrong")]);
        assert!(note_for(&log, &actions, true, &server(), "t", "r", "A").is_some());
        let other_model = Source::Server { base: "http://127.0.0.1:1234".into(), model: "x".into() };
        for s in [Source::Claude, other_model] {
            assert_eq!(note_for(&log, &actions, true, &s, "t", "r", "A"), None);
        }
    }

    #[test]
    fn a_note_shows_only_past_the_floor_and_only_for_its_tip() {
        let dir = tempfile::tempdir().unwrap();
        let (log, actions) = logged(dir.path(), &[("A", "likely_wrong")]);
        let s = server();
        let got = note_for(&log, &actions, true, &s, "t", "r", "A");
        assert_eq!(got, Some((Answer::LikelyWrong, "LM Studio on this Mac".to_string())));
        assert_eq!(note_for(&log, &actions, true, &s, "t", "r", "B"), None);
        // a failed or stale admission result
        assert_eq!(note_for(&log, &actions, false, &s, "t", "r", "A"), None);
        // the last answer for the tip wins
        let (log, actions) = logged(dir.path(), &[("A", "likely_unfinished")]);
        assert_eq!(note_for(&log, &actions, true, &s, "t", "r", "A").map(|n| n.0), Some(Answer::LikelyUnfinished));
        let (fresh, again) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (log, actions) = logged(fresh.path(), &[("A", "skipped: no key")]);
        assert_eq!(note_for(&log, &actions, true, &s, "t", "r", "A"), None);
        // a repeated done report logs a skipped row for the same tip; the note stays
        let (log, actions) = logged(again.path(), &[("A", "likely_wrong"), ("A", "skipped: already reviewed")]);
        assert_eq!(note_for(&log, &actions, true, &s, "t", "r", "A").map(|n| n.0), Some(Answer::LikelyWrong));
    }

    /// 20 flags of `source`, written at `at`; 6 of their tips discarded and the rest merged, so 6 of 20 are right.
    fn live_flags(dir: &Path, source: &Source, at: &str, prefix: &str) -> (PathBuf, PathBuf) {
        let (log, actions) = (dir.join(LOG_FILE), dir.join("actions.jsonl"));
        let (kind, model) = (json!(source)["kind"].clone(), admission::model_of(source));
        for i in 0..20 {
            let tip = format!("{prefix}{i}");
            crate::ladder::shadow::append(
                &log,
                &json!({"at": at, "team": "t", "role": "r", "tip": tip, "source": kind, "model": model,
                        "outcome": "likely_wrong"}),
            );
            let row = if i < 6 {
                json!({"team": "t", "agent": "r", "action": "discard", "tip": tip})
            } else {
                json!({"id": format!("{prefix}m{i}"), "team": "t", "agent": "r", "action": "merge", "restore": {"tip": tip}})
            };
            crate::ladder::shadow::append(&actions, &row);
        }
        (log, actions)
    }

    #[test]
    fn live_flags_count_only_for_the_source_and_admission_run_in_use() {
        let dir = tempfile::tempdir().unwrap();
        let s = server();
        let (log, actions) = live_flags(dir.path(), &s, "2026-01-02T00:00:00Z", "t");
        let at = |t: &str| t.parse::<Timestamp>().unwrap();
        // 6 of 20 right: under the floor, notes are off
        assert!(!live_floor_holds(at("2026-01-01T00:00:00Z"), &s, &log, &actions));
        // a newer admission run starts the record again: notes are back on
        assert!(live_floor_holds(at("2026-01-03T00:00:00Z"), &s, &log, &actions));
        // rows of another source or model do not count against this one
        let other = Source::Server { base: "http://127.0.0.1:1234".into(), model: "x".into() };
        assert!(live_floor_holds(at("2026-01-01T00:00:00Z"), &other, &log, &actions));
        assert!(live_floor_holds(at("2026-01-01T00:00:00Z"), &Source::Claude, &log, &actions));
        // under 20 flags with an outcome, the admission result alone counts
        let _ = std::fs::remove_file(&actions);
        assert!(live_floor_holds(at("2026-01-01T00:00:00Z"), &s, &log, &actions));
    }

    #[test]
    fn the_note_follows_the_live_floor() {
        let dir = tempfile::tempdir().unwrap();
        let s = server();
        let (log, actions) = live_flags(dir.path(), &s, "2026-01-02T00:00:00Z", "t");
        let since = |t: &'static str| move |_: &Source| Some(t.parse::<Timestamp>().unwrap());
        let note = |f: &dyn Fn(&Source) -> Option<Timestamp>| note_with(&log, &actions, "t", "r", "t0", &server, f);
        assert_eq!(note(&since("2026-01-01T00:00:00Z")), None);
        assert!(note(&since("2026-01-03T00:00:00Z")).is_some());
    }

    #[test]
    fn likely_done_never_makes_a_note() {
        let dir = tempfile::tempdir().unwrap();
        let (log, actions) = logged(dir.path(), &[("A", "likely_done"), ("B", "cannot_tell"), ("C", "stale")]);
        for tip in ["A", "B", "C"] {
            assert_eq!(note_for(&log, &actions, true, &server(), "t", "r", tip), None);
        }
    }
}
