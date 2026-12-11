//! Helpers the ladder's tests share.
use jiff::Timestamp;
use serde_json::{Map, Value};

/// `t` seconds after 1970.
pub fn at(t: i64) -> Timestamp {
    Timestamp::from_second(t).unwrap()
}

/// Each value as the JSON object it is.
pub fn rows(values: &[Value]) -> Vec<Map<String, Value>> {
    values.iter().map(|v| v.as_object().unwrap().clone()).collect()
}

/// Transcript rows as Claude Code and Codex write them, in the folder `/w`.
pub mod transcript {
    use jiff::Timestamp;
    use serde_json::{Value, json};

    /// 2026-11-25T10:00:00Z, and `s` seconds after it.
    pub fn at(s: i64) -> String {
        Timestamp::from_second(1_795_600_800 + s).unwrap().to_string()
    }
    pub fn user(s: i64, content: Value) -> Value {
        json!({"type": "user", "timestamp": at(s), "cwd": "/w", "version": "2.1.0", "message": {"content": content}})
    }
    pub fn say(s: i64, text: &str) -> Value {
        json!({"type": "assistant", "timestamp": at(s), "cwd": "/w", "version": "2.1.0",
               "message": {"id": format!("m{s}"), "content": [{"type": "text", "text": text}], "stop_reason": null}})
    }
    pub fn done(s: i64, text: &str) -> Value {
        let mut row = say(s, text);
        row["message"]["stop_reason"] = json!("end_turn");
        row
    }
    pub fn call(s: i64, id: &str, name: &str, input: Value) -> Value {
        json!({"type": "assistant", "timestamp": at(s), "cwd": "/w",
               "message": {"content": [{"type": "tool_use", "id": id, "name": name, "input": input}]}})
    }
    pub fn bash(s: i64, id: &str) -> Value {
        call(s, id, "Bash", json!({"command": format!("make {id}")}))
    }
    pub fn result(s: i64, id: &str, error: bool, out: &str) -> Value {
        user(s, json!([{"type": "tool_result", "tool_use_id": id, "is_error": error, "content": out}]))
    }
    pub fn api_error(s: i64, error: &str) -> Value {
        json!({"type": "assistant", "timestamp": at(s), "isApiErrorMessage": true, "error": error,
               "message": {"content": [{"type": "text", "text": format!("API Error at {error}")}],
                           "stop_reason": "stop_sequence"}})
    }
    pub fn codex(s: i64, payload: Value) -> Value {
        let kind = match payload["type"].as_str() {
            Some("token_count" | "task_started" | "task_complete" | "error" | "turn_aborted") => "event_msg",
            _ => "response_item",
        };
        json!({"type": kind, "timestamp": at(s), "payload": payload})
    }
    pub fn meta(source: Value, originator: &str, cwd: &str) -> Value {
        json!({"type": "session_meta", "timestamp": at(0),
               "payload": {"cwd": cwd, "cli_version": "0.169.0", "source": source, "originator": originator}})
    }
    pub fn codex_says(s: i64, role: &str, text: &str) -> Value {
        codex(s, json!({"type": "message", "role": role, "content": [{"type": "input_text", "text": text}]}))
    }
    pub fn exec(s: i64, id: &str) -> Value {
        codex(
            s,
            json!({"type": "function_call", "name": "exec_command", "call_id": id,
                        "arguments": format!("{{\"cmd\": \"make {id}\"}}")}),
        )
    }
    pub fn output(s: i64, id: &str, out: &str) -> Value {
        codex(s, json!({"type": "function_call_output", "call_id": id, "output": out}))
    }
}
