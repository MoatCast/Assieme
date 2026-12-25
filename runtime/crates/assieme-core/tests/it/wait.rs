// Changed by Assieme: renamed and adapted from herdr-core v0.1.19; see NOTICE.
//! Waiting on a terminal: for work to stop, for output, for an exit.

use crate::common;

use common::*;
use serde_json::Value;
use std::time::{Duration, Instant};

fn session() -> Session {
    let mut s = Session::new();
    s.env.push(("ASM_QUIET_MS".into(), "0".into()));
    s.env.push(("ASM_STARTED_MS".into(), "1500".into()));
    s
}

/// A fake agent: `r <report>` sends OSC 7501, `w <name>` waits for a file.
fn agent(s: &Session, body: &str) -> String {
    s.json(&["run", "--bg", "sh", "-c", &script(s, body)])["address"].as_str().unwrap().to_string()
}

fn wait_children(s: &Session, parent: &str, mode: &str, timeout: &str) -> Value {
    let out = s
        .cmd()
        .env("ASM_TERMINAL_ID", parent)
        .args(["--json", "wait", "--children", mode, "--timeout", timeout])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    serde_json::from_slice(&out.stdout).unwrap()
}

fn state(s: &Session, t: &str) -> Value {
    s.json(&["get", t])["status"]["state"].clone()
}

/// Starts `asm wait <args>` in the background; join to get its JSON reply.
fn wait_bg(s: &Session, args: &[&str]) -> std::thread::JoinHandle<Value> {
    let mut cmd = s.cmd();
    cmd.arg("wait").args(args).args(["--timeout", "10"]);
    let handle = std::thread::spawn(move || {
        let out = cmd.output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        serde_json::from_slice(&out.stdout).unwrap()
    });
    std::thread::sleep(Duration::from_millis(300)); // let it subscribe
    handle
}

#[test]
fn wait_ends_when_work_stops_and_says_the_exact_word() {
    let s = session();
    let t = agent(&s, "r state=working; w a; r state=done:msg=b2s=; sleep 100");
    wait_until("working", || state(&s, &t) == "working");
    let waiting = wait_bg(&s, &[&t]);
    touch(&s, "a");
    let r = waiting.join().unwrap();
    assert_eq!((r["ended"].as_bool(), r["reason"].as_str()), (Some(true), Some("status")));
    assert_eq!((r["status"].as_str(), r["turn"].as_u64()), (Some("done"), Some(1)));
}

#[test]
fn a_wait_on_what_is_not_working_returns_at_once_and_a_timeout_is_a_check_in() {
    let s = session();
    let t = agent(&s, "r state=done; w go; r state=working; sleep 100");
    wait_until("done", || state(&s, &t) == "done");
    let started = Instant::now();
    let r = s.json(&["wait", &t, "--timeout", "5"]);
    assert!(started.elapsed() < Duration::from_secs(2), "it already stopped working");
    assert_eq!(
        (r["ended"].as_bool(), r["reason"].as_str(), r["status"].as_str()),
        (Some(true), Some("status"), Some("done"))
    );

    touch(&s, "go");
    wait_until("working", || state(&s, &t) == "working");
    let r = s.json(&["wait", &t, "--timeout", "0.5"]);
    assert_eq!(
        (r["ended"].as_bool(), r["reason"].as_str(), r["status"].as_str()),
        (Some(false), Some("timeout"), Some("working"))
    );
}

#[test]
fn an_error_ends_an_output_wait_too() {
    let s = session();
    let t = agent(&s, "r state=working; w a; r state=error; sleep 100");
    wait_until("working", || state(&s, &t) == "working");
    let waiting = wait_bg(&s, &[&t, "--output", "never printed"]);
    touch(&s, "a");
    let r = waiting.join().unwrap();
    assert_eq!(
        (r["ended"].as_bool(), r["reason"].as_str(), r["status"].as_str()),
        (Some(true), Some("status"), Some("error"))
    );
}

#[test]
fn a_quick_flicker_is_not_missed() {
    let s = session();
    let t = agent(&s, "r state=working; w a; r state=blocked:kind=permission; r state=working; sleep 100");
    wait_until("working", || state(&s, &t) == "working");
    let waiting = wait_bg(&s, &[&t]);
    touch(&s, "a");
    assert_eq!(waiting.join().unwrap()["status"], "blocked");
}

#[test]
fn a_program_that_never_reports_status_is_working_until_it_exits() {
    let s = session();
    let t = agent(&s, "w a; exit 4");
    let waiting = wait_bg(&s, &[&t]);
    std::thread::sleep(Duration::from_millis(500));
    assert!(!waiting.is_finished(), "no status is not 'not working'");
    touch(&s, "a");
    let r = waiting.join().unwrap();
    assert_eq!((r["reason"].as_str(), r["exit_code"].as_i64()), (Some("exit"), Some(4)));
}

#[test]
fn a_working_program_that_exits_ends_the_wait_with_exit() {
    let s = session();
    let t = agent(&s, "r state=working; w a; exit 4");
    wait_until("working", || state(&s, &t) == "working");
    let waiting = wait_bg(&s, &[&t]);
    assert!(!waiting.is_finished(), "still working");
    touch(&s, "a");
    let r = waiting.join().unwrap();
    assert_eq!((r["reason"].as_str(), r["exit_code"].as_i64()), (Some("exit"), Some(4)));
}

#[test]
fn exits_and_output_end_waits() {
    let s = session();
    let t = agent(&s, "r state=working; echo READY-early; w a; r state=idle; w a2; echo READY-now; w b; exit 4");
    wait_until("early output", || s.json(&["read", &t])["text"].as_str().unwrap().contains("READY-early"));
    let waiting = wait_bg(&s, &[&t, "--output", "READY"]);
    touch(&s, "a");
    wait_until("idle", || state(&s, &t) == "idle");
    std::thread::sleep(Duration::from_millis(200));
    touch(&s, "a2");
    let r = waiting.join().unwrap();
    assert_eq!(r["reason"], "output", "not output from before the wait, and not going idle");

    let waiting = wait_bg(&s, &[&t, "--output", "never printed"]);
    touch(&s, "b");
    let r = waiting.join().unwrap();
    assert_eq!((r["reason"].as_str(), r["exit_code"].as_i64()), (Some("exit"), Some(4)));
    // Nothing can change any more: a wait on a finished terminal returns at once.
    assert_eq!(s.json(&["wait", &t])["reason"], "exit");
}

#[test]
fn a_wait_after_send_catches_the_turn_even_if_it_already_ended() {
    let s = session();
    let t = agent(&s, "stty -echo; r state=idle; while read -r l; do r state=working; r state=done; done");
    wait_until("idle", || state(&s, &t) == "idle");
    s.json(&["send", &t, "go"]);
    wait_until("turn over", || s.json(&["get", &t])["turn"] == 1);
    let started = Instant::now();
    let r = s.json(&["wait", &t, "--timeout", "5"]);
    assert_eq!((r["ended"].as_bool(), r["status"].as_str(), r["turn"].as_u64()), (Some(true), Some("done"), Some(1)));
    assert!(started.elapsed() < Duration::from_secs(2));
    // Still not working: asking again gets the same answer at once.
    assert_eq!(s.json(&["wait", &t, "--timeout", "5"])["status"], "done");

    let r = s.json(&["send", "--wait", &t, "again"]);
    assert_eq!(
        (r["started"].as_bool(), r["wait"]["status"].as_str(), r["wait"]["turn"].as_u64()),
        (Some(true), Some("done"), Some(2))
    );
}

#[test]
fn a_retry_after_a_timeout_still_waits_for_the_sent_turn() {
    let s = session();
    let t = agent(
        &s,
        "stty -echo; r state=idle; read -r l; r state=working; w a; r state=done; r state=working; sleep 100",
    );
    wait_until("idle", || state(&s, &t) == "idle");
    s.json(&["send", &t, "task"]);
    let r = s.json(&["wait", &t, "--timeout", "0.05"]);
    assert_eq!(r["reason"], "timeout");
    touch(&s, "a"); // the sent turn ends, and new work starts
    wait_until("next turn", || s.json(&["get", &t])["turn"] == 1 && state(&s, &t) == "working");
    let r = s.json(&["wait", &t, "--timeout", "2"]);
    assert_eq!((r["ended"].as_bool(), r["turn"].as_u64()), (Some(true), Some(1)), "{r}");
}

#[test]
fn a_send_that_did_not_start_work_is_never_reported_finished() {
    let s = session();
    let t = agent(&s, "stty -echo; r state=idle; read -r l; w go; r state=working; r state=done; sleep 100");
    wait_until("idle", || state(&s, &t) == "idle");
    let r = s.json(&["send", "--wait", &t, "task", "--timeout", "10"]);
    assert_eq!(r["started"], false);
    let w = &r["wait"];
    assert_eq!(
        (w["ended"].as_bool(), w["reason"].as_str(), w["status"].as_str()),
        (Some(false), Some("not_started"), Some("idle"))
    );
    // Only slow: a plain wait still follows that send's turn instead of trusting "idle".
    let waiting = wait_bg(&s, &[&t]);
    touch(&s, "go");
    let r = waiting.join().unwrap();
    assert_eq!((r["ended"].as_bool(), r["status"].as_str(), r["turn"].as_u64()), (Some(true), Some("done"), Some(1)));
}

#[test]
fn disconnected_children_wait_leaves_messages_for_the_next_wait() {
    use std::io::{BufRead, Write};
    use std::net::Shutdown;

    let s = session();
    let parent = s.json(&["run", "--bg", "sh", "-c", r"printf '\033]7501;state=working\033\\'; sleep 100"]);
    let parent = parent["address"].as_str().unwrap();
    let child = s.json(&["run", "--bg", "--parent", parent, "sleep", "100"]);
    let child = child["address"].as_str().unwrap();
    wait_until("parent working", || s.json(&["get", parent])["status"]["state"] == "working");

    let request = |timeout: f64| {
        serde_json::json!({
            "jsonrpc": "2.0", "id": 1, "method": "terminal.wait",
            "params": {"caller": parent, "children": "any", "timeout": timeout},
        })
    };
    let mut abandoned = s.connect();
    writeln!(abandoned.writer, "{}", request(30.0)).unwrap();
    abandoned.writer.set_read_timeout(Some(Duration::from_millis(100))).unwrap();
    let mut reply = String::new();
    let err = abandoned.reader.read_line(&mut reply).unwrap_err();
    assert!(matches!(err.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut));
    drop(abandoned);

    let sent =
        s.cmd().env("ASM_TERMINAL_ID", child).args(["--json", "send", parent, "still listening?"]).output().unwrap();
    assert!(sent.status.success(), "{sent:?}");
    assert_eq!(serde_json::from_slice::<Value>(&sent.stdout).unwrap()["status"], "working");

    let mut waiting = s.connect();
    writeln!(waiting.writer, "{}", request(1.0)).unwrap();
    waiting.writer.shutdown(Shutdown::Write).unwrap();
    waiting.reader.read_line(&mut reply).unwrap();
    let reply: Value = serde_json::from_str(&reply).unwrap();
    assert_eq!(reply["result"]["reason"], "message", "{reply}");
    assert_eq!(reply["result"]["from"], child, "{reply}");
}

#[test]
fn disconnected_send_wait_delivers_input_and_leaves_the_next_message() {
    let s = session();
    let parent = run(&s, &["sh", "-c", r"printf '\033]7501;state=working\033\\'; sleep 100"]);
    let child = s.json(&[
        "run",
        "--bg",
        "--parent",
        &parent,
        "sh",
        "-c",
        r#"stty -echo; printf '\033]7501;state=idle\033\\'; IFS= read -r line
        printf '\033]7501;state=working\033\\got:%s\n' "$line"; sleep 100"#,
    ]);
    let child = child["address"].as_str().unwrap();
    wait_until("child ready", || get(&s, child)["status"]["state"] == "idle");

    let mut sender = s
        .cmd()
        .env("ASM_TERMINAL_ID", &parent)
        .args(["send", "--wait", "--timeout", "30", child, "delivered-proof"])
        .spawn()
        .unwrap();
    wait_until("child read the input and started working", || {
        let output = text(&s, child);
        output.contains("got:") && output.contains("delivered-proof") && get(&s, child)["status"]["state"] == "working"
    });
    assert!(sender.try_wait().unwrap().is_none());
    sender.kill().unwrap();
    sender.wait().unwrap();

    let sent = s.cmd().env("ASM_TERMINAL_ID", child).args(["send", &parent, "still listening?"]).output().unwrap();
    assert!(sent.status.success(), "{sent:?}");
    assert_eq!(serde_json::from_slice::<Value>(&sent.stdout).unwrap()["status"], "working");
    let result = wait_children(&s, &parent, "any", "1");
    assert_eq!(result["reason"], "message", "{result}");
    assert_eq!(result["from"], child, "{result}");
}
