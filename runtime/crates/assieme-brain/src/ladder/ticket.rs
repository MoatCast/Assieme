//! The ticket for a blocked agent: the facts a person needs to unblock it, read from the transcript. It holds text
//! (commands, errors, the task), so it is scrubbed, capped and written to a private file; never to `shadow.jsonl`.
use super::blockers::Blocker;
use super::events::{self, Event, Kind};
use super::evidence::{self, Verdict};
use super::window;
use crate::prelude::*;
use crate::quiet;
use serde_json::json;

pub const TICKET_EVIDENCE: usize = 3; // most recent blocked calls of the class
pub const TICKET_TEXT_MAX: usize = 300; // characters per command, error and task line
pub const TICKET_EDITED_MAX: usize = 10; // file names

/// "blocked_<class>" names a class.
pub fn blocker_of(detector: &str) -> Option<Blocker> {
    Blocker::ALL.into_iter().find(|b| b.detector() == detector)
}

/// "blocked-tickets.jsonl" beside the shadow log `beside`.
pub fn tickets_path(beside: Option<&Path>) -> PathBuf {
    beside.and_then(Path::parent).map_or_else(quiet::state_dir, Path::to_path_buf).join("blocked-tickets.jsonl")
}

/// Secrets out first, so a cut never leaves half of one.
fn text(s: &str) -> String {
    window::scrub_secrets(s).chars().take(TICKET_TEXT_MAX).collect()
}

/// The ticket for a blocked alarm, from the transcript's rows up to `at`.
pub fn build(
    rows: &[Map<String, Value>],
    source: &str,
    blocker: Blocker,
    at: Timestamp,
    agent: &str,
    repo: &str,
) -> Value {
    let steps = window::steps(rows);
    // the person's last request; a teammate's message or a slash command opens no turn, as in counting
    let prompt = steps.iter().rev().find(|s| s.asked().is_some() && s.at.is_some_and(|t| t <= at));
    let started = prompt.and_then(|s| s.at);
    // shortcut: a prompt older than the 512 KB tail the runner reads gives task "", and `edited` covers only that
    // tail; read further back if tickets often lack their task
    let task = prompt.and_then(|s| s.asked()).unwrap_or("");
    let mut events = if source == "codex" { events::codex(rows) } else { events::claude(rows) }.events;
    events.retain(|e| e.at <= at);
    let mut edited: Vec<String> = vec![];
    for f in events.iter().filter(|e| started.is_none_or(|s| e.at >= s)).flat_map(|e| &e.edits) {
        if !edited.contains(f) {
            edited.push(f.clone());
        }
    }
    edited.truncate(TICKET_EDITED_MAX);
    // the turn is still open: close it at the alarm to ask the end-of-turn check
    events.push(Event::new(at, Kind::Stop));
    let tests = match evidence::verdict(&events) {
        None => "no edits",
        Some(Verdict::Ran { passed: true }) => "ran: passed",
        Some(Verdict::Ran { passed: false }) => "ran: failed",
        Some(Verdict::NotRun) => "not run",
        Some(Verdict::CannotTell) => "cannot tell",
    };
    let mut calls: Vec<_> = events::blocked_calls(rows, source)
        .into_iter()
        .filter(|c| c.blocker == blocker && c.at <= at && started.is_none_or(|s| c.at >= s))
        .collect();
    calls.drain(..calls.len().saturating_sub(TICKET_EVIDENCE));
    let evidence: Vec<Value> = calls
        .iter()
        .map(|c| {
            // secrets go before the cut: a key block needs its BEGIN line to be read
            let output = window::scrub_secrets(&c.output);
            let lines: Vec<&str> = output.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
            let error = lines[lines.len().saturating_sub(2)..].join("\n");
            json!({"command": text(&c.command), "error": text(&error)})
        })
        .collect();
    json!({"at": at.to_string(), "agent": agent, "repo": repo, "blocker": blocker.name(), "needs": blocker.needs(),
           "task": text(task), "edited": edited.iter().map(|f| text(f)).collect::<Vec<_>>(), "tests": tests,
           "evidence": evidence})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(values: &[Value]) -> Vec<Map<String, Value>> {
        values.iter().map(|v| v.as_object().unwrap().clone()).collect()
    }
    fn stamp(n: u32) -> String {
        format!("2026-12-05T10:00:{n:02}Z")
    }
    fn at(n: u32) -> Timestamp {
        stamp(n).parse().unwrap()
    }
    /// A prompt, an edit, then each command failing with `out`, one second apart.
    fn transcript(commands: &[&str], out: &str) -> Vec<Map<String, Value>> {
        let mut v = vec![
            json!({"type": "user", "timestamp": stamp(0), "message": {"content": "deploy the site"}}),
            json!({"type": "assistant", "timestamp": stamp(1), "message": {"content": [
                {"type": "tool_use", "id": "e", "name": "Edit", "input": {"file_path": "src/a.rs"}}]}}),
            json!({"type": "user", "timestamp": stamp(2), "message": {"content": [
                {"type": "tool_result", "tool_use_id": "e", "content": "ok"}]}}),
        ];
        for (i, c) in commands.iter().enumerate() {
            let (id, n) = (format!("b{i}"), 3 + 2 * i as u32);
            v.push(json!({"type": "assistant", "timestamp": stamp(n), "message": {"content": [
                {"type": "tool_use", "id": id, "name": "Bash", "input": {"command": c}}]}}));
            v.push(json!({"type": "user", "timestamp": stamp(n + 1), "message": {"content": [
                {"type": "tool_result", "tool_use_id": id, "is_error": true, "content": out}]}}));
        }
        rows(&v)
    }
    const DENIED: &str = "bash: ./deploy.sh: Permission denied";

    #[test]
    fn a_ticket_holds_the_task_progress_and_evidence() {
        let r = transcript(&["./deploy.sh", "sh deploy.sh"], DENIED);
        let t = build(&r, "claude-code", Blocker::Permission, at(8), "/a.jsonl", "repo1");
        assert_eq!(t["blocker"], "permission");
        assert_eq!(t["needs"], Blocker::Permission.needs());
        assert!(t["task"].as_str().unwrap().starts_with("deploy the site"));
        assert_eq!(t["edited"], json!(["src/a.rs"]));
        assert_eq!(t["tests"], "not run");
        assert_eq!(t["repo"], "repo1");
        let commands: Vec<_> = t["evidence"].as_array().unwrap().iter().map(|e| e["command"].clone()).collect();
        assert_eq!(commands, [json!("./deploy.sh"), json!("sh deploy.sh")]);
        assert_eq!(t["evidence"][0]["error"], DENIED);
    }

    #[test]
    fn a_ticket_scrubs_secrets_from_commands_and_errors() {
        let secret = format!("ghp_{}", "a".repeat(36));
        let out = format!("Permission denied for {secret}");
        let r = transcript(&[&format!("git push https://{secret}@x")], &out);
        let t = build(&r, "claude-code", Blocker::Permission, at(8), "/a.jsonl", "");
        let shown = t.to_string();
        assert!(!shown.contains(&secret) && shown.contains("<secret>"));
    }

    #[test]
    fn a_key_block_cut_to_the_last_two_lines_is_still_scrubbed() {
        let out = "Permission denied\n-----BEGIN RSA PRIVATE KEY-----\nMIIEowIBAAKCAQEAsecretmaterial\n-----END RSA PRIVATE KEY-----";
        let r = transcript(&["ssh host"], out);
        let t = build(&r, "claude-code", Blocker::Permission, at(8), "/a.jsonl", "");
        assert!(!t.to_string().contains("secretmaterial"));
    }

    #[test]
    fn a_teammates_message_or_a_slash_command_does_not_start_the_task() {
        let mut r = transcript(&["./deploy.sh", "sh deploy.sh"], DENIED);
        let user = |n: u32, text: &str| json!({"type": "user", "timestamp": stamp(n), "message": {"content": text}});
        let between =
            rows(&[user(4, r#"<asm from="builder">done</asm>"#), user(4, "<command-name>/compact</command-name>")]);
        r.splice(5..5, between); // after the first denied call
        let t = build(&r, "claude-code", Blocker::Permission, at(8), "/a.jsonl", "");
        assert!(t["task"].as_str().unwrap().starts_with("deploy the site"), "{t}");
        assert_eq!(t["evidence"].as_array().unwrap().len(), 2);
        assert_eq!(t["edited"], json!(["src/a.rs"]));
    }

    #[test]
    fn long_text_is_cut() {
        let r = transcript(&[&"x".repeat(1000)], DENIED);
        let t = build(&r, "claude-code", Blocker::Permission, at(8), "/a.jsonl", "");
        assert_eq!(t["evidence"][0]["command"].as_str().unwrap().chars().count(), TICKET_TEXT_MAX);
    }
}
