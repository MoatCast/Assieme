//! Bringing back a team that was cut off (design of 14 December 2026): which agents ran, in which conversation, and
//! whether they were stopped or cut off.
use crate::testkit;
use assieme_brain::comeback::{self, Cause, Dirs, Now};
use assieme_brain::runtime::Runtime;
use assieme_brain::signals::{Event, Signal, Signals};
use assieme_brain::{quiet, team};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::MutexGuard;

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
