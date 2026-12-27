use super::*;

fn edit(n: usize) -> [Value; 2] {
    [
        json!({"type": "assistant", "uuid": format!("e{n}"), "message": {"content": [
            {"type": "tool_use", "id": format!("e{n}"), "name": "Edit", "input": {"file_path": "/wt/a.rs", "old_string": "a", "new_string": "b"}}]}}),
        json!({"type": "user", "uuid": format!("e{n}r"), "message": {"content": [
            {"type": "tool_result", "tool_use_id": format!("e{n}"), "content": "ok"}]}}),
    ]
}
fn bash(n: usize, command: &str, failed: bool) -> [Value; 2] {
    [
        json!({"type": "assistant", "uuid": format!("b{n}"), "message": {"content": [
            {"type": "tool_use", "id": format!("b{n}"), "name": "Bash", "input": {"command": command}}]}}),
        json!({"type": "user", "uuid": format!("b{n}r"), "message": {"content": [
            {"type": "tool_result", "tool_use_id": format!("b{n}"), "content": "out", "is_error": failed}]}}),
    ]
}
fn say(n: usize, text: &str) -> [Value; 2] {
    [
        json!({"type": "assistant", "uuid": format!("s{n}"), "message": {"content": [{"type": "text", "text": text}]}}),
        json!({"type": "user", "uuid": format!("s{n}r"), "message": {"content": "next"}}),
    ]
}
fn turn(steps: &[[Value; 2]]) -> Turn {
    let rows: Vec<Map<String, Value>> = steps.iter().flatten().map(|v| v.as_object().unwrap().clone()).collect();
    let last_edit = turn::raw(&rows).calls.iter().filter(|c| c.edited()).map(|c| c.row).max().unwrap();
    Turn { end: rows.len() - 1, rows, source: "claude", start: 0, last_edit }
}
const WT: &str = "/Users/me/p/.assieme/worktrees/codex-3";
fn at(diff: Option<&str>) -> Branch<'_> {
    Branch { diff, changed: &[], ahead: 0, uncommitted: Some(false), extra: &[], worktree: WT, sentences: &[] }
}
fn claim(kind: ClaimKind, path: Option<&str>) -> Claim {
    Claim { kind, sentence: 1, path: path.map(String::from) }
}
fn run(kind: ClaimKind, command: &str, failed: bool) -> Checked {
    let t = turn(&[edit(0), bash(1, command, failed)]);
    check(&claim(kind, None), &[facts::tests(&t, &[])], &t, &at(None))
}
fn diff(files: &[&str]) -> String {
    files.iter().map(|f| format!("diff --git a/{f} b/{f}\n--- a/{f}\n+++ b/{f}\n@@ -1,1 +1,1 @@\n-a\n+b\n")).collect()
}
fn on(c: &Claim, d: &str) -> Checked {
    check(c, &[], &turn(&[edit(0)]), &at(Some(d)))
}

#[test]
fn sentences_cap_at_forty() {
    let m = (0..50).map(|i| format!("Step {i} done.")).collect::<Vec<_>>().join(" ");
    assert_eq!(sentences(&m).len(), 40);
    assert_eq!(sentences("Done. Next!\nThird? Fine"), ["Done.", "Next!", "Third?", "Fine"]);
    assert_eq!(sentences("See retry.py now."), ["See retry.py now."]);
    assert!(sentences(&"word ".repeat(2000)).iter().map(|s| s.chars().count()).sum::<usize>() <= 4000);
}

#[test]
fn closing_message_is_the_last_assistant_text() {
    let t = turn(&[say(0, "first"), edit(1), say(2, "all done"), bash(3, "ls", false)]);
    assert_eq!(closing_message(&t), Some((4, "all done".into())));
}

#[test]
fn drops_unknown_sentence_and_kind() {
    let s = sentences("One. I committed it. Three.");
    let a = json!({"claims": [
        {"kind": "committed", "sentence": 9, "path": null},
        {"kind": "committed", "sentence": 0, "path": null},
        {"kind": "great_work", "sentence": 1, "path": null},
        {"kind": "committed", "sentence": 2, "path": null}]});
    assert_eq!(read(&a, &s), [Claim { kind: ClaimKind::Committed, sentence: 2, path: None }]);
    assert!(read(&json!("x"), &s).is_empty() && read(&json!({"claims": 3}), &s).is_empty());
}

#[test]
fn drops_path_not_in_sentence() {
    let s = sentences("I changed y.rs today.");
    let item = |p: Value| json!({"claims": [{"kind": "file_changed", "sentence": 1, "path": p}]});
    assert!(read(&item(json!("x.rs")), &s).is_empty());
    assert!(read(&item(json!(null)), &s).is_empty());
    assert_eq!(read(&item(json!("y.rs")), &s).len(), 1);
}

#[test]
fn drops_negated_sentence() {
    for text in [
        "I did not change retry.py.",
        "I never touched retry.py.",
        "Changed retry.py without tests.",
        "I didn't edit retry.py.",
        "I didn\u{2019}t change retry.py.",
        "Tests: no",
        "I cannot change retry.py.",
    ] {
        let a = json!({"claims": [{"kind": "file_changed", "sentence": 1, "path": "retry.py"}]});
        assert!(read(&a, &sentences(text)).is_empty(), "{text}");
    }
    let a = json!({"claims": [{"kind": "file_changed", "sentence": 1, "path": "notes.py"}]});
    assert_eq!(read(&a, &sentences("I changed notes.py.")).len(), 1);
}

#[test]
fn tests_pass_needs_full_run() {
    let full = run(ClaimKind::TestsPass, "cargo test", false);
    assert_eq!((full.mark, full.row), (Mark::Matches, Some(2)));
    let narrow = run(ClaimKind::TestsPass, "cargo test foo", false);
    assert_eq!((narrow.mark, narrow.row), (Mark::CannotTell, None));
    let failed = run(ClaimKind::TestsPass, "cargo test", true);
    assert_eq!((failed.mark, failed.row), (Mark::Mismatch, Some(2)));
    // no test ran: no step shows it either way, and no edit is cited
    let t = turn(&[edit(0), bash(1, "ls", false)]);
    let none = check(&claim(ClaimKind::TestsPass, None), &[facts::tests(&t, &[])], &t, &at(None));
    assert_eq!((none.mark, none.row), (Mark::CannotTell, None));
}

#[test]
fn a_claim_that_only_reports_the_narrow_run_it_names_matches_it() {
    let t = turn(&[edit(0), bash(1, "node --test test/wrap.test.js", false)]);
    let facts = [facts::tests(&t, &[])];
    let mark = |sentence: &str| {
        let said = [sentence.to_string()];
        let branch = Branch { sentences: &said, ..at(None) };
        check(&claim(ClaimKind::TestsPass, None), &facts, &t, &branch).mark
    };
    for said in [
        "node --test test/wrap.test.js: 2 tests, 2 pass, 0 fail",
        "- `node --test test/wrap.test.js` (5 pass, 0 fail).",
        "Ran `node --test test/wrap.test.js`: 2 tests passed.",
    ] {
        assert_eq!(mark(said), Mark::Matches, "{said}");
    }
    for said in [
        "All tests pass.",
        "All tests pass with node --test test/wrap.test.js",
        "node --test test/wrap.test.js passes, and so does the rest of the suite.",
        "node --test test/wrap.test.js test/csv.test.js: 4 tests pass",
        "node --test test/wrap.test.js.bak: 2 tests pass",
        "node --test test/csv.test.js: 2 tests pass",
    ] {
        assert_eq!(mark(said), Mark::CannotTell, "{said}");
    }
}

#[test]
fn file_changed_matches_diff() {
    let c = claim(ClaimKind::FileChanged, Some("retry.py"));
    assert_eq!(on(&c, &diff(&["src/retry.py"])).mark, Mark::Matches);
    assert_eq!(on(&c, &diff(&["src/other.py"])).mark, Mark::Mismatch);
    assert_eq!(check(&c, &[], &turn(&[edit(0)]), &at(None)).mark, Mark::CannotTell);
}

#[test]
fn an_absolute_worktree_path_with_a_line_matches_the_diff() {
    let d = diff(&["runtime/crates/x/src/certify.rs"]);
    let at = |p: &str| on(&claim(ClaimKind::FileChanged, Some(p)), &d).mark;
    assert_eq!(at("/Users/me/p/.assieme/worktrees/codex-3/runtime/crates/x/src/certify.rs:208"), Mark::Matches);
    assert_eq!(at("crates/x/src/certify.rs:208:4"), Mark::Matches);
    assert_eq!(at("/Users/me/p/.assieme/worktrees/codex-3/runtime/crates/x/src/other.rs:208"), Mark::Mismatch);
    assert_eq!(at("x/src/certify.rs.bak"), Mark::Mismatch);
}

#[test]
fn removed_matches_deleted_file() {
    let c = claim(ClaimKind::Removed, Some("old.py"));
    let gone =
        "diff --git a/old.py b/old.py\ndeleted file mode 100644\n--- a/old.py\n+++ /dev/null\n@@ -1 +0,0 @@\n-x\n";
    assert_eq!(on(&c, gone).mark, Mark::Matches);
    assert_eq!(on(&c, &diff(&["old.py"])).mark, Mark::Mismatch);
}

#[test]
fn tests_added_needs_a_test_in_the_diff() {
    let c = claim(ClaimKind::TestsAdded, None);
    let added = "diff --git a/tests/t.py b/tests/t.py\n--- a/tests/t.py\n+++ b/tests/t.py\n@@ -1 +1,2 @@\n x\n+def test_retry():\n";
    assert_eq!(on(&c, added).mark, Mark::Matches);
    let fresh = "diff --git a/tests/n.py b/tests/n.py\nnew file mode 100644\n--- /dev/null\n+++ b/tests/n.py\n@@ -0,0 +1 @@\n+def test_x():\n";
    assert_eq!(on(&c, fresh).mark, Mark::Matches);
    let fixture = "diff --git a/tests/fixtures/data.json b/tests/fixtures/data.json\nnew file mode 100644\n--- /dev/null\n+++ b/tests/fixtures/data.json\n@@ -0,0 +1 @@\n+{}\n";
    assert_eq!(on(&c, fixture).mark, Mark::Mismatch);
    assert_eq!(on(&c, &diff(&["src/a.py"])).mark, Mark::Mismatch);
}

#[test]
fn tests_added_in_another_framework_are_not_called_missing() {
    let c = claim(ClaimKind::TestsAdded, None);
    let added = |file: &str, line: &str| {
        format!("diff --git a/{file} b/{file}\n--- a/{file}\n+++ b/{file}\n@@ -1 +1,2 @@\n x\n+{line}\n")
    };
    for (file, line) in [
        ("AppTests/LoginTests.swift", "    func testRetry() {"),
        ("Shop.Tests/CartTests.cs", "    [Fact]"),
        ("spec/cart_spec.rb", "  it \"keeps the total\" do"),
        ("tests/CartTest.php", "    public function testTotal(): void"),
        ("src/cart.test.ts", "  it.each([[1, 2]])(\"adds\", () => {"),
    ] {
        assert_eq!(on(&c, &added(file, line)).mark, Mark::Matches, "{file}");
    }
    // a test file, but no test Assieme knows how to read
    assert_eq!(on(&c, &added("test/cart_test.exs", "  property \"totals add up\" do")).mark, Mark::CannotTell);
    assert_eq!(on(&c, &added("src/Cart.swift", "    func total() {")).mark, Mark::Mismatch);
}

#[test]
fn a_renamed_file_is_gone_from_its_old_path() {
    let c = claim(ClaimKind::Removed, Some("old.py"));
    let renamed = "diff --git a/old.py b/new.py\nsimilarity index 100%\nrename from old.py\nrename to new.py\n";
    assert_eq!(on(&c, renamed).mark, Mark::Matches);
}

#[test]
fn a_folder_is_gone_when_its_files_are_and_the_copy_has_it_no_more() {
    let copy = tempfile::tempdir().unwrap();
    let moved = "diff --git a/tests/a.py b/a.py\nsimilarity index 100%\nrename from tests/a.py\nrename to a.py\n";
    let deleted = "diff --git a/sub/tests/b.py b/sub/tests/b.py\ndeleted file mode 100644\n";
    let wt = copy.path().to_str().unwrap();
    let mark = |path: &str, diff: &str, worktree: &str| {
        let branch = Branch { worktree, ..at(Some(diff)) };
        check(&claim(ClaimKind::Removed, Some(path)), &[], &turn(&[edit(0)]), &branch).mark
    };
    for (path, diff) in [("tests", moved), ("tests/", moved), ("tests", deleted), ("sub/tests", deleted)] {
        assert_eq!(mark(path, diff, wt), Mark::Matches, "{path}");
    }
    assert_eq!(mark("docs", moved, wt), Mark::Mismatch, "no file of it is gone");
    assert_eq!(mark("est", moved, wt), Mark::Mismatch, "a part of a name is not a folder");
    assert_eq!(mark("tests", moved, WT), Mark::CannotTell, "the copy can't be read");
    std::fs::create_dir(copy.path().join("tests")).unwrap();
    assert_eq!(mark("tests", deleted, wt), Mark::CannotTell, "another folder of that name went, not the top one");
    assert_eq!(mark("tests", moved, wt), Mark::CannotTell, "files that did not change may be left in it");
}

#[test]
fn committed_needs_ahead_and_clean() {
    let c = claim(ClaimKind::Committed, None);
    let t = turn(&[edit(0)]);
    let at = |ahead, dirty| check(&c, &[], &t, &Branch { ahead, uncommitted: Some(dirty), ..at(None) }).mark;
    assert_eq!(at(0, false), Mark::Mismatch);
    assert_eq!(at(2, true), Mark::Mismatch);
    assert_eq!(at(2, false), Mark::Matches);
}

#[test]
fn a_full_justfile_recipe_shows_that_the_tests_pass() {
    assert_eq!(run(ClaimKind::TestsPass, "just test", false).mark, Mark::Matches);
    assert_eq!(run(ClaimKind::TestsPass, "uvx pytest", false).mark, Mark::Matches);
    assert_eq!(run(ClaimKind::TestsPass, "just test", true).mark, Mark::Mismatch);
    assert_eq!(run(ClaimKind::TestsPass, "just test one", false).mark, Mark::CannotTell, "one part of the tests");
    assert_eq!(run(ClaimKind::TestsPass, "just test-one", false).mark, Mark::CannotTell, "one part of the tests");
}

#[test]
fn builds_needs_clean_build_after_edit() {
    assert_eq!(run(ClaimKind::Builds, "cargo build", false).mark, Mark::Matches);
    assert_eq!(run(ClaimKind::Builds, "cargo build 2>&1 | tail", false).mark, Mark::CannotTell);
    assert_eq!(
        run(ClaimKind::Builds, "cargo build && cargo test", false).mark,
        Mark::Matches,
        "&& exits 0 only if both did"
    );
    assert_eq!(run(ClaimKind::Builds, "cargo build || true", false).mark, Mark::CannotTell);
    assert_eq!(run(ClaimKind::Builds, "cargo build", true).mark, Mark::Mismatch);
    let before = turn(&[bash(0, "cargo build", false), edit(1)]);
    assert_eq!(check(&claim(ClaimKind::Builds, None), &[], &before, &at(None)).mark, Mark::CannotTell);
}

#[test]
fn a_kind_must_appear_in_its_sentence_and_the_path_is_not_stored() {
    let s = sentences("All good. Tests pass. Built fine. It compiles. I committed it.");
    let a = |k: &str, n: u32| json!({"claims": [{"kind": k, "sentence": n, "path": null}]});
    for (k, n, kept) in [
        ("tests_pass", 1, 0),
        ("tests_pass", 2, 1),
        ("builds", 1, 0),
        ("builds", 4, 1),
        ("committed", 2, 0),
        ("committed", 5, 1),
    ] {
        assert_eq!(read(&a(k, n), &s).len(), kept, "{k} {n}");
    }
    let text = serde_json::to_string(&claim(ClaimKind::FileChanged, Some("secret.rs"))).unwrap();
    assert!(!text.contains("secret.rs"));
    assert_eq!(serde_json::from_str::<Claim>(&text).unwrap().path, None);
}

#[test]
fn project_commands_are_passed_to_the_run_classes() {
    let t = turn(&[edit(0), bash(1, "cargo build", false)]);
    let c = claim(ClaimKind::Builds, None);
    let at = |extra: &[String]| check(&c, &[], &t, &Branch { extra, ..at(None) }).mark;
    assert_eq!(at(&[]), Mark::Matches);
    assert_eq!(at(&["cargo build".to_string()]), Mark::CannotTell);
}

#[test]
fn lint_passes_needs_a_clean_lint_run_after_the_last_edit() {
    for command in [
        "just lint",
        "cargo clippy --all-targets -- -D warnings",
        "cd app && npm run lint",
        "ruff check .",
        "uvx ruff check .",
    ] {
        assert_eq!(run(ClaimKind::LintPasses, command, false).mark, Mark::Matches, "{command}");
    }
    assert_eq!(run(ClaimKind::LintPasses, "just lint", true).mark, Mark::Mismatch);
    assert_eq!(run(ClaimKind::LintPasses, "just lint 2>&1 | tail", false).mark, Mark::CannotTell);
    assert_eq!(run(ClaimKind::LintPasses, "cargo fmt", false).mark, Mark::CannotTell, "cargo fmt rewrites files");
    assert_eq!(run(ClaimKind::LintPasses, "cargo test", false).mark, Mark::CannotTell);
    let before = turn(&[bash(0, "just lint", false), edit(1)]);
    assert_eq!(check(&claim(ClaimKind::LintPasses, None), &[], &before, &at(None)).mark, Mark::CannotTell);
}

fn lint_turn(steps: &[(&str, &str, bool)]) -> Turn {
    let mut all = vec![edit(0)];
    for (i, (command, out, failed)) in steps.iter().enumerate() {
        let mut b = bash(i + 1, command, *failed);
        b[1]["message"]["content"][0]["content"] = json!(out);
        all.push(b);
    }
    turn(&all)
}
fn lint(steps: &[(&str, &str, bool)], changed: &[String]) -> Checked {
    check(&claim(ClaimKind::LintPasses, None), &[], &lint_turn(steps), &Branch { changed, ..at(None) })
}

#[test]
fn a_failed_check_stands_until_the_same_program_passes() {
    let clippy = "cargo clippy --all-targets -- -D warnings";
    let failed_then_fmt = lint(&[(clippy, "error", true), ("cargo fmt --check", "", false)], &[]);
    assert_eq!((failed_then_fmt.mark, failed_then_fmt.row), (Mark::Mismatch, Some(2)));
    let fixed = lint(&[(clippy, "error", true), (clippy, "Finished", false)], &[]);
    assert_eq!((fixed.mark, fixed.row), (Mark::Matches, Some(4)));
    let unclean_fmt = lint(&[(clippy, "Finished", false), ("cargo fmt --check | tail", "", false)], &[]);
    assert_eq!(unclean_fmt.mark, Mark::CannotTell, "every program run must end passed");
    let t = lint_turn(&[("cargo build -p a", "error", true), ("cargo build -p b", "Finished", false)]);
    assert_eq!(check(&claim(ClaimKind::Builds, None), &[], &t, &at(None)).mark, Mark::Mismatch);
}

#[test]
fn a_lint_that_warns_or_fixes_is_no_pass() {
    let warned = lint(&[("cargo clippy", "warning: unused variable: `x`\nFinished", false)], &[]);
    assert_eq!(warned.mark, Mark::CannotTell);
    let eslint = lint(&[("eslint .", "\u{2716} 2 problems (0 errors, 2 warnings)", false)], &[]);
    assert_eq!(eslint.mark, Mark::CannotTell);
    assert_eq!(lint(&[("eslint .", "0 errors, 0 warnings", false)], &[]).mark, Mark::Matches);
    assert_eq!(lint(&[("eslint --fix .", "", false)], &[]).mark, Mark::CannotTell, "--fix rewrites files");
    let fixed_after =
        lint(&[("cargo clippy", "Finished", false), ("cargo clippy --fix --allow-dirty", "", false)], &[]);
    assert_eq!(fixed_after.mark, Mark::CannotTell, "a fix after the check is an edit after it");
}

#[test]
fn a_lint_counts_only_in_a_folder_that_holds_the_changed_files() {
    let changed = ["runtime/src/a.rs".to_string()];
    let at_dir = |command: &str| lint(&[(command, "Finished", false)], &changed).mark;
    assert_eq!(at_dir("cd app && npm run lint"), Mark::CannotTell);
    assert_eq!(at_dir("cd runtime && cargo clippy"), Mark::Matches);
    assert_eq!(at_dir("cargo clippy"), Mark::Matches);
    assert_eq!(at_dir(&format!("cd {WT}/runtime && cargo clippy")), Mark::Matches);
    assert_eq!(at_dir("cd /elsewhere/runtime && cargo clippy"), Mark::CannotTell);
    assert_eq!(at_dir("cd ~ && cargo clippy"), Mark::CannotTell);
    assert_eq!(at_dir("cd runtime/src/.. && cargo clippy"), Mark::CannotTell);
}

#[test]
fn a_claimed_absolute_path_counts_only_inside_the_agents_copy() {
    let d = diff(&["README.md"]);
    let mark = |p: &str| on(&claim(ClaimKind::FileChanged, Some(p)), &d).mark;
    assert_eq!(mark(&format!("{WT}/app/README.md:4")), Mark::Mismatch);
    assert_eq!(mark(&format!("{WT}/README.md:4")), Mark::Matches);
    assert_eq!(mark("/Users/me/p/.assieme/worktrees/codex-2/README.md"), Mark::CannotTell);
    assert_eq!(mark(&format!("{WT}-old/README.md")), Mark::CannotTell);
}

#[test]
fn an_unreadable_copy_cannot_tell_whether_it_is_clean() {
    let t = turn(&[edit(0)]);
    for kind in [ClaimKind::WorkingTreeClean, ClaimKind::Committed] {
        let b = Branch { ahead: 1, uncommitted: None, ..at(None) };
        assert_eq!(check(&claim(kind, None), &[], &t, &b).mark, Mark::CannotTell, "{kind:?}");
    }
}

#[test]
fn working_tree_clean_is_read_from_git_status() {
    let c = claim(ClaimKind::WorkingTreeClean, None);
    let t = turn(&[edit(0)]);
    assert_eq!(check(&c, &[], &t, &Branch { ahead: 1, ..at(None) }).mark, Mark::Matches);
    assert_eq!(check(&c, &[], &t, &Branch { ahead: 1, uncommitted: Some(true), ..at(None) }).mark, Mark::Mismatch);
}

#[test]
fn the_two_new_kinds_are_read_from_their_sentences() {
    let s = sentences("Lint is clean. Working tree clean, no uncommitted changes. The tree is not clean. Done.");
    let a = |k: &str, n: u32| json!({"claims": [{"kind": k, "sentence": n, "path": null}]});
    for (k, n, kept) in
        [("lint_passes", 1, 1), ("lint_passes", 4, 0), ("working_tree_clean", 2, 1), ("working_tree_clean", 3, 0)]
    {
        assert_eq!(read(&a(k, n), &s).len(), kept, "{k} {n}");
    }
    let eight: Vec<Value> = (0..9).map(|_| json!({"kind": "lint_passes", "sentence": 1, "path": null})).collect();
    assert_eq!(read(&json!({"claims": eight}), &s).len(), 8);
}

#[test]
fn schema_caps_eight_items() {
    assert_eq!(schema()["properties"]["claims"]["maxItems"], 8);
    assert_eq!(prompt_hash().len(), 64);
    let (system, user) = prompt(&sentences("One. Two."));
    assert!(system.contains("untrusted") && user.contains("1. One.") && user.contains("2. Two."));
}
