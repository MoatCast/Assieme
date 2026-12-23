//! What stopped a failed call, read from the end of its output: the classes that need the person, not another try.
use regex::Regex;
use std::sync::LazyLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Blocker {
    Permission,
    Credential,
    Network,
    MissingTool,
}

/// Characters of output read, from the end: a failure is reported last.
const BLOCKER_TAIL: usize = 2000;

const PERMISSION: &str =
    r"permission denied|operation not permitted|EACCES|sudo: a (terminal|password) is required|must be run as root";
const CREDENTIAL: &str = r"authentication (failed|required)|unauthori[sz]ed|forbidden|invalid (api[ _-]?key|token|credentials)|(api[ _-]?key|token|credentials?) (is )?(missing|not (set|found))|not logged in|please (log|sign) in|run .?gh auth login|could not read username";
const NETWORK: &str = r"connection refused|could not resolve host|name or service not known|temporary failure in name resolution|network is unreachable|connection timed out|operation timed out|ECONNREFUSED|ENOTFOUND|ETIMEDOUT|service unavailable|bad gateway|gateway time-?out";
/// "os error 2" is a missing file too: it is a missing tool only after words that say a program could not start.
const MISSING_TOOL: &str = r"command not found|not recognized as an internal or external command|executable file not found|(could not|cannot|failed to|unable to) (execute|spawn)\b(?s:.{0,200}?)no such file or directory \(os error 2\)";

fn re(pattern: &str) -> Regex {
    Regex::new(&format!("(?i){pattern}")).expect("a valid pattern")
}

static PERMISSION_RE: LazyLock<Regex> = LazyLock::new(|| re(PERMISSION));
static CREDENTIAL_RE: LazyLock<Regex> = LazyLock::new(|| re(CREDENTIAL));
static NETWORK_RE: LazyLock<Regex> = LazyLock::new(|| re(NETWORK));
static MISSING_TOOL_RE: LazyLock<Regex> = LazyLock::new(|| re(MISSING_TOOL));
/// Claude Code's refusals that need the person: `rules`' wordings less `Blocked: sleep` (an agent routes around it),
/// on the output's first line before any colon but "Error: ", so a search printing transcripts that quote them is not
/// one.
static REFUSAL_RE: LazyLock<Regex> = LazyLock::new(|| {
    use crate::rules::{CLASSIFIER, PATH_RULE, SAFETY};
    let wordings = format!(r"{CLASSIFIER}|{SAFETY}|{PATH_RULE}");
    Regex::new(&format!(r"\A\s*(?:Error: )?(?:Permission (?:for this|to use) |[^\n:]*(?:{wordings}))"))
        .expect("a valid pattern")
});

impl Blocker {
    pub const ALL: [Blocker; 4] = [Blocker::Permission, Blocker::Credential, Blocker::Network, Blocker::MissingTool];

    pub fn name(self) -> &'static str {
        match self {
            Blocker::Permission => "permission",
            Blocker::Credential => "credential",
            Blocker::Network => "network",
            Blocker::MissingTool => "missing_tool",
        }
    }

    /// The `counting::DETECTORS` name.
    pub fn detector(self) -> &'static str {
        match self {
            Blocker::Permission => "blocked_permission",
            Blocker::Credential => "blocked_credential",
            Blocker::Network => "blocked_network",
            Blocker::MissingTool => "blocked_missing_tool",
        }
    }

    /// What a nudge tells the agent: the person's part, and what the agent must not do instead. `needs` speaks to the
    /// person.
    pub fn agent_need(self) -> &'static str {
        match self {
            Blocker::Permission => "The person must allow this command; do not try to get around the refusal.",
            Blocker::Credential => {
                "The person must sign in or provide the credential; do not look for or create credentials."
            }
            Blocker::Network => {
                "The person must check that the service is running and reachable; do not change network or proxy settings."
            }
            Blocker::MissingTool => "The person must install the tool or name another; do not install it yourself.",
        }
    }

    /// How the pause card names it: "… failed: no network access."
    pub fn class(self) -> &'static str {
        match self {
            Blocker::Permission => "no permission to run it",
            Blocker::Credential => "a sign-in or credential is missing",
            Blocker::Network => "no network access",
            Blocker::MissingTool => "a tool is missing",
        }
    }

    /// When a hint can help: "Give it a hint once the network is back".
    pub fn once(self) -> &'static str {
        match self {
            Blocker::Permission => "once you have allowed the command",
            Blocker::Credential => "once you have signed in",
            Blocker::Network => "once the network is back",
            Blocker::MissingTool => "once the tool is installed",
        }
    }

    pub fn of_name(name: &str) -> Option<Blocker> {
        Blocker::ALL.into_iter().find(|b| b.name() == name)
    }

    pub fn needs(self) -> &'static str {
        match self {
            Blocker::Permission => "Allow this command, or run it yourself and tell the agent the result.",
            Blocker::Credential => "Sign in or provide the credential the command needs.",
            Blocker::Network => "Check that the service is running and reachable from this Mac.",
            Blocker::MissingTool => "Install the missing tool, or tell the agent which one to use instead.",
        }
    }
}

/// The class of a call's output, checked in the order of the enum. A refusal (`REFUSAL_RE`,
/// `adapters::CODEX_REFUSED`) is Permission whether or not the log marks the call failed; every other class needs
/// `failed`.
pub fn classify(failed: bool, output: &str) -> Option<Blocker> {
    let start = output.char_indices().rev().nth(BLOCKER_TAIL - 1).map_or(0, |(i, _)| i);
    let tail = &output[start..];
    // a Codex refusal is the output's first line; later lines may be a search printing logs that quote one
    let first = output.lines().next().unwrap_or("");
    if REFUSAL_RE.is_match(output) || crate::adapters::CODEX_REFUSED.is_match(first) {
        return Some(Blocker::Permission);
    }
    if !failed {
        return None;
    }
    [
        (Blocker::Permission, &PERMISSION_RE),
        (Blocker::Credential, &CREDENTIAL_RE),
        (Blocker::Network, &NETWORK_RE),
        (Blocker::MissingTool, &MISSING_TOOL_RE),
    ]
    .into_iter()
    .find_map(|(blocker, re)| re.is_match(tail).then_some(blocker))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_class_is_read_from_a_failed_call() {
        let class = |out| classify(true, out);
        assert_eq!(class("zsh: command not found: pnpm"), Some(Blocker::MissingTool));
        assert_eq!(class("fatal: could not read Username for 'https://github.com'"), Some(Blocker::Credential));
        assert_eq!(class("curl: (7) Failed to connect: Connection refused"), Some(Blocker::Network));
        assert_eq!(class("mkdir: /etc/x: Permission denied"), Some(Blocker::Permission));
        assert_eq!(class("error: assertion failed"), None);
    }

    /// Rust programs word a missing file and a missing program alike: only a program that could not start is a tool.
    #[test]
    fn a_missing_file_or_folder_is_not_a_missing_tool() {
        for out in [
            "rg: src/missing: No such file or directory (os error 2)",
            "Error: could not read config.toml\n\nCaused by:\n    No such file or directory (os error 2)",
        ] {
            assert_eq!(classify(true, out), None, "{out}");
        }
        for out in [
            "error: could not execute process `sccache rustc -vV` (never executed)\n\nCaused by:\n  No such file or \
             directory (os error 2)",
            "error: Failed to spawn: `ruff`\n  Caused by: No such file or directory (os error 2)",
        ] {
            assert_eq!(classify(true, out), Some(Blocker::MissingTool), "{out}");
        }
    }

    #[test]
    fn a_passing_call_is_never_a_blocker() {
        assert_eq!(classify(false, "test permission_denied ... ok"), None);
    }

    #[test]
    fn a_refusal_is_a_blocker_even_unmarked() {
        let out = "Permission to use Bash with command rm -rf x has been denied.";
        assert!(crate::rules::REFUSED.is_match(out));
        assert_eq!(classify(false, out), Some(Blocker::Permission));
    }

    #[test]
    fn a_sleep_block_or_a_quoted_refusal_is_not_a_blocker() {
        assert_eq!(classify(false, "<tool_use_error>Blocked: sleep 30 followed by: ls"), None);
        let found = "/Users/a/.claude/projects/p/s.jsonl:{\"content\":\"Error: denied by the Claude Code auto mode \
                     classifier. Reason: [x]\"}\n/Users/a/.claude/projects/p/t.jsonl:blocked by a deny rule";
        assert_eq!(classify(false, found), None);
        assert_eq!(classify(false, "3 matches\nx.jsonl: exec command rejected by user"), None);
        assert_eq!(classify(false, "exec command rejected by user"), Some(Blocker::Permission));
        for real in [
            "Error: denied by the Claude Code auto mode classifier. Reason: [risky deletion]",
            "x was denied by a built-in Claude Code safety check",
            "Edit to 'secret/key.txt' blocked by a deny rule",
            "File is in a directory that is denied by your permission settings.",
            "Permission for this tool use was denied.",
        ] {
            assert_eq!(classify(false, real), Some(Blocker::Permission), "{real}");
        }
    }

    #[test]
    fn only_the_tail_is_read() {
        let out = format!("Connection refused{}", "é".repeat(5000));
        assert_eq!(classify(true, &out), None);
        let out = format!("{}Connection refused", "é".repeat(5000));
        assert_eq!(classify(true, &out), Some(Blocker::Network));
    }

    #[test]
    fn permission_wins_over_credential() {
        assert_eq!(classify(true, "403 Forbidden: permission denied"), Some(Blocker::Permission));
    }

    #[test]
    fn the_needs_sentences_avoid_vague_words() {
        for b in Blocker::ALL {
            assert!(!b.needs().to_lowercase().contains("thing"));
        }
    }
}
