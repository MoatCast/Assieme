//! F1 live health and F2 stall alarm: what each agent is doing right now, read from its own logs.
//! States: working, stuck, waiting on subagents, waiting on you, idle with work waiting, idle, exited. Only the tail of
//! each log is read, so polling stays cheap on large sessions. The person's own herdr is not read.
#![allow(clippy::todo)]
use crate::adapters::{
    Bad, Read, as_text, basename, command_label, decode_ignore, get, get_str, get_true, id_of, int, loads, or_obj,
    output_text, program, secs, wake_sender,
};
use crate::detect;
use crate::model::HUMAN;
use crate::prelude::*;
use crate::util;
use regex::Regex;
use serde_json::json;
use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Instant, SystemTime};

pub use crate::model::parse_ts;

/// One agent read from its log, with its health state.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Agent {
    pub name: String,
    pub source: String,
    pub path: PathBuf,
    /// "idle" when new.
    pub state: String,
    pub last: Option<Timestamp>,
    pub turn_start: Option<Timestamp>,
    pub detail: String,
    /// The calls still open, in the order they started: tool id -> (tool name, label, command). A missing id or
    /// name is "", a missing label "?".
    pub pending: Vec<(String, (String, String, String))>,
    pub cmds: Vec<String>,
    /// (time, target) messages this agent sent
    pub sends: Vec<(Timestamp, String)>,
    pub sent_at: Option<Timestamp>,
    /// (time, sender) messages from other agents that started a turn
    pub wakes: Vec<(Timestamp, String)>,
    pub waits_on: Vec<String>,
    pub peers: BTreeSet<String>,
    pub thread: Option<String>,
    pub parent_thread: Option<String>,
    /// Its subagents, read the same way.
    pub children: Vec<Agent>,
    /// The folder it works in now: a Claude Code log records the shell's, so it follows `cd`.
    pub cwd: Option<String>,
    /// The folder a Claude Code log was started in, its first `cwd`. None for Codex, whose `cwd` never moves.
    pub started_in: Option<String>,
    pub asked: bool,
    pub turn_by: Option<String>,
    pub ask_kind: String,
    pub ask_since: Option<Timestamp>,
    pub context: i64,
    /// (time, label, why, advice)
    pub refused: Vec<(Timestamp, String, String, String)>,
    pub context_limit: Option<i64>,
    /// (time, kind, full suite?, label, tool id)
    pub heavy: Vec<(Timestamp, String, bool, String, String)>,
    pub heavy_end: BTreeMap<String, Timestamp>,
    /// (time, fingerprint, when its turn began, label)
    pub failures: Vec<(Timestamp, String, Option<Timestamp>, String)>,
    pub samples: Vec<(Timestamp, i64)>,
    /// Claude Code's shells still running in the background: (task id, when it went there, command, output file).
    pub background: Vec<(String, Timestamp, String, String)>,
    /// When the log showed its turn end (Claude Code's end_turn or an Esc, Codex's task_complete or turn_aborted);
    /// None while a turn runs, and when the end isn't in the part of the log read (a long Codex turn's start is not).
    pub ended: Option<Timestamp>,
}

/// The hooks' `session_id` of an agent's log: Claude Code names its log after it, Codex writes it as the thread id.
pub fn session_id(a: &Agent) -> String {
    match (a.source.as_str(), &a.thread) {
        ("codex", Some(t)) => t.clone(),
        _ => a.path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
    }
}

pub const REPEATS: usize = 4; // the same command this many times in a row within one turn
pub const GRACE: f64 = 120.0; // a message this old that started no turn is "work waiting"
pub const SUBAGENT_WINDOW: f64 = 3600.0; // unfinished subagents older than this are abandoned, not running
pub const TAIL_BYTES: u64 = 512 * 1024;
pub const ORDER: [&str; 7] =
    ["stuck", "waiting on you", "idle, work waiting", "waiting on subagents", "working", "idle", "exited"];
pub const EXIT_GRACE: f64 = 120.0; // an agent seen this recently is never called exited
const ASK_TOOLS: [&str; 2] = ["AskUserQuestion", "ExitPlanMode"];
const EDITS: [&str; 4] = ["Edit", "Write", "NotebookEdit", "MultiEdit"];
const VALUE_FLAGS: [&str; 5] = ["--if", "--output", "--timeout", "--children", "--lines"];

impl Agent {
    pub fn new(name: &str, source: &str, path: &Path) -> Agent {
        Agent { name: name.into(), source: source.into(), path: path.into(), state: "idle".into(), ..Agent::default() }
    }

    /// The first call still open.
    fn tool(&self) -> Option<&(String, String, String)> {
        self.pending.first().map(|(_, t)| t)
    }

    fn pop(&mut self, id: &str) -> Option<(String, String, String)> {
        let i = self.pending.iter().position(|(k, _)| k == id)?;
        Some(self.pending.remove(i).1)
    }

    /// `pending[id] = tool`: a known id keeps its place.
    fn open(&mut self, id: String, tool: (String, String, String)) {
        match self.pending.iter_mut().find(|(k, _)| *k == id) {
            Some(slot) => slot.1 = tool,
            None => self.pending.push((id, tool)),
        }
    }

    pub fn as_dict(&self, now: Timestamp) -> Value {
        json!({"agent": self.name, "source": self.source, "state": self.state, "detail": self.detail,
               "seconds": self.last.map(|l| secs(now, l) as i64)})
    }
}

/// The JSON objects in the last `size` bytes of a log. The first line is dropped when the file is bigger: it is cut.
pub(crate) fn tail_rows(path: &Path, size: u64) -> std::io::Result<Vec<Map<String, Value>>> {
    use std::io::{Read as _, Seek, SeekFrom};
    let mut f = std::fs::File::open(path)?;
    let end = f.seek(SeekFrom::End(0))?;
    f.seek(SeekFrom::Start(end.saturating_sub(size)))?;
    let mut bytes = vec![];
    f.read_to_end(&mut bytes)?;
    let text = decode_ignore(&bytes);
    let mut lines = util::lines(&text);
    if end > size && !lines.is_empty() {
        lines.remove(0);
    }
    Ok(lines.into_iter().filter_map(|l| util::parse_json(l).ok()).filter_map(crate::adapters::into_object).collect())
}

#[cfg(test)]
thread_local!(pub(crate) static BETWEEN_BYTES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) });

/// The JSON objects from byte `start` to the log's last `\n`, and the offset just past it. The first line is dropped
/// when `start > 0`: it is cut. A last line without its `\n` is left for the next read.
pub(crate) fn rows_between(path: &Path, start: u64) -> std::io::Result<(Vec<Map<String, Value>>, u64)> {
    use std::io::{BufRead, Seek, SeekFrom};
    let mut f = std::io::BufReader::new(std::fs::File::open(path)?);
    f.seek(SeekFrom::Start(start))?;
    let (mut rows, mut buf, mut end) = (vec![], vec![], start);
    loop {
        buf.clear();
        let n = f.read_until(b'\n', &mut buf)?;
        #[cfg(test)]
        BETWEEN_BYTES.with(|c| c.set(c.get() + n as u64));
        if buf.last() != Some(&b'\n') {
            return Ok((rows, end));
        }
        if start == 0 || end > start {
            rows.extend(crate::adapters::chunk_rows(&buf));
        }
        end += n as u64;
    }
}

/// A file's inode; 0 off unix.
pub(crate) fn ino(m: &std::fs::Metadata) -> u64 {
    #[cfg(unix)]
    return std::os::unix::fs::MetadataExt::ino(m);
    #[cfg(not(unix))]
    0
}

const FIRST_ROW_MAX: u64 = 8 * 1024 * 1024;
#[cfg(test)]
thread_local!(static FIRST_ROW_BYTES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) });

/// The log's first line as JSON; `{}` when it isn't JSON or is longer than `FIRST_ROW_MAX`. Reads only that line.
pub(crate) fn first_row(path: &Path) -> std::io::Result<Value> {
    use std::io::{BufRead, BufReader, Read as _};
    let mut buf = vec![];
    BufReader::new(std::fs::File::open(path)?).take(FIRST_ROW_MAX).read_until(b'\n', &mut buf)?;
    #[cfg(test)]
    FIRST_ROW_BYTES.with(|c| c.set(buf.len() as u64));
    if buf.len() as u64 == FIRST_ROW_MAX && buf.last() != Some(&b'\n') {
        return Ok(json!({}));
    }
    let text = decode_ignore(&buf);
    let line = crate::adapters::text_lines(&text).into_iter().next().unwrap_or("");
    Ok(loads(line).unwrap_or_else(|| json!({})))
}

/// `'hc send builder --if idle "x"'` -> `['builder']` for verb `send`. Messages are never kept, only who they went to.
pub(crate) fn hc_targets(command: &str, verb: &str) -> Vec<String> {
    static SEPARATORS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[;&|\n]+").unwrap());
    let mut out = vec![];
    for seg in SEPARATORS.split(command) {
        let words =
            detect::shlex_split(seg).unwrap_or_else(|| util::words(seg).into_iter().map(String::from).collect());
        for i in 0..words.len().saturating_sub(1) {
            if matches!(basename(&words[i]), "asm" | "hc") && words[i + 1] == verb {
                let mut rest = &words[i + 2..];
                while rest.first().is_some_and(|w| w.starts_with('-')) {
                    let n = if VALUE_FLAGS.contains(&rest[0].as_str()) { 2 } else { 1 };
                    rest = &rest[n.min(rest.len())..];
                }
                if let Some(target) = rest.first() {
                    out.push(target.clone());
                }
            }
        }
    }
    out
}

fn note_heavy(agent: &mut Agent, command: &str, ts: Timestamp, call_id: &str, stamp: &RefCell<Stamp>) {
    note(stamp, detect::heavy_file(agent.cwd.as_deref()));
    let extra = detect::project_heavy(agent.cwd.as_deref());
    for c in detect::commands_of(Some(command)) {
        for (kind, full, label) in detect::heavy_runs(&c, &extra) {
            agent.heavy.push((ts, kind, full, label, call_id.into()));
        }
    }
}

fn note_failure(agent: &mut Agent, text: &str, ts: Timestamp, label: &str) {
    if let Some(sig) = detect::failure_sig(text) {
        agent.failures.push((ts, sig, agent.turn_start, label.into()));
    }
}

fn note_wake(agent: &mut Agent, ts: Timestamp, text: &str) {
    let (sender, _) = wake_sender(text);
    if sender != HUMAN {
        agent.wakes.push((ts, sender.clone()));
    }
    agent.turn_by = Some(sender);
}

/// A user row's typed text: the string, or its text blocks joined by spaces.
fn user_text(content: Option<&Value>) -> Read<String> {
    match content {
        Some(Value::String(s)) => Ok(s.clone()),
        Some(Value::Array(blocks)) => Ok(crate::adapters::texts(blocks, " ", true)?.unwrap_or_default()),
        _ => Ok(String::new()),
    }
}

/// A missing tool name or label, as the log shows it.
fn shown(v: Option<&str>) -> String {
    v.unwrap_or("?").into()
}

/// The deny rules that apply in a folder.
type Rules<'a> = &'a dyn Fn(&str) -> Vec<(String, String)>;

/// The files a reading consulted besides its log, with their mtimes then.
pub(crate) type Stamp = Vec<(PathBuf, Option<SystemTime>)>;
/// Deny rules with the stamp of the files they came from.
pub(crate) type Stamped = (Vec<(String, String)>, Stamp);

fn stat(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// Whether every file in `stamp` still has the mtime it was stamped with.
pub(crate) fn unchanged(stamp: &Stamp) -> bool {
    stamp.iter().all(|(p, t)| stat(p) == *t)
}

/// Adds `files` to `stamp`; a file already there keeps its first mtime.
fn add(stamp: &RefCell<Stamp>, files: Stamp) {
    let mut stamp = stamp.borrow_mut();
    for (path, t) in files {
        if !stamp.iter().any(|(p, _)| *p == path) {
            stamp.push((path, t));
        }
    }
}

/// Notes `path` in `stamp`, statted before it is read.
fn note(stamp: &RefCell<Stamp>, path: PathBuf) {
    let t = stat(&path);
    add(stamp, vec![(path, t)]);
}

/// A folder's deny rules (`rules::load`) with the files it reads, statted before it reads them.
pub(crate) fn rules_stamped(cwd: &str, user: &Path) -> Stamped {
    let project = (!cwd.is_empty())
        .then(|| ["settings.local.json", "settings.json"].map(|n| Path::new(cwd).join(".claude").join(n)));
    let stamp = project
        .into_iter()
        .flatten()
        .chain([user.to_path_buf()])
        .map(|p| {
            let t = stat(&p);
            (p, t)
        })
        .collect();
    (crate::rules::load((!cwd.is_empty()).then_some(cwd), user), stamp)
}

/// The rules of `rules_for`, adding the files they came from to `stamp`.
pub(crate) fn recording<'a>(
    rules_for: &'a dyn Fn(&str) -> Stamped,
    stamp: &'a RefCell<Stamp>,
) -> impl Fn(&str) -> Vec<(String, String)> + 'a {
    move |cwd| {
        let (rules, files) = rules_for(cwd);
        add(stamp, files);
        rules
    }
}

/// A log's reading, kept while the log and every file in its stamp are unchanged.
struct Kept {
    mtime: SystemTime,
    len: u64,
    ino: u64,
    stamp: Stamp,
    /// Before naming, children, `finish` and the running check, which run on every call.
    agent: Agent,
    /// A Codex log's `session_meta` payload.
    meta: Option<Value>,
    used: Instant,
}

static READ: LazyLock<Mutex<HashMap<(PathBuf, bool), Kept>>> = LazyLock::new(Mutex::default);
#[cfg(test)]
thread_local!(static READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) });

/// `parse(stamp)`, or the kept result when `path` and its stamp are unchanged since. Only a good reading is kept.
fn kept(
    path: &Path,
    show_text: bool,
    cache: bool,
    parse: impl FnOnce(&RefCell<Stamp>) -> Read<(Agent, Option<Value>)>,
) -> Read<(Agent, Option<Value>)> {
    let m = std::fs::metadata(path).map_err(|_| Bad)?; // taken before the read: a write during it misses next time
    let ino = ino(&m);
    let key = (path.to_path_buf(), show_text);
    let mtime = m.modified().ok().filter(|_| cache);
    if let Some(mtime) = mtime
        && let Some(k) = READ
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_mut(&key)
            .filter(|k| (k.mtime, k.len, k.ino) == (mtime, m.len(), ino) && unchanged(&k.stamp))
    {
        k.used = Instant::now();
        return Ok((k.agent.clone(), k.meta.clone()));
    }
    #[cfg(test)]
    READS.with(|c| c.set(c.get() + 1));
    let stamp = RefCell::default();
    let (agent, meta) = parse(&stamp)?;
    if let Some(mtime) = mtime {
        let k = Kept {
            mtime,
            len: m.len(),
            ino,
            stamp: stamp.into_inner(),
            agent: agent.clone(),
            meta: meta.clone(),
            used: Instant::now(),
        };
        READ.lock().unwrap_or_else(|e| e.into_inner()).insert(key, k);
    }
    Ok((agent, meta))
}

/// The first `cwd` a Claude Code log records: the folder it was started in.
fn first_cwd(path: &Path) -> Option<String> {
    use std::io::{BufRead, BufReader, Read as _};
    let head = BufReader::new(std::fs::File::open(path).ok()?.take(FIRST_ROW_MAX));
    head.lines()
        .map_while(Result::ok)
        .find_map(|l| loads(&l)?["cwd"].as_str().filter(|c| !c.is_empty()).map(String::from))
}

fn claude_log(
    path: &Path,
    show_text: bool,
    keep: bool,
    rules_for: &impl Fn(&str) -> Stamped,
) -> Read<(Agent, Option<Value>)> {
    kept(path, show_text, keep, |stamp| {
        let mut a = Agent::new("", "claude-code", path);
        let rules = recording(rules_for, stamp);
        read_claude(&mut a, &tail_rows(path, TAIL_BYTES).map_err(|_| Bad)?, show_text, &rules, stamp)?;
        a.started_in = first_cwd(path);
        Ok((a, None))
    })
}

fn codex_log(path: &Path, show_text: bool, keep: bool) -> Read<(Agent, Option<Value>)> {
    kept(path, show_text, keep, |stamp| {
        let mut a = Agent::new("", "codex", path);
        let first = first_row(path).map_err(|_| Bad)?;
        let Value::Object(first_map) = &first else { return Err(Bad) };
        let meta = or_obj(first_map.get("payload"))?.cloned().map(Value::Object).unwrap_or_else(|| json!({}));
        let mut rows = vec![first_map.clone()];
        rows.extend(tail_rows(path, TAIL_BYTES).map_err(|_| Bad)?);
        read_codex(&mut a, &rows, show_text, stamp)?;
        Ok((a, Some(meta)))
    })
}

/// Every main transcript modified within `hours` that has a last time, as (path, source, cwd): what the ladder
/// watches. Subagent logs and an idle Codex guardian stay out, as in `collect`.
pub fn transcripts(
    claude_dir: &Path,
    codex_dir: &Path,
    now: Timestamp,
    hours: f64,
) -> Vec<(PathBuf, String, Option<String>)> {
    let cutoff = crate::adapters::seconds(now) - hours * 3600.0;
    let user = crate::adapters::home().join(".claude/settings.json");
    let rules = |cwd: &str| rules_stamped(cwd, &user);
    let recent = |p: &PathBuf| crate::adapters::mtime_or_zero(p) >= cutoff;
    let mut out = vec![];
    for p in util::glob(&claude_dir.join("*/*.jsonl")).into_iter().filter(recent) {
        if let Ok((a, _)) = claude_log(&p, false, true, &rules)
            && a.last.is_some()
        {
            out.push((p, a.source, a.cwd));
        }
    }
    for p in crate::adapters::glob_deep(codex_dir).into_iter().filter(recent) {
        let Ok((a, Some(meta))) = codex_log(&p, false, true) else { continue };
        let first = Map::from_iter([("payload".to_string(), meta.clone())]);
        let kind = meta.pointer("/source/subagent/other").and_then(Value::as_str);
        let idle_guardian = kind == Some("guardian") && a.state != "working";
        if a.last.is_some() && !idle_guardian && !crate::ladder::subagent_log(&p, &[first]) {
            let cwd = meta.get("cwd").and_then(Value::as_str).map(String::from);
            out.push((p, a.source, cwd));
        }
    }
    out
}

/// Claude Code's notes that background shells ended (`<task-id>…</task-id>`, one or more) close them.
fn shells_ended(agent: &mut Agent, text: &str) {
    for id in text.split("<task-id>").skip(1).filter_map(|t| t.split_once("</task-id>")).map(|t| t.0) {
        agent.background.retain(|t| t.0 != id);
    }
}

fn read_claude(
    agent: &mut Agent,
    rows: &[Map<String, Value>],
    show_text: bool,
    rules_for: Rules,
    stamp: &RefCell<Stamp>,
) -> Read<()> {
    for o in rows {
        let kind = o.get("type").and_then(Value::as_str);
        if kind == Some("system") && o.get("subtype").and_then(Value::as_str) == Some("compact_boundary") {
            agent.context = 0; // history was summarised, and no usage row may follow until its next call
            continue;
        }
        // a shell that ends mid-turn: Claude Code queues its note as an attachment, not as a user row
        let queued = o.get("attachment").filter(|a| a["type"] == "queued_command");
        if let Some(prompt) = queued.map(|a| &a["prompt"]) {
            shells_ended(agent, &prompt.as_str().map_or_else(|| prompt.to_string(), String::from));
            continue;
        }
        let Some(ts) = o.get("timestamp").and_then(crate::model::parse_ts) else { continue };
        let msg = or_obj(o.get("message"))?;
        let content = get(msg, "content");
        if let Some(cwd) = o.get("cwd").filter(|v| util::is_set(v)) {
            agent.cwd = Some(as_text(cwd));
        }
        let blocks: Vec<&Map<String, Value>> = match content {
            Some(Value::Array(a)) => a.iter().filter_map(Value::as_object).collect(),
            _ => vec![],
        };
        let is = |b: &Map<String, Value>, t: &str| b.get("type").and_then(Value::as_str) == Some(t);
        if kind == Some("assistant") {
            agent.last = Some(ts);
            let u = or_obj(get(msg, "usage"))?;
            if u.is_some_and(|u| !u.is_empty()) {
                let used = int(get(u, "input_tokens"))?
                    + int(get(u, "cache_read_input_tokens"))?
                    + int(get(u, "cache_creation_input_tokens"))?;
                if used != 0 {
                    agent.context = used;
                }
                agent.samples.push((ts, agent.context));
            }
            let mut texts = vec![];
            for b in blocks.iter().filter(|b| is(b, "text")) {
                let text = match b.get("text") {
                    None => "",
                    Some(Value::String(t)) => t,
                    Some(_) => return Err(Bad),
                };
                if !text.trim_matches(char::is_whitespace).is_empty() {
                    texts.push(text);
                }
            }
            if let Some(last) = texts.last() {
                // only whether it ends with a question is kept, never the text
                agent.asked = crate::prompts::asked_in(last).is_some();
                agent.ask_since = Some(ts);
            }
            if blocks.iter().any(|b| is(b, "tool_use")) {
                agent.asked = false;
            }
            for b in blocks.iter().filter(|b| is(b, "tool_use")) {
                let name = b.get("name").and_then(Value::as_str);
                let cmd = if name == Some("Bash") { get_str(or_obj(b.get("input"))?, "command") } else { None };
                let label = match (name, cmd.filter(|c| !c.is_empty())) {
                    (n, Some(c)) => command_label(&shown(n), c, show_text),
                    (n, None) => shown(n),
                };
                let id = id_of(b.get("id"));
                if matches!(name, Some("TaskStop" | "KillShell" | "KillBash")) {
                    let input = or_obj(b.get("input"))?;
                    let task = get_str(input, "task_id").or(get_str(input, "shell_id")).unwrap_or("");
                    agent.background.retain(|t| t.0 != task);
                }
                agent.open(id.clone(), (name.unwrap_or("").into(), label, cmd.unwrap_or("").into()));
                if let Some(cmd) = cmd.filter(|c| !c.is_empty()) {
                    agent.cmds.push(cmd.into());
                    let targets = hc_targets(cmd, "send");
                    agent.sends.extend(targets.into_iter().map(|t| (ts, t)));
                    note_heavy(agent, cmd, ts, &id, stamp);
                }
            }
            match get(msg, "stop_reason") {
                Some(Value::String(r)) if r == "end_turn" => (agent.state, agent.ended) = ("idle".into(), Some(ts)),
                Some(r) if util::is_set(r) => (agent.state, agent.ended) = ("working".into(), None),
                _ => {}
            }
        } else if kind == Some("user") && !o.get("isMeta").is_some_and(util::is_set) {
            agent.last = Some(ts);
            (agent.state, agent.ended) = ("working".into(), None);
            let text = user_text(content)?;
            if text.starts_with("[Request interrupted") {
                // the person pressed Esc: the turn is over
                (agent.state, agent.ended) = ("idle".into(), Some(ts));
                agent.pending.clear();
                continue;
            }
            shells_ended(agent, &text);
            if !text.is_empty() {
                agent.turn_start = Some(ts);
                agent.cmds.clear();
                agent.pending.clear();
                agent.asked = false;
                note_wake(agent, ts, &text);
            }
            for b in blocks.iter().filter(|b| is(b, "tool_result")) {
                let id = id_of(b.get("tool_use_id"));
                let tool = agent.pop(&id);
                agent.heavy_end.insert(id, ts);
                let result = or_obj(o.get("toolUseResult")).ok().flatten();
                if let (Some(task), Some((_, _, cmd))) = (get_str(result, "backgroundTaskId"), &tool) {
                    let out = get_str(result, "backgroundOutputPath").unwrap_or("");
                    agent.background.push((task.into(), ts, cmd.clone(), out.into()));
                }
                let out = match b.get("content") {
                    Some(Value::String(t)) => t.clone(),
                    other => other.unwrap_or(&Value::Null).to_string(),
                };
                let Some((name, label, cmd)) = tool.filter(|_| get_true(Some(b), "is_error")) else { continue };
                if crate::rules::REFUSED.is_match(&out) {
                    let rules = rules_for(agent.cwd.as_deref().unwrap_or(""));
                    let (why, advice) = crate::rules::explain(&out, &name, &cmd, &rules, None);
                    agent.refused.push((ts, label, why, advice));
                } else if name == "Bash" {
                    note_failure(agent, &out, ts, &label);
                }
            }
        }
    }
    Ok(())
}

fn read_codex(agent: &mut Agent, rows: &[Map<String, Value>], show_text: bool, stamp: &RefCell<Stamp>) -> Read<()> {
    for o in rows {
        let payload = or_obj(o.get("payload")); // a payload that isn't an object makes the row bad where it is first read
        let row_type = o.get("type").and_then(Value::as_str);
        if row_type == Some("compacted") {
            agent.context = 0; // history was summarised: the old context size no longer applies
            continue;
        }
        if row_type == Some("session_meta") {
            let p = payload?;
            agent.thread = get(p, "id").filter(|v| !v.is_null()).map(as_text);
            let src = get(p, "source").and_then(Value::as_object);
            let sub = get(src, "subagent").and_then(Value::as_object);
            let spawn = get(sub, "thread_spawn").and_then(Value::as_object);
            agent.parent_thread = get(spawn, "parent_thread_id").filter(|v| !v.is_null()).map(as_text);
            continue;
        }
        let Some(ts) = o.get("timestamp").and_then(crate::model::parse_ts) else { continue };
        agent.last = Some(ts);
        let p = payload?;
        let kind = get(p, "type");
        let kind_str = kind.and_then(Value::as_str);
        let role = get(p, "role").and_then(Value::as_str);
        match kind_str {
            Some("message") if role == Some("user") => {
                let text = crate::adapters::joined(get(p, "content"), " ")?;
                if !crate::adapters::injected(&text) {
                    note_wake(agent, ts, &text);
                    agent.asked = false;
                }
            }
            Some("message") if role == Some("assistant") => {
                let text = crate::adapters::joined(get(p, "content"), " ")?;
                let text = text.trim_end_matches(char::is_whitespace);
                if !text.is_empty() {
                    agent.asked = crate::prompts::asked_in(text).is_some();
                    agent.ask_since = Some(ts);
                }
            }
            Some("task_started") => {
                (agent.state, agent.ended) = ("working".into(), None);
                agent.turn_start = Some(ts);
                agent.cmds.clear();
                agent.pending.clear();
            }
            Some("task_complete" | "turn_aborted") => {
                (agent.state, agent.ended) = ("idle".into(), Some(ts));
                agent.pending.clear();
            }
            Some(k) if k.contains("approval_request") || k.contains("request_user_input") => {
                (agent.state, agent.ended) = ("working".into(), None);
                agent.pending = vec![("ask".into(), (k.into(), "approval".into(), String::new()))];
                agent.ask_since = Some(ts);
            }
            Some("function_call" | "custom_tool_call") => {
                let p = p.ok_or(Bad)?;
                let cmd = crate::adapters::codex_command(p)?;
                let name = p.get("name").filter(|v| util::is_set(v)).map(as_text);
                let label = command_label(name.as_deref().unwrap_or("?"), &cmd, show_text);
                let id = id_of(p.get("call_id"));
                let tool_name = p.get("name").and_then(Value::as_str).unwrap_or("").to_string();
                agent.pending = vec![(id.clone(), (tool_name, label, cmd.clone()))];
                if !cmd.is_empty() {
                    // Codex code mode: one exec call is a JavaScript program; the commands it passes as `cmd: "…"` are what ran
                    let inner = if name.as_deref() == Some("exec") { detect::commands_of(Some(&cmd)) } else { vec![] };
                    agent.cmds.extend(if inner.is_empty() { vec![cmd.clone()] } else { inner });
                    let targets = hc_targets(&cmd, "send");
                    agent.sends.extend(targets.into_iter().map(|t| (ts, t)));
                    note_heavy(agent, &cmd, ts, &id, stamp);
                }
            }
            Some("function_call_output" | "custom_tool_call_output") => {
                let id = id_of(get(p, "call_id"));
                let tool = agent.pop(&id);
                agent.heavy_end.insert(id, ts);
                let out = output_text(get(p, "output"))?;
                let Some((_, label, cmd)) = tool else { continue };
                if crate::adapters::CODEX_REFUSED.is_match(&out) {
                    agent.refused.push((ts, label, "Codex sandbox or approval".into(), String::new()));
                } else if detect::codex_failed(&out) {
                    let inner = detect::commands_of(Some(&cmd));
                    let label = inner.first().map_or(label, |c| command_label("Bash", c, show_text));
                    note_failure(agent, &out, ts, &label);
                }
            }
            Some("token_count") if get(p, "info").is_some_and(Value::is_object) => {
                let info = get(p, "info").and_then(Value::as_object);
                let last = or_obj(get(info, "last_token_usage"))?;
                let input = get(last, "input_tokens").filter(|v| util::is_set(v));
                if let Some(n) = input {
                    agent.context = int(Some(n))?;
                }
                if let Some(w) = get(info, "model_context_window").filter(|v| util::is_set(v)) {
                    agent.context_limit = Some(int(Some(w))?);
                }
                if input.is_some() {
                    agent.samples.push((ts, agent.context));
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// `5 min`, or `3 h` past two hours.
pub(crate) fn ago(seconds: f64) -> String {
    let m = (seconds / 60.0).floor() as i64;
    if m < 120 { format!("{m} min") } else { format!("{} h", m.div_euclid(60)) }
}

/// Turn raw turn state into the health state the owner reads.
fn finish(agent: &mut Agent, now: Timestamp, stuck_after: f64) {
    static WAIT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(?:asm|hc)\s+wait\b").unwrap());
    if agent.state != "working" {
        return;
    }
    let age = agent.last.map_or(0.0, |l| secs(now, l));
    let tool = agent.tool().cloned();
    match &tool {
        Some((name, label, _)) if ASK_TOOLS.contains(&name.as_str()) || label == "approval" => {
            agent.state = "waiting on you".into();
            agent.detail = format!("asked {} ago", ago(age));
            agent.ask_kind = match name.as_str() {
                "AskUserQuestion" => "a question",
                "ExitPlanMode" => "a plan to approve",
                _ => "an approval",
            }
            .into();
            agent.ask_since = agent.last;
        }
        Some((_, _, cmd)) if WAIT.is_match(cmd) => agent.detail = "waiting".into(), // never "stuck" by silence
        _ if age > stuck_after => {
            agent.state = "stuck".into();
            agent.detail = match &tool {
                Some((_, label, _)) => format!("silent {}, last {label}", ago(age)),
                None => format!("no reply for {} (stuck, or the session closed)", ago(age)),
            };
        }
        _ if agent.cmds.len() >= REPEATS
            && agent.cmds[agent.cmds.len() - REPEATS..].iter().all(|c| *c == agent.cmds[agent.cmds.len() - 1]) =>
        {
            agent.state = "stuck".into();
            agent.detail = format!("same command x{REPEATS}: {}", tool.map_or("Bash".into(), |t| t.1));
        }
        Some((_, label, _)) => agent.detail = format!("running {label}"),
        None => agent.detail = "thinking".into(),
    }
}

/// How much context this agent can hold, or None if its log doesn't say. Claude Code's is 200K, or 1M once a session
/// has gone past that.
pub fn memory_limit(agent: &Agent) -> Option<i64> {
    if agent.source == "codex" {
        return agent.context_limit;
    }
    Some(if agent.context <= 200_000 { 200_000 } else { 1_000_000 })
}

fn short(command: &Value, show_text: bool) -> String {
    let command = match command {
        Value::Array(a) => a.iter().map(as_text).collect::<Vec<_>>().join(" "),
        Value::String(s) => s.clone(),
        _ => String::new(),
    };
    if show_text { util::words(&command).join(" ") } else { program(&command) }
}

/// What Claude Code's `<task-notification>` tells, by its summary ("Background command …", "Agent …", "Monitor …"):
/// a background shell, subagent or watch ended or reported. Without a summary, a subagent's carries its `<result>`.
fn notice(text: &str, monitors: &BTreeSet<String>) -> String {
    let tag = |t: &str| {
        let (_, rest) = text.split_once(&format!("<{t}>"))?;
        rest.split_once(&format!("</{t}>")).map(|(v, _)| v.trim())
    };
    let summary = tag("summary").unwrap_or("");
    let ended = match tag("status") {
        Some("failed") => "failed",
        Some("killed" | "stopped") => "stopped",
        _ => "finished",
    };
    let watch = tag("tool-use-id").is_some_and(|id| monitors.contains(id)); // a Monitor call's, whatever its summary
    if watch || summary.starts_with("Monitor") || text.contains("<event>") {
        return if tag("status").is_some() || !text.contains("<event>") {
            format!("Background watch {ended}")
        } else {
            "Background watch sent an update".into()
        };
    }
    let agent = summary.starts_with("Agent ") || summary.starts_with("Background agent");
    if agent || (summary.is_empty() && text.contains("<result>")) {
        return if ended == "finished" { "Took a note from subagent".into() } else { format!("Subagent {ended}") };
    }
    format!("Background command {ended}")
}

/// A step in the panel's words: "Committed" and "Ran the tests" by name, any other command by its program.
fn step(command: &Value, show_text: bool) -> String {
    static COMMIT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bgit\s+(?:-C\s+\S+\s+)?commit\b").unwrap());
    let full = match command {
        Value::Array(a) => a.iter().map(as_text).collect::<Vec<_>>().join(" "),
        v => as_text(v),
    };
    if COMMIT.is_match(&full) {
        "Committed".into()
    } else if detect::heavy_runs(&full, &[]).iter().any(|h| h.0 == "test") {
        TESTS.into()
    } else {
        format!("Ran {}", short(command, show_text))
    }
}

const TESTS: &str = "Ran the tests";

/// "708 passed" or "706 passed, 2 failed" from a test run's output: cargo's `test result:` lines add up; other
/// runners end with their own total (vitest and jest list files or suites before tests).
fn test_counts(output: &str) -> Option<String> {
    static PASSED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\d+) passed").unwrap());
    static FAILED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\d+) failed").unwrap());
    let n = |re: &Regex, l: &str| re.captures(l).and_then(|c| c[1].parse::<u64>().ok()).unwrap_or(0);
    let cargo: Vec<&str> = output.lines().filter(|l| l.contains("test result:")).collect();
    let lines =
        if cargo.is_empty() { output.lines().rfind(|l| PASSED.is_match(l)).into_iter().collect() } else { cargo };
    if lines.is_empty() {
        return None;
    }
    let (passed, failed): (u64, u64) =
        lines.iter().map(|l| (n(&PASSED, l), n(&FAILED, l))).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
    Some(if failed > 0 { format!("{passed} passed, {failed} failed") } else { format!("{passed} passed") })
}

/// Repeats in a row fold into one line: "Ran git 4 times", at the newest one's time.
fn fold(steps: Vec<(Timestamp, String)>) -> Vec<(Timestamp, String)> {
    let mut out: Vec<(Timestamp, String, usize)> = vec![];
    for (ts, text) in steps {
        match out.last_mut() {
            Some(last) if last.1 == text => (last.0, last.2) = (ts, last.2 + 1),
            _ => out.push((ts, text, 1)),
        }
    }
    out.into_iter().map(|(ts, t, n)| (ts, if n > 1 { format!("{t} {n} times") } else { t })).collect()
}

/// An agent's last few commands and edits, newest first, as (time, plain words). Program and file names only unless
/// show_text: arguments can hold secrets. Messages are never included.
pub fn recent_actions(path: &Path, source: &str, show_text: bool, n: usize) -> Vec<(Timestamp, String)> {
    let Ok(rows) = tail_rows(path, TAIL_BYTES) else { return vec![] };
    let mut out: Vec<(Timestamp, String)> = vec![];
    let mut by_id: BTreeMap<String, usize> = BTreeMap::new();
    let mut monitors: BTreeSet<String> = BTreeSet::new();
    for o in &rows {
        let Some(ts) = o.get("timestamp").and_then(crate::model::parse_ts) else { continue };
        if source == "codex" {
            let Ok(p) = or_obj(o.get("payload")) else { return vec![] };
            let kind = get(p, "type").and_then(Value::as_str);
            if let (Some("function_call" | "custom_tool_call"), Some(p)) = (kind, p) {
                let raw = [p.get("arguments"), p.get("input")].into_iter().flatten().find(|v| util::is_set(v));
                let args = match raw {
                    Some(Value::String(s)) => util::parse_json(s).unwrap_or_else(|_| json!({})),
                    Some(v) => v.clone(),
                    None => json!(""),
                };
                let cmd = args
                    .as_object()
                    .and_then(|a| [a.get("cmd"), a.get("command")].into_iter().flatten().find(|v| util::is_set(v)));
                let name = p.get("name").and_then(Value::as_str);
                if let Some(cmd) = cmd {
                    out.push((ts, step(cmd, show_text)));
                    by_id.insert(id_of(p.get("call_id")), out.len() - 1);
                } else if name == Some("apply_patch") {
                    out.push((ts, "Edited files".into()));
                } else if let (Some("exec"), Some(Value::String(js))) = (name, raw) {
                    // Codex code mode: one JavaScript script per call; the commands it runs are what it did
                    let ran = if js.contains("tools.") { detect::commands_of(Some(js)) } else { vec![] };
                    out.extend(ran.into_iter().map(|c| (ts, step(&Value::String(c), show_text))));
                }
            } else if let (Some("function_call_output"), Some(p)) = (kind, p)
                && let Some(&i) = by_id.get(&id_of(p.get("call_id")))
                && out[i].1 == TESTS
                && let Some(counts) = test_counts(&as_text(p.get("output").unwrap_or(&Value::Null)))
            {
                out[i].1 = format!("{TESTS}: {counts}");
            }
            continue;
        }
        let Ok(msg) = or_obj(o.get("message")) else { return vec![] };
        let content = get(msg, "content");
        let blocks: Vec<&Map<String, Value>> = match content {
            Some(Value::Array(a)) => a.iter().filter_map(Value::as_object).collect(),
            _ => vec![],
        };
        let kind = o.get("type").and_then(Value::as_str);
        if kind == Some("assistant") {
            for b in blocks.iter().filter(|b| b.get("type").and_then(Value::as_str) == Some("tool_use")) {
                let Ok(inp) = or_obj(b.get("input")) else { return vec![] };
                let name = b.get("name").and_then(Value::as_str).unwrap_or("");
                if name == "Monitor" {
                    monitors.insert(id_of(b.get("id")));
                }
                if name == "Bash" {
                    out.push((ts, step(get(inp, "command").unwrap_or(&Value::Null), show_text)));
                } else if EDITS.contains(&name) {
                    let file = [get(inp, "file_path"), get(inp, "notebook_path")]
                        .into_iter()
                        .flatten()
                        .find(|v| util::is_set(v))
                        .map_or("a file".into(), as_text);
                    out.push((ts, format!("Edited {}", basename(&file))));
                } else {
                    continue;
                }
                by_id.insert(id_of(b.get("id")), out.len() - 1);
            }
        } else if kind == Some("user") && !o.get("isMeta").is_some_and(util::is_set) {
            let Ok(text) = user_text(content) else { return vec![] };
            let (sender, channel) = wake_sender(&text);
            if channel == "notify" {
                out.push((ts, notice(&text, &monitors)));
            } else if !text.is_empty() && sender != HUMAN {
                out.push((ts, format!("Took a note from {sender}")));
            }
            for b in &blocks {
                let Some(&i) = b.get("tool_use_id").map(|v| id_of(Some(v))).as_ref().and_then(|id| by_id.get(id))
                else {
                    continue;
                };
                if b.get("type").and_then(Value::as_str) != Some("tool_result") {
                    continue;
                }
                let text = match b.get("content") {
                    Some(Value::Array(parts)) => {
                        parts.iter().map(|x| as_text(&x["text"])).collect::<Vec<_>>().join("\n")
                    }
                    Some(v) => as_text(v),
                    None => String::new(),
                };
                match (out[i].1 == TESTS, test_counts(&text)) {
                    (true, Some(counts)) => out[i].1 = format!("{TESTS}: {counts}"),
                    _ if get_true(Some(b), "is_error") => out[i].1.push_str(", failed"),
                    _ => {}
                }
            }
        }
    }
    fold(out).into_iter().rev().take(n).collect()
}

/// Read recent logs -> agents with health states. `rules_for`: the deny rules for a folder; None reads each folder's and the person's.
#[allow(clippy::too_many_arguments)]
pub fn collect(
    claude_dir: &Path,
    codex_dir: &Path,
    now: Timestamp,
    hours: f64,
    show_text: bool,
    running: Option<&BTreeSet<String>>,
    rules_for: Option<&RulesFor>,
) -> Vec<Agent> {
    let cutoff = crate::adapters::seconds(now) - hours * 3600.0;
    let keep = rules_for.is_none(); // rules given by the caller may differ from call to call
    let user = crate::adapters::home().join(".claude/settings.json");
    let cache: Mutex<BTreeMap<String, Stamped>> = Mutex::default();
    let rules_for = |cwd: &str| -> Stamped {
        if let Some(r) = rules_for {
            return (r(cwd), vec![]); // not kept: nothing to stamp
        }
        cache.lock().unwrap().entry(cwd.into()).or_insert_with(|| rules_stamped(cwd, &user)).clone()
    };
    let mtime = crate::adapters::mtime_or_zero;
    let mut agents: Vec<Agent> = vec![];

    let mut latest: Vec<(String, PathBuf)> = vec![];
    for p in util::glob(&claude_dir.join("*/*.jsonl")) {
        if mtime(&p) < cutoff {
            continue;
        }
        let d = p.parent().and_then(Path::file_name).map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
        match latest.iter_mut().find(|(k, _)| *k == d) {
            Some(slot) if mtime(&p) > mtime(&slot.1) => slot.1 = p,
            Some(_) => {}
            None => latest.push((d, p)),
        }
    }
    let mut folders: Vec<String> = latest.iter().map(|(d, _)| d.clone()).collect();
    folders.sort();
    let names = crate::adapters::strip_common_prefix(&folders);
    let claude = |path: &Path| claude_log(path, show_text, keep, &rules_for);
    for (d, path) in &latest {
        let read = || -> Read<Vec<Agent>> {
            let mut children = vec![];
            let base = path.to_string_lossy();
            for sp in util::glob(&PathBuf::from(format!("{}/subagents/*.jsonl", base.trim_end_matches(".jsonl")))) {
                if crate::adapters::seconds(now) - mtime(&sp) > SUBAGENT_WINDOW {
                    continue;
                }
                children.push(sp);
            }
            let mut out = vec![];
            for sp in children {
                let (mut child, _) = claude(&sp)?;
                child.name = format!("{}/sub", names[d]);
                if child.last.is_some() {
                    out.push(child);
                }
            }
            Ok(out)
        };
        let Ok((mut a, _)) = claude(path) else { continue }; // one damaged log loses that agent, never the whole view
        a.name = names[d].clone();
        let Ok(children) = read() else { continue };
        a.children = children;
        if a.last.is_some() {
            agents.push(a);
        }
    }

    // Codex: every log once, then subagents under their parent thread
    let mut all: Vec<Agent> = vec![];
    let mut by_thread: Vec<(Option<String>, usize)> = vec![];
    let mut names: Vec<(String, usize)> = vec![];
    for path in crate::adapters::glob_deep(codex_dir) {
        if mtime(&path) < cutoff {
            continue;
        }
        let read = codex_log(&path, show_text, keep);
        let Ok((mut a, Some(meta))) = read else { continue }; // one damaged log loses that agent, never the whole view
        if a.last.is_none() {
            continue;
        }
        let src = meta.get("source").and_then(Value::as_object);
        let sub = src.and_then(|s| s.get("subagent")).and_then(Value::as_object);
        let kind = if a.parent_thread.is_some() {
            "subagent".to_string()
        } else {
            sub.and_then(|s| s.get("other")).filter(|v| util::is_set(v)).map(as_text).unwrap_or_default()
        };
        let cwd = meta.get("cwd").filter(|v| util::is_set(v)).map(as_text);
        let folder = cwd.as_deref().map(basename).filter(|b| !b.is_empty()).unwrap_or("?");
        a.name = format!("codex:{folder}") + &if kind.is_empty() { String::new() } else { format!("/{kind}") };
        a.cwd = meta.get("cwd").and_then(Value::as_str).map(String::from);
        let i = all.len();
        match by_thread.iter_mut().find(|(t, _)| *t == a.thread) {
            Some(slot) => slot.1 = i,
            None => by_thread.push((a.thread.clone(), i)),
        }
        let newer = |n: &(String, usize)| a.last > all[n.1].last;
        if kind != "subagent" {
            match names.iter().position(|(n, _)| *n == a.name) {
                Some(k) if newer(&names[k]) => names[k].1 = i,
                Some(_) => {}
                None => names.push((a.name.clone(), i)),
            }
        }
        all.push(a);
    }
    let mut children: Vec<Vec<usize>> = vec![vec![]; all.len()];
    for (_, i) in &by_thread {
        let parent = all[*i].parent_thread.as_ref();
        if let Some(&(_, p)) = by_thread.iter().find(|(t, _)| parent.is_some() && t.as_ref() == parent) {
            children[p].push(*i);
        }
    }
    let mut slots: Vec<Option<Agent>> = all.into_iter().map(Some).collect();
    fn build(i: usize, slots: &mut [Option<Agent>], children: &[Vec<usize>], seen: &mut Vec<usize>) -> Option<Agent> {
        if seen.contains(&i) {
            return None; // a thread that names itself, or a loop of them: no one's child twice
        }
        seen.push(i);
        let mut a = slots[i].clone()?;
        a.children = children[i].iter().filter_map(|&c| build(c, slots, children, seen)).collect();
        Some(a)
    }
    for (_, i) in &names {
        let a = build(*i, &mut slots, &children, &mut vec![]);
        if let Some(a) = a.filter(|a| !(a.name.ends_with("/guardian") && a.state != "working")) {
            agents.push(a);
        }
    }

    let stuck_after = crate::settings::threshold("quiet_minutes") * 60.0;
    for a in agents.iter_mut() {
        finish(a, now, stuck_after);
        for c in a.children.iter_mut() {
            finish(c, now, stuck_after);
        }
    }
    for a in agents.iter_mut() {
        let busy = a.children.iter().filter(|c| c.state == "working" || c.state == "waiting on you").count();
        let lost = a.children.iter().find(|c| c.state == "stuck").map(|c| c.detail.clone());
        if a.state == "idle" && busy > 0 {
            a.state = "waiting on subagents".into();
            a.detail = format!("{busy} running");
        } else if let (true, Some(detail)) = (a.state == "idle", lost) {
            a.state = "stuck".into();
            a.detail = format!("subagent {detail}");
        }
    }

    if let Some(running) = running {
        // a folder with no Claude or Codex process: the session was closed
        for a in agents.iter_mut() {
            let quiet = a.last.is_some_and(|l| secs(now, l) > EXIT_GRACE);
            if a.cwd.as_ref().is_some_and(|c| !c.is_empty() && !running.contains(c))
                && quiet
                && matches!(a.state.as_str(), "idle" | "stuck" | "idle, work waiting")
            {
                a.state = "exited".into();
                a.detail = String::new();
            }
        }
    }
    for a in agents.iter_mut() {
        // it ended its turn with a question, in a turn a person started: the person owes an answer. No known sender
        // (the turn began before the part of the log that was read, as a long brief does) is the person too.
        if a.state == "idle" && a.asked && a.turn_by.as_deref().is_none_or(|t| t == HUMAN) {
            a.state = "waiting on you".into();
            a.ask_kind = "a question in its reply".into();
            let since = a.ask_since.or(a.last).unwrap_or(now);
            a.detail = format!("asked you a question {} ago", ago(secs(now, since)));
        }
    }
    let alias = aliases(&agents);
    work_waiting(&mut agents, now, &alias);
    wait_edges(&mut agents, &alias);
    let rank = |s: &str| ORDER.iter().position(|o| *o == s).unwrap_or(ORDER.len());
    agents.sort_by(|a, b| (rank(&a.state), &a.name).cmp(&(rank(&b.state), &b.name)));
    READ.lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|_, k| k.used.elapsed() < std::time::Duration::from_secs(3600));
    agents
}

/// Every name an agent is addressed by: our name and its short forms.
fn aliases(agents: &[Agent]) -> BTreeMap<String, usize> {
    let mut alias: BTreeMap<String, usize> = agents.iter().enumerate().map(|(i, a)| (a.name.clone(), i)).collect();
    for (i, a) in agents.iter().enumerate() {
        for short in [a.name.rsplit(':').next(), a.name.rsplit('-').next()].into_iter().flatten() {
            alias.entry(short.into()).or_insert(i);
        }
    }
    alias
}

/// A message sent to an idle agent after its last turn began, that started no turn: work is waiting.
fn work_waiting(agents: &mut [Agent], now: Timestamp, alias: &BTreeMap<String, usize>) {
    for s in 0..agents.len() {
        for (ts, target) in agents[s].sends.clone() {
            let Some(&r) = alias.get(&target).filter(|&&r| r != s) else { continue };
            let (sender, receiver) = (agents[s].name.clone(), agents[r].name.clone());
            agents[s].peers.insert(receiver);
            agents[r].peers.insert(sender.clone());
            let a = &mut agents[r];
            if a.state == "idle"
                && secs(now, ts) > GRACE
                && a.turn_start.is_none_or(|t| ts > t)
                && a.last.is_none_or(|l| ts > l)
            {
                a.state = "idle, work waiting".into();
                a.detail = format!("message from {sender} {} ago started no turn", ago(secs(now, ts)));
            }
        }
    }
}

/// F2: who each agent is blocked on. Also links agents that woke each other into one team.
fn wait_edges(agents: &mut [Agent], alias: &BTreeMap<String, usize>) {
    for a in 0..agents.len() {
        for (_, sender) in agents[a].wakes.clone() {
            if let Some(&s) = alias.get(&sender).filter(|&&s| s != a) {
                let (an, sn) = (agents[a].name.clone(), agents[s].name.clone());
                agents[a].peers.insert(sn);
                agents[s].peers.insert(an);
            }
        }
    }
    for a in 0..agents.len() {
        let cmd = agents[a].tool().map(|t| t.2.clone()).unwrap_or_default();
        let waited: Vec<String> =
            hc_targets(&cmd, "wait").iter().filter_map(|t| alias.get(t)).map(|&w| agents[w].name.clone()).collect();
        let me = &agents[a];
        if me.state == "waiting on you" {
            agents[a].waits_on = vec!["you".into()];
        } else if me.state == "working" && !waited.is_empty() {
            // `asm wait <agent>`: busy on paper, blocked in fact
            agents[a].detail = format!("waiting for {}", waited.join(", "));
            agents[a].waits_on = waited;
        } else if me.state == "idle" {
            // its last message this turn went to X, and X has not answered since: it may wait on X
            let sends: Vec<(Timestamp, usize)> = me
                .sends
                .iter()
                .filter_map(|(ts, t)| alias.get(t).filter(|&&x| x != a).map(|&x| (*ts, x)))
                .filter(|(ts, _)| me.turn_start.is_none_or(|start| *ts >= start))
                .collect();
            let latest = sends.iter().copied().fold(None::<(Timestamp, usize)>, |best, s| match best {
                Some(b) if s.0 <= b.0 => Some(b),
                _ => Some(s),
            });
            if let Some((ts, x)) = latest
                && !me.wakes.iter().any(|(w_ts, w)| *w_ts > ts && alias.get(w) == Some(&x))
            {
                agents[a].waits_on = vec![agents[x].name.clone()];
                agents[a].sent_at = Some(ts);
            }
        }
    }
    // X took A's message and finished with nothing open: that was a report, not a request. Repeat until stable.
    let mut changed = true;
    while changed {
        changed = false;
        for a in 0..agents.len() {
            let me = &agents[a];
            let Some(&x) = me.waits_on.first().filter(|_| me.state == "idle").and_then(|w| alias.get(w)) else {
                continue;
            };
            let other = &agents[x];
            let sent = me.sent_at;
            let answered =
                other.wakes.iter().any(|(w_ts, w)| sent.is_some_and(|s| *w_ts >= s) && alias.get(w) == Some(&a))
                    || matches!((other.turn_start, sent), (Some(t), Some(s)) if t > s);
            if other.state == "idle" && other.waits_on.is_empty() && answered {
                agents[a].waits_on.clear();
                changed = true;
            }
        }
    }
}

/// F2: teams where nobody is making progress but work is open. Returns one description per stalled team.
pub fn stalls(agents: &[Agent], now: Timestamp) -> Vec<Value> {
    let by: BTreeMap<&str, usize> = agents.iter().enumerate().map(|(i, a)| (a.name.as_str(), i)).collect();
    let (mut seen, mut out) = (BTreeSet::<&str>::new(), vec![]);
    for start in agents {
        if seen.contains(start.name.as_str()) || start.peers.is_empty() {
            continue;
        }
        let (mut team, mut todo) = (vec![], vec![start]);
        while let Some(a) = todo.pop() {
            if !seen.insert(&a.name) {
                continue;
            }
            team.push(a);
            todo.extend(
                a.peers
                    .iter()
                    .filter(|p| !seen.contains(p.as_str()))
                    .filter_map(|p| by.get(p.as_str()))
                    .map(|&i| &agents[i]),
            );
        }
        if team.len() < 2 {
            continue;
        }
        let moving = team
            .iter()
            .any(|a| matches!(a.state.as_str(), "working" | "waiting on subagents") && a.waits_on.is_empty());
        let blocked = team.iter().any(|a| {
            !a.waits_on.is_empty() || matches!(a.state.as_str(), "stuck" | "idle, work waiting" | "waiting on you")
        });
        let quiet = team.iter().map(|a| a.last.map_or(0.0, |l| secs(now, l))).fold(f64::INFINITY, f64::min);
        if moving || !blocked || quiet < GRACE {
            continue;
        }
        let mut roots: Vec<((usize, bool), Vec<&Agent>)> = vec![];
        for a in &team {
            let (r, looped) = root(a, agents, &by);
            if !std::ptr::eq(&agents[r], *a) || a.state != "idle" {
                match roots.iter_mut().find(|(k, _)| *k == (r, looped)) {
                    Some((_, v)) => v.push(a),
                    None => roots.push(((r, looped), vec![a])),
                }
            }
        }
        let others = |r: usize, deps: &[&Agent]| -> Vec<String> {
            let mut v: Vec<String> =
                deps.iter().filter(|d| !std::ptr::eq(**d, &agents[r])).map(|d| d.name.clone()).collect();
            v.sort();
            v
        };
        let mut ranked: Vec<&((usize, bool), Vec<&Agent>)> = roots.iter().collect();
        ranked.sort_by_key(|(_, deps)| std::cmp::Reverse(deps.len()));
        let parts: Vec<String> = ranked
            .iter()
            .map(|((r, looped), deps)| {
                let o = others(*r, deps);
                let who = if o.is_empty() {
                    String::new()
                } else {
                    let verb = if o.len() > 1 { "agents wait" } else { "agent waits" };
                    format!("{} {verb} on {} ({}); ", o.len(), agents[*r].name, o.join(", "))
                };
                who + &blocker(&agents[*r], *looped)
            })
            .collect();
        let mut names: Vec<&str> = team.iter().map(|a| a.name.as_str()).collect();
        names.sort();
        let roots: Vec<Value> = roots
            .iter()
            .map(|((r, looped), deps)| {
                json!({"agent": agents[*r].name, "state": agents[*r].state, "looped": looped,
                       "waiting": others(*r, deps)})
            })
            .collect();
        out.push(json!({"team": names, "quiet_seconds": quiet as i64, "roots": roots,
                        "text": format!("Team stalled for {}: {}", ago(quiet), parts.join("; "))}));
    }
    out
}

/// Follow waits-on links to the agent at the end of the chain -> (agent, true if the chain loops).
fn root(a: &Agent, agents: &[Agent], by: &BTreeMap<&str, usize>) -> (usize, bool) {
    let mut path = vec![by[a.name.as_str()]];
    while let Some(&next) = agents[*path.last().unwrap()].waits_on.first().and_then(|w| by.get(w.as_str())) {
        if path.contains(&next) {
            return (next, true);
        }
        path.push(next);
    }
    (*path.last().unwrap(), false)
}

fn blocker(r: &Agent, looped: bool) -> String {
    match r.state.as_str() {
        "waiting on you" => format!("{} waits on you ({})", r.name, r.detail),
        "stuck" => format!("{} is stuck ({})", r.name, r.detail),
        "exited" => format!("{} has exited (its session is closed)", r.name),
        "idle, work waiting" => format!("{} never started on its message ({})", r.name, r.detail),
        _ if looped => format!("{} and {} wait on each other", r.name, r.waits_on.first().map_or("", |w| w.as_str())),
        _ => format!("{} is idle with nothing to do", r.name),
    }
}

/// Working folders of running Claude Code and Codex processes, or None when that can't be told.
pub fn running_cwds() -> Option<BTreeSet<String>> {
    use std::process::Command;
    static AGENT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(^|/)(claude|codex|gemini|opencode|cursor-agent)(\s|$)").unwrap());
    // A listing that hangs counts as "can't be told".
    let run = |cmd: Command| crate::setup::run(cmd, None, std::time::Duration::from_secs(10)).ok().flatten();
    let mut cmd = Command::new("ps");
    cmd.args(["-axo", "pid=,command="]);
    let ps = run(cmd)?;
    let ps = String::from_utf8_lossy(&ps.stdout);
    let pids: Vec<&str> = util::lines(&ps)
        .into_iter()
        .filter_map(|line| {
            let mut words = line.trim_matches(char::is_whitespace).splitn(2, char::is_whitespace);
            let pid = words.next().filter(|p| !p.is_empty())?;
            AGENT.is_match(words.next().unwrap_or("").trim_start()).then_some(pid)
        })
        .collect();
    if pids.is_empty() {
        return Some(BTreeSet::new());
    }
    if Path::new("/proc").is_dir() {
        // Linux
        let cwd = |pid: &str| std::fs::read_link(format!("/proc/{pid}/cwd")).ok();
        return Some(pids.iter().filter_map(|p| cwd(p)).map(|p| p.to_string_lossy().into_owned()).collect());
    }
    // macOS: one lsof call for all of them
    let mut cmd = Command::new("lsof");
    cmd.args(["-a", "-d", "cwd", "-p", &pids.join(","), "-Fn"]);
    let lsof = run(cmd)?;
    let out = String::from_utf8_lossy(&lsof.stdout);
    Some(util::lines(&out).into_iter().filter_map(|l| l.strip_prefix('n')).map(String::from).collect())
}

/// One `collect` that polls and the brain's tick share: within `ttl` they get the same reading. Presses call `collect`.
pub(crate) struct LiveCollect {
    ttl: std::time::Duration,
    slot: Mutex<Option<LiveReading>>,
    #[cfg(test)]
    collects: std::sync::atomic::AtomicUsize,
}

/// (claude dir, codex dir), when it was read, the agents.
type LiveReading = ((PathBuf, PathBuf), Instant, Arc<Vec<Agent>>);

pub(crate) static LIVE: LazyLock<LiveCollect> = LazyLock::new(|| LiveCollect::new(std::time::Duration::from_secs(5)));

impl LiveCollect {
    pub(crate) fn new(ttl: std::time::Duration) -> LiveCollect {
        #[cfg(test)]
        return LiveCollect { ttl, slot: Mutex::default(), collects: Default::default() };
        #[cfg(not(test))]
        LiveCollect { ttl, slot: Mutex::default() }
    }

    /// The kept reading of these dirs when it is younger than `ttl` at `at`, else a new one. The lock is held while
    /// reading, so callers at the same moment wait for one reading instead of each running `ps` and `lsof`.
    pub(crate) fn get(&self, claude: &Path, codex: &Path, now: Timestamp, at: Instant) -> Arc<Vec<Agent>> {
        let mut slot = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(((c, x), when, got)) = slot.as_ref()
            && c == claude
            && x == codex
            && at.saturating_duration_since(*when) < self.ttl
        {
            return got.clone();
        }
        #[cfg(test)]
        self.collects.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let got = Arc::new(collect(claude, codex, now, 12.0, false, running_cwds().as_ref(), None));
        *slot = Some(((claude.into(), codex.into()), at, got.clone()));
        got
    }
}

/// A UTC time as `2027-01-15T08:00:00.123456+00:00` (microseconds only when there are any).
fn isoformat(t: Timestamp) -> String {
    let fmt = if t.subsec_nanosecond() / 1000 != 0 { "%Y-%m-%dT%H:%M:%S%.6f+00:00" } else { "%Y-%m-%dT%H:%M:%S+00:00" };
    t.strftime(fmt).to_string()
}

/// F9: decisions that are truly the owner's, each with how long it has waited and which agents it holds up.
pub fn owner_queue(agents: &[Agent], now: Timestamp) -> Vec<Value> {
    let by: BTreeMap<&str, usize> = agents.iter().enumerate().map(|(i, a)| (a.name.as_str(), i)).collect();
    let mut blocks: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for a in agents {
        if !a.waits_on.is_empty() && a.waits_on != ["you"] {
            let (r, _) = root(a, agents, &by);
            if !std::ptr::eq(&agents[r], a) && agents[r].state == "waiting on you" {
                blocks.entry(&agents[r].name).or_default().push(&a.name);
            }
        }
    }
    let mut items: Vec<(usize, i64, Value)> = vec![];
    for a in agents.iter().filter(|a| a.state == "waiting on you") {
        let Some(since) = a.ask_since.or(a.last) else { continue };
        let mut held = blocks.get(a.name.as_str()).cloned().unwrap_or_default();
        held.sort();
        let seconds = secs(now, since) as i64;
        let kind = if a.ask_kind.is_empty() { "an answer" } else { &a.ask_kind };
        let key = format!("{}|{}|{}", a.name, a.ask_kind, isoformat(since));
        items.push((
            held.len(),
            seconds,
            json!({"agent": a.name, "kind": kind, "seconds": seconds, "blocks": held, "key": key}),
        ));
    }
    items.sort_by_key(|(n, s, _)| (std::cmp::Reverse(*n), std::cmp::Reverse(*s)));
    items.into_iter().map(|x| x.2).collect()
}

pub fn now_utc() -> Timestamp {
    // The replay harness pins the clock.
    std::env::var("ASSIEME_NOW").ok().and_then(|v| v.parse().ok()).unwrap_or_else(Timestamp::now)
}
/// (headline, alerts).
pub fn summary(agents: &[Agent]) -> (String, Vec<String>) {
    let head: Vec<String> = ORDER
        .iter()
        .map(|s| (s, agents.iter().filter(|a| a.state == *s).count()))
        .filter(|(_, n)| *n > 0)
        .map(|(s, n)| format!("{n} {s}"))
        .collect();
    let head = if head.is_empty() { "no active agents".into() } else { head.join(", ") };
    let alerts = agents
        .iter()
        .filter(|a| ORDER[..3].contains(&a.state.as_str()))
        .map(|a| format!("{}: {} ({})", a.state, a.name, a.detail))
        .collect();
    (head, alerts)
}

/// F5, F6, F7 and F10 as they stand right now: each one says what, why and the fix.
pub(crate) fn warnings(agents: &[Agent], now: Timestamp) -> Vec<Value> {
    let since = now - jiff::SignedDuration::from_hours(detect::BOX_LIVE_HOURS);
    let boxes = crate::adapters::box_metrics(&crate::adapters::box_path(), since);
    let mut out = detect::live_findings(agents, now);
    out.extend(detect::box_findings(&boxes));
    out
}

pub fn to_json(agents: &[Agent], now: Timestamp) -> String {
    let (head, alerts) = summary(agents);
    let out = json!({"at": now.strftime("%Y-%m-%dT%H:%M:%SZ").to_string(), "summary": head, "alerts": alerts,
                     "queue": owner_queue(agents, now), "stalls": stalls(agents, now),
                     "warnings": warnings(agents, now),
                     "agents": agents.iter().map(|a| a.as_dict(now)).collect::<Vec<_>>()});
    serde_json::to_string_pretty(&out).unwrap_or_default()
}

pub fn to_text(agents: &[Agent], now: Timestamp) -> String {
    let (head, alerts) = summary(agents);
    let at = now.to_zoned_datetime(jiff::tz::TimeZone::system()).strftime("%H:%M");
    let mut lines = vec![format!("assieme status  {at}  {head}")];
    lines.extend(stalls(agents, now).iter().map(|s| format!("  !! {}", s["text"].as_str().unwrap_or(""))));
    lines.extend(alerts.iter().map(|x| format!("  ! {x}")));
    lines.extend(warnings(agents, now).iter().map(|w| format!("  ! {}", w["line"].as_str().unwrap_or(""))));
    lines.push(String::new());
    lines.extend(table(agents, now));
    lines.join("\n") + "\n"
}

/// The agents as columns. The person's own herdr is not read any more, so its column is gone.
pub fn table(agents: &[Agent], now: Timestamp) -> Vec<String> {
    let mut rows = vec![["STATE".to_string(), "AGENT".into(), "FOR".into(), "DETAIL".into()]];
    for a in agents {
        let since = a.last.map_or(0.0, |t| secs(now, t));
        rows.push([a.state.clone(), a.name.clone(), ago(since), a.detail.clone()]);
    }
    let width = |i: usize| rows.iter().map(|r| r[i].chars().count()).max().unwrap_or(0);
    let widths: Vec<usize> = (0..3).map(width).collect();
    rows.iter()
        .map(|r| {
            let cells: Vec<String> = r[..3].iter().zip(&widths).map(|(c, w)| format!("{c:<w$}")).collect();
            format!("{}  {}", cells.join("  "), r[3])
        })
        .collect()
}

#[cfg(test)]
mod first_row_tests {
    use super::*;

    fn write(bytes: &[u8]) -> (tempfile::TempDir, PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("log.jsonl");
        std::fs::write(&p, bytes).unwrap();
        (d, p)
    }

    #[test]
    fn first_row_reads_only_the_first_line() {
        let mut b = br#"{"type":"session_meta","payload":{"cwd":"/x"}}"#.to_vec();
        b.push(b'\n');
        b.extend(std::iter::repeat_n(b'x', 5 * 1024 * 1024));
        let (_d, p) = write(&b);
        FIRST_ROW_BYTES.with(|c| c.set(u64::MAX));
        assert_eq!(first_row(&p).unwrap(), json!({"type":"session_meta","payload":{"cwd":"/x"}}));
        assert!(FIRST_ROW_BYTES.with(|c| c.get()) < 64 * 1024);
    }

    #[test]
    fn first_row_without_line_end_is_parsed() {
        let (_d, p) = write(br#"{"a":1}"#);
        assert_eq!(first_row(&p).unwrap(), json!({"a":1}));
    }

    #[test]
    fn first_row_over_the_cap_is_empty_object() {
        let mut b = b"{\"a\":\"".to_vec();
        b.extend(std::iter::repeat_n(b'x', FIRST_ROW_MAX as usize));
        b.extend(b"\"}");
        let (_d, p) = write(&b);
        assert_eq!(first_row(&p).unwrap(), json!({}));
    }

    #[test]
    fn first_row_keeps_today_s_decoding() {
        let b = b"{\"a\":\"x\xffy\"}\r\n{\"b\":2}\n".to_vec();
        let (_d, p) = write(&b);
        let text = decode_ignore(&b);
        let want = loads(crate::adapters::text_lines(&text)[0]).unwrap();
        assert_eq!(first_row(&p).unwrap(), want);
        assert_eq!(want, json!({"a":"xy"}));
    }
}

#[cfg(test)]
mod collect_cache_tests {
    use super::*;

    fn at(min_ago: i64) -> String {
        (now_utc() - jiff::SignedDuration::from_mins(min_ago)).to_string()
    }

    fn write(path: &Path, rows: &[Value]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, rows.iter().map(|r| format!("{r}\n")).collect::<String>()).unwrap();
    }

    fn append(path: &Path, row: Value) {
        use std::io::Write;
        writeln!(std::fs::File::options().append(true).open(path).unwrap(), "{row}").unwrap();
    }

    fn user(cwd: &Path) -> Value {
        json!({"type": "user", "timestamp": at(10), "cwd": cwd, "message": {"role": "user", "content": "go"}})
    }

    fn done() -> Value {
        json!({"type": "assistant", "timestamp": at(9), "message": {"content": [{"type": "text", "text": "ok"}],
               "stop_reason": "end_turn"}})
    }

    fn bash(cmd: &str) -> Value {
        json!({"type": "assistant", "timestamp": at(8), "message": {"content": [{"type": "tool_use", "id": "t1",
               "name": "Bash", "input": {"command": cmd}}], "stop_reason": "tool_use"}})
    }

    /// Only a log's last part is read, so the folder it started in comes from its first rows.
    #[test]
    fn a_long_log_keeps_the_folder_it_started_in_after_the_shell_moved() {
        let d = tempfile::tempdir().unwrap();
        let (start, now) = (d.path().join("work"), d.path().join("work/app"));
        let p = d.path().join("claude/-a-one/s1.jsonl");
        let mut long = user(&now);
        long["message"]["content"] = json!("x".repeat(TAIL_BYTES as usize));
        write(&p, &[json!({"type": "summary"}), user(&start), long, user(&now), done()]);
        let (a, _) = claude_log(&p, false, false, &|_: &str| (vec![], vec![])).unwrap();
        assert_eq!(a.cwd.as_deref(), now.to_str());
        assert_eq!(a.started_in.as_deref(), start.to_str());
    }

    fn claude(root: &Path, project: &str, cwd: &Path) -> PathBuf {
        let p = root.join("claude").join(project).join("s1.jsonl");
        write(&p, &[user(cwd), done()]);
        write(&root.join("claude").join(project).join("s1/subagents/agent-a.jsonl"), &[user(cwd), bash("ls")]);
        p
    }

    fn codex(root: &Path, file: &str, cwd: &Path, id: &str, source: Value) -> PathBuf {
        let p = root.join("codex/2026/12/08").join(file);
        let meta = json!({"type": "session_meta", "payload": {"id": id, "cwd": cwd, "source": source}});
        let row = |m, t: &str| json!({"timestamp": at(m), "type": "event_msg", "payload": {"type": t}});
        write(&p, &[meta, row(7, "task_started"), row(6, "task_complete")]);
        p
    }

    fn run(root: &Path, rules: Option<&RulesFor>) -> Vec<Agent> {
        collect(&root.join("claude"), &root.join("codex"), now_utc(), 12.0, false, None, rules)
    }

    fn view(agents: &[Agent]) -> Value {
        Value::Array(
            agents
                .iter()
                .map(|a| {
                    json!([
                        a.name,
                        a.source,
                        a.state,
                        a.detail,
                        a.last.map(|t| t.to_string()),
                        a.cwd,
                        view(&a.children)
                    ])
                })
                .collect(),
        )
    }

    fn reads() -> usize {
        READS.with(|c| c.get())
    }

    /// Two Claude projects with a subagent each and two Codex threads, one the other's subagent.
    fn six(root: &Path) {
        let cwd = root.join("work");
        claude(root, "-a-one", &cwd);
        claude(root, "-a-two", &cwd);
        codex(root, "rollout-1.jsonl", &cwd, "th1", json!("cli"));
        let spawn = json!({"subagent": {"thread_spawn": {"parent_thread_id": "th1"}}});
        codex(root, "rollout-2.jsonl", &cwd, "th2", spawn);
    }

    #[test]
    fn collect_twice_is_identical() {
        let d = tempfile::tempdir().unwrap();
        six(d.path());
        codex(d.path(), "rollout-3.jsonl", &d.path().join("work"), "th3", json!({"subagent": {"other": "review"}}));
        let first = view(&run(d.path(), None));
        assert_eq!(first.as_array().unwrap().len(), 4);
        assert_eq!(first, view(&run(d.path(), None)));
    }

    #[test]
    fn collect_reads_an_unchanged_file_once() {
        let d = tempfile::tempdir().unwrap();
        six(d.path());
        let before = reads();
        run(d.path(), None);
        run(d.path(), None);
        assert_eq!(reads() - before, 6);
    }

    #[test]
    fn collect_rereads_a_grown_file() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("claude/-a-one/s1.jsonl");
        write(&p, &[user(&d.path().join("work")), done()]);
        assert_eq!(run(d.path(), None)[0].state, "idle");
        append(&p, json!({"type": "user", "timestamp": at(1), "message": {"role": "user", "content": "more"}}));
        assert_eq!(run(d.path(), None)[0].state, "working");
    }

    #[test]
    fn collect_rereads_after_a_rule_change() {
        let d = tempfile::tempdir().unwrap();
        let cwd = d.path().join("work");
        let settings = cwd.join(".claude/settings.json");
        write(&settings, &[json!({"permissions": {"deny": ["Bash(zzqx-frob:*)"]}})]);
        let p = d.path().join("claude/-a-one/s1.jsonl");
        let refusal = json!({"type": "user", "timestamp": at(7), "message": {"content": [{"type": "tool_result",
            "tool_use_id": "t1", "is_error": true,
            "content": "Permission to use Bash with command zzqx-frob x has been denied."}]}});
        write(&p, &[user(&cwd), bash("zzqx-frob x"), refusal]);
        codex(d.path(), "rollout-1.jsonl", &cwd, "th1", json!("cli"));
        let why = |agents: Vec<Agent>| {
            agents.iter().find(|a| a.source == "claude-code").unwrap().refused.iter().map(|r| r.2.clone()).collect()
        };
        let first: Vec<String> = why(run(d.path(), None));
        assert!(first[0].starts_with("deny rule `Bash(zzqx-frob:*)`"), "{first:?}");
        std::fs::write(&settings, "{}").unwrap();
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(10);
        std::fs::File::options().write(true).open(&settings).unwrap().set_modified(later).unwrap();
        let before = reads();
        let second: Vec<String> = why(run(d.path(), None));
        assert_eq!(second, ["deny rule (not found in readable settings)"]);
        assert_eq!(reads() - before, 1, "only the Claude log is read again");
    }

    #[test]
    fn collect_rereads_after_heavy_txt_changes() {
        let d = tempfile::tempdir().unwrap();
        let cwd = d.path().join("work");
        write(&d.path().join("claude/-a-one/s1.jsonl"), &[user(&cwd), bash("zzqx-build all")]);
        assert!(run(d.path(), None)[0].heavy.is_empty());
        std::fs::create_dir_all(cwd.join(".assieme")).unwrap();
        std::fs::write(cwd.join(".assieme/heavy.txt"), "zzqx-build\n").unwrap();
        assert_eq!(run(d.path(), None)[0].heavy.len(), 1);
    }

    /// The log at `p` rewritten by `change`, keeping its mtime, so only the size or the inode can tell.
    fn rewritten(root: &Path, p: &Path, change: impl FnOnce()) {
        let t = std::fs::metadata(p).unwrap().modified().unwrap();
        assert_eq!(run(root, None)[0].state, "idle");
        change();
        std::fs::File::options().write(true).open(p).unwrap().set_modified(t).unwrap();
        let none = |_: &str| -> Vec<(String, String)> { vec![] };
        let got = run(root, None);
        assert_eq!(got[0].state, "working");
        assert_eq!(view(&got), view(&run(root, Some(&none))));
    }

    #[test]
    fn collect_rereads_a_file_replaced_by_another() {
        let d = tempfile::tempdir().unwrap();
        let (p, cwd) = (d.path().join("claude/-a-one/s1.jsonl"), d.path().join("work"));
        write(&p, &[user(&cwd), done()]);
        rewritten(d.path(), &p, || {
            let other = std::fs::read_to_string(&p).unwrap().replace("end_turn", "tool_use"); // the same length
            let tmp = d.path().join("new.jsonl");
            std::fs::write(&tmp, other).unwrap();
            assert_eq!(std::fs::metadata(&tmp).unwrap().len(), std::fs::metadata(&p).unwrap().len());
            std::fs::rename(&tmp, &p).unwrap();
        });
    }

    #[test]
    fn collect_rereads_a_file_rewritten_shorter() {
        let d = tempfile::tempdir().unwrap();
        let (p, cwd) = (d.path().join("claude/-a-one/s1.jsonl"), d.path().join("work"));
        write(&p, &[user(&cwd), done()]);
        rewritten(d.path(), &p, || std::fs::write(&p, format!("{}\n", user(&cwd))).unwrap());
    }

    #[test]
    fn rules_are_stamped_before_they_are_loaded() {
        let d = tempfile::tempdir().unwrap();
        let cwd = d.path().join("work");
        let settings = cwd.join(".claude/settings.json");
        write(&settings, &[json!({"permissions": {"deny": ["Bash(zzqx-frob:*)"]}})]);
        let before = stat(&settings);
        let cache: Mutex<BTreeMap<String, Stamped>> = Mutex::default();
        let user = d.path().join("user.json");
        let once =
            |cwd: &str| cache.lock().unwrap().entry(cwd.into()).or_insert_with(|| rules_stamped(cwd, &user)).clone();
        once(cwd.to_str().unwrap());
        std::fs::write(&settings, "{\"permissions\": {\"deny\": []}}").unwrap();
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(10);
        std::fs::File::options().write(true).open(&settings).unwrap().set_modified(later).unwrap();
        // a later log asking within the same call gets the rules loaded before the write, and their mtime
        let stamp = RefCell::default();
        assert_eq!(recording(&once, &stamp)(cwd.to_str().unwrap()).len(), 1);
        assert!(stamp.borrow().contains(&(settings.clone(), before)));
        assert_ne!(stat(&settings), before);
    }

    #[test]
    fn collect_with_own_rules_bypasses_the_cache() {
        let d = tempfile::tempdir().unwrap();
        six(d.path());
        let none = |_: &str| -> Vec<(String, String)> { vec![] };
        let before = reads();
        run(d.path(), Some(&none));
        run(d.path(), Some(&none));
        assert_eq!(reads() - before, 12);
    }

    #[test]
    fn live_collect_reuses_within_ttl() {
        let (d, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        six(d.path());
        six(other.path());
        let live = LiveCollect::new(std::time::Duration::from_secs(5));
        let get = |root: &Path, at| live.get(&root.join("claude"), &root.join("codex"), now_utc(), at);
        let t0 = Instant::now();
        let first = get(d.path(), t0);
        assert!(Arc::ptr_eq(&first, &get(d.path(), t0 + std::time::Duration::from_secs(4))));
        let later = get(d.path(), t0 + std::time::Duration::from_secs(6));
        assert!(!Arc::ptr_eq(&first, &later));
        assert!(!Arc::ptr_eq(&later, &get(other.path(), t0 + std::time::Duration::from_secs(6))));
        assert_eq!(live.collects.load(std::sync::atomic::Ordering::Relaxed), 3);
    }

    #[test]
    fn live_collect_is_single_flight() {
        let d = tempfile::tempdir().unwrap();
        six(d.path());
        let live = LiveCollect::new(std::time::Duration::from_secs(5));
        let (start, t0) = (std::sync::Barrier::new(2), Instant::now());
        let got: Vec<Arc<Vec<Agent>>> = std::thread::scope(|s| {
            let one = || {
                start.wait();
                live.get(&d.path().join("claude"), &d.path().join("codex"), now_utc(), t0)
            };
            let threads = [s.spawn(one), s.spawn(one)];
            threads.map(|t| t.join().unwrap()).into()
        });
        assert_eq!(live.collects.load(std::sync::atomic::Ordering::Relaxed), 1);
        assert!(Arc::ptr_eq(&got[0], &got[1]));
    }

    #[test]
    fn transcripts_lists_two_sessions_in_one_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let cwd = root.join("work");
        let one = claude(root, "-a-one", &cwd);
        let two = root.join("claude/-a-one/s2.jsonl");
        write(&two, &[user(&cwd), done()]);
        let mut got: Vec<_> = transcripts(&root.join("claude"), &root.join("codex"), now_utc(), 1.0)
            .into_iter()
            .map(|(p, s, c)| (p, s, c.unwrap()))
            .collect();
        got.sort();
        let cwd = cwd.to_string_lossy().into_owned();
        assert_eq!(got, vec![(one, "claude-code".into(), cwd.clone()), (two, "claude-code".into(), cwd)]);
        assert_eq!(run(root, None).len(), 1);
    }

    #[test]
    fn transcripts_skips_subagents_and_internal_codex_kinds() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let cwd = root.join("work");
        let main = claude(root, "-a-one", &cwd); // also writes a subagents/ log
        let cli = codex(root, "rollout-1.jsonl", &cwd, "th1", json!("cli"));
        codex(root, "rollout-2.jsonl", &cwd, "th2", json!({"subagent": {"thread_spawn": {"parent_thread_id": "th1"}}}));
        codex(root, "rollout-3.jsonl", &cwd, "th3", json!({"subagent": {"other": "guardian"}}));
        // another internal kind is an agent of its own in `collect`, so the ladder watches it too
        let review = codex(root, "rollout-4.jsonl", &cwd, "th4", json!({"subagent": {"other": "review"}}));
        let mut got: Vec<_> =
            transcripts(&root.join("claude"), &root.join("codex"), now_utc(), 1.0).into_iter().map(|t| t.0).collect();
        got.sort();
        let mut want = vec![main, cli, review];
        want.sort();
        assert_eq!(got, want);
    }
}

#[cfg(test)]
mod reader_tests {
    use super::*;

    fn rows(lines: &[Value]) -> Vec<Map<String, Value>> {
        lines.iter().map(|l| l.as_object().unwrap().clone()).collect()
    }

    fn claude(lines: &[Value]) -> Agent {
        let mut a = Agent::new("b", "claude", Path::new("/x.jsonl"));
        read_claude(&mut a, &rows(lines), false, &|_: &str| vec![], &RefCell::new(vec![])).unwrap();
        a
    }

    fn moved(ts: &str, task: &str) -> [Value; 3] {
        [
            json!({"type": "assistant", "timestamp": ts, "message": {"stop_reason": "tool_use", "content": [
                {"type": "tool_use", "id": "u1", "name": "Bash", "input": {"command": "cargo test -p brain"}}]}}),
            json!({"type": "user", "timestamp": ts, "toolUseResult": {"backgroundTaskId": task, "backgroundOutputPath": "/tmp/o"},
                "message": {"content": [{"type": "tool_result", "tool_use_id": "u1", "content": "moved to the background"}]}}),
            json!({"type": "assistant", "timestamp": ts, "message": {"stop_reason": "end_turn", "content": [
                {"type": "text", "text": "I'll commit once it passes."}]}}),
        ]
    }

    #[test]
    fn a_shell_moved_to_the_background_stays_open_until_it_ends_or_is_stopped() {
        let a = claude(&moved("2026-12-08T21:41:48Z", "bjg"));
        assert_eq!(a.state, "idle");
        assert_eq!(a.background.len(), 1, "{a:?}");
        assert_eq!((a.background[0].0.as_str(), a.background[0].2.as_str()), ("bjg", "cargo test -p brain"));

        let done = json!({"type": "user", "timestamp": "2026-12-08T22:18:54Z",
            "message": {"content": "<task-notification>\n<task-id>bjg</task-id>\n<status>completed</status>"}});
        assert_eq!(claude(&[moved("2026-12-08T21:41:48Z", "bjg").as_slice(), &[done]].concat()).background, vec![]);

        // mid-turn, Claude Code queues the notes as an attachment (with queue-operation rows); one note can name two shells
        let queued = [
            json!({"type": "queue-operation", "operation": "enqueue", "timestamp": "2026-12-08T22:18:54.604Z",
                "content": "<task-notification>\n<task-id>bjg</task-id>"}),
            json!({"type": "attachment", "timestamp": "2026-12-08T22:18:54.736Z", "attachment": {"type": "queued_command",
                "prompt": "<task-notification>\n<task-id>bjg</task-id>\n<status>completed</status>\n</task-notification>\n\
                    <task-notification>\n<task-id>b2</task-id>\n<status>completed</status>\n</task-notification>"}}),
        ];
        let two =
            [moved("2026-12-08T21:41:48Z", "bjg").as_slice(), &moved("2026-12-08T21:41:49Z", "b2"), &queued].concat();
        assert_eq!(claude(&two).background, vec![]);

        let stop = json!({"type": "assistant", "timestamp": "2026-12-08T22:38:51Z", "message": {"stop_reason": "tool_use",
            "content": [{"type": "tool_use", "id": "u2", "name": "TaskStop", "input": {"task_id": "bjg"}}]}});
        assert_eq!(claude(&[moved("2026-12-08T21:41:48Z", "bjg").as_slice(), &[stop]].concat()).background, vec![]);
    }

    #[test]
    fn a_codex_code_mode_script_counts_the_commands_inside_it() {
        let js = "const r = await tools.exec_command({cmd: \"cargo test -p brain\"});\ntext(await r.output);";
        let mut a = Agent::new("c", "codex", Path::new("/x.jsonl"));
        let row = json!({"type": "response_item", "timestamp": "2026-12-08T21:00:00Z",
            "payload": {"type": "custom_tool_call", "name": "exec", "call_id": "c1", "input": js}});
        read_codex(&mut a, &rows(&[row]), false, &RefCell::new(vec![])).unwrap();
        assert_eq!(a.cmds, ["cargo test -p brain"]);
        let js = "const cmd = 'cargo test';\nconst note = 'run the tests now';\nawait tools.exec_command({cmd});";
        let mut a = Agent::new("c", "codex", Path::new("/x.jsonl"));
        let row = json!({"type": "response_item", "timestamp": "2026-12-08T21:00:00Z",
            "payload": {"type": "custom_tool_call", "name": "exec", "call_id": "c1", "input": js}});
        read_codex(&mut a, &rows(&[row]), false, &RefCell::new(vec![])).unwrap();
        assert_eq!(a.cmds, [js], "a string that is not passed as cmd is no command");
    }

    fn actions(source: &str, lines: &[Value]) -> Vec<String> {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("log.jsonl");
        std::fs::write(&path, lines.iter().map(|l| format!("{l}\n")).collect::<String>()).unwrap();
        recent_actions(&path, source, false, 10).into_iter().map(|(_, t)| t).collect()
    }

    /// §25: repeats fold, and commits and test runs are named, with the test run's count from its output.
    #[test]
    fn steps_fold_and_name_commits_and_test_runs() {
        let ts = "2026-12-11T14:00:00Z";
        let call = |id: &str, cmd: &str| {
            json!({"type": "assistant", "timestamp": ts, "message": {"content": [
            {"type": "tool_use", "id": id, "name": "Bash", "input": {"command": cmd}}]}})
        };
        let result = |id: &str, text: &str| {
            json!({"type": "user", "timestamp": ts, "message": {"content": [
            {"type": "tool_result", "tool_use_id": id, "content": text}]}})
        };
        let edit = |id: &str, file: &str| {
            json!({"type": "assistant", "timestamp": ts, "message": {"content": [
            {"type": "tool_use", "id": id, "name": "Edit", "input": {"file_path": file}}]}})
        };
        let lines = [
            call("a", "git status"),
            call("b", "git diff"),
            call("c", "git log -3"),
            call("d", "git add -A"),
            edit("e", "/w/a.rs"),
            edit("f", "/w/b.rs"),
            call("g", "cargo test -p brain"),
            result("g", "test result: ok. 700 passed; 0 failed\ntest result: ok. 8 passed; 0 failed"),
            call("h", "git commit -m 'Fold steps'"),
        ];
        assert_eq!(
            actions("claude", &lines),
            ["Committed", "Ran the tests: 708 passed", "Edited b.rs", "Edited a.rs", "Ran git 4 times"]
        );
        assert_eq!(
            test_counts("Test Files  12 passed (12)\n      Tests  706 passed | 2 failed (708)").as_deref(),
            Some("706 passed, 2 failed")
        );
        assert_eq!(test_counts("no tests ran"), None);
        let codex = [
            json!({"timestamp": ts, "type": "response_item", "payload": {"type": "function_call", "name": "exec_command",
                "call_id": "c1", "arguments": "{\"cmd\": \"npm test\"}"}}),
            json!({"timestamp": ts, "type": "response_item", "payload": {"type": "function_call_output", "call_id": "c1",
                "output": "Tests: 1 failed, 41 passed, 42 total"}}),
        ];
        assert_eq!(actions("codex", &codex), ["Ran the tests: 41 passed, 1 failed"]);
    }

    /// Row 45: Codex 0.174 logs each command inside a JavaScript `exec` script; the list shows those commands.
    #[test]
    fn a_codex_code_mode_script_lists_the_commands_it_ran() {
        let js = "const a = await tools.exec_command({cmd: \"cargo fmt --check\"});\n\
                  const b = await tools.exec_command({cmd: \"ls src\"});\ntext(a.output + b.output);";
        let row = |input: &str| {
            json!({"type": "response_item", "timestamp": "2026-03-02T09:10:00Z",
            "payload": {"type": "custom_tool_call", "name": "exec", "call_id": "c1", "input": input}})
        };
        assert_eq!(actions("codex", &[row(js)]), ["Ran ls", "Ran cargo"]);
        assert_eq!(actions("codex", &[row("text('no commands here');")]), Vec::<String>::new());
    }

    /// Row 48: a background shell's notice is no note from a subagent; a stopped or failed one says so.
    #[test]
    fn a_task_notice_says_which_kind_of_task_ended_and_how() {
        let note = |summary: &str, status: &str, extra: &str| {
            json!({"type": "user", "timestamp": "2026-03-02T09:14:00Z",
            "message": {"content": format!("<task-notification>\n<task-id>k7</task-id>\n<status>{status}</status>\n\
                <summary>{summary}</summary>\n{extra}</task-notification>")}})
        };
        let shell = "Background command \"Run the slow suite\" completed (exit code 0)";
        let agent = "Agent \"Draft the changelog\" completed";
        let cases = [
            (note(shell, "completed", ""), "Background command finished"),
            (note("Background shell \"Watch the build\" was stopped", "killed", ""), "Background command stopped"),
            (
                note("Background command \"Run the slow suite\" failed with exit code 1", "failed", ""),
                "Background command failed",
            ),
            (note(agent, "completed", "<result>Drafted.</result>\n"), "Took a note from subagent"),
            (note("Agent \"Draft the changelog\" was stopped", "killed", ""), "Subagent stopped"),
            (note("Agent \"Draft the changelog\" failed", "failed", ""), "Subagent failed"),
            (note("Background agent \"Draft\" was stopped", "stopped", ""), "Subagent stopped"),
            (
                json!({"type": "user", "timestamp": "2026-03-02T09:14:00Z", "message": {"content":
                "<task-notification>\n<task-id>m1</task-id>\n<summary>Monitor event: \"Watch the queue\"</summary>\n<event>3 jobs left</event>\n</task-notification>"}}),
                "Background watch sent an update",
            ),
        ];
        for (row, want) in cases {
            assert_eq!(actions("claude-code", &[row.clone()]), [want], "{row}");
        }
        // a Monitor call's notice with no status and no event, whose summary doesn't name it
        let watch = json!({"type": "assistant", "timestamp": "2026-03-02T09:13:00Z", "message": {"content": [
            {"type": "tool_use", "id": "w9", "name": "Monitor", "input": {"command": "tail -f queue.log"}}]}});
        let quiet = json!({"type": "user", "timestamp": "2026-03-02T09:14:00Z", "message": {"content":
            "<task-notification>\n<task-id>m2</task-id>\n<tool-use-id>w9</tool-use-id>\n<summary>Watch \"queue\" timed out</summary>\n</task-notification>"}});
        assert_eq!(actions("claude-code", &[watch, quiet]), ["Background watch finished"]);
    }
}
