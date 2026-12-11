//! A built view with no panes means the view could not be built, not that every agent left: pauses stay.
//! One test: it sets the process environment.
#![cfg(unix)]
use assieme_brain::{budget, runtime::Runtime};
use jiff::Timestamp;
use serde_json::json;
use std::collections::BTreeMap;

#[test]
fn check_keeps_pauses_when_panes_are_empty() {
    let dir = std::path::PathBuf::from(format!("/var/tmp/brain-budget-empty-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    unsafe { std::env::set_var("XDG_STATE_HOME", &dir) };
    let (log, now) = (dir.join("actions.jsonl"), Timestamp::now());
    let rt = Runtime::new("t", Some(dir.join("no-core.sock")));
    budget::set_limits("e", &json!({"a": 100}), "pause", &rt, &BTreeMap::new(), 0, Some(now), Some(&log)).unwrap();
    let live = |panes| json!({"budget": {"used": 100, "agents": [{"role": "a", "used": 100}]}, "panes": panes});
    budget::check("e", &live(json!([{"role": "a", "state": "idle", "address": "a1"}])), &rt, now, None, Some(&log));
    let paused =
        || budget::view("e", &BTreeMap::from([("a".to_string(), 100)]), 100, now)["asks"].as_array().unwrap().len();
    assert_eq!(paused(), 1, "a is paused");
    budget::check("e", &live(json!([])), &rt, now, None, Some(&log));
    assert_eq!(paused(), 1, "the view could not be built: the pause stays");
}
