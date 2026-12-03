//! Hook signals: the fields of a Claude Code or Codex hook that ladder step 1 needs, as one small typed event.
//!
//! Shared by `asm hook`, which builds a `Signal` from the hook's stdin and sends it to the brain over `brain.sock`,
//! and the brain, which keeps the newest ones in memory. Every free-text field is cut to a fixed size, so one signal
//! always fits in `HOOK_PAYLOAD_MAX` however large the hook's payload was.
use crate::prelude::*;
use serde::{Deserialize, Serialize};

/// The most one `signals.add` JSON-RPC line may hold, in bytes.
pub const HOOK_PAYLOAD_MAX: usize = 4 * 1024;
/// The most of `last_assistant_message` kept, in bytes.
pub const HOOK_MESSAGE_MAX: usize = 2 * 1024;
/// The most of every other free-text field kept, in bytes.
pub const HOOK_DETAIL_MAX: usize = 1024;
/// How long `asm hook` may spend handing a signal to the brain before it drops it.
pub const HOOK_SEND_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(5);
/// How many signals the brain keeps in memory.
pub const SIGNALS_KEEP: usize = 1000;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Signal {
    /// Set by the brain on arrival, increasing from 1.
    #[serde(default)]
    pub seq: u64,
    /// Unix ms when the hook ran.
    pub at_ms: u64,
    /// `ASM_TERMINAL_ID`, a core address such as "t3".
    pub terminal: String,
    /// The agent's `session_id`.
    pub session: String,
    pub event: Event,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    SessionStart {},
    /// UserPromptSubmit; the prompt's text is never kept.
    Prompt {},
    Stop {
        last_message: Option<String>,
    },
    /// PermissionRequest.
    Permission {
        tool: String,
    },
    /// Claude Code's PostToolUseFailure.
    ToolFailed {
        tool: String,
        input: String,
        exit_code: Option<i64>,
        error: String,
        interrupt: bool,
    },
    Notification {
        kind: String,
        message: String,
    },
    /// Claude Code's StopFailure.
    StopFailed {
        error: String,
        details: Option<String>,
        last_message: Option<String>,
    },
    /// PreCompact (`done` false) and PostCompact (`done` true).
    Compact {
        trigger: String,
        done: bool,
    },
    /// Codex's PreToolUse.
    ToolStart {
        tool: String,
        input: String,
    },
    /// Codex's PostToolUse. Codex 0.169 sends a shell call's output as a plain string with no exit code, so
    /// `exit_code` is None until Codex adds one.
    ToolDone {
        tool: String,
        input: String,
        response: String,
        exit_code: Option<i64>,
    },
    /// Codex's PostModelRequest.
    ModelRequest {
        status: String,
        error: Option<String>,
        tokens: Option<TokenUsage>,
    },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct TokenUsage {
    pub input_tokens: i64,
    pub cached_input_tokens: i64,
    pub cache_write_input_tokens: i64,
    pub output_tokens: i64,
    pub reasoning_output_tokens: i64,
    pub total_tokens: i64,
}

impl Signal {
    /// The signal for one hook's stdin, or None for an event not listed above or a payload that is not a JSON object.
    pub fn from_hook(stdin: &[u8], terminal: &str, at_ms: u64) -> Option<Signal> {
        let v = serde_json::from_slice::<Value>(stdin).ok().filter(Value::is_object)?;
        // a missing or mistyped field is "" (or None), never a dropped signal
        let opt = |key: &str, max: usize| v.get(key).and_then(Value::as_str).map(|s| cut(s, max));
        let text = |key: &str| opt(key, HOOK_DETAIL_MAX).unwrap_or_default();
        let json = |key: &str| match v.get(key) {
            None | Some(Value::Null) => String::new(),
            Some(Value::String(s)) if key == "tool_response" => cut(s, HOOK_DETAIL_MAX),
            Some(other) => cut(&other.to_string(), HOOK_DETAIL_MAX),
        };
        let event = match v.get("hook_event_name")?.as_str()? {
            "SessionStart" => Event::SessionStart {},
            "UserPromptSubmit" => Event::Prompt {},
            "Stop" => Event::Stop { last_message: opt("last_assistant_message", HOOK_MESSAGE_MAX) },
            "PermissionRequest" => Event::Permission { tool: text("tool_name") },
            "PostToolUseFailure" => {
                let error = text("error");
                let exit_code =
                    error.lines().next().and_then(|l| l.strip_prefix("Exit code ")).and_then(|n| n.trim().parse().ok());
                Event::ToolFailed {
                    tool: text("tool_name"),
                    input: json("tool_input"),
                    exit_code,
                    error,
                    interrupt: v.get("is_interrupt").and_then(Value::as_bool).unwrap_or_default(),
                }
            }
            "Notification" => Event::Notification { kind: text("notification_type"), message: text("message") },
            "StopFailure" => Event::StopFailed {
                error: text("error"),
                details: opt("error_details", HOOK_DETAIL_MAX),
                last_message: opt("last_assistant_message", HOOK_MESSAGE_MAX),
            },
            "PreCompact" => Event::Compact { trigger: text("trigger"), done: false },
            "PostCompact" => Event::Compact { trigger: text("trigger"), done: true },
            "PreToolUse" => Event::ToolStart { tool: text("tool_name"), input: json("tool_input") },
            "PostToolUse" => Event::ToolDone {
                tool: text("tool_name"),
                input: json("tool_input"),
                response: json("tool_response"),
                exit_code: None,
            },
            "PostModelRequest" => Event::ModelRequest {
                status: text("status"),
                error: opt("error", HOOK_DETAIL_MAX),
                tokens: v.get("token_usage").and_then(|t| serde_json::from_value(t.clone()).ok()),
            },
            _ => return None,
        };
        Some(Signal { seq: 0, at_ms, terminal: cut(terminal, HOOK_DETAIL_MAX), session: text("session_id"), event })
    }
}

/// `s` cut to at most `max` bytes, on a character boundary. The bytes are counted as JSON writes them (a quote or a
/// control character takes more than one), so the cut text also fits once it is sent.
pub fn cut(s: &str, max: usize) -> String {
    let mut used = 0;
    for (i, c) in s.char_indices() {
        used += match c {
            '"' | '\\' | '\n' | '\r' | '\t' | '\u{8}' | '\u{c}' => 2,
            c if c < ' ' => 6,
            c => c.len_utf8(),
        };
        if used > max {
            return s[..i].to_string();
        }
    }
    s.to_string()
}

/// The newest `SIGNALS_KEEP` signals, numbered on arrival. Kept in memory only.
#[derive(Default)]
pub struct Signals(Mutex<(u64, std::collections::VecDeque<Signal>)>);

impl Signals {
    /// Stores one signal with the next seq; the oldest goes past SIGNALS_KEEP. Returns its seq.
    pub fn add(&self, mut s: Signal) -> u64 {
        let mut guard = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (next, kept) = &mut *guard;
        *next += 1;
        s.seq = *next;
        if kept.len() == SIGNALS_KEEP {
            kept.pop_front();
        }
        kept.push_back(s);
        *next
    }

    /// Signals with seq > after, oldest first, for one terminal or all.
    pub fn since(&self, after: u64, terminal: Option<&str>) -> Vec<Signal> {
        let guard = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.1.iter().filter(|s| s.seq > after && terminal.is_none_or(|t| s.terminal == t)).cloned().collect()
    }

    /// `signals.add` (from `asm hook`) and `signals.list`.
    pub fn handlers(this: Arc<Signals>) -> Handlers {
        let add = this.clone();
        let add: crate::server::Handler = Box::new(move |p, _| {
            if p.to_string().len() > HOOK_PAYLOAD_MAX {
                return Err(BrainError::new("The signal is too large."));
            }
            let s = serde_json::from_value::<Signal>(p).map_err(|e| BrainError::new(format!("Not a signal: {e}")))?;
            Ok(serde_json::json!({"seq": add.add(s)}))
        });
        let list: crate::server::Handler = Box::new(move |p, _| {
            let since = p["since"].as_u64().unwrap_or(0);
            let signals = this.since(since, p["terminal"].as_str());
            let next = signals.last().map_or(since, |s| s.seq);
            Ok(serde_json::json!({"signals": signals, "next": next}))
        });
        vec![("signals.add", add), ("signals.list", list)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn line(s: &Signal) -> String {
        json!({"jsonrpc": "2.0", "method": "signals.add", "params": s}).to_string()
    }

    fn event(stdin: Value) -> Event {
        Signal::from_hook(stdin.to_string().as_bytes(), "t1", 0).expect("a signal").event
    }

    fn sig(terminal: &str) -> Signal {
        Signal { seq: 0, at_ms: 1, terminal: terminal.into(), session: "s".into(), event: Event::SessionStart {} }
    }

    #[test]
    fn the_store_keeps_the_newest_and_numbers_them() {
        let store = Signals::default();
        for _ in 0..SIGNALS_KEEP + 5 {
            store.add(sig("t1"));
        }
        let last = store.add(sig("t2"));
        assert_eq!(last, SIGNALS_KEEP as u64 + 6);
        let all = store.since(0, None);
        assert_eq!(all.len(), SIGNALS_KEEP);
        assert_eq!(all[0].seq, 7); // 1..=6 dropped
        assert_eq!(store.since(0, Some("t2")).len(), 1);
        assert!(store.since(last, None).is_empty());
    }

    #[test]
    fn add_refuses_an_oversized_or_broken_signal() {
        let handlers = Signals::handlers(Arc::new(Signals::default()));
        let add = &handlers.iter().find(|(n, _)| *n == "signals.add").unwrap().1;
        let call = crate::server::Call { by: By::You };
        let mut big = sig("t1");
        big.event = Event::Stop { last_message: Some("x".repeat(HOOK_PAYLOAD_MAX)) };
        assert!(add(serde_json::to_value(&big).unwrap(), &call).is_err());
        assert!(add(json!({"x": 1}), &call).is_err());
        assert_eq!(add(serde_json::to_value(sig("t1")).unwrap(), &call).unwrap(), json!({"seq": 1}));
    }

    #[test]
    fn claude_tool_failure_keeps_the_exit_code() {
        let s = Signal::from_hook(
            br#"{"session_id":"s1","hook_event_name":"PostToolUseFailure","tool_name":"Bash",
        "tool_input":{"command":"npm test"},"error":"Exit code 1\nError: Cannot find module 'express'","is_interrupt":false}"#,
            "t3",
            7,
        )
        .unwrap();
        assert_eq!((s.terminal.as_str(), s.session.as_str(), s.at_ms, s.seq), ("t3", "s1", 7, 0));
        assert_eq!(
            s.event,
            Event::ToolFailed {
                tool: "Bash".into(),
                input: r#"{"command":"npm test"}"#.into(),
                exit_code: Some(1),
                error: "Exit code 1\nError: Cannot find module 'express'".into(),
                interrupt: false
            }
        );
    }

    #[test]
    fn each_new_event_is_typed() {
        let rows = [
            (
                json!({"hook_event_name": "Notification", "notification_type": "idle_prompt", "message": "waiting"}),
                Event::Notification { kind: "idle_prompt".into(), message: "waiting".into() },
            ),
            (
                json!({"hook_event_name": "StopFailure", "error": "rate_limit"}),
                Event::StopFailed { error: "rate_limit".into(), details: None, last_message: None },
            ),
            (
                json!({"hook_event_name": "PreCompact", "trigger": "auto"}),
                Event::Compact { trigger: "auto".into(), done: false },
            ),
            (
                json!({"hook_event_name": "PostCompact", "trigger": "auto"}),
                Event::Compact { trigger: "auto".into(), done: true },
            ),
            (
                json!({"hook_event_name": "Stop", "last_assistant_message": "Done."}),
                Event::Stop { last_message: Some("Done.".into()) },
            ),
            (
                json!({"hook_event_name": "PermissionRequest", "tool_name": "Bash"}),
                Event::Permission { tool: "Bash".into() },
            ),
            (json!({"hook_event_name": "SessionStart"}), Event::SessionStart {}),
            (json!({"hook_event_name": "UserPromptSubmit", "prompt": "secret"}), Event::Prompt {}),
            (
                json!({"hook_event_name": "PreToolUse", "tool_name": "shell", "tool_input": {"command": ["ls"]}}),
                Event::ToolStart { tool: "shell".into(), input: r#"{"command":["ls"]}"#.into() },
            ),
            (
                json!({"hook_event_name": "PostToolUse", "tool_name": "shell", "tool_input": {"command": ["ls"]},
                    "tool_response": "ok"}),
                Event::ToolDone {
                    tool: "shell".into(),
                    input: r#"{"command":["ls"]}"#.into(),
                    response: "ok".into(),
                    exit_code: None,
                },
            ),
            (
                json!({"hook_event_name": "PostModelRequest", "status": "failed", "error": "429",
                    "token_usage": {"input_tokens": 10, "total_tokens": 12}}),
                Event::ModelRequest {
                    status: "failed".into(),
                    error: Some("429".into()),
                    tokens: Some(TokenUsage { input_tokens: 10, total_tokens: 12, ..Default::default() }),
                },
            ),
        ];
        for (stdin, expected) in rows {
            assert_eq!(event(stdin.clone()), expected, "{stdin}");
        }
        let prompt =
            Signal::from_hook(br#"{"hook_event_name":"UserPromptSubmit","prompt":"secret"}"#, "t1", 0).unwrap();
        assert!(!serde_json::to_string(&prompt).unwrap().contains("secret"));
    }

    #[test]
    fn unknown_or_broken_payloads_give_no_signal() {
        // the last four are other agent kinds' own events (see "Other agent kinds")
        for stdin in [
            "",
            "not json",
            "[]",
            r#"{"hook_event_name":"SubagentStop"}"#,
            r#"{}"#,
            r#"{"hook_event_name":"BeforeAgent"}"#,
            r#"{"hook_event_name":"AfterAgent"}"#,
            r#"{"hook_event_name":"beforeSubmitPrompt"}"#,
            r#"{"hook_event_name":"PreInvocation"}"#,
        ] {
            assert_eq!(Signal::from_hook(stdin.as_bytes(), "t1", 0), None, "{stdin}");
        }
        let s = Signal::from_hook(br#"{"hook_event_name":"PermissionRequest","tool_name":5}"#, "t1", 0).unwrap();
        assert_eq!(s.event, Event::Permission { tool: "".into() });
        // a tool failure with no error text is still a signal
        let s = Signal::from_hook(br#"{"hook_event_name":"PostToolUseFailure"}"#, "t1", 0).unwrap();
        assert!(matches!(s.event, Event::ToolFailed { exit_code: None, .. }));
    }

    #[test]
    fn cuts_on_a_character_boundary() {
        assert_eq!(cut("aé", 2), "a"); // 'é' is 2 bytes and would straddle the limit
        assert_eq!(cut("abc", 3), "abc");
    }

    #[test]
    fn a_huge_tool_response_fits_the_limit() {
        let mb = "x".repeat(1 << 20);
        let quoted = "\"\x1b".repeat(1 << 19); // text that grows when written as JSON
        let texts = |s: &Signal| -> Vec<(usize, usize)> {
            match &s.event {
                Event::ToolDone { tool, input, response, .. } => {
                    vec![
                        (tool.len(), HOOK_DETAIL_MAX),
                        (input.len(), HOOK_DETAIL_MAX),
                        (response.len(), HOOK_DETAIL_MAX),
                    ]
                }
                Event::StopFailed { error, details, last_message } => vec![
                    (error.len(), HOOK_DETAIL_MAX),
                    (details.as_deref().unwrap_or_default().len(), HOOK_DETAIL_MAX),
                    (last_message.as_deref().unwrap_or_default().len(), HOOK_MESSAGE_MAX),
                ],
                other => panic!("{other:?}"),
            }
        };
        for big in [&mb, &quoted] {
            for stdin in [
                json!({"session_id": "s", "hook_event_name": "PostToolUse", "tool_name": "shell",
                    "tool_input": {"command": big}, "tool_response": big}),
                json!({"session_id": "s", "hook_event_name": "StopFailure", "error": "server_error",
                    "error_details": big, "last_assistant_message": big}),
            ] {
                let s = Signal::from_hook(stdin.to_string().as_bytes(), "t1", 0).unwrap();
                assert!(line(&s).len() <= HOOK_PAYLOAD_MAX, "{}", line(&s).len());
                for (len, max) in texts(&s) {
                    assert!(len <= max, "{len} > {max}");
                }
            }
        }
    }

    #[test]
    fn a_signal_reads_back_as_written() {
        let s = Signal {
            seq: 4,
            at_ms: 9,
            terminal: "t1".into(),
            session: "s1".into(),
            event: Event::ToolFailed {
                tool: "Bash".into(),
                input: "{}".into(),
                exit_code: Some(2),
                error: "Exit code 2".into(),
                interrupt: true,
            },
        };
        let text = serde_json::to_string(&s).unwrap();
        assert!(text.contains(r#""event":{"type":"tool_failed","#), "{text}");
        assert_eq!(serde_json::from_str::<Signal>(&text).unwrap(), s);
    }
}
