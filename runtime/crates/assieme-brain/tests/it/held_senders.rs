//! Every sender of the brain waits behind a person's unsent text: what each one's caller is told, and what is held.
//! Assieme's core is a fake one; each test points the state folder at its own.
use crate::testkit::{self, FakeCore};
use assieme_brain::runtime::Runtime;
use assieme_brain::server::{By, Call};
use assieme_brain::teammap::Brain;
use assieme_brain::{answers::Answers, budget, fixes, mcptools, newteam::Starter, panes, quiet, review, tasks};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::{Arc, MutexGuard};

const DRAFT: &str = "Not typed: a person's unsent text is in the prompt.";
const TOLD_PLANNER: &str =
    "Held: a person is typing to `planner`. It goes in when they send or clear their text. Don't send it again.";
const IN_APP: &str = "Held: goes in once the prompt is empty.";

struct World {
    _env: MutexGuard<'static, ()>,
    _t: testkit::Temp,
    core: FakeCore,
    rt: Runtime,
    brain: Arc<Brain>,
    tools: Arc<mcptools::Tools>,
}

/// Team "shop" in Assieme's core: `planner` at t7, with a person's text in its prompt, and `builder-1` at t3.
fn world() -> World {
    let env = testkit::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let t = testkit::Temp::new();
    t.set_env();
    std::fs::create_dir_all(quiet::state_dir()).unwrap();
    let sock = quiet::state_dir().join("asm.sock");
    let row = |address: &str, role: &str| {
        json!({"address": address, "state": "live", "status": {"state": "idle"}, "created_ms": 1000, "cwd": "/w/shop",
               "argv": ["claude"], "labels": {"assieme.team": "shop", "assieme.role": role, "assieme.briefed": "1"}})
    };
    let core = FakeCore::start(
        &sock,
        [
            ("terminal.list", json!({"terminals": [row("t7", "planner"), row("t3", "builder-1")]})),
            ("terminal.read", json!({"text": "> "})),
        ]
        .into(),
    );
    core.answer_each(
        "terminal.get",
        move |_, p| {
            if p["terminal"] == "t3" { row("t3", "builder-1") } else { row("t7", "planner") }
        },
    );
    core.refuse("terminal.send", "draft", DRAFT);
    let rt = Runtime::new("assieme", Some(sock));
    let teams = t.0.join("teams");
    let starter = Arc::new(Starter::new(rt.clone(), teams, Box::new(Default::default)));
    let (claude, codex) = (t.0.join("claude"), t.0.join("codex"));
    let brain = Arc::new(Brain::new(claude, codex, rt.clone(), starter.clone(), Arc::new(Answers::new())));
    let tools = Arc::new(mcptools::Tools::new(rt.clone(), brain.clone(), starter, None));
    World { _env: env, _t: t, core, rt, brain, tools }
}

impl World {
    fn call(&self, method: &str, params: Value) -> Value {
        let table = mcptools::Tools::handlers(self.tools.clone());
        let (_, f) = table.iter().find(|(name, _)| *name == method).unwrap();
        f(params, &Call { by: By::You }).unwrap()
    }

    /// The prompt is empty: what the next round types into `address`.
    fn round(&self, address: &str) -> Vec<String> {
        self.core.answer("terminal.send", json!({}));
        self.core.log.lock().unwrap().clear();
        quiet::deliver(&[], None, None, None);
        let sends = self.core.calls("terminal.send");
        sends.iter().filter(|p| p["terminal"] == address).map(|p| p["text"].as_str().unwrap().into()).collect()
    }
}

/// Who each held message is from, and its words, oldest first.
fn held() -> Vec<(String, String)> {
    let all = quiet::read_json(&quiet::path(&["held.json"]), json!([]));
    let text = |v: &Value| v.as_str().unwrap().to_string();
    all.as_array().unwrap().iter().map(|n| (text(&n["from"]), text(&n["text"]))).collect()
}

fn one(from: &str, text: &str) -> Vec<(String, String)> {
    vec![(from.into(), text.into())]
}

fn last_row() -> Value {
    let log = std::fs::read_to_string(quiet::path(&["actions.jsonl"])).unwrap();
    serde_json::from_str(log.lines().last().unwrap()).unwrap()
}

#[test]
fn the_message_tool_is_held_behind_text() {
    let w = world();
    let got = w.call("mcp.message", json!({"address": "t3", "to": "planner", "text": "Tests pass"}));
    assert_eq!(got, json!({"sent": "held", "detail": TOLD_PLANNER}));
    assert_eq!(held(), one("builder-1", "Tests pass"));
    assert_eq!(quiet::draft_notes("assieme", "t7")[0]["caller"], "t3");
}

/// Told "still starting", a teammate would try again for as long as the text stays.
#[test]
fn the_message_tool_is_held_behind_a_brief_that_waits_for_text() {
    let w = world();
    let mut rows = w.rt.list(&BTreeMap::new(), true).unwrap();
    rows[0]["labels"]["assieme.briefed"] = json!("");
    w.core.answer("terminal.list", json!({"terminals": rows}));
    let briefs = quiet::state_dir().join("briefs/.pending/pending.json");
    let brief = |draft: bool| {
        let p = json!({"session": "assieme", "sock": w.rt.sock, "address": "t7", "folder": "/x", "role": "planner",
                       "task": null, "goal": false, "cont": false, "trusted": true, "since_ms": 1, "sent": false,
                       "draft": draft});
        quiet::write_json(&briefs, &json!({format!("assieme|{}|t7", w.rt.sock.display()): p})).unwrap();
    };
    quiet::set_pair("/w/shop", "/w/shop", "pair", true); // not a quiet note either: one can go before the brief
    quiet::deliver(&[], None, None, None);
    brief(true);
    let message = json!({"address": "t3", "to": "planner", "text": "Tests pass"});
    assert_eq!(w.call("mcp.message", message.clone())["detail"], TOLD_PLANNER);
    assert_eq!(quiet::draft_notes("assieme", "t7").len(), 1);
    brief(false);
    let table = mcptools::Tools::handlers(w.tools.clone());
    let (_, f) = table.iter().find(|(name, _)| *name == "mcp.message").unwrap();
    let e = f(message, &Call { by: By::You }).unwrap_err();
    assert!(e.message.contains("still starting"), "{}", e.message);
}

#[test]
fn a_message_reaches_the_agent_with_one_tag() {
    let w = world();
    let message = json!({"address": "t3", "to": "planner", "text": "Tests pass"});
    w.call("mcp.message", message.clone());
    let tagged = ["<asm from=\"t3 builder-1\">Tests pass</asm>"];
    assert_eq!(w.round("t7"), tagged, "after it was held");
    w.core.log.lock().unwrap().clear();
    assert_eq!(w.call("mcp.message", message)["sent"], "now");
    assert_eq!(w.core.calls("terminal.send")[0]["text"], tagged[0], "at once");
}

#[test]
fn a_message_that_cannot_be_kept_is_an_error() {
    let w = world();
    std::fs::create_dir_all(quiet::path(&["held.json"]).with_extension("tmp")).unwrap(); // in the way of the write
    let table = mcptools::Tools::handlers(w.tools);
    let (_, f) = table.iter().find(|(name, _)| *name == "mcp.message").unwrap();
    let e = f(json!({"address": "t3", "to": "planner", "text": "Tests pass"}), &Call { by: By::You }).unwrap_err();
    assert!(e.message.starts_with("Not held: "), "{}", e.message);
}

#[test]
fn a_sessions_message_is_held_behind_text() {
    let w = world();
    let got = w.call("mcp.send", json!({"team": "shop", "role": "planner", "text": "Stop there"}));
    assert_eq!(got, json!({"ok": true, "held": true, "detail": TOLD_PLANNER}));
    assert_eq!(held(), one("your assistant", "Stop there"));
}

#[test]
fn a_board_task_is_held_behind_text() {
    let w = world();
    let reviews = Arc::new(review::Review::new(w.rt.clone(), w._t.0.join("teams")));
    let board = tasks::Board::new(w.brain, reviews, Box::new(|_| None));
    assert_eq!(board.add("shop", "Retry backoff", Some("planner"), "").unwrap()["told"], "unsent_text");
    let held = held();
    assert_eq!((held.len(), held[0].0.as_str()), (1, "the board"));
    assert!(held[0].1.contains("Retry backoff"), "{held:?}");
    let row = last_row();
    assert_eq!((&row["ok"], &row["detail"]), (&json!(true), &json!(TOLD_PLANNER)), "{row}");
}

#[test]
fn a_hint_is_held_behind_text() {
    let w = world();
    let got = w.brain.hint("shop", "planner", "Look at the log").unwrap();
    assert_eq!((&got["ok"], &got["detail"], &got["waiting"]), (&json!(true), &json!(IN_APP), &json!(true)));
    assert!(got["at"].as_str().is_some_and(|at| at.len() == 5), "{got}");
    assert_eq!(held(), one("you", "Look at the log"));
    assert_eq!(last_row()["ok"], true);
    w.round("t7");
    assert!(w.brain.hint("shop", "planner", "And the test").unwrap()["waiting"].is_null());
}

/// `planner` with one button of `kind`.
fn press(w: &World, kind: &str, action: Option<&str>) -> Value {
    let view = json!({"panes": [{"role": "planner", "address": "t7", "fix": {"id": "f", "text": "It is stuck.",
        "question": "Which one?",
        "buttons": [{"id": "b", "kind": kind, "label": "Press", "send": "Try another way", "action": action}]}}]});
    panes::act("shop", "planner", "f", "b", &|| view.clone(), &w.rt, None, None, "you")
}

#[test]
fn a_button_is_held_behind_text() {
    for action in ["nudge", "compact", "tell"] {
        let w = world();
        let got = press(&w, "action", Some(action));
        assert_eq!(got, json!({"ok": true, "detail": IN_APP, "waiting": true}), "{action}");
        assert_eq!(held(), one("you", "Try another way"));
        let row = last_row();
        assert_eq!((&row["action"], &row["ok"]), (&json!(action), &json!(true)), "{row}");
    }
}

#[test]
fn an_answer_is_refused_and_never_held() {
    let w = world();
    assert_eq!(press(&w, "answer", None), json!({"ok": false, "detail": DRAFT}));
    assert!(held().is_empty());
    let row = last_row();
    assert_eq!((&row["ok"], &row["detail"]), (&json!(false), &json!(DRAFT)), "{row}");
}

#[test]
fn a_resume_after_a_limit_is_held_behind_text() {
    let w = world();
    let now = jiff::Timestamp::now();
    budget::set_limits("shop", &json!({"*": 100}), "pause", &w.rt, &BTreeMap::new(), 0, Some(now), None).unwrap();
    let built = json!({"budget": {"used": 200, "agents": []},
                       "panes": [{"role": "planner", "state": "idle", "address": "t7"}]});
    assert_eq!(budget::check("shop", &built, &w.rt, now, None, None).len(), 1);
    assert!(budget::hold("shop", "planner", "builder-1", "Tests pass").unwrap());
    assert_eq!(budget::resume("shop", "*", 0, &w.rt, Some(now), "you", None)["ok"], true);
    let held = held();
    assert_eq!((held.len(), held[0].0.as_str()), (1, "Assieme"));
    assert!(held[0].1.contains("from builder-1: Tests pass"), "{held:?}");
    assert!(!budget::hold("shop", "planner", "x", "late").unwrap(), "the pause has ended");
    assert_eq!(w.round("t7").len(), 1);
}

#[test]
fn a_resume_after_a_fix_is_held_behind_text() {
    let w = world();
    let pause = json!({"at": quiet::stamp(jiff::Timestamp::now()), "of": "n1", "address": "t7", "stopped": true,
                       "notes": [{"from": "builder-1", "text": "Tests pass"}], "measured": {}, "reason": "nudge"});
    quiet::write_json(&quiet::path(&["fixes.json"]), &json!({"paused": {"shop/planner": pause}})).unwrap();
    assert_eq!(fixes::resume("shop", "planner", &w.rt, None, None, "you")["ok"], true);
    let held = held();
    assert_eq!(held.iter().map(|(from, _)| from.as_str()).collect::<Vec<_>>(), ["Assieme", "Assieme"]);
    assert!(held[1].1.contains("from builder-1: Tests pass"), "{held:?}");
    assert!(!fixes::hold("shop", "planner", "x", "late").unwrap(), "the pause has ended");
    assert_eq!(w.round("t7").len(), 2, "to carry on, then what waited");
}
