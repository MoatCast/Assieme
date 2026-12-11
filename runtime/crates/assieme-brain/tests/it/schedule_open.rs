//! Scheduled runs start only while the app is open: a due slot waits for its heartbeat, then starts once.
//! One test: it sets the process environment.
#![cfg(unix)]
use assieme_brain::{runtime::Runtime, schedule};
use serde_json::json;

#[test]
fn a_due_run_waits_for_the_app_then_starts_once() {
    let dir = std::path::PathBuf::from(format!("/var/tmp/brain-schedule-open-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("assieme")).unwrap();
    unsafe { std::env::set_var("XDG_STATE_HOME", &dir) };
    unsafe { std::env::set_var("HOME", &dir) }; // the teams folder too
    let created = (jiff::Timestamp::now() - jiff::SignedDuration::from_hours(3)).to_string();
    let s = json!([{"id": "s1", "name": "Nightly", "team": "nightly", "project": "/nowhere", "preset": "p", "task": "t",
                     "every": {"kind": "hours", "n": 1}, "created": created}]);
    std::fs::write(dir.join("assieme/schedules.json"), s.to_string()).unwrap();
    let rt = Runtime::new("t", Some(dir.join("no-core.sock")));
    let sched = schedule::Scheduler::new(rt, Box::new(|_, _, _, _, _| Ok(json!({}))), Box::new(Vec::new), None);
    sched.tick();
    assert!(schedule::load()[0]["handled"].is_null(), "the app is closed: nothing starts");
    sched.app_tick();
    let handled = schedule::load()[0]["handled"].clone();
    assert!(handled.is_string(), "the app is open: the missed slot is handled");
    sched.app_tick();
    assert_eq!(schedule::load()[0]["handled"], handled, "once, not once per missed hour");
    let _ = std::fs::remove_dir_all(&dir);
}
