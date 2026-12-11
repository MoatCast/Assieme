//! An agent's sessions, found from its worktree, and the last turn of its newest session that edited files.
use crate::adapters::{self, get, get_str, get_true, id_of};
use crate::ladder::events;
use crate::ladder::window::{self, What};
use crate::prelude::*;
use std::time::SystemTime;

/// A session file's quiet time after which its agent counts as done.
pub const QUIET_S: i64 = 120;

#[derive(Debug, Clone)]
pub struct Session {
    pub path: PathBuf,
    /// `"claude"` or `"codex"`.
    pub source: &'static str,
    pub subagent: bool,
    pub cwd: String,
    pub started: Option<Timestamp>,
}

#[derive(Debug)]
pub struct Turn {
    pub rows: Vec<Map<String, Value>>,
    pub source: &'static str,
    /// The prompt row opening the last turn with a successful edit.
    pub start: usize,
    pub last_edit: usize,
    /// The session's last row.
    pub end: usize,
}

#[derive(Debug)]
pub enum Read {
    Turn(Turn),
    Working,
    NotFound,
}

fn stamp(t: SystemTime) -> Option<Timestamp> {
    Timestamp::try_from(t).ok()
}

/// Every `.jsonl` file under `dir`, recursively.
fn jsonl_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        // file_type does not follow links, so a symlink loop ends
        if e.file_type().is_ok_and(|f| f.is_dir()) {
            jsonl_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "jsonl") {
            out.push(p);
        }
    }
}

/// The first of a file's first 50 rows that has a timestamp, and the first row; the file is
/// never read whole.
fn head(path: &Path) -> (Option<Map<String, Value>>, Option<Timestamp>) {
    let Ok(rows) = adapters::rows_iter(path) else { return (None, None) };
    let mut first = None;
    for row in rows.take(50) {
        let at = row.get("timestamp").and_then(crate::model::parse_ts);
        let first = first.get_or_insert(row.clone());
        if at.is_some() {
            return (Some(first.clone()), at);
        }
    }
    (first, None)
}

/// The agent's sessions modified at or after `since`, oldest first.
pub fn sessions(worktree: &Path, since: Timestamp, claude_dir: &Path, codex_dir: &Path) -> Vec<Session> {
    let cwd = worktree.to_string_lossy().into_owned();
    let folder = claude_dir.join(crate::adapters::claude_project_name(&cwd));
    // filtered by modified time before any head is read: the Codex folder holds every project's sessions
    let recent = |dir: &Path| {
        let mut files = vec![];
        jsonl_files(dir, &mut files);
        let modified = |p: &PathBuf| std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(stamp);
        files.into_iter().filter_map(|p| modified(&p).filter(|m| *m >= since).map(|m| (p, m))).collect::<Vec<_>>()
    };
    let mut found = vec![];
    for (path, m) in recent(&folder) {
        let subagent = path.parent().is_some_and(|d| d.file_name().is_some_and(|n| n == "subagents"));
        let started = head(&path).1;
        found.push((Session { path, source: "claude", subagent, cwd: cwd.clone(), started }, m));
    }
    // Codex keeps every project's sessions together: this worktree's are those whose first row names it exactly
    // (review::said compares canonical folders)
    for (path, m) in recent(codex_dir) {
        let (Some(first), started) = head(&path) else { continue };
        let Some(Value::Object(p)) = first.get("payload") else { continue };
        if p.get("cwd").and_then(Value::as_str) != Some(&cwd) {
            continue;
        }
        let subagent = p.get("source").is_some_and(|s| s.get("subagent").is_some());
        found.push((Session { path, source: "codex", subagent, cwd: cwd.clone(), started }, m));
    }
    found.sort_by_key(|(_, m)| *m);
    found.into_iter().map(|(s, _)| s).collect()
}

/// When the branch was created: the last entry of its reflog.
pub fn branch_born(project: &str, branch: &str) -> Option<Timestamp> {
    let out =
        crate::worktree::git_env(project, &["reflog", "show", "--date=unix", "--format=%gd", branch], &[]).ok()?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let last = text.lines().rev().find(|l| !l.trim().is_empty())?;
    let secs = last.split_once("@{")?.1.strip_suffix('}')?.parse().ok()?;
    Timestamp::from_second(secs).ok()
}

/// The rows of the files in order; a resumed Claude Code session repeats earlier rows, which are dropped by `uuid`.
pub fn rows(sessions: &[&Session]) -> Vec<Map<String, Value>> {
    let mut seen = BTreeSet::new();
    let all = sessions.iter().flat_map(|s| adapters::rows(&s.path));
    all.filter(|r| r.get("uuid").and_then(Value::as_str).is_none_or(|u| seen.insert(u.to_string()))).collect()
}

/// The session's last turn with a successful edit, with the turns after it. `Working` while that turn has not ended.
/// A shell command that writes one of `changed` (the diff's files) in place counts as an edit here, so work done only
/// with `perl -i` or a script still has a turn; `edits` keeps it out, and the outside-edits fact names it.
pub fn read(main: &Session, now: Timestamp, pane_alive: bool, changed: &[String]) -> Read {
    let rows = rows(&[main]);
    // a write counts whatever the whole command's exit: `sed -i … && cargo build` writes even when the build fails
    let shell = |c: &&Call| c.change.is_none() && changed.iter().any(|f| shell_edit(&c.command, f));
    let calls = raw(&rows).calls;
    let Some(last_edit) = calls.iter().filter(|c| c.edited() || shell(c)).map(|c| c.row).max() else {
        return Read::NotFound;
    };
    let steps = window::steps(&rows);
    let start = steps.iter().filter(|s| s.what == What::Prompt && s.row <= last_edit).map(|s| s.row).next_back();
    let quiet = std::fs::metadata(&main.path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(stamp)
        .is_some_and(|m| now.as_second() - m.as_second() >= QUIET_S);
    let ended = !pane_alive || quiet || steps.iter().any(|s| s.what == What::End && s.row > last_edit);
    if !ended {
        return Read::Working;
    }
    let end = rows.len() - 1;
    Read::Turn(Turn { rows, source: main.source, start: start.unwrap_or(0), last_edit, end })
}

/// Whether `text` names repo path `file`: a path word of it is the file, or one ends with the other after a `/`
/// (`crates/x.rs` after a `cd`, or an absolute path).
// shortcut: a bare file name also matches a same-named file elsewhere (`mod.rs`); compare folders if that misleads
fn names_file(text: &str, file: &str) -> bool {
    let tail = |long: &str, short: &str| long == short || long.ends_with(&format!("/{short}"));
    text.split(|c: char| !(c.is_alphanumeric() || "_-./".contains(c)))
        .map(|w| w.trim_start_matches("./"))
        .any(|w| !w.is_empty() && (tail(file, w) || tail(w, file)))
}

/// Whether a shell command writes `file` in place: `sed -i` or `perl -i` naming it, a redirect or `tee` into it,
/// `cp`, `mv` or `install` onto it, or Python that writes files (`write_text`, `open(.., "w")`) naming it.
pub(crate) fn shell_edit(command: &str, file: &str) -> bool {
    static IN_PLACE: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"\b(?:sed|perl|ruby)\b[^\n;&|]*\s-[\w.]*i\b").unwrap());
    static PYTHON: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r#"\.write_text\(|\.write_bytes\(|\bopen\([^)\n]*,\s*(?:mode\s*=\s*)?['"][wa]"#).unwrap()
    });
    static TARGET: LazyLock<regex::Regex> = LazyLock::new(|| {
        let word = r#"['"]?([^\s'";&|<>()]+)"#;
        let to = r#"(?:^|[^0-9&>-])>>?\s*"#; // `2>&1` and `->` are not writes
        let copy = r#"\b(?:cp|mv|install)\s+[^;&|\n]*?\s"#;
        let end = r#"['"]?\s*(?:$|[;&|\n)])"#;
        regex::Regex::new(&format!(r#"{to}{word}|\btee\s+(?:-a\s+)?{word}|{copy}{word}{end}"#)).unwrap()
    });
    let anywhere = (IN_PLACE.is_match(command) || PYTHON.is_match(command)) && names_file(command, file);
    anywhere
        || TARGET.captures_iter(command).any(|c| (1..=3).filter_map(|i| c.get(i)).any(|t| names_file(t.as_str(), file)))
}

/// The 1-based position of `row` among the steps of the file.
pub fn step_number(rows: &[Map<String, Value>], row: usize) -> Option<usize> {
    window::steps(rows).iter().position(|s| s.row == row).map(|i| i + 1)
}

/// Repo-relative paths written by successful edit calls, with their rows. A path outside the worktree is dropped.
pub fn edits(rows: &[Map<String, Value>], cwd: &str, worktree: &str) -> Vec<(String, usize)> {
    let mut out = vec![];
    for call in raw(rows).calls.iter().filter(|c| c.edited()) {
        let change = call.change.as_deref().unwrap_or("");
        let files = if rows[call.row].contains_key("payload") {
            events::patched(change)
        } else {
            // the first line is "*** <tool> <file>"
            change
                .lines()
                .next()
                .and_then(|l| l.strip_prefix("*** ")?.split_once(' '))
                .map(|(_, f)| f.to_string())
                .into_iter()
                .collect()
        };
        for file in files {
            let full = Path::new(cwd).join(&file); // an absolute path stays as it is
            let Ok(rel) = full.strip_prefix(worktree) else { continue };
            if !rel.as_os_str().is_empty() && !rel.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
                out.push((rel.to_string_lossy().into_owned(), call.row));
            }
        }
    }
    out
}

/// The text a bundle takes from a transcript, by row: prompts, the agent's messages, and calls with their results.
#[derive(Default)]
pub(crate) struct Raw {
    pub(crate) prompts: BTreeMap<usize, String>,
    pub(crate) says: Vec<(usize, String)>,
    pub(crate) calls: Vec<Call>,
}

pub(crate) struct Call {
    pub(crate) row: usize,
    /// What an edit call changes; None for any other call.
    pub(crate) change: Option<String>,
    pub(crate) command: String,
    /// The output, and whether the call failed.
    pub(crate) result: Option<(String, bool)>,
}

impl Call {
    pub(crate) fn edited(&self) -> bool {
        self.change.is_some() && self.result.as_ref().is_some_and(|(_, failed)| !failed)
    }
}

/// A Claude Code edit's input as changed lines under the file's name.
pub(crate) fn change(tool: &str, input: &Value) -> String {
    let file = input["file_path"].as_str().or(input["notebook_path"].as_str()).unwrap_or("");
    let mut out = format!("*** {tool} {file}\n");
    let mut lines = |v: &Value| {
        for (key, mark) in [("old_string", '-'), ("new_string", '+'), ("content", '+'), ("new_source", '+')] {
            for line in v[key].as_str().unwrap_or("").lines() {
                out.extend([mark.to_string(), line.into(), "\n".into()]);
            }
        }
    };
    lines(input);
    input["edits"].as_array().into_iter().flatten().for_each(lines);
    out
}

/// Codex code mode: one `exec` call runs a JavaScript program whose commands go through `tools.exec_command({cmd})`
/// and whose edits go through `tools.apply_patch`. Its string literals -> (commands, patches): a command is a literal
/// after `cmd:`, or any literal with a space when the script passes `cmd` from a variable.
fn code_mode(js: &str) -> (Vec<String>, Vec<String>) {
    static FROM_VARIABLE: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"\{\s*cmd\s*[,}]").unwrap());
    let from_variable = FROM_VARIABLE.is_match(js);
    let after_cmd = |before: &str| {
        let key = before.trim_end().strip_suffix(':').map(|b| b.trim_end().trim_end_matches(['"', '\'']));
        key.and_then(|k| k.strip_suffix("cmd"))
            .is_some_and(|b| !b.ends_with(|c: char| c.is_alphanumeric() || "_$".contains(c)))
    };
    let (mut commands, mut patches) = (vec![], vec![]);
    for (start, text) in js_strings(js) {
        if text.trim_start().starts_with("*** Begin Patch") {
            patches.push(text);
        } else if after_cmd(&js[..start]) || from_variable && text.trim().contains(' ') {
            commands.push(text);
        }
    }
    (commands, patches)
}

/// A JavaScript program's string literals, decoded, each with its byte offset; comments skipped.
// shortcut: a regex literal or a nested template inside `${}` can misread the rest of the script; parse it if one shows up
fn js_strings(js: &str) -> Vec<(usize, String)> {
    let (mut out, mut it) = (vec![], js.char_indices().peekable());
    while let Some((i, c)) = it.next() {
        let next = it.peek().map(|p| p.1);
        match c {
            '/' if next == Some('/') => {
                it.by_ref().find(|p| p.1 == '\n');
            }
            '/' if next == Some('*') => {
                it.next();
                let mut star = false;
                it.by_ref().find(|p| std::mem::replace(&mut star, p.1 == '*') && p.1 == '/');
            }
            '"' | '\'' | '`' => {
                let mut s = String::new();
                while let Some((_, d)) = it.next() {
                    if d == c {
                        break;
                    }
                    if d != '\\' {
                        s.push(d);
                        continue;
                    }
                    match it.next().map(|p| p.1) {
                        Some('n') => s.push('\n'),
                        Some('t') => s.push('\t'),
                        Some('r') => s.push('\r'),
                        Some('u') => {
                            let hex: String =
                                (0..4).filter_map(|_| it.next_if(|p| p.1.is_ascii_hexdigit())).map(|p| p.1).collect();
                            s.extend(u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32));
                        }
                        Some('\n') | None => {}
                        Some(e) => s.push(e),
                    }
                }
                out.push((i, s));
            }
            _ => {}
        }
    }
    out
}

/// A code-mode script's output as Codex's header for one of its commands. Each `exec_command` result is a JSON line
/// with its `exit_code`, or a `session_id` while it still runs; which line belongs to which command is not known.
fn code_header(out: &str, commands: usize) -> String {
    static EXIT: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r#""exit_code"\s*:\s*(-?\d+)"#).unwrap());
    let codes: Vec<&str> = EXIT.captures_iter(out).map(|c| c.get(1).unwrap().as_str()).collect();
    if out.contains("\"session_id\"") {
        "Process running with session ID".into()
    } else if commands == 1 && codes.len() == 1 {
        format!("Process exited with code {}", codes[0])
    } else if codes.len() >= commands && codes.iter().all(|c| *c == "0") {
        "Process exited with code 0".into()
    } else {
        "Script completed".into()
    }
}

pub(crate) fn raw(rows: &[Map<String, Value>]) -> Raw {
    type Open = BTreeMap<String, (std::ops::Range<usize>, bool)>;
    let (mut r, mut open, mut seen) = (Raw::default(), Open::new(), BTreeSet::new());
    for (i, o) in rows.iter().enumerate() {
        // a resumed Claude Code session repeats its earlier rows
        if o.get("uuid").and_then(Value::as_str).is_some_and(|u| !seen.insert(u)) {
            continue;
        }
        let mut result = |id: String, out: String, failed: bool| {
            let Some((calls, code)) = open.get(&id).cloned() else { return };
            let commands = calls.clone().filter(|&c| r.calls[c].change.is_none()).count();
            let header = code.then(|| code_header(&out, commands));
            for c in calls {
                r.calls[c].result = Some(match &header {
                    Some(h) if r.calls[c].change.is_none() => {
                        (format!("{h}\nOutput:\n{out}"), crate::detect::codex_failed(h))
                    }
                    _ => (out.clone(), failed),
                });
            }
        };
        if let Some(Value::Object(p)) = o.get("payload") {
            let p = Some(p);
            match get_str(p, "type") {
                Some("message") => {
                    let text = adapters::joined(get(p, "content"), "\n").unwrap_or_default();
                    match get_str(p, "role") {
                        Some("user") => drop(r.prompts.insert(i, text)),
                        Some("assistant") => r.says.push((i, text)),
                        _ => {}
                    }
                }
                Some("function_call" | "custom_tool_call") => {
                    let first = r.calls.len();
                    let script = get_str(p, "input").filter(|_| get_str(p, "name") == Some("exec"));
                    let (commands, patches) = script.map(code_mode).unwrap_or_default();
                    let code = !commands.is_empty() || !patches.is_empty();
                    if code {
                        let parts = commands.into_iter().map(|command| (None, command));
                        let parts = parts.chain(patches.into_iter().map(|patch| (Some(patch), String::new())));
                        r.calls.extend(parts.map(|(change, command)| Call { row: i, change, command, result: None }));
                    } else {
                        let command = p.and_then(|p| adapters::codex_command(p).ok()).unwrap_or_default();
                        let patch = get_str(p, "name") == Some("apply_patch") || command.contains("apply_patch");
                        r.calls.push(Call { row: i, change: patch.then(|| command.clone()), command, result: None });
                    }
                    open.insert(id_of(get(p, "call_id")), (first..r.calls.len(), code));
                }
                Some("function_call_output" | "custom_tool_call_output") => {
                    let out = adapters::output_text(get(p, "output")).unwrap_or_default();
                    let failed = crate::detect::codex_failed(&out);
                    result(id_of(get(p, "call_id")), out, failed);
                }
                _ => {}
            }
            continue;
        }
        let msg = o.get("message").and_then(Value::as_object);
        let content = get(msg, "content");
        let blocks = content.and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_object);
        match get_str(Some(o), "type") {
            Some("assistant") => {
                for b in blocks {
                    let b = Some(b);
                    match get_str(b, "type") {
                        Some("text") => r.says.push((i, get_str(b, "text").unwrap_or("").into())),
                        Some("tool_use") => {
                            let tool = get_str(b, "name").unwrap_or("");
                            let input = get(b, "input").cloned().unwrap_or_default();
                            let edit = matches!(tool, "Edit" | "Write" | "MultiEdit" | "NotebookEdit");
                            let command = if tool == "Bash" { input["command"].as_str().unwrap_or("") } else { "" };
                            open.insert(id_of(get(b, "id")), (r.calls.len()..r.calls.len() + 1, false));
                            let change = edit.then(|| change(tool, &input));
                            r.calls.push(Call { row: i, change, command: command.into(), result: None });
                        }
                        _ => {}
                    }
                }
            }
            Some("user") => {
                if let Some(text) = content.and_then(adapters::text_of) {
                    r.prompts.insert(i, text);
                }
                for b in blocks.filter(|b| get_str(Some(b), "type") == Some("tool_result")) {
                    let out = match b.get("content") {
                        Some(Value::String(s)) => s.clone(),
                        Some(Value::Array(a)) => adapters::texts(a, "\n", false).ok().flatten().unwrap_or_default(),
                        _ => String::new(),
                    };
                    result(id_of(b.get("tool_use_id")), out, get_true(Some(b), "is_error"));
                }
            }
            _ => {}
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs::File;

    fn write(path: &Path, rows: &[Value]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, rows.iter().map(|r| r.to_string() + "\n").collect::<String>()).unwrap();
    }
    #[test]
    fn head_reads_past_a_line_that_is_not_text() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("s.jsonl");
        let (first, timed) = (json!({"type": "summary"}), json!({"type": "user", "timestamp": "2026-11-25T10:00:00Z"}));
        std::fs::write(&file, [first.to_string().as_bytes(), b"\n\xff\xfe\n", timed.to_string().as_bytes()].concat())
            .unwrap();
        let (got, at) = head(&file);
        assert_eq!(got.map(Value::Object), Some(first));
        assert_eq!(at, Some("2026-11-25T10:00:00Z".parse().unwrap()));
    }
    fn old() -> Timestamp {
        "2026-01-01T00:00:00Z".parse().unwrap()
    }
    fn set_mtime(path: &Path, at: Timestamp) {
        File::options().write(true).open(path).unwrap().set_modified(SystemTime::try_from(at).unwrap()).unwrap();
    }
    fn claude_prompt(uuid: &str, text: &str) -> Value {
        json!({"type": "user", "uuid": uuid, "timestamp": "2026-12-01T10:00:00Z", "message": {"role": "user", "content": text}})
    }
    fn claude_edit(uuid: &str, id: &str, file: &str) -> [Value; 2] {
        [
            json!({"type": "assistant", "uuid": uuid, "timestamp": "2026-12-01T10:00:01Z", "message": {"id": uuid, "content": [
                {"type": "tool_use", "id": id, "name": "Edit", "input": {"file_path": file, "old_string": "a", "new_string": "b"}}]}}),
            json!({"type": "user", "uuid": format!("{uuid}r"), "timestamp": "2026-12-01T10:00:02Z", "message": {"content": [
                {"type": "tool_result", "tool_use_id": id, "content": "ok"}]}}),
        ]
    }
    fn claude_test(uuid: &str, id: &str) -> [Value; 2] {
        [
            json!({"type": "assistant", "uuid": uuid, "timestamp": "2026-12-01T10:00:03Z", "message": {"id": uuid, "content": [
                {"type": "tool_use", "id": id, "name": "Bash", "input": {"command": "pytest"}}]}}),
            json!({"type": "user", "uuid": format!("{uuid}r"), "timestamp": "2026-12-01T10:00:04Z", "message": {"content": [
                {"type": "tool_result", "tool_use_id": id, "content": "3 passed"}]}}),
        ]
    }
    fn claude_end(uuid: &str) -> Value {
        json!({"type": "assistant", "uuid": uuid, "timestamp": "2026-12-01T10:00:05Z", "message": {"id": uuid,
            "stop_reason": "end_turn", "content": [{"type": "text", "text": "done"}]}})
    }
    fn session(path: &Path, rows: &[Value]) -> Session {
        write(path, rows);
        Session { path: path.into(), source: "claude", subagent: false, cwd: "/tmp/wt/a".into(), started: None }
    }
    fn as_rows(values: &[Value]) -> Vec<Map<String, Value>> {
        values.iter().map(|v| v.as_object().unwrap().clone()).collect()
    }

    #[test]
    fn finds_claude_sessions_and_subagents_by_folder() {
        let d = tempfile::tempdir().unwrap();
        let p = claude_prompt("u", "hand written");
        write(&d.path().join("-tmp-wt-a/s1.jsonl"), std::slice::from_ref(&p));
        write(&d.path().join("-tmp-wt-a/s1/subagents/x.jsonl"), std::slice::from_ref(&p));
        write(&d.path().join("-tmp-wt-b/s2.jsonl"), &[p]);
        let found = sessions(Path::new("/tmp/wt/a"), old(), d.path(), &d.path().join("none"));
        assert_eq!(found.len(), 2);
        assert_eq!(found.iter().filter(|s| s.subagent).count(), 1);
        assert!(found.iter().all(|s| s.source == "claude" && s.cwd == "/tmp/wt/a"));
    }

    #[test]
    fn finds_codex_sessions_by_first_line_cwd() {
        let d = tempfile::tempdir().unwrap();
        let meta =
            |cwd: &str| json!({"timestamp": "2026-12-01T10:00:00Z", "type": "session_meta", "payload": {"cwd": cwd}});
        write(&d.path().join("2026/12/01/a.jsonl"), &[meta("/tmp/wt/a")]);
        write(&d.path().join("2026/12/01/b.jsonl"), &[meta("/tmp/wt/b")]);
        let found = sessions(Path::new("/tmp/wt/a"), old(), &d.path().join("none"), d.path());
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].source, "codex");
        assert_eq!(found[0].cwd, "/tmp/wt/a");
        assert!(found[0].started.is_some());
    }

    #[test]
    fn skips_sessions_older_than_the_branch() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("-tmp-wt-a/s1.jsonl");
        write(&path, &[claude_prompt("u", "hand written")]);
        set_mtime(&path, "2026-06-01T00:00:00Z".parse().unwrap());
        let since: Timestamp = "2026-07-01T00:00:00Z".parse().unwrap();
        assert!(sessions(Path::new("/tmp/wt/a"), since, d.path(), d.path()).is_empty());
        assert_eq!(sessions(Path::new("/tmp/wt/a"), old(), d.path(), d.path()).len(), 1);
    }

    #[test]
    fn dedupes_resumed_rows_by_uuid() {
        let d = tempfile::tempdir().unwrap();
        let shared: Vec<Value> = (1..=3).map(|i| claude_prompt(&format!("s{i}"), "hand written")).collect();
        let mut second = shared.clone();
        second.push(claude_prompt("own", "hand written"));
        let a = session(&d.path().join("a.jsonl"), &shared);
        let b = session(&d.path().join("b.jsonl"), &second);
        assert_eq!(rows(&[&a, &b]).len(), 4);
    }

    #[test]
    fn last_edit_turn_includes_later_test_only_turns() {
        let d = tempfile::tempdir().unwrap();
        let mut v = vec![claude_prompt("p1", "first")];
        v.extend(claude_edit("e1", "t1", "/tmp/wt/a/src/x.rs"));
        v.push(claude_end("end1"));
        v.push(claude_prompt("p2", "second"));
        v.extend(claude_test("b1", "t2"));
        v.push(claude_end("end2"));
        let s = session(&d.path().join("s.jsonl"), &v);
        let Read::Turn(t) = read(&s, "2026-12-01T10:00:06Z".parse().unwrap(), true, &[]) else { panic!("no turn") };
        assert_eq!((t.start, t.last_edit, t.end), (0, 1, 7));
        assert_eq!(t.source, "claude");
    }

    #[test]
    fn turn_without_end_is_working_until_quiet() {
        let d = tempfile::tempdir().unwrap();
        let mut v = vec![claude_prompt("p1", "first")];
        v.extend(claude_edit("e1", "t1", "/tmp/wt/a/src/x.rs"));
        let s = session(&d.path().join("s.jsonl"), &v);
        let now = Timestamp::now();
        set_mtime(&s.path, now);
        assert!(matches!(read(&s, now, true, &[]), Read::Working));
        let later = now + jiff::SignedDuration::from_secs(QUIET_S + 1);
        assert!(matches!(read(&s, later, true, &[]), Read::Turn(_)));
    }

    #[test]
    fn pane_gone_counts_as_ended() {
        let d = tempfile::tempdir().unwrap();
        let mut v = vec![claude_prompt("p1", "first")];
        v.extend(claude_edit("e1", "t1", "/tmp/wt/a/src/x.rs"));
        let s = session(&d.path().join("s.jsonl"), &v);
        let now = Timestamp::now();
        set_mtime(&s.path, now);
        assert!(matches!(read(&s, now, false, &[]), Read::Turn(_)));
    }

    #[test]
    fn no_edit_anywhere_is_not_found() {
        let d = tempfile::tempdir().unwrap();
        let mut v = vec![claude_prompt("p1", "first")];
        v.extend(claude_test("b1", "t2"));
        v.push(claude_end("end1"));
        let s = session(&d.path().join("s.jsonl"), &v);
        assert!(matches!(read(&s, Timestamp::now(), false, &["src/x.rs".into()]), Read::NotFound));
    }

    #[test]
    fn a_shell_edit_of_a_changed_file_makes_a_turn() {
        let d = tempfile::tempdir().unwrap();
        let bash = |uuid: &str, id: &str, command: &str| {
            let mut s = claude_test(uuid, id);
            s[0]["message"]["content"][0]["input"]["command"] = json!(command);
            s
        };
        let mut v = vec![claude_prompt("p1", "first")];
        v.extend(bash("b1", "t1", "cd runtime && perl -0pi -e 's/a/b/' crates/x/src/newteam.rs"));
        v.extend(claude_test("b2", "t2"));
        v.push(claude_end("end1"));
        let s = session(&d.path().join("s.jsonl"), &v);
        let changed = ["runtime/crates/x/src/newteam.rs".to_string()];
        let Read::Turn(t) = read(&s, Timestamp::now(), false, &changed) else { panic!("no turn") };
        assert_eq!(t.last_edit, 1);
        assert!(edits(&t.rows, "/tmp/wt/a", "/tmp/wt/a").is_empty(), "a shell edit is not an edit call");
        // a write in a command that then fails still moves the last edit
        let mut failed = bash("b3", "t3", "sed -i '' 's/a/b/' crates/x/src/newteam.rs && cargo build");
        failed[1]["message"]["content"][0]["is_error"] = json!(true);
        let mut later = v.clone();
        later.pop();
        later.extend(failed);
        later.push(claude_end("end2"));
        let s = session(&d.path().join("f.jsonl"), &later);
        let Read::Turn(t) = read(&s, Timestamp::now(), false, &changed) else { panic!("no turn") };
        assert_eq!(t.last_edit, later.len() - 3);
        // a command that only reads the file is no edit
        let read_only = session(&d.path().join("r.jsonl"), &bash("b1", "t1", "grep -n x crates/x/src/newteam.rs"));
        assert!(matches!(read(&read_only, Timestamp::now(), false, &changed), Read::NotFound));
    }

    #[test]
    fn shell_edits_are_writes_that_name_the_file() {
        let f = "runtime/crates/x/src/newteam.rs";
        for command in [
            "sed -i '' 's/a/b/' runtime/crates/x/src/newteam.rs",
            "cd runtime && perl -0pi -e 's/a/b/' crates/x/src/newteam.rs",
            "cat > crates/x/src/newteam.rs <<'EOF'\nfn a() {}\nEOF",
            "printf x >> /wt/runtime/crates/x/src/newteam.rs",
            "echo x | tee -a newteam.rs",
            "cp /tmp/newteam.rs runtime/crates/x/src/newteam.rs",
            "mv runtime/crates/x/src/new.rs runtime/crates/x/src/newteam.rs && cargo test",
            "python3 - <<'PY'\nfrom pathlib import Path\np = Path('runtime/crates/x/src/newteam.rs')\np.write_text(p.read_text().replace('a', 'b'))\nPY",
            "python3 -c \"open('crates/x/src/newteam.rs', 'w').write('x')\"",
        ] {
            assert!(shell_edit(command, f), "{command}");
        }
        for command in [
            "cat runtime/crates/x/src/newteam.rs",
            "cargo test 2>&1 > /tmp/out.txt && grep newteam.rs /tmp/out.txt",
            "cp runtime/crates/x/src/newteam.rs /tmp/backup.rs",
            "sed -n 1,20p runtime/crates/x/src/newteam.rs",
            "sed -i '' 's/a/b/' runtime/crates/x/src/other.rs",
            "python3 -c \"print(open('newteam.rs').read())\"",
        ] {
            assert!(!shell_edit(command, f), "{command}");
        }
    }

    #[test]
    fn a_codex_script_that_writes_with_python_makes_a_turn() {
        let d = tempfile::tempdir().unwrap();
        let item = |p: Value| json!({"timestamp": "2026-12-01T10:00:00Z", "type": "response_item", "payload": p});
        let js = "const r = await tools.exec_command({cmd: `python3 - <<'PY'\nfrom pathlib import Path\nPath('src/trainlog.rs').write_text('x')\nPY`}); text(r);";
        let rows = [
            json!({"timestamp": "2026-12-01T10:00:00Z", "type": "session_meta", "payload": {"cwd": "/tmp/wt/a"}}),
            item(json!({"type": "custom_tool_call", "name": "exec", "call_id": "c1", "input": js})),
            item(
                json!({"type": "custom_tool_call_output", "call_id": "c1", "output": "Script completed\nOutput:\n{\"exit_code\":0}"}),
            ),
        ];
        write(&d.path().join("c.jsonl"), &rows);
        let s = Session {
            path: d.path().join("c.jsonl"),
            source: "codex",
            subagent: false,
            cwd: "/tmp/wt/a".into(),
            started: None,
        };
        let Read::Turn(t) = read(&s, Timestamp::now(), false, &["src/trainlog.rs".into()]) else { panic!("no turn") };
        assert_eq!(t.last_edit, 1);
    }

    #[test]
    fn edits_are_repo_relative() {
        let claude = as_rows(&[
            claude_prompt("p", "first"),
            claude_edit("e1", "t1", "/tmp/wt/a/src/x.rs")[0].clone(),
            claude_edit("e1", "t1", "/tmp/wt/a/src/x.rs")[1].clone(),
            claude_edit("e2", "t2", "/elsewhere/z.rs")[0].clone(),
            claude_edit("e2", "t2", "/elsewhere/z.rs")[1].clone(),
        ]);
        assert_eq!(edits(&claude, "/tmp/wt/a", "/tmp/wt/a"), vec![("src/x.rs".to_string(), 1)]);
        let patch = "*** Begin Patch\n*** Update File: src/y.rs\n@@\n-a\n+b\n*** End Patch";
        let item =
            |payload: Value| json!({"timestamp": "2026-12-01T10:00:00Z", "type": "response_item", "payload": payload});
        let codex = as_rows(&[
            json!({"timestamp": "2026-12-01T10:00:00Z", "type": "session_meta", "payload": {"cwd": "/tmp/wt/a"}}),
            item(json!({"type": "custom_tool_call", "name": "apply_patch", "call_id": "c1", "input": patch})),
            item(
                json!({"type": "custom_tool_call_output", "call_id": "c1", "output": "Success. Updated the following files:\nM src/y.rs"}),
            ),
        ]);
        assert_eq!(edits(&codex, "/tmp/wt/a", "/tmp/wt/a"), vec![("src/y.rs".to_string(), 1)]);
    }

    #[test]
    fn step_numbers_count_from_the_file_start() {
        let mut v = vec![claude_prompt("p1", "first")];
        v.extend(claude_edit("e1", "t1", "/tmp/wt/a/src/x.rs"));
        v.insert(0, json!({"type": "file-history-snapshot"}));
        v.push(claude_end("end1"));
        let rows = as_rows(&v);
        let steps = window::steps(&rows);
        assert_eq!(steps[0].row, 1, "the first row is no step");
        assert_eq!(step_number(&rows, steps[2].row), Some(3));
        assert_eq!(step_number(&rows, 0), None);
    }

    #[test]
    fn folder_name_turns_every_non_alphanumeric_into_a_dash() {
        let d = tempfile::tempdir().unwrap();
        write(&d.path().join("-tmp-my-wt-a/s1.jsonl"), &[claude_prompt("u", "hand written")]);
        let found = sessions(Path::new("/tmp/my wt_a"), old(), d.path(), &d.path().join("none"));
        assert_eq!(found.len(), 1);
    }

    #[test]
    fn a_symlink_loop_ends() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("-tmp-wt-a");
        write(&dir.join("s1.jsonl"), &[claude_prompt("u", "hand written")]);
        std::os::unix::fs::symlink(&dir, dir.join("loop")).unwrap();
        assert_eq!(sessions(Path::new("/tmp/wt/a"), old(), d.path(), &d.path().join("none")).len(), 1);
    }

    #[test]
    fn started_comes_from_the_first_row_with_a_timestamp() {
        let d = tempfile::tempdir().unwrap();
        let rows = [json!({"type": "file-history-snapshot"}), claude_prompt("u", "hand written")];
        write(&d.path().join("-tmp-wt-a/s1.jsonl"), &rows);
        let found = sessions(Path::new("/tmp/wt/a"), old(), d.path(), &d.path().join("none"));
        assert_eq!(found[0].started, Some("2026-12-01T10:00:00Z".parse().unwrap()));
    }

    #[test]
    fn branch_born_is_the_last_reflog_entry() {
        let d = tempfile::tempdir().unwrap();
        let p = std::fs::canonicalize(d.path()).unwrap().to_string_lossy().into_owned();
        let git = |args: &[&str]| assert!(crate::worktree::git_env(&p, args, &[]).unwrap().status.success());
        git(&["init", "-q", "-b", "main"]);
        git(&["config", "user.name", "T"]);
        git(&["config", "user.email", "t@t"]);
        git(&["commit", "-q", "--allow-empty", "-m", "first"]);
        git(&["branch", "work"]);
        let born = branch_born(&p, "work").unwrap();
        assert!((Timestamp::now().as_second() - born.as_second()).abs() < 60);
        assert_eq!(branch_born(&p, "missing"), None);
    }
}
