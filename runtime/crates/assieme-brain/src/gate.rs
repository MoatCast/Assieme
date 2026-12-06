//! The gate: what `asm hook gate` gets back before each tool call of an agent in an Assieme terminal. In memory only:
//! a handler here never reads or writes a file and never takes `fixes::LOCK`, as every tool call of every agent waits
//! on it (the hook allows the call by itself after `signals::GATE_TIMEOUT`).
//!
//! Pending hints and denies are keyed by the agent's session id, with its terminal as a second check:
//! `panes::matching` maps every terminal in one folder to the same transcript, so a terminal alone can name the
//! wrong agent.
use crate::prelude::*;
use serde_json::json;

#[derive(Debug, Clone, PartialEq)]
pub enum Pending {
    /// Given once, as `additionalContext`.
    Hint { text: String, id: String, terminal: String },
    /// Every call whose command key (`ladder::nudge::command_key`) is in `commands` is denied with `reason` until lifted. In `shadow` the call
    /// runs and the gate only notes that it would have denied it.
    Deny { commands: Vec<String>, reason: String, id: String, terminal: String, shadow: bool },
}

impl Pending {
    fn id(&self) -> &str {
        match self {
            Pending::Hint { id, .. } | Pending::Deny { id, .. } => id,
        }
    }
}

#[derive(Default)]
struct State {
    /// session id -> what waits for its next tool calls
    pending: BTreeMap<String, Vec<Pending>>,
    /// hint ids answered to a hook, not yet confirmed by `gate.delivered`
    answered: BTreeSet<String>,
    delivered: Vec<(String, Timestamp)>,
    /// the same deliveries, for the brain's Activity rows
    to_record: Vec<(String, Timestamp)>,
    /// (id, "deny" | "would_deny", when)
    denials: Vec<(String, &'static str, Timestamp)>,
    /// `ladder.nudges == "today"`: the gate answers null to every call
    off: bool,
    /// session id -> the terminal its gate hook last ran in: an agent here has the gate
    seen: BTreeMap<String, String>,
}

#[derive(Default, Clone)]
pub struct Gate(Arc<Mutex<State>>);

/// The hook output that hands `text` to the agent beside its tool call.
pub fn hint_output(text: &str) -> Value {
    json!({"hookSpecificOutput": {"hookEventName": "PreToolUse", "additionalContext": text}})
}

/// The hook output that refuses the call, with `reason` for the agent.
pub fn deny_output(reason: &str) -> Value {
    json!({"hookSpecificOutput": {"hookEventName": "PreToolUse", "permissionDecision": "deny",
                                  "permissionDecisionReason": reason}})
}

/// Whether `v` is one of the two outputs the gate may print (printing nothing is the third). Codex treats `allow`
/// without `updatedInput`, `ask`, or a deny without a reason as a failed hook; the gate never prints them.
pub fn printable(v: &Value) -> bool {
    let Some(o) = v.as_object().filter(|o| o.len() == 1) else { return false };
    let Some(h) = o.get("hookSpecificOutput").and_then(Value::as_object) else { return false };
    let text = |k: &str| h.get(k).and_then(Value::as_str).is_some_and(|t| !t.trim().is_empty());
    h.get("hookEventName").and_then(Value::as_str) == Some("PreToolUse")
        && ((h.len() == 2 && text("additionalContext"))
            || (h.len() == 3
                && h.get("permissionDecision").and_then(Value::as_str) == Some("deny")
                && text("permissionDecisionReason")))
}

impl Gate {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Adds a hint or a deny for `session`, replacing one with the same id.
    pub fn put(&self, session: &str, p: Pending) {
        let mut st = self.lock();
        let list = st.pending.entry(session.to_string()).or_default();
        list.retain(|x| x.id() != p.id());
        list.push(p);
    }

    /// Removes the hint or deny `id` (a deny lifted by progress, a hint not delivered in time), and ends the wait for
    /// a hint answered but never confirmed. True if it was still pending.
    pub fn remove(&self, session: &str, id: &str) -> bool {
        let mut st = self.lock();
        st.answered.remove(id);
        let Some(list) = st.pending.get_mut(session) else { return false };
        let n = list.len();
        list.retain(|x| x.id() != id);
        let gone = list.len() != n;
        if list.is_empty() {
            st.pending.remove(session);
        }
        gone
    }

    /// Whether a hint `id` is still waiting for its agent's next tool call, or was answered and not yet confirmed.
    pub fn waiting(&self, id: &str) -> bool {
        let st = self.lock();
        st.answered.contains(id)
            || st.pending.values().flatten().any(|p| matches!(p, Pending::Hint { id: i, .. } if i == id))
    }

    /// The terminal of an agent whose gate hook has run, by its session id.
    pub fn terminal_of(&self, session: &str) -> Option<String> {
        self.lock().seen.get(session).cloned()
    }

    pub fn set_off(&self, off: bool) {
        self.lock().off = off;
    }

    /// `gate.ask`: `{"output": hook output | null, "event": "hint" | "deny" | "would_deny" | null, "id"}`. Answers
    /// only when both session and terminal match. A real deny wins over a hint, which wins over a shadow deny.
    pub fn answer(&self, session: &str, terminal: &str, command: Option<&str>, now: Timestamp) -> Value {
        let none = json!({"output": null, "event": null, "id": null});
        let mut st = self.lock();
        if !session.is_empty() && !terminal.is_empty() && st.seen.get(session).is_none_or(|t| t != terminal) {
            st.seen.insert(session.to_string(), terminal.to_string());
        }
        if st.off {
            return none;
        }
        let Some(list) = st.pending.get(session) else { return none };
        let here: Vec<&Pending> = list
            .iter()
            .filter(|p| match p {
                Pending::Hint { terminal: t, .. } | Pending::Deny { terminal: t, .. } => t == terminal,
            })
            .collect();
        let denies = |shadow: bool| {
            here.iter().find_map(|p| match p {
                Pending::Deny { commands, reason, id, shadow: s, .. }
                    if *s == shadow && command.is_some_and(|c| commands.iter().any(|x| x == c)) =>
                {
                    Some((reason.clone(), id.clone()))
                }
                _ => None,
            })
        };
        let (real, shadow) = (denies(false), denies(true));
        let hint = here.iter().find_map(|p| match p {
            Pending::Hint { text, id, .. } => Some((text.clone(), id.clone())),
            Pending::Deny { .. } => None,
        });
        if let Some((reason, id)) = real {
            st.denials.push((id.clone(), "deny", now));
            return json!({"output": deny_output(&reason), "event": "deny", "id": id});
        }
        if let Some((_, id)) = &shadow {
            st.denials.push((id.clone(), "would_deny", now));
        }
        if let Some((text, id)) = hint {
            self_remove(&mut st, session, &id);
            st.answered.insert(id.clone());
            return json!({"output": hint_output(&text), "event": "hint", "id": id});
        }
        match shadow {
            Some((_, id)) => json!({"output": null, "event": "would_deny", "id": id}),
            None => none,
        }
    }

    /// `gate.ask` params: `{session, terminal, command, agent_id}`. A subagent's call carries its parent's session
    /// with an `agent_id`; it is never answered, so a hint waits for the parent agent itself.
    pub fn ask(&self, p: &Value, now: Timestamp) -> Value {
        let text = |k: &str| p[k].as_str().unwrap_or("");
        if !text("agent_id").is_empty() {
            return json!({"output": null, "event": null, "id": null});
        }
        self.answer(text("session"), text("terminal"), p["command"].as_str(), now)
    }

    /// `gate.delivered`: the hook printed the hint `id`. Only a hint answered to a hook counts.
    pub fn confirm(&self, id: &str, now: Timestamp) -> bool {
        let mut st = self.lock();
        let was = st.answered.remove(id);
        if was {
            st.delivered.push((id.to_string(), now));
            st.to_record.push((id.to_string(), now));
        }
        was
    }

    /// Hints delivered since the last call: (id, when). Drained each tick by the ladder's Runner.
    pub fn delivered(&self) -> Vec<(String, Timestamp)> {
        std::mem::take(&mut self.lock().delivered)
    }

    /// Hints delivered since the last call: (id, when). Drained each tick by the brain, for Activity.
    pub fn to_record(&self) -> Vec<(String, Timestamp)> {
        std::mem::take(&mut self.lock().to_record)
    }

    /// Denies and shadow denies answered since the last call: (id, "deny" | "would_deny", when).
    pub fn denials(&self) -> Vec<(String, &'static str, Timestamp)> {
        std::mem::take(&mut self.lock().denials)
    }

    /// `gate.ask` and `gate.delivered`.
    pub fn handlers(this: Gate) -> Handlers {
        let ask = this.clone();
        let ask: crate::server::Handler = Box::new(move |p, _| Ok(ask.ask(&p, crate::status::now_utc())));
        let delivered: crate::server::Handler = Box::new(move |p, _| {
            Ok(json!({"ok": this.confirm(p["id"].as_str().unwrap_or(""), crate::status::now_utc())}))
        });
        vec![("gate.ask", ask), ("gate.delivered", delivered)]
    }
}

fn self_remove(st: &mut State, session: &str, id: &str) {
    if let Some(list) = st.pending.get_mut(session) {
        list.retain(|x| x.id() != id);
        if list.is_empty() {
            st.pending.remove(session);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ladder::nudge::command_key;

    fn t() -> Timestamp {
        "2026-12-06T12:00:00Z".parse().unwrap()
    }

    fn hint(id: &str, terminal: &str) -> Pending {
        Pending::Hint { text: "Assieme: try another way.".into(), id: id.into(), terminal: terminal.into() }
    }

    fn deny(id: &str, shadow: bool) -> Pending {
        Pending::Deny {
            commands: vec!["cargo test".into()],
            reason: "Assieme blocked cargo test.".into(),
            id: id.into(),
            terminal: "w1".into(),
            shadow,
        }
    }

    #[test]
    fn a_hint_is_answered_once_and_counts_as_delivered_only_after_gate_delivered() {
        let g = Gate::default();
        g.put("s1", hint("h1", "w1"));
        let a = g.answer("s1", "w1", Some("ls"), t());
        assert_eq!((a["event"].as_str(), a["id"].as_str()), (Some("hint"), Some("h1")));
        assert!(printable(&a["output"]));
        assert_eq!(g.answer("s1", "w1", Some("ls"), t())["output"], Value::Null, "once");
        assert!(g.delivered().is_empty(), "answered is not delivered");
        assert!(g.confirm("h1", t()));
        assert!(!g.confirm("h1", t()), "counted once");
        assert!(!g.confirm("never-answered", t()));
        assert_eq!(g.delivered(), vec![("h1".to_string(), t())]);
        assert!(g.delivered().is_empty(), "drained");
    }

    #[test]
    fn removing_an_answered_hint_ends_its_wait_for_a_confirmation() {
        let g = Gate::default();
        g.put("s1", hint("h1", "w1"));
        assert_eq!(g.answer("s1", "w1", Some("ls"), t())["event"], "hint");
        assert!(g.waiting("h1"), "answered, not yet confirmed");
        g.remove("s1", "h1"); // the tracker dropped or scored its case
        assert!(!g.waiting("h1"), "never left waiting for good");
        assert!(!g.confirm("h1", t()), "a late confirmation counts for nothing");
    }

    #[test]
    fn a_hint_answers_only_its_session_and_terminal() {
        let g = Gate::default();
        g.put("s1", hint("h1", "w1"));
        assert_eq!(g.answer("s1", "w2", None, t())["output"], Value::Null, "right session, wrong terminal");
        assert_eq!(g.answer("s2", "w1", None, t())["output"], Value::Null, "right terminal, wrong session");
        assert_eq!(g.answer("s1", "w1", None, t())["event"], "hint");
    }

    #[test]
    fn a_deny_matches_only_its_commands() {
        let g = Gate::default();
        g.put("s1", deny("d1", false));
        assert_eq!(g.answer("s1", "w1", Some("cargo build"), t())["output"], Value::Null);
        assert_eq!(g.answer("s1", "w1", None, t())["output"], Value::Null, "a tool with no command");
        for _ in 0..2 {
            let a = g.answer("s1", "w1", Some("cargo test"), t());
            assert_eq!(a["event"], "deny", "every matching call until lifted");
            assert!(printable(&a["output"]));
        }
        assert!(g.remove("s1", "d1"));
        assert_eq!(g.answer("s1", "w1", Some("cargo test"), t())["output"], Value::Null, "lifted");
        assert_eq!(g.denials().len(), 2);
    }

    #[test]
    fn a_shadow_deny_allows_and_reports_would_deny() {
        let g = Gate::default();
        g.put("s1", deny("d1", true));
        let a = g.answer("s1", "w1", Some("cargo test"), t());
        assert_eq!((&a["output"], a["event"].as_str()), (&Value::Null, Some("would_deny")));
        g.put("s1", hint("h1", "w1"));
        let a = g.answer("s1", "w1", Some("cargo test"), t());
        assert_eq!(a["event"], "hint", "the hint is still given beside a shadow deny");
        assert_eq!(g.denials().iter().map(|d| d.1).collect::<Vec<_>>(), ["would_deny", "would_deny"]);
    }

    #[test]
    fn an_unknown_session_gets_null() {
        let g = Gate::default();
        assert_eq!(g.answer("nobody", "w1", Some("ls"), t()), json!({"output": null, "event": null, "id": null}));
    }

    #[test]
    fn the_today_switch_answers_null() {
        let g = Gate::default();
        g.put("s1", hint("h1", "w1"));
        g.set_off(true);
        assert_eq!(g.answer("s1", "w1", None, t())["output"], Value::Null);
        g.set_off(false);
        assert_eq!(g.answer("s1", "w1", None, t())["event"], "hint");
    }

    #[test]
    fn a_subagent_sharing_its_parents_session_is_never_answered() {
        let g = Gate::default();
        g.answer("s1", "w1", None, t());
        g.put("s1", hint("h1", "w1"));
        let sub = json!({"session": "s1", "terminal": "w1", "agent_id": "a7"});
        assert_eq!(g.ask(&sub, t())["event"], Value::Null);
        let main = json!({"session": "s1", "terminal": "w1"});
        assert_eq!(g.ask(&main, t())["event"], "hint", "the hint waits for the parent agent itself");
    }

    #[test]
    fn commands_sharing_their_first_120_characters_are_told_apart() {
        let long = |tail: &str| json!({"tool_name": "Bash", "tool_input": {"command": format!("cat <<'EOF' > notes.md\n{}{tail}\nEOF", "x".repeat(150))}});
        let (a, b) = (crate::hook::gate_command(&long("a")), crate::hook::gate_command(&long("b")));
        assert!(a.is_some() && a != b);
    }

    #[test]
    fn the_command_is_read_from_a_recorded_claude_and_a_recorded_codex_payload() {
        // the shapes Claude Code 2.x and Codex 0.174 send to a PreToolUse hook (code.claude.com hooks reference;
        // codex-rs/hooks/src/events/pre_tool_use.rs)
        let claude = json!({"session_id": "0b9c", "transcript_path": "/x/0b9c.jsonl", "cwd": "/w",
            "permission_mode": "default", "hook_event_name": "PreToolUse", "tool_name": "Bash",
            "tool_input": {"command": "cargo  test -p shop\n", "description": "Run the tests"}, "tool_use_id": "toolu_1"});
        let codex = json!({"session_id": "019a", "turn_id": "t1", "transcript_path": "/x/rollout.jsonl", "cwd": "/w",
            "hook_event_name": "PreToolUse", "model": "gpt-5", "permission_mode": "default", "tool_name": "Bash",
            "tool_input": {"command": "cargo test -p shop"}, "tool_use_id": "call_1"});
        let evidence = command_key("cargo test -p shop");
        for p in [claude, codex] {
            assert_eq!(crate::hook::gate_command(&p).as_deref(), Some(evidence.as_str()), "{p}");
        }
        assert_eq!(crate::hook::gate_command(&json!({"tool_name": "Read", "tool_input": {"file_path": "/a"}})), None);
    }
}
