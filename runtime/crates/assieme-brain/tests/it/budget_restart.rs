//! An agent that restarts while paused is carried on at its new terminal address. One test: it sets the process
//! environment.
#![cfg(unix)]
use crate::testkit;
use assieme_brain::{budget, runtime::Runtime};
use jiff::Timestamp;
use serde_json::json;
use std::collections::{BTreeMap, HashMap};

#[test]
fn resume_reaches_an_agent_that_restarted_while_paused() {
    let t = testkit::Temp::new();
    t.set_env();
    let (log, now) = (t.0.join("actions.jsonl"), Timestamp::now());
    let sock = t.0.join("core.sock");
    let core = testkit::FakeCore::start_failing(&sock, HashMap::from([("terminal.send", json!({}))]), "addr-old");
    let rt = Runtime::new("t", Some(sock));
    budget::set_limits("t", &json!({"*": 100}), "pause", &rt, &BTreeMap::new(), 0, Some(now), Some(&log)).unwrap();
    let pane = |address: &str| json!({"budget": {"used": 200, "agents": []}, "panes": [{"role": "a", "state": "idle", "address": address}]});
    assert_eq!(budget::check("t", &pane("addr-old"), &rt, now, None, Some(&log)).len(), 1);
    budget::check("t", &pane("addr-new"), &rt, now, None, Some(&log)); // the agent restarted: same role, new address

    let reply = budget::resume("t", "*", 0, &rt, Some(now), "you", Some(&log));
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(core.calls("terminal.send")[0]["terminal"], "addr-new");
}
