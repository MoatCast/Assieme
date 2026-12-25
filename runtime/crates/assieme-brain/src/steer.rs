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
    use crate::tasks::{self, Board};
    use crate::testkit::{ENV, FakeCore, Temp};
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
        let (tools, core, _tmp) = showing(&empty_box());
        pause_at_limit();
        let got = board(&tools).add("crew", "Write the parser", Some("b"), "").unwrap();
        assert_eq!(got["told"], "paused", "{got}");
        assert!(core.calls("terminal.send").is_empty());
        let rec = quiet::read_json(&quiet::path(&["budgets.json"]), json!({}));
        let notes = &rec["crew"]["paused"]["*"]["roles"]["b"]["notes"];
        assert_eq!(notes.as_array().map(Vec::len), Some(1), "{rec}");
        assert_eq!(notes[0]["from"], "you");
    }

    #[test]
    fn a_card_never_answers_a_prompt() {
        let _env = lock(&ENV);
        let (tools, core, _tmp) = showing(&codex_permission());
        let got = board(&tools).add("crew", "Write the parser", Some("b"), "").unwrap();
        assert_eq!(got["told"], "question", "{got}");
        assert!(core.calls("terminal.send").is_empty());
    }

    /// Team "crew" with `b` at t2, `screen` on its terminal.
    fn showing(screen: &str) -> (crate::mcptools::Tools, FakeCore, Temp) {
        let made = crew(row("idle"), screen, &[]);
        made.1.answer("terminal.get", row("idle"));
        made
    }

    fn empty_prompt(core: &FakeCore) {
        core.answer("terminal.read", json!({"text": empty_box()}));
        core.answer("terminal.send", json!({}));
    }

    fn pause_after_a_fix() {
        let fixes = json!({"paused": {"crew/b": {"at": "2026-12-17T10:00:00Z", "address": "t2", "notes": []}}});
        quiet::write_json(&quiet::path(&["fixes.json"]), &fixes).unwrap();
    }

    fn held() -> Vec<Value> {
        quiet::read_json(&quiet::path(&["held.json"]), json!([])).as_array().unwrap().clone()
    }

    fn sent(core: &FakeCore) -> Vec<String> {
        core.calls("terminal.send").iter().map(|p| p["text"].as_str().unwrap().to_string()).collect()
    }

    fn card(id: &str) -> Value {
        let b = tasks::board("crew");
        b["cards"].as_array().unwrap().iter().find(|c| c["id"] == id).cloned().unwrap()
    }

    fn told(id: &str, live: bool) -> Value {
        json!(tasks::told("crew", &card(id), live))
    }

    #[test]
    fn a_task_waits_for_the_answer() {
        let _env = lock(&ENV);
        let (tools, core, _tmp) = showing(&codex_permission());
        let got = board(&tools).add("crew", "Write the parser", Some("b"), "Use nom.").unwrap();
        assert_eq!((&got["told"], told("1", true)), (&json!("question"), json!("question")), "{got}");
        assert!(core.calls("terminal.send").is_empty());
        assert_eq!((held().len(), &held()[0]["why"]), (1, &json!("question")));
        assert!(tools.brain.map("crew").unwrap()["panes"][0]["waiting"].is_null(), "no text of the person's is there");
        let log = std::fs::read_to_string(quiet::path(&["actions.jsonl"])).unwrap();
        let row: Value = serde_json::from_str(log.lines().last().unwrap()).unwrap();
        assert!(row["detail"].as_str().unwrap().contains("is showing a question"), "{row}");
        quiet::deliver(&[], None, None, None);
        assert!(core.calls("terminal.send").is_empty(), "the question still shows");
        empty_prompt(&core);
        let on_batch = |notes: &[Value], why: &str| drop(crate::live::record_delivery(notes, why, None));
        assert_eq!(quiet::deliver(&[], None, Some(&on_batch), None), [json!(["t2", 1, "question"])]);
        quiet::deliver(&[], None, Some(&on_batch), None);
        let sent = sent(&core);
        assert_eq!(sent.len(), 1, "{sent:?}");
        assert!(sent[0].contains("Write the parser") && sent[0].contains("Use nom."), "{sent:?}");
        assert_eq!(told("1", true), "now");
        assert!(card("1")["told_ms"].as_i64().is_some_and(|ms| ms > 0));
        let log = std::fs::read_to_string(quiet::path(&["actions.jsonl"])).unwrap();
        let row: Value = serde_json::from_str(log.lines().last().unwrap()).unwrap();
        assert_eq!(row["reason"], "It waited for your answer.", "{row}");
    }

    /// The answer came, and then the person began to type: it waits for that text now.
    #[test]
    fn an_answered_question_leaves_the_text_to_wait_for() {
        let _env = lock(&ENV);
        let (tools, core, _tmp) = showing(&codex_permission());
        board(&tools).add("crew", "Write the parser", Some("b"), "").unwrap();
        empty_prompt(&core);
        core.refuse("terminal.send", "draft", assieme_core::input::DRAFT);
        quiet::deliver(&[], None, None, None);
        assert_eq!((held().len(), told("1", true)), (1, json!("unsent_text")));
    }

    #[test]
    fn a_message_behind_a_waiting_task_is_not_said_to_wait_for_text() {
        let _env = lock(&ENV);
        let (tools, core, _tmp) = showing(&codex_permission());
        board(&tools).add("crew", "Write the parser", Some("b"), "").unwrap();
        empty_prompt(&core);
        let from = quiet::Sender { name: "a", caller: Some("t3") };
        quiet::send_or_hold(&tools.rt, "t2", "Tests pass", &from).unwrap();
        assert!(core.calls("terminal.send").is_empty(), "went before the task");
        assert_eq!(held()[1]["why"], "question");
        assert!(quiet::held_line("b").contains("is showing a question"), "{}", quiet::held_line("b"));
    }

    #[test]
    fn an_agent_that_stopped_was_not_told() {
        let _env = lock(&ENV);
        let (tools, core, _tmp) = showing(&empty_box());
        core.refuse("terminal.send", "draft", assieme_core::input::DRAFT);
        let got = board(&tools).add("crew", "Write the parser", Some("b"), "").unwrap();
        assert_eq!((&got["told"], told("1", true)), (&json!("unsent_text"), json!("unsent_text")), "{got}");
        assert_eq!((held().len(), told("1", false)), (1, json!("not_running")));
        let mut back = row("idle");
        (back["address"], back["created_ms"]) = (json!("t9"), json!(2));
        core.answer("terminal.get", back);
        empty_prompt(&core);
        quiet::moved("crew", "b", "t2", "t9", Some(2), None);
        quiet::deliver(&[], None, None, None);
        assert_eq!(told("1", true), "now");
    }

    #[test]
    fn a_held_task_follows_its_agent_into_a_pause() {
        let _env = lock(&ENV);
        for at_limit in [true, false] {
            let (tools, core, _tmp) = showing(&codex_permission());
            board(&tools).add("crew", "Write the parser", Some("b"), "Use nom.").unwrap();
            empty_prompt(&core);
            if at_limit {
                pause_at_limit()
            } else {
                pause_after_a_fix()
            }
            assert_eq!(told("1", true), "paused", "before the next look");
            quiet::deliver(&[], None, None, None);
            assert_eq!((held().len(), told("1", true)), (0, json!("paused")));
            // the resume meets the person's text: several messages wait there as one
            core.refuse("terminal.send", "draft", assieme_core::input::DRAFT);
            let resume = || match at_limit {
                true => crate::budget::resume("crew", "*", 0, &tools.rt, None, "you", None),
                false => crate::fixes::resume("crew", "b", &tools.rt, None, None, "you"),
            };
            assert_eq!(resume()["ok"], true);
            assert_eq!((told("1", true), card("1")["told_ms"].is_null()), (json!("unsent_text"), true));
            empty_prompt(&core);
            quiet::deliver(&[], None, None, None);
            assert_eq!(told("1", true), "now");

            board(&tools).add("crew", "Write the printer", Some("b"), "").unwrap();
            if at_limit {
                pause_at_limit()
            } else {
                pause_after_a_fix()
            }
            assert_eq!(board(&tools).add("crew", "Test both", Some("b"), "").unwrap()["told"], "paused");
            assert_eq!(told("3", true), "paused");
            assert_eq!(resume()["ok"], true);
            assert_eq!(told("3", true), "now", "at once");
        }
    }

    /// An answer that waited for the person's text, and then for its agent to carry on, can still be taken back.
    #[test]
    fn an_answer_in_a_pause_can_be_taken_back() {
        let _env = lock(&ENV);
        for at_limit in [true, false] {
            let (tools, core, tmp) = showing(&empty_box());
            core.refuse("terminal.send", "draft", assieme_core::input::DRAFT);
            let from = quiet::Sender { name: "you", caller: None };
            let hold = |text: &str| match quiet::send_or_hold(&tools.rt, "t2", text, &from).unwrap() {
                quiet::Went::Held(id) => id,
                quiet::Went::Now(_) => panic!("sent"),
            };
            let (id, other) = (hold("Yes, use nom."), hold("Another message"));
            if at_limit {
                pause_at_limit()
            } else {
                pause_after_a_fix()
            }
            quiet::deliver(&[], None, None, None);
            assert_eq!(held().len(), 0, "both wait in the pause");
            let log = tmp.0.join("actions.jsonl");
            let row = json!({"id": "a1", "at": jiff::Timestamp::now().to_string(), "action": "answer", "agent": "b",
                             "team": "crew", "by": "you", "ok": true, "held": id});
            std::fs::write(&log, format!("{row}\n")).unwrap();
            let undo = || crate::activity::undo("a1", &tools.rt, Some(&log), None);
            assert_eq!(undo(), json!({"ok": true, "detail": ""}), "at a limit: {at_limit}");
            assert_eq!((quiet::is_held(&id), quiet::is_held(&other)), (false, true));
            assert_eq!(undo()["detail"], "This was already undone.");
        }
    }

    #[test]
    fn a_removed_card_is_never_delivered() {
        let _env = lock(&ENV);
        for change in ["remove", "done", "assign"] {
            for pause in [None, Some(true), Some(false)] {
                let (tools, core, _tmp) = showing(&codex_permission());
                let board = board(&tools);
                match pause {
                    Some(true) => pause_at_limit(),
                    Some(false) => pause_after_a_fix(),
                    None => {}
                }
                let word = if pause.is_some() { "paused" } else { "question" };
                board.add("crew", "Write the parser", Some("b"), "").unwrap();
                assert_eq!(told("1", true), word);
                let notes = |name: &str, at: &str| {
                    let all = quiet::read_json(&quiet::path(&[name]), json!({}));
                    all.pointer(at).and_then(Value::as_array).map_or(0, Vec::len)
                };
                let waiting = || {
                    held().len()
                        + notes("budgets.json", "/crew/paused/*/roles/b/notes")
                        + notes("fixes.json", "/paused/crew~1b/notes")
                };
                assert_eq!(waiting(), 1);
                let got = match change {
                    "remove" => board.remove("crew", "1"),
                    "done" => board.r#move("crew", "1", "done"),
                    _ => board.assign("crew", "1", None),
                };
                assert_eq!((&got.unwrap()["told"], waiting()), (&json!("nobody"), 0), "{change} {pause:?}");
                assert_eq!(board.undo("crew", "1").unwrap()["told"], word, "{change} {pause:?}");
                assert_eq!((waiting(), told("1", true)), (1, json!(word)), "{change} {pause:?}");
                assert!(core.calls("terminal.send").is_empty(), "{change} {pause:?}");
            }
        }
    }

    #[test]
    fn each_reason_has_its_word() {
        let _env = lock(&ENV);
        let add = |tools: &crate::mcptools::Tools, role: Option<&str>| {
            board(tools).add("crew", "Write the parser", role, "").unwrap()["told"].clone()
        };
        let (tools, core, _tmp) = showing(&empty_box());
        assert_eq!((add(&tools, Some("b")), told("1", true)), (json!("now"), json!("now")));
        assert_eq!((add(&tools, None), told("2", true)), (json!("nobody"), json!("nobody")));
        core.refuse("terminal.send", "draft", assieme_core::input::DRAFT);
        assert_eq!((add(&tools, Some("b")), told("3", true)), (json!("unsent_text"), json!("unsent_text")));
        let (tools, _core, _tmp) = showing(&empty_box());
        pause_at_limit();
        assert_eq!((add(&tools, Some("b")), told("1", true)), (json!("paused"), json!("paused")));
        let (tools, _core, _tmp) = showing(&empty_box());
        pause_after_a_fix();
        assert_eq!((add(&tools, Some("b")), told("1", true)), (json!("paused"), json!("paused")));
        let mut ended = row("idle");
        ended["state"] = json!("finished");
        let (tools, core, _tmp) = crew(ended, &empty_box(), &[]);
        assert_eq!((add(&tools, Some("b")), told("1", false)), (json!("not_running"), json!("not_running")));
        assert!(core.calls("terminal.send").is_empty());
        // a question that came up after the look at its screen: the core refuses the message
        let (tools, core, _tmp) = showing(&empty_box());
        core.refuse("terminal.send", "blocked", "t2 is blocked (permission)");
        assert_eq!((add(&tools, Some("b")), told("1", true)), (json!("question"), json!("question")));
    }

    #[test]
    fn assign_sends_the_notes() {
        let _env = lock(&ENV);
        let (tools, core, _tmp) = showing(&empty_box());
        let board = board(&tools);
        board.add("crew", "Write the parser", Some("b"), "Use nom.").unwrap();
        assert_eq!(board.assign("crew", "1", Some("b")).unwrap()["told"], "now");
        let sent = sent(&core);
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[0], sent[1]);
        assert!(sent[0].contains("card 1") && sent[0].ends_with("Notes: Use nom."), "{sent:?}");
    }

    /// An agent told to stop as its task was removed hears that the task is back.
    #[test]
    fn a_removed_card_put_back_is_told_to_its_agent() {
        let _env = lock(&ENV);
        let (tools, core, _tmp) = showing(&empty_box());
        let board = board(&tools);
        board.add("crew", "Write the parser", Some("b"), "").unwrap();
        assert_eq!(board.remove("crew", "1").unwrap()["told"], "now");
        core.log.lock().unwrap().clear();
        assert_eq!(board.undo("crew", "1").unwrap()["told"], "now");
        let back = "Card 1 is back on the board (todo): Write the parser. It is yours again. Carry on with it.";
        assert!(sent(&core).len() == 1 && sent(&core)[0].contains(back), "{:?}", sent(&core));
    }

    /// A resume joined its message with others, which still go in: its agent is told to stop after it.
    #[test]
    fn a_removed_card_in_a_resumes_text_is_followed_by_a_stop() {
        let _env = lock(&ENV);
        let (tools, core, _tmp) = showing(&empty_box());
        pause_at_limit();
        let board = board(&tools);
        board.add("crew", "Write the parser", Some("b"), "").unwrap();
        board.add("crew", "Write the printer", Some("b"), "").unwrap();
        core.refuse("terminal.send", "draft", assieme_core::input::DRAFT);
        crate::budget::resume("crew", "*", 0, &tools.rt, None, "you", None);
        assert_eq!(board.remove("crew", "1").unwrap()["told"], "unsent_text");
        empty_prompt(&core);
        core.log.lock().unwrap().clear();
        quiet::deliver(&[], None, None, None);
        let sent = sent(&core);
        assert!(sent.len() == 2 && sent[1].starts_with("Card 1 was removed"), "{sent:?}");
        assert_eq!(told("2", true), "now");
    }

    #[test]
    fn told_is_about_the_agent_that_has_the_card() {
        let _env = lock(&ENV);
        let (tools, core, _tmp) = showing(&codex_permission());
        let board = board(&tools);
        board.add("crew", "Write the parser", Some("b"), "").unwrap();
        tasks::change("crew", "1", None, Some("Use nom.")).unwrap();
        empty_prompt(&core);
        quiet::deliver(&[], None, None, None);
        board.undo("crew", "1").unwrap();
        assert_eq!(told("1", true), "now", "it got the message before the Undo");
        assert_eq!(board.assign("crew", "1", Some("c")).unwrap()["told"], "not_running");
        assert_eq!(told("1", true), "not_running", "b was told, c was not");
    }

    /// Card numbers start again at 1 with a new board: an old message is not about its cards.
    #[test]
    fn a_new_board_starts_without_waiting_tasks() {
        let _env = lock(&ENV);
        let (tools, _core, _tmp) = showing(&codex_permission());
        board(&tools).add("crew", "Write the parser", Some("b"), "").unwrap();
        assert_eq!(held().len(), 1);
        tasks::fresh("crew", "Next");
        assert!(held().is_empty());
    }

    /// `showing`, with a second agent `c` at t4.
    fn with_c(screen: &str) -> (crate::mcptools::Tools, FakeCore, Temp) {
        let made = showing(screen);
        let mut c = row("idle");
        (c["address"], c["labels"]["assieme.role"]) = (json!("t4"), json!("c"));
        let cwd = made.2.0.join("proj");
        let rows = [row("idle"), c].map(|mut r| {
            r["cwd"] = json!(cwd);
            r
        });
        made.1.answer("terminal.list", json!({"terminals": rows}));
        made
    }

    /// The texts sent to one terminal.
    fn to(core: &FakeCore, address: &str) -> Vec<String> {
        let mine = core.calls("terminal.send").into_iter().filter(|p| p["terminal"] == address);
        mine.map(|p| p["text"].as_str().unwrap().to_string()).collect()
    }

    /// Given to `c`, or to nobody: `b`, which knew of the task, is told once to stop. Undo gives it the task again.
    #[test]
    fn a_reassigned_task_stops_its_first_agent() {
        const STOP: &str = "Card 1 was taken back: Write the parser. It is no longer yours; stop working on it.";
        let _env = lock(&ENV);
        for (role, told_new) in [(Some("c"), "now"), (None, "nobody")] {
            let (tools, core, _tmp) = with_c(&empty_box());
            let board = board(&tools);
            board.add("crew", "Write the parser", Some("b"), "Use nom.").unwrap();
            assert_eq!(to(&core, "t2").len(), 1);
            let got = board.assign("crew", "1", role).unwrap();
            assert_eq!(got["told"], told_new, "the reply is about the new agent");
            let b = to(&core, "t2");
            assert!(b.len() == 2 && b[1].contains(STOP), "{b:?}");
            assert_eq!(to(&core, "t4").len(), usize::from(role.is_some()));
            let got = board.undo("crew", "1").unwrap();
            let b = to(&core, "t2");
            assert!(b.len() == 3 && b[2].contains("New task, card 1") && b[2].contains("Use nom."), "{b:?}");
            assert_eq!((&got["told"], &got["role"]), (&json!("now"), &json!("b")));
            let c = to(&core, "t4");
            assert!(role.is_none() && c.is_empty() || c.len() == 2 && c[1].contains(STOP), "{c:?}");
        }

        // given to `b` again, or finished: `b` has no work to stop
        let (tools, core, _tmp) = with_c(&empty_box());
        let crew = board(&tools);
        crew.add("crew", "Write the parser", Some("b"), "").unwrap();
        crew.assign("crew", "1", Some("b")).unwrap();
        tasks::r#move("crew", "1", "done", None, false, None).unwrap();
        crew.assign("crew", "1", Some("c")).unwrap();
        crew.undo("crew", "1").unwrap();
        let b = to(&core, "t2");
        assert!(b.len() == 2 && b.iter().all(|t| t.contains("New task, card 1")), "{b:?}");

        // it still waited: `b` never knew of it
        let (tools, core, _tmp) = with_c(&codex_permission());
        let crew = board(&tools);
        crew.add("crew", "Write the parser", Some("b"), "").unwrap();
        crew.assign("crew", "1", None).unwrap();
        empty_prompt(&core);
        quiet::deliver(&[], None, None, None);
        assert!(to(&core, "t2").is_empty() && held().is_empty(), "{:?}", held());
    }

    /// Undo of a reassignment while `b` is at a question: its task waits again, and is not said to have been told.
    #[test]
    fn a_task_given_back_waits_for_the_answer() {
        let _env = lock(&ENV);
        let (tools, core, _tmp) = showing(&empty_box());
        let board = board(&tools);
        board.add("crew", "Write the parser", Some("b"), "").unwrap();
        board.assign("crew", "1", None).unwrap();
        core.answer("terminal.read", json!({"text": codex_permission()}));
        let got = board.undo("crew", "1").unwrap();
        assert_eq!((&got["told"], told("1", true)), (&json!("question"), json!("question")));
    }

    /// The agent that has the card now gets it even when the other one can't be told to stop, and the person sees why.
    #[test]
    fn a_failed_stop_message_does_not_keep_the_task_from_its_agent() {
        let _env = lock(&ENV);
        let (tools, core, _tmp) = with_c(&empty_box());
        let board = board(&tools);
        board.add("crew", "Write the parser", Some("b"), "").unwrap();
        core.refuse_for("t2", "terminal.send", "timeout", "t2 did not answer");
        let e = board.assign("crew", "1", Some("c")).unwrap_err();
        assert!(e.message.contains("t2 did not answer"), "{}", e.message);
        let c = to(&core, "t4");
        assert!(c.len() == 1 && c[0].contains("New task, card 1"), "{c:?}");
        assert_eq!((&card("1")["role"], told("1", true)), (&json!("c"), json!("now")));

        core.refuse_for("t4", "terminal.send", "timeout", "t4 did not answer");
        let e = board.undo("crew", "1").unwrap_err();
        assert!(e.message.contains("t4 did not answer"), "{}", e.message);
        let b = to(&core, "t2");
        assert!(b.last().unwrap().contains("New task, card 1"), "{b:?}");
        assert_eq!((&card("1")["role"], told("1", true)), (&json!("b"), json!("now")));

        // neither can be told: the new agent is not said to have been
        core.refuse("terminal.send", "timeout", "no answer");
        assert!(board.assign("crew", "1", Some("c")).is_err());
        assert_eq!((&card("1")["role"], told("1", true)), (&json!("c"), json!("not_running")));
        assert!(board.undo("crew", "1").is_err());
        assert_eq!((&card("1")["role"], told("1", true)), (&json!("b"), json!("not_running")));
    }

    /// The card is saved: an agent that can't be told is no error, which would have the person add the task twice.
    #[test]
    fn a_new_card_whose_agent_cannot_be_told_is_added_once() {
        let _env = lock(&ENV);
        let (tools, core, _tmp) = showing(&empty_box());
        core.refuse("terminal.send", "timeout", "t2 did not answer");
        let got = board(&tools).add("crew", "Write the parser", Some("b"), "").unwrap();
        assert_eq!((&got["card"]["id"], &got["told"]), (&json!("1"), &json!("not_running")), "{got}");
        assert_eq!(tasks::board("crew")["cards"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn a_task_for_a_starting_agent_waits_for_its_brief() {
        let _env = lock(&ENV);
        let (tools, core, _tmp) = showing(&empty_box());
        let mut starting = row("idle");
        starting["created_ms"] = json!(jiff::Timestamp::now().as_millisecond());
        starting["labels"].as_object_mut().unwrap().remove("assieme.briefed");
        core.answer("terminal.get", starting.clone());
        let got = board(&tools).add("crew", "Write the parser", Some("b"), "").unwrap();
        assert_eq!((&got["told"], told("1", true)), (&json!("brief"), json!("brief")), "{got}");
        quiet::deliver(&[], None, None, None);
        assert!(core.calls("terminal.send").is_empty(), "before its brief");
        starting["labels"]["assieme.briefed"] = json!("1");
        core.answer("terminal.get", starting);
        quiet::deliver(&[], None, None, None);
        assert!(sent(&core)[0].contains("Write the parser"));
        assert_eq!(told("1", true), "now");
    }

    /// Such as one whose start ended at a setup question: a task sent there is lost, whatever else holds it back.
    #[test]
    fn a_task_for_an_agent_without_its_brief_is_not_sent() {
        let _env = lock(&ENV);
        for pause in [false, true] {
            let (tools, core, _tmp) = showing(&empty_box());
            let mut unbriefed = row("idle");
            unbriefed["labels"].as_object_mut().unwrap().remove("assieme.briefed");
            core.answer("terminal.get", unbriefed);
            if pause {
                pause_at_limit();
            }
            let board = board(&tools);
            let got = board.add("crew", "Write the parser", Some("b"), "").unwrap();
            assert_eq!((&got["card"]["id"], &got["told"]), (&json!("1"), &json!("no_brief")), "{got}");
            board.assign("crew", "1", None).unwrap();
            assert_eq!(board.assign("crew", "1", Some("b")).unwrap()["told"], "no_brief");
            assert_eq!((&card("1")["role"], &card("1")["told_ms"], held().len()), (&json!("b"), &json!(null), 0));
            assert!(core.calls("terminal.send").is_empty());
        }
    }

    #[test]
    fn a_finished_card_changes_hands_without_a_message() {
        let _env = lock(&ENV);
        let (tools, core, _tmp) = with_c(&empty_box());
        let board = board(&tools);
        board.add("crew", "Write the parser", None, "").unwrap();
        tasks::r#move("crew", "1", "done", None, false, None).unwrap();
        assert_eq!(board.assign("crew", "1", Some("b")).unwrap()["told"], "nobody");
        assert_eq!(card("1")["role"], "b");
        assert_eq!(board.undo("crew", "1").unwrap()["told"], "nobody");
        assert!(card("1")["role"].is_null() && sent(&core).is_empty(), "{:?}", sent(&core));
    }
}
