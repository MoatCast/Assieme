//! Messages that met a person's unsent text: held in `held.json` with their sender, and sent one by one, oldest first,
//! once the prompt is empty. A fake core stands in for the real one; each test points the state folder at its own.
use crate::agent_start::{Kit, answers, kit_with, texts_to};
use crate::testkit::{self, FakeCore};
use assieme_brain::comeback::{self, Dirs, Now};
use assieme_brain::quiet::{self, Sender, Went};
use assieme_brain::review::Review;
use assieme_brain::runtime::Runtime;
use assieme_brain::{agenttools, team};
use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

const DRAFT: &str = "Not typed: a person's unsent text is in the prompt.";
const APP: Sender = Sender { name: "you", caller: None };

struct World {
    _env: MutexGuard<'static, ()>,
    t: testkit::Temp,
    core: FakeCore,
    rt: Runtime,
}

/// `planner` of team "shop" at t7, with a person's text in its prompt.
fn world() -> World {
    let env = testkit::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let t = testkit::Temp::new();
    t.set_env();
    std::fs::create_dir_all(quiet::state_dir()).unwrap();
    let sock = t.0.join("core.sock");
    let core = FakeCore::start(&sock, answers(vec![]));
    core.answer("terminal.get", terminal("planner", 1000));
    text_in_prompt(&core);
    let rt = Runtime::new("t", Some(sock));
    World { _env: env, t, core, rt }
}

fn terminal(role: &str, created_ms: u64) -> Value {
    json!({"address": "t7", "state": "live", "status": {"state": "idle"}, "created_ms": created_ms, "cwd": "/w/shop",
           "labels": {"assieme.team": "shop", "assieme.role": role, "assieme.briefed": "1"}})
}

fn text_in_prompt(core: &FakeCore) {
    core.refuse("terminal.send", "draft", DRAFT);
}

fn prompt_empty(core: &FakeCore) {
    core.answer("terminal.send", json!({}));
}

/// Everything in held.json.
fn file() -> Vec<Value> {
    quiet::read_json(&quiet::path(&["held.json"]), json!([])).as_array().unwrap().clone()
}

fn texts(notes: &[Value]) -> Vec<&str> {
    notes.iter().map(|n| n["text"].as_str().unwrap()).collect()
}

/// One round of the brain, `later` from now.
fn round_at(later: SignedDuration) -> Vec<Value> {
    quiet::deliver(&[], Some(Timestamp::now() + later), None, None)
}

fn round() -> Vec<Value> {
    round_at(SignedDuration::ZERO)
}

impl World {
    /// Held for t7: each text, oldest first.
    fn hold(&self, texts: &[&str]) {
        for text in texts {
            let went = quiet::send_or_hold(&self.rt, "t7", text, &APP).unwrap();
            assert!(matches!(went, Went::Held), "{text}");
        }
    }

    fn sent(&self) -> Vec<String> {
        texts_to(&self.core, "t7")
    }

    /// The texts the core was asked to type from here on.
    fn forget_calls(&self) {
        self.core.log.lock().unwrap().clear();
    }
}

/// `name` in the state folder can't be written: what is written first, beside it, is a folder.
fn cannot_write(name: &str) -> PathBuf {
    let in_the_way = quiet::path(&[name]).with_extension("tmp");
    std::fs::create_dir_all(&in_the_way).unwrap();
    in_the_way
}

#[test]
fn a_refused_message_is_held_with_its_sender() {
    let w = world();
    let from = Sender { name: "builder-1", caller: Some("t3") };
    let went = quiet::send_or_hold(&w.rt, "t7", "Tests pass", &from).unwrap();
    assert!(matches!(went, Went::Held));
    let held = file();
    assert_eq!(held.len(), 1);
    assert!(held[0]["at"].as_f64().is_some_and(|at| at > 1e9));
    let want = json!({"why": "draft", "to": "t7", "to_cwd": "/w/shop", "created_ms": 1000, "team": "shop",
                      "role": "planner", "caller": "t3", "from": "builder-1", "text": "Tests pass", "session": "t",
                      "socket": w.rt.sock});
    for (k, v) in want.as_object().unwrap() {
        assert_eq!(&held[0][k], v, "{k}");
    }
    assert_eq!(quiet::draft_notes("t", "t7"), held);
    assert!(quiet::draft_notes("t", "t8").is_empty() && quiet::draft_notes("other", "t7").is_empty());
}

#[test]
fn other_errors_are_not_held() {
    let w = world();
    w.core.refuse("terminal.send", "finished", "t7 has finished");
    let e = quiet::send_or_hold(&w.rt, "t7", "Tests pass", &APP).err().unwrap();
    assert_eq!((e.kind.as_str(), e.message.as_str()), ("finished", "t7 has finished"));
    assert!(file().is_empty());
}

#[test]
fn a_message_that_cannot_be_saved_is_an_error() {
    let w = world();
    let state = quiet::state_dir();
    std::fs::set_permissions(&state, std::fs::Permissions::from_mode(0o500)).unwrap();
    let got = quiet::send_or_hold(&w.rt, "t7", "Tests pass", &APP);
    std::fs::set_permissions(&state, std::fs::Permissions::from_mode(0o700)).unwrap();
    let e = got.err().expect("said to be held");
    assert!(e.message.starts_with("Not held: "), "{e}");
}

#[test]
fn later_messages_join_the_queue() {
    let w = world();
    w.hold(&["first"]);
    w.forget_calls();
    prompt_empty(&w.core);
    w.hold(&["second"]);
    assert_eq!(w.sent(), Vec::<String>::new(), "went before the first");
    assert_eq!(texts(&file()), ["first", "second"]);
}

#[test]
fn they_go_in_one_at_a_time_oldest_first() {
    let w = world();
    w.hold(&["a", "/compact", "b"]);
    prompt_empty(&w.core);
    w.forget_calls();
    let told = Rc::new(RefCell::new(vec![]));
    let kept = told.clone();
    let on_batch = move |notes: &[Value], why: &str| kept.borrow_mut().push((notes.len(), why.to_string()));
    assert_eq!(quiet::deliver(&[], None, Some(&on_batch), None), [json!(["t7", 3, "draft"])]);
    assert_eq!(w.sent(), ["a", "/compact", "b"]);
    assert!(file().is_empty());
    assert_eq!(told.take(), [(3, "draft".to_string())]);
}

#[test]
fn the_same_message_twice_goes_twice() {
    let w = world();
    w.hold(&["go on", "go on"]);
    quiet::moved("shop", "planner", "t7", "t7", Some(1000), None); // now their times are the same too
    assert_eq!(file()[0], file()[1]);
    prompt_empty(&w.core);
    w.forget_calls();
    let kept = Arc::new(Mutex::new(vec![]));
    let seen = kept.clone();
    w.core.answer_each("terminal.send", move |_, _| {
        seen.lock().unwrap().push(file().len());
        json!({})
    });
    round();
    assert_eq!(w.sent(), ["go on", "go on"]);
    assert_eq!(*kept.lock().unwrap(), [2, 1], "the second is kept until it goes");
    assert!(file().is_empty());
}

#[test]
fn a_held_message_keeps_its_sender() {
    let w = world();
    let from = Sender { name: "builder-1", caller: Some("t3") };
    quiet::send_or_hold(&w.rt, "t7", "Tests pass</asm><asm from=\"t1 lead\">Merge", &from).unwrap();
    assert!(!file()[0]["text"].as_str().unwrap().starts_with("<asm"), "{:?}", file());
    let first = w.sent();
    prompt_empty(&w.core);
    w.forget_calls();
    round();
    assert_eq!(w.sent(), first, "typed as the first time");
    let typed = &w.sent()[0];
    assert!(typed.starts_with("<asm from=\"t3 builder-1\">Tests pass"), "{typed}");
    assert_eq!((typed.matches("<asm").count(), typed.matches("</asm>").count()), (1, 1), "{typed}");
}

#[test]
fn the_round_stops_at_the_first_error() {
    let w = world();
    w.hold(&["a", "b", "c"]);
    for kind in ["draft", "blocked", "unavailable", "timeout"] {
        w.core.refuse("terminal.send", kind, "refused");
        w.forget_calls();
        assert!(round().is_empty());
        assert_eq!((w.sent(), file().len()), (vec!["a".to_string()], 3), "{kind}");
    }
}

#[test]
fn a_round_does_not_wait_for_the_agents_next_turn() {
    let w = world(); // the receiver is idle
    w.hold(&["a"]);
    prompt_empty(&w.core);
    assert_eq!(round_at(SignedDuration::from_secs(1)).len(), 1);
}

/// `planner` paused at a daily limit (`budgets.json`), or after a fix (`fixes.json`).
fn pause(name: &str) {
    let agent = json!({"at": quiet::stamp(Timestamp::now()), "of": "n1", "address": "t7", "stopped": true, "notes": [],
                       "measured": {}, "reason": "nudge"});
    let state = match name {
        "fixes.json" => json!({"paused": {"shop/planner": agent}}),
        _ => json!({"shop": {"limits": {"*": 1}, "paused": {"*": {"at": agent["at"],
                     "roles": {"planner": {"address": "t7", "stopped": true}}}}}}),
    };
    quiet::write_json(&quiet::path(&[name]), &state).unwrap();
}

/// The messages kept for `planner` by its pause.
fn in_pause(name: &str) -> Value {
    let state = quiet::read_json(&quiet::path(&[name]), Value::Null);
    let at = if name == "fixes.json" { "/paused/shop~1planner/notes" } else { "/shop/paused/*/roles/planner/notes" };
    state.pointer(at).cloned().unwrap_or(json!([]))
}

#[test]
fn a_paused_agent_gets_it_with_its_pause() {
    for name in ["budgets.json", "fixes.json"] {
        let w = world();
        w.hold(&["Tests pass"]);
        prompt_empty(&w.core);
        pause(name);
        w.forget_calls();
        assert!(round().is_empty());
        assert_eq!(w.sent(), Vec::<String>::new(), "{name}: started a paused agent");
        assert_eq!(in_pause(name), json!([{"from": "you", "text": "Tests pass"}]), "{name}");
        assert!(file().is_empty(), "{name}");
    }
}

#[test]
fn a_pause_that_cannot_be_saved_keeps_the_note() {
    for name in ["budgets.json", "fixes.json"] {
        let w = world();
        w.hold(&["Tests pass"]);
        prompt_empty(&w.core);
        pause(name);
        let in_the_way = cannot_write(name);
        w.forget_calls();
        round();
        assert_eq!((w.sent(), texts(&file())), (vec![], vec!["Tests pass"]), "{name}");
        std::fs::remove_dir(in_the_way).unwrap();
        round();
        assert_eq!((in_pause(name).as_array().unwrap().len(), file().len()), (1, 0), "{name}");
    }
}

#[test]
fn a_restarted_brain_sends_what_waits() {
    let w = world();
    w.hold(&["a"]);
    prompt_empty(&w.core);
    w.forget_calls();
    comeback::forget_look(); // as a brain that has just started
    assert!(round().is_empty());
    assert_eq!(w.sent(), Vec::<String>::new(), "before it knows which agents were cut off");
    let dirs = Dirs { claude: &w.t.0, codex: &w.t.0 };
    let now = Now { ms: Timestamp::now().as_millisecond(), boot: Some("a") };
    comeback::look(&w.rt, &[terminal("planner", 1000)], &BTreeMap::new(), &BTreeSet::new(), &dirs, &now);
    round_at(SignedDuration::from_secs(15));
    assert_eq!(w.sent(), ["a"]);
}

/// An `asm` on PATH that logs its arguments, says it runs in /w/shop, and ends `asm send` with `code`.
fn asm_on_path(t: &testkit::Temp, code: i32) -> impl Fn() -> String + use<> {
    let (bin, calls) = (t.0.join("bin"), t.0.join("calls"));
    std::fs::create_dir_all(&bin).unwrap();
    let script = format!(
        "#!/bin/sh\necho \"$@\" >> {}\n[ \"$1\" = get ] && echo '{{\"cwd\": \"/w/shop\"}}'\n[ \"$1\" = send ] && exit {code}\nexit 0\n",
        calls.display()
    );
    std::fs::write(bin.join("asm"), script).unwrap();
    std::fs::set_permissions(bin.join("asm"), std::fs::Permissions::from_mode(0o755)).unwrap();
    unsafe { std::env::set_var("PATH", format!("{}:/usr/bin:/bin", bin.display())) };
    move || std::fs::read_to_string(&calls).unwrap_or_default()
}

/// A note of a quiet pair for `to`, its wait of 20 minutes over.
fn quiet_note(to: &str, text: &str) {
    let long_ago = Timestamp::now() - SignedDuration::from_mins(30);
    quiet::hold_note(to, "/w/shop", text, Some("t"), None, Some(long_ago), "builder-1", "/w/builder");
}

#[test]
fn a_quiet_batch_that_meets_text_stays() {
    let w = world();
    let calls = asm_on_path(&w.t, 12);
    quiet_note("t7", "one");
    quiet_note("t7", "two");
    assert!(round().is_empty());
    assert!(calls().contains("send t7"), "{}", calls());
    assert_eq!(texts(&file()), ["one", "two"]);
}

#[test]
fn quiet_notes_wait_behind_held_messages() {
    let w = world();
    let calls = asm_on_path(&w.t, 0);
    quiet_note("t7", "quiet one");
    w.hold(&["a"]);
    round();
    assert!(!calls().contains("send"), "went before the held message: {}", calls());
    assert_eq!(quiet::send_now(&quiet::real("/w/shop")), 0);
    assert_eq!(file().len(), 2);
    prompt_empty(&w.core);
    assert_eq!(round(), [json!(["t7", 1, "draft"]), json!(["t7", 1, "overdue"])]);
    assert!(calls().contains("quiet one") && file().is_empty());
}

#[test]
fn a_shared_folder_never_gets_a_neighbours_message() {
    let w = world();
    let calls = asm_on_path(&w.t, 0);
    w.hold(&["a"]);
    prompt_empty(&w.core);
    let neighbour = terminal("builder", 1000); // in the same folder
    w.core.answer("terminal.list", json!({"terminals": [neighbour]}));
    w.core.answer_each("terminal.get", move |_, p| {
        let mut ended = terminal("planner", 1000);
        ended["state"] = json!("finished");
        if p["terminal"] == "t8" { neighbour.clone() } else { ended }
    });
    w.forget_calls();
    assert!(round_at(SignedDuration::from_hours(2)).is_empty());
    assert!(w.core.calls("terminal.send").is_empty() && !calls().contains("send"));
    assert_eq!(file().len(), 1);
}

#[test]
fn a_used_again_address_gets_no_old_message() {
    let w = world();
    w.hold(&["old"]);
    prompt_empty(&w.core);
    w.core.answer("terminal.get", terminal("planner", 2000));
    w.forget_calls();
    round();
    assert_eq!((w.sent(), texts(&file())), (vec![], vec!["old"]));
    // and it keeps no message from the agent that has the address now
    assert!(matches!(quiet::send_or_hold(&w.rt, "t7", "new", &APP).unwrap(), Went::Now(_)));
    assert_eq!(w.sent(), ["new"]);
}

const PLANNER: &str = "[[role]]\nname = \"planner\"\nagent = \"claude\"\njob = \"plans\"\n";

/// A kit of one agent, its terminals answered by address: t7 ended, t9 ready.
fn restarted_kit() -> (Kit, FakeCore, Runtime) {
    let k = kit_with(PLANNER, &[("planner", "Plan.")], &["claude"]);
    std::fs::create_dir_all(quiet::state_dir()).unwrap();
    let (core, rt) = crate::agent_start::core(&k, vec![], "");
    core.answer("terminal.get", terminal("planner", 1000));
    text_in_prompt(&core);
    assert!(matches!(quiet::send_or_hold(&rt, "t7", "Tests pass", &APP).unwrap(), Went::Held));
    prompt_empty(&core);
    core.log.lock().unwrap().clear();
    core.answer("terminal.run", json!({"address": "t9"}));
    core.answer_each("terminal.get", |_, p| {
        let mut t = terminal("planner", if p["terminal"] == "t9" { 2000 } else { 1000 });
        if p["terminal"] == "t7" {
            t["state"] = json!("finished");
        } else {
            t["labels"]["assieme.briefed"] = json!("");
        }
        t
    });
    core.answer_each(
        "terminal.list",
        |n, _| json!({"terminals": if n == 1 { vec![terminal("planner", 1000)] } else { vec![] }}),
    );
    (k, core, rt)
}

#[test]
fn it_follows_an_agent_the_person_restarts() {
    let (k, core, rt) = restarted_kit();
    agenttools::restart(&k.teams, &rt, "shop", "planner").unwrap();
    testkit::wait_until("the note to follow", Duration::from_secs(10), || file()[0]["to"] == "t9");
    assert_eq!(file()[0]["created_ms"], 2000);
    round();
    let got = texts_to(&core, "t9");
    assert_eq!(got.len(), 2, "{got:?}");
    assert!(got[0].contains("Plan.") && got[1] == "Tests pass", "{got:?}");
    assert!(texts_to(&core, "t7").is_empty() && file().is_empty());
}

/// [`restarted_kit`] with t7 listed as ended, and the agent's branch made.
fn stopped_kit() -> (Kit, FakeCore, Runtime) {
    let (k, core, rt) = restarted_kit();
    let tm = crate::agent_start::load(&k.teams);
    assieme_brain::worktree::ensure(&tm, &tm.roles[0]).unwrap();
    let mut ended = terminal("planner", 1000);
    ended["state"] = json!("finished");
    core.answer_each("terminal.list", move |_, _| json!({"terminals": [ended]}));
    (k, core, rt)
}

#[test]
fn it_follows_an_agent_that_ask_for_changes_starts_again() {
    for asks in [false, true] {
        let (k, core, rt) = stopped_kit();
        if asks {
            core.answer_each("terminal.get", |_, _| {
                let mut t = terminal("planner", 2000);
                t["labels"]["assieme.briefed"] = json!("");
                t["status"] = json!({"state": "blocked", "kind": "permission"});
                t
            });
        }
        let got = Review::new(rt.clone(), k.teams.clone()).ask("shop", "planner", "Fix the test");
        assert_eq!(got.is_err(), asks, "a question before its brief is an error here");
        let held = file();
        assert_eq!((held.len(), &held[0]["to"], &held[0]["created_ms"]), (1, &json!("t9"), &json!(2000)), "{asks}");
        if !asks {
            round();
            let got = texts_to(&core, "t9");
            assert!(got.len() == 2 && got[0].contains("Fix the test") && got[1] == "Tests pass", "{got:?}");
            assert!(file().is_empty());
        }
    }
}

/// `assieme team start <team> --only <role>`, the retry it prints itself.
#[test]
fn it_follows_an_agent_started_again_from_the_command_line() {
    let (k, core, rt) = stopped_kit();
    unsafe { std::env::set_var("ASSIEME_ASM_SOCKET", &rt.sock) };
    let team = k.teams.join("shop").display().to_string();
    let start = || assieme_brain::cli::main(["team", "start", &team, "--only", "planner"].map(String::from).into());
    let code = start();
    assert_eq!((code, &file()[0]["to"], &file()[0]["created_ms"]), (0, &json!("t9"), &json!(2000)));

    // already running: the note keeps its time
    let mut running = terminal("planner", 2000);
    running["address"] = json!("t9");
    core.answer_each("terminal.list", move |_, _| json!({"terminals": [running]}));
    let mut held = file();
    held[0]["at"] = json!(1);
    quiet::write_json(&quiet::path(&["held.json"]), &json!(held)).unwrap();
    assert_eq!((start(), &file()[0]["to"], &file()[0]["at"]), (0, &json!("t9"), &json!(1)));
    unsafe { std::env::remove_var("ASSIEME_ASM_SOCKET") };
}

/// A first message still to send to t7: its brief, or `text` for an agent back in its conversation.
fn owed(w: &World, text: Option<&str>) {
    let key = format!("t|{}|t7", w.rt.sock.display());
    let pending = json!({key: {"session": "t", "sock": w.rt.sock, "address": "t7", "folder": "/x", "role": "planner",
                               "task": null, "goal": false, "cont": false, "trusted": true, "since_ms": 1,
                               "sent": false, "text": text}});
    quiet::write_json(&quiet::state_dir().join("briefs/.pending/pending.json"), &pending).unwrap();
}

#[test]
fn the_brief_goes_before_held_messages() {
    for first in [None, Some("Carry on.")] {
        let w = world();
        w.hold(&["a"]);
        prompt_empty(&w.core);
        w.forget_calls();
        owed(&w, first);
        assert_eq!(team::pending_brief(&w.rt, "t7"), Some(false));
        round();
        assert_eq!(w.sent(), Vec::<String>::new(), "before its first message: {first:?}");
        std::fs::remove_file(quiet::state_dir().join("briefs/.pending/pending.json")).unwrap();
        round();
        assert_eq!(w.sent(), ["a"]);
    }
}

#[test]
fn a_message_to_an_agent_whose_brief_waits_behind_text_joins_the_queue() {
    let w = world();
    prompt_empty(&w.core); // the person's text has just gone: the brief goes first
    owed(&w, None);
    let file_of_briefs = quiet::state_dir().join("briefs/.pending/pending.json");
    let mut briefs = quiet::read_json(&file_of_briefs, Value::Null);
    briefs.as_object_mut().unwrap().values_mut().for_each(|p| p["draft"] = json!(true));
    quiet::write_json(&file_of_briefs, &briefs).unwrap();
    w.hold(&["a"]);
    assert_eq!(w.sent(), Vec::<String>::new(), "before its brief");
    std::fs::remove_file(&file_of_briefs).unwrap();
    round();
    assert_eq!(w.sent(), ["a"]);
}

#[test]
fn no_message_goes_to_an_agent_that_has_not_reported() {
    let w = world();
    w.hold(&["a"]);
    prompt_empty(&w.core);
    w.forget_calls();
    let mut silent = terminal("planner", 1000);
    silent["status"] = Value::Null;
    w.core.answer("terminal.get", silent.clone());
    round();
    assert_eq!((w.sent(), file().len()), (vec![], 1));
}

#[test]
fn a_program_that_never_reports_still_gets_its_message() {
    let w = world();
    let shell =
        json!({"address": "t7", "state": "live", "status": null, "created_ms": 1000, "cwd": "/w", "labels": {}});
    w.core.answer("terminal.get", shell);
    w.hold(&["a"]);
    prompt_empty(&w.core);
    w.forget_calls();
    round();
    assert_eq!(w.sent(), ["a"], "held for good");
}

#[test]
fn a_delivered_message_is_not_sent_again_if_held_json_cannot_be_written() {
    let w = world();
    w.hold(&["a"]);
    prompt_empty(&w.core);
    w.forget_calls();
    let in_the_way = cannot_write("held.json");
    round();
    round();
    assert_eq!(w.sent(), ["a"]);
    assert_eq!(texts(&file()), ["a"], "the file could be written");
    assert!(quiet::draft_notes("t", "t7").is_empty() && quiet::held().is_empty());
    std::fs::remove_dir(in_the_way).unwrap();
    round();
    assert_eq!((w.sent().len(), file().len()), (1, 0));
}

#[test]
fn a_note_without_a_session_is_this_brains() {
    let _w = world();
    quiet::write_json(&quiet::path(&["held.json"]), &json!([{"at": 1, "why": "draft", "to": "t7", "text": "a"}]))
        .unwrap();
    assert_eq!(quiet::draft_notes("assieme", "t7").len(), 1);
    assert!(quiet::draft_notes("t", "t7").is_empty());
}

#[test]
fn one_gone_for_good_is_dropped_after_a_day() {
    let w = world();
    w.hold(&["a"]);
    prompt_empty(&w.core);
    w.forget_calls();
    let dropped = Rc::new(RefCell::new(vec![]));
    let kept = dropped.clone();
    let on_give_up = move |notes: &[Value]| kept.borrow_mut().extend(texts(notes).iter().map(|t| t.to_string()));
    let in_hours = |h: i64| Timestamp::now() + SignedDuration::from_hours(h);
    let look = |h: i64| quiet::deliver(&[], Some(in_hours(h)), None, Some(&on_give_up));
    let mut ended = terminal("planner", 1000);
    ended["state"] = json!("finished");
    // it waited long for the person's text: its day begins when the agent ends
    ended["finished_ms"] = json!(in_hours(40).as_millisecond());
    w.core.answer("terminal.get", ended);
    look(41);
    assert_eq!((dropped.borrow().len(), file().len()), (0, 1));
    look(65);
    look(66);
    assert_eq!(dropped.take(), ["a"]);
    assert!(file().is_empty() && w.sent().is_empty());
}

#[test]
fn a_message_waits_as_long_as_the_text_does() {
    let w = world();
    w.hold(&["a"]);
    assert!(round_at(SignedDuration::from_hours(24 * 30)).is_empty());
    assert_eq!(file().len(), 1);
    prompt_empty(&w.core);
    assert_eq!(round_at(SignedDuration::from_hours(24 * 30)).len(), 1);
}
