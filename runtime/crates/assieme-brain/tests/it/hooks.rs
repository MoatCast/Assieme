//! What may happen without the person: the ask hook's answers, and the one-off question run read-only.
use assieme_brain::{ask, askhook, hook};
use serde_json::json;

#[test]
fn ask_hook_allows_steering_and_asks_for_the_rest() {
    let reply = |t: &str| {
        let why = match t {
            "allow" => "Assieme runs this without asking.",
            "ask" => "Assieme asks before this.",
            _ => {
                "This needs your own yes, and this session’s permission mode can’t ask you. Switch to the default or auto mode to do it."
            }
        };
        json!({"hookSpecificOutput": {"hookEventName": "PreToolUse", "permissionDecision": t, "permissionDecisionReason": why}})
    };
    let p = "mcp__plugin_assieme_assieme__";
    let event = |tool: &str, mode: Option<&str>| match mode {
        Some(m) => json!({"tool_name": tool, "permission_mode": m}).to_string(),
        None => json!({"tool_name": tool}).to_string(),
    };
    let mut cases: Vec<(String, Option<&str>)> = vec![];
    for m in ["default", "acceptEdits", "auto", "dontAsk", "bypassPermissions"] {
        cases.push((event(&format!("{p}send_message"), Some(m)), Some("allow")));
    }
    cases.push((event(&format!("{p}team_status"), Some("plan")), Some("allow")));
    cases.push((event(&format!("{p}send_message"), Some("plan")), None));
    for m in [Some("default"), Some("acceptEdits"), Some("plan"), None] {
        cases.push((event(&format!("{p}stop_team"), m), Some("ask")));
    }
    // owner, 23 December 2026: in auto mode Claude Code's own check decides, so the person never gets a prompt
    for t in askhook::ASK_TOOLS.iter().chain(&["a_new_tool"]) {
        cases.push((event(&format!("{p}{t}"), Some("auto")), None));
    }
    for m in ["dontAsk", "bypassPermissions"] {
        cases.push((event(&format!("{p}stop_team"), Some(m)), Some("deny")));
    }
    cases.push((event(&format!("{p}message_agent"), Some("default")), None));
    cases.push((event("mcp__assieme__send_message", Some("default")), None));
    cases.push((event("mcp__my_assieme_tools__send_message", Some("default")), None));
    cases.push((event("mcp__assieme__stop_team", Some("default")), Some("ask")));
    cases.push((event(&format!("{p}a_new_tool"), Some("default")), Some("ask")));
    for bad in ["not json", "[]", r#"{"tool_name":5}"#] {
        cases.push((bad.into(), Some("ask")));
    }
    cases.push(("{}".into(), None));
    for (input, expected) in cases {
        assert_eq!(askhook::answer(input.as_bytes()), expected.map(reply), "{input}");
    }
}

/// A fake `claude`, passed by path so no other test sees a changed PATH: it records its arguments and its input, and
/// answers as the real one wraps its text.
#[test]
fn ask_agent_runs_claude_read_only_and_unwraps_its_answer() {
    let dir = tempfile::tempdir().unwrap();
    let (claude, seen) = (dir.path().join("claude"), dir.path().join("seen"));
    let script = format!(
        "#!/bin/sh\necho \"$@\" > {0}\n/bin/cat >> {0}\nif /usr/bin/grep -qx fail {0}; then echo first >&2; echo 'the last line' >&2; exit 3; fi\necho '{{\"result\":\"yes\"}}'\n",
        seen.display()
    );
    std::fs::write(&claude, script).unwrap();
    std::fs::set_permissions(&claude, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    for (tools, args) in [
        (true, "-p --output-format json --disallowedTools Edit Write NotebookEdit Bash\nthe question"),
        (
            false,
            "-p --output-format json --strict-mcp-config --disallowedTools Edit Write NotebookEdit Bash Read Grep Glob WebFetch WebSearch Task\nthe question",
        ),
    ] {
        assert_eq!(ask::ask_program(&claude, "claude", "the question", "/", 10.0, None, tools).unwrap(), "yes");
        assert_eq!(std::fs::read_to_string(&seen).unwrap().trim_end(), args);
    }
    let e = ask::ask_program(&claude, "claude", "fail", "/", 10.0, None, true).unwrap_err();
    assert_eq!((e.message.as_str(), e.missing), ("the last line", false));
}

/// Claude Code's status line: the plan's numbers go to the brain, and the person sees their own line as before.
#[test]
fn the_status_line_prints_what_the_persons_own_prints() {
    use std::io::BufRead;
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("brain.sock");
    let input = json!({"model": {"display_name": "Opus"}, "cwd": "/private/work", "session_id": "s1",
        "context_window": {"context_window_size": 1_000_000, "total_input_tokens": 169_000, "used_percentage": 42.25}, "rate_limits": {
        "five_hour": {"used_percentage": 76, "resets_at": 1_798_126_800}, "seven_day": {"used_percentage": 24, "resets_at": 1_798_500_000}}})
    .to_string();
    let run = |then: Option<&str>| String::from_utf8(hook::usage(input.as_bytes(), then, &socket)).unwrap();
    let own = "/bin/cat | /usr/bin/tr a-z A-Z; exit 3";
    assert_eq!(run(Some(own)), input.to_uppercase(), "no brain, and its own exit code is not passed on");

    let brain = std::os::unix::net::UnixListener::bind(&socket).unwrap(); // it never answers
    assert_eq!(run(Some(own)), input.to_uppercase());
    let mut line = String::new();
    std::io::BufReader::new(brain.accept().unwrap().0).read_line(&mut line).unwrap();
    let sent: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert_eq!(
        (&sent["method"], &sent["params"]),
        (
            &json!("signals.add"),
            &json!({"usage": {"five_hour": {"used_percentage": 76, "resets_at": 1_798_126_800},
                              "seven_day": {"used_percentage": 24, "resets_at": 1_798_500_000}},
                    "memory": {"session": "s1", "size": 400_000}})
        ),
        "the numbers alone"
    );
    assert_eq!(run(None), "", "no line of their own: no text");
    let size = |window: serde_json::Value| hook::memory_size(&json!({ "context_window": window }));
    let new = json!({"context_window_size": 1_000_000, "total_input_tokens": 0, "used_percentage": null});
    assert_eq!(size(new), Some(1_000_000), "no answer yet: the whole window");
    let rounded = json!({"context_window_size": 200_000, "total_input_tokens": 1_600, "used_percentage": 0.5});
    assert_eq!(size(rounded), Some(200_000), "never more than the window");
    assert_eq!(size(json!({})), None);
}
