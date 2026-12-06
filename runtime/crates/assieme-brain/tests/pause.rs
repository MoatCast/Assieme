//! One pause mechanism: every pause is queued with a reason and pressed at the agent's tool boundary, at most two
//! minutes later. The tests share the process environment (`XDG_STATE_HOME`), so they run one at a time.
#![cfg(unix)]
use assieme_brain::fixes::{self, Reason};
use assieme_brain::{answers::Answers, newteam::Starter, runtime::Runtime, teammap::Brain};
use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

static ONE: Mutex<()> = Mutex::new(());

struct Scratch {
    dir: PathBuf,
    _one: MutexGuard<'static, ()>,
}

fn scratch(name: &str) -> Scratch {
    let one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let dir = PathBuf::from(format!("/var/tmp/brain-pause-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    unsafe { std::env::set_var("XDG_STATE_HOME", dir.join("state")) };
    Scratch { dir, _one: one }
}

/// A core that answers every call: `terminal.list` with `rows`, the rest with `{}`; keeps each method and terminal.
fn fake_core(sock: &std::path::Path, rows: Value) -> Arc<Mutex<Vec<(String, String)>>> {
    let listener = UnixListener::bind(sock).unwrap();
    let seen = Arc::new(Mutex::new(vec![]));
    let kept = seen.clone();
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(conn) = conn else { return };
            let mut conn = BufReader::new(conn);
            let mut line = String::new();
            if conn.read_line(&mut line).unwrap_or(0) == 0 {
                continue;
            }
            let req: Value = serde_json::from_str(&line).unwrap();
            let method = req["method"].as_str().unwrap_or("").to_string();
            kept.lock().unwrap().push((method.clone(), req["params"]["terminal"].as_str().unwrap_or("").to_string()));
            let result = match method.as_str() {
                "terminal.list" => json!({"terminals": rows}),
                "terminal.read" => json!({"text": ""}),
                _ => json!({}),
            };
            let reply = json!({"jsonrpc": "2.0", "id": req["id"], "result": result});
            let _ = conn.get_mut().write_all(format!("{reply}\n").as_bytes());
        }
    });
    seen
}

fn presses(seen: &Arc<Mutex<Vec<(String, String)>>>) -> usize {
    seen.lock().unwrap().iter().filter(|(m, _)| m == "terminal.interrupt").count()
}

fn view(state: &str, pending_call: bool, open_calls: &[&str]) -> Vec<Value> {
    vec![json!({"team": "shop", "open_calls": open_calls,
                "panes": [{"role": "dev", "address": "w1", "state": state, "pending_call": pending_call}]})]
}

fn t0() -> Timestamp {
    "2026-12-06T12:00:00Z".parse().unwrap()
}

fn request(reason: Reason, session: Option<&str>, log: &std::path::Path) -> bool {
    fixes::request_pause("shop", "dev", "w1", session, reason, "n1", &json!({}), t0(), Some(log))
}

fn paused_entry() -> Value {
    let st: Value = serde_json::from_str(
        &std::fs::read_to_string(assieme_brain::quiet::path(&["fixes.json"])).unwrap_or_else(|_| "{}".into()),
    )
    .unwrap();
    st["paused"]["shop/dev"].clone()
}

#[test]
fn a_pause_waits_for_the_tool_boundary() {
    let s = scratch("boundary");
    let seen = fake_core(&s.dir.join("asm.sock"), json!([]));
    let rt = Runtime::new("t", Some(s.dir.join("asm.sock")));
    let log = s.dir.join("actions.jsonl");
    assert!(request(Reason::Nudge, None, &log));
    assert_eq!(
        fixes::paused_teams().into_iter().collect::<Vec<_>>(),
        ["shop"],
        "a queued pause keeps the team looked at"
    );
    fixes::press_pending(&view("working", true, &[]), &rt, t0() + SignedDuration::from_secs(5), Some(&log));
    assert_eq!(presses(&seen), 0, "a call is open");
    assert!(paused_entry().is_null());
    fixes::press_pending(&view("working", false, &[]), &rt, t0() + SignedDuration::from_secs(10), Some(&log));
    assert_eq!(presses(&seen), 1);
    assert_eq!(paused_entry()["reason"], "nudge");
    fixes::press_pending(&view("working", false, &[]), &rt, t0() + SignedDuration::from_secs(15), Some(&log));
    assert_eq!(presses(&seen), 1, "pressed once");
}

#[test]
fn a_pause_reads_the_named_session_not_the_folder_guess() {
    let s = scratch("session");
    let seen = fake_core(&s.dir.join("asm.sock"), json!([]));
    let rt = Runtime::new("t", Some(s.dir.join("asm.sock")));
    let log = s.dir.join("actions.jsonl");
    assert!(request(Reason::HighTokens, Some("sess-a"), &log));
    // the pane's guessed transcript has no open call, but the named session has one
    fixes::press_pending(&view("working", false, &["sess-a"]), &rt, t0() + SignedDuration::from_secs(5), Some(&log));
    assert_eq!(presses(&seen), 0);
    fixes::press_pending(&view("working", true, &["sess-b"]), &rt, t0() + SignedDuration::from_secs(9), Some(&log));
    assert_eq!(presses(&seen), 1);
}

#[test]
fn a_pause_waits_at_most_two_minutes() {
    let s = scratch("two-min");
    let seen = fake_core(&s.dir.join("asm.sock"), json!([]));
    let rt = Runtime::new("t", Some(s.dir.join("asm.sock")));
    let log = s.dir.join("actions.jsonl");
    assert!(request(Reason::Nudge, None, &log));
    fixes::press_pending(&view("working", true, &[]), &rt, t0() + SignedDuration::from_secs(119), Some(&log));
    assert_eq!(presses(&seen), 0);
    fixes::press_pending(&view("working", true, &[]), &rt, t0() + SignedDuration::from_secs(121), Some(&log));
    assert_eq!(presses(&seen), 1);
}

#[test]
fn an_asking_agent_is_paused_but_never_pressed() {
    let s = scratch("asking");
    let seen = fake_core(&s.dir.join("asm.sock"), json!([]));
    let rt = Runtime::new("t", Some(s.dir.join("asm.sock")));
    let log = s.dir.join("actions.jsonl");
    assert!(request(Reason::KeepsActing, None, &log));
    fixes::press_pending(&view("asking", true, &[]), &rt, t0() + SignedDuration::from_secs(1), Some(&log));
    assert_eq!(presses(&seen), 0);
    let p = paused_entry();
    assert_eq!((&p["reason"], &p["stopped"]), (&json!("keeps_acting"), &json!(false)));
}

#[test]
fn the_card_names_its_rule() {
    let s = scratch("card");
    let _seen = fake_core(&s.dir.join("asm.sock"), json!([]));
    let rt = Runtime::new("t", Some(s.dir.join("asm.sock")));
    let log = s.dir.join("actions.jsonl");
    assert!(request(Reason::HighTokens, None, &log));
    fixes::press_pending(&view("idle", true, &[]), &rt, t0(), Some(&log));
    let card = fixes::pane_fix("shop", "dev", t0()).unwrap();
    assert_eq!((&card["reason"], &card["text"]), (&json!("high_tokens"), &json!("Paused by the High token use rule.")));
    assert_eq!(card["id"], "fixpause:shop/dev");
    fixes::resume("shop", "dev", &rt, Some(&log), Some(t0()), "you");
    assert!(fixes::request_pause("shop", "dev", "w1", None, Reason::Nudge, "n2", &json!({}), t0(), Some(&log)));
    fixes::press_pending(&view("idle", true, &[]), &rt, t0(), Some(&log));
    let card = fixes::pane_fix("shop", "dev", t0()).unwrap();
    assert_eq!(card["reason"], "nudge");
    assert_eq!(card["text"], "No progress for 10 min after Assieme asked it to try another way.");
}

#[test]
fn a_second_request_while_queued_or_paused_is_refused() {
    let s = scratch("second");
    let _seen = fake_core(&s.dir.join("asm.sock"), json!([]));
    let rt = Runtime::new("t", Some(s.dir.join("asm.sock")));
    let log = s.dir.join("actions.jsonl");
    assert!(request(Reason::Nudge, None, &log));
    assert!(!request(Reason::HighTokens, None, &log), "queued");
    fixes::press_pending(&view("idle", false, &[]), &rt, t0(), Some(&log));
    assert!(!paused_entry().is_null());
    assert!(!request(Reason::KeepsActing, None, &log), "paused");
}

#[test]
fn a_queued_pause_is_pressed_when_every_fix_asks_first() {
    let s = scratch("tick");
    let state = s.dir.join("state").join("assieme");
    std::fs::create_dir_all(&state).unwrap();
    std::fs::write(
        state.join("settings.json"),
        json!({"fixes": {"nudge": "ask", "compact": "ask", "tell": "ask", "quiet": "ask"}, "fixes_version": 2})
            .to_string(),
    )
    .unwrap();
    let rows = json!([{"address": "w1", "state": "live", "cwd": s.dir.join("work").to_str().unwrap(),
                       "labels": {"assieme.team": "shop", "assieme.role": "dev", "assieme.kind": "claude"},
                       "status": {"state": "idle"}, "argv": ["claude"], "created_ms": 1}]);
    let seen = fake_core(&s.dir.join("asm.sock"), rows);
    let rt = Runtime::new("t", Some(s.dir.join("asm.sock")));
    let (claude, codex) = (s.dir.join("claude"), s.dir.join("codex"));
    std::fs::create_dir_all(&claude).unwrap();
    std::fs::create_dir_all(&codex).unwrap();
    let brain = Brain::new(
        claude,
        codex,
        rt,
        Arc::new(Starter::new(
            Runtime::new("t", Some(s.dir.join("asm.sock"))),
            s.dir.join("teams"),
            Box::new(Default::default),
        )),
        Arc::new(Answers::new()),
    );
    let now = Timestamp::now();
    assert!(fixes::request_pause("shop", "dev", "w1", None, Reason::Nudge, "n1", &json!({}), now, None));
    brain.tick(Some(now), None);
    assert_eq!(presses(&seen), 1, "{:?}", seen.lock().unwrap());
    assert!(!paused_entry().is_null());
}

#[test]
fn a_queued_pause_is_dropped_when_the_person_took_over() {
    let s = scratch("took-over");
    let seen = fake_core(&s.dir.join("asm.sock"), json!([]));
    let rt = Runtime::new("t", Some(s.dir.join("asm.sock")));
    let log = s.dir.join("actions.jsonl");
    assert!(request(Reason::HighTokens, None, &log));
    let mut v = view("working", false, &[]);
    v[0]["panes"][0]["turn_at"] = json!((t0() + SignedDuration::from_secs(3)).to_string()); // the person typed
    fixes::press_pending(&v, &rt, t0() + SignedDuration::from_secs(5), Some(&log));
    assert_eq!(presses(&seen), 0);
    assert!(paused_entry().is_null());
    fixes::press_pending(&view("working", false, &[]), &rt, t0() + SignedDuration::from_secs(10), Some(&log));
    assert_eq!(presses(&seen), 0, "the queued entry is gone");
    let rows: Vec<Value> =
        std::fs::read_to_string(&log).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    let dropped: Vec<_> = rows.iter().filter(|r| r["action"] == "fix_pause_dropped").collect();
    assert_eq!(dropped.len(), 1, "a dropped pause is recorded: {rows:?}");
    assert_eq!(dropped[0]["result"], "person_took_over");
}

#[test]
fn a_queued_pause_waits_through_a_turn_a_teammate_started() {
    let s = scratch("teammate-turn");
    let seen = fake_core(&s.dir.join("asm.sock"), json!([]));
    let rt = Runtime::new("t", Some(s.dir.join("asm.sock")));
    let log = s.dir.join("actions.jsonl");
    assert!(request(Reason::HighTokens, None, &log));
    let mut v = view("working", false, &[]);
    v[0]["panes"][0]["turn_at"] = json!((t0() + SignedDuration::from_secs(3)).to_string());
    v[0]["panes"][0]["turn_from_agent"] = json!(true); // the planner's message started this turn
    fixes::press_pending(&v, &rt, t0() + SignedDuration::from_secs(5), Some(&log));
    assert_eq!(presses(&seen), 1, "pressed at the tool boundary as usual");
}

#[test]
fn the_card_names_its_rule_and_measurement() {
    let s = scratch("card-measure");
    let _seen = fake_core(&s.dir.join("asm.sock"), json!([]));
    let rt = Runtime::new("t", Some(s.dir.join("asm.sock")));
    let log = s.dir.join("actions.jsonl");
    let card = |reason: Reason, measured: Value| {
        assert!(fixes::request_pause("shop", "dev", "w1", None, reason, "", &measured, t0(), Some(&log)));
        fixes::press_pending(&view("idle", true, &[]), &rt, t0(), Some(&log));
        let card = fixes::pane_fix("shop", "dev", t0()).unwrap();
        fixes::resume("shop", "dev", &rt, Some(&log), Some(t0()), "you");
        card
    };
    let c = card(Reason::HighTokens, json!({"rule": "high_tokens", "value": 3.42, "bound": 3.0, "tokens": 412_000}));
    assert_eq!(c["pause"]["reason"], "high_tokens");
    assert_eq!(c["text"], "Used 412K tokens over its last 20 steps, 3.4 times this repository’s usual rate.");
    assert_eq!(
        c["detail"],
        "No progress was lost. Resume lets dev carry on as it was; a hint tells it what to change first."
    );
    assert_eq!(c["buttons"][1]["label"], "Resume without a hint");
    let c = card(
        Reason::KeepsActing,
        json!({"rule": "keeps_acting", "value": 5.0, "command": "npm install", "blocker": "network"}),
    );
    assert_eq!(c["text"], "5 more commands after `npm install` failed: no network access.");
    assert_eq!(
        c["detail"],
        "dev cannot fix this on its own. Give it a hint once the network is back, or resume it to let it try another way."
    );
    let c = card(Reason::KeepsActing, json!({"rule": "keeps_acting", "value": 0.0}));
    assert_eq!(c["text"], "Paused by the Keeps acting when blocked rule.", "no measurement: the rule's own line");
    assert_eq!(
        c["detail"],
        "dev kept running commands after a command failed in a way it cannot fix. Give it a hint, or resume it to let it try another way."
    );
    let c = card(Reason::KeepsActing, json!({"rule": "keeps_acting", "value": 0.0, "repeated": "repeat_error"}));
    assert_eq!(
        c["text"],
        "It ran the same command again and again with the same result, after its one suggestion did not help."
    );
    assert_eq!(
        c["detail"],
        "dev kept to the same approach after Assieme’s suggestion. Give it a hint, or resume it to let it try another way."
    );
    let c = card(Reason::HighTokens, json!({"rule": "high_tokens", "value": 3.2}));
    assert_eq!(c["text"], "Paused by the High token use rule.");
    assert!(!c["detail"].as_str().unwrap().contains("null"), "{}", c["detail"]);
}

#[test]
fn a_queued_pause_for_a_team_with_no_view_is_dropped_after_a_while() {
    let s = scratch("no-view");
    let seen = fake_core(&s.dir.join("asm.sock"), json!([]));
    let rt = Runtime::new("t", Some(s.dir.join("asm.sock")));
    let log = s.dir.join("actions.jsonl");
    assert!(request(Reason::HighTokens, None, &log));
    let at = |secs: i64| t0() + SignedDuration::from_secs(secs);
    fixes::press_pending(&[], &rt, at(fixes::BOUNDARY_WAIT_S), Some(&log));
    assert_eq!(fixes::paused_teams(), ["shop".to_string()].into(), "kept while its team may come back into view");
    fixes::press_pending(&[], &rt, at(fixes::STALE_QUEUE_S + 1), Some(&log));
    assert!(fixes::paused_teams().is_empty(), "then dropped");
    assert_eq!(presses(&seen), 0);
    let text = std::fs::read_to_string(&log).unwrap();
    assert!(text.contains("\"no_view\""), "{text}");
}
