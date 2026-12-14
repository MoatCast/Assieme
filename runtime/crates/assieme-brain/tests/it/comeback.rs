//! Bringing back a team that was cut off (design of 14 December 2026): which agents ran, in which conversation, and
//! whether they were stopped or cut off.
use crate::agent_start::{self, Kit, REVIEW, core, kit_with, load, texts_to};
use crate::testkit;
use assieme_brain::comeback::{self, Cause, Dirs, Now};
use assieme_brain::runtime::Runtime;
use assieme_brain::signals::{Event, Signal, Signals};
use assieme_brain::team::{Back, First};
use assieme_brain::{agenttools, budget, fixes, preset, quiet, team, worktree};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::MutexGuard;
use std::time::Duration;

struct World {
    _env: MutexGuard<'static, ()>,
    t: testkit::Temp,
    rt: Runtime,
}

fn world() -> World {
    let env = testkit::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let t = testkit::Temp::new();
    t.set_env();
    let rt = Runtime::new("t", Some(t.0.join("core.sock")));
    World { _env: env, t, rt }
}

fn ms() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

/// A `terminal.list` row of team "shop".
fn row(role: &str, address: &str, state: &str, reason: &str, run: &str) -> Value {
    json!({"address": address, "state": state, "reason": reason, "created_ms": 1000, "cwd": format!("/w/{role}"),
           "labels": {"assieme.team": "shop", "assieme.role": role, "assieme.kind": "claude", "assieme.run": run,
                      "assieme.briefed": "1"}})
}

fn alive(role: &str, address: &str) -> Value {
    row(role, address, "live", "", "1")
}

fn dead(role: &str, address: &str, reason: &str) -> Value {
    row(role, address, "finished", reason, "1")
}

impl World {
    fn claude(&self) -> PathBuf {
        self.t.0.join("claude")
    }

    fn codex(&self) -> PathBuf {
        self.t.0.join("codex")
    }

    fn look(&self, boot: &str, rows: &[Value]) {
        self.look_at(ms(), boot, rows, "working", &[]);
    }

    /// One look at `rows`, as listed at `at`, every live agent in `state`.
    fn look_at(&self, at: i64, boot: &str, rows: &[Value], state: &str, scheduled: &[&str]) {
        let mut views: BTreeMap<String, Value> = BTreeMap::new();
        for r in rows.iter().filter(|r| r["state"] == "live") {
            let l = &r["labels"];
            let view = views.entry(l["assieme.team"].as_str().unwrap().into()).or_insert(json!({"panes": []}));
            view["panes"].as_array_mut().unwrap().push(json!({"role": l["assieme.role"], "address": r["address"],
                "state": state, "agent": l["assieme.kind"], "briefed": l["assieme.briefed"] == "1"}));
        }
        let (claude, codex) = (self.claude(), self.codex());
        let scheduled: BTreeSet<String> = scheduled.iter().map(|s| s.to_string()).collect();
        let (dirs, now) = (Dirs { claude: &claude, codex: &codex }, Now { ms: at, boot: Some(boot) });
        comeback::look(&self.rt, rows, &views, &scheduled, &dirs, &now);
    }

    /// A lead at t1 seen live, then the brain's first look after it starts again, with `after`.
    fn cut(&self, before: &str, boot: &str, after: &[Value]) {
        self.look(before, &[alive("lead", "t1")]);
        comeback::forget_look();
        self.look(boot, after);
    }

    /// A Claude Code log of conversation `id` in `folder`.
    fn claude_log(&self, folder: &str, id: &str, entrypoint: &str) {
        let dir = self.claude().join(folder.replace('/', "-"));
        std::fs::create_dir_all(&dir).unwrap();
        let rows = [json!({"type": "summary"}), json!({"type": "user", "entrypoint": entrypoint, "cwd": folder})];
        std::fs::write(dir.join(format!("{id}.jsonl")), rows.map(|r| format!("{r}\n")).concat()).unwrap();
    }

    fn codex_log(&self, folder: &str, id: &str, source: Value) {
        let dir = self.codex().join("2026/12/14");
        std::fs::create_dir_all(&dir).unwrap();
        let row = json!({"type": "session_meta", "payload": {"id": id, "cwd": folder, "source": source}});
        std::fs::write(dir.join(format!("rollout-2026-12-14T10-00-00-{id}.jsonl")), format!("{row}\n")).unwrap();
    }
}

/// The recorded entry, cut off or not.
fn entry(role: &str) -> Value {
    let file = quiet::state_dir().join("conversations.json");
    quiet::read_json(&file, Value::Null)["teams"]["shop"]["roles"][role].clone()
}

fn prompt(signals: &Signals, address: &str, id: &str, at_ms: u64) {
    signals.add(Signal { seq: 0, at_ms, terminal: address.into(), session: id.into(), event: Event::Prompt {} });
}

#[test]
fn a_cut_off_team_is_offered_and_a_stopped_one_is_not() {
    for reason in ["server_stop", "host_shutdown", "stopped_by_restart", "holder_lost"] {
        let w = world();
        w.cut("a", "a", &[dead("lead", "t1", reason)]);
        let run = comeback::run_of("shop").unwrap_or_else(|| panic!("{reason}: no offer"));
        assert_eq!((run.run.as_str(), run.roles["lead"].cut.as_deref()), ("1", Some(reason)));
    }
    let w = world();
    w.cut("a", "a", &[]);
    assert_eq!(comeback::run_of("shop").unwrap().roles["lead"].cut.as_deref(), Some("gone"));
    drop(w);
    for reason in ["killed", "exited", "signaled"] {
        let w = world();
        w.cut("a", "a", &[dead("lead", "t1", reason)]);
        assert!(comeback::run_of("shop").is_none(), "{reason}: offered");
        assert_eq!(entry("lead"), Value::Null, "{reason}");
    }
}

#[test]
fn the_cause_follows_the_boot_and_the_reason() {
    for (boot, reason, cause) in [
        ("b", "server_stop", Cause::MacRestart),
        ("a", "server_stop", Cause::Quit),
        ("a", "stopped_by_restart", Cause::Unexpected),
    ] {
        let w = world();
        w.cut("a", boot, &[dead("lead", "t1", reason)]);
        assert_eq!(comeback::run_of("shop").unwrap().cause, Some(cause), "{boot} {reason}");
    }
}

#[test]
fn a_stop_seen_before_the_brain_exits_is_settled_at_its_next_look() {
    let w = world();
    let gone = [dead("lead", "t1", "server_stop")];
    w.look("a", &[alive("lead", "t1")]);
    w.look("a", &gone);
    assert!(comeback::run_of("shop").is_none(), "settled before the Mac could restart");
    comeback::forget_look();
    w.look("b", &gone);
    assert_eq!(comeback::run_of("shop").unwrap().cause, Some(Cause::MacRestart));
}

/// Without a restart, the same brain settles it one look later.
#[test]
fn a_lost_agent_is_offered_at_the_look_after_it_was_cut_off() {
    let w = world();
    let gone = [dead("lead", "t1", "holder_lost")];
    w.look("a", &[alive("lead", "t1")]);
    w.look("a", &gone);
    w.look("a", &gone);
    assert_eq!(comeback::run_of("shop").unwrap().cause, Some(Cause::Unexpected));
}

#[test]
fn an_agent_stopped_just_before_quitting_is_not_offered() {
    let w = world();
    let _core = testkit::FakeCore::start(&w.t.0.join("core.sock"), [("terminal.kill", json!({}))].into());
    let both = [alive("lead", "t1"), alive("builder", "t2")];
    w.look("a", &both);
    w.rt.kill("t1").unwrap();
    w.look("a", &both); // listed before the stop
    comeback::forget_look();
    w.look("a", &[]);
    let run = comeback::run_of("shop").unwrap();
    assert_eq!(run.roles.keys().collect::<Vec<_>>(), ["builder"]);
}

#[test]
fn a_record_removed_while_the_brain_runs_ends_the_entry() {
    let w = world();
    w.look("a", &[alive("lead", "t1")]);
    w.look("a", &[]);
    w.look("a", &[]);
    assert!(comeback::run_of("shop").is_none());
    assert_eq!(entry("lead"), Value::Null);
}

#[test]
fn a_second_cut_gets_its_own_cause() {
    let w = world();
    let quit = [dead("lead", "t1", "server_stop")];
    w.cut("a", "a", &quit);
    comeback::forget_look();
    w.look("b", &quit);
    assert_eq!(comeback::run_of("shop").unwrap().cause, Some(Cause::Quit), "a later reboot changed a settled cause");
    comeback::returned("shop", "lead", "t9", 1000);
    w.look_at(ms() + 10, "b", &[alive("lead", "t9")], "working", &[]);
    comeback::forget_look();
    w.look_at(ms() + 10, "c", &[dead("lead", "t9", "stopped_by_restart")], "working", &[]);
    assert_eq!(comeback::run_of("shop").unwrap().cause, Some(Cause::MacRestart));
}

#[test]
fn a_look_that_began_earlier_changes_no_returned_agent() {
    let w = world();
    let gone = [dead("lead", "t1", "server_stop")];
    w.cut("a", "a", &gone);
    let before = ms();
    comeback::returned("shop", "lead", "t9", 5000);
    w.look_at(before, "a", &gone, "working", &[]);
    let e = entry("lead");
    assert_eq!((&e["address"], &e["cut"], &e["created_ms"]), (&json!("t9"), &Value::Null, &json!(5000)));
    assert!(comeback::run_of("shop").is_none(), "offered again");
}

#[test]
fn a_look_during_a_bring_back_leaves_the_agent_cut() {
    let w = world();
    w.cut("a", "a", &[dead("lead", "t1", "server_stop")]);
    let guard = comeback::bringing("shop", &["lead".into()]);
    w.look("a", &[alive("lead", "t9")]);
    w.look("a", &[dead("lead", "t9", "exited")]);
    let run = comeback::run_of("shop").unwrap();
    assert_eq!((run.roles["lead"].address.as_str(), run.roles["lead"].back_ms), ("t1", 0));
    drop(guard);
    // the brain stopped while bringing it back, and finds it running
    w.look("a", &[alive("lead", "t9")]);
    assert!(comeback::run_of("shop").is_none());
    assert_eq!(entry("lead")["address"], "t9");
}

#[test]
fn a_core_that_does_not_answer_decides_nothing() {
    use assieme_brain::{answers::Answers, newteam::Starter, teammap::Brain};
    use std::sync::Arc;
    let w = world();
    let core = testkit::FakeCore::start(
        &w.t.0.join("core.sock"),
        [("terminal.list", json!({"terminals": [alive("lead", "t1")]})), ("terminal.read", json!({"text": ""}))].into(),
    );
    let starter = Arc::new(Starter::new(w.rt.clone(), w.t.0.join("teams"), Box::new(BTreeSet::new)));
    let brain = Brain::new(w.claude(), w.codex(), w.rt, starter, Arc::new(Answers::new()));
    brain.tick(None, None);
    assert_eq!(entry("lead")["address"], "t1", "the loop records it");
    core.forget("terminal.list");
    comeback::forget_look();
    brain.tick(None, None);
    assert_eq!(entry("lead")["cut"], Value::Null);
    core.answer("terminal.list", json!({"terminals": [dead("lead", "t1", "stopped_by_restart")]}));
    brain.tick(None, None);
    assert!(comeback::run_of("shop").is_some(), "the first answer is its first look");
}

#[test]
fn a_core_that_lost_its_records_still_gives_the_offer() {
    let w = world();
    w.look("a", &[alive("lead", "t1")]);
    comeback::forget_look();
    w.look_at(ms() + 3 * 86_400_000, "b", &[], "working", &[]);
    assert_eq!(comeback::run_of("shop").unwrap().cause, Some(Cause::MacRestart));
}

#[test]
fn a_foreign_prompt_is_not_recorded() {
    let w = world();
    let signals = Signals::default();
    let live = [alive("lead", "t1")];
    let session = || entry("lead")["session"].clone();
    w.claude_log("/w/lead", "own", "cli");
    w.claude_log("/w/other", "far", "cli");
    w.claude_log("/w/lead", "print", "sdk-cli");
    for (at, id) in [(1001, "own"), (1002, "far"), (1003, "print"), (1004, "unknown")] {
        prompt(&signals, "t1", id, at);
    }
    w.look("a", &live);
    assert_eq!(session(), "own");
    prompt(&signals, "t1", "own", 1005); // back to its own conversation
    w.look("a", &live);
    assert_eq!(session(), "own");
    w.claude_log("/w/lead", "own2", "cli"); // after /clear
    prompt(&signals, "t1", "own2", 1006);
    w.look("a", &live);
    assert_eq!(session(), "own2");
}

#[test]
fn a_codex_agents_own_helpers_are_not_recorded() {
    let w = world();
    let signals = Signals::default();
    let mut live = alive("lead", "t1");
    live["labels"]["assieme.kind"] = json!("codex");
    w.codex_log("/w/lead", "own", json!("cli"));
    w.codex_log("/w/lead", "sub", json!({"subagent": {"thread_spawn": {"parent_thread_id": "own"}}}));
    w.codex_log("/w/lead", "memory", json!({"subagent": {"other": "memory"}}));
    w.codex_log("/w/lead", "run", json!("exec"));
    w.codex_log("/w/other", "far", json!("cli"));
    for (at, id) in [(1001, "own"), (1002, "sub"), (1003, "memory"), (1004, "run"), (1005, "far")] {
        prompt(&signals, "t1", id, at);
    }
    w.look("a", &[live]);
    assert_eq!(entry("lead")["session"], "own");
}

#[test]
fn a_conversation_brought_in_from_another_folder_can_return() {
    let w = world();
    w.codex_log("/w/elsewhere", "id-1", json!("cli"));
    let mut live = alive("lead", "t1");
    live["labels"]["assieme.kind"] = json!("codex");
    live["labels"]["assieme.session"] = json!("id-1");
    w.look("a", &[live]);
    assert_eq!(entry("lead")["session"], "id-1");
    let (claude, codex) = (w.claude(), w.codex());
    let dirs = Dirs { claude: &claude, codex: &codex };
    assert!(comeback::has_log(&dirs, "codex", "/w/lead", "id-1"));
    assert!(!comeback::own_log(&dirs, "codex", "/w/lead", "id-1"));
    assert!(!comeback::has_log(&dirs, "codex", "/w/lead", "id-2"));
}

#[test]
fn two_agents_in_one_folder_keep_their_own_ids() {
    let w = world();
    let signals = Signals::default();
    let mut both = [alive("lead", "t1"), alive("builder", "t2")];
    both[1]["cwd"] = json!("/w/lead");
    w.claude_log("/w/lead", "one", "cli");
    w.claude_log("/w/lead", "two", "cli");
    prompt(&signals, "t2", "two", 1001);
    prompt(&signals, "t1", "one", 1002);
    prompt(&signals, "mac-mini/t1", "two", 1003); // another machine's
    w.look("a", &both);
    assert_eq!((&entry("lead")["session"], &entry("builder")["session"]), (&json!("one"), &json!("two")));
}

#[test]
fn a_prompt_before_the_terminal_existed_is_ignored() {
    let w = world();
    w.claude_log("/w/lead", "old", "cli");
    prompt(&Signals::default(), "t1", "old", 999);
    w.look("a", &[alive("lead", "t1")]);
    assert_eq!(entry("lead")["session"], Value::Null);
}

#[test]
fn an_agent_owed_its_message_counts_as_working() {
    let w = world();
    let mut live = alive("lead", "t1");
    live["labels"]["assieme.briefed"] = json!("");
    let key = format!("t|{}|t1", w.rt.sock.display());
    let pending = json!({key: {"session": "t", "sock": w.rt.sock, "address": "t1", "folder": "/x", "role": "lead",
                               "task": null, "goal": false, "cont": false, "trusted": true, "since_ms": 1,
                               "sent": false, "text": "Carry on."}});
    quiet::write_json(&quiet::state_dir().join("briefs/.pending/pending.json"), &pending).unwrap();
    assert!(team::owes_message(&w.rt, "t1"));
    assert!(!team::owes_message(&w.rt, "t2"));
    w.look_at(ms(), "a", &[live], "idle", &[]);
    assert_eq!((&entry("lead")["state"], &entry("lead")["briefed"]), (&json!("working"), &json!(true)));
}

#[test]
fn another_run_of_the_same_name_withdraws_the_offer() {
    let w = world();
    w.cut("a", "a", &[dead("lead", "t1", "server_stop")]);
    w.look("a", &[dead("lead", "t1", "server_stop"), row("builder", "t5", "live", "", "2")]);
    assert!(comeback::run_of("shop").is_none());
    assert_eq!((entry("lead"), &entry("builder")["address"]), (Value::Null, &json!("t5")));
}

#[test]
fn a_scheduled_team_is_never_recorded() {
    let w = world();
    w.look_at(ms(), "a", &[alive("lead", "t1")], "working", &["shop"]);
    assert_eq!(entry("lead"), Value::Null);
}

#[test]
fn the_file_is_written_only_when_a_value_changes() {
    use std::os::unix::fs::MetadataExt;
    let w = world();
    let id = || std::fs::metadata(quiet::state_dir().join("conversations.json")).unwrap().ino();
    w.look("a", &[alive("lead", "t1")]);
    let first = id(); // each write is a new file in its place
    w.look("a", &[alive("lead", "t1")]);
    assert_eq!(id(), first);
    w.look_at(ms(), "a", &[alive("lead", "t1")], "idle", &[]);
    assert_eq!(entry("lead")["state"], "idle");
}

/// A fake `asm` on PATH that logs its arguments; every terminal it is asked about is live in `cwd`.
fn asm_on_path(w: &World, cwd: &str) -> impl Fn() -> String + use<> {
    let (bin, calls) = (w.t.0.join("bin"), w.t.0.join("calls"));
    std::fs::create_dir_all(&bin).unwrap();
    let script = format!(
        "#!/bin/sh\necho \"$@\" >> {}\n[ \"$1\" = get ] && echo '{{\"cwd\": \"{cwd}\"}}'\nexit 0\n",
        calls.display()
    );
    std::fs::write(bin.join("asm"), script).unwrap();
    std::fs::set_permissions(bin.join("asm"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    unsafe { std::env::set_var("PATH", format!("{}:/usr/bin:/bin", bin.display())) };
    move || std::fs::read_to_string(&calls).unwrap_or_default()
}

fn at(ms: i64) -> jiff::Timestamp {
    jiff::Timestamp::from_millisecond(ms).unwrap()
}

/// The team as the window shows it, its lead at `address` in `state`.
fn view(address: &str, state: &str) -> Value {
    json!({"team": "shop", "open_calls": [], "budget": {"used": 0, "agents": []},
           "panes": [{"role": "lead", "address": address, "state": state},
                     {"role": "builder", "address": "t2", "state": "idle"}]})
}

/// The lead paused by a fix, with one message held for it, and by a daily limit.
fn pause_lead(since: i64) {
    let notes = json!([{"from": "builder", "text": "Ready for review"}]);
    let fix = json!({"at": quiet::stamp(at(since)), "of": "n1", "address": "t1", "stopped": true, "notes": notes,
                     "measured": {}, "reason": "nudge"});
    quiet::write_json(&quiet::path(&["fixes.json"]), &json!({"paused": {"shop/lead": fix}})).unwrap();
    let limit = json!({"at": quiet::stamp(at(since)), "roles": {"lead": {"address": "t1", "stopped": true}}});
    quiet::write_json(&quiet::path(&["budgets.json"]), &json!({"shop": {"limits": {"*": 1}, "paused": {"*": limit}}}))
        .unwrap();
}

fn fix_pause() -> Value {
    quiet::read_json(&quiet::path(&["fixes.json"]), Value::Null)["paused"]["shop/lead"].clone()
}

#[test]
fn a_pause_survives_three_days_and_moves_to_the_new_terminal() {
    let w = world();
    let log = w.t.0.join("actions.jsonl");
    pause_lead(ms());
    w.cut("a", "b", &[dead("lead", "t1", "stopped_by_restart")]);
    let later = at(ms() + 3 * 86_400_000);
    let gone = view("t1", "exited");
    fixes::check_outcomes(std::slice::from_ref(&gone), &w.rt, Some(&log), Some(later));
    budget::check("shop", &gone, &w.rt, later, None, Some(&log));
    assert!(fixes::is_paused("shop", "lead") && budget::is_paused("shop", "lead"));
    assert!(!std::fs::read_to_string(&log).unwrap_or_default().contains("fix_dropped"));
    comeback::returned("shop", "lead", "t9", 5000);
    assert_eq!((&fix_pause()["address"], &fix_pause()["notes"][0]["from"]), (&json!("t9"), &json!("builder")));
    let back = view("t9", "idle");
    fixes::check_outcomes(std::slice::from_ref(&back), &w.rt, Some(&log), Some(later));
    budget::check("shop", &back, &w.rt, later, None, Some(&log));
    assert!(fixes::is_paused("shop", "lead") && budget::is_paused("shop", "lead"), "it came back running");
}

#[test]
fn a_pause_still_to_press_waits_for_the_agent() {
    let w = world();
    let log = w.t.0.join("actions.jsonl");
    let queued = |address: &str| {
        let st = quiet::read_json(&quiet::path(&["fixes.json"]), Value::Null);
        st["pending_pauses"]["shop/lead"]["address"] == address
    };
    fixes::request_pause("shop", "lead", "t1", None, fixes::Reason::Nudge, "n1", &json!({}), at(ms()), Some(&log));
    assert!(!fixes::is_paused("shop", "lead"), "queued is not paused");
    w.cut("a", "b", &[dead("lead", "t1", "stopped_by_restart")]);
    let later = at(ms() + 3 * 86_400_000);
    fixes::press_pending(&[view("t1", "exited")], &w.rt, later, Some(&log));
    assert!(queued("t1"), "dropped as gone");
    fixes::press_pending(&[], &w.rt, later, Some(&log));
    assert!(queued("t1"), "dropped with no view of its team");
    comeback::returned("shop", "lead", "t9", 5000);
    assert!(queued("t9"));
}

#[test]
fn held_notes_wait_for_the_agent_and_move_with_it() {
    let w = world();
    let calls = asm_on_path(&w, "/w/lead");
    let three_days_ago = (ms() - 3 * 86_400_000) as f64 / 1000.0;
    let note = |to: &str| {
        json!({"at": three_days_ago, "from_cwd": "/w/builder", "from": "builder", "to": to, "to_cwd": "/w/lead",
               "text": "Ready", "session": null, "socket": null})
    };
    let mut named = note("shop-lead");
    (named["team"], named["role"]) = (json!("shop"), json!("lead"));
    quiet::write_json(&quiet::path(&["held.json"]), &json!([note("t1"), named])).unwrap();
    let held = || quiet::held().into_values().flatten().collect::<Vec<_>>();
    w.cut("a", "b", &[dead("lead", "t1", "stopped_by_restart")]);
    assert!(quiet::deliver(&[], Some(at(ms())), None, None).is_empty());
    assert_eq!((held().len(), calls()), (2, String::new()), "sent or dropped while its agent is offered");

    comeback::returned("shop", "lead", "t9", 5000);
    let moved = held();
    assert_eq!(moved.iter().map(|n| n["to"].as_str().unwrap()).collect::<Vec<_>>(), ["t9", "shop-lead"]);
    let soon = at(ms() + 60_000);
    assert!(quiet::deliver(&[], Some(soon), None, None).is_empty(), "woke a waiting agent");
    let late = at(ms() + 21 * 60_000);
    assert_eq!(quiet::deliver(&[], Some(late), None, None).len(), 2, "the usual rules apply again");
    assert!(calls().contains("send t9"), "{}", calls());
}

#[test]
fn a_return_during_the_clean_up_keeps_the_pause() {
    let w = world();
    let log = w.t.0.join("actions.jsonl");
    pause_lead(ms());
    w.cut("a", "b", &[dead("lead", "t1", "stopped_by_restart")]);
    let began = at(ms());
    comeback::returned("shop", "lead", "t9", 5000);
    let gone = view("t1", "exited");
    fixes::check_outcomes(std::slice::from_ref(&gone), &w.rt, Some(&log), Some(began));
    budget::check("shop", &gone, &w.rt, began, None, Some(&log));
    assert!(fixes::is_paused("shop", "lead") && budget::is_paused("shop", "lead"));
}

#[test]
fn leaving_it_stopped_lets_the_usual_clean_up_run() {
    let w = world();
    let log = w.t.0.join("actions.jsonl");
    pause_lead(ms());
    w.cut("a", "b", &[dead("lead", "t1", "stopped_by_restart")]);
    comeback::withdraw("shop", None);
    let gone = view("t1", "exited");
    fixes::check_outcomes(std::slice::from_ref(&gone), &w.rt, Some(&log), None);
    budget::check("shop", &gone, &w.rt, at(ms()), None, Some(&log));
    assert!(!fixes::is_paused("shop", "lead") && !budget::is_paused("shop", "lead"));
    assert!(std::fs::read_to_string(&log).unwrap().contains("fix_dropped"));
}

#[test]
fn before_the_first_look_no_clean_up_runs() {
    let w = world();
    let note = json!({"to": "t1"});
    assert!(!comeback::holds("shop", "lead", ms()) && !comeback::holds_note(&note, ms()));
    comeback::forget_look();
    assert!(comeback::holds("shop", "lead", ms()) && comeback::holds_note(&note, ms()));
    w.look("a", &[]);
    assert!(!comeback::holds("shop", "lead", ms()) && !comeback::holds_note(&note, ms()));
}

const THREE: &str = "[[role]]\nname = \"lead\"\nagent = \"claude\"\njob = \"leads\"\n\n\
                     [[role]]\nname = \"builder\"\nagent = \"claude\"\njob = \"builds\"\nparent = \"lead\"\n\n\
                     [[role]]\nname = \"codexer\"\nagent = \"codex\"\njob = \"builds\"\nparent = \"lead\"\n";

fn three() -> Kit {
    kit_with(THREE, &[("lead", "Lead."), ("builder", "Build."), ("codexer", "Build.")], &["claude", "codex", "gemini"])
}

/// Each started terminal gets its own address: t-new-1, t-new-2, ...
fn own_addresses(core: &testkit::FakeCore) {
    core.answer_each("terminal.run", |n, _| json!({"address": format!("t-new-{n}")}));
}

/// One agent to start again in its copy, in conversation `id` when given.
fn back(tm: &preset::Team, role: &str, id: Option<&str>, first: First) -> Back {
    let mut role = tm.roles.iter().find(|r| r.name == role).unwrap().clone();
    (role.resume, role.keep_changes) = (id.map(String::from), true);
    let cwd = worktree::ensure(tm, &role).unwrap();
    Back { role, cwd, first }
}

fn say(text: &str) -> First {
    First::Say(text.into())
}

/// Every `terminal.run`'s arguments, as one line each.
fn started(core: &testkit::FakeCore) -> Vec<String> {
    let words =
        |p: &Value| p["argv"].as_array().unwrap().iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" ");
    core.calls("terminal.run").iter().map(words).collect()
}

fn soon(what: &str, ready: impl FnMut() -> bool) {
    testkit::wait_until(what, Duration::from_secs(20), ready);
}

fn git(dir: &Path, args: &[&str]) -> String {
    let who = ["-c", "user.name=t", "-c", "user.email=t@t"];
    let out = std::process::Command::new("git").arg("-C").arg(dir).args(who).args(args).output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().into()
}

#[test]
fn each_agent_resumes_by_its_own_id() {
    let k = three();
    let (core, rt) = core(&k, vec![], "");
    own_addresses(&core);
    let tm = load(&k.teams);
    let backs = [back(&tm, "lead", Some("id-1"), First::Quiet), back(&tm, "codexer", Some("id-2"), First::Quiet)];
    let got = team::start_back(&tm, &rt, "77", &backs, &|_| {});
    assert!(got.iter().all(|s| s.state == "running"), "{got:?}");
    let argv = started(&core);
    assert!(argv[0].contains("--resume id-1") && !argv[0].contains("--continue"), "{}", argv[0]);
    assert!(argv[1].contains("resume id-2") && !argv[1].contains("--last"), "{}", argv[1]);
    let labels: Vec<Value> = core.calls("terminal.run").iter().map(|p| p["labels"].clone()).collect();
    assert_eq!((&labels[0][team::SESSION], &labels[1][team::SESSION]), (&json!("id-1"), &json!("id-2")));
    assert!(labels.iter().all(|l| l[team::RUN] == "77"), "{labels:?}");
    assert_eq!(core.calls("terminal.run")[1]["parent"], "t-new-1", "its lead is the one just started");
}

#[test]
fn messages_go_only_after_every_agent_has_started() {
    let k = three();
    let (core, rt) = core(&k, vec![], "");
    own_addresses(&core);
    let tm = load(&k.teams);
    let backs = [
        back(&tm, "lead", Some("id-1"), say("Carry on, lead.")),
        back(&tm, "builder", Some("id-2"), First::Quiet),
        back(&tm, "codexer", Some("id-3"), say("Carry on, codexer.")),
    ];
    // the brain's loop runs meanwhile, and one agent takes its time
    team::start_back(&tm, &rt, "77", &backs, &|s| {
        team::rearm();
        std::thread::sleep(Duration::from_secs(if s.role == "lead" { 4 } else { 0 }));
    });
    soon("both messages", || texts_to(&core, "t-new-1").len() + texts_to(&core, "t-new-3").len() >= 2);
    assert_eq!(texts_to(&core, "t-new-1"), ["Carry on, lead."]);
    assert_eq!(texts_to(&core, "t-new-3"), ["Carry on, codexer."]);
    assert_eq!(texts_to(&core, "t-new-2"), Vec::<String>::new());
    let order: Vec<String> =
        core.log.lock().unwrap().iter().map(|r| r["method"].as_str().unwrap_or("").to_string()).collect();
    let last_start = order.iter().rposition(|m| m == "terminal.run").unwrap();
    assert!(order.iter().position(|m| m == "terminal.send").unwrap() > last_start, "{order:?}");
    let labels = core.calls("terminal.label");
    assert!(labels.iter().any(|p| p["terminal"] == "t-new-2" && p["labels"][team::BRIEFED] == "1"), "{labels:?}");
}

#[test]
fn a_message_waits_behind_a_prompt_that_is_the_persons() {
    let k = three();
    let (core, rt) = core(&k, vec![], "");
    core.answer("terminal.read", json!({"text": REVIEW}));
    let tm = load(&k.teams);
    let got = team::start_back(&tm, &rt, "77", &[back(&tm, "codexer", Some("id-3"), say("Carry on."))], &|_| {});
    assert_eq!(got[0].state, "needs-you");
    std::thread::sleep(Duration::from_secs(3));
    assert_eq!(texts_to(&core, "t-new"), Vec::<String>::new());
    core.answer("terminal.read", json!({"text": "> "})); // the person answered
    soon("the message", || !texts_to(&core, "t-new").is_empty());
    soon("its entry to go", || team::pending_brief(&rt, "t-new").is_none());
    assert_eq!(texts_to(&core, "t-new"), ["Carry on."]);
}

#[test]
fn a_waiting_agent_behind_a_prompt_gets_no_brief() {
    let k = three();
    let (core, rt) = core(&k, vec![], "");
    core.answer("terminal.read", json!({"text": REVIEW}));
    let tm = load(&k.teams);
    team::start_back(&tm, &rt, "77", &[back(&tm, "codexer", Some("id-3"), First::Quiet)], &|_| {});
    assert_eq!(team::pending_brief(&rt, "t-new"), None, "its brief would be sent once the prompt is answered");
}

#[test]
fn messages_held_for_the_team_go_after_a_brain_restart() {
    let k = three();
    let (core, rt) = core(&k, vec![], "");
    agent_start::leave_pending(&rt.sock, &k.teams.join("shop"), json!({"role": "lead", "text": "Carry on."}));
    team::rearm();
    soon("its entry to go", || team::pending_brief(&rt, "t-new").is_none());
    assert_eq!(texts_to(&core, "t-new"), ["Carry on."]);
}

#[test]
fn one_agent_that_fails_does_not_stop_the_others() {
    let k = three();
    let (core, rt) = core(&k, vec![], "\"assieme.role\":\"builder\"");
    own_addresses(&core);
    let tm = load(&k.teams);
    let backs = ["lead", "builder", "codexer"].map(|r| back(&tm, r, Some("id"), First::Quiet));
    let seen = std::cell::RefCell::new(vec![]);
    let got = team::start_back(&tm, &rt, "77", &backs, &|s| seen.borrow_mut().push(s.state.clone()));
    assert_eq!(got.iter().map(|s| s.state.as_str()).collect::<Vec<_>>(), ["running", "failed", "running"]);
    assert_eq!(*seen.borrow(), ["running", "failed", "running"]);
}

#[test]
fn unsaved_changes_are_kept_and_the_brief_sent_for_a_fresh_start() {
    let k = three();
    let (core, rt) = core(&k, vec![], "");
    let tm = load(&k.teams);
    let copy = back(&tm, "builder", None, First::Quiet).cwd;
    std::fs::write(Path::new(&copy).join("half-done.txt"), "work\n").unwrap();
    let first = First::Brief(Some("Look at the copy first.".into()));
    team::start_back(&tm, &rt, "77", &[back(&tm, "builder", None, first)], &|_| {});
    soon("its brief", || !texts_to(&core, "t-new").is_empty());
    let brief = texts_to(&core, "t-new").join("\n");
    assert!(brief.contains("Your assieme tools") && brief.contains("Look at the copy first."), "{brief}");
    assert!(Path::new(&copy).join("half-done.txt").is_file());
    let argv = &started(&core)[0];
    assert!(!argv.contains("--resume") && !argv.contains("--continue"), "{argv}");
    assert_eq!(core.calls("terminal.run")[0]["labels"][team::SESSION], Value::Null);
}

#[test]
fn restart_still_continues_the_latest_conversation() {
    let k = three();
    let (core, rt) = core(&k, vec![], "");
    let copy = back(&load(&k.teams), "builder", None, First::Quiet).cwd;
    std::fs::write(Path::new(&copy).join("half-done.txt"), "work\n").unwrap();
    core.answer_each(
        "terminal.list",
        |n, _| json!({"terminals": if n == 1 { vec![row("builder", "t-old", "live", "", "77")] } else { vec![] }}),
    );
    agenttools::restart(&k.teams, &rt, "shop", "builder").unwrap();
    soon("the restart", || !started(&core).is_empty());
    assert!(started(&core)[0].contains("--continue"), "{:?}", started(&core));
    soon("its brief", || !texts_to(&core, "t-new").is_empty()); // the start's own thread is done
}

#[test]
fn a_missing_copy_is_checked_out_again_on_its_own_branch() {
    let k = three();
    let tm = load(&k.teams);
    let builder = tm.roles.iter().find(|r| r.name == "builder").unwrap();
    let copy = PathBuf::from(worktree::ensure(&tm, builder).unwrap());
    std::fs::write(copy.join("done.txt"), "work\n").unwrap();
    git(&copy, &["add", "done.txt"]);
    git(&copy, &["commit", "-q", "-m", "work"]);
    std::fs::remove_dir_all(&copy).unwrap();
    assert_eq!(worktree::check_out_again(&tm, builder).unwrap(), copy.to_string_lossy());
    assert!(copy.join("done.txt").is_file());
    assert_eq!(git(&copy, &["branch", "--show-current"]), "assieme/shop/builder");

    // unsaved work in a copy that is there is never touched
    std::fs::write(copy.join("half-done.txt"), "work\n").unwrap();
    let _ = worktree::check_out_again(&tm, builder);
    assert!(copy.join("half-done.txt").is_file());

    // the person has the branch checked out elsewhere
    std::fs::remove_dir_all(&copy).unwrap();
    let (project, elsewhere) = (PathBuf::from(&tm.project), k.t.0.join("elsewhere"));
    git(&project, &["worktree", "prune"]);
    git(&project, &["worktree", "add", "-q", elsewhere.to_str().unwrap(), "assieme/shop/builder"]);
    let tip = git(&elsewhere, &["rev-parse", "HEAD"]);
    assert!(worktree::check_out_again(&tm, builder).is_err());
    assert!(!copy.exists());
    assert_eq!(git(&elsewhere, &["rev-parse", "assieme/shop/builder"]), tip);
}

#[test]
fn a_missing_read_only_copy_is_made_again() {
    let k = three();
    let tm = load(&k.teams);
    let mut reviewer = tm.roles.iter().find(|r| r.name == "builder").unwrap().clone();
    reviewer.checkout = "read-only".into();
    let copy = worktree::ensure(&tm, &reviewer).unwrap();
    std::fs::remove_dir_all(&copy).unwrap();
    assert_eq!(worktree::check_out_again(&tm, &reviewer).unwrap(), copy);
    assert!(Path::new(&copy).join("README").is_file());
}
