//! Carrying on sends first: an agent whose message failed stays paused, with its held messages. One test: it sets
//! the process environment.
use crate::testkit;
use assieme_brain::{budget, runtime::Runtime};
use jiff::Timestamp;
use serde_json::json;
use std::collections::{BTreeMap, HashMap};

#[test]
fn resume_keeps_a_role_paused_when_its_message_fails() {
    let t = testkit::Temp::new();
    t.set_env();
    let (log, now) = (t.0.join("actions.jsonl"), Timestamp::now());
    let sock = t.0.join("core.sock");
    let core = testkit::FakeCore::start_failing(&sock, HashMap::from([("terminal.send", json!({}))]), "addr-b");
    let rt = Runtime::new("t", Some(sock));
    budget::set_limits("t", &json!({"*": 100}), "pause", &rt, &BTreeMap::new(), 0, Some(now), Some(&log)).unwrap();
    let built = json!({"budget": {"used": 200, "agents": []},
                       "panes": [{"role": "a", "state": "idle", "address": "addr-a"}, {"role": "b", "state": "idle", "address": "addr-b"}]});
    assert_eq!(budget::check("t", &built, &rt, now, None, Some(&log)).len(), 1);
    assert!(budget::hold("t", "a", "x", "note for a").unwrap() && budget::hold("t", "b", "x", "note for b").unwrap());

    let reply = budget::resume("t", "*", 0, &rt, Some(now), "you", Some(&log));
    assert_eq!(reply["ok"], false);
    let detail = reply["detail"].as_str().unwrap();
    assert!(detail.starts_with("b didn't get the message, so it stays paused: "), "{detail}");
    let sends = core.calls("terminal.send");
    assert_eq!(sends.len(), 2);
    assert_eq!(sends[1]["terminal"], "addr-b", "the failed send was the one to b: {sends:?}");

    let used = BTreeMap::new();
    let view = budget::view("t", &used, 200, now);
    let ask = view["asks"].as_array().unwrap().iter().find(|a| a["scope"] == "*").unwrap().clone();
    assert_eq!(ask["roles"], json!(["b"]), "only b stays paused: {ask}");
    assert!(
        budget::hold("t", "b", "y", "second note").unwrap() && !budget::hold("t", "a", "y", "late").unwrap(),
        "a carried on"
    );
    let row = std::fs::read_to_string(&log)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap())
        .rfind(|r| r["action"] == "budget_resume")
        .unwrap();
    assert_eq!(row["ok"], false);
    assert!(row["detail"].as_str().unwrap().starts_with("b didn't get the message, so it stays paused: "), "{row}");

    // once the core answers, b is sent its held messages
    let sock = t.0.join("core2.sock");
    let core = testkit::FakeCore::start(&sock, HashMap::from([("terminal.send", json!({}))]));
    let rt = Runtime::new("t", Some(sock));
    assert_eq!(budget::resume("t", "*", 0, &rt, Some(now), "you", Some(&log))["ok"], true);
    let sent = core.calls("terminal.send");
    let text = sent[0]["text"].as_str().unwrap();
    assert!(text.contains("note for b") && text.contains("second note"), "{text}");
}
