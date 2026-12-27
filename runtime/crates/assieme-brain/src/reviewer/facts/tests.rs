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
    let out = "test result: ok. 3 passed; 0 failed\n# pass 5\n# fail 0\n# cancelled 0\n";
    for command in [
        "cargo test 2>&1 | tail -5; node --test a.test.js | tail -12",
        "just check | tail -3; node --test a.test.js | tail -12",
        "node --test a.test.js | tail -12; cargo test | tail -3",
        "node --test a.test.js | tail -2; node --test b.test.js | tail -12",
    ] {
        let f = tests(&turn(&[edit(0, "a.js"), bash_out(1, command, out)]), &[]);
        assert_eq!(state(&f), (Mark::CannotTell, "piped"), "{command}");
        let out = "test result: FAILED. 3 passed; 2 failed\n# pass 5\n# fail 0\n# cancelled 0\n";
        let f = tests(&turn(&[edit(0, "a.js"), bash_out(1, command, out)]), &[]);
        assert_eq!(state(&f), (Mark::Mismatch, "failed"), "{command}");
    }
}

#[test]
fn a_log_shows_a_pass_only_for_the_commands_one_test() {
    for first in ["cargo test", "node --test a.js"] {
        let command = format!("{first} > t.log; pytest | tail -3");
        let of = |log: &str| {
            let run = bash_out(1, &command, "2 passed");
            tests(&turn(&[edit(0, "a.js"), run, bash_out(2, "cat t.log", log)]), &[])
        };
        let passing = of("# pass 5\n# fail 0\ntest result: ok. 5 passed; 0 failed");
        assert_eq!(state(&passing), (Mark::CannotTell, "unclean_run"), "{command}");
        let run = bash_out(1, &command, "1 failed, 2 passed");
        let shown = tests(&turn(&[edit(0, "a.js"), run]), &[]);
        assert_eq!(state(&shown), (Mark::Mismatch, "failed"), "{command}");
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
fn a_justfile_recipe_and_uvx_are_test_runs() {
    for command in ["just test", "cd sub && just test", "uvx pytest -q", "uvx --from pytest pytest -q"] {
        assert_eq!(state(&run(command, false, false)), (Mark::Matches, "passed"), "{command}");
        assert_eq!(state(&run(command, true, false)), (Mark::Mismatch, "failed"), "{command}");
    }
    assert_eq!(state(&run("just test 2>&1 | tail -3", false, false)), (Mark::CannotTell, "piped"));
    for command in ["just fmt", "just lint", "just", "uvx ruff check ."] {
        assert_eq!(state(&run(command, false, false)), (Mark::Mismatch, "none_ran"), "{command}");
    }
    // a narrower pass does not clear a failure of the full run; the full one does
    let two =
        |a: &str, b: &str| tests(&turn(&[edit(0, "/wt/a.rs"), bash(1, a, true, false), bash(2, b, false, false)]), &[]);
    assert_eq!(state(&two("just test", "just test-one")), (Mark::Mismatch, "failed"));
    assert_eq!(state(&two("just test", "just test one")), (Mark::Mismatch, "failed"));
    assert_eq!(state(&two("just test", "just test")), (Mark::Matches, "passed"));
}

#[test]
fn another_test_or_a_cut_log_does_not_speak_for_a_check_recipe() {
    let with = |n: usize, command: &str, failed: bool, out: &str| {
        let mut run = bash(n, command, failed, false);
        run[1]["message"]["content"][0]["content"] = json!(out);
        run
    };
    // the full tests failed; then one file passed beside a check that may have run no test
    let narrow = with(2, "pytest tests/test_a.py -q && just check", false, "3 passed in 0.01s\ncargo check");
    let f = tests(&turn(&[edit(0, "/wt/a.rs"), with(1, "just test", true, "1 failed"), narrow]), &[]);
    assert_eq!(state(&f), (Mark::Mismatch, "failed"));
    // the run failed, and the end of its log shows only the last crate
    let log =
        [with(1, "just check > check.log", true, ""), with(2, "tail -3 check.log", false, "ok. 3 passed; 0 failed")];
    let f = tests(&turn(&[&[edit(0, "/wt/a.rs")][..], &log[..]].concat()), &[]);
    assert_eq!(f.mark, Mark::CannotTell);
    // a run that passed, with each crate in its log
    let read = |out: &str| {
        let log = [with(1, "just check > check.log", false, ""), with(2, "cat check.log", false, out)];
        tests(&turn(&[&[edit(0, "/wt/a.rs")][..], &log[..]].concat()), &[]).mark
    };
    assert_eq!(read("ok. 3 passed; 0 failed"), Mark::Matches);
    assert_ne!(read("FAILED. 1 passed; 1 failed\nok. 3 passed; 0 failed"), Mark::Matches);
}

#[test]
fn a_codex_script_of_two_test_runs_does_not_speak_for_its_check_recipe() {
    let item = |p: Value| json!({"timestamp": "2026-12-01T10:00:00Z", "type": "response_item", "payload": p});
    let of = |first: &str, second: &str| {
        let js = format!(
            "const a = await tools.exec_command({{cmd:\"{first}\"}}); const b = await tools.exec_command({{cmd:\"{second}\"}}); text(a.output); text(b.output);"
        );
        let out = json!([{"type": "input_text", "text": "Script completed\nWall time 1.0 seconds\nOutput:\n"},
            {"type": "input_text", "text": "{\"exit_code\":0,\"output\":\"3 passed in 0.01s\"}"}]);
        let patch = "*** Begin Patch\n*** Update File: a.rs\n@@\n-a\n+b\n*** End Patch";
        let rows: Vec<Map<String, Value>> = [
            item(json!({"type": "custom_tool_call", "name": "apply_patch", "call_id": "c1", "input": patch})),
            item(json!({"type": "custom_tool_call_output", "call_id": "c1", "output": "Success."})),
            item(json!({"type": "custom_tool_call", "name": "exec", "call_id": "c2", "input": js})),
            item(json!({"type": "custom_tool_call_output", "call_id": "c2", "output": out})),
        ]
        .iter()
        .map(|v| v.as_object().unwrap().clone())
        .collect();
        let t = Turn { end: 3, rows, source: "codex", start: 0, last_edit: 0 };
        let calls = turn::raw(&t.rows).calls;
        assert_eq!(calls.iter().filter(|c| c.row == 2).count(), 2, "both commands are read");
        calls.iter().filter(|c| c.row == 2).any(|c| full(&calls, c, &[]))
    };
    assert!(!of("pytest tests/test_a.py", "just check"));
    assert!(!of("just check", "pytest tests/test_a.py"));
    assert!(of("just test", "just check"), "the full tests ran too");
}

#[test]
fn quoted_words_are_not_read_as_commands() {
    for message in ["Fix parser; cargo test", "Fix parser\n\ncargo test", "Fix parser && just test"] {
        let commit = run(&format!("git commit -m \"{message}\""), false, false);
        assert_eq!(state(&commit), (Mark::Mismatch, "none_ran"), "{message}");
    }
    let t = turn(&[edit(0, "/wt/a.rs"), bash(1, "cargo test \"#12\"", false, false)]);
    let calls = turn::raw(&t.rows).calls;
    assert!(!full(&calls, calls.last().unwrap(), &[]), "one test by its name");
    assert_eq!(state(&run("npm test -- -t \"doesn't crash\"", false, false)), (Mark::Matches, "passed"));
}

#[test]
fn a_uvx_command_the_project_lists_stays_its_own() {
    let t = turn(&[edit(0, "/wt/a.rs"), bash(1, "uvx pre-commit run --all-files", false, false)]);
    assert_eq!(state(&tests(&t, &["uvx pre-commit run".into()])), (Mark::CannotTell, "project_command"));
}

#[test]
fn a_check_recipe_counts_as_tests_only_with_a_test_result() {
    let of = |out: &str, failed: bool| {
        let mut run = bash(1, "cd /wt && just check", failed, false);
        run[1]["message"]["content"][0]["content"] = json!(out);
        state(&tests(&turn(&[edit(0, "/wt/a.rs"), run]), &[])).1.to_string()
    };
    assert_eq!(of("pytest -q\n...s..  [100%]\n5 passed, 1 skipped in 0.01s", false), "passed");
    assert_eq!(of("1 failed, 4 passed in 0.02s", true), "failed");
    assert_eq!(of("cargo check\n    Finished `dev` profile", false), "unclean_run", "no test ran");
    assert_eq!(of("5 passed in 0.01s\nruff check\nFound 1 error.", true), "unclean_run", "the lint failed, not a test");
    let crates = "test result: FAILED. 1 passed; 1 failed; 0 ignored\ntest result: ok. 3 passed; 0 failed; 0 ignored";
    assert_eq!(of(crates, false), "failed", "an earlier crate failed, whatever the exit code");
    // Vitest counts no failed test for a file that did not load
    let file = " Test Files  1 failed | 1 passed (2)\n      Tests  5 passed (5)";
    assert_eq!((of(file, true), of(file, false)), ("failed".into(), "failed".into()));
    let mut hidden = bash(1, "just check", false, false);
    hidden[1]["message"]["content"][0]["content"] = json!("# pass 4\n# fail 1\n# cancelled 0\n");
    let f = tests(&turn(&[edit(0, "/wt/a.rs"), hidden]), &[]);
    assert_eq!((state(&f), f.passed), ((Mark::Mismatch, "failed"), None), "its last summary may be one of several");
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
        let mut v = vec![json!({"type": "input_text", "text": "Script completed\nWall time 1.0 seconds\nOutput:\n"})];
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
        let rows: Vec<Map<String, Value>> = steps.iter().flatten().map(|v| v.as_object().unwrap().clone()).collect();
        let last_edit = turn::raw(&rows).calls.iter().filter(|c| c.edited()).map(|c| c.row).max().unwrap();
        Turn { end: rows.len() - 1, rows, source: "codex", start: 0, last_edit }
    };
    let passed = codex(&[script(patch, "p", &["{}"]), script(one, "t", &[r#"{"exit_code":0,"output":"ok"}"#])]);
    assert_eq!(passed.last_edit, 0, "the patch inside the script is an edit");
    assert_eq!(state(&tests(&passed, &[])), (Mark::Matches, "passed"));
    let failed = codex(&[script(patch, "p", &["{}"]), script(one, "t", &[r#"{"exit_code":1,"output":"1 failed"}"#])]);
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
fn a_failure_in_the_calls_own_output_is_a_failure_and_a_pass_is_never_inferred() {
    let of = |command: &str, out: &str| tests(&turn(&[edit(0, "/wt/a.rs"), bash_out(1, command, out)]), &[]);
    for (command, out) in [
        ("cargo test 2>&1 | tail -5", "test result: FAILED. 3 passed; 2 failed; 0 ignored"),
        ("pytest -q 2>&1 | tail -3", "===== 2 failed, 3 passed in 0.10s ====="),
        ("npx vitest run 2>&1 | tail -5", " Test Files  1 failed (1)\n      Tests  2 failed | 3 passed (5)\n"),
        ("npx vitest run 2>&1 | tail -5", " Test Files  1 failed (1)\n      Tests  no tests\n"),
        ("cargo test; echo done", "test result: FAILED. 3 passed; 2 failed\ndone"),
    ] {
        let f = of(command, out);
        assert_eq!((state(&f), f.passed, f.total), ((Mark::Mismatch, "failed"), None, None), "{command}: {out}");
    }
    for (command, out) in [
        ("cargo test 2>&1 | tail -5", "test result: ok. 5 passed; 0 failed; 0 ignored"),
        ("pytest -q 2>&1 | tail -3", "===== 5 passed in 0.10s ====="),
        ("npx vitest run 2>&1 | tail -5", " Test Files  1 passed (1)\n      Tests  5 passed (5)\n"),
    ] {
        assert_eq!(state(&of(command, out)), (Mark::CannotTell, "piped"), "{command}: {out}");
    }
    let out = "test result: FAILED. 3 passed; 2 failed";
    let t = turn(&[edit(0, "/wt/a.rs"), bash_out(1, "cargo test | tail -5", out), bash(2, "cargo test", false, false)]);
    assert_eq!(state(&tests(&t, &[])), (Mark::Matches, "passed"), "a later full run clears it");
    assert_eq!(state(&of("cargo test --help | grep failed", "1 failed")), (Mark::CannotTell, "no_run"));
    let t = turn(&[edit(0, "/wt/a.rs"), bash_out(1, "cargo test &", out)]);
    assert_eq!(state(&tests(&t, &[])), (Mark::CannotTell, "background"));
}
#[test]
fn only_a_runners_own_summary_line_shows_a_failure() {
    let of = |command: &str, out: &str| tests(&turn(&[edit(0, "/wt/a.rs"), bash_out(1, command, out)]), &[]);
    let passing = "      Tests  5 passed (5)\n";
    for said in [
        "Task 2 failed: 101",
        " \u{2713} locks the account after 3 failed logins",
        "a1b2c3d Retry after 2 failed attempts",
    ] {
        for command in ["npx vitest run 2>&1 | tail -5", "npx jest 2>&1 | tail -5"] {
            let out = format!("{said}\n{passing}");
            assert_eq!(state(&of(command, &out)), (Mark::CannotTell, "piped"), "{command}: {said}");
        }
    }
    for (command, out) in [
        ("cargo test | tail -5", "test result: FAILED. 3 passed; 2 failed; 0 ignored"),
        ("cargo nextest run | tail -5", "     Summary [   3.608s] 44/161 tests run: 43 passed, 1 failed, 2 skipped"),
        ("npx vitest run | tail -5", "      Tests  1 failed | 3 passed (4)"),
        ("npx jest | tail -5", "Tests:       1 failed, 3 passed, 4 total"),
        ("pytest | tail -3", "==== 3 passed, 1 failed, 2 warnings in 62.10s (0:01:02) ===="),
        ("pytest -q | tail -3", "1 failed in 0.10s"),
        ("npm test | tail -5", "  2 failed\n    [chromium] a.spec.ts\n  3 passed (4.1s)"),
        ("npm test | tail -1", "  2 failed (4.1s)"),
        (
            "npx vitest run | tail -5",
            "\u{1b}[2m      Tests \u{1b}[22m \u{1b}[1m\u{1b}[31m2 failed\u{1b}[39m\u{1b}[22m | 3 passed (5)",
        ),
        (
            "pytest | tail -3",
            "\u{1b}[31m=== \u{1b}[31m\u{1b}[1m1 failed\u{1b}[0m, \u{1b}[32m3 passed\u{1b}[0m\u{1b}[31m in 0.10s ===\u{1b}[0m",
        ),
        ("npm test | tail -3; cargo test | tail -3", "      Tests  1 failed (1)\ntest result: ok. 5 passed; 0 failed"),
    ] {
        let f = of(command, out);
        assert_eq!((state(&f), f.passed, f.total), ((Mark::Mismatch, "failed"), None, None), "{command}: {out}");
    }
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
    for (out, why) in [("rejected by policy", "no_run"), ("all good", "unclean_run")] {
        assert_eq!(state(&tests(&codex_turn(out, "cargo test"), &[])), (Mark::CannotTell, why), "{out}");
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
    // a test file that did not load: files are not counted as tests, and it is no pass
    for out in [
        " Test Files  1 failed (1)\n      Tests  no tests\n",
        " Test Files  1 failed | 1 passed (2)\n      Tests  5 passed (5)\n",
    ] {
        let f =
            tests(&turn(&[edit(0, "/wt/a.ts"), bash(1, "npx vitest run > test.log", false, false), read(out)]), &[]);
        assert_eq!((state(&f), f.passed, f.total), ((Mark::Mismatch, "failed"), None, None), "{out}");
    }
    // grep puts `-` after the number of a line around its match
    let f = tests(
        &turn(&[
            edit(0, "/wt/a.ts"),
            bash(1, "npx vitest run > test.log", false, false),
            bash_out(
                2,
                "grep -n -A20 FAIL test.log",
                "12: FAIL  src/a.test.ts\n19- Test Files  1 failed | 1 passed (2)\n20-      Tests  2 passed (2)\n",
            ),
        ]),
        &[],
    );
    assert_eq!((state(&f), f.passed, f.total), ((Mark::Mismatch, "failed"), None, None));
    let unread = tests(&turn(&[edit(0, "/wt/a.rs"), bash(1, "cargo test > test.log", false, false)]), &[]);
    assert_eq!(
        (state(&unread), unread.files.clone()),
        ((Mark::CannotTell, "unread_file"), vec!["test.log".to_string()])
    );
    assert_eq!(unread.run.unwrap().argv, ["cargo", "test"]);
    let no_summary =
        tests(&turn(&[edit(0, "/wt/a.rs"), bash(1, "cargo test > test.log", false, false), read("compiling")]), &[]);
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
    for cmd in [
        "cargo test --no-run",
        "pytest --collect-only",
        "pytest --co",
        "jest --listTests",
        "cargo test -h",
        "cargo test --no-run 2>&1 | tail -3",
        "pytest --collect-only > t.log",
        "cargo test --no-run && pytest --collect-only",
    ] {
        let t = turn(&[edit(0, "/wt/a.rs"), bash(1, cmd, false, false)]);
        assert_eq!(state(&tests(&t, &[])), (Mark::CannotTell, "no_run"), "{cmd}");
    }
}
#[test]
fn another_programs_flags_do_not_make_a_run_list_only() {
    assert_eq!(state(&run("cargo test | grep -h x", false, false)), (Mark::CannotTell, "piped"));
    assert_eq!(
        state(&run("cargo test --no-run && cargo test | tail -3", false, false)),
        (Mark::CannotTell, "unclean_run")
    );
}
#[test]
fn a_refused_call_or_one_with_no_result_ran_no_test() {
    let refused = tests(&codex_turn("rejected by policy", "cargo test 2>&1 | tail -5"), &[]);
    assert_eq!(state(&refused), (Mark::CannotTell, "no_run"));
    let call = |background| {
        let [asked, _] = bash(1, "cargo test", false, background);
        let rows: Vec<Map<String, Value>> =
            edit(0, "/wt/a.rs").iter().chain([&asked]).map(|v| v.as_object().unwrap().clone()).collect();
        tests(&Turn { end: rows.len() - 1, rows, source: "claude", start: 0, last_edit: 0 }, &[])
    };
    assert_eq!(state(&call(false)), (Mark::CannotTell, "no_run"));
    assert_eq!(state(&call(true)), (Mark::CannotTell, "background"));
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
    files.iter().map(|f| format!("diff --git a/{f} b/{f}\n--- a/{f}\n+++ b/{f}\n@@ -1,1 +1,1 @@\n-a\n+b\n")).collect()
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
    let f = outside_edits(&edited(), &t, Some(&diff(&["a/mod.rs", "b/mod.rs"])), &[]);
    assert_eq!((f.mark, f.state.as_str()), (Mark::Mismatch, "outside"));
    assert_eq!(f.files, ["b/mod.rs"]);
}
#[test]
fn outside_edits_cites_only_a_naming_step() {
    let d = diff(&["a/mod.rs", "b/mod.rs"]);
    let named = two_steps(bash(1, "sed -i s/a/b/ b/mod.rs", false, false));
    assert_eq!(outside_edits(&edited(), &named, Some(&d), &[]).cites[0].row, Some(2));
    let read_only = two_steps(bash(1, "ls b/mod.rs", false, false));
    assert_eq!(outside_edits(&edited(), &read_only, Some(&d), &[]).cites[0].row, None);
}
#[test]
fn outside_edits_cites_the_shell_step_that_wrote_it() {
    let d = diff(&["a/mod.rs", "runtime/b/new.rs"]);
    let t = turn(&[
        edit(0, "/wt/a/mod.rs"),
        bash(1, "cat runtime/b/new.rs", false, false),
        bash(2, "cd runtime && perl -0pi -e 's/a/b/' b/new.rs", false, false),
    ]);
    let f = outside_edits(&edited(), &t, Some(&d), &[]);
    assert_eq!((state(&f), f.cites[0].row), ((Mark::CannotTell, "shell_step"), Some(4)));
}
#[test]
fn a_file_no_step_wrote_is_named_before_one_a_shell_step_may_have() {
    let d = diff(&["a/mod.rs", "b/new.rs", "conftest.py"]);
    let t = two_steps(bash(1, "cd b && printf x > new.rs", false, false));
    let f = outside_edits(&edited(), &t, Some(&d), &[]);
    assert_eq!((state(&f), f.files.as_slice()), ((Mark::Mismatch, "outside"), ["conftest.py".to_string()].as_slice()));
    let f = outside_edits(&edited(), &t, Some(&diff(&["a/mod.rs", "b/new.rs"])), &[]);
    assert_eq!((state(&f), f.cites[0].row), ((Mark::CannotTell, "shell_step"), Some(2)));
}
#[test]
fn a_shell_step_of_another_session_may_have_written_it() {
    let t = two_steps(bash(1, "ls", false, false));
    let elsewhere = ["b/new.rs".to_string()];
    let f = outside_edits(&edited(), &t, Some(&diff(&["a/mod.rs", "b/new.rs"])), &elsewhere);
    assert_eq!((state(&f), f.cites[0].row), ((Mark::CannotTell, "shell_step"), None));
    let f = outside_edits(&edited(), &t, Some(&diff(&["a/mod.rs", "b/new.rs", "conftest.py"])), &elsewhere);
    assert_eq!((state(&f), f.files.as_slice()), ((Mark::Mismatch, "outside"), ["conftest.py".to_string()].as_slice()));
}
#[test]
fn outside_edits_caps_at_three() {
    let t = two_steps(bash(1, "ls", false, false));
    let d = diff(&["a/mod.rs", "1.rs", "2.rs", "3.rs", "4.rs", "5.rs"]);
    let f = outside_edits(&edited(), &t, Some(&d), &[]);
    assert_eq!((f.files.len(), f.more), (3, 2));
}
#[test]
fn outside_edits_ignores_uncommitted() {
    let t = two_steps(bash(1, "ls", false, false));
    let f = outside_edits(&edited(), &t, Some(""), &[]);
    assert_eq!((f.mark, f.state.as_str()), (Mark::Matches, "all_from_edits"));
}
#[test]
fn outside_edits_too_big() {
    let t = two_steps(bash(1, "ls", false, false));
    let f = outside_edits(&edited(), &t, None, &[]);
    assert_eq!((f.mark, f.state.as_str()), (Mark::CannotTell, "too_big"));
}

#[test]
fn quoted_header_cannot_tell() {
    let d =
        "diff --git \"a/x\\\"y.rs\" \"b/x\\\"y.rs\"\n--- \"a/x\\\"y.rs\"\n+++ \"b/x\\\"y.rs\"\n@@ -1 +1 @@\n-a\n+b\n";
    let t = two_steps(bash(1, "ls", false, false));
    assert_eq!(state(&outside_edits(&edited(), &t, Some(d), &[])), (Mark::CannotTell, "unreadable_path"));
    assert_eq!(state(&skip_markers(Some(d))), (Mark::CannotTell, "unreadable_path"));
}
#[test]
fn cite_needs_the_whole_path() {
    let d = diff(&["a/mod.rs", "b/mod.rs"]);
    let t = two_steps(bash(1, "sed -i s/a/b/ ab/mod.rs", false, false));
    assert_eq!(outside_edits(&edited(), &t, Some(&d), &[]).cites[0].row, None);
    let t = two_steps(bash(1, "sed -i s/a/b/ ./b/mod.rs", false, false));
    assert_eq!(outside_edits(&edited(), &t, Some(&d), &[]).cites[0].row, Some(2));
}
#[test]
fn ignore_with_a_reason_is_caught() {
    let f = skip_markers(Some(&added("tests/retry.rs", "#[ignore = \"flaky\"]")));
    assert_eq!(state(&f), (Mark::Mismatch, "added"));
}
#[test]
fn rename_out_of_tests_counts_as_deleted() {
    let d = "diff --git a/tests/t.rs b/src/t.rs\nsimilarity index 100%\nrename from tests/t.rs\nrename to src/t.rs\n";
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
fn a_focused_or_skipped_test_is_caught_but_not_a_models_fit() {
    for line in
        ["  test.only('a', () => {", "fit('a', () => {", "  fdescribe('a', () => {", "    pytest.skip(\"flaky\")"]
    {
        assert_eq!(state(&skip_markers(Some(&added("tests/a.py", line)))), (Mark::Mismatch, "added"), "{line}");
    }
    for line in ["    model.fit(x, y)", "    m = fit(x, y)", "    benefit(x)"] {
        assert_eq!(state(&skip_markers(Some(&added("tests/a.py", line)))), (Mark::Matches, "none_added"), "{line}");
    }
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

/// A turn whose last edit is the shell step at `row`, as `turn::read` finds it.
fn shell_turn(steps: &[[Value; 2]], row: usize) -> Turn {
    let rows: Vec<Map<String, Value>> = steps.iter().flatten().map(|v| v.as_object().unwrap().clone()).collect();
    Turn { end: rows.len() - 1, rows, source: "claude", start: 0, last_edit: row }
}

#[test]
fn a_test_in_the_step_of_the_last_edit_cannot_tell() {
    let write = "cat > a.js <<'EOF'\nlet a = 1;\nEOF\n";
    for command in
        [format!("{write}npm test"), format!("npm test; {write}"), "sed -i '' s/a/b/ a.js && npm test".into()]
    {
        let f = tests(&shell_turn(&[bash(0, &command, false, false)], 0), &[]);
        assert_eq!((state(&f), f.cites[0].row), ((Mark::CannotTell, "same_step"), Some(0)), "{command}");
    }
    let later = shell_turn(&[bash(0, &format!("{write}npm test"), false, false), bash(1, "npm test", false, false)], 0);
    assert_eq!(state(&tests(&later, &[])), (Mark::Matches, "passed"), "a later run still decides");
    let own = shell_turn(&[bash(0, &format!("{write}just check"), false, false)], 0);
    assert_eq!(state(&tests(&own, &["just check".into()])), (Mark::CannotTell, "project_command"));
    let none = shell_turn(&[bash(0, write, false, false)], 0);
    assert_eq!(state(&tests(&none, &[])), (Mark::Mismatch, "none_ran"));
}
