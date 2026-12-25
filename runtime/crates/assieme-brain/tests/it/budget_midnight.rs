//! A pause at a daily limit ends by itself when the day's count starts again. One test: it sets the process environment.
use crate::testkit;
use assieme_brain::{budget, runtime::Runtime};
use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};

#[test]
fn a_paused_team_carries_on_after_midnight() {
    let t = testkit::Temp::new();
    t.set_env();
    let (log, now) = (t.0.join("actions.jsonl"), Timestamp::now());
    let sock = t.0.join("core.sock");
    let core = testkit::FakeCore::start_failing(&sock, HashMap::from([("terminal.send", json!({}))]), "a-broken");
    let rt = Runtime::new("t", Some(sock));
    budget::set_limits("t", &json!({"*": 100}), "pause", &rt, &BTreeMap::new(), 0, Some(now), Some(&log)).unwrap();
    let view = |used: i64, asks: &str| {
        json!({"budget": {"used": used, "agents": []}, "panes": [
            {"role": "a", "state": "idle", "address": "a-1"}, {"role": "b", "state": asks, "address": "b-1"},
            {"role": "c", "state": "stuck", "address": "a-broken"}, {"role": "d", "state": "idle", "address": "d-1"}]})
    };
    let check = |v: &Value, at: Timestamp| budget::check("t", v, &rt, at, None, Some(&log));
    let resumes = || {
        let rows = std::fs::read_to_string(&log).unwrap();
        rows.lines()
            .map(|l| serde_json::from_str::<Value>(l).unwrap())
            .filter(|r| r["action"] == "budget_resume")
            .count()
    };
    check(&view(200, "asking"), now);
    assert!(["a", "b", "c"].iter().all(|r| budget::is_paused("t", r)));
    assert!(budget::hold("t", "a", "b", "the schema changed").unwrap());

    let next = now + SignedDuration::from_hours(24);
    check(&view(200, "asking"), next);
    assert!(budget::is_paused("t", "a"), "yesterday's count is still read: it waits for today's");
    check(&view(5, "asking"), next);
    assert!(!budget::is_paused("t", "a"));
    let sent = core.calls("terminal.send");
    let text = sent.iter().find(|c| c["terminal"] == "a-1").unwrap()["text"].as_str().unwrap().to_string();
    assert!(text.contains("new day") && text.contains("the schema changed"), "{text}");
    assert!(!text.contains("The person has let you"), "nobody did: {text}");
    assert!(!sent.iter().any(|c| c["terminal"] == "b-1"), "its question is the person's to answer first");
    assert!(budget::is_paused("t", "b") && budget::is_paused("t", "c"));
    assert!(!budget::is_paused("t", "d"));
    assert!(!sent.iter().any(|c| c["terminal"] == "d-1"), "it was between turns: a message would spend for no work");
    let said = resumes();
    check(&view(5, "asking"), next);
    assert_eq!(resumes(), said, "a message that failed is not sent again at every look");

    // what is left of yesterday's pause doesn't keep today's limit from pausing the team
    check(&view(150, "asking"), next);
    assert!(budget::is_paused("t", "a"), "today's limit is reached too");
    check(&view(5, "idle"), next + SignedDuration::from_hours(24));
    assert!(!budget::is_paused("t", "a") && !budget::is_paused("t", "b"));
}
