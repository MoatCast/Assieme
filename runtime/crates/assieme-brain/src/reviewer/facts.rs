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

pub const SKIP_MARKERS: [&str; 17] = [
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
    "test.only(",
    "fit(",
    "fdescribe(",
    "pytest.skip(",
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

pub(crate) static CODEX_EXIT_0: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r#"Process exited with code 0\b|"?(?i:exit_code)"?\s*[:=]\s*0\b"#).unwrap());

#[derive(PartialEq, Clone, Copy, Debug)]
pub(crate) enum Run {
    Passed,
    Failed,
    Unclean,
}

fn codex_refused(turn: &Turn, out: &str) -> bool {
    turn.source == "codex" && crate::adapters::CODEX_REFUSED.is_match(out)
}

/// Whether the call was sent to, or ended up in, the background.
fn in_background(turn: &Turn, call: &turn::Call) -> bool {
    let out = call.result.as_ref().map_or("", |(o, _)| o.as_str());
    background(&turn.rows[call.row], &call.command)
        || out.contains("running in background with ID")
        || out.contains("backgrounded")
        || out.contains("Process running with session ID")
}

/// Whether the call ran no test: Codex refused it, each of its test commands only lists or compiles, or it has no
/// result and is not still running in the background.
fn ran_no_test(turn: &Turn, call: &turn::Call, extra: &[String]) -> bool {
    let tests = runs::test_segments(&call.command, extra);
    let list_only = !tests.is_empty() && tests.iter().all(|w| w.iter().any(|w| NO_RUN.contains(&w.as_str())));
    match &call.result {
        Some((out, _)) => list_only || codex_refused(turn, out),
        None => list_only || !in_background(turn, call),
    }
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
            && !codex_refused(turn, out)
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
    /// Tests passed and failed; None when only a test file failed.
    counts: Option<(i64, i64)>,
}

/// A test call that wrote to a file, judged from the first later read of that file: a summary with failures fails, one
/// with passes and none failed passes, unless the command ran another test too; a read with no summary line says nothing.
fn from_file(turn: &Turn, calls: &[turn::Call], call: &turn::Call, extra: &[String]) -> Option<FromFile> {
    let run = runs::test_run(&call.command, extra)?;
    let Out::File(file) = run.out else { return None };
    let read = runs::reads(turn, calls, call.row, &file)?;
    let program = run.command.map(|c| c.program()).unwrap_or_default();
    let output = &read.result.as_ref()?.0;
    let (passed, failed) = runs::counts(&program, output);
    // a recipe can hide Cargo, which prints a result for each crate: the last one does not speak for the others
    let earlier = runs::counts("cargo", output).1;
    let state = if failed > 0 || runs::file_failed(output) {
        Run::Failed
    } else if passed > 0
        && earlier == 0
        && run_state(turn, call) != Run::Failed
        && runs::only_test(&call.command, extra).is_some()
    {
        Run::Passed
    } else {
        return None;
    };
    let counts = (failed > 0 || state == Run::Passed).then_some((passed, failed));
    Some(FromFile { run: state, row: read.row, file, counts })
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

/// Whether a foreground test call's own kept output shows failed tests, whatever its exit status says (`| tail`
/// reports tail's). A cut output can't show a pass, so none is read from it.
fn shows_failure(turn: &Turn, call: &turn::Call, extra: &[String]) -> bool {
    if ran_no_test(turn, call, extra) || in_background(turn, call) {
        return false;
    }
    if runs::test_run(&call.command, extra).is_none_or(|r| r.out == Out::Background) {
        return false;
    }
    call.result.as_ref().is_some_and(|(out, _)| runs::summary_failed(out))
}

/// Why a test call can't be read, as a state key and its file or program: it ran no test, the run went to a file
/// never read, its output went through a pipe, or it ran in the background.
fn why_unclean(turn: &Turn, call: &turn::Call, extra: &[String]) -> (&'static str, Vec<String>) {
    if ran_no_test(turn, call, extra) {
        return ("no_run", vec![]);
    }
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
        _ if in_background(turn, call) => ("background", vec![]),
        _ => ("unclean_run", vec![]),
    }
}

/// Whether another call of the same step runs a test: a Codex script's commands share one output.
fn beside_a_test(calls: &[turn::Call], call: &turn::Call, extra: &[String]) -> bool {
    calls.iter().any(|c| c.row == call.row && c.command != call.command && runs::tests_in(&c.command, extra).is_some())
}

/// Whether `call` runs all the tests, and its step's result can speak for them.
pub(crate) fn full(calls: &[turn::Call], call: &turn::Call, extra: &[String]) -> bool {
    runs::tests_in(&call.command, extra) == Some(true)
        && !(runs::has_check(&call.command, extra) && beside_a_test(calls, call, extra))
}

/// Fact 1: tests after the last edit. Only a clean, finished, foreground, single-command run counts as passed, and a
/// failed run is only cleared by a later full run.
pub fn tests(turn: &Turn, extra: &[String]) -> Fact {
    let make = |mark, state, row| Fact { cites: vec![row_cite(row)], ..fact(FactKind::Tests, mark, state) };
    let calls = turn::raw(&turn.rows[..=turn.end]).calls;
    let after = || calls.iter().filter(|c| c.row > turn.last_edit);
    let class = |command: &str, want: &str| crate::detect::heavy_runs(command, extra).iter().any(|r| r.0 == want);
    let tests = |command: &str| runs::tests_in(command, extra);
    let state_of = |c: &turn::Call| {
        let (state, out) = (run_state(turn, c), c.result.as_ref().map_or("", |(out, _)| out));
        let told = !runs::has_check(&c.command, extra)
            || (!beside_a_test(&calls, c, extra) && runs::shows_tests(out, state == Run::Passed));
        if told { state } else { Run::Unclean }
    };
    let runs: Vec<(&turn::Call, Run, Option<FromFile>)> = after()
        .filter(|c| tests(&c.command).is_some())
        .map(|c| match state_of(c) {
            Run::Unclean => match from_file(turn, &calls, c, extra) {
                Some(read) => (c, read.run, Some(read)),
                None => {
                    let failed = || shows_failure(turn, c, extra).then_some(Run::Failed);
                    (c, from_tail(turn, c, extra).or_else(failed).unwrap_or(Run::Unclean), None)
                }
            },
            s => (c, s, None),
        })
        .collect();
    if let Some((last, state, _)) = runs.last() {
        let failure = runs.iter().rfind(|(_, s, _)| *s == Run::Failed);
        let (mark, state, row) = match (failure, state) {
            (Some((f, ..)), Run::Passed) if !full(&calls, last, extra) => (Mark::Mismatch, "failed", f.row),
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
                passed: r.counts.map(|(passed, _)| passed),
                total: r.counts.map(|(passed, failed)| passed + failed),
                ..make(mark, state, r.row)
            };
        }
        // a run whose own output ends on a summary (Node, Bun) says its counts there; one judged a failure from an
        // unclean call's output may show only part of them
        let whole = |c: &turn::Call| state_of(c) != Run::Unclean || from_tail(turn, c, extra).is_some();
        let counted = cited
            .filter(|(c, ..)| whole(c) && runs::only_test(&c.command, extra).is_some())
            .and_then(|(c, ..)| c.result.as_ref())
            .and_then(|(out, _)| runs::summary(out));
        return Fact {
            passed: counted.map(|(passed, _)| passed),
            total: counted.map(|(passed, failed)| passed + failed),
            ..make(mark, state, row)
        };
    }
    if let Some(call) = after().rfind(|c| class(&c.command, "project")) {
        return make(Mark::CannotTell, "project_command", call.row);
    }
    // a shell step that both writes and tests is itself the last edit; the order inside it is not read
    let same = || calls.iter().filter(|c| c.row == turn.last_edit && c.change.is_none());
    if let Some(call) = same().find(|c| tests(&c.command).is_some()) {
        let run = runs::test_run(&call.command, extra).and_then(|r| r.command);
        return Fact { run, ..make(Mark::CannotTell, "same_step", call.row) };
    }
    match same().find(|c| class(&c.command, "project")) {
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

/// Fact 2: files the branch diff changed that none of the agent's edit calls wrote. The ones no shell step may have
/// written either are named first; when a shell step may have written each of them, the fact cannot tell. `elsewhere`:
/// the files a shell step in another of the agent's sessions may have written.
pub fn outside_edits(edited: &[(String, usize)], turn: &Turn, diff: Option<&str>, elsewhere: &[String]) -> Fact {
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
    let shell_step = |f: &str| calls.iter().find(|c| c.change.is_none() && turn::shell_edit(&c.command, f));
    let unwritten: Vec<String> =
        outside.iter().filter(|f| shell_step(f).is_none() && !elsewhere.contains(f)).cloned().collect();
    let (mark, state, outside) = if unwritten.is_empty() {
        (Mark::CannotTell, "shell_step", outside)
    } else {
        (Mark::Mismatch, "outside", unwritten)
    };
    let cites = outside[..outside.len().min(LISTED)]
        .iter()
        .map(|f| {
            // the shell step that may have written it, else one that names it and changes files
            let step = shell_step(f).or_else(|| {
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
        ..fact(FactKind::OutsideEdits, mark, state)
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
        || ["_test.", "_spec.", ".test.", ".spec."].iter().any(|p| name.contains(p))
        // CartTest.php, CartTests.cs, LoginSpec.swift; not Latest.ts
        || name.split('.').next().is_some_and(|stem| ["Test", "Tests", "Spec"].iter().any(|e| stem.ends_with(e)))
}

/// Whether an added line holds a skip marker; a marker that starts a word does not count inside another (`exit(`).
/// `fit(` counts only where a statement starts: elsewhere it is a model's `model.fit(`.
fn has_marker(line: &str) -> bool {
    SKIP_MARKERS.iter().any(|m| {
        let word = m.starts_with(|c: char| c.is_alphanumeric());
        line.match_indices(m).any(|(i, _)| match *m {
            "fit(" => line[..i].trim().is_empty(),
            _ => !word || line[..i].chars().next_back().is_none_or(|c| !(c.is_alphanumeric() || c == '_')),
        })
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
mod tests;
