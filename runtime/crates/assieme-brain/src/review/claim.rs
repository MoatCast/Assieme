//! The agent's "already failing on main" claim (21 Dec, B1): the tests it names run on the base branch, and the
//! result says whether they fail there too. Shared by `review.get` and the finished card.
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
    LazyLock::new(|| Regex::new(r"(?i)\bFAIL(ED|URE|S)?\b|\bERROR\b|✕|✗|×").expect("a pattern"));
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
        let n = c.get(1).or(c.get(2)).map_or("", |m| m.as_str()).to_string();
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

impl Review {
    /// The agent's "already failing on main" claim and how its check stands, or Null when its last report makes no
    /// such claim. The check runs once per commit of the base branch, in the background; "pending" until it ends.
    pub(crate) fn claim_check(&self, team: &str, role: &str) -> Value {
        let Ok((project, base, branch, path)) = self.worktree(team, role) else { return Value::Null };
        let report = crate::reports::finished(team, role, None);
        let Some(tests) = report.as_ref().and_then(|r| r["note"].as_str()).and_then(|n| claimed(n, &base)) else {
            return Value::Null;
        };
        let stored = self.stored_tests(&project, &tip(&project, &branch));
        let failing = stored.and_then(|t| t["failed"].as_i64()).unwrap_or(tests.len() as i64);
        let shown = |state: &str| json!({"state": state, "tests": tests, "failing": failing});
        let main = tip(&project, &base);
        if tests.is_empty() || main.is_empty() || worktree::is_clone(&path) {
            return shown("cannot_tell"); // nothing named to run, or a container's copy whose tests never run here
        }
        let key = (project.clone(), format!("{main} {}", tests.join(" ")));
        if let Some(state) = lock(&self.state).claims.get(&key) {
            return shown(state);
        }
        let files = self.files(&project, &own_from(&project, &base, &branch), &branch);
        let changed: Vec<String> = files.iter().filter_map(|f| f["path"].as_str().map(String::from)).collect();
        let (runs, _) = self.runs_for(team, &path, &changed);
        if runs.is_empty() {
            return shown("cannot_tell");
        }
        lock(&self.state).claims.insert(key.clone(), "pending");
        let (state, names) = (self.state.clone(), tests.clone());
        std::thread::spawn(move || {
            let gate = lock(&state).test_locks.entry(project.clone()).or_default().clone();
            let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let _one_suite_at_a_time = lock(&gate);
                let found =
                    run_in_checkout(&project, &path, &main, &runs).map_or("cannot_tell", |r| verdict(&names, &r));
                // a clean run speaks only for the tests in the folders it ran
                let ran_there = |name: &String| {
                    let short = name.rsplit("::").next().unwrap_or(name);
                    runs.iter().any(|(dir, _)| {
                        let dir = dir.to_string_lossy();
                        dir.is_empty() || git(&project, &["grep", "-q", "-F", "-e", short, &main, "--", &dir]).ok()
                    })
                };
                if found == "mismatch" && !names.iter().all(ran_there) { "cannot_tell" } else { found }
            }));
            lock(&state).claims.insert(key, got.unwrap_or("cannot_tell"));
        });
        shown("pending")
    }
}
