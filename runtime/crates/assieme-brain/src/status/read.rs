//! Reading an agent's own log: the row readers, the Claude and Codex parsers, and the cache that skips unchanged files.
use super::*;
use crate::ladder::events::{self, Progress};
use crate::util::lock;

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

/// A file's inode.
pub(crate) fn ino(m: &std::fs::Metadata) -> u64 {
    std::os::unix::fs::MetadataExt::ino(m)
}

pub(super) const FIRST_ROW_MAX: u64 = 8 * 1024 * 1024;
#[cfg(test)]
thread_local!(pub(super) static FIRST_ROW_BYTES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) });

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

/// `'asm send builder --if idle "x"'` -> `['builder']` for verb `send`; herdr's older `hc` is read too. Messages are never kept, only who they went to.
pub(crate) fn message_targets(command: &str, verb: &str) -> Vec<String> {
    static SEPARATORS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[;&|\n]+").unwrap());
    let mut out = vec![];
    for seg in SEPARATORS.split(command) {
        let words =
            crate::shell::shlex_split(seg).unwrap_or_else(|| util::words(seg).into_iter().map(String::from).collect());
        for i in 0..words.len().saturating_sub(1) {
            if matches!(util::base_name(&words[i]), "asm" | "hc") && words[i + 1] == verb {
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

pub(super) fn note_heavy(agent: &mut Agent, command: &str, ts: Timestamp, call_id: &str, stamp: &RefCell<Stamp>) {
    note(stamp, detect::heavy_file(agent.cwd.as_deref()));
    let extra = detect::project_heavy(agent.cwd.as_deref());
    for c in crate::shell::commands_of(Some(command)) {
        for (kind, full, label) in detect::heavy_runs(&c, &extra) {
            agent.heavy.push(HeavyRun { at: ts, kind, full, label, call_id: call_id.into() });
        }
    }
}

pub(super) fn note_failure(agent: &mut Agent, text: &str, ts: Timestamp, label: &str, command: &str) {
    if let Some(sig) = detect::failure_sig(text) {
        let check = detect::check_of(command, agent.cwd.as_deref());
        agent.failures.push(Failure { check, at: ts, sig, turn_start: agent.turn_start, label: label.into() });
    }
}

/// Codex's answer for a command that has not ended; the last form is what its own scripts print.
static STILL_RUNS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"Process running with session ID|Script running with cell ID|(?i)session_id\W{1,3}\d").unwrap()
});

/// A command that passed ends the failures of the same check: going on from there is no loop.
fn note_pass(agent: &mut Agent, command: &str) {
    if !agent.failures.is_empty() && !command.is_empty() {
        let check = detect::check_of(command, agent.cwd.as_deref());
        agent.failures.retain(|f| f.check != check);
    }
}

/// Whose message it is. Notes Assieme held and delivers as one batch carry no marker: they are their first sender's.
fn giver(text: &str) -> String {
    static HELD: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^assieme: \d+ quiet notes? held while you were busy:\n- from (.+?) at ").unwrap()
    });
    HELD.captures(text).map_or_else(|| wake_sender(text).0, |m| m[1].into())
}

/// Whether the person wrote this message. Assieme's own carry no marker either, only its name in front.
fn from_person(text: &str) -> bool {
    wake_sender(text).0 == HUMAN && !text.starts_with("assieme: ")
}

pub(super) fn note_wake(agent: &mut Agent, ts: Timestamp, text: &str) {
    let (sender, channel) = wake_sender(text);
    if sender != HUMAN {
        agent.wakes.push((ts, sender.clone()));
    }
    if from_person(text) {
        agent.person_at = Some(ts);
    }
    if channel != "notify" {
        agent.work_for = Some(giver(text)); // its own background job ending goes on with the same work
    }
    agent.turn_by = Some(sender);
}

/// A user row's typed text: the string, or its text blocks joined by spaces.
pub(super) fn user_text(content: Option<&Value>) -> Read<String> {
    match content {
        Some(Value::String(s)) => Ok(s.clone()),
        Some(Value::Array(blocks)) => Ok(crate::adapters::texts(blocks, " ", true)?.unwrap_or_default()),
        _ => Ok(String::new()),
    }
}

/// A missing tool name or label, as the log shows it.
pub(super) fn shown(v: Option<&str>) -> String {
    v.unwrap_or("?").into()
}

/// The deny rules that apply in a folder.
pub(super) type Rules<'a> = &'a dyn Fn(&str) -> Vec<(String, String)>;

/// The files a reading consulted besides its log, with their mtimes then.
pub(crate) type Stamp = Vec<(PathBuf, Option<SystemTime>)>;

/// Deny rules with the stamp of the files they came from.
pub(crate) type Stamped = (Vec<(String, String)>, Stamp);

pub(super) fn stat(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// Whether every file in `stamp` still has the mtime it was stamped with.
pub(crate) fn unchanged(stamp: &Stamp) -> bool {
    stamp.iter().all(|(p, t)| stat(p) == *t)
}

/// Adds `files` to `stamp`; a file already there keeps its first mtime.
pub(super) fn add(stamp: &RefCell<Stamp>, files: Stamp) {
    let mut stamp = stamp.borrow_mut();
    for (path, t) in files {
        if !stamp.iter().any(|(p, _)| *p == path) {
            stamp.push((path, t));
        }
    }
}

/// Notes `path` in `stamp`, statted before it is read.
pub(super) fn note(stamp: &RefCell<Stamp>, path: PathBuf) {
    let t = stat(&path);
    add(stamp, vec![(path, t)]);
}

/// A folder's deny rules (`rules::load`) with the files it reads, statted before it reads them. Only the person's own
/// for a folder macOS would ask about.
pub(crate) fn rules_stamped(cwd: &str, user: &Path) -> Stamped {
    let cwd = if crate::teammap::asks_first(Some(cwd)) { "" } else { cwd };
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
pub(super) struct Kept {
    mtime: SystemTime,
    len: u64,
    ino: u64,
    stamp: Stamp,
    /// Before naming, children, `finish` and the running check, which run on every call.
    agent: Agent,
    /// A Codex log's `session_meta` payload.
    meta: Option<Value>,
    pub(super) used: Instant,
}

pub(super) static READ: LazyLock<Mutex<HashMap<(PathBuf, bool), Kept>>> = LazyLock::new(Mutex::default);
#[cfg(test)]
thread_local!(pub(super) static READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) });

/// `parse(stamp)`, or the kept result when `path` and its stamp are unchanged since. Only a good reading is kept.
pub(super) fn kept(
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
        && let Some(k) = lock(&READ)
            .get_mut(&key)
            .filter(|k| (k.mtime, k.len, k.ino) == (mtime, m.len(), ino) && unchanged(&k.stamp))
    {
        k.used = Instant::now();
        return Ok((k.agent.clone(), k.meta.clone()));
    }
    #[cfg(test)]
    READS.with(|c| c.set(c.get() + 1));
    let stamp = RefCell::default();
    let (mut agent, meta) = parse(&stamp)?;
    if let Some(p) = agent.progress.as_mut().filter(|p| p.cut)
        && let Some(was) = lock(&READ).get(&key).filter(|k| k.ino == ino).and_then(|k| k.agent.progress)
    {
        p.since = p.since.min(was.since); // the last progress has left the tail: still where an earlier reading saw it
    }
    // a long turn's prompt leaves the tail too
    // shortcut: a brain that has just started does not know when such a turn began, until the next one
    if agent.turn_start.is_none() {
        agent.turn_start = lock(&READ).get(&key).filter(|k| k.ino == ino).and_then(|k| k.agent.turn_start);
    }
    // one full memory takes megabytes of log, so the fills an earlier reading saw have left the tail too
    // shortcut: a brain that has just started counts from its first reading
    if let Some(k) = lock(&READ).get(&key).filter(|k| k.ino == ino) {
        let first = agent.fills.first().map(|f| f.at);
        let left = k.agent.fills.iter().filter(|f| first.is_none_or(|t| f.at < t)).cloned();
        agent.fills = left.chain(std::mem::take(&mut agent.fills)).collect();
    }
    if let Some(hour) = agent.last.map(|t| t - jiff::SignedDuration::from_hours(1)) {
        agent.fills.retain(|f| f.at >= hour);
    }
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
        lock(&READ).insert(key, k);
    }
    Ok((agent, meta))
}

type Row = Map<String, Value>;

/// `first` and the log's last rows, with the progress they show: its tail and all that was written since the last
/// reading, and further back until a call has finished. Claude Code writes over `TAIL_BYTES` of notes after a full memory.
fn recent_rows(
    path: &Path,
    show_text: bool,
    first: Option<Row>,
    progress: impl Fn(&[Row]) -> Option<Progress>,
) -> Read<(Vec<Row>, Option<Progress>)> {
    const MOST: u64 = 8 * TAIL_BYTES;
    let len = std::fs::metadata(path).map_err(|_| Bad)?.len();
    let seen = lock(&READ).get(&(path.to_path_buf(), show_text)).map_or(len, |k| k.len);
    let mut size = (len.saturating_sub(seen) + TAIL_BYTES).min(MOST);
    loop {
        let rows = tail_rows(path, size).map_err(|_| Bad)?;
        let rows: Vec<Row> = first.iter().cloned().chain(rows).collect();
        let shown = progress(&rows);
        if shown.is_some() || size >= len.min(MOST) {
            return Ok((rows, shown));
        }
        size = (size * 2).min(MOST);
    }
}

/// The first `cwd` a Claude Code log records: the folder it was started in.
pub(super) fn first_cwd(path: &Path) -> Option<String> {
    use std::io::{BufRead, BufReader, Read as _};
    let head = BufReader::new(std::fs::File::open(path).ok()?.take(FIRST_ROW_MAX));
    head.lines()
        .map_while(Result::ok)
        .find_map(|l| loads(&l)?["cwd"].as_str().filter(|c| !c.is_empty()).map(String::from))
}

pub(super) fn claude_log(
    path: &Path,
    show_text: bool,
    keep: bool,
    rules_for: &impl Fn(&str) -> Stamped,
) -> Read<(Agent, Option<Value>)> {
    kept(path, show_text, keep, |stamp| {
        let mut a = Agent::new("", "claude-code", path);
        let rules = recording(rules_for, stamp);
        let (rows, progress) =
            recent_rows(path, show_text, None, |rows| events::progress(&events::claude(rows).events))?;
        read_claude(&mut a, &rows, show_text, &rules, stamp)?;
        a.progress = progress;
        a.started_in = first_cwd(path);
        Ok((a, None))
    })
}

pub(super) fn codex_log(path: &Path, show_text: bool, keep: bool) -> Read<(Agent, Option<Value>)> {
    kept(path, show_text, keep, |stamp| {
        let mut a = Agent::new("", "codex", path);
        let first = first_row(path).map_err(|_| Bad)?;
        let Value::Object(first_map) = &first else { return Err(Bad) };
        let meta = or_obj(first_map.get("payload"))?.cloned().map(Value::Object).unwrap_or_else(|| json!({}));
        let (rows, progress) = recent_rows(path, show_text, Some(first_map.clone()), |rows| {
            events::progress(&events::codex(rows).events)
        })?;
        read_codex(&mut a, &rows, show_text, stamp)?;
        a.progress = progress;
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
    for p in crate::adapters::claude_logs(claude_dir).into_iter().filter(recent) {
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
        let idle_guardian = kind == Some("guardian") && a.state != WORKING;
        if a.last.is_some() && !idle_guardian && !crate::ladder::subagent_log(&p, &[first]) {
            let cwd = meta.get("cwd").and_then(Value::as_str).map(String::from);
            out.push((p, a.source, cwd));
        }
    }
    out
}

/// Claude Code's notes that background shells ended (`<task-id>…</task-id>`, one or more) close them.
pub(super) fn shells_ended(agent: &mut Agent, text: &str) {
    for id in text.split("<task-id>").skip(1).filter_map(|t| t.split_once("</task-id>")).map(|t| t.0) {
        agent.background.retain(|t| t.task_id != id);
    }
}

/// Keeps what a call's output adds to the memory (`status::Fill`).
fn note_fill(agent: &mut Agent, at: Timestamp, tool: &str, command: &str, size: usize) {
    let inner = crate::shell::commands_of(Some(command)); // Codex's script names the commands it ran
    let command = inner.first().map_or(command, String::as_str);
    let job = detect::heavy_runs(command, &[]).into_iter().next().map(|(_, _, label)| label);
    // a command that can't be read has no program: its first word can be a variable that holds a secret
    let program = || crate::shell::segments(command).and_then(|_| crate::shell::program(command));
    let what = match job.or_else(program) {
        Some(program) => format!("the output of `{program}`"), // never its arguments: they can hold secrets
        None if tool == "Read" => "the files it read".into(),
        None => String::new(),
    };
    agent.fills.push(Fill { at, what: Some(what), size });
}

/// About how many characters of memory an output takes. An image takes about 1,500 tokens, whatever its encoding.
fn size_of(content: Option<&Value>) -> usize {
    match content {
        Some(Value::String(t)) => t.len(),
        Some(Value::Array(blocks)) => blocks.iter().map(|b| b["text"].as_str().map_or(6000, str::len)).sum(),
        _ => 0,
    }
}

pub(super) fn read_claude(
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
            if o.get("compactMetadata").is_none_or(|m| m["trigger"] != "manual")
                && let Some(at) = o.get("timestamp").and_then(crate::model::parse_ts)
            {
                agent.fills.push(Fill { at, what: None, size: 0 });
            }
            continue;
        }
        // a shell that ends mid-turn: Claude Code queues its note as an attachment, not as a user row
        let queued = o.get("attachment").filter(|a| a["type"] == "queued_command");
        if let Some(prompt) = queued.map(|a| &a["prompt"]) {
            let text = prompt.as_str().map_or_else(|| prompt.to_string(), String::from);
            shells_ended(agent, &text);
            let by = giver(&text);
            if ![HUMAN, "subagent"].contains(&by.as_str())
                && let Some(ts) = o.get("timestamp").and_then(crate::model::parse_ts)
            {
                agent.heard.push((ts, by));
            }
            // the person wrote mid-turn: a question at its end is for them, whoever started the turn
            if o["attachment"]["origin"]["kind"] == "human" && giver(&text) == HUMAN {
                (agent.turn_by, agent.work_for) = (Some(HUMAN.into()), Some(HUMAN.into()));
                if from_person(&text) {
                    agent.person_at = o.get("timestamp").and_then(crate::model::parse_ts).or(agent.person_at);
                }
            }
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
                // only the question it ends with is kept, never the rest of the text
                agent.asked = crate::prompts::asked_in(last);
                agent.said_stop = STOPPED.is_match(last);
                agent.ask_since = Some(ts);
            }
            if blocks.iter().any(|b| is(b, "tool_use")) {
                (agent.asked, agent.ask_since) = (None, None);
            }
            for b in blocks.iter().filter(|b| is(b, "tool_use")) {
                let name = b.get("name").and_then(Value::as_str);
                let cmd = if name == Some("Bash") { get_str(or_obj(b.get("input"))?, "command") } else { None };
                let label = match (name, cmd.filter(|c| !c.is_empty())) {
                    (n, Some(c)) => command_label(&shown(n), c, show_text),
                    (n, None) => shown(n),
                };
                let id = id_of(b.get("id"));
                if name == Some("AskUserQuestion") {
                    let listed = |v: &Value, key: &str| v[key].as_array().cloned().unwrap_or_default();
                    let label = |o: &Value| o["label"].as_str().map(String::from);
                    let questions = listed(&b["input"], "questions");
                    agent.choices =
                        questions.iter().map(|q| listed(q, "options").iter().filter_map(label).collect()).collect();
                }
                if matches!(name, Some("TaskStop" | "KillShell" | "KillBash")) {
                    let input = or_obj(b.get("input"))?;
                    let task = get_str(input, "task_id").or(get_str(input, "shell_id")).unwrap_or("");
                    agent.background.retain(|t| t.task_id != task);
                }
                agent.open(
                    id.clone(),
                    Call { name: name.unwrap_or("").into(), label, command: cmd.unwrap_or("").into() },
                );
                if let Some(cmd) = cmd.filter(|c| !c.is_empty()) {
                    agent.ran(ts, vec![cmd.into()]);
                    let targets = message_targets(cmd, "send");
                    agent.sends.extend(targets.into_iter().map(|t| (ts, t)));
                    note_heavy(agent, cmd, ts, &id, stamp);
                }
            }
            agent.error = None;
            match get(msg, "stop_reason") {
                // an error ended the turn, whatever its stop reason says; Claude Code may still try again by itself
                _ if o.get("isApiErrorMessage").is_some_and(util::is_set) => {
                    (agent.state, agent.ended) = (IDLE.into(), Some(ts));
                    agent.pending.clear();
                    agent.error = texts.last().map(|t| t.to_string());
                }
                Some(Value::String(r)) if r == "end_turn" => (agent.state, agent.ended) = (IDLE.into(), Some(ts)),
                Some(r) if util::is_set(r) => (agent.state, agent.ended) = (WORKING.into(), None),
                _ => {}
            }
        } else if kind == Some("user") && o.get("isMeta").is_some_and(util::is_set) {
            // another session's message wakes an agent that an error stopped; a command's own note does not
            if agent.error.is_some() && !user_text(content)?.starts_with("<local-command-") {
                (agent.state, agent.ended, agent.error) = (WORKING.into(), None, None);
            }
        } else if kind == Some("user") {
            agent.last = Some(ts);
            let text = user_text(content)?;
            // a compaction's summary, or a command Claude Code ran itself and what it printed: no turn starts
            if o.get("isCompactSummary").is_some_and(util::is_set)
                || ["<command-name>", "<local-command-"].iter().any(|p| text.starts_with(p))
            {
                continue;
            }
            (agent.state, agent.ended, agent.error) = (WORKING.into(), None, None);
            if text.starts_with("[Request interrupted") {
                // the person pressed Esc: the turn is over
                (agent.state, agent.ended) = (IDLE.into(), Some(ts));
                agent.pending.clear();
                continue;
            }
            shells_ended(agent, &text);
            if !text.is_empty() {
                agent.turn_start = Some(ts);
                agent.said_stop = false;
                agent.cmds.clear();
                agent.pending.clear();
                (agent.asked, agent.ask_since) = (None, None);
                note_wake(agent, ts, &text);
            }
            for b in blocks.iter().filter(|b| is(b, "tool_result")) {
                let id = id_of(b.get("tool_use_id"));
                let tool = agent.pop(&id);
                agent.heavy_end.insert(id, ts);
                let result = or_obj(o.get("toolUseResult")).ok().flatten();
                if let (Some(task), Some(Call { command: cmd, .. })) = (get_str(result, "backgroundTaskId"), &tool) {
                    let out = get_str(result, "backgroundOutputPath").unwrap_or("");
                    agent.background.push(BackgroundShell {
                        task_id: task.into(),
                        at: ts,
                        command: cmd.clone(),
                        output: out.into(),
                    });
                }
                let out = match b.get("content") {
                    Some(Value::String(t)) => t.clone(),
                    other => other.unwrap_or(&Value::Null).to_string(),
                };
                let Some(Call { name, label, command: cmd }) = tool else { continue };
                note_fill(agent, ts, &name, &cmd, size_of(b.get("content")));
                if !get_true(Some(b), "is_error") {
                    if get_str(result, "backgroundTaskId").is_none() {
                        note_pass(agent, &cmd); // one sent to the background still runs
                    }
                    continue;
                }
                if crate::rules::REFUSED.is_match(&out) {
                    let rules = rules_for(agent.cwd.as_deref().unwrap_or(""));
                    let (why, advice) = crate::rules::explain(&out, &name, &cmd, &rules, None);
                    agent.refused.push(Refusal { at: ts, label, why, advice });
                } else if name == "Bash" && !get_true(Some(o), "toolDenialBeforeRun") {
                    // a command the person said no to never ran, so it is no failure to go in circles on
                    note_failure(agent, &out, ts, &label, &cmd);
                }
            }
        }
    }
    Ok(())
}

pub(super) fn read_codex(
    agent: &mut Agent,
    rows: &[Map<String, Value>],
    show_text: bool,
    stamp: &RefCell<Stamp>,
) -> Read<()> {
    for o in rows {
        let payload = or_obj(o.get("payload")); // a payload that isn't an object makes the row bad where it is first read
        let row_type = o.get("type").and_then(Value::as_str);
        if row_type == Some("compacted") {
            agent.context = 0; // history was summarised: the old context size no longer applies
            if let Some(at) = o.get("timestamp").and_then(crate::model::parse_ts) {
                agent.fills.push(Fill { at, what: None, size: 0 });
            }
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
                    (agent.asked, agent.ask_since) = (None, None);
                }
            }
            Some("message") if role == Some("assistant") => {
                let text = crate::adapters::joined(get(p, "content"), " ")?;
                let text = text.trim_end_matches(char::is_whitespace);
                if !text.is_empty() {
                    agent.asked = crate::prompts::asked_in(text);
                    agent.said_stop = STOPPED.is_match(text);
                    agent.ask_since = Some(ts);
                }
            }
            Some("task_started") => {
                (agent.state, agent.ended, agent.error) = (WORKING.into(), None, None);
                agent.turn_start = Some(ts);
                agent.said_stop = false;
                agent.cmds.clear();
                agent.pending.clear();
            }
            Some("task_complete" | "turn_aborted") => {
                (agent.state, agent.ended) = (IDLE.into(), Some(ts));
                agent.pending.clear();
                let error = get(p, "error")
                    .filter(|e| !e["codex_error_info"].as_str().is_some_and(|i| i.contains("usage_limit")));
                agent.error = error.and_then(|e| e["message"].as_str()).map(String::from);
            }
            Some(k) if k.contains("approval_request") || k.contains("request_user_input") => {
                (agent.state, agent.ended) = (WORKING.into(), None);
                agent.pending =
                    vec![("ask".into(), Call { name: k.into(), label: "approval".into(), command: String::new() })];
                agent.ask_since = Some(ts);
            }
            Some("function_call" | "custom_tool_call") => {
                let p = p.ok_or(Bad)?;
                let cmd = crate::adapters::codex_command(p)?;
                let name = p.get("name").filter(|v| util::is_set(v)).map(as_text);
                let label = crate::adapters::codex_label(name.as_deref().unwrap_or("?"), &cmd, show_text);
                let id = id_of(p.get("call_id"));
                let tool_name = p.get("name").and_then(Value::as_str).unwrap_or("").to_string();
                agent.pending = vec![(id.clone(), Call { name: tool_name, label, command: cmd.clone() })];
                if !cmd.is_empty() && !crate::shell::only_looks(&cmd) {
                    // Codex code mode: one exec call is a JavaScript program; the commands it passes as `cmd: "…"` are what ran
                    let inner =
                        if name.as_deref() == Some("exec") { crate::shell::commands_of(Some(&cmd)) } else { vec![] };
                    agent.ran(ts, if inner.is_empty() { vec![cmd.clone()] } else { inner });
                    let targets = message_targets(&cmd, "send");
                    agent.sends.extend(targets.into_iter().map(|t| (ts, t)));
                    note_heavy(agent, &cmd, ts, &id, stamp);
                }
            }
            Some("function_call_output" | "custom_tool_call_output") => {
                let id = id_of(get(p, "call_id"));
                let tool = agent.pop(&id);
                agent.heavy_end.insert(id, ts);
                let out = output_text(get(p, "output"))?;
                let Some(Call { name, label, command: mut cmd }) = tool else { continue };
                if ["wait", "write_stdin"].contains(&name.as_str()) || crate::shell::only_looks(&cmd) {
                    cmd = agent.running.clone().unwrap_or(cmd);
                } else if STILL_RUNS.is_match(&out) {
                    agent.running = Some(cmd.clone());
                }
                note_fill(agent, ts, &name, &cmd, out.len());
                if crate::adapters::CODEX_REFUSED.is_match(&out) {
                    agent.refused.push(Refusal {
                        at: ts,
                        label,
                        why: "Codex sandbox or approval".into(),
                        advice: String::new(),
                    });
                } else if detect::codex_failed(&out) {
                    let inner = crate::shell::commands_of(Some(&cmd));
                    let label = inner.first().map_or(label, |c| command_label("Bash", c, show_text));
                    note_failure(agent, &out, ts, &label, &cmd);
                } else if crate::reviewer::facts::CODEX_EXIT_0.is_match(&out) {
                    note_pass(agent, &cmd);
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
