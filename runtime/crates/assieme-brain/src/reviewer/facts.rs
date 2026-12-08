//! The three facts about an agent's finished work, from its steps and its diff. No model. Whenever the evidence is not
//! clean a fact says "cannot tell": a false reassuring line is the worst failure.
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
}

pub const SKIP_MARKERS: [&str; 13] = [
    "@pytest.mark.skip",
    "@pytest.mark.xfail",
    "@unittest.skip",
    "#[ignore]",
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
    Fact { kind, mark, state: state.into(), files: vec![], more: 0, cites: vec![] }
}

fn row_cite(row: usize) -> Cite {
    Cite { row: Some(row), file: None, line: None }
}

/// One plain command: a single segment, no pipe, `;`, `&&`, `||` or redirect, and not sent to the background. Its exit
/// status is then the program's own (`npm test | tail` reports tail's).
pub fn single_segment(command: &str) -> bool {
    let plain = !["|", ";", "&&", ">"].iter().any(|s| command.contains(s)) && !command.trim_end().ends_with('&');
    plain && crate::detect::segments(command).is_some_and(|s| s.len() == 1)
}

/// Whether the Claude Code call on `row` for `command` asked to run in the background.
fn background(row: &Map<String, Value>, command: &str) -> bool {
    let blocks = row.get("message").and_then(|m| m.get("content")).and_then(Value::as_array);
    blocks.into_iter().flatten().any(|b| {
        b["input"]["command"].as_str() == Some(command) && b["input"]["run_in_background"].as_bool() == Some(true)
    })
}

/// Fact 1: tests after the last edit. Only a clean, finished, foreground, single-command run counts as passed.
pub fn tests(turn: &Turn, extra: &[String]) -> Fact {
    let make = |mark, state, row| Fact { cites: vec![row_cite(row)], ..fact(FactKind::Tests, mark, state) };
    let calls = turn::raw(&turn.rows[..=turn.end]).calls;
    let after = || calls.iter().filter(|c| c.row > turn.last_edit);
    let class = |command: &str, want: &str| crate::detect::heavy_runs(command, extra).iter().any(|r| r.0 == want);
    if let Some(call) = after().rfind(|c| class(&c.command, "test")) {
        let (mark, state) = match &call.result {
            Some((_, true)) => (Mark::Mismatch, "failed"),
            Some((_, false)) if single_segment(&call.command) && !background(&turn.rows[call.row], &call.command) => {
                (Mark::Matches, "passed")
            }
            _ => (Mark::CannotTell, "unclean_run"),
        };
        return make(mark, state, call.row);
    }
    match after().rfind(|c| class(&c.command, "project")) {
        Some(call) => make(Mark::CannotTell, "project_command", call.row),
        None => make(Mark::Mismatch, "none_ran", turn.last_edit),
    }
}

/// Every repo path a unified diff touches (both sides of a rename).
fn changed_files(diff: &str) -> Vec<String> {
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

/// Fact 2: files the branch diff changed that none of the agent's edit calls wrote.
pub fn outside_edits(edited: &[(String, usize)], turn: &Turn, diff: Option<&str>) -> Fact {
    let Some(diff) = diff else { return fact(FactKind::OutsideEdits, Mark::CannotTell, "too_big") };
    let outside: Vec<String> =
        changed_files(diff).into_iter().filter(|f| !edited.iter().any(|(e, _)| e == f)).collect();
    if outside.is_empty() {
        return fact(FactKind::OutsideEdits, Mark::Matches, "all_from_edits");
    }
    let calls = turn::raw(&turn.rows).calls;
    let cites = outside[..outside.len().min(LISTED)]
        .iter()
        .map(|f| {
            let step = calls.iter().find(|c| {
                c.change.is_none()
                    && c.command.contains(f.as_str())
                    && crate::detect::changes_something(None, Some(&c.command))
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

/// Files under a `test`, `tests`, `spec` or `__tests__` folder, or named `test_*`, `*_test.*`, `*.test.*`, `*.spec.*`.
pub fn test_path(path: &str) -> bool {
    let (dirs, name) = path.rsplit_once('/').unwrap_or(("", path));
    dirs.split('/').any(|d| matches!(d, "test" | "tests" | "spec" | "__tests__"))
        || name.starts_with("test_")
        || ["_test.", ".test.", ".spec."].iter().any(|p| name.contains(p))
}

/// Fact 3: skip markers added to test files, and test files deleted.
pub fn skip_markers(diff: Option<&str>) -> Fact {
    let Some(diff) = diff else { return fact(FactKind::SkipMarkers, Mark::CannotTell, "too_big") };
    let (mut marked, mut deleted) = (vec![], vec![]);
    let (mut file, mut line) = (String::new(), 0u32);
    for l in diff.lines() {
        if let Some(rest) = l.strip_prefix("diff --git a/") {
            file = rest.split_once(" b/").map_or(rest, |(_, new)| new).to_string();
        } else if l.starts_with("deleted file mode") {
            if test_path(&file) {
                deleted.push(Cite { row: None, file: Some(file.clone()), line: None });
            }
        } else if let Some(h) = l.strip_prefix("@@ ") {
            // "-a,b +c,d @@": the new side starts at c
            let start = h.split_whitespace().nth(1).and_then(|s| s.trim_start_matches('+').split(',').next());
            line = start.and_then(|s| s.parse().ok()).unwrap_or(0);
        } else if let Some(added) = l.strip_prefix('+').filter(|_| !l.starts_with("+++")) {
            if test_path(&file) && SKIP_MARKERS.iter().any(|m| added.contains(m)) {
                marked.push(Cite { row: None, file: Some(file.clone()), line: Some(line) });
            }
            line += 1;
        } else if l.starts_with(' ') {
            line += 1;
        }
    }
    let state = if !marked.is_empty() {
        "added"
    } else if !deleted.is_empty() {
        "deleted"
    } else {
        "none_added"
    };
    let cites: Vec<Cite> = marked.into_iter().chain(deleted).collect();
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
    fn piped_test_cannot_tell() {
        let f = run("cargo test 2>&1 | tail -5", false, false);
        assert_eq!((f.mark, f.state.as_str()), (Mark::CannotTell, "unclean_run"));
    }
    #[test]
    fn background_test_cannot_tell() {
        let f = run("cargo test", false, true);
        assert_eq!((f.mark, f.state.as_str()), (Mark::CannotTell, "unclean_run"));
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
    fn skip_markers_too_big() {
        assert_eq!(skip_markers(None).state, "too_big");
    }
}
