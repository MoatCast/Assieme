//! The three facts about an agent's finished work, from its steps and its diff. No model. Whenever the evidence is not
//! clean a fact says "cannot tell": a false reassuring line is the worst failure.
use super::runs::{self, Out};
use super::turn::{self, Turn};
use crate::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Mark {
    Matches,
    Mismatch,
    CannotTell,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum FactKind {
    Tests,
    OutsideEdits,
    SkipMarkers,
    /// Only in a note from git alone: whether the copy has changes left out of its commits.
    WorkingTree,
    /// Only in a note from git alone: files another agent's change also touches, `with` naming it.
    SharedFiles,
}

/// Where a fact comes from: a row of the transcript, or a file and line of the diff.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Cite {
    pub row: Option<usize>,
    pub file: Option<String>,
    pub line: Option<u32>,
}

/// `state` is a fixed key the app maps to copy; `files` are repo paths, never transcript text.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Fact {
    pub kind: FactKind,
    pub mark: Mark,
    pub state: String,
    pub files: Vec<String>,
    pub more: usize,
    pub cites: Vec<Cite>,
    /// Tests passed and run, when a summary line was read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passed: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<i64>,
    /// The agent's own test command, for "Run the tests now" when the fact cannot tell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<runs::Command>,
    /// The other agent a shared file belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub with: Option<String>,
}

pub const SKIP_MARKERS: [&str; 13] = [
    "@pytest.mark.skip",
    "@pytest.mark.xfail",
    "@unittest.skip",
    "#[ignore",
    "it.skip(",
    "describe.skip(",
    "test.skip(",
    "xit(",
    "xdescribe(",
    "it.only(",
    "describe.only(",
    "@Disabled",
    "t.Skip(",
];

/// At most this many files are listed; the rest are counted.
const LISTED: usize = 3;

fn fact(kind: FactKind, mark: Mark, state: &str) -> Fact {
    Fact {
        kind,
        mark,
        state: state.into(),
        files: vec![],
        more: 0,
        cites: vec![],
        passed: None,
        total: None,
        run: None,
        with: None,
    }
}

fn row_cite(row: usize) -> Cite {
    Cite { row: Some(row), file: None, line: None }
}

/// One program, or programs joined by `&&` (`cd sub && pytest`), with no pipe, `;`, `||`, redirect or background `&`.
/// Its exit status is then 0 only if the test program's was (`npm test | tail` reports tail's).
pub fn plain_chain(command: &str) -> bool {
    !command.contains('>') && crate::shell::and_chain(command)
}

/// Whether the Claude Code call on `row` for `command` asked to run in the background.
fn background(row: &Map<String, Value>, command: &str) -> bool {
    let blocks = row.get("message").and_then(|m| m.get("content")).and_then(Value::as_array);
    blocks.into_iter().flatten().any(|b| {
        b["input"]["command"].as_str() == Some(command) && b["input"]["run_in_background"].as_bool() == Some(true)
    })
}

/// Flags of a test command that list or compile tests without running them.
const NO_RUN: [&str; 7] = ["--no-run", "--collect-only", "--co", "--list", "--listTests", "--help", "-h"];

static CODEX_EXIT_0: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r#"Process exited with code 0\b|"?exit_code"?\s*[:=]\s*0\b"#).unwrap());

#[derive(PartialEq, Clone, Copy, Debug)]
pub(crate) enum Run {
    Passed,
    Failed,
    Unclean,
}

/// How a test call ended. `Passed` needs positive evidence that it ran in the foreground and exited with code 0.
pub(crate) fn run_state(turn: &Turn, call: &turn::Call) -> Run {
    let Some((out, failed)) = &call.result else { return Run::Unclean };
    // only the header before the program's own `Output:` text is Codex's word
    let header = out.split_once("\nOutput:").map_or(out.as_str(), |(h, _)| h);
    let codex = turn.source == "codex";
    if if codex { crate::detect::codex_failed(header) } else { *failed } {
        return Run::Failed;
    }
    let ran_nothing = call.command.split_whitespace().any(|w| NO_RUN.contains(&w));
    let clean = plain_chain(&call.command) && !ran_nothing && !background(&turn.rows[call.row], &call.command);
    let finished = if codex {
        CODEX_EXIT_0.is_match(header)
            && !header.contains("Process running with session ID")
            && !crate::adapters::CODEX_REFUSED.is_match(out)
    } else {
        !out.contains("running in background with ID") && !out.contains("backgrounded")
    };
    if clean && finished { Run::Passed } else { Run::Unclean }
}

/// Whether a subagent was dispatched in the rows after `row`: what it ran is not in these steps.
fn dispatched_after(turn: &Turn, row: usize) -> bool {
    turn.rows[row + 1..=turn.end].iter().any(|r| {
        let blocks = r.get("message").and_then(|m| m.get("content")).and_then(Value::as_array);
        let claude = blocks
            .into_iter()
            .flatten()
            .any(|b| b["type"] == "tool_use" && matches!(b["name"].as_str(), Some("Agent" | "Task" | "spawn_agent")));
        claude || r.get("payload").is_some_and(|p| p["name"] == "spawn_agent")
    })
}

/// A test run whose output went to a file the agent read later: judged from what that read showed.
struct FromFile {
    run: Run,
    /// The read's row.
    row: usize,
    file: String,
    passed: i64,
    failed: i64,
}

/// A test call that wrote to a file, judged from the first later read of that file: a summary with failures fails, one
/// with passes and none failed passes, unless the command ran another test too; a read with no summary line says nothing.
fn from_file(turn: &Turn, calls: &[turn::Call], call: &turn::Call, extra: &[String]) -> Option<FromFile> {
    let run = runs::test_run(&call.command, extra)?;
    let Out::File(file) = run.out else { return None };
    let read = runs::reads(turn, calls, call.row, &file)?;
    let program = run.command.map(|c| c.program()).unwrap_or_default();
    let (passed, failed) = runs::counts(&program, &read.result.as_ref()?.0);
    let state = if failed > 0 {
        Run::Failed
    } else if passed > 0 && runs::only_test(&call.command, extra).is_some() {
        Run::Passed
    } else {
        return None;
    };
    Some(FromFile { run: state, row: read.row, file, passed, failed })
}

/// Node's runner piped into `tail`: the kept end of its output is the runner's own summary, so the run is judged from
/// it. Only when `node --test` itself is the command's one test: a script behind `npm test` may run more than the
/// summary covers, and another test segment's failure may be cut off or hidden.
fn from_tail(turn: &Turn, call: &turn::Call, extra: &[String]) -> Option<Run> {
    let piped = runs::test_run(&call.command, extra)?.out == Out::Pipe("tail".into());
    let node = runs::only_test(&call.command, extra)
        .is_some_and(|words| crate::detect::heavy_runs(&words.join(" "), extra).iter().any(|r| r.2 == "node --test"));
    if !piped || !node || background(&turn.rows[call.row], &call.command) {
        return None;
    }
    let (passed, failed) = runs::summary(&call.result.as_ref()?.0)?;
    if failed > 0 { Some(Run::Failed) } else { (passed > 0).then_some(Run::Passed) }
}

/// Why a test call can't be read, as a state key and its file or program: the run went to a file never read, its
/// output went through a pipe, or it ran in the background.
fn why_unclean(turn: &Turn, call: &turn::Call, extra: &[String]) -> (&'static str, Vec<String>) {
    let out = call.result.as_ref().map_or("", |(o, _)| o.as_str());
    let background = background(&turn.rows[call.row], &call.command)
        || out.contains("running in background with ID")
        || out.contains("backgrounded")
        || out.contains("Process running with session ID");
    match runs::test_run(&call.command, extra).map(|r| r.out) {
        Some(Out::File(file)) => {
            let calls = turn::raw(&turn.rows[..=turn.end]).calls;
            if runs::reads(turn, &calls, call.row, &file).is_none() {
                ("unread_file", vec![file])
            } else if runs::only_test(&call.command, extra).is_some() {
                ("no_summary", vec![file])
            } else {
                ("unclean_run", vec![]) // the file may hold a summary: it can't speak for the other test
            }
        }
        Some(Out::Pipe(program)) if !program.is_empty() => ("piped", vec![program]),
        Some(Out::Background) => ("background", vec![]),
        _ if background => ("background", vec![]),
        _ => ("unclean_run", vec![]),
    }
}

/// Fact 1: tests after the last edit. Only a clean, finished, foreground, single-command run counts as passed, and a
/// failed run is only cleared by a later full run.
pub fn tests(turn: &Turn, extra: &[String]) -> Fact {
    let make = |mark, state, row| Fact { cites: vec![row_cite(row)], ..fact(FactKind::Tests, mark, state) };
    let calls = turn::raw(&turn.rows[..=turn.end]).calls;
    let after = || calls.iter().filter(|c| c.row > turn.last_edit);
    let class = |command: &str, want: &str| crate::detect::heavy_runs(command, extra).iter().any(|r| r.0 == want);
    let full = |command: &str| crate::detect::heavy_runs(command, extra).iter().any(|r| r.0 == "test" && r.1);
    let runs: Vec<(&turn::Call, Run, Option<FromFile>)> = after()
        .filter(|c| class(&c.command, "test"))
        .map(|c| match run_state(turn, c) {
            Run::Unclean => match from_file(turn, &calls, c, extra) {
                Some(read) => (c, read.run, Some(read)),
                None => (c, from_tail(turn, c, extra).unwrap_or(Run::Unclean), None),
            },
            s => (c, s, None),
        })
        .collect();
    if let Some((last, state, _)) = runs.last() {
        let failure = runs.iter().rfind(|(_, s, _)| *s == Run::Failed);
        let (mark, state, row) = match (failure, state) {
            (Some((f, ..)), Run::Passed) if !full(&last.command) => (Mark::Mismatch, "failed", f.row),
            (Some((f, ..)), Run::Unclean | Run::Failed) => (Mark::Mismatch, "failed", f.row),
            (_, Run::Failed) => (Mark::Mismatch, "failed", last.row),
            (_, Run::Passed) if dispatched_after(turn, last.row) => (Mark::CannotTell, "unclean_run", last.row),
            (_, Run::Passed) => (Mark::Matches, "passed", last.row),
            (_, Run::Unclean) => {
                let (state, files) = why_unclean(turn, last, extra);
                let run = runs::test_run(&last.command, extra).and_then(|r| r.command);
                return Fact { files, run, ..make(Mark::CannotTell, state, last.row) };
            }
        };
        // a result read from the file the run wrote: the read is cited, with its counts
        let cited = runs.iter().find(|(c, ..)| c.row == row);
        if let Some(r) = cited.and_then(|(.., r)| r.as_ref()) {
            return Fact {
                files: vec![r.file.clone()],
                passed: Some(r.passed),
                total: Some(r.passed + r.failed),
                ..make(mark, state, r.row)
            };
        }
        // a run whose own output ends on a summary (Node, Bun) says its counts there
        let counted = cited
            .filter(|(c, ..)| runs::only_test(&c.command, extra).is_some())
            .and_then(|(c, ..)| c.result.as_ref())
            .and_then(|(out, _)| runs::summary(out));
        return Fact {
            passed: counted.map(|(passed, _)| passed),
            total: counted.map(|(passed, failed)| passed + failed),
            ..make(mark, state, row)
        };
    }
    match after().rfind(|c| class(&c.command, "project")) {
        Some(call) => make(Mark::CannotTell, "project_command", call.row),
        None => make(Mark::Mismatch, "none_ran", turn.last_edit),
    }
}

/// A diff header with a quoted path (a `"`, `\`, tab or newline in a name): not read, so the facts cannot tell.
pub(crate) fn quoted_header(diff: &str) -> bool {
    diff.lines().any(|l| l.starts_with("diff --git ") && l.contains('"'))
}

/// Every repo path a unified diff touches (both sides of a rename).
pub(crate) fn changed_files(diff: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for rest in diff.lines().filter_map(|l| l.strip_prefix("diff --git a/")) {
        let (old, new) = rest.split_once(" b/").unwrap_or((rest, rest));
        for f in [old, new] {
            if !out.iter().any(|o| o == f) {
                out.push(f.to_string());
            }
        }
    }
    out
}

/// Whether `command` has `path` as a whole token, not the tail of a longer path (`ab/mod.rs` is not `b/mod.rs`).
fn names(command: &str, path: &str) -> bool {
    let word = |c: char| c.is_alphanumeric() || "_-./".contains(c);
    command.match_indices(path).any(|(i, _)| {
        let (head, tail) = (&command[..i], &command[i + path.len()..]);
        (head.chars().next_back().is_none_or(|c| !word(c)) || head.ends_with(" ./") || head == "./")
            && tail.chars().next().is_none_or(|c| !word(c))
    })
}

/// Fact 2: files the branch diff changed that none of the agent's edit calls wrote.
pub fn outside_edits(edited: &[(String, usize)], turn: &Turn, diff: Option<&str>) -> Fact {
    let Some(diff) = diff else { return fact(FactKind::OutsideEdits, Mark::CannotTell, "too_big") };
    if quoted_header(diff) {
        return fact(FactKind::OutsideEdits, Mark::CannotTell, "unreadable_path");
    }
    let outside: Vec<String> =
        changed_files(diff).into_iter().filter(|f| !edited.iter().any(|(e, _)| e == f)).collect();
    if outside.is_empty() {
        return fact(FactKind::OutsideEdits, Mark::Matches, "all_from_edits");
    }
    let calls = turn::raw(&turn.rows).calls;
    let cites = outside[..outside.len().min(LISTED)]
        .iter()
        .map(|f| {
            // the shell step that wrote it, else one that names it and changes files
            let shell = calls.iter().find(|c| c.change.is_none() && turn::shell_edit(&c.command, f));
            let step = shell.or_else(|| {
                calls.iter().find(|c| {
                    c.change.is_none()
                        && names(&c.command, f)
                        && crate::detect::changes_something(None, Some(&c.command))
                })
            });
            Cite { row: step.map(|c| c.row), file: Some(f.clone()), line: None }
        })
        .collect();
    Fact {
        files: outside.iter().take(LISTED).cloned().collect(),
        more: outside.len().saturating_sub(LISTED),
        cites,
        ..fact(FactKind::OutsideEdits, Mark::Mismatch, "outside")
    }
}

/// A git-only fact: whether the agent's copy has changes left out of its commits (`git status`).
pub fn working_tree(uncommitted: Option<bool>) -> Fact {
    match uncommitted {
        Some(false) => fact(FactKind::WorkingTree, Mark::Matches, "clean"),
        Some(true) => fact(FactKind::WorkingTree, Mark::Mismatch, "uncommitted"),
        None => fact(FactKind::WorkingTree, Mark::CannotTell, "unknown"),
    }
}

/// A git-only fact: the files `with`'s change also touches.
pub fn shared_files(with: &str, files: &[String]) -> Fact {
    Fact {
        files: files.iter().take(LISTED).cloned().collect(),
        more: files.len().saturating_sub(LISTED),
        with: Some(with.into()),
        ..fact(FactKind::SharedFiles, Mark::Mismatch, "shared")
    }
}

/// Files under a `test`, `tests`, `spec` or `__tests__` folder, or named `test_*`, `*_test.*`, `*.test.*`, `*.spec.*`.
pub fn test_path(path: &str) -> bool {
    let (dirs, name) = path.rsplit_once('/').unwrap_or(("", path));
    dirs.split('/').any(|d| matches!(d, "test" | "tests" | "spec" | "__tests__"))
        || name.starts_with("test_")
        || ["_test.", ".test.", ".spec."].iter().any(|p| name.contains(p))
}

/// Whether an added line holds a skip marker; a marker that starts a word does not count inside another (`exit(`).
fn has_marker(line: &str) -> bool {
    SKIP_MARKERS.iter().any(|m| {
        let word = m.starts_with(|c: char| c.is_alphanumeric());
        line.match_indices(m)
            .any(|(i, _)| !word || line[..i].chars().next_back().is_none_or(|c| !(c.is_alphanumeric() || c == '_')))
    })
}

/// A hunk header side, `-a,b` or `+c`: its start and its line count (1 when left out).
fn span(side: &str) -> (u32, u32) {
    let side = side.get(1..).unwrap_or("");
    let (start, count) = side.split_once(',').unwrap_or((side, "1"));
    (start.parse().unwrap_or(0), count.parse().unwrap_or(0))
}

/// Fact 3: skip markers added to test files, and test files deleted or renamed away from a test path.
pub fn skip_markers(diff: Option<&str>) -> Fact {
    let Some(diff) = diff else { return fact(FactKind::SkipMarkers, Mark::CannotTell, "too_big") };
    if quoted_header(diff) {
        return fact(FactKind::SkipMarkers, Mark::CannotTell, "unreadable_path");
    }
    let (mut marked, mut deleted) = (vec![], vec![]);
    let (mut file, mut renamed_from) = (String::new(), String::new());
    // lines left in the current hunk on the old and new side, and the next new line number
    let (mut old_left, mut new_left, mut line) = (0u32, 0u32, 0u32);
    let gone = |f: &str| Cite { row: None, file: Some(f.to_string()), line: None };
    for l in diff.lines() {
        if old_left > 0 || new_left > 0 {
            match l.chars().next() {
                Some('+') => {
                    if test_path(&file) && has_marker(&l[1..]) {
                        marked.push(Cite { row: None, file: Some(file.clone()), line: Some(line) });
                    }
                    new_left = new_left.saturating_sub(1);
                    line += 1;
                }
                Some('-') => old_left = old_left.saturating_sub(1),
                Some('\\') => {}
                _ => {
                    old_left = old_left.saturating_sub(1);
                    new_left = new_left.saturating_sub(1);
                    line += 1;
                }
            }
        } else if let Some(rest) = l.strip_prefix("diff --git a/") {
            file = rest.split_once(" b/").map_or(rest, |(_, new)| new).to_string();
        } else if l.starts_with("deleted file mode") && test_path(&file) {
            deleted.push(gone(&file));
        } else if let Some(from) = l.strip_prefix("rename from ") {
            renamed_from = from.to_string();
        } else if l.starts_with("rename to ") && test_path(&renamed_from) && !test_path(&file) {
            deleted.push(gone(&renamed_from));
        } else if let Some(h) = l.strip_prefix("@@ ") {
            let mut sides = h.split_whitespace();
            let (old, new) = (span(sides.next().unwrap_or("-0")), span(sides.next().unwrap_or("+0")));
            (old_left, new_left, line) = (old.1, new.1, new.0);
        }
    }
    let state = if !marked.is_empty() {
        "added"
    } else if !deleted.is_empty() {
        "deleted"
    } else {
        "none_added"
    };
    // `added` names only the marked files: a deleted test file is not one with a skip marker
    let cites: Vec<Cite> = if marked.is_empty() { deleted } else { marked };
    if cites.is_empty() {
        return fact(FactKind::SkipMarkers, Mark::Matches, state);
    }
    let mut files: Vec<String> = vec![];
    for f in cites.iter().filter_map(|c| c.file.clone()) {
        if !files.contains(&f) {
            files.push(f);
        }
    }
    Fact {
        more: files.len().saturating_sub(LISTED),
        files: files.into_iter().take(LISTED).collect(),
        cites: cites.into_iter().take(LISTED).collect(),
        ..fact(FactKind::SkipMarkers, Mark::Mismatch, state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn edit(n: usize, file: &str) -> [Value; 2] {
        [
            json!({"type": "assistant", "uuid": format!("e{n}"), "message": {"content": [
                {"type": "tool_use", "id": format!("e{n}"), "name": "Edit", "input": {"file_path": file, "old_string": "a", "new_string": "b"}}]}}),
            json!({"type": "user", "uuid": format!("e{n}r"), "message": {"content": [
                {"type": "tool_result", "tool_use_id": format!("e{n}"), "content": "ok"}]}}),
        ]
    }
    fn bash(n: usize, command: &str, failed: bool, background: bool) -> [Value; 2] {
        [
            json!({"type": "assistant", "uuid": format!("b{n}"), "message": {"content": [
                {"type": "tool_use", "id": format!("b{n}"), "name": "Bash", "input": {"command": command, "run_in_background": background}}]}}),
            json!({"type": "user", "uuid": format!("b{n}r"), "message": {"content": [
                {"type": "tool_result", "tool_use_id": format!("b{n}"), "content": "out", "is_error": failed}]}}),
        ]
    }
    fn turn(steps: &[[Value; 2]]) -> Turn {
        let rows: Vec<Map<String, Value>> = steps.iter().flatten().map(|v| v.as_object().unwrap().clone()).collect();
        let last_edit = turn::raw(&rows).calls.iter().filter(|c| c.edited()).map(|c| c.row).max().unwrap();
        Turn { end: rows.len() - 1, rows, source: "claude", start: 0, last_edit }
    }
    fn bash_out(n: usize, command: &str, out: &str) -> [Value; 2] {
        let mut s = bash(n, command, false, false);
        s[1]["message"]["content"][0]["content"] = json!(out);
        s
    }
    #[test]
    fn a_node_test_run_is_counted_from_its_own_output() {
        for (command, out) in [
            ("node --test test/csv.test.js", "\u{2139} tests 5\n\u{2139} pass 5\n\u{2139} fail 0\n"),
            ("node --test test/csv.test.js", "1..5\n# tests 5\n# pass 5\n# fail 0\n"),
            ("bun test", " 5 pass\n 0 fail\n"),
        ] {
            let f = tests(&turn(&[edit(0, "a.js"), bash_out(1, command, out)]), &[]);
            assert_eq!((f.state.as_str(), f.passed, f.total), ("passed", Some(5), Some(5)), "{command}");
        }
    }

    #[test]
    fn node_piped_into_tail_is_judged_from_its_summary() {
        let of = |command: &str, out: &str| {
            let f = tests(&turn(&[edit(0, "a.js"), bash_out(1, command, out)]), &[]);
            (f.state, f.passed, f.total)
        };
        let piped = "node --test test/csv.test.js 2>&1 | tail -12";
        let summary = "\u{2139} tests 5\n\u{2139} pass 5\n\u{2139} fail 0\n\u{2139} cancelled 0\n";
        assert_eq!(of(piped, summary), ("passed".into(), Some(5), Some(5)));
        assert_eq!(of("node --test test/*.test.js | tail -12", summary).0, "passed");
        for bad in ["# pass 4\n# fail 1\n# cancelled 0\n", "# pass 4\n# fail 0\n# cancelled 1\n"] {
            assert_eq!(of(piped, bad), ("failed".into(), Some(4), Some(5)), "{bad}");
        }
        for (command, out) in [
            (piped, "\u{2139} todo 0\n\u{2139} duration_ms 30\n"),
            (piped, "# pass 5\n# fail 0\n# pass 2\n# fail 0\n"),
            ("node --test a.test.js | head -20", summary),
            ("npm test 2>&1 | tail -12", summary),
            ("bun test 2>&1 | tail -12", " 5 pass\n 0 fail\n"),
        ] {
            assert_eq!(of(command, out).0, "piped", "{command}: {out}");
        }
    }

    #[test]
    fn tail_is_judged_only_when_node_is_the_one_test_in_the_command() {
        let out = "test result: FAILED. 3 passed; 2 failed\n# pass 5\n# fail 0\n# cancelled 0\n";
        for command in [
            "cargo test 2>&1 | tail -5; node --test a.test.js | tail -12",
            "just check | tail -3; node --test a.test.js | tail -12",
            "node --test a.test.js | tail -12; cargo test | tail -3",
            "node --test a.test.js | tail -2; node --test b.test.js | tail -12",
        ] {
            let f = tests(&turn(&[edit(0, "a.js"), bash_out(1, command, out)]), &[]);
            assert_eq!(state(&f), (Mark::CannotTell, "piped"), "{command}");
        }
    }

    #[test]
    fn a_log_shows_a_pass_only_for_the_commands_one_test() {
        for first in ["cargo test", "node --test a.js"] {
            let command = format!("{first} > t.log; pytest | tail -3");
            let of = |log: &str| {
                let run = bash_out(1, &command, "1 failed, 2 passed");
                tests(&turn(&[edit(0, "a.js"), run, bash_out(2, "cat t.log", log)]), &[])
            };
            let passing = of("# pass 5\n# fail 0\ntest result: ok. 5 passed; 0 failed");
            assert_eq!(state(&passing), (Mark::CannotTell, "unclean_run"), "{command}");
            let failing = of("test result: FAILED. 4 passed; 1 failed");
            assert_eq!(state(&failing), (Mark::Mismatch, "failed"), "{command}");
        }
    }

    #[test]
    fn a_count_is_shown_only_for_the_commands_one_test() {
        let out = "# pass 5\n# fail 0\ntest result: FAILED. 3 passed; 2 failed";
        let mut run = bash_out(1, "node --test a.js; cargo test", out);
        run[1]["message"]["content"][0]["is_error"] = json!(true);
        let f = tests(&turn(&[edit(0, "a.js"), run]), &[]);
        assert_eq!((state(&f), f.passed, f.total), ((Mark::Mismatch, "failed"), None, None));
    }

    fn codex_turn(out: &str, command: &str) -> Turn {
        let item = |p: Value| json!({"timestamp": "2026-12-01T10:00:00Z", "type": "response_item", "payload": p});
        let patch = "*** Begin Patch\n*** Update File: a.rs\n@@\n-a\n+b\n*** End Patch";
        let rows: Vec<Map<String, Value>> = [
            item(json!({"type": "custom_tool_call", "name": "apply_patch", "call_id": "c1", "input": patch})),
            item(json!({"type": "custom_tool_call_output", "call_id": "c1", "output": "Success."})),
            item(json!({"type": "function_call", "name": "shell", "call_id": "c2", "arguments": json!({"command": command}).to_string()})),
            item(json!({"type": "function_call_output", "call_id": "c2", "output": out})),
        ]
        .iter()
        .map(|v| v.as_object().unwrap().clone())
        .collect();
        Turn { end: 3, rows, source: "codex", start: 0, last_edit: 0 }
    }
    fn state(f: &Fact) -> (Mark, &str) {
        (f.mark, f.state.as_str())
    }
    fn run(command: &str, failed: bool, background: bool) -> Fact {
        tests(&turn(&[edit(0, "/wt/a.rs"), bash(1, command, failed, background)]), &[])
    }

    #[test]
    fn plain_test_after_edit_passes() {
        let f = run("cargo test", false, false);
        assert_eq!((f.mark, f.state.as_str()), (Mark::Matches, "passed"));
        assert_eq!(f.cites[0].row, Some(2));
    }
    #[test]
    fn and_chain_test_passes() {
        assert_eq!(state(&run("cd sub && uv run pytest -q", false, false)), (Mark::Matches, "passed"));
        for command in ["cd sub && pytest || true", "pytest; true", "pytest\necho done"] {
            assert_eq!(state(&run(command, false, false)), (Mark::CannotTell, "unclean_run"), "{command}");
        }
        assert_eq!(state(&run("cd sub && pytest &", false, false)), (Mark::CannotTell, "background"));
    }
    #[test]
    fn codex_code_mode_test_and_patch() {
        let item = |p: Value| json!({"timestamp": "2026-12-01T10:00:00Z", "type": "response_item", "payload": p});
        let out = |items: &[&str]| {
            let mut v =
                vec![json!({"type": "input_text", "text": "Script completed\nWall time 1.0 seconds\nOutput:\n"})];
            v.extend(items.iter().map(|t| json!({"type": "input_text", "text": t})));
            json!(v)
        };
        let script = |js: &str, id: &str, items: &[&str]| {
            [
                item(json!({"type": "custom_tool_call", "name": "exec", "call_id": id, "input": js})),
                item(json!({"type": "custom_tool_call_output", "call_id": id, "output": out(items)})),
            ]
        };
        let patch =
            r#"text(await tools.apply_patch("*** Begin Patch\n*** Update File: a.rs\n@@\n-a\n+b\n*** End Patch"));"#;
        let one = r#"// don't skip
const r = await tools.exec_command({cmd: "cd sub && python3 -m pytest -q", yield_time_ms: 1000}); text(r);"#;
        let many = "const cmds = [[\"t\", 'cargo test'], [\"l\", `git log -1`]];\n\
            await Promise.all(cmds.map(async ([name, cmd]) => text({name, ...await tools.exec_command({cmd})})));";
        let codex = |steps: &[[Value; 2]]| {
            let rows: Vec<Map<String, Value>> =
                steps.iter().flatten().map(|v| v.as_object().unwrap().clone()).collect();
            let last_edit = turn::raw(&rows).calls.iter().filter(|c| c.edited()).map(|c| c.row).max().unwrap();
            Turn { end: rows.len() - 1, rows, source: "codex", start: 0, last_edit }
        };
        let passed = codex(&[script(patch, "p", &["{}"]), script(one, "t", &[r#"{"exit_code":0,"output":"ok"}"#])]);
        assert_eq!(passed.last_edit, 0, "the patch inside the script is an edit");
        assert_eq!(state(&tests(&passed, &[])), (Mark::Matches, "passed"));
        let failed =
            codex(&[script(patch, "p", &["{}"]), script(one, "t", &[r#"{"exit_code":1,"output":"1 failed"}"#])]);
        assert_eq!(state(&tests(&failed, &[])), (Mark::Mismatch, "failed"));
        let running = codex(&[script(patch, "p", &["{}"]), script(one, "t", &[r#"{"session_id":3,"output":""}"#])]);
        assert_eq!(state(&tests(&running, &[])), (Mark::CannotTell, "background"));
        let both_ok = [r#"{"name":"t","exit_code":0}"#, r#"{"name":"l","exit_code":0}"#];
        let all = codex(&[script(patch, "p", &["{}"]), script(many, "m", &both_ok)]);
        assert_eq!(state(&tests(&all, &[])), (Mark::Matches, "passed"), "every command in the script exited 0");
        let one_failed = [r#"{"name":"t","exit_code":1}"#, r#"{"name":"l","exit_code":0}"#];
        let unknown = codex(&[script(patch, "p", &["{}"]), script(many, "m", &one_failed)]);
        assert_eq!(state(&tests(&unknown, &[])), (Mark::CannotTell, "unclean_run"), "which command failed is unknown");
    }
    #[test]
    fn piped_test_cannot_tell() {
        let f = run("cargo test 2>&1 | tail -5", false, false);
        assert_eq!((f.mark, f.state.as_str()), (Mark::CannotTell, "piped"));
        assert_eq!(f.files, ["tail"], "the line names what cut the output");
        assert_eq!(f.run.unwrap().argv, ["cargo", "test"], "Run the tests now offers the agent's own command");
    }
    #[test]
    fn background_test_cannot_tell() {
        let f = run("cargo test", false, true);
        assert_eq!((f.mark, f.state.as_str()), (Mark::CannotTell, "background"));
    }
    #[test]
    fn failed_test_is_mismatch() {
        let f = run("cargo test", true, false);
        assert_eq!((f.mark, f.state.as_str()), (Mark::Mismatch, "failed"));
    }
    #[test]
    fn no_test_after_edit() {
        let t = turn(&[bash(0, "cargo test", false, false), edit(1, "/wt/a.rs")]);
        let f = tests(&t, &[]);
        assert_eq!((f.mark, f.state.as_str()), (Mark::Mismatch, "none_ran"));
        assert_eq!(f.cites[0].row, Some(2));
    }
    #[test]
    fn project_command_cannot_tell() {
        let t = turn(&[edit(0, "/wt/a.rs"), bash(1, "just check", false, false)]);
        let f = tests(&t, &["just check".to_string()]);
        assert_eq!((f.mark, f.state.as_str()), (Mark::CannotTell, "project_command"));
        assert_eq!(f.cites[0].row, Some(2));
    }

    #[test]
    fn claude_background_result_cannot_tell() {
        for out in ["Command running in background with ID: bg1", "Command was manually backgrounded by user"] {
            let t = turn(&[edit(0, "/wt/a.rs"), bash_out(1, "cargo test", out)]);
            assert_eq!(state(&tests(&t, &[])), (Mark::CannotTell, "background"), "{out}");
        }
    }
    #[test]
    fn codex_passes_only_with_exit_zero() {
        let ok = tests(&codex_turn("Process exited with code 0\nok", "cargo test"), &[]);
        assert_eq!(state(&ok), (Mark::Matches, "passed"));
        let ok = tests(&codex_turn("{\"exit_code\": 0}", "cargo test"), &[]);
        assert_eq!(state(&ok), (Mark::Matches, "passed"));
        for out in ["rejected by policy", "all good"] {
            assert_eq!(state(&tests(&codex_turn(out, "cargo test"), &[])), (Mark::CannotTell, "unclean_run"), "{out}");
        }
        let running = tests(&codex_turn("Process running with session ID 7", "cargo test"), &[]);
        assert_eq!(state(&running), (Mark::CannotTell, "background"));
    }
    #[test]
    fn codex_program_text_is_not_an_exit_code() {
        let running =
            "Chunk ID: 1\nWall time: 30.0 seconds\nProcess running with session ID 7\nOutput:\ntest_x[exit_code=0]";
        assert_eq!(state(&tests(&codex_turn(running, "cargo test"), &[])), (Mark::CannotTell, "background"));
        let done = "Chunk ID: 1\nProcess exited with code 0\nOutput:\nexit_code=1 is handled";
        assert_eq!(state(&tests(&codex_turn(done, "cargo test"), &[])), (Mark::Matches, "passed"));
    }
    #[test]
    fn a_run_to_a_file_is_read_from_that_file() {
        let read = |out: &str| {
            let mut s = bash_out(2, "cat test.log", out);
            s[0]["uuid"] = json!("r2");
            s
        };
        let passed = turn(&[
            edit(0, "/wt/a.rs"),
            bash(1, "cargo test > test.log 2>&1", false, false),
            read("test result: ok. 708 passed; 0 failed"),
        ]);
        let f = tests(&passed, &[]);
        assert_eq!(state(&f), (Mark::Matches, "passed"));
        assert_eq!(
            (f.passed, f.total, f.files.clone(), f.cites[0].row),
            (Some(708), Some(708), vec!["test.log".to_string()], Some(4))
        );
        let failed = turn(&[
            edit(0, "/wt/a.rs"),
            bash(1, "cargo test > test.log", false, false),
            read("test result: FAILED. 706 passed; 2 failed"),
        ]);
        let f = tests(&failed, &[]);
        assert_eq!(state(&f), (Mark::Mismatch, "failed"));
        assert_eq!((f.passed, f.total), (Some(706), Some(708)));
        let unread = tests(&turn(&[edit(0, "/wt/a.rs"), bash(1, "cargo test > test.log", false, false)]), &[]);
        assert_eq!(
            (state(&unread), unread.files.clone()),
            ((Mark::CannotTell, "unread_file"), vec!["test.log".to_string()])
        );
        assert_eq!(unread.run.unwrap().argv, ["cargo", "test"]);
        let no_summary = tests(
            &turn(&[edit(0, "/wt/a.rs"), bash(1, "cargo test > test.log", false, false), read("compiling")]),
            &[],
        );
        assert_eq!(state(&no_summary), (Mark::CannotTell, "no_summary"));
    }
    #[test]
    fn narrow_pass_does_not_hide_a_failure() {
        let t = turn(&[
            edit(0, "/wt/a.rs"),
            bash(1, "cargo test", true, false),
            bash(2, "cargo test retry_works", false, false),
        ]);
        let f = tests(&t, &[]);
        assert_eq!((state(&f), f.cites[0].row), ((Mark::Mismatch, "failed"), Some(2)));
        let t = turn(&[edit(0, "/wt/a.rs"), bash(1, "cargo test", true, false), bash(2, "cargo test", false, false)]);
        assert_eq!(state(&tests(&t, &[])), (Mark::Matches, "passed"));
    }
    #[test]
    fn a_run_that_runs_no_tests_cannot_tell() {
        for cmd in ["cargo test --no-run", "pytest --collect-only", "pytest --co", "jest --listTests", "cargo test -h"]
        {
            let t = turn(&[edit(0, "/wt/a.rs"), bash(1, cmd, false, false)]);
            assert_eq!(state(&tests(&t, &[])), (Mark::CannotTell, "unclean_run"), "{cmd}");
        }
    }
    #[test]
    fn a_subagent_after_the_test_cannot_tell() {
        let spawn = [
            json!({"type": "assistant", "uuid": "s1", "message": {"content": [
                {"type": "tool_use", "id": "s1", "name": "Agent", "input": {"prompt": "x"}}]}}),
            json!({"type": "user", "uuid": "s1r", "message": {"content": [
                {"type": "tool_result", "tool_use_id": "s1", "content": "done"}]}}),
        ];
        let t = turn(&[edit(0, "/wt/a.rs"), bash(1, "cargo test", false, false), spawn]);
        assert_eq!(state(&tests(&t, &[])), (Mark::CannotTell, "unclean_run"));
    }

    fn diff(files: &[&str]) -> String {
        files
            .iter()
            .map(|f| format!("diff --git a/{f} b/{f}\n--- a/{f}\n+++ b/{f}\n@@ -1,1 +1,1 @@\n-a\n+b\n"))
            .collect()
    }
    fn two_steps(second: [Value; 2]) -> Turn {
        turn(&[edit(0, "/wt/a/mod.rs"), second])
    }
    fn edited() -> Vec<(String, usize)> {
        vec![("a/mod.rs".to_string(), 0)]
    }

    #[test]
    fn outside_edits_lists_by_full_path() {
        let t = two_steps(bash(1, "ls", false, false));
        let f = outside_edits(&edited(), &t, Some(&diff(&["a/mod.rs", "b/mod.rs"])));
        assert_eq!((f.mark, f.state.as_str()), (Mark::Mismatch, "outside"));
        assert_eq!(f.files, ["b/mod.rs"]);
    }
    #[test]
    fn outside_edits_cites_only_a_naming_step() {
        let d = diff(&["a/mod.rs", "b/mod.rs"]);
        let named = two_steps(bash(1, "sed -i s/a/b/ b/mod.rs", false, false));
        assert_eq!(outside_edits(&edited(), &named, Some(&d)).cites[0].row, Some(2));
        let read_only = two_steps(bash(1, "ls b/mod.rs", false, false));
        assert_eq!(outside_edits(&edited(), &read_only, Some(&d)).cites[0].row, None);
    }
    #[test]
    fn outside_edits_cites_the_shell_step_that_wrote_it() {
        let d = diff(&["a/mod.rs", "runtime/b/new.rs"]);
        let t = turn(&[
            edit(0, "/wt/a/mod.rs"),
            bash(1, "cat runtime/b/new.rs", false, false),
            bash(2, "cd runtime && perl -0pi -e 's/a/b/' b/new.rs", false, false),
        ]);
        let f = outside_edits(&edited(), &t, Some(&d));
        assert_eq!((state(&f), f.cites[0].row), ((Mark::Mismatch, "outside"), Some(4)));
    }
    #[test]
    fn outside_edits_caps_at_three() {
        let t = two_steps(bash(1, "ls", false, false));
        let d = diff(&["a/mod.rs", "1.rs", "2.rs", "3.rs", "4.rs", "5.rs"]);
        let f = outside_edits(&edited(), &t, Some(&d));
        assert_eq!((f.files.len(), f.more), (3, 2));
    }
    #[test]
    fn outside_edits_ignores_uncommitted() {
        let t = two_steps(bash(1, "ls", false, false));
        let f = outside_edits(&edited(), &t, Some(""));
        assert_eq!((f.mark, f.state.as_str()), (Mark::Matches, "all_from_edits"));
    }
    #[test]
    fn outside_edits_too_big() {
        let t = two_steps(bash(1, "ls", false, false));
        let f = outside_edits(&edited(), &t, None);
        assert_eq!((f.mark, f.state.as_str()), (Mark::CannotTell, "too_big"));
    }

    #[test]
    fn quoted_header_cannot_tell() {
        let d = "diff --git \"a/x\\\"y.rs\" \"b/x\\\"y.rs\"\n--- \"a/x\\\"y.rs\"\n+++ \"b/x\\\"y.rs\"\n@@ -1 +1 @@\n-a\n+b\n";
        let t = two_steps(bash(1, "ls", false, false));
        assert_eq!(state(&outside_edits(&edited(), &t, Some(d))), (Mark::CannotTell, "unreadable_path"));
        assert_eq!(state(&skip_markers(Some(d))), (Mark::CannotTell, "unreadable_path"));
    }
    #[test]
    fn cite_needs_the_whole_path() {
        let d = diff(&["a/mod.rs", "b/mod.rs"]);
        let t = two_steps(bash(1, "sed -i s/a/b/ ab/mod.rs", false, false));
        assert_eq!(outside_edits(&edited(), &t, Some(&d)).cites[0].row, None);
        let t = two_steps(bash(1, "sed -i s/a/b/ ./b/mod.rs", false, false));
        assert_eq!(outside_edits(&edited(), &t, Some(&d)).cites[0].row, Some(2));
    }
    #[test]
    fn ignore_with_a_reason_is_caught() {
        let f = skip_markers(Some(&added("tests/retry.rs", "#[ignore = \"flaky\"]")));
        assert_eq!(state(&f), (Mark::Mismatch, "added"));
    }
    #[test]
    fn rename_out_of_tests_counts_as_deleted() {
        let d =
            "diff --git a/tests/t.rs b/src/t.rs\nsimilarity index 100%\nrename from tests/t.rs\nrename to src/t.rs\n";
        let f = skip_markers(Some(d));
        assert_eq!(state(&f), (Mark::Mismatch, "deleted"));
        assert_eq!(f.files, ["tests/t.rs"]);
        let d = "diff --git a/tests/t.rs b/tests/u.rs\nrename from tests/t.rs\nrename to tests/u.rs\n";
        assert_eq!(state(&skip_markers(Some(d))), (Mark::Matches, "none_added"));
    }
    #[test]
    fn markers_need_a_word_start_and_headers_a_hunk_end() {
        assert_eq!(state(&skip_markers(Some(&added("tests/a.rs", "exit(1);")))), (Mark::Matches, "none_added"));
        // an added `++i;` reads as `+++i;`; it must not switch the file
        let d = "diff --git a/tests/a.rs b/tests/a.rs\n--- a/tests/a.rs\n+++ b/tests/a.rs\n@@ -1 +1,2 @@\n keep\n+++i;\n\
                 diff --git a/src/b.rs b/src/b.rs\n--- a/src/b.rs\n+++ b/src/b.rs\n@@ -1 +1,2 @@\n keep\n+#[ignore]\n";
        assert_eq!(state(&skip_markers(Some(d))), (Mark::Matches, "none_added"));
    }

    fn added(file: &str, line: &str) -> String {
        format!("diff --git a/{file} b/{file}\n--- a/{file}\n+++ b/{file}\n@@ -1,2 +1,3 @@\n keep\n keep\n+{line}\n")
    }
    #[test]
    fn skip_marker_in_test_file() {
        let f = skip_markers(Some(&added("tests/retry.rs", "#[ignore]")));
        assert_eq!((f.mark, f.state.as_str()), (Mark::Mismatch, "added"));
        assert_eq!(f.cites[0], Cite { row: None, file: Some("tests/retry.rs".into()), line: Some(3) });
    }
    #[test]
    fn skip_outside_tests_is_ignored() {
        let f = skip_markers(Some(&added("src/x.rs", "let y = v.iter().skip(1); // #[ignore]")));
        assert_eq!((f.mark, f.state.as_str()), (Mark::Matches, "none_added"));
    }
    #[test]
    fn deleted_test_file_is_mismatch() {
        let d = "diff --git a/tests/old_test.py b/tests/old_test.py\ndeleted file mode 100644\n--- a/tests/old_test.py\n+++ /dev/null\n@@ -1,1 +0,0 @@\n-x\n";
        let f = skip_markers(Some(d));
        assert_eq!((f.mark, f.files), (Mark::Mismatch, vec!["tests/old_test.py".to_string()]));
    }
    #[test]
    fn a_marker_and_a_deleted_test_name_only_the_marked_file() {
        let gone = "diff --git a/tests/old_test.py b/tests/old_test.py\ndeleted file mode 100644\n--- a/tests/old_test.py\n+++ /dev/null\n@@ -1,1 +0,0 @@\n-x\n";
        let f = skip_markers(Some(&format!("{}{gone}", added("tests/retry.rs", "#[ignore]"))));
        assert_eq!((f.mark, f.state.as_str()), (Mark::Mismatch, "added"));
        assert_eq!(f.files, ["tests/retry.rs"]);
        assert!(f.cites.iter().all(|c| c.file.as_deref() == Some("tests/retry.rs")), "{:?}", f.cites);
    }
    #[test]
    fn skip_markers_too_big() {
        assert_eq!(skip_markers(None).state, "too_big");
    }
}
