//! Running an agent's tests: which command, where, with what limits, and what the result says.
use super::*;

/// Each makes its folder a Python project of its own.
const PYTEST_FILES: [&str; 4] = ["pytest.ini", "tox.ini", "pyproject.toml", "setup.py"];

/// The project's test command, read from what is in its folder; None when there isn't one we can run.
pub fn test_command(path: &Path) -> Option<Vec<String>> {
    let has = |name: &str| path.join(name).is_file();
    let cmd = |words: &[&str]| Some(words.iter().map(|w| w.to_string()).collect());
    // the project's own recipe first: it holds the isolation and limits its tests need
    if just_recipe(path, &["test"]).is_some() {
        cmd(&["just", "test"])
    } else if has("uv.lock") {
        cmd(&["uv", "run", "pytest", "-q"])
    } else if PYTEST_FILES.iter().any(|f| has(f)) {
        cmd(&["python3", "-m", "pytest", "-q"])
    } else if has("package.json") {
        let package = std::fs::read_to_string(path.join("package.json"))
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .unwrap_or_default();
        let script = package["scripts"]["test"].as_str().unwrap_or_default();
        // only a package that installs nothing runs without node_modules; a workspace root installs its members'
        let installs = ["dependencies", "devDependencies", "optionalDependencies", "peerDependencies"]
            .iter()
            .any(|k| package[k].as_object().is_some_and(|o| !o.is_empty()))
            || !package["workspaces"].is_null();
        let runnable = !script.is_empty()
            && !script.contains("no test specified")
            && (!installs || path.join("node_modules").is_dir());
        if runnable { cmd(&["npm", "test", "--silent"]) } else { None }
    } else if has("Cargo.toml") {
        cmd(&["cargo", "test"])
    } else if has("go.mod") {
        cmd(&["go", "test", "./..."])
    } else if has("Makefile") {
        let text = String::from_utf8_lossy(&std::fs::read(path.join("Makefile")).unwrap_or_default()).into_owned();
        text.lines().any(|l| l.starts_with("test:")).then(|| vec!["make".into(), "test".into()])
    } else if just_recipe(path, &["check"]).is_some() {
        cmd(&["just", "check"])
    } else if plain_pytest(path) {
        cmd(&["python3", "-m", "pytest", "-q"])
    } else {
        None
    }
}

/// The words of every test command a person chose for a team.
pub(crate) fn chosen_tests() -> Vec<Vec<String>> {
    let file = std::fs::read(crate::quiet::state_dir().join(TEAM_TESTS)).unwrap_or_default();
    let all: BTreeMap<String, crate::reviewer::runs::Command> = serde_json::from_slice(&file).unwrap_or_default();
    all.into_values().map(|c| c.argv).collect()
}

/// The first of `names` that the folder's justfile has as a recipe.
pub(super) fn just_recipe(path: &Path, names: &[&'static str]) -> Option<&'static str> {
    let file = ["justfile", "Justfile", ".justfile"].iter().map(|n| path.join(n)).find(|p| p.is_file())?;
    let text = std::fs::read_to_string(file).ok()?;
    // a recipe starts at the margin, `test:` or `test *args:`; `test := ...` is an assignment
    let has = |name: &str| {
        text.lines().any(|l| {
            l.strip_prefix(name)
                .is_some_and(|rest| rest.starts_with([':', ' ']) && rest.contains(':') && !rest.contains(":="))
        })
    };
    names.iter().copied().find(|r| has(r))
}

/// The test commands that cover the changed files, each with its folder relative to `path`, and the folders whose
/// package has tests Assieme can't run. A file's command is the nearest one in its folder or above it; a Cargo package
/// inside a workspace whose root has its own recipe runs that recipe, and a bare folder of Python tests runs with the
/// pytest project above it. A `package.json` with no runnable test script stops the climb: its tests are that
/// package's, not a parent's. A file with no command above it is left out.
pub(crate) fn nearest_test(path: &Path, changed: &[String]) -> (Vec<(PathBuf, Vec<String>)>, Vec<PathBuf>) {
    let (mut runs, mut blocked) = (BTreeMap::new(), BTreeSet::new());
    for file in changed {
        let mut dir = Path::new(file).parent().unwrap_or(Path::new("")).to_path_buf();
        // a `..` in a path would leave the agent's folder
        if dir.components().any(|c| !matches!(c, std::path::Component::Normal(_))) {
            continue;
        }
        loop {
            if let Some(cmd) = test_command(&path.join(&dir)) {
                let (dir, cmd) = if cmd[0] == "cargo" {
                    workspace_recipe(path, &dir).unwrap_or((dir, cmd))
                } else {
                    pytest_project(path, dir, cmd)
                };
                runs.insert(dir, cmd);
                break;
            }
            if path.join(&dir).join("package.json").is_file() {
                blocked.insert(dir);
                break;
            }
            if !dir.pop() {
                break;
            }
        }
    }
    (runs.into_iter().collect(), blocked.into_iter().collect())
}

/// The root of the Cargo workspace above `dir`, when its own command is not a bare `cargo test`.
pub(super) fn workspace_recipe(path: &Path, dir: &Path) -> Option<(PathBuf, Vec<String>)> {
    let root = dir.ancestors().skip(1).find(|a| {
        let toml = std::fs::read_to_string(path.join(a).join("Cargo.toml")).unwrap_or_default();
        toml.lines().any(|l| l.trim() == "[workspace]")
    })?;
    test_command(&path.join(root)).filter(|cmd| cmd[0] != "cargo").map(|cmd| (root.to_path_buf(), cmd))
}

/// The folder and command that run the tests of `dir`: when it only holds test files, those of the nearest folder above
/// with a command, if that is pytest too.
fn pytest_project(path: &Path, mut dir: PathBuf, mut cmd: Vec<String>) -> (PathBuf, Vec<String>) {
    while cmd[0] == "python3" && !PYTEST_FILES.iter().any(|f| path.join(&dir).join(f).is_file()) {
        let above = dir.ancestors().skip(1).find_map(|a| Some((a.to_path_buf(), test_command(&path.join(a))?)));
        let Some(above) = above.filter(|(_, cmd)| cmd.iter().any(|w| w == "pytest")) else { break };
        (dir, cmd) = above;
    }
    (dir, cmd)
}

/// A folder as the Checks list names it.
pub(super) fn place(dir: &Path) -> String {
    if dir.as_os_str().is_empty() { "the top folder".into() } else { dir.display().to_string() }
}

pub(super) fn places(dirs: &[&Path]) -> String {
    dirs.iter().map(|d| place(d)).collect::<Vec<_>>().join(", ")
}

/// Folders whose package has tests that can't run here.
pub(super) fn blocked_check(blocked: &[PathBuf]) -> Value {
    let dirs: Vec<&Path> = blocked.iter().map(PathBuf::as_path).collect();
    let detail = format!(
        "{} has a package.json without a test script Assieme can run, or without its node_modules installed. {AGAIN}",
        places(&dirs)
    );
    check("none", "Couldn't run the tests", &detail)
}

/// One result from each folder's run: a failure first, the one with failed tests before the others, then a run that was
/// stopped, then one that couldn't start, then the packages that couldn't run, then a pass whose output counted a failed
/// test. A result names its folder when it is not the top folder's alone. Its skipped tests are those of all runs, and
/// left out when one did not say. `unfinished` when a run was stopped, or one failed and others did not run;
/// `none_failed` beside it when no folder's run failed.
pub(super) fn combine(results: Vec<(PathBuf, Value)>, blocked: &[PathBuf]) -> Value {
    let named = |(dir, v): &(PathBuf, Value)| {
        let mut v = v.clone();
        if results.len() > 1 || !blocked.is_empty() || !dir.as_os_str().is_empty() {
            let (text, top) = (v["text"].as_str().unwrap_or(""), dir.as_os_str().is_empty());
            v["text"] = json!(match v["state"].as_str() {
                Some("none") => format!("{text} in {}", place(dir)),
                _ if top => format!("Top folder: {text}"),
                _ => format!("{}: {text}", place(dir)),
            });
        }
        v
    };
    fn some_failed(v: &Value) -> bool {
        v["failed"].as_i64() > Some(0)
    }
    let first = |is: fn(&Value) -> bool| results.iter().find(|(_, v)| is(v));
    let worst = first(|v| v["state"] == "bad" && some_failed(v))
        .or(first(|v| v["state"] == "bad" && v["none_failed"] != true))
        .or(first(|v| v["state"] == "bad"))
        .or(first(|v| v["state"] != "ok"));
    let skipped: Option<i64> = results.iter().map(|(_, v)| v["skipped"].as_i64()).sum();
    let (empty, ran): (Vec<_>, Vec<_>) = results.iter().partition(|(_, v)| v["none_ran"] == true);
    let [empty, ran] = [empty, ran].map(|of| of.into_iter().map(|(d, _)| d.as_path()).collect::<Vec<_>>());
    let without = if empty.is_empty() { String::new() } else { format!("No test ran in {}.", places(&empty)) };
    let mut out = if let Some(worst) = worst {
        named(worst)
    } else if !blocked.is_empty() {
        let mut v = blocked_check(blocked);
        let (counted, clean): (Vec<_>, Vec<_>) =
            results.iter().filter(|(_, v)| v["none_ran"] != true).partition(|(_, v)| some_failed(v));
        let clean: Vec<&Path> = clean.into_iter().map(|(d, _)| d.as_path()).collect();
        let pass = if clean.is_empty() { String::new() } else { format!("Tests pass in {}.", places(&clean)) };
        let mut said = vec![pass];
        said.extend(counted.into_iter().map(|r| format!("{}.", named(r)["text"].as_str().unwrap_or(""))));
        said.extend([without, v["detail"].as_str().unwrap_or("").to_string()]);
        said.retain(|s| !s.is_empty());
        v["detail"] = json!(said.join(" "));
        v
    } else if let Some(counted) = first(some_failed) {
        named(counted)
    } else if let [one] = &results[..] {
        named(one)
    } else if ran.is_empty() {
        let mut v = check("ok", &format!("{} in {}", none_ran_text(skipped), places(&empty)), "");
        v["none_ran"] = json!(true);
        v
    } else {
        check("ok", &format!("Tests pass in {}", places(&ran)), &without)
    };
    match skipped.filter(|_| blocked.is_empty()) {
        Some(n) => out["skipped"] = json!(n),
        None => drop(out.as_object_mut().and_then(|o| o.remove("skipped"))),
    }
    let any = |key: &str, is: Value| results.iter().any(|(_, v)| v[key] == is);
    let not_run = !blocked.is_empty() || any("state", json!("none"));
    if any("unfinished", json!(true)) || (out["state"] == "bad" && not_run) {
        out["unfinished"] = json!(true);
    }
    out
}

/// What a test run gets besides the person's own variables: four build jobs, and the light nextest profile where the
/// project defines one.
pub(super) fn run_limits(dir: &Path) -> Vec<(&'static str, &'static str)> {
    let nextest = std::fs::read_to_string(dir.join(".config/nextest.toml")).unwrap_or_default();
    let mut out = vec![crate::launch::RUST_JOBS];
    if nextest.lines().any(|l| l.trim() == "[profile.light]") {
        out.push(("NEXTEST_PROFILE", "light"));
    }
    out
}

/// Python tests with no project file: `test_*.py` at the top, or a `tests` folder of them.
pub(super) fn plain_pytest(path: &Path) -> bool {
    let tests_in = |dir: &Path| {
        std::fs::read_dir(dir).into_iter().flatten().flatten().any(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.starts_with("test_") && name.ends_with(".py")
        })
    };
    tests_in(path) || tests_in(&path.join("tests"))
}

/// Said when the core doesn't answer: `{role}` is the agent's name.
pub(super) const UNKNOWN: &str =
    "Assieme's runtime didn't answer, so it can't tell whether {role} is still working. Try again in a moment.";

pub(super) const AGAIN: &str = "Install what it needs, then open Review again to run the tests again.";
/// No test command found: the files Assieme looks for.
pub(super) const CONTAINER_TESTS: &str =
    "Tests of a container agent's work don't run on this Mac. Run them in its container.";

pub(super) const NO_COMMAND: &str = "No test command was found in the changed files' folders or above them: a justfile test or \
                          check recipe, a package.json test script, Cargo.toml, a Makefile test target, or Python \
                          test_*.py files.";

/// The files that say which packages a project needs, in any folder.
const LOCKFILES: &[&str] = &[
    ":(glob)**/package-lock.json",
    ":(glob)**/pnpm-lock.yaml",
    ":(glob)**/yarn.lock",
    ":(glob)**/bun.lock",
    ":(glob)**/uv.lock",
    ":(glob)**/poetry.lock",
    ":(glob)**/requirements*.txt",
];

/// What a run in which no test passed or failed says; `skipped`: how many were skipped, when known.
fn none_ran_text(skipped: Option<i64>) -> String {
    match skipped.unwrap_or(0) {
        0 => "No test ran".into(),
        1 => "The only test was skipped".into(),
        n => format!("All {n} tests were skipped"),
    }
}

/// What a finished test run means, in words for the Checks list.
pub(super) fn test_result(cmd: &[String], rc: i32, output: &str) -> Value {
    if rc == 5 && cmd.iter().any(|c| c == "pytest") {
        return check("none", "No tests found", ""); // pytest: nothing collected
    }
    let (passed, failed) = crate::reviewer::runs::counts(&cmd[0], output);
    let total = passed + failed;
    // also with exit code 0, as after `| tee log`
    let file_failed = crate::reviewer::runs::file_failed(output);
    if !file_failed && (rc == 127 || (rc != 0 && total == 0 && CANT_START.is_match(output))) {
        // a real failure may log those words too. The line that says what is missing, and what to do about it.
        let why = output
            .lines()
            .find(|l| CANT_START.is_match(l))
            .or_else(|| output.lines().rev().find(|l| !l.trim().is_empty()));
        let why = why.map_or(String::new(), |l| format!(": {}", l.trim()));
        return check("none", "Couldn't run the tests", &format!("`{}` didn't start{why}\n{AGAIN}", cmd.join(" ")));
    }
    let with_counts = |v: Value| {
        let mut v = counted(v, passed, failed);
        if let Some(n) = crate::reviewer::runs::skipped(output) {
            v["skipped"] = json!(n);
        }
        v
    };
    // unittest ends with 5 when it found no test, from Python 3.12
    let ended_well = !file_failed && (rc == 0 || (rc == 5 && output.lines().any(|l| l == "NO TESTS RAN")));
    if let Some(n) = crate::reviewer::runs::none_ran(output).filter(|_| ended_well && total == 0) {
        let mut v = with_counts(check("ok", &none_ran_text(Some(n)), "")); // "ok": it can merge
        v["none_ran"] = json!(true);
        if n > 0 {
            v["skipped"] = json!(n);
        }
        return v;
    }
    if rc == 0 && !file_failed {
        let text = if total > 0 { format!("Tests pass, {passed} of {total}") } else { "Tests pass".into() };
        return with_counts(check("ok", &text, ""));
    }
    let lines: Vec<&str> = output.trim().lines().collect();
    let tail = lines[lines.len().saturating_sub(15)..].join("\n");
    let text = if failed > 0 { format!("{failed} of {total} tests fail") } else { "Tests fail".into() };
    let mut bad = check("bad", &text, &tail);
    if let Some(name) = first_failing(output).filter(|_| failed > 0) {
        bad["named"] = json!(name);
    }
    with_counts(bad)
}

/// A run that ended before its tests did: it says nothing of the work.
fn unfinished(text: &str, detail: &str) -> Value {
    let mut v = check("bad", text, detail);
    v["unfinished"] = json!(true);
    v["none_failed"] = json!(true);
    v
}

/// The first failing test the output names, without its path; its file when only that is named.
fn first_failing(output: &str) -> Option<String> {
    static VITEST: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\.(?:test|spec)\.[jt]sx? > (.+?)(?:\s+\d+\s?ms)?\s*$").expect("a fixed pattern"));
    // `test net::error::is_read ... ok` has a word for failing in its name
    let lines = || output.lines().filter(|l| claim::FAIL_LINE.is_match(l) && !claim::PASS_LINE.is_match(l));
    let named = |l: &str| {
        if let Some(c) = VITEST.captures(l) {
            return Some(c[1].to_string());
        }
        let c = claim::NAME.captures(l)?;
        let m = c.get(1).or(c.get(2))?;
        // `tests/test_retry.py:33: Failed` names a file
        let is_file = l[m.end()..].starts_with(".py") || m.as_str().contains(".test.") || m.as_str().contains(".spec.");
        (!is_file).then(|| m.as_str().rsplit("::").next().unwrap_or_default().to_string())
    };
    let file = |l: &str| claim::NAME.captures(l)?.get(2).map(|m| m.as_str().to_string()).filter(|f| f.contains('.'));
    lines().find_map(named).or_else(|| lines().find_map(file))
}

/// A run's counts on its check, for the one Tests line and the Done list; none when no summary was read.
pub(super) fn counted(mut v: Value, passed: i64, failed: i64) -> Value {
    if passed + failed > 0 {
        v["passed"] = json!(passed);
        v["failed"] = json!(failed);
    }
    v
}

/// No run of the team's full test command yet: Merge and Review treat it as no result, and an extra run shows beside it.
fn untested() -> Value {
    let mut v = check("none", "Not tested yet", "Open Review to run the tests.");
    v["untested"] = json!(true);
    v
}

/// The commit the tests of `tip` run on: what merging it into `base` gives, so that two changes which pass alone and fail
/// together show it before the merge. `tip` itself when the two conflict: that merge waits for another commit anyway.
pub(super) fn tested_on(project: &str, base: &str, tip: &str) -> String {
    agent::merge_result(project, base, tip).unwrap_or_else(|_| tip.into())
}

/// Whether the result `t` of `tip` is of a run on the files of the commit `on`: the person's saved edits in between make
/// another commit of the same files.
pub(super) fn is_on(project: &str, t: &Value, tip: &str, on: &str) -> bool {
    let ran = t["on"].as_str().unwrap_or(tip);
    ran == on || git(project, &["diff", "--quiet", ran, on, "--"]).ok()
}

/// [`Review::tested_state`] when a merge of `tip` goes on top of `onto`.
pub(super) fn tested_on_top(project: &str, onto: &str, tip: &str, stored: &Value) -> Option<&'static str> {
    let now = tested_on(project, onto, tip);
    if !is_on(project, stored, tip, &now) {
        return Some("earlier");
    }
    if now != tip || git(project, &["merge-base", "--is-ancestor", onto, tip]).ok() {
        return Some("together");
    }
    conflicts(project, onto, tip).filter(|files| !files.is_empty()).map(|_| "conflict")
}

/// Stores how a run of `tip` ended, and when (`at`). `kept`: what stands instead when another command ran, with that run as its `extra`:
/// a failure whatever the other command says, any other result only beside a pass.
fn store(state: &Mutex<State>, project: &str, tip: &str, kept: Option<Value>, mut result: Value) {
    let (key, mut st) = ((project.to_string(), tip.to_string()), lock(state));
    result["at"] = crate::activity::hhmm(Some(crate::status::now_utc()));
    if let Some(mut main) = kept.filter(|k| k["state"] == "bad" || result["state"] == "ok") {
        main["extra"] = result;
        result = main;
    } else if let Some(extra) = st.tests.get(&key).and_then(|running| running.get("extra")) {
        result["extra"] = extra.clone();
    }
    st.tests.insert(key, result);
}

/// Runs the tests; a crash stores a failed result (so it can be retested) and removes the checkout.
pub(super) fn run_guarded(
    state: &Mutex<State>,
    project: &str,
    [tip, on]: [&str; 2],
    kept: Option<Value>,
    run: impl FnOnce(),
) {
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)).is_err() {
        let mut stopped =
            unfinished("Couldn't finish the tests", "The test run stopped unexpectedly. Run the tests again.");
        stopped["on"] = json!(on);
        store(state, project, tip, kept, stopped);
        git(project, &["worktree", "remove", "--force", &format!("{project}/.assieme/test-runs/{on}")]);
    }
}

/// Removes the test checkouts a stopped brain left in `project`. One that a program still works in stays: its tests may
/// have outlived the brain. The caller holds the project's test lock.
pub(super) fn remove_left_checkouts(project: &str) {
    let commit = |name: &str| matches!(name.len(), 40 | 64) && name.bytes().all(|b| b.is_ascii_hexdigit());
    let left: Vec<PathBuf> = std::fs::read_dir(format!("{project}/.assieme/test-runs"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| commit(&e.file_name().to_string_lossy()))
        .filter_map(|e| e.path().canonicalize().ok()) // as lsof names it
        .collect();
    if left.is_empty() {
        return;
    }
    let mut lsof = Command::new("lsof");
    lsof.args(["-d", "cwd", "-Fn"]);
    let Ok(Some(listed)) = setup::run(lsof, None, Duration::from_secs(30)) else { return };
    let listed = String::from_utf8_lossy(&listed.stdout);
    let used: Vec<&Path> = listed.lines().filter_map(|l| l.strip_prefix('n')).map(Path::new).collect();
    if used.is_empty() {
        return; // this program has a folder too: lsof couldn't tell
    }
    for checkout in left.iter().filter(|c| !used.iter().any(|u| u.starts_with(c))) {
        git(project, &["worktree", "remove", "--force", &checkout.to_string_lossy()]);
    }
}

/// How one test command ended: its exit code and output, None past the time limit, Err when it couldn't start.
pub(super) type Ran = Result<Option<(i32, String)>, String>;

/// Each command of `runs` (a folder, relative to the top, and the command run there) one after another, in a throwaway
/// checkout of `tip` that goes afterwards. None when no checkout could be made.
pub(super) fn run_in_checkout(
    project: &str,
    path: &str,
    tip: &str,
    runs: &[(PathBuf, Vec<String>)],
) -> Option<Vec<(PathBuf, Vec<String>, Ran)>> {
    let checkout = format!("{project}/.assieme/test-runs/{tip}");
    git(project, &["worktree", "remove", "--force", &checkout]); // left behind if the brain stopped mid-run
    if !git_for(project, &["worktree", "add", "--detach", &checkout, tip], TESTS_TIMEOUT).ok() {
        return None;
    }
    let mut results = vec![];
    for (dir, cmd) in runs {
        for name in DEPENDENCIES {
            // installed in the agent's worktree, and not part of the commit: at the top and in the command's folder
            for at in [Path::new(""), dir.as_path()] {
                let (from, to) = (Path::new(path).join(at).join(name), Path::new(&checkout).join(at).join(name));
                if from.is_dir() && !to.exists() {
                    let _ = std::os::unix::fs::symlink(from, to);
                }
            }
        }
        let at = Path::new(&checkout).join(dir);
        let env = crate::runtime::clean_env(&std::env::vars().collect()); // no watch mode, no colour codes
        let mut run = Command::new(&cmd[0]);
        run.args(&cmd[1..])
            .current_dir(&at)
            .env_clear()
            .envs(env)
            .envs(crate::launch::core_limits())
            .envs(run_limits(&at))
            .env("CI", "1")
            .env("NO_COLOR", "1");
        let ran = match setup::run(run, None, git_limit(TESTS_TIMEOUT)) {
            Ok(Some(o)) => Ok(Some((
                o.status.code().unwrap_or(-1),
                format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)),
            ))),
            Ok(None) => Ok(None),
            Err(e) => Err(e.to_string()), // the command itself is missing
        };
        results.push((dir.clone(), cmd.clone(), ran));
    }
    git(project, &["worktree", "remove", "--force", &checkout]);
    Some(results)
}

/// Puts the command on a check of one command's run.
pub(super) fn name_command(check: &mut Value, runs: &[(PathBuf, Vec<String>)]) {
    if let [(dir, cmd)] = runs {
        let c = crate::reviewer::runs::Command { dir: dir.to_string_lossy().into_owned(), argv: cmd.clone() };
        check["command"] = json!(c.text());
    }
}

/// In a throwaway checkout of the commit `on`, for the result of the agent's commit `tip`: the result is about exactly
/// that commit, and whatever the tests generate can't look like the agent's uncommitted work.
/// `blocked`: the packages whose tests can't run, named in the result.
/// `kept`: the commit's result when this is a run of another command (`store`).
pub(super) fn run_tests(
    state: &Mutex<State>,
    project: &str,
    path: &str,
    [tip, on]: [&str; 2],
    runs: &[(PathBuf, Vec<String>)],
    blocked: &[PathBuf],
    kept: Option<Value>,
) {
    let gate = lock(state).test_locks.entry(project.to_string()).or_default().clone();
    let _one_suite_at_a_time = lock(&gate);
    // a narrow command starts at once; the project's own tests wait for their turn with the agents' full runs
    let full = runs.iter().any(|(_, cmd)| crate::queue::heavy(&cmd.join(" "), Some(path)).is_some());
    let say = |text: &str, detail: &str| {
        let key = (project.to_string(), tip.to_string());
        if let Some(t) = lock(state).tests.get_mut(&key).filter(|t| t["state"] == "running") {
            (t["text"], t["detail"]) = (json!(text), json!(detail));
        }
    };
    let _turn = full.then(|| {
        let mut waited = false;
        let turn = crate::queue::turn(|| {
            waited = true;
            say(
                "Waiting to run the tests…",
                "A full test run or build is going on this Mac. The tests start by themselves.",
            );
        });
        if waited {
            say("Running the tests…", "");
        }
        turn
    });
    let mut result = match run_in_checkout(project, path, on, runs) {
        None => check("none", "Couldn't run the tests", "Assieme couldn't make a checkout of this commit to test it."),
        Some(ran) => {
            let failing = claim::all_failing(&ran).filter(|_| blocked.is_empty());
            let results = ran
                .into_iter()
                .map(|(dir, cmd, ran)| {
                    let one = match ran {
                        Ok(Some((rc, output))) => test_result(&cmd, rc, &output),
                        Ok(None) => unfinished("Tests took over 15 minutes, so they were stopped", ""),
                        Err(e) => test_result(&cmd, 127, &e),
                    };
                    (dir, one)
                })
                .collect();
            let mut one = combine(results, blocked);
            if let Some(names) = failing {
                one["failing"] = json!(names);
            }
            one
        }
    };
    name_command(&mut result, runs);
    if result["state"] == "bad" && on != tip {
        // the checkout has the packages of the agent's copy
        let changed = git(project, &[&["diff", "--name-only", tip, on, "--"], LOCKFILES].concat()).out;
        if let Some(file) = changed.lines().next() {
            let said = result["detail"].as_str().unwrap_or("");
            let detail =
                format!("{said}\n{file} has changed since this copy was made, so packages may be missing. {AGAIN}");
            result["detail"] = json!(detail.trim_start());
        }
    }
    result["on"] = json!(on);
    store(state, project, tip, kept, result);
}

impl Review {
    /// The test result for this commit; the run starts when there is none yet and `start` is set (only Review opening).
    /// `on`: the commit the tests run on, `tested_on`; a result of another one is out of date. None takes the last one.
    /// `changed`: the branch's files, whose nearest test command runs.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn tests_check(
        &self,
        team: &str,
        project: &str,
        path: &str,
        tip: &str,
        on: Option<&str>,
        changed: &[String],
        retest: bool,
        start: bool,
    ) -> Value {
        let key = (project.to_string(), tip.to_string());
        let mut st = lock(&self.state);
        if worktree::is_clone(path) {
            let mut none = check("none", "Tests didn't run", CONTAINER_TESTS);
            none["on"] = json!(on.unwrap_or(tip));
            st.tests.insert(key, none.clone()); // merge reads the stored result; without it container work could never merge
            return none;
        }
        let old = |t: &Value| t["state"] != "running" && on.is_some_and(|on| !is_on(project, t, tip, on));
        if st.tests.get(&key).is_some_and(old) {
            if !start {
                return untested();
            }
            st.tests.remove(&key); // the branch it merges into moved
        }
        let on = on.unwrap_or(tip);
        let early = st.tests.get(&key).is_some_and(|t| start && t["untested"] == true);
        // a narrower run came first: the full one starts as if none had run, with the other still beside it
        let extra = early.then(|| st.tests.remove(&key)).flatten().map(|t| t["extra"].clone());
        if retest && start && st.tests.get(&key).is_some_and(|t| matches!(t["state"].as_str(), Some("bad" | "none"))) {
            st.tests.remove(&key); // opening Review again tries again, say after installing what was missing
        }
        if let Some(got) = st.tests.get(&key) {
            return got.clone();
        }
        if !start {
            return untested();
        }
        let (runs, blocked) = self.runs_for(team, path, changed);
        let mut first = match (runs.is_empty(), blocked.is_empty()) {
            (false, _) => check("running", "Running the tests…", ""),
            (true, false) => blocked_check(&blocked),
            (true, true) => {
                let mut none = check("none", "Couldn't run the tests", NO_COMMAND);
                none["ask"] = json!(true); // the Review asks once per team which command runs the tests
                none
            }
        };
        name_command(&mut first, &runs);
        first["on"] = json!(on);
        if let Some(extra) = extra {
            first["extra"] = extra;
        }
        st.tests.insert(key, first.clone());
        drop(st);
        self.start_tests(project, path, [tip, on], runs, blocked, None);
        first
    }

    /// What runs as the tests, and the packages that can't: the team's own command, once the person chose one, else
    /// the one nearest the changed files (none changed: the top folder's).
    pub(super) fn runs_for(
        &self,
        team: &str,
        path: &str,
        changed: &[String],
    ) -> (Vec<(PathBuf, Vec<String>)>, Vec<PathBuf>) {
        let top = [String::new()];
        let changed = if changed.is_empty() { &top[..] } else { changed };
        match self.team_test(team) {
            Some(c) => (vec![(PathBuf::from(c.dir), c.argv)], vec![]),
            None if Path::new(path).is_dir() => nearest_test(Path::new(path), changed),
            None => (vec![], vec![]),
        }
    }

    /// What the result `stored` of the commit `tip` was of: `tip` as it merges now ("together"), an earlier version of
    /// the two ("earlier"), or `tip` alone, as it conflicts with its branch ("conflict"). None when that can't be told.
    pub(crate) fn tested_state(&self, team: &str, role: &str, tip: &str, stored: &Value) -> Option<&'static str> {
        let (project, _, branch, _) = self.worktree(team, role).ok()?;
        let to = self.goes_to(&project, &branch).ok()?;
        tested_on_top(&project, &self.onto(&project, &to, tip)?, tip, stored)
    }

    /// [`tested_on`] for the branch a merge of `branch` goes into, or for `base` when that is not known.
    pub(super) fn combined(&self, project: &str, branch: &str, base: &str, tip: &str) -> String {
        let to = self.goes_to(project, branch).unwrap_or_else(|_| base.into());
        tested_on(project, &self.onto(project, &to, tip).unwrap_or(to), tip)
    }

    /// What a merge of `tip` into the branch `to` goes on top of: `to`, or `to` with the edits saved for the team.
    /// None when git can't tell.
    pub(super) fn onto(&self, project: &str, to: &str, tip: &str) -> Option<String> {
        self.plan(project, to, tip).ok().map(|p| p.onto.unwrap_or_else(|| to.into()))
    }

    /// Runs the tests of `tip`, on the commit `on`, in the background; its check holds "running" until they end.
    pub(super) fn start_tests(
        &self,
        project: &str,
        path: &str,
        [tip, on]: [&str; 2],
        runs: Vec<(PathBuf, Vec<String>)>,
        blocked: Vec<PathBuf>,
        kept: Option<Value>,
    ) {
        if runs.is_empty() {
            return;
        }
        let (state, project, path) = (self.state.clone(), project.to_string(), path.to_string());
        let (tip, on) = (tip.to_string(), on.to_string());
        std::thread::spawn(move || {
            run_guarded(&state, &project, [&tip, &on], kept.clone(), || {
                run_tests(&state, &project, &path, [&tip, &on], &runs, &blocked, kept)
            })
        });
    }

    /// Assieme's stored test result for this commit, without starting a run.
    pub(crate) fn stored_tests(&self, project: &str, tip: &str) -> Option<Value> {
        lock(&self.state).tests.get(&(project.to_string(), tip.to_string())).cloned()
    }

    pub(super) fn team_tests(&self) -> BTreeMap<String, crate::reviewer::runs::Command> {
        std::fs::read(&self.team_tests).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    /// The test command the person chose for this team.
    pub(crate) fn team_test(&self, team: &str) -> Option<crate::reviewer::runs::Command> {
        self.team_tests().remove(team)
    }

    /// `review.test_command`: the team's chosen command, or the one its agents ran most today to offer.
    pub fn test_command(&self, team: &str) -> Result<Value, ReviewError> {
        let project = self.project(team)?;
        if let Some(set) = self.team_test(team) {
            return Ok(json!({"set": set, "suggest": null}));
        }
        let copies: Vec<PathBuf> = self
            .team_branches(&project, team)
            .iter()
            .filter_map(|(role, _)| self.worktree(team, role).ok().map(|w| PathBuf::from(w.3)))
            .collect();
        let now = Timestamp::now();
        let midnight =
            now.to_zoned_datetime(jiff::tz::TimeZone::system()).start_of_day().map_or(now, |z| z.timestamp());
        let home = PathBuf::from(crate::rules::home());
        let extra = crate::detect::project_heavy(Some(&project));
        let found = crate::reviewer::runs::most_run(
            &copies,
            midnight,
            &home.join(".claude/projects"),
            &home.join(".codex/sessions"),
            &extra,
        );
        let suggest = found.map(|(c, runs)| json!({"command": c.text(), "dir": c.dir, "argv": c.argv, "runs": runs}));
        Ok(json!({"set": null, "suggest": suggest}))
    }

    /// `review.set_test_command`: one command, run without a shell; the project's stored "could not run" results go,
    /// so the next Review runs it.
    pub fn set_test_command(&self, team: &str, command: &str) -> Result<Value, ReviewError> {
        let project = self.project(team)?;
        let plain = crate::reviewer::runs::plain(command)
            .ok_or_else(|| err("Enter one command, without pipes, redirects or variables, such as just check."))?;
        let mut all = self.team_tests();
        all.insert(team.to_string(), plain.clone());
        if let Some(dir) = self.team_tests.parent() {
            std::fs::create_dir_all(dir).map_err(|e| err(format!("Assieme could not save the command: {e}")))?;
        }
        std::fs::write(&self.team_tests, json!(all).to_string())
            .map_err(|e| err(format!("Assieme could not save the command: {e}")))?;
        lock(&self.state).tests.retain(|(p, _), v| p != &project || v["state"] != "none");
        Ok(json!({"set": plain}))
    }

    /// `review.run_tests`: "Run the tests now" with the agent's own test command, on its last commit as it merges. The
    /// app sends the command's folder and words; a session sends `command` as text. The team's chosen command runs
    /// whatever it is called (`make verify`). A failed run of another command stays the result Merge reads, and a
    /// pass of a command other than the team's full one never becomes it.
    pub fn run_agent_tests(
        &self,
        team: &str,
        role: &str,
        command: &str,
        dir: &str,
        argv: &[String],
    ) -> Result<Value, ReviewError> {
        use crate::reviewer::runs;
        let refused = || err("Assieme runs only a plain test command, without pipes, redirects or variables.");
        let wanted = match argv {
            [] => runs::plain(command).ok_or_else(refused)?,
            _ => runs::Command { dir: dir.into(), argv: argv.to_vec() },
        };
        let text = wanted.text();
        let teams_own = self.team_test(team).as_ref() == Some(&wanted);
        let allowed = runs::test_run(&text, &[]).is_some() || teams_own;
        if runs::plain(&text).as_ref() != Some(&wanted) {
            return Err(refused());
        }
        if !allowed {
            return Err(err(
                "Assieme runs only a test command it knows, such as npm test or cargo test, or the team's own \
                 test command. Set it first with review.set_test_command.",
            ));
        }
        let (project, base, branch, path) = self.worktree(team, role)?;
        if worktree::is_clone(&path) {
            return Err(err(CONTAINER_TESTS));
        }
        let tip = tip(&project, &branch);
        let files = self.files(&project, &own_from(&project, &base, &branch), &branch);
        let changed: Vec<String> = files.iter().filter_map(|f| f["path"].as_str().map(String::from)).collect();
        let (runs, blocked) = self.runs_for(team, &path, &changed);
        // npm prints less with it and tests the same
        let words = |argv: &[String]| argv.iter().filter(|a| *a != "--silent").cloned().collect::<Vec<_>>();
        let full = blocked.is_empty()
            && matches!(&runs[..], [(dir, cmd)] if *dir == Path::new(&wanted.dir) && words(cmd) == words(&wanted.argv));
        let mut running = check("running", "Running the tests…", "");
        running["command"] = json!(text);
        let on = self.combined(&project, &branch, &base, &tip);
        running["on"] = json!(on);
        let mut st = lock(&self.state);
        let before = st.tests.get(&(project.clone(), tip.clone())).cloned();
        if let Some(now) = before.as_ref().filter(|t| t["state"] == "running") {
            if now["command"] == running["command"] {
                return Ok(now.clone());
            }
            return Err(err(
                "Assieme is already running the tests on this commit. Run this command when they have finished.",
            ));
        }
        let mut kept = match before.filter(|t| is_on(&project, t, &tip, &on)) {
            Some(t) if t["state"] == "bad" && t["command"] != running["command"] && !teams_own => Some(t),
            _ if full => None,
            Some(t) if t["state"] != "bad" => Some(t),
            _ => Some(untested()),
        };
        if let Some(kept) = &mut kept {
            kept["on"] = json!(on);
        }
        st.tests.insert((project.clone(), tip.clone()), running.clone());
        drop(st);
        self.start_tests(&project, &path, [&tip, &on], vec![(PathBuf::from(&wanted.dir), wanted.argv)], vec![], kept);
        Ok(running)
    }
}
