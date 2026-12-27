//! Bringing back a team that was cut off (design of 14 December 2026): which agents ran, in which conversation, and
//! whether they were stopped or cut off.
use crate::agent_start::{self, Kit, REVIEW, core, kit_with, load, texts_to};
use crate::testkit;
use assieme_brain::comeback::{self, Cause, Dirs, Now};
use assieme_brain::newteam::{self, Starter};
use assieme_brain::runtime::Runtime;
use assieme_brain::signals::{Event, Signal, Signals};
use assieme_brain::team::{Back, First};
use assieme_brain::{activity, agenttools, brief, budget, fixes, preset, quiet, team, worktree};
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

pub(crate) fn ms() -> i64 {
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

    fn claude_log(&self, folder: &str, id: &str, entrypoint: &str) {
        claude_log(&self.claude(), folder, id, entrypoint);
    }

    fn codex_log(&self, folder: &str, id: &str, source: Value) {
        codex_log(&self.codex(), folder, id, source);
    }
}

/// A Claude Code log of conversation `id` in `folder`.
fn claude_log(logs: &Path, folder: &str, id: &str, entrypoint: &str) {
    let dir = logs.join(quiet::real(folder).replace(|c: char| !c.is_ascii_alphanumeric(), "-"));
    std::fs::create_dir_all(&dir).unwrap();
    let rows = [json!({"type": "summary"}), json!({"type": "user", "entrypoint": entrypoint, "cwd": folder})];
    std::fs::write(dir.join(format!("{id}.jsonl")), rows.map(|r| format!("{r}\n")).concat()).unwrap();
}

fn codex_log(logs: &Path, folder: &str, id: &str, source: Value) {
    let dir = logs.join("2026/12/14");
    std::fs::create_dir_all(&dir).unwrap();
    let row = json!({"type": "session_meta", "payload": {"id": id, "cwd": folder, "source": source}});
    std::fs::write(dir.join(format!("rollout-2026-12-14T10-00-00-{id}.jsonl")), format!("{row}\n")).unwrap();
}

/// The recorded entry, cut off or not.
pub(crate) fn entry(role: &str) -> Value {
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
        let rows = activity::list_rows(None, "all", None, None)["rows"].clone();
        assert_eq!((&rows[0]["title"], &rows[1]), (&json!("lead ended by itself"), &Value::Null), "{reason}: {rows}");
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
    comeback::returned("shop", "lead", "t9", 1000, None);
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
    comeback::returned("shop", "lead", "t9", 5000, None);
    w.look_at(before, "a", &gone, "working", &[]);
    let e = entry("lead");
    assert_eq!((&e["address"], &e["cut"], &e["created_ms"]), (&json!("t9"), &Value::Null, &json!(5000)));
    assert!(comeback::run_of("shop").is_none(), "offered again");
}

#[test]
fn a_look_during_a_bring_back_leaves_the_agent_cut() {
    let w = world();
    w.cut("a", "a", &[dead("lead", "t1", "server_stop")]);
    let guard = comeback::bringing("shop", &["lead".into()]).unwrap();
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

/// A restart by hand goes on with the conversation and its old rules; a fresh start has the present ones.
#[test]
fn a_new_terminal_has_the_present_rules_unless_it_continues() {
    for (argv, version) in [(json!(["claude"]), 5), (json!(["claude", "--continue"]), 0)] {
        let w = world();
        let mut lead = alive("lead", "t1");
        lead["argv"] = argv;
        w.look("a", &[lead]);
        assert_eq!(entry("lead")["practices"], version);
    }
}

#[test]
fn a_core_that_does_not_answer_decides_nothing() {
    use assieme_brain::{answers::Answers, teammap::Brain};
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
pub(crate) fn pause_lead(since: i64) {
    let notes = json!([{"from": "builder", "text": "Ready for review"}]);
    let fix = json!({"at": quiet::stamp(at(since)), "of": "n1", "address": "t1", "stopped": true, "notes": notes,
                     "measured": {}});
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
    comeback::returned("shop", "lead", "t9", 5000, None);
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
    fixes::request_pause("shop", "lead", "t1", None, "n1", &json!({}), at(ms()), Some(&log));
    assert!(!fixes::is_paused("shop", "lead"), "queued is not paused");
    w.cut("a", "b", &[dead("lead", "t1", "stopped_by_restart")]);
    let later = at(ms() + 3 * 86_400_000);
    fixes::press_pending(&[view("t1", "exited")], &w.rt, later, Some(&log));
    assert!(queued("t1"), "dropped as gone");
    fixes::press_pending(&[], &w.rt, later, Some(&log));
    assert!(queued("t1"), "dropped with no view of its team");
    comeback::returned("shop", "lead", "t9", 5000, None);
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
    let mut behind_text = named.clone(); // a message that met the person's text names its terminal
    (behind_text["why"], behind_text["to"], behind_text["created_ms"]) = (json!("draft"), json!("t1"), json!(1000));
    quiet::write_json(&quiet::path(&["held.json"]), &json!([note("t1"), named, behind_text])).unwrap();
    let held = || quiet::held().into_values().flatten().collect::<Vec<_>>();
    w.cut("a", "b", &[dead("lead", "t1", "stopped_by_restart")]);
    assert!(quiet::deliver(&[], Some(at(ms())), None, None).is_empty());
    assert_eq!((held().len(), calls()), (3, String::new()), "sent or dropped while its agent is offered");

    comeback::returned("shop", "lead", "t9", 5000, None);
    let moved = held();
    assert_eq!(moved.iter().map(|n| n["to"].as_str().unwrap()).collect::<Vec<_>>(), ["t9", "shop-lead", "t9"]);
    assert_eq!(moved[2]["created_ms"], 5000);
    quiet::forget_delivered(&moved[2..]).unwrap(); // how it is sent: draft_notes.rs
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
    comeback::returned("shop", "lead", "t9", 5000, None);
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
fn messages_lost_with_an_agent_at_its_daily_limit_are_listed() {
    let w = world();
    let log = w.t.0.join("actions.jsonl");
    pause_lead(ms());
    for text in ["Ready for review", "The tests pass"] {
        assert!(budget::hold("shop", "lead", "builder", text).unwrap());
    }
    let gone = view("t1", "exited");
    let said = budget::check("shop", &gone, &w.rt, at(ms()), None, Some(&log));
    assert!(!budget::is_paused("shop", "lead"));
    assert_eq!(said[0]["title"], "Did not deliver 2 messages to lead", "{said:?}");
    assert_eq!((&said[0]["agent"], &said[0]["team"]), (&json!("lead"), &json!("shop")));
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

pub(crate) fn three() -> Kit {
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
pub(crate) fn started(core: &testkit::FakeCore) -> Vec<String> {
    let words =
        |p: &Value| p["argv"].as_array().unwrap().iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" ");
    core.calls("terminal.run").iter().map(words).collect()
}

pub(crate) fn soon(what: &str, ready: impl FnMut() -> bool) {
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
    let got = team::start_back(&tm, &rt, "77", 0, &backs, &|_| {});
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
    team::start_back(&tm, &rt, "77", 0, &backs, &|s| {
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
    let got = team::start_back(&tm, &rt, "77", 0, &[back(&tm, "codexer", Some("id-3"), say("Carry on."))], &|_| {});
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
    team::start_back(&tm, &rt, "77", 0, &[back(&tm, "codexer", Some("id-3"), First::Quiet)], &|_| {});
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
    let got = team::start_back(&tm, &rt, "77", 0, &backs, &|s| seen.borrow_mut().push(s.state.clone()));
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
    team::start_back(&tm, &rt, "77", 0, &[back(&tm, "builder", None, first)], &|_| {});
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

/// Where the agents' own logs are, as the brain looks for them.
pub(crate) fn logs(k: &Kit) -> (PathBuf, PathBuf) {
    (k.t.home().join(".claude/projects"), k.t.home().join(".codex/sessions"))
}

/// The folder of one agent's copy, made when it isn't there.
pub(crate) fn copy_of(k: &Kit, role: &str) -> String {
    back(&load(&k.teams), role, None, First::Quiet).cwd
}

/// One look at `rows` in boot `boot`, as listed at `at`, its live agents in the states given.
pub(crate) fn look_in(k: &Kit, rt: &Runtime, at: i64, boot: &str, rows: &[Value], states: &[(&str, &str)]) {
    let pane = |r: &Value| {
        let l = &r["labels"];
        let state = states.iter().find(|(role, _)| l["assieme.role"] == *role).map_or("idle", |s| s.1);
        json!({"role": l["assieme.role"], "address": r["address"], "state": state, "agent": l["assieme.kind"],
               "briefed": l["assieme.briefed"] == "1"})
    };
    let panes: Vec<Value> = rows.iter().filter(|r| r["state"] == "live").map(pane).collect();
    let views = BTreeMap::from([("shop".to_string(), json!({ "panes": panes }))]);
    let (claude, codex) = logs(k);
    let (dirs, now) = (Dirs { claude: &claude, codex: &codex }, Now { ms: at, boot: Some(boot) });
    comeback::look(rt, rows, &views, &BTreeSet::new(), &dirs, &now);
}

/// A live row of run 77: the agent in its own copy and, when given, conversation `id`.
fn in_copy(k: &Kit, role: &str, address: &str, id: &str) -> Value {
    let mut r = row(role, address, "live", "", "77");
    r["cwd"] = json!(copy_of(k, role));
    r["labels"]["assieme.kind"] = json!(if role == "codexer" { "codex" } else { "claude" });
    if !id.is_empty() {
        r["labels"][team::SESSION] = json!(id);
    }
    r
}

fn end_all(rows: &[Value]) -> Vec<Value> {
    let end = |r: &Value| {
        let mut r = r.clone();
        (r["state"], r["reason"]) = (json!("finished"), json!("stopped_by_restart"));
        r
    };
    rows.iter().map(end).collect()
}

/// The team as it runs: its agents as (role, state), each in conversation `id-<role>`, with its log.
fn run_team(k: &Kit, rt: &Runtime, agents: &[(&str, &str)]) -> Vec<Value> {
    let (claude, codex) = logs(k);
    let rows: Vec<Value> =
        agents.iter().map(|(r, _)| in_copy(k, r, &format!("t-old-{r}"), &format!("id-{r}"))).collect();
    for (r, (role, _)) in rows.iter().zip(agents) {
        let (cwd, id) = (r["cwd"].as_str().unwrap(), format!("id-{role}"));
        if *role == "codexer" {
            codex_log(&codex, cwd, &id, json!("cli"))
        } else {
            claude_log(&claude, cwd, &id, "cli")
        }
    }
    look_in(k, rt, ms(), "a", &rows, agents);
    rows
}

/// [`run_team`], cut off by a Mac restart.
fn cut_team(k: &Kit, rt: &Runtime, agents: &[(&str, &str)]) {
    let rows = run_team(k, rt, agents);
    comeback::forget_look();
    look_in(k, rt, ms(), "b", &end_all(&rows), &[]);
    assert_eq!(comeback::run_of("shop").unwrap().cause, Some(Cause::MacRestart));
}

/// The rows as the core lists them once Assieme has stopped them.
fn killed(rows: &[Value]) -> Vec<Value> {
    let end = |r: &Value| {
        let mut r = r.clone();
        (r["state"], r["reason"]) = (json!("finished"), json!("killed"));
        r
    };
    rows.iter().map(end).collect()
}

/// [`run_team`], which the core lists as running.
pub(crate) fn listed_team(k: &Kit, core: &testkit::FakeCore, rt: &Runtime, agents: &[(&str, &str)]) -> Vec<Value> {
    let rows = run_team(k, rt, agents);
    core.answer("terminal.list", json!({ "terminals": rows }));
    rows
}

/// The team, stopped by hand: its rows as listed from then on, after two looks at them.
fn stopped_team(k: &Kit, core: &testkit::FakeCore, rt: &Runtime, agents: &[(&str, &str)]) -> Vec<Value> {
    let gone = killed(&listed_team(k, core, rt, agents));
    assert_eq!(team::stop(rt, "shop").unwrap(), agents.len());
    core.answer("terminal.list", json!({ "terminals": gone }));
    look_in(k, rt, ms() + 1, "a", &gone, &[]);
    look_in(k, rt, ms() + 2, "a", &gone, &[]);
    gone
}

pub(crate) fn brain_of(k: &Kit, rt: &Runtime) -> assieme_brain::teammap::Brain {
    use std::sync::Arc;
    let (claude, codex) = logs(k);
    let answers = Arc::new(assieme_brain::answers::Answers::new());
    assieme_brain::teammap::Brain::new(claude, codex, rt.clone(), Arc::new(starter(k, rt)), answers)
}

const STOPPED: &str = "You were stopped by the person while you were working. Carry on from where you were. If you were \
                       waiting for an answer, ask again.";

pub(crate) fn starter(k: &Kit, rt: &Runtime) -> Starter {
    Starter::new(rt.clone(), k.teams.clone(), Box::new(BTreeSet::new))
}

/// The offered agent's row.
fn offered(s: &Starter, role: &str) -> Value {
    let offers = s.cut_off();
    let agents = offers.first().and_then(|o| o["agents"].as_array().cloned()).unwrap_or_default();
    agents.into_iter().find(|a| a["role"] == role).unwrap_or_default()
}

/// The brain's own folder of teams is this kit's.
pub(crate) fn own_teams(k: &Kit) {
    std::fs::create_dir_all(quiet::state_dir()).unwrap();
    std::os::unix::fs::symlink(&k.teams, quiet::state_dir().join("teams")).unwrap();
}

pub(crate) fn no_message_waits() {
    soon("the messages", || {
        quiet::read_json(&quiet::state_dir().join("briefs/.pending/pending.json"), json!({})) == json!({})
    });
}

fn brought_back() -> Vec<Value> {
    let rows = activity::list_rows(Some("shop"), "all", None, None);
    rows["rows"].as_array().unwrap().iter().filter(|r| r["action"] == "bring_back").cloned().collect()
}

#[test]
fn one_click_brings_the_team_back() {
    let k = three();
    let (core, rt) = core(&k, vec![], "");
    own_addresses(&core);
    cut_team(&k, &rt, &[("lead", "working"), ("builder", "idle"), ("codexer", "working")]);
    let pause = json!({"at": quiet::stamp(at(ms())), "of": "n1", "address": "t-old-codexer", "stopped": true,
                       "notes": [], "measured": {}});
    quiet::write_json(&quiet::path(&["fixes.json"]), &json!({"paused": {"shop/codexer": pause}})).unwrap();
    let s = starter(&k, &rt);
    let offer = &s.cut_off()[0];
    assert_eq!((&offer["team"], &offer["cause"], &offer["live"]), (&json!("shop"), &json!("mac_restart"), &json!(0)));
    let shown = |role: &str| (offered(&s, role)["was"].clone(), offered(&s, role)["then"].clone());
    assert_eq!(shown("lead"), (json!("working"), json!("carry_on")));
    assert_eq!(shown("builder"), (json!("waiting"), json!("wait")));
    assert_eq!(shown("codexer"), (json!("paused"), json!("wait")));

    assert_eq!(s.bring_back("shop").unwrap(), json!({"team": "shop"}));
    agent_start::wait_done(&s);
    no_message_waits();
    let argv = started(&core);
    assert_eq!(argv.len(), 3);
    assert!(argv[0].contains("--resume id-lead"), "its lead first: {argv:?}");
    assert!(argv.iter().any(|a| a.contains("resume id-codexer")), "{argv:?}");
    let sent = core.calls("terminal.send");
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0]["terminal"], "t-new-1");
    assert!(sent[0]["text"].as_str().unwrap().starts_with("Your Mac restarted while you were working."), "{sent:?}");
    assert!(comeback::run_of("shop").is_none() && s.cut_off().is_empty());
    assert!(fixes::is_paused("shop", "codexer"));
    let rows = brought_back();
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0]["title"], "You brought shop back after your Mac restarted");
    assert!(rows[0].to_string().contains("Back: lead, builder, codexer."), "{rows:?}");
}

#[test]
fn two_clicks_start_each_agent_once() {
    let k = three();
    let (core, rt) = core(&k, vec![], "");
    core.answer_each("terminal.run", |n, _| {
        std::thread::sleep(Duration::from_millis(300));
        json!({"address": format!("t-new-{n}")})
    });
    cut_team(&k, &rt, &[("lead", "working"), ("builder", "idle")]);
    let s = starter(&k, &rt);
    std::thread::scope(|on| {
        for _ in 0..2 {
            on.spawn(|| assert_eq!(s.bring_back("shop").unwrap(), json!({"team": "shop"})));
        }
    });
    assert!(s.cut_off().is_empty(), "offered while it starts");
    assert_eq!(s.bring_back("shop").unwrap(), json!({"team": "shop"}), "a click while it starts");
    agent_start::wait_done(&s);
    no_message_waits();
    assert_eq!(started(&core).len(), 2);
    let late = s.bring_back("shop").unwrap_err();
    assert_eq!(late.message, "shop has no agents to bring back.");
}

#[test]
fn an_agent_that_ends_right_after_its_return_gets_a_row() {
    let k = three();
    let (core, rt) = core(&k, vec![], "");
    cut_team(&k, &rt, &[("lead", "working")]);
    core.answer("terminal.get", json!({"state": "finished"}));
    core.answer("terminal.read", json!({"text": "Starting\nNo conversation found with session ID: id-lead\n"}));
    let (s, listed) = (starter(&k, &rt), ms());
    s.bring_back("shop").unwrap();
    agent_start::wait_done(&s);
    // a look that listed the terminals while it still ran, then one that sees it ended
    let mut short = in_copy(&k, "lead", "t-new", "id-lead");
    look_in(&k, &rt, listed, "b", std::slice::from_ref(&short), &[]);
    (short["state"], short["reason"]) = (json!("finished"), json!("exited"));
    look_in(&k, &rt, ms() + 1, "b", &[short], &[]);
    let text = "lead ended right after it returned: No conversation found with session ID: id-lead";
    assert_eq!(offered(&s, "lead")["problem"], json!({"text": text, "why": "start", "fresh": true}));
    assert_eq!(s.records(), Vec::<Value>::new(), "the offer shows it, not the start");
    assert_eq!(brought_back(), Vec::<Value>::new());
}

#[test]
fn a_look_while_an_agent_returns_keeps_its_row_when_it_then_ends() {
    let k = three();
    let (core, rt) = core(&k, vec![], "");
    cut_team(&k, &rt, &[("lead", "working")]);
    core.answer("terminal.get", json!({"state": "live", "status": {}}));
    let (s, live) = (starter(&k, &rt), in_copy(&k, "lead", "t-new", "id-lead"));
    s.bring_back("shop").unwrap();
    soon("its terminal", || !started(&core).is_empty());
    look_in(&k, &rt, ms() + 1, "b", &[live], &[]);
    core.answer("terminal.read", json!({"text": "No conversation found with session ID: id-lead\n"}));
    core.answer("terminal.get", json!({"state": "finished"}));
    agent_start::wait_done(&s);
    let text = "lead ended right after it returned: No conversation found with session ID: id-lead";
    assert_eq!(offered(&s, "lead")["problem"], json!({"text": text, "why": "start", "fresh": true}));
}

#[test]
fn restarting_the_only_agent_back_keeps_the_others_offered() {
    let k = three();
    let (core, rt) = core(&k, vec![], "");
    cut_team(&k, &rt, &[("lead", "idle"), ("builder", "idle")]);
    comeback::returned("shop", "lead", "t-back", 1000, Some("id-lead".into()));
    let (s, live) = (starter(&k, &rt), in_copy(&k, "lead", "t-back", "id-lead"));
    core.answer_each(
        "terminal.list",
        move |n, _| json!({"terminals": if n == 1 { vec![live.clone()] } else { vec![] }}),
    );
    agenttools::restart(&k.teams, &rt, "shop", "lead").unwrap();
    soon("the restart", || !started(&core).is_empty());
    soon("its brief", || !texts_to(&core, "t-new").is_empty()); // the start's own thread is done
    let mut again = in_copy(&k, "lead", "t-new", "");
    again["labels"][team::RUN] = core.calls("terminal.run")[0]["labels"][team::RUN].clone();
    look_in(&k, &rt, ms() + 1, "b", &[again], &[]);
    assert_ne!(offered(&s, "builder"), Value::Null, "the person has not chosen yet");
    assert_eq!(entry("builder")["session"], "id-builder");
}

/// Restarts builder while a question still keeps its first message back, its earlier terminals long forgotten by the
/// core. Returns the arguments it starts with again.
fn restarted_before_its_message(was_briefed: bool, fresh: bool) -> String {
    let k = three();
    let (core, rt) = core(&k, vec![], "");
    cut_team(&k, &rt, &[("builder", "working")]);
    if !was_briefed {
        let mut old = in_copy(&k, "builder", "t-old-2", "id-builder");
        old["labels"][team::BRIEFED] = json!("");
        comeback::withdraw("shop", None);
        look_in(&k, &rt, ms(), "a", std::slice::from_ref(&old), &[]);
        comeback::forget_look();
        look_in(&k, &rt, ms(), "b", &end_all(&[old]), &[]);
    }
    let s = starter(&k, &rt);
    assert_eq!(offered(&s, "builder")["then"], if was_briefed { "carry_on" } else { "brief" });
    core.answer("terminal.read", json!({"text": " ❯ 1. Resume from summary\n   2. Resume full session as-is"}));
    if fresh { s.start_fresh("shop", "builder") } else { s.bring_back("shop") }.unwrap();
    agent_start::wait_done(&s);
    assert_eq!(texts_to(&core, "t-new"), Vec::<String>::new(), "the question is the person's");

    let mut now = in_copy(&k, "builder", "t-new", "");
    now["labels"] = core.calls("terminal.run")[0]["labels"].clone();
    core.answer_each(
        "terminal.list",
        move |n, _| json!({"terminals": if n == 1 { vec![now.clone()] } else { vec![] }}),
    );
    if !fresh {
        std::fs::write(Path::new(&copy_of(&k, "builder")).join("half-done.txt"), "work\n").unwrap();
    }
    core.answer("terminal.read", json!({"text": "> "}));
    agenttools::restart(&k.teams, &rt, "shop", "builder").unwrap();
    soon("the restart", || started(&core).len() == 2);
    soon("its brief", || !texts_to(&core, "t-new").is_empty()); // the start's own thread is done
    started(&core)[1].clone()
}

#[test]
fn restart_before_its_message_keeps_a_returned_agents_conversation() {
    for was_briefed in [true, false] {
        let argv = restarted_before_its_message(was_briefed, false);
        assert!(argv.contains("--continue"), "briefed before the cut: {was_briefed}: {argv}");
    }
}

#[test]
fn restart_before_its_brief_starts_an_agent_made_fresh_anew() {
    let argv = restarted_before_its_message(true, true);
    assert!(!argv.contains("--continue") && !argv.contains("--resume"), "{argv}");
}

/// Brought over from a folder that is gone since: it ran in a copy of Assieme's, and its conversation is there.
#[test]
fn an_agent_whose_brought_over_folder_is_gone_returns_to_its_conversation() {
    let k = three();
    let (core, rt) = core(&k, vec![], "");
    let gone = json!({"worktree": "/gone/elsewhere"});
    newteam::rewrite_role(&k.teams.join("shop"), "lead", gone.as_object().unwrap()).unwrap();
    cut_team(&k, &rt, &[("lead", "idle")]);
    let s = starter(&k, &rt);
    s.bring_back("shop").unwrap();
    agent_start::wait_done(&s);
    assert!(started(&core)[0].contains("--resume id-lead"), "{:?}", started(&core));
}

/// Claude Code's question about a large conversation, say: the agent is there, and the question is the person's.
#[test]
fn an_agent_that_has_not_reported_yet_counts_as_returned() {
    let k = three();
    let (core, rt) = core(&k, vec![], "");
    core.answer("terminal.read", json!({"text": REVIEW}));
    cut_team(&k, &rt, &[("codexer", "idle")]);
    let s = starter(&k, &rt);
    s.bring_back("shop").unwrap();
    agent_start::wait_done(&s);
    assert_eq!(s.records()[0]["roles"][0]["state"], "needs-you");
    assert!(comeback::run_of("shop").is_none());
    assert_eq!(entry("codexer")["address"], "t-new");
}

#[test]
fn stopping_a_partly_returned_team_withdraws_its_offer() {
    let k = three();
    let (core, rt) = core(&k, vec![], "");
    cut_team(&k, &rt, &[("lead", "idle"), ("builder", "idle")]);
    comeback::returned("shop", "lead", "t-new", 1000, Some("id-lead".into()));
    let s = starter(&k, &rt);
    assert_eq!((&s.cut_off()[0]["live"], offered(&s, "lead")), (&json!(1), Value::Null));
    core.answer("terminal.list", json!({"terminals": [in_copy(&k, "lead", "t-new", "id-lead")]}));
    team::stop(&rt, "shop").unwrap();
    assert!(s.cut_off().is_empty());
    let run = comeback::run_of("shop").unwrap();
    assert!(run.roles.len() == 2 && run.roles.values().all(|e| e.cut.as_deref() == Some("stopped")), "{run:?}");
}

#[test]
fn discarding_a_cut_off_agents_work_withdraws_it() {
    let k = three();
    own_teams(&k);
    let (_core, rt) = core(&k, vec![], "");
    cut_team(&k, &rt, &[("lead", "idle"), ("builder", "idle")]);
    unsafe { std::env::set_var("ASSIEME_ASM_SOCKET", &rt.sock) };
    let (methods, _, _) = assieme_brain::wiring::brain();
    let tip = git(Path::new(&copy_of(&k, "builder")), &["rev-parse", "HEAD"]);
    let ask = json!({"id": 1, "method": "review.discard", "params": {"team": "shop", "role": "builder", "tip": tip}});
    let reply = methods.reply_trusted(ask.to_string().as_bytes());
    assert_eq!(reply["error"], Value::Null, "{reply}");
    let left = comeback::run_of("shop").unwrap().roles;
    assert_eq!(left.keys().collect::<Vec<_>>(), ["lead"]);
}

#[test]
fn a_copy_on_another_branch_is_its_own_row_and_the_rest_return() {
    let k = three();
    let (core, rt) = core(&k, vec![], "");
    own_addresses(&core);
    cut_team(&k, &rt, &[("lead", "idle"), ("builder", "idle")]);
    let copy = PathBuf::from(copy_of(&k, "builder"));
    git(&copy, &["switch", "-q", "-c", "mine"]);
    let s = starter(&k, &rt);
    s.bring_back("shop").unwrap();
    agent_start::wait_done(&s);
    let text = "builder's copy is on the branch mine. Switch it back to assieme/shop/builder, then try again.";
    let to = |now: &str| json!({"now": now, "own": "assieme/shop/builder", "commits": 0});
    assert_eq!(
        offered(&s, "builder")["problem"],
        json!({"text": text, "why": "branch", "fresh": false, "switch": to("mine")})
    );
    assert_eq!((started(&core).len(), &s.cut_off()[0]["live"]), (1, &json!(1)));
    assert!(brought_back()[0].to_string().contains("Back: lead. Not back: builder."), "{:?}", brought_back());

    git(&copy, &["switch", "-q", "--detach"]);
    let said = s.bring_back("shop").unwrap();
    assert_eq!(said["stays"]["role"], "builder", "no agent returns, so the press gets the reason: {said}");
    assert_eq!(said["stays"]["problem"], offered(&s, "builder")["problem"]);
    let text = "builder's copy is on no branch. Switch it back to assieme/shop/builder, then try again.";
    assert_eq!(offered(&s, "builder")["problem"]["text"], text);
    assert_eq!(offered(&s, "builder")["problem"]["switch"], to(""));
    assert_eq!(started(&core).len(), 1);

    git(&copy, &["switch", "-q", "assieme/shop/builder"]);
    // its lead runs, and the project has this one running team
    core.answer("terminal.list", json!({"terminals": [in_copy(&k, "lead", "t-new-1", "id-lead")]}));
    s.bring_back("shop").unwrap();
    agent_start::wait_done(&s);
    let runs = core.calls("terminal.run");
    assert_eq!(runs.len(), 2);
    assert_eq!((&runs[1]["labels"][team::RUN], &runs[1]["labels"][team::ROLE]), (&json!("77"), &json!("builder")));
    assert_eq!(runs[1]["parent"], "t-new-1");
    assert!(s.cut_off().is_empty());
}

#[test]
fn an_unknown_conversation_never_starts_a_new_one() {
    let k = three();
    let (core, rt) = core(&k, vec![], "");
    cut_team(&k, &rt, &[("lead", "working"), ("builder", "working")]);
    std::fs::remove_dir_all(logs(&k).0).unwrap(); // Claude Code cleared its old conversations
    let s = starter(&k, &rt);
    s.bring_back("shop").unwrap();
    let text = "lead can't go back to its conversation: it was not found.";
    assert_eq!(offered(&s, "lead")["problem"], json!({"text": text, "why": "conversation", "fresh": true}));
    assert!(started(&core).is_empty() && s.records().is_empty());
}

#[test]
fn an_agent_without_a_known_conversation_says_so() {
    let k = three();
    let (core, rt) = core(&k, vec![], "");
    let rows = [in_copy(&k, "lead", "t-old-lead", "")];
    look_in(&k, &rt, ms(), "a", &rows, &[]);
    comeback::forget_look();
    look_in(&k, &rt, ms(), "b", &end_all(&rows), &[]);
    let s = starter(&k, &rt);
    s.bring_back("shop").unwrap();
    let text = "lead can't go back to its conversation: Assieme doesn't know which one it was.";
    assert_eq!(offered(&s, "lead")["problem"], json!({"text": text, "why": "conversation", "fresh": true}));
    assert!(started(&core).is_empty());
}

#[test]
fn start_it_fresh_keeps_the_changes() {
    let k = three();
    let (core, rt) = core(&k, vec![], "");
    cut_team(&k, &rt, &[("lead", "idle")]);
    brief::save("shop", Some("Ship the goal"), None).unwrap();
    let half = Path::new(&copy_of(&k, "lead")).join("half-done.txt");
    std::fs::write(&half, "work\n").unwrap();
    let s = starter(&k, &rt);
    assert_eq!(s.start_fresh("shop", "lead").unwrap(), json!({"team": "shop"}));
    agent_start::wait_done(&s);
    no_message_waits();
    let sent = texts_to(&core, "t-new").join("\n");
    for part in ["Your assieme tools", "This copy may hold work from an earlier conversation", "Ship the goal"] {
        assert!(sent.contains(part), "{part}: {sent}");
    }
    assert!(half.is_file() && !started(&core)[0].contains("--resume"), "{:?}", started(&core));
    assert!(s.cut_off().is_empty());
    assert_eq!(entry("lead")["session"], Value::Null, "cut off again, it would return to the old conversation");
}

#[test]
fn start_it_fresh_after_the_copy_is_gone() {
    let k = three();
    let (core, rt) = core(&k, vec![], "");
    cut_team(&k, &rt, &[("builder", "working")]);
    let copy = PathBuf::from(copy_of(&k, "builder"));
    std::fs::remove_dir_all(&copy).unwrap();
    let s = starter(&k, &rt);
    s.bring_back("shop").unwrap();
    let text = "builder's copy of the project is gone.";
    assert_eq!(offered(&s, "builder")["problem"], json!({"text": text, "why": "copy", "fresh": true}));
    assert!(!copy.exists() && started(&core).is_empty(), "made again without a click");
    s.start_fresh("shop", "builder").unwrap();
    agent_start::wait_done(&s);
    no_message_waits();
    assert!(copy.join("README").is_file());
    assert_eq!(started(&core).len(), 1);
    assert!(s.cut_off().is_empty());
}

#[test]
fn a_team_never_briefed_starts_with_its_brief() {
    let k = three();
    let (core, rt) = core(&k, vec![], "");
    own_addresses(&core);
    brief::save("shop", Some("Ship the goal"), None).unwrap();
    let mut rows = [in_copy(&k, "lead", "t-old-lead", ""), in_copy(&k, "builder", "t-old-builder", "")];
    rows.iter_mut().for_each(|r| r["labels"][team::BRIEFED] = json!(""));
    look_in(&k, &rt, ms(), "a", &rows, &[]);
    comeback::forget_look();
    look_in(&k, &rt, ms(), "b", &end_all(&rows), &[]);
    let s = starter(&k, &rt);
    assert_eq!(offered(&s, "lead")["then"], "brief");
    s.bring_back("shop").unwrap();
    agent_start::wait_done(&s);
    no_message_waits();
    let (lead, builder) = (texts_to(&core, "t-new-1").join("\n"), texts_to(&core, "t-new-2").join("\n"));
    assert!(lead.contains("Your assieme tools") && lead.contains("Ship the goal"), "{lead}");
    assert!(builder.contains("Your assieme tools") && !builder.contains("Ship the goal"), "{builder}");
}

#[test]
fn returned_then_cut_off_again_is_offered_once_with_the_same_id() {
    let k = three();
    let (_core, rt) = core(&k, vec![], "");
    cut_team(&k, &rt, &[("lead", "idle")]);
    let s = starter(&k, &rt);
    s.bring_back("shop").unwrap();
    agent_start::wait_done(&s);
    let mut back = in_copy(&k, "lead", "t-new", "id-lead");
    back["created_ms"] = entry("lead")["created_ms"].clone();
    look_in(&k, &rt, ms() + 1, "b", std::slice::from_ref(&back), &[]);
    comeback::forget_look();
    look_in(&k, &rt, ms() + 2, "c", &end_all(&[back]), &[]);
    assert_eq!(s.cut_off().len(), 1);
    assert_eq!(entry("lead")["session"], "id-lead");
}

/// The team's Start fresh keeps what an agent had not committed, as its own words and one agent's Start it fresh do.
#[test]
fn start_fresh_for_the_team_keeps_unsaved_changes() {
    let k = three();
    let (core, rt) = core(&k, vec![], "");
    cut_team(&k, &rt, &[("lead", "idle")]);
    let work = Path::new(&copy_of(&k, "lead")).join("half-done.txt");
    std::fs::write(&work, "work\n").unwrap();
    let s = starter(&k, &rt);
    s.start_again("shop", "").unwrap();
    agent_start::wait_done(&s);
    assert!(!started(&core).is_empty());
    assert_eq!(std::fs::read_to_string(&work).unwrap(), "work\n");
    assert!(s.cut_off().is_empty());
}

#[test]
fn starting_a_team_that_was_not_cut_off_refuses_unsaved_changes() {
    let k = three();
    let (core, rt) = core(&k, vec![], "");
    cut_team(&k, &rt, &[("lead", "idle")]);
    std::fs::write(Path::new(&copy_of(&k, "lead")).join("half-done.txt"), "work\n").unwrap();
    let s = starter(&k, &rt);
    comeback::withdraw("shop", None);
    let err = s.start_again("shop", "").unwrap_err();
    assert!(err.message.contains("lead's copy has changes that aren't saved yet"), "{err:?}");
    assert!(started(&core).is_empty());
}

#[test]
fn leaving_it_stopped_moves_the_team_to_recent_teams() {
    use assieme_brain::{answers::Answers, teammap::Brain};
    use std::sync::Arc;
    let k = three();
    own_teams(&k);
    let (_core, rt) = core(&k, vec![], "");
    cut_team(&k, &rt, &[("lead", "idle"), ("builder", "idle")]);
    let (claude, codex) = logs(&k);
    let starter = Arc::new(starter(&k, &rt));
    let brain = Arc::new(Brain::new(claude, codex, rt, starter.clone(), Arc::new(Answers::new())));
    let mut methods = assieme_brain::methods();
    Brain::handlers(brain.clone()).into_iter().for_each(|(name, h)| methods.insert(name, h));
    let leave = |params: Value| {
        let ask = json!({"id": 1, "method": "team.leave_stopped", "params": params});
        assert_eq!(methods.reply_trusted(ask.to_string().as_bytes())["result"], json!({"ok": true}));
    };
    leave(json!({"team": "shop", "role": "builder"}));
    assert_eq!((offered(&starter, "builder"), starter.cut_off().len()), (Value::Null, 1));
    assert_eq!(brain.recent()["teams"], json!([]), "offered, and in Recent teams too");
    leave(json!({"team": "shop"}));
    assert!(starter.cut_off().is_empty());
    assert_eq!(brain.recent()["teams"][0]["name"], "shop");
    assert_eq!(brain.recent()["teams"][0]["bring_back"], true);
    leave(json!({"team": "shop"})); // no offer: no error
}

#[test]
fn another_running_team_in_the_project_is_still_refused() {
    let k = three();
    cut_team(&k, &Runtime::new("t", Some(k.t.0.join("none.sock"))), &[("lead", "idle")]);
    let saved = std::fs::read_to_string(k.teams.join("shop/team.toml")).unwrap();
    std::fs::create_dir_all(k.teams.join("other")).unwrap();
    std::fs::write(k.teams.join("other/team.toml"), saved.replace("name = \"shop\"", "name = \"other\"")).unwrap();
    let mut live = row("lead", "t-other", "live", "", "78");
    live["labels"]["assieme.team"] = json!("other");
    let (core, rt) = core(&k, vec![live], "");
    let s = starter(&k, &rt);
    let want = "This project already has a running team: other. Stop it first.";
    assert_eq!(s.bring_back("shop").unwrap_err().message, want);
    assert_eq!(s.start_fresh("shop", "lead").unwrap_err().message, want);
    assert!(started(&core).is_empty());
    assert_eq!(s.cut_off().len(), 1, "the offer stays");
}

#[test]
fn an_agent_taken_out_of_the_team_is_withdrawn() {
    let k = three();
    let (core, rt) = core(&k, vec![], "");
    cut_team(&k, &rt, &[("lead", "idle"), ("builder", "idle")]);
    assieme_brain::newteam::forget_role(&k.teams.join("shop"), "builder").unwrap();
    let s = starter(&k, &rt);
    s.bring_back("shop").unwrap();
    agent_start::wait_done(&s);
    assert_eq!(started(&core).len(), 1);
    assert!(s.cut_off().is_empty());
}

#[test]
fn a_stopped_team_keeps_its_conversations_and_is_not_offered() {
    let k = three();
    own_teams(&k);
    let (core, rt) = core(&k, vec![], "");
    let mut rows = run_team(&k, &rt, &[]);
    for role in ["lead", "builder"] {
        let mut r = in_copy(&k, role, &format!("t-old-{role}"), &format!("id-{role}"));
        r["created_ms"] = json!(ms() - 600_000);
        rows.push(r);
    }
    look_in(&k, &rt, ms(), "a", &rows, &[("lead", "asking")]);
    core.answer("terminal.list", json!({ "terminals": rows }));
    for team in ["shop", "shop", "other"] {
        let team = Some(team);
        assieme_brain::live::record(assieme_brain::live::Record {
            action: "quiet",
            team,
            by: "assieme",
            ..Default::default()
        });
    }
    let brain = brain_of(&k, &rt);
    assert_eq!(brain.stop("shop", false).unwrap(), json!({"stopped": 2, "running": []}));
    let mut gone = killed(&rows);
    gone.iter_mut().for_each(|r| r["status_ms"] = json!(ms() + 1000));
    core.answer("terminal.list", json!({ "terminals": gone }));
    look_in(&k, &rt, ms() + 1, "a", &gone, &[]);
    look_in(&k, &rt, ms() + 2, "a", &gone, &[]);

    let s = starter(&k, &rt);
    assert_eq!(s.cut_off(), Vec::<Value>::new());
    let run = comeback::run_of("shop").unwrap();
    assert_eq!((run.roles.len(), run.cause), (2, None), "a stop by hand is no crash");
    assert_eq!(run.roles["lead"].session.as_deref(), Some("id-lead"));
    let recent = brain.recent()["teams"][0].clone();
    assert_eq!((&recent["bring_back"], &recent["asks"], &recent["fixed"]), (&json!(true), &json!(["lead"]), &json!(2)));

    // also once the brain has started again, after a restart of the Mac
    comeback::forget_look();
    look_in(&k, &rt, ms() + 3, "b", &[], &[]);
    look_in(&k, &rt, ms() + 4, "b", &[], &[]);
    assert_eq!((s.cut_off(), comeback::run_of("shop").unwrap().roles.len()), (vec![], 2));
}

#[test]
fn a_team_without_a_record_cannot_be_brought_back() {
    let k = three();
    own_teams(&k);
    let (_core, rt) = core(&k, vec![], "");
    let recent = brain_of(&k, &rt).recent()["teams"][0].clone();
    assert_eq!((&recent["bring_back"], &recent["asks"], &recent["fixed"]), (&json!(false), &json!([]), &json!(0)));
}

#[test]
fn bringing_a_stopped_team_back_resumes_each_conversation() {
    let k = three();
    let (core, rt) = core(&k, vec![], "");
    own_addresses(&core);
    stopped_team(&k, &core, &rt, &[("lead", "asking"), ("builder", "idle"), ("codexer", "idle")]);
    let s = starter(&k, &rt);
    assert_eq!(s.bring_back("shop").unwrap(), json!({"team": "shop"}));
    agent_start::wait_done(&s);
    no_message_waits();
    let argv = started(&core);
    assert_eq!(argv.len(), 3, "{argv:?}");
    for id in ["--resume id-lead", "--resume id-builder", "resume id-codexer"] {
        assert!(argv.iter().any(|a| a.contains(id)), "{id}: {argv:?}");
    }
    let sent = core.calls("terminal.send");
    assert_eq!(sent.len(), 1, "{sent:?}");
    let text = sent[0]["text"].as_str().unwrap();
    assert!(sent[0]["terminal"] == "t-new-1" && text == STOPPED, "{sent:?}");
    assert!(comeback::run_of("shop").is_none());
    let rows = brought_back();
    assert_eq!((rows.len(), &rows[0]["title"]), (1, &json!("You brought shop back")));
}

#[test]
fn one_stopped_agent_returns_alone() {
    let k = three();
    own_teams(&k);
    let (core, rt) = core(&k, vec![], "");
    let rows = listed_team(&k, &core, &rt, &[("lead", "working"), ("builder", "idle"), ("codexer", "idle")]);
    let brain = brain_of(&k, &rt);
    for (i, role) in ["lead", "builder"].into_iter().enumerate() {
        brain.stop_agent("shop", role).unwrap();
        let now = [killed(&rows[..=i]), rows[i + 1..].to_vec()].concat();
        core.answer("terminal.list", json!({ "terminals": now }));
    }
    let panes = brain.map("shop").unwrap()["panes"].as_array().unwrap().clone();
    let can = |role: &str| panes.iter().find(|p| p["role"] == role).unwrap()["can_return"].clone();
    assert_eq!((can("lead"), can("codexer")), (json!(true), Value::Null));

    let s = starter(&k, &rt);
    s.return_to("shop", Some("lead"), false).unwrap();
    agent_start::wait_done(&s);
    no_message_waits();
    let argv = started(&core);
    assert!(argv.len() == 1 && argv[0].contains("--resume id-lead"), "{argv:?}");
    assert_eq!(core.calls("terminal.run")[0]["labels"][team::RUN], "77", "it joins its team's run");
    assert_eq!(core.calls("terminal.kill"), [json!({"terminal": "t-old-lead"}), json!({"terminal": "t-old-builder"})]);
    assert_eq!((&entry("builder")["cut"], &entry("codexer")["address"]), (&json!("stopped"), &json!("t-old-codexer")));
    assert_eq!(brought_back()[0]["title"], "You brought lead back");
}

#[test]
fn an_agent_stopped_by_hand_stays_out_of_a_restart_offer() {
    let k = three();
    let (core, rt) = core(&k, vec![], "");
    own_addresses(&core);
    let rows = run_team(&k, &rt, &[("lead", "working"), ("builder", "idle"), ("codexer", "idle")]);
    rt.stop("t-old-lead").unwrap();
    comeback::forget_look();
    let ended = [killed(&rows[..1]), end_all(&rows[1..])].concat();
    look_in(&k, &rt, ms(), "b", &ended, &[]);
    // the team's own page offers Bring back too, also for those nobody stopped
    core.answer("terminal.list", json!({ "terminals": ended }));
    let map = brain_of(&k, &rt).map("shop").unwrap();
    assert!(map["panes"].as_array().unwrap().iter().all(|p| p["can_return"] == true), "{map}");
    let s = starter(&k, &rt);
    let offer = s.cut_off()[0].clone();
    let names: Vec<&str> = offer["agents"].as_array().unwrap().iter().map(|a| a["role"].as_str().unwrap()).collect();
    assert_eq!(
        (names, &offer["cause"], &offer["live"]),
        (vec!["builder", "codexer"], &json!("mac_restart"), &json!(0))
    );
    s.bring_back("shop").unwrap();
    agent_start::wait_done(&s);
    assert_eq!(started(&core).len(), 2);
    assert_eq!(entry("lead")["cut"], "stopped");
    assert!(s.cut_off().is_empty());
}

#[test]
fn messages_to_a_stopped_agent_do_not_wait_for_it() {
    let w = world();
    let _core = testkit::FakeCore::start(&w.t.0.join("core.sock"), [("terminal.kill", json!({}))].into());
    let log = w.t.0.join("actions.jsonl");
    w.cut("a", "a", &[dead("lead", "t1", "stopped_by_restart")]);
    comeback::returned("shop", "lead", "t1", 1000, None); // also one that returned a moment ago
    pause_lead(ms());
    let began = ms();
    w.rt.stop("t1").unwrap();
    assert_eq!(entry("lead")["cut"], "stopped");
    assert!(!comeback::holds("shop", "lead", began - 60_000));
    assert!(!comeback::holds_note(&json!({"to": "t1"}), began - 60_000));
    let gone = view("t1", "exited");
    fixes::check_outcomes(std::slice::from_ref(&gone), &w.rt, Some(&log), None);
    budget::check("shop", &gone, &w.rt, at(ms()), None, Some(&log));
    assert!(!fixes::is_paused("shop", "lead") && !budget::is_paused("shop", "lead"));
}

#[test]
fn a_look_during_the_stop_keeps_the_record() {
    let w = world();
    let core = testkit::FakeCore::start(&w.t.0.join("core.sock"), [].into());
    w.look("a", &[alive("lead", "t1")]);
    let (claude, codex, rt) = (w.claude(), w.codex(), w.rt.clone());
    core.answer_each("terminal.kill", move |_, _| {
        let (dirs, now) = (Dirs { claude: &claude, codex: &codex }, Now { ms: ms(), boot: Some("a") });
        comeback::look(&rt, &[dead("lead", "t1", "killed")], &BTreeMap::new(), &BTreeSet::new(), &dirs, &now);
        json!({})
    });
    w.rt.stop("t1").unwrap();
    assert_eq!(entry("lead")["cut"], "stopped");
}

/// Stop pressed while an agent returns: its new terminal has ended before the return is recorded.
#[test]
fn a_stop_while_an_agent_returns_keeps_its_conversation() {
    let w = world();
    let _core = testkit::FakeCore::start(&w.t.0.join("core.sock"), [("terminal.kill", json!({}))].into());
    w.cut("a", "a", &[dead("lead", "t1", "server_stop")]);
    w.rt.stop("t9").unwrap();
    comeback::returned("shop", "lead", "t9", 1000, Some("id-lead".into()));
    w.look_at(ms() + 1, "a", &[dead("lead", "t9", "killed")], "idle", &[]);
    assert_eq!((&entry("lead")["cut"], &entry("lead")["session"]), (&json!("stopped"), &json!("id-lead")));
}

#[test]
fn a_stopped_agent_that_cannot_return_says_why() {
    let k = three();
    own_teams(&k);
    let (core, rt) = core(&k, vec![], "");
    stopped_team(&k, &core, &rt, &[("lead", "idle")]);
    let (claude, _) = logs(&k);
    std::fs::remove_dir_all(claude).unwrap();
    let s = starter(&k, &rt);
    s.bring_back("shop").unwrap();
    let offer = s.cut_off()[0].clone();
    assert_eq!((&offer["cause"], &offer["agents"][0]["role"]), (&json!("stopped"), &json!("lead")));
    assert_eq!(offer["agents"][0]["problem"]["fresh"], true);
    let brain = brain_of(&k, &rt);
    assert_eq!(brain.recent()["teams"], json!([]), "offered, and in Recent teams too");
    comeback::leave("shop", Some("lead"));
    assert!(s.cut_off().is_empty());
    assert_eq!((&entry("lead")["problem"], &entry("lead")["cut"]), (&Value::Null, &json!("stopped")));
    assert_eq!(brain.recent()["teams"][0]["name"], "shop");
    assert!(started(&core).is_empty());
}

#[test]
fn a_new_cut_waits_for_its_cause() {
    let k = three();
    let (core, rt) = core(&k, vec![], "");
    let rows = run_team(&k, &rt, &[("lead", "idle"), ("builder", "idle")]);
    rt.stop("t-old-lead").unwrap();
    let mut gone = [killed(&rows[..1]), rows[1..].to_vec()].concat();
    look_in(&k, &rt, ms() + 1, "a", &gone, &[]);
    (gone[1]["state"], gone[1]["reason"]) = (json!("finished"), json!("server_stop"));
    look_in(&k, &rt, ms() + 2, "a", &gone, &[]);
    let s = starter(&k, &rt);
    assert_eq!((s.cut_off(), &entry("builder")["cut"]), (vec![], &json!("server_stop")));
    for role in [None, Some("builder")] {
        assert_eq!(s.return_to("shop", role, false).unwrap_err().message, "shop has no agents to bring back.");
    }
    assert!(started(&core).is_empty());
    look_in(&k, &rt, ms() + 3, "a", &gone, &[]);
    let offer = s.cut_off()[0].clone();
    assert_eq!((&offer["cause"], offer["agents"].as_array().unwrap().len()), (&json!("quit"), 1));
}

#[test]
fn a_team_stopped_after_a_restart_is_not_told_the_mac_restarted() {
    let k = three();
    let (core, rt) = core(&k, vec![], "");
    cut_team(&k, &rt, &[("lead", "working")]);
    comeback::returned("shop", "lead", "t-back", 1000, Some("id-lead".into()));
    let live = [in_copy(&k, "lead", "t-back", "id-lead")];
    look_in(&k, &rt, ms() + 1, "b", &live, &[("lead", "working")]);
    core.answer("terminal.list", json!({ "terminals": live }));
    team::stop(&rt, "shop").unwrap();
    core.answer("terminal.list", json!({ "terminals": killed(&live) }));
    let s = starter(&k, &rt);
    s.bring_back("shop").unwrap();
    agent_start::wait_done(&s);
    no_message_waits();
    assert!(texts_to(&core, "t-new")[0].starts_with(STOPPED), "{:?}", texts_to(&core, "t-new"));
    assert_eq!(brought_back()[0]["title"], "You brought shop back");
}

#[test]
fn undoing_a_start_leaves_no_record() {
    let k = three();
    own_teams(&k);
    let (core, rt) = core(&k, vec![], "");
    listed_team(&k, &core, &rt, &[("lead", "idle")]);
    let extra = json!({"title": "Brought over shop from herdr", "adopted": []}).as_object().unwrap().clone();
    let row = assieme_brain::live::Record { action: "bringover", team: Some("shop"), extra, ..Default::default() };
    let id = assieme_brain::live::record(row)["id"].as_str().unwrap().to_string();
    assert_eq!(activity::undo(&id, &rt, None, None)["ok"], true);
    assert_eq!(core.calls("terminal.kill").len(), 1);
    assert_eq!(entry("lead"), Value::Null);
}

#[test]
fn start_fresh_after_a_stop_keeps_unsaved_edits() {
    for one in [false, true] {
        let k = three();
        let (core, rt) = core(&k, vec![], "");
        listed_team(&k, &core, &rt, &[("lead", "idle")]);
        let work = Path::new(&copy_of(&k, "lead")).join("half-done.txt");
        std::fs::write(&work, "work\n").unwrap();
        team::stop(&rt, "shop").unwrap();
        core.answer("terminal.list", json!({"terminals": []}));
        assert_eq!(entry("lead")["unsaved"], true);
        let s = starter(&k, &rt);
        if one { s.start_fresh("shop", "lead") } else { s.start_again("shop", "") }.unwrap();
        agent_start::wait_done(&s);
        soon("its brief", || !texts_to(&core, "t-new").is_empty());
        assert!(!started(&core)[0].contains("--resume"), "{:?}", started(&core));
        assert_eq!(std::fs::read_to_string(&work).unwrap(), "work\n");
    }
}

/// 27 Dec: "Ask lead to split its task" on the card of an agent whose memory keeps filling up.
#[test]
fn a_paused_agent_waits_while_its_lead_splits_the_task() {
    for lead in ["idle", "paused", "gone", "restarted", "unsent"] {
        let k = three();
        let (core, rt) = core(&k, vec![], "");
        let mut rows = listed_team(&k, &core, &rt, &[("lead", "idle"), ("builder", "idle")]);
        rows[1]["parent"] = json!("t-old-lead");
        if lead == "gone" {
            rows.remove(0);
        }
        let at = if lead == "restarted" { "t-new-lead" } else { "t-old-lead" };
        if lead == "restarted" {
            rows.push(in_copy(&k, "lead", at, ""));
            rows[0]["state"] = json!("finished");
        }
        core.answer_each("terminal.list", move |_, p| {
            let listed = rows.iter().filter(|r| p["all"] == true || r["state"] == "live");
            json!({ "terminals": listed.collect::<Vec<_>>() })
        });
        let now = jiff::Timestamp::now();
        let pause = |role: &str| {
            let address = format!("t-old-{role}");
            fixes::request_pause("shop", role, &address, None, "n1", &json!({"minutes": 25, "filling": 28}), now, None);
            let view = json!({"team": "shop", "panes": [{"role": role, "address": address, "state": "idle"}]});
            fixes::press_pending(&[view], &rt, now, None);
        };
        pause("builder");
        assert!(fixes::hold("shop", "builder", "lead", "Use v2 of the API.").unwrap());
        if lead == "paused" {
            pause("lead");
        }
        let act = || brain_of(&k, &rt).act("shop", "builder", "fixpause:shop/builder", "split", "you").unwrap();
        if lead == "unsent" {
            core.refuse_for("t-old-builder", "terminal.send", "timeout", "no answer");
            assert_eq!(act()["ok"], false);
            assert!(fixes::is_paused("shop", "builder"));
            core.answer("terminal.send", json!({}));
        }
        let done = act();
        let kept = quiet::read_json(&quiet::path(&["fixes.json"]), Value::Null)["paused"].to_string();
        let told = texts_to(&core, "t-old-builder").join("\n");
        let failed = || {
            let rows = activity::list_rows(Some("shop"), "all", None, None);
            let rows = rows["rows"].as_array().unwrap().clone();
            rows.iter().filter(|r| r["action"] == "send" && r["ok"] == false).count()
        };
        assert!(core.calls("terminal.kill").is_empty(), "it keeps its conversation");
        if lead == "gone" {
            assert_eq!(done["ok"], false, "{done}");
            assert!(told.is_empty() && fixes::is_paused("shop", "builder") && kept.contains("Use v2"), "{kept}");
            continue;
        }
        assert_eq!(done["ok"], true, "{done}");
        assert!(told.contains("`lead` was asked to split your task") && told.contains("Use v2 of the API."), "{told}");
        assert!(!fixes::is_paused("shop", "builder"));
        let asked = texts_to(&core, at);
        if lead == "paused" {
            assert!(asked.is_empty() && kept.contains("smaller parts"), "{kept}");
        } else {
            assert!(
                asked.len() == 1 && asked[0].contains("`builder`") && asked[0].contains("smaller parts"),
                "{asked:?}"
            );
            let before = failed();
            assert_eq!((act()["ok"].clone(), failed()), (json!(false), before), "a second press");
            assert_eq!(texts_to(&core, at).len(), 1);
        }
    }
}

#[test]
fn leaving_it_stopped_can_still_bring_it_back() {
    let k = three();
    let (core, rt) = core(&k, vec![], "");
    cut_team(&k, &rt, &[("lead", "working")]);
    comeback::leave("shop", None);
    let s = starter(&k, &rt);
    assert!(s.cut_off().is_empty());
    s.bring_back("shop").unwrap();
    agent_start::wait_done(&s);
    no_message_waits();
    assert!(started(&core)[0].contains("--resume id-lead"), "{:?}", started(&core));
    assert!(texts_to(&core, "t-new")[0].starts_with(STOPPED), "{:?}", texts_to(&core, "t-new"));
}

/// An older version's record of a problem, without its kind.
#[test]
fn a_problem_saved_without_its_kind_keeps_the_record() {
    let w = world();
    w.cut("a", "a", &[dead("lead", "t1", "server_stop")]);
    let file = quiet::state_dir().join("conversations.json");
    let mut rec = quiet::read_json(&file, Value::Null);
    rec["teams"]["shop"]["roles"]["lead"]["problem"] = json!({"text": "It ended.", "fresh": true});
    quiet::write_json(&file, &rec).unwrap();
    assert_eq!(comeback::run_of("shop").unwrap().roles["lead"].problem.as_ref().unwrap().text, "It ended.");
}

/// A cut-off team whose builder's copy has `notes.txt` (9 lines) on its own branch and is on a new branch `mine`.
fn on_mine(k: &Kit, rt: &Runtime) -> (Starter, PathBuf) {
    cut_team(k, rt, &[("builder", "idle")]);
    let copy = PathBuf::from(copy_of(k, "builder"));
    write_notes(&copy, "1", "9");
    git(&copy, &["add", "notes.txt"]);
    git(&copy, &["commit", "-q", "-m", "notes"]);
    git(&copy, &["switch", "-q", "-c", "mine"]);
    (starter(k, rt), copy)
}

fn write_notes(copy: &Path, first: &str, last: &str) {
    std::fs::write(copy.join("notes.txt"), format!("{first}\n2\n3\n4\n5\n6\n7\n8\n{last}\n")).unwrap();
}

/// Every file of a copy with its bytes, its branch, its commit and what git says of it.
fn all_of(copy: &Path) -> (Vec<(PathBuf, Vec<u8>)>, String) {
    let mut files: Vec<_> = std::fs::read_dir(copy)
        .unwrap()
        .map(|f| f.unwrap().path())
        .filter(|p| p.is_file())
        .map(|p| (p.clone(), std::fs::read(p).unwrap()))
        .collect();
    files.sort();
    let git = |args: &[&str]| git(copy, args);
    (
        files,
        [git(&["branch", "--show-current"]), git(&["rev-parse", "HEAD"]), git(&["status", "--porcelain"])].join("|"),
    )
}

const OWN: &str = "assieme/shop/builder";

#[test]
fn switching_back_keeps_unsaved_edits_and_starts_the_agent() {
    // in the second round `mine` changed the edited file too, so git alone refuses the switch
    for committed in [false, true] {
        let k = three();
        let (core, rt) = core(&k, vec![], "");
        let (s, copy) = on_mine(&k, &rt);
        if committed {
            write_notes(&copy, "one", "9");
            git(&copy, &["commit", "-q", "-am", "first line"]);
        }
        write_notes(&copy, if committed { "one" } else { "1" }, "nine");
        std::fs::write(copy.join("new.txt"), "new\n").unwrap();
        s.bring_back("shop").unwrap();
        assert_eq!(offered(&s, "builder")["problem"]["switch"]["commits"], i32::from(committed));
        assert_eq!(s.switch_back("shop", "builder").unwrap(), json!({"team": "shop"}));
        agent_start::wait_done(&s);
        assert_eq!(git(&copy, &["branch", "--show-current"]), OWN);
        assert_eq!(std::fs::read_to_string(copy.join("notes.txt")).unwrap(), "1\n2\n3\n4\n5\n6\n7\n8\nnine\n");
        assert_eq!(std::fs::read_to_string(copy.join("new.txt")).unwrap(), "new\n");
        assert_eq!(git(&copy, &["diff", "--name-only"]), "notes.txt", "its edit is uncommitted, as it was");
        assert!(started(&core)[0].contains("--resume id-builder"), "{:?}", started(&core));
        assert!(s.cut_off().is_empty());
        assert_eq!(brought_back()[0]["title"], "You brought builder back after your Mac restarted");
    }
}

#[test]
fn switching_back_with_the_same_lines_changes_no_file() {
    let k = three();
    let (core, rt) = core(&k, vec![], "");
    let (s, copy) = on_mine(&k, &rt);
    write_notes(&copy, "one", "9");
    git(&copy, &["commit", "-q", "-am", "first line"]);
    write_notes(&copy, "uno", "9");
    let before = all_of(&copy);
    let text = "`builder`'s uncommitted edits change the same lines on both branches (`notes.txt`, line 1), so its copy \
                stays on `mine`.";
    assert_eq!(s.switch_back("shop", "builder").unwrap_err().message, text);
    assert_eq!(all_of(&copy), before);
    assert!(started(&core).is_empty());
}

#[test]
fn a_copy_in_the_middle_of_a_merge_or_rebase_is_not_switched() {
    for marker in ["MERGE_HEAD", "rebase-merge"] {
        let k = three();
        let (core, rt) = core(&k, vec![], "");
        let (s, copy) = on_mine(&k, &rt);
        std::fs::write(copy.join("more.txt"), "more\n").unwrap();
        git(&copy, &["add", "more.txt"]);
        git(&copy, &["commit", "-q", "-m", "more"]);
        if marker == "MERGE_HEAD" {
            git(&copy, &["switch", "-q", "-c", "other", "HEAD~1"]);
            git(&copy, &["merge", "-q", "--no-commit", "--no-ff", "mine"]);
        } else {
            let mut rebase = std::process::Command::new("git");
            rebase.arg("-C").arg(&copy).args(["-c", "user.name=t", "-c", "user.email=t@t"]);
            assert!(!rebase.args(["rebase", "-q", "--exec", "false", "HEAD~1"]).output().unwrap().status.success());
        }
        let before = all_of(&copy);
        let text = "`builder`'s copy is in the middle of a merge or rebase. Ask it to finish that first.";
        assert_eq!(s.switch_back("shop", "builder").unwrap_err().message, text, "{marker}");
        assert_eq!(all_of(&copy), before, "{marker}");
        let at = git(&copy, &["rev-parse", "--absolute-git-dir"]);
        assert!(Path::new(&at).join(marker).exists(), "{marker}");
        assert!(started(&core).is_empty());
    }
}

#[test]
fn commits_on_the_other_branch_are_counted_and_stay() {
    for on_branch in [true, false] {
        let k = three();
        let (_core, rt) = core(&k, vec![], "");
        let (s, copy) = on_mine(&k, &rt);
        if !on_branch {
            git(&copy, &["switch", "-q", "--detach"]);
        }
        for i in ["a", "b"] {
            write_notes(&copy, i, "9");
            git(&copy, &["commit", "-q", "-am", i]);
        }
        let tip = git(&copy, &["rev-parse", "HEAD"]);
        s.bring_back("shop").unwrap();
        let want = json!({"now": if on_branch { "mine" } else { "" }, "own": OWN, "commits": 2});
        assert_eq!(offered(&s, "builder")["problem"]["switch"], want);
        s.switch_back("shop", "builder").unwrap();
        agent_start::wait_done(&s);
        assert_eq!(git(&copy, &["branch", "--show-current"]), OWN);
        let place = if on_branch { "refs/heads/mine" } else { "refs/assieme/unsaved/shop/builder/" };
        assert_eq!(git(&copy, &["for-each-ref", "--format=%(objectname)", place]), tip);
    }
}

/// The two versions of a file staged and edited since, and a file git ignores that the branch has: neither is lost.
#[test]
fn switching_back_never_loses_a_version_of_a_file() {
    let k = three();
    let (core, rt) = core(&k, vec![], "");
    let (s, copy) = on_mine(&k, &rt);
    write_notes(&copy, "staged", "9");
    git(&copy, &["add", "notes.txt"]);
    write_notes(&copy, "later", "9");
    let before = all_of(&copy);
    let text = "`notes.txt` has a staged version that differs from the file. Commit or unstage it, then try again.";
    assert_eq!(s.switch_back("shop", "builder").unwrap_err().message, text);
    assert_eq!(all_of(&copy), before);

    git(&copy, &["reset", "-q", "--hard"]);
    git(&copy, &["rm", "-q", "notes.txt"]);
    std::fs::write(copy.join(".gitignore"), "notes.txt\n").unwrap();
    git(&copy, &["add", ".gitignore"]);
    git(&copy, &["commit", "-q", "-m", "ignore"]);
    std::fs::write(copy.join("notes.txt"), "secret\n").unwrap();
    let before = all_of(&copy);
    let text = "`notes.txt` in `builder`'s copy is in the way. Move it, then try again.";
    assert_eq!(s.switch_back("shop", "builder").unwrap_err().message, text);
    assert_eq!(all_of(&copy), before);
    assert!(started(&core).is_empty());
}

/// Agents of the same name share a folder, whatever their team.
#[test]
fn a_copy_another_agent_runs_in_is_not_switched() {
    let k = three();
    let (core, rt) = core(&k, vec![], "");
    let (s, copy) = on_mine(&k, &rt);
    let mut other = in_copy(&k, "lead", "t-other", "");
    (other["cwd"], other["labels"]["assieme.team"]) = (json!(copy), json!("other"));
    core.answer("terminal.list", json!({"terminals": [other]}));
    let before = all_of(&copy);
    let text = "An agent is running in `builder`'s copy. Stop it first, then try again.";
    assert_eq!(s.switch_back("shop", "builder").unwrap_err().message, text);
    assert_eq!(all_of(&copy), before);
}

/// The person has the agent's branch checked out in a folder of their own: two folders never share one branch.
#[test]
fn a_branch_checked_out_elsewhere_is_not_taken() {
    let k = three();
    let (core, rt) = core(&k, vec![], "");
    let (s, copy) = on_mine(&k, &rt);
    git(&copy, &["worktree", "add", "-q", k.t.0.join("elsewhere").to_str().unwrap(), OWN]);
    write_notes(&copy, "1", "nine");
    let before = all_of(&copy);
    assert!(s.switch_back("shop", "builder").is_err());
    assert_eq!(all_of(&copy), before);
    assert!(started(&core).is_empty());
}

/// The core gave no clear answer, or the brain died, before the stop was recorded; the terminal ended all the same.
#[test]
fn a_stop_that_was_not_confirmed_is_still_the_persons() {
    for (after, first) in
        [(vec![dead("lead", "t1", "killed")], false), (vec![dead("lead", "t1", "killed")], true), (vec![], true)]
    {
        let w = world();
        let core = testkit::FakeCore::start(&w.t.0.join("core.sock"), [].into());
        core.refuse("terminal.kill", "unavailable", "t1 has not stopped yet");
        w.look("a", &[alive("lead", "t1")]);
        assert!(w.rt.stop("t1").is_err());
        if first {
            comeback::forget_look();
        }
        w.look_at(ms() + 1, "a", &after, "idle", &[]);
        w.look_at(ms() + 2, "a", &after, "idle", &[]);
        assert_eq!(entry("lead")["cut"], "stopped", "{after:?} {first}");
        assert_eq!(comeback::run_of("shop").unwrap().cause, None, "offered as a crash");
    }
}

/// The stop failed and the agent worked on: what ends it later is no stop.
#[test]
fn a_failed_stop_hides_no_later_crash() {
    let w = world();
    let core = testkit::FakeCore::start(&w.t.0.join("core.sock"), [].into());
    core.refuse("terminal.kill", "unavailable", "t1 has not stopped yet");
    w.look("a", &[alive("lead", "t1")]);
    assert!(w.rt.stop("t1").is_err());
    w.look_at(ms() + 61_000, "a", &[alive("lead", "t1")], "working", &[]);
    for at in [62_000, 63_000] {
        w.look_at(ms() + at, "a", &[dead("lead", "t1", "holder_lost")], "idle", &[]);
    }
    assert_eq!(entry("lead")["cut"], "holder_lost");
    assert_eq!(comeback::run_of("shop").unwrap().cause, Some(Cause::Unexpected));
}

#[test]
fn one_agent_that_does_not_stop_keeps_no_other_running() {
    for gently in [false, true] {
        let k = three();
        let (core, rt) = core(&k, vec![], "");
        listed_team(&k, &core, &rt, &[("lead", "idle"), ("builder", "idle"), ("codexer", "idle")]);
        core.refuse_for("t-old-lead", "terminal.kill", "unavailable", "t-old-lead has not stopped yet");
        let failed =
            if gently { team::stop_gently(&rt, "shop", 0.1).is_err() } else { team::stop(&rt, "shop").is_err() };
        assert!(failed, "the person is told");
        assert_eq!((&entry("builder")["cut"], &entry("codexer")["cut"]), (&json!("stopped"), &json!("stopped")));
        assert_eq!(entry("lead")["cut"], Value::Null, "it runs");
    }
}

/// Stop team pressed while its agents return one after another.
#[test]
fn a_team_stopped_while_it_returns_starts_no_more_agents() {
    let k = three();
    let (core, rt) = core(&k, vec![], "");
    own_addresses(&core);
    cut_team(&k, &rt, &[("lead", "idle"), ("builder", "idle"), ("codexer", "idle")]);
    core.answer_each("terminal.run", |n, _| {
        comeback::stop_asked("shop"); // what Stop team does: at this moment no terminal of it is listed yet
        comeback::leave("shop", None);
        json!({"address": format!("t-new-{n}")})
    });
    let s = starter(&k, &rt);
    s.bring_back("shop").unwrap();
    agent_start::wait_done(&s);
    assert_eq!(started(&core).len(), 1, "{:?}", started(&core));
    assert_eq!(core.calls("terminal.kill"), [json!({"terminal": "t-new-1"})]);
    for role in ["lead", "builder", "codexer"] {
        let e = entry(role);
        assert_eq!((&e["cut"], &e["problem"]), (&json!("stopped"), &Value::Null), "{role}");
        assert_eq!(e["session"], format!("id-{role}"));
    }
    assert!(s.cut_off().is_empty() && brought_back().is_empty());
}
