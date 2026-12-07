use super::*;

/// The recorded answers for every time case: the same slots, words and refusals.
#[test]
fn matches_the_recorded_answers() {
    let path = format!("{}/tests/data/schedule.json", env!("CARGO_MANIFEST_DIR"));
    let data: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let ts = |v: &Value| v.as_str().unwrap().parse::<Timestamp>().unwrap();
    for c in data["slots"].as_array().unwrap() {
        let tz = TimeZone::get(text(c, "zone")).unwrap();
        let (created, now) = (ts(&c["created"]), ts(&c["now"]));
        assert_eq!(latest(&c["every"], created, now, &tz).map(iso).as_deref(), c["latest"].as_str(), "{c}");
        assert_eq!(iso(slot(&c["every"], created, now, &tz).1), text(c, "next"), "{c}");
    }
    for c in data["words"].as_array().unwrap() {
        assert_eq!(when_words(&c["every"]), text(c, "when"), "{c}");
    }
    for c in data["days"].as_array().unwrap() {
        assert_eq!(
            day_words(ts(&c["time"]), ts(&c["now"]), &TimeZone::get(text(c, "zone")).unwrap()),
            text(c, "words"),
            "{c}"
        );
    }
    for c in data["checks"].as_array().unwrap() {
        match (parse_every(&c["raw"]), &c["ok"], &c["error"]) {
            (Ok(got), want, Value::Null) => assert_eq!(&got, want, "{c}"),
            (Err(got), Value::Null, want) => assert_eq!(&got.0, want.as_str().unwrap(), "{c}"),
            (got, ..) => panic!("{c}: {got:?}"),
        }
    }
}

use crate::review::testkit;

/// A scheduler on a core that answers nothing but "no method", with one saved schedule that is running.
fn scheduler_on_a_silent_core(tag: &str) -> (testkit::Temp, testkit::FakeCore, Scheduler) {
    let tmp = testkit::Temp::new();
    // SAFETY: the folder is private to the test that holds ENV; other tests only read the variable to place their logs
    unsafe { std::env::set_var("XDG_STATE_HOME", tmp.state()) };
    std::fs::create_dir_all(tmp.state().join("assieme")).unwrap();
    let created = (Timestamp::now() - jiff::SignedDuration::from_hours(3)).to_string();
    let s = json!([{"id": "s1", "name": "Nightly", "team": tag, "project": "/nowhere", "preset": "p", "task": "t",
                    "every": {"kind": "hours", "n": 1}, "created": created, "running": true,
                    "last": {"at": "2026-01-01T00:00:00Z", "result": "started"}}]);
    std::fs::write(file(), s.to_string()).unwrap();
    let sock = tmp.0.join("core.sock");
    let core = testkit::FakeCore::start(&sock, Default::default());
    let rt = Runtime::new("t", Some(sock));
    let sched = Scheduler::new(rt, Box::new(|_, _, _, _, _| Ok(json!({}))), Box::new(Vec::new), None);
    (tmp, core, sched)
}

static ENV: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn tick_keeps_a_running_schedule_when_core_does_not_answer() {
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let (_tmp, _core, sched) = scheduler_on_a_silent_core("silent-tick");
    sched.app_tick();
    let s = &load()[0];
    assert_eq!(s["running"], true);
    assert_eq!(s["last"]["result"], "started");
    let logged = std::fs::read_to_string(crate::live::log_path()).unwrap_or_default();
    assert!(!logged.contains("schedule_ended"), "{logged}");
}

#[test]
fn run_now_refuses_when_core_does_not_answer() {
    let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let (_tmp, _core, sched) = scheduler_on_a_silent_core("silent-run");
    let err = sched.run_now("s1").unwrap_err();
    let said =
        "Assieme's runtime didn't answer, so it can't tell whether this schedule is running. Try again in a moment.";
    assert!(err.0.ends_with(said), "{}", err.0);
}
