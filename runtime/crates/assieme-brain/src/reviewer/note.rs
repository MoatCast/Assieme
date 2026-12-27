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
use crate::server::{Handler, typed};
use crate::util::lock;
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
    /// The lines marked wrong (`wrong_at`).
    pub wrong: PathBuf,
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
        let mut queued = lock(&self.queued);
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
        let mut send = lock(&self.send);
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
                    lock(&queued).remove(&key);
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
    let _one = lock(&ONE);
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
        sentences: &job.sentences,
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
/// the call's scrubbed command runs (`crate::shell::program`); null when the row holds no command.
fn cited(v: &mut Value, rows: &[Map<String, Value>], calls: &[turn::Call]) {
    if let Some(row) = v["row"].as_u64().map(|r| r as usize) {
        v["step"] = json!(turn::step_number(rows, row));
        v["at"] = hh_mm(row_time(rows, row));
        let command = calls.iter().find(|c| c.row == row).map(|c| window::scrub_secrets(&c.command));
        v["command"] = json!(command.as_deref().and_then(crate::shell::program));
    }
}

/// Facts as the panel reads them: the files under `text`, each cite with its step, time and command, and whether the
/// person marked it wrong (by its first cite's row, as the app sends it).
fn shown(facts: &[Fact], rows: &[Map<String, Value>], calls: &[turn::Call], marked: &Marked) -> Vec<Value> {
    facts
        .iter()
        .map(|f| {
            let mut v = json!(f);
            v["text"] = json!({"files": v.as_object_mut().and_then(|o| o.remove("files"))});
            v["cites"].as_array_mut().into_iter().flatten().for_each(|c| cited(c, rows, calls));
            v["wrong"] = json!(marked.has(&v["kind"], &v["mark"], &v["cites"][0]["row"]));
            v
        })
        .collect()
}

/// `reviewer.note`: see the module. `tip` is the one the panel shows; a branch that moved since gives `moved`.
/// `retry` asks again after a call that found no answer.
pub(crate) fn note(env: Arc<Env>, queue: &Queue, team: &str, role: &str, tip: &str, work: Work, retry: bool) -> Value {
    let empty = |state: &str| {
        json!({"state": state, "session": null, "facts": [], "claims": null, "claims_state": "off", "reason": null,
               "source": null, "cap": env.cap, "message": null})
    };
    let marked = Marked::read(&env.wrong, team, role, tip);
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
        v["facts"] = json!(shown(&facts, &[], &[], &marked));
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
    let (mut edited, mut elsewhere) = (vec![], vec![]);
    for s in &work.sessions {
        let rows = turn::rows(&[s]);
        edited.extend(turn::edits(&rows, &s.cwd, &work.worktree));
        // the newest session's shell steps are in `turn`
        if s.path != main.path {
            let calls = turn::raw(&rows).calls;
            let shell = |f: &&String| calls.iter().any(|c| c.change.is_none() && turn::shell_edit(&c.command, f));
            elsewhere.extend(work.changed.iter().filter(shell).cloned());
        }
    }
    let diff = work.diff.as_deref();
    let facts = vec![
        facts::tests(&turn, &work.extra),
        facts::outside_edits(&edited, &turn, diff, &elsewhere),
        facts::skip_markers(diff),
    ];
    let (message, said) = claims::closing_message(&turn).unzip();
    let sentences: Vec<String> =
        claims::sentences(&said.unwrap_or_default()).iter().map(|s| window::scrub_secrets(s)).collect();
    let length = std::fs::metadata(&main.path).map_or(0, |m| m.len());
    // the source is part of the key: a failure under one source is not shown once the person picks another
    let source_id = serde_json::to_string(&env.source).unwrap_or_default();
    let key = format!("{team}|{role}|{tip}|{length}|{}|{source_id}", claims::prompt_hash());
    let calls = turn::raw(&turn.rows).calls;
    let shown = shown(&facts, &turn.rows, &calls, &marked);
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
                v["wrong"] = json!(marked.has(&v["claim"]["kind"], &v["mark"], &v["row"]));
                v
            })
            .collect::<Vec<_>>()
    });
    let message = message.map(|row| json!({"row": row, "at": hh_mm(row_time(&rows, row))}));
    // the session read is named when another main session could be the one the person means
    let session = (mains.len() > 1).then(|| json!({"started": hh_mm(main.started)}));
    let source = (env.source != Source::None).then(|| env.source.name());
    // `cap`: the plan's daily limit, for the copy that names it
    json!({"state": "ready", "session": session, "facts": shown, "claims": claims, "claims_state": claims_state,
           "reason": reason, "source": source, "cap": env.cap, "message": message})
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

/// The Wrong log's lines about one version of an agent's work, oldest first.
struct Marked(Vec<Map<String, Value>>);

impl Marked {
    fn read(file: &Path, team: &str, role: &str, tip: &str) -> Marked {
        let mut lines = crate::adapters::rows(file);
        lines.retain(|l| {
            [("team", team), ("role", role), ("tip", tip)].iter().all(|(k, v)| l.get(*k) == Some(&json!(v)))
        });
        Marked(lines)
    }

    /// The last line about it says: marked wrong, or taken back.
    fn has(&self, line: &Value, mark: &Value, row: &Value) -> bool {
        let about = |l: &&Map<String, Value>| {
            [("line", line), ("mark", mark), ("row", row)].iter().all(|(k, v)| l.get(*k) == Some(*v))
        };
        self.0.iter().rfind(about).is_some_and(|l| l.get("undone") != Some(&json!(true)))
    }
}

/// `reviewer.wrong`: one line per line marked wrong, its kind, mark and row only; the same line again is not added.
/// With `undo` the mark is taken back: the same line, with `undone`.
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
    let undo = p["undo"] == true;
    let _one = lock(&WRONG);
    if Marked::read(file, &team, &role, &tip).has(&p["line"], &p["mark"], row) != undo {
        return Ok(());
    }
    let mut line = json!({"team": team, "role": role, "tip": tip, "line": p["line"], "mark": p["mark"], "row": row,
                          "staged": staged, "at": now.to_string()});
    if undo {
        line["undone"] = json!(true);
    }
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

/// `reviewer.step`: the call at `row`, its time and the end of its output, scrubbed; for a row where the agent only
/// says a text, that text whole; `{}` for any other. `source` is `turn::Session::source`.
pub(crate) fn step(rows: &[Map<String, Value>], source: &str, row: usize) -> Value {
    let source = if source == "codex" { "codex" } else { "claude-code" };
    let Some(c) = events::call_texts(rows, source).into_iter().find(|c| c.row == row) else {
        let text = turn::raw(rows).says.into_iter().rfind(|(r, t)| *r == row && !t.trim().is_empty());
        return text.map_or(
            json!({}),
            |(_, t)| json!({"title": "message", "at": hh_mm(row_time(rows, row)), "output": window::scrub_secrets(&t)}),
        );
    };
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
        wrong: crate::quiet::state_dir().join(WRONG_FILE),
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
/// the agent's last run after its last edit), a lint that passed and what Assieme did not check. No model and no test
/// run. `stored` has `tested`, the run's `Review::tested_state`.
pub(crate) fn headline(
    team: &str,
    role: &str,
    b: NoteBranch,
    stored: Option<Value>,
    sessions: &[Session],
    now: Timestamp,
) -> Value {
    let short: String = b.tip.chars().take(8).collect();
    let not_run = stored.as_ref().is_some_and(|t| t["state"] == "none" && t["untested"] != true);
    let stored = stored.filter(|t| t["state"] == "ok" || t["state"] == "bad");
    let ended = stored.as_ref().filter(|t| t["unfinished"] != true);
    let mut unchecked = vec![];
    match ended {
        None => unchecked.push("tests"),
        Some(t) => {
            if t["tested"] != "together" {
                unchecked.push("combined");
            }
            if t["skipped"].is_null() {
                unchecked.push("skipped");
            }
        }
    }
    if b.diff.is_none() {
        unchecked.push("changes");
    }
    let mut tests = stored.as_ref().map(|t| {
        let (passed, failed) = (t["passed"].as_i64(), t["failed"].as_i64());
        let mut run = json!({"by": "assieme", "state": if t["state"] == "ok" { "passed" } else { "failed" },
               "passed": passed, "total": passed.zip(failed).map(|(p, f)| p + f)});
        if t["on"].as_str().is_some_and(|on| on != b.tip) {
            run["with"] = json!(b.base); // as in the review: it ran on the two together
        }
        for key in ["skipped", "tested"] {
            if let Some(v) = ended.map(|t| &t[key]).filter(|v| !v.is_null()) {
                run[key] = v.clone();
            }
        }
        for key in ["none_ran", "none_failed"] {
            if t[key] == true {
                run[key] = json!(true);
            }
        }
        run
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
            sentences: &[],
        };
        let claim = claims::Claim { kind: ClaimKind::LintPasses, sentence: 0, path: None };
        lint = claims::check(&claim, &[], &turn, &branch).mark == Mark::Matches;
    }
    let mut out = json!({"team": team, "role": role, "tip": b.tip, "committed": short,
        "uncommitted": b.uncommitted == Some(true), "base": b.base, "tests": tests, "lint": lint, "unchecked": unchecked});
    if not_run && tests.is_none() {
        out["not_run"] = json!(true); // no result will come by itself
    }
    out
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

/// `reviewer.note`, `.step` and `.headline`, which an assistant may read too, and the app's own `reviewer.wrong` and
/// `reviewer.later`.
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
    let r = reviews.clone();
    let note = typed(move |p: P| live(&r, &p.team, &p.role, &p.tip, p.retry));
    let r = reviews.clone();
    let step = typed(move |p: P| {
        let row = p.row.ok_or_else(|| BrainError::new("Which step? The row is missing."))?;
        let main = newest(&r, &p.team, &p.role, &p.tip)?;
        Ok(self::step(&turn::rows(&[&main]), main.source, row))
    });
    let r = reviews.clone();
    let head = typed(move |p: P| {
        let b = r.note_branch(&p.team, &p.role)?;
        let mut stored = r.stored_tests(&b.project, &b.tip);
        if let Some(t) = stored.as_mut().filter(|t| t["state"] == "ok" || t["state"] == "bad") {
            t["tested"] = json!(r.tested_state(&p.team, &p.role, &b.tip, t));
        }
        let home = PathBuf::from(crate::rules::home());
        let since = turn::branch_born(&b.project, &b.branch).unwrap_or(Timestamp::UNIX_EPOCH);
        let sessions = if crate::worktree::is_clone(&b.path) {
            vec![]
        } else {
            turn::sessions(Path::new(&b.path), since, &home.join(".claude/projects"), &home.join(".codex/sessions"))
        };
        let mut out = headline(&p.team, &p.role, b, stored, &sessions, Timestamp::now());
        out["claim_check"] = r.claim_check(&p.team, &p.role);
        Ok(out)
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
mod tests;
