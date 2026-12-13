use super::*;
use crate::ladder::counting::{Counting, Thresholds};
use crate::ladder::events::TestRun;

fn at(t: i64) -> Timestamp {
    Timestamp::from_second(1_795_600_800 + t).unwrap()
}
fn call(t: i64, input: u64, ok: bool) -> Event {
    let outcome = if ok { Outcome::Ok } else { Outcome::Error };
    Event { tool: "Bash".into(), input, outcome, result: input, ..Event::new(at(t), Kind::Call) }
}
fn prompt(t: i64) -> Event {
    Event::new(at(t), Kind::Prompt { person: true })
}
fn edit(t: i64, file: &str) -> Event {
    Event { tool: "Edit".into(), input: t as u64, edits: vec![file.into()], ..Event::new(at(t), Kind::Call) }
}
fn alarm(detector: &'static str) -> Alarm {
    Alarm { detector, at: at(0), since: at(0), value: 3.0, threshold: 2.0 }
}
fn base() -> Stretch {
    Stretch {
        session: "s@1".into(),
        kind: "claude".into(),
        public: false,
        staged: false,
        at: 0.0,
        detector: String::new(),
        hours: 0.0,
        label: None,
        features: Features::default(),
    }
}
/// A turn, then three failures of one command (the alarm, at second 30), then `after`.
fn loop_then(after: Vec<Event>) -> Vec<Event> {
    let mut v = vec![prompt(0), call(10, 1, false), call(20, 1, false), call(30, 1, false)];
    v.extend(after);
    v
}
fn rows(events: &[Event], last: i64) -> Vec<Stretch> {
    let event_rows: Vec<usize> = (0..events.len()).collect();
    rows_of(events, &event_rows, &[], adapters::seconds(at(last)), false, &base()).into_iter().map(|r| r.0).collect()
}

#[test]
fn progress_checks_count_from_the_last_progress() {
    let mut v = vec![prompt(0)];
    v.extend((0..14).map(|i| match i {
        3 => edit(10 + i, "a.rs"),
        6 => Event { test: Some(TestRun { passed: true, touches_edited: false }), ..call(10 + i, 60, true) },
        9.. => Event { sig: Some("boom".into()), ..call(10 + i, 90, false) },
        _ => call(10 + i, i as u64, true),
    }));
    let f = features(&v, 14, &alarm("repeat_error"), false);
    assert_eq!((f.unproductive_tail, f.edits_last10, f.failing_repeats_last10), (7.0, 0.0, 5.0));
    let none: Vec<Event> = std::iter::once(prompt(0)).chain((0..4).map(|i| call(10 + i, i as u64, true))).collect();
    let f = features(&none, 4, &alarm("repeat_error"), false);
    assert_eq!((f.unproductive_tail, f.edits_last10, f.failing_repeats_last10), (f.steps_in_turn, 0.0, 0.0));
}

#[test]
fn features_ignore_events_after_the_alarm() {
    let head = vec![prompt(0), edit(5, "a"), call(10, 1, false), call(20, 1, false), call(30, 1, false)];
    let (mut a, mut b) = (head.clone(), head);
    a.extend([call(40, 2, true), edit(50, "b")]);
    b.extend([call(35, 1, false), prompt(36), Event { tokens: 900, ..Event::new(at(37), Kind::Usage) }]);
    let al = alarm("repeat_error");
    assert_eq!(features(&a, 4, &al, false), features(&b, 4, &al, false));
}

#[test]
fn a_settled_stuck_stretch_is_exported_with_its_label() {
    // nothing new for 10 minutes after the alarm, and the log goes on
    let events = loop_then(vec![call(700, 9, true)]);
    let got = rows(&events, 700);
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].label.as_deref(), Some("stuck"));
    assert_eq!(got[0].detector, "repeat_error");
    assert_eq!(got[0].at, adapters::seconds(at(30)));
    assert_eq!(got[0].features.repeat_error, 1.0);
    assert!(got[0].hours > 0.0);
}

#[test]
fn a_false_alarm_is_exported_as_false_alarm() {
    let events = loop_then(vec![edit(60, "new.rs")]);
    assert_eq!(rows(&events, 60)[0].label.as_deref(), Some("false alarm"));
}

#[test]
fn an_unsettled_stretch_has_no_label() {
    // the log ends 30 seconds after the alarm: neither progress nor 10 minutes without it
    let events = loop_then(vec![call(60, 9, true)]);
    let got = rows(&events, 60);
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].label, None);
}

#[test]
fn polling_alarms_are_not_exported() {
    let mut events = vec![prompt(0)];
    events.extend((1..=5).map(|i| call(i * 10, 1, true)));
    events.push(call(700, 9, true));
    assert!(rows(&events, 700).is_empty());
    // and the alarm is the polling one
    let mut c = Counting::new(Thresholds::default());
    assert!(events.iter().any(|e| c.push(e).iter().any(|a| a.detector == "repeat_same")));
}

#[test]
fn steps_since_new_edit_counts_from_the_last_edit_to_a_file_not_edited_before_in_the_turn() {
    let events = vec![
        prompt(0),
        edit(10, "a"),
        edit(20, "b"),
        edit(30, "a"), // a again: not new
        call(40, 1, true),
        call(50, 2, true),
    ];
    let f = features(&events, 5, &alarm("repeat_same"), false);
    // after the edit of b: the second edit of a and two calls
    assert_eq!(f.steps_since_new_edit, 3.0);
    assert_eq!(f.secs_since_new_edit, 30.0);
    assert_eq!(f.steps_in_turn, 5.0);
    assert_eq!(f.secs_in_turn, 50.0);
    let none = features(&[prompt(0), call(10, 1, true)], 1, &alarm("repeat_same"), false);
    assert_eq!((none.steps_since_new_edit, none.secs_since_pass), (1.0, 10.0));
}

#[test]
fn secs_since_pass_reads_the_last_passing_test() {
    let pass = Event { test: Some(TestRun { passed: true, touches_edited: true }), ..call(20, 5, true) };
    let f = features(&[prompt(0), pass, call(50, 1, false)], 2, &alarm("repeat_error"), true);
    assert_eq!((f.secs_since_pass, f.codex, f.alarm_ratio), (30.0, 1.0, 1.5));
}

fn log_rows(rows: &[Value]) -> Vec<Map<String, Value>> {
    rows.iter().map(|r| r.as_object().unwrap().clone()).collect()
}

#[test]
fn alarm_row_is_the_closing_step() {
    use fixture::*;
    let rows = log_rows(&loop_log(vec![say(700, "z", "still here")]));
    let stream = events::claude(&rows);
    let found = moments::stretches_in(&stream.events, &window::steps(&rows), 700.0);
    assert_eq!(found.len(), 1);
    let row = alarm_row(&events::event_rows(&rows, false), found[0].fired);
    assert_eq!(row, 6);
    // the step that closes the call is the third failure's
    let steps = window::steps(&rows);
    assert!(steps.iter().any(|s| s.row == row && matches!(s.what, window::What::Result)));
}

#[test]
fn a_live_tail_at_the_alarm_gives_the_exported_window() {
    use fixture::*;
    let rows = log_rows(&loop_log(vec![say(700, "z", "still here")]));
    let row = alarm_row(&events::event_rows(&rows, false), 3);
    // what a live reader holds the moment the alarm's result row arrives
    let live = &rows[..=row];
    assert_eq!(window::window(live, live.len() - 1), window::window(&rows, row));
    assert_eq!(window::text(&window::steps(live), row), window::text(&window::steps(&rows), row));
}

#[test]
fn alarm_row_with_repeated_rows() {
    use fixture::*;
    // a resumed log repeats the opening rows, with old timestamps, after the alarm
    let [call1, result1] = failure(10, 1);
    let after = vec![person(0, "p0"), call1, result1, say(700, "z", "AFTERWORD")];
    let rows = log_rows(&loop_log(after));
    let events = events::claude(&rows);
    let row = alarm_row(&events::event_rows(&rows, false), 3);
    assert_eq!(row, 6);
    let text = window::window(&rows, row);
    assert!(text.contains("cargo test") && !text.contains("AFTERWORD"));
    assert_eq!(events.events.iter().filter(|e| e.kind == Kind::Call).count(), 3);
}

#[test]
fn alarm_row_with_backward_time() {
    use fixture::*;
    // a row that is earlier than the one before it, before and after the alarm
    let mut rows = vec![person(0, "p0")];
    rows.extend(failure(10, 1));
    rows.push(say(5, "b1", "EARLIER"));
    rows.extend(failure(20, 2));
    rows.extend(failure(30, 3));
    rows.push(say(15, "b2", "LATER IN THE FILE"));
    let rows = log_rows(&rows);
    let event_rows = events::event_rows(&rows, false);
    let found = moments::stretches_in(&events::claude(&rows).events, &window::steps(&rows), 700.0);
    assert_eq!(alarm_row(&event_rows, found[0].fired), 7);
    assert!(!window::window(&rows, 7).contains("LATER IN THE FILE"));
}

#[test]
fn rows_hold_no_text() {
    let marker = "xyzzy-secret-word";
    let mut events = loop_then(vec![call(700, 9, true)]);
    events[1].sig = Some(marker.into());
    let rows = rows(&events, 700);
    let json = serde_json::to_string(&rows).unwrap();
    assert!(!json.contains(marker) && json.contains("repeat_error"));
}

#[test]
fn an_interrupted_stretch_split_in_three_exports_one_stuck_row() {
    use crate::ladder::window::What;
    let events = loop_then(vec![call(40, 9, false)]);
    let abort = Step { row: 0, at: Some(at(2000)), what: What::Aborted { at_tool: false }, line: String::new() };
    let event_rows: Vec<usize> = (0..events.len()).collect();
    let got = rows_of(&events, &event_rows, &[abort], adapters::seconds(at(2000)), false, &base());
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].0.label.as_deref(), Some("stuck"));
}

#[test]
fn sessions_exist_and_are_named_as_in_moments() {
    use serde_json::json;
    let ts = |s: i64| at(s).to_string();
    let staged_cwd = format!("{}x", crate::ladder::staged_root());
    let log = |extra: Value, cwd: &str, n: usize| -> Vec<Value> {
        let mut rows = vec![json!({"type": "user", "timestamp": ts(0), "cwd": cwd, "message": {"content": "go"}})];
        for i in 1..n {
            rows.push(json!({"type": "assistant", "timestamp": ts(i as i64), "cwd": cwd, "message": {
                "id": format!("m{i}"), "content": [{"type": "text", "text": "ok"}], "stop_reason": null}}));
        }
        rows[0].as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        rows
    };
    let cases = [
        (log(json!({}), "/w", 3), "claude-code"),
        (log(json!({}), &staged_cwd, 3), "claude-code"),
        (log(json!({}), "/w", 1), "claude-code"),
        (log(json!({"entrypoint": "sdk-cli"}), "/w", 3), "claude-code"),
        (log(json!({}), "/w", 3), "other"),
    ];
    let (mut some, mut none) = (0, 0);
    for (rows, source) in cases {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("abc.jsonl");
        std::fs::write(&path, rows.iter().map(|r| r.to_string() + "\n").collect::<String>()).unwrap();
        let found = moments::moments(&path, source);
        match moments::facts(&adapters::rows(&path), "abc", source) {
            Some(f) => {
                some += 1;
                assert!(!found.is_empty());
                assert!(found.iter().all(|m| m.session == f.session && m.staged == f.staged && m.kind == f.kind));
            }
            None => {
                none += 1;
                assert!(found.is_empty());
            }
        }
    }
    assert_eq!((some, none), (2, 3));
}

/// The body `with_alarm_rows` had before `read_log`.
fn with_alarm_rows_old(path: &Path, source: &str, public: bool) -> Vec<(Stretch, usize)> {
    let rows = adapters::rows(path);
    if crate::ladder::subagent_log(path, &rows) {
        return vec![];
    }
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let Some(moments::Facts { kind, session, staged, .. }) = moments::facts(&rows, &stem, source) else {
        return vec![];
    };
    let codex = kind == "codex";
    let stream = if codex { events::codex(&rows) } else { events::claude(&rows) };
    let last = rows.iter().rev().find_map(|o| o.get("timestamp").and_then(crate::model::parse_ts));
    let base = Stretch {
        session,
        kind: kind.into(),
        public,
        staged,
        at: 0.0,
        detector: String::new(),
        hours: 0.0,
        label: None,
        features: Features::default(),
    };
    let event_rows = events::event_rows(&rows, codex);
    rows_of(&stream.events, &event_rows, &window::steps(&rows), last.map_or(0.0, adapters::seconds), codex, &base)
}

fn fixture_logs(dir: &Path) -> Vec<(PathBuf, &'static str)> {
    use fixture::*;
    let rows = |after| loop_log(after);
    vec![
        (write(dir, "a.jsonl", &rows(vec![])), "claude-code"),
        (write(dir, "b.jsonl", &rows(vec![person(100, "p1"), say(110, "s1", "ok")])), "claude-code"),
        (write(dir, "c.jsonl", &rows(failure(40, 4).to_vec())), "claude-code"),
        (write(dir, "d.jsonl", &codex_loop(4)), "codex"),
        (write(dir, "e.jsonl", &[person(0, "p0")]), "claude-code"),
        (write(dir, "f.jsonl", &rows(vec![])), "other"),
    ]
}

#[test]
fn read_log_feeds_stretches_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let mut stretched = 0;
    for (path, source) in fixture_logs(dir.path()) {
        for public in [false, true] {
            let (new, old) = (with_alarm_rows(&path, source, public), with_alarm_rows_old(&path, source, public));
            assert_eq!(new, old, "{}", path.display());
            stretched += new.len();
        }
    }
    assert!(stretched > 0);
    let log = read_log(&dir.path().join("d.jsonl"), "codex").unwrap();
    assert!(log.codex && !log.stream.events.is_empty() && log.last > 0.0);
    let log = read_log(&dir.path().join("a.jsonl"), "claude-code").unwrap();
    assert!(!log.codex && log.event_rows.len() == log.stream.events.len());
    std::fs::create_dir_all(dir.path().join("p/s/subagents")).unwrap();
    let sub = fixture::write(&dir.path().join("p/s/subagents"), "agent-1.jsonl", &fixture::loop_log(vec![]));
    assert!(read_log(&sub, "claude-code").is_none());
    assert!(read_log(&dir.path().join("f.jsonl"), "other").is_none());
}

#[test]
fn par_logs_keeps_input_order_and_matches_serial() {
    let dir = tempfile::tempdir().unwrap();
    let logs: Vec<(PathBuf, &str, bool)> = fixture_logs(dir.path())
        .into_iter()
        .cycle()
        .take(40)
        .enumerate()
        .map(|(i, (p, s))| (p, s, i % 2 == 0))
        .collect();
    let f = |p: &Path, s: &str, public: bool| (p.to_path_buf(), with_alarm_rows(p, s, public));
    let serial: Vec<_> = logs.iter().map(|(p, s, b)| f(p, s, *b)).collect();
    assert_eq!(par_logs(&logs, f), serial);
    assert!(par_logs(&[], f).is_empty());
}

#[test]
fn par_logs_respects_the_byte_budget() {
    use std::sync::atomic::{AtomicU64, Ordering};
    let dir = tempfile::tempdir().unwrap();
    let sizes = [40u64, 40, 40, 40, 150, 10, 30, 60, 150, 20];
    let logs: Vec<(PathBuf, &str, bool)> = sizes
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let p = dir.path().join(format!("{i}.jsonl"));
            std::fs::write(&p, vec![b'x'; *n as usize]).unwrap();
            (p, "claude-code", false)
        })
        .collect();
    let flying = AtomicU64::new(0);
    let peak = AtomicU64::new(0);
    let f = |p: &Path, _: &str, _: bool| {
        let size = std::fs::metadata(p).unwrap().len();
        let now = flying.fetch_add(size, Ordering::SeqCst) + size;
        // over the budget only when this log alone is over it
        assert!(now <= 100 || now == size, "{now} bytes in flight");
        peak.fetch_max(now, Ordering::SeqCst);
        std::thread::sleep(std::time::Duration::from_millis(20));
        flying.fetch_sub(size, Ordering::SeqCst);
        size
    };
    assert_eq!(par_logs_with(&logs, f, 4, 100), sizes);
    assert!(peak.load(Ordering::SeqCst) > 40, "logs never overlapped");
}

#[test]
fn worker_count_caps_at_four() {
    assert_eq!((worker_count(10), worker_count(2), worker_count(1)), (4, 2, 1));
}

#[test]
fn par_logs_runs_at_most_the_workers_and_more_than_one() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let dir = tempfile::tempdir().unwrap();
    let logs: Vec<(PathBuf, &str, bool)> = (0..24)
        .map(|i| {
            let p = dir.path().join(format!("{i}.jsonl"));
            std::fs::write(&p, b"x").unwrap();
            (p, "claude-code", false)
        })
        .collect();
    let (running, peak) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let f = |_: &Path, _: &str, _: bool| {
        peak.fetch_max(running.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
        std::thread::sleep(std::time::Duration::from_millis(20));
        running.fetch_sub(1, Ordering::SeqCst);
    };
    par_logs_with(&logs, f, 3, u64::MAX);
    let peak = peak.load(Ordering::SeqCst);
    assert!((2..=3).contains(&peak), "peak {peak}");
}

#[test]
fn export_in_small_chunks_matches_one_chunk_and_holds_at_most_a_chunk() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("logs");
    std::fs::create_dir_all(&folder).unwrap();
    fixture_logs(&folder);
    let logs = [(folder, "claude-code", true)];
    let out = dir.path().join("new/out.jsonl");
    let run = |chunk| {
        MOST_HELD.with(|m| m.set(0));
        let counts = export_chunked(&logs, &out, chunk).unwrap();
        (counts, std::fs::read(&out).unwrap(), MOST_HELD.with(|m| m.get()))
    };
    let (whole, whole_bytes, held_whole) = run(100);
    let (small, small_bytes, held_small) = run(2);
    assert!(!whole_bytes.is_empty());
    assert_eq!((whole, whole_bytes), (small, small_bytes));
    assert_eq!(held_whole, 6);
    assert_eq!(held_small, 2);
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(std::fs::metadata(out.parent().unwrap()).unwrap().permissions().mode() & 0o777, 0o700);
}
