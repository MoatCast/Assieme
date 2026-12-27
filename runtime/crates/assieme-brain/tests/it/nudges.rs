//! The brain acts on the ladder's nudges: each act reaches only its own session's terminal, a found agent is never
//! nudged, a failed nudge is kept for good and pauses, and the settings switch returns to today's rule. The tests share
//! the process environment (`XDG_STATE_HOME`), so they run one at a time.
use crate::testkit;
use assieme_brain::gate::Gate;
use assieme_brain::ladder::nudge::{Act, Arm, Outbox};
use assieme_brain::{answers::Answers, fixes, newteam::Starter, runtime::Runtime, teammap::Brain};
use jiff::Timestamp;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use testkit::{Scratch, listing_core, scratch};

/// Two live agents of team "shop" in one folder: dev in w1, qa in w2.
fn brain(s: &Scratch) -> (Brain, Gate, Arc<Outbox>) {
    let row = |address: &str, role: &str| {
        json!({"address": address, "state": "live", "cwd": s.dir.join("work").to_str().unwrap(),
               "labels": {"assieme.team": "shop", "assieme.role": role, "assieme.kind": "claude"},
               "status": {"state": "working"}, "argv": ["claude"], "created_ms": 1})
    };
    listing_core(&s.dir.join("asm.sock"), json!([row("w1", "dev"), row("w2", "qa")]));
    let rt = || Runtime::new("t", Some(s.dir.join("asm.sock")));
    let (claude, codex) = (s.dir.join("claude"), s.dir.join("codex"));
    std::fs::create_dir_all(&claude).unwrap();
    std::fs::create_dir_all(&codex).unwrap();
    let (gate, outbox) = (Gate::default(), Arc::new(Outbox::default()));
    let starter = Arc::new(Starter::new(rt(), s.dir.join("teams"), Box::new(Default::default)));
    let b =
        Brain::new(claude, codex, rt(), starter, Arc::new(Answers::new())).with_nudges(gate.clone(), outbox.clone());
    (b, gate, outbox)
}

fn now() -> Timestamp {
    Timestamp::now()
}

fn hint(session: &str, id: &str) -> Act {
    Act::Hint {
        agent: PathBuf::from(format!("/a/{session}.jsonl")),
        session: session.into(),
        id: id.into(),
        text: "Assieme: try another way.".into(),
        detector: "repeat_error".into(),
        arm: Arm::Template,
    }
}

fn event(answer: &Value) -> Value {
    answer["event"].clone()
}

fn actions(s: &Scratch) -> Vec<Value> {
    std::fs::read_to_string(s.dir.join("state/assieme/actions.jsonl"))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

#[test]
fn a_hint_reaches_only_its_session_with_two_terminals_in_one_folder() {
    let s = scratch("two");
    let (b, gate, outbox) = brain(&s);
    gate.answer("older", "w1", None, now());
    gate.answer("newer", "w2", None, now());
    outbox.put(hint("older", "h1"));
    b.tick(Some(now()), None);
    assert!(outbox.refused().is_empty());
    assert_eq!(event(&gate.answer("newer", "w2", None, now())), Value::Null, "the other agent in the folder");
    assert_eq!(
        event(&gate.answer("older", "w2", None, now())),
        Value::Null,
        "the right session from the wrong terminal"
    );
    let given = gate.answer("older", "w1", None, now());
    assert_eq!(event(&given), "hint");
    assert_eq!(given["output"]["hookSpecificOutput"]["additionalContext"], "Assieme: try another way.");
}

#[test]
fn a_hold_act_is_refused_for_the_same_reasons_as_a_hint() {
    let s = scratch("hold");
    let (b, gate, outbox) = brain(&s);
    gate.answer("found", "w9", None, now()); // w9 is no Assieme terminal
    outbox.put(hint("found", "h1"));
    outbox.put(Act::Hold {
        agent: PathBuf::from("/a/found.jsonl"),
        session: "found".into(),
        id: "h2".into(),
        detector: "repeat_error".into(),
    });
    b.tick(Some(now()), None);
    let refused = outbox.refused();
    assert_eq!(refused, [("h1".to_string(), "not ours".to_string()), ("h2".to_string(), "not ours".to_string())]);
}

#[test]
fn a_found_team_is_never_nudged() {
    let s = scratch("found");
    let (b, gate, outbox) = brain(&s);
    outbox.put(hint("unseen", "h1")); // its gate hook never ran: no Assieme terminal
    gate.answer("found", "w9", None, now());
    outbox.put(hint("found", "h2"));
    b.tick(Some(now()), None);
    assert_eq!(outbox.refused().len(), 2);
    assert_eq!(event(&gate.answer("found", "w9", None, now())), Value::Null);
}

#[test]
fn a_failed_nudge_is_kept_after_a_restart_and_pauses_the_agent() {
    let s = scratch("failed");
    let (b, gate, outbox) = brain(&s);
    gate.answer("sess", "w1", None, now());
    outbox.put(Act::Failed {
        agent: PathBuf::from("/a/sess.jsonl"),
        session: "sess".into(),
        id: "h1".into(),
        detector: "repeat_error".into(),
    });
    b.tick(Some(now()), None);
    drop(b);
    // a new brain reads the ledger from disk
    assert!(fixes::nudged("shop", "dev", "repeat_error"));
    assert!(!fixes::nudged("shop", "dev", "alternating"), "per pattern");
    assert!(!fixes::nudged("shop", "qa", "repeat_error"), "per agent");
    let st: Value =
        serde_json::from_str(&std::fs::read_to_string(s.dir.join("state/assieme/fixes.json")).unwrap()).unwrap();
    let queued = st["pending_pauses"]["shop/dev"].clone();
    let pressed = st["paused"]["shop/dev"].clone();
    let entry = if queued.is_object() { queued } else { pressed };
    assert_eq!(entry["measured"]["pattern"], "repeat_error", "{st}");
    // the hint for that pattern is refused from now on
    let (b, gate, outbox) = brain_again(&s);
    gate.answer("sess", "w1", None, now());
    outbox.put(hint("sess", "h2"));
    b.tick(Some(now()), None);
    assert_eq!(outbox.refused(), [("h2".to_string(), "nudged_before".to_string())]);
}

/// A second brain on the same state folder and core.
fn brain_again(s: &Scratch) -> (Brain, Gate, Arc<Outbox>) {
    let rt = || Runtime::new("t", Some(s.dir.join("asm.sock")));
    let (gate, outbox) = (Gate::default(), Arc::new(Outbox::default()));
    let starter = Arc::new(Starter::new(rt(), s.dir.join("teams"), Box::new(Default::default)));
    let b = Brain::new(s.dir.join("claude"), s.dir.join("codex"), rt(), starter, Arc::new(Answers::new()))
        .with_nudges(gate.clone(), outbox.clone());
    (b, gate, outbox)
}

#[test]
fn the_today_switch_drops_every_act_and_the_gate_answers_null() {
    let s = scratch("today");
    std::fs::write(s.dir.join("state/assieme/settings.json"), json!({"ladder": {"nudges": "today"}}).to_string())
        .unwrap();
    let (b, gate, outbox) = brain(&s);
    gate.answer("sess", "w1", None, now());
    outbox.put(hint("sess", "h1"));
    gate.put("sess", assieme_brain::gate::Pending::Hint { text: "x".into(), id: "h0".into(), terminal: "w1".into() });
    b.tick(Some(now()), None);
    assert_eq!(outbox.refused(), [("h1".to_string(), "today".to_string())]);
    assert_eq!(event(&gate.answer("sess", "w1", None, now())), Value::Null);
}

#[test]
fn a_lift_while_switched_to_today_still_clears_the_deny_for_when_the_switch_goes_back() {
    let s = scratch("today-lift");
    let (b, gate, outbox) = brain(&s);
    gate.answer("sess", "w1", None, now());
    let deny = assieme_brain::gate::Pending::Deny {
        commands: vec![assieme_brain::ladder::nudge::command_key("cargo test")],
        reason: "r".into(),
        id: "d1:deny".into(),
        terminal: "w1".into(),
        shadow: false,
    };
    gate.put("sess", deny);
    let settings = s.dir.join("state/assieme/settings.json");
    std::fs::write(&settings, json!({"ladder": {"nudges": "today"}}).to_string()).unwrap();
    outbox.put(Act::Lift { session: "sess".into(), id: "d1:deny".into() });
    b.tick(Some(now()), None);
    assert!(outbox.refused().is_empty(), "a lift is never refused");
    std::fs::write(&settings, json!({"ladder": {"nudges": "ladder"}}).to_string()).unwrap();
    b.tick(Some(now()), None);
    assert_eq!(event(&gate.answer("sess", "w1", Some("cargo test"), now())), Value::Null, "the old deny is gone");
}

#[test]
fn ladder_nudges_are_never_judged_by_check_outcomes() {
    let s = scratch("judged");
    let (b, gate, outbox) = brain(&s);
    gate.answer("sess", "w1", None, now());
    outbox.put(hint("sess", "h1"));
    b.tick(Some(now()), None);
    let given = gate.answer("sess", "w1", None, now());
    assert_eq!(event(&given), "hint");
    assert!(gate.confirm("h1", now()));
    b.tick(Some(now()), None);
    let rows: Vec<Value> = actions(&s).into_iter().filter(|r| r["action"] == "nudge").collect();
    assert_eq!(rows.len(), 1, "{rows:?}");
    let r = &rows[0];
    assert_eq!(
        (&r["route"], &r["arm"], &r["pattern"], &r["by"]),
        (&json!("hook"), &json!("template"), &json!("repeat_error"), &json!("auto"))
    );
    assert_eq!((&r["team"], &r["agent"]), (&json!("shop"), &json!("dev")));
    assert!(r.get("check_until").is_none() && r.get("problem").is_none());
    let views = vec![json!({"team": "shop", "panes": [{"role": "dev", "address": "w1", "state": "working"}]})];
    let rt = Runtime::new("t", Some(s.dir.join("asm.sock")));
    let later = now() + jiff::SignedDuration::from_mins(30);
    assert!(fixes::check_outcomes(&views, &rt, None, Some(later)).is_empty());
}

/// An agent still without progress after the fix is paused only when it is silent or repeats itself: one that goes on
/// working is shown to the person instead.
#[test]
fn a_failed_fix_pauses_only_an_agent_that_no_longer_moves() {
    for (moving, paused) in [(false, true), (true, false)] {
        let s = scratch(&format!("moving-{moving}"));
        let (_b, _gate, _outbox) = brain(&s);
        let at = now();
        let fix = json!({"id": "f1", "at": fixes::check_until(at, &Value::Null), "action": "nudge", "agent": "dev", "team": "shop", "by": "auto",
            "ok": true, "problem": "shop/dev/nudge/x", "measured": {}, "check_until": fixes::check_until(at, &Value::Null)});
        let log = s.dir.join("state/assieme/actions.jsonl");
        std::fs::create_dir_all(log.parent().unwrap()).unwrap();
        std::fs::write(&log, format!("{fix}\n")).unwrap();
        let pane = json!({"role": "dev", "address": "w1", "state": "stuck", "moving": moving, "pending_call": false});
        let views = vec![json!({"team": "shop", "panes": [pane]})];
        let rt = Runtime::new("t", Some(s.dir.join("asm.sock")));
        assert!(fixes::check_outcomes(&views, &rt, None, Some(at)).is_empty(), "not judged before its time");
        let later = at + jiff::SignedDuration::from_mins(11);
        let out = fixes::check_outcomes(&views, &rt, None, Some(later));
        assert_eq!((out.len(), &out[0]["result"]), (1, &json!("still_stuck")), "{out:?}");
        assert_eq!(fixes::paused_teams().contains("shop"), paused, "moving: {moving}");
    }
}
