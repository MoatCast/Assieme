//! `asm hook` writes the agent's status to its terminal, hands the hook's signal to the brain, and starts in under
//! 20 ms (the spec's budget) whatever the brain does.
//!
//! The budget is held against the hook's own time, the CPU time of its shell and itself, and waiting against a
//! control run at the same moment: on a busy Mac wall time measures the other programs, not the hook.
use crate::common;
use assieme_brain::signals::{GATE_TIMEOUT, HOOK_PAYLOAD_MAX};
use common::{Env, isolated};
use std::io::{BufRead, BufReader, Read};
use std::os::fd::FromRawFd;
use std::os::unix::net::UnixListener;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn hook(state: &str) -> Ran {
    hook_with(&isolated(), state, b"", &[])
}

/// One hook run: what reached the terminal, the wall time from spawn to exit, and the CPU time of the shell and the
/// hook (user and system), which other programs on the machine do not add to.
struct Ran {
    out: String,
    wall: Duration,
    cpu: Duration,
}

/// Runs `sh -c "asm hook <state> <stdin-file"` with a pseudo-terminal of its own as the terminal, so the hook finds it
/// one step up and never writes to the terminal running the tests. The hook sees only PATH, HOME and XDG_STATE_HOME
/// from `env`, plus `vars`. Asserts it exited 0.
fn hook_with(env: &Env, state: &str, stdin: &[u8], vars: &[(&str, &str)]) -> Ran {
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
    #[allow(clippy::zombie_processes, reason = "wait4 below reaps it, for its resource usage")]
    let child = sh.spawn().unwrap();
    let (mut status, mut usage) = (0, unsafe { std::mem::zeroed::<libc::rusage>() });
    // SAFETY: wait4 fills the status and usage it is given. Its usage includes the children the shell waited for.
    assert_eq!(unsafe { libc::wait4(child.id() as i32, &mut status, 0, &mut usage) }, child.id() as i32);
    let wall = started.elapsed();
    assert!(libc::WIFEXITED(status) && libc::WEXITSTATUS(status) == 0, "status {status}");
    let time = |t: libc::timeval| Duration::from_secs(t.tv_sec as u64) + Duration::from_micros(t.tv_usec as u64);
    drop((sh, slave));
    Ran { out: reader.join().unwrap(), wall, cpu: time(usage.ru_utime) + time(usage.ru_stime) }
}

/// How much longer, in the middle run, each hook took than the control run beside it: a wait costs no CPU, so only
/// this shows it, and the machine's load falls on both runs alike.
fn waited(runs: &[(Ran, Ran)]) -> Duration {
    let mut d: Vec<_> = runs.iter().map(|(r, control)| r.wall.saturating_sub(control.wall)).collect();
    d.sort();
    d[d.len() / 2]
}

#[test]
fn reports_the_state_to_the_terminal() {
    for (state, expected) in [
        ("working", "\x1b]7501;state=working:app=agent\x1b\\"),
        ("blocked", "\x1b]7501;state=blocked:kind=permission:app=agent\x1b\\"),
        ("nonsense", ""),
    ] {
        assert_eq!(hook(state).out, expected, "{state}");
    }
}

#[test]
fn starts_in_under_20_ms() {
    let runs: Vec<_> = (0..20).map(|_| hook("idle")).collect();
    let best = runs.iter().map(|r| r.cpu).min().unwrap();
    eprintln!("hook best of 20, with its shell: {best:?} CPU, {:?} wall", runs.iter().map(|r| r.wall).min().unwrap());
    assert!(best < Duration::from_millis(20), "{best:?}");
}

const T3: [(&str, &str); 1] = [("ASM_TERMINAL_ID", "t3")];
const IDLE: &str = "\x1b]7501;state=idle:app=agent\x1b\\";
const STOP: &[u8] = br#"{"session_id":"s1","hook_event_name":"Stop","last_assistant_message":"Done."}"#;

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
    assert_eq!(hook_with(&env, "idle", STOP, &T3).out, IDLE);
    let s = signal(&next_line(&l, Duration::from_secs(2)).expect("a connection"));
    assert_eq!((s["terminal"].as_str(), s["event"]["type"].as_str()), (Some("t3"), Some("stop")), "{s}");
}

#[test]
fn event_writes_no_state_and_still_sends() {
    let env = isolated();
    let l = listen(&env);
    let notification = br#"{"hook_event_name":"Notification","notification_type":"idle_prompt","message":"waiting"}"#;
    assert_eq!(hook_with(&env, "event", notification, &T3).out, "");
    let s = signal(&next_line(&l, Duration::from_secs(2)).expect("a connection"));
    assert_eq!(s["event"]["type"], "notification", "{s}");
}

#[test]
fn no_terminal_id_sends_nothing() {
    let env = isolated();
    let l = listen(&env);
    assert_eq!(hook_with(&env, "idle", STOP, &[]).out, IDLE);
    assert_eq!(next_line(&l, Duration::from_millis(200)), None);
}

#[test]
fn no_brain_still_reports_state_fast() {
    let (env, control) = (isolated(), isolated());
    let dir = env.root.join("state/assieme");
    std::fs::create_dir_all(&dir).unwrap();
    for stale in [false, true] {
        if stale {
            std::fs::write(dir.join("brain.sock"), b"").unwrap();
        }
        let runs: Vec<_> =
            (0..20).map(|_| (hook_with(&env, "idle", STOP, &T3), hook_with(&control, "idle", STOP, &[]))).collect();
        let wrong: Vec<_> = runs.iter().filter(|(r, _)| r.out != IDLE).map(|(r, _)| (&r.out, r.wall)).collect();
        assert!(wrong.is_empty(), "stale file: {stale}, runs that wrote something else: {wrong:?}");
        let best = runs.iter().map(|(r, _)| r.cpu).min().unwrap();
        assert!(best < Duration::from_millis(20), "stale file: {stale}, {best:?}");
        // a wait on the stale file costs no CPU: it shows only against a control run that sends nothing
        assert!(waited(&runs) < Duration::from_millis(10), "stale file: {stale}, {:?}", waited(&runs));
    }
}

#[test]
fn a_stalled_brain_never_holds_the_hook() {
    let (env, no_brain) = (isolated(), isolated());
    let l = listen(&env);
    l.set_nonblocking(false).unwrap();
    // accepts every connection and keeps it open, never reading
    std::thread::spawn(move || l.incoming().map_while(Result::ok).collect::<Vec<_>>());
    let done =
        br#"{"hook_event_name":"PostToolUse","tool_name":"shell","tool_input":{"command":"ls"},"tool_response":"ok"}"#;
    // the first shell a test process starts on a pseudo-terminal takes about half a second, with or without a brain
    // (starts_in_under_20_ms sees it too): run once untimed
    assert_eq!(hook_with(&env, "idle", done, &T3).out, IDLE);
    // each run beside a control with no brain at all, so the machine's load falls on both alike
    let runs: Vec<_> =
        (0..50).map(|_| (hook_with(&env, "idle", done, &T3), hook_with(&no_brain, "idle", done, &T3))).collect();
    let wrong: Vec<_> = runs.iter().filter(|(r, _)| r.out != IDLE).map(|(r, _)| (&r.out, r.wall)).collect();
    assert!(wrong.is_empty(), "runs that wrote something else: {wrong:?}");
    let slowest = runs.iter().map(|(r, _)| r.cpu).max().unwrap();
    let waited = waited(&runs);
    eprintln!("hook slowest of 50 with a stalled brain, with its shell: {slowest:?} CPU; waited {waited:?} more");
    assert!(slowest < Duration::from_millis(20), "{slowest:?}");
    // a hold shows here as the time it holds; half the budget leaves room for the noise a busy machine adds
    assert!(waited < Duration::from_millis(10), "{waited:?}");
}

#[test]
fn a_megabyte_payload_stays_in_budget() {
    let env = isolated();
    let l = listen(&env);
    let big = serde_json::json!({"hook_event_name": "PostToolUse", "tool_name": "shell",
        "tool_input": {"command": "cat big"}, "tool_response": "x".repeat(1 << 20)})
    .to_string();
    let (control, mut runs) = (isolated(), vec![]);
    for _ in 0..20 {
        let r = hook_with(&env, "idle", big.as_bytes(), &T3);
        assert_eq!(r.out, IDLE);
        runs.push((r, hook_with(&control, "idle", STOP, &[])));
        let line = next_line(&l, Duration::from_secs(2)).expect("a connection");
        assert!(line.trim_end().len() <= HOOK_PAYLOAD_MAX, "{}", line.len());
        assert_eq!(signal(&line)["event"]["type"], "tool_done");
    }
    let best = runs.iter().map(|(r, _)| r.cpu).min().unwrap();
    assert!(best < Duration::from_millis(20), "{best:?}");
    // sending a megabyte must not wait on the brain: against a run that sends nothing
    assert!(waited(&runs) < Duration::from_millis(10), "{:?}", waited(&runs));
}

#[test]
fn garbage_stdin_exits_zero() {
    let env = isolated();
    let l = listen(&env);
    for stdin in [b"not json".to_vec(), vec![0xFF; 64 * 1024]] {
        assert_eq!(hook_with(&env, "idle", &stdin, &T3).out, IDLE);
        assert_eq!(next_line(&l, Duration::from_millis(200)), None);
    }
}

// --- the gate: `asm hook gate <kind>` before each tool call -----------------------------------------------------

const PRE: &[u8] = br#"{"session_id":"s1","hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":"cargo test","description":"Run the tests"}}"#;

/// Runs `asm hook gate claude` with `stdin`; returns its stdout and how long it took from spawn to exit; asserts exit 0.
fn gate(env: &Env, stdin: &[u8]) -> (String, Duration) {
    use std::io::Write;
    let mut cmd = env.cmd();
    cmd.args(["hook", "gate", "claude"]).env("ASM_TERMINAL_ID", "t3");
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let started = Instant::now();
    let mut child = cmd.spawn().unwrap();
    child.stdin.take().unwrap().write_all(stdin).unwrap();
    let out = child.wait_with_output().unwrap();
    let took = started.elapsed();
    assert!(out.status.success(), "{out:?}");
    assert!(out.stderr.is_empty(), "{}", String::from_utf8_lossy(&out.stderr));
    (String::from_utf8(out.stdout).unwrap(), took)
}

/// Codex's own rules miss a program inside a script with a redirection, a variable or a loop (0.179.0).
#[test]
fn the_codex_gate_refuses_a_blocked_program_in_a_script_without_the_brain() {
    use std::io::Write;
    let env = isolated();
    let folder = env.root.join("copy");
    std::fs::create_dir_all(folder.join(".codex/rules")).unwrap();
    let rule =
        "prefix_rule(pattern=[\"npm\", \"install\"], decision=\"forbidden\", justification=\"Install packages\")\n";
    std::fs::write(folder.join(".codex/rules/assieme.rules"), rule).unwrap();
    let run = |tool: &str, command: &str| {
        // `cwd` is where the command runs; the hook itself runs in the agent's folder
        let payload = serde_json::json!({"session_id": "s1", "hook_event_name": "PreToolUse", "tool_name": tool,
            "cwd": "/tmp", "tool_input": {"command": command}});
        let mut cmd = env.cmd();
        cmd.args(["hook", "gate", "codex"]).current_dir(&folder);
        let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        child.stdin.take().unwrap().write_all(payload.to_string().as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "{out:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    let refused: serde_json::Value = serde_json::from_str(&run("Bash", "npm install x > out.txt 2>&1")).unwrap();
    assert_eq!(refused["hookSpecificOutput"]["permissionDecision"], "deny");
    let why = refused["hookSpecificOutput"]["permissionDecisionReason"].as_str().unwrap();
    assert!(why.contains("npm install") && why.contains("Install packages"), "{why}");
    assert_eq!(run("Bash", "npm test > out.txt 2>&1"), "");
    let patch = "*** Begin Patch\n*** Update File: README.md\n@@\n npm install x\n+more\n*** End Patch";
    assert_eq!(run("apply_patch", patch), "", "text in a file is no command");
}

/// A stand-in brain that answers each `gate.ask` with `reply` (None: never replies, keeping the connection) and keeps
/// every line it is sent.
fn brain(env: &Env, reply: Option<String>) -> std::sync::Arc<std::sync::Mutex<Vec<String>>> {
    let l = listen(env);
    l.set_nonblocking(false).unwrap();
    let seen = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
    let kept = seen.clone();
    std::thread::spawn(move || {
        let mut held = vec![];
        for s in l.incoming().map_while(Result::ok) {
            let mut r = BufReader::new(s);
            let mut line = String::new();
            let _ = r.read_line(&mut line);
            kept.lock().unwrap().push(line.clone());
            match &reply {
                Some(reply) if line.contains("\"gate.ask\"") => {
                    let _ = std::io::Write::write_all(r.get_mut(), format!("{reply}\n").as_bytes());
                }
                _ => held.push(r),
            }
        }
    });
    seen
}

/// How long a bare `asm --version` takes right now: the start every gate run pays, however busy the machine is.
fn bare_start(env: &Env) -> Duration {
    let started = Instant::now();
    assert!(env.cmd().arg("--version").stdout(Stdio::null()).status().unwrap().success());
    started.elapsed()
}

fn result(output: serde_json::Value) -> String {
    serde_json::json!({"jsonrpc": "2.0", "id": 1, "result": {"output": output, "event": "hint", "id": "h1"}})
        .to_string()
}

#[test]
fn a_silent_brain_allows_within_the_timeout() {
    let env = isolated();
    let seen = brain(&env, None);
    let start = bare_start(&env);
    let (out, took) = gate(&env, PRE);
    assert_eq!(out, "");
    assert!(took.saturating_sub(start) < GATE_TIMEOUT + Duration::from_millis(100), "{took:?}, start {start:?}");
    let key = assieme_brain::ladder::nudge::command_key("cargo test");
    assert!(seen.lock().unwrap()[0].contains(&format!("\"command\":\"{key}\"")), "{:?}", seen.lock().unwrap());
}

#[test]
fn a_socket_that_never_accepts_allows_within_the_timeout() {
    let env = isolated();
    let _l = listen(&env); // bound, never accepted
    let start = bare_start(&env);
    let (out, took) = gate(&env, PRE);
    assert_eq!(out, "");
    assert!(took.saturating_sub(start) < GATE_TIMEOUT + Duration::from_millis(100), "{took:?}, start {start:?}");
}

#[test]
fn no_socket_allows() {
    let env = isolated();
    let start = bare_start(&env);
    let (out, took) = gate(&env, PRE);
    assert_eq!(out, "");
    // never waits out GATE_TIMEOUT for a brain that is not there
    assert!(took.saturating_sub(start) < GATE_TIMEOUT / 2, "{took:?}, start {start:?}");
}

#[test]
fn a_damaged_reply_allows() {
    for reply in ["not json", r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32601,"message":"no method"}}"#, "{}"] {
        let env = isolated();
        let _seen = brain(&env, Some(reply.into()));
        assert_eq!(gate(&env, PRE).0, "", "{reply}");
    }
}

#[test]
fn gate_output_is_one_of_three_shapes() {
    let pre = |extra: serde_json::Value| {
        let mut h = serde_json::json!({"hookEventName": "PreToolUse"});
        h.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        serde_json::json!({"hookSpecificOutput": h})
    };
    for refused in [
        pre(serde_json::json!({"permissionDecision": "allow"})),
        pre(serde_json::json!({"permissionDecision": "ask", "permissionDecisionReason": "why"})),
        pre(serde_json::json!({"permissionDecision": "deny", "permissionDecisionReason": "  "})),
        pre(serde_json::json!({"permissionDecision": "deny"})),
        pre(serde_json::json!({"additionalContext": "x", "permissionDecision": "allow", "updatedInput": {}})),
        serde_json::json!({"continue": false}),
    ] {
        let env = isolated();
        let _seen = brain(&env, Some(result(refused.clone())));
        assert_eq!(gate(&env, PRE).0, "", "{refused}");
    }
    for printed in [
        pre(serde_json::json!({"permissionDecision": "deny", "permissionDecisionReason": "Assieme blocked it."})),
        pre(serde_json::json!({"additionalContext": "Assieme: try another way."})),
    ] {
        let env = isolated();
        let _seen = brain(&env, Some(result(printed.clone())));
        // a machine too loaded to answer within GATE_TIMEOUT prints nothing by design: up to three tries
        let out = (0..3).map(|_| gate(&env, PRE).0).find(|o| !o.is_empty()).unwrap_or_default();
        let out: serde_json::Value = serde_json::from_str(out.trim()).unwrap();
        assert_eq!(out, printed);
    }
}

#[test]
fn the_reply_is_read_from_result_output() {
    let env = isolated();
    let hint = serde_json::json!({"hookSpecificOutput": {"hookEventName": "PreToolUse", "additionalContext": "Assieme: hello."}});
    let seen = brain(&env, Some(result(hint.clone())));
    let out = (0..3).map(|_| gate(&env, PRE).0).find(|o| !o.is_empty()).unwrap_or_default(); // as above
    let out: serde_json::Value = serde_json::from_str(out.trim()).unwrap();
    assert_eq!(out, hint);
    let at = Instant::now();
    let delivered = || seen.lock().unwrap().iter().find(|l| l.contains("gate.delivered")).cloned();
    while delivered().is_none() && at.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(Duration::from_millis(5));
    }
    let delivered: serde_json::Value = serde_json::from_str(&delivered().expect("gate.delivered")).unwrap();
    assert_eq!(
        (&delivered["method"], &delivered["params"]["id"]),
        (&serde_json::json!("gate.delivered"), &serde_json::json!("h1"))
    );
}
