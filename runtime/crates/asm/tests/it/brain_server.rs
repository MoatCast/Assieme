use crate::common;
use common::{Env, isolated};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::process::{Child, Stdio};
use std::time::{Duration, Instant};

fn brain(env: &Env, sock: &std::path::Path) -> Child {
    env.cmd()
        .args(["brain", "--socket"])
        .arg(sock)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

fn answers(sock: &std::path::Path) -> bool {
    let Ok(stream) = UnixStream::connect(sock) else { return false };
    let mut r = BufReader::new(stream);
    r.get_mut().write_all(b"{\"id\":1,\"method\":\"no.such\"}\n").unwrap();
    let mut line = String::new();
    r.read_line(&mut line).is_ok() && line.contains("-32601")
}

fn wait_answers(sock: &std::path::Path) {
    let at = Instant::now();
    while !answers(sock) {
        assert!(at.elapsed() < Duration::from_secs(10), "the brain never answered");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn exit_within(child: &mut Child, limit: Duration) -> Option<i32> {
    let at = Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status.code();
        }
        if at.elapsed() > limit {
            let _ = child.kill();
            panic!("still running after {limit:?}");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn exits_when_stdin_closes() {
    let env = isolated();
    let sock = env.root.join("run/brain.sock");
    let mut child = brain(&env, &sock);
    wait_answers(&sock);
    drop(child.stdin.take());
    assert_eq!(exit_within(&mut child, Duration::from_secs(5)), Some(0));
}

/// Quitting Assieme ends the previews it started: their servers would keep their ports.
#[test]
fn its_previews_stop_with_it() {
    use std::os::unix::process::CommandExt;
    let env = isolated();
    let sock = env.root.join("run/brain.sock");
    let mut child = brain(&env, &sock);
    wait_answers(&sock);
    let mut server = std::process::Command::new("/bin/sh")
        .args(["-c", "sleep 60 & wait"])
        .current_dir(&env.root)
        .process_group(0)
        .spawn()
        .unwrap();
    let saved = serde_json::json!({"commands": {}, "running": {"t/dev": {"pgid": server.id(), "path": env.root}}});
    std::fs::write(env.root.join("state/assieme/previews.json"), saved.to_string()).unwrap();
    drop(child.stdin.take());
    assert_eq!(exit_within(&mut child, Duration::from_secs(10)), Some(0));
    let left = server.try_wait().unwrap().is_none();
    // SAFETY: the group this test started.
    unsafe { libc::killpg(server.id() as i32, libc::SIGKILL) };
    let _ = server.wait();
    assert!(!left, "the preview still ran after the brain was gone");
}

#[test]
fn a_second_brain_exits_three() {
    let env = isolated();
    let sock = env.root.join("run/brain.sock");
    let mut first = brain(&env, &sock);
    wait_answers(&sock);
    let second = env.cmd().args(["brain", "--socket"]).arg(&sock).stdin(Stdio::piped()).output().unwrap();
    assert_eq!(second.status.code(), Some(3), "{}", String::from_utf8_lossy(&second.stderr));
    assert!(answers(&sock), "the first brain still serves");
    drop(first.stdin.take());
    exit_within(&mut first, Duration::from_secs(5));
}

/// Bug 35: a brain on another socket but the same state folder rewrote brain.key, and the running brain refused every
/// caller that read it.
#[test]
fn a_second_brain_on_another_socket_leaves_the_first_ones_key() {
    let env = isolated();
    let sock = env.root.join("run/brain.sock");
    let mut first = brain(&env, &sock);
    wait_answers(&sock);
    let key = env.root.join("state/assieme/brain.key");
    let before = std::fs::read_to_string(&key).unwrap();
    let other = env.root.join("elsewhere/brain.sock");
    let second = env.cmd().args(["brain", "--socket"]).arg(&other).stdin(Stdio::piped()).output().unwrap();
    assert_eq!(second.status.code(), Some(3), "{}", String::from_utf8_lossy(&second.stderr));
    assert_eq!(std::fs::read_to_string(&key).unwrap(), before, "the first brain's key is kept");
    drop(first.stdin.take());
    exit_within(&mut first, Duration::from_secs(5));
}

#[test]
fn never_removes_a_socket_that_answers() {
    let env = isolated();
    let sock = env.root.join("run/brain.sock");
    let _other = UnixListener::bind(&sock).unwrap();
    let out = env.cmd().args(["brain", "--socket"]).arg(&sock).stdin(Stdio::piped()).output().unwrap();
    assert_eq!(out.status.code(), Some(4), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(sock.exists());
    assert!(UnixStream::connect(&sock).is_ok(), "the other listener's socket is untouched");
}

#[test]
fn a_stale_socket_file_is_replaced() {
    let env = isolated();
    let sock = env.root.join("run/brain.sock");
    drop(UnixListener::bind(&sock).unwrap());
    // A child another test thread forks keeps a copy of the listener until it execs: wait that out.
    let at = Instant::now();
    while UnixStream::connect(&sock).is_ok() {
        assert!(at.elapsed() < Duration::from_secs(5), "the dropped listener still answers");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(sock.exists());
    let mut child = brain(&env, &sock);
    wait_answers(&sock);
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(std::fs::metadata(&sock).unwrap().permissions().mode() & 0o777, 0o600);
    drop(child.stdin.take());
    assert_eq!(exit_within(&mut child, Duration::from_secs(5)), Some(0));
}

#[test]
fn the_socket_defaults_to_the_state_folder() {
    let env = isolated();
    let mut child = env.cmd().args(["brain"]).stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
    wait_answers(&env.root.join("state/assieme/brain.sock"));
    drop(child.stdin.take());
    assert_eq!(exit_within(&mut child, Duration::from_secs(5)), Some(0));
}

#[test]
fn signals_sent_to_the_brain_can_be_listed() {
    let env = isolated();
    let sock = env.root.join("run/brain.sock");
    let mut child = brain(&env, &sock);
    wait_answers(&sock);
    let mut r = BufReader::new(UnixStream::connect(&sock).unwrap());
    let mut ask = |line: String| -> serde_json::Value {
        r.get_mut().write_all(format!("{line}\n").as_bytes()).unwrap();
        let mut reply = String::new();
        r.read_line(&mut reply).unwrap();
        serde_json::from_str(&reply).unwrap()
    };
    let signal = r#"{"at_ms":1,"terminal":"t1","session":"s1","event":{"type":"tool_failed","tool":"Bash",
        "input":"{}","exit_code":1,"error":"Exit code 1","interrupt":false}}"#
        .replace('\n', "");
    let added = ask(format!(r#"{{"jsonrpc":"2.0","id":1,"method":"signals.add","params":{signal}}}"#));
    assert_eq!(added["result"]["seq"], 1, "{added}");
    // signals.add is open to hooks; reading them back needs the key the brain wrote, readable by this user only.
    let refused = ask(r#"{"jsonrpc":"2.0","id":2,"method":"signals.list","params":{"since":0}}"#.into());
    assert_eq!(refused["error"]["code"], -32003, "{refused}");
    let key_file = env.root.join("state/assieme/brain.key");
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(std::fs::metadata(&key_file).unwrap().permissions().mode() & 0o777, 0o600);
    let key = std::fs::read_to_string(key_file).unwrap();
    let listed =
        ask(format!(r#"{{"jsonrpc":"2.0","id":2,"method":"signals.list","params":{{"since":0}},"key":"{key}"}}"#));
    assert_eq!(listed["result"]["signals"][0]["event"]["type"], "tool_failed", "{listed}");
    assert_eq!(listed["result"]["next"], 1);
    let later =
        ask(format!(r#"{{"jsonrpc":"2.0","id":3,"method":"signals.list","params":{{"since":1}},"key":"{key}"}}"#));
    assert_eq!(later["result"], serde_json::json!({"signals": [], "next": 1}), "{later}");
    drop(child.stdin.take());
    assert_eq!(exit_within(&mut child, Duration::from_secs(5)), Some(0));
}
