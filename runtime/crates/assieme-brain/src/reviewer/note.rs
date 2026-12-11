//! The evidence note on an agent's finished work, made when the person opens its review: three facts from its steps
//! and diff at once, and the claims of its closing message, listed by a model on one background thread and checked by
//! the brain. The cache and the Wrong log hold kinds, marks, rows and sentence numbers only; every text shown is
//! rebuilt from the transcript on each answer.
use super::admission;
use super::claims::{self, Checked, ClaimKind};
use super::facts::{self, Fact, FactKind, Mark};
use super::sources::{self, Source};
use super::turn::{self, Read, Session, Turn};
use crate::ladder::{events, window};
use crate::prelude::*;
use crate::review::NoteBranch;
use crate::server::Handler;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::mpsc;

pub const PLAN_NEAR_LIMIT: f64 = 80.0; // percent used
const CAPS_FILE: &str = "reviewer-caps.json";
const NOTES_FILE: &str = "reviewer-notes.json";
const WRONG_FILE: &str = "reviewer-wrong.jsonl";
/// Notes kept in the cache, newest last.
const NOTES_KEPT: usize = 500;
/// Characters of a step's output shown, from the end.
const OUTPUT_TAIL: usize = 4_000;
const NOT_NOW_DAYS: i64 = 7;

/// One claim call at a time in this process, whatever the source.
static ONE: Mutex<()> = Mutex::new(());
/// The brain's own queue: one background thread for every note.
static QUEUE: LazyLock<Queue> = LazyLock::new(Queue::new);
/// One Wrong line written at a time, so a double click appends once.
static WRONG: Mutex<()> = Mutex::new(());

/// The source's answer to a system prompt and a user message, or the skip reason without one (`admission::ask`).
type Ask = Arc<dyn Fn(&str, &str) -> Result<Value, &'static str> + Send + Sync>;

/// What the note knows before it reads the work: the source and its limits, and how to ask it.
pub(crate) struct Env {
    pub source: Source,
    /// Not now was chosen less than a week ago.
    pub not_now: bool,
    /// Calls a day on the person's Claude plan.
    pub cap: u64,
    /// The Claude plan's window as `limits::read` gives it (`{used, reached}`), read just before a call.
    pub plan: Arc<dyn Fn() -> Value + Send + Sync>,
    pub now: Timestamp,
    pub caps: PathBuf,
    pub cache: PathBuf,
    pub ask: Ask,
    /// The branch tip when the answer comes back: an answer for a moved tip is dropped.
    pub tip_now: Arc<dyn Fn() -> String + Send + Sync>,
}

/// The agent's work as the note reads it.
pub(crate) struct Work {
    pub tip: String,
    pub worktree: String,
    pub in_container: bool,
    /// Oldest first, as `turn::sessions` gives them.
    pub sessions: Vec<Session>,
    pub pane_alive: bool,
    /// None over `review::MAX_DIFF`.
    pub diff: Option<String>,
    /// The branch's files by name, known also when the diff is too long to read.
    pub changed: Vec<String>,
    pub ahead: u32,
    /// None when the agent's copy is gone or git can't read it.
    pub uncommitted: Option<bool>,
    /// The project's own heavy commands.
    pub extra: Vec<String>,
    /// The team's other agents changing some of the same files, with those files.
    pub shared: Vec<(String, Vec<String>)>,
    /// When the branch was made: no session log after it means the agent's steps are missing.
    pub born: Option<Timestamp>,
    /// The agent's copy is no longer in its folder.
    pub copy_gone: bool,
}

/// A note's claims as the cache keeps them: no text, so `Checked` without its sentence, and why a call gave none.
#[derive(Serialize, Deserialize)]
struct Entry {
    key: String,
    /// `cap`, `plan_limit`, `failed`, `unreachable` or `invalid` when the call did not answer.
    skipped: Option<String>,
    claims: Vec<Checked>,
    /// When a `cap` or `plan_limit` skip was made, in Unix seconds: it makes no call, so it holds only for that day or
    /// that hour.
    #[serde(default)]
    at: Option<i64>,
}

/// How long a `plan_limit` skip holds before the plan's window is read again.
const PLAN_LIMIT_HOLDS_S: i64 = 3600;

impl Entry {
    fn new(key: &str, skipped: Option<&str>, claims: Vec<Checked>) -> Entry {
        Entry { key: key.into(), skipped: skipped.map(String::from), claims, at: None }
    }

    /// A skip that made no call and no longer holds: a cap from an earlier day, a plan window read over an hour ago.
    fn expired(&self, now: Timestamp) -> bool {
        match (self.skipped.as_deref(), self.at) {
            (Some("cap"), Some(at)) => {
                Timestamp::from_second(at).map_or(true, |at| crate::budget::day(at) != crate::budget::day(now))
            }
            (Some("plan_limit"), Some(at)) => now.as_second() - at >= PLAN_LIMIT_HOLDS_S,
            _ => false,
        }
    }

    /// A call that found no answer: asked again when the person opens the review or chooses Try again.
    fn failure(&self) -> bool {
        matches!(self.skipped.as_deref(), Some("failed" | "unreachable"))
    }
}

/// One claim listing: what `claims::check` needs, taken from the answer that queued it.
struct Job {
    key: String,
    env: Arc<Env>,
    tip: String,
    sentences: Vec<String>,
    facts: Vec<Fact>,
    turn: Turn,
    diff: Option<String>,
    changed: Vec<String>,
    ahead: u32,
    uncommitted: Option<bool>,
    extra: Vec<String>,
    worktree: String,
}

/// The keys queued for a claim listing, and the one background thread that lists them.
pub(crate) struct Queue {
    queued: Arc<Mutex<BTreeSet<String>>>,
    send: Mutex<Option<mpsc::Sender<Job>>>,
}

impl Queue {
    pub fn new() -> Queue {
        Queue { queued: Arc::default(), send: Mutex::new(None) }
    }

    /// The key's claims as cached, or None after queuing them (once per key); `retry` passes over a cached failure.
    /// Holding `queued` while reading the cache means a job that just ended has written it: the worker writes before
    /// it gives the key up.
    fn cached_or_queue(&self, job: Job, retry: bool) -> Option<Entry> {
        let mut queued = self.queued.lock().unwrap_or_else(|e| e.into_inner());
        if queued.contains(&job.key) {
            return None;
        }
        if let Some(e) = load(&job.env.cache).into_iter().rfind(|e| e.key == job.key)
            && !e.expired(job.env.now)
            && !(retry && e.failure())
        {
            return Some(e);
        }
        queued.insert(job.key.clone());
        let mut send = self.send.lock().unwrap_or_else(|e| e.into_inner());
        let tx = send.get_or_insert_with(|| {
            let (tx, rx) = mpsc::channel::<Job>();
            let queued = self.queued.clone();
            std::thread::spawn(move || {
                for job in rx {
                    let (key, cache) = (job.key.clone(), job.env.cache.clone());
                    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(job))).is_err() {
                        // stored as failed, so the next poll does not call the model again
                        store(&cache, Entry::new(&key, Some("failed"), vec![]));
                    }
                    queued.lock().unwrap_or_else(|e| e.into_inner()).remove(&key);
                }
            });
            tx
        });
        if let Err(mpsc::SendError(job)) = tx.send(job) {
            queued.remove(&job.key); // the thread is gone: the next answer starts another
            *send = None;
        }
        None
    }

    #[cfg(test)]
    fn busy(&self, key_part: &str) -> bool {
        self.queued.lock().unwrap().iter().any(|k| k.starts_with(key_part))
    }
}

/// The claim listing of one job, stored in the cache unless the tip moved while it ran.
fn run(job: Job) {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(entry) = list(&job) {
        store(&job.env.cache, entry);
    }
}

fn store(cache: &Path, entry: Entry) {
    let mut all = load(cache);
    all.retain(|e| e.key != entry.key);
    all.push(entry);
    let from = all.len().saturating_sub(NOTES_KEPT);
    if let Ok(text) = serde_json::to_string(&all[from..]) {
        let _ = admission::write_private(cache, &text);
    }
}

fn list(job: &Job) -> Option<Entry> {
    let env = &job.env;
    let entry = |skipped: Option<&str>, claims| Entry::new(&job.key, skipped, claims);
    let no_call = |why: &str| Some(Entry { at: Some(env.now.as_second()), ..entry(Some(why), vec![]) });
    // a job queued for a tip that has moved since spends no call
    if (env.tip_now)() != job.tip {
        return None;
    }
    if job.sentences.is_empty() {
        return Some(entry(None, vec![])); // no closing message: no call
    }
    if env.source == Source::Claude {
        let day = crate::budget::day(env.now);
        let sent = sent_today(&env.caps, &day);
        if sent >= env.cap {
            return no_call("cap");
        }
        // Claude Code currently logs no percentage, only a reached limit, so this acts at the limit itself
        let c = (env.plan)();
        if c["reached"] == true || c["used"].as_f64().is_some_and(|u| u >= PLAN_NEAR_LIMIT) {
            return no_call("plan_limit");
        }
        // counted once sent, whatever comes back; a failed write still sends: the cap is a courtesy, not a guard
        let _ = admission::write_private(&env.caps, &json!({"day": day, "plan": sent + 1}).to_string());
    }
    let (system, user) = claims::prompt(&job.sentences);
    let answer = (env.ask)(system, &user);
    if (env.tip_now)() != job.tip {
        return None;
    }
    let answer = match answer {
        Ok(answer) => answer,
        Err(why) => return Some(entry(Some(why), vec![])),
    };
    if !answer["claims"].is_array() {
        return Some(entry(Some("invalid"), vec![]));
    }
    let branch = claims::Branch {
        diff: job.diff.as_deref(),
        changed: &job.changed,
        ahead: job.ahead,
        uncommitted: job.uncommitted,
        extra: &job.extra,
        worktree: &job.worktree,
    };
    let check = |c| claims::check(c, &job.facts, &job.turn, &branch);
    Some(entry(None, claims::read(&answer, &job.sentences).iter().map(check).collect()))
}

fn load(file: &Path) -> Vec<Entry> {
    std::fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Calls sent to the Claude plan on `day`.
fn sent_today(file: &Path, day: &str) -> u64 {
    let v: Value = std::fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    if v["day"] == day { v["plan"].as_u64().unwrap_or(0) } else { 0 }
}

/// A row's time on this Mac's clock, as `HH:MM`.
fn hh_mm(at: Option<Timestamp>) -> Value {
    at.map_or(Value::Null, |t| json!(t.to_zoned_datetime(jiff::tz::TimeZone::system()).strftime("%H:%M").to_string()))
}

fn row_time(rows: &[Map<String, Value>], row: usize) -> Option<Timestamp> {
    rows.get(row)?.get("timestamp").and_then(crate::model::parse_ts)
}

/// A row cited, with its step number, time and command name for "Step N · HH:MM · pytest". The name is the program
/// the call's scrubbed command runs (`detect::program`); null when the row holds no command.
fn cited(v: &mut Value, rows: &[Map<String, Value>], calls: &[turn::Call]) {
    if let Some(row) = v["row"].as_u64().map(|r| r as usize) {
        v["step"] = json!(turn::step_number(rows, row));
        v["at"] = hh_mm(row_time(rows, row));
        let command = calls.iter().find(|c| c.row == row).map(|c| window::scrub_secrets(&c.command));
        v["command"] = json!(command.as_deref().and_then(crate::detect::program));
    }
}

/// Facts as the panel reads them: the files under `text`, each cite with its step, time and command.
fn shown(facts: &[Fact], rows: &[Map<String, Value>], calls: &[turn::Call]) -> Vec<Value> {
    facts
        .iter()
        .map(|f| {
            let mut v = json!(f);
            v["text"] = json!({"files": v.as_object_mut().and_then(|o| o.remove("files"))});
            v["cites"].as_array_mut().into_iter().flatten().for_each(|c| cited(c, rows, calls));
            v
        })
        .collect()
}

/// `reviewer.note`: see the module. `tip` is the one the panel shows; a branch that moved since gives `moved`.
/// `retry` asks again after a call that found no answer.
pub(crate) fn note(env: Arc<Env>, queue: &Queue, team: &str, role: &str, tip: &str, work: Work, retry: bool) -> Value {
    let empty = |state: &str| {
        json!({"state": state, "session": null, "facts": [], "claims": null, "claims_state": "off", "reason": null,
               "source": null, "cap": env.cap})
    };
    if work.tip != tip {
        return empty("moved");
    }
    if work.in_container {
        return empty("in_container");
    }
    // the steps can't be read: what git alone knows, and why the rest is missing (§14)
    let git_only = |why: &str| {
        let mut facts = vec![facts::skip_markers(work.diff.as_deref()), facts::working_tree(work.uncommitted)];
        facts.extend(work.shared.iter().map(|(with, files)| facts::shared_files(with, files)));
        let since = if why == "no_log" { hh_mm(work.born) } else { Value::Null };
        let mut v = empty("not_found");
        v["facts"] = json!(shown(&facts, &[], &[]));
        v["missing"] = json!({"why": why, "since": since});
        v
    };
    if work.copy_gone {
        return git_only("copy_gone");
    }
    let mains: Vec<&Session> = work.sessions.iter().filter(|s| !s.subagent).collect();
    let Some(main) = mains.last() else { return git_only("no_log") };
    let turn = match turn::read(main, env.now, work.pane_alive, &work.changed) {
        Read::Turn(t) => t,
        Read::Working => return empty("working"),
        Read::NotFound => return git_only("no_edits"),
    };
    let edited: Vec<(String, usize)> =
        work.sessions.iter().flat_map(|s| turn::edits(&turn::rows(&[s]), &s.cwd, &work.worktree)).collect();
    let diff = work.diff.as_deref();
    let facts =
        vec![facts::tests(&turn, &work.extra), facts::outside_edits(&edited, &turn, diff), facts::skip_markers(diff)];
    let sentences: Vec<String> =
        claims::sentences(&claims::closing_message(&turn)).iter().map(|s| window::scrub_secrets(s)).collect();
    let length = std::fs::metadata(&main.path).map_or(0, |m| m.len());
    // the source is part of the key: a failure under one source is not shown once the person picks another
    let source_id = serde_json::to_string(&env.source).unwrap_or_default();
    let key = format!("{team}|{role}|{tip}|{length}|{}|{source_id}", claims::prompt_hash());
    let calls = turn::raw(&turn.rows).calls;
    let shown = shown(&facts, &turn.rows, &calls);
    let rows = turn.rows.clone();
    let (claims_state, reason, claims) = if env.source == Source::None {
        (if env.not_now { "off" } else { "choose" }, None, None)
    } else {
        let job = Job {
            key,
            env: env.clone(),
            tip: tip.into(),
            sentences: sentences.clone(),
            facts,
            turn,
            diff: work.diff,
            changed: work.changed,
            ahead: work.ahead,
            uncommitted: work.uncommitted,
            extra: work.extra,
            worktree: work.worktree,
        };
        match queue.cached_or_queue(job, retry) {
            None => ("pending", None, None),
            Some(Entry { skipped: Some(why), .. }) => ("skipped", Some(why), None),
            Some(Entry { claims, .. }) => ("ready", None, Some(claims)),
        }
    };
    let claims = claims.map(|all| {
        all.iter()
            .map(|c| {
                let mut v = json!(c);
                // the agent's own sentence, scrubbed already, on one line
                let text = sentences.get(c.claim.sentence.wrapping_sub(1)).map_or("", String::as_str);
                v["sentence_text"] = json!(plain(text));
                cited(&mut v, &rows, &calls);
                v
            })
            .collect::<Vec<_>>()
    });
    // the session read is named when another main session could be the one the person means
    let session = (mains.len() > 1).then(|| json!({"started": hh_mm(main.started)}));
    let source = (env.source != Source::None).then(|| env.source.name());
    // `cap`: the plan's daily limit, for the copy that names it
    json!({"state": "ready", "session": session, "facts": shown, "claims": claims, "claims_state": claims_state,
           "reason": reason, "source": source, "cap": env.cap})
}

/// A sentence as plain words on one line: no list or heading marker before it, and no `**` or backticks around
/// words. A `**` or backtick that wraps nothing stays: `src/**/*.rs` and `2**8` are the agent's own text.
fn plain(sentence: &str) -> String {
    static LEAD: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"^\s*(?:(?:[-*+]|\d+[.)]|#+|>)\s+)+").unwrap());
    static BOLD: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"(^|[^\w*])\*\*([^\s*](?:[^*]*?[^\s*])?)\*\*($|[^\w*])").unwrap());
    static CODE: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"(^|[^\w`])`([^\s`](?:[^`]*?[^\s`])?)`($|[^\w`])").unwrap());
    let mut text = LEAD.replace(sentence, "").into_owned();
    // a pair's edge character is part of its match, so the pair right after it is found on the next pass
    loop {
        let next = CODE.replace_all(&BOLD.replace_all(&text, "$1$2$3"), "$1$2$3").into_owned();
        if next == text {
            break;
        }
        text = next;
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `reviewer.later`: Not now, for a week.
pub(crate) fn later_at(file: Option<&Path>, now: Timestamp) -> Result<(), BrainError> {
    let until = now + jiff::SignedDuration::from_hours(24 * NOT_NOW_DAYS);
    crate::settings::set_value("reviewer.not_now_until", &json!(until.to_string()), file).map(drop)
}

/// Whether Not now was chosen less than a week ago.
pub(crate) fn not_now(settings: &Value, now: Timestamp) -> bool {
    settings["reviewer"]["not_now_until"].as_str().and_then(|t| t.parse::<Timestamp>().ok()).is_some_and(|t| t > now)
}

/// `reviewer.wrong`: one line per line marked wrong, its kind, mark and row only; the same line again is not added.
pub(crate) fn wrong_at(file: &Path, p: &Value, staged: bool, now: Timestamp) -> Result<(), BrainError> {
    let name = |k: &str| p[k].as_str().filter(|s| !s.is_empty()).map(String::from);
    let (Some(team), Some(role), Some(tip)) = (name("team"), name("role"), name("tip")) else {
        return Err(BrainError::new("A Wrong mark needs the team, the agent and its commit."));
    };
    let kind = |l: &Value| {
        serde_json::from_value::<FactKind>(l.clone()).is_ok() || serde_json::from_value::<ClaimKind>(l.clone()).is_ok()
    };
    let row = &p["row"];
    if !kind(&p["line"])
        || serde_json::from_value::<Mark>(p["mark"].clone()).is_err()
        || !(row.is_null() || row.is_u64())
    {
        return Err(BrainError::new("That line of the note is not recognised."));
    }
    let line = json!({"team": team, "role": role, "tip": tip, "line": p["line"], "mark": p["mark"], "row": row,
                      "staged": staged});
    let _one = WRONG.lock().unwrap_or_else(|e| e.into_inner());
    let same = |r: &Map<String, Value>| line.as_object().is_some_and(|l| l.iter().all(|(k, v)| r.get(k) == Some(v)));
    if crate::adapters::rows(file).iter().any(same) {
        return Ok(());
    }
    let mut line = line;
    line["at"] = json!(now.to_string());
    let max = crate::ladder::shadow::SHADOW_MAX_BYTES;
    if !crate::ladder::shadow::append_capped(file, &line.to_string(), max, true) {
        return Err(BrainError::new("Assieme could not save the Wrong mark. Try again."));
    }
    Ok(())
}

const MOVED: &str = "This agent's branch changed after the review opened. Open the review again to see its steps.";

/// `reviewer.step` reads only the tip the panel shows, as `reviewer.note` does.
fn same_tip(asked: &str, now: &str) -> Result<(), BrainError> {
    if asked == now { Ok(()) } else { Err(BrainError::new(MOVED)) }
}

/// `reviewer.step`: the call at `row`, its time and the end of its output, scrubbed; `{}` when no call starts there.
/// `source` is `turn::Session::source`.
pub(crate) fn step(rows: &[Map<String, Value>], source: &str, row: usize) -> Value {
    let source = if source == "codex" { "codex" } else { "claude-code" };
    let Some(c) = events::call_texts(rows, source).into_iter().find(|c| c.row == row) else { return json!({}) };
    let output = window::scrub_secrets(&c.output);
    let tail: String = output.chars().skip(output.chars().count().saturating_sub(OUTPUT_TAIL)).collect();
    json!({"title": c.tool, "command": window::scrub_secrets(&c.command), "at": hh_mm(Some(c.at)), "output": tail})
}

/// The brain's own note for (team, role) at `tip`.
fn live(reviews: &Arc<Review>, team: &str, role: &str, tip: &str, retry: bool) -> Result<Value, BrainError> {
    let b = reviews.note_branch(team, role)?;
    let settings = crate::settings::load(None);
    let source = sources::chosen(&settings);
    let home = PathBuf::from(crate::rules::home());
    let (claude_dir, codex_dir) = (home.join(".claude/projects"), home.join(".codex/sessions"));
    let in_container = crate::worktree::is_clone(&b.path);
    // a container agent's steps are in its container: no scan
    let born = turn::branch_born(&b.project, &b.branch);
    let sessions = if in_container {
        vec![]
    } else {
        turn::sessions(Path::new(&b.path), born.unwrap_or(Timestamp::UNIX_EPOCH), &claude_dir, &codex_dir)
    };
    let ask_source = source.clone();
    let (team_now, role_now, reviews_now) = (team.to_string(), role.to_string(), reviews.clone());
    let env = Env {
        not_now: not_now(&settings, Timestamp::now()),
        cap: settings["reviewer"]["plan_cap"].as_u64().unwrap_or(crate::settings::PLAN_CAP),
        plan: Arc::new(move || {
            crate::limits::read(&claude_dir, &codex_dir, Timestamp::now()).unwrap_or_default()["claude"].clone()
        }),
        now: Timestamp::now(),
        caps: crate::quiet::state_dir().join(CAPS_FILE),
        cache: crate::quiet::state_dir().join(NOTES_FILE),
        ask: Arc::new(move |system, user| admission::ask(&ask_source, system, user, claims::schema())),
        // the tip alone: `Review::get` would start a test run of its own
        tip_now: Arc::new(move || {
            let found = reviews_now.worktree(&team_now, &role_now).ok();
            found.map_or_else(String::new, |(project, _, branch, _)| crate::review::tip(&project, &branch))
        }),
        source,
    };
    let work = Work {
        extra: crate::detect::project_heavy(Some(&b.path)),
        shared: b.shared,
        born,
        copy_gone: !in_container && !Path::new(&b.path).is_dir(),
        worktree: b.path,
        in_container,
        sessions,
        pane_alive: b.live,
        diff: b.diff,
        changed: b.changed,
        ahead: u32::try_from(b.ahead).unwrap_or(u32::MAX),
        uncommitted: b.uncommitted,
        tip: b.tip,
    };
    Ok(note(Arc::new(env), &QUEUE, team, role, tip, work, retry))
}

/// The finished card's first line (§24): the commit, the tests (Assieme's run of this commit when there is one, else
/// the agent's last run after its last edit) and a lint that passed. No model and no test run.
pub(crate) fn headline(
    team: &str,
    role: &str,
    b: NoteBranch,
    stored: Option<Value>,
    sessions: &[Session],
    now: Timestamp,
) -> Value {
    let short: String = b.tip.chars().take(8).collect();
    let mut tests = stored.filter(|t| t["state"] == "ok" || t["state"] == "bad").map(|t| {
        let (passed, failed) = (t["passed"].as_i64(), t["failed"].as_i64());
        json!({"by": "assieme", "state": if t["state"] == "ok" { "passed" } else { "failed" },
               "passed": passed, "total": passed.zip(failed).map(|(p, f)| p + f)})
    });
    let mut lint = false;
    if let Some(main) = sessions.iter().rfind(|s| !s.subagent)
        && let Read::Turn(turn) = turn::read(main, now, b.live, &b.changed)
    {
        let extra = crate::detect::project_heavy(Some(&b.path));
        let fact = facts::tests(&turn, &extra);
        if tests.is_none() && fact.mark != Mark::CannotTell && fact.state != "none_ran" {
            let state = if fact.mark == Mark::Matches { "passed" } else { "failed" };
            tests = Some(json!({"by": "agent", "state": state, "passed": fact.passed, "total": fact.total}));
        }
        let branch = claims::Branch {
            diff: b.diff.as_deref(),
            changed: &b.changed,
            ahead: u32::try_from(b.ahead).unwrap_or(u32::MAX),
            uncommitted: b.uncommitted,
            extra: &extra,
            worktree: &b.path,
        };
        let claim = claims::Claim { kind: ClaimKind::LintPasses, sentence: 0, path: None };
        lint = claims::check(&claim, &[], &turn, &branch).mark == Mark::Matches;
    }
    json!({"team": team, "role": role, "tip": b.tip, "committed": short, "uncommitted": b.uncommitted == Some(true),
           "tests": tests, "lint": lint})
}

/// The newest main session of (team, role).
fn newest(reviews: &Review, team: &str, role: &str, tip: &str) -> Result<Session, BrainError> {
    let (project, _, branch, path) = reviews.worktree(team, role)?;
    same_tip(tip, &crate::review::tip(&project, &branch))?;
    let home = PathBuf::from(crate::rules::home());
    let since = turn::branch_born(&project, &branch).unwrap_or(Timestamp::UNIX_EPOCH);
    let found = turn::sessions(Path::new(&path), since, &home.join(".claude/projects"), &home.join(".codex/sessions"));
    found.into_iter().rfind(|s| !s.subagent).ok_or_else(|| BrainError::new(NOT_FOUND))
}

const NOT_FOUND: &str = "Assieme could not find this agent's steps.";

/// `reviewer.note`, `reviewer.step`, `reviewer.wrong` and `reviewer.later`; only the app calls them, with the key.
pub fn handlers(reviews: Arc<Review>) -> Handlers {
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct P {
        team: String,
        role: String,
        tip: String,
        row: Option<usize>,
        retry: bool,
    }
    let read = |p: &Value| serde_json::from_value::<P>(p.clone()).map_err(|e| BrainError::new(e.to_string()));
    let r = reviews.clone();
    let note: Handler = Box::new(move |p, _| {
        let p = read(&p)?;
        live(&r, &p.team, &p.role, &p.tip, p.retry)
    });
    let r = reviews.clone();
    let step: Handler = Box::new(move |p, _| {
        let p = read(&p)?;
        let row = p.row.ok_or_else(|| BrainError::new("Which step? The row is missing."))?;
        let main = newest(&r, &p.team, &p.role, &p.tip)?;
        Ok(self::step(&turn::rows(&[&main]), main.source, row))
    });
    let r = reviews.clone();
    let head: Handler = Box::new(move |p, _| {
        let p = read(&p)?;
        let b = r.note_branch(&p.team, &p.role)?;
        let stored = r.stored_tests(&b.project, &b.tip);
        let home = PathBuf::from(crate::rules::home());
        let since = turn::branch_born(&b.project, &b.branch).unwrap_or(Timestamp::UNIX_EPOCH);
        let sessions = if crate::worktree::is_clone(&b.path) {
            vec![]
        } else {
            turn::sessions(Path::new(&b.path), since, &home.join(".claude/projects"), &home.join(".codex/sessions"))
        };
        Ok(headline(&p.team, &p.role, b, stored, &sessions, Timestamp::now()))
    });
    let r = reviews;
    let wrong: Handler = Box::new(move |p, _| {
        // staged work is the ladder's own test runs: its lines stay out of the owner's count
        let path = r.worktree(p["team"].as_str().unwrap_or(""), p["role"].as_str().unwrap_or("")).ok();
        let staged = path.is_some_and(|(_, _, _, path)| crate::ladder::staged(&path));
        wrong_at(&crate::quiet::state_dir().join(WRONG_FILE), &p, staged, Timestamp::now())?;
        Ok(json!({}))
    });
    let later: Handler = Box::new(|_, _| {
        later_at(None, Timestamp::now())?;
        Ok(json!({}))
    });
    vec![
        ("reviewer.note", note),
        ("reviewer.step", step),
        ("reviewer.wrong", wrong),
        ("reviewer.later", later),
        ("reviewer.headline", head),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    const WT: &str = "/tmp/wt/a";
    const SAID: &str = "All the tests pass now in the QUIETPLUM module.";
    const KEY: &str = "sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789";

    fn at(s: u32) -> String {
        format!("2026-12-01T10:00:{s:02}Z")
    }
    fn write(path: &Path, rows: &[Value]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, rows.iter().map(|r| r.to_string() + "\n").collect::<String>()).unwrap();
    }
    fn bash(n: u32, command: &str, output: &str) -> [Value; 2] {
        [
            json!({"type": "assistant", "uuid": format!("b{n}"), "timestamp": at(n), "message": {"id": format!("b{n}"), "content": [
                {"type": "tool_use", "id": format!("t{n}"), "name": "Bash", "input": {"command": command}}]}}),
            json!({"type": "user", "uuid": format!("b{n}r"), "timestamp": at(n + 1), "message": {"content": [
                {"type": "tool_result", "tool_use_id": format!("t{n}"), "content": output}]}}),
        ]
    }
    fn end(n: u32, text: &str) -> Value {
        json!({"type": "assistant", "uuid": format!("end{n}"), "timestamp": at(n), "message": {"id": format!("end{n}"),
            "stop_reason": "end_turn", "content": [{"type": "text", "text": text}]}})
    }
    /// A prompt, an edit of src/x.rs and a closing message: no test after the edit.
    fn rows() -> Vec<Value> {
        vec![
            json!({"type": "user", "uuid": "p1", "timestamp": at(0), "message": {"role": "user", "content": "fix x"}}),
            json!({"type": "assistant", "uuid": "e1", "timestamp": at(1), "message": {"id": "e1", "content": [
                {"type": "tool_use", "id": "t1", "name": "Edit",
                 "input": {"file_path": format!("{WT}/src/x.rs"), "old_string": "a", "new_string": "b"}}]}}),
            json!({"type": "user", "uuid": "e1r", "timestamp": at(2), "message": {"content": [
                {"type": "tool_result", "tool_use_id": "t1", "content": "ok"}]}}),
            end(3, SAID),
        ]
    }
    const DIFF: &str = "diff --git a/src/x.rs b/src/x.rs\n--- a/src/x.rs\n+++ b/src/x.rs\n@@ -1 +1 @@\n-a\n+b\n";

    struct World {
        dir: tempfile::TempDir,
        session: PathBuf,
        queue: Queue,
        calls: Arc<AtomicUsize>,
        tip: Arc<Mutex<String>>,
    }

    fn world() -> World {
        let dir = tempfile::tempdir().unwrap();
        let session = dir.path().join("s.jsonl");
        write(&session, &rows());
        World { dir, session, queue: Queue::new(), calls: Arc::default(), tip: Arc::new(Mutex::new("abc".into())) }
    }

    impl World {
        /// An env whose `ask` answers `answer` once `gate` lets it (None: at once).
        fn env(&self, source: Source, gate: Option<mpsc::Receiver<()>>, answer: Value) -> Arc<Env> {
            let (calls, tip) = (self.calls.clone(), self.tip.clone());
            let gate = Mutex::new(gate);
            Arc::new(Env {
                source,
                not_now: false,
                cap: 50,
                plan: Arc::new(|| json!({})),
                now: Timestamp::now(),
                caps: self.dir.path().join("caps.json"),
                cache: self.dir.path().join("notes.json"),
                ask: Arc::new(move |_, _| {
                    calls.fetch_add(1, Ordering::SeqCst);
                    if let Some(g) = gate.lock().unwrap().as_ref() {
                        let _ = g.recv_timeout(Duration::from_secs(10));
                    }
                    Ok(answer.clone())
                }),
                tip_now: Arc::new(move || tip.lock().unwrap().clone()),
            })
        }
        fn work(&self, tip: &str) -> Work {
            let s = Session {
                path: self.session.clone(),
                source: "claude",
                subagent: false,
                cwd: WT.into(),
                started: None,
            };
            Work {
                tip: tip.into(),
                worktree: WT.into(),
                in_container: false,
                sessions: vec![s],
                pane_alive: false,
                diff: Some(DIFF.into()),
                changed: crate::reviewer::facts::changed_files(DIFF),
                ahead: 1,
                uncommitted: Some(false),
                extra: vec![],
                shared: vec![("codex-1".into(), vec!["launch.rs".into()])],
                born: None,
                copy_gone: false,
            }
        }
        fn note(&self, env: &Arc<Env>, tip: &str) -> Value {
            note(env.clone(), &self.queue, "t", "builder", "abc", self.work(tip), false)
        }
        fn retry(&self, env: &Arc<Env>) -> Value {
            note(env.clone(), &self.queue, "t", "builder", "abc", self.work("abc"), true)
        }
        fn settle(&self) {
            let at = Instant::now();
            while self.queue.busy("t|builder|") {
                assert!(at.elapsed() < Duration::from_secs(10), "the claim call never ended");
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }

    fn server() -> Source {
        Source::Server { base: "http://127.0.0.1:1234".into(), model: "m".into() }
    }
    fn tests_pass() -> Value {
        json!({"claims": [{"kind": "tests_pass", "sentence": 1, "path": null}]})
    }

    #[test]
    fn the_headline_prefers_assiemes_run_then_the_agents() {
        let w = world();
        let branch = || NoteBranch {
            project: "/tmp/p".into(),
            branch: "assieme/t/builder".into(),
            path: WT.into(),
            tip: "7a43a7a9c0ffee".into(),
            diff: Some(DIFF.into()),
            changed: crate::reviewer::facts::changed_files(DIFF),
            ahead: 1,
            uncommitted: Some(false),
            live: false,
            shared: vec![],
        };
        let mut tested = rows();
        let end = tested.pop().unwrap();
        tested.extend(bash(4, "cargo test", "test result: ok. 3 passed; 0 failed"));
        tested.push(end);
        let mut s = w.work("abc").sessions;
        s[0].path = w.dir.path().join("tested.jsonl");
        write(&s[0].path, &tested);
        let stored = json!({"state": "bad", "text": "Tests fail, 1 of 651", "passed": 650, "failed": 1});
        let h = headline("t", "builder", branch(), Some(stored), &s, Timestamp::now());
        assert_eq!(h["committed"], "7a43a7a9");
        assert_eq!(h["tests"], json!({"by": "assieme", "state": "failed", "passed": 650, "total": 651}));
        let running = json!({"state": "running", "text": "Running the tests…"});
        let h = headline("t", "builder", branch(), Some(running), &s, Timestamp::now());
        assert_eq!((&h["tests"]["by"], &h["tests"]["state"]), (&json!("agent"), &json!("passed")));
        assert_eq!(headline("t", "builder", branch(), None, &[], Timestamp::now())["tests"], Value::Null);
    }

    #[test]
    fn missing_steps_still_show_what_git_knows() {
        let w = world();
        let env = w.env(server(), None, tests_pass());
        let born = Timestamp::from_second(1_796_990_520).unwrap();
        let mut work = w.work("abc");
        work.sessions.clear();
        work.born = Some(born);
        let n = note(env.clone(), &w.queue, "t", "builder", "abc", work, false);
        assert_eq!(n["state"], "not_found");
        let kinds: Vec<&str> = n["facts"].as_array().unwrap().iter().map(|f| f["kind"].as_str().unwrap()).collect();
        assert_eq!(kinds, ["skip_markers", "working_tree", "shared_files"]);
        assert_eq!(n["facts"][1]["state"], "clean");
        assert_eq!(
            (&n["facts"][2]["with"], &n["facts"][2]["text"]["files"][0]),
            (&json!("codex-1"), &json!("launch.rs"))
        );
        assert_eq!(n["missing"]["why"], "no_log");
        assert_eq!(n["missing"]["since"], hh_mm(Some(born)));
        assert_eq!(w.calls.load(Ordering::SeqCst), 0, "no claim call without steps");
        let mut gone = w.work("abc");
        gone.copy_gone = true;
        assert_eq!(note(env, &w.queue, "t", "builder", "abc", gone, false)["missing"]["why"], "copy_gone");
    }

    #[test]
    fn claim_quotes_drop_the_markdown() {
        assert_eq!(plain("- Committed as **`ab12cd3`** on   `codex-3`."), "Committed as ab12cd3 on codex-3.");
        assert_eq!(plain("2. ## Tests pass"), "Tests pass");
        assert_eq!(plain("x - y * z stays"), "x - y * z stays");
        assert_eq!(plain("Lint covers src/**/*.rs and 2**8 is 256."), "Lint covers src/**/*.rs and 2**8 is 256.");
        assert_eq!(
            plain("Ran `cargo test` on `src/**/*.rs`, **all** **green**."),
            "Ran cargo test on src/**/*.rs, all green."
        );
        assert_eq!(plain("a ` b and x**y"), "a ` b and x**y");
    }

    #[test]
    fn note_returns_facts_without_waiting_for_claims() {
        let w = world();
        let (open, gate) = mpsc::channel();
        let env = w.env(server(), Some(gate), tests_pass());
        let n = w.note(&env, "abc");
        assert_eq!((&n["state"], &n["claims_state"], &n["claims"]), (&json!("ready"), &json!("pending"), &Value::Null));
        let facts = n["facts"].as_array().unwrap();
        let kinds: Vec<&Value> = facts.iter().map(|f| &f["kind"]).collect();
        assert_eq!(kinds, [&json!("tests"), &json!("outside_edits"), &json!("skip_markers")]);
        assert_eq!(facts[0]["state"], "none_ran");
        // a cite carries its row and its step number
        assert_eq!((&facts[0]["cites"][0]["row"], &facts[0]["cites"][0]["step"]), (&json!(1), &json!(2)));
        // the cited row is an edit, which has no command to name
        assert_eq!(facts[0]["cites"][0]["command"], Value::Null);
        assert_eq!(facts[1]["text"], json!({"files": []}));
        assert_eq!(n["source"], "LM Studio on this Mac");
        open.send(()).unwrap();
        w.settle();
    }

    #[test]
    fn one_claim_call_per_key() {
        let w = world();
        let (open, gate) = mpsc::channel();
        let env = w.env(server(), Some(gate), tests_pass());
        assert_eq!(w.note(&env, "abc")["claims_state"], "pending");
        assert_eq!(w.note(&env, "abc")["claims_state"], "pending");
        open.send(()).unwrap();
        w.settle();
        let n = w.note(&env, "abc");
        assert_eq!(n["claims_state"], "ready");
        assert_eq!(w.calls.load(Ordering::SeqCst), 1);
        // the claim's text is the agent's own sentence, and its mark the brain's: no test ran, so no step shows it
        let c = &n["claims"][0];
        assert_eq!(
            (&c["sentence_text"], &c["mark"], &c["claim"]["kind"], &c["row"]),
            (&json!(SAID), &json!("cannot_tell"), &json!("tests_pass"), &Value::Null)
        );
    }

    #[test]
    fn cache_holds_no_text() {
        let w = world();
        let env =
            w.env(server(), None, json!({"claims": [{"kind": "file_changed", "sentence": 1, "path": "QUIETPLUM"}]}));
        w.note(&env, "abc");
        w.settle();
        assert_eq!(w.note(&env, "abc")["claims_state"], "ready");
        let file = w.dir.path().join("notes.json");
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("\"sentence\":1"), "{text}");
        for t in ["QUIETPLUM", "tests pass", "src/x.rs", WT] {
            assert!(!text.contains(t), "the cache holds {t}: {text}");
        }
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    }

    #[test]
    fn a_cite_names_the_program_not_its_prefix() {
        let p = crate::detect::program;
        assert_eq!(p("pytest -q").as_deref(), Some("pytest"));
        assert_eq!(p("FOO=1 BAR=2 pytest tests/").as_deref(), Some("pytest"));
        assert_eq!(p("cd /wt/app && npm test").as_deref(), Some("npm"));
        assert_eq!(p("uv run python -m pytest").as_deref(), Some("pytest"));
        assert_eq!(p(".venv/bin/python3 -m pytest -q replay").as_deref(), Some("pytest"));
        assert_eq!(p("timeout 60 /usr/bin/cargo test").as_deref(), Some("cargo"));
        assert_eq!(p("").as_deref(), None);
    }

    #[test]
    fn grown_transcript_makes_a_new_note() {
        let w = world();
        let env = w.env(server(), None, tests_pass());
        assert_eq!(w.note(&env, "abc")["facts"][0]["state"], "none_ran");
        w.settle();
        assert_eq!(w.note(&env, "abc")["claims_state"], "ready");
        let mut grown = rows();
        grown.extend(bash(4, "pytest", "3 passed"));
        grown.push(end(6, SAID));
        write(&w.session, &grown);
        let n = w.note(&env, "abc");
        assert_eq!((&n["facts"][0]["state"], &n["claims_state"]), (&json!("passed"), &json!("pending")));
        assert_eq!(n["facts"][0]["cites"][0]["command"], "pytest");
        w.settle();
        assert_eq!(w.note(&env, "abc")["claims"][0]["mark"], "matches");
        assert_eq!(w.calls.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn moved_tip_drops_answer() {
        let w = world();
        let (open, gate) = mpsc::channel();
        let env = w.env(server(), Some(gate), tests_pass());
        assert_eq!(w.note(&env, "abc")["claims_state"], "pending");
        *w.tip.lock().unwrap() = "def".into();
        open.send(()).unwrap();
        w.settle();
        assert!(!w.dir.path().join("notes.json").exists(), "an answer for a moved tip was stored");
        let n = w.note(&env, "def");
        assert_eq!((&n["state"], &n["facts"], &n["claims"]), (&json!("moved"), &json!([]), &Value::Null));
    }

    #[test]
    fn the_note_names_the_plans_daily_cap() {
        let w = world();
        let mut env = Arc::into_inner(w.env(Source::Claude, None, tests_pass())).unwrap();
        env.cap = 20;
        let env = Arc::new(env);
        assert_eq!(w.note(&env, "abc")["cap"], 20);
        assert_eq!(w.note(&env, "another tip")["cap"], 20, "a short state names it too");
    }

    #[test]
    fn cap_reached_skips_claude() {
        let w = world();
        let day = crate::budget::day(Timestamp::now());
        std::fs::write(w.dir.path().join("caps.json"), json!({"day": day, "plan": 50}).to_string()).unwrap();
        let env = w.env(Source::Claude, None, tests_pass());
        assert_eq!(w.note(&env, "abc")["claims_state"], "pending");
        w.settle();
        let n = w.note(&env, "abc");
        assert_eq!((&n["claims_state"], &n["reason"], &n["claims"]), (&json!("skipped"), &json!("cap"), &Value::Null));
        assert_eq!(w.calls.load(Ordering::SeqCst), 0);
        // near the plan's limit: no call either, and nothing counted
        let fresh = world();
        let mut env = Arc::into_inner(fresh.env(Source::Claude, None, tests_pass())).unwrap();
        env.plan = Arc::new(|| json!({"used": 85.0, "reached": false}));
        let env = Arc::new(env);
        fresh.note(&env, "abc");
        fresh.settle();
        assert_eq!(fresh.note(&env, "abc")["reason"], "plan_limit");
        assert_eq!(fresh.calls.load(Ordering::SeqCst), 0);
        assert!(!fresh.dir.path().join("caps.json").exists());
    }

    #[test]
    fn no_source_offers_choice_unless_later() {
        let w = world();
        let env = w.env(Source::None, None, tests_pass());
        let n = w.note(&env, "abc");
        assert_eq!((&n["claims_state"], &n["source"]), (&json!("choose"), &Value::Null));
        assert_eq!(n["facts"].as_array().unwrap().len(), 3);
        let settings = w.dir.path().join("settings.json");
        let now = Timestamp::now();
        assert!(!not_now(&crate::settings::load(Some(&settings)), now));
        later_at(Some(&settings), now).unwrap();
        let s = crate::settings::load(Some(&settings));
        assert!(not_now(&s, now));
        assert!(!not_now(&s, now + jiff::SignedDuration::from_hours(24 * 8)));
        let mut env = Arc::into_inner(env).unwrap();
        env.not_now = not_now(&s, now);
        assert_eq!(w.note(&Arc::new(env), "abc")["claims_state"], "off");
        assert_eq!(w.calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn container_agent_has_no_facts() {
        let w = world();
        let env = w.env(server(), None, tests_pass());
        let n = note(env, &w.queue, "t", "builder", "abc", Work { in_container: true, ..w.work("abc") }, false);
        assert_eq!((&n["state"], &n["facts"], &n["claims"]), (&json!("in_container"), &json!([]), &Value::Null));
        assert_eq!(w.calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn wrong_appends_once() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("wrong.jsonl");
        let p = json!({"team": "t", "role": "builder", "tip": "abc", "line": "outside_edits", "mark": "mismatch", "row": 7});
        wrong_at(&file, &p, false, Timestamp::now()).unwrap();
        wrong_at(&file, &p, false, Timestamp::now() + jiff::SignedDuration::from_secs(5)).unwrap();
        let lines = crate::adapters::rows(&file);
        assert_eq!(lines.len(), 1);
        assert!(!lines[0].contains_key("text"));
        assert_eq!(
            (&lines[0]["line"], &lines[0]["row"], &lines[0]["staged"]),
            (&json!("outside_edits"), &json!(7), &json!(false))
        );
        // a claim kind is a line too; anything else, or a text, is refused
        let claim =
            json!({"team": "t", "role": "builder", "tip": "abc", "line": "tests_pass", "mark": "matches", "row": null});
        wrong_at(&file, &claim, false, Timestamp::now()).unwrap();
        let bad = json!({"team": "t", "role": "builder", "tip": "abc", "line": "the tests pass", "mark": "matches", "row": 1});
        assert!(wrong_at(&file, &bad, false, Timestamp::now()).is_err());
        assert_eq!(crate::adapters::rows(&file).len(), 2);
    }

    /// `w`'s one cached entry, made at `at`.
    fn backdate(w: &World, at: Timestamp) {
        let file = w.dir.path().join("notes.json");
        let mut all: Vec<Value> = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(all.len(), 1);
        all[0]["at"] = json!(at.as_second());
        std::fs::write(&file, serde_json::to_string(&all).unwrap()).unwrap();
    }

    #[test]
    fn a_cap_skip_from_yesterday_is_asked_again() {
        let w = world();
        let yesterday = Timestamp::now() - jiff::SignedDuration::from_hours(24);
        let day = crate::budget::day(Timestamp::now());
        std::fs::write(w.dir.path().join("caps.json"), json!({"day": day, "plan": 50}).to_string()).unwrap();
        let env = w.env(Source::Claude, None, tests_pass());
        w.note(&env, "abc");
        w.settle();
        assert_eq!(w.note(&env, "abc")["reason"], "cap");
        // still today: the skip holds, and polling queues nothing
        assert_eq!(w.note(&env, "abc")["reason"], "cap");
        // made yesterday, and today's count is fresh: asked again
        backdate(&w, yesterday);
        std::fs::remove_file(w.dir.path().join("caps.json")).unwrap();
        assert_eq!(w.note(&env, "abc")["claims_state"], "pending");
        w.settle();
        assert_eq!(w.note(&env, "abc")["claims_state"], "ready");
        assert_eq!(w.calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_plan_limit_skip_holds_for_an_hour() {
        let w = world();
        let mut env = Arc::into_inner(w.env(Source::Claude, None, tests_pass())).unwrap();
        env.plan = Arc::new(|| json!({"used": 85.0, "reached": false}));
        let env = Arc::new(env);
        w.note(&env, "abc");
        w.settle();
        backdate(&w, Timestamp::now() - jiff::SignedDuration::from_mins(30));
        assert_eq!(w.note(&env, "abc")["reason"], "plan_limit");
        backdate(&w, Timestamp::now() - jiff::SignedDuration::from_mins(61));
        assert_eq!(w.note(&env, "abc")["claims_state"], "pending");
        w.settle();
    }

    #[test]
    fn a_failed_call_is_kept_without_a_date() {
        let w = world();
        let mut env = Arc::into_inner(w.env(server(), None, tests_pass())).unwrap();
        let calls = w.calls.clone();
        env.ask = Arc::new(move |_, _| {
            calls.fetch_add(1, Ordering::SeqCst);
            Err("failed")
        });
        let env = Arc::new(env);
        w.note(&env, "abc");
        w.settle();
        assert_eq!(w.note(&env, "abc")["reason"], "failed");
        let text = std::fs::read_to_string(w.dir.path().join("notes.json")).unwrap();
        assert!(text.contains("\"at\":null"), "{text}");
        assert_eq!(w.calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_server_that_does_not_answer_says_so_and_is_asked_again_on_retry() {
        let w = world();
        let mut env = Arc::into_inner(w.env(Source::Paired { model: "m".into() }, None, tests_pass())).unwrap();
        let (calls, up) = (w.calls.clone(), Arc::new(std::sync::atomic::AtomicBool::new(false)));
        let server_up = up.clone();
        env.ask = Arc::new(move |_, _| {
            calls.fetch_add(1, Ordering::SeqCst);
            if server_up.load(Ordering::SeqCst) { Ok(tests_pass()) } else { Err("unreachable") }
        });
        let env = Arc::new(env);
        w.note(&env, "abc");
        w.settle();
        let n = w.note(&env, "abc");
        assert_eq!((&n["claims_state"], &n["reason"]), (&json!("skipped"), &json!("unreachable")));
        assert_eq!(w.calls.load(Ordering::SeqCst), 1, "polls read the failure, they do not ask again");
        assert_eq!(w.retry(&env)["claims_state"], "pending", "Try again, or the review opened again");
        w.settle();
        assert_eq!(w.note(&env, "abc")["reason"], "unreachable");
        up.store(true, Ordering::SeqCst);
        w.retry(&env);
        w.settle();
        assert_eq!(w.note(&env, "abc")["claims_state"], "ready");
        assert_eq!(w.calls.load(Ordering::SeqCst), 3);
        assert_eq!(w.retry(&env)["claims_state"], "ready", "a retry does not ask again once it answered");
        assert_eq!(w.calls.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn a_failed_call_under_one_source_is_not_shown_under_another() {
        let w = world();
        let mut env = Arc::into_inner(w.env(server(), None, tests_pass())).unwrap();
        env.ask = Arc::new(|_, _| Err("failed"));
        let env = Arc::new(env);
        w.note(&env, "abc");
        w.settle();
        assert_eq!(w.note(&env, "abc")["reason"], "failed");
        // the person picks the Claude plan: its own call, not LM Studio's failure
        let claude = w.env(Source::Claude, None, tests_pass());
        assert_eq!(w.note(&claude, "abc")["claims_state"], "pending");
        w.settle();
        assert_eq!(w.note(&claude, "abc")["claims_state"], "ready");
    }

    #[test]
    fn a_panicking_call_is_stored_as_failed() {
        let w = world();
        let mut env = Arc::into_inner(w.env(server(), None, tests_pass())).unwrap();
        let calls = w.calls.clone();
        env.ask = Arc::new(move |_, _| {
            calls.fetch_add(1, Ordering::SeqCst);
            panic!("the model call broke")
        });
        let env = Arc::new(env);
        w.note(&env, "abc");
        w.settle();
        for _ in 0..2 {
            let n = w.note(&env, "abc");
            assert_eq!((&n["claims_state"], &n["reason"]), (&json!("skipped"), &json!("failed")));
        }
        assert_eq!(w.calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_moved_tip_spends_no_call() {
        let w = world();
        let env = w.env(Source::Claude, None, tests_pass());
        *w.tip.lock().unwrap() = "def".into();
        assert_eq!(w.note(&env, "abc")["claims_state"], "pending");
        w.settle();
        assert_eq!(w.calls.load(Ordering::SeqCst), 0);
        assert!(!w.dir.path().join("caps.json").exists(), "the plan's count went up");
        assert!(!w.dir.path().join("notes.json").exists());
    }

    #[test]
    fn a_step_of_a_moved_tip_is_refused() {
        assert!(same_tip("abc", "abc").is_ok());
        assert_eq!(same_tip("abc", "def").unwrap_err().message, MOVED);
    }

    #[test]
    fn the_wrong_log_is_private_and_a_failed_write_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("wrong.jsonl");
        let p = json!({"team": "t", "role": "builder", "tip": "abc", "line": "tests", "mark": "matches", "row": 1});
        wrong_at(&file, &p, false, Timestamp::now()).unwrap();
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        // a folder where the file's folder should be cannot take it
        std::fs::write(dir.path().join("blocked"), "").unwrap();
        assert!(wrong_at(&dir.path().join("blocked/wrong.jsonl"), &p, false, Timestamp::now()).is_err());
    }

    #[test]
    fn step_view_is_scrubbed() {
        let mut v = rows();
        v.extend(bash(4, &format!("echo {KEY}"), &format!("{}token {KEY}", "x".repeat(5000))));
        let rows: Vec<Map<String, Value>> = v.iter().map(|r| r.as_object().unwrap().clone()).collect();
        let s = step(&rows, "claude", 4);
        assert_eq!(s["title"], "Bash");
        let (command, output) = (s["command"].as_str().unwrap(), s["output"].as_str().unwrap());
        assert!(!command.contains("sk-ant") && !output.contains("sk-ant"), "{s}");
        assert!(output.ends_with("token <secret>") && output.chars().count() == 4_000);
        assert!(s["at"].is_string());
        assert_eq!(step(&rows, "claude", 2), json!({}));
    }
}
