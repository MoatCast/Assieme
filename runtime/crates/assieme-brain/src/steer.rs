//! The one check before free text, an interrupt or a fix reaches an agent: never wake an agent paused at its daily
//! limit, and never type into a prompt, where the Enter that ends a message could accept the highlighted choice.
use crate::runtime::Runtime;
use crate::server::BrainError;

pub fn check(team: &str, role: &str, address: &str, rt: &Runtime) -> Result<(), BrainError> {
    if crate::budget::is_paused(team, role) {
        return Err(BrainError::new(format!(
            "{role} is paused at its daily limit. Raise the limit first (budget.allow_more)."
        )));
    }
    if crate::prompts::prompt_on_screen(&rt.read(address, 0)?) {
        return Err(BrainError::new(format!(
            "{role} is showing a prompt, and this text could answer it. Answer the prompt first, here or in its terminal."
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::mcptools::tests::crew;
    use crate::quiet;
    use crate::review::Review;
    use crate::tasks::Board;
    use crate::testkit::ENV;
    use crate::util::lock;
    use serde_json::{Value, json};
    use std::sync::Arc;

    const LIMIT: &str = "b is paused at its daily limit. Raise the limit first (budget.allow_more).";
    const PROMPT: &str =
        "b is showing a prompt, and this text could answer it. Answer the prompt first, here or in its terminal.";

    fn row(state: &str) -> Value {
        json!({"address": "t2", "state": "live", "created_ms": 1, "status": {"state": state},
            "labels": {"assieme.team": "crew", "assieme.role": "b", "assieme.briefed": "1"}, "argv": ["claude"]})
    }

    fn empty_box() -> String {
        let rule = "─".repeat(100);
        format!("⏺ Done.\n\n{rule}\n❯ \n{rule}\n  ? for shortcuts\n")
    }

    fn codex_permission() -> String {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/permission_screens.json");
        let all: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let one = all.into_iter().find(|r| r["cli"] == "codex" && r["what"] == "a one-line command").unwrap();
        one["screen"].as_str().unwrap().to_string()
    }

    fn pause_at_limit() {
        let rec = json!({"crew": {"paused": {"*": {"at": "2026-12-17T10:00:00Z",
            "roles": {"b": {"address": "t2", "stopped": true, "notes": []}}}}}});
        quiet::write_json(&quiet::path(&["budgets.json"]), &rec).unwrap();
    }

    fn board(tools: &crate::mcptools::Tools) -> Board {
        let reviews = Arc::new(Review::new(tools.rt.clone(), tools.teams.clone()));
        Board { brain: tools.brain.clone(), reviews, me: Box::new(|_| None), rt: tools.rt.clone() }
    }

    #[test]
    fn a_hint_does_not_wake_an_agent_at_its_limit() {
        let _env = lock(&ENV);
        let (tools, core, _tmp) = crew(row("idle"), &empty_box(), &[]);
        pause_at_limit();
        let got = tools.brain.hint("crew", "b", "Carry on with the tests.").unwrap_err();
        assert_eq!(got.message, LIMIT);
        assert!(core.calls("terminal.send").is_empty());
    }

    #[test]
    fn held_notes_wait_for_the_limit() {
        let _env = lock(&ENV);
        let (tools, core, _tmp) = crew(row("idle"), &empty_box(), &[]);
        pause_at_limit();
        let got = tools.brain.send_held("crew", "b").unwrap_err();
        assert_eq!(got.message, LIMIT);
        assert!(core.calls("terminal.send").is_empty());
    }

    #[test]
    fn a_hint_never_answers_a_prompt() {
        let _env = lock(&ENV);
        let (tools, core, _tmp) = crew(row("working"), &codex_permission(), &[]);
        let fixes = json!({"paused": {"crew/b": {"address": "t2", "notes": []}}});
        quiet::write_json(&quiet::path(&["fixes.json"]), &fixes).unwrap();
        let got = tools.brain.hint("crew", "b", "Carry on with the tests.").unwrap_err();
        assert_eq!(got.message, PROMPT);
        assert!(core.calls("terminal.send").is_empty());
        assert!(crate::fixes::is_paused("crew", "b"), "a refused hint leaves the pause after a fix as it was");
    }

    #[test]
    fn a_card_for_a_paused_agent_is_told_later() {
        let _env = lock(&ENV);
        let (tools, core, _tmp) = crew(row("idle"), &empty_box(), &[]);
        pause_at_limit();
        let got = board(&tools).add("crew", "Write the parser", Some("b"), "").unwrap();
        assert_eq!(got["told"], false, "{got}");
        assert!(core.calls("terminal.send").is_empty());
        let rec = quiet::read_json(&quiet::path(&["budgets.json"]), json!({}));
        let notes = &rec["crew"]["paused"]["*"]["roles"]["b"]["notes"];
        assert_eq!(notes.as_array().map(Vec::len), Some(1), "{rec}");
        assert_eq!(notes[0]["from"], "you");
    }

    #[test]
    fn a_card_never_answers_a_prompt() {
        let _env = lock(&ENV);
        let (tools, core, _tmp) = crew(row("working"), &codex_permission(), &[]);
        let got = board(&tools).add("crew", "Write the parser", Some("b"), "").unwrap();
        assert_eq!(got["told"], false, "{got}");
        assert!(core.calls("terminal.send").is_empty());
    }
}
