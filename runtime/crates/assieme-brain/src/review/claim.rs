//! Whether tests that fail on a branch already fail on its base branch (21 Dec, B1): the ones the agent says so of, or
//! the failing ones when it says no such thing. Shared by `review.get` and the finished card.
use super::*;

/// A sentence that says a test already fails on the base branch; `{base}` is filled in.
const SAYS: &str = r"(?i)\b(already|pre-?existing|also|too|still|before (my|this) change)\b";
static FAILS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(fail\w*|broken)\b").expect("a pattern"));
static NOT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(not|never|no longer)\s+fail|n't\s+fail").expect("a pattern"));
/// A test's name as reports write it: `test_x`, `x_test`, a pytest or Rust path with `::`, a `*.test.ts` file, or a
/// name in backticks that says test.
pub(super) static NAME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"`([^`\s]*[Tt]est[^`\s]*)`|\b([\w./-]+::[\w:]+|test_\w+|\w+_test|[\w./-]+\.(?:test|spec)\.[jt]sx?)\b")
        .expect("a pattern")
});
static SENTENCES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[.!?](\s+|$)|\n").expect("a pattern"));
pub(super) static FAIL_LINE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\bFAIL(ED|URE|S)?\b|\bERROR\b|✕|✖|✗|×").expect("a pattern"));
pub(super) static PASS_LINE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(ok|PASS(ED)?)\b|✓|✔").expect("a pattern"));

/// The tests the agent's report says already fail on `base`; None when it says no such thing. Empty when it names none.
pub(super) fn claimed(report: &str, base: &str) -> Option<Vec<String>> {
    let on_base = Regex::new(&format!(r"(?i)\b(on|in)\s+`?{}`?\b", regex::escape(base))).ok()?;
    let says = Regex::new(SAYS).ok()?;
    let sentence = SENTENCES
        .split(report)
        .find(|s| on_base.is_match(s) && says.is_match(s) && FAILS.is_match(s) && !NOT.is_match(s))?;
    let mut names: Vec<String> = vec![];
    for c in NAME.captures_iter(sentence) {
        let found = c.get(1).or(c.get(2));
        let mut n = found.map_or("", |m| m.as_str()).to_string();
        if found.is_some_and(|m| sentence[m.end()..].starts_with(".py")) {
            n += ".py"; // the file `test_retry.py`, not a test of that name
        }
        if !n.is_empty() && !names.contains(&n) {
            names.push(n);
        }
    }
    Some(names)
}

/// Whether the named tests fail in this run on the base branch: "matches" when each one does, "mismatch" when one
/// passes (or the whole run passed), "cannot_tell" when the output doesn't say.
pub(super) fn verdict(names: &[String], ran: &[(PathBuf, Vec<String>, tests_run::Ran)]) -> &'static str {
    let outputs: Vec<(i32, &str, i64)> = ran
        .iter()
        .filter_map(|(_, cmd, r)| {
            let (rc, out) = r.as_ref().ok()?.as_ref()?;
            let (passed, failed) = crate::reviewer::runs::counts(&cmd[0], out);
            Some((*rc, out.as_str(), passed + failed))
        })
        .collect();
    if names.is_empty() || outputs.is_empty() {
        return "cannot_tell";
    }
    let mut failing = 0;
    for name in names {
        let short = name.rsplit("::").next().unwrap_or(name);
        let lines: Vec<&str> =
            outputs.iter().flat_map(|(_, out, _)| out.lines()).filter(|l| l.contains(short)).collect();
        if lines.iter().any(|l| FAIL_LINE.is_match(l)) {
            failing += 1;
        } else if lines.iter().any(|l| PASS_LINE.is_match(l)) || outputs.iter().all(|(rc, _, n)| *rc == 0 && *n > 0) {
            return "mismatch";
        }
    }
    if failing == names.len() { "matches" } else { "cannot_tell" }
}

static ERRORS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b\d+ errors?\b").expect("a pattern"));
/// How a test ended and its name: `TRY 2 FAIL [ 0.01s] (3/4) crate module::test_x`.
static NEXTEST_END: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*(\S.*?) \[\s*[\d.]+s\]\s+(?:\(\s*\d+/\d+\)\s+)?(\S.*)$").expect("a pattern"));
static NEXTEST_FAILED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(TRY \d+ )?FAIL$").expect("a pattern"));
/// Every test ran, and each one that did not pass failed: with tests left out it says `12/651 tests run`.
static NEXTEST_WHOLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^\s*Summary \[[^\]]*\]\s+\d+ tests? run: (?:\d+ passed(?: \([^)]*\))?, )?\d+ failed(?:, \d+ skipped)?$",
    )
    .expect("a pattern")
});

/// The whole name of each of the `failed` tests this run counted, when its output proves that no other test and no
/// other check failed in it; else None. Only pytest and cargo-nextest say enough: `cargo test`, a justfile or an npm
/// script can stop at the first program that fails, without a word on the tests that never ran.
pub(super) fn every_failing(cmd: &[String], rc: i32, output: &str, failed: i64) -> Option<Vec<String>> {
    let core = crate::shell::core(cmd);
    let names: BTreeSet<String> = match (util::base_name(core.first()?), core.get(1).map(String::as_str), rc) {
        ("pytest", _, 1) => {
            // a coverage limit that was not reached, and `!!!` with why the run ended early
            if output.lines().any(|l| ["FAIL ", "ERROR: ", "!!!"].iter().any(|s| l.starts_with(s))) {
                return None;
            }
            let (_, end) = output.rsplit_once("short test summary info")?;
            if ERRORS.is_match(end) || end.lines().any(|l| l.starts_with("ERROR")) {
                return None;
            }
            end.lines().filter_map(|l| l.strip_prefix("FAILED ")).map(pytest_id).collect::<Option<_>>()?
        }
        ("cargo", Some("nextest"), 100) => {
            let sums = |l: &&str| l.trim_start().starts_with("Summary [");
            let mut lines = output.lines().skip_while(|l| !sums(l));
            // a second one is a test's own output
            lines.next().filter(|l| NEXTEST_WHOLE.is_match(l) && output.lines().filter(sums).count() == 1)?;
            // the list after it says how each test ended in the end; one that crashed counts as failed too
            let ends = lines.filter_map(|l| NEXTEST_END.captures(l));
            ends.map(|c| NEXTEST_FAILED.is_match(&c[1]).then(|| c[2].trim().to_string())).collect::<Option<_>>()?
        }
        _ => return None,
    };
    (failed > 0 && names.len() as i64 == failed).then(|| names.into_iter().collect())
}

/// The test of a `FAILED` line, without the message after " - "; None when parameters could hold a " - " themselves.
fn pytest_id(line: &str) -> Option<String> {
    let (id, message) = line.split_once(" - ").unwrap_or((line, ""));
    let id = id.trim();
    let whole = !id.contains('[') || (id.ends_with(']') && !message.contains(']'));
    (whole && id.contains("::")).then(|| id.to_string())
}

/// The command for the tests `ids` alone, as [`every_failing`] names them; None when the runner can't be told.
// shortcut: a folder or a filter that the command has already runs too, drop those once such runs prove slow
pub(super) fn narrowed(cmd: &[String], ids: &[String]) -> Option<Vec<String>> {
    let core = crate::shell::core(cmd);
    let mut out = cmd.to_vec();
    match (util::base_name(core.first()?), core.get(1).map(String::as_str)) {
        ("pytest", _) => {
            // the test with all its parameters: `main` may not have each of them
            let tests: BTreeSet<&str> = ids.iter().filter_map(|id| id.split('[').next()).collect();
            out.extend(tests.into_iter().map(String::from));
        }
        ("cargo", Some("nextest")) => {
            let names: BTreeSet<&str> =
                ids.iter().map(|id| id.split_once(' ').map(|(_, n)| n)).collect::<Option<_>>()?;
            if names.iter().any(|n| n.contains(['(', ')', '\\', ','])) {
                return None; // it would be read as part of the filter
            }
            let filter = names.iter().map(|n| format!("test(={n})")).collect::<Vec<_>>().join(" + ");
            let run = cmd.iter().position(|w| w == "run").map(|i| i + 1)?;
            // else it stops at the first one that fails
            let stops = !cmd.iter().any(|w| w.contains("-fail"));
            let words = stops.then(|| "--no-fail-fast".to_string()).into_iter().chain(["-E".into(), filter]);
            out.splice(run..run, words);
        }
        _ => return None,
    }
    Some(out)
}

/// The tests that failed in a [`narrowed`] run on the base branch; None when its output doesn't say.
fn failing_there(cmd: &[String], (rc, output): &(i32, String)) -> Option<Vec<String>> {
    let nextest = crate::shell::core(cmd).get(1).is_some_and(|w| w == "nextest");
    if *rc == 0 || (nextest && *rc == 4) {
        return Some(vec![]); // 4: the base branch has none of these tests
    }
    // a few tests never reach a coverage limit
    let limit = |l: &&str| l.starts_with("FAIL Required test coverage") || l.starts_with("ERROR: Coverage failure");
    let said = output.lines().filter(|l| !limit(l)).collect::<Vec<_>>().join("\n");
    every_failing(cmd, *rc, &said, crate::reviewer::runs::counts(&cmd[0], &said).1)
}

/// Whether the packages the agent installed, which a run on `main` borrows, import code from the project folder or an
/// agent's copy instead of `main`'s: an editable install names that folder in a `.pth` file or an `__editable__` one.
fn borrows_code(project: &str, path: &str, main: &str, runs: &[(PathBuf, Vec<String>)]) -> bool {
    let mut roots = vec![project.to_string(), path.to_string()];
    roots.extend([project, path].iter().filter_map(|p| Some(Path::new(p).canonicalize().ok()?.display().to_string())));
    let own = format!("/.assieme/test-runs/{main}");
    let elsewhere = |text: &str| {
        roots
            .iter()
            .any(|root| text.match_indices(root.as_str()).any(|(i, _)| !text[i + root.len()..].starts_with(&own)))
    };
    let folders = |dir: PathBuf| std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path());
    let tops = runs.iter().flat_map(|(dir, _)| [Path::new(path).to_path_buf(), Path::new(path).join(dir)]);
    tops.flat_map(|top| [".venv", "venv"].map(|v| top.join(v).join("lib")))
        .flat_map(folders)
        .flat_map(|python| folders(python.join("site-packages")))
        .filter(|f| {
            let name = util::file_name(&f.to_string_lossy());
            name.ends_with(".pth") || (name.starts_with("__editable__") && name.ends_with(".py"))
        })
        // one that can't be read proves nothing
        .any(|f| std::fs::read(f).map_or(true, |b| elsewhere(&String::from_utf8_lossy(&b))))
}

/// Whether the agent's `name` is the test `id`, or the one whose parameters `id` adds: `test_x` is `t/a.py::test_x[1]`.
/// A file is never one of its tests.
fn is_named(name: &str, id: &str) -> bool {
    [id, id.split('[').next().unwrap_or(id)]
        .iter()
        .filter_map(|id| id.strip_suffix(name))
        .any(|before| before.is_empty() || before.ends_with("::") || before.ends_with(['/', ' ']))
}

/// How the check of a claim stands, and the tests that fail on the base branch when its run proves which.
#[derive(Clone, Default)]
pub(super) struct Checked {
    state: &'static str,
    failing: Vec<String>,
}

impl Review {
    /// The agent's "already failing on main" claim and how its check stands. Without such a claim, the same for the tests
    /// that failed ([`Self::failing_check`]), or Null when none did or their names are not known. The check runs once per
    /// commit of the base branch, in the background; "pending" until it ends.
    /// `covers`: proven that every test that failed on the branch is one it named and fails on the base branch too.
    /// `others`: how many tests failed here besides, when known. `both`: how many of those that failed here it named and
    /// are proven to fail there. `same`: the one test that failed here is the one it named, which passes there.
    pub(crate) fn claim_check(&self, team: &str, role: &str) -> Value {
        self.claim_check_at(team, role, None)
    }

    /// [`Self::claim_check`] for the commit `of` the branch, not its tip.
    pub(super) fn claim_check_at(&self, team: &str, role: &str, of: Option<&str>) -> Value {
        let Ok((project, base, branch, path)) = self.worktree(team, role) else { return Value::Null };
        let report = crate::reports::finished(team, role, None);
        let claimed = report.as_ref().and_then(|r| r["note"].as_str()).and_then(|n| claimed(n, &base));
        let of = of.map_or_else(|| tip(&project, &branch), String::from);
        let stored = self.stored_tests(&project, &of).unwrap_or_default();
        let known = stored["state"] == "bad" && stored["failing"].as_array().is_some_and(|f| !f.is_empty());
        let tests = match claimed {
            Some(tests) if !tests.is_empty() || !known => tests,
            _ if known => return self.failing_check(team, [&project, &base, &branch, &path], &of, &stored),
            _ => return Value::Null,
        };
        let failed = stored["failed"].as_i64();
        let runs = self.runs_of(team, [&project, &base, &branch, &path]);
        let shown = |c: &Checked| {
            let (mut covers, mut others, mut both) = (false, 0, 0);
            let here: Vec<&str> =
                stored["failing"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            let same = c.state == "mismatch"
                && failed == Some(1)
                && matches!((&tests[..], &here[..]), ([name], [id]) if is_named(name, id));
            if c.state == "matches" {
                let named = |id: &str| tests.iter().any(|t| is_named(t, id));
                // a test of the same name in another file is another test
                let there = |id: &str| c.failing.is_empty() || c.failing.iter().any(|f| f == id);
                let besides = here.iter().filter(|id| !(named(id) && there(id))).count() as i64;
                both = here.iter().filter(|id| named(id) && c.failing.iter().any(|f| f == *id)).count();
                covers = !here.is_empty()
                    && besides == 0
                    && !c.failing.is_empty()
                    && tests.iter().all(|t| here.iter().any(|id| is_named(t, id)))
                    && stored["state"] == "bad"
                    && (stored["extra"].is_null() || stored["extra"]["state"] == "ok")
                    // the command that ran is still the one that tests this work
                    && is_whole(&stored, &runs);
                let is_file = |t: &String| t.contains(".test.") || t.contains(".spec.") || t.ends_with(".py");
                // a file does not say how many of the failing tests it means
                others = if tests.iter().any(is_file) { 0 } else { besides };
            }
            json!({"state": c.state, "tests": tests, "failing": failed.unwrap_or(tests.len() as i64), "covers": covers,
                   "others": Some(others).filter(|n| *n > 0), "both": Some(both).filter(|n| *n > 0), "same": same})
        };
        let ended = |state| Checked { state, ..Default::default() };
        let main = tip(&project, &base);
        if tests.is_empty() || main.is_empty() || worktree::is_clone(&path) {
            return shown(&ended("cannot_tell")); // nothing named to run, or a container's copy whose tests never run here
        }
        // another command or folder is another check
        let key = (project.clone(), json!([main, tests, runs.0]).to_string());
        let known = lock(&self.state).claims.get(&key).cloned();
        if let Some(c) = known {
            return shown(&c);
        }
        let runs = runs.0.clone();
        if runs.is_empty() {
            return shown(&ended("cannot_tell"));
        }
        let (names, project, path) = (tests.clone(), project, path);
        self.in_background(key, move || {
            let Some(ran) = run_in_checkout(&project, &path, &main, &runs) else { return ended("cannot_tell") };
            if borrows_code(&project, &path, &main, &runs) {
                return ended("cannot_tell");
            }
            let found = verdict(&names, &ran);
            // a clean run speaks only for the tests in the folders it ran
            let ran_there = |name: &String| {
                let short = name.rsplit("::").next().unwrap_or(name);
                runs.iter().any(|(dir, _)| {
                    let dir = dir.to_string_lossy();
                    dir.is_empty() || git(&project, &["grep", "-q", "-F", "-e", short, &main, "--", &dir]).ok()
                })
            };
            if found == "mismatch" && !names.iter().all(ran_there) {
                return ended("cannot_tell");
            }
            Checked { state: found, failing: all_failing(&ran).unwrap_or_default() }
        });
        shown(&ended("pending"))
    }

    /// The commands that test the branch's changes, and the packages whose tests can't run.
    fn runs_of(
        &self,
        team: &str,
        [project, base, branch, path]: [&str; 4],
    ) -> (Vec<(PathBuf, Vec<String>)>, Vec<PathBuf>) {
        let files = self.files(project, &own_from(project, base, branch), branch);
        let changed: Vec<String> = files.iter().filter_map(|f| f["path"].as_str().map(String::from)).collect();
        self.runs_for(team, path, &changed)
    }

    /// Keeps "pending" for this check until `run` has its answer, one test run of a project at a time.
    fn in_background(&self, key: (String, String), run: impl FnOnce() -> Checked + Send + 'static) {
        let ended = |state| Checked { state, ..Default::default() };
        lock(&self.state).claims.insert(key.clone(), ended("pending"));
        let state = self.state.clone();
        std::thread::spawn(move || {
            let gate = lock(&state).test_locks.entry(key.0.clone()).or_default().clone();
            let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let _one_suite_at_a_time = lock(&gate);
                run()
            }));
            lock(&state).claims.insert(key, got.unwrap_or_else(|_| ended("cannot_tell")));
        });
    }

    /// The check of a branch whose tests failed when its agent said no word about the base branch: only the tests that
    /// failed run there. The answer is [`Self::claim_check`]'s, `tests` being the ones that fail there too, and `same`
    /// that none of them does.
    fn failing_check(&self, team: &str, [project, base, branch, path]: [&str; 4], of: &str, stored: &Value) -> Value {
        let here: Vec<String> =
            stored["failing"].as_array().into_iter().flatten().filter_map(|f| f.as_str().map(String::from)).collect();
        let shown = |c: &Checked| {
            let both: Vec<&String> = here.iter().filter(|id| c.failing.contains(id)).collect();
            let others = if c.state == "matches" { here.len() - both.len() } else { 0 };
            json!({"state": c.state, "tests": both, "failing": here.len(),
                   "covers": c.state == "matches" && others == 0
                       && (stored["extra"].is_null() || stored["extra"]["state"] == "ok"),
                   "others": Some(others).filter(|n| *n > 0), "both": Some(both.len()).filter(|n| *n > 0),
                   "same": c.state == "mismatch"})
        };
        let ended = |state| Checked { state, ..Default::default() };
        let main = tip(project, base);
        let runs = self.runs_of(team, [project, base, branch, path]);
        let [(dir, cmd)] = &runs.0[..] else { return shown(&ended("cannot_tell")) };
        // the names are those of the command that ran
        if main.is_empty() || worktree::is_clone(path) || !is_whole(stored, &runs) {
            return shown(&ended("cannot_tell"));
        }
        let key = (project.to_string(), json!([main, here, cmd, dir]).to_string());
        let known = lock(&self.state).claims.get(&key).cloned();
        if let Some(c) = known {
            return shown(&c);
        }
        let (here_, of, project, path) = (here.clone(), of.to_string(), project.to_string(), path.to_string());
        let (dir, cmd) = (dir.clone(), cmd.clone());
        self.in_background(key, move || {
            let Some(there) = on_base(&project, [&main, &of], &dir, &cmd, &here_) else { return ended("cannot_tell") };
            if there.is_empty() {
                return ended("mismatch"); // all of them are the branch's own
            }
            let Some(narrow) = narrowed(&cmd, &there) else { return ended("cannot_tell") };
            // it builds the project first
            let builds = util::base_name(&cmd[0]) == "cargo";
            let _turn = builds.then(|| crate::queue::turn(|| ()));
            let runs = [(dir, narrow)];
            let ran = run_in_checkout(&project, &path, &main, &runs);
            let failing = match ran.as_deref() {
                Some([(_, cmd, Ok(Some(ran)))]) if !borrows_code(&project, &path, &main, &runs) => {
                    failing_there(cmd, ran)
                }
                _ => None,
            };
            let Some(mut failing) = failing else { return ended("cannot_tell") };
            failing.retain(|id| here_.contains(id));
            Checked { state: if failing.is_empty() { "mismatch" } else { "matches" }, failing }
        });
        shown(&ended("pending"))
    }
}

/// Those of the tests `ids` that the base branch has, by their files: pytest runs none when it can't find one. None when
/// a test is in neither commit, so its name says nothing about where it is.
fn on_base(project: &str, [main, of]: [&str; 2], dir: &Path, cmd: &[String], ids: &[String]) -> Option<Vec<String>> {
    if util::base_name(crate::shell::core(cmd).first()?) != "pytest" {
        return Some(ids.to_vec()); // nextest leaves out what it doesn't find
    }
    let mut there = vec![];
    for id in ids {
        let (file, name) = id.split('[').next()?.split_once("::")?;
        let (file, name) = (dir.join(file).to_string_lossy().into_owned(), name.rsplit("::").next()?);
        let has = |commit: &str| git(project, &["grep", "-q", "-w", "-F", "-e", name, commit, "--", &file]).ok();
        if has(main) {
            there.push(id.clone());
        } else if !has(of) {
            return None;
        }
    }
    Some(there)
}

/// [`every_failing`] of a run of one command. Several folders' runs have one result between them, which names one.
pub(super) fn all_failing(ran: &[(PathBuf, Vec<String>, Ran)]) -> Option<Vec<String>> {
    let [(_, cmd, Ok(Some((rc, output))))] = ran else { return None };
    every_failing(cmd, *rc, output, crate::reviewer::runs::counts(&cmd[0], output).1)
}

/// Whether `stored` is the result of `runs`, and no package's tests are left out.
fn is_whole(stored: &Value, (runs, blocked): &(Vec<(PathBuf, Vec<String>)>, Vec<PathBuf>)) -> bool {
    let mut now = json!({});
    name_command(&mut now, runs);
    blocked.is_empty() && now["command"].is_string() && now["command"] == stored["command"]
}
