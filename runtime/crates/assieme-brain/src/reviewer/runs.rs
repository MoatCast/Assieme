//! A test call read as a command: what it ran, where its output went, and the later call that read that output.
//! Used by the tests fact (§21), "Run the tests now" and the team's test command (§15).
use super::turn::{self, Turn};
use crate::detect;
use crate::prelude::*;
use crate::shell::Shlex;
use serde::{Deserialize, Serialize};

/// A test command Assieme can run itself: its words, no shell, in `dir` (relative to the agent's copy, "" for its top).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Command {
    pub dir: String,
    pub argv: Vec<String>,
}

impl Command {
    /// "cd sub && just check", as the person reads it.
    pub fn text(&self) -> String {
        let run = self.argv.join(" ");
        if self.dir.is_empty() { run } else { format!("cd {} && {run}", self.dir) }
    }

    /// The program whose summary line is read (`uv run pytest` is pytest).
    pub fn program(&self) -> String {
        crate::shell::past_uvx(&self.argv).first().map_or_else(String::new, |p| crate::util::base_name(p).to_string())
    }
}

/// Where a test call's output went besides the call's own output.
#[derive(Debug, PartialEq)]
pub enum Out {
    /// The call's output is the program's.
    Own,
    /// `> file`, `>> file` or `| tee file`.
    File(String),
    /// `| tail`: another program got it.
    Pipe(String),
    /// `cmd &`.
    Background,
}

#[derive(Debug, PartialEq)]
pub struct TestRun {
    /// None when a word needs a shell to mean what it says (`$VAR`, a glob, `~`).
    pub command: Option<Command>,
    pub out: Out,
}

static REDIRECT: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"^\d*>>?(.*)$").unwrap());
static DUP: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"\d*>&\d+").unwrap());
static ASSIGNMENT: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"^\w+=").unwrap());

static SUMMARY: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"(?m)^(?:\s*\d+[\t→])?(?:(?:#|ℹ) (pass|fail|cancelled) (\d+)|\s*(\d+) (pass|fail))\s*$").unwrap()
});

/// Lines that name one of Node's tests, which can say "3 passed" without being a result.
static TEST_NAME: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"(?m)^\s*(?:\d+[\t→]\s*)?(?:[✔✖▶﹣]|(?:not )?ok \d|# Subtest:).*$").unwrap());

/// The result of a runner whose skipped tests are not counted here, so a count beside it would be too low: a Go package,
/// also with a task runner's prefix before it (Go prints none), unittest's `skipped=2`, Mocha's and RSpec's `2 pending`,
/// and the `Skipped: 2` of PHPUnit, Maven and dotnet.
static UNCOUNTED: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(&format!(r"{GO_PACKAGE}|skipped=\d|\b\d+ pending\b|Skipped:\s+[1-9]")).unwrap());
const GO_PACKAGE: &str = r"(?m)(?:^|[ \t])(?:ok|FAIL)[ \t]+\S+[ \t]+(?:\d+\.\d+s|\(cached\))";
static GO_RAN: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(GO_PACKAGE).unwrap());
/// A count above 0 of tests that ran, also from the runners whose counts are not shown: Mocha, RSpec, unittest (Bun's
/// `Ran 3 tests across` counts skipped ones), PHPUnit, Maven and dotnet.
static SOME_RAN: LazyLock<regex::Regex> = LazyLock::new(|| {
    let after = r"[#ℹ] (?:pass|fail|cancelled) |Passed:\s*|Tests run:\s*|\bOK \(";
    regex::Regex::new(&format!(
        r"\b[1-9]\d* (?:x?pass|x?fail|flaky|example)|(?:{after})[1-9]|\bRan [1-9]\d* tests? in "
    ))
    .unwrap()
});
/// What a runner prints when no test passed: "0 failed" alone does not say so, as other checks may have run.
static NONE_FOUND: LazyLock<regex::Regex> = LazyLock::new(|| {
    let go = r"\[no test files\]|\[no tests to run\]";
    regex::Regex::new(&format!(
        r"{go}|No tests? (?:files? )?found|Tests:?\s+(?:0 total|no tests|\d+ todo)|Ran 0 tests|\b0 pass(?:ed|ing)"
    ))
    .unwrap()
});
/// unittest's result, with how many tests it ran, the skipped ones among them, and how many it skipped.
static UNITTEST_SKIPPED: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"\bRan (\d+) tests? in \S+\s+OK \(skipped=(\d+)\)").unwrap());
static RAN: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"\d+ (?:passed|failed)").unwrap());
/// A result of skipped tests alone: Playwright's own line, or the total of a suite that skipped them all.
static ONLY_SKIPPED: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"^[\s=]*\d+ skipped(?:\s*$|,| in )|Tests:?\s+\d+ skipped").unwrap());
static SKIPPED: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"(\d+) (?:skipped|ignored)").unwrap());
/// Node's (`# skipped 1`) and Bun's (` 2 skip`) own lines.
static SKIP_LINE: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"(?:^|\s)(?:[#ℹ] skipped (\d+)|(\d+) skip)\s*$").unwrap());

/// The command's segments, each with the separator after it (`&&`, `|`, `;`, `&`, or "" at the end).
fn parts(command: &str) -> Option<Vec<(Vec<String>, String)>> {
    let sep = |t: &str| !t.is_empty() && t.chars().all(|c| ";&|()\n".contains(c));
    let text = DUP.replace_all(command, "");
    let tokens = Shlex { whitespace: " \t\r", commenters: "#", punctuation: ";&|()\n" }.tokens(&text)?;
    let (mut out, mut now) = (vec![], vec![]);
    for t in tokens {
        if sep(&t) {
            out.push((std::mem::take(&mut now), t));
        } else {
            now.push(t);
        }
    }
    out.push((now, String::new()));
    Some(out.into_iter().filter(|(s, _)| !s.is_empty()).collect())
}

/// `detect::heavy_runs` of one command's words, quoted again: a commit message can name a test command.
fn heavy(words: &[String], extra: &[String]) -> Vec<(String, bool, String)> {
    detect::heavy_runs(&shlex::try_join(words.iter().map(String::as_str)).unwrap_or_default(), extra)
}

/// A test run: `detect::heavy_runs` says so, or a justfile's `test` or `check` recipe (`just check`).
fn is_test(words: &[String], extra: &[String]) -> bool {
    let test = |words: &[String]| heavy(words, extra).iter().any(|r| r.0 == "test");
    let core = crate::shell::past_uvx(words);
    detect::just_tests(core).is_some() || test(words) || test(core)
}

/// Each test run of `command`: the justfile recipe it is, if it is one, and whether it runs all the tests. A command
/// the project lists as its own is none.
fn tests_of(command: &str, extra: &[String]) -> Vec<(Option<String>, bool)> {
    let one = |words: &Vec<String>| {
        let core = crate::shell::past_uvx(words);
        let known = heavy(words, extra);
        let known = if known.is_empty() { heavy(core, extra) } else { known };
        match known.first() {
            Some((kind, full, _)) => (kind == "test").then_some((None, *full)),
            None => detect::just_tests(core)
                .map(|r| (Some(r.to_string()), !r.starts_with("test-") && detect::is_full(&core[2..]))),
        }
    };
    crate::shell::segments(command).unwrap_or_default().iter().filter_map(one).collect()
}

/// Whether `command` runs tests, and if so whether it runs all of them. A `check` recipe beside another test says
/// nothing of its own: the result shown may be the other's.
pub fn tests_in(command: &str, extra: &[String]) -> Option<bool> {
    let all = tests_of(command, extra);
    let check = |r: &Option<String>| all.len() > 1 && r.as_deref() == Some("check");
    (!all.is_empty()).then(|| all.iter().any(|(r, full)| *full && !check(r)))
}

/// Whether `command` runs a `check` recipe, which may run no test, or fail on a lint.
pub fn has_check(command: &str, extra: &[String]) -> bool {
    tests_of(command, extra).iter().any(|(r, _)| r.as_deref() == Some("check"))
}

/// Whether `output` shows a test result that agrees with how the run ended.
pub fn shows_tests(output: &str, passed: bool) -> bool {
    let (ok, failed) = counts("cargo", output); // every crate's result, not the last one's
    let failed = failed > 0 || file_failed(output);
    if passed { ok > 0 && !failed } else { failed }
}

/// The words of each test segment of `command`, without those of the programs around them.
pub fn test_segments(command: &str, extra: &[String]) -> Vec<Vec<String>> {
    let parts = parts(command).unwrap_or_default().into_iter();
    parts.map(|(words, _)| words).filter(|words| is_test(words, extra)).collect()
}

/// The words of `command`'s test segment when it has exactly one, whatever the runner: only then can a summary or a log
/// speak for the whole command.
pub fn only_test(command: &str, extra: &[String]) -> Option<Vec<String>> {
    let mut tests = test_segments(command, extra).into_iter();
    let (first, second) = (tests.next(), tests.next());
    first.filter(|_| second.is_none())
}

/// One command the person typed, as Assieme runs it: an optional `cd folder &&`, then one program with its words.
/// None for a pipe, redirect, `;`, background or a word a shell would expand.
pub fn plain(command: &str) -> Option<Command> {
    let parts = parts(command.trim())?;
    let (cd, run) = match &parts[..] {
        [(run, end)] if end.is_empty() => (None, run),
        [(cd, and), (run, end)] if and == "&&" && end.is_empty() && cd.len() == 2 && cd[0] == "cd" => {
            (Some(&cd[1]), run)
        }
        _ => return None,
    };
    let dir = cd.map_or_else(PathBuf::new, PathBuf::from);
    let normal = dir.components().all(|c| matches!(c, std::path::Component::Normal(_)));
    let bad = |w: &String| needs_shell(w) || REDIRECT.is_match(w) || ASSIGNMENT.is_match(w);
    (normal && !run.iter().any(bad)).then(|| Command { dir: dir.to_string_lossy().into_owned(), argv: run.clone() })
}

/// The test command the agents in `copies` ran most since `since`, and how many times: what the Review offers when a
/// team has no test command (§15). Commands that need a shell are not counted, as they can't be offered.
pub fn most_run(
    copies: &[PathBuf],
    since: Timestamp,
    claude_dir: &Path,
    codex_dir: &Path,
    extra: &[String],
) -> Option<(Command, usize)> {
    let mut counted: Vec<(Command, usize)> = vec![];
    for copy in copies {
        for s in turn::sessions(copy, since, claude_dir, codex_dir) {
            let rows = turn::rows(&[&s]);
            for c in turn::raw(&rows).calls {
                let today = rows[c.row].get("timestamp").and_then(crate::model::parse_ts).is_some_and(|t| t >= since);
                let Some(cmd) = test_run(&c.command, extra).and_then(|r| r.command).filter(|_| today) else { continue };
                match counted.iter_mut().find(|(k, _)| *k == cmd) {
                    Some((_, n)) => *n += 1,
                    None => counted.push((cmd, 1)),
                }
            }
        }
    }
    // the first of the most run wins a tie
    counted.into_iter().rev().max_by_key(|(_, n)| *n)
}

/// Words that a shell would expand: running them without one would not run what the agent ran.
fn needs_shell(word: &str) -> bool {
    word.contains(['$', '`', '*', '?', '[']) || word.starts_with('~')
}

/// The first test segment of `command` (`detect::heavy_runs`), or None when it runs no test.
pub fn test_run(command: &str, extra: &[String]) -> Option<TestRun> {
    let parts = parts(command)?;
    let at = parts.iter().position(|(words, _)| is_test(words, extra))?;
    // a `cd` joined by `&&` before it moves the folder; any other `cd` leaves it unknown
    let mut dir = Some(PathBuf::new());
    for (words, sep) in &parts[..at] {
        dir = match (words.first().map(String::as_str), words.get(1), words.len(), sep.as_str()) {
            (Some("cd"), Some(to), 2, "&&") if !to.starts_with(['-', '~', '$', '/']) => dir.map(|d| d.join(to)),
            _ => None,
        };
    }
    let (words, sep) = &parts[at];
    let mut argv: Vec<String> = words.iter().skip_while(|w| ASSIGNMENT.is_match(w)).cloned().collect();
    let mut out = Out::Own;
    if let Some(i) = argv.iter().position(|w| REDIRECT.is_match(w)) {
        let inline = REDIRECT.captures(&argv[i]).map_or(String::new(), |c| c[1].to_string());
        let file = if inline.is_empty() { argv.get(i + 1).cloned().unwrap_or_default() } else { inline };
        if !file.is_empty() && file != "/dev/null" {
            out = Out::File(file);
        }
        argv.truncate(i);
    }
    match sep.as_str() {
        "|" => {
            let next = parts.get(at + 1).map(|(w, _)| w.clone()).unwrap_or_default();
            let program = next.first().map(|p| crate::util::base_name(p).to_string()).unwrap_or_default();
            out = match (program.as_str(), next.iter().skip(1).find(|w| !w.starts_with('-'))) {
                ("tee", Some(file)) => Out::File(file.clone()),
                _ => Out::Pipe(program),
            };
        }
        "&" => out = Out::Background,
        _ => {}
    }
    let normal = |d: &Path| d.components().all(|c| matches!(c, std::path::Component::Normal(_)));
    let command = match dir {
        Some(d) if normal(&d) && !argv.is_empty() && !argv.iter().any(|w| needs_shell(w)) => {
            Some(Command { dir: d.to_string_lossy().into_owned(), argv })
        }
        _ => None,
    };
    Some(TestRun { command, out })
}

const READERS: [&str; 9] = ["cat", "tail", "head", "less", "more", "grep", "sed", "awk", "bat"];

/// Whether a path the agent wrote names `file`, as written in its test command: the same, or one ends with the other.
fn same_file(a: &str, b: &str) -> bool {
    let (a, b) = (a.trim_start_matches("./"), b.trim_start_matches("./"));
    a == b || a.ends_with(&format!("/{b}")) || b.ends_with(&format!("/{a}"))
}

/// The first call after `row` that read `file`: Claude Code's Read, or a shell reader naming it. Its output is what
/// the agent saw of the run.
pub(crate) fn reads<'a>(turn: &Turn, calls: &'a [turn::Call], row: usize, file: &str) -> Option<&'a turn::Call> {
    calls.iter().filter(|c| c.row > row && c.change.is_none() && c.result.is_some()).find(|c| {
        if c.command.is_empty() {
            let blocks = turn.rows[c.row].get("message").and_then(|m| m.get("content")).and_then(Value::as_array);
            return blocks.into_iter().flatten().any(|b| {
                b["type"] == "tool_use"
                    && b["name"] == "Read"
                    && b["input"]["file_path"].as_str().is_some_and(|p| same_file(p, file))
            });
        }
        parts(&c.command).unwrap_or_default().iter().any(|(words, _)| {
            words.first().is_some_and(|p| READERS.contains(&crate::util::base_name(p)))
                && words[1..].iter().any(|w| same_file(w, file))
        })
    })
}

/// The counts from the summary lines Node's test runner (`# pass 5` in TAP, `ℹ pass 5` in its spec reporter) and Bun
/// (` 5 pass`) end with, as printed or as Claude Code's Read numbers them. None without one pass and one fail line, or
/// with several summaries: one can't stand for the others. A test Node cancelled (timed out) counts as failed.
pub fn summary(output: &str) -> Option<(i64, i64)> {
    let (mut passed, mut failed, mut cancelled) = (vec![], vec![], 0);
    for c in SUMMARY.captures_iter(output) {
        let (word, n) = match (c.get(1), c.get(2), c.get(3), c.get(4)) {
            (Some(word), Some(n), ..) | (.., Some(n), Some(word)) => (word.as_str(), n.as_str().parse().ok()),
            _ => continue,
        };
        match word {
            "pass" => passed.push(n?),
            "fail" => failed.push(n?),
            _ => cancelled += n?,
        }
    }
    match (&passed[..], &failed[..]) {
        ([passed], [failed]) => Some((*passed, failed + cancelled)),
        _ => None,
    }
}

/// nextest's output without the result lines of a failed test's own output, which it shows indented; None when nextest
/// did not run.
fn nextest(output: &str) -> Option<String> {
    let own = |l: &&str| !(l.starts_with(' ') && l.trim_start().starts_with("test result:"));
    let ran = output.lines().any(|l| l.trim_start().starts_with("Summary ["));
    ran.then(|| output.lines().filter(own).collect::<Vec<_>>().join("\n"))
}

/// Vitest's and Jest's counts of test files, which are not counts of tests: a file whose tests were all skipped passed.
fn counts_files(line: &str) -> bool {
    line.contains("Test Files") || line.contains("Test Suites")
}

fn without_files(output: &str) -> String {
    output.lines().filter(|l| !counts_files(l)).collect::<Vec<_>>().join("\n")
}

/// Whether Vitest or Jest says that a test file failed. One that did not load has no failed test to count. Reads only a
/// whole summary line, after a task runner's prefix or a line number. A passing test that logs one, or whose title ends
/// in one, reads as a failure.
pub fn file_failed(output: &str) -> bool {
    static FAILED: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(
            r"(?m)^(?:.*[:\]|→\t-])?\s*(?:Test Files\s+[1-9]\d* failed(?: \| .*)? \(\d+\)|Test Suites:\s+[1-9]\d* failed, .*\d+ total)\s*$",
        )
        .unwrap()
    });
    FAILED.is_match(output)
}

/// Whether a runner's own summary line says that tests failed. For output whose exit status says nothing: unlike
/// `counts`, a log line or a title that mentions failures does not count. Any such line does, not only the last.
pub fn summary_failed(output: &str) -> bool {
    static LINE: LazyLock<regex::Regex> = LazyLock::new(|| {
        let n = r"[1-9]\d*";
        let cargo = format!(r"test result: FAILED\. \d+ passed; {n} failed");
        let nextest = format!(r"Summary \[[^\]\n]*\].*\b{n} failed");
        let js = format!(r"(?:Tests +|Tests:.*?\b){n} failed");
        // pytest's line, and Playwright's `N failed`: nothing but counts and the time
        let other = r"\d+ (?:passed|skipped|errors?|warnings?|deselected|xfailed|xpassed|rerun)";
        let time = r"(?: in [\d.]+s)?(?: \([^)\n]*\))?";
        let counts = format!(r"(?:=+ )?(?:{other}, )*{n} failed(?:, {other})*{time}(?: =+)?[ \t\r]*$");
        regex::Regex::new(&format!(r"(?m)^[ \t]*(?:{cargo}|{nextest}|{js}|{counts})")).expect("a fixed pattern")
    });
    let text = crate::preview::ANSI.replace_all(output, "");
    LINE.is_match(&text) || summary(&text).is_some_and(|(_, failed)| failed > 0) || file_failed(&text)
}

/// Tests passed and failed in a run's output. A Cargo workspace prints one result per crate; other runners end on the
/// total.
pub fn counts(program: &str, output: &str) -> (i64, i64) {
    let count = |word: &str, text: &str| -> i64 {
        let pattern = regex::Regex::new(&format!(r"(\d+) {word}")).expect("a pattern");
        let found: Vec<i64> = pattern.captures_iter(text).filter_map(|c| c[1].parse().ok()).collect();
        if program == "cargo" { found.iter().sum() } else { found.last().copied().unwrap_or(0) }
    };
    let kept = if program == "cargo" { nextest(output) } else { None };
    let output = &without_files(kept.as_deref().unwrap_or(output));
    let results = |text: &str| (count("passed", text), count("failed", text));
    let Some((passed, failed)) = summary(output) else { return results(output) };
    // another runner's results add to Node's or Bun's, so neither hides the other's failures
    let other = results(&TEST_NAME.replace_all(output, ""));
    (passed + other.0, failed + other.1)
}

/// Tests skipped, from the same summary lines; None when a runner prints no such count, or no result was read.
pub fn skipped(output: &str) -> Option<i64> {
    skips(output).filter(|(_, counted)| *counted).map(|(n, _)| n)
}

/// How many tests were skipped (0 when not known) in the output of a run that says that no test passed or failed;
/// None when one did, or when the output does not say.
pub fn none_ran(output: &str) -> Option<i64> {
    let output = without_files(output);
    let text = TEST_NAME.replace_all(&output, "");
    let mut all = 0; // skipped in unittest's results that skipped every test, which are taken out of the text
    let text = UNITTEST_SKIPPED.replace_all(&text, |c: &regex::Captures| {
        let of = |i: usize| c[i].parse::<i64>().ok().filter(|n| *n > 0);
        match of(1).filter(|n| of(2) == Some(*n)) {
            Some(n) => {
                all += n;
                String::new()
            }
            None => c[0].to_string(),
        }
    });
    let ran = |l: &str| SOME_RAN.is_match(l) || (GO_RAN.is_match(l) && !l.contains("[no tests to run]"));
    let said = |l: &str| [&SUMMARY, &ONLY_SKIPPED, &NONE_FOUND].iter().any(|r| r.is_match(l));
    let none = !text.lines().any(ran) && (all > 0 || text.lines().any(said));
    none.then(|| all + skips(&text).map_or(0, |(n, _)| n))
}

/// The sum of the skipped tests, and whether a result of tests that ran was read beside it.
fn skips(output: &str) -> Option<(i64, bool)> {
    let text = TEST_NAME.replace_all(output, "");
    if UNCOUNTED.is_match(&text) {
        return None;
    }
    let kept = nextest(&text);
    let (mut skipped, mut counted) = (0, false);
    for line in kept.as_deref().unwrap_or(&text).lines().filter(|l| !counts_files(l)) {
        let ran = RAN.is_match(line);
        counted |= ran || SUMMARY.is_match(line);
        let of = if ran || ONLY_SKIPPED.is_match(line) { &SKIPPED } else { &SKIP_LINE };
        for c in of.captures_iter(line) {
            skipped += c.get(1).or(c.get(2))?.as_str().parse::<i64>().ok()?;
        }
    }
    Some((skipped, counted))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn cmd(dir: &str, argv: &[&str]) -> Option<Command> {
        Some(Command { dir: dir.into(), argv: argv.iter().map(|s| s.to_string()).collect() })
    }

    #[test]
    fn a_test_call_says_where_its_output_went() {
        let t = |c: &str| test_run(c, &[]).unwrap();
        assert_eq!(t("cargo test"), TestRun { command: cmd("", &["cargo", "test"]), out: Out::Own });
        assert_eq!(t("cargo test > test.log 2>&1").out, Out::File("test.log".into()));
        assert_eq!(t("cargo test >>out/t.log").out, Out::File("out/t.log".into()));
        assert_eq!(t("cargo test >>out/t.log").command, cmd("", &["cargo", "test"]));
        assert_eq!(t("npm test 2>&1 | tee run.txt").out, Out::File("run.txt".into()));
        assert_eq!(t("cargo test 2>&1 | tail -5").out, Out::Pipe("tail".into()));
        assert_eq!(t("cargo test &").out, Out::Background);
        assert_eq!(t("cargo test > /dev/null").out, Out::Own);
        assert_eq!(t("cd app && CI=1 npm test").command, cmd("app", &["npm", "test"]));
        assert_eq!(t("cd /abs && npm test").command, None, "a folder outside the copy is not run");
        assert_eq!(t("cargo test $ARGS").command, None);
        assert_eq!(t("pytest tests/*.py").command, None);
        assert!(test_run("git status", &[]).is_none());
        assert!(test_run("git commit -m \"Fix it; cargo test\"", &[]).is_none(), "a message is no command");
        assert_eq!(cmd("app", &["uv", "run", "pytest"]).unwrap().program(), "pytest");
        assert_eq!(cmd("app", &["npm", "test"]).unwrap().text(), "cd app && npm test");
    }

    fn turn_of(steps: Vec<Value>) -> Turn {
        let rows: Vec<Map<String, Value>> = steps.iter().map(|v| v.as_object().unwrap().clone()).collect();
        Turn { end: rows.len() - 1, rows, source: "claude", start: 0, last_edit: 0 }
    }
    fn call(id: &str, name: &str, input: Value, out: &str) -> [Value; 2] {
        [
            json!({"type": "assistant", "uuid": id, "message": {"content": [{"type": "tool_use", "id": id, "name": name, "input": input}]}}),
            json!({"type": "user", "uuid": format!("{id}r"), "message": {"content": [{"type": "tool_result", "tool_use_id": id, "content": out}]}}),
        ]
    }

    #[test]
    fn a_later_read_of_the_file_is_found() {
        let mut steps = vec![];
        steps.extend(call("a", "Bash", json!({"command": "cargo test > test.log"}), ""));
        steps.extend(call("b", "Bash", json!({"command": "tail -20 other.log"}), "x"));
        steps.extend(call("c", "Read", json!({"file_path": "/wt/a/test.log"}), "708 passed"));
        let t = turn_of(steps);
        let calls = turn::raw(&t.rows).calls;
        assert_eq!(reads(&t, &calls, 0, "test.log").map(|c| c.row), Some(4));
        assert!(reads(&t, &calls, 0, "never.log").is_none());
        let mut steps = vec![];
        steps.extend(call("a", "Bash", json!({"command": "cargo test > test.log"}), ""));
        steps.extend(call("b", "Bash", json!({"command": "tail -n 30 ./test.log"}), "1 failed"));
        let t = turn_of(steps);
        assert_eq!(reads(&t, &turn::raw(&t.rows).calls, 0, "test.log").map(|c| c.row), Some(2));
    }

    #[test]
    fn a_typed_command_runs_only_when_plain() {
        assert_eq!(plain("just check"), cmd("", &["just", "check"]));
        assert_eq!(plain("cd app && npm test"), cmd("app", &["npm", "test"]));
        for refused in [
            "npm test | tail",
            "cargo test > log",
            "make test; true",
            "cargo test $X",
            "cd .. && make test",
            "A=1 make test",
            "",
        ] {
            assert_eq!(plain(refused), None, "{refused}");
        }
        assert!(test_run("just check", &[]).is_some(), "a justfile check recipe is a test run");
        assert_eq!(tests_in("cd a && just check 2>&1 | tail -3", &[]), Some(true));
        assert_eq!(tests_in("just test-one", &[]), Some(false), "one part of the tests");
        assert_eq!(tests_in("just check", &["just check".into()]), None, "the project lists it as its own");
        assert_eq!(tests_in("just fmt", &[]), None);
    }

    #[test]
    fn the_command_run_most_today_is_offered() {
        let dir = tempfile::tempdir().unwrap();
        let copy = dir.path().join("wt");
        let claude = dir.path().join("claude");
        let slug: String =
            copy.to_string_lossy().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
        std::fs::create_dir_all(claude.join(&slug)).unwrap();
        let line = |n: u32, at: &str, command: &str| {
            json!({"type": "assistant", "uuid": format!("u{n}"), "timestamp": at, "message": {"content": [
                {"type": "tool_use", "id": format!("t{n}"), "name": "Bash", "input": {"command": command}}]}})
            .to_string()
        };
        let rows = [
            line(1, "2026-12-01T08:00:00Z", "cargo test"),
            line(2, "2026-12-11T08:00:00Z", "just check 2>&1 | tail -3"),
            line(3, "2026-12-11T09:00:00Z", "just check"),
            line(4, "2026-12-11T09:30:00Z", "cargo test"),
            line(5, "2026-12-11T10:00:00Z", "cd app && npm test $X"),
        ];
        std::fs::write(claude.join(&slug).join("s.jsonl"), rows.join("\n")).unwrap();
        let since: Timestamp = "2026-12-01T00:00:00Z".parse().unwrap();
        let all = most_run(std::slice::from_ref(&copy), since, &claude, &dir.path().join("codex"), &[]);
        assert_eq!(all, Some((cmd("", &["cargo", "test"]).unwrap(), 2)), "the first of the most run wins a tie");
        let since: Timestamp = "2026-12-11T00:00:00Z".parse().unwrap();
        let today = most_run(&[copy], since, &claude, &dir.path().join("codex"), &[]);
        assert_eq!(today, Some((cmd("", &["just", "check"]).unwrap(), 2)), "only today's runs count, piped ones too");
    }

    #[test]
    fn common_runners_are_test_runs_and_a_narrowed_one_is_not_full() {
        for c in ["node --test", "node --test test/a.test.js", "bun test", "deno test", "npx vitest run"] {
            assert!(test_run(c, &[]).is_some(), "{c}");
        }
        assert!(test_run("node test/a.js", &[]).is_none() && test_run("node --test-reporter=tap a.js", &[]).is_none());
        let full = |c: &str| detect::heavy_runs(c, &[])[0].1;
        assert!(full("node --test") && full("deno test"));
        for c in ["node --test test/a.test.js", "node --test --test-name-pattern=csv", "node --test --test-only"] {
            assert!(!full(c), "{c}");
        }
    }

    #[test]
    fn node_and_bun_summaries_are_read() {
        let spec = "\u{2714} reads 3 passed rows\n\u{2139} tests 6\n\u{2139} pass 5\n\u{2139} fail 1\n";
        assert_eq!(counts("node", spec), (5, 1));
        assert_eq!(counts("npm", "1..2\n# tests 2\n# pass 2\n# fail 0\n"), (2, 0));
        assert_eq!(counts("bun", " 5 pass\n 0 fail\nRan 5 tests across 1 file.\n"), (5, 0));
        assert_eq!(counts("node", "     1\t# pass 2\n     2\t# fail 0\n"), (2, 0), "as Claude Code's Read shows it");
    }

    #[test]
    fn a_node_summary_never_hides_another_runners_failures() {
        let jest = "Tests:       3 failed, 10 passed, 13 total\n# pass 5\n# fail 0\n";
        assert_eq!(counts("npm", jest), (15, 3));
        assert_eq!(counts("npm", "Tests  10 passed\n# pass 3\n# fail 2\n"), (13, 2), "nor Node's own");
        let names = "\u{2714} reads 3 passed rows\n  \u{2714} keeps 2 failed jobs\nok 3 - 4 failed logins\n\
                     # Subtest: 4 failed logins\n     9\t\u{2714} shows 1 failed step\n# pass 5\n# fail 0\n";
        assert_eq!(counts("node", names), (5, 0), "a test's name is not a result");
    }

    #[test]
    fn counts_sum_cargo_crates_and_take_the_last_total_elsewhere() {
        assert_eq!(counts("cargo", "test result: ok. 3 passed; 0 failed\ntest result: ok. 4 passed; 1 failed"), (7, 1));
        // nextest prints a failed test's own output, with a result of its own
        let inner = "    test result: FAILED. 0 passed; 1 failed; 0 ignored\n     Summary [ 0.009s] 3 tests run: 2 passed, 1 failed, 0 skipped\n";
        assert_eq!(counts("cargo", inner), (2, 1));
        assert_eq!(counts("vitest", "Test Files 2 passed\nTests 40 passed"), (40, 0));
    }

    #[test]
    fn skipped_tests_are_counted_from_the_summary_lines() {
        for (out, want) in [
            (
                "test result: ok. 3 passed; 0 failed; 2 ignored; 0 measured\ntest result: ok. 1 passed; 0 failed; 1 ignored\n",
                Some(3),
            ),
            (
                "    test result: ok. 1 passed; 0 failed; 9 ignored\n     Summary [ 0.009s] 3 tests run: 3 passed, 4 skipped\n",
                Some(4),
            ),
            (" Test Files  1 passed | 1 skipped (2)\n      Tests  3 passed | 2 skipped (5)\n", Some(2)),
            ("Test Suites: 1 skipped, 1 passed, 2 total\nTests:       2 skipped, 3 passed, 5 total\n", Some(2)),
            ("==== 3 passed, 2 skipped in 0.12s ====\n", Some(2)),
            ("3 passed in 0.12s\n", Some(0)),
            ("\u{2139} pass 5\n\u{2139} fail 0\n\u{2139} skipped 1\n", Some(1)),
            (" 5 pass\n 2 skip\n 0 fail\n", Some(2)),
            ("  2 skipped\n  3 passed (4.5s)\n", Some(2)),
            (
                "web:test:  Test Files  1 passed | 1 skipped (2)\nweb:test:       Tests  3 passed | 2 skipped (5)\n",
                Some(2),
            ),
            ("ok  \texample.com/pkg\t0.01s\n", None),
            ("Tests:       2 skipped, 3 passed, 5 total\nok  \texample.com/pkg\t0.01s\n", None),
            ("OK (skipped=12)\n      Tests  3 passed (3)\n", None),
            ("  4 passing (9ms)\n  2 pending\n\n  3 passed (4.5s)\n", None),
            ("\u{2714} says 7 skipped (1ms)\n\u{2139} pass 1\n\u{2139} fail 0\n\u{2139} skipped 0\n", Some(0)),
        ] {
            assert_eq!(skipped(out), want, "{out}");
        }
    }

    /// Only the runner's own line counts, not a line of a passing test that has its words in it.
    #[test]
    fn a_failed_test_file_is_read_from_the_summary_line() {
        for line in [
            " Test Files  1 failed (1)",
            " Test Files  2 failed | 1 passed | 1 skipped (4)",
            "Test Suites: 1 failed, 1 passed, 2 total",
            "Test Suites: 1 failed, 1 of 3 total",
            "web:test:  Test Files  1 failed | 1 passed (2)",
            "packages/web test:  Test Files  1 failed (1)",
            "[web]  Test Files  1 failed (1)",
            "    12\u{2192} Test Files  1 failed (1)",
            "    12\t Test Files  1 failed (1)",
            "19- Test Files  1 failed | 1 passed (2)",
            "test.log- Test Files  1 failed | 1 passed (2)",
        ] {
            assert!(file_failed(&format!("a\n{line}\nb\n")), "{line}");
        }
        for line in [
            " Test Files  2 passed (2)",
            "Test Suites: 1 skipped, 1 passed, 2 total",
            " \u{2713} src/counts.test.ts > reads \"Test Files  1 failed | 1 passed (2)\" 3ms",
            " \u{2713} src/counts.test.ts > reads: Test Files  1 failed (1) 3ms",
            "No Test Files found in 3 folders, 1 failed",
            "expected Test Suites: 1 failed",
            "Test Files changed, 1 failed (1)",
        ] {
            assert!(!file_failed(line), "{line}");
        }
    }

    /// Beside another suite's result, one that skipped all of its tests still counts: never 0.
    #[test]
    fn a_suite_with_only_skipped_tests_still_counts() {
        for only in [
            "2 skipped in 0.12s",
            "==== 2 skipped in 0.12s ====",
            "2 skipped, 1 warning in 0.12s",
            "      Tests  2 skipped (2)",
            "Tests:       2 skipped, 2 total",
        ] {
            assert_eq!(skipped(only), None, "no test ran: {only}");
            assert_eq!(skipped(&format!("3 passed in 0.12s\n{only}\n")), Some(2), "{only}");
        }
        assert_eq!(skipped("2 skipped, 3 passed in 0.12s\n"), Some(2), "counted once");
    }
}
