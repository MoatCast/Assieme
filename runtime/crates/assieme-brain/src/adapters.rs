//! Adapters: turn one tool's local logs into Sessions. Each takes (root, since, show_text) and yields Sessions.
//! Wake markers (Assieme's `asm`, herdr `hc`, Claude Code Agent Teams, task notifications) are shared: any adapter
//! whose transport carries user-turn text runs it through [`wake_sender`].
use crate::detect;
use crate::model::{HUMAN, parse_ts};
use crate::prelude::*;
use crate::status::{Stamp, Stamped};
use crate::util;
use regex::Regex;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::time::SystemTime;

/// A row in a shape the reader cannot use (a field of the wrong type): the log it is in is skipped, never the whole read.
#[derive(Debug)]
pub(crate) struct Bad;

pub(crate) type Read<T> = Result<T, Bad>;

/// Deny rules: (rule, file).
type Rules = Vec<(String, String)>;

static WAKE_MARKERS: LazyLock<Vec<(Regex, &'static str, bool)>> = LazyLock::new(|| {
    [
        (r#"<asm from="(?:\S+ )?([\w./-]+)""#, "asm", true), // Assieme's runtime
        (r#"<hc from="(?:\S+ )?([\w./-]+)""#, "hc", true),   // <hc from="t2">, or "<term> <name>"
        (r#"<teammate-message teammate_id="([\w.-]+)""#, "team", true), // Claude Code Agent Teams
        (r"^\s*<task-notification>", "notify", false),       // a background subagent finished
    ]
    .into_iter()
    .map(|(rx, channel, named)| (Regex::new(rx).unwrap(), channel, named))
    .collect()
});

/// Codex: sandbox or approval refusal in a tool's output.
pub(crate) static CODEX_REFUSED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)sandbox_apply: Operation not permitted|rejected by (the )?(user|policy)|approval (was )?denied")
        .unwrap()
});

static ASSIGNMENT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\w+=").unwrap());

/// User-turn text -> (sender, channel). Unmarked text is a person typing.
pub fn wake_sender(text: &str) -> (String, String) {
    for (rx, channel, named) in WAKE_MARKERS.iter() {
        if let Some(m) = rx.captures(text) {
            let sender = if *named { m[1].to_string() } else { "subagent".into() };
            return (sender, channel.to_string());
        }
    }
    (HUMAN.into(), HUMAN.into())
}

/// The program a shell command runs. Never a leading `API_KEY=...`: that can be a secret.
pub fn program(command: &str) -> String {
    util::words(command).into_iter().find(|w| !ASSIGNMENT.is_match(w)).map(util::base_name).unwrap_or_default().into()
}

/// A refused call -> a short label. Only the program name unless show_text: arguments can hold secrets.
pub fn command_label(tool: &str, command: &str, show_text: bool) -> String {
    if command.is_empty() {
        return tool.into();
    }
    let shown = if show_text {
        util::words(command).into_iter().take(3).collect::<Vec<_>>().join(" ").chars().take(60).collect()
    } else {
        program(command)
    };
    format!("{tool}: {shown}")
}

/// A Codex call's label: the first command its `exec` script runs, or the tool the script calls.
pub(crate) fn codex_label(tool: &str, command: &str, show_text: bool) -> String {
    if tool != "exec" {
        return command_label(tool, command, show_text);
    }
    match (crate::shell::commands_of(Some(command)).first(), crate::shell::tools_of(command).first()) {
        (Some(c), _) => command_label(tool, c, show_text),
        (None, Some(t)) => format!("{tool}: {t}"),
        _ => command_label(tool, command, show_text),
    }
}

/// The last part of a path.
/// A file's text: bytes that are not UTF-8 are dropped.
pub(crate) fn decode_ignore(bytes: &[u8]) -> String {
    bytes.utf8_chunks().map(|c| c.valid()).collect()
}

/// The lines of a text, each with its line end: `\n`, `\r` and `\r\n` end a line.
pub(crate) fn text_lines(text: &str) -> Vec<&str> {
    let mut out = vec![];
    let (b, mut start, mut i) = (text.as_bytes(), 0, 0);
    while i < b.len() {
        if b[i] == b'\n' || b[i] == b'\r' {
            let end = if b[i] == b'\r' && b.get(i + 1) == Some(&b'\n') { i + 2 } else { i + 1 };
            out.push(&text[start..end]);
            (start, i) = (end, end);
        } else {
            i += 1;
        }
    }
    if start < b.len() {
        out.push(&text[start..]);
    }
    out
}

/// One JSON value from a line that may carry its line end.
pub(crate) fn loads(line: &str) -> Option<Value> {
    util::parse_json(line.trim_matches([' ', '\t', '\n', '\r'])).ok()
}

/// The JSON objects of a JSONL file, skipping lines that are not objects.
pub fn rows(path: &Path) -> Vec<Map<String, Value>> {
    try_rows(path).unwrap_or_default()
}

pub(crate) fn try_rows(path: &Path) -> std::io::Result<Vec<Map<String, Value>>> {
    read_failed();
    let rows = rows_iter(path)?.collect();
    if read_failed() {
        return Err(std::io::Error::other("the read failed part-way"));
    }
    Ok(rows)
}

/// [`try_rows`] one line at a time; a read error part-way ends the stream.
pub(crate) fn rows_iter(path: &Path) -> std::io::Result<impl Iterator<Item = Map<String, Value>>> {
    use std::io::BufRead;
    let mut f = std::io::BufReader::new(std::fs::File::open(path)?);
    let mut buf = vec![];
    Ok(std::iter::from_fn(move || {
        buf.clear();
        match f.read_until(b'\n', &mut buf) {
            Ok(n) => (n > 0).then(|| chunk_rows(&buf)),
            Err(_) => {
                READ_FAILED.set(true);
                None
            }
        }
    })
    .flatten())
}

// Set when a stream on this thread ended on a read error: its partial reading must not be kept.
thread_local!(static READ_FAILED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });

/// Whether a stream ended on a read error since the last call.
fn read_failed() -> bool {
    READ_FAILED.replace(false)
}

/// The JSON objects of one newline-ended chunk, which can hold several lines (lone `\r` splits).
pub(crate) fn chunk_rows(buf: &[u8]) -> Vec<Map<String, Value>> {
    let text = decode_ignore(buf);
    text_lines(&text).into_iter().filter_map(loads).filter_map(into_object).collect()
}

pub(crate) fn into_object(v: Value) -> Option<Map<String, Value>> {
    match v {
        Value::Object(o) => Some(o),
        _ => None,
    }
}

/// An object, or None for a value that is missing or empty; any other value makes the row bad.
pub(crate) fn or_obj(v: Option<&Value>) -> Read<Option<&Map<String, Value>>> {
    match v {
        Some(Value::Object(o)) => Ok(Some(o)),
        Some(v) if util::is_set(v) => Err(Bad),
        _ => Ok(None),
    }
}

/// A field of an object that may be missing.
pub(crate) fn get<'a>(d: Option<&'a Map<String, Value>>, key: &str) -> Option<&'a Value> {
    d.and_then(|d| d.get(key))
}

pub(crate) fn get_str<'a>(d: Option<&'a Map<String, Value>>, key: &str) -> Option<&'a str> {
    get(d, key).and_then(Value::as_str)
}

/// Whether a field is set (see [`util::is_set`]).
pub(crate) fn get_true(d: Option<&Map<String, Value>>, key: &str) -> bool {
    get(d, key).is_some_and(util::is_set)
}

/// A count: missing is 0; null or text makes the row bad.
pub(crate) fn int(v: Option<&Value>) -> Read<i64> {
    match v {
        None => Ok(0),
        Some(Value::Bool(b)) => Ok(*b as i64),
        Some(Value::Number(n)) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)).ok_or(Bad),
        Some(_) => Err(Bad),
    }
}

/// A count from Gemini or OpenCode: a number, or text holding one; anything else is 0.
fn int_or_zero(v: Option<&Value>) -> i64 {
    match v {
        Some(Value::Number(n)) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)).unwrap_or(0),
        Some(Value::Bool(b)) => *b as i64,
        Some(Value::String(s)) => s.trim().parse().unwrap_or(0),
        _ => 0,
    }
}

/// A JSON value as text: a string as it is, null as nothing, anything else as its JSON.
pub(crate) fn as_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// User content -> its typed text, or None when it only carries tool results.
pub fn text_of(content: &Value) -> Option<String> {
    try_text_of(content).unwrap_or(None)
}

/// [`text_of`], with a bad row for a text block whose text is not a string.
pub(crate) fn try_text_of(content: &Value) -> Read<Option<String>> {
    match content {
        Value::String(s) => Ok(Some(s.clone())),
        Value::Array(blocks) => texts(blocks, "\n", true),
        _ => Ok(None),
    }
}

/// The texts of the object blocks joined by `sep` (only `text` blocks when `typed`); None when no block counts. A
/// text that isn't a string makes the row bad.
pub(crate) fn texts(blocks: &[Value], sep: &str, typed: bool) -> Read<Option<String>> {
    let blocks = blocks.iter().filter_map(Value::as_object);
    let texts = blocks
        .filter(|b| !typed || b.get("type").and_then(Value::as_str) == Some("text"))
        .map(|b| match b.get("text") {
            None => Ok(""),
            Some(Value::String(s)) => Ok(s.as_str()),
            Some(_) => Err(Bad),
        })
        .collect::<Read<Vec<_>>>()?;
    Ok((!texts.is_empty()).then(|| texts.join(sep)))
}

/// Codex's message text: the texts of its object blocks joined by `sep`.
pub(crate) fn joined(content: Option<&Value>, sep: &str) -> Read<String> {
    match content {
        Some(Value::Array(a)) => Ok(texts(a, sep, false)?.unwrap_or_default()),
        Some(v @ (Value::Number(_) | Value::Bool(true))) if util::is_set(v) => Err(Bad), // not iterable
        _ => Ok(String::new()), // empty, a text or an object: no blocks
    }
}

/// `rules::home` as a path.
pub(crate) fn home() -> PathBuf {
    PathBuf::from(crate::rules::home())
}

/// `(a - b).total_seconds()`.
pub(crate) fn secs(a: Timestamp, b: Timestamp) -> f64 {
    (a.as_nanosecond() - b.as_nanosecond()) as f64 / 1e9
}

/// A time as seconds since 1970.
pub(crate) fn seconds(t: Timestamp) -> f64 {
    t.as_nanosecond() as f64 / 1e9
}

/// A Codex tool's output: a string, or a list of text blocks.
pub(crate) fn output_text(out: Option<&Value>) -> Read<String> {
    match out {
        Some(Value::Array(_)) => joined(out, "\n"),
        Some(Value::String(s)) => Ok(s.clone()),
        other => Ok(other.unwrap_or(&Value::Null).to_string()),
    }
}

/// The folder name Claude Code keeps a project's logs under, in `~/.claude/projects`: every character but A-Z, a-z
/// and 0-9 becomes `-`.
/// shortcut: assumes Claude Code's folder naming; if it changes, a folder's logs are not found (and a copied
/// conversation starts afresh with its brief) until this follows.
pub(crate) fn claude_project_name(cwd: &str) -> String {
    cwd.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect()
}

/// Project folder names -> short agent names. `-Users-me-src-team-a`, `-Users-me-src-team-b` -> `a`, `b`. Folders
/// are grouped by their first two parts below the home folder, so one unrelated project doesn't stop a team's names
/// from shortening. A project alone in its group keeps its last two parts.
pub(crate) fn strip_common_prefix(names: &[String]) -> BTreeMap<String, String> {
    let home = format!("{}-", claude_project_name(&home().to_string_lossy()));
    let base = |n: &String| -> String {
        let cut = n.strip_prefix(home.as_str()).unwrap_or(n).trim_matches('-');
        if cut.is_empty() { n.clone() } else { cut.into() }
    };
    let mut groups: Vec<(Vec<String>, Vec<&String>)> = vec![];
    for n in names {
        let key: Vec<String> = base(n).split('-').take(2).map(String::from).collect();
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, g)) => g.push(n),
            None => groups.push((key, vec![n])),
        }
    }
    let mut out = BTreeMap::new();
    for (_, group) in groups {
        if group.len() == 1 {
            let b = base(group[0]);
            let parts: Vec<&str> = b.split('-').collect();
            out.insert(group[0].clone(), parts[parts.len().saturating_sub(2)..].join("-"));
            continue;
        }
        let bases: Vec<Vec<char>> = group.iter().map(|n| base(n).chars().collect()).collect();
        let common = (0..).take_while(|&i| bases.iter().all(|b| i < b.len() && b[i] == bases[0][i])).count();
        let cut = bases[0][..common].iter().rposition(|&c| c == '-').map_or(0, |i| i + 1);
        for (n, b) in group.iter().zip(&bases) {
            let short: String = b[cut.min(b.len())..].iter().collect();
            out.insert((*n).clone(), if short.is_empty() { b.iter().collect() } else { short });
        }
    }
    out
}

fn mtime(p: &Path) -> Option<f64> {
    let m = std::fs::metadata(p).ok()?.modified().ok()?;
    let d = m.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(d.as_secs_f64())
}

/// A path's file time in seconds since 1970; a path removed since it was listed reads as the oldest.
pub(crate) fn mtime_or_zero(p: &Path) -> f64 {
    mtime(p).unwrap_or(0.0)
}

fn recent(paths: Vec<PathBuf>, since: Timestamp) -> Vec<PathBuf> {
    let cutoff = seconds(since);
    paths.into_iter().filter(|p| mtime(p).is_some_and(|t| t >= cutoff)).collect()
}

#[cfg(test)]
thread_local!(static LISTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) });

/// A folder's modification time, when its names may be kept, and its paths with the wanted ending, sorted.
type Listed = (Option<SystemTime>, Vec<PathBuf>);

/// `dir`'s paths ending in `end`, dot names skipped. `before` is used while the folder's modification time is the same:
/// adding, removing or renaming a file changes it.
fn list(dir: &Path, end: &str, before: Option<Listed>) -> Listed {
    let changed = std::fs::metadata(dir).and_then(|m| m.modified()).ok();
    if let Some(b) = before.filter(|b| b.0.is_some() && b.0 == changed) {
        return b;
    }
    // Some file systems keep coarse times: a second change in the same step wouldn't show, so wait until it is past.
    let settled = changed.filter(|t| t.elapsed().is_ok_and(|age| age > std::time::Duration::from_secs(2)));
    #[cfg(test)]
    LISTS.with(|c| c.set(c.get() + 1));
    let read = std::fs::read_dir(dir).and_then(|d| d.map(|e| e.map(|e| e.path())).collect::<std::io::Result<Vec<_>>>());
    let Ok(mut paths) = read else { return (None, vec![]) };
    paths.retain(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| !n.starts_with('.') && n.ends_with(end)));
    paths.sort();
    (settled, paths)
}

/// Every `<project>/<session>.jsonl` below `root` (`~/.claude/projects`), sorted. Polls ask for it all the time and
/// there can be thousands of folders, so only the folders that changed since the last call are listed again.
pub(crate) fn claude_logs(root: &Path) -> Vec<PathBuf> {
    static KEPT: LazyLock<Mutex<HashMap<PathBuf, HashMap<PathBuf, Listed>>>> = LazyLock::new(Mutex::default);
    let mut kept = util::lock(&KEPT);
    let mut before = kept.remove(root).unwrap_or_default();
    let top = list(root, "", before.remove(root));
    let (mut now, mut out) = (HashMap::new(), vec![]);
    for folder in &top.1 {
        let logs = list(folder, ".jsonl", before.remove(folder));
        out.extend(logs.1.iter().cloned());
        now.insert(folder.clone(), logs);
    }
    now.insert(root.into(), top);
    kept.insert(root.into(), now);
    out
}

/// Files called `name` at any depth below `root`, the top included; dot entries skipped.
pub(crate) fn glob_deep(root: &Path) -> Vec<PathBuf> {
    let options = glob::MatchOptions { require_literal_leading_dot: true, ..Default::default() };
    let pattern = root.join("**/*.jsonl");
    glob::glob_with(&pattern.to_string_lossy(), options).map(|p| p.flatten().collect()).unwrap_or_default()
}

/// A log's (mtime, length, inode), taken before it is read: a write during the read misses next time.
fn file_key(path: &Path) -> Option<(SystemTime, u64, u64)> {
    let m = std::fs::metadata(path).ok()?;
    Some((m.modified().ok()?, m.len(), crate::status::ino(&m)))
}

#[cfg(test)]
thread_local!(pub(crate) static PARSES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) });

/// A Claude Code log's session, kept while the log, `since`, its name and the rules files it consulted are unchanged.
pub struct ClaudeKept {
    mtime: SystemTime,
    len: u64,
    ino: u64,
    since: Timestamp,
    stamp: Stamp,
    agent: String,
    parent: Option<String>,
    session: Session,
}

/// [`claude_code`]'s sessions kept between calls. One caller's: it does not key on `show_text` or extra rules.
/// Entries are bounded by the logs seen in a call (today's), not by idle time.
#[derive(Default)]
pub struct ClaudeReuse(Mutex<HashMap<PathBuf, ClaudeKept>>);

/// A Codex log's raw reading, kept while the log and `since` are unchanged.
pub struct CodexKept {
    mtime: SystemTime,
    len: u64,
    ino: u64,
    since: Timestamp,
    got: (Option<String>, Option<String>, Session),
}

/// [`codex`]'s readings kept between calls. One caller's: it does not key on `show_text`.
/// Entries are bounded by the logs seen in a call (today's), not by idle time.
#[derive(Default)]
pub struct CodexReuse(Mutex<HashMap<PathBuf, CodexKept>>);

/// `~/.claude/projects/<project>/<session>.jsonl`, plus `<session>/subagents/agent-*.jsonl`.
///
/// Deny rules explain refusals. They come from each session's cwd (`.claude/settings*.json`), `user_settings`,
/// `cwd_rules` (running agents' `--settings` files) and `extra_rules` (`--rules` files). `reuse` keeps unchanged
/// logs' sessions between calls.
pub fn claude_code(
    root: &Path,
    since: Timestamp,
    show_text: bool,
    user_settings: Option<&Path>,
    cwd_rules: Option<&RulesFor>,
    extra_rules: &[(String, String)],
    reuse: Option<&ClaudeReuse>,
) -> Vec<Session> {
    let user_settings = user_settings.map(PathBuf::from).unwrap_or_else(|| home().join(".claude/settings.json"));
    let cache: Mutex<BTreeMap<String, Stamped>> = Mutex::default();
    let rules_for = |cwd: &str| -> Stamped {
        let mut cache = util::lock(&cache);
        cache
            .entry(cwd.into())
            .or_insert_with(|| {
                let (mut rules, stamp) = crate::status::rules_stamped(cwd, &user_settings);
                if let Some(more) = cwd_rules.filter(|_| !cwd.is_empty()) {
                    rules.extend(more(cwd));
                }
                rules.extend(extra_rules.iter().cloned());
                (rules, stamp)
            })
            .clone()
    };
    let mut paths = util::glob(&root.join("*/*.jsonl"));
    paths.extend(util::glob(&root.join("*/*/subagents/*.jsonl")));
    let paths = recent(paths, since);
    let mut kept = reuse.map(|r| util::lock(&r.0));
    if let Some(kept) = kept.as_mut() {
        let seen: HashSet<&PathBuf> = paths.iter().collect();
        kept.retain(|p, _| !p.starts_with(root) || seen.contains(p));
    }
    let relative = |p: &Path| -> Vec<String> {
        p.strip_prefix(root).unwrap_or(p).iter().map(|s| s.to_string_lossy().into_owned()).collect()
    };
    let projects: BTreeSet<String> = paths.iter().map(|p| relative(p)[0].clone()).collect();
    let names = strip_common_prefix(&projects.into_iter().collect::<Vec<_>>());
    let mut out = vec![];
    for path in &paths {
        let parts = relative(path);
        let mut agent = names[&parts[0]].clone();
        let mut parent = None;
        if parts.len() == 4 {
            // a subagent: name it after its parent and type
            let meta_path = PathBuf::from(format!("{}.meta.json", path.to_string_lossy().trim_end_matches(".jsonl")));
            let meta = std::fs::read(&meta_path).ok().and_then(|b| loads(&decode_ignore(&b)));
            let kind = meta.as_ref().and_then(|m| m.get("agentType")).filter(|v| util::is_set(v));
            let kind = kind.map_or("subagent".into(), as_text);
            parent = Some(agent.clone());
            agent = format!("{agent}/{kind}");
        }
        let key = kept.as_ref().and_then(|_| file_key(path));
        let hit = kept.as_ref().and_then(|k| k.get(path)).filter(|k| {
            key == Some((k.mtime, k.len, k.ino))
                && (k.since, &k.agent, &k.parent) == (since, &agent, &parent)
                && crate::status::unchanged(&k.stamp)
        });
        let s = match hit {
            Some(k) => k.session.clone(),
            None => {
                #[cfg(test)]
                PARSES.with(|c| c.set(c.get() + 1));
                let stamp = RefCell::default();
                let rules = crate::status::recording(&rules_for, &stamp);
                read_failed();
                let read = claude_session(path, &agent, parent.as_deref(), since, show_text, &rules);
                drop(rules); // it borrows the stamp kept below
                // a log whose read failed part-way is dropped, as when it could not be read at all
                let read = if read_failed() { Err(Bad) } else { read };
                match (kept.as_mut(), &read, key) {
                    (Some(kept), Ok(s), Some((mtime, len, ino))) => {
                        let (stamp, session) = (stamp.into_inner(), s.clone());
                        kept.insert(path.clone(), ClaudeKept { mtime, len, ino, since, stamp, agent, parent, session });
                    }
                    (Some(kept), _, _) => _ = kept.remove(path),
                    (None, _, _) => {}
                }
                let Ok(s) = read else { continue };
                s
            }
        };
        if s.calls > 0 {
            out.push(s);
        }
    }
    out
}

/// One tool call of a Claude Code session: (label, name, command, file path).
type ClaudeTool = (String, Option<String>, Option<String>, Option<String>);

fn claude_session(
    path: &Path,
    agent: &str,
    parent: Option<&str>,
    since: Timestamp,
    show_text: bool,
    rules_for: &dyn Fn(&str) -> Rules,
) -> Read<Session> {
    let mut s = Session { agent: agent.into(), source: "claude-code".into(), ..Session::default() };
    let rows = rows_iter(path).map_err(|_| Bad)?;
    let (mut seen, mut tools) = (BTreeSet::<String>::new(), BTreeMap::<String, ClaudeTool>::new());
    let (mut cwd, mut jobs) = (None::<String>, BTreeMap::<String, usize>::new());
    for o in rows {
        if let Some(c) = o.get("cwd").filter(|v| util::is_set(v)) {
            cwd = Some(as_text(c));
        }
        s.cwd = cwd.clone();
        let branch = o.get("gitBranch").and_then(Value::as_str);
        let Some(ts) = o.get("timestamp").and_then(parse_ts) else { continue };
        if ts < since {
            continue;
        }
        let msg = or_obj(o.get("message"))?;
        let content = get(msg, "content");
        let kind = o.get("type").and_then(Value::as_str);
        let blocks: Vec<&Map<String, Value>> = match content {
            Some(Value::Array(a)) => a.iter().filter_map(Value::as_object).collect(),
            _ => vec![],
        };
        if kind == Some("user") && !o.get("isMeta").is_some_and(util::is_set) {
            if let Some(text) = try_text_of(content.unwrap_or(&Value::Null))? {
                let (mut sender, mut channel) = wake_sender(&text);
                if let (Some(p), true) = (parent, s.turns.is_empty()) {
                    (sender, channel) = (p.into(), "subagent".into());
                }
                s.wake(&sender, &channel, &text, show_text, Some(ts), branch);
            }
            for b in &blocks {
                if b.get("type").and_then(Value::as_str) != Some("tool_result") || !get_true(Some(b), "is_error") {
                    continue;
                }
                let out = match b.get("content") {
                    Some(Value::String(t)) => t.clone(),
                    other => other.unwrap_or(&Value::Null).to_string(),
                };
                let id = id_of(b.get("tool_use_id"));
                let (label, name, cmd, fpath) =
                    tools.get(&id).cloned().unwrap_or_else(|| ("?".into(), None, None, None));
                if crate::rules::REFUSED.is_match(&out) {
                    let (why, note) = crate::rules::explain(
                        &out,
                        name.as_deref().unwrap_or("?"),
                        cmd.as_deref().unwrap_or(""),
                        &rules_for(cwd.as_deref().unwrap_or("")),
                        fpath.as_deref(),
                    );
                    s.refusals.add((label, why.clone()), 1);
                    if !note.is_empty() {
                        s.rule_notes.insert(why, note);
                    }
                } else if name.as_deref() == Some("Bash")
                    && let Some(sig) = detect::failure_sig(&out)
                {
                    s.failures.push((ts, sig, s.turns.len() as i64, label));
                }
            }
            for b in &blocks {
                if b.get("type").and_then(Value::as_str) == Some("tool_result")
                    && let Some(i) = jobs.remove(&id_of(b.get("tool_use_id")))
                {
                    s.jobs[i].end = Some(ts);
                }
            }
        } else if kind == Some("assistant") && get_true(msg, "usage") {
            let mid = id_of(get(msg, "id"));
            if seen.insert(mid) {
                let u = or_obj(get(msg, "usage"))?;
                let input = int(get(u, "input_tokens"))?
                    + int(get(u, "cache_read_input_tokens"))?
                    + int(get(u, "cache_creation_input_tokens"))?;
                s.call(input, int(get(u, "output_tokens"))?, Some(ts));
            }
            for b in &blocks {
                if b.get("type").and_then(Value::as_str) != Some("tool_use") {
                    continue;
                }
                let inp = or_obj(b.get("input"))?;
                let name = b.get("name").and_then(Value::as_str);
                let command = get_str(inp, "command");
                let id = id_of(b.get("id"));
                if let Some(job) = detect::note_call(&mut s, name, command, ts, &id, branch) {
                    jobs.insert(id.clone(), job);
                }
                let label = command_label(name.unwrap_or("?"), command.unwrap_or(""), show_text);
                let fpath = get_str(inp, "file_path").map(String::from);
                tools.insert(id, (label, name.map(String::from), command.map(String::from), fpath));
            }
        }
    }
    s.cwd = cwd;
    Ok(s)
}

/// A tool call's id as a key: None and non-text ids read as "".
pub(crate) fn id_of(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) | None => String::new(),
        Some(other) => as_text(other),
    }
}

/// `~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl`. Spawned subagents name their parent thread. `reuse` keeps
/// unchanged logs' readings between calls.
pub fn codex(root: &Path, since: Timestamp, show_text: bool, reuse: Option<&CodexReuse>) -> Vec<Session> {
    let paths = recent(glob_deep(root), since);
    let mut kept = reuse.map(|r| util::lock(&r.0));
    if let Some(kept) = kept.as_mut() {
        let seen: HashSet<&PathBuf> = paths.iter().collect();
        kept.retain(|p, _| !p.starts_with(root) || seen.contains(p));
    }
    let mut sessions: Vec<(String, Option<String>, Session)> = vec![];
    for path in paths {
        let key = kept.as_ref().and_then(|_| file_key(&path));
        let hit = kept
            .as_ref()
            .and_then(|k| k.get(&path))
            .filter(|k| key == Some((k.mtime, k.len, k.ino)) && k.since == since);
        let got = match hit {
            Some(k) => k.got.clone(),
            None => {
                #[cfg(test)]
                PARSES.with(|c| c.set(c.get() + 1));
                read_failed();
                let read = codex_session(&path, since, show_text);
                let read = if read_failed() { Err(Bad) } else { read };
                match (kept.as_mut(), &read, key) {
                    (Some(kept), Ok(got), Some((mtime, len, ino))) => {
                        kept.insert(path.clone(), CodexKept { mtime, len, ino, since, got: got.clone() });
                    }
                    (Some(kept), _, _) => _ = kept.remove(&path),
                    (None, _, _) => {}
                }
                let Ok(got) = read else { continue };
                got
            }
        };
        let (thread, parent, s) = got;
        let key = thread.unwrap_or_else(|| path.to_string_lossy().into_owned());
        match sessions.iter_mut().find(|(k, _, _)| *k == key) {
            Some(slot) => *slot = (key, parent, s),
            None => sessions.push((key, parent, s)),
        }
    }
    let agents: BTreeMap<String, String> = sessions.iter().map(|(k, _, s)| (k.clone(), s.agent.clone())).collect();
    let mut out = vec![];
    for (_, parent, mut s) in sessions {
        if let Some(parent) = parent.filter(|p| !p.is_empty())
            && s.turns.first().is_some_and(|t| t.channel == "spawn")
        {
            s.turns[0].sender = agents.get(&parent).cloned().unwrap_or_else(|| "codex:parent".into());
        }
        if s.calls > 0 {
            out.push(s);
        }
    }
    out
}

/// A Codex function call's command: `cmd` or `command` from its arguments, a list joined by spaces.
pub(crate) fn codex_command(p: &Map<String, Value>) -> Read<String> {
    let raw = [p.get("arguments"), p.get("input")].into_iter().flatten().find(|v| util::is_set(v));
    let args = match raw {
        Some(Value::String(s)) => util::parse_json(s).unwrap_or_else(|_| Value::String(s.clone())),
        Some(v) => v.clone(),
        None => Value::String(String::new()),
    };
    let cmd = match &args {
        Value::Object(o) => [o.get("cmd"), o.get("command")].into_iter().flatten().find(|v| util::is_set(v)).cloned(),
        other => Some(other.clone()),
    };
    Ok(match cmd {
        Some(Value::Array(a)) => a.iter().map(as_text).collect::<Vec<_>>().join(" "),
        Some(Value::String(s)) => s,
        _ => String::new(),
    })
}

const INJECTED: [&str; 3] = ["<environment_context>", "# AGENTS.md", "<user_instructions>"];

/// Injected context, not a wake.
pub(crate) fn injected(text: &str) -> bool {
    let text = text.trim_start_matches(char::is_whitespace);
    INJECTED.iter().any(|p| text.starts_with(p))
}

fn codex_session(path: &Path, since: Timestamp, show_text: bool) -> Read<(Option<String>, Option<String>, Session)> {
    let mut s = Session { agent: "codex:?".into(), source: "codex".into(), ..Session::default() };
    let (mut thread, mut parent, mut branch) = (None, None, None::<String>);
    let (mut last_total, mut labels, mut jobs) = (None::<Value>, BTreeMap::<String, String>::new(), BTreeMap::new());
    for o in rows_iter(path).map_err(|_| Bad)? {
        let payload = or_obj(o.get("payload")); // a payload that isn't an object makes the row bad where it is first read
        if o.get("type").and_then(Value::as_str) == Some("session_meta") {
            let p = payload?;
            thread = get(p, "id").filter(|v| !v.is_null()).map(as_text);
            let src = get(p, "source").and_then(Value::as_object);
            let sub = get(src, "subagent").and_then(Value::as_object);
            let spawn = get(sub, "thread_spawn").and_then(Value::as_object);
            parent = get(spawn, "parent_thread_id").filter(|v| !v.is_null()).map(as_text);
            let kind = if spawn.is_some_and(|m| !m.is_empty()) {
                "subagent".into()
            } else {
                get(sub, "other").filter(|v| util::is_set(v)).map(as_text).unwrap_or_default()
            };
            let cwd = get(p, "cwd").filter(|v| util::is_set(v)).map(as_text);
            let folder = cwd.as_deref().map(util::base_name).filter(|b| !b.is_empty()).unwrap_or("?");
            s.agent = format!("codex:{folder}") + &if kind.is_empty() { String::new() } else { format!("/{kind}") };
            s.cwd = get(p, "cwd").and_then(Value::as_str).map(String::from);
            branch = or_obj(get(p, "git"))?.and_then(|g| g.get("branch")).and_then(Value::as_str).map(String::from);
            continue;
        }
        let Some(ts) = o.get("timestamp").and_then(parse_ts) else { continue };
        if ts < since {
            continue;
        }
        let p = payload?;
        let kind = get(p, "type").and_then(Value::as_str);
        let role = get(p, "role").and_then(Value::as_str);
        match kind {
            Some("message") if role == Some("user") => {
                let text = joined(get(p, "content"), "\n")?;
                if injected(&text) {
                    continue;
                }
                let (mut sender, mut channel) = wake_sender(&text);
                if (parent.is_some() || s.agent.contains("subagent")) && s.turns.is_empty() {
                    (sender, channel) = ("codex:parent".into(), "spawn".into());
                }
                s.wake(&sender, &channel, &text, show_text, Some(ts), branch.as_deref());
            }
            Some("token_count") if get(p, "info").is_some_and(Value::is_object) => {
                let info = get(p, "info").and_then(Value::as_object);
                let total = or_obj(get(info, "total_token_usage"))?.and_then(|t| t.get("total_tokens")).cloned();
                let last = or_obj(get(info, "last_token_usage"))?;
                if total != last_total {
                    // the same count is re-emitted between calls; input already includes cached
                    last_total = total;
                    s.call(int(get(last, "input_tokens"))?, int(get(last, "output_tokens"))?, Some(ts));
                }
            }
            Some("function_call" | "custom_tool_call") => {
                let p = p.ok_or(Bad)?;
                let cmd = codex_command(p)?;
                let name = p.get("name").filter(|v| util::is_set(v)).map_or("?".into(), as_text);
                let id = id_of(p.get("call_id"));
                labels.insert(id.clone(), codex_label(&name, &cmd, show_text));
                let tool = p.get("name").and_then(Value::as_str);
                if let Some(job) = detect::note_call(&mut s, tool, Some(&cmd), ts, &id, branch.as_deref()) {
                    jobs.insert(id, job);
                }
            }
            Some("function_call_output" | "custom_tool_call_output") => {
                let out = output_text(get(p, "output"))?;
                let id = id_of(get(p, "call_id"));
                if let Some(i) = jobs.remove(&id) {
                    s.jobs[i].end = Some(ts);
                }
                let label = labels.get(&id).cloned().unwrap_or_else(|| "?".into());
                if CODEX_REFUSED.is_match(&out) {
                    s.refusals.add((label, "Codex sandbox or approval".into()), 1);
                } else if detect::codex_failed(&out)
                    && let Some(sig) = detect::failure_sig(&out)
                {
                    s.failures.push((ts, sig, s.turns.len() as i64, label));
                }
            }
            _ => {}
        }
    }
    Ok((thread, parent, s))
}

/// A Gemini message's text: a string, or a list of parts with `text`.
fn gemini_text(content: Option<&Value>) -> String {
    match content {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(parts)) => {
            parts.iter().filter_map(|p| p.get("text").and_then(Value::as_str)).collect::<Vec<_>>().join("\n")
        }
        _ => String::new(),
    }
}

/// `~/.gemini/tmp/<project>/chats/session-*.jsonl`: a header line, then messages. A message is written again when
/// it changes (its tokens arrive after it), so the last copy of each id counts. `projects.json` maps folders.
pub fn gemini(root: &Path, since: Timestamp, show_text: bool) -> Vec<Session> {
    let projects = std::fs::read(root.join("projects.json")).ok().and_then(|b| loads(&decode_ignore(&b)));
    let mut folders = BTreeMap::new();
    if let Some(Value::Object(ps)) = projects.as_ref().and_then(|p| p.get("projects")) {
        for (path, short) in ps {
            folders.insert(as_text(short), path.clone());
        }
    }
    let mut out = vec![];
    for path in recent(util::glob(&root.join("tmp/*/chats/*.jsonl")), since) {
        let project = path.parent().and_then(Path::parent).and_then(Path::file_name);
        let cwd = project.and_then(|p| folders.get(&*p.to_string_lossy())).cloned();
        let folder = cwd.as_deref().map(util::base_name).filter(|b| !b.is_empty()).unwrap_or("?");
        let mut s = Session { agent: format!("gemini:{folder}"), source: "gemini".into(), cwd, ..Session::default() };
        let mut messages: Vec<(String, Map<String, Value>)> = vec![];
        for o in rows(&path) {
            if let (Some(id), true) = (o.get("id"), o.contains_key("type")) {
                let id = id.to_string();
                match messages.iter_mut().find(|(k, _)| *k == id) {
                    Some(slot) => slot.1 = o,
                    None => messages.push((id, o)),
                }
            }
        }
        for (_, m) in &messages {
            let Some(ts) = m.get("timestamp").and_then(parse_ts) else { continue };
            if ts < since {
                continue;
            }
            match m["type"].as_str() {
                Some("user") => {
                    let text = gemini_text(m.get("content"));
                    let (sender, channel) = wake_sender(&text);
                    s.wake(&sender, &channel, &text, show_text, Some(ts), None);
                }
                Some("gemini") if m.get("tokens").is_some_and(Value::is_object) => {
                    let t = &m["tokens"];
                    let output = int_or_zero(t.get("output")) + int_or_zero(t.get("thoughts"));
                    s.call(int_or_zero(t.get("input")), output, Some(ts));
                }
                _ => {}
            }
        }
        if s.calls > 0 {
            out.push(s);
        }
    }
    out
}

/// The folder an Antigravity conversation runs in: its database starts with it, as a length and a `file://` address.
fn antigravity_folder(db: &Path) -> Option<String> {
    use rusqlite::{Connection, OpenFlags};
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX | OpenFlags::SQLITE_OPEN_URI;
    // One that no running agent has open can't be read as a live database without writing beside it.
    let blob: Vec<u8> = ["", "&immutable=1"].iter().find_map(|end| {
        let con = Connection::open_with_flags(format!("file:{}?mode=ro{end}", db.display()), flags).ok()?;
        con.query_row("SELECT data FROM trajectory_metadata_blob", [], |r| r.get(0)).ok()
    })?;
    let at = blob.windows(7).position(|w| w == b"file://")?;
    let (low, high) = (*blob.get(at.checked_sub(2)?)?, blob[at - 1]);
    let len = if low & 0x80 != 0 { (low & 0x7f) as usize | (high as usize) << 7 } else { high as usize };
    let address = blob.get(at + 7..at + len)?;
    let mut path = vec![];
    let mut i = 0;
    while i < address.len() {
        let code = address.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
        match code.filter(|_| address[i] == b'%') {
            Some(c) => {
                path.push(c);
                i += 3;
            }
            None => {
                path.push(address[i]);
                i += 1;
            }
        }
    }
    String::from_utf8(path).ok()
}

/// Antigravity's conversations (`~/.gemini/antigravity-cli`), whose transcripts carry each answer's tokens.
pub fn antigravity(root: &Path, since: Timestamp, show_text: bool) -> Vec<Session> {
    let mut out = vec![];
    for path in recent(util::glob(&root.join("brain/*/.system_generated/logs/transcript_full.jsonl")), since) {
        let Some(id) = path.ancestors().nth(3).and_then(Path::file_name) else { continue };
        let cwd = antigravity_folder(&root.join("conversations").join(id).with_extension("db"));
        let folder = cwd.as_deref().map(util::base_name).filter(|b| !b.is_empty()).unwrap_or("?");
        let agent = format!("antigravity:{folder}");
        let mut s = Session { agent, source: "antigravity".into(), cwd, ..Session::default() };
        for m in rows(&path) {
            let Some(ts) = m.get("created_at").and_then(parse_ts).filter(|t| *t >= since) else { continue };
            if m.get("type").and_then(Value::as_str) == Some("USER_INPUT") {
                let text = m.get("content").and_then(Value::as_str).unwrap_or_default();
                let (sender, channel) = wake_sender(text);
                s.wake(&sender, &channel, text, show_text, Some(ts), None);
            } else if m.contains_key("output_tokens") {
                let input = int_or_zero(m.get("input_tokens")) + int_or_zero(m.get("cache_read_tokens"));
                s.call(input, int_or_zero(m.get("output_tokens")), Some(ts));
            }
        }
        if s.calls > 0 {
            out.push(s);
        }
    }
    out
}

/// Where Grok Build keeps its conversations.
pub(crate) fn grok_sessions() -> PathBuf {
    home().join(".grok/agent-host/sessions")
}

/// Grok Build's conversations, each with its turns' tokens in `usage.json`. The input counts what came from its cache.
/// shortcut: a turn counts once, however many requests it made, and who started it is not read.
pub fn grok(root: &Path, since: Timestamp) -> Vec<Session> {
    let mut out = vec![];
    for path in recent(util::glob(&root.join("*/usage.json")), since) {
        let meta = crate::quiet::read_json(&path.with_file_name("meta.json"), Value::Null);
        let cwd = meta["workspacePaths"][0].as_str().map(String::from);
        let folder = cwd.as_deref().map(util::base_name).filter(|b| !b.is_empty()).unwrap_or("?");
        let mut s =
            Session { agent: format!("grok:{folder}"), source: "grok".into(), cwd: cwd.clone(), ..Session::default() };
        let usage = crate::quiet::read_json(&path, Value::Null);
        for t in usage["turns"].as_array().into_iter().flatten() {
            let Some(ts) = t.get("endedAt").and_then(parse_ts).filter(|ts| *ts >= since) else { continue };
            s.call(int_or_zero(t.get("inputTokens")), int_or_zero(t.get("outputTokens")), Some(ts));
        }
        if s.calls > 0 {
            s.peak = 0; // a turn's sum, not one request's context
            out.push(s);
        }
    }
    out
}

/// OpenCode's SQLite database, read-only, and only its session and message tables (others hold sign-ins).
pub fn opencode(db: &Path, since: Timestamp, show_text: bool) -> Vec<Session> {
    opencode_read(db, since, show_text).unwrap_or_default()
}

fn opencode_read(db: &Path, since: Timestamp, show_text: bool) -> rusqlite::Result<Vec<Session>> {
    use rusqlite::{Connection, OpenFlags};
    let con = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    con.busy_timeout(std::time::Duration::from_secs(2))?;
    let cutoff = (seconds(since) * 1000.0) as i64;
    let sessions: Vec<(String, Option<String>, Option<String>)> = con
        .prepare("SELECT id, directory, parent_id FROM session WHERE time_updated >= ?")?
        .query_map([cutoff], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut out = vec![];
    for (sid, cwd, parent) in sessions {
        let folder = cwd.as_deref().map(util::base_name).filter(|b| !b.is_empty()).unwrap_or("?");
        let agent = format!("opencode:{folder}") + if parent.is_some() { "/subagent" } else { "" };
        let mut s = Session { agent, source: "opencode".into(), cwd: cwd.clone(), ..Session::default() };
        let rows: Vec<(String, i64, String)> = con
            .prepare(
                "SELECT id, time_created, data FROM message WHERE session_id = ? AND time_created >= ? \
                 ORDER BY time_created",
            )?
            .query_map(rusqlite::params![sid, cutoff], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (mid, at, data) in rows {
            let Ok(Value::Object(m)) = util::parse_json(&data) else { continue };
            let ts = Timestamp::from_millisecond(at).unwrap_or(Timestamp::UNIX_EPOCH);
            match m.get("role").and_then(Value::as_str) {
                Some("user") => {
                    let parts: Vec<String> = con
                        .prepare("SELECT data FROM part WHERE message_id = ? ORDER BY time_created")?
                        .query_map([&mid], |r| r.get(0))?
                        .collect::<rusqlite::Result<_>>()?;
                    let text = parts
                        .iter()
                        .filter(|d| d.contains("\"text\""))
                        .map(|d| util::parse_json(d).ok().and_then(|v| v.get("text").map(as_text)).unwrap_or_default())
                        .collect::<Vec<_>>()
                        .join("\n");
                    let (mut sender, mut channel) = wake_sender(&text);
                    if parent.is_some() && s.turns.is_empty() {
                        (sender, channel) = ("opencode:parent".into(), "subagent".into());
                    }
                    s.wake(&sender, &channel, &text, show_text, Some(ts), None);
                }
                Some("assistant") if m.get("tokens").is_some_and(Value::is_object) => {
                    let t = &m["tokens"];
                    let cache = t.get("cache").filter(|c| c.is_object());
                    let input = int_or_zero(t.get("input"))
                        + int_or_zero(cache.and_then(|c| c.get("read")))
                        + int_or_zero(cache.and_then(|c| c.get("write")));
                    let output = int_or_zero(t.get("output")) + int_or_zero(t.get("reasoning"));
                    s.call(input, output, Some(ts));
                }
                _ => {}
            }
        }
        if s.calls > 0 {
            out.push(s);
        }
    }
    Ok(out)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Write as _;

    fn write(bytes: &[u8]) -> (tempfile::TempDir, PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("log.jsonl");
        std::fs::write(&p, bytes).unwrap();
        (d, p)
    }

    /// The whole-file read the stream replaced.
    fn try_rows_whole(path: &Path) -> std::io::Result<Vec<Map<String, Value>>> {
        let text = decode_ignore(&std::fs::read(path)?);
        Ok(text_lines(&text).into_iter().filter_map(loads).filter_map(into_object).collect())
    }

    #[test]
    fn rows_iter_matches_whole_file_read() {
        let b = b"{\"a\":1}\r\n{\"b\":\"x\xffy\"}\r{\"c\":3}\n\n[1,2]\nnot json\n{\"d\":4}\r\n\r\n{\"e\":5}";
        let (_d, p) = write(b);
        let want = try_rows_whole(&p).unwrap();
        assert_eq!(want.len(), 5);
        assert_eq!(rows_iter(&p).unwrap().collect::<Vec<_>>(), want);
        assert_eq!(try_rows(&p).unwrap(), want);
        assert!(rows_iter(&p.with_file_name("missing")).is_err());
    }

    /// The record Grok Build 2.0.25 wrote for a two-turn conversation, shortened.
    #[test]
    fn grok_build_turns_are_counted_from_its_usage_file() {
        let d = tempfile::tempdir().unwrap();
        let put = |id: &str, turns: Value| {
            let dir = d.path().join(id);
            std::fs::create_dir_all(&dir).unwrap();
            let meta = json!({"schemaVersion": 1, "sessionId": id, "workspacePaths": ["/w/shop"], "isArchived": false});
            std::fs::write(dir.join("meta.json"), meta.to_string()).unwrap();
            std::fs::write(dir.join("usage.json"), json!({"sessionId": id, "turns": turns}).to_string()).unwrap();
        };
        let turn = |at: &str, input: i64, output: i64| {
            json!({"endedAt": at, "inputTokens": input, "outputTokens": output, "cachedReadTokens": input - 400,
                "totalTokens": input + output, "modelCalls": 2})
        };
        let at = |t: &str| format!("2099-12-25T{t}+00:00");
        put(
            "a",
            json!([
                turn("2026-12-24T18:46:44.58+00:00", 9, 9),
                turn(&at("18:46:44.58"), 30334, 151),
                turn(&at("18:47:00.1"), 100, 5)
            ]),
        );
        put("broken", json!("x"));
        let got = grok(d.path(), "2026-12-25T00:00:00Z".parse().unwrap());
        assert_eq!(got.len(), 1);
        let s = &got[0];
        assert_eq!((s.cwd.as_deref(), s.calls, s.tokens, s.output), (Some("/w/shop"), 2, 30434, 156));
        assert_eq!(s.peak, 0, "a turn's requests are counted together, so its context isn't known");
    }

    #[test]
    fn an_antigravity_conversation_counts_for_its_folder() {
        let d = tempfile::tempdir().unwrap();
        let logs = d.path().join("brain/c1/.system_generated/logs");
        std::fs::create_dir_all(&logs).unwrap();
        std::fs::create_dir_all(d.path().join("conversations")).unwrap();
        std::fs::write(
            logs.join("transcript_full.jsonl"),
            [
                r#"{"type":"USER_INPUT","created_at":"2026-12-01T10:00:00Z","content":"<asm from=\"lead\">go</asm>"}"#,
                r#"{"type":"PLANNER_RESPONSE","created_at":"2026-12-01T10:00:01Z","input_tokens":2706,"cache_read_tokens":7553,"output_tokens":506}"#,
                r#"{"type":"GENERIC","created_at":"2026-12-01T10:00:02Z","content":"done"}"#,
            ]
            .join("\n"),
        )
        .unwrap();
        for (path, address) in [
            ("/w/my shop".to_string(), "file:///w/my%20shop".to_string()),
            (format!("/w/{}", "a".repeat(150)), format!("file:///w/{}", "a".repeat(150))), // a length of two bytes
        ] {
            let db = d.path().join("conversations/c1.db");
            let _ = std::fs::remove_file(&db);
            let len = address.len();
            let mut blob = if len < 128 { vec![10, len as u8] } else { vec![10, len as u8 | 0x80, (len >> 7) as u8] };
            blob.extend(address.as_bytes());
            blob.extend(b"z\x05other");
            let con = rusqlite::Connection::open(&db).unwrap();
            con.execute("CREATE TABLE trajectory_metadata_blob (id text, data blob)", []).unwrap();
            con.execute("INSERT INTO trajectory_metadata_blob VALUES ('main', ?)", [&blob]).unwrap();
            let got = antigravity(d.path(), "2026-12-01T00:00:00Z".parse().unwrap(), false);
            assert_eq!(got.len(), 1);
            assert_eq!((got[0].cwd.as_deref(), got[0].calls), (Some(path.as_str()), 1));
            assert_eq!((got[0].tokens, got[0].turns[0].sender.as_str()), (10259, "lead"));
        }
    }

    #[test]
    fn sessions_from_the_stream_are_identical() {
        let claude = [
            r#"{"type":"user","timestamp":"2026-12-01T10:00:00Z","cwd":"/x","gitBranch":"b","message":{"content":"hello"}}"#,
            r#"{"type":"assistant","timestamp":"2026-12-01T10:00:05Z","message":{"content":[{"type":"text","text":"hi é"}]}}"#,
            r#"{"type":"user","timestamp":"2026-12-01T10:01:00Z","message":{"content":"again"}}"#,
        ];
        let codex = [
            r#"{"type":"session_meta","payload":{"id":"t1","cwd":"/y","git":{"branch":"b"}}}"#,
            r#"{"timestamp":"2026-12-01T10:00:00Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"go"}]}}"#,
            r#"{"timestamp":"2026-12-01T10:00:09Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"total_tokens":5},"last_token_usage":{"input_tokens":3,"output_tokens":2}}}}"#,
        ];
        for (rows, is_claude) in [(claude, true), (codex, false)] {
            // Mixed line ends, a blank line and no final newline: the stream must see the same rows.
            let mixed = format!("{}\r\n{}\r{}\n\n{}", rows[0], rows[1], "[1]", rows[2]);
            let (_d, p) = write(mixed.as_bytes());
            let whole = try_rows_whole(&p).unwrap();
            let clean: String = whole.iter().map(|o| Value::Object(o.clone()).to_string() + "\n").collect();
            let (_d2, q) = write(clean.as_bytes());
            let since = parse_ts(&Value::from("2026-01-01T00:00:00Z")).unwrap();
            let read = |f: &Path| {
                if is_claude {
                    format!("{:?}", claude_session(f, "a", None, since, true, &|_| vec![]).ok())
                } else {
                    format!("{:?}", codex_session(f, since, true).ok())
                }
            };
            assert_eq!(read(&p), read(&q));
            assert!(read(&p).contains(if is_claude { "again" } else { "go" }), "{}", read(&p));
        }
    }

    fn parses() -> usize {
        PARSES.with(|c| c.replace(0))
    }

    fn day(d: &str) -> Timestamp {
        parse_ts(&Value::from(format!("{d}T00:00:00Z"))).unwrap()
    }

    fn jsonl(rows: impl IntoIterator<Item = Value>) -> String {
        rows.into_iter().map(|v| v.to_string() + "\n").collect()
    }

    /// A Claude Code log: per day a wake, a Bash call to `cmd` and its refusal.
    fn claude_log(cwd: &Path, cmd: &str, days: &[&str]) -> String {
        jsonl(days.iter().flat_map(|d| {
            let (t, m) = (format!("t{d}"), format!("m{d}"));
            [
                json!({"type": "user", "timestamp": format!("{d}T10:00:00Z"), "cwd": cwd, "message": {"content": "go"}}),
                json!({"type": "assistant", "timestamp": format!("{d}T10:00:05Z"), "message": {"id": m,
                    "usage": {"input_tokens": 3, "output_tokens": 2},
                    "content": [{"type": "tool_use", "id": t, "name": "Bash", "input": {"command": cmd}}]}}),
                json!({"type": "user", "timestamp": format!("{d}T10:00:09Z"), "message": {"content": [{"type": "tool_result",
                    "tool_use_id": t, "is_error": true,
                    "content": format!("Permission to use Bash with command {cmd} has been denied.")}]}}),
            ]
        }))
    }

    fn codex_log(id: &str, cwd: &Path, source: Value, days: &[&str]) -> String {
        let meta = json!({"type": "session_meta", "payload": {"id": id, "cwd": cwd, "source": source}});
        jsonl([meta].into_iter().chain(days.iter().enumerate().flat_map(|(i, d)| {
            [
                json!({"timestamp": format!("{d}T10:00:00Z"), "type": "response_item",
                    "payload": {"type": "message", "role": "user", "content": [{"type": "input_text", "text": "go"}]}}),
                json!({"timestamp": format!("{d}T10:00:09Z"), "type": "event_msg", "payload": {"type": "token_count",
                    "info": {"total_token_usage": {"total_tokens": i + 1},
                    "last_token_usage": {"input_tokens": 3, "output_tokens": 2}}}}),
            ]
        })))
    }

    fn put(p: &Path, text: &str) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    /// `claude/` with three projects and a subagent, `codex/` with a thread and one it spawned, `user.json`, and
    /// `work/<project>` folders whose `.claude/settings.json` deny `rm`.
    pub(crate) fn fixture() -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        let days = ["2026-12-01", "2026-12-02"];
        put(&d.path().join("user.json"), "{}");
        for name in ["alpha", "beta", "gamma"] {
            let cwd = d.path().join("work").join(name);
            put(&cwd.join(".claude/settings.json"), r#"{"permissions": {"deny": ["Bash(rm:*)"]}}"#);
            put(
                &d.path().join(format!("claude/-Users-me-dev-{name}/s-{name}.jsonl")),
                &claude_log(&cwd, "rm -rf x", &days),
            );
        }
        let sub = d.path().join("claude/-Users-me-dev-alpha/s-alpha/subagents/agent-1");
        put(&sub.with_extension("jsonl"), &claude_log(&d.path().join("work/delta"), "rm x", &days));
        put(&sub.with_extension("meta.json"), r#"{"agentType": "explore"}"#);
        let cwd = d.path().join("work/alpha");
        put(&d.path().join("codex/2026/12/01/rollout-1.jsonl"), &codex_log("th1", &cwd, json!("cli"), &days));
        let spawn = json!({"subagent": {"thread_spawn": {"parent_thread_id": "th1"}}});
        put(&d.path().join("codex/2026/12/01/rollout-2.jsonl"), &codex_log("th2", &cwd, spawn, &days));
        d
    }

    fn claude(d: &Path, since: Timestamp, reuse: Option<&ClaudeReuse>) -> Vec<Session> {
        claude_code(&d.join("claude"), since, false, Some(&d.join("user.json")), None, &[], reuse)
    }

    #[test]
    fn claude_logs_lists_only_changed_folders_again() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("projects");
        for f in ["a/1.jsonl", "b/2.jsonl", "b/.hidden.jsonl", "b/2/subagents/3.jsonl", "b/note.txt", ".c/4.jsonl"] {
            put(&root.join(f), "");
        }
        let names = || {
            LISTS.with(|c| c.set(0));
            let got = claude_logs(&root);
            assert_eq!(got, util::glob(&root.join("*/*.jsonl")));
            let got = got.iter().map(|p| p.strip_prefix(&root).unwrap().to_str().unwrap().to_string());
            (got.collect::<Vec<_>>().join(" "), LISTS.with(|c| c.get()))
        };
        let settle = || {
            let old = SystemTime::now() - std::time::Duration::from_secs(60);
            for dir in [root.clone(), root.join("a"), root.join("b")] {
                std::fs::File::open(dir).unwrap().set_modified(old).unwrap();
            }
        };
        assert_eq!(names(), ("a/1.jsonl b/2.jsonl".into(), 3));
        assert_eq!(names().1, 3, "just changed: a second change could have the same time");
        settle();
        assert_eq!(names().1, 3);
        assert_eq!(names(), ("a/1.jsonl b/2.jsonl".into(), 0), "no folder changed");
        put(&root.join("b/5.jsonl"), "");
        assert_eq!(names(), ("a/1.jsonl b/2.jsonl b/5.jsonl".into(), 1), "a new session in a known folder");
        put(&root.join("d/6.jsonl"), "");
        assert!(names().0.ends_with(" d/6.jsonl"), "a new folder");
        std::fs::remove_dir_all(root.join("b")).unwrap();
        assert_eq!(names().0, "a/1.jsonl d/6.jsonl");
    }

    #[test]
    fn claude_code_with_reuse_is_identical() {
        let (d, since, reuse) = (fixture(), day("2026-12-01"), ClaudeReuse::default());
        let fresh = claude(d.path(), since, None);
        assert_eq!(fresh.len(), 4);
        assert!(fresh.iter().any(|s| s.agent == "alpha/explore"), "{fresh:?}");
        let alpha = fresh.iter().find(|s| s.agent == "alpha").unwrap();
        assert!(alpha.refusals.0[0].0.1.contains("Bash(rm:*)"), "{alpha:?}");
        parses();
        assert_eq!(claude(d.path(), since, Some(&reuse)), fresh);
        assert_eq!(parses(), 4);
        assert_eq!(claude(d.path(), since, Some(&reuse)), fresh);
        assert_eq!(parses(), 0);
    }

    #[test]
    fn codex_with_reuse_is_identical() {
        let (d, since, reuse) = (fixture(), day("2026-12-01"), CodexReuse::default());
        let root = d.path().join("codex");
        let fresh = codex(&root, since, false, None);
        assert_eq!(fresh.len(), 2);
        let spawned = fresh.iter().find(|s| s.agent == "codex:alpha/subagent").unwrap();
        assert_eq!(spawned.turns[0].sender, "codex:alpha", "named after its parent");
        parses();
        assert_eq!(codex(&root, since, false, Some(&reuse)), fresh);
        assert_eq!(parses(), 2);
        assert_eq!(codex(&root, since, false, Some(&reuse)), fresh);
        assert_eq!(parses(), 0);
    }

    #[test]
    fn reuse_rereads_grown_rule_changed_and_replaced_files() {
        let (d, since, reuse) = (fixture(), day("2026-12-01"), ClaudeReuse::default());
        let before = claude(d.path(), since, Some(&reuse));
        let log = |name: &str| d.path().join(format!("claude/-Users-me-dev-{name}/s-{name}.jsonl"));
        // grown
        let more = claude_log(&d.path().join("work/beta"), "rm -rf x", &["2026-12-03"]);
        std::fs::OpenOptions::new().append(true).open(log("beta")).unwrap().write_all(more.as_bytes()).unwrap();
        // a consulted rules file changed
        let settings = d.path().join("work/alpha/.claude/settings.json");
        std::fs::write(&settings, r#"{"permissions": {"deny": ["Bash(rm -rf:*)"]}}"#).unwrap();
        let later = SystemTime::now() + std::time::Duration::from_secs(10);
        std::fs::File::options().write(true).open(&settings).unwrap().set_modified(later).unwrap();
        // replaced by a file of the same length and mtime: only its inode tells
        let old = std::fs::metadata(log("gamma")).unwrap().modified().unwrap();
        let text = std::fs::read_to_string(log("gamma")).unwrap().replace("rm -rf x", "ls -la x");
        let tmp = d.path().join("gamma.tmp");
        std::fs::write(&tmp, text).unwrap();
        #[cfg(unix)]
        std::fs::File::options().write(true).open(&tmp).unwrap().set_modified(old).unwrap();
        std::fs::rename(&tmp, log("gamma")).unwrap();
        parses();
        let after = claude(d.path(), since, Some(&reuse));
        assert_eq!(parses(), 3, "only the three changed sessions are read again");
        assert_eq!(after, claude(d.path(), since, None));
        let changed: Vec<&str> =
            after.iter().zip(&before).filter(|(a, b)| a != b).map(|(a, _)| a.agent.as_str()).collect();
        assert_eq!(changed, ["alpha", "beta", "gamma"]);
    }

    #[test]
    fn reuse_rereads_after_midnight() {
        let (d, reuse) = (fixture(), ClaudeReuse::default());
        let (first, next) = (day("2026-12-01"), day("2026-12-02"));
        let (codex_root, codex_reuse) = (d.path().join("codex"), CodexReuse::default());
        let before = claude(d.path(), first, Some(&reuse));
        let codex_before = codex(&codex_root, first, false, Some(&codex_reuse));
        let after = claude(d.path(), next, Some(&reuse));
        assert_eq!(after, claude(d.path(), next, None));
        assert_ne!(after, before);
        let codex_after = codex(&codex_root, next, false, Some(&codex_reuse));
        assert_eq!(codex_after, codex(&codex_root, next, false, None));
        assert_ne!(codex_after, codex_before);
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_read_is_not_kept() {
        // a folder opens but cannot be read: the stream ends on a read error
        let (d, since) = (fixture(), day("2026-12-01"));
        std::fs::create_dir_all(d.path().join("claude/-Users-me-dev-alpha/broken.jsonl")).unwrap();
        std::fs::create_dir_all(d.path().join("codex/2026/12/01/rollout-9.jsonl")).unwrap();
        let (reuse, codex_reuse, root) = (ClaudeReuse::default(), CodexReuse::default(), d.path().join("codex"));
        for _ in 0..2 {
            claude(d.path(), since, Some(&reuse));
            codex(&root, since, false, Some(&codex_reuse));
        }
        parses();
        claude(d.path(), since, Some(&reuse));
        codex(&root, since, false, Some(&codex_reuse));
        assert_eq!(parses(), 2, "only the two unreadable logs are read again");
    }
}
