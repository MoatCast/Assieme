use super::*;
use serde_json::json;

use crate::ladder::fixtures::rows;
fn all(values: &[Value]) -> String {
    window(&rows(values), values.len() - 1)
}
const AT: &str = "2026-11-25T10:00:00Z";
fn user(content: Value) -> Value {
    json!({"type": "user", "timestamp": AT, "message": {"content": content}})
}
fn assistant(block: Value) -> Value {
    json!({"type": "assistant", "timestamp": AT, "message": {"content": [block]}})
}
fn say(text: &str) -> Value {
    assistant(json!({"type": "text", "text": text}))
}
fn call(id: &str, name: &str, input: Value) -> Value {
    assistant(json!({"type": "tool_use", "id": id, "name": name, "input": input}))
}
fn result(id: &str, error: bool, out: Value) -> Value {
    user(json!([{"type": "tool_result", "tool_use_id": id, "is_error": error, "content": out}]))
}
fn api_error(error: &str, text: &str, quota: Value) -> Value {
    json!({"type": "assistant", "timestamp": AT, "isApiErrorMessage": true, "error": error, "quotaLimits": quota,
           "message": {"content": [{"type": "text", "text": text}], "stop_reason": "stop_sequence"}})
}
fn codex(payload: Value) -> Value {
    let kind = match payload["type"].as_str() {
        Some("token_count" | "task_started" | "task_complete" | "error") => "event_msg",
        _ => "response_item",
    };
    json!({"type": kind, "timestamp": AT, "payload": payload})
}
fn codex_says(role: &str, text: &str) -> Value {
    codex(json!({"type": "message", "role": role, "content": [{"type": "input_text", "text": text}]}))
}
/// 2026-11-25T10:00:00Z as seconds since 1970.
fn at_secs() -> i64 {
    AT.parse::<Timestamp>().unwrap().as_second()
}

#[test]
fn claude_lines_one_per_step() {
    let text = all(&[
        user(json!("fix the parser")),
        user(json!(r#"<asm from="builder">done"#)),
        say("I will look\n\nat it"),
        call("t1", "Bash", json!({"command": "cargo test", "description": "run"})),
        result("t1", true, json!("first\nsecond\n\nthird line\nlast line\n\n")),
        call("t2", "Read", json!({"file_path": "/Users/me/src/a.rs"})),
        result("t2", false, json!([{"type": "text", "text": "fine"}])),
        json!({"type": "system", "subtype": "compact_boundary", "timestamp": AT}),
        call("t3", "AskUserQuestion", json!({"questions": [{"question": "Which one?", "options": []}]})),
    ]);
    assert_eq!(
        text.lines().collect::<Vec<_>>(),
        vec![
            "person: fix the parser",
            r#"team: <asm from="builder">done"#,
            "agent: I will look at it",
            "call Bash: cargo test",
            "result Bash error: third line last line",
            "call Read: /",
            "result Read ok: fine",
            "compact",
            "pending call AskUserQuestion: Which one?",
        ]
    );
}

#[test]
fn claude_marker_is_at_a_tool_only_after_a_refused_call_with_nothing_said_after_it() {
    const MARKER: &str = "[Request interrupted by user for tool use]";
    let aborted = |before: &[Value]| {
        let mut v = vec![user(json!("fix it")), call("c1", "Bash", json!({"command": "rm x"}))];
        v.extend_from_slice(before);
        v.push(user(json!(MARKER)));
        steps(&rows(&v)).last().map(|s| s.what.clone())
    };
    let declined =
        result("c1", true, json!("The user doesn't want to proceed with this tool use. The tool use was rejected"));
    assert_eq!(aborted(std::slice::from_ref(&declined)), Some(What::Aborted { at_tool: true }));
    // Esc on a running call: its result carries the interruption message, or there is none
    assert_eq!(aborted(&[result("c1", true, json!(MARKER))]), Some(What::Aborted { at_tool: false }));
    assert_eq!(aborted(&[]), Some(What::Aborted { at_tool: false }));
    assert_eq!(aborted(&[declined.clone(), say("I will not")]), Some(What::Aborted { at_tool: false }));
    assert_eq!(aborted(&[declined, user(json!("try again"))]), Some(What::Aborted { at_tool: false }));
}

#[test]
fn codex_turn_aborted_is_at_a_tool_only_with_nothing_said_after_the_refused_call() {
    let aborted = |after: &[Value]| {
        let mut v = vec![
            codex(json!({"type": "task_started"})),
            codex(json!({"type": "function_call", "name": "exec_command", "call_id": "c1",
                         "arguments": "{\"cmd\": \"rm x\"}"})),
            codex(json!({"type": "function_call_output", "call_id": "c1", "output": "rejected by user"})),
        ];
        v.extend_from_slice(after);
        v.push(codex(json!({"type": "turn_aborted"})));
        steps(&rows(&v)).last().map(|s| s.what.clone())
    };
    assert_eq!(aborted(&[]), Some(What::Aborted { at_tool: true }));
    assert_eq!(aborted(&[codex_says("assistant", "I will not")]), Some(What::Aborted { at_tool: false }));
}

#[test]
fn a_call_is_pending_until_its_result_is_inside_the_window() {
    let r = rows(&[call("t1", "Bash", json!({"command": "ls"})), result("t1", false, json!("out"))]);
    assert_eq!(window(&r, 0), "pending call Bash: ls");
    assert_eq!(window(&r, 1), "call Bash: ls\nresult Bash ok: out");
}

#[test]
fn a_tool_with_no_main_input_shows_its_input_with_sorted_keys() {
    let text = all(&[call("t1", "Ask", json!({"b": "two", "a": "one"}))]);
    assert_eq!(text, r#"pending call Ask: {"a":"one","b":"two"}"#);
}

#[test]
fn long_texts_are_cut_by_kind() {
    let long = "x".repeat(500);
    let text = all(&[
        user(json!(long.clone())),
        say(&long),
        call("t1", "Bash", json!({"command": long.clone()})),
        result("t1", false, json!(long.clone())),
    ]);
    let x = |n: usize| "x".repeat(n);
    assert_eq!(
        text,
        format!("person: {}\nagent: {}\ncall Bash: {}\nresult Bash ok: {}", x(300), x(300), x(200), x(200))
    );
}

#[test]
fn numbers_and_paths_are_blanked() {
    assert_eq!(all(&[say("see line 42 of src/main.rs now")]), "agent: see line n of / now");
}

#[test]
fn api_error_and_limit_lines() {
    let quota = json!({"status": "rejected", "rateLimitType": "five_hour", "resetsAt": at_secs() + 3600});
    let text = all(&[
        api_error("rate_limit", "You have hit your limit", quota),
        json!({"type": "system", "subtype": "api_error", "timestamp": AT, "error": {"formatted": "no connection"}}),
        json!({"timestamp": AT, "type": "system",
               "rate_limit_info": {"status": "rejected", "rateLimitType": "weekly", "resetsAt": at_secs() + 90}}),
        json!({"timestamp": AT, "type": "system",
               "rate_limit_info": {"status": "allowed", "rateLimitType": "weekly", "resetsAt": at_secs() + 90}}),
    ]);
    assert_eq!(
        text,
        "api error: You have hit your limit\nlimit: five_hour, resets in 60 min\napi error: no connection\n\
         limit: weekly, resets in 2 min"
    );
}

#[test]
fn codex_lines_one_per_step() {
    let count = |used: f64| {
        codex(json!({"type": "token_count",
                     "rate_limits": {"primary": {"used_percent": used, "resets_at": at_secs() + 600}}}))
    };
    let text = all(&[
        json!({"type": "session_meta", "timestamp": AT, "payload": {"cwd": "/w"}}),
        codex_says("developer", "rules"),
        codex_says("user", "<environment_context>x"),
        codex(json!({"type": "task_started"})),
        codex_says("user", "run the tests"),
        codex_says("assistant", "running"),
        codex(json!({"type": "function_call", "name": "exec_command", "call_id": "c1",
                     "arguments": "{\"cmd\": \"cargo test\"}"})),
        codex(json!({"type": "function_call_output", "call_id": "c1",
                     "output": "boom\nProcess exited with code 1"})),
        codex(json!({"type": "custom_tool_call", "name": "exec", "call_id": "c2", "input": "ls\n  -la"})),
        codex(json!({"type": "custom_tool_call_output", "call_id": "c2",
                     "output": [{"type": "input_text", "text": "done"}]})),
        count(40.0),
        count(100.0),
        codex(json!({"type": "agent_message", "content": [{"type": "input_text", "text": "carry on"}]})),
        codex(json!({"type": "error", "message": "stream broke"})),
        json!({"type": "compacted", "timestamp": AT, "payload": {}}),
        codex(json!({"type": "function_call", "name": "request_user_input", "call_id": "c3",
                     "arguments": "{\"questions\": [{\"question\": \"Proceed?\"}]}"})),
    ]);
    assert_eq!(
        text.lines().collect::<Vec<_>>(),
        vec![
            "person: run the tests",
            "agent: running",
            "call exec_command: cargo test",
            "result exec_command error: boom Process exited with code n",
            "call exec: ls -la",
            "result exec ok: done",
            "limit: primary, resets in 10 min",
            "team: carry on",
            "api error: stream broke",
            "compact",
            "pending call request_user_input: Proceed?",
        ]
    );
}

#[test]
fn a_full_codex_window_with_credits_left_shows_no_limit() {
    let count = |credits: Value| {
        codex(json!({"type": "token_count", "rate_limits": {
            "primary": {"used_percent": 100.0, "resets_at": at_secs() + 600}, "credits": credits}}))
    };
    assert_eq!(all(&[count(json!({"has_credits": true}))]), "");
    assert_eq!(all(&[count(json!({"has_credits": false}))]), "limit: primary, resets in 10 min");
}

#[test]
fn a_turns_end_has_a_line_once_per_message() {
    // without it, a finished turn ends on the agent's last message, as a turn in progress does
    let mut end = say("done");
    end["message"]["stop_reason"] = json!("end_turn");
    end["message"]["id"] = json!("m1");
    assert_eq!(all(&[user(json!("go")), end.clone(), end]), "person: go\nagent: done\nagent: done\nturn ends");
    let codex_end = [
        codex(json!({"type": "task_started"})),
        codex_says("assistant", "done"),
        codex(json!({"type": "task_complete"})),
    ];
    assert_eq!(all(&codex_end), "agent: done\nturn ends");
}

#[test]
fn a_subagents_prompts_come_from_the_team() {
    let mut first = user(json!("do the part"));
    first["isSidechain"] = json!(true);
    assert_eq!(all(&[first]), "team: do the part");
    let meta = json!({"type": "session_meta", "timestamp": AT,
                      "payload": {"source": {"subagent": {"other": "memory"}}}});
    assert_eq!(all(&[meta, codex_says("user", "do the part")]), "team: do the part");
}

#[test]
fn meta_summary_and_repeated_rows_add_no_line() {
    let mut meta = user(json!("caveat"));
    meta["isMeta"] = json!(true);
    let mut summary = user(json!("This session is being continued"));
    summary["isCompactSummary"] = json!(true);
    let mut once = say("hello");
    once["uuid"] = json!("u1");
    assert_eq!(all(&[meta, summary, once.clone(), once]), "agent: hello");
}

#[test]
fn the_cut_keeps_the_newest_whole_lines_within_8000_bytes() {
    let many: Vec<Value> = (0..100).map(|i| say(&format!("{} é{}", "word ".repeat(40), "!".repeat(i)))).collect();
    let r = rows(&many);
    let text = window(&r, 99);
    assert!(text.len() <= WINDOW_BYTES, "{}", text.len());
    assert!(text.ends_with(&"!".repeat(99)));
    assert!(text.lines().all(|l| l.starts_with("agent: word")));
    // one more line would not have fitted
    let kept = text.lines().count();
    assert!(text.len() + window(&r[99 - kept..100 - kept], 0).len() + 1 > WINDOW_BYTES);
}

#[test]
fn the_same_rows_give_the_same_text_and_later_rows_change_nothing() {
    let r = rows(&[
        user(json!("go")),
        call("t1", "Bash", json!({"command": "ls"})),
        say("meanwhile"),
        result("t1", false, json!("out")),
        say("done"),
    ]);
    for upto in 0..r.len() {
        assert_eq!(window(&r, upto), window(&r, upto));
        assert_eq!(window(&r, upto), window(&r[..=upto], upto));
        assert_eq!(window(&r, upto), text(&steps(&r), upto));
    }
}

#[test]
fn every_secret_form_is_replaced() {
    let aws = concat!("AKIA", "IOSFODNN7EXAMPLE");
    for (secret, input) in [
        ("abcdef", "key sk-ant-api03-abcdefabcdef here".to_string()),
        ("abcdef", "key sk-abcdefabcdef here".to_string()),
        ("abcdef", r"printed\nsk-abcdefabcdef".to_string()),
        ("abcdef", "ghp_abcdefabcdef".to_string()),
        ("abcdef", "gho_abcdefabcdef".to_string()),
        ("abcdef", "github_pat_11abcdef_abcdef".to_string()),
        ("abcdef", "xoxb-1111-abcdef".to_string()),
        ("abcdef", "xoxp-1111-abcdef".to_string()),
        ("IOSFODNN", format!("id {aws}.")),
        ("abcdef", "Authorization: Bearer abcdef.abcdef-abcdef".to_string()),
        ("abcdef", "-----BEGIN RSA PRIVATE KEY-----\nabcdef\nabcdef\n-----END RSA PRIVATE KEY-----".to_string()),
        ("abcdef", "-----BEGIN PRIVATE KEY-----\nabcdef cut off".to_string()),
        ("abcdef", "API_KEY=abcdef make".to_string()),
        ("abcdef", "export db_password='abc abcdef'".to_string()),
        ("abcdef", "PGPASSWD=abcdef psql".to_string()),
        ("abcdef", r#"client_secret = "abcdef""#.to_string()),
        ("abcdef", r#"{"access_token": "abcdef\"abcdef", "n": 1}"#.to_string()),
        ("abcdef", r#"curl -d "{\"password\": \"abcdef\", \"n\": 1}""#.to_string()),
        ("abcdef", "{'api_key': 'abcdef'}".to_string()),
        ("abcdef", r#"{"tokens": ["abcdef", "abcdef"]}"#.to_string()),
        ("abcdef", "db:\n  password: abcdef99\n  port: 5".to_string()),
        ("abcdef", r#"curl -H "X-Api-Key: abcdef99" host"#.to_string()),
        ("abcdef", "const c = { authToken: 'abcdefabcdef' };".to_string()),
        ("abcdef", r#"password: "abcdef99" # db"#.to_string()),
        ("abcdef", "postgres://admin:abcdef@db.local/app".to_string()),
        ("abcdef", concat!("sk_", "live_abcdefabcdef").to_string()),
        ("abcdef", concat!("AI", "zaabcdefabcdefabcdefabcdef").to_string()),
        ("abcdef", concat!("gl", "pat-abcdefabcdef").to_string()),
        ("abcdef", concat!("np", "m_abcdefabcdefabcdefabcdef").to_string()),
    ] {
        let out = scrub_secrets(&input);
        assert!(out.contains("<secret>"), "{input} -> {out}");
        assert!(!out.contains(secret), "{input} -> {out}");
    }
    for plain in [
        "a task-list and risk-free work",
        "the key is in the drawer",
        r#"{"tokens": 5}"#,
        "token count",
        "    token: String,",
        "the primary key: the user id",
        "open http://localhost:3000/a@b",
        "npm_config_registry",
    ] {
        assert_eq!(scrub_secrets(plain), plain);
    }
}

#[test]
fn each_new_token_form_is_replaced() {
    let jwt = concat!("ey", "Jabcdefghij.abcdefghij.abcdefghij");
    for input in [
        format!("{}{}", "hf", "_abcdefghijabcdefghijabcdefghijab"),
        jwt.to_string(),
        format!("{}{}", "ts", "key-auth-abcdefghij"),
        format!("{}{}", "xa", "i-abcdefghijabcdefghijab"),
    ] {
        for text in [format!("export X={input} ok"), format!("a\\n{input}"), input.clone()] {
            let out = scrub_secrets(&text);
            assert!(out.contains("<secret>") && !out.contains("abcdefghij"), "{text} -> {out}");
        }
    }
}

#[test]
fn a_token_after_encoded_text_is_replaced() {
    let hf = format!("{}{}", "hf", "_abcdefghijabcdefghijabcdefghijab");
    let jwt = concat!("ey", "Jabcdefghij.abcdefghij.abcdefghij");
    let ts = format!("{}{}", "ts", "key-auth-abcdefghij");
    let xai = format!("{}{}", "xa", "i-abcdefghijabcdefghijab");
    let sk = format!("{}{}", "sk", "-proj-abcdefghij");
    for text in [
        format!("key%3D{sk}"),
        format!("key%253D{sk}"),
        format!("token%253D{hf}"),
        format!("q\\u003d{sk}"),
        format!("token%3D{hf}"),
        format!("a%20{ts}"),
        format!("q\\u003d{xai}"),
        format!("x{jwt}"),
        format!("x%3D{jwt}"),
    ] {
        let out = scrub_secrets(&text);
        assert!(out.contains("<secret>") && !out.contains("abcdefghij"), "{text} -> {out}");
    }
}

#[test]
fn look_alikes_are_kept() {
    for plain in [
        "shf_sizes",
        "eyJ",
        "taskey-1",
        "xai-short",
        "hf_short",
        "mythf_abcdefghijabcdefghijabcdefghijab",
        "task-list-abcdefghij",
    ] {
        assert_eq!(scrub_secrets(plain), plain);
    }
}

#[test]
fn secrets_never_reach_a_window() {
    let key = "-----BEGIN PRIVATE KEY-----\nzzzzqqqq\nwwwwqqqq\n-----END PRIVATE KEY-----";
    let text = all(&[
        user(json!("use sk-abcdefabcdefqqqq")),
        call("t1", "Bash", json!({"command": "cat k"})),
        result("t1", false, json!(key)), // its last two lines are inside the block
        call("t2", "mcp__x__send", json!({"body": "a\nsk-qqqqabcdefab", "api_token": "qqqqabcdef"})),
        say(&format!("{} sk-abcdefabcdefqqqq", "x".repeat(285))), // the cut falls inside the secret
    ]);
    assert!(!text.contains("qqqq") && !text.contains("sk-"), "{text}");
    assert!(text.contains("<secret>"));
}
