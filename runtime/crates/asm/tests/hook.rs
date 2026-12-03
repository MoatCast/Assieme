//! `asm hook` writes the agent's status to its terminal, hands the hook's signal to the brain, and starts in under
//! 20 ms (the spec's budget) whatever the brain does.
#![cfg(unix)]
mod common;
use assieme_brain::signals::HOOK_PAYLOAD_MAX;
use common::{Env, isolated};
use std::io::{BufRead, BufReader, Read};
use std::os::fd::FromRawFd;
use std::os::unix::net::UnixListener;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn hook(state: &str) -> (String, Duration) {
    hook_with(&isolated(), state, b"", &[])
}

/// Runs `sh -c "asm hook <state> <stdin-file"` with a pseudo-terminal of its own as the terminal, so the hook finds it
/// one step up and never writes to the terminal running the tests. The hook sees only PATH, HOME and XDG_STATE_HOME
/// from `env`, plus `vars`. Returns what reached the terminal and how long it took; asserts it exited 0.
fn hook_with(env: &Env, state: &str, stdin: &[u8], vars: &[(&str, &str)]) -> (String, Duration) {
    let input = env.root.join("stdin");
    std::fs::write(&input, stdin).unwrap();
    let (mut master, mut slave) = (0, 0);
    // SAFETY: openpty fills the two descriptors, which are then owned by the files below.
    assert_eq!(
        unsafe {
            libc::openpty(&mut master, &mut slave, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut())
        },
        0
    );
    let (mut master, slave) = unsafe { (std::fs::File::from_raw_fd(master), std::fs::File::from_raw_fd(slave)) };
    let mut sh = Command::new("sh");
    sh.arg("-c").arg(format!("{} hook {state} <'{}'", env!("CARGO_BIN_EXE_asm"), input.display()));
    sh.env_clear()
        .env("PATH", std::env::var("PATH").unwrap_or_default())
        .env("HOME", &env.root)
        .env("XDG_STATE_HOME", env.root.join("state"))
        .envs(vars.iter().copied());
    sh.stdin(slave.try_clone().unwrap()).stdout(Stdio::null()).stderr(Stdio::null());
    // SAFETY: setsid and ioctl are async-signal-safe; the slave is the child's standard input.
    unsafe {
        sh.pre_exec(|| {
            libc::setsid();
            libc::ioctl(0, libc::TIOCSCTTY as _, 0);
            Ok(())
        })
    };
    // closing a terminal waits for its output to be read, as a terminal window does
    let reader = std::thread::spawn(move || {
        let mut out = String::new();
        let _ = master.read_to_string(&mut out); // ends with an error once every slave is closed
        out
    });
    let started = Instant::now();
    assert!(sh.status().unwrap().success());
    let took = started.elapsed();
    drop((sh, slave));
    (reader.join().unwrap(), took)
}

#[test]
fn reports_the_state_to_the_terminal() {
    for (state, expected) in [
        ("working", "\x1b]7501;state=working:app=agent\x1b\\"),
        ("blocked", "\x1b]7501;state=blocked:kind=permission:app=agent\x1b\\"),
        ("nonsense", ""),
    ] {
        assert_eq!(hook(state).0, expected, "{state}");
    }
}

#[test]
fn starts_in_under_20_ms() {
    let best = (0..20).map(|_| hook("idle").1).min().unwrap();
    eprintln!("hook best of 20, with its shell: {best:?}");
    assert!(best < Duration::from_millis(20), "{best:?}");
}

const T3: [(&str, &str); 1] = [("ASM_TERMINAL_ID", "t3")];
const IDLE: &str = "\x1b]7501;state=idle:app=agent\x1b\\";
const STOP: &[u8] = br#"{"session_id":"s1","hook_event_name":"Stop","last_assistant_message":"Done."}"#;

/// Held by the timed tests below, so under `cargo test` they never run beside each other and time each other's work.
static TIMED: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// A stand-in brain: a listener on D/state/assieme/brain.sock.
fn listen(env: &Env) -> UnixListener {
    let dir = env.root.join("state/assieme");
    std::fs::create_dir_all(&dir).unwrap();
    let l = UnixListener::bind(dir.join("brain.sock")).unwrap();
    l.set_nonblocking(true).unwrap();
    l
}

/// The first line sent to the listener within `wait`, if a connection came.
fn next_line(l: &UnixListener, wait: Duration) -> Option<String> {
    let at = Instant::now();
    let stream = loop {
        match l.accept() {
            Ok((s, _)) => break s,
            Err(_) if at.elapsed() < wait => std::thread::sleep(Duration::from_millis(5)),
            Err(_) => return None,
        }
    };
    // macOS refuses these on a socket the hook has already closed; the data is there to read either way
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).unwrap();
    Some(line)
}

fn signal(line: &str) -> serde_json::Value {
    let v: serde_json::Value = serde_json::from_str(line).unwrap();
    assert_eq!(v["method"], "signals.add", "{line}");
    v["params"].clone()
}

#[test]
fn the_signal_reaches_the_brain() {
    let env = isolated();
    let l = listen(&env);
    assert_eq!(hook_with(&env, "idle", STOP, &T3).0, IDLE);
    let s = signal(&next_line(&l, Duration::from_secs(2)).expect("a connection"));
    assert_eq!((s["terminal"].as_str(), s["event"]["type"].as_str()), (Some("t3"), Some("stop")), "{s}");
}

#[test]
fn event_writes_no_state_and_still_sends() {
    let env = isolated();
    let l = listen(&env);
    let notification = br#"{"hook_event_name":"Notification","notification_type":"idle_prompt","message":"waiting"}"#;
    assert_eq!(hook_with(&env, "event", notification, &T3).0, "");
    let s = signal(&next_line(&l, Duration::from_secs(2)).expect("a connection"));
    assert_eq!(s["event"]["type"], "notification", "{s}");
}

#[test]
fn no_terminal_id_sends_nothing() {
    let env = isolated();
    let l = listen(&env);
    assert_eq!(hook_with(&env, "idle", STOP, &[]).0, IDLE);
    assert_eq!(next_line(&l, Duration::from_millis(200)), None);
}

#[test]
fn no_brain_still_reports_state_fast() {
    let _timed = TIMED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let env = isolated();
    let dir = env.root.join("state/assieme");
    std::fs::create_dir_all(&dir).unwrap();
    for stale in [false, true] {
        if stale {
            std::fs::write(dir.join("brain.sock"), b"").unwrap();
        }
        let runs: Vec<_> = (0..20).map(|_| hook_with(&env, "idle", STOP, &T3)).collect();
        assert!(runs.iter().all(|(out, _)| out == IDLE), "stale file: {stale}");
        let best = runs.iter().map(|r| r.1).min().unwrap();
        assert!(best < Duration::from_millis(20), "stale file: {stale}, {best:?}");
    }
}

#[test]
fn a_stalled_brain_never_holds_the_hook() {
    let _timed = TIMED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let env = isolated();
    let l = listen(&env);
    l.set_nonblocking(false).unwrap();
    // accepts every connection and keeps it open, never reading
    std::thread::spawn(move || l.incoming().map_while(Result::ok).collect::<Vec<_>>());
    let done =
        br#"{"hook_event_name":"PostToolUse","tool_name":"shell","tool_input":{"command":"ls"},"tool_response":"ok"}"#;
    // the first shell a test process starts on a pseudo-terminal takes about half a second, with or without a brain
    // (starts_in_under_20_ms sees it too): run once untimed
    assert_eq!(hook_with(&env, "idle", done, &T3).0, IDLE);
    let runs: Vec<_> = (0..50).map(|_| hook_with(&env, "idle", done, &T3)).collect();
    assert!(runs.iter().all(|(out, _)| out == IDLE));
    let slowest = runs.iter().map(|r| r.1).max().unwrap();
    eprintln!("hook slowest of 50 with a stalled brain, with its shell: {slowest:?}");
    assert!(slowest < Duration::from_millis(20), "{slowest:?}");
}

#[test]
fn a_megabyte_payload_stays_in_budget() {
    let _timed = TIMED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let env = isolated();
    let l = listen(&env);
    let big = serde_json::json!({"hook_event_name": "PostToolUse", "tool_name": "shell",
        "tool_input": {"command": "cat big"}, "tool_response": "x".repeat(1 << 20)})
    .to_string();
    let mut best = Duration::MAX;
    for _ in 0..20 {
        let (out, took) = hook_with(&env, "idle", big.as_bytes(), &T3);
        assert_eq!(out, IDLE);
        best = best.min(took);
        let line = next_line(&l, Duration::from_secs(2)).expect("a connection");
        assert!(line.trim_end().len() <= HOOK_PAYLOAD_MAX, "{}", line.len());
        assert_eq!(signal(&line)["event"]["type"], "tool_done");
    }
    assert!(best < Duration::from_millis(20), "{best:?}");
}

#[test]
fn garbage_stdin_exits_zero() {
    let env = isolated();
    let l = listen(&env);
    for stdin in [b"not json".to_vec(), vec![0xFF; 64 * 1024]] {
        assert_eq!(hook_with(&env, "idle", &stdin, &T3).0, IDLE);
        assert_eq!(next_line(&l, Duration::from_millis(200)), None);
    }
}
