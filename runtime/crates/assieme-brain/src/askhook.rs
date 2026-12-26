//! Step 18a: Claude Code's PreToolUse hook in the Assieme plugin. It lets reads and steering through without a prompt,
//! and answers "ask" for every other Assieme tool, so Claude Code shows its own Allow prompt, which reaches the phone
//! (Assieme's own question doesn't). The server started by the plugin takes that call as the person's yes
//! (`actions::CLIENT_ASKS`). In a mode where Claude Code would approve without the person, an asking tool is refused.
//! In auto mode the hook leaves an asking tool to Claude Code's own check of what the person asked for, so no prompt
//! shows (owner, 23 December 2026). A team's agents never get these tools (`mcpserver`'s agent router).
//! These lists are the only place that says which tools ask.
use crate::prelude::*;
use serde_json::json;
use std::io::Read;

pub const READ_TOOLS: &[&str] = &[
    "wait",
    "app_actions",
    "app_read",
    "list_teams",
    "team_status",
    "what_needs_you",
    "read_terminal",
    "recent_activity",
    "read_request",
];
pub const FREE_TOOLS: &[&str] = &["send_message", "answer", "nudge", "compact", "interrupt", "app_steer", "draft_team"];
pub const ASK_TOOLS: &[&str] = &[
    "approve",
    "press_keys",
    "undo",
    "start_draft",
    "start_team",
    "add_agent",
    "stop_agent",
    "stop_team",
    "app_action",
];
// a team agent can load the person's plugin too: never stop it here
pub const AGENT_TOOLS: &[&str] = &[
    "list_teammates",
    "message_agent",
    "report",
    "team_brief",
    "record_decision",
    "list_tasks",
    "add_task",
    "set_task",
    "report_finding",
    "list_findings",
    "check_finding",
    "merge_work",
    "push_work",
];
/// Modes where Claude Code approves without showing the person a prompt (checked 17 December 2026).
const NO_PERSON: [&str; 2] = ["bypassPermissions", "dontAsk"];
/// The plugin's own server; other servers whose names hold "assieme" are only stopped for an asking tool.
const PLUGIN: &str = "mcp__plugin_assieme_assieme__";

/// The hook's answer to one event, or None when it leaves the decision to the client.
pub fn answer(input: &[u8]) -> Option<Value> {
    let event = serde_json::from_slice::<Value>(input).ok().filter(Value::is_object);
    let mode = event.as_ref().and_then(|e| e["permission_mode"].as_str()).unwrap_or("");
    let decision = match event.as_ref().map(|e| e.get("tool_name")) {
        Some(None | Some(Value::Null)) => return None,
        Some(Some(Value::String(t))) => {
            let (ours, name) = match t.strip_prefix(PLUGIN) {
                Some(name) => (true, name),
                None => (false, t.rsplit("__").next().unwrap_or("")),
            };
            if AGENT_TOOLS.contains(&name) {
                return None;
            }
            if !ours {
                if !ASK_TOOLS.contains(&name) {
                    return None;
                }
                "ask"
            } else if READ_TOOLS.contains(&name) || (FREE_TOOLS.contains(&name) && mode != "plan") {
                "allow"
            } else if FREE_TOOLS.contains(&name) {
                return None; // plan mode decides
            } else {
                "ask" // a new tool of ours asks until it is listed
            }
        }
        _ => "ask", // can't tell what it is
    };
    let (decision, why) = match decision {
        "allow" => ("allow", "Assieme runs this without asking."),
        _ if mode == "auto" => return None,
        _ if NO_PERSON.contains(&mode) => (
            "deny",
            "This needs your own yes, and this session’s permission mode can’t ask you. Switch to the default or auto mode to do it.",
        ),
        _ => ("ask", "Assieme asks before this."),
    };
    Some(
        json!({"hookSpecificOutput": {"hookEventName": "PreToolUse", "permissionDecision": decision, "permissionDecisionReason": why}}),
    )
}

pub fn main() -> i32 {
    let mut input = vec![];
    let _ = std::io::stdin().read_to_end(&mut input);
    if let Some(reply) = answer(&input) {
        println!("{reply}");
    }
    0
}
