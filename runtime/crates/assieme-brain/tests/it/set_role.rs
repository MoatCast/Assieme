//! Changing the settings of an agent that runs (24 December 2026): it gets them between two tasks, never in the
//! middle of one.
use crate::agent_start::{Kit, core, kit_with, texts_to};
use crate::comeback::{
    brain_of, copy_of, entry, listed_team, logs, look_in, ms, no_message_waits, own_teams, pause_lead, started,
    starter, three,
};
use crate::testkit::FakeCore;
use assieme_brain::runtime::Runtime;
use assieme_brain::{activity, agenttools, brief, comeback, newteam, quiet, settings};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// A fake core that starts, ends and labels its terminals.
struct Live {
    core: FakeCore,
    rt: Runtime,
    rows: Arc<Mutex<Vec<Value>>>,
}

const LEAD: &str = "t-old-lead";

/// The team's agents (role, state), each in its own conversation and at an empty prompt.
fn live(k: &Kit, agents: &[(&str, &str)]) -> Live {
    own_teams(k);
    let (core, rt) = core(k, vec![], "");
    let mut first = listed_team(k, &core, &rt, agents);
    for r in &mut first {
        (r["status"], r["report_ms"], r["draft"]) = (json!({"state": "idle"}), json!(1000), json!(false));
        r["argv"] = json!(["claude"]);
    }
    let rows = Arc::new(Mutex::new(first));
    let all = rows.clone();
    core.answer_each("terminal.list", move |_, p| {
        let all = all.lock().unwrap();
        let shown = all.iter().filter(|r| p["all"] == true || r["state"] == "live").collect::<Vec<_>>();
        json!({ "terminals": shown })
    });
    let all = rows.clone();
    core.answer_each("terminal.run", move |n, p| {
        let address = format!("t-new-{n}");
        all.lock().unwrap().push(json!({"address": address, "state": "live", "created_ms": 5000 + n,
            "cwd": p["cwd"], "labels": p["labels"], "argv": p["argv"], "status": {"state": "idle"}, "report_ms": 1000,
            "draft": false}));
        json!({ "address": address })
    });
    let all = rows.clone();
    core.answer_each("terminal.kill", move |_, p| {
        for r in all.lock().unwrap().iter_mut().filter(|r| r["address"] == p["terminal"]) {
            (r["state"], r["reason"]) = (json!("finished"), json!("killed"));
        }
        json!({})
    });
    let all = rows.clone();
    core.answer_each("terminal.get", move |_, p| {
        all.lock().unwrap().iter().find(|r| r["address"] == p["terminal"]).cloned().unwrap_or(Value::Null)
    });
    let all = rows.clone();
    core.answer_each("terminal.label", move |_, p| {
        for r in all.lock().unwrap().iter_mut().filter(|r| r["address"] == p["terminal"]) {
            r["labels"].as_object_mut().unwrap().extend(p["labels"].as_object().unwrap().clone());
        }
        json!({})
    });
    Live { core, rt, rows }
}

impl Live {
    fn edit(&self, address: &str, f: impl Fn(&mut Value)) {
        self.rows.lock().unwrap().iter_mut().filter(|r| r["address"] == address).for_each(f);
    }

    fn change(&self, k: &Kit, role: &str, v: Value) -> Result<Value, String> {
        agenttools::set_role(&k.teams, &self.rt, "shop", role, v.as_object().unwrap()).map_err(|e| e.message)
    }

    /// One step of the brain's loop.
    fn step(&self, k: &Kit) {
        brain_of(k, &self.rt).give_settings();
        no_message_waits();
    }

    fn untouched(&self, why: &str) {
        assert!(started(&self.core).is_empty(), "{why}: started again");
        assert!(self.core.calls("terminal.kill").is_empty(), "{why}: ended");
    }

    fn detail(&self, k: &Kit, role: &str) -> Value {
        brain_of(k, &self.rt).detail("shop", role).unwrap()
    }
}

fn when(got: &Value) -> (&str, bool) {
    assert_eq!(got["ok"], true, "{got}");
    (got["when"].as_str().unwrap(), got["new_conversation"].as_bool().unwrap())
}

fn saved(k: &Kit, role: &str) -> Value {
    let tm = assieme_brain::preset::load(&k.teams.join("shop"), false).unwrap();
    newteam::role_dict(tm.roles.iter().find(|r| r.name == role).unwrap())
}

/// The messages held for the agent from Assieme about its instructions.
fn told(address: &str) -> Vec<String> {
    let all = quiet::held().into_values().flatten();
    let mine = all.filter(|n| n["to"] == address).map(|n| n["text"].as_str().unwrap().to_string());
    mine.filter(|t| t.starts_with("Your instructions changed. From your next task, follow these:")).collect()
}

fn rows(action: &str) -> Vec<Value> {
    activity::entries(None, None).into_iter().filter(|e| e["action"] == action).collect()
}

/// Both files of the lead's saved role.
fn files(k: &Kit) -> [Vec<u8>; 2] {
    ["team.toml", "lead.md"].map(|f| std::fs::read(k.teams.join("shop").join(f)).unwrap())
}

/// The app offers an agent without a branch only "Read only", so it reads which one that is.
#[test]
fn an_agent_s_checkout_is_read_with_its_settings() {
    let k = three();
    let l = live(&k, &[("lead", "idle"), ("builder", "idle")]);
    let without = json!({"checkout": "read-only"});
    newteam::rewrite_role(&k.teams.join("shop"), "lead", without.as_object().unwrap()).unwrap();
    let lead = l.detail(&k, "lead");
    assert_eq!((&lead["checkout"], &lead["pending"]), (&json!("read-only"), &Value::Null));
    assert_eq!(l.detail(&k, "builder")["checkout"], "branch");
}

#[test]
fn an_idle_agent_restarts_with_its_new_settings() {
    let k = three();
    let l = live(&k, &[("lead", "idle"), ("builder", "idle")]);
    assert_eq!(l.detail(&k, "lead")["pending"], Value::Null);
    // the files only it edits are read with its settings, and are not a change that waits
    newteam::rewrite_role(&k.teams.join("shop"), "builder", json!({"owns": ["src/api/**"]}).as_object().unwrap())
        .unwrap();
    let b = l.detail(&k, "builder");
    assert_eq!((&b["owns"], &b["pending"]), (&json!(["src/api/**"]), &Value::Null));
    let got = l.change(&k, "lead", json!({"level": "read-only"})).unwrap();
    assert_eq!(when(&got), ("next_task", false));
    l.untouched("saving it");
    let d = l.detail(&k, "lead");
    assert_eq!(d["pending"], json!({"restart": true, "new_conversation": false}));
    assert_eq!((&d["level"], &d["brief"]), (&json!("read-only"), &json!("Lead.")));
    // another change of the role leaves it waiting
    newteam::set_musician("shop", "lead", "harp", None).unwrap();
    l.step(&k); // a new brain: what waits is saved with the team
    let argv = started(&l.core);
    assert!(argv.len() == 1 && argv[0].contains("--resume id-lead"), "{argv:?}");
    assert_eq!(l.core.calls("terminal.kill"), [json!({"terminal": LEAD})]);
    assert_eq!(texts_to(&l.core, "t-new-1"), [""; 0], "it was set to work");
    assert_eq!(l.core.calls("terminal.run")[0]["cwd"], copy_of(&k, "lead"));
    let e = entry("lead");
    assert_eq!((&e["session"], &e["cut"], &e["address"]), (&json!("id-lead"), &Value::Null, &json!("t-new-1")));
    assert_eq!(l.detail(&k, "lead")["pending"], Value::Null);
    let row = &rows("restart")[0];
    assert_eq!((&row["by"], &row["agent"]), (&json!("assieme"), &json!("lead")));
    assert_eq!(rows("tools")[0]["title"], "Changed the settings of lead");
    l.step(&k);
    assert_eq!(started(&l.core).len(), 1, "restarted twice");
}

/// Claude Code rows of the lead's log: `ago` seconds before now.
fn log(k: &Kit, file: &str, rows: &[Value]) {
    let dir = logs(k).0.join(quiet::real(&copy_of(k, "lead")).replace(|c: char| !c.is_ascii_alphanumeric(), "-"));
    let file = dir.join(file);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, rows.iter().map(|r| format!("{r}\n")).collect::<String>()).unwrap();
}

fn ago(s: i64) -> String {
    jiff::Timestamp::from_millisecond(ms() - s * 1000).unwrap().to_string()
}

fn asked(k: &Kit, s: i64) -> Value {
    json!({"type": "user", "timestamp": ago(s), "cwd": copy_of(k, "lead"), "entrypoint": "cli",
           "message": {"content": "Run the suite."}})
}

fn ended(s: i64) -> Value {
    json!({"type": "assistant", "timestamp": ago(s), "message": {"stop_reason": "end_turn",
           "content": [{"type": "text", "text": "The suite runs."}]}})
}

fn calls(s: i64, input: Value) -> Value {
    json!({"type": "assistant", "timestamp": ago(s), "message": {"stop_reason": "tool_use",
           "content": [{"type": "tool_use", "id": "u1", "name": "Bash", "input": input}]}})
}

fn no_pause(file: &str) {
    quiet::write_json(&quiet::path(&[file]), &json!({})).unwrap();
}

#[test]
fn a_busy_agent_is_left_alone() {
    let k = three();
    let l = live(&k, &[("lead", "idle"), ("builder", "idle")]);
    l.change(&k, "lead", json!({"level": "read-only"})).unwrap();
    let status = |s: &'static str| l.edit(LEAD, move |r| r["status"] = json!({ "state": s }));
    for s in ["working", "blocked"] {
        status(s);
        l.step(&k);
        l.untouched(s);
    }
    status("idle");
    l.edit(LEAD, |r| r["report_ms"] = json!(ms()));
    l.step(&k);
    l.untouched("its turn ended this moment");
    l.edit(LEAD, |r| (r["report_ms"], r["draft"]) = (json!(1000), json!(true)));
    l.step(&k);
    l.untouched("unsent text");
    l.edit(LEAD, |r| drop(r.as_object_mut().unwrap().remove("draft")));
    l.step(&k);
    l.untouched("an older core that doesn't say");
    l.edit(LEAD, |r| (r["draft"], r["labels"]["assieme.briefed"]) = (json!(false), json!("")));
    l.step(&k);
    l.untouched("its brief is still to come");
    l.edit(LEAD, |r| r["labels"]["assieme.briefed"] = json!("1"));
    pause_lead(ms());
    no_pause("budgets.json");
    l.step(&k);
    l.untouched("paused by a fix");
    pause_lead(ms());
    no_pause("fixes.json");
    l.step(&k);
    l.untouched("paused at its daily limit");
    no_pause("budgets.json");
    l.step(&k);
    let argv = started(&l.core);
    assert!(argv.len() == 1 && argv[0].contains("--resume id-lead"), "{argv:?}");
}

/// What only its log shows: a command in the background, or a helper that works on.
#[test]
fn an_agent_with_work_in_the_background_is_left_alone() {
    for helper in [false, true] {
        let k = three();
        let l = live(&k, &[("lead", "idle"), ("builder", "idle")]);
        if helper {
            log(&k, "id-lead.jsonl", &[asked(&k, 90), ended(60)]);
            log(&k, "id-lead/subagents/agent-a.jsonl", &[asked(&k, 80), calls(20, json!({"command": "ls"}))]);
        } else {
            let started = json!({"type": "user", "timestamp": ago(79),
                "toolUseResult": {"backgroundTaskId": "bk1", "backgroundOutputPath": ""},
                "message": {"content": [{"type": "tool_result", "tool_use_id": "u1", "content": "Running"}]}});
            let call = calls(80, json!({"command": "pytest -x tests/slow", "run_in_background": true}));
            log(&k, "id-lead.jsonl", &[asked(&k, 90), call, started, ended(60)]);
        }
        l.change(&k, "lead", json!({"level": "read-only"})).unwrap();
        l.step(&k);
        l.untouched(if helper { "waits on a helper" } else { "a command in the background" });
        if helper {
            log(&k, "id-lead/subagents/agent-a.jsonl", &[asked(&k, 80), ended(20)]);
        } else {
            log(&k, "id-lead.jsonl", &[asked(&k, 90), ended(60)]);
        }
        std::thread::sleep(std::time::Duration::from_millis(5100)); // the logs are read at most every 5 s
        l.step(&k);
        assert_eq!(started(&l.core).len(), 1, "helper: {helper}");
    }
}

/// It gets to work between the look and the end of its terminal.
#[test]
fn an_agent_that_starts_to_work_at_the_last_moment_is_left_alone() {
    let k = three();
    let l = live(&k, &[("lead", "idle")]);
    l.change(&k, "lead", json!({"level": "read-only"})).unwrap();
    for (key, value) in [("status", json!({"state": "working"})), ("draft", json!(true)), ("report_ms", json!(2000))] {
        let (all, n) = (l.rows.clone(), Arc::new(Mutex::new(0)));
        let (seen, k2) = (n.clone(), key);
        l.core.answer_each("terminal.list", move |i, _| {
            *seen.lock().unwrap() = i;
            let mut rows = all.lock().unwrap().clone();
            if i >= 4 {
                rows[0][k2] = value.clone();
            }
            json!({ "terminals": rows })
        });
        l.step(&k);
        assert_eq!(*n.lock().unwrap(), 4, "{key}: the look right before the end is the last one");
        l.untouched(key);
    }
}

#[test]
fn new_instructions_restart_no_agent() {
    let k = three();
    let l = live(&k, &[("lead", "idle"), ("builder", "working")]);
    let got = l.change(&k, "lead", json!({"brief": "Lead, and write every decision down."})).unwrap();
    assert_eq!(when(&got), ("next_task", false));
    let held = told(LEAD);
    assert!(held.len() == 1 && held[0].ends_with("Lead, and write every decision down."), "{held:?}");
    assert_eq!(l.detail(&k, "lead")["pending"], json!({"restart": false, "new_conversation": false}));
    l.step(&k);
    l.untouched("new instructions");
    // the next one takes the place of the one it has not read
    l.change(&k, "lead", json!({"brief": "Lead in short steps."})).unwrap();
    let held = told(LEAD);
    assert!(held.len() == 1 && held[0].ends_with("Lead in short steps."), "{held:?}");
    // what it was started with, before it read another: nothing to tell
    l.change(&k, "lead", json!({"brief": "Lead."})).unwrap();
    assert!(told(LEAD).is_empty());
    assert_eq!(l.detail(&k, "lead")["pending"], Value::Null);
}

/// A restart for its other settings keeps the conversation, which has the old instructions: the message goes along.
#[test]
fn new_instructions_follow_an_agent_that_restarts() {
    let k = three();
    let l = live(&k, &[("lead", "idle")]);
    l.change(&k, "lead", json!({"brief": "Lead in short steps.", "level": "read-only"})).unwrap();
    l.step(&k);
    assert_eq!(started(&l.core).len(), 1);
    let held = told("t-new-1");
    assert!(held.len() == 1 && held[0].ends_with("Lead in short steps."), "{held:?}");
    assert!(told(LEAD).is_empty());
}

/// Its conversation goes on with the old team rules: it is told those of its new level, once.
#[test]
fn an_agent_switched_to_full_control_is_told_its_new_rules() {
    let k = three();
    let l = live(&k, &[("lead", "idle")]);
    let got = l.change(&k, "lead", json!({"level": "full", "secrets": true})).unwrap();
    assert_eq!(when(&got), ("next_task", false));
    assert_eq!(saved(&k, "lead")["secrets"], true);
    l.step(&k);
    assert_eq!(started(&l.core).len(), 1);
    let held = told("t-new-1");
    assert!(held.len() == 1 && held[0].contains("with merge_work, which runs the full tests first"), "{held:?}");
    assert_eq!(l.detail(&k, "lead")["secrets"], true);
    l.change(&k, "lead", json!({"level": "trusted"})).unwrap();
    l.step(&k);
    assert!(told("t-new-2").is_empty(), "it had not read those of Full control: {:?}", told("t-new-2"));
}

#[test]
fn another_coding_agent_starts_a_new_conversation() {
    let k = three();
    brief::save("shop", Some("Fix the retries in retry.py."), None).unwrap();
    let start = json!({"model": "opus", "effort": "high", "tools_off": ["server:x"]});
    newteam::rewrite_role(&k.teams.join("shop"), "lead", start.as_object().unwrap()).unwrap();
    let l = live(&k, &[("lead", "idle"), ("builder", "idle")]);
    std::fs::write(PathBuf::from(copy_of(&k, "lead")).join("draft.txt"), "mine").unwrap();
    let got = l.change(&k, "lead", json!({"agent": "codex", "brief": "Lead in short steps."})).unwrap();
    assert_eq!(when(&got), ("next_task", true));
    let r = saved(&k, "lead");
    assert_eq!((&r["agent"], &r["model"], &r["effort"]), (&json!("codex"), &Value::Null, &Value::Null));
    assert_eq!((&r["tools_off"], &r["tools_known"]), (&Value::Null, &Value::Null));
    assert_eq!(l.detail(&k, "lead")["pending"], json!({"restart": true, "new_conversation": true}));
    l.step(&k);
    let argv = started(&l.core);
    assert!(argv.len() == 1 && argv[0].contains("/bin/codex ") && !argv[0].contains("resume"), "{argv:?}");
    assert_eq!(l.core.calls("terminal.run")[0]["cwd"], copy_of(&k, "lead"), "another copy");
    assert_eq!(std::fs::read_to_string(PathBuf::from(copy_of(&k, "lead")).join("draft.txt")).unwrap(), "mine");
    let sent = texts_to(&l.core, "t-new-1");
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert!(sent[0].starts_with("Lead in short steps."), "{}", sent[0]);
    assert!(sent[0].contains("Wait for your next task"), "{}", sent[0]);
    assert!(!sent[0].contains("Fix the retries in retry.py."), "the team's task: {}", sent[0]);
    assert!(told("t-new-1").is_empty(), "told what its first message says");
    assert_eq!(l.detail(&k, "lead")["pending"], Value::Null);
}

/// Changed back before it took effect: the agent runs with these settings, so its conversation goes on.
#[test]
fn a_change_taken_back_in_time_ends_no_conversation() {
    let k = three();
    let l = live(&k, &[("lead", "idle")]);
    assert_eq!(when(&l.change(&k, "lead", json!({"agent": "codex"})).unwrap()), ("next_task", true));
    assert_eq!(when(&l.change(&k, "lead", json!({"agent": "claude"})).unwrap()), ("now", false));
    assert_eq!(l.detail(&k, "lead")["pending"], Value::Null);
    l.step(&k);
    l.untouched("changed back");
}

#[test]
fn an_agent_without_resume_starts_a_new_conversation() {
    for change in [json!({"level": "read-only"}), json!({"model": "gemini-3-pro"}), json!({"tools_off": ["skill:x"]})] {
        let k = three();
        let gemini = json!({"agent": "gemini"});
        newteam::rewrite_role(&k.teams.join("shop"), "lead", gemini.as_object().unwrap()).unwrap();
        let l = live(&k, &[("lead", "idle")]);
        l.edit(LEAD, |r| r["labels"]["assieme.kind"] = json!("gemini"));
        look_in(&k, &l.rt, ms(), "a", &l.rows.lock().unwrap().clone(), &[]);
        let got = l.change(&k, "lead", change.clone()).unwrap();
        assert_eq!(when(&got), ("next_task", true), "{change}");
        l.step(&k);
        assert_eq!(started(&l.core).len(), 1, "{change}");
        assert!(texts_to(&l.core, "t-new-1")[0].contains("Wait for your next task"), "{change}");
    }
}

#[test]
fn a_failed_new_start_can_still_come_back() {
    let k = three();
    let l = live(&k, &[("lead", "idle"), ("builder", "idle")]);
    l.change(&k, "lead", json!({"agent": "codex"})).unwrap();
    l.core.refuse("terminal.run", "failed", "no more terminals");
    l.step(&k);
    l.rows.lock().unwrap().retain(|r| r["address"] != "t-new-1"); // the fake core lists it although it refused
    let e = entry("lead");
    assert_eq!((&e["session"], &e["cut"], &e["kind"]), (&json!("id-lead"), &json!("stopped"), &json!("claude")));
    let brain = brain_of(&k, &l.rt);
    let pane = |b: &Value| b["panes"].as_array().unwrap().iter().find(|p| p["role"] == "lead").unwrap().clone();
    assert_eq!(pane(&brain.map("shop").unwrap())["can_return"], true);
    assert_eq!(rows("restart").last().unwrap()["ok"], false);
    // its old settings again: back in its own conversation
    l.core.answer("terminal.run", json!({}));
    assert_eq!(when(&l.change(&k, "lead", json!({"agent": "claude"})).unwrap()), ("next_start", false));
    let s = starter(&k, &l.rt);
    s.return_to("shop", Some("lead"), false).unwrap();
    crate::agent_start::wait_done(&s);
    assert!(started(&l.core).last().unwrap().contains("--resume id-lead"));
}

/// The coding agent of a stopped agent was changed: its old conversation can't go on in the new one.
#[test]
fn a_stopped_agent_with_another_coding_agent_starts_a_new_conversation() {
    let k = three();
    let l = live(&k, &[("lead", "idle"), ("builder", "idle")]);
    brain_of(&k, &l.rt).stop_agent("shop", "lead").unwrap();
    assert_eq!(when(&l.change(&k, "lead", json!({"agent": "codex"})).unwrap()), ("next_start", true));
    let s = starter(&k, &l.rt);
    s.return_to("shop", Some("lead"), false).unwrap();
    crate::agent_start::wait_done(&s);
    no_message_waits();
    let argv = started(&l.core);
    assert!(argv.len() == 1 && argv[0].contains("/bin/codex ") && !argv[0].contains("resume"), "{argv:?}");
    assert!(texts_to(&l.core, "t-new-1")[0].contains("Wait for your next task"));
}

/// The brain stopped after it ended the old terminal: the next one finishes the restart.
#[test]
fn a_restart_cut_short_is_finished_by_the_next_brain() {
    let k = three();
    let l = live(&k, &[("lead", "idle"), ("builder", "idle")]);
    l.change(&k, "lead", json!({"level": "read-only"})).unwrap();
    let file = k.teams.join("shop/changed.json");
    let mut waits = quiet::read_json(&file, Value::Null);
    waits[0]["ending"] = json!(ms());
    quiet::write_json(&file, &waits).unwrap();
    l.rt.stop(LEAD).unwrap();
    l.step(&k);
    let argv = started(&l.core);
    assert!(argv.len() == 1 && argv[0].contains("--resume id-lead"), "{argv:?}");
}

#[test]
fn a_refused_change_keeps_the_old_role() {
    let k = kit_with(
        "[[role]]\nname = \"lead\"\nagent = \"claude\"\njob = \"leads\"\n",
        &[("lead", "Lead.")],
        &["claude"], // no codex
    );
    let l = live(&k, &[("lead", "idle")]);
    let before = files(&k);
    let no = [
        json!({"model": "no such model"}),
        json!({"brief": "  "}),
        json!({"agent": "codex"}),
        json!({"level": "all"}),
        json!({"level": 3}),
        json!({"tools_off": "server:x"}),
        json!({"musician": "kazoo"}),
        json!({"brief": "Good.", "effort": "endless"}),
        json!({"name": "boss"}),
    ];
    for change in no {
        assert!(l.change(&k, "lead", change.clone()).is_err(), "{change}");
        assert_eq!(files(&k), before, "{change}");
        assert!(told(LEAD).is_empty() && rows("tools").is_empty(), "{change}");
    }
    assert!(l.change(&k, "nobody", json!({"level": "safe"})).is_err());
    assert_eq!(l.detail(&k, "lead")["pending"], Value::Null);
}

#[test]
fn undo_puts_the_old_settings_back() {
    let k = three();
    let l = live(&k, &[("lead", "idle")]);
    newteam::set_musician("shop", "lead", "harp", None).unwrap(); // else its first save chooses one
    let before = saved(&k, "lead");
    let change = json!({"level": "read-only", "model": "opus", "brief": "Lead in short steps.", "tools_new": false});
    let id = l.change(&k, "lead", change).unwrap()["id"].as_str().unwrap().to_string();
    assert_ne!(saved(&k, "lead"), before);
    assert_eq!(activity::undo(&id, &l.rt, None, None)["ok"], true);
    assert_eq!(saved(&k, "lead"), before);
    assert!(told(LEAD).is_empty());
    l.step(&k);
    l.untouched("undone before it took effect");

    // undone once the agent has them: it restarts with the old ones
    let id = l.change(&k, "lead", json!({"level": "read-only"})).unwrap()["id"].as_str().unwrap().to_string();
    l.step(&k);
    assert_eq!(started(&l.core).len(), 1);
    assert_eq!(activity::undo(&id, &l.rt, None, None)["ok"], true);
    assert_eq!(l.detail(&k, "lead")["pending"], json!({"restart": true, "new_conversation": false}));
    l.step(&k);
    let argv = started(&l.core);
    assert!(argv.len() == 2 && argv[1].contains("--resume id-lead"), "{argv:?}");
}

#[test]
fn a_stopped_agent_changes_at_its_next_start() {
    let k = three();
    let l = live(&k, &[("lead", "idle"), ("builder", "idle")]);
    brain_of(&k, &l.rt).stop_agent("shop", "lead").unwrap();
    let got = l.change(&k, "lead", json!({"level": "read-only", "brief": "Lead in short steps."})).unwrap();
    assert_eq!(when(&got), ("next_start", false));
    l.step(&k);
    assert!(started(&l.core).is_empty(), "started an agent the person stopped");
    // back in its conversation, which has its old instructions
    let s = starter(&k, &l.rt);
    s.return_to("shop", Some("lead"), false).unwrap();
    crate::agent_start::wait_done(&s);
    let held = told("t-new-1");
    assert!(held.len() == 1 && held[0].ends_with("Lead in short steps."), "{held:?}");
    l.step(&k);
    assert_eq!(started(&l.core).len(), 1, "restarted for settings it has");
}

/// `three`, with a reviewer: the builder sends it its commits, so the lead does not ask for the reviews.
fn with_reviewer() -> Kit {
    let k = three();
    let file = k.teams.join("shop/team.toml");
    let text = std::fs::read_to_string(&file).unwrap();
    let reviews = "name = \"codexer\"\nkind = \"reviewer\"\ncheckout = \"read-only\"";
    std::fs::write(&file, text.replace("name = \"codexer\"", reviews)).unwrap();
    k
}

fn bring_back(k: &Kit, l: &Live, role: &str, fresh: bool) {
    let s = starter(k, &l.rt);
    s.return_to("shop", Some(role), fresh).unwrap();
    crate::agent_start::wait_done(&s);
}

fn held_for(address: &str) -> Vec<Value> {
    quiet::held().into_values().flatten().filter(|n| n["to"] == address).collect()
}

/// The lead is stopped, and the team changes before it is back.
fn changed_while_the_lead_was_stopped(fresh: bool) -> Vec<Value> {
    let k = with_reviewer();
    let l = live(&k, &[("lead", "idle"), ("builder", "idle")]);
    brain_of(&k, &l.rt).stop_agent("shop", "lead").unwrap();
    l.change(&k, "builder", json!({"lines": {"changed": {"report-line": "Tell `{lead}`."}}})).unwrap();
    bring_back(&k, &l, "lead", fresh);
    held_for("t-new-1")
}

/// 27 Dec: the builder's report no longer goes to the reviewer, so its stopped lead has to ask for the reviews again.
#[test]
fn a_stopped_agent_learns_what_the_team_changed_once_it_is_back() {
    let held = changed_while_the_lead_was_stopped(false);
    assert!(held.len() == 1 && held[0].to_string().contains("ask `codexer` to review its commit"), "{held:?}");
}

/// A new conversation starts with all its lines, the changed ones too.
#[test]
fn a_stopped_agent_that_starts_fresh_is_told_nothing_more() {
    let held = changed_while_the_lead_was_stopped(true);
    assert!(held.is_empty(), "{held:?}");
}

/// 27 Dec: a team started by 0.8.0 goes on in conversations that hold 0.8.0's rules.
#[test]
fn a_returning_agent_is_told_once_that_the_rules_changed() {
    let k = with_reviewer();
    let l = live(&k, &[("lead", "idle"), ("builder", "idle")]);
    brain_of(&k, &l.rt).stop_agent("shop", "builder").unwrap();
    from_0_8_0(&["builder"]);
    let back_again = || {
        brain_of(&k, &l.rt).stop_agent("shop", "builder").unwrap();
        bring_back(&k, &l, "builder", false);
    };
    bring_back(&k, &l, "builder", false);
    let held = held_for("t-new-1");
    let report = "When a commit is done, send it to `codexer`";
    assert!(held.len() == 1 && held[0].to_string().contains(report), "{held:?}");
    assert_eq!(entry("builder")["practices"], 5);
    // stopped again before its next task: it still has to read them
    back_again();
    let held = held_for("t-new-2");
    assert!(held.len() == 1 && held[0].to_string().contains(report), "{held:?}");
    quiet::forget_delivered(&held).unwrap();
    back_again();
    assert!(held_for("t-new-3").is_empty());
}

/// Their records as 0.8.0 wrote them: they name no version of the rules.
fn from_0_8_0(roles: &[&str]) {
    let file = quiet::state_dir().join("conversations.json");
    let mut record = quiet::read_json(&file, Value::Null);
    for role in roles {
        record["teams"]["shop"]["roles"][role].as_object_mut().unwrap().remove("practices").unwrap();
    }
    quiet::write_json(&file, &record).unwrap();
}

/// How many messages are held for each of these agents, in the terminal it has now.
fn held_each<const N: usize>(roles: [&str; N]) -> [usize; N] {
    roles.map(|r| held_for(entry(r)["address"].as_str().unwrap()).len())
}

/// The lead and the builder have 0.8.0's rules, codexer the present ones; only the lead is stopped and brought back.
fn held_after_the_lead_alone_returns(fresh: bool) -> [usize; 3] {
    let k = with_reviewer();
    let l = live(&k, &[("lead", "idle"), ("builder", "idle"), ("codexer", "idle")]);
    brain_of(&k, &l.rt).stop_agent("shop", "lead").unwrap();
    from_0_8_0(&["lead", "builder"]);
    bring_back(&k, &l, "lead", fresh);
    assert_eq!(entry("builder")["practices"], 5);
    held_each(["lead", "builder", "codexer"])
}

/// 27 Dec: an app update leaves the team running, so one agent that returns must not be alone with the new rules.
#[test]
fn running_teammates_get_the_new_rules_when_one_agent_returns() {
    assert_eq!(held_after_the_lead_alone_returns(false), [1, 1, 0]);
}

#[test]
fn running_teammates_get_the_new_rules_when_one_agent_starts_fresh() {
    assert_eq!(held_after_the_lead_alone_returns(true), [0, 1, 0]);
}

#[test]
fn a_whole_team_that_returns_is_told_once_each() {
    let k = with_reviewer();
    let agents = ["lead", "builder", "codexer"];
    let l = live(&k, &agents.map(|r| (r, "idle")));
    for r in agents {
        brain_of(&k, &l.rt).stop_agent("shop", r).unwrap();
    }
    from_0_8_0(&agents);
    let s = starter(&k, &l.rt);
    s.return_to("shop", None, false).unwrap();
    crate::agent_start::wait_done(&s);
    assert_eq!(held_each(agents), [1, 1, 1]);
}

#[test]
fn only_the_instrument_is_at_once() {
    let k = three();
    let l = live(&k, &[("lead", "working")]);
    l.edit(LEAD, |r| r["status"] = json!({"state": "working"}));
    assert_eq!(when(&l.change(&k, "lead", json!({"musician": "harp"})).unwrap()), ("now", false));
    assert_eq!(saved(&k, "lead")["musician"], "harp");
    assert_eq!(l.detail(&k, "lead")["pending"], Value::Null);
    l.step(&k);
    l.untouched("its instrument");
}

/// Restarted by hand while a change of its coding agent waits: the new one has no conversation to continue.
#[test]
fn a_restart_by_hand_continues_no_other_coding_agents_conversation() {
    let k = three();
    let l = live(&k, &[("lead", "idle")]);
    l.change(&k, "lead", json!({"agent": "codex"})).unwrap();
    agenttools::restart(&k.teams, &l.rt, "shop", "lead").unwrap();
    crate::comeback::soon("the start", || started(&l.core).len() == 1);
    let argv = started(&l.core);
    assert!(argv[0].contains("/bin/codex ") && !argv[0].contains("resume"), "{argv:?}");
    no_message_waits();
    l.step(&k);
    assert_eq!(started(&l.core).len(), 1, "restarted again");
}

/// Its conversation can't be opened again: it is not ended, and Activity says so once.
#[test]
fn an_agent_that_could_not_go_back_keeps_running() {
    let k = three();
    let l = live(&k, &[("lead", "idle"), ("builder", "idle")]);
    std::fs::remove_dir_all(logs(&k).0).unwrap();
    l.change(&k, "lead", json!({"level": "read-only"})).unwrap();
    l.step(&k);
    l.step(&k);
    l.untouched("its conversation is gone");
    let said = rows("restart");
    assert_eq!((said.len(), &said[0]["ok"]), (1, &json!(false)), "{said:?}");
    assert!(said[0]["reason"].as_str().unwrap().starts_with("It keeps its old settings: lead can't go back"));
    assert_eq!(entry("lead")["cut"], Value::Null);
}

#[test]
fn a_change_keeps_the_agents_that_wait_for_a_sign_in() {
    let k = three();
    let l = live(&k, &[("lead", "idle")]);
    let waits = json!([{"role": "codexer", "for": {"kind": "signin", "agent": "codex"}}]);
    let file = k.teams.join("shop/waiting.json");
    quiet::write_json(&file, &waits).unwrap();
    l.change(&k, "lead", json!({"level": "read-only"})).unwrap();
    assert_eq!(quiet::read_json(&file, Value::Null), waits);
}

/// A server goes on until it is stopped, and would end with the terminal.
#[test]
fn an_agent_with_a_server_in_the_background_is_left_alone() {
    let k = three();
    let l = live(&k, &[("lead", "idle")]);
    let started = json!({"type": "user", "timestamp": ago(79),
        "toolUseResult": {"backgroundTaskId": "bk1", "backgroundOutputPath": ""},
        "message": {"content": [{"type": "tool_result", "tool_use_id": "u1", "content": "Running"}]}});
    let call = calls(80, json!({"command": "npm run dev", "run_in_background": true}));
    log(&k, "id-lead.jsonl", &[asked(&k, 90), call, started, ended(60)]);
    l.change(&k, "lead", json!({"level": "read-only"})).unwrap();
    l.step(&k);
    l.untouched("its server runs");
}

/// A scheduled run ends by itself and no agent of it is started again: its settings are for the next run.
#[test]
fn an_agent_of_a_scheduled_run_gets_its_settings_at_the_next_run() {
    let k = three();
    let l = live(&k, &[("lead", "idle")]);
    quiet::write_json(&quiet::path(&["schedules.json"]), &json!([{"id": "s1", "team": "shop"}])).unwrap();
    assert_eq!(when(&l.change(&k, "lead", json!({"level": "read-only"})).unwrap()), ("next_start", false));
    assert_eq!(l.detail(&k, "lead")["pending"], Value::Null);
    l.step(&k);
    l.untouched("a scheduled run");
    let got = l.change(&k, "lead", json!({"brief": "Lead in short steps."})).unwrap();
    assert_eq!(when(&got), ("next_task", false), "new instructions need no restart");
    assert_eq!(told(LEAD).len(), 1);
}

/// Stop team pressed after the old terminal has ended and before the new one is up, or while that one comes up.
#[test]
fn a_team_stopped_during_a_restart_stays_stopped() {
    for during in ["terminal.kill", "terminal.label"] {
        let k = three();
        let l = live(&k, &[("lead", "idle")]);
        l.change(&k, "lead", json!({"level": "read-only"})).unwrap();
        let all = l.rows.clone();
        l.core.answer_each(during, move |_, p| {
            for r in all.lock().unwrap().iter_mut().filter(|r| r["address"] == p["terminal"]) {
                (r["state"], r["reason"]) = (json!("finished"), json!("killed"));
            }
            comeback::stop_asked("shop");
            json!({})
        });
        l.step(&k);
        let live = l.rows.lock().unwrap().iter().filter(|r| r["state"] == "live").count();
        assert_eq!(live, 0, "{during}: runs in a stopped team");
        let e = entry("lead");
        assert_eq!((&e["cut"], &e["session"], &e["problem"]), (&json!("stopped"), &json!("id-lead"), &Value::Null));
        assert!(rows("restart").is_empty(), "{during}: {:?}", rows("restart"));
        // it has its new settings once it is brought back
        let s = starter(&k, &l.rt);
        s.return_to("shop", None, false).unwrap();
        crate::agent_start::wait_done(&s);
        assert!(started(&l.core).last().unwrap().contains("--resume id-lead"));
    }
}

/// Two starts of one agent would put two programs in one copy.
#[test]
fn an_agent_is_never_started_twice_at_once() {
    let k = three();
    let l = live(&k, &[("lead", "idle")]);
    l.change(&k, "lead", json!({"level": "read-only"})).unwrap();
    let starts = comeback::bringing("shop", &["lead".into()]).unwrap();
    let e = agenttools::restart(&k.teams, &l.rt, "shop", "lead").unwrap_err();
    assert_eq!(e.message, "lead is starting. Try again once it runs.");
    l.step(&k);
    l.untouched("another start of it runs");
    drop(starts);
    l.step(&k);
    assert_eq!(started(&l.core).len(), 1);
}

/// A start can take a minute, and the brain's loop also sends messages and watches daily limits.
#[test]
fn a_restart_does_not_hold_up_the_loop() {
    let k = three();
    let l = live(&k, &[("lead", "idle")]);
    l.change(&k, "lead", json!({"level": "read-only"})).unwrap();
    let (all, wait) = (l.rows.clone(), std::time::Duration::from_millis(1500));
    l.core.answer_each("terminal.run", move |n, p| {
        std::thread::sleep(wait);
        let address = format!("t-new-{n}");
        all.lock().unwrap().push(json!({"address": address, "state": "live", "created_ms": 5000 + n,
            "cwd": p["cwd"], "labels": p["labels"], "argv": p["argv"], "status": {"state": "idle"},
            "report_ms": 1000, "draft": false}));
        json!({ "address": address })
    });
    let brain = Arc::new(brain_of(&k, &l.rt));
    let began = std::time::Instant::now();
    brain.give_settings_aside();
    brain.give_settings_aside();
    assert!(began.elapsed() < wait, "the loop waited {:?}", began.elapsed());
    crate::comeback::soon("the restart", || !rows("restart").is_empty());
    assert_eq!(started(&l.core).len(), 1);
}

/// Brought back a moment ago: a restart now would lose the message that tells it to carry on.
#[test]
fn an_agent_that_still_has_to_be_told_to_carry_on_is_left_alone() {
    let k = three();
    let l = live(&k, &[("lead", "idle")]);
    l.change(&k, "lead", json!({"level": "read-only"})).unwrap();
    let (session, sock) = (&l.rt.session, &l.rt.sock);
    let owed = json!({"session": session, "sock": sock, "address": LEAD, "folder": k.teams.join("shop"),
        "role": "lead", "task": null, "goal": false, "cont": false, "trusted": true, "since_ms": ms(), "sent": false,
        "text": "Carry on from where you were."});
    let pending = quiet::state_dir().join("briefs/.pending/pending.json");
    quiet::write_json(&pending, &json!({format!("{session}|{}|{LEAD}", sock.display()): owed})).unwrap();
    brain_of(&k, &l.rt).give_settings();
    l.untouched("its message to carry on has not gone in");
    quiet::write_json(&pending, &json!({})).unwrap();
    l.step(&k);
    assert_eq!(started(&l.core).len(), 1, "once it has the message");
}

#[test]
fn a_change_while_the_agent_restarts_is_refused() {
    let k = three();
    let l = live(&k, &[("lead", "idle")]);
    l.change(&k, "lead", json!({"level": "read-only"})).unwrap();
    let file = k.teams.join("shop/changed.json");
    let mut waits = quiet::read_json(&file, Value::Null);
    waits[0]["ending"] = json!(ms());
    quiet::write_json(&file, &waits).unwrap();
    let before = files(&k);
    let e = l.change(&k, "lead", json!({"level": "trusted"})).unwrap_err();
    assert_eq!(e, "lead is starting with its changed settings. Try again in a moment.");
    assert_eq!(files(&k), before);
}

/// One line of the agent's instructions changed: it goes on, and reads all of them again at its next task.
#[test]
fn a_changed_line_is_told_with_the_whole_text() {
    let k = three();
    let l = live(&k, &[("lead", "idle"), ("builder", "idle")]);
    let lines =
        json!({"changed": {"refusal": "Say what was refused."}, "added": ["Write commit messages in English."]});
    let got = l.change(&k, "lead", json!({ "lines": lines })).unwrap();
    assert_eq!(when(&got), ("next_task", false));
    l.step(&k);
    l.untouched("only its instructions changed");
    let text = &told(LEAD)[0];
    for part in ["Lead.", "- Say what was refused.", "- Write commit messages in English."] {
        assert!(text.contains(part), "{part}: {text}");
    }
    assert!(!text.contains("do not get the same result another way"), "{text}");
    assert_eq!((&l.detail(&k, "lead")["lines"], &saved(&k, "lead")["lines"]), (&lines, &lines));
    let id = got["id"].as_str().unwrap();
    assert_eq!(activity::undo(id, &l.rt, None, None)["ok"], true);
    assert_eq!((told(LEAD).len(), &saved(&k, "lead")["lines"]), (0, &Value::Null), "it had not read it");
    assert!(l.change(&k, "lead", json!({"lines": {"added": [1]}})).is_err());
}

/// Settings › Team rules: a role's text reaches its running agents, in the place of the earlier default only.
#[test]
fn the_text_of_a_role_reaches_its_running_agents() {
    let k = three();
    let l = live(&k, &[("lead", "idle"), ("builder", "idle")]);
    let set = |v: Value| activity::change_lines("builder", &v, &l.rt, None, None);
    let default = || settings::load(None)["lines"]["builder"].clone();
    let own = json!({"changed": {"cores": "Use 2 cores."}, "added": []});
    l.change(&k, "builder", json!({ "lines": own })).unwrap();
    let english = json!({"changed": {"cores": "Use 4 cores."}, "added": ["Write commit messages in English."]});
    let in_the_way = quiet::path(&["held.tmp"]); // what is written first, beside held.json, is a folder
    std::fs::create_dir_all(&in_the_way).unwrap();
    let e = set(english.clone()).unwrap_err().message;
    assert!(e.starts_with("builder couldn't be told, so the text stays as it was: "), "{e}");
    assert_eq!((default(), &saved(&k, "builder")["lines"], rows("lines").len()), (Value::Null, &own, 0));
    std::fs::remove_dir(&in_the_way).unwrap();

    let row = set(english.clone()).unwrap();
    assert_eq!(default(), english);
    let both = json!({"changed": {"cores": "Use 2 cores."}, "added": ["Write commit messages in English."]});
    assert_eq!((&saved(&k, "builder")["lines"], &saved(&k, "lead")["lines"]), (&both, &Value::Null));
    assert_eq!(agenttools::waiting(), 1, "the builder, once");
    assert_eq!(rows("lines")[0]["title"], "Changed the instructions for new builders");
    assert_eq!(rows("tools").len(), 1, "the row of its own change only");
    assert_eq!(activity::undo(row["id"].as_str().unwrap(), &l.rt, None, None)["ok"], true);
    assert_eq!((default(), &saved(&k, "builder")["lines"]), (Value::Null, &own));
    l.untouched("only its instructions changed");
}

/// An agent added without lines, as an assistant does, starts with those of its role.
#[test]
fn a_new_agent_gets_the_lines_of_its_role() {
    let k = three();
    let mine = json!({"changed": {}, "added": ["Write commit messages in English."]});
    settings::set_value("lines.builder", &mine, None).unwrap();
    let role = |more: Value| {
        let mut r = json!({"name": "builder-2", "kind": "builder"});
        r.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        newteam::default_lines(&mut r);
        r["lines"].clone()
    };
    assert_eq!(role(json!({})), mine);
    assert_eq!(role(json!({"lines": {"added": []}})), json!({"added": []}), "the person took them out");
    assert_eq!(role(json!({"name": "docs", "kind": null})), Value::Null);
    assert!(settings::check("lines.writer", &mine).is_err() && settings::check("lines.builder", &json!("x")).is_err());
    settings::set_value("lines.builder", &Value::Null, None).unwrap();
    assert!(settings::load(None).get("lines").is_none());
    drop(k);
}

/// The panel asks what an agent would read with a setting that is not saved yet.
#[test]
fn the_lines_of_a_saved_agent_are_read_for_another_level() {
    let k = three();
    own_teams(&k);
    let ids = |p: Value| -> Vec<String> {
        let got = newteam::lines(&p, &k.teams).unwrap();
        got["lead"]["lines"].as_array().unwrap().iter().map(|l| l["id"].as_str().unwrap().into()).collect()
    };
    assert!(!ids(json!({"team": "shop"})).contains(&"merge".to_string()));
    assert!(ids(json!({"team": "shop", "role": "lead", "change": {"level": "full"}})).contains(&"merge".to_string()));
}
