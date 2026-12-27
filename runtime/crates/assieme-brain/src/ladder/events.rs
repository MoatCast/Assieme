//! Transcript rows as events: one per tool call, message, prompt, usage figure, stop and compaction. No command,
//! output or message text is kept.
use super::blockers::{self, Blocker};
use crate::adapters::{self, Bad, Read, get, get_str, get_true, id_of, int, or_obj};
use crate::prelude::*;
use crate::{detect, status, util};
use sha1::{Digest, Sha1};

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Call,
    Message,
    Prompt { person: bool },
    Usage,
    Stop,
    Compact,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Outcome {
    Ok,
    Error,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TestRun {
    pub passed: bool,
    pub touches_edited: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub at: Timestamp,
    pub kind: Kind,
    /// "" unless a call.
    pub tool: String,
    /// Hash of the normalised input; 0 unless a call.
    pub input: u64,
    /// `Ok` unless a call failed.
    pub outcome: Outcome,
    /// Hash of the normalised output; 0 unless a call.
    pub result: u64,
    /// `detect::failure_sig` of a failed shell command, as today's rule reads it.
    pub sig: Option<String>,
    /// Output tokens; usage only.
    pub tokens: i64,
    /// Files a successful edit call wrote.
    pub edits: Vec<String>,
    /// A call that ran tests.
    pub test: Option<TestRun>,
    /// Working-tree hash, filled only by the live runner.
    pub tree: Option<String>,
    /// What stopped a call that needs the person; no text is kept.
    pub blocker: Option<Blocker>,
    /// A prompt nobody wrote to help it on: Assieme's own "No progress" message (`live::asks_for_progress`), or the
    /// summary Claude Code adds once the memory is full.
    pub nudge: bool,
}

/// A blocked call with its text, for a nudge's evidence. Kept apart from `Event`, which holds none.
#[derive(Debug, Clone, PartialEq)]
pub struct BlockedCall {
    pub at: Timestamp,
    pub blocker: Blocker,
    pub command: String,
    pub output: String,
}

/// A call with its text, for a nudge's evidence. Kept apart from `Event`, which holds none.
#[derive(Debug, Clone, PartialEq)]
pub struct CallText {
    /// The row that starts the call.
    pub row: usize,
    pub at: Timestamp,
    pub tool: String,
    /// The shell command; "" for any other tool.
    pub command: String,
    pub output: String,
    pub failed: bool,
}

impl Event {
    pub(crate) fn new(at: Timestamp, kind: Kind) -> Event {
        Event {
            at,
            kind,
            tool: String::new(),
            input: 0,
            outcome: Outcome::Ok,
            result: 0,
            sig: None,
            tokens: 0,
            edits: vec![],
            test: None,
            tree: None,
            blocker: None,
            nudge: false,
        }
    }

    /// Whether "No progress" counts from this event: the person or a teammate wrote, an edit was saved, a test run
    /// passed, or the person answered the agent's own question.
    pub(crate) fn progressed(&self) -> bool {
        (matches!(self.kind, Kind::Prompt { .. }) && !self.nudge)
            || !self.edits.is_empty()
            || self.test.as_ref().is_some_and(|t| t.passed)
            || crate::status::ASK_TOOLS.contains(&self.tool.as_str())
    }

    /// The call as one token: the tool, its input and how it ended.
    pub fn token(&self) -> Token {
        (self.tool.clone(), self.input, self.outcome.clone())
    }
}

pub type Token = (String, u64, Outcome);

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Stream {
    pub cwd: Option<String>,
    pub events: Vec<Event>,
}

/// First 8 bytes of sha1, big-endian: stable across builds.
pub(crate) fn hash64(text: &str) -> u64 {
    let digest = Sha1::digest(text.as_bytes());
    u64::from_be_bytes(std::array::from_fn(|i| digest[i]))
}

fn collapse(text: &str) -> String {
    util::words(text).join(" ")
}

/// Where "No progress" counts from, in the events read.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Progress {
    /// The last event that `progressed`, else the first one read.
    pub since: Timestamp,
    /// The latest finished call.
    pub called: Timestamp,
    /// `since` is where the reading starts: the real one came before.
    pub cut: bool,
}

pub(crate) fn progress(events: &[Event]) -> Option<Progress> {
    let last = events.iter().rfind(|e| e.progressed());
    Some(Progress {
        since: last.or(events.first())?.at,
        called: events.iter().rfind(|e| e.kind == Kind::Call)?.at,
        cut: last.is_none(),
    })
}

/// A call waiting for its result.
struct Open {
    /// The row that starts the call; `Builder::open` sets it.
    row: usize,
    tool: String,
    input: u64,
    command: String,
    edits: Vec<String>,
}

#[derive(Default)]
struct Builder {
    out: Stream,
    /// The row being read, and the row each event came from (parallel to `out.events`).
    row: usize,
    rows: Vec<usize>,
    open: BTreeMap<String, Open>,
    /// Call ids already closed: a resumed session's log repeats the earlier rows.
    closed: BTreeSet<String>,
    edited: Vec<String>,
    /// The project's own heavy commands, for the folder they were read in.
    heavy: Option<(Option<String>, Vec<String>)>,
    /// Set by `blocked_calls`: keep the text of blocked calls.
    keep: bool,
    blocked: Vec<BlockedCall>,
    calls: Vec<CallText>,
}

impl Builder {
    fn push(&mut self, at: Timestamp, kind: Kind) {
        self.rows.push(self.row);
        self.out.events.push(Event::new(at, kind));
    }

    fn prompt(&mut self, at: Timestamp, text: &str) {
        self.push(at, Kind::Prompt { person: adapters::wake_sender(text).0 == crate::model::HUMAN });
        if let Some(e) = self.out.events.last_mut() {
            e.nudge = crate::live::asks_for_progress(text);
        }
    }

    fn usage(&mut self, at: Timestamp, tokens: i64) {
        if tokens > 0 {
            self.rows.push(self.row);
            self.out.events.push(Event { tokens, ..Event::new(at, Kind::Usage) });
        }
    }

    fn open(&mut self, id: String, call: Open) {
        if !self.closed.contains(&id) {
            self.open.insert(id, Open { row: self.row, ..call });
        }
    }

    fn runs_tests(&mut self, command: &str) -> bool {
        let cwd = self.out.cwd.clone();
        if self.heavy.as_ref().is_none_or(|(at, _)| *at != cwd) {
            let extra = detect::project_heavy(cwd.as_deref());
            self.heavy = Some((cwd, extra));
        }
        let extra = &self.heavy.as_ref().unwrap().1;
        crate::shell::commands_of(Some(command))
            .iter()
            .any(|c| detect::heavy_runs(c, extra).iter().any(|run| run.0 == "test"))
    }

    fn close(&mut self, id: &str, at: Timestamp, failed: bool, output: &str, sig: Option<String>) {
        let Some(call) = self.open.remove(id) else { return };
        self.closed.insert(id.into());
        let test = self.runs_tests(&call.command).then(|| TestRun {
            passed: !failed,
            touches_edited: self.edited.iter().any(|f| names(f, &call.command) || names(f, output)),
        });
        // a failing test prints the code under test's own errors (403 Forbidden, permission denied), not the agent's;
        // a refusal of the test command still counts
        let blocker = blockers::classify(failed && test.is_none(), output);
        if let (true, Some(blocker)) = (self.keep, blocker) {
            let (command, output) = (call.command.clone(), output.to_string());
            self.blocked.push(BlockedCall { at, blocker, command, output });
        }
        if self.keep {
            let (tool, command, output) = (call.tool.clone(), call.command.clone(), output.to_string());
            self.calls.push(CallText { row: call.row, at, tool, command, output, failed });
        }
        let edits = if failed { vec![] } else { call.edits };
        self.edited.extend(edits.iter().cloned());
        self.rows.push(self.row);
        self.out.events.push(Event {
            tool: call.tool,
            input: call.input,
            outcome: if failed { Outcome::Error } else { Outcome::Ok },
            result: hash64(&collapse(&detect::scrub(output))),
            sig,
            edits,
            test,
            blocker,
            ..Event::new(at, Kind::Call)
        });
    }
}

/// Whether a text names an edited file: its file name, or its parent folder's name followed by `/`.
fn names(file: &str, text: &str) -> bool {
    let path = Path::new(file);
    let part = |p: Option<&std::ffi::OsStr>| p.and_then(|p| p.to_str()).map(String::from);
    part(path.file_name()).is_some_and(|name| text.contains(&name))
        || part(path.parent().and_then(Path::file_name)).is_some_and(|dir| text.contains(&format!("{dir}/")))
}

pub fn claude(rows: &[Map<String, Value>]) -> Stream {
    claude_rows(rows, false).map(|b| b.out).unwrap_or_default()
}

fn claude_rows(rows: &[Map<String, Value>], keep: bool) -> Read<Builder> {
    let mut b = Builder { keep, ..Builder::default() };
    // Rows repeat by uuid in a resumed session; a message split over rows repeats its usage and stop reason.
    let (mut rows_seen, mut counted, mut stopped) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    for (i, o) in rows.iter().enumerate() {
        b.row = i;
        if let Some(uuid) = o.get("uuid").and_then(Value::as_str)
            && !rows_seen.insert(uuid)
        {
            continue;
        }
        if let Some(cwd) = o.get("cwd").filter(|v| util::is_set(v)) {
            b.out.cwd = Some(adapters::as_text(cwd));
        }
        let kind = o.get("type").and_then(Value::as_str);
        let Some(at) = o.get("timestamp").and_then(crate::model::parse_ts) else { continue };
        if kind == Some("system") && o.get("subtype").and_then(Value::as_str) == Some("compact_boundary") {
            b.push(at, Kind::Compact);
            continue;
        }
        let msg = or_obj(o.get("message"))?;
        let content = get(msg, "content");
        let blocks: Vec<&Map<String, Value>> = match content {
            Some(Value::Array(a)) => a.iter().filter_map(Value::as_object).collect(),
            _ => vec![],
        };
        let is = |block: &Map<String, Value>, t: &str| block.get("type").and_then(Value::as_str) == Some(t);
        if kind == Some("assistant") {
            let id = id_of(get(msg, "id"));
            let tokens = int(get(or_obj(get(msg, "usage"))?, "output_tokens"))?;
            if tokens > 0 && (id.is_empty() || counted.insert(id.clone())) {
                b.usage(at, tokens);
            }
            let mut said = false;
            for block in blocks.iter().filter(|x| is(x, "text")) {
                said |= match block.get("text") {
                    None => false,
                    Some(Value::String(t)) => !t.trim().is_empty(),
                    Some(_) => return Err(Bad),
                };
            }
            let mut called = false;
            for block in blocks.iter().filter(|x| is(x, "tool_use")) {
                called = true;
                let tool = get_str(Some(block), "name").unwrap_or("").to_string();
                let input = or_obj(block.get("input"))?;
                let command = if tool == "Bash" { get_str(input, "command").unwrap_or("") } else { "" };
                let normal = if tool == "Bash" {
                    collapse(command)
                } else {
                    let mut canonical = block.get("input").cloned().unwrap_or_default();
                    canonical.sort_all_objects();
                    canonical.to_string()
                };
                let field = match tool.as_str() {
                    "Edit" | "Write" | "MultiEdit" => "file_path",
                    "NotebookEdit" => "notebook_path",
                    _ => "",
                };
                let edits = get_str(input, field).map(String::from).into_iter().collect();
                let call = Open { row: 0, input: hash64(&normal), command: command.into(), edits, tool };
                b.open(id_of(block.get("id")), call);
            }
            if said && !called {
                b.push(at, Kind::Message);
            }
            if get_str(msg, "stop_reason") == Some("end_turn") && (id.is_empty() || stopped.insert(id)) {
                b.push(at, Kind::Stop);
            }
        } else if kind == Some("user") && !get_true(Some(o), "isMeta") {
            if let Some(text) = adapters::try_text_of(content.unwrap_or(&Value::Null))?.filter(|t| !t.is_empty()) {
                b.prompt(at, &text);
                if get_true(Some(o), "isCompactSummary")
                    && let Some(e) = b.out.events.last_mut()
                {
                    e.nudge = true;
                }
            }
            for block in blocks.iter().filter(|x| is(x, "tool_result")) {
                let id = id_of(block.get("tool_use_id"));
                let out = match block.get("content") {
                    Some(Value::String(t)) => t.clone(),
                    other => other.unwrap_or(&Value::Null).to_string(),
                };
                let failed = get_true(Some(block), "is_error");
                let shell = b.open.get(&id).is_some_and(|c| c.tool == "Bash");
                let sig = (failed && shell && !crate::rules::REFUSED.is_match(&out))
                    .then(|| detect::failure_sig(&out))
                    .flatten();
                b.close(&id, at, failed, &out, sig);
            }
        }
    }
    Ok(b)
}

/// The row each event of `claude(rows)` or `codex(rows)` came from, by event index: a call's is its result's. Rows a
/// resumed log repeats add no event, so the rows are in file order whatever the timestamps say.
pub(crate) fn event_rows(rows: &[Map<String, Value>], codex: bool) -> Vec<usize> {
    let built = if codex { codex_rows(rows, false) } else { claude_rows(rows, false) };
    built.map(|b| b.rows).unwrap_or_default()
}

pub fn codex(rows: &[Map<String, Value>]) -> Stream {
    codex_rows(rows, false).map(|b| b.out).unwrap_or_default()
}

fn codex_rows(rows: &[Map<String, Value>], keep: bool) -> Read<Builder> {
    let mut b = Builder { keep, ..Builder::default() };
    let mut last_total = None; // the same count is re-emitted between calls
    for (i, o) in rows.iter().enumerate() {
        b.row = i;
        let row_type = o.get("type").and_then(Value::as_str);
        let at = o.get("timestamp").and_then(crate::model::parse_ts);
        if row_type == Some("compacted") {
            if let Some(at) = at {
                b.push(at, Kind::Compact);
            }
            continue;
        }
        let p = or_obj(o.get("payload"))?;
        if matches!(row_type, Some("session_meta" | "turn_context")) {
            if let Some(cwd) = get(p, "cwd").filter(|v| util::is_set(v)) {
                b.out.cwd = Some(adapters::as_text(cwd));
            }
            continue;
        }
        let Some(at) = at else { continue };
        let role = get_str(p, "role");
        match get_str(p, "type") {
            Some("message") if role == Some("user") => {
                let text = adapters::joined(get(p, "content"), " ")?;
                if !adapters::injected(&text) {
                    b.prompt(at, &text);
                }
            }
            Some("message") if role == Some("assistant") => {
                if !adapters::joined(get(p, "content"), " ")?.trim().is_empty() {
                    b.push(at, Kind::Message);
                }
            }
            Some("function_call" | "custom_tool_call") => {
                let p = p.ok_or(Bad)?;
                let command = adapters::codex_command(p)?;
                let tool = get_str(Some(p), "name").unwrap_or("").to_string();
                let edits = if tool == "apply_patch" || command.contains("apply_patch") {
                    patched(&crate::shell::commands_of(Some(&command)).join("\n"))
                } else {
                    vec![]
                };
                // a tool with no command (Codex's `js` takes `code`) differs by its whole input
                let input = match command.as_str() {
                    "" => {
                        hash64(&p.get("arguments").or_else(|| p.get("input")).map(Value::to_string).unwrap_or_default())
                    }
                    command => hash64(&collapse(command)),
                };
                let call = Open { row: 0, input, command, edits, tool };
                b.open(id_of(p.get("call_id")), call);
            }
            Some("function_call_output" | "custom_tool_call_output") => {
                let out = adapters::output_text(get(p, "output"))?;
                let failed = detect::codex_failed(&out);
                let sig =
                    (failed && !adapters::CODEX_REFUSED.is_match(&out)).then(|| detect::failure_sig(&out)).flatten();
                b.close(&id_of(get(p, "call_id")), at, failed, &out, sig);
            }
            Some("token_count") => {
                let info = get(p, "info").and_then(Value::as_object);
                let total = get(info, "total_token_usage");
                if info.is_some() && (total.is_none() || total != last_total) {
                    last_total = total;
                    b.usage(at, int(get(or_obj(get(info, "last_token_usage"))?, "output_tokens"))?);
                }
            }
            Some("task_complete") => b.push(at, Kind::Stop),
            _ => {}
        }
    }
    Ok(b)
}

/// The calls a blocker ended, with their text, for a nudge's evidence. Text is kept here only.
pub fn blocked_calls(rows: &[Map<String, Value>], source: &str) -> Vec<BlockedCall> {
    let built = match source {
        "claude-code" => claude_rows(rows, true),
        "codex" => codex_rows(rows, true),
        _ => return vec![],
    };
    built.map(|b| b.blocked).unwrap_or_default()
}

/// Every closed call with its text, oldest first. `source` is `status::Agent::source`.
pub fn call_texts(rows: &[Map<String, Value>], source: &str) -> Vec<CallText> {
    let built = match source {
        "claude-code" => claude_rows(rows, true),
        "codex" => codex_rows(rows, true),
        _ => return vec![],
    };
    built.map(|b| b.calls).unwrap_or_default()
}

/// The files an `apply_patch` call writes.
pub(crate) fn patched(patch: &str) -> Vec<String> {
    const MARKS: [&str; 3] = ["*** Add File: ", "*** Update File: ", "*** Delete File: "];
    util::lines(patch)
        .into_iter()
        .filter_map(|line| MARKS.iter().find_map(|mark| line.trim_start().strip_prefix(mark)))
        .map(|file| file.trim().to_string())
        .collect()
}

/// One transcript's events. `source` is `status::Agent::source`; `tail` reads only the log's last bytes. A log that
/// can't be read, a damaged one and any other kind of agent give an empty stream.
pub fn read(path: &Path, source: &str, tail: Option<u64>) -> Stream {
    if !matches!(source, "claude-code" | "codex") {
        return Stream::default();
    }
    let rows = tail_rows(path, source, tail);
    if source == "codex" { codex(&rows) } else { claude(&rows) }
}

/// A transcript's rows, or only its last `tail` bytes; a Codex tail starts with the log's first row, its
/// `session_meta`, whose folder decides which commands are tests. Empty when it can't be read.
pub fn tail_rows(path: &Path, source: &str, tail: Option<u64>) -> Vec<Map<String, Value>> {
    let rows = match tail {
        None => Ok(adapters::rows(path)),
        Some(size) => status::tail_rows(path, size).and_then(|mut rows| {
            if source == "codex"
                && let Some(first) = adapters::into_object(status::first_row(path)?)
            {
                rows.insert(0, first); // `session_meta`, which the tail may have cut off
            }
            Ok(rows)
        }),
    };
    rows.unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const OUTPUT: &str = "running tests\nerror: assertion failed in the parser\ntest result: FAILED. 1 failed";

    use crate::ladder::fixtures::rows;
    fn tool_use(id: &str, name: &str, input: Value) -> Value {
        json!({"type": "assistant", "timestamp": "2026-11-25T10:00:00Z", "cwd": "/w",
               "message": {"content": [{"type": "tool_use", "id": id, "name": name, "input": input}]}})
    }
    fn tool_result(id: &str, error: bool, out: &str) -> Value {
        json!({"type": "user", "timestamp": "2026-11-25T10:00:05Z",
               "message": {"content": [{"type": "tool_result", "tool_use_id": id, "is_error": error, "content": out}]}})
    }
    fn bash(id: &str, command: &str, error: bool, out: &str) -> [Value; 2] {
        [tool_use(id, "Bash", json!({"command": command})), tool_result(id, error, out)]
    }
    fn calls(s: &Stream) -> Vec<&Event> {
        s.events.iter().filter(|e| e.kind == Kind::Call).collect()
    }
    fn kinds(s: &Stream) -> Vec<Kind> {
        s.events.iter().map(|e| e.kind.clone()).collect()
    }

    #[test]
    fn progress_counts_from_an_edit_a_passing_test_or_an_answer() {
        let seen = |rows_: &[Value]| {
            let mut s = claude(&rows(rows_));
            // the helpers give every row one time
            s.events.iter_mut().enumerate().for_each(|(i, e)| e.at = Timestamp::from_second(i as i64).unwrap());
            progress(&s.events).map(|p| p.since.as_second())
        };
        let said =
            |text: &str| json!({"type": "user", "timestamp": "2026-11-25T10:00:09Z", "message": {"content": text}});
        assert_eq!(seen(&[]), None);
        assert_eq!(seen(&[bash("a", "ls", false, ""), bash("b", "cargo test", true, OUTPUT)].concat()), Some(0));
        assert_eq!(seen(&[bash("a", "ls", false, ""), bash("b", "cargo test", false, "ok")].concat()), Some(1));
        let asked = [tool_use("q", "AskUserQuestion", json!({})), tool_result("q", false, "yes")];
        assert_eq!(seen(&[bash("a", "ls", false, ""), asked].concat()), Some(1));
        let then = |text: &str| [bash("a", "ls", false, "").to_vec(), vec![said(text)]].concat();
        assert_eq!(seen(&then("carry on")), Some(1));
        assert_eq!(seen(&then(crate::live::NO_PROGRESS_NUDGE)), Some(0), "Assieme's own message is not progress");
        let mut summary = said("This session is being continued from a previous conversation.");
        summary["isCompactSummary"] = json!(true);
        let full = [bash("a", "ls", false, "").to_vec(), vec![summary]].concat();
        assert_eq!(seen(&full), Some(0), "a full memory's summary is not a message");
    }

    #[test]
    fn claude_bash_failure_is_one_error_call() {
        let s = claude(&rows(&bash("t1", "cargo  test", true, OUTPUT)));
        let calls = calls(&s);
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].tool, "Bash");
        assert_eq!(calls[0].outcome, Outcome::Error);
        assert_eq!(calls[0].input, hash64("cargo test"));
        assert_eq!(calls[0].sig, crate::detect::failure_sig(OUTPUT));
        assert!(calls[0].sig.is_some());
        assert!(calls[0].test.as_ref().is_some_and(|t| !t.passed));
        assert_eq!(s.cwd.as_deref(), Some("/w"));
    }

    #[test]
    fn same_output_with_other_numbers_hashes_the_same() {
        let a = claude(&rows(&bash("t1", "make", true, "failed at line 12 of the parser")));
        let b = claude(&rows(&bash("t2", "make", true, "failed at line  40 of the parser")));
        assert_eq!(a.events[0].result, b.events[0].result);
    }

    #[test]
    fn edit_then_test_naming_the_file_touches_it() {
        let mut all = vec![tool_use("e1", "Edit", json!({"file_path": "src/foo.rs"})), tool_result("e1", false, "ok")];
        all.extend(bash("t1", "cargo test foo.rs", false, "ok"));
        let s = claude(&rows(&all));
        assert_eq!(s.events[0].edits, vec!["src/foo.rs".to_string()]);
        assert!(s.events[1].test.as_ref().is_some_and(|t| t.passed && t.touches_edited));
    }

    #[test]
    fn test_naming_no_edited_file_does_not_touch() {
        let mut all = vec![tool_use("e1", "Edit", json!({"file_path": "src/foo.rs"})), tool_result("e1", false, "ok")];
        all.extend(bash("t1", "cargo test", false, "running lib/bar.rs"));
        let s = claude(&rows(&all));
        assert!(s.events[1].test.as_ref().is_some_and(|t| !t.touches_edited));
    }

    #[test]
    fn failed_edit_edits_no_file() {
        let s = claude(&rows(&[
            tool_use("e1", "Write", json!({"file_path": "src/foo.rs"})),
            tool_result("e1", true, "no"),
        ]));
        assert!(s.events[0].edits.is_empty());
    }

    #[test]
    fn resumed_rows_give_one_event() {
        let once = bash("t1", "make", false, "ok");
        let s = claude(&rows(&[once.clone(), once].concat()));
        assert_eq!(calls(&s).len(), 1);
    }

    #[test]
    fn a_message_split_over_rows_counts_once() {
        // Claude Code writes one row per content block, each repeating the message's usage and stop reason
        let row = |block: Value| {
            json!({"type": "assistant", "timestamp": "2026-11-25T10:00:00Z", "message":
                   {"id": "m1", "stop_reason": "end_turn", "usage": {"output_tokens": 50}, "content": [block]}})
        };
        let s = claude(&rows(&[row(json!({"type": "thinking"})), row(json!({"type": "text", "text": "done"}))]));
        assert_eq!(kinds(&s), vec![Kind::Usage, Kind::Stop, Kind::Message]);
        assert_eq!(s.events[0].tokens, 50);
    }

    #[test]
    fn cut_tail_is_skipped() {
        let s = claude(&rows(&[tool_result("gone", false, "ok"), tool_use("t2", "Bash", json!({"command": "ls"}))]));
        assert!(calls(&s).is_empty());
    }

    #[test]
    fn bad_row_gives_an_empty_stream() {
        let s = codex(&rows(&[json!({"type": "response_item", "timestamp": "2026-11-25T10:00:00Z", "payload": "x"})]));
        assert!(s.events.is_empty());
    }

    #[test]
    fn other_sources_give_no_events() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.jsonl");
        let text: String = bash("t1", "make", false, "ok").iter().map(|v| format!("{v}\n")).collect();
        std::fs::write(&path, text).unwrap();
        assert!(read(&path, "gemini", None).events.is_empty());
        assert_eq!(read(&path, "claude-code", None).events.len(), 1);
        assert_eq!(read(&path, "claude-code", Some(1 << 20)).events.len(), 1);
        assert!(read(&dir.path().join("missing"), "claude-code", None).events.is_empty());
    }

    #[test]
    fn prompt_from_person_and_from_agent() {
        let user =
            |text: &str| json!({"type": "user", "timestamp": "2026-11-25T10:00:00Z", "message": {"content": text}});
        let s = claude(&rows(&[user("fix the bug"), user(r#"<asm from="builder">done</asm>"#)]));
        assert_eq!(kinds(&s), vec![Kind::Prompt { person: true }, Kind::Prompt { person: false }]);
    }

    #[test]
    fn codex_stream_reads_calls_usage_stop_and_patch_edits() {
        let row =
            |payload: Value| json!({"type": "response_item", "timestamp": "2026-11-25T10:00:00Z", "payload": payload});
        let count = row(json!({"type": "token_count",
            "info": {"total_token_usage": {"total_tokens": 500}, "last_token_usage": {"output_tokens": 120}}}));
        let s = codex(&rows(&[
            json!({"type": "session_meta", "payload": {"cwd": "/w"}}),
            row(json!({"type": "function_call", "name": "exec_command", "call_id": "c1",
                       "arguments": "{\"cmd\": \"cargo test\"}"})),
            row(json!({"type": "function_call_output", "call_id": "c1", "output": "Process exited with code 1"})),
            count.clone(),
            count, // Codex writes the same count again between calls
            row(json!({"type": "custom_tool_call", "name": "apply_patch", "call_id": "c2",
                       "input": "*** Begin Patch\n*** Update File: a/b.rs\n*** End Patch"})),
            row(json!({"type": "custom_tool_call_output", "call_id": "c2", "output": "Success"})),
            row(json!({"type": "task_complete"})),
        ]));
        assert_eq!(kinds(&s), vec![Kind::Call, Kind::Usage, Kind::Call, Kind::Stop]);
        assert_eq!(s.events[0].outcome, Outcome::Error);
        assert_eq!(s.events[1].tokens, 120);
        assert_eq!(s.events[2].edits, vec!["a/b.rs".to_string()]);
        assert_eq!(s.cwd.as_deref(), Some("/w"));
    }

    #[test]
    fn a_failed_call_carries_its_blocker_and_no_text() {
        let s = claude(&rows(&bash("t1", "pnpm i", true, "zsh: command not found: pnpm")));
        assert_eq!(s.events[0].blocker, Some(Blocker::MissingTool));
        assert!(!format!("{:?}", s.events).contains("pnpm"));
        let row =
            |payload: Value| json!({"type": "response_item", "timestamp": "2026-11-25T10:00:00Z", "payload": payload});
        let s = codex(&rows(&[
            row(json!({"type": "function_call", "name": "exec_command", "call_id": "c1",
                       "arguments": "{\"cmd\": \"touch /etc/x\"}"})),
            row(json!({"type": "function_call_output", "call_id": "c1",
                       "output": "touch: Permission denied\nProcess exited with code 1"})),
        ]));
        assert_eq!(s.events[0].blocker, Some(Blocker::Permission));
        assert!(!format!("{:?}", s.events).contains("/etc/x"));
    }

    #[test]
    fn a_failing_test_run_is_not_a_blocker_but_a_refused_one_is() {
        let s = claude(&rows(&bash("t1", "cargo test", true, "expected 200, got 403 Forbidden\ntest result: FAILED")));
        assert!(s.events[0].test.is_some());
        assert_eq!(s.events[0].blocker, None);
        let refused = "Permission to use Bash with command cargo test has been denied.";
        let s = claude(&rows(&bash("t1", "cargo test", true, refused)));
        assert_eq!(s.events[0].blocker, Some(Blocker::Permission));
    }

    #[test]
    fn blocked_calls_keep_the_command_and_output_of_blocked_calls_only() {
        let mut all = bash("t1", "make", false, "ok").to_vec();
        all.extend(bash("t2", "pnpm i", true, "zsh: command not found: pnpm"));
        all.extend(bash("t3", "curl x", true, "curl: (7) Connection refused"));
        let calls = blocked_calls(&rows(&all), "claude-code");
        let seen: Vec<_> = calls.iter().map(|c| (c.blocker, c.command.as_str())).collect();
        assert_eq!(seen, vec![(Blocker::MissingTool, "pnpm i"), (Blocker::Network, "curl x")]);
        assert!(calls[0].output.contains("pnpm"));
        assert!(blocked_calls(&rows(&all), "gemini").is_empty());
    }

    #[test]
    fn a_codex_tail_keeps_its_session_meta_row() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("rollout.jsonl");
        let meta = json!({"type": "session_meta", "timestamp": "2026-11-25T10:00:00Z", "payload": {"cwd": "/w"}});
        let pad = json!({"type": "response_item", "timestamp": "2026-11-25T10:00:01Z",
                         "payload": {"type": "reasoning", "summary": "x".repeat(400)}});
        std::fs::write(&path, format!("{meta}\n{}", format!("{pad}\n").repeat(10))).unwrap();
        let tail = tail_rows(&path, "codex", Some(1000));
        assert_eq!(tail[0]["type"], "session_meta");
        assert_eq!(codex(&tail).cwd.as_deref(), Some("/w"));
        assert_ne!(tail_rows(&path, "claude-code", Some(1000))[0]["type"], "session_meta");
    }

    #[test]
    fn event_keeps_no_text() {
        let s = claude(&rows(&bash("t1", "cargo test secretword", true, OUTPUT)));
        let shown = format!("{:?}", s.events);
        assert!(!shown.contains("secretword") && !shown.contains("assertion"));
    }
}
