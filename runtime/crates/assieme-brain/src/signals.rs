//! Hook signals: the fields of a Claude Code or Codex hook that ladder step 1 needs, as one small typed event.
//!
//! Shared by `asm hook`, which builds a `Signal` from the hook's stdin and sends it to the brain over `brain.sock`,
//! and the brain, which keeps the newest ones in memory and every one in `signals.jsonl`. Every free-text field is cut to a fixed size, so one signal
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
/// The whole of `asm hook gate`, from start to exit: past it the tool call runs as if the brain had said nothing.
pub const GATE_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(200);
/// How many signals the brain keeps in memory.
pub const SIGNALS_KEEP: usize = 1000;
/// Past this size the brain's signal file starts again, the full one kept as `signals.1.jsonl`.
pub const SIGNALS_FILE_MAX: u64 = 50 * 1024 * 1024;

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

/// The newest `SIGNALS_KEEP` signals, numbered on arrival, in memory; and every signal in a file when it has one
/// (file, size cap).
#[derive(Default)]
pub struct Signals(Mutex<(u64, std::collections::VecDeque<Signal>)>, Option<(PathBuf, u64)>);

/// The brain's signal file, `signals.jsonl` in its state folder, beside `shadow.jsonl`.
pub fn file_path() -> PathBuf {
    crate::quiet::state_dir().join("signals.jsonl")
}

/// The signal files in `dir` that exist, oldest first: the ladder export reads them.
pub fn files(dir: &Path) -> Vec<PathBuf> {
    ["signals.1.jsonl", "signals.jsonl"].iter().map(|n| dir.join(n)).filter(|p| p.is_file()).collect()
}

/// Appends one signal as a JSON line, starting a new file past `max` bytes. Never fatal: a hook's signal is worth
/// less than its reply.
fn keep(s: &Signal, file: &Path, max: u64) -> Option<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let line = format!("{}\n", serde_json::to_string(s).ok()?);
    std::fs::create_dir_all(file.parent()?).ok()?;
    if std::fs::metadata(file).is_ok_and(|m| m.len() + line.len() as u64 > max) {
        std::fs::rename(file, file.with_extension("1.jsonl")).ok()?;
    }
    // the owner's commands and messages are in it: readable by the owner alone
    let mut f = std::fs::OpenOptions::new().append(true).create(true).mode(0o600).open(file).ok()?;
    std::io::Write::write_all(&mut f, line.as_bytes()).ok()
}

impl Signals {
    /// A store that also keeps every signal in `file`.
    pub fn on_disk(file: PathBuf, max: u64) -> Signals {
        Signals(Mutex::default(), Some((file, max)))
    }

    /// Stores one signal with the next seq; the oldest goes past SIGNALS_KEEP. Returns its seq.
    pub fn add(&self, mut s: Signal) -> u64 {
        if s.event == (Event::Prompt {}) {
            crate::comeback::prompted(&s.terminal, &s.session, s.at_ms); // its own file lock: never under this one
        }
        let mut guard = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (next, kept) = &mut *guard;
        *next += 1;
        s.seq = *next;
        if let Some((file, max)) = &self.1 {
            let _ = keep(&s, file, *max); // under the lock: lines in seq order, one rotation at a time
        }
        if kept.len() == SIGNALS_KEEP {
            kept.pop_front();
        }
        kept.push_back(s);
        *next
    }

    /// Settings › Privacy, "Delete logs…": the signal files alone, under the lock `add` writes with. The signals in
    /// memory stay: the agents' live states are read from them.
    pub fn clear(&self) -> Result<(), BrainError> {
        let _writing = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(dir) = self.1.as_ref().and_then(|(file, _)| file.parent()) else { return Ok(()) };
        for file in files(dir) {
            std::fs::remove_file(file)
                .map_err(|e| BrainError::new(format!("The agent logs couldn’t be deleted: {e}")))?;
        }
        Ok(())
    }

    /// Signals with seq > after, oldest first, for one terminal or all.
    pub fn since(&self, after: u64, terminal: Option<&str>) -> Vec<Signal> {
        let guard = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.1.iter().filter(|s| s.seq > after && terminal.is_none_or(|t| s.terminal == t)).cloned().collect()
    }

    /// `signals.add` (from `asm hook`), `signals.list` and `logs.clear`.
    pub fn handlers(this: Arc<Signals>) -> Handlers {
        let table: [(&'static str, crate::server::Method<Signals>); 3] = [
            ("signals.add", |me, p| {
                if p.to_string().len() > HOOK_PAYLOAD_MAX {
                    return Err(BrainError::new("The signal is too large."));
                }
                if p["usage"].is_object() {
                    crate::limits::note_claude(&p["usage"], Timestamp::now()); // `asm hook usage`: kept apart, no signal
                    crate::status::note_memory(&p["memory"]);
                    return Ok(serde_json::json!({"ok": true}));
                }
                let s = serde_json::from_value::<Signal>(p.clone())
                    .map_err(|e| BrainError::new(format!("Not a signal: {e}")))?;
                Ok(serde_json::json!({"seq": me.add(s)}))
            }),
            ("logs.clear", |me, _| me.clear().map(|()| serde_json::json!({"ok": true}))),
            ("signals.list", |me, p| {
                let since = p["since"].as_u64().unwrap_or(0);
                let signals = me.since(since, p["terminal"].as_str());
                let next = signals.last().map_or(since, |s| s.seq);
                Ok(serde_json::json!({"signals": signals, "next": next}))
            }),
        ];
        crate::server::on_all(&this, table)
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

    fn kept(file: &Path) -> Vec<Signal> {
        std::fs::read_to_string(file).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect()
    }

    #[test]
    fn every_signal_added_is_also_kept_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("state/signals.jsonl");
        let store = Signals::on_disk(file.clone(), SIGNALS_FILE_MAX);
        store.add(sig("t1"));
        store.add(sig("t2"));
        let lines = kept(&file);
        assert_eq!(lines.iter().map(|s| (s.seq, s.terminal.as_str())).collect::<Vec<_>>(), [(1, "t1"), (2, "t2")]);
        let mode = std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&file).unwrap().permissions());
        assert_eq!(mode & 0o777, 0o600);
        assert_eq!(files(dir.path().join("state").as_path()), vec![file]);
    }

    #[test]
    fn past_the_cap_the_file_rotates_once() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("signals.jsonl");
        let one = serde_json::to_string(&sig("t1")).unwrap().len() as u64 + 1;
        let store = Signals::on_disk(file.clone(), 2 * one + 2); // two lines fit, a third does not
        for t in ["t1", "t2", "t3", "t4", "t5"] {
            store.add(sig(t));
        }
        let older = dir.path().join("signals.1.jsonl");
        let terminals = |f: &Path| kept(f).into_iter().map(|s| s.terminal).collect::<Vec<_>>();
        assert_eq!(terminals(&older), ["t3", "t4"]); // the first rotation's file was replaced
        assert_eq!(terminals(&file), ["t5"]);
        assert_eq!(files(dir.path()), vec![older, file]); // oldest first
    }

    #[test]
    fn clearing_logs_keeps_every_other_file() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        let store = Arc::new(Signals::on_disk(at("signals.jsonl"), SIGNALS_FILE_MAX));
        store.add(sig("t1"));
        std::fs::write(at("signals.1.jsonl"), "{}\n").unwrap();
        std::fs::write(at("shadow.jsonl"), b"{\"row\": 1}\n\xff").unwrap();
        // it waits for the signal being written, so none goes to a file that is already deleted
        let writing = store.0.lock().unwrap();
        let clearing = std::thread::spawn({
            let store = store.clone();
            move || store.clear()
        });
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert_eq!(files(dir.path()).len(), 2);
        drop(writing);
        clearing.join().unwrap().unwrap();
        assert!(files(dir.path()).is_empty());
        assert_eq!(std::fs::read(at("shadow.jsonl")).unwrap(), b"{\"row\": 1}\n\xff");
        // added while it clears: each signal is in the new file, or was deleted with the ones before it
        let adding = std::thread::spawn({
            let store = store.clone();
            move || {
                for _ in 0..500 {
                    store.add(sig("t2"));
                }
            }
        });
        store.clear().unwrap();
        adding.join().unwrap();
        let last = store.add(sig("t3"));
        let seqs: Vec<u64> = kept(&at("signals.jsonl")).iter().map(|s| s.seq).collect();
        assert_eq!(seqs, (seqs[0]..=last).collect::<Vec<_>>());
        Signals::default().clear().unwrap(); // no file: nothing to delete
    }

    #[test]
    fn a_log_that_cannot_be_deleted_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let store = Signals::on_disk(dir.path().join("signals.jsonl"), SIGNALS_FILE_MAX);
        store.add(sig("t1"));
        let mode = |m| {
            let m = std::os::unix::fs::PermissionsExt::from_mode(m);
            std::fs::set_permissions(dir.path(), m).unwrap();
        };
        mode(0o500);
        let said = store.clear();
        mode(0o700);
        assert!(said.unwrap_err().message.starts_with("The agent logs couldn’t be deleted: "));
    }

    #[test]
    fn a_file_it_cannot_write_never_stops_add() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("not-a-folder"), "").unwrap();
        let store = Signals::on_disk(dir.path().join("not-a-folder/signals.jsonl"), SIGNALS_FILE_MAX);
        assert_eq!((store.add(sig("t1")), store.add(sig("t2"))), (1, 2));
        assert_eq!(store.since(0, None).len(), 2);
        assert!(files(dir.path()).is_empty());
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
