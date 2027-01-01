use super::claim::{claimed, every_failing, narrowed, verdict};
use super::*;
use crate::testkit::{self, FakeCore, Temp};

#[test]
fn tests_that_cant_start_say_why_and_what_to_do() {
    let cmd: Vec<String> = ["python3", "-m", "pytest", "-q"].map(String::from).into();
    let got = test_result(&cmd, 1, "/usr/bin/python3: No module named pytest\n");
    assert_eq!(got["text"], "Couldn't run the tests");
    let detail = got["detail"].as_str().unwrap();
    assert!(
        detail.starts_with("`python3 -m pytest -q` didn't start: /usr/bin/python3: No module named pytest"),
        "{detail}"
    );
    assert!(detail.ends_with("open Review again to run the tests again."), "{detail}");
}

#[test]
fn a_container_agents_unsaved_changes_show_their_diff() {
    let tmp = tempfile::tempdir().unwrap();
    let p = std::fs::canonicalize(tmp.path()).unwrap();
    sh(&p, &["init", "-q", "-b", "main"]);
    sh(&p, &["config", "user.name", "T"]);
    sh(&p, &["config", "user.email", "t@t"]);
    commit(&p, "é.txt", "one\n");
    let project = p.to_string_lossy().into_owned();
    let tm = Team { name: "t".into(), project, ..Team::default() };
    let r = Role { name: "dev".into(), checkout: "branch".into(), container: true, ..Role::default() };
    let clone = worktree::ensure(&tm, &r).unwrap();
    std::fs::write(format!("{clone}/é.txt"), "two\n").unwrap();
    let diff = Review::plain_diff(&clone, &["HEAD"]);
    assert!(diff.contains("diff --git a/é.txt b/é.txt") && diff.contains("+two"), "{diff}");
}

#[test]
fn container_work_tests_do_not_run() {
    let w = world("ct-at", false);
    let project = w.project.to_string_lossy().into_owned();
    let tm = Team { name: w.team.clone(), project, ..Team::default() };
    let r = Role { name: "box".into(), checkout: "branch".into(), container: true, ..Role::default() };
    let clone = worktree::ensure(&tm, &r).unwrap();
    let marker = w.project.join("RAN");
    let script = format!("{{\"scripts\":{{\"test\":\"touch {}\"}}}}", marker.display());
    std::fs::write(format!("{clone}/package.json"), script).unwrap();
    std::fs::create_dir(format!("{clone}/node_modules")).unwrap();
    let got = w.review.tests_check("t", &tm.project, &clone, "tip", None, &[], false, true);
    assert_eq!(got["state"], "none");
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert!(!marker.exists());
}

#[test]
fn a_copy_git_wont_read_is_left_in_place_by_archive() {
    let w = world("arch-at", false);
    let project = w.project.to_string_lossy().into_owned();
    let tm = Team { name: w.team.clone(), project: project.clone(), ..Team::default() };
    let r = Role { name: "box".into(), checkout: "branch".into(), container: true, ..Role::default() };
    let clone = worktree::ensure(&tm, &r).unwrap();
    // a valid branch name the brain won't read HEAD for, and work not committed yet
    sh(Path::new(&clone), &["checkout", "-q", "-b", "fix@2"]);
    std::fs::write(format!("{clone}/wip.txt"), "unsaved").unwrap();
    let branch = format!("assieme/{}/box", w.team);
    let tip = sh(&w.project, &["rev-parse", &branch]);
    let said = w.review.archive(&w.team, "box", [&project, &branch, &clone], &tip, None);
    assert_eq!(said.as_deref(), Some("Its copy has uncommitted changes, so it was left in place."));
    assert!(Path::new(&clone).join("wip.txt").is_file());
}

/// A saved container team with one role `box`, and its clone; `box` has a commit the project doesn't know.
fn container_world(team: &str) -> (World, String, String, String) {
    let w = world(team, false);
    let project = w.project.to_string_lossy().into_owned();
    let toml = format!(
        "name = {team:?}\nproject = {project:?}\n[[role]]\nname = \"box\"\nagent = \"claude\"\ncontainer = true\n"
    );
    std::fs::write(w.review.teams.join(team).join("team.toml"), toml).unwrap();
    std::fs::write(w.review.teams.join(team).join("box.md"), "Work.\n").unwrap();
    let tm = Team { name: team.into(), project, ..Team::default() };
    let r = Role { name: "box".into(), checkout: "branch".into(), container: true, ..Role::default() };
    let clone = worktree::ensure(&tm, &r).unwrap();
    let branch = format!("assieme/{team}/box");
    let tip = sh(&w.project, &["rev-parse", &branch]);
    sh(Path::new(&clone), &["config", "user.name", "t"]);
    sh(Path::new(&clone), &["config", "user.email", "t@t"]);
    commit(Path::new(&clone), "late.txt", "late\n");
    (w, clone, branch, tip)
}

#[test]
fn archive_fetches_a_clone_commit_made_after_the_last_sync() {
    let _env = lock(&testkit::ENV);
    let (w, clone, branch, tip) = container_world("arch-late");
    let project = w.project.to_string_lossy().into_owned();
    let head = sh(Path::new(&clone), &["rev-parse", "HEAD"]);
    let said = w.review.archive(&w.team, "box", [&project, &branch, &clone], &tip, None);
    assert!(said.as_deref().is_some_and(|s| s.contains("committed after you looked")), "{said:?}");
    let kept = sh(&w.project, &["for-each-ref", "--format=%(refname) %(objectname)", "refs/assieme/archive/"]);
    let prefix = format!("refs/assieme/archive/{}/box/", w.team);
    assert!(kept.lines().any(|l| l.starts_with(&prefix) && l.contains("-late ") && l.ends_with(&head)), "{kept}");
    assert!(!Path::new(&clone).exists());
}

#[test]
fn archive_keeps_a_clone_whose_commits_cannot_be_fetched() {
    let _env = lock(&testkit::ENV);
    let (w, clone, branch, tip) = container_world("arch-skip");
    let project = w.project.to_string_lossy().into_owned();
    sh(&w.project, &["branch", "-m", &branch, "elsewhere"]); // sync skips a role whose branch is gone
    let said = w.review.archive(&w.team, "box", [&project, &branch, &clone], &tip, None);
    assert_eq!(said.as_deref(), Some("Its copy has commits Assieme couldn't bring back, so it was left in place."));
    assert!(Path::new(&clone).is_dir());
}

#[test]
fn a_container_copys_archive_script_does_not_run() {
    let w = world("arch-sc", false);
    let project = w.project.to_string_lossy().into_owned();
    let tm = Team { name: w.team.clone(), project: project.clone(), ..Team::default() };
    let r = Role { name: "box".into(), checkout: "branch".into(), container: true, ..Role::default() };
    let clone = worktree::ensure(&tm, &r).unwrap();
    let marker = w.project.join("RAN");
    let line = format!("touch {}", marker.display());
    let state = w._tmp.0.join("state");
    let _env = lock(&crate::testkit::ENV);
    // SAFETY: every test that sets the variable holds testkit::ENV; the rest only read it
    unsafe { std::env::set_var("XDG_STATE_HOME", &state) };
    scripts::allow(&w.team, "archive", &line).unwrap();
    assert!(scripts::allowed(&w.team, "archive", &line), "the yes was not kept");
    let toml = format!("project = {:?}\n[scripts]\narchive = {line:?}\n", project);
    std::fs::write(w.review.teams.join(&w.team).join("team.toml"), toml).unwrap();
    w.review.archive_script(&project, &w.team, "box", &clone);
    assert!(!marker.exists());
}

#[test]
fn plain_python_tests_get_pytest_and_a_folder_without_tests_gets_none() {
    let d = std::env::temp_dir().join(format!("plain-pytest-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("tests")).unwrap();
    std::fs::write(d.join("calc.py"), "").unwrap();
    assert_eq!(test_command(&d), None);
    std::fs::write(d.join("tests/test_calc.py"), "").unwrap();
    assert_eq!(test_command(&d).unwrap().join(" "), "python3 -m pytest -q");
    std::fs::remove_file(d.join("tests/test_calc.py")).unwrap();
    std::fs::write(d.join("test_calc.py"), "").unwrap();
    assert_eq!(test_command(&d).unwrap().join(" "), "python3 -m pytest -q");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_missing_copy_has_no_status() {
    let d = tempfile::tempdir().unwrap();
    assert_eq!(status(&d.path().join("gone").to_string_lossy()), None);
    sh(d.path(), &["init", "-q"]);
    assert_eq!(status(&d.path().to_string_lossy()), Some(false));
    std::fs::write(d.path().join("a"), "x").unwrap();
    assert_eq!(status(&d.path().to_string_lossy()), Some(true));
    assert!(dirty(&d.path().to_string_lossy()));
}

#[test]
fn a_package_without_dependencies_needs_no_node_modules() {
    let d = tempfile::tempdir().unwrap();
    let write = |json: &str| std::fs::write(d.path().join("package.json"), json).unwrap();
    write(r#"{"scripts": {"test": "node --test test/*.test.js"}, "dependencies": {}}"#);
    assert_eq!(test_command(d.path()).unwrap().join(" "), "npm test --silent");
    let needs_install =
        [r#""dependencies": {"x": "1"}"#, r#""devDependencies": {"vitest": "3"}"#, r#""workspaces": ["a"]"#];
    for more in needs_install {
        write(&format!(r#"{{"scripts": {{"test": "node --test"}}, {more}}}"#));
        assert_eq!(test_command(d.path()), None, "{more}");
    }
}

#[test]
fn the_test_command_nearest_the_changed_files_runs() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    let write = |f: &str, text: &str| {
        std::fs::create_dir_all(p.join(f).parent().unwrap()).unwrap();
        std::fs::write(p.join(f), text).unwrap();
    };
    write("runtime/Cargo.toml", "[workspace]\n");
    write("runtime/crates/brain/replay/labelling.py", "");
    write("runtime/crates/brain/replay/test_labelling.py", "");
    write("runtime/crates/brain/src/a.rs", "");
    write("tools/justfile", "set shell := [\"sh\"]\ncheck: lint\n\techo ok\n");
    write("tools/x.sh", "");
    let near = |files: &[&str]| {
        let (runs, blocked) = nearest_test(p, &files.iter().map(|f| f.to_string()).collect::<Vec<_>>());
        let runs: Vec<(String, String)> =
            runs.into_iter().map(|(dir, cmd)| (dir.to_string_lossy().into_owned(), cmd.join(" "))).collect();
        (runs, blocked.iter().map(|b| b.to_string_lossy().into_owned()).collect::<Vec<_>>())
    };
    let run = |dir: &str, cmd: &str| (dir.to_string(), cmd.to_string());
    let pytest = run("runtime/crates/brain/replay", "python3 -m pytest -q");
    assert_eq!(near(&["runtime/crates/brain/replay/labelling.py"]), (vec![pytest.clone()], vec![]));
    let both = near(&["runtime/crates/brain/replay/labelling.py", "runtime/crates/brain/src/a.rs"]);
    assert_eq!(both, (vec![run("runtime", "cargo test"), pytest], vec![]), "each file's own command runs");
    assert_eq!(near(&["tools/x.sh"]), (vec![run("tools", "just check")], vec![]));
    assert_eq!(near(&["README.md", "../elsewhere/a.rs"]), (vec![], vec![]));
    write("justfile", "test := \"x\"\n");
    assert_eq!(near(&["README.md"]), (vec![], vec![]), "an assignment is not a recipe");
    write("justfile", "[unix]\ntest *args:\n\tcargo test\ncheck: test\n");
    assert_eq!(near(&["README.md"]), (vec![run("", "just test")], vec![]));
}

#[test]
fn a_folder_of_tests_runs_with_the_pytest_project_above_it() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    let write = |f: &str| {
        std::fs::create_dir_all(p.join(f).parent().unwrap()).unwrap();
        std::fs::write(p.join(f), "").unwrap();
    };
    let near = |files: &[&str]| {
        let (runs, _) = nearest_test(p, &files.iter().map(|f| f.to_string()).collect::<Vec<_>>());
        runs.into_iter().map(|(dir, cmd)| format!("{}: {}", dir.display(), cmd.join(" "))).collect::<Vec<_>>()
    };
    let changed = ["shelf.py", "tests/test_shelf.py", "tests/unit/test_one.py"];
    changed.iter().for_each(|f| write(f));
    assert_eq!(near(&changed), [": python3 -m pytest -q"], "one project, though no file says so");
    write("uv.lock");
    assert_eq!(near(&changed), [": uv run pytest -q"]);
    write("tools/tests/test_tool.py");
    write("tools/pytest.ini");
    assert_eq!(near(&["tools/tests/test_tool.py"]), ["tools: python3 -m pytest -q"], "the nearest project's");
    write("web/go.mod");
    write("web/tests/test_page.py");
    assert_eq!(near(&["web/tests/test_page.py"]), ["web/tests: python3 -m pytest -q"], "no other tool runs them");
}

#[test]
fn the_projects_own_test_recipe_runs_with_build_limits() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    let write = |f: &str, text: &str| {
        std::fs::create_dir_all(p.join(f).parent().unwrap()).unwrap();
        std::fs::write(p.join(f), text).unwrap();
    };
    write("runtime/Cargo.toml", "[workspace]\nmembers = [\"crates/*\"]\n");
    write("runtime/justfile", "[unix]\ntest: (_test \"\")\n\n_test packages:\n\tcargo nextest run\n");
    write("runtime/.config/nextest.toml", "[profile.light]\ntest-threads = 4\n");
    write("runtime/crates/brain/Cargo.toml", "[package]\nname = \"brain\"\n");
    let (runs, _) = nearest_test(p, &["runtime/crates/brain/src/a.rs".to_string()]);
    assert_eq!(runs, [(PathBuf::from("runtime"), vec!["just".to_string(), "test".to_string()])]);
    assert_eq!(test_command(&p.join("runtime")), Some(vec!["just".to_string(), "test".to_string()]));
    assert_eq!(run_limits(&p.join("runtime")), [("CARGO_BUILD_JOBS", "4"), ("NEXTEST_PROFILE", "light")]);
    assert_eq!(run_limits(&p.join("runtime/crates/brain")), [("CARGO_BUILD_JOBS", "4")]);
    // a Tauri crate checked out without its built frontend didn't run, it didn't fail
    let tauri = "error: proc macro panicked\n  = help: message: The `frontendDist` configuration is set to \
                 `\"../dist\"` but this path doesn't exist\nerror: could not compile `app`";
    let r = test_result(&["cargo".into(), "test".into()], 101, tauri);
    assert_eq!((r["state"].as_str(), r["text"].as_str()), (Some("none"), Some("Couldn't run the tests")));
}

#[test]
fn a_result_says_how_many_tests_were_skipped() {
    let cmd = ["pytest".to_string()];
    assert_eq!(test_result(&cmd, 0, "3 passed, 2 skipped in 0.1s\n")["skipped"], 2);
    assert_eq!(test_result(&cmd, 1, "1 failed, 2 passed, 1 skipped in 0.1s\n")["skipped"], 1);
    assert_eq!(test_result(&["go".into(), "test".into()], 0, "ok  \tpkg\t0.01s\n")["skipped"], Value::Null);
    let one = |out: &str| test_result(&cmd, 0, out);
    let two = |b: Value| {
        combine(vec![(PathBuf::from("a"), one("3 passed, 2 skipped in 0.1s\n")), (PathBuf::from("b"), b)], &[])
    };
    assert_eq!(two(one("1 passed, 1 skipped in 0.1s\n"))["skipped"], 3);
    assert_eq!(two(check("ok", "Tests pass", ""))["skipped"], Value::Null, "one of them is unknown");
    assert_eq!(
        two(test_result(&cmd, 1, "1 failed, 2 passed, 1 skipped in 0.1s\n"))["skipped"],
        3,
        "also when one fails"
    );
    let failed = test_result(&cmd, 1, "1 failed, 2 passed in 0.1s\n");
    let partly = combine(vec![(PathBuf::from("a"), failed)], &[PathBuf::from("web")]);
    assert_eq!((&partly["state"], &partly["skipped"]), (&json!("bad"), &Value::Null), "web's tests did not run");
}

/// Exit code 0 is no pass when no test ran. The state stays "ok", so a project without tests can still merge.
#[test]
fn a_run_without_a_test_does_not_say_that_tests_pass() {
    let run = |cmd: &str, out: &str| test_result(&[cmd.to_string(), "test".into()], 0, out);
    let empty = "test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n";
    let ignored = "test result: ok. 0 passed; 0 failed; 5 ignored; 0 measured; 0 filtered out\n";
    for (cmd, out, text) in [
        ("cargo", empty, "No test ran"),
        ("cargo", ignored, "All 5 tests were skipped"),
        ("just", ignored, "All 5 tests were skipped"),
        ("cargo", "test result: ok. 0 passed; 0 failed; 1 ignored\n", "The only test was skipped"),
        ("cargo", "     Summary [ 0.004s] 0 tests run: 0 passed, 3 skipped\n", "All 3 tests were skipped"),
        ("uv", "==== 5 skipped in 0.12s ====\n", "All 5 tests were skipped"),
        ("npm", " Test Files  1 skipped (1)\n      Tests  5 skipped (5)\n", "All 5 tests were skipped"),
        ("npm", "Test Suites: 1 skipped, 0 of 1 total\nTests:       5 skipped, 5 total\n", "All 5 tests were skipped"),
        // skipped while they ran, as Vitest 5.1.0 prints it: only the file passed
        ("npm", " Test Files  1 passed (1)\n      Tests  2 skipped (2)\n", "All 2 tests were skipped"),
        ("npm", "Test Suites: 1 passed, 1 total\nTests:       2 todo, 2 total\n", "No test ran"),
        ("npm", " Test Files  1 skipped (1)\n      Tests  no tests\n", "No test ran"),
        ("npm", "No test files found, exiting with code 0\n", "No test ran"),
        ("npm", "No tests found, exiting with code 0\n", "No test ran"),
        ("npx", "Running 2 tests using 1 worker\n\n  2 skipped\n", "All 2 tests were skipped"),
        ("node", "\u{2139} tests 0\n\u{2139} pass 0\n\u{2139} fail 0\n\u{2139} skipped 0\n", "No test ran"),
        ("node", "# tests 2\n# pass 0\n# fail 0\n# skipped 2\n", "All 2 tests were skipped"),
        ("bun", " 0 pass\n 3 skip\n 0 fail\nRan 3 tests across 1 file. [5.00ms]\n", "All 3 tests were skipped"),
        ("go", "?   \texample.com/a\t[no test files]\n", "No test ran"),
        ("go", "?   \texample.com/a\t[no test files]\nok  \texample.com/b\t0.5s [no tests to run]\n", "No test ran"),
        ("go", "ok  \texample.com/b\t(cached) [no tests to run]\n", "No test ran"),
        ("python3", "sssss\nRan 5 tests in 0.000s\n\nOK (skipped=5)\n", "All 5 tests were skipped"),
        ("make", "s\nRan 1 test in 0.000s\n\nOK (skipped=1)\n", "The only test was skipped"),
        ("python3", "Ran 0 tests in 0.000s\n\nOK\n", "No test ran"),
        ("make", "Ran 2 tests in 0.1s\n\nOK (skipped=2)\n==== 3 skipped in 0.1s ====\n", "All 5 tests were skipped"),
    ] {
        let r = run(cmd, out);
        assert_eq!((&r["state"], &r["text"], &r["none_ran"]), (&json!("ok"), &json!(text), &json!(true)), "{out}");
    }
    for (cmd, out, text) in [
        ("go", "ok  \texample.com/a\t0.5s\n?   \texample.com/b\t[no test files]\n", "Tests pass"),
        ("go", "ok  \texample.com/a\t0.5s\nok  \texample.com/b\t0.1s [no tests to run]\n", "Tests pass"),
        ("make", "all good\n", "Tests pass"),
        ("make", "40 checks ok, 0 failed\n", "Tests pass"),
        ("cargo", &format!("test result: ok. 3 passed; 0 failed\n{empty}"), "Tests pass, 3 of 3"),
        // the last count of a task runner is the doc tests' own
        ("just", &format!("test result: ok. 3 passed; 0 failed\n{empty}"), "Tests pass"),
        ("npm", "  4 passing (9ms)\nTests:       2 skipped, 2 total\n", "Tests pass"),
        ("uv", "==== 2 skipped, 1 xfailed in 0.1s ====\n", "Tests pass"),
        ("python3", "Ran 5 tests in 0.000s\n\nOK (skipped=4)\n", "Tests pass"),
        ("python3", "Ran 3 tests in 0.1s\n\nOK\n", "Tests pass"),
        ("make", "Ran 2 tests in 0.1s\n\nOK (skipped=2)\nRan 3 tests in 0.1s\n\nOK\n", "Tests pass"),
    ] {
        let r = run(cmd, out);
        assert_eq!((&r["text"], &r["none_ran"]), (&json!(text), &Value::Null), "{out}");
    }
    // Python 3.12 and later end with 5 when unittest finds no test
    let found_none = test_result(&["python3".to_string()], 5, "Ran 0 tests in 0.000s\n\nNO TESTS RAN\n");
    assert_eq!((&found_none["text"], &found_none["none_ran"]), (&json!("No test ran"), &json!(true)));
    let beside = "Ran 3 tests in 0.1s\n\nOK\nRan 0 tests in 0.000s\n\nNO TESTS RAN\n";
    assert_eq!(test_result(&["make".to_string()], 5, beside)["state"], "bad", "never a pass with an exit code of 5");
}

/// A test file that did not load has no test to count, and is a failure all the same.
#[test]
fn a_test_file_that_did_not_load_is_a_failure() {
    let load = "Error: spawn: command not found\n";
    for (rc, out, counts) in [
        (1, " Test Files  1 failed (1)\n      Tests  no tests\n", None),
        (1, " Test Files  1 failed (1)\n", None),
        (1, "Test Suites: 1 failed, 1 total\nTests:       0 total\n", None),
        (1, " Test Files  1 failed | 1 passed (2)\n      Tests  5 passed (5)\n", Some((5, 0))),
        // `| tee test.log` ends with 0 also then
        (0, " Test Files  1 failed | 1 passed (2)\n      Tests  2 passed (2)\n", Some((2, 0))),
        (0, " Test Files  1 failed (1)\n      Tests  no tests\n", None),
    ] {
        let got = test_result(&["npm".to_string(), "test".into()], rc, &format!("{load}{out}"));
        assert_eq!(
            (&got["state"], &got["text"], &got["none_ran"]),
            (&json!("bad"), &json!("Tests fail"), &Value::Null)
        );
        assert_eq!(got["passed"].as_i64().zip(got["failed"].as_i64()), counts, "files are not tests: {out}");
    }
    // `vitest run; missing-tool` ends with 127, but its tests ran
    let out = " Test Files  1 failed (1)\n      Tests  no tests\nsh: missing-tool: command not found\n";
    assert_eq!(test_result(&["npm".to_string(), "test".into()], 127, out)["text"], "Tests fail");
}

/// Beside a folder whose tests passed, one without a test is not named as passing.
#[test]
fn folders_without_a_test_are_not_said_to_pass() {
    let at = |dir: &str, out: &str| (PathBuf::from(dir), test_result(&["uv".to_string()], 0, out));
    let all = combine(vec![at("a", "2 skipped in 0.1s\n"), at("b", "3 skipped in 0.1s\n")], &[]);
    assert_eq!((&all["state"], &all["none_ran"]), (&json!("ok"), &json!(true)));
    assert_eq!((&all["text"], &all["skipped"]), (&json!("All 5 tests were skipped in a, b"), &json!(5)));
    let one = combine(vec![at("a", "2 skipped in 0.1s\n")], &[]);
    assert_eq!((&one["text"], &one["none_ran"]), (&json!("a: All 2 tests were skipped"), &json!(true)));
    let mixed = combine(vec![at("a", "3 passed in 0.1s\n"), at("b", "2 skipped in 0.1s\n")], &[]);
    assert_eq!((&mixed["text"], &mixed["none_ran"]), (&json!("Tests pass in a"), &Value::Null));
    assert_eq!(mixed["detail"], "No test ran in b.");
    let blocked = |r: Vec<(PathBuf, Value)>| combine(r, &["web".into()])["detail"].as_str().unwrap().to_string();
    let said = blocked(vec![at("a", "3 passed in 0.1s\n"), at("b", "2 skipped in 0.1s\n")]);
    assert!(said.starts_with("Tests pass in a. No test ran in b. web has a package.json"), "{said}");
    let said = blocked(vec![at("b", "2 skipped in 0.1s\n")]);
    assert!(said.starts_with("No test ran in b. web has a package.json"), "{said}");
}

/// A failure in one folder does not hide that another folder's tests did not end or did not run.
#[test]
fn a_failure_beside_tests_that_did_not_run_is_unfinished() {
    let cmd = ["pytest".to_string()];
    let failed = || (PathBuf::from("api"), test_result(&cmd, 1, "1 failed, 9 passed in 0.1s\n"));
    let beside = |web: Value| combine(vec![failed(), (PathBuf::from("web"), web)], &[]);
    let mut stopped = check("bad", "Tests took over 15 minutes, so they were stopped", "");
    stopped["unfinished"] = json!(true);
    stopped["none_failed"] = json!(true);
    let broken = || test_result(&cmd, 1, "SyntaxError: invalid syntax\n");
    let got = [
        beside(stopped.clone()),
        beside(check("none", "Couldn't run the tests", "")),
        combine(vec![failed()], &[PathBuf::from("web")]),
        beside(test_result(&cmd, 0, "3 passed in 0.1s\n")),
        combine(vec![(PathBuf::from("web"), stopped.clone()), failed()], &[]),
        combine(vec![(PathBuf::from("web"), broken()), failed()], &[]),
    ];
    assert!(got.iter().all(|v| v["text"] == "api: 1 of 10 tests fail"), "{got:?}");
    let unfinished = got.map(|v| v["unfinished"] == true);
    let cases = "stopped, not started, blocked, passed, stopped first, failed without a count first";
    assert_eq!(unfinished, [true, true, true, false, true, false], "{cases}");

    // a run that failed without a count is a failure too, also after one that was stopped
    let web = |v: Value| (PathBuf::from("web"), v);
    let api = || (PathBuf::from("api"), broken());
    for got in [
        combine(vec![api(), web(stopped.clone())], &[]),
        combine(vec![web(stopped.clone()), api()], &[]),
        combine(vec![api()], &["web".into()]),
    ] {
        assert_eq!((&got["text"], &got["unfinished"]), (&json!("api: Tests fail"), &json!(true)), "{got}");
        assert_eq!(got["none_failed"], Value::Null, "{got}");
    }
    for got in [combine(vec![web(stopped.clone())], &["api".into()]), combine(vec![web(stopped.clone())], &[])] {
        assert_eq!((&got["unfinished"], &got["none_failed"]), (&json!(true), &json!(true)), "{got}");
    }

    // `| tee log` ends with 0 also after a failure: that pass is never said in place of a worse result
    let piped = || (PathBuf::from("api"), test_result(&cmd, 0, "1 failed, 9 passed in 0.1s\n"));
    for (v, state, text) in [
        (broken(), "bad", "web: Tests fail"),
        (stopped, "bad", "web: Tests took over 15 minutes, so they were stopped"),
        (check("none", "Couldn't run the tests", ""), "none", "Couldn't run the tests in web"),
    ] {
        for got in [combine(vec![piped(), web(v.clone())], &[]), combine(vec![web(v.clone()), piped()], &[])] {
            assert_eq!((&got["state"], &got["text"]), (&json!(state), &json!(text)), "{got}");
        }
    }
    assert_eq!(combine(vec![piped()], &["web".into()])["state"], "none");
}

/// Of two folders' results and a folder that could not run, the worst decides the state, in either order.
#[test]
fn a_combined_result_is_as_bad_as_its_worst() {
    let run = |rc, out: &str| test_result(&["pytest".to_string()], rc, out);
    let mut stopped = check("bad", "Tests took over 15 minutes, so they were stopped", "");
    stopped["unfinished"] = json!(true);
    stopped["none_failed"] = json!(true);
    let results = [
        ("passed", 0, run(0, "3 passed in 0.1s\n")),
        ("passed with a failed count", 0, run(0, "1 failed, 9 passed in 0.1s\n")),
        ("no test ran", 0, run(0, "2 skipped in 0.1s\n")),
        ("could not start", 1, run(127, "pytest: command not found\n")),
        ("failed", 2, run(1, "1 failed, 9 passed in 0.1s\n")),
        ("failed without a count", 2, run(1, "SyntaxError: invalid syntax\n")),
        ("stopped", 2, stopped),
    ];
    let states = ["ok", "none", "bad"];
    for (a, a_rank, api) in &results {
        assert_eq!(api["state"], states[*a_rank], "{a}");
        for (b, b_rank, web) in &results {
            for blocked in [vec![], vec![PathBuf::from("lib")]] {
                let worst = *a_rank.max(b_rank).max(&blocked.len());
                let got = combine(vec![("api".into(), api.clone()), ("web".into(), web.clone())], &blocked);
                assert_eq!(got["state"], states[worst], "{a}, {b}, blocked {blocked:?}: {got}");
            }
        }
    }
}

/// A pass whose output counted a failed test keeps its counts beside the other folders.
#[test]
fn a_pass_with_a_failed_count_keeps_its_counts() {
    let at = |dir: &str, out: &str| (PathBuf::from(dir), test_result(&["pytest".to_string()], 0, out));
    let api = || at("api", "1 failed, 9 passed in 0.1s\n");
    for (out, said) in [("3 passed in 0.1s\n", "Tests pass in web. "), ("2 skipped in 0.1s\n", "")] {
        let web = || at("web", out);
        for results in [vec![api(), web()], vec![web(), api()]] {
            let got = combine(results.clone(), &[]);
            assert_eq!(
                (&got["state"], &got["text"], &got["failed"]),
                (&json!("ok"), &json!("api: Tests pass, 9 of 10"), &json!(1))
            );
            let got = combine(results, &["lib".into()]);
            let detail = got["detail"].as_str().unwrap();
            assert_eq!(got["state"], "none");
            assert!(detail.starts_with(&format!("{said}api: Tests pass, 9 of 10. ")), "{detail}");
        }
    }
}

#[test]
fn each_changed_package_is_tested_or_named() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    let write = |f: &str, text: &str| {
        std::fs::create_dir_all(p.join(f).parent().unwrap()).unwrap();
        std::fs::write(p.join(f), text).unwrap();
    };
    write("Cargo.toml", "[package]\nname = \"top\"\n");
    write("app/package.json", r#"{"scripts": {"test": "vitest run"}}"#);
    std::fs::create_dir_all(p.join("app/node_modules")).unwrap();
    write("app/src-tauri/Cargo.toml", "[package]\nname = \"app\"\n");
    write("web/package.json", r#"{"scripts": {"test": "vitest run"}, "devDependencies": {"vitest": "3"}}"#);
    let files = |f: &[&str]| f.iter().map(|f| f.to_string()).collect::<Vec<_>>();
    let (runs, blocked) = nearest_test(p, &files(&["app/src/x.tsx", "app/src-tauri/src/lib.rs"]));
    let dirs: Vec<&Path> = runs.iter().map(|(d, _)| d.as_path()).collect();
    assert_eq!(dirs, [Path::new("app"), Path::new("app/src-tauri")]);
    assert!(blocked.is_empty());
    // web's tests can't run without node_modules: the top folder's cargo test doesn't stand in for them
    let (runs, blocked) = nearest_test(p, &files(&["web/src/y.ts"]));
    assert!(runs.is_empty());
    assert_eq!(blocked, [PathBuf::from("web")]);
    let ok = |text: &str| check("ok", text, "");
    let both = combine(
        vec![(PathBuf::from("app"), ok("Tests pass, 3 of 3")), ("app/src-tauri".into(), ok("Tests pass"))],
        &[],
    );
    assert_eq!(both["text"], "Tests pass in app, app/src-tauri");
    let failed = combine(
        vec![(PathBuf::from("app"), ok("Tests pass")), ("app/src-tauri".into(), check("bad", "1 of 4 tests fail", ""))],
        &[],
    );
    assert_eq!(
        (failed["state"].as_str(), failed["text"].as_str()),
        (Some("bad"), Some("app/src-tauri: 1 of 4 tests fail"))
    );
    let could_not = check("none", "Couldn't run the tests", "");
    let top = combine(vec![(PathBuf::new(), could_not.clone()), ("app".into(), ok("Tests pass"))], &[]);
    assert_eq!(top["text"], "Couldn't run the tests in the top folder");
    let below = combine(vec![(PathBuf::from("app"), could_not)], &[]);
    assert_eq!(below["text"], "Couldn't run the tests in app");
    let top =
        combine(vec![(PathBuf::new(), check("bad", "1 of 4 tests fail", "")), ("app".into(), ok("Tests pass"))], &[]);
    assert_eq!(top["text"], "Top folder: 1 of 4 tests fail");
    let partly = combine(vec![(PathBuf::new(), ok("Tests pass"))], &[PathBuf::from("web")]);
    assert_eq!((partly["state"].as_str(), partly["text"].as_str()), (Some("none"), Some("Couldn't run the tests")));
    assert!(partly["detail"].as_str().unwrap().starts_with("Tests pass in the top folder. web has a package.json"));
    assert_eq!(combine(vec![(PathBuf::new(), ok("Tests pass"))], &[])["text"], "Tests pass");
}

fn sh(dir: &Path, args: &[&str]) -> String {
    let o = Command::new("git").arg("-C").arg(dir).args(args).output().unwrap();
    assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

fn commit(dir: &Path, file: &str, text: &str) {
    std::fs::write(dir.join(file), text).unwrap();
    sh(dir, &["add", file]);
    sh(dir, &["commit", "-q", "-m", file]);
}

/// A project with a team `team` whose agent `dev` has a worktree and a branch, and a core with `dev` live or not.
struct World {
    _tmp: Temp,
    core: FakeCore,
    review: Review,
    project: PathBuf,
    dev: PathBuf,
    team: String,
}

fn world(team: &str, live: bool) -> World {
    world_as(team, if live { Some("idle") } else { None })
}

/// `state`: the agent's terminal is live and in that state, or there is none.
fn world_as(team: &str, state: Option<&str>) -> World {
    world_with(team, state, true)
}

/// A world whose core has no `terminal.list` answer (it replies "no method"): the core "does not answer".
fn world_core_down(team: &str) -> World {
    world_with(team, None, false)
}

fn world_with(team: &str, state: Option<&str>, lists: bool) -> World {
    let tmp = Temp::new();
    let (project, teams, sock) = (tmp.git_repo("proj"), tmp.0.join("teams"), tmp.0.join("core.sock"));
    std::fs::create_dir_all(teams.join(team)).unwrap();
    std::fs::write(teams.join(team).join("team.toml"), format!("project = {:?}\n", project.display())).unwrap();
    let dev = project.join(".assieme/worktrees/dev");
    sh(&project, &["worktree", "add", "-q", "-b", &format!("assieme/{team}/dev"), dev.to_str().unwrap()]);
    let labels = json!({TEAM: team, ROLE: "dev"});
    let rows = match state {
        Some(s) => json!([{"address": "t1", "labels": labels, "cwd": dev, "state": "live", "status": {"state": s}}]),
        None => json!([]),
    };
    let mut answers = std::collections::HashMap::from([("terminal.kill", json!(null))]);
    if lists {
        answers.insert("terminal.list", json!({"terminals": rows}));
    }
    let core = FakeCore::start(&sock, answers);
    sh(&project, &["config", "user.name", "t"]);
    sh(&project, &["config", "user.email", "t@t"]);
    let mut review = Review::new(Runtime::new("t", Some(sock)), teams);
    review.log = Some(tmp.0.join("actions.jsonl"));
    review.team_tests = tmp.0.join("team-tests.json");
    World { _tmp: tmp, core, review, project, dev, team: team.into() }
}

impl World {
    fn tip(&self) -> String {
        sh(&self.project, &["rev-parse", &format!("refs/heads/assieme/{}/dev", self.team)])
    }
    fn main(&self) -> String {
        sh(&self.project, &["rev-parse", "refs/heads/main"])
    }
    fn merge(&self) -> Result<Value, ReviewError> {
        self.merge_with(&[])
    }
    fn merge_with(&self, edits: &[String]) -> Result<Value, ReviewError> {
        if self.review.stored_tests(self.project.to_str().unwrap(), &self.tip()).is_none() {
            self.tested("dev", "good");
        }
        self.review.merged(&self.team, "dev", &self.tip(), false, edits)
    }
    /// The tests of `role`'s last commit ended in `state`, as it merges now.
    fn tested(&self, role: &str, state: &str) {
        let (project, branch) = (self.project.display().to_string(), format!("assieme/{}/{role}", self.team));
        let tip = tip(&project, &branch);
        let on = self.review.combined(&project, &branch, "main", &tip);
        lock(&self.review.state).tests.insert((project, tip), json!({"state": state, "on": on}));
    }
    fn branch_exists(&self) -> bool {
        has_branch(self.project.to_str().unwrap(), &format!("assieme/{}/dev", self.team))
    }
}

/// A path in a terminal's output opens only when it is a file inside the agent's copy or the project.
#[test]
fn a_terminals_paths_stay_inside_the_copy_and_the_project() {
    let w = world("t1", true);
    std::fs::create_dir(w.dev.join("src")).unwrap();
    std::fs::write(w.dev.join("src/a b.ts"), "a\n").unwrap();
    std::fs::write(w.project.join("only-main.txt"), "m").unwrap();
    let outside = w.project.parent().unwrap().join("secret.txt");
    std::fs::write(&outside, "s").unwrap();
    std::os::unix::fs::symlink(&outside, w.dev.join("link.txt")).unwrap();
    let (inside, outside) = (w.dev.join("src/a b.ts"), outside.display().to_string());
    let paths = [
        ("src/a b.ts", true),
        (inside.to_str().unwrap(), true),
        ("../../../only-main.txt", true),
        ("src", false),
        ("src/missing.ts", false),
        ("link.txt", false),
        (outside.as_str(), false),
        ("../../../../secret.txt", false),
        ("/dev/null", false),
        ("", false),
    ];
    let named: Vec<String> = paths.iter().map(|(p, _)| p.to_string()).collect();
    let want: Vec<bool> = paths.iter().map(|(_, ok)| *ok).collect();
    assert_eq!(w.review.has_files("t1", &named).unwrap()["found"], json!(want));
    let refused = w.review.open_file("t1", &outside, Some(1)).unwrap_err();
    assert!(refused.message.contains("isn't a file in this agent's copy"), "{}", refused.message);
    assert!(w.review.has_files("t9", &named).is_err(), "a terminal that isn't a team's");
}

/// The app asks every 3 seconds: while no ref moves, one git call answers; a new commit or a merged branch shows.
#[test]
fn waiting_reuses_its_answer_until_a_ref_moves() {
    let w = world("t1", false);
    let calls = || GIT_CALLS.with(|c| c.replace(0));
    commit(&w.dev, "a.txt", "a\n");
    let first = w.review.waiting();
    assert_eq!((first.len(), &first[0]["ahead"]), (1, &json!(1)));
    assert_eq!(
        (&first[0]["files"], &first[0]["tests"]),
        (&json!(["a.txt"]), &Value::Null),
        "files for the merge order"
    );
    calls();
    assert_eq!(w.review.waiting(), first);
    assert_eq!(calls(), 1);
    commit(&w.dev, "b.txt", "b\n");
    assert_eq!(w.review.waiting()[0]["ahead"], 2);
    w.tested("dev", "ok");
    let tested = w.review.waiting()[0]["tests"].clone();
    assert_eq!((&tested["state"], &tested["on"]), (&json!("ok"), &json!(w.tip())), "the commit the run was on");
    sh(&w.project, &["merge", "-q", "--ff-only", &format!("assieme/{}/dev", w.team)]);
    assert_eq!(w.review.waiting(), Vec::<Value>::new());
}

/// The team's card and the agent list say what a result is still worth, without more git calls while nothing moves.
#[test]
fn a_waiting_row_says_when_its_result_no_longer_holds() {
    let w = world("t1", false);
    let calls = || GIT_CALLS.with(|c| c.replace(0));
    let two = w.project.join(".assieme/worktrees/two");
    sh(&w.project, &["worktree", "add", "-q", "-b", "assieme/t1/two", two.to_str().unwrap()]);
    commit(&w.dev, "a.txt", "a\n");
    commit(&two, "b.txt", "b\n");
    w.tested("dev", "ok");
    w.tested("two", "ok");
    let row = |role: &str| w.review.waiting().iter().find(|r| r["role"] == role).unwrap()["tests"].clone();
    assert_eq!((&row("dev")["tested"], &row("two")["tested"]), (&json!("together"), &json!("together")));
    calls();
    w.review.waiting();
    assert_eq!(calls(), 1, "a row that did not change adds no git call");
    // the same commit tested again, on something else
    let key = (w.project.display().to_string(), sh(&two, &["rev-parse", "HEAD"]));
    lock(&w.review.state).tests.insert(key, json!({"state": "ok", "on": w.tip(), "none_ran": true}));
    assert_eq!((&row("two")["tested"], &row("two")["none_ran"]), (&json!("earlier"), &json!(true)));
    w.tested("two", "ok");
    sh(&w.project, &["merge", "-q", "--ff-only", "assieme/t1/dev"]);
    assert_eq!(row("two")["tested"], "earlier", "the first merge made the second result old");
    let mut stopped = check("bad", "Tests took over 15 minutes, so they were stopped", "");
    stopped["unfinished"] = json!(true);
    let key = (w.project.display().to_string(), sh(&two, &["rev-parse", "HEAD"]));
    lock(&w.review.state).tests.insert(key, stopped);
    assert_eq!(row("two")["unfinished"], true);
}

/// The board says of a pass what the team's card says, by the same judgement, and asks git no more for it.
#[test]
fn a_board_card_says_when_its_result_no_longer_holds() {
    let w = world("t1", false);
    let calls = || GIT_CALLS.with(|c| c.replace(0));
    let two = w.project.join(".assieme/worktrees/two");
    sh(&w.project, &["worktree", "add", "-q", "-b", "assieme/t1/two", two.to_str().unwrap()]);
    commit(&w.dev, "a.txt", "a\n");
    commit(&two, "b.txt", "b\n");
    let card = || w.review.card("t1", "two").unwrap()["tests"].clone();
    calls();
    card();
    let untested = calls();
    w.tested("two", "ok");
    let key = (w.project.display().to_string(), sh(&two, &["rev-parse", "HEAD"]));
    let set = |k: &str, v: Value| lock(&w.review.state).tests.get_mut(&key).unwrap()[k] = v;
    set("text", json!("Tests pass, 9 of 9"));
    let holds = json!({"state": "ok", "text": "Tests pass, 9 of 9"});
    w.review.waiting();
    calls();
    assert_eq!(card(), holds);
    assert_eq!(calls(), untested, "the row's judgement is the card's: no git call more");
    set("passed", json!(2));
    set("failed", json!(0));
    assert_eq!(card(), json!({"state": "ok", "text": "Tests pass, 9 of 9", "passed": 2, "failed": 0}));
    sh(&w.project, &["merge", "-q", "--ff-only", "assieme/t1/dev"]);
    assert_eq!(card(), json!({"state": "none", "text": "Tests passed earlier"}));
    calls();
    card();
    assert_eq!(calls(), untested, "and it keeps its own for the row");
    set("state", json!("bad"));
    set("text", json!("1 of 9 tests fail"));
    assert_eq!(card(), json!({"state": "bad", "text": "1 of 9 tests fail"}), "a failure keeps its row");
}

/// With edits saved for the team, the person's folder decides what the merge goes on top of: only that is asked again.
#[test]
fn a_waiting_row_follows_the_saved_edits() {
    let w = saved_world("saved-row");
    let calls = || GIT_CALLS.with(|c| c.replace(0));
    w.tested("dev", "ok");
    let row = || w.review.waiting()[0]["tests"]["tested"].clone();
    assert_eq!(row(), "together");
    calls();
    w.review.plan(w.project.to_str().unwrap(), "main", &w.tip()).unwrap();
    let plan = calls();
    assert_eq!(row(), "together");
    assert_eq!(calls(), 1 + plan, "only what tells whether the saved edits moved");
    let card = || w.review.card(&w.team, "dev").unwrap()["tests"]["state"].clone();
    assert_eq!(card(), "ok");
    let tested = calls();
    lock(&w.review.state).tests.clear();
    assert_eq!(card(), "none");
    assert_eq!(tested, calls() + plan, "a card adds no more than a row");
}

/// No test command in the project: the Review asks once per team, and the chosen command then runs (§15).
#[test]
fn a_teams_chosen_test_command_runs_in_place_of_none() {
    let w = world("t1", false);
    commit(&w.dev, "a.txt", "a\n");
    let (project, dev, tip) = (w.project.display().to_string(), w.dev.display().to_string(), w.tip());
    let none = w.review.tests_check("t1", &project, &dev, &tip, None, &["a.txt".into()], false, true);
    assert_eq!((&none["state"], &none["ask"]), (&json!("none"), &json!(true)));
    assert!(w.review.set_test_command("t1", "npm test | tail").is_err(), "a pipe needs a shell");
    w.review.set_test_command("t1", "true").unwrap();
    assert_eq!(w.review.test_command("t1").unwrap()["set"]["argv"], json!(["true"]));
    let first = w.review.tests_check("t1", &project, &dev, &tip, None, &["a.txt".into()], false, true);
    assert_eq!(first["state"], "running", "the stored could-not-run result went with the new command");
    assert!(first.get("at").is_none(), "a run that goes on has not ended: {first}");
    let at = std::time::Instant::now();
    while w.review.stored_tests(&project, &tip).is_some_and(|t| t["state"] == "running") {
        assert!(at.elapsed() < Duration::from_secs(30), "the run never ended");
        std::thread::sleep(Duration::from_millis(20));
    }
    let done = w.review.stored_tests(&project, &tip).unwrap();
    assert_eq!((&done["state"], &done["command"]), (&json!("ok"), &json!("true")));
    let shown = w.review.get("t1", "dev", false, false).unwrap()["checks"][0].clone();
    let at = shown["at"].as_str().unwrap_or_default().as_bytes();
    assert!(at.len() == 5 && at[2] == b':', "when the run ended, as HH:MM: {shown}");
    let refused = w.review.run_agent_tests("t1", "dev", "", "", &["rm".into(), "-rf".into(), "x".into()]);
    assert!(refused.is_err(), "Run the tests now runs only a test command");
}

/// The stored result of the run that just started, once it ends.
fn finished(w: &World, project: &str, tip: &str) -> Value {
    let at = std::time::Instant::now();
    while w.review.stored_tests(project, tip).is_some_and(|t| t["state"] == "running") {
        assert!(at.elapsed() < Duration::from_secs(30), "the run never ended");
        std::thread::sleep(Duration::from_millis(20));
    }
    w.review.stored_tests(project, tip).unwrap()
}

/// Assieme's own test run takes its turn with the agents' full tests and builds, and says that it waits.
#[test]
fn a_review_test_run_waits_for_its_turn() {
    let w = world("t1", false);
    commit(&w.dev, "justfile", "check:\n    sleep 2\n");
    let (project, tip) = (w.project.display().to_string(), w.tip());
    let other = crate::queue::turn(|| {});
    let started = w.review.run_agent_tests("t1", "dev", "just check", "", &[]).unwrap();
    let at = std::time::Instant::now();
    while w.review.stored_tests(&project, &tip).unwrap()["text"] != "Waiting to run the tests…" {
        assert!(at.elapsed() < Duration::from_secs(30), "it did not wait");
        std::thread::sleep(Duration::from_millis(20));
    }
    drop(other);
    while w.review.stored_tests(&project, &tip).unwrap()["text"] == "Waiting to run the tests…" {
        assert!(at.elapsed() < Duration::from_secs(30), "it still says that it waits");
        std::thread::sleep(Duration::from_millis(20));
    }
    let runs = w.review.stored_tests(&project, &tip).unwrap();
    assert_eq!((&runs["state"], &runs["text"]), (&json!("running"), &started["text"]), "it runs now: {runs}");
    assert_eq!(finished(&w, &project, &tip)["state"], "ok");
}

/// A session names the command as text; the app sends its folder and words. Only a plain test command runs, or the
/// one the person chose for the team, whatever it is called.
#[test]
fn a_session_runs_tests_by_command_text() {
    let w = world("t1", false);
    std::fs::create_dir(w.dev.join("sub")).unwrap();
    commit(&w.dev, "sub/justfile", "check:\n    true\n");
    let (project, tip) = (w.project.display().to_string(), w.tip());
    let got = w.review.run_agent_tests("t1", "dev", "cd sub && just check", "", &[]).unwrap();
    assert_eq!((&got["state"], &got["command"]), (&json!("running"), &json!("cd sub && just check")));
    let done = finished(&w, &project, &tip);
    assert_eq!((&done["state"], &done["command"]), (&json!("ok"), &json!("cd sub && just check")), "{done}");
    let refusal = "Assieme runs only a plain test command, without pipes, redirects or variables.";
    for command in ["npm test | tail", ""] {
        let e = w.review.run_agent_tests("t1", "dev", command, "", &[]).unwrap_err();
        assert_eq!(e.message, refusal, "{command:?}");
    }
    let app = w.review.run_agent_tests("t1", "dev", "", "sub", &["just".into(), "check".into()]).unwrap();
    assert_eq!(app["command"], "cd sub && just check");
    finished(&w, &project, &tip);
    let unknown = w.review.run_agent_tests("t1", "dev", "make verify", "", &[]).unwrap_err();
    assert_eq!(
        unknown.message,
        "Assieme runs only a test command it knows, such as npm test or cargo test, or the team's own test command. \
         Set it first with review.set_test_command.",
        "not a test command"
    );
    w.review.set_test_command("t1", "make verify").unwrap();
    let chosen = w.review.run_agent_tests("t1", "dev", "make verify", "", &[]).unwrap();
    assert_eq!((&chosen["state"], &chosen["command"]), (&json!("running"), &json!("make verify")));
    finished(&w, &project, &tip);
}

/// A failed run stays the result Merge reads: another command's pass is shown beside it, and only the failed command
/// or the team's own replaces it. One run of a commit at a time.
#[test]
fn a_narrower_pass_does_not_hide_a_failed_run() {
    let w = world("narrow", false);
    std::fs::create_dir(w.project.join("sub")).unwrap();
    commit(&w.project, "sub/justfile", "check:\n    true\n");
    sh(&w.dev, &["merge", "-q", "main"]);
    commit(&w.dev, "Makefile", "test:\n\t@echo broken; test -f ../../../fixed\n");
    let (project, tip) = (w.project.display().to_string(), w.tip());
    let checks = |retest: bool| w.review.get("narrow", "dev", retest, true).unwrap()["checks"].clone();
    assert_eq!(checks(false)[0]["state"], "running");
    assert_eq!(finished(&w, &project, &tip)["state"], "bad");

    let key = (project.clone(), tip.clone());
    lock(&w.review.state).tests.get_mut(&key).unwrap()["at"] = json!("00:61"); // no run ends then
    w.review.run_agent_tests("narrow", "dev", "cd sub && just check", "", &[]).unwrap();
    finished(&w, &project, &tip);
    let shown = checks(false);
    assert_eq!(shown[0]["at"], "00:61", "the kept run keeps its own time: {shown}");
    assert!(shown[1]["at"].as_str().is_some_and(|at| at != "00:61"), "and the other has its own: {shown}");
    assert_eq!((&shown[0]["id"], &shown[0]["state"]), (&json!("tests"), &json!("bad")), "{shown}");
    assert_eq!(shown[0]["detail"].as_str().unwrap().lines().next(), Some("broken"), "{shown}");
    assert_eq!((&shown[1]["state"], &shown[1]["text"]), (&json!("ok"), &json!("cd sub && just check: Tests pass")));
    let refused = w.review.merged("narrow", "dev", &tip, false, &[]).unwrap_err();
    assert_eq!(refused.message, "The tests have not passed on this branch.");

    let running = check("running", "Running the tests…", "");
    let failed = lock(&w.review.state).tests.insert((project.clone(), tip.clone()), running).unwrap();
    let busy = w.review.run_agent_tests("narrow", "dev", "cd sub && just check", "", &[]).unwrap_err();
    assert!(busy.message.starts_with("Assieme is already running the tests on this commit."), "{}", busy.message);
    lock(&w.review.state).tests.insert((project.clone(), tip.clone()), failed);

    std::fs::write(w.project.join("fixed"), "").unwrap();
    w.review.run_agent_tests("narrow", "dev", "make test", "", &[]).unwrap();
    let done = finished(&w, &project, &tip);
    assert_eq!(done["state"], "ok", "the command that failed passes now: {done}");
    assert!(checks(false).as_array().unwrap().iter().all(|c| c["id"] != "extra-tests"));
}

/// The command names its folder already.
#[test]
fn a_narrower_run_that_could_not_start_names_its_folder_once() {
    let w = world("once", false);
    commit(&w.dev, "a.txt", "a\n");
    let mut stored = check("bad", "Tests fail", "");
    stored["extra"] = combine(vec![(PathBuf::from("sub"), check("none", "Couldn't run the tests", ""))], &[]);
    stored["extra"]["command"] = json!("cd sub && just check");
    lock(&w.review.state).tests.insert((w.project.display().to_string(), w.tip()), stored);
    let shown = w.review.get("once", "dev", false, false).unwrap()["checks"].clone();
    assert_eq!(shown[1]["text"], "cd sub && just check: Couldn't run the tests", "{shown}");
}

/// A narrower command's pass before the team's full command ran is shown, but Merge still waits for the full run, which
/// starts when Review opens. A narrower run that fails keeps the merge back, whatever ran before it.
#[test]
fn a_narrower_pass_is_not_the_commits_result() {
    let w = world("early", false);
    std::fs::create_dir(w.project.join("sub")).unwrap();
    commit(&w.project, "sub/justfile", "check:\n    test ! -e ../../../../sub-broken\n");
    sh(&w.dev, &["merge", "-q", "main"]);
    commit(&w.dev, "Makefile", "test:\n\t@true\n");
    let (project, tip) = (w.project.display().to_string(), w.tip());
    let narrow = || {
        w.review.run_agent_tests("early", "dev", "cd sub && just check", "", &[]).unwrap();
        finished(&w, &project, &tip)
    };
    let refused = || w.review.merged("early", "dev", &tip, false, &[]).unwrap_err().message;
    narrow();
    let not_yet = "The tests have not run on this commit yet. Open Review to run them, then merge.";
    assert_eq!(refused(), not_yet);
    let shown = |start: bool| w.review.get("early", "dev", false, start).unwrap()["checks"].clone();
    let passed = json!("cd sub && just check: Tests pass");
    let closed = shown(false);
    assert_eq!((&closed[0]["text"], &closed[1]["text"]), (&json!("Not tested yet"), &passed), "{closed}");
    let opened = shown(true);
    assert_eq!((&opened[0]["state"], &opened[1]["text"]), (&json!("running"), &passed), "{opened}");
    assert_eq!(finished(&w, &project, &tip)["command"], "make test");
    let done = shown(true);
    assert_eq!((&done[0]["state"], &done[1]["text"]), (&json!("ok"), &passed), "{done}");

    std::fs::write(w.project.join("sub-broken"), "").unwrap();
    assert_eq!(narrow()["state"], "bad");
    assert_eq!(refused(), "The tests have not passed on this branch.");
    std::fs::remove_file(w.project.join("sub-broken")).unwrap();
    narrow();
    assert_eq!(refused(), not_yet, "the narrower command passing again says nothing of the full one");
}

#[test]
fn container_work_is_never_tested_on_the_mac() {
    let (w, _clone, _branch, tip) = container_world("ct-run");
    let project = w.project.display().to_string();
    let from_session = w.review.run_agent_tests("ct-run", "box", "npm test", "", &[]).unwrap_err();
    assert_eq!(from_session.message, tests_run::CONTAINER_TESTS);
    let from_app = w.review.run_agent_tests("ct-run", "box", "", "", &["npm".into(), "test".into()]).unwrap_err();
    assert_eq!(from_app.message, tests_run::CONTAINER_TESTS);
    assert!(w.review.stored_tests(&project, &tip).is_none(), "no run started");
}

/// A merge that cannot go through is refused with a sentence, and leaves main, the branch and the folder as they were.
#[test]
fn refuses_what_would_hurt() {
    // (name, how the world is made unsafe, what the refusal says)
    type Setup = fn(&World);
    let cases: [(&str, Setup, &str); 5] = [
        (
            "conflict",
            |w| {
                commit(&w.dev, "README", "dev\n");
                commit(&w.project, "README", "main\n");
            },
            "conflicts with main in README",
        ),
        (
            "dirty",
            |w| {
                commit(&w.dev, "a", "a\n");
                std::fs::write(w.dev.join("loose"), "x").unwrap();
            },
            "uncommitted changes",
        ),
        (
            "local",
            |w| {
                commit(&w.dev, "README", "dev\n");
                std::fs::write(w.project.join("README"), "mine\n").unwrap();
            },
            "This merge changes README, which has uncommitted edits in your folder.",
        ),
        ("nothing", |_| {}, "nothing new to merge"),
        (
            "busy",
            |w| {
                commit(&w.dev, "a", "a\n");
                std::fs::write(w.project.join(".git/MERGE_HEAD"), w.main()).unwrap();
            },
            "in the middle of a merge",
        ),
    ];
    for (name, unsafe_, says) in cases {
        let w = world(&format!("refuse-{name}"), false);
        unsafe_(&w);
        let (main, tip) = (w.main(), w.tip());
        let e = w.merge().unwrap_err();
        assert!(e.message.contains(says), "{name}: {}", e.message);
        let head = sh(&w.project, &["rev-parse", "HEAD"]);
        assert_eq!((w.main(), w.tip(), head), (main.clone(), tip, main), "{name}: main moved");
        assert!(w.branch_exists() && w.dev.is_dir(), "{name}: the agent's copy went");
        let marker = w.project.join(".git/MERGE_HEAD");
        assert_eq!(marker.exists(), name == "busy", "{name}: a half-done merge was left");
    }
}

/// Every file of the project folder outside .git and .assieme, its index and its HEAD, byte for byte.
fn folder_bytes(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = vec![];
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            let name = e.file_name();
            if d == dir && (name == ".git" || name == ".assieme") {
                continue;
            }
            if p.is_dir() { todo.push(p) } else { out.push((p.clone(), std::fs::read(&p).unwrap())) }
        }
    }
    for f in [".git/index", ".git/HEAD"] {
        out.push((dir.join(f), std::fs::read(dir.join(f)).unwrap_or_default()));
    }
    out.sort();
    out
}

/// The person's folder with edits saved for a team (a changed file, a new one and a deleted one) and `dev`'s work on
/// top of them, on the same line of README.
fn saved_world(team: &str) -> World {
    let w = world(team, false);
    std::fs::write(w.project.join(".git/info/exclude"), ".assieme/\n").unwrap();
    commit(&w.project, "gone", "old\n");
    commit(&w.project, "README", "base\n");
    std::fs::write(w.project.join("README"), "mine\n").unwrap();
    std::fs::write(w.project.join("new"), "new\n").unwrap();
    std::fs::remove_file(w.project.join("gone")).unwrap();
    crate::setup::folder_save(w.project.to_str().unwrap()).unwrap();
    sh(&w.dev, &["reset", "-q", "--hard", "assieme/start"]); // as worktree::ensure starts the agent's copy
    commit(&w.dev, "README", "mine, then dev\n");
    w
}

fn check_of(w: &World, id: &str) -> Option<Value> {
    let got = w.review.get(&w.team, "dev", false, false).unwrap();
    got["checks"].as_array().unwrap().iter().find(|c| c["id"] == id).cloned()
}

/// A reviewer still reading is said last, and never holds the merge.
#[test]
fn a_reviewer_still_reading_is_a_check_and_never_holds_a_merge() {
    let w = world("reading", false);
    commit(&w.dev, "work.txt", "done\n");
    assert_eq!(got(&w)["reading"], Value::Null);
    assert_eq!(check_of(&w, "reviewer"), None, "nobody reads it");
    w.review.set_reading(Box::new(|team, role| (team == "reading" && role == "dev").then(|| "reviewer".to_string())));
    let now = got(&w);
    assert_eq!(now["reading"], "reviewer");
    let said = json!({"id": "reviewer", "state": "running", "text": "reviewer is still reading", "detail": ""});
    assert_eq!(now["checks"].as_array().unwrap().last(), Some(&said));
    w.merge().unwrap();
}

/// Edits saved for a team and unchanged since are committed by the merge (owner, 22 Dec); an edit made since is the
/// person's to commit, and the refusal names that one alone.
#[test]
fn a_merge_waits_only_for_edits_made_since_the_team_started() {
    let w = saved_world("since");
    std::fs::write(w.project.join("a.py"), "mine as well\n").unwrap();
    sh(&w.project, &["add", "a.py"]);
    let e = w.merge().unwrap_err();
    assert!(e.message.starts_with("Your project folder has uncommitted edits in a.py."), "{}", e.message);
    assert_eq!(w.review.folder_edits(&w.team, "dev").unwrap()["files"], json!(["a.py"]));
    sh(&w.project, &["rm", "-q", "-f", "a.py"]);
    std::fs::write(w.project.join("README"), "mine, changed since\n").unwrap();
    let e = w.merge().unwrap_err();
    assert!(e.message.starts_with("This merge changes README, which has uncommitted edits"), "{}", e.message);
    // another version is staged: committing the saved one would lose it
    sh(&w.project, &["add", "README"]);
    std::fs::write(w.project.join("README"), "mine\n").unwrap();
    let (before, e) = (sh(&w.project, &["status", "--porcelain"]), w.merge().unwrap_err());
    assert_eq!(
        e.message,
        "`README` has a staged version that differs from the file. Commit or unstage it, then merge again."
    );
    assert_eq!(sh(&w.project, &["status", "--porcelain"]), before, "a refusal changes nothing");
}

#[test]
fn a_merge_commits_the_saved_edits_first_and_undo_takes_that_back() {
    let w = saved_world("first");
    let read = |f: &str| std::fs::read_to_string(w.project.join(f)).unwrap_or_default();
    let edits = || sh(&w.project, &["status", "--porcelain"]);
    let (main, before) = (w.main(), edits());
    assert_eq!(check_of(&w, "conflicts").unwrap()["state"], "ok");
    let said = check_of(&w, "saved-edits").unwrap();
    assert_eq!(said["text"], "Merging first commits the edits you saved for this team in README, gone and new");
    assert_eq!(w.review.get(&w.team, "dev", false, false).unwrap()["uncommitted"], json!([]));
    assert_eq!((w.main(), edits()), (main.clone(), before.clone()), "looking changes nothing");

    // a merge that a hook stops leaves the edits uncommitted
    let hook = w.project.join(".git/hooks/pre-merge-commit");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
    std::fs::set_permissions(&hook, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    assert!(w.merge().unwrap_err().message.starts_with("Couldn't merge"));
    assert_eq!((w.main(), edits(), read("README")), (main.clone(), before.clone(), "mine\n".into()));
    std::fs::remove_file(&hook).unwrap();

    let done = w.merge().unwrap();
    assert_eq!((edits(), read("README"), read("new")), ("".into(), "mine, then dev\n".into(), "new\n".into()));
    let logged = std::fs::read_to_string(w.review.log.as_ref().unwrap()).unwrap();
    assert!(logged.contains("Your saved edits in README, gone and new were committed first."), "{logged}");
    w.review.undone(done["undo"].as_str().unwrap()).unwrap();
    assert_eq!((w.main(), edits(), read("README")), (main, before, "mine\n".into()));
    assert_eq!((read("new"), w.project.join("gone").exists()), ("new\n".into(), false));
    w.merge().unwrap(); // and it merges again
}

/// The person committed the saved files, or another file, on their own: the same lines changed by the agent since are
/// not a conflict.
#[test]
fn a_persons_own_commit_of_the_saved_files_does_not_conflict() {
    let w = saved_world("own-commit");
    commit(&w.project, "other", "theirs\n"); // the saved edits stay uncommitted, on a later version
    let done = w.merge().unwrap();
    assert_eq!(sh(&w.project, &["show", "main:README"]), "mine, then dev");
    assert_eq!(
        (sh(&w.project, &["show", "main:other"]), sh(&w.project, &["status", "--porcelain"])),
        ("theirs".into(), "".into())
    );
    w.review.undone(done["undo"].as_str().unwrap()).unwrap();

    sh(&w.project, &["add", "-A"]);
    sh(&w.project, &["commit", "-q", "-m", "my own"]);
    let main = w.main();
    assert_eq!((check_of(&w, "conflicts").unwrap()["state"].clone(), check_of(&w, "saved-edits")), (json!("ok"), None));
    let done = w.merge().unwrap();
    assert_eq!(sh(&w.project, &["show", "main:README"]), "mine, then dev");
    w.review.undone(done["undo"].as_str().unwrap()).unwrap();
    assert_eq!((w.main(), sh(&w.project, &["status", "--porcelain"])), (main, "".into()));
    // a later version of their own on the same line is a real conflict
    commit(&w.project, "README", "mine, another way\n");
    assert_eq!(check_of(&w, "conflicts").unwrap()["state"], "bad");
    assert!(w.merge().unwrap_err().message.starts_with("This conflicts with main in README"));
}

/// Assieme starts the merge in the agent's copy; the agent edits, adds and commits, and the work merges. The files
/// saved for the team go with it.
#[test]
fn an_agent_resolves_a_conflict_without_running_git_merge() {
    let plain = world("resolve", true);
    commit(&plain.dev, "README", "dev\n");
    let saved = saved_world("resolve-saved");
    for w in [&plain, &saved] {
        if w.team == "resolve-saved" {
            sh(&w.project, &["checkout", "-q", "--", "."]);
            sh(&w.project, &["clean", "-qfd"]);
        }
        commit(&w.project, "README", "another way\n");
        assert_eq!(check_of(w, "conflicts").unwrap()["state"], "bad", "{}", w.team);
        let (main, tip) = (w.main(), w.tip());
        // its request can't be sent: the copy goes back to what it was
        assert!(w.review.resolve(&w.team, "dev", false).is_err());
        assert_eq!((sh(&w.dev, &["status", "--porcelain"]), w.tip()), ("".into(), tip));
        w.review.start_resolving(&w.team, "dev", false).unwrap();
        assert!(std::fs::read_to_string(w.dev.join("README")).unwrap().contains("<<<<<<<"));
        assert!(
            !w.review.start_resolving(&w.team, "dev", false).unwrap().started,
            "asked again, it starts no second merge"
        );
        std::fs::write(w.dev.join("README"), "both\n").unwrap();
        sh(&w.dev, &["add", "README"]);
        sh(&w.dev, &["commit", "-q", "--no-edit"]);
        assert_eq!((check_of(w, "conflicts").unwrap()["state"].clone(), w.main()), (json!("ok"), main));
        w.merge().unwrap();
        assert_eq!(sh(&w.project, &["show", "main:README"]), "both", "{}", w.team);
    }
}

/// A stopped agent starts again in its copy with the merge Assieme began there: the copy isn't clean, and that is the work.
#[test]
fn a_stopped_agent_starts_again_to_resolve_a_conflict() {
    let _env = lock(&testkit::ENV);
    let (w, _starter) = removal_world("resolve-stopped");
    w.core.answer("terminal.list", json!({"terminals": []}));
    commit(&w.dev, "README", "dev\n");
    commit(&w.project, "README", "another way\n");
    w.review.resolve(&w.team, "dev", false).unwrap();
    assert_eq!(w.core.calls("terminal.run").len(), 1);
    assert!(std::fs::read_to_string(w.dev.join("README")).unwrap().contains("<<<<<<<"), "the merge is still there");
}

#[test]
fn a_conflict_is_not_started_over_work_in_progress() {
    let (busy, dirty) = (world_as("resolve-busy", Some("working")), world("resolve-dirty", true));
    for (w, says) in [(&busy, "still working"), (&dirty, "uncommitted changes")] {
        commit(&w.dev, "README", "dev\n");
        let e = w.review.resolve(&w.team, "dev", false).unwrap_err();
        assert!(e.message.contains("no longer conflicts"), "{}", e.message);
        commit(&w.project, "README", "another way\n");
        std::fs::write(w.dev.join("wip"), "unsaved").unwrap();
        let e = w.review.resolve(&w.team, "dev", false).unwrap_err();
        assert!(e.message.contains(says), "{}", e.message);
        assert_eq!(sh(&w.dev, &["status", "--porcelain"]), "?? wip");
    }
}

/// A saved file the person changed again and committed is a later version, not a conflict, when the agent left it alone.
#[test]
fn a_later_version_of_a_saved_file_is_not_a_conflict() {
    let w = saved_world("later");
    sh(&w.dev, &["reset", "-q", "--hard", "assieme/start"]);
    commit(&w.dev, "a.py", "dev\n");
    std::fs::write(w.project.join("README"), "mine, finished\n").unwrap();
    sh(&w.project, &["add", "-A"]);
    sh(&w.project, &["commit", "-q", "-m", "my own"]);
    assert_eq!(check_of(&w, "conflicts").unwrap()["state"], "ok");
    w.merge().unwrap();
    assert_eq!(sh(&w.project, &["show", "main:README"]), "mine, finished");
    assert_eq!(sh(&w.project, &["show", "main:a.py"]), "dev");
}

/// The commit of the saved files is worked out before the last checks: one the person made meanwhile is not dropped.
#[test]
fn a_commit_made_during_the_checks_is_not_left_behind() {
    let w = saved_world("moved");
    let project = w.project.to_str().unwrap();
    let onto = joined(project, "main", &format!("assieme/{}/dev", w.team), &[]).unwrap().commit;
    commit(&w.project, "other", "theirs\n");
    let main = w.main();
    assert!(take_in(project, "main", &onto).unwrap_err().contains("has a new commit"));
    assert_eq!((w.main(), sh(&w.project, &["show", "main:other"])), (main, "theirs".into()));
}

/// A folder with no commits whose person then makes the first one: it follows the version saved for the team.
#[test]
fn work_merges_into_a_first_commit_the_person_made() {
    let w = world("firstown", false);
    std::fs::write(w.project.join(".git/info/exclude"), ".assieme/\n").unwrap();
    sh(&w.project, &["update-ref", "-d", "HEAD"]);
    sh(&w.project, &["rm", "-r", "-q", "--cached", "--ignore-unmatch", "."]);
    std::fs::write(w.project.join("README"), "one\ntwo\nthree\nfour\nfive\n").unwrap();
    std::fs::write(w.project.join("draft"), "draft\n").unwrap();
    crate::setup::folder_save(w.project.to_str().unwrap()).unwrap();
    sh(&w.dev, &["reset", "-q", "--hard", "assieme/start"]);
    commit(&w.dev, "README", "one, dev\ntwo\nthree\nfour\nfive\n");
    // the person changes another line and leaves the draft out of their commit
    commit(&w.project, "README", "one\ntwo\nthree\nfour\nfive, mine\n");
    let main = w.main();
    assert_eq!(check_of(&w, "conflicts").unwrap()["text"], "No conflicts with main");
    let done = w.merge().unwrap();
    assert_eq!((&done["base"], &done["problem"]), (&json!("main"), &Value::Null), "{done}");
    assert_eq!(sh(&w.project, &["show", "main:README"]), "one, dev\ntwo\nthree\nfour\nfive, mine");
    assert_eq!(sh(&w.project, &["status", "--porcelain"]), "?? draft", "what they left out stays out");
    w.review.undone(done["undo"].as_str().unwrap()).unwrap();
    assert_eq!(w.main(), main);
    commit(&w.project, "README", "one, mine\ntwo\nthree\nfour\nfive\n");
    assert_eq!(check_of(&w, "conflicts").unwrap()["text"], "Conflicts with main in README");
    assert_eq!(w.review.conflict_view(&w.team, "dev").unwrap()["files"], json!(["README"]));
}

/// A pull request goes into the branch the work started from. When origin lacks it, it is pushed up to the commit the
/// agent's branch already holds, never a later one.
#[test]
fn a_pull_request_pushes_the_starting_branch_when_origin_lacks_it() {
    let w = world("pr", false);
    let origin = w._tmp.0.join("origin.git");
    sh(&w.project, &["init", "-q", "--bare", origin.to_str().unwrap()]);
    sh(&w.project, &["remote", "add", "origin", origin.to_str().unwrap()]);
    sh(&w.project, &["push", "-q", "origin", "main"]);
    sh(&w.project, &["checkout", "-q", "-b", "feature"]);
    commit(&w.project, "mine", "mine\n");
    let at = sh(&w.project, &["rev-parse", "HEAD"]);
    let project = w.project.to_string_lossy().into_owned();
    let tm = Team { name: w.team.clone(), project, ..Team::default() };
    let role = Role { name: "two".into(), checkout: "branch".into(), ..Role::default() };
    let two = worktree::ensure(&tm, &role).unwrap();
    commit(Path::new(&two), "b", "b\n");
    commit(&w.project, "later", "not for others yet\n");
    let branch = format!("assieme/{}/two", w.team);
    // gh answers by how it is signed in on this Mac; what reached origin does not depend on it
    let sent = || {
        let _ = w.review.pull_request(&w.team, "two", &tip(w.project.to_str().unwrap(), &branch), false);
        let logged = std::fs::read_to_string(w.review.log.as_ref().unwrap()).unwrap();
        serde_json::from_str::<Value>(logged.lines().last().unwrap()).unwrap()["reason"].clone()
    };
    assert_eq!(sent(), format!("Pushed feature and assieme/{}/two to origin.", w.team));
    assert_eq!(sh(&origin, &["rev-parse", "feature"]), at);
    assert_eq!(sh(&origin, &["show", &format!("assieme/{}/two:b", w.team)]), "b");
    assert_eq!(sent(), format!("Pushed assieme/{}/two to origin.", w.team), "feature is there now");
    assert_eq!(sh(&origin, &["rev-parse", "feature"]), at);

    // a commit made since the person looked is not published
    let seen = tip(w.project.to_str().unwrap(), &branch);
    commit(Path::new(&two), "unseen", "not reviewed\n");
    let e = w.review.pull_request(&w.team, "two", &seen, false).unwrap_err();
    assert_eq!(e.message, "two added commits since you looked. Look again first.");
    assert!(w.review.pull_request(&w.team, "two", "", false).is_err(), "an assistant says which commit it showed");
    assert_eq!(sh(&origin, &["rev-parse", &branch]), seen);
}

/// The agent's branch starts from edits the person saved for the team but never committed: they are published only once
/// the person has agreed to it.
#[test]
fn a_pull_request_with_the_persons_saved_edits_asks_first() {
    let w = saved_world("pr-saved");
    let origin = w._tmp.0.join("origin.git");
    sh(&w.project, &["init", "-q", "--bare", origin.to_str().unwrap()]);
    sh(&w.project, &["remote", "add", "origin", origin.to_str().unwrap()]);
    sh(&w.project, &["push", "-q", "origin", "main"]);
    let saved = json!(["README", "gone", "new"]);
    assert_eq!(w.review.get(&w.team, "dev", false, false).unwrap()["saved"], saved);
    let there = || sh(&origin, &["for-each-ref", "--format=%(refname:short)"]);
    let seen = sh(&w.dev, &["rev-parse", "HEAD"]);
    let e = w.review.pull_request(&w.team, "dev", &seen, false).unwrap_err();
    assert!(e.message.contains("README, gone and new"), "{}", e.message);
    assert_eq!(there(), "main", "nothing was pushed");
    let _ = w.review.pull_request(&w.team, "dev", &seen, true);
    assert!(there().contains("/dev"), "{}", there());
}

/// A file git ignores can hold passwords: none is published, ticked or not, also one taken out again since, and
/// whatever the agent's own .gitignore says. One the base already has is ordinary work.
#[test]
fn a_pull_request_with_a_file_git_ignores_is_not_pushed() {
    let w = world("pr-ignored", false);
    let origin = w._tmp.0.join("origin.git");
    sh(&w.project, &["init", "-q", "--bare", origin.to_str().unwrap()]);
    sh(&w.project, &["remote", "add", "origin", origin.to_str().unwrap()]);
    commit(&w.project, "old.log", "kept in git\n");
    sh(&w.dev, &["merge", "-q", "main"]);
    std::fs::write(w.project.join(".git/info/exclude"), ".assieme/\n.env\nkeys/\n*.log\n").unwrap();
    let send = || w.review.pull_request(&w.team, "dev", &w.tip(), true).err().map(|e| e.message);
    let there = || sh(&origin, &["for-each-ref", "--format=%(refname:short)"]);
    std::fs::write(w.dev.join(".gitignore"), "!.env\n").unwrap();
    commit(&w.dev, ".env", "KEY=dev\n");
    sh(&w.dev, &["rm", "-q", ".env"]);
    commit(&w.dev, "a.py", "dev\n");
    let says = "`dev` committed `.env`, which git ignores in your project folder. Ask `dev` to take it out of its commits, \
                then open the pull request again.";
    assert_eq!((send().as_deref(), there()), (Some(says), String::new()));

    std::fs::create_dir(w.dev.join("keys")).unwrap();
    std::fs::write(w.dev.join("keys/a"), "SECRET\n").unwrap();
    sh(&w.dev, &["add", "-f", "keys/a"]);
    sh(&w.dev, &["commit", "-q", "-m", "keys"]);
    let e = send().unwrap();
    assert!(e.contains("`.env` and `keys/a`, which git ignores") && e.contains("take them out"), "{e}");
    assert_eq!(there(), "");

    sh(&w.dev, &["reset", "-q", "--hard", "main"]);
    commit(&w.dev, "old.log", "dev\n");
    let _ = send(); // gh answers by how it is signed in on this Mac
    assert!(there().contains("/dev"), "{}", there());
}

/// A folder with no commit of its own: the work shows against the first version Assieme saved, also after a second
/// save, and the merge puts that version on the person's branch first. An edit made since still keeps it back.
#[test]
fn work_in_a_folder_without_commits_is_shown_and_merged() {
    let w = world("mine", false);
    let project = w.project.to_str().unwrap();
    std::fs::write(w.project.join(".git/info/exclude"), ".assieme/\n").unwrap();
    sh(&w.project, &["update-ref", "-d", "HEAD"]);
    sh(&w.project, &["rm", "-r", "-q", "--cached", "--ignore-unmatch", "."]);
    std::fs::write(w.project.join("README"), "mine\n").unwrap();
    crate::setup::folder_save(project).unwrap();
    sh(&w.dev, &["reset", "-q", "--hard", "assieme/start"]); // as worktree::ensure starts the agent's copy
    commit(&w.dev, "a.py", "dev\n");
    std::fs::write(w.project.join("later.txt"), "saved for a second team\n").unwrap();
    crate::setup::folder_save(project).unwrap();

    let waiting = w.review.waiting();
    assert_eq!((waiting.len(), &waiting[0]["ahead"], &waiting[0]["files"]), (1, &json!(1), &json!(["a.py"])));
    assert_eq!(w.review.get(&w.team, "dev", false, false).unwrap()["base"], "main");

    std::fs::write(w.project.join("a.py"), "mine as well\n").unwrap();
    let e = w.merge().unwrap_err();
    assert!(e.message.starts_with("This merge changes a.py, which has uncommitted edits"), "{}", e.message);
    assert_eq!(std::fs::read_to_string(w.project.join("a.py")).unwrap(), "mine as well\n");
    std::fs::remove_file(w.project.join("a.py")).unwrap();

    let done = w.merge().unwrap();
    assert_eq!((&done["base"], &done["problem"]), (&json!("main"), &Value::Null), "{done}");
    let read = |f: &str| std::fs::read_to_string(w.project.join(f)).unwrap();
    assert_eq!((read("README"), read("a.py")), ("mine\n".into(), "dev\n".into()));
    assert_eq!(read("later.txt"), "saved for a second team\n");
    assert_eq!(sh(&w.project, &["status", "--porcelain"]), "");
}

/// Review focus 2: with the person's own edits in the project folder a merge is refused, forced or not, names the
/// files, and leaves the folder byte for byte as it was; nothing is stashed. Once the edits are gone it goes through.
#[test]
fn a_merge_never_touches_the_project_folder() {
    let w = world("mine", false);
    std::fs::write(w.project.join(".git/info/exclude"), ".assieme/\n").unwrap(); // as worktree::ensure does
    commit(&w.project, "config.py", "base\n");
    sh(&w.dev, &["merge", "-q", "main"]);
    commit(&w.dev, "README", "dev\n");
    commit(&w.dev, "config.py", "dev\n");
    commit(&w.dev, "new.py", "dev\n");
    std::fs::write(w.project.join("README"), "mine\n").unwrap();
    std::fs::write(w.project.join("config.py"), "mine too\n").unwrap();
    std::fs::write(w.project.join("new.py"), "untracked, mine\n").unwrap();
    std::fs::write(w.project.join("scratch.txt"), "an untracked file the merge doesn't write\n").unwrap();
    let (before, main) = (folder_bytes(&w.project), w.main());
    for force in [false, true] {
        w.tested("dev", "good");
        let e = w.review.merged(&w.team, "dev", &w.tip(), force, &[]).unwrap_err();
        assert_eq!(
            e.message,
            "This merge changes README, config.py and new.py, which have uncommitted edits in your folder. Merge from \
             the review to commit those edits first.",
            "force {force}"
        );
        assert_eq!(folder_bytes(&w.project), before, "force {force}: the folder changed");
        assert_eq!(w.main(), main);
        assert_eq!(sh(&w.project, &["stash", "list"]), "", "nothing was stashed");
        assert!(w.branch_exists() && w.dev.is_dir());
    }
    let watched = w.review.folder_edits(&w.team, "dev").unwrap();
    assert_eq!(watched["files"], json!(["README", "config.py", "new.py"]), "scratch.txt is not the merge's");
    assert_eq!(w.review.get(&w.team, "dev", false, false).unwrap()["uncommitted"], watched["files"]);

    // edits only elsewhere still keep the merge back, in other words
    sh(&w.project, &["checkout", "-q", "--", "README", "config.py"]);
    std::fs::remove_file(w.project.join("new.py")).unwrap();
    commit(&w.project, "other.txt", "x\n");
    w.tested("dev", "good");
    std::fs::write(w.project.join("other.txt"), "edited\n").unwrap();
    let e = w.merge().unwrap_err();
    assert!(
        e.message.starts_with("Your project folder has uncommitted edits in other.txt. Merge from"),
        "{}",
        e.message
    );
    sh(&w.project, &["checkout", "-q", "--", "other.txt"]);
    assert_eq!(w.review.folder_edits(&w.team, "dev").unwrap()["files"], json!([]));
    let done = w.merge().unwrap();
    assert_eq!(done["problem"], Value::Null, "{done}");
    assert_eq!(
        std::fs::read_to_string(w.project.join("scratch.txt")).unwrap(),
        "an untracked file the merge doesn't write\n"
    );
    let until: jiff::Timestamp = done["undo_until"].as_str().unwrap().parse().unwrap();
    let left = (until - jiff::Timestamp::now()).as_secs();
    assert!((24 * 3600 - 60..=24 * 3600).contains(&left), "undo until a day from now: {left} s");
}

/// VS Code without its `code` command still opens a file at its line: the command inside the app is used.
#[test]
fn an_editor_is_found_in_its_app_when_its_command_is_not_on_the_path() {
    let d = tempfile::tempdir().unwrap();
    let none = |_: &str| None;
    assert_eq!(editor(&[d.path().into()], &none), None);
    let code = d.path().join(EDITORS[1].1);
    std::fs::create_dir_all(code.parent().unwrap()).unwrap();
    std::fs::write(&code, "").unwrap();
    assert_eq!(editor(&["/none".into(), d.path().into()], &none), Some(("code", code)));
    let zed = |e: &str| (e == "zed").then(|| PathBuf::from("/bin/zed"));
    assert_eq!(editor(&[d.path().into()], &zed), Some(("zed", "/bin/zed".into())), "the person's own command first");
}

/// The views show the conflicts, another agent's overlap and the copy's unsaved changes.
#[test]
fn shows_the_three_views() {
    let w = world("views", false);
    commit(&w.dev, "README", "dev\n");
    commit(&w.project, "README", "main\n");
    std::fs::write(w.dev.join("loose"), "x\n").unwrap();
    commit(&w.dev, "a", "a\n");
    sh(&w.dev, &["mv", "a", "ça.txt"]);
    let c = w.review.conflict_view("views", "dev").unwrap();
    assert_eq!(c["files"], json!(["README"]));
    assert!(c["diff"].as_str().unwrap().contains("<<<<<<<"), "{c}");
    let u = w.review.unsaved_view("views", "dev").unwrap();
    assert_eq!(u["files"], json!(["ça.txt", "loose"]), "a rename's old path is not a file");
    assert!(u["diff"].as_str().unwrap().contains("+++ b/loose\n@@ -0,0 +1 @@\n+x"), "a new file's lines show: {u}");
    assert!(sh(&w.dev, &["status", "--porcelain"]).contains("?? loose"), "the copy stays as it is");
    assert!(w.review.compare_view("views", "dev", "nobody").is_err());
    commit(&w.dev, "é.txt", "dev\n");
    commit(&w.project, "é.txt", "main\n");
    let c = w.review.conflict_view("views", "dev").unwrap();
    assert_eq!(c["files"], json!(["README", "é.txt"]));
    assert_eq!(c["diff"].as_str().unwrap().matches("<<<<<<<").count(), 2, "{c}");
}

/// A git that hangs (a slow hook, a prompt) is stopped, so the merge lock is let go.
#[test]
fn a_hanging_git_does_not_hold_the_merge_lock() {
    use std::os::unix::fs::PermissionsExt;
    let w = world("hang", false);
    std::fs::write(w.project.join(".git/info/exclude"), ".assieme/\n").unwrap(); // as worktree::ensure does
    commit(&w.dev, "a", "a\n");
    let hooks = tempfile::tempdir().unwrap();
    let hook = hooks.path().join("pre-merge-commit");
    std::fs::write(&hook, "#!/bin/sh\nsleep 30 & sleep 30\n").unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    sh(&w.project, &["config", "core.hooksPath", &hooks.path().to_string_lossy()]);
    let main = w.main();
    GIT_LIMIT.with(|l| l.set(Some(Duration::from_secs(2))));
    let start = std::time::Instant::now();
    let e = w.merge().unwrap_err();
    GIT_LIMIT.with(|l| l.set(None));
    assert!(start.elapsed() < Duration::from_secs(10), "{:?} {}", start.elapsed(), e.message);
    assert!(w.review.get(&w.team, "dev", false, false).is_ok());
    assert_eq!(w.main(), main, "the killed merge moved the base branch");
    assert!(!w.project.join(".git/MERGE_HEAD").exists(), "a killed merge left MERGE_HEAD");
    assert_eq!(sh(&w.project, &["status", "--porcelain"]), "", "a killed merge left files staged");
}

/// A merge stopped in a slow `post-merge` hook was already made: it counts as merged, with its Undo.
#[test]
fn a_merge_killed_in_post_merge_still_counts_as_merged() {
    use std::os::unix::fs::PermissionsExt;
    let w = world("post", false);
    std::fs::write(w.project.join(".git/info/exclude"), ".assieme/\n").unwrap(); // as worktree::ensure does
    commit(&w.dev, "a", "a\n");
    let hooks = tempfile::tempdir().unwrap();
    let hook = hooks.path().join("post-merge");
    std::fs::write(&hook, "#!/bin/sh\nsleep 30 & sleep 30\n").unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    sh(&w.project, &["config", "core.hooksPath", &hooks.path().to_string_lossy()]);
    let main = w.main();
    GIT_LIMIT.with(|l| l.set(Some(Duration::from_secs(2))));
    let done = w.merge();
    GIT_LIMIT.with(|l| l.set(None));
    let done = done.unwrap();
    assert_ne!(w.main(), main, "the base branch did not move");
    let uid = done["undo"].as_str().unwrap();
    assert!(lock(&w.review.state).undos.contains_key(uid), "no Undo record");
    let logged = std::fs::read_to_string(w.review.log.as_ref().unwrap()).unwrap();
    assert!(logged.lines().any(|l| l.contains(uid) && l.contains("\"restore\"")), "the row carries `restore`");
    assert!(!w.project.join(".git/MERGE_HEAD").exists(), "the stopped merge left MERGE_HEAD");
    assert_eq!(sh(&w.project, &["status", "--porcelain"]), "", "the stopped merge left changes");
}

/// A commit added after the person looked is never merged unseen.
#[test]
fn refuses_a_tip_it_was_not_shown() {
    let w = world("stale", false);
    commit(&w.dev, "a", "a\n");
    let seen = w.tip();
    commit(&w.dev, "b", "b\n");
    let e = w.review.merged(&w.team, "dev", &seen, false, &[]).unwrap_err();
    assert!(e.message.contains("added commits since you looked"));
    assert_eq!(sh(&w.project, &["rev-list", "--count", "main"]), "1");
}

/// A merge without the tip review.get showed says what it needs, not that commits were added.
#[test]
fn a_merge_without_a_tip_asks_for_it() {
    let w = world("no-tip", false);
    commit(&w.dev, "a", "a\n");
    let e = w.review.merged(&w.team, "dev", "", false, &[]).unwrap_err();
    assert_eq!(e.message, "Pass tip: the commit review.get shows for dev.");
}

/// Merge, then undo: main is back where it was, and the agent's branch and folder with its work.
#[test]
fn merges_and_undoes_with_main_checked_out_or_not() {
    for detached in [false, true] {
        let w = world(&format!("undo-{detached}"), true);
        commit(&w.dev, "a.txt", "a\n");
        let (before, tip) = (w.main(), w.tip());
        if detached {
            sh(&w.project, &["checkout", "-q", "--detach"]); // main is checked out nowhere
        }
        let done = w.merge().unwrap();
        assert_eq!(done["problem"], Value::Null, "{done}");
        assert_eq!(sh(&w.project, &["rev-list", "--parents", "-n1", "main"]).split(' ').count(), 3, "a merge commit");
        assert_eq!(sh(&w.project, &["show", "main:a.txt"]), "a");
        assert!(!w.branch_exists() && !w.dev.exists(), "archived");
        assert_eq!(
            w.core.calls("terminal.kill"),
            [json!({"terminal": "t1", "detached": true})],
            "its agent was stopped"
        );
        let uid = done["undo"].as_str().unwrap();
        let logged = std::fs::read_to_string(w.review.log.as_ref().unwrap()).unwrap();
        assert!(logged.lines().any(|l| l.contains(uid) && l.contains("\"restore\"")), "the row carries `restore`");
        // a brain restart: the record survives only in the logged row, which undo reads back
        lock(&w.review.state).undos.clear();
        // and a busy day's rows after it
        let log = w.review.log.as_ref().unwrap();
        let more = json!({"id": "x", "action": "answer", "agent": "dev"}).to_string() + "\n";
        std::fs::write(log, logged.clone() + &more.repeat(600)).unwrap();
        sh(&w.project, &["update-ref", "refs/remotes/origin/main", &before]); // pushed before, not since

        let (out, team) = w.review.undone(uid).unwrap();
        assert_eq!((out["role"].as_str(), team.as_str()), (Some("dev"), w.team.as_str()));
        assert_eq!((w.main(), w.tip()), (before, tip));
        assert!(w.dev.join("a.txt").is_file(), "its copy is back with its work");
        assert!(w.review.undone(uid).is_err(), "an undo is used once");
    }
}

/// An undo that would take someone else's work with it, rewrite what was pushed, or run into a restarted agent,
/// is refused.
#[test]
fn refuses_to_undo_over_later_changes() {
    let (w, again, pushed) = (world("moved", false), world("restarted", false), world("pushed", false));
    for (w, make_later, says) in [
        (&w, (|w: &World| commit(&w.project, "later", "x\n")) as fn(&World), "moved on"),
        (&again, |w| drop(sh(&w.project, &["branch", &format!("assieme/{}/dev", w.team)])), "started again"),
        (&pushed, |w| drop(sh(&w.project, &["update-ref", "refs/remotes/origin/main", "main"])), "reached origin"),
    ] {
        commit(&w.dev, "a", "a\n");
        let uid = w.merge().unwrap()["undo"].as_str().unwrap().to_string();
        make_later(w);
        let after = w.main();
        let e = w.review.undone(&uid).unwrap_err();
        assert!(e.message.contains(says), "{}", e.message);
        assert_eq!(w.main(), after, "main was left alone");
    }
}

/// The `restore` of the newest row of this action in the World's log.
fn restore_of(w: &World, action: &str) -> Value {
    let rows = live::recent_actions(w.review.log.as_deref(), 500);
    rows.iter().rfind(|r| r["action"] == action).unwrap()["restore"].clone()
}

/// What Activity says instead of an Undo that can't work, and that Undo indeed refuses then.
#[test]
fn a_merge_that_can_no_longer_be_undone_says_why() {
    let dev_works_on = |w: &World| {
        let file = sh(&w.project, &["rev-list", "--count", "main"]);
        sh(&w.project, &["checkout", "-q", "-b", &format!("work{file}")]);
        commit(&w.project, "a", &format!("again {file}\n"));
        sh(&w.project, &["checkout", "-q", "main"]);
        sh(&w.project, &["merge", "-q", "--no-ff", "--no-edit", &format!("work{file}")]);
    };
    let same_files = |w: &World| {
        commit(&w.project, "other", "x\n");
        dev_works_on(w);
    };
    type Later<'a> = (&'a str, &'a dyn Fn(&World), &'a str);
    let cases: [Later; 8] = [
        ("one", &same_files, "1 later merge changes the same files."),
        ("two", &|w| (0..2).for_each(|_| dev_works_on(w)), "2 later merges change the same files."),
        ("elsewhere", &|w| commit(&w.project, "other", "x\n"), "main has 1 later commit."),
        ("elsewhere-2", &|w| ["o", "p"].iter().for_each(|f| commit(&w.project, f, "x\n")), "main has 2 later commits."),
        (
            "pushed",
            &|w| drop(sh(&w.project, &["update-ref", "refs/remotes/origin/main", "main"])),
            "this merge has already been pushed.",
        ),
        ("again", &|w| drop(sh(&w.project, &["branch", &format!("assieme/{}/dev", w.team)])), "dev has started again."),
        (
            "rewritten",
            &|w| drop(sh(&w.project, &["commit", "-q", "--amend", "--allow-empty", "-m", "x"])),
            "this can no longer be undone here.",
        ),
        (
            "gone",
            &|w| std::fs::rename(&w.project, w.project.with_extension("gone")).unwrap(),
            "this can no longer be undone here.",
        ),
    ];
    for (name, later, says) in cases {
        let w = world(name, false);
        hide_assieme(&w);
        commit(&w.dev, "a", "a\n");
        let id = w.merge().unwrap()["undo"].as_str().unwrap().to_string();
        let restore = restore_of(&w, "merge");
        assert_eq!(w.review.later(&restore), None, "{name}: right after it");
        std::fs::write(w.project.join("a"), "mine\n").unwrap();
        assert_eq!(w.review.later(&restore), None, "{name}: edits don't end it");
        std::fs::write(w.project.join("a"), "a\n").unwrap();
        later(&w);
        assert_eq!(w.review.later(&restore).as_deref(), Some(says), "{name}");
        assert!(w.review.undone(&id).is_err(), "{name}");
    }
}

/// An undo stopped half way can still be finished, so its row keeps Undo; a discard's ends when the agent is back.
#[test]
fn an_undo_that_still_works_is_never_said_to_have_ended() {
    let w = world("later-half", false);
    commit(&w.dev, "a", "a\n");
    w.merge().unwrap();
    let restore = restore_of(&w, "merge");
    sh(&w.project, &["reset", "-q", "--keep", restore["old"].as_str().unwrap()]);
    assert_eq!(w.review.later(&restore), None);

    let w = world("later-discard", false);
    commit(&w.dev, "a", "a\n");
    w.review.discarded(&w.team, "dev", &w.tip()).unwrap();
    let restore = restore_of(&w, "discard");
    assert_eq!(w.review.later(&restore), None);
    commit(&w.project, "later", "x\n");
    assert_eq!(w.review.later(&restore), None, "a discard is not in main");
    sh(&w.project, &["branch", &format!("assieme/{}/dev", w.team)]);
    assert_eq!(w.review.later(&restore).as_deref(), Some("dev has started again."));
    assert!(w.review.undo_discard(&restore).is_err());
}

/// The Activity list asks for each open merge; the button goes and the row says why.
#[test]
fn an_activity_row_of_an_ended_merge_has_no_undo() {
    let w = world("later-row", false);
    commit(&w.dev, "a", "a\n");
    w.merge().unwrap();
    let mut again = Review::new(w.review.rt.clone(), w.review.teams.clone());
    again.log = w.review.log.clone();
    crate::activity::register_merge(Arc::new(again));
    let log = w.review.log.as_deref();
    let row = || {
        let rows = crate::activity::list_rows(None, "all", log, None);
        crate::activity::without_ended(rows, log)["rows"][0].clone()
    };
    let open = row();
    assert_eq!((&open["undo"]["label"], &open["undo_ended"]), (&json!("Undo"), &Value::Null), "{open}");
    assert!(open["undo_until"].is_string());
    commit(&w.project, "later", "x\n");
    let ended = row();
    assert_eq!((&ended["undo"], &ended["undo_until"]), (&Value::Null, &Value::Null), "{ended}");
    assert_eq!(ended["undo_ended"], "main has 1 later commit.");
}

/// A World whose team runs with `dev` in it, saved so that agents can be added, and the Starter that adds them.
fn removal_world(team: &str) -> (World, crate::newteam::Starter) {
    let w = world(team, true);
    w._tmp.set_env();
    hide_assieme(&w);
    let bin = w._tmp.0.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("claude"), "#!/bin/sh\n").unwrap();
    std::fs::set_permissions(bin.join("claude"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    // SAFETY: every caller holds testkit::ENV
    unsafe { std::env::set_var("PATH", format!("{}:/usr/bin:/bin", bin.display())) };
    let folder = w.review.teams.join(team);
    let role = "[[role]]\nname = \"dev\"\nagent = \"claude\"\njob = \"builds\"\n";
    std::fs::write(folder.join("team.toml"), format!("name = {team:?}\nproject = {:?}\n\n{role}", w.project.display()))
        .unwrap();
    std::fs::write(folder.join("dev.md"), "Build.\n").unwrap();
    for (method, answer) in [
        ("terminal.run", json!({"address": "t-new"})),
        ("terminal.get", json!({"state": "live", "status": {"state": "idle"}})),
        ("terminal.read", json!({"text": "> "})),
        ("terminal.send", json!({})),
        ("terminal.label", json!({})),
        ("terminal.keys", json!({})),
    ] {
        w.core.answer(method, answer);
    }
    let starter = crate::newteam::Starter::new(w.review.rt.clone(), w.review.teams.clone(), Box::new(BTreeSet::new));
    (w, starter)
}

/// Every file of the person's folder but git's and the agents' copies, its index, and the commit it is at.
fn persons_folder(project: &Path) -> (BTreeMap<PathBuf, Vec<u8>>, String) {
    let (mut out, mut dirs) = (BTreeMap::new(), vec![project.to_path_buf()]);
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            if e.file_type().unwrap().is_dir() {
                if ![".git", ".assieme"].contains(&&*e.file_name().to_string_lossy()) {
                    dirs.push(p);
                }
            } else {
                out.insert(p.clone(), std::fs::read(&p).unwrap());
            }
        }
    }
    let git = [
        &["ls-files", "-s"][..],
        &["rev-parse", "HEAD"],
        &["rev-parse", "--abbrev-ref", "HEAD"],
        &["status", "--porcelain"],
    ];
    (out, git.map(|a| sh(project, a)).join("\n"))
}

fn nine_lines(four: &str) -> String {
    (1..=9).map(|n| if n == 4 { format!("{four}\n") } else { format!("{n}\n") }).collect()
}

/// An agent gets a copy in which git has started taking the merge out; the person's folder stays as it is.
#[test]
fn a_removal_starts_the_revert_in_the_new_copy() {
    let _env = lock(&testkit::ENV);
    for clash in [false, true] {
        let (w, starter) = removal_world(if clash { "rm-clash" } else { "rm-clean" });
        commit(&w.project, "f", &nine_lines("4"));
        commit(&w.project, "mine", "a\n");
        sh(&w.dev, &["merge", "-q", "main"]);
        commit(&w.dev, "f", &nine_lines("four"));
        commit(&w.dev, "g", "new\n");
        let id = w.merge().unwrap()["undo"].as_str().unwrap().to_string();
        assert_eq!(
            w.review.remove(&id, &starter).unwrap_err().message,
            "This merge can still be undone. Choose Undo in Activity."
        );
        if clash {
            commit(&w.project, "f", &nine_lines("vier"))
        } else {
            commit(&w.project, "later", "x\n")
        }
        std::fs::write(w.project.join("mine"), "my own edit\n").unwrap();
        std::fs::write(w.project.join("untracked"), "u\n").unwrap();
        let before = persons_folder(&w.project);
        let refs = sh(&w.project, &["for-each-ref"]);

        assert_eq!(w.review.remove(&id, &starter).unwrap(), json!({"role": "builder-1"}));
        testkit::wait_until("the start", std::time::Duration::from_secs(10), || {
            starter.records().iter().all(|r| r["done"] == true)
        });
        assert_eq!(starter.records()[0]["roles"][0]["state"], "running", "{:?}", starter.records());
        assert_eq!(persons_folder(&w.project), before);
        let copy = w.project.join(".assieme/worktrees/builder-1");
        sh(&copy, &["rev-parse", "--verify", "REVERT_HEAD"]);
        let text = std::fs::read_to_string(copy.join("f")).unwrap();
        if clash {
            assert!(text.contains("<<<<<<<") && text.contains("vier"), "{text}");
            assert_eq!(sh(&copy, &["status", "--porcelain"]), "UU f\nD  g");
            std::fs::write(copy.join("f"), nine_lines("vier")).unwrap();
            sh(&copy, &["add", "f"]);
        } else {
            assert_eq!(sh(&copy, &["status", "--porcelain"]), "M  f\nD  g");
            assert_eq!(text, nine_lines("4"));
        }
        sh(&copy, &["commit", "-q", "--no-edit"]);
        let branch = format!("assieme/{}/builder-1", w.team);
        let differs = sh(&w.project, &["diff", "--name-status", "main", &branch]);
        assert_eq!(differs, if clash { "D\tg" } else { "M\tf\nD\tg" });
        assert_eq!(persons_folder(&w.project), before, "the agent's commit");
        let others: Vec<_> =
            sh(&w.project, &["for-each-ref"]).lines().filter(|l| !l.ends_with(&branch)).map(String::from).collect();
        assert_eq!(others.join("\n"), refs, "no other branch moved");

        let brief: String =
            w.core.calls("terminal.send").iter().map(|p| p["text"].as_str().unwrap_or("").to_string()).collect();
        let asks = "Remove dev's work from the project. Assieme has started git revert in your copy. Keep the later \
                    work: resolve the files git status lists, run the tests, then git add those files and run git \
                    commit --no-edit.";
        assert!(brief.contains(asks), "{brief}");
        let row = live::recent_actions(w.review.log.as_deref(), 0).into_iter().rfind(|e| e["action"] == "remove-merge");
        let row = row.unwrap();
        assert_eq!(row["title"], "You started builder-1 to remove dev's work from main");
        assert_eq!((&row["of"], &row["agent"], &row["team"]), (&json!(id), &json!("builder-1"), &json!(w.team)));
        assert_eq!(w.review.remove(&id, &starter).unwrap_err().message, "builder-1 is removing this merge already.");
    }
}

/// A removal that can't start leaves no agent, copy or branch behind.
#[test]
fn a_removal_that_cannot_start_leaves_no_agent() {
    let _env = lock(&testkit::ENV);
    let (w, starter) = removal_world("rm-no");
    let old = w.main();
    commit(&w.dev, "g", "new\n");
    let id = w.merge().unwrap()["undo"].as_str().unwrap().to_string();
    commit(&w.project, "later", "x\n");
    let refused = |says: &str| {
        let before = (persons_folder(&w.project), sh(&w.project, &["for-each-ref"]));
        assert_eq!(w.review.remove(&id, &starter).unwrap_err().message, says);
        assert_eq!((persons_folder(&w.project), sh(&w.project, &["for-each-ref"])), before);
        let toml = std::fs::read_to_string(w.review.teams.join("rm-no/team.toml")).unwrap();
        assert!(!toml.contains("builder-1") && toml.contains("dev"), "{toml}");
        assert!(!w.project.join(".assieme/worktrees/builder-1").exists());
        assert!(!sh(&w.project, &["worktree", "list"]).contains("builder-1"));
        assert!(live::recent_actions(w.review.log.as_deref(), 0).iter().all(|e| e["action"] != "remove-merge"));
    };
    sh(&w.project, &["checkout", "-q", "-b", "fix-login", &old]);
    refused(
        "Your project folder is on `fix-login`, which doesn't have this merge. Switch it to `main`, then try again.",
    );
    sh(&w.project, &["checkout", "-q", "--detach", &old]);
    refused(
        "Your project folder is on no branch, and its version doesn't have this merge. Switch it to `main`, then try again.",
    );
    sh(&w.project, &["checkout", "-q", "main"]);
    sh(&w.project, &["revert", "-m", "1", "--no-edit", "HEAD~1"]);
    refused("`main` no longer has these changes, so there is no work to remove.");
    // a copy left by an agent that was removed is not the new one's
    sh(&w.project, &["reset", "-q", "--hard", "HEAD~1"]);
    sh(&w.project, &["branch", "assieme/rm-no/builder-1", &old]);
    assert_eq!(w.review.remove(&id, &starter).unwrap(), json!({"role": "builder-2"}));
    assert_eq!(w.review.remove("none", &starter).unwrap_err().message, "This merge is no longer in Activity.");
    testkit::wait_until("the start", std::time::Duration::from_secs(10), || {
        starter.records().iter().all(|r| r["done"] == true)
    });
}

/// "Remove it from main…" is offered once Undo has ended and while the team runs; then the row names the agent.
#[test]
fn an_ended_merges_row_offers_its_removal() {
    let _env = lock(&testkit::ENV);
    let (w, starter) = removal_world("rm-row");
    commit(&w.dev, "g", "new\n");
    let id = w.merge().unwrap()["undo"].as_str().unwrap().to_string();
    let mut again = Review::new(w.review.rt.clone(), w.review.teams.clone());
    again.log = w.review.log.clone();
    crate::activity::register_merge(Arc::new(again));
    let log = w.review.log.as_deref();
    let row = || {
        let rows = crate::activity::without_ended(crate::activity::list_rows(None, "all", log, None), log);
        let rows = crate::activity::with_removals(rows, &w.review.rt, log)["rows"].clone();
        let r = rows.as_array().unwrap().iter().find(|r| r["id"] == id.as_str()).unwrap().clone();
        (r["remove"].clone(), r["removing"].clone())
    };
    assert_eq!(row(), (json!(false), Value::Null), "it can still be undone");
    commit(&w.project, "later", "x\n");
    assert_eq!(row(), (json!(true), Value::Null));
    w.core.answer("terminal.list", json!({"terminals": []}));
    assert_eq!(row(), (json!(false), Value::Null), "the team has stopped");
    assert!(w.review.remove(&id, &starter).unwrap_err().message.contains("This team has stopped."));
    let labels = json!({TEAM: "rm-row", ROLE: "dev"});
    w.core.answer("terminal.list", json!({"terminals": [{"address": "t1", "labels": labels, "state": "live"}]}));
    w.review.remove(&id, &starter).unwrap();
    assert_eq!(row(), (json!(false), json!("builder-1")));
    testkit::wait_until("the start", std::time::Duration::from_secs(10), || {
        starter.records().iter().all(|r| r["done"] == true)
    });
}

/// "Clear activity…" leaves the merges that can still be undone, each until its Undo ends.
#[test]
fn clearing_keeps_open_undos_until_they_end() {
    let _env = lock(&testkit::ENV);
    let now = status::now_utc();
    let at = |h: i64| crate::quiet::stamp(now + jiff::SignedDuration::from_hours(h));
    let merged = |name: &str| {
        let w = world(name, false);
        // SAFETY: every test that sets a variable holds testkit::ENV; the rest only read it
        unsafe { std::env::set_var("XDG_STATE_HOME", w._tmp.0.join("state")) };
        commit(&w.dev, "a", "a\n");
        let id = w.merge().unwrap()["undo"].as_str().unwrap().to_string();
        let log = w.review.log.clone().unwrap();
        live::forget(Some(&log), &|_| false);
        let old = std::fs::read_to_string(&log).unwrap();
        let mut row: Value = serde_json::from_str(old.trim()).unwrap();
        row["at"] = json!(at(-1));
        let answer = json!({"id": "answer", "at": at(-1), "action": "answer", "agent": "dev", "team": name});
        let finished = json!({"id": "finished", "at": at(-1), "action": "finished", "agent": "dev", "team": name});
        std::fs::write(&log, [row, answer, finished].map(|e| format!("{e}\n")).concat()).unwrap();
        let mut again = Review::new(w.review.rt.clone(), w.review.teams.clone());
        again.log = Some(log.clone());
        crate::activity::register_merge(Arc::new(again));
        (w, id, log)
    };
    let listed = |log: &Path, h: i64| -> Vec<Value> {
        let then = Some(now + jiff::SignedDuration::from_hours(h));
        let rows = crate::activity::without_ended(crate::activity::list_rows(None, "all", Some(log), then), Some(log));
        rows["rows"].as_array().unwrap().iter().map(|r| r["id"].clone()).collect()
    };
    let (w, id, log) = merged("clear");
    assert_eq!(listed(&log, 0).len(), 3);
    crate::activity::clear(Some(&log));
    assert_eq!(listed(&log, 0), [json!(id)]);
    crate::activity::clear(Some(&log));
    assert_eq!(listed(&log, 22), [json!(id)], "cleared twice");
    let text = || std::fs::read_to_string(&log).unwrap();
    let before = text();
    assert!(listed(&log, 24).is_empty(), "its 24 hours have passed");
    assert!(!text().contains(&id), "and it left the file");
    std::fs::write(&log, before).unwrap();
    assert_eq!(crate::activity::undo(&id, &w.review.rt, Some(&log), None)["ok"], true);
    assert!(w.branch_exists());
    let rows = crate::activity::list_rows(None, "all", Some(&log), None)["rows"].clone();
    assert_eq!(rows.as_array().unwrap().iter().map(|r| &r["action"]).collect::<Vec<_>>(), ["undo-merge"], "{rows}");

    let (w, _, log) = merged("clear-later");
    crate::activity::clear(Some(&log));
    assert_eq!(listed(&log, 0).len(), 1);
    commit(&w.project, "later", "x\n");
    assert!(listed(&log, 0).is_empty(), "a later commit ended it");
    unsafe { std::env::remove_var("XDG_STATE_HOME") };
}

/// Failed or running tests and a working agent hold a merge back, unless the person merges anyway.
#[test]
fn waits_for_tests_and_the_agent_unless_forced() {
    for (name, state, tests, says) in [
        ("bad", None, Some("bad"), "tests have not passed"),
        ("running", None, Some("running"), "tests have not passed"),
        ("working", Some("working"), None, "still working"),
    ] {
        let w = world_as(&format!("hold-{name}"), state);
        commit(&w.dev, "a", "a\n");
        if let Some(t) = tests {
            w.tested("dev", t);
        }
        let main = w.main();
        let e = w.merge().unwrap_err();
        assert!(e.message.contains(says), "{name}: {}", e.message);
        assert_eq!(w.main(), main, "{name}: main moved");
        w.review.merged(&w.team, "dev", &w.tip(), true, &[]).unwrap();
        assert_ne!(w.main(), main, "{name}: merge anyway");
    }
}

/// Two changes that pass alone and fail together: Review tests the work as it merges, and again once main moves.
#[test]
fn review_tests_the_work_together_with_main() {
    let w = world("t1", true);
    commit(&w.dev, "check.sh", "[ ! -e a.txt ] || [ ! -e b.txt ]\n");
    commit(&w.dev, "a.txt", "a\n");
    w.review.set_test_command("t1", "sh check.sh").unwrap();
    let (project, tip) = (w.project.display().to_string(), w.tip());
    let look = |start: bool| w.review.get("t1", "dev", false, start).unwrap()["checks"][0].clone();
    look(true);
    finished(&w, &project, &tip);
    let alone = look(true);
    assert_eq!((&alone["state"], &alone["with"]), (&json!("ok"), &Value::Null), "main has not moved: {alone}");
    let state = || w.review.tested_state("t1", "dev", &tip, &w.review.stored_tests(&project, &tip).unwrap());
    assert_eq!(state(), Some("together"), "the branch holds all of main");

    commit(&w.project, "b.txt", "b\n");
    assert_eq!(state(), Some("earlier"));
    let main = w.main();
    let e = w.review.merged("t1", "dev", &tip, false, &[]).unwrap_err().message;
    assert!(e.starts_with("main has changed since the tests ran."), "{e}");
    assert_eq!(look(false)["untested"], true, "a look that starts no run does not show the old result");
    look(true);
    finished(&w, &project, &tip);
    let both = look(true);
    assert_eq!((&both["state"], &both["with"]), (&json!("bad"), &json!("main")), "{both}");
    assert_eq!(state(), Some("together"));
    let e = w.review.merged("t1", "dev", &tip, false, &[]).unwrap_err().message;
    assert_eq!(e, "The tests have not passed on this branch together with main.");
    assert_eq!(w.main(), main);
    // the agent's own command runs on the two together as well
    w.review.run_agent_tests("t1", "dev", "sh check.sh", "", &[]).unwrap();
    assert_eq!(finished(&w, &project, &tip)["state"], "bad");
    // main without the other change again: the result with it no longer counts, also for an agent's own merge
    sh(&w.project, &["reset", "-q", "--hard", "HEAD~1"]);
    let e = w.review.merged("t1", "dev", &tip, false, &[]).unwrap_err().message;
    assert!(e.starts_with("main has changed since the tests ran."), "{e}");
    let changed = ["a.txt".to_string()];
    let own = w.review.tests_check("t1", &project, w.dev.to_str().unwrap(), &tip, Some(&tip), &changed, false, true);
    assert_eq!(own["state"], "running", "{own}");
    assert_eq!(finished(&w, &project, &tip)["state"], "ok");
    // the same files as another commit are the same work
    sh(&w.project, &["commit", "-q", "--allow-empty", "-m", "no files"]);
    assert_eq!(look(false)["state"], "ok");
    // once it is merged, main can move without another run
    w.review.merged("t1", "dev", &tip, true, &[]).unwrap();
    commit(&w.project, "c.txt", "c\n");
}

#[test]
fn work_that_conflicts_with_main_was_tested_alone() {
    let w = world("t1", false);
    commit(&w.dev, "a.txt", "dev\n");
    commit(&w.project, "a.txt", "main\n");
    w.tested("dev", "ok");
    let (project, tip) = (w.project.display().to_string(), w.tip());
    let key = (project.clone(), tip.clone());
    lock(&w.review.state).tests.get_mut(&key).unwrap()["passed"] = json!(2);
    let stored = w.review.stored_tests(&project, &tip).unwrap();
    assert_eq!(w.review.tested_state("t1", "dev", &tip, &stored), Some("conflict"));
    let card = w.review.card("t1", "dev").unwrap()["tests"].clone();
    assert_eq!(card, json!({"state": "none", "text": "Tested on its own branch only"}));
}

/// The branch holds all of main, but a merge first commits the edits saved for the team, and those conflict with it.
#[test]
fn work_that_conflicts_with_the_saved_edits_was_tested_alone() {
    let w = world("t1", false);
    let project = w.project.display().to_string();
    std::fs::write(w.project.join(".git/info/exclude"), ".assieme/\n").unwrap();
    commit(&w.project, "mine", "one\n");
    std::fs::write(w.project.join("mine"), "saved\n").unwrap();
    std::fs::write(w.project.join("other"), "saved\n").unwrap();
    crate::setup::folder_save(&project).unwrap();
    let tm = Team { name: w.team.clone(), project: project.clone(), ..Team::default() };
    let role = Role { name: "two".into(), checkout: "branch".into(), ..Role::default() };
    let two = worktree::ensure(&tm, &role).unwrap();
    let two = Path::new(&two);
    commit(two, "b", "b\n");
    std::fs::write(w.project.join("mine"), "main\n").unwrap();
    sh(&w.project, &["commit", "-q", "-m", "mine", "--", "mine"]);
    sh(two, &["merge", "-q", "-s", "ours", "--no-edit", "main"]);
    commit(two, "mine", "agent\n");
    w.tested("two", "ok");
    let tip = sh(two, &["rev-parse", "HEAD"]);
    let stored = w.review.stored_tests(&project, &tip).unwrap();
    let refused = w.review.merged("t1", "two", &tip, false, &[]).unwrap_err().message;
    assert_eq!(w.review.tested_state("t1", "two", &tip, &stored), Some("conflict"), "{refused}");
    let row = || w.review.waiting().iter().find(|r| r["role"] == "two").unwrap()["tests"]["tested"].clone();
    assert_eq!(row(), "conflict");
    // changed since, the saved edits are no longer committed first: no ref moved, and the row follows
    std::fs::write(w.project.join("other"), "changed since\n").unwrap();
    assert_eq!(w.review.tested_state("t1", "two", &tip, &stored), Some("together"));
    assert_eq!(row(), "together");
}

/// Git can't read the person's checkout, so it is not known what the merge goes on top of.
#[test]
fn a_merge_that_cannot_be_planned_was_not_tested_together() {
    let w = world("t1", false);
    commit(&w.dev, "a.txt", "a\n");
    w.tested("dev", "ok");
    let (project, tip) = (w.project.display().to_string(), w.tip());
    let stored = w.review.stored_tests(&project, &tip).unwrap();
    let state = || w.review.tested_state("t1", "dev", &tip, &stored);
    assert_eq!(state(), Some("together"));
    std::fs::write(w.project.join(".git/index"), "damaged").unwrap();
    assert!(w.review.plan(&project, "main", &tip).is_err());
    assert_eq!(state(), None);
}

/// The merge takes the commit the person saw, whichever way main is merged into.
#[test]
fn merge_takes_the_seen_commit_not_a_later_one() {
    for checked_out in [true, false] {
        let w = world(&format!("seen-{checked_out}"), true);
        commit(&w.dev, "a", "a\n");
        let seen = w.tip();
        commit(&w.dev, "b", "b\n");
        if !checked_out {
            sh(&w.project, &["checkout", "-q", "--detach"]);
        }
        let branch = format!("assieme/{}/dev", w.team);
        w.review.do_merge(w.project.to_str().unwrap(), "main", &branch, &seen, "dev").unwrap();
        let parents = sh(&w.project, &["rev-parse", "main^1", "main^2"]);
        assert_eq!(parents.lines().nth(1), Some(seen.as_str()), "checked_out={checked_out}");
        assert_ne!(seen, w.tip());
    }
}

fn unrun_world(name: &str) -> World {
    let w = world(name, true);
    commit(&w.dev, "a", "a\n");
    w
}

#[test]
fn merge_refuses_when_tests_never_ran() {
    let w = unrun_world("untested");
    let main = w.main();
    let e = w.review.merged(&w.team, "dev", &w.tip(), false, &[]).unwrap_err();
    assert_eq!(e.message, "The tests have not run on this commit yet. Open Review to run them, then merge.");
    assert_eq!(w.main(), main);
}

#[test]
fn container_work_merges_after_review_opens() {
    let _env = lock(&testkit::ENV);
    let (w, _clone, _branch, _tip) = container_world("ct-merge");
    let shown = w.review.get(&w.team, "box", false, true).unwrap();
    assert_eq!(shown["container"], true, "Discard says its unsaved edits go");
    let tip = w.review.worktree(&w.team, "box").map(|(p, _, b, _)| tip(&p, &b)).unwrap();
    assert!(
        w.review.merged(&w.team, "box", &tip, false, &[]).unwrap_err().message.starts_with("The tests did not run")
    );
    let out = w.review.merged(&w.team, "box", &tip, true, &[]).unwrap();
    assert_eq!(out["tests"], "none", "{out}");
}

#[test]
fn merge_with_force_skips_missing_tests() {
    let w = unrun_world("forced-untested");
    let out = w.review.merged(&w.team, "dev", &w.tip(), true, &[]).unwrap();
    assert_eq!(out["tests"], Value::Null);
}

#[test]
fn merge_asks_first_when_the_tests_did_not_run() {
    let w = unrun_world("tests-none");
    lock(&w.review.state).tests.insert((w.project.display().to_string(), w.tip()), json!({"state": "none"}));
    let main = w.main();
    let e = w.merge().unwrap_err();
    assert_eq!(e.message, "The tests did not run on this change. Open Review to see why, then merge.");
    assert_eq!(w.main(), main);
    assert_eq!(w.review.merged(&w.team, "dev", &w.tip(), true, &[]).unwrap()["tests"], "none");
}

/// Discarding keeps the work under refs/assieme before it removes anything, even from a dirty folder.
#[test]
fn discard_keeps_the_tip_and_stops_the_preview() {
    let w = world("discard", true);
    commit(&w.dev, "a", "a\n");
    std::fs::write(w.dev.join("loose"), "x").unwrap();
    let (tip, main) = (w.tip(), w.main());
    let stopped = Arc::new(Mutex::new(vec![]));
    let seen = stopped.clone();
    w.review.set_on_archive(Box::new(move |t, r| {
        seen.lock().unwrap().push(format!("{t}/{r}"));
        json!({"stopped": true})
    }));
    let out = w.review.discarded(&w.team, "dev", &tip).unwrap();
    assert_eq!(out["problem"], Value::Null, "{out}");
    assert_eq!(*stopped.lock().unwrap(), ["discard/dev"]);
    assert!(!w.branch_exists() && !w.dev.exists());
    assert_eq!(w.main(), main);
    let kept = sh(&w.project, &["for-each-ref", "--format=%(objectname)", "refs/assieme/archive/discard/dev/"]);
    assert_eq!(kept, tip, "the work is still in git");
    assert_eq!(w.core.calls("terminal.kill").len(), 1);
    let logged = std::fs::read_to_string(w.review.log.as_ref().unwrap()).unwrap();
    assert!(logged.contains(&format!("\"tip\":\"{tip}\"")), "the discard row names the tip: {logged}");
    assert_eq!((&last_row(&w)["files"], &last_row(&w)["file"]), (&json!(2), &Value::Null), "the unsaved one too");
}

/// The row of a merge or discard keeps the task, the files and the branch for itself, not only in its sentence.
#[test]
fn a_merge_and_a_discard_say_what_they_were_about() {
    let _env = lock(&testkit::ENV);
    let w = world("facts", false);
    w._tmp.set_env();
    let card = |title: &str| {
        let id = text_of(&tasks::add(&w.team, title, Some("dev"), "you", None).unwrap()["id"]);
        tasks::r#move(&w.team, &id, "doing", None, false, None).unwrap();
    };
    card("Retry limit");
    commit(&w.dev, "a", "a\n");
    commit(&w.dev, "b", "b\n");
    w.merge().unwrap();
    let row = last_row(&w);
    assert_eq!((&row["task"], &row["files"], &row["base"]), (&json!("Retry limit"), &json!(2), &json!("main")));
    assert!(row["actor"].is_null() && row["file"].is_null(), "{row}");

    let w = world("one", false);
    commit(&w.dev, "checkout.ts", "a\n");
    w.review.discarded(&w.team, "dev", &w.tip()).unwrap();
    assert_eq!((&last_row(&w)["files"], &last_row(&w)["file"]), (&json!(1), &json!("checkout.ts")));
}

/// Merged by the person too, a project without a test command says that no tests ran.
#[test]
fn a_persons_merge_without_a_test_command_says_so() {
    let w = world("untested", false);
    commit(&w.dev, "a", "a\n");
    let none = json!({"state": "none", "text": "No tests ran", "ask": true});
    lock(&w.review.state).tests.insert((w.project.display().to_string(), w.tip()), none);
    w.review.merged(&w.team, "dev", &w.tip(), true, &[]).unwrap();
    assert_eq!(last_row(&w)["no_tests"], "No tests ran: this project has no test command.");
}

/// Row 91: what a discarded copy had not committed stays in git, without the files Assieme hides from it.
#[test]
fn discard_keeps_unsaved_changes_in_git() {
    let w = world("unsaved", false);
    commit(&w.dev, "a", "a\n");
    commit(&w.dev, "hidden", "theirs\n");
    std::fs::write(w.dev.join("a"), "edited\n").unwrap();
    std::fs::write(w.dev.join("new"), "new\n").unwrap();
    sh(&w.dev, &["update-index", "--skip-worktree", "hidden"]);
    std::fs::write(w.dev.join("hidden"), "assieme's\n").unwrap();
    let tip = w.tip();
    let out = w.review.discarded(&w.team, "dev", &tip).unwrap();
    assert_eq!(out["problem"], Value::Null, "{out}");
    let kept = out["unsaved"].as_str().unwrap();
    let show = |f: &str| sh(&w.project, &["show", &format!("{kept}:{f}")]);
    assert_eq!((show("a"), show("new"), show("hidden")), ("edited".into(), "new".into(), "theirs".into()));
    assert_eq!(sh(&w.project, &["rev-parse", &format!("{kept}^")]), tip);
    assert!(!w.dev.exists());
    let logged = std::fs::read_to_string(w.review.log.as_ref().unwrap()).unwrap();
    assert!(logged.contains(kept), "Activity says where: {logged}");
}

/// A test run cut short leaves its checkout: it goes, but not one a program still works in, nor another folder.
#[test]
fn a_test_checkout_left_behind_goes_unless_it_is_in_use() {
    let w = world("left", false);
    let runs = w.project.join(".assieme/test-runs");
    let (old, used) = (runs.join(w.main()), {
        commit(&w.dev, "a", "a\n");
        runs.join(w.tip())
    });
    for at in [&old, &used] {
        let tip = at.file_name().unwrap().to_str().unwrap();
        sh(&w.project, &["worktree", "add", "-q", "--detach", at.to_str().unwrap(), tip]);
    }
    std::fs::create_dir_all(used.join("deep")).unwrap();
    std::fs::create_dir_all(runs.join("mine")).unwrap();
    let mut busy = Command::new("sleep").arg("60").current_dir(used.join("deep")).spawn().unwrap();
    w.review.tidy();
    let left = (old.exists(), used.exists(), runs.join("mine").exists());
    busy.kill().unwrap();
    busy.wait().unwrap();
    assert_eq!(left, (false, true, true));
}

/// Row 88: an agent started from the branch the person has open is compared with it and merged into it, not main.
#[test]
fn work_goes_back_to_the_branch_it_started_from() {
    let w = world("from", false);
    let project = w.project.to_string_lossy().into_owned();
    sh(&w.project, &["checkout", "-q", "-b", "feature"]);
    commit(&w.project, "mine", "not finished\n");
    let main = w.main();
    let tm = Team { name: w.team.clone(), project, ..Team::default() };
    let (plain, boxed) = (
        Role { name: "two".into(), checkout: "branch".into(), ..Role::default() },
        Role { name: "box".into(), checkout: "branch".into(), container: true, ..Role::default() },
    );
    let two = worktree::ensure(&tm, &plain).unwrap();
    worktree::ensure(&tm, &boxed).unwrap();
    commit(Path::new(&two), "b", "b\n");
    for role in ["two", "box"] {
        assert_eq!(w.review.worktree(&w.team, role).unwrap().1, "feature", "{role}");
    }
    let branch = format!("assieme/{}/two", w.team);
    let tip = sh(&w.project, &["rev-parse", &branch]);
    assert_eq!(w.review.card(&w.team, "two").unwrap()["ahead"], 1, "the person's own commit is not counted");
    let done = w.review.merged(&w.team, "two", &tip, true, &[]).unwrap();
    assert_eq!((&done["base"], &done["problem"]), (&json!("feature"), &Value::Null), "{done}");
    assert_eq!(sh(&w.project, &["show", "feature:b"]), "b");
    assert_eq!(w.main(), main, "main was left alone");
    w.review.undone(done["undo"].as_str().unwrap()).unwrap();
    assert_eq!(w.review.worktree(&w.team, "two").unwrap().1, "feature", "undo keeps where it started");
    sh(&w.project, &["checkout", "-q", "main"]);
    sh(&w.project, &["branch", "-D", "feature"]);
    // its branch is gone and main lacks the person's commit: merging into main would put that commit there
    let tip = sh(&w.project, &["rev-parse", &branch]);
    let e = w.review.merged(&w.team, "two", &tip, true, &[]).unwrap_err();
    assert!(e.message.starts_with("This work started from feature, which is no longer a branch"), "{}", e.message);
    let got = w.review.get(&w.team, "two", false, false).unwrap();
    let check = got["checks"].as_array().unwrap().iter().find(|c| c["id"] == "base").cloned().unwrap();
    assert_eq!((&check["state"], &check["text"]), (&json!("bad"), &json!(e.message)));
    assert_eq!(
        (&got["ahead"], &got["base"]),
        (&json!(1), &json!("feature")),
        "the work still shows, and only the work"
    );
    w.tested("two", "ok");
    let stored = w.review.stored_tests(w.project.to_str().unwrap(), &tip).unwrap();
    assert_eq!(w.review.tested_state(&w.team, "two", &tip, &stored), None, "no branch to be tested with");
    assert_eq!(w.main(), main);
}

/// A team started before Assieme noted the branch, or whose branch was renamed: the work goes to the one branch that
/// holds the commit it was made from, never to main when main lacks it.
#[test]
fn work_with_no_noted_branch_goes_where_its_first_commit_is() {
    let w = world("older", false);
    let project = w.project.to_string_lossy().into_owned();
    sh(&w.project, &["checkout", "-q", "-b", "feature"]);
    commit(&w.project, "mine", "not finished\n");
    std::fs::write(w.project.join("mine"), "unsaved\n").unwrap();
    crate::setup::folder_save(&project).unwrap();
    let tm = Team { name: w.team.clone(), project, ..Team::default() };
    let role = Role { name: "two".into(), checkout: "branch".into(), ..Role::default() };
    let two = worktree::ensure(&tm, &role).unwrap();
    commit(Path::new(&two), "b", "b\n");
    let branch = format!("assieme/{}/two", w.team);
    sh(&w.project, &["config", "--unset", &format!("branch.{branch}.assieme-base")]);
    let base = || w.review.worktree(&w.team, "two").unwrap().1;
    assert_eq!(base(), "feature");
    assert_eq!(w.review.worktree(&w.team, "dev").unwrap().1, "main", "made from main's own commit");
    sh(&w.project, &["branch", "-m", "feature", "renamed"]);
    assert_eq!(base(), "renamed");
    sh(&w.project, &["branch", "second"]); // two branches hold it now
    let tip = sh(&w.project, &["rev-parse", &branch]);
    let e = w.review.merged(&w.team, "two", &tip, true, &[]).unwrap_err();
    assert!(e.message.starts_with("Assieme can't tell which of your branches"), "{}", e.message);
    assert_eq!(w.review.card(&w.team, "two").unwrap()["ahead"], 1);
}

/// The files a person saved for a team are theirs: an agent with no commit has no work to review, and one with work
/// shows only its own. Once those edits are gone from the folder, Review says the merge would bring them.
#[test]
fn saved_files_are_not_the_agents_work() {
    let w = world("own", false);
    let project = w.project.to_string_lossy().into_owned();
    std::fs::write(w.project.join(".git/info/exclude"), ".assieme/\n").unwrap();
    commit(&w.project, "mine", "one\n");
    std::fs::write(w.project.join("mine"), "two\n").unwrap();
    crate::setup::folder_save(&project).unwrap();
    let tm = Team { name: w.team.clone(), project, ..Team::default() };
    let role = |name: &str| Role { name: name.into(), checkout: "branch".into(), ..Role::default() };
    worktree::ensure(&tm, &role("idle")).unwrap();
    let busy = worktree::ensure(&tm, &role("busy")).unwrap();
    commit(Path::new(&busy), "b", "b\n");
    let waiting = w.review.waiting();
    assert_eq!(waiting.len(), 1, "{waiting:?}");
    assert_eq!(
        (&waiting[0]["role"], &waiting[0]["ahead"], &waiting[0]["files"]),
        (&json!("busy"), &json!(1), &json!(["b"]))
    );
    let tip = sh(&w.project, &["rev-parse", &format!("assieme/{}/idle", w.team)]);
    assert_eq!(
        w.review.merged(&w.team, "idle", &tip, true, &[]).unwrap_err().message,
        "idle has nothing new to merge."
    );

    let get = || w.review.get(&w.team, "busy", false, false).unwrap();
    let saved = || get()["checks"].as_array().unwrap().iter().find(|c| c["id"] == "saved-edits").cloned();
    let paths: Vec<Value> = get()["files"].as_array().unwrap().iter().map(|f| f["path"].clone()).collect();
    assert_eq!((paths, get()["ahead"].clone()), (vec![json!("b")], json!(1)));
    assert_eq!(saved().unwrap()["text"], "Merging first commits the edits you saved for this team in mine");
    sh(&w.project, &["checkout", "-q", "--", "mine"]);
    assert_eq!(saved().unwrap()["text"], "Merging also brings the edits you saved for this team in mine");
    commit(&w.project, "mine", "two\n");
    assert_eq!(saved(), None, "main has them now");
    // the agent took main in: its work is still only its own
    sh(Path::new(&busy), &["merge", "-q", "--no-edit", "main"]);
    assert_eq!(get()["files"].as_array().unwrap().len(), 1);
}

/// A team started from uncommitted files saved on assieme/start goes back to the branch the person had open too.
#[test]
fn work_from_saved_files_goes_back_to_the_open_branch() {
    let w = world("saved", false);
    let project = w.project.to_string_lossy().into_owned();
    sh(&w.project, &["checkout", "-q", "-b", "feature"]);
    commit(&w.project, "mine", "not finished\n");
    let main = w.main();
    std::fs::write(w.project.join("mine"), "unsaved\n").unwrap();
    crate::setup::folder_save(&project).unwrap();
    assert_eq!(worktree::base(&project), worktree::START);
    let tm = Team { name: w.team.clone(), project, ..Team::default() };
    let mut two = String::new();
    for (name, container) in [("box", true), ("two", false)] {
        let role = Role { name: name.into(), checkout: "branch".into(), container, ..Role::default() };
        two = worktree::ensure(&tm, &role).unwrap();
        assert_eq!(w.review.worktree(&w.team, name).unwrap().1, "feature", "{name}");
    }
    commit(Path::new(&two), "b", "b\n");
    commit(&w.project, "mine", "unsaved\n"); // a merge waits for the person's own edits
    let tip = sh(&w.project, &["rev-parse", &format!("assieme/{}/two", w.team)]);
    let done = w.review.merged(&w.team, "two", &tip, true, &[]).unwrap();
    assert_eq!((&done["base"], &done["problem"]), (&json!("feature"), &Value::Null), "{done}");
    assert_eq!(sh(&w.project, &["show", "feature:b"]), "b");
    assert_eq!(w.main(), main, "main was left alone");
}

/// Row 89: a stopped team's work can go while another team's agent of the same name works in that folder.
#[test]
fn another_teams_copy_is_never_removed() {
    for discard in [true, false] {
        let w = world(&format!("old-{discard}"), false);
        commit(&w.dev, "a", "a\n");
        let tip = w.tip();
        sh(&w.project, &["worktree", "remove", w.dev.to_str().unwrap()]);
        sh(&w.project, &["worktree", "add", "-q", "-b", "assieme/other/dev", w.dev.to_str().unwrap()]);
        std::fs::write(w.dev.join("theirs"), "unsaved\n").unwrap();
        let out = if discard {
            w.review.discarded(&w.team, "dev", &tip).unwrap()
        } else {
            w.review.merged(&w.team, "dev", &tip, true, &[]).unwrap()
        };
        assert_eq!(out["problem"], Value::Null, "{out}");
        assert!(w.dev.join("theirs").is_file() && !w.branch_exists());
        if let Some(uid) = out["undo"].as_str() {
            if discard {
                let logged = std::fs::read_to_string(w.review.log.as_ref().unwrap()).unwrap();
                let row: Value = serde_json::from_str(logged.lines().last().unwrap()).unwrap();
                assert_eq!(row["id"], uid);
                w.review.undo_discard(&row["restore"]).unwrap(); // the branch only: the folder is the other team's
            } else {
                w.review.undone(uid).unwrap();
            }
            assert_eq!(w.tip(), tip);
            assert!(w.dev.join("theirs").is_file());
        }
    }
}

/// A commit the agent makes after the person looked (between the tip check and the stop) is kept too.
#[test]
fn a_commit_made_after_the_check_is_kept() {
    let w = world("late", true);
    commit(&w.dev, "a", "a\n");
    let tip = w.tip();
    let dev = w.dev.clone();
    w.review.set_on_archive(Box::new(move |_, _| {
        commit(&dev, "b", "b\n");
        json!({})
    }));
    let out = w.review.discarded(&w.team, "dev", &tip).unwrap();
    assert!(out["problem"].as_str().is_some_and(|p| p.contains("committed after you looked")), "{out}");
    let kept = sh(&w.project, &["for-each-ref", "--format=%(objectname)", "refs/assieme/archive/late/dev/"]);
    assert_eq!(kept.lines().count(), 2, "the looked-at tip and the late commit: {kept}");
    assert!(kept.lines().any(|k| k == tip), "{kept}");
}

/// A core that does not answer is not "the agent is not running": merge (forced or not) and discard refuse.
#[test]
fn refuses_when_core_does_not_answer() {
    let unknown = UNKNOWN.replace("{role}", "dev");
    for force in [false, true] {
        let w = world_core_down(&format!("down-{force}"));
        commit(&w.dev, "a.txt", "a\n");
        let (main, tip) = (w.main(), w.tip());
        let e = w.review.merged(&w.team, "dev", &tip, force, &[]).unwrap_err();
        assert_eq!(e.message, unknown, "force={force}");
        assert_eq!(w.main(), main);
        assert!(w.dev.exists() && w.branch_exists());
    }
    let w = world_core_down("down-discard");
    commit(&w.dev, "a.txt", "a\n");
    let tip = w.tip();
    assert_eq!(w.review.discarded(&w.team, "dev", &tip).unwrap_err().message, unknown);
    assert!(w.dev.exists() && w.branch_exists());
}

/// The detail view still carries a readable agent (not running) when the core does not answer.
#[test]
fn detail_shows_agent_not_running_when_core_does_not_answer() {
    let w = world_core_down("down-get");
    commit(&w.dev, "a.txt", "a\n");
    let got = w.review.get(&w.team, "dev", false, false).unwrap();
    assert_eq!(got["agent"], json!({"live": false, "working": false, "address": null}));
}

fn with_makefile(w: &World) {
    std::fs::write(w.dev.join("Makefile"), "test:\n\ttrue\n").unwrap();
    commit(&w.dev, "a.txt", "a\n");
}

#[test]
fn card_does_not_start_tests() {
    let w = world("no-start", false);
    with_makefile(&w);
    let tests = w.review.card(&w.team, "dev").unwrap()["tests"].clone();
    assert_eq!((tests["state"].as_str(), tests["text"].as_str()), (Some("none"), Some("Not tested yet")), "{tests}");
    assert!(w.review.state.lock().unwrap().tests.is_empty());
    let got = w.review.get(&w.team, "dev", false, false).unwrap();
    assert_eq!(got["checks"][0]["text"], "Not tested yet");
}

#[test]
fn get_with_run_tests_starts_them() {
    let w = world("do-start", false);
    with_makefile(&w);
    let got = w.review.get(&w.team, "dev", false, true).unwrap();
    assert_eq!(got["checks"][0]["state"], "running");
}

/// A project without tests can merge, and neither the board nor the review calls it passed.
#[test]
fn work_whose_run_had_no_test_merges_without_a_pass() {
    let w = world("no-tests", false);
    commit(&w.dev, "Makefile", "test:\n\t@echo 'test result: ok. 0 passed; 0 failed; 5 ignored'\n");
    w.review.get(&w.team, "dev", false, true).unwrap();
    finished(&w, w.project.to_str().unwrap(), &w.tip());
    let got = w.review.get(&w.team, "dev", false, false).unwrap()["checks"][0].clone();
    assert_eq!((&got["state"], &got["none_ran"]), (&json!("ok"), &json!(true)), "{got}");
    let card = w.review.card(&w.team, "dev").unwrap()["tests"].clone();
    assert_eq!(card, json!({"state": "none", "text": "All 5 tests were skipped"}));
    assert_eq!(w.merge().unwrap()["problem"], Value::Null);
}

#[test]
fn a_test_run_that_panics_ends_as_bad() {
    let w = world("panics", false);
    with_makefile(&w);
    let (project, path) = (w.project.to_string_lossy().into_owned(), w.dev.to_string_lossy().into_owned());
    let tip = sh(&w.dev, &["rev-parse", "HEAD"]);
    let key = (project.clone(), tip.clone());
    w.review.state.lock().unwrap().tests.insert(key.clone(), check("running", "Running the tests…", ""));
    run_guarded(&w.review.state, &project, [&tip, &tip], None, || panic!("boom"));
    let got = w.review.state.lock().unwrap().tests[&key].clone();
    assert_eq!(got["state"], "bad");
    assert_eq!(got["text"], "Couldn't finish the tests");
    assert_eq!(got["detail"], "The test run stopped unexpectedly. Run the tests again.");
    assert_eq!((&got["unfinished"], &got["none_failed"]), (&json!(true), &json!(true)));
    assert_eq!(w.review.tests_check("t", &project, &path, &tip, None, &[], true, true)["state"], "running");

    // an extra run beside a failed one: the failure and its text stay
    let failed = check("bad", "1 of 2 tests fail", "E boom");
    run_guarded(&w.review.state, &project, ["other", "other"], Some(failed), || panic!("boom"));
    let got = w.review.stored_tests(&project, "other").unwrap();
    assert_eq!((&got["text"], &got["detail"]), (&json!("1 of 2 tests fail"), &json!("E boom")), "{got}");
    assert_eq!(got["extra"]["text"], "Couldn't finish the tests");
}

/// A run stopped at the time limit says that the tests did not finish, with no count of failed tests to show.
#[test]
fn a_stopped_run_reaches_the_card_as_unfinished() {
    let w = world("stopped", false);
    commit(&w.dev, "a.txt", "a\n");
    let (project, tip) = (w.project.display().to_string(), w.tip());
    let runs = [(PathBuf::new(), vec!["sleep".to_string(), "20".into()])];
    GIT_LIMIT.with(|l| l.set(Some(Duration::from_secs(4))));
    tests_run::run_tests(&w.review.state, &project, w.dev.to_str().unwrap(), [&tip, &tip], &runs, &[], None);
    GIT_LIMIT.with(|l| l.set(None));
    let stored = w.review.stored_tests(&project, &tip).unwrap();
    assert_eq!(stored["text"], "Tests took over 15 minutes, so they were stopped", "{stored}");
    let card = || w.review.card(&w.team, "dev").unwrap()["tests"]["state"].clone();
    assert_eq!(card(), "none", "no failure mark on the board without a failed test");
    assert_eq!(w.review.waiting()[0]["tests"]["none_failed"], true);
    lock(&w.review.state).tests.get_mut(&(project, tip)).unwrap()["none_failed"] = Value::Null;
    assert_eq!(card(), "bad", "another folder's run failed");
    assert_eq!(w.review.waiting()[0]["tests"]["none_failed"], Value::Null);
    let branch = w.review.note_branch(&w.team, "dev").unwrap();
    let h = crate::reviewer::note::headline(&w.team, "dev", branch, Some(stored), &[], Timestamp::now());
    assert_eq!(h["unchecked"], json!(["tests"]));
    let stopped = json!({"by": "assieme", "state": "failed", "passed": null, "total": null, "none_failed": true});
    assert_eq!(h["tests"], stopped);
}

/// A diff that git could not make is not one without changes: the card says it did not read them, and the review opens.
#[test]
fn changes_that_git_cannot_read_are_not_no_changes() {
    let w = world("unread", false);
    commit(&w.dev, "a.txt", "a\n");
    assert_eq!(got(&w)["unread"], false);
    assert!(w.review.note_branch(&w.team, "dev").unwrap().diff.is_some());
    let blob = sh(&w.dev, &["rev-parse", "HEAD:a.txt"]);
    std::fs::remove_file(w.project.join(".git/objects").join(&blob[..2]).join(&blob[2..])).unwrap();
    let branch = w.review.note_branch(&w.team, "dev").unwrap();
    assert_eq!(branch.diff, None);
    let h = crate::reviewer::note::headline(&w.team, "dev", branch, None, &[], Timestamp::now());
    assert_eq!(h["unchecked"], json!(["tests", "changes"]));
    let got = got(&w);
    assert_eq!((&got["unread"], &got["too_big"], &got["diff"]), (&json!(true), &json!(false), &json!("")));
    assert!(!got["checks"].as_array().unwrap().is_empty());
}

#[test]
fn preview_refuses_a_container_copy() {
    let World { _tmp, review, project, dev, team, .. } = world("prev-clone", false);
    let dev = dev.to_string_lossy().into_owned();
    sh(&project, &["worktree", "remove", "--force", &dev]);
    sh(&project, &["clone", "-q", ".", &dev]);
    let previews = crate::preview::Previews::new(Arc::new(review));
    let e = previews.start(&team, "dev", None, false, None).unwrap_err();
    assert_eq!(e.0, "dev works in a container, so its preview can't run on this Mac.");
}

/// Previews stop with their team, never because the runtime didn't answer.
#[test]
fn previews_outlive_a_runtime_that_does_not_answer() {
    let _env = lock(&testkit::ENV);
    let w = world("prev-live", true);
    // SAFETY: every test that sets the variable holds testkit::ENV; the rest only read it
    unsafe { std::env::set_var("XDG_STATE_HOME", w._tmp.state()) };
    let previews = crate::preview::Previews::new(Arc::new(w.review));
    previews.start("prev-live", "dev", Some("sleep 60"), false, None).unwrap();
    w.core.refuse("terminal.list", "unavailable", "no answer");
    assert_eq!(previews.list().len(), 1, "the runtime did not answer");
    w.core.answer("terminal.list", json!({"terminals": []}));
    assert!(previews.list().is_empty(), "the team has stopped");
}

#[test]
fn a_review_request_is_held_behind_text() {
    let _env = lock(&testkit::ENV);
    let w = world("held", true);
    // SAFETY: every test that sets the variable holds testkit::ENV; the rest only read it
    unsafe { std::env::set_var("XDG_STATE_HOME", w._tmp.state()) };
    w.core.answer("terminal.get", json!({"address": "t1", "state": "live"}));
    w.core.refuse("terminal.send", "draft", assieme_core::input::DRAFT);
    let got = w.review.ask(&w.team, "dev", "Fix the test").unwrap();
    assert_eq!(got, json!({"restarted": false, "waiting": true}));
    let held = crate::quiet::draft_notes("t", "t1");
    assert_eq!((held.len(), &held[0]["from"], &held[0]["text"]), (1, &json!("you"), &json!("Fix the test")));
}

/// `n` comments on `dev`'s work in the session of a Claude Code reviewer. HOME is the world's folder.
fn reviewer_says(w: &World, n: i64) {
    let reviewer = w.project.join(".assieme/worktrees/reviewer");
    std::fs::create_dir_all(&reviewer).unwrap();
    let slug = crate::adapters::claude_project_name(&reviewer.canonicalize().unwrap().to_string_lossy());
    let log = w._tmp.0.join(".claude/projects").join(slug).join("s.jsonl");
    std::fs::create_dir_all(log.parent().unwrap()).unwrap();
    let said =
        |n: i64| format!("ASSIEME-NOTE {}", json!({"branch": "dev", "file": "a.txt", "line": n, "text": "Cap it."}));
    let row = |n| json!({"type": "assistant", "message": {"content": [{"type": "text", "text": said(n)}]}});
    std::fs::write(&log, (1..=n).map(|n| format!("{}\n", row(n))).collect::<String>()).unwrap();
}

#[test]
fn a_note_to_fix_says_when_it_waits_behind_text() {
    let _env = lock(&testkit::ENV);
    let w = world("fixnote", true);
    // SAFETY: every test that sets a variable holds testkit::ENV; the rest only read it
    unsafe {
        std::env::set_var("XDG_STATE_HOME", w._tmp.state());
        std::env::set_var("HOME", &w._tmp.0);
    }
    reviewer_says(&w, 3);
    let branch = format!("assieme/{}/dev", w.team);
    let ids: Vec<String> =
        w.review.notes(&w.project.to_string_lossy(), "dev", &branch).iter().map(|n| text_of(&n["id"])).collect();
    assert_eq!(ids.len(), 3);

    w.core.answer("terminal.get", json!({"address": "t1", "state": "live"}));
    w.core.answer("terminal.send", json!({}));
    assert_eq!(w.review.note(&w.team, "dev", &ids[0], "fix").unwrap(), json!({"ok": true}));
    w.core.refuse("terminal.send", "draft", assieme_core::input::DRAFT);
    assert_eq!(w.review.note(&w.team, "dev", &ids[1], "fix").unwrap(), json!({"ok": true, "waiting": true}));
    assert_eq!(w.review.note(&w.team, "dev", &ids[2], "ignore").unwrap(), json!({"ok": true}));
}

/// Undo of a discard brings the reviewers' comments back with the work; one the person ignored before stays ignored.
#[test]
fn undo_of_a_discard_brings_the_reviewers_comments_back() {
    let _env = lock(&testkit::ENV);
    let w = world("undonote", false);
    // SAFETY: every test that sets a variable holds testkit::ENV; the rest only read it
    unsafe {
        std::env::set_var("XDG_STATE_HOME", w._tmp.state());
        std::env::set_var("HOME", &w._tmp.0);
    }
    commit(&w.dev, "a", "a\n");
    reviewer_says(&w, 2);
    let (project, branch) = (w.project.to_string_lossy().into_owned(), format!("assieme/{}/dev", w.team));
    let notes = || w.review.notes(&project, "dev", &branch);
    w.review.note(&w.team, "dev", &text_of(&notes()[0]["id"]), "ignore").unwrap();
    let open = notes();
    assert_eq!(open.len(), 1);
    w.review.discarded(&w.team, "dev", &w.tip()).unwrap();
    assert!(notes().is_empty());
    let logged = std::fs::read_to_string(w.review.log.as_ref().unwrap()).unwrap();
    let row: Value = serde_json::from_str(logged.lines().last().unwrap()).unwrap();
    w.review.undo_discard(&row["restore"]).unwrap();
    assert_eq!(notes(), open);
}

/// A Codex session of another folder is told by its first line and never read; one that grew is read from where the
/// last read ended.
#[test]
fn reviewer_comments_read_only_their_own_new_lines() {
    use std::io::Write;
    let _env = lock(&testkit::ENV);
    let w = world("codexnotes", false);
    // SAFETY: every test that sets a variable holds testkit::ENV; the rest only read it
    unsafe { std::env::set_var("HOME", &w._tmp.0) };
    let reviewer = w.project.join(".assieme/worktrees/reviewer");
    std::fs::create_dir_all(&reviewer).unwrap();
    let day = w._tmp.0.join(".codex/sessions/2026/12/23");
    std::fs::create_dir_all(&day).unwrap();
    let meta = |cwd: &Path| json!({"type": "session_meta", "payload": {"cwd": cwd}});
    let says = |t: &str| {
        let content = json!([{"type": "output_text", "text": t}]);
        json!({"type": "response_item", "payload": {"type": "message", "role": "assistant", "content": content}})
    };
    let (mine, other) = (day.join("mine.jsonl"), day.join("other.jsonl"));
    std::fs::write(&mine, format!("{}\n{}\n", meta(&reviewer), says("one"))).unwrap();
    std::fs::write(&other, format!("{}\n{}\n", meta(&w._tmp.0), says("elsewhere"))).unwrap();
    assert_eq!(w.review.said(&reviewer), ["one"]);
    let held: Vec<PathBuf> = lock(&w.review.state).transcripts.keys().cloned().collect();
    assert_eq!(held, std::slice::from_ref(&mine), "another folder's session is not kept");

    let more = format!("{}\n", says("two"));
    std::fs::OpenOptions::new().append(true).open(&mine).unwrap().write_all(more.as_bytes()).unwrap();
    crate::status::BETWEEN_BYTES.with(|c| c.set(0));
    assert_eq!(w.review.said(&reviewer), ["one", "two"]);
    assert_eq!(crate::status::BETWEEN_BYTES.with(|c| c.get()), more.len() as u64 + 1, "the new line alone is read");
    assert_eq!(w.review.said(&reviewer), ["one", "two"]);
    std::fs::write(&mine, format!("{}\n", meta(&reviewer))).unwrap();
    assert!(w.review.said(&reviewer).is_empty(), "a shorter file is read afresh");
}

/// 21 Dec, B1: Undo of a discard brings back the branch at its tip, the copy and its unsaved edits (changed, new and
/// deleted files); a second Undo, or one after the role started again, is refused.
#[test]
fn undo_brings_back_discarded_work_with_its_unsaved_edits() {
    let w = world("undisc", false);
    commit(&w.dev, "a", "a\n");
    commit(&w.dev, "gone", "g\n");
    std::fs::write(w.dev.join("a"), "edited\n").unwrap();
    std::fs::write(w.dev.join("new"), "new\n").unwrap();
    std::fs::remove_file(w.dev.join("gone")).unwrap();
    let tip = w.tip();
    let branch = sh(&w.dev, &["branch", "--show-current"]);
    let reflog = w.project.join(".git/logs/refs/heads").join(&branch);
    let lines = std::fs::read_to_string(&reflog).unwrap();
    let made = Regex::new(r"> \d+ ").unwrap().replace(&lines, "> 1700000000 ").into_owned();
    std::fs::write(&reflog, made).unwrap();
    let out = w.review.discarded(&w.team, "dev", &tip).unwrap();
    assert!(out["undo"].is_string(), "{out}");
    assert!(out["undo_until"].is_string(), "{out}");
    assert!(!w.branch_exists() && !w.dev.exists());
    let logged = std::fs::read_to_string(w.review.log.as_ref().unwrap()).unwrap();
    let row: Value = serde_json::from_str(logged.lines().last().unwrap()).unwrap();
    assert_eq!((&row["action"], &row["undo"]), (&json!("discard"), &json!(true)));

    w.review.undo_discard(&row["restore"]).unwrap();
    assert!(w.branch_exists());
    assert_eq!(w.tip(), tip, "the branch is back where it was");
    let born = crate::reviewer::turn::branch_born(&w.project.to_string_lossy(), &branch).unwrap();
    assert_eq!(born.as_second(), 1_700_000_000, "the steps it did before still count as its own");
    let read = |f: &str| std::fs::read_to_string(w.dev.join(f)).ok();
    assert_eq!((read("a"), read("new"), read("gone")), (Some("edited\n".into()), Some("new\n".into()), None));
    let status = sh(&w.dev, &["status", "--porcelain", "--untracked-files=all"]);
    assert_eq!(status.lines().map(str::trim).collect::<Vec<_>>(), ["M a", "D gone", "?? new"], "unsaved again");
    let again = w.review.undo_discard(&row["restore"]).unwrap_err();
    assert_eq!(again.message, "dev has started again, so this can't be undone here.");
}

#[test]
fn a_report_says_which_tests_already_fail_on_main() {
    let names = |r: &str| claimed(r, "main");
    assert_eq!(
        names("Done. `test_retry_jitter` and checkout::tests::total already fail on main, so I left them."),
        Some(vec!["test_retry_jitter".to_string(), "checkout::tests::total".to_string()])
    );
    assert_eq!(names("Two tests were failing before my change; they fail on main too."), Some(vec![]));
    assert_eq!(names("test_retry_jitter no longer fails on main."), None, "negated");
    assert_eq!(names("test_retry_jitter fails on my branch."), None, "not the base branch");
    assert_eq!(names("All tests pass."), None);
    assert_eq!(names("tests/test_retry.py already fails on main."), Some(vec!["test_retry.py".into()]), "a file");
}

#[test]
fn the_run_on_main_tells_whether_the_claim_holds() {
    let run = |rc: i32, out: &str| vec![(PathBuf::new(), vec!["pytest".to_string()], Ok(Some((rc, out.to_string()))))];
    let named = vec!["test_retry_jitter".to_string()];
    assert_eq!(verdict(&named, &run(1, "FAILED tests/t.py::test_retry_jitter\n1 failed, 3 passed")), "matches");
    assert_eq!(verdict(&named, &run(1, "✖ test_retry_jitter (0.4ms)\n1 failed")), "matches", "Node's own runner");
    assert_eq!(verdict(&named, &run(0, "tests/t.py::test_retry_jitter PASSED\n4 passed")), "mismatch");
    assert_eq!(verdict(&named, &run(0, "4 passed")), "mismatch", "a clean run means it passes on main");
    assert_eq!(verdict(&named, &run(2, "could not collect")), "cannot_tell");
    assert_eq!(verdict(&[], &run(1, "1 failed")), "cannot_tell", "no test named");
    assert_eq!(verdict(&named, &[]), "cannot_tell", "no run");
}

/// The claim check runs the team's test command on main's tip in the background and settles to a verdict; a report
/// with no claim shows none. A pending check keeps a merge back unless forced.
#[test]
fn a_claimed_failure_is_checked_on_main() {
    let _env = lock(&crate::testkit::ENV);
    let w = world("claim", false);
    // SAFETY: every test that sets the variable holds testkit::ENV; the rest only read it
    unsafe { std::env::set_var("XDG_STATE_HOME", w._tmp.0.join("state")) };
    let gate = w._tmp.0.join("go");
    let script = format!("while [ ! -f {:?} ]; do sleep 0.02; done\necho 'FAILED test_retry_jitter'\nexit 1\n", gate);
    commit(&w.project, "check.sh", &script);
    sh(&w.dev, &["merge", "-q", "main"]);
    commit(&w.dev, "b", "b\n");
    w.review.set_test_command(&w.team, "sh check.sh").unwrap();
    assert_eq!(w.review.claim_check(&w.team, "dev"), Value::Null, "no report, no claim");
    crate::reports::finish(&w.team, "dev", "Added b. test_retry_jitter already fails on main.", None, None);
    let first = w.review.claim_check(&w.team, "dev");
    assert_eq!((&first["state"], &first["tests"]), (&json!("pending"), &json!(["test_retry_jitter"])), "{first}");
    let e = w.merge().unwrap_err();
    assert!(e.message.starts_with("Assieme is still checking on main"), "{}", e.message);
    std::fs::write(&gate, "").unwrap();
    let at = std::time::Instant::now();
    let settled = loop {
        let c = w.review.claim_check(&w.team, "dev");
        if c["state"] != "pending" {
            break c;
        }
        assert!(at.elapsed() < Duration::from_secs(30), "the check never ended");
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(settled["state"], "matches", "{settled}");
    assert_eq!(w.review.get(&w.team, "dev", false, false).unwrap()["claim_check"]["state"], "matches");
    unsafe { std::env::remove_var("XDG_STATE_HOME") };
}

const PRINTS: &str = "#!/bin/sh\ncat out.txt; exit 1\n";
const PYTEST: &str = "=== short test summary info ===\n";

/// The failing tests are known only from a run that names each one it counted and that nothing cut short.
#[test]
fn a_run_names_every_failing_test_or_none() {
    let words = |c: &str| c.split(' ').map(String::from).collect::<Vec<_>>();
    let all = |c: &str, rc: i32, out: &str, n: i64| every_failing(&words(c), rc, out, n);
    let py = |lines: &str, n: i64| all("uv run pytest -q", 1, &format!("FAILED x\n{PYTEST}{lines}"), n);
    let ids = |names: &[&str]| Some(names.iter().map(|n| n.to_string()).collect::<Vec<_>>());
    assert_eq!(
        py("FAILED t/a.py::test_x - assert 1 == 2\nFAILED t/a.py::test_y[a b]\n2 failed, 5 passed in 1s", 2),
        ids(&["t/a.py::test_x", "t/a.py::test_y[a b]"])
    );
    assert_eq!(py("FAILED t/a.py::test_x\n2 failed, 5 passed", 2), None, "one is not named");
    assert_eq!(py("FAILED t/a.py::test_x\nERROR t/b.py\n1 failed, 5 passed, 1 error", 1), None, "a file did not load");
    assert_eq!(py("FAILED t/a.py::test_x\n1 failed, 5 passed, 1 error in 1s", 1), None);
    assert_eq!(py("FAILED t/a.py::test_x\n!!! stopping after 1 failures !!!\n1 failed", 1), None, "stopped early");
    assert_eq!(py("FAILED t/a.py::test_x\nFAIL Required test coverage of 80% not reached.\n1 failed", 1), None);
    let covered = format!("FAIL Required test coverage of 80% not reached.\n{PYTEST}FAILED t/a.py::test_x\n1 failed");
    assert_eq!(all("pytest", 1, &covered, 1), None, "the coverage check failed too");
    assert_eq!(all("pytest", 2, &format!("{PYTEST}FAILED t/a.py::test_x\n1 failed"), 1), None, "interrupted");
    assert_eq!(all("pytest", 1, "FAILED t/a.py::test_x\n1 failed", 1), None, "no summary");
    assert_eq!(
        py("FAILED t/a.py::test_x\n1 failed in 1s\n!!! _pytest.outcomes.Exit: no database !!!", 1),
        None,
        "ended by a test"
    );
    // " - " ends the name, and can be in it
    assert_eq!(py("FAILED t/a.py::test_y[5 - 3] - assert 2\n1 failed", 1), None);
    assert_eq!(py("FAILED t/a.py::test_y[a] - b] - assert 2\n1 failed", 1), None);
    assert_eq!(py("FAILED my - t/a.py::test_x - assert 2\n1 failed", 1), None);
    assert_eq!(py("FAILED t/a.py::test_y[1] - assert 2\n1 failed", 1), ids(&["t/a.py::test_y[1]"]));
    let nextest = |out: &str, n: i64| all("cargo nextest run -p a", 100, out, n);
    let fail = "  FAIL [   0.010s] (3/4) a b::test_x\n";
    let ended = |summary: &str| format!("{fail}  Summary [ 1s] {summary}\n{fail}");
    assert_eq!(nextest(&ended("4 tests run: 3 passed, 1 failed, 2 skipped"), 1), ids(&["a b::test_x"]));
    assert_eq!(nextest(&ended("3/4 tests run: 2 passed, 1 failed"), 1), None, "stopped early");
    assert_eq!(nextest(&ended("4 tests run: 2 passed, 1 failed, 1 timed out"), 1), None);
    assert_eq!(nextest(fail, 1), None, "cut off");
    let flaky = "  TRY 1 FAIL [ 1s] (3/4) a b::test_x\n  Summary [ 1s] 4 tests run: 3 passed (1 flaky), 1 failed\n";
    let last = |line: &str| nextest(&format!("{flaky}{line}"), 1);
    assert_eq!(last("  FLAKY 2/2 [ 1s] (3/4) a b::test_x\n  TRY 2 FAIL [ 1s] (2/4) a b::test_y\n"), None);
    assert_eq!(last("  TRY 2 ABRT [ 1s] (2/4) a b::test_y\n"), None);
    assert_eq!(last("  TRY 2 FAIL [ 1s] (2/4) a b::test_y\n"), ids(&["a b::test_y"]), "the others passed in the end");
    // cargo test stops at the first program with a failing test; the others say too little
    assert_eq!(all("cargo test", 101, "test a::test_x ... FAILED\n3 passed; 1 failed", 1), None);
    assert_eq!(all("npm test --silent", 1, "FAIL a.test.ts > x\nTests 1 failed", 1), None);
}

/// What the runs on main and on the branch print, in a project whose `./pytest` prints `out.txt`, and the claim once
/// both have ended. The caller holds testkit::ENV and has set XDG_STATE_HOME.
fn claim_after(w: &World, main: &str, branch: &str, report: &str) -> Value {
    let out = |lines: &str| format!("{}\n{PYTEST}{lines}\n", uuid::Uuid::new_v4());
    if !w.project.join("pytest").exists() {
        std::fs::write(w.project.join("pytest"), PRINTS).unwrap();
        std::fs::set_permissions(w.project.join("pytest"), std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
        sh(&w.project, &["add", "pytest"]);
        w.review.set_test_command(&w.team, "./pytest").unwrap();
    }
    commit(&w.project, "out.txt", &out(main));
    sh(&w.dev, &["merge", "-q", "-X", "theirs", "main"]);
    commit(&w.dev, "out.txt", &out(branch));
    crate::reports::finish(&w.team, "dev", report, None, None);
    both_ended(w)
}

/// The claim once the branch's tests and the run on main have both ended.
fn both_ended(w: &World) -> Value {
    let at = std::time::Instant::now();
    loop {
        w.review.get(&w.team, "dev", false, true).unwrap();
        let c = w.review.claim_check(&w.team, "dev");
        let ran = w.review.stored_tests(p(w), &w.tip()).unwrap();
        if c["state"] != "pending" && ran["state"] != "running" {
            return c;
        }
        assert!(at.elapsed() < Duration::from_secs(30), "the check never ended");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// `covers` only when each test that failed on the branch is one the agent named and fails on main as well.
#[test]
fn a_claim_covers_a_branch_only_when_every_failing_test_fails_on_main_too() {
    let _env = lock(&crate::testkit::ENV);
    let w = world("covers", false);
    // SAFETY: every test that sets the variable holds testkit::ENV; the rest only read it
    unsafe { std::env::set_var("XDG_STATE_HOME", w._tmp.0.join("state")) };
    let (x, y, z) = ("FAILED t/a.py::test_x - no\n", "FAILED t/a.py::test_y - no\n", "FAILED t/b.py::test_z\n");
    let (one, two) = ("test_x already fails on main.", "test_x and test_y already fail on main.");
    let none = Value::Null;
    #[rustfmt::skip]
    let cases = [
        ("the same test", format!("{x}1 failed, 9 passed"), format!("{x}1 failed, 10 passed"), one, true, none.clone(), json!(1)),
        ("both named", format!("{x}{y}2 failed"), format!("{y}{x}2 failed, 3 passed"), two, true, none.clone(), json!(2)),
        ("two more", format!("{x}1 failed"), format!("{x}{y}{z}3 failed, 648 passed"), one, false, json!(2), json!(1)),
        ("one passed, another failed", format!("{x}{y}2 failed"), format!("{x}{z}2 failed"), two, false, json!(1), json!(1)),
        ("a named one passed", format!("{x}{y}2 failed"), format!("{x}1 failed"), two, false, none.clone(), json!(1)),
        ("another file's", format!("{x}1 failed"), "FAILED t/b.py::test_x\n1 failed".into(), one, false, json!(1), Value::Null),
        ("a file did not load", format!("{x}1 failed"), format!("{x}ERROR t/b.py\n1 failed, 1 error"), one, false, none.clone(), Value::Null),
        ("no count", format!("{x}1 failed"), x.into(), one, false, none.clone(), Value::Null),
        ("cut off", format!("{x}1 failed"), format!("{x}3 failed"), one, false, none.clone(), Value::Null),
        ("a named file", format!("{x}1 failed"), format!("{x}{y}2 failed"), "t/a.test.ts already fails on main.", false, none, Value::Null),
    ];
    for (case, main, branch, report, covers, others, both) in cases {
        let named = |out: String| if case == "a named file" { out.replace("a.py", "a.test.ts") } else { out };
        let c = claim_after(&w, &named(main), &named(branch), report);
        assert_eq!(
            (&c["state"], &c["covers"], &c["others"], &c["both"]),
            (&json!("matches"), &json!(covers), &others, &both),
            "{case}: {c}"
        );
        let merged = w.review.merged(&w.team, "dev", &w.tip(), false, &[]);
        if covers {
            w.review.undo(merged.unwrap()["undo"].as_str().unwrap()).unwrap();
        } else {
            assert_eq!(merged.unwrap_err().message, "The tests have not passed on this branch.", "{case}");
        }
    }
    unsafe { std::env::remove_var("XDG_STATE_HOME") };
}

/// Only the failing tests, and never one that stops the run for the others.
#[test]
fn a_command_is_narrowed_to_the_failing_tests() {
    let words = |c: &str| c.split(' ').map(String::from).collect::<Vec<_>>();
    let to = |c: &str, ids: &[&str]| {
        narrowed(&words(c), &ids.iter().map(|i| i.to_string()).collect::<Vec<_>>()).map(|c| c.join(" "))
    };
    let some = |c: &str| Some(c.to_string());
    assert_eq!(
        to("uv run pytest -q", &["t/a.py::x[1]", "t/a.py::x[2]", "t/b.py::y"]),
        some("uv run pytest -q t/a.py::x t/b.py::y")
    );
    let ids = ["a::it m::x", "b m::x", "b y"];
    assert_eq!(
        to("cargo nextest run -p a", &ids),
        some("cargo nextest run --no-fail-fast -E test(=m::x) + test(=y) -p a")
    );
    assert_eq!(to("cargo nextest run --no-fail-fast", &["b y"]), some("cargo nextest run -E test(=y) --no-fail-fast"));
    assert_eq!(to("cargo nextest run", &["b odd(name)"]), None, "it would be read as part of the filter");
    assert_eq!(to("npm test", &["x"]), None);
}

/// A `./pytest` that reads which tests fail from the commit's `fails`, runs only those it is given, and notes in `log`
/// what it was given.
fn narrow_pytest(w: &World, log: &Path) {
    let script = format!(
        "#!/bin/sh\necho \"ran $*\" >> {log:?}\n{}",
        r#"n=0; echo "=== short test summary info ==="
while read id; do
  case " ${*:-$id} " in *" $id "*) echo "FAILED $id - no"; n=$((n+1));; esac
done < fails
if [ $n = 0 ]; then echo "3 passed"; exit 0; fi
echo "$n failed, 3 passed"; exit 1
"#
    );
    std::fs::write(w.project.join("pytest"), script).unwrap();
    std::fs::set_permissions(w.project.join("pytest"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    std::fs::create_dir_all(w.project.join("t")).unwrap();
    std::fs::write(w.project.join("t/a.py"), "def test_x(): ...\ndef test_y(): ...\n").unwrap();
    sh(&w.project, &["add", "pytest", "t"]);
    commit(&w.project, "fails", "");
    sh(&w.dev, &["merge", "-q", "main"]);
    w.review.set_test_command(&w.team, "./pytest").unwrap();
}

/// The agent said no word about main: Assieme looks by itself, with the failing tests only.
#[test]
fn failing_tests_are_checked_on_main_without_a_claim() {
    let _env = lock(&crate::testkit::ENV);
    let w = world("unclaimed", false);
    // SAFETY: every test that sets the variable holds testkit::ENV; the rest only read it
    unsafe { std::env::set_var("XDG_STATE_HOME", w._tmp.0.join("state")) };
    let log = w._tmp.0.join("ran");
    narrow_pytest(&w, &log);
    commit(&w.dev, "t/new.py", "def test_new(): ...\n");
    let (x, y, new) = ("t/a.py::test_x", "t/a.py::test_y", "t/new.py::test_new");
    let lines = |ids: &[&str]| ids.iter().map(|i| format!("{i}\n")).collect::<String>();
    let no = Value::Null;
    #[rustfmt::skip]
    let cases = [
        ("on main too", vec![x, y], vec![x], "matches", true, no.clone(), json!(1), false, Some("ran t/a.py::test_x")),
        ("one of two", vec![x], vec![x, y], "matches", false, json!(1), json!(1), false, Some("ran t/a.py::test_x t/a.py::test_y")),
        ("its own", vec![], vec![x, y], "mismatch", false, no.clone(), no.clone(), true, Some("ran t/a.py::test_x t/a.py::test_y")),
        ("one main does not have", vec![x], vec![x, new], "matches", false, json!(1), json!(1), false, Some("ran t/a.py::test_x")),
        ("only that one", vec![x], vec![new], "mismatch", false, no.clone(), no.clone(), true, None),
        ("not in the files", vec![x], vec!["b.py::test_x"], "cannot_tell", false, no.clone(), no, false, None),
    ];
    for (i, (case, main, branch, state, covers, others, both, same, ran)) in cases.into_iter().enumerate() {
        for (dir, fails) in [(&w.project, &main), (&w.dev, &branch)] {
            if dir == &w.dev {
                sh(dir, &["merge", "-q", "-X", "ours", "main"]);
            }
            std::fs::write(dir.join("fails"), lines(fails)).unwrap();
            sh(dir, &["add", "fails"]);
            // the same failures on a new commit are another run
            commit(dir, if dir == &w.dev { "dev-round" } else { "round" }, &i.to_string());
        }
        std::fs::write(&log, "").unwrap();
        let c = both_ended(&w);
        assert_eq!(
            (&c["state"], &c["covers"], &c["others"], &c["both"], &c["same"]),
            (&json!(state), &json!(covers), &others, &both, &json!(same)),
            "{case}: {c}"
        );
        let runs = std::fs::read_to_string(&log).unwrap();
        assert_eq!(
            runs.lines().filter(|l| *l != "ran ").collect::<Vec<_>>(),
            ran.into_iter().collect::<Vec<_>>(),
            "{case}"
        );
        let merged = w.review.merged(&w.team, "dev", &w.tip(), false, &[]);
        if covers {
            w.review.undo(merged.unwrap()["undo"].as_str().unwrap()).unwrap();
        } else {
            assert_eq!(merged.unwrap_err().message, "The tests have not passed on this branch.", "{case}");
        }
    }
    commit(&w.dev, "fails", "");
    assert_eq!(both_ended(&w), Value::Null, "the tests pass: no check");
    unsafe { std::env::remove_var("XDG_STATE_HOME") };
}

/// `same` only when the one test that failed is the one test the agent named, and that one passes on main.
#[test]
fn a_mismatch_is_of_the_failed_test_only_when_that_is_the_one_named() {
    let _env = lock(&crate::testkit::ENV);
    let w = world("same", false);
    // SAFETY: every test that sets the variable holds testkit::ENV; the rest only read it
    unsafe { std::env::set_var("XDG_STATE_HOME", w._tmp.0.join("state")) };
    let (x, y) = ("FAILED t/a.py::test_x - no\n", "FAILED t/a.py::test_y - no\n");
    let (one, two) = ("test_x already fails on main.", "test_x and test_y already fail on main.");
    let main = "PASSED t/a.py::test_x\nPASSED t/a.py::test_y\n10 passed";
    for (case, branch, report, same) in [
        ("the same test", format!("{x}1 failed, 9 passed"), one, true),
        ("another one", format!("{y}1 failed, 9 passed"), one, false),
        ("one more", format!("{x}{y}2 failed, 8 passed"), one, false),
        ("two named", format!("{x}1 failed, 9 passed"), two, false),
        ("cut off", format!("{x}3 failed, 7 passed"), one, false),
    ] {
        let c = claim_after(&w, main, &branch, report);
        assert_eq!((&c["state"], &c["same"]), (&json!("mismatch"), &json!(same)), "{case}: {c}");
    }
    unsafe { std::env::remove_var("XDG_STATE_HOME") };
}

/// The run on main answers only for the command and folder it ran: two packages can have a test of the same name.
#[test]
fn a_claim_is_checked_with_the_command_that_tests_the_branch() {
    let _env = lock(&crate::testkit::ENV);
    let w = world("folders", false);
    // SAFETY: every test that sets the variable holds testkit::ENV; the rest only read it
    unsafe { std::env::set_var("XDG_STATE_HOME", w._tmp.0.join("state")) };
    let x = format!("{PYTEST}FAILED t/a.py::test_x\n1 failed, 3 passed\n");
    for (dir, out) in [("api", x.as_str()), ("web", "4 passed\n")] {
        std::fs::create_dir_all(w.project.join(dir)).unwrap();
        let script = w.project.join(dir).join("pytest");
        std::fs::write(&script, "#!/bin/sh\ncat out.txt\n! grep -q failed out.txt\n").unwrap();
        std::fs::set_permissions(script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        std::fs::write(w.project.join(dir).join("out.txt"), out).unwrap();
        std::fs::write(w.project.join(dir).join("a.py"), "def test_x(): ...").unwrap();
    }
    sh(&w.project, &["add", "."]);
    sh(&w.project, &["commit", "-q", "-m", "two packages"]);
    sh(&w.dev, &["merge", "-q", "main"]);
    crate::reports::finish(&w.team, "dev", "test_x already fails on main.", None, None);
    w.review.set_test_command(&w.team, "cd api && ./pytest").unwrap();
    commit(&w.dev, "api/new", "x");
    assert_eq!(both_ended(&w)["covers"], true);
    w.review.set_test_command(&w.team, "cd web && ./pytest").unwrap();
    commit(&w.dev, "web/out.txt", &x);
    let c = both_ended(&w);
    assert_eq!((&c["state"], &c["covers"]), (&json!("mismatch"), &json!(false)));
    let e = w.review.merged(&w.team, "dev", &w.tip(), false, &[]).unwrap_err();
    assert_eq!(e.message, "The tests have not passed on this branch.");
    unsafe { std::env::remove_var("XDG_STATE_HOME") };
}

/// The run on main borrows the agent's `.venv`. With an editable install that one can import the agent's own code.
#[test]
fn a_run_on_main_that_could_import_the_agents_code_proves_no_claim() {
    let _env = lock(&crate::testkit::ENV);
    let w = world("venv", false);
    // SAFETY: every test that sets the variable holds testkit::ENV; the rest only read it
    unsafe { std::env::set_var("XDG_STATE_HOME", w._tmp.0.join("state")) };
    std::fs::write(w.project.join(".git/info/exclude"), ".assieme/\n.venv\n").unwrap();
    let packages = w.dev.join(".venv/lib/python3.13/site-packages");
    std::fs::create_dir_all(&packages).unwrap();
    let x = "FAILED t/a.py::test_x\n1 failed";
    let claim = || claim_after(&w, x, x, "test_x already fails on main.");
    assert_eq!(claim()["covers"], true);
    for (file, folder) in [("_shop.pth", &w.dev), ("__editable___shop_finder.py", &w.dev), ("shop.pth", &w.project)] {
        std::fs::write(packages.join(file), format!("MAPPING = {{'shop': '{}/src/shop'}}\n", folder.display()))
            .unwrap();
        let c = claim();
        assert_eq!((&c["state"], &c["covers"]), (&json!("cannot_tell"), &json!(false)), "{file}");
        std::fs::remove_file(packages.join(file)).unwrap();
    }
    // uv installs the package again for the checkout it runs in
    let script = "#!/bin/sh\npwd > .venv/lib/python3.13/site-packages/_shop.pth\ncat out.txt\nexit 1\n";
    commit(&w.project, "pytest", script);
    assert_eq!(claim()["covers"], true);
    unsafe { std::env::remove_var("XDG_STATE_HOME") };
}

/// The branch's result is of the command it ran with. Once another one tests the work, the same names prove no claim,
/// also when that command has ended on main.
#[test]
fn a_result_of_another_command_proves_no_claim() {
    let _env = lock(&crate::testkit::ENV);
    let w = world("command", false);
    // SAFETY: every test that sets the variable holds testkit::ENV; the rest only read it
    unsafe { std::env::set_var("XDG_STATE_HOME", w._tmp.0.join("state")) };
    let x = "FAILED t/a.py::test_x\n1 failed";
    assert_eq!(claim_after(&w, x, x, "test_x already fails on main.")["covers"], true);
    w.review.set_test_command(&w.team, "./pytest -q").unwrap();
    let c = both_ended(&w);
    let stored = w.review.stored_tests(p(&w), &w.tip()).unwrap();
    assert_eq!((&stored["command"], &stored["failing"]), (&json!("./pytest"), &json!(["t/a.py::test_x"])));
    assert_eq!((&c["state"], &c["covers"]), (&json!("matches"), &json!(false)));
    let e = w.review.merged(&w.team, "dev", &w.tip(), false, &[]).unwrap_err();
    assert_eq!(e.message, "The tests have not passed on this branch.");
    unsafe { std::env::remove_var("XDG_STATE_HOME") };
}

/// `covers` is read again when the merge happens: for the branch and for main as they are then.
#[test]
fn a_covered_merge_is_checked_again_when_it_happens() {
    let _env = lock(&crate::testkit::ENV);
    let w = world("recheck", false);
    // SAFETY: every test that sets the variable holds testkit::ENV; the rest only read it
    unsafe { std::env::set_var("XDG_STATE_HOME", w._tmp.0.join("state")) };
    let (x, one) = ("FAILED t/a.py::test_x\n1 failed", "test_x already fails on main.");
    let merge = || w.review.merged(&w.team, "dev", &w.tip(), false, &[]).unwrap_err().message;
    let failed = "The tests have not passed on this branch together with main.";
    assert_eq!(claim_after(&w, x, x, one)["covers"], true);
    // main has a newer commit: the two together have not been tested, and then the test passes on main alone
    let mains = std::fs::read_to_string(w.project.join("out.txt")).unwrap().lines().next().unwrap().to_string();
    let passes = format!("#!/bin/sh\ngrep -q {mains} out.txt && echo 5 passed && exit 0\ncat out.txt\nexit 1\n");
    commit(&w.project, "pytest", &passes);
    assert!(merge().starts_with("main has changed since the tests ran."));
    w.tested("dev", "bad");
    assert_eq!(merge(), failed, "main's own check has not ended");
    lock(&w.review.state).tests.clear();
    assert_eq!(both_ended(&w)["covers"], false);
    assert_eq!(merge(), failed);
    // the branch has main's commits and one of its own: its tests have not run
    let failed = "The tests have not passed on this branch.";
    commit(&w.project, "pytest", PRINTS);
    assert_eq!(claim_after(&w, x, x, one)["covers"], true);
    let old = w.tip();
    commit(&w.dev, "c", "c\n");
    assert!(w.review.merged(&w.team, "dev", &old, false, &[]).is_err());
    assert!(merge().starts_with("The tests have not run on this commit yet."));
    assert_eq!(both_ended(&w)["covers"], true);
    // uncommitted changes, and any other result
    std::fs::write(w.dev.join("c"), "edited\n").unwrap();
    assert!(merge().starts_with("dev has uncommitted changes."));
    sh(&w.dev, &["checkout", "-q", "--", "c"]);
    let key = (p(&w).to_string(), w.tip());
    let kept = w.review.stored_tests(p(&w), &w.tip()).unwrap();
    let set = |v: Value| drop(lock(&w.review.state).tests.insert(key.clone(), v));
    set(json!({"state": "running"}));
    assert_eq!(merge(), failed);
    set(json!({"state": "none"}));
    assert!(merge().starts_with("The tests did not run on this change."));
    let mut beside = kept.clone();
    beside["extra"] = json!({"state": "bad"});
    set(beside);
    assert_eq!(merge(), failed, "another command failed too");
    set(kept);
    // the team's command is another one now, which has not run here
    w.review.set_test_command(&w.team, "./pytest -q").unwrap();
    assert_eq!(merge(), failed);
    w.review.set_test_command(&w.team, "./pytest").unwrap();
    assert!(w.review.merged(&w.team, "dev", &w.tip(), false, &[]).is_ok());
    unsafe { std::env::remove_var("XDG_STATE_HOME") };
}

/// The tests live in a subfolder and the top folder has no command: the claim is checked with the command nearest the
/// changed files. A clean run there says nothing of a test that lives elsewhere.
#[test]
fn a_claimed_failure_in_a_subfolder_is_checked_on_main() {
    let _env = lock(&crate::testkit::ENV);
    let w = world("subclaim", false);
    // SAFETY: every test that sets the variable holds testkit::ENV; the rest only read it
    unsafe { std::env::set_var("XDG_STATE_HOME", w._tmp.0.join("state")) };
    let settled = |claim: &str| {
        crate::reports::finish(&w.team, "dev", claim, None, None);
        let at = std::time::Instant::now();
        loop {
            let c = w.review.claim_check(&w.team, "dev");
            if c["state"] != "pending" {
                break c["state"].clone();
            }
            assert!(at.elapsed() < Duration::from_secs(30), "the check never ended");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    std::fs::create_dir(w.project.join("sub")).unwrap();
    commit(&w.project, "sub/Makefile", "test:\n\t@echo 'FAILED test_retry_jitter'; exit 1\n");
    sh(&w.dev, &["merge", "-q", "main"]);
    commit(&w.dev, "sub/b", "b\n");
    assert_eq!(settled("Added b. test_retry_jitter already fails on main."), "matches");
    commit(&w.project, "sub/Makefile", "# test_total\ntest:\n\t@echo '4 passed'\n");
    assert_eq!(settled("Added b. test_total already fails on main."), "mismatch");
    assert_eq!(settled("Added b. test_elsewhere already fails on main."), "cannot_tell");
    unsafe { std::env::remove_var("XDG_STATE_HOME") };
}

// --- the person's own edits (review/edits.rs) ------------------------------------------------------------------------

fn p(w: &World) -> &str {
    w.project.to_str().unwrap()
}

fn read(w: &World, file: &str) -> String {
    std::fs::read_to_string(w.project.join(file)).unwrap_or_default()
}

fn hide_assieme(w: &World) {
    std::fs::write(w.project.join(".git/info/exclude"), ".assieme/\n").unwrap(); // as worktree::ensure does
}

/// The person's unsaved edits in README and `config.py`, and their names.
fn mine(name: &str) -> (World, Vec<String>) {
    let w = world(name, false);
    hide_assieme(&w);
    commit(&w.project, "config.py", "base\n");
    std::fs::write(w.project.join("README"), "mine\n").unwrap();
    std::fs::write(w.project.join("config.py"), "mine too\n").unwrap();
    (w, vec!["README".into(), "config.py".into()])
}

fn hook(w: &World, name: &str, script: &str) {
    let path = w.project.join(".git/hooks").join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
    std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
}

/// Every file's bytes, what is staged, what git says of the folder, and where main is. Not the bytes of `.git/index`:
/// git may write the same content again.
type FolderState = (Vec<(PathBuf, Vec<u8>)>, String, String, String);

fn state(w: &World) -> FolderState {
    let files = folder_bytes(&w.project).into_iter().filter(|(p, _)| !p.ends_with(".git/index")).collect();
    let status = sh(&w.project, &["status", "--porcelain", "--untracked-files=all"]);
    (files, sh(&w.project, &["ls-files", "-s"]), status, w.main())
}

/// `n` numbered lines, each of `changed` replaced.
fn lines(n: usize, changed: &[(usize, &str)]) -> String {
    let text = |i: usize| changed.iter().find(|(at, _)| *at == i).map_or(i.to_string(), |(_, t)| t.to_string());
    (1..=n).map(|i| text(i) + "\n").collect()
}

/// A world where main and dev both start from 60 numbered lines in `file`.
fn numbered(name: &str, file: &str) -> World {
    let w = world(name, false);
    hide_assieme(&w);
    commit(&w.project, file, &lines(60, &[]));
    sh(&w.dev, &["merge", "-q", "main"]);
    w
}

const DEVS: [(usize, &str); 8] = [
    (41, "dev 41"),
    (42, "dev 42"),
    (43, "dev 43"),
    (44, "dev 44"),
    (45, "dev 45"),
    (46, "dev 46"),
    (47, "dev 47"),
    (48, "dev 48"),
];
const MINE: [(usize, &str); 9] = [
    (41, "my 41"),
    (42, "my 42"),
    (43, "my 43"),
    (44, "my 44"),
    (45, "my 45"),
    (46, "my 46"),
    (47, "my 47"),
    (48, "my 48"),
    (55, "my 55"),
];

/// (world, the person's version of `f` as a commit, dev's).
fn both_versions(name: &str, mine: Option<String>, devs: &str) -> (World, String, String) {
    let w = numbered(name, "f");
    commit(&w.dev, "f", devs);
    match mine {
        Some(text) => std::fs::write(w.project.join("f"), text).unwrap(),
        None => std::fs::remove_file(w.project.join("f")).unwrap(),
    }
    let made = snapshot(p(&w), "main", &["f".into()], "mine").unwrap();
    let theirs = w.tip();
    (w, made, theirs)
}

#[test]
fn the_persons_edits_are_committed_and_other_staged_files_stay_staged() {
    let (w, files) = mine("commit");
    std::fs::write(w.project.join("other"), "staged\n").unwrap();
    sh(&w.project, &["add", "other"]);
    let old = w.main();
    let made = commit_edits(p(&w), &files, "Edits to README and config.py", TESTS_TIMEOUT, &|| false).unwrap();
    assert_eq!((w.main(), sh(&w.project, &["rev-parse", "main^"])), (made, old));
    assert_eq!(sh(&w.project, &["diff", "--name-only", "main^", "main"]), "README\nconfig.py");
    assert_eq!(sh(&w.project, &["status", "--porcelain"]), "A  other");
}

#[test]
fn a_failed_check_changes_no_file_index_or_branch() {
    let (w, files) = mine("failed-check");
    hook(&w, "pre-commit", "echo 'retry.py:3 unused import'; exit 1");
    let before = state(&w);
    let e = commit_edits(p(&w), &files, "m", TESTS_TIMEOUT, &|| false).unwrap_err();
    assert!(e.check && e.said.contains("unused import") && e.changed.is_empty(), "{e:?}");
    assert_eq!(state(&w), before);
}

#[test]
fn a_check_that_rewrites_a_file_and_fails_is_named() {
    let (w, files) = mine("rewrites");
    hook(&w, "pre-commit", "echo formatted > README; exit 1");
    let e = commit_edits(p(&w), &files, "m", TESTS_TIMEOUT, &|| false).unwrap_err();
    assert_eq!(e.changed, ["README"]);
    assert_eq!(read(&w, "README"), "formatted\n", "never overwritten again");
}

/// The check may also add a file it makes itself; one the person had staged in another version stays staged.
#[test]
fn a_check_that_formats_and_adds_leaves_a_clean_folder() {
    let (w, files) = mine("formats");
    hook(&w, "pre-commit", "echo formatted > README; git add README");
    commit_edits(p(&w), &files, "m", TESTS_TIMEOUT, &|| false).unwrap();
    assert_eq!(sh(&w.project, &["show", "main:README"]), "formatted");
    assert_eq!(sh(&w.project, &["status", "--porcelain"]), "");

    commit(&w.project, "made", "old\n");
    commit(&w.project, "staged", "old\n");
    std::fs::write(w.project.join("staged"), "the person's\n").unwrap();
    sh(&w.project, &["add", "staged"]);
    std::fs::write(w.project.join("README"), "mine again\n").unwrap();
    hook(&w, "pre-commit", "echo built > made; git add made; echo built > staged; git add staged");
    commit_edits(p(&w), &["README".into()], "m", TESTS_TIMEOUT, &|| false).unwrap();
    assert_eq!(sh(&w.project, &["status", "--porcelain", "--", "README", "made"]), "");
    assert_eq!(sh(&w.project, &["show", ":staged"]), "the person's", "what they staged is still there");
}

#[test]
fn a_staged_version_that_differs_is_named() {
    let (w, _) = mine("two");
    sh(&w.project, &["checkout", "-q", "--", "."]);
    for f in ["both", "g", "staged", "edited"] {
        commit(&w.project, f, "one\n");
    }
    let write = |f: &str, text: &str| std::fs::write(w.project.join(f), text).unwrap();
    for f in ["both", "staged", "n"] {
        write(f, "two\n");
        sh(&w.project, &["add", f]);
    }
    write("both", "three\n");
    write("edited", "two\n");
    std::fs::remove_file(w.project.join("n")).unwrap();
    sh(&w.project, &["rm", "-q", "--cached", "g"]);
    let all: Vec<String> = ["both", "edited", "g", "n", "staged"].map(String::from).into();
    assert_eq!(two_versions(p(&w), &all).unwrap(), ["both", "g", "n"]);
    assert_eq!(two_versions(p(&w), &all[1..2]).unwrap(), Vec::<String>::new(), "only of the files asked about");
}

#[test]
fn a_commit_stopped_at_the_limit_leaves_no_lock() {
    let (w, files) = mine("limit");
    hook(&w, "pre-commit", "sleep 5");
    let before = state(&w);
    let e = commit_edits(p(&w), &files, "m", Duration::from_secs(1), &|| false).unwrap_err();
    assert!(e.said.contains("took longer"), "{e:?}");
    assert_eq!(state(&w), before);
    let left = std::fs::read_dir(w.project.join(".git")).unwrap().flatten().map(|e| e.path());
    assert_eq!(left.filter(|p| p.extension().is_some_and(|x| x == "lock")).count(), 0);
    sh(&w.project, &["add", "README"]);
}

/// A git command of the person's own holds the index: its lock is theirs.
#[test]
fn a_lock_of_another_git_command_is_left_alone() {
    let (w, files) = mine("lock");
    let lock = w.project.join(".git/index.lock");
    std::fs::write(&lock, "").unwrap();
    commit_edits(p(&w), &files, "m", TESTS_TIMEOUT, &|| false).unwrap_err();
    assert!(lock.exists());
}

#[test]
fn a_commit_without_a_git_identity_is_made_by_assieme() {
    let _env = lock(&testkit::ENV);
    // SAFETY: every test that sets a variable holds testkit::ENV; the rest only read it
    unsafe {
        std::env::set_var("GIT_CONFIG_GLOBAL", "/dev/null");
        std::env::set_var("GIT_CONFIG_NOSYSTEM", "1");
    }
    let (w, files) = mine("nobody");
    for key in ["user.name", "user.email"] {
        sh(&w.project, &["config", "--unset", key]);
    }
    let made = commit_edits(p(&w), &files, "m", TESTS_TIMEOUT, &|| false);
    let kept = snapshot(p(&w), "main", &files, "kept");
    let by = sh(&w.project, &["log", "-1", "--format=%an", "main"]);
    unsafe {
        std::env::remove_var("GIT_CONFIG_GLOBAL");
        std::env::remove_var("GIT_CONFIG_NOSYSTEM");
    }
    assert!(made.is_ok() && kept.is_ok(), "{made:?} {kept:?}");
    assert_eq!(by, "Assieme");
}

#[test]
fn a_file_with_an_accent_in_its_name_clashes_by_name() {
    let w = numbered("accent", "é.txt");
    commit(&w.dev, "é.txt", &lines(60, &[(3, "dev")]));
    std::fs::write(w.project.join("é.txt"), lines(60, &[(3, "mine")])).unwrap();
    let mine = snapshot(p(&w), "main", &["é.txt".into()], "mine").unwrap();
    let want = [Clash { file: "é.txt".into(), lines: vec![(3, 3)] }];
    assert_eq!(clashes(p(&w), &mine, &w.tip()).unwrap(), want);
}

#[test]
fn a_commit_made_before_a_slow_post_commit_hook_is_stopped_counts() {
    let (w, files) = mine("slow-post");
    hook(&w, "post-commit", "sleep 5");
    let old = w.main();
    let made = commit_edits(p(&w), &files, "m", Duration::from_secs(1), &|| false).unwrap();
    assert_eq!((w.main(), sh(&w.project, &["rev-parse", "main^"])), (made, old));
    assert_eq!(sh(&w.project, &["status", "--porcelain"]), "");
}

#[test]
fn a_renamed_a_deleted_and_an_untracked_file_are_committed() {
    let (w, _) = mine("moves");
    sh(&w.project, &["checkout", "-q", "--", "."]);
    commit(&w.project, "gone", "g\n");
    sh(&w.project, &["mv", "config.py", "settings.py"]);
    std::fs::remove_file(w.project.join("gone")).unwrap();
    std::fs::write(w.project.join("new *.py"), "new\n").unwrap();
    let files = folder_edits(p(&w), &["new *.py".into()]).unwrap();
    assert_eq!(files, ["config.py", "gone", "new *.py", "settings.py"], "a renamed file under both its names");
    hook(&w, "pre-commit", "exit 1");
    let before = state(&w);
    commit_edits(p(&w), &files, "m", TESTS_TIMEOUT, &|| false).unwrap_err();
    assert_eq!(state(&w), before);
    assert!(before.2.contains("?? \"new *.py\""), "{}", before.2);
    std::fs::remove_file(w.project.join(".git/hooks/pre-commit")).unwrap();
    commit_edits(p(&w), &files, "m", TESTS_TIMEOUT, &|| false).unwrap();
    assert_eq!(sh(&w.project, &["status", "--porcelain"]), "");
    assert_eq!(sh(&w.project, &["ls-tree", "--name-only", "main"]), "README\nnew *.py\nsettings.py");
}

/// Assieme opened from Finder has a short PATH. The check runs as in the person's terminal: with the tools their login
/// shell finds, and with patterns that still match.
#[test]
fn a_check_finds_tools_on_the_login_path() {
    use std::os::unix::fs::PermissionsExt;
    let _env = lock(&testkit::ENV);
    let (w, files) = mine("login");
    let bin = w._tmp.0.join("bin");
    std::fs::create_dir(&bin).unwrap();
    let program = |name: &str, text: String| {
        std::fs::write(bin.join(name), text).unwrap();
        std::fs::set_permissions(bin.join(name), std::fs::Permissions::from_mode(0o755)).unwrap();
    };
    program("only-here", "#!/bin/sh\nexit 0\n".into());
    program("shell", format!("#!/bin/sh\necho __assieme_path__={}\n", bin.display()));
    let was = std::env::var_os("SHELL");
    // SAFETY: every test that sets a variable holds testkit::ENV; the rest only read it
    unsafe { std::env::set_var("SHELL", bin.join("shell")) };
    hook(&w, "pre-commit", "only-here && git diff --cached --name-only -- '*.py' | grep -q config.py");
    let made = commit_edits(p(&w), &files, "m", TESTS_TIMEOUT, &|| false);
    let path = crate::setup::person_path();
    unsafe {
        match was {
            Some(s) => std::env::set_var("SHELL", s),
            None => std::env::remove_var("SHELL"),
        }
    }
    assert!(made.is_ok(), "{made:?}");
    assert!(path.ends_with(&format!(":{}", bin.display())), "{path}");
}

#[test]
fn clashes_name_the_lines_of_the_persons_version() {
    let above = lines(60, &DEVS).replacen("5\n", "above\nabove\n5\n", 1);
    let (w, mine, theirs) = both_versions("lines", Some(lines(60, &MINE)), &above);
    assert_eq!(clashes(p(&w), &mine, &theirs).unwrap(), [Clash { file: "f".into(), lines: vec![(41, 48)] }]);
    // the person's own setting for how git writes a conflict changes no number
    sh(&w.project, &["config", "merge.conflictStyle", "diff3"]);
    assert_eq!(clashes(p(&w), &mine, &theirs).unwrap()[0].lines, [(41, 48)]);
    // one side deletes the file, the other edits it: a clash without lines
    let (w, mine, theirs) = both_versions("gone", None, &lines(60, &DEVS));
    assert_eq!(clashes(p(&w), &mine, &theirs).unwrap(), [Clash { file: "f".into(), lines: vec![] }]);
    // the person deleted the lines the agent changed: there is no line of theirs to name
    let cut = (1..=60).filter(|i| !(41..=48).contains(i)).map(|i| format!("{i}\n")).collect();
    let (w, mine, theirs) = both_versions("cut", Some(cut), &lines(60, &DEVS));
    assert_eq!(clashes(p(&w), &mine, &theirs).unwrap(), [Clash { file: "f".into(), lines: vec![] }]);
    // other lines of the same file are no clash
    let (w, mine, theirs) = both_versions("apart", Some(lines(60, &[(3, "mine")])), &lines(60, &DEVS));
    assert_eq!(clashes(p(&w), &mine, &theirs).unwrap(), []);
}

#[test]
fn a_snapshot_changes_no_file_index_or_branch_and_is_kept() {
    let (w, files) = mine("snap");
    sh(&w.project, &["add", "README"]);
    let before = state(&w);
    let made = snapshot(p(&w), "main", &files, "kept").unwrap();
    keep(p(&w), &w.team, "dev", &made).unwrap();
    assert_eq!(state(&w), before);
    assert_eq!(sh(&w.project, &["show", &format!("{made}:config.py")]), "mine too");
    assert_eq!(sh(&w.project, &["for-each-ref", "--format=%(objectname)", "refs/assieme/edits/snap/dev/"]), made);
}

/// git overwrites an ignored file without a word, also one that stands where a merge writes a folder, or in a folder
/// where it writes a file.
#[test]
fn ignored_files_a_merge_would_write_over_are_edits() {
    let (w, _) = mine("ignored");
    sh(&w.project, &["checkout", "-q", "--", "."]);
    std::fs::write(w.project.join(".git/info/exclude"), ".assieme/\n.env\nbuild\ndist\nREADME\n").unwrap();
    std::fs::write(w.project.join(".env"), "KEY=mine\n").unwrap();
    std::fs::write(w.project.join("build"), "a file\n").unwrap();
    std::fs::create_dir(w.project.join("dist")).unwrap();
    std::fs::write(w.project.join("dist/a"), "a\n").unwrap();
    let edits = |f: &[&str]| folder_edits(p(&w), &f.iter().map(|f| f.to_string()).collect::<Vec<_>>()).unwrap();
    assert_eq!(edits(&[".env", "build/x", "dist", "README"]), [".env", "build", "dist/a"]);
    assert_eq!(edits(&["Readme"]), Vec::<String>::new(), "another spelling of a tracked file on a Mac's disk");
    assert_eq!(edits(&[]), Vec::<String>::new());
}

/// The person's unsaved edits in README and config.py, and `dev`'s work in new.py.
fn mine_and_work(name: &str) -> (World, Vec<String>) {
    let (w, files) = mine(name);
    commit(&w.dev, "new.py", "dev\n");
    (w, files)
}

fn now(w: &World) -> (String, String, String) {
    (w.main(), sh(&w.project, &["status", "--porcelain", "--untracked-files=all"]), read(w, "README"))
}

#[test]
fn a_merge_commits_the_listed_edits_and_one_undo_reverses_both() {
    let (w, files) = mine_and_work("both");
    let before = now(&w);
    assert_eq!(w.review.folder_edits(&w.team, "dev").unwrap(), json!({"files": files, "ignored": [], "clashes": []}));
    let done = w.merge_with(&files).unwrap();
    assert_eq!(done["committed"], json!(["README", "config.py"]));
    let log = sh(&w.project, &["log", "--first-parent", "--format=%s", "-2"]);
    assert_eq!(log, format!("Merge dev's work (assieme/{}/dev)\nEdits to README and config.py", w.team));
    assert_eq!(sh(&w.project, &["status", "--porcelain"]), "");
    let logged = std::fs::read_to_string(w.review.log.as_ref().unwrap()).unwrap();
    assert!(logged.contains("Your edits in README and config.py were committed first."), "{logged}");
    w.review.undone(done["undo"].as_str().unwrap()).unwrap();
    assert_eq!(now(&w), before);
}

#[test]
fn edits_the_sheet_did_not_list_are_never_committed() {
    let (w, files) = mine_and_work("list");
    std::fs::write(w.project.join("later.py"), "typed after the sheet opened\n").unwrap();
    sh(&w.project, &["add", "later.py"]);
    let before = state(&w);
    assert!(w.merge_with(&files).unwrap_err().message.starts_with("Your edits changed since."));
    assert_eq!(state(&w), before);
}

/// dev's work and the person's unsaved edits both change lines 41 to 48 of retry.py.
fn same_lines_world(name: &str) -> (World, Vec<String>) {
    let w = numbered(name, "retry.py");
    commit(&w.dev, "retry.py", &lines(60, &DEVS));
    std::fs::write(w.project.join("retry.py"), lines(60, &MINE[..8])).unwrap();
    (w, vec!["retry.py".into()])
}

#[test]
fn the_same_lines_are_named_and_neither_step_runs() {
    let (w, files) = same_lines_world("same");
    let before = state(&w);
    let clash = json!([{"file": "retry.py", "lines": [[41, 48]]}]);
    assert_eq!(w.review.folder_edits(&w.team, "dev").unwrap()["clashes"], clash);
    let e = w.merge_with(&files).unwrap_err();
    assert_eq!(e.message, "Your uncommitted edits and dev's work change the same lines in retry.py.");
    assert_eq!(state(&w), before);
}

#[test]
fn a_staged_version_that_differs_stops_the_merge() {
    let (w, files) = mine_and_work("staged");
    sh(&w.project, &["add", "README"]);
    std::fs::write(w.project.join("README"), "mine, later\n").unwrap();
    let before = state(&w);
    let says = "`README` has a staged version that differs from the file. Commit or unstage it, then merge again.";
    assert_eq!(w.merge_with(&files).unwrap_err().message, says);
    assert_eq!(state(&w), before);
}

#[test]
fn an_ignored_file_the_merge_would_write_is_an_edit() {
    let w = world("env", false);
    std::fs::write(w.dev.join(".env"), "KEY=dev\n").unwrap();
    sh(&w.dev, &["add", "-f", ".env"]);
    sh(&w.dev, &["commit", "-q", "-m", "env"]);
    std::fs::write(w.project.join(".git/info/exclude"), ".assieme/\n.env\n").unwrap();
    std::fs::write(w.project.join(".env"), "KEY=mine\n").unwrap();
    let watched = w.review.folder_edits(&w.team, "dev").unwrap();
    assert_eq!(watched, json!({"files": [".env"], "ignored": [".env"], "clashes": []}));
    let before = state(&w);
    w.merge().unwrap_err();
    let e = w.merge_with(&[".env".into()]).unwrap_err();
    assert_eq!(e.message, NOT_TAKEN);
    assert_eq!((state(&w), read(&w, ".env")), (before, "KEY=mine\n".into()));
    assert_eq!(sh(&w.project, &["for-each-ref", "refs/assieme/edits"]), "", "nor in a copy git keeps");
}

const NOT_TAKEN: &str =
    "This merge changes `.env`, which git ignores in your project folder. Move it, then merge again.";

/// Every object git holds in the project folder.
fn objects(w: &World) -> String {
    sh(&w.project, &["cat-file", "--batch-all-objects", "--batch-check"])
}

/// Refused forced or not, asked to commit `files` or not, with no file, index, ref or object changed.
fn not_taken(w: &World, files: &[&str], says: &str) {
    let all = |w: &World| (state(w), folder_bytes(&w.dev), sh(&w.project, &["for-each-ref"]), objects(w));
    let files: Vec<String> = files.iter().map(|f| f.to_string()).collect();
    w.tested("dev", "good");
    let before = all(w);
    for force in [false, true] {
        for commit in [&[][..], &files] {
            let e = w.review.merged(&w.team, "dev", &w.tip(), force, commit).err().map(|e| e.message);
            assert_eq!(e.as_deref(), Some(says), "force {force}, commit {commit:?}");
            assert_eq!(all(w), before, "force {force}, commit {commit:?}");
        }
    }
    assert_eq!(w.review.folder_edits(&w.team, "dev").unwrap()["ignored"], json!(files));
}

/// Files git ignores never reach a merge (owner, 24 Dec).
#[test]
fn a_merge_never_takes_a_file_git_ignores() {
    for by in ["exclude", "gitignore", "global"] {
        let w = world(&format!("not-taken-{by}"), false);
        hide_assieme(&w);
        also_ignored(&w, &[".env"], by);
        not_taken(&w, &[".env"], NOT_TAKEN);
    }
    let w = world("not-taken-two", false);
    hide_assieme(&w);
    also_ignored(&w, &["a.env", "b.env"], "exclude");
    let says = "This merge changes `a.env` and `b.env`, which git ignores in your project folder. Move them, then \
                merge again.";
    not_taken(&w, &["a.env", "b.env"], says);
    let w = world("not-taken-four", false);
    hide_assieme(&w);
    also_ignored(&w, &["a.env", "b.env", "c.env", "d.env"], "exclude");
    let says = "This merge changes `a.env`, `b.env`, `c.env` and 1 more, which git ignores in your project folder. \
                Move them, then merge again.";
    not_taken(&w, &["a.env", "b.env", "c.env", "d.env"], says);
}

/// With `* merge=union` two versions of a file never clash, so git took both.
#[test]
fn an_ignored_file_is_not_taken_when_git_joins_both_versions() {
    let w = world("not-taken-union", false);
    hide_assieme(&w);
    commit(&w.project, ".gitattributes", "* merge=union\n");
    sh(&w.dev, &["merge", "-q", "main"]);
    also_ignored(&w, &[".env"], "exclude");
    not_taken(&w, &[".env"], NOT_TAKEN);
}

/// Saved for the team while git did not ignore it yet; `mine` is the person's copy now.
fn saved_then_ignored(name: &str, mine: &str) -> World {
    let w = world(name, false);
    hide_assieme(&w);
    std::fs::write(w.project.join("README"), "mine\n").unwrap();
    std::fs::write(w.project.join("notes"), lines(60, &[])).unwrap();
    crate::setup::folder_save(p(&w)).unwrap();
    sh(&w.dev, &["reset", "-q", "--hard", "assieme/start"]); // as worktree::ensure starts the agent's copy
    commit(&w.dev, "notes", &lines(60, &[(5, "dev")]));
    std::fs::write(w.project.join(".git/info/exclude"), ".assieme/\nnotes\n").unwrap();
    std::fs::write(w.project.join("notes"), mine).unwrap();
    w
}

#[test]
fn a_file_saved_for_the_team_and_then_ignored_is_not_taken() {
    let w = saved_then_ignored("not-taken-saved", &lines(60, &[(50, "mine")]));
    not_taken(&w, &["notes"], &NOT_TAKEN.replace(".env", "notes"));
    let w = saved_then_ignored("not-taken-same", &lines(60, &[]));
    not_taken(&w, &["notes"], &NOT_TAKEN.replace(".env", "notes"));
}

/// The merge also deleted the person's file here.
#[test]
fn an_ignored_file_main_stopped_tracking_is_not_taken() {
    let w = world("not-taken-untracked", false);
    hide_assieme(&w);
    commit(&w.project, ".env", "KEY=mine\n");
    sh(&w.dev, &["merge", "-q", "main"]);
    sh(&w.project, &["rm", "-q", "--cached", ".env"]);
    sh(&w.project, &["commit", "-q", "-m", "stop tracking"]);
    std::fs::write(w.project.join(".git/info/exclude"), ".assieme/\n.env\n").unwrap();
    sh(&w.dev, &["rm", "-q", ".env"]);
    sh(&w.dev, &["commit", "-q", "-m", "delete"]);
    not_taken(&w, &[".env"], NOT_TAKEN);
    assert_eq!(read(&w, ".env"), "KEY=mine\n");
}

/// The person stopped tracking the file and has not committed that yet: committing their edits would add it again.
#[test]
fn an_ignored_file_taken_out_of_the_index_is_not_taken() {
    let w = world("not-taken-staged", false);
    hide_assieme(&w);
    commit(&w.project, ".env", "KEY=old\n");
    sh(&w.dev, &["merge", "-q", "main"]);
    commit(&w.dev, "new.py", "dev\n");
    std::fs::write(w.project.join(".env"), "KEY=mine\n").unwrap();
    sh(&w.project, &["rm", "-q", "--cached", ".env"]);
    std::fs::write(w.project.join(".git/info/exclude"), ".assieme/\n.env\n").unwrap();
    not_taken(&w, &[".env"], NOT_TAKEN);
}

#[test]
fn looking_never_copies_an_ignored_file_into_git() {
    let (w, _) = same_lines_world("looking-env");
    let clashes = w.review.folder_edits(&w.team, "dev").unwrap()["clashes"].clone();
    assert_eq!(clashes[0]["file"], "retry.py");
    also_ignored(&w, &[".env"], "exclude");
    let blob = sh(&w.project, &["hash-object", ".env"]);
    let looked = w.review.folder_edits(&w.team, "dev").unwrap();
    assert!(!objects(&w).contains(&blob), "the person's .env is in git");
    assert_eq!((&looked["ignored"], &looked["clashes"]), (&json!([".env"]), &clashes));
    assert!(looked["files"].as_array().unwrap().contains(&json!(".env")), "{looked}");

    // only the ignored file: no object at all
    let w = world("looking-only", false);
    hide_assieme(&w);
    also_ignored(&w, &[".env"], "exclude");
    let before = objects(&w);
    let looked = w.review.folder_edits(&w.team, "dev").unwrap();
    assert_eq!(looked, json!({"files": [".env"], "ignored": [".env"], "clashes": []}));
    w.review.get(&w.team, "dev", false, false).unwrap();
    assert_eq!(objects(&w), before);
}

/// A tracked file that matches a pattern is not ignored, and an untracked one without a pattern is the person's work.
#[test]
fn other_edits_are_still_committed_before_a_merge() {
    let (w, mut files) = mine_and_work("still-taken");
    commit(&w.dev, "notes", "both\n");
    std::fs::write(w.project.join("notes"), "both\n").unwrap();
    std::fs::write(w.project.join(".git/info/exclude"), ".assieme/\nREADME\n").unwrap();
    files.push("notes".into());
    let looked = w.review.folder_edits(&w.team, "dev").unwrap();
    assert_eq!(looked, json!({"files": files, "ignored": [], "clashes": []}));
    w.merge_with(&files).unwrap();
    assert_eq!(["README", "config.py", "notes"].map(|f| read(&w, f)), ["mine\n", "mine too\n", "both\n"]);
    assert_eq!(sh(&w.project, &["show", "main:README"]), "mine");
    assert_eq!(sh(&w.project, &["status", "--porcelain"]), "");
}

#[test]
fn a_merge_stopped_after_the_commit_makes_the_edits_uncommitted_again() {
    let (w, files) = mine_and_work("stopped");
    commit(&w.project, "other.py", "x\n");
    hook(&w, "pre-merge-commit", "exit 1");
    let before = state(&w);
    assert!(w.merge_with(&files).unwrap_err().message.starts_with("Couldn't merge"));
    assert_eq!(state(&w), before);
    let kept = sh(&w.project, &["for-each-ref", "--format=%(objectname)", "refs/assieme/edits/stopped/dev/"]);
    assert_eq!(sh(&w.project, &["show", &format!("{kept}:README")]), "mine", "a copy from before is kept");

    // a check that changes a file the sheet did not list: the merge would go over it
    std::fs::remove_file(w.project.join(".git/hooks/pre-merge-commit")).unwrap();
    hook(&w, "pre-commit", "echo formatted > other.py");
    assert_eq!(w.merge_with(&files).unwrap_err().message, "Your edits changed since.");
    let edits = "M README\n M config.py\n M other.py";
    assert_eq!((w.main(), sh(&w.project, &["status", "--porcelain"])), (before.3, edits.into()));
}

#[test]
fn a_failed_check_refuses_the_merge_with_its_words() {
    let (w, files) = mine_and_work("check");
    hook(&w, "pre-commit", "echo 'retry.py:3 unused import'; exit 1");
    let before = state(&w);
    let e = w.merge_with(&files).unwrap_err();
    assert_eq!(
        (e.message.as_str(), e.detail.as_str()),
        ("Your edits could not be committed.", "retry.py:3 unused import")
    );
    assert_eq!(state(&w), before);
    hook(&w, "pre-commit", "echo formatted > README; exit 1");
    let e = w.merge_with(&files).unwrap_err();
    assert_eq!(e.message, "Your edits could not be committed. Changed: README.");
    assert_eq!((w.main(), read(&w, "README")), (before.3, "formatted\n".into()));
    std::fs::remove_file(w.project.join(".git/hooks/pre-commit")).unwrap();
    std::fs::write(w.project.join(".git/index.lock"), "").unwrap();
    assert_eq!(w.merge_with(&files).unwrap_err().message, "Git could not commit your edits.");
}

#[test]
fn a_persons_own_merge_under_way_is_never_committed_into() {
    let (w, files) = mine_and_work("own-merge");
    for marker in ["MERGE_HEAD", "CHERRY_PICK_HEAD"] {
        std::fs::write(w.project.join(".git").join(marker), w.main()).unwrap();
        let before = state(&w);
        let e = w.merge_with(&files).unwrap_err();
        assert!(e.message.contains("in the middle of a merge"), "{marker}: {}", e.message);
        assert_eq!(state(&w), before, "{marker}");
        std::fs::remove_file(w.project.join(".git").join(marker)).unwrap();
    }
}

#[test]
fn saved_edits_and_later_ones_go_in_together() {
    let w = saved_world("together");
    std::fs::write(w.project.join("a.py"), "later\n").unwrap();
    sh(&w.project, &["add", "-N", "a.py"]);
    let before = (state(&w).0, w.main());
    let files = vec!["a.py".to_string()];
    assert_eq!(w.review.folder_edits(&w.team, "dev").unwrap(), json!({"files": files, "ignored": [], "clashes": []}));
    let done = w.merge_with(&files).unwrap();
    assert_eq!((done["committed"].clone(), sh(&w.project, &["status", "--porcelain"])), (json!(files), "".into()));
    assert_eq!((read(&w, "README"), read(&w, "a.py")), ("mine, then dev\n".into(), "later\n".into()));
    w.review.undone(done["undo"].as_str().unwrap()).unwrap();
    assert_eq!((state(&w).0, w.main()), before);
    assert_eq!(sh(&w.project, &["status", "--porcelain"]), "M README\n D gone\n?? a.py\n?? new");
}

/// dev changed lines 41 to 48 of `f` and its work is merged; the merge's undo id.
fn merged_f(name: &str) -> (World, String) {
    let w = numbered(name, "f");
    commit(&w.dev, "f", &lines(60, &DEVS));
    let id = w.merge().unwrap()["undo"].as_str().unwrap().to_string();
    (w, id)
}

fn edit_line(w: &World, file: &str, n: usize, text: &str) {
    let old = read(w, file);
    let new = old.lines().enumerate().map(|(i, l)| if i + 1 == n { text } else { l }.to_string() + "\n");
    std::fs::write(w.project.join(file), new.collect::<String>()).unwrap();
}

fn line(w: &World, file: &str, n: usize) -> String {
    read(w, file).lines().nth(n - 1).unwrap().to_string()
}

#[test]
fn undo_keeps_edits_made_after_the_merge() {
    let (w, id) = merged_f("newer");
    let old = sh(&w.project, &["rev-parse", "main^"]);
    edit_line(&w, "f", 3, "mine, after the merge");
    std::fs::write(w.project.join("made"), "staged, new\n").unwrap();
    sh(&w.project, &["add", "made"]);
    let out = w.review.undone(&id).unwrap().0;
    assert_eq!(out["kept"], json!(["f", "made"]));
    assert_eq!((line(&w, "f", 3), line(&w, "f", 41)), ("mine, after the merge".into(), "41".into()));
    assert_eq!((w.main(), sh(&w.project, &["status", "--porcelain"])), (old, "M f\n?? made".into()));
    assert!(w.branch_exists());
    let kept = sh(&w.project, &["for-each-ref", "--format=%(objectname)", "refs/assieme/edits/newer/dev/"]);
    assert!(sh(&w.project, &["show", &format!("{kept}:f")]).contains("mine, after the merge"), "a copy is kept");
}

#[test]
fn undo_over_the_same_lines_changes_no_file_and_names_them() {
    let (w, id) = merged_f("same-lines");
    edit_line(&w, "f", 43, "mine, on dev's line");
    let before = state(&w);
    let out = w.review.undone(&id).unwrap().0;
    assert_eq!(out["clashes"][0]["file"], "f");
    assert_eq!(state(&w), before);
    assert!(!w.branch_exists());
    edit_line(&w, "f", 43, "dev 43"); // taken back: the undo is still there
    assert_eq!(w.review.undone(&id).unwrap().0["clashes"], Value::Null);
}

#[test]
fn undo_refuses_a_file_with_two_versions() {
    let (w, id) = merged_f("undo-two");
    edit_line(&w, "f", 3, "staged");
    sh(&w.project, &["add", "f"]);
    edit_line(&w, "f", 3, "and edited again");
    let before = state(&w);
    let says = "`f` has a staged version that differs from the file. Commit or unstage it, then undo again.";
    assert_eq!(w.review.undone(&id).unwrap_err().message, says);
    assert_eq!(state(&w), before);
}

/// `git update-index --skip-worktree` and `--assume-unchanged` hide a file's local edits from git.
#[test]
fn hidden_files_stay_hidden() {
    let w = numbered("hidden", "f");
    for f in ["é skipped", "assumed"] {
        commit(&w.project, f, "theirs\n");
    }
    sh(&w.dev, &["merge", "-q", "main"]);
    commit(&w.dev, "f", &lines(60, &DEVS));
    let id = w.merge().unwrap()["undo"].as_str().unwrap().to_string();
    for (f, hide) in [("é skipped", "--skip-worktree"), ("assumed", "--assume-unchanged")] {
        std::fs::write(w.project.join(f), "mine, hidden\n").unwrap();
        sh(&w.project, &["update-index", hide, f]);
    }
    let marks = || sh(&w.project, &["-c", "core.quotepath=off", "ls-files", "-v"]);
    assert!(marks().contains("S é skipped") && marks().contains("h assumed"), "{}", marks());
    edit_line(&w, "f", 3, "mine, after the merge");
    assert_eq!(w.review.undone(&id).unwrap().0["kept"], json!(["f"]));
    assert!(marks().contains("S é skipped") && marks().contains("h assumed"), "{}", marks());
    assert_eq!((read(&w, "é skipped"), read(&w, "assumed")), ("mine, hidden\n".into(), "mine, hidden\n".into()));
}

#[test]
fn an_undo_stopped_half_way_finishes_when_asked_again() {
    let (w, id) = merged_f("half");
    edit_line(&w, "f", 3, "mine, after the merge");
    let (new, old) = (w.main(), sh(&w.project, &["rev-parse", "main^"]));
    let stop = || Err("stopped".to_string());
    assert_eq!(carry(p(&w), &new, &old, "refs/assieme/edits/half/dev/1", &stop).unwrap_err(), "stopped");
    assert_eq!((w.main(), line(&w, "f", 41)), (new, "41".into()), "the files are ready, main is not");
    w.review.undone(&id).unwrap();
    assert_eq!((line(&w, "f", 3), line(&w, "f", 41)), ("mine, after the merge".into(), "41".into()));
    assert_eq!((w.main(), sh(&w.project, &["status", "--porcelain"])), (old, "M f".into()));
}

#[test]
fn undo_after_committed_edits_keeps_newer_ones_too() {
    for staged in [false, true] {
        let (w, files) = mine_and_work(&format!("newer-too-{staged}"));
        let old = w.main();
        let id = w.merge_with(&files).unwrap()["undo"].as_str().unwrap().to_string();
        std::fs::write(w.project.join("README"), "mine, and more\n").unwrap();
        if staged {
            sh(&w.project, &["add", "README"]);
        }
        w.review.undone(&id).unwrap();
        assert_eq!((w.main(), sh(&w.project, &["status", "--porcelain"])), (old, "M README\n M config.py".into()));
        assert_eq!((read(&w, "README"), read(&w, "config.py")), ("mine, and more\n".into(), "mine too\n".into()));
    }
}

#[test]
fn an_untracked_file_in_the_way_stops_undo() {
    let w = world("in-the-way", false);
    commit(&w.project, "gone", "old\n");
    sh(&w.dev, &["merge", "-q", "main"]);
    sh(&w.dev, &["rm", "-q", "gone"]);
    sh(&w.dev, &["commit", "-q", "-m", "rm"]);
    std::fs::write(w.project.join(".git/info/exclude"), ".assieme/\ngone\n").unwrap();
    let id = w.merge().unwrap()["undo"].as_str().unwrap().to_string();
    std::fs::write(w.project.join("gone"), "mine, ignored\n").unwrap();
    let before = state(&w);
    let says = "`gone` in your project folder is in the way. Move it, then undo again.";
    assert_eq!(w.review.undone(&id).unwrap_err().message, says);
    assert_eq!(state(&w), before);
}

/// Carrying the edits over ends with a reset, which would forget a merge of the person's own.
#[test]
fn undo_waits_for_a_merge_of_the_persons_own() {
    let (w, id) = merged_f("undo-merge");
    edit_line(&w, "f", 3, "mine");
    std::fs::write(w.project.join(".git/MERGE_HEAD"), w.main()).unwrap();
    let before = state(&w);
    let e = w.review.undone(&id).unwrap_err();
    assert_eq!(e.message, "Your main checkout is in the middle of a merge or rebase. Finish it, then undo again.");
    assert_eq!(state(&w), before);
    assert!(w.project.join(".git/MERGE_HEAD").exists());
}

/// Undo in Activity: over the same lines it is not done, says so, and the board and the log stay as they are.
#[test]
fn an_undo_from_activity_passes_on_what_it_kept_and_what_clashed() {
    let _env = lock(&testkit::ENV);
    let w = numbered("from-activity", "g");
    commit(&w.dev, "g", &lines(60, &DEVS));
    // SAFETY: every test that sets a variable holds testkit::ENV; the rest only read it
    unsafe { std::env::set_var("XDG_STATE_HOME", w._tmp.0.join("state")) };
    let card = tasks::add(&w.team, "Fix g", Some("dev"), "you", None).unwrap()["id"].as_str().unwrap().to_string();
    tasks::r#move(&w.team, &card, "doing", None, false, None).unwrap();
    let status = || {
        let board = tasks::board(&w.team);
        board["cards"].as_array().unwrap().iter().find(|c| c["id"] == *card).unwrap()["status"].clone()
    };
    w.tested("dev", "good");
    let id = w.review.merge(&w.team, "dev", &w.tip(), false, &[]).unwrap()["undo"].as_str().unwrap().to_string();
    let mut again = Review::new(w.review.rt.clone(), w.review.teams.clone());
    again.log = w.review.log.clone();
    crate::activity::register_merge(Arc::new(again));
    let undo = || crate::activity::undo(&id, &w.review.rt, w.review.log.as_deref(), None);
    let rows = || std::fs::read_to_string(w.review.log.as_ref().unwrap()).unwrap();

    edit_line(&w, "g", 43, "mine, on dev's line");
    let before = rows();
    let clashes = json!([{"file": "g", "lines": [[41, 48]]}]);
    let says = "Not undone: your edits change the same lines in g.";
    assert_eq!(undo(), json!({"ok": false, "detail": says, "clashes": clashes}));
    assert_eq!((rows(), status()), (before, json!("done")));

    edit_line(&w, "g", 43, "dev 43");
    edit_line(&w, "g", 3, "mine");
    assert_eq!(undo(), json!({"ok": true, "detail": "", "kept": ["g"]}));
    assert_eq!(status(), "doing");
    unsafe { std::env::remove_var("XDG_STATE_HOME") };
}

/// A discard takes its task back to To do, a finding's own from Done too; its Undo in Activity puts them back.
#[test]
fn undo_of_a_discard_puts_its_tasks_back() {
    let _env = lock(&testkit::ENV);
    let w = world("discard-board", false);
    // SAFETY: every test that sets a variable holds testkit::ENV; the rest only read it
    unsafe { std::env::set_var("XDG_STATE_HOME", w._tmp.0.join("state")) };
    commit(&w.dev, "work.txt", "done\n");
    let found = json!({"title": "Slow", "priority": "high", "file": "README", "line": 1, "explanation": "It is."});
    crate::findings::report(&w.team, "critic", &[w.dev.to_str().unwrap()], &found, None).unwrap();
    let add = || tasks::add(&w.team, "Fix: Slow", Some("dev"), "you", None);
    crate::findings::link(&w.team, 1, add).unwrap();
    add().unwrap();
    tasks::r#move(&w.team, "1", "done", None, false, None).unwrap();
    tasks::r#move(&w.team, "2", "done", None, false, None).unwrap();
    let states = || {
        let cards = tasks::board(&w.team)["cards"].clone();
        [0, 1].map(|i| cards[i]["status"].as_str().unwrap().to_string())
    };
    let id = w.review.discard(&w.team, "dev", &w.tip()).unwrap()["undo"].as_str().unwrap().to_string();
    assert_eq!(states(), ["todo", "done"], "only a finding's task leaves Done");
    let mut again = Review::new(w.review.rt.clone(), w.review.teams.clone());
    again.log = w.review.log.clone();
    crate::activity::register_merge(Arc::new(again));
    let undone = crate::activity::undo(&id, &w.review.rt, w.review.log.as_deref(), None);
    assert_eq!(undone, json!({"ok": true, "detail": ""}));
    let rows = crate::activity::list_rows(None, "all", w.review.log.as_deref(), None)["rows"].clone();
    assert_eq!(rows[0]["title"], "You undid the discard of dev's work", "{rows}");
    assert_eq!(states(), ["done", "done"]);
    unsafe { std::env::remove_var("XDG_STATE_HOME") };
}

#[test]
fn show_line_opens_only_a_tracked_file_of_the_project() {
    let _env = lock(&testkit::ENV);
    let (w, _) = mine("show");
    std::fs::write(w.project.join("loose"), "x").unwrap();
    let (bin, said) = (w._tmp.0.join("bin"), w._tmp.0.join("said"));
    std::fs::create_dir(&bin).unwrap();
    std::fs::write(bin.join("cursor"), format!("#!/bin/sh\necho \"$@\" > '{}'\n", said.display())).unwrap();
    std::fs::set_permissions(bin.join("cursor"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let was = std::env::var("PATH").unwrap();
    // SAFETY: every test that sets a variable holds testkit::ENV; the rest only read it
    unsafe { std::env::set_var("PATH", format!("{}:{was}", bin.display())) };
    let show = |path: &str| w.review.show_line(&w.team, path, 41);
    let shown = show("config.py");
    for path in ["loose", "missing", "", ".", "../secret", "/etc/hosts", "*.py"] {
        assert_eq!(show(path).unwrap_err().message, "That file isn't in this project.", "{path}");
    }
    // a project below the root of its repository: the review's paths start at that root
    std::fs::create_dir(w.project.join("app")).unwrap();
    let file = w.review.teams.join(&w.team).join("team.toml");
    std::fs::write(file, format!("project = {:?}\n", w.project.join("app").display())).unwrap();
    let below = show("config.py");
    unsafe { std::env::set_var("PATH", was) };
    assert_eq!((shown.unwrap(), below.unwrap()), (json!({"ok": true}), json!({"ok": true})));
    let opened = format!("--goto {}/config.py:41", sh(&w.project, &["rev-parse", "--show-toplevel"]));
    assert_eq!(std::fs::read_to_string(said).unwrap().trim(), opened);
}

/// As the agent: resolve the file, add it, and end the merge Assieme started.
fn settle(dev: &Path, file: &str, text: &str) {
    std::fs::write(dev.join(file), text).unwrap();
    sh(dev, &["add", file]);
    sh(dev, &["commit", "-q", "--no-edit"]);
}

#[test]
fn an_agent_fits_its_work_around_the_persons_edits() {
    let (w, _) = same_lines_world("mine");
    let before = state(&w);
    let asked = w.review.start_resolving(&w.team, "dev", true).unwrap();
    let says = "Your work and the person's own uncommitted edits change the same lines in retry.py. Assieme has started \
                merging their version into your copy, so git status lists the files to resolve. Keep their edits and fit \
                your work around them, remove the conflict markers, and run the tests. Then git add those files and run \
                git commit --no-edit. Don't run git merge: it is blocked for you.";
    assert_eq!(asked.text, says);
    assert_eq!(state(&w), before, "the person's folder is only read");
    assert!(std::fs::read_to_string(w.dev.join("retry.py")).unwrap().contains("<<<<<<<"));
    settle(&w.dev, "retry.py", "mine and dev's\n");
    assert_eq!(w.review.folder_edits(&w.team, "dev").unwrap()["files"], json!([]), "no sheet the second time");
    let done = w.merge().unwrap();
    assert_eq!(read(&w, "retry.py"), "mine and dev's\n");
    w.review.undone(done["undo"].as_str().unwrap()).unwrap();
    assert_eq!(state(&w), before);
}

#[test]
fn edits_made_after_asking_are_committed_like_any_other() {
    let (w, files) = same_lines_world("after-asking");
    w.review.start_resolving(&w.team, "dev", true).unwrap();
    let resolved: Vec<_> = MINE[..8].iter().map(|(at, _)| (*at, "both")).collect();
    settle(&w.dev, "retry.py", &lines(60, &resolved));
    edit_line(&w, "retry.py", 3, "mine, later");
    let before = now(&w);
    assert_eq!(w.review.folder_edits(&w.team, "dev").unwrap(), json!({"files": files, "ignored": [], "clashes": []}));
    let done = w.merge_with(&files).unwrap();
    let want = [&resolved[..], &[(3, "mine, later")]].concat();
    assert_eq!(read(&w, "retry.py"), lines(60, &want));
    w.review.undone(done["undo"].as_str().unwrap()).unwrap();
    assert_eq!(now(&w), before);
}

/// The team started from a line the person had saved, and dev changed that line: no clash. A line both changed since is.
#[test]
fn a_team_that_started_from_saved_edits_has_no_false_conflict() {
    let w = numbered("no-false", "f");
    std::fs::write(w.project.join("new"), "saved too\n").unwrap();
    edit_line(&w, "f", 10, "saved");
    crate::setup::folder_save(p(&w)).unwrap();
    sh(&w.dev, &["reset", "-q", "--hard", "assieme/start"]);
    commit(&w.dev, "f", &lines(60, &[(10, "saved, then dev")]));
    edit_line(&w, "f", 30, "mine, since");
    assert_eq!(w.review.folder_edits(&w.team, "dev").unwrap()["clashes"], json!([]));
    let e = w.review.start_resolving(&w.team, "dev", true).unwrap_err();
    assert_eq!(e.message, "dev's work no longer conflicts with your edits.");

    commit(&w.dev, "f", &lines(60, &[(10, "saved, then dev"), (50, "dev")]));
    edit_line(&w, "f", 50, "mine");
    let before = state(&w);
    w.review.start_resolving(&w.team, "dev", true).unwrap();
    let merging = std::fs::read_to_string(w.dev.join("f")).unwrap();
    assert_eq!(merging.matches("<<<<<<<").count(), 1, "{merging}");
    assert!(merging.contains("saved, then dev\n") && merging.contains("mine, since\n"));
    let both = lines(60, &[(10, "saved, then dev"), (30, "mine, since"), (50, "both")]);
    settle(&w.dev, "f", &both);
    assert_eq!(w.review.folder_edits(&w.team, "dev").unwrap()["files"], json!([]), "also not for the file saved first");
    let done = w.merge().unwrap();
    assert_eq!((read(&w, "f"), read(&w, "new")), (both, "saved too\n".into()));
    w.review.undone(done["undo"].as_str().unwrap()).unwrap();
    assert_eq!(state(&w), before);
}

#[test]
fn a_staged_version_that_differs_is_not_sent_to_an_agent() {
    let (w, _) = same_lines_world("ask-staged");
    sh(&w.project, &["add", "retry.py"]);
    edit_line(&w, "retry.py", 3, "and edited again");
    let e = w.review.start_resolving(&w.team, "dev", true).unwrap_err();
    assert!(e.message.starts_with("`retry.py` has a staged version that differs"), "{}", e.message);
    assert_eq!(sh(&w.dev, &["status", "--porcelain"]), "");
}

fn got(w: &World) -> Value {
    w.review.get(&w.team, "dev", false, false).unwrap()
}

/// dev's copy in the middle of a merge of main, with conflict markers in README.
fn conflicted_copy(name: &str, state: Option<&str>) -> World {
    let w = world_as(name, state);
    commit(&w.dev, "README", "dev\n");
    commit(&w.project, "README", "main\n");
    let merge = Command::new("git").arg("-C").arg(&w.dev).args(["merge", "-q", "main"]).output().unwrap();
    assert!(!merge.status.success());
    w
}

#[test]
fn a_stopped_agents_unsaved_edits_are_committed_for_review() {
    let w = world("left", false);
    commit(&w.dev, "a", "a\n");
    assert_eq!(got(&w)["unsaved"], Value::Null);
    std::fs::write(w.dev.join("a"), "a, changed\n").unwrap();
    std::fs::write(w.dev.join("new"), "new\n").unwrap();
    assert_eq!(got(&w)["unsaved"], "commit");
    let said = check_of(&w, "uncommitted").unwrap();
    assert_eq!((&said["state"], &said["text"]), (&json!("bad"), &json!("dev has uncommitted edits in its copy")));
    assert_eq!(got(&w)["copy_on"], Value::Null);
    let own = sh(&w.dev, &["branch", "--show-current"]);
    sh(&w.dev, &["checkout", "-q", "-b", "side"]);
    assert_eq!((&got(&w)["copy_on"], &got(&w)["unsaved"]), (&json!("side"), &Value::Null));
    sh(&w.dev, &["checkout", "-q", own.trim()]);

    // a hook that stops the commit leaves the copy as it was
    hook(&w, "prepare-commit-msg", "exit 1");
    let (tip, before) = (w.tip(), (folder_bytes(&w.dev), sh(&w.dev, &["status", "--porcelain"])));
    assert!(w.review.commit_unsaved(&w.team, "dev", &tip).is_err());
    assert_eq!((w.tip(), (folder_bytes(&w.dev), sh(&w.dev, &["status", "--porcelain"]))), (tip, before));
    std::fs::remove_file(w.project.join(".git/hooks/prepare-commit-msg")).unwrap();
    assert!(w.review.commit_unsaved(&w.team, "dev", &w.main()).is_err(), "only on the commit the person saw");

    hook(&w, "pre-commit", "exit 1"); // not asked: the work still goes through the tests and the review
    let tip = w.review.commit_unsaved(&w.team, "dev", &w.tip()).unwrap()["tip"].clone();
    assert_eq!((json!(w.tip()), got(&w)["unsaved"].clone()), (tip, Value::Null));
    let made = sh(&w.dev, &["show", "--format=%s", "--name-only", "HEAD"]);
    assert_eq!(made, "Uncommitted edits, committed by Assieme\n\na\nnew");
    assert_eq!(sh(&w.dev, &["status", "--porcelain"]), "");
}

#[test]
fn an_unfinished_merge_in_its_copy_is_never_committed() {
    for state in [None, Some("idle")] {
        let w = conflicted_copy(&format!("half-{}", state.unwrap_or("stopped")), state);
        let before = folder_bytes(&w.dev);
        assert_eq!(got(&w)["unsaved"], "finish", "{state:?}");
        assert!(w.review.commit_unsaved(&w.team, "dev", &w.tip()).is_err());
        assert_eq!(folder_bytes(&w.dev), before);
        assert!(!sh(&w.dev, &["ls-files", "-u"]).is_empty(), "still unresolved");
    }
}

/// `git stash pop` leaves conflict markers and no MERGE_HEAD.
#[test]
fn conflict_markers_of_a_stash_are_never_committed() {
    let w = world("popped", false);
    commit(&w.dev, "a", "a\n");
    std::fs::write(w.dev.join("a"), "stashed\n").unwrap();
    sh(&w.dev, &["stash", "-q"]);
    commit(&w.dev, "a", "committed\n");
    let pop = Command::new("git").arg("-C").arg(&w.dev).args(["stash", "pop", "-q"]).output().unwrap();
    assert!(!pop.status.success());
    assert_eq!(got(&w)["unsaved"], "finish");
    let tip = w.tip();
    assert!(w.review.commit_unsaved(&w.team, "dev", &tip).is_err());
    assert_eq!(w.tip(), tip);
}

/// git would commit only a link to it, and the merge then removes the copy with its files.
#[test]
fn a_repository_inside_the_copy_is_never_committed_as_a_link() {
    let w = world("inner", false);
    commit(&w.dev, "a", "a\n");
    let inner = w.dev.join("inner");
    std::fs::create_dir(&inner).unwrap();
    sh(&inner, &["init", "-q"]);
    sh(&inner, &["config", "user.name", "t"]);
    sh(&inner, &["config", "user.email", "t@t"]);
    commit(&inner, "kept", "kept\n");
    let (tip, before) = (w.tip(), sh(&w.dev, &["status", "--porcelain"]));
    let e = w.review.commit_unsaved(&w.team, "dev", &tip).unwrap_err();
    assert_eq!(e.detail, "inner is a git repository of its own.");
    assert_eq!((w.tip(), sh(&w.dev, &["status", "--porcelain"])), (tip, before));
}

#[test]
fn an_agent_at_work_on_a_merge_is_resolving_it() {
    let w = conflicted_copy("resolving", Some("working"));
    assert_eq!(got(&w)["unsaved"], "resolving");
    assert_eq!(check_of(&w, "uncommitted").unwrap()["state"], "bad", "Merge stays off");
}

#[test]
fn a_copy_on_another_branch_is_never_committed_to() {
    let w = world("elsewhere", false);
    commit(&w.dev, "a", "a\n");
    let tip = w.tip();
    for (to, says) in [(vec!["-b", "fix-login"], "on `fix-login`"), (vec!["--detach"], "on no branch")] {
        sh(&w.dev, &[&["checkout", "-q"], &to[..]].concat());
        std::fs::write(w.dev.join("a"), "a, changed\n").unwrap();
        assert_eq!(got(&w)["unsaved"], Value::Null);
        assert_eq!(check_of(&w, "uncommitted").unwrap()["state"], "bad");
        let e = w.review.commit_unsaved(&w.team, "dev", &tip).unwrap_err();
        let says = format!("`dev`'s copy is {says}, so its edits can't be committed for this work.");
        assert_eq!(e.message, says);
        assert_eq!((w.tip(), sh(&w.project, &["rev-parse", "fix-login"])), (tip.clone(), tip.clone()));
    }
}

#[test]
fn a_silent_runtime_never_means_a_stopped_agent() {
    let w = world_core_down("silent");
    commit(&w.dev, "a", "a\n");
    std::fs::write(w.dev.join("a"), "a, changed\n").unwrap();
    assert_eq!(got(&w)["unsaved"], Value::Null);
    let tip = w.tip();
    assert!(w.review.commit_unsaved(&w.team, "dev", &tip).is_err());
    assert_eq!((w.tip(), sh(&w.dev, &["status", "--porcelain"])), (tip, "M a".into()));
}

#[test]
fn a_running_or_a_container_agent_is_asked_to_commit() {
    let _env = lock(&testkit::ENV);
    let w = world("asked", true);
    commit(&w.dev, "a", "a\n");
    std::fs::write(w.dev.join("a"), "a, changed\n").unwrap();
    assert_eq!(got(&w)["unsaved"], "ask");
    let e = w.review.commit_unsaved(&w.team, "dev", &w.tip()).unwrap_err();
    assert_eq!(e.message, "dev is running. Ask it to commit them.");

    let (w, clone, _, _) = container_world("asked-box");
    std::fs::write(format!("{clone}/late.txt"), "changed\n").unwrap();
    let unsaved = || w.review.get(&w.team, "box", false, false).unwrap()["unsaved"].clone();
    assert_eq!(unsaved(), "ask");
    let tip = sh(&w.project, &["rev-parse", &format!("assieme/{}/box", w.team)]);
    let e = w.review.commit_unsaved(&w.team, "box", &tip).unwrap_err();
    assert_eq!(e.message, "box works in a container. Ask it to commit them.");
    assert_eq!(sh(Path::new(&clone), &["status", "--porcelain"]), "M late.txt");
    std::fs::write(format!("{clone}/.git/MERGE_HEAD"), &tip).unwrap();
    assert_eq!(unsaved(), "finish");
}

#[test]
fn conflicts_name_every_file() {
    let w = world("all-conflicts", false);
    commit(&w.dev, "z.py", "first\n");
    assert_eq!(got(&w)["conflicts"], json!([]));
    let files = ["README", "a.py", "b.py", "z.py", "é.py"];
    for f in files {
        commit(&w.dev, f, "dev\n");
        commit(&w.project, f, "main\n");
    }
    assert_eq!(got(&w)["conflicts"], json!(files));
    assert_eq!(check_of(&w, "conflicts").unwrap()["text"], "Conflicts with main in README, a.py, b.py and 2 more");
}

#[test]
fn a_failing_run_names_its_first_test() {
    let long = "a line of the failure\n".repeat(20);
    let pytest = format!(
        "tests/test_retry.py .F [100%]\n=== FAILURES ===\n___ test_backoff_timing ___\ntests/test_retry.py:33: Failed\n{long}\
         === short test summary info ===\nFAILED tests/test_retry.py::test_backoff_timing - Failed: DID NOT RAISE\n\
         FAILED tests/test_retry.py::test_second - assert 1 == 2\n{long}=== 2 failed, 3 passed in 0.12s ===\n"
    );
    let cargo = format!(
        "running 3 tests\ntest net::error::is_read ... ok\ntest retry::tests::waits_longer ... FAILED\n\
         test retry::tests::second ... FAILED\n\nfailures:\n{long}\
         test result: FAILED. 1 passed; 2 failed; 0 ignored; 0 measured; 0 filtered out\n"
    );
    let vitest = format!(
        " ❯ src/retry.test.ts (3 tests | 1 failed) 12ms\n   × waits longer 5ms\n{long}\
         ⎯⎯⎯ Failed Tests 1 ⎯⎯⎯\n\n FAIL  src/retry.test.ts > retry > waits longer\n{long}\
         \n Test Files  1 failed (1)\n      Tests  1 failed | 2 passed (3)\n"
    );
    for (cmd, out, name, text) in [
        ("pytest", pytest, "test_backoff_timing", "2 of 5 tests fail"),
        ("cargo", cargo, "waits_longer", "2 of 3 tests fail"),
        ("vitest", vitest, "retry > waits longer", "1 of 3 tests fail"),
    ] {
        let got = test_result(&[cmd.to_string(), "test".to_string()], 1, &out);
        assert_eq!((&got["named"], &got["text"]), (&json!(name), &json!(text)), "{got}");
        let in_folder = combine(vec![(PathBuf::from("app"), got)], &[]);
        assert_eq!(in_folder["named"], name);
    }
    // jest names the test without its file: the file is still said
    let jest = " FAIL  src/retry.test.ts\n  ✕ waits longer (5 ms)\nTests:       1 failed, 2 passed, 3 total\n";
    assert_eq!(test_result(&["jest".to_string()], 1, jest)["named"], "src/retry.test.ts");
    let none = test_result(&["cargo".to_string()], 1, "test result: FAILED. 1 passed; 2 failed; 0 ignored\n");
    assert_eq!((&none["text"], &none["named"]), (&json!("2 of 3 tests fail"), &Value::Null));
}

#[test]
fn only_test_files_say_so() {
    let w = world("test-files", false);
    assert!(check_of(&w, "own-files").is_none(), "no work, no row");
    std::fs::create_dir(w.dev.join("tests")).unwrap();
    commit(&w.dev, "tests/test_retry.py", "x\n");
    let row = check_of(&w, "own-files").unwrap();
    assert_eq!((&row["state"], &row["text"]), (&json!("ok"), &json!("Changes test files only")));
    commit(&w.dev, "retry.py", "x\n");
    assert!(check_of(&w, "own-files").is_none());
}

/// Only a test that was there and lost lines says so: not a new test, one that grew, or other code.
#[test]
fn a_changed_test_says_so() {
    let w = world("changed-test", false);
    std::fs::create_dir(w.project.join("tests")).unwrap();
    for f in ["tests/test_old.py", "tests/test_grown.py", "tests/test_gone.py", "pay.py"] {
        commit(&w.project, f, "one\ntwo\n");
    }
    sh(&w.dev, &["merge", "-q", "main"]);
    commit(&w.dev, "tests/test_old.py", "one\n2\n");
    commit(&w.dev, "tests/test_grown.py", "one\ntwo\nthree\n");
    commit(&w.dev, "tests/test_new.py", "a test of its own\n");
    commit(&w.dev, "pay.py", "one\n2\n");
    sh(&w.dev, &["rm", "-q", "tests/test_gone.py"]);
    sh(&w.dev, &["commit", "-q", "-m", "gone"]);
    let got = w.review.get(&w.team, "dev", false, false).unwrap();
    let said: Vec<&str> = got["files"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["test_changed"] == true)
        .map(|f| f["path"].as_str().unwrap())
        .collect();
    assert_eq!(said, ["tests/test_old.py"], "{got}");
}

// Found by the review of the whole branch, 24 December.

/// `n` calls of a git filter work, then it fails, as one whose server or disk is gone.
fn failing_filter(w: &World, works: usize) {
    let count = w._tmp.0.join("smudged");
    let script = w._tmp.0.join("smudge.sh");
    let text =
        format!("#!/bin/sh\necho x >> '{0}'\n[ $(wc -l < '{0}') -le {works} ] || exit 1\ncat\n", count.display());
    std::fs::write(&script, text).unwrap();
    std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    std::fs::write(w.project.join(".git/info/attributes"), "*.big filter=big\n").unwrap();
    sh(&w.project, &["config", "filter.big.clean", "cat"]);
    sh(&w.project, &["config", "filter.big.smudge", script.to_str().unwrap()]);
    sh(&w.project, &["config", "filter.big.required", "true"]);
}

/// dev's merged work changed line 41 of three files, and the person has since changed line 3 of two of them.
fn three_merged(name: &str) -> (World, String) {
    let w = numbered(name, "a.txt");
    for f in ["b.big", "c.txt"] {
        commit(&w.project, f, &lines(60, &[]));
    }
    sh(&w.dev, &["merge", "-q", "main"]);
    for f in ["a.txt", "b.big", "c.txt"] {
        commit(&w.dev, f, &lines(60, &DEVS));
    }
    let id = w.merge().unwrap()["undo"].as_str().unwrap().to_string();
    (w, id)
}

#[test]
fn an_undo_git_cannot_write_changes_no_file() {
    for edited in [vec![], vec!["c.txt"], vec!["b.big", "c.txt"]] {
        let (w, id) = three_merged(&format!("no-write-{}", edited.len()));
        for f in &edited {
            edit_line(&w, f, 3, "mine");
        }
        failing_filter(&w, 0);
        let before = state(&w);
        assert!(w.review.undone(&id).unwrap_err().message.contains("could not be undone"), "{edited:?}");
        assert_eq!(state(&w), before, "{edited:?}");
    }
}

/// It fails only once the files are being written: the index is put back, and the message says where the edits are.
#[test]
fn an_undo_that_fails_while_writing_says_where_the_edits_are() {
    let (w, id) = three_merged("half-written");
    edit_line(&w, "b.big", 3, "mine");
    failing_filter(&w, 2); // once for each look ahead
    let (main, index) = (w.main(), sh(&w.project, &["ls-files", "-s"]));
    let e = w.review.undone(&id).unwrap_err();
    assert_eq!((w.main(), sh(&w.project, &["ls-files", "-s"])), (main, index));
    let kept = sh(&w.project, &["for-each-ref", "--format=%(refname)", "refs/assieme/edits/"]);
    assert!(!kept.is_empty() && e.detail.contains(&kept), "{e:?}");
    assert!(sh(&w.project, &["show", &format!("{kept}:b.big")]).contains("mine"));
}

#[test]
fn a_merge_git_cannot_write_changes_no_file() {
    let (w, files) = mine_and_work("merge-no-write");
    commit(&w.dev, "x.big", "dev\n");
    failing_filter(&w, 0);
    let before = state(&w);
    assert!(w.merge_with(&files).is_err());
    assert_eq!(state(&w), before);
}

/// Once the branch has moved, a lock held by an editor's git or a stop of Assieme no longer ends the undo.
#[test]
fn an_undo_whose_branch_has_moved_is_finished() {
    let (w, id) = merged_f("locked");
    edit_line(&w, "f", 3, "mine");
    let (new, old) = (w.main(), sh(&w.project, &["rev-parse", "main^"]));
    let index_lock = w.project.join(".git/index.lock");
    let point = || {
        sh(&w.project, &["update-ref", "refs/heads/main", &old, &new]);
        std::fs::write(&index_lock, "").unwrap();
        Ok(())
    };
    assert_eq!(carry(p(&w), &new, &old, "refs/assieme/edits/locked/dev/1", &point).unwrap(), []);
    std::fs::remove_file(&index_lock).unwrap();
    assert_eq!((w.main(), line(&w, "f", 3), w.branch_exists()), (old, "mine".into(), false));
    w.review.undone(&id).unwrap(); // stopped there: asked again, it brings the agent's work back
    assert!(w.branch_exists());
    assert_eq!((line(&w, "f", 3), line(&w, "f", 41)), ("mine".into(), "41".into()));
}

/// The review looks every few seconds; a look must not hold the lock the person's own git, or an undo, needs.
#[test]
fn looking_takes_no_lock_on_the_index() {
    let (w, _) = mine("no-lock");
    commit(&w.project, "same", "same\n");
    let index = w.project.join(".git/index");
    let was = std::fs::read(&index).unwrap();
    let file = std::fs::File::options().write(true).open(w.project.join("same")).unwrap();
    file.set_modified(std::time::SystemTime::now() - Duration::from_secs(600)).unwrap(); // git would note the new time
    folder_edits(p(&w), &[]).unwrap();
    assert!(std::fs::read(&index).unwrap() == was);
}

/// On a disk that takes `Local.cfg` for `local.cfg`, as a Mac's does, and in a repository inside an ignored folder.
#[test]
fn an_ignored_file_git_does_not_list_is_never_written_over() {
    let w = world("unlisted", false);
    std::fs::write(w.project.join(".git/info/exclude"), ".assieme/\nlocal.cfg\nvendor/\n").unwrap();
    std::fs::write(w.project.join("local.cfg"), "mine\n").unwrap();
    let lib = w.project.join("vendor/lib");
    std::fs::create_dir_all(&lib).unwrap();
    sh(&lib, &["init", "-q"]);
    std::fs::write(lib.join("x.py"), "mine\n").unwrap();
    std::fs::create_dir_all(w.dev.join("vendor/lib")).unwrap();
    for f in ["Local.cfg", "vendor/lib/x.py"] {
        std::fs::write(w.dev.join(f), "dev\n").unwrap();
        sh(&w.dev, &["add", "-f", f]);
    }
    sh(&w.dev, &["commit", "-q", "-m", "dev"]);
    let writes = ["Local.cfg", "vendor/lib/x.py"].map(String::from);
    let insensitive = w.project.join("LOCAL.CFG").exists();
    assert_eq!(untracked(p(&w), &writes).unwrap(), writes[usize::from(!insensitive)..]);
    let before = w.main();
    assert!(w.merge().is_err());
    assert_eq!((read(&w, "local.cfg"), read(&w, "vendor/lib/x.py")), ("mine\n".into(), "mine\n".into()));
    assert_eq!(w.main(), before);
}

/// A tracked file the agent gives other capitals is no file in the way.
#[test]
fn a_file_renamed_by_its_capitals_still_merges() {
    let w = world("capitals", false);
    sh(&w.dev, &["mv", "README", "Readme"]);
    sh(&w.dev, &["commit", "-q", "-m", "mv"]);
    w.merge().unwrap();
    assert_eq!(sh(&w.project, &["ls-files"]), "Readme");
}

/// git lists the folder of a rebase as on no branch, and its end would drop the merge.
#[test]
fn a_rebase_of_the_branch_keeps_merge_and_undo_back() {
    let (w, id) = merged_f("rebasing");
    sh(&w.project, &["branch", "other", "main^"]);
    commit(&w.project, "f", "main\n");
    sh(&w.project, &["checkout", "-q", "other"]);
    commit(&w.project, "f", "other\n");
    sh(&w.project, &["checkout", "-q", "main"]);
    let rebase = Command::new("git").arg("-C").arg(&w.project).args(["rebase", "-q", "other"]).output().unwrap();
    assert!(!rebase.status.success());
    assert!(under_way(p(&w), "main", None) && !under_way(p(&w), "other", None));
    let e = w.review.undone(&id).unwrap_err().message;
    assert!(!e.contains("middle of a merge or rebase"), "main has another commit, which is said first: {e}");

    let (w, _) = mine_and_work("rebasing-merge");
    sh(&w.project, &["stash", "-q"]);
    sh(&w.project, &["branch", "other"]);
    commit(&w.project, "README", "main\n");
    sh(&w.project, &["checkout", "-q", "other"]);
    commit(&w.project, "README", "other\n");
    sh(&w.project, &["checkout", "-q", "main"]);
    let main = w.main();
    let rebase = Command::new("git").arg("-C").arg(&w.project).args(["rebase", "-q", "other"]).output().unwrap();
    assert!(!rebase.status.success());
    let e = w.merge().unwrap_err().message;
    assert_eq!(e, "Your main checkout is in the middle of a merge or rebase. Finish it, then merge again.");
    assert_eq!(w.main(), main);
    assert!(w.branch_exists());
}

/// Saved for the team, then taken out again by the person: the merge must not bring it back.
#[test]
fn a_saved_line_the_person_took_out_stays_out() {
    let w = numbered("taken-out", "f");
    edit_line(&w, "f", 10, "DEBUG");
    crate::setup::folder_save(p(&w)).unwrap();
    sh(&w.dev, &["reset", "-q", "--hard", "assieme/start"]);
    commit(&w.dev, "other", "dev\n");
    std::fs::write(w.project.join("f"), lines(60, &[(50, "mine")])).unwrap();
    let before = state(&w);
    let files = vec!["f".to_string()];
    assert_eq!(w.review.folder_edits(&w.team, "dev").unwrap(), json!({"files": files, "ignored": [], "clashes": []}));
    let id = w.merge_with(&files).unwrap()["undo"].as_str().unwrap().to_string();
    assert_eq!(read(&w, "f"), lines(60, &[(50, "mine")]));
    assert_eq!(sh(&w.project, &["status", "--porcelain"]), "");
    w.review.undone(&id).unwrap();
    assert_eq!(state(&w), before);

    // the version sent to the agent is the person's, too
    commit(&w.dev, "f", &lines(60, &[(10, "DEBUG"), (50, "dev")]));
    w.review.start_resolving(&w.team, "dev", true).unwrap();
    let merging = std::fs::read_to_string(w.dev.join("f")).unwrap();
    assert!(!merging.contains("DEBUG") && merging.contains("mine"), "{merging}");
}

/// Changes inside a submodule are not this repository's to commit, and the merge does not touch them.
#[test]
fn work_inside_a_submodule_does_not_keep_the_merge_back() {
    let (w, files) = mine_and_work("submodule");
    let lib = w._tmp.0.join("lib");
    std::fs::create_dir(&lib).unwrap();
    sh(&lib, &["init", "-q", "-b", "main"]);
    sh(&lib, &["config", "user.name", "t"]);
    sh(&lib, &["config", "user.email", "t@t"]);
    commit(&lib, "x", "x\n");
    sh(&w.project, &["-c", "protocol.file.allow=always", "submodule", "add", "-q", lib.to_str().unwrap(), "sub"]);
    sh(&w.project, &["commit", "-q", "-m", "sub", "--", ".gitmodules", "sub"]);
    std::fs::write(w.project.join("sub/x"), "mine, inside\n").unwrap();
    assert_eq!(w.review.folder_edits(&w.team, "dev").unwrap()["files"], json!(files));
    w.merge_with(&files).unwrap();
    assert_eq!(read(&w, "sub/x"), "mine, inside\n");
}

/// A check that formats only the staged version leaves the file different from the commit: said as it is, not as a
/// list that is new, which would come back for ever.
#[test]
fn edits_a_commit_leaves_behind_are_named() {
    let (w, files) = mine_and_work("left-behind");
    hook(
        &w,
        "pre-commit",
        "printf 'formatted\\n' | git hash-object -w --stdin > \"$GIT_INDEX_FILE.id\"\n\
         git update-index --cacheinfo 100644,$(cat \"$GIT_INDEX_FILE.id\"),README; rm \"$GIT_INDEX_FILE.id\"",
    );
    let before = now(&w);
    let e = w.merge_with(&files).unwrap_err().message;
    assert_eq!(e, "Git could not commit your edits. Still uncommitted: README.");
    assert_eq!(now(&w), before);
}

/// The commit of the edits can't be taken back when a hook added one of its own: the message says they stay committed.
#[test]
fn edits_that_stay_committed_are_said() {
    let (w, files) = mine_and_work("stay");
    hook(
        &w,
        "pre-merge-commit",
        "git update-ref refs/heads/main $(git commit-tree HEAD^{tree} -p HEAD -m hook); exit 1",
    );
    let e = w.merge_with(&files).unwrap_err().message;
    assert!(e.ends_with("Your edits stay committed on main."), "{e}");
}

/// Opened from Finder, Assieme has not the PATH of the person's terminal; the merge's hooks need it as the commit's do.
#[test]
fn the_merges_own_hooks_find_the_persons_programs() {
    let (w, files) = mine_and_work("merge-path");
    let seen = w._tmp.0.join("seen");
    hook(&w, "commit-msg", &format!("echo \"$PATH\" >> '{}'", seen.display()));
    w.merge_with(&files).unwrap();
    let want = crate::setup::person_path();
    let seen = std::fs::read_to_string(seen).unwrap();
    let paths: Vec<&str> = seen.lines().collect();
    assert_eq!(paths.len(), 2, "the commit and the merge");
    assert!(paths.iter().all(|p| p.ends_with(&want)), "{want}: {paths:?}");
}

#[test]
fn a_saved_file_with_two_versions_is_refused_too() {
    let w = saved_world("saved-two");
    commit(&w.project, "g", "g\n");
    sh(&w.dev, &["merge", "-q", "main"]);
    std::fs::write(w.project.join("g"), "mine\n").unwrap();
    let saved = read(&w, "README");
    std::fs::write(w.project.join("README"), "staged\n").unwrap();
    sh(&w.project, &["add", "README"]);
    std::fs::write(w.project.join("README"), saved).unwrap();
    let before = state(&w);
    let files: Vec<String> =
        serde_json::from_value(w.review.folder_edits(&w.team, "dev").unwrap()["files"].clone()).unwrap();
    assert!(!files.contains(&"README".to_string()), "{files:?}");
    let e = w.merge_with(&files).unwrap_err().message;
    assert!(e.starts_with("`README` has a staged version that differs"), "{e}");
    assert_eq!(state(&w), before);
}

#[test]
fn a_file_where_the_agent_has_a_folder_is_named_as_it_is() {
    let w = world("file-folder", false);
    std::fs::create_dir(w.dev.join("a")).unwrap();
    commit(&w.dev, "a/b", "dev\n");
    std::fs::write(w.project.join("a"), "mine\n").unwrap();
    sh(&w.project, &["add", "a"]);
    assert_eq!(w.review.folder_edits(&w.team, "dev").unwrap()["clashes"], json!([{"file": "a", "lines": []}]));
}

/// The agent already resolves a conflict with main: nothing of the person's edits is in that merge.
#[test]
fn a_merge_already_under_way_is_not_said_to_hold_the_persons_edits() {
    let (w, _) = same_lines_world("other-merge");
    commit(&w.dev, "README", "dev\n");
    commit(&w.project, "README", "main\n");
    w.review.start_resolving(&w.team, "dev", false).unwrap();
    let e = w.review.start_resolving(&w.team, "dev", true).unwrap_err().message;
    assert_eq!(e, "`dev`'s copy is in the middle of a merge or rebase. Ask it to finish that first.");

    let (w, _) = same_lines_world("same-merge");
    w.review.start_resolving(&w.team, "dev", true).unwrap();
    assert!(!w.review.start_resolving(&w.team, "dev", true).unwrap().started, "asked again, it stands");
}

/// Write a file again with what it holds, in another second than git last looked: its time alone is new.
fn put_back(path: &Path) {
    std::thread::sleep(Duration::from_millis(1200));
    let text = std::fs::read(path).unwrap();
    std::fs::write(path, text).unwrap();
}

#[test]
fn a_file_saved_again_unchanged_does_not_stop_undo() {
    let (w, id) = merged_f("putback");
    let old = sh(&w.project, &["rev-parse", "main^"]);
    put_back(&w.project.join("f"));
    w.review.undone(&id).unwrap();
    assert_eq!((w.main(), read(&w, "f")), (old, lines(60, &[])));
    assert_eq!(sh(&w.project, &["status", "--porcelain"]), "");
}

/// An editor's git holds the index for a moment.
#[test]
fn an_undo_waits_for_a_lock_held_for_a_moment() {
    let (w, id) = merged_f("moment");
    put_back(&w.project.join("f"));
    let index_lock = w.project.join(".git/index.lock");
    std::fs::write(&index_lock, "").unwrap();
    std::thread::scope(|s| {
        s.spawn(|| {
            std::thread::sleep(Duration::from_millis(700));
            std::fs::remove_file(&index_lock).unwrap();
        });
        w.review.undone(&id).unwrap();
    });
    assert_eq!(read(&w, "f"), lines(60, &[]));
}

/// A check that saves the merge's files again before it says no: the stopped merge is still cleared.
#[test]
fn a_stopped_merge_is_cleared_after_a_hook_saved_its_files_again() {
    let w = world("saved-again", false);
    hide_assieme(&w);
    commit(&w.dev, "README", "dev\n");
    hook(&w, "pre-merge-commit", "sleep 1.2; cp README z; cat z > README; rm z; exit 1");
    let before = state(&w);
    w.merge().unwrap_err();
    assert_eq!(state(&w), before);
}

/// The same for a hook that saves files again in a new copy.
#[test]
fn undo_of_a_discard_brings_edits_back_after_a_hook_saved_files_again() {
    let w = world("discard-again", false);
    commit(&w.dev, "a", "a\n");
    std::fs::write(w.dev.join("a"), "a, unsaved\n").unwrap();
    w.review.discarded(&w.team, "dev", &w.tip()).unwrap();
    hook(&w, "post-checkout", "sleep 1.2; cp a z; cat z > a; rm z");
    let rows = std::fs::read_to_string(w.review.log.as_ref().unwrap()).unwrap();
    let row = rows.lines().map(|l| serde_json::from_str::<Value>(l).unwrap()).find(|r| r["action"] == "discard");
    w.review.undo_discard(&row.unwrap()["restore"]).unwrap();
    assert_eq!(std::fs::read_to_string(w.dev.join("a")).unwrap(), "a, unsaved\n");
}

/// The copy of the edits git keeps for good, from before a check could change them.
#[test]
fn a_copy_of_the_edits_is_kept_whatever_the_commit_does() {
    for fails in [false, true] {
        let (w, files) = mine_and_work(&format!("copy-{fails}"));
        if fails {
            hook(&w, "pre-commit", "echo rewritten > README; exit 1");
        }
        assert_eq!(w.merge_with(&files).is_err(), fails);
        let kept = format!("refs/assieme/edits/{}/dev/", w.team);
        let kept = sh(&w.project, &["for-each-ref", "--format=%(objectname)", &kept]);
        assert_eq!(kept.lines().count(), 1);
        for (file, text) in [("README", "mine"), ("config.py", "mine too")] {
            assert_eq!(sh(&w.project, &["show", &format!("{kept}:{file}")]), text);
        }
        assert_eq!(read(&w, "README"), if fails { "rewritten\n" } else { "mine\n" });
    }
}

#[test]
fn unsaved_edits_are_committed_only_on_the_commit_the_person_saw() {
    let w = world("seen", false);
    commit(&w.dev, "a", "a\n");
    let seen = w.tip();
    commit(&w.dev, "b", "b\n");
    std::fs::write(w.dev.join("a"), "a, changed\n").unwrap();
    let tip = w.tip();
    let e = w.review.commit_unsaved(&w.team, "dev", &seen).unwrap_err();
    assert_eq!(e.message, "dev added commits since you looked. Look again first.");
    assert_eq!((w.tip(), sh(&w.dev, &["status", "--porcelain"])), (tip, "M a".into()));
}

#[test]
fn a_failed_commit_of_unsaved_edits_leaves_what_was_staged() {
    let w = world("staged-before", false);
    commit(&w.dev, "a", "a\n");
    std::fs::write(w.dev.join("a"), "staged\n").unwrap();
    sh(&w.dev, &["add", "a"]);
    std::fs::write(w.dev.join("a"), "and edited again\n").unwrap();
    std::fs::write(w.dev.join("new"), "new\n").unwrap();
    hook(&w, "prepare-commit-msg", "exit 1");
    let staged = || (sh(&w.dev, &["ls-files", "-s"]), sh(&w.dev, &["status", "--porcelain"]));
    let before = staged();
    w.review.commit_unsaved(&w.team, "dev", &w.tip()).unwrap_err();
    assert_eq!(staged(), before);
}

#[test]
fn a_refused_undo_leaves_the_task_board_as_it_was() {
    let _env = lock(&testkit::ENV);
    let w = numbered("board", "f");
    commit(&w.dev, "f", &lines(60, &DEVS));
    // SAFETY: every test that sets a variable holds testkit::ENV; the rest only read it
    unsafe { std::env::set_var("XDG_STATE_HOME", w._tmp.0.join("state")) };
    let card = tasks::add(&w.team, "Fix f", Some("dev"), "you", None).unwrap()["id"].as_str().unwrap().to_string();
    tasks::r#move(&w.team, &card, "doing", None, false, None).unwrap();
    w.tested("dev", "good");
    let id = w.review.merge(&w.team, "dev", &w.tip(), false, &[]).unwrap()["undo"].as_str().unwrap().to_string();
    edit_line(&w, "f", 43, "mine, on dev's line");
    let before = tasks::board(&w.team);
    assert_eq!(before["cards"][0]["status"], "done");
    assert_eq!(w.review.undo(&id).unwrap()["clashes"][0]["file"], "f");
    let after = tasks::board(&w.team);
    unsafe { std::env::remove_var("XDG_STATE_HOME") };
    assert_eq!(after, before);
}

/// The merge writes `[a]*.py`, which the person has too, untracked: as a pattern it would take `aa.py` along.
#[test]
fn a_file_name_with_gits_own_signs_names_one_file() {
    let w = world("signs", false);
    hide_assieme(&w);
    commit(&w.dev, "[a]*.py", "both\n");
    std::fs::write(w.project.join("[a]*.py"), "both\n").unwrap();
    std::fs::write(w.project.join("aa.py"), "loose\n").unwrap();
    w.merge_with(&["[a]*.py".into()]).unwrap();
    assert_eq!(sh(&w.project, &["show", "--format=%s", "--name-only", "HEAD^"]), "Edits to [a]*.py\n\n[a]*.py");
    assert_eq!(sh(&w.project, &["status", "--porcelain"]), "?? aa.py");
}

/// Files git ignores are never sent to an agent (owner, 24 Dec).
fn not_sent(w: &World, says: &str) {
    let all = |w: &World| {
        let objects = sh(&w.project, &["cat-file", "--batch-all-objects", "--batch-check"]);
        let refs = sh(&w.project, &["for-each-ref"]);
        (state(w), folder_bytes(&w.dev), sh(&w.dev, &["status", "--porcelain"]), refs, objects)
    };
    let before = all(w);
    assert_eq!(w.review.start_resolving(&w.team, "dev", true).err().map(|e| e.message).as_deref(), Some(says));
    assert_eq!(all(w), before);
}

/// dev commits `files`, which the person has too, ignored in one of git's three ways.
fn also_ignored(w: &World, files: &[&str], by: &str) {
    for file in files {
        std::fs::write(w.dev.join(file), "KEY=dev\n").unwrap();
        sh(&w.dev, &["add", "-f", file]);
        std::fs::write(w.project.join(file), "KEY=mine\n").unwrap();
    }
    sh(&w.dev, &["commit", "-q", "-m", "env"]);
    let patterns = files.join("\n").replace('[', "\\[").replace('*', "\\*");
    let to = match by {
        "exclude" => w.project.join(".git/info/exclude"),
        "gitignore" => w.project.join(".gitignore"),
        _ => {
            let global = w._tmp.0.join("global-ignore");
            sh(&w.project, &["config", "core.excludesFile", global.to_str().unwrap()]);
            global
        }
    };
    std::fs::write(to, format!(".assieme/\n{patterns}\n")).unwrap();
}

#[test]
fn a_file_git_ignores_is_not_sent_to_an_agent() {
    for by in ["exclude", "gitignore", "global"] {
        let w = world(&format!("not-sent-{by}"), false);
        hide_assieme(&w);
        also_ignored(&w, &[".env"], by);
        not_sent(
            &w,
            "`.env` in your project folder is ignored by git, so it is not sent to `dev`. Move it, then ask again.",
        );
    }
}

#[test]
fn an_ignored_file_next_to_a_normal_clash_is_not_sent_either() {
    let (w, _) = same_lines_world("not-sent-both");
    also_ignored(&w, &["a.env", "b.env", "c.env", "d.env"], "exclude");
    not_sent(
        &w,
        "`a.env`, `b.env`, `c.env` and 1 more in your project folder are ignored by git, so they are not sent to `dev`. \
         Move them, then ask again.",
    );
}

/// As a pattern, `[a]*.py` would also name the tracked `aa.py`, and pass for tracked.
#[test]
fn an_ignored_file_with_gits_own_signs_is_not_sent() {
    let w = world("not-sent-signs", false);
    hide_assieme(&w);
    commit(&w.project, "aa.py", "tracked\n");
    also_ignored(&w, &["[a]*.py"], "exclude");
    not_sent(
        &w,
        "`[a]*.py` in your project folder is ignored by git, so it is not sent to `dev`. Move it, then ask again.",
    );
}

/// A tracked file that matches a pattern is not ignored, and an untracked one without a pattern is the person's work.
#[test]
fn other_edits_are_still_sent_to_an_agent() {
    let (w, _) = same_lines_world("still-sent");
    commit(&w.dev, "notes", "dev\n");
    std::fs::write(w.project.join("notes"), "mine\n").unwrap();
    std::fs::write(w.project.join(".git/info/exclude"), ".assieme/\nretry.py\n").unwrap();
    w.review.start_resolving(&w.team, "dev", true).unwrap();
    for file in ["notes", "retry.py"] {
        assert_eq!(sh(&w.dev, &["show", &format!("MERGE_HEAD:{file}")]), read(&w, file).trim_end());
    }
}

/// The person ticked `.env` and the folder `conf` for this team; dev has both, and its own .gitignore takes them back in.
fn ticked(name: &str) -> World {
    let w = world(name, false);
    hide_assieme(&w);
    std::fs::create_dir(w.project.join("conf")).unwrap();
    commit(&w.project, "conf/shared", "tracked\n");
    sh(&w.dev, &["merge", "-q", "main"]);
    let team = w._tmp.0.join("teams").join(name).join("team.toml");
    let role = "\n[[role]]\nname = \"dev\"\nagent = \"claude\"\nprivate_files = [\".env\", \"conf/\"]\n";
    std::fs::write(&team, std::fs::read_to_string(&team).unwrap() + role).unwrap();
    std::fs::write(w.project.join(".git/info/exclude"), ".assieme/\n.env\nconf/key\n").unwrap();
    for dir in [&w.project, &w.dev] {
        std::fs::write(dir.join(".env"), "KEY=mine\n").unwrap();
        std::fs::write(dir.join("conf/key"), "SECRET=mine\n").unwrap();
    }
    std::fs::write(w.dev.join(".gitignore"), "!.env\n!conf/key\n").unwrap();
    w
}

fn holds_private(w: &World) -> bool {
    let all = objects(w);
    [".env", "conf/key"].iter().any(|f| all.contains(&sh(&w.project, &["hash-object", f])))
}

/// An agent's own .gitignore can take a ticked private file back in; no step of Assieme's puts it in git all the same.
#[test]
fn a_ticked_private_file_reaches_no_commit_of_assiemes() {
    let w = ticked("ticked-commit");
    let before = (w.tip(), folder_bytes(&w.dev));
    let e = w.review.commit_unsaved(&w.team, "dev", &w.tip()).unwrap_err();
    let says = "`.env` and `conf/key` are private files you ticked for this team, and `dev`'s copy no longer ignores \
                them. Ask `dev` to ignore them again, then try again.";
    assert_eq!((e.message.as_str(), holds_private(&w)), (says, false));
    assert_eq!((w.tip(), folder_bytes(&w.dev)), before);

    // a discard keeps the agent's own edits and leaves the private files out
    std::fs::write(w.dev.join("conf/shared"), "dev\n").unwrap();
    let out = w.review.discarded(&w.team, "dev", &w.tip()).unwrap();
    assert_eq!(out["problem"], Value::Null, "{out}");
    let kept = sh(&w.project, &["for-each-ref", "--format=%(refname)", "refs/assieme/unsaved"]);
    let files = sh(&w.project, &["ls-tree", "-r", "--name-only", &kept]);
    assert_eq!(files, ".gitignore\nREADME\nconf/shared");
    assert_eq!(sh(&w.project, &["show", &format!("{kept}:conf/shared")]), "dev");
    assert!(!holds_private(&w));
}

#[test]
fn work_that_holds_a_ticked_private_file_is_neither_merged_nor_pushed() {
    let w = ticked("ticked-push");
    let origin = w._tmp.0.join("origin.git");
    sh(&w.project, &["init", "-q", "--bare", origin.to_str().unwrap()]);
    sh(&w.project, &["remote", "add", "origin", origin.to_str().unwrap()]);
    sh(&w.dev, &["add", ".env"]);
    sh(&w.dev, &["commit", "-q", "-m", "env"]);
    sh(&w.dev, &["rm", "-q", "--cached", ".env"]); // still in the commit before
    std::fs::remove_file(w.dev.join(".gitignore")).unwrap();
    commit(&w.dev, "conf/shared", "dev\n");
    std::fs::remove_file(w.project.join(".env")).unwrap(); // the person moved it away
    let main = w.main();
    let says = |then: &str| {
        format!(
            "`dev` committed `.env`, a private file you ticked for this team. Ask `dev` to take it out of its commits, \
             then {then} again."
        )
    };
    w.tested("dev", "good");
    for force in [false, true] {
        let e = w.review.merged(&w.team, "dev", &w.tip(), force, &[]).err().map(|e| e.message);
        assert_eq!(e, Some(says("merge")), "force {force}");
    }
    let e = w.review.pull_request(&w.team, "dev", &w.tip(), true).err().map(|e| e.message);
    assert_eq!((e, sh(&origin, &["for-each-ref"])), (Some(says("open the pull request")), String::new()));
    assert_eq!(w.main(), main);

    // the tracked file of the ticked folder is ordinary work
    sh(&w.dev, &["reset", "-q", "--hard", "main"]);
    commit(&w.dev, "conf/shared", "dev\n");
    w.merge().unwrap();
    assert_eq!(sh(&w.project, &["show", "main:conf/shared"]), "dev");
}

/// git does not say whether it ignores a file behind a link to a folder: such a file waits as any other edit does.
#[test]
fn a_folder_link_where_the_merge_writes_is_an_ordinary_edit() {
    let w = world("behind-link", false);
    hide_assieme(&w);
    let elsewhere = w._tmp.0.join("elsewhere");
    std::fs::create_dir(&elsewhere).unwrap();
    std::fs::write(elsewhere.join("x"), "mine\n").unwrap();
    std::os::unix::fs::symlink(&elsewhere, w.project.join("data")).unwrap();
    std::fs::create_dir(w.dev.join("data")).unwrap();
    commit(&w.dev, "data/x", "dev\n");
    let before = state(&w);
    let e = w.merge().unwrap_err();
    assert!(e.message.contains("uncommitted edits in your folder. Merge from the review"), "{}", e.message);
    let uncommitted = w.review.get(&w.team, "dev", false, false).unwrap()["uncommitted"].clone();
    assert!(uncommitted.as_array().unwrap().contains(&json!("data")), "{uncommitted}");
    assert_eq!((state(&w), std::fs::read_to_string(elsewhere.join("x")).unwrap()), (before, "mine\n".into()));
}

/// The person's folder is on another branch, or on none, so no folder has main; the switch back to main would write
/// the agent's `.env` over theirs.
#[test]
fn an_ignored_file_is_not_taken_while_main_is_not_checked_out() {
    for (name, to) in [("away", &["switch", "-q", "-c", "mine"][..]), ("away-none", &["switch", "-q", "--detach"])] {
        let w = world(name, false);
        hide_assieme(&w);
        also_ignored(&w, &[".env"], "exclude");
        sh(&w.project, to);
        not_taken(&w, &[".env"], NOT_TAKEN);
        assert_eq!(w.review.folder_edits(&w.team, "dev").unwrap()["files"], json!([".env"]));
        assert_eq!(w.review.get(&w.team, "dev", false, false).unwrap()["uncommitted"], json!([".env"]));
        // moved away as the refusal says
        std::fs::remove_file(w.project.join(".env")).unwrap();
        w.merge().unwrap();
    }
}

/// main is checked out in another folder, with an edit there that the merge waits for too.
#[test]
fn an_ignored_file_is_not_taken_while_main_is_open_elsewhere() {
    let w = world("away-other", false);
    hide_assieme(&w);
    also_ignored(&w, &[".env"], "exclude");
    commit(&w.dev, "README", "dev\n");
    sh(&w.project, &["switch", "-q", "-c", "mine"]);
    let other = w._tmp.0.join("other");
    sh(&w.project, &["worktree", "add", "-q", other.to_str().unwrap(), "main"]);
    not_taken(&w, &[".env"], NOT_TAKEN);
    std::fs::write(other.join("README"), "mine\n").unwrap();
    not_taken(&w, &[".env"], NOT_TAKEN);
    let looked = w.review.folder_edits(&w.team, "dev").unwrap();
    assert_eq!((&looked["files"], &looked["clashes"][0]["file"]), (&json!([".env", "README"]), &json!("README")));
}

/// What main has already is no reason: the switch back writes it with or without this merge. Nor is a file the
/// person's branch tracks, or one git does not ignore, which git never writes over.
#[test]
fn a_merge_while_main_is_not_checked_out_goes_on_for_other_files() {
    let w = world("away-tracked", false);
    hide_assieme(&w);
    commit(&w.project, ".env", "KEY=old\n");
    sh(&w.dev, &["merge", "-q", "main"]);
    for file in [".env", "tracked.env", "notes"] {
        commit(&w.dev, file, "dev\n");
    }
    sh(&w.project, &["switch", "-q", "-c", "mine"]);
    sh(&w.project, &["rm", "-q", "--cached", ".env"]);
    commit(&w.project, "tracked.env", "mine\n");
    std::fs::write(w.project.join(".git/info/exclude"), ".assieme/\n*.env\n").unwrap();
    std::fs::write(w.project.join(".env"), "KEY=mine\n").unwrap();
    std::fs::write(w.project.join("notes"), "mine\n").unwrap();
    let before = state(&w).0;
    assert_eq!(w.review.folder_edits(&w.team, "dev").unwrap(), json!({"files": [], "ignored": [], "clashes": []}));
    w.merge().unwrap();
    assert_eq!(state(&w).0, before);
}

/// The start of the removing agent failed before its brief: Try again goes on with the revert Assieme began.
#[test]
fn a_removal_that_failed_to_start_can_be_tried_again() {
    let _env = lock(&testkit::ENV);
    let (w, starter) = removal_world("rm-again");
    commit(&w.project, "f", &nine_lines("4"));
    sh(&w.dev, &["merge", "-q", "main"]);
    commit(&w.dev, "f", &nine_lines("four"));
    let id = w.merge().unwrap()["undo"].as_str().unwrap().to_string();
    commit(&w.project, "f", &nine_lines("vier"));
    w.core.answer("terminal.run", Value::Null);
    w.review.remove(&id, &starter).unwrap();
    let done = || starter.records().iter().all(|r| r["done"] == true);
    testkit::wait_until("the failed start", std::time::Duration::from_secs(10), done);
    assert_ne!(starter.records()[0]["roles"][0]["state"], "running", "{:?}", starter.records());
    let copy = w.project.join(".assieme/worktrees/builder-1");
    let was = std::fs::read(copy.join("f")).unwrap();

    let again = || crate::agenttools::restart(&w.review.teams, &w.review.rt, &w.team, "builder-1");
    std::fs::write(copy.join("f"), "an agent's work\n").unwrap();
    assert!(again().unwrap_err().message.contains("changes that aren't saved yet"));
    std::fs::write(copy.join("f"), &was).unwrap();

    w.core.answer("terminal.run", json!({"address": "t-new"}));
    assert_eq!(again().unwrap()["ok"], true);
    let briefed = || {
        let sent = w.core.calls("terminal.send");
        sent.iter().any(|p| p["text"].as_str().is_some_and(|t| t.contains("Assieme has started git revert")))
    };
    testkit::wait_until("its brief", std::time::Duration::from_secs(10), briefed);
    sh(&copy, &["rev-parse", "--verify", "REVERT_HEAD"]);
    assert_eq!(std::fs::read(copy.join("f")).unwrap(), was);
}

/// The agent staged the private files itself before the discard.
#[test]
fn a_private_file_the_agent_staged_is_not_kept_by_a_discard() {
    let w = ticked("ticked-staged");
    std::fs::write(w.dev.join("conf/shared"), "dev\n").unwrap();
    sh(&w.dev, &["add", "-A"]);
    let out = w.review.discarded(&w.team, "dev", &w.tip()).unwrap();
    assert_eq!(out["problem"], Value::Null, "{out}");
    let kept = sh(&w.project, &["for-each-ref", "--format=%(refname)", "refs/assieme/unsaved"]);
    assert_eq!(sh(&w.project, &["ls-tree", "-r", "--name-only", &kept]), ".gitignore\nREADME\nconf/shared");
    let row = live::recent_actions(w.review.log.as_deref(), 0).into_iter().rfind(|e| e["action"] == "discard").unwrap();
    w.review.undo_discard(&row["restore"]).unwrap();
    assert_eq!(std::fs::read_to_string(w.dev.join("conf/shared")).unwrap(), "dev\n");
    assert_eq!(read(&w, ".env"), "KEY=mine\n");
}

#[test]
fn private_files_are_told_by_the_project_folder_and_not_by_a_pattern_alone() {
    // the project is a folder inside its repository
    let w = world("ticked-sub", false);
    let app = w.project.join("app");
    std::fs::create_dir(&app).unwrap();
    std::fs::write(w.project.join(".git/info/exclude"), ".assieme/\n.env\n").unwrap();
    let of = |project: &Path, ticked: &str, files: &[&str]| {
        let files = files.iter().map(|f| f.to_string()).collect();
        private(project.to_str().unwrap(), &[ticked.into()], "main", files)
    };
    assert_eq!(of(&app, ".env", &["app/.env", ".env", "app/x"]), ["app/.env"]);

    // main tracks a file that a pattern matches too: ordinary work
    let w = ticked("ticked-tracked");
    std::fs::write(w.project.join(".git/info/exclude"), ".assieme/\n.env\nconf/\n").unwrap();
    assert_eq!(of(&w.project, "conf/", &["conf/shared", "conf/key"]), ["conf/key"]);
}

/// Several clicks at once start one agent, which gets the team's ticked files too.
#[test]
fn clicks_at_once_start_one_removal() {
    let _env = lock(&testkit::ENV);
    let (w, starter) = removal_world("rm-twice");
    commit(&w.dev, "g", "new\n");
    let id = w.merge().unwrap()["undo"].as_str().unwrap().to_string();
    commit(&w.project, "later", "x\n");
    let folder = w.review.teams.join("rm-twice");
    let ticks = serde_json::from_value(json!({"private_files": [".env"]})).unwrap();
    newteam::rewrite_role(&folder, "dev", &ticks).unwrap();
    let got: Vec<_> = std::thread::scope(|s| {
        let all: Vec<_> = (0..4).map(|_| s.spawn(|| w.review.remove(&id, &starter).map_err(|e| e.message))).collect();
        all.into_iter().map(|t| t.join().unwrap()).collect()
    });
    assert_eq!(got.iter().filter(|r| r.is_ok()).count(), 1, "{got:?}");
    let tm = preset::load(&folder, false).unwrap();
    assert_eq!(tm.roles.iter().map(|r| &r.private_files[..]).collect::<Vec<_>>(), [[".env"], [".env"]]);
    testkit::wait_until("the start", std::time::Duration::from_secs(10), || {
        starter.records().iter().all(|r| r["done"] == true)
    });
}

/// The project is opened through a link to its folder.
#[test]
fn a_project_opened_through_a_link_keeps_its_ignored_file() {
    let w = world("by-link", false);
    hide_assieme(&w);
    also_ignored(&w, &[".env"], "exclude");
    let link = w._tmp.0.join("linked");
    std::os::unix::fs::symlink(&w.project, &link).unwrap();
    std::fs::write(w.review.teams.join("by-link/team.toml"), format!("project = {:?}\n", link.display())).unwrap();
    let main = w.main();
    let e = w.review.merged("by-link", "dev", &w.tip(), true, &[]).err().map(|e| e.message);
    assert_eq!((e.as_deref(), w.main(), &*read(&w, ".env")), (Some(NOT_TAKEN), main, "KEY=mine\n"));
}

// --- the steps of a merge that commits the person's edits first (review/steps.rs) ------------------------------------

/// Runs `then` while dev's work merges with `files` committed first, once `ready` is there; what the merge answered.
fn while_merging(
    w: &World,
    files: &[String],
    ready: impl Fn() -> bool,
    then: impl FnOnce(),
) -> Result<Value, ReviewError> {
    std::thread::scope(|s| {
        let merge = s.spawn(|| w.merge_with(files));
        soon("the merge to get there", || ready() || merge.is_finished());
        then();
        merge.join().unwrap()
    })
}

fn soon(what: &str, done: impl Fn() -> bool) {
    let at = std::time::Instant::now();
    while !done() {
        assert!(at.elapsed() < Duration::from_secs(20), "waited too long for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn step(w: &World) -> Value {
    w.review.merge_step(&w.team, "dev").unwrap()["step"].clone()
}

/// A hook that says it runs by writing its process id in `pids`, does `script`, and waits until `go` is there (a minute
/// at most, so a failed test leaves none).
fn waits(w: &World, script: &str) -> String {
    let at = |f: &str| w._tmp.0.join(f).display().to_string();
    format!(
        "echo $$ >> '{}'\n{script}\ni=0; while [ ! -f '{}' ] && [ $i -lt 2000 ]; do i=$((i+1)); sleep 0.02; done",
        at("pids"),
        at("go")
    )
}

fn runs(w: &World) -> bool {
    w._tmp.0.join("pids").exists()
}

/// Every process the hooks wrote down has ended.
fn none_left(w: &World) -> bool {
    let pids = std::fs::read_to_string(w._tmp.0.join("pids")).unwrap();
    // SAFETY: signal 0 sends none, it only asks whether the process is there
    pids.split_whitespace().all(|p| unsafe { libc::kill(p.parse().unwrap(), 0) } != 0)
}

fn locks_left(w: &World) -> Vec<PathBuf> {
    let git = std::fs::read_dir(w.project.join(".git")).unwrap().flatten().map(|e| e.path());
    git.filter(|p| p.extension().is_some_and(|x| x == "lock")).collect()
}

#[test]
fn a_merge_says_its_step_while_the_projects_checks_run() {
    for name in ["pre-commit", "commit-msg"] {
        let (w, files) = mine_and_work(&format!("step-{name}"));
        hook(&w, name, &waits(&w, ""));
        assert_eq!(w.review.merge_step(&w.team, "dev").unwrap(), Value::Null);
        let merged = while_merging(
            &w,
            &files,
            || runs(&w),
            || {
                assert_eq!(step(&w), "checks");
                soon("a second", || w.review.merge_step(&w.team, "dev").unwrap()["seconds"] == 1);
                assert_eq!(w.review.merge_step(&w.team, "other").unwrap(), Value::Null);
                assert_eq!(w.review.merge_step("elsewhere", "dev").unwrap(), Value::Null);
                std::fs::write(w._tmp.0.join("go"), "").unwrap();
            },
        );
        assert_eq!(merged.unwrap()["committed"], json!(files));
        assert_eq!(w.review.merge_step(&w.team, "dev").unwrap(), Value::Null, "over");
    }
}

/// `checks` only with a hook that can check, and only until the commit is there. After it a stop is refused.
#[test]
fn a_merge_past_the_commit_goes_on() {
    for (name, says) in [("prepare-commit-msg", "commit"), ("post-commit", "merge"), ("pre-merge-commit", "merge")] {
        let (w, files) = mine_and_work(&format!("past-{name}"));
        if name == "post-commit" {
            hook(&w, "pre-commit", "exit 0");
        }
        hook(&w, name, &waits(&w, ""));
        let merged = while_merging(
            &w,
            &files,
            || runs(&w),
            || {
                assert_eq!(step(&w), says, "{name}");
                if says == "merge" {
                    let e = w.review.merge_stop(&w.team, "dev").unwrap_err();
                    assert_eq!(e.message, "Your edits are committed, so the merge goes on.");
                    assert_eq!(step(&w), says);
                }
                std::fs::write(w._tmp.0.join("go"), "").unwrap();
            },
        );
        assert_eq!(merged.unwrap()["committed"], json!(files), "{name}");
        assert_eq!(read(&w, "new.py"), "dev\n");
    }
}

/// A `commit-msg` hook can write the message anew: the commit is still the person's edits.
#[test]
fn a_commit_a_hook_gave_another_message_is_there_all_the_same() {
    let (w, files) = mine_and_work("subject");
    hook(&w, "commit-msg", "echo 'chore: save' > \"$1\"");
    hook(&w, "post-commit", &waits(&w, ""));
    let merged = while_merging(
        &w,
        &files,
        || runs(&w),
        || {
            assert_eq!(step(&w), "merge");
            let e = w.review.merge_stop(&w.team, "dev").unwrap_err();
            assert_eq!(e.message, "Your edits are committed, so the merge goes on.");
            std::fs::write(w._tmp.0.join("go"), "").unwrap();
        },
    );
    assert_eq!(merged.unwrap()["committed"], json!(files));
    // a time-out after the commit finds it too
    let (w, files) = mine_and_work("subject-late");
    hook(&w, "commit-msg", "echo 'chore: save' > \"$1\"");
    hook(&w, "post-commit", "sleep 30");
    commit_edits(p(&w), &files, "m", Duration::from_secs(1), &|| false).unwrap();
}

/// A stopped merge leaves the folder, the index, the branches and the agent's copy as they were, and no process.
#[test]
#[allow(clippy::type_complexity)]
fn a_stop_ends_the_checks_and_leaves_everything_as_it_was() {
    let mark = |w: &World| format!("echo $$ >> '{}'", w._tmp.0.join("pids").display());
    let cases: [(&str, &dyn Fn(&World) -> String); 6] = [
        // set the person's file aside and put it back on Ctrl+C, as pre-commit does with unstaged changes
        ("puts back", &|w| {
            let aside = w._tmp.0.join("aside").display().to_string();
            waits(w, &format!("trap \"sleep 0.3; mv '{aside}' README; exit 1\" INT; mv README '{aside}'"))
        }),
        ("slow", &|w| waits(w, "")),
        ("deaf", &|w| waits(w, "trap '' INT TERM HUP")),
        ("child", &|w| waits(w, &format!("sh -c \"{}; sleep 60\" &", mark(w).replace('$', "\\$")))),
        // a process group of its own, as `timeout` and a shell's job control make
        ("group", &|w| {
            waits(w, &format!("set -m\nsh -c \"trap '' INT; {}; sleep 60\" &", mark(w).replace('$', "\\$")))
        }),
        ("ends well", &|w| waits(w, "trap 'exit 0' INT")),
    ];
    for (name, script) in cases {
        let (w, files) = mine_and_work(&format!("stop-{}", name.replace(' ', "-")));
        std::fs::write(w.project.join("notes"), "untracked").unwrap();
        std::fs::write(w.project.join("staged"), "staged").unwrap();
        sh(&w.project, &["add", "staged"]);
        let files: Vec<String> = [&files[..], &["staged".into()]].concat();
        hook(&w, "pre-commit", &script(&w));
        let all = |w: &World| (state(w), folder_bytes(&w.dev), w.tip());
        let before = all(&w);
        let children = if ["child", "group"].contains(&name) { 2 } else { 1 };
        let pids = || std::fs::read_to_string(w._tmp.0.join("pids")).unwrap_or_default().lines().count();
        let merged = while_merging(
            &w,
            &files,
            || pids() == children,
            || {
                assert_eq!(w.review.merge_stop(&w.team, "dev").unwrap(), json!({"changed": []}), "{name}");
                assert!(none_left(&w), "{name}: a process of the hook is still there");
                assert_eq!((all(&w), locks_left(&w)), (before.clone(), vec![]), "{name}");
            },
        );
        assert_eq!(merged.unwrap_err().message, "The merge was stopped before your edits were committed.", "{name}");
        assert_eq!((all(&w), locks_left(&w)), (before, vec![]), "{name}");
        assert_eq!(w.review.merge_step(&w.team, "dev").unwrap(), Value::Null, "{name}");
        // and it can be merged again
        hook(&w, "pre-commit", "exit 0");
        assert_eq!(w.merge_with(&files).unwrap()["committed"], json!(files), "{name}");
    }
}

/// What a check changed before the stop stays as it left it, and is named; the person's own version is kept in git.
#[test]
fn a_stop_names_the_files_a_check_had_changed() {
    let (w, files) = mine_and_work("stop-changed");
    hook(&w, "pre-commit", &waits(&w, "echo formatted > README"));
    let main = w.main();
    let merged = while_merging(
        &w,
        &files,
        || runs(&w) && read(&w, "README") == "formatted\n",
        || {
            assert_eq!(w.review.merge_stop(&w.team, "dev").unwrap(), json!({"changed": ["README"]}));
        },
    );
    let e = merged.unwrap_err().message;
    assert_eq!(e, "The merge was stopped before your edits were committed. Changed: README.");
    assert_eq!(
        (read(&w, "README"), read(&w, "config.py"), w.main()),
        ("formatted\n".into(), "mine too\n".into(), main)
    );
    let kept = sh(&w.project, &["for-each-ref", "--format=%(refname)", "refs/assieme/edits"]);
    assert_eq!(sh(&w.project, &["show", &format!("{kept}:README")]), "mine");
}

/// A hook with a commit of its own: that commit is the project's and stays; the person's edits stay uncommitted.
#[test]
fn a_stop_after_a_hooks_own_commit_keeps_the_edits() {
    let (w, files) = mine_and_work("stop-own");
    let own = "git update-ref refs/heads/main $(git commit-tree HEAD^{tree} -p HEAD -m hook)";
    hook(&w, "pre-commit", &waits(&w, own));
    let was = w.main();
    let merged = while_merging(
        &w,
        &files,
        || runs(&w) && w.main() != was,
        || {
            assert_eq!(step(&w), "checks", "the hook's commit is not the person's");
            w.review.merge_stop(&w.team, "dev").unwrap();
        },
    );
    assert!(merged.is_err());
    assert_eq!((read(&w, "README"), read(&w, "config.py")), ("mine\n".into(), "mine too\n".into()));
    assert_eq!(sh(&w.project, &["log", "--format=%s", &format!("{was}..main")]), "hook");
    assert_eq!(sh(&w.project, &["status", "--porcelain"]), "M README\n M config.py");
    assert_eq!(locks_left(&w), Vec::<PathBuf>::new());
}

/// Two agents: a stop ends the merge of the one it names, also one that still waits for the other's to end.
#[test]
fn a_stop_never_touches_another_agents_merge() {
    let (w, files) = mine_and_work("stop-other");
    let other = w.project.join(".assieme/worktrees/other");
    let branch = format!("assieme/{}/other", w.team);
    sh(&w.project, &["worktree", "add", "-q", "-b", &branch, other.to_str().unwrap()]);
    commit(&other, "other.py", "other\n");
    let tip = sh(&w.project, &["rev-parse", &branch]);
    w.tested("other", "good");
    hook(&w, "pre-commit", &waits(&w, ""));
    let merged = while_merging(
        &w,
        &files,
        || runs(&w),
        || {
            std::thread::scope(|s| {
                let second = s.spawn(|| w.review.merged(&w.team, "other", &tip, false, &files));
                soon("the second merge", || !w.review.merge_step(&w.team, "other").unwrap().is_null());
                assert_eq!(w.review.merge_step(&w.team, "other").unwrap()["step"], Value::Null, "it has not begun");
                assert_eq!(w.review.merge_stop(&w.team, "other").unwrap(), json!({"changed": []}));
                soon("the stopped merge to answer", || second.is_finished()); // the person waits for it, not for dev's
                let e = second.join().unwrap().unwrap_err();
                assert_eq!(e.message, "The merge was stopped before your edits were committed.");
                assert_eq!(step(&w), "checks", "dev's goes on");
                std::fs::write(w._tmp.0.join("go"), "").unwrap();
            });
        },
    );
    assert_eq!(merged.unwrap()["committed"], json!(files));
    assert_eq!((read(&w, "new.py"), read(&w, "other.py")), ("dev\n".into(), String::new()));
}

#[test]
fn a_merge_that_ended_leaves_no_step_and_a_second_one_waits_its_turn() {
    let (w, files) = mine_and_work("steps-end");
    let gone =
        || (w.review.merge_step(&w.team, "dev").unwrap(), w.review.merge_stop(&w.team, "dev").unwrap_err().message);
    let none = (Value::Null, "No merge of dev is waiting for your project's checks.".to_string());
    assert_eq!(gone(), none);
    w.merge_with(&["README".into()]).unwrap_err(); // refused: another list
    assert_eq!(gone(), none);
    hook(&w, "pre-commit", "exit 1");
    w.merge_with(&files).unwrap_err();
    assert_eq!(gone(), none);
    // a crash
    let crashed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _step = w.review.begin_steps(&w.team, "dev").unwrap();
        assert_eq!(w.review.merge_step(&w.team, "dev").unwrap()["step"], Value::Null);
        panic!("crash");
    }));
    assert!(crashed.is_err());
    assert_eq!(gone(), none);
    // the same merge twice: a stop must not leave the second one to go on
    hook(&w, "pre-commit", &waits(&w, ""));
    let merged = while_merging(
        &w,
        &files,
        || runs(&w),
        || {
            let e = w.merge_with(&files).unwrap_err();
            assert_eq!(e.message, "Assieme is already merging dev's work.");
            assert_eq!(step(&w), "checks");
            w.review.merge_stop(&w.team, "dev").unwrap();
        },
    );
    assert!(merged.is_err());
    // without the person's edits there is no step to show
    sh(&w.project, &["checkout", "-q", "--", "."]);
    std::fs::remove_file(w.project.join(".git/hooks/pre-commit")).unwrap();
    std::fs::remove_file(w._tmp.0.join("pids")).unwrap();
    hook(&w, "pre-merge-commit", &waits(&w, ""));
    let merged = while_merging(
        &w,
        &[],
        || runs(&w),
        || {
            assert_eq!(gone(), none);
            std::fs::write(w._tmp.0.join("go"), "").unwrap();
        },
    );
    assert!(merged.is_ok(), "{merged:?}");
}

/// The world's team as it is saved: `planner` at `level`, which only reads, and `dev` under it.
fn led(w: &World, level: &str) {
    let dir = w.review.teams.join(&w.team);
    let toml = format!(
        "name = {:?}\nproject = {:?}\n\
         [[role]]\nname = \"planner\"\nagent = \"claude\"\nbrief = \"p.md\"\ncheckout = \"read-only\"\nlevel = {level:?}\n\
         [[role]]\nname = \"dev\"\nagent = \"claude\"\nbrief = \"d.md\"\nparent = \"planner\"\n",
        w.team,
        w.project.display()
    );
    std::fs::write(dir.join("team.toml"), toml).unwrap();
    ["p.md", "d.md"].iter().for_each(|f| std::fs::write(dir.join(f), "Work.").unwrap());
}

/// The last row of the world's Activity log.
fn last_row(w: &World) -> Value {
    live::recent_actions(w.review.log.as_deref(), 0).pop().unwrap_or_default()
}

/// The agent goes on in its copy after its lead merged its work, and Undo takes the merge out again.
#[test]
fn a_lead_with_full_control_merges_tested_work_and_the_agent_goes_on() {
    let w = world("t1", true);
    led(&w, "full");
    w.review.set_test_command("t1", "true").unwrap();
    commit(&w.dev, "a.txt", "a\n");
    let (old, tip) = (w.main(), w.tip());
    let out = w.review.agent_merged("t1", "planner", "dev", &tip[..10]).unwrap();
    assert_eq!((&out["base"], &out["tests"]), (&json!("main"), &json!("Tests pass")));
    assert!(w.project.join("a.txt").is_file() && w.dev.is_dir() && w.branch_exists());
    let row = last_row(&w);
    assert_eq!((&row["by"], &row["agent"], &row["undo"]), (&json!("agent"), &json!("dev"), &json!(true)));
    assert_eq!((&row["title"], &row["reason"]), (&json!("planner merged dev's work into main"), &json!("Tests pass.")));
    assert_eq!((&row["files"], &row["base"], &row["actor"]), (&json!(1), &json!("main"), &json!("planner")));
    assert!(row["no_tests"].is_null() && row["task"].is_null(), "{row}");
    let again = w.review.agent_merged("t1", "planner", "dev", &tip).unwrap_err().message;
    assert_eq!(again, "dev has no new work to merge.");
    commit(&w.dev, "b.txt", "b\n");
    w.core.answer("terminal.send", json!({}));
    let labels = json!({"assieme.team": "t1", "assieme.role": "planner"});
    w.core.answer("terminal.list", json!({"terminals": [{"address": "t9", "labels": labels, "state": "live"}]}));
    w.review.undone(row["id"].as_str().unwrap()).unwrap();
    assert_eq!((w.main(), w.dev.join("b.txt").is_file(), w.branch_exists()), (old, true, true));
    let sent: Vec<String> = w.core.calls("terminal.send").iter().map(|p| text_of(&p["text"])).collect();
    let told = format!("The person undid the merge of `dev`'s work up to commit {} into `main`.", &tip[..10]);
    assert!(sent.iter().any(|t| t.contains(&told)), "its lead would merge it again with the next commit: {sent:?}");
}

#[test]
fn a_failed_test_stops_an_agents_merge_also_when_only_the_two_together_fail() {
    let w = world("t1", true);
    led(&w, "full");
    // each change alone passes
    commit(&w.dev, "check.sh", "[ ! -e a.txt ] || [ ! -e b.txt ]\n");
    commit(&w.dev, "a.txt", "a\n");
    commit(&w.project, "b.txt", "b\n");
    w.review.set_test_command("t1", "sh check.sh").unwrap();
    let old = w.main();
    let e = w.review.agent_merged("t1", "planner", "dev", &w.tip()).unwrap_err().message;
    assert!(e.starts_with("Not merged: Tests fail") && e.contains("with `main`"), "{e}");
    assert_eq!(w.main(), old);
    let row = last_row(&w);
    assert_eq!(
        (&row["action"], &row["title"]),
        (&json!("not_merged"), &json!("planner did not merge dev's work into main"))
    );
    assert_eq!((&row["agent"], &row["by"], &row["undo"]), (&json!("dev"), &json!("agent"), &json!(false)));
    let reason = row["reason"].as_str().unwrap();
    assert!(reason.starts_with("Tests fail") && reason.contains("with main"), "Activity shows it as is: {row}");
}

#[test]
fn only_the_top_agent_at_full_control_merges_and_only_its_teams_work() {
    let w = world("t1", true);
    commit(&w.dev, "a.txt", "a\n");
    let (old, tip) = (w.main(), w.tip());
    let refused = |by: &str, role: &str| w.review.agent_merged("t1", by, role, &tip).unwrap_err().message;
    led(&w, "trusted");
    assert!(refused("planner", "dev").contains("Full control"));
    led(&w, "full");
    assert!(refused("dev", "dev").contains("Full control"));
    assert!(refused("planner", "planner").contains("no work"), "it only reads");
    assert!(refused("planner", "other").contains("no work"));
    let e = w.review.agent_merged("t1", "planner", "dev", &old).unwrap_err().message;
    assert!(e.contains("not the latest commit"), "{e}");
    std::fs::write(w.dev.join("a.txt"), "changed\n").unwrap();
    assert!(refused("planner", "dev").contains("uncommitted changes"));
    assert_eq!(w.main(), old);
}

#[test]
fn a_project_without_tests_merges_and_the_row_says_so() {
    let w = world("t1", true);
    led(&w, "full");
    commit(&w.dev, "a.txt", "a\n");
    let out = w.review.agent_merged("t1", "planner", "dev", &w.tip()).unwrap();
    assert_eq!(out["tests"], "No tests ran: this project has no test command");
    let row = last_row(&w);
    assert_eq!(row["reason"], "No tests ran: this project has no test command.");
    assert_eq!(row["no_tests"], row["reason"]);
}

#[test]
fn a_folder_without_tests_does_not_stop_an_agents_merge() {
    let none = || check("none", "No tests found", "");
    let api = combine(vec![(PathBuf::from("api"), none())], &[]);
    assert_eq!(api["text"], "No tests found in api");
    for found in [none(), api] {
        assert_eq!(agent::passed(&found, "main", true).unwrap(), "No tests ran: none were found");
    }
    let broken = combine(vec![(PathBuf::from("api"), check("none", "Couldn't run the tests", ""))], &[]);
    let e = agent::passed(&broken, "main", true).unwrap_err().message;
    assert_eq!(e, "Not merged: Couldn't run the tests in api.");
}

/// The agent resolves it in its own copy, where it may not run `git merge`; its lead then merges the new commit.
#[test]
fn a_conflict_goes_to_the_agent_and_the_lead_is_told() {
    let w = world("t1", true);
    led(&w, "full");
    w.core.answer("terminal.send", json!({}));
    commit(&w.dev, "a.txt", "dev\n");
    commit(&w.project, "a.txt", "main\n");
    let e = w.review.agent_merged("t1", "planner", "dev", &w.tip()).unwrap_err().message;
    assert!(e.contains("conflicts with main in a.txt") && e.contains("asked `dev`"), "{e}");
    assert_eq!(last_row(&w)["reason"], "It conflicts with main in a.txt.");
    let sent = w.core.calls("terminal.send");
    assert!(sent.iter().any(|p| p["text"].as_str().is_some_and(|t| t.contains("Edit them so that both changes work"))));
    assert!(git(w.dev.to_str().unwrap(), &["rev-parse", "--verify", "--quiet", "MERGE_HEAD"]).ok());
}

/// A coding agent stops waiting for a tool that takes long, so the tool answers and the result comes as a message.
#[test]
fn an_agent_gets_the_result_of_long_tests_as_a_message() {
    let w = world("t1", true);
    led(&w, "full");
    w.core.answer("terminal.send", json!({}));
    w.review.set_test_command("t1", "sleep 1").unwrap();
    commit(&w.dev, "a.txt", "a\n");
    let (tip, World { review, core, project, _tmp, .. }) = (w.tip(), w);
    let review = Arc::new(review);
    let ask = || review.merge_work(["t1", "planner", "p1"], "dev", &tip, Duration::from_millis(50)).unwrap();
    assert_eq!(ask()["merged"], false);
    assert_eq!(ask()["merged"], false, "a second call starts no second run");
    let told =
        || core.calls("terminal.send").iter().any(|p| p["text"].as_str().is_some_and(|t| t.contains("Merged `dev`")));
    for _ in 0..200 {
        if told() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(told() && project.join("a.txt").is_file());
}

#[test]
fn the_top_agent_pushes_the_branch_its_team_works_into_and_never_a_file_git_ignores() {
    let w = world("t1", true);
    led(&w, "full");
    let origin = w._tmp.0.join("origin.git");
    let at_origin = || sh(&origin, &["rev-parse", "main"]);
    let push = |by: &str| w.review.agent_push("t1", by).map_err(|e| e.message);
    assert!(push("planner").unwrap_err().contains("no remote called origin"));
    sh(&w.project, &["init", "-q", "--bare", "-b", "main", origin.to_str().unwrap()]);
    sh(&w.project, &["remote", "add", "origin", origin.to_str().unwrap()]);
    sh(&w.project, &["push", "-q", "origin", "main"]);
    assert_eq!(push("planner").unwrap()["pushed"], false, "origin has it all");
    commit(&w.project, "a.txt", "a\n");
    assert!(push("dev").unwrap_err().contains("Full control"));
    assert_eq!((&push("planner").unwrap()["pushed"], at_origin()), (&json!(true), w.main()));
    let row = last_row(&w);
    assert_eq!((&row["title"], &row["reason"]), (&json!("planner pushed main to origin"), &json!("1 commit.")));
    assert_eq!((&row["by"], &row["agent"]), (&json!("agent"), &json!("planner")));
    assert_eq!((&row["base"], &row["host"]), (&json!("main"), &json!("origin")));
    for (url, host) in [
        ("git@github.com:a/b.git", "GitHub"),
        ("https://x@github.com/a/b", "GitHub"),
        ("https://git.example.com/github.com/b", "origin"),
        ("https://notgithub.com/a/b", "origin"),
    ] {
        assert_eq!(agent::host(url), host, "{url}");
    }

    std::fs::write(w.project.join(".gitignore"), "*.key\n").unwrap();
    std::fs::write(w.project.join("my.key"), "k\n").unwrap();
    sh(&w.project, &["add", "-f", ".gitignore", "my.key"]);
    sh(&w.project, &["commit", "-q", "-m", "key"]);
    let e = push("planner").unwrap_err();
    assert!(e.contains("`my.key`") && at_origin() != w.main(), "{e}");
}
