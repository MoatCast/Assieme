//! A test call read as a command: what it ran, where its output went, and the later call that read that output.
//! Used by the tests fact (§21), "Run the tests now" and the team's test command (§15).
use super::turn::{self, Turn};
use crate::detect::{self, Shlex};
use crate::prelude::*;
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
        detect::core(&self.argv).first().map_or_else(String::new, |p| crate::adapters::basename(p).to_string())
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

/// Words that a shell would expand: running them without one would not run what the agent ran.
fn needs_shell(word: &str) -> bool {
    word.contains(['$', '`', '*', '?', '[']) || word.starts_with('~')
}

/// The first test segment of `command` (`detect::heavy_runs`), or None when it runs no test.
pub fn test_run(command: &str, extra: &[String]) -> Option<TestRun> {
    let parts = parts(command)?;
    let at = parts
        .iter()
        .position(|(words, _)| detect::heavy_runs(&words.join(" "), extra).iter().any(|r| r.0 == "test"))?;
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
            let program = next.first().map(|p| crate::adapters::basename(p).to_string()).unwrap_or_default();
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
            words.first().is_some_and(|p| READERS.contains(&crate::adapters::basename(p)))
                && words[1..].iter().any(|w| same_file(w, file))
        })
    })
}

/// Tests passed and failed in a run's output. A Cargo workspace prints one result per crate; other runners end on the
/// total (Vitest's file count comes first).
pub fn counts(program: &str, output: &str) -> (i64, i64) {
    let count = |word: &str| -> i64 {
        let pattern = regex::Regex::new(&format!(r"(\d+) {word}")).expect("a pattern");
        let found: Vec<i64> = pattern.captures_iter(output).filter_map(|c| c[1].parse().ok()).collect();
        if program == "cargo" { found.iter().sum() } else { found.last().copied().unwrap_or(0) }
    };
    (count("passed"), count("failed"))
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
    fn counts_sum_cargo_crates_and_take_the_last_total_elsewhere() {
        assert_eq!(counts("cargo", "test result: ok. 3 passed; 0 failed\ntest result: ok. 4 passed; 1 failed"), (7, 1));
        assert_eq!(counts("vitest", "Test Files 2 passed\nTests 40 passed"), (40, 0));
    }
}
