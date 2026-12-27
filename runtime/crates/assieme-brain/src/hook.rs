//! Status hook for Claude Code and Codex: `asm hook <idle|working|blocked|event>`, and the gate, `asm hook gate
//! <claude|codex>`, which runs before each tool call (see [`gate`]). `asm hook usage` is Claude Code's status line
//! command (see [`usage`]). `asm hook lines` prints the agent's team practices, which Claude Code adds to a conversation
//! it has just summed up.
//!
//! Writes an OSC 7501 status report to the agent's own terminal, which the core reads as the agent's status (`event`
//! writes none). Hooks run without a terminal of their own, so the agent's is found by walking up the process tree.
//! Then it hands the hook's event to the brain as a signal (`signals::Signal`) over `brain.sock`, when it runs in an
//! Assieme terminal: one line, given up after `HOOK_SEND_TIMEOUT`, its reply never read. A missing, stale or stalled
//! brain only loses that signal.
//! A hook must never break the agent: every failure is ignored and the exit code is always 0. It must also start fast,
//! so nothing here is async and no program is run, but for the person's own status line.
use crate::signals::{GATE_TIMEOUT, HOOK_PAYLOAD_MAX, HOOK_SEND_TIMEOUT, Signal};
use std::io::{BufRead, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;

const STATES: [&str; 3] = ["idle", "working", "blocked"];

fn osc(state: &str) -> Vec<u8> {
    let kind = if state == "blocked" { ":kind=permission" } else { "" };
    format!("\x1b]7501;state={state}{kind}:app=agent\x1b\\").into_bytes()
}

/// (the terminal's device path if it has one, the parent) of a process.
#[cfg(target_os = "macos")]
fn tty_and_parent(pid: i32) -> Option<(Option<String>, i32)> {
    unsafe extern "C" {
        fn devname(dev: libc::dev_t, kind: libc::mode_t) -> *const libc::c_char;
    }
    // SAFETY: proc_pidinfo fills the struct it is given; devname returns a static string or null.
    unsafe {
        let mut info: libc::proc_bsdinfo = std::mem::zeroed();
        let size = std::mem::size_of_val(&info) as libc::c_int;
        if libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size) != size {
            return None;
        }
        let name = (info.e_tdev != u32::MAX).then(|| devname(info.e_tdev as libc::dev_t, libc::S_IFCHR));
        let tty =
            name.filter(|n| !n.is_null()).map(|n| format!("/dev/{}", std::ffi::CStr::from_ptr(n).to_string_lossy()));
        Some((tty, info.pbi_ppid as i32))
    }
}

#[cfg(not(target_os = "macos"))]
fn tty_and_parent(pid: i32) -> Option<(Option<String>, i32)> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // after the command, which may hold spaces and parentheses: state, ppid, pgrp, session, tty_nr
    let mut fields = stat.get(stat.rfind(')')? + 1..)?.split_whitespace().skip(1);
    let ppid = fields.next()?.parse().ok()?;
    let tty_nr: u32 = fields.nth(2)?.parse().ok()?;
    // only a pseudo-terminal (major 136), which is what an agent in a terminal window has
    let tty = (tty_nr >> 8 & 0xfff == 136).then(|| format!("/dev/pts/{}", tty_nr & 0xff | tty_nr >> 12 & 0xfff00));
    Some((tty, ppid))
}

/// The terminal `pid` runs in: its own, else its nearest parent's.
pub(crate) fn find_tty(mut pid: i32) -> Option<String> {
    while pid > 1 {
        let (tty, parent) = tty_and_parent(pid)?;
        if tty.is_some() {
            return tty;
        }
        pid = parent;
    }
    None
}

/// The first process of the terminal `pid` runs in: every command of its agent runs below it.
fn terminal_root(mut pid: i32) -> Option<i32> {
    let mut found: Option<(String, i32)> = None;
    while pid > 1 {
        let Some((tty, parent)) = tty_and_parent(pid) else { break };
        match (tty, &found) {
            (Some(t), None) => found = Some((t, pid)),
            (Some(t), Some((first, _))) if t == *first => found = Some((t, pid)),
            (None, None) => {}
            _ => break,
        }
        pid = parent;
    }
    found.map(|f| f.1)
}

/// Writes `line` to the brain's socket within `HOOK_SEND_TIMEOUT` per write, never reading a reply. False on any error.
pub fn send(line: &[u8], socket: &Path) -> bool {
    send_within(line, socket, HOOK_SEND_TIMEOUT)
}

fn send_within(line: &[u8], socket: &Path, timeout: std::time::Duration) -> bool {
    let Ok(mut stream) = UnixStream::connect(socket) else { return false };
    stream.set_write_timeout(Some(timeout)).is_ok() && stream.write_all(line).is_ok()
}

/// The `gate.delivered` write's own budget: the hint is already printed, so a busy brain gets longer than a signal.
const CONFIRM_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(100);

/// How many tokens this session holds before Claude Code compacts it. The status line gives no such number (400K on most
/// 1M models, or the person's own setting), only how much of it is used; before the first answer, the model's window.
pub fn memory_size(input: &serde_json::Value) -> Option<i64> {
    let w = &input["context_window"];
    let window = w["context_window_size"].as_i64()?;
    let tokens = w["total_input_tokens"].as_f64().unwrap_or(0.0);
    let used = w["used_percentage"].as_f64().filter(|used| *used > 0.0 && tokens > 0.0);
    Some(used.map_or(window, |used| ((tokens * 100.0 / used).round() as i64).min(window)))
}

/// `asm hook usage [--then <command>]`, Claude Code's status line command: hands the plan's two windows and the
/// session's memory size, and only those, to the brain, then runs the person's own status line with the same input. Returns what that printed.
pub fn usage(stdin: &[u8], then: Option<&str>, socket: &Path) -> Vec<u8> {
    let input: serde_json::Value = serde_json::from_slice(stdin).unwrap_or_default();
    let mut windows = serde_json::Map::new();
    for name in ["five_hour", "seven_day"] {
        let w = &input["rate_limits"][name];
        if w["used_percentage"].is_number() && w["resets_at"].is_number() {
            let numbers = serde_json::json!({"used_percentage": w["used_percentage"], "resets_at": w["resets_at"]});
            windows.insert(name.into(), numbers);
        }
    }
    let memory = input["session_id"].as_str().zip(memory_size(&input));
    if memory.is_some() || !windows.is_empty() {
        let mut params = serde_json::json!({"usage": windows});
        if let Some((session, size)) = memory {
            params["memory"] = serde_json::json!({"session": session, "size": size});
        }
        let call = serde_json::json!({"jsonrpc": "2.0", "method": "signals.add", "params": params});
        send(format!("{call}\n").as_bytes(), socket);
    }
    let Some(command) = then else { return vec![] };
    let mut sh = std::process::Command::new("/bin/sh");
    sh.arg("-c").arg(command).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped());
    let Ok(mut child) = sh.spawn() else { return vec![] };
    std::thread::scope(|s| {
        if let Some(mut pipe) = child.stdin.take() {
            s.spawn(move || pipe.write_all(stdin)); // beside the read, so neither side waits for the other
        }
        child.wait_with_output().map(|o| o.stdout).unwrap_or_default()
    })
}

pub fn main(args: &[String]) -> i32 {
    if args.first().map(String::as_str) == Some("gate") {
        return gate(args.get(1).map_or("claude", String::as_str), args.get(2).is_some_and(|a| a == "no-push"));
    }
    // all of it, so the agent never sees a broken pipe
    let mut stdin = Vec::new();
    let _ = std::io::stdin().lock().read_to_end(&mut stdin);
    if args.first().map(String::as_str) == Some("usage") {
        let then = args.get(1).filter(|a| *a == "--then").and_then(|_| args.get(2));
        let out = usage(&stdin, then.map(String::as_str), &crate::quiet::state_dir().join("brain.sock"));
        let _ = std::io::stdout().lock().write_all(&out);
        return 0;
    }
    if args.first().map(String::as_str) == Some("lines") {
        let _ = std::io::stdout().lock().write_all(crate::mcpserver::own_lines().as_bytes());
        return 0;
    }
    // a session also "starts" when it has made room, often in the middle of a turn
    if let Some(state) = args.first().filter(|s| STATES.contains(&s.as_str()) && !made_room(&stdin)) {
        report(unsafe { libc::getppid() }, state);
    }
    signal(&stdin);
    0
}

fn made_room(stdin: &[u8]) -> bool {
    let event: serde_json::Value = serde_json::from_slice(stdin).unwrap_or_default();
    event["hook_event_name"] == "SessionStart" && event["source"] == "compact"
}

/// Reports `state` in the terminal `pid` runs in.
pub(crate) fn report(pid: i32, state: &str) {
    if let Some(tty) = find_tty(pid)
        && let Ok(mut f) = std::fs::OpenOptions::new().write(true).open(tty)
    {
        let _ = f.write_all(&osc(state));
    }
}

/// Hands the hook's event to the brain as a signal, when it runs in an Assieme terminal.
fn signal(stdin: &[u8]) {
    let terminal = std::env::var("ASM_TERMINAL_ID").ok().filter(|t| !t.is_empty());
    let at_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    // shortcut: containers send no signals (no brain.sock inside), upgrade by adding signals.add to bridge.rs METHODS and sending over ASSIEME_BRIDGE when a ladder step needs them
    if let Some(signal) = terminal.and_then(|t| Signal::from_hook(stdin, &t, at_ms))
        && let Ok(mut line) =
            serde_json::to_vec(&serde_json::json!({"jsonrpc": "2.0", "method": "signals.add", "params": signal}))
        && line.len() <= HOOK_PAYLOAD_MAX
    {
        line.push(b'\n');
        send(&line, &crate::quiet::state_dir().join("brain.sock"));
    }
}

/// The command of a `PreToolUse` payload's tool call, as the key a deny matches (`ladder::nudge::command_key`).
pub fn gate_command(payload: &serde_json::Value) -> Option<String> {
    command(payload).map(|c| crate::ladder::nudge::command_key(&c))
}

/// The command itself; None for a tool with no command. Claude Code sends `{command, description}`, Codex `{command}`
/// (a string, or argv as a list).
fn command(payload: &serde_json::Value) -> Option<String> {
    let input = payload.get("tool_input")?;
    let mut p = serde_json::Map::new();
    p.insert("input".into(), input.clone());
    crate::adapters::codex_command(&p).ok().filter(|c| !c.trim().is_empty())
}

/// Who owns the hook's way out: still running, printing (the watchdog then waits), or the watchdog exiting.
static RACE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(RUNNING);
const RUNNING: u8 = 0;
const PRINTING: u8 = 1;
const EXITING: u8 = 2;

/// Claims the hook's one way out for `side` (PRINTING or EXITING): true for whichever claims it first, so the watchdog
/// never exits mid-print and a print never starts once the watchdog is exiting.
fn claim(race: &std::sync::atomic::AtomicU8, side: u8) -> bool {
    use std::sync::atomic::Ordering::SeqCst;
    race.compare_exchange(RUNNING, side, SeqCst, SeqCst).is_ok()
}

/// `asm hook gate <kind> [no-push]`, on `PreToolUse`: asks the brain (`gate.ask`) whether to hand the agent a hint, refuse the
/// call, or say nothing, and prints that. A watchdog exits 0 with no output at [`GATE_TIMEOUT`], so no socket, a
/// silent or damaged brain, or a panic always lets the call run. It never prints `allow` or `ask`.
fn gate(kind: &str, no_push: bool) -> i32 {
    let deadline = std::time::Instant::now() + GATE_TIMEOUT;
    std::panic::set_hook(Box::new(|_| {})); // a panic is a silent exit 0 below, never text on the agent's screen
    // the agent's own rules first, before the watchdog: a busy Mac must not let a blocked program through
    let mut stdin = None;
    if kind == "codex" || no_push {
        let read = read_stdin();
        if std::panic::catch_unwind(|| refuse(kind, &read)).ok().flatten().is_some() {
            return 0;
        }
        stdin = Some(read);
    }
    std::thread::spawn(move || {
        std::thread::sleep(GATE_TIMEOUT);
        if claim(&RACE, EXITING) {
            std::process::exit(0);
        }
    });
    let _ = std::panic::catch_unwind(|| ask(kind, stdin.unwrap_or_else(read_stdin), deadline));
    0
}

fn read_stdin() -> Vec<u8> {
    let mut stdin = Vec::new();
    let _ = std::io::stdin().lock().read_to_end(&mut stdin);
    stdin
}

/// Refuses a command that the agent's level blocks: for Codex, a program its rules file forbids; for either, when its
/// level blocks merging, also a change to commits outside its own copy; for Claude Code, a push or merge. None when it
/// may run. The payload's `cwd` is where the command runs; this process runs in the agent's own folder, where the rules
/// file is.
fn refuse(kind: &str, stdin: &[u8]) -> Option<()> {
    let payload: serde_json::Value = serde_json::from_slice(stdin).ok()?;
    if payload["tool_name"] != "Bash" {
        return None; // an `apply_patch` has a `command` too: the patch
    }
    let command = command(&payload)?;
    let own = std::env::current_dir().ok()?;
    let at = payload["cwd"].as_str().map_or_else(|| own.clone(), std::path::PathBuf::from);
    let history = || crate::permissions::history_refusal(&own, &at, &command);
    let why = if kind == "codex" {
        // its rules file says whether its level blocks pushing
        let no_push = || crate::permissions::codex_refusal(&own, "git push").is_some();
        let why = crate::permissions::codex_refusal(&own, &command).or_else(|| no_push().then(history).flatten())?;
        signal(stdin);
        why
    } else {
        crate::permissions::push_refusal(&command).or_else(history)?
    };
    writeln!(std::io::stdout(), "{}", crate::gate::deny_output(&why)).ok()
}

fn ask(kind: &str, stdin: Vec<u8>, deadline: std::time::Instant) -> Option<()> {
    if kind == "codex" {
        signal(&stdin); // Codex's PreToolUse was `asm hook event`: its ToolStart signal still goes to the brain
    }
    let terminal = std::env::var("ASM_TERMINAL_ID").ok().filter(|t| !t.is_empty())?;
    let payload: serde_json::Value = serde_json::from_slice(&stdin).ok()?;
    let job = job(&terminal, &payload);
    // a job may wait for minutes: the time limits of its own questions end this hook, no longer the watchdog
    if job.is_some() && !claim(&RACE, PRINTING) {
        return None;
    }
    let refused = answer(kind, &terminal, &payload, deadline) == Some(true);
    if let Some(job) = job.filter(|_| !refused) {
        // SAFETY: getppid takes nothing and can't fail.
        let alive = || unsafe { libc::getppid() } > 1;
        wait_for(&job, &crate::quiet::state_dir().join("brain.sock"), crate::queue::LONGEST_WAIT, &alive);
    }
    Some(())
}

/// Asks the gate and prints its answer; true when that refuses the call.
fn answer(kind: &str, terminal: &str, payload: &serde_json::Value, deadline: std::time::Instant) -> Option<bool> {
    let params = ask_params(kind, terminal, payload);
    let left = || deadline.checked_duration_since(std::time::Instant::now()).filter(|d| !d.is_zero());
    let socket = crate::quiet::state_dir().join("brain.sock");
    let call = |method: &str, params: serde_json::Value| -> Option<serde_json::Value> {
        let mut stream = UnixStream::connect(&socket).ok()?;
        stream.set_write_timeout(Some(left()?)).ok()?;
        let mut line =
            serde_json::to_vec(&serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}))
                .ok()?;
        line.push(b'\n');
        stream.write_all(&line).ok()?;
        stream.set_read_timeout(Some(left()?)).ok()?;
        let mut reply = Vec::new();
        std::io::BufReader::new(stream).read_until(b'\n', &mut reply).ok()?;
        serde_json::from_slice(&reply).ok()
    };
    let reply = call("gate.ask", params)?;
    let result = reply.get("result")?;
    let output = result.get("output").filter(|o| crate::gate::printable(o))?;
    let mut out = serde_json::to_vec(output).ok()?;
    out.push(b'\n');
    left()?; // past the deadline the watchdog may already be exiting: print nothing rather than half
    if !claim(&RACE, PRINTING) && RACE.load(std::sync::atomic::Ordering::SeqCst) != PRINTING {
        return None; // the watchdog is exiting
    } // held through the confirmation: the watchdog waits
    let printed = std::io::stdout().lock().write_all(&out).and_then(|()| std::io::stdout().flush()).is_ok();
    if printed && output["hookSpecificOutput"].get("additionalContext").is_some() {
        confirm_delivered(&socket, &result["id"]); // fire and forget
    }
    Some(output["hookSpecificOutput"]["permissionDecision"] == "deny")
}

/// What this call asks the queue when it is a full test run or a build (`queue.ask`); None for any other call.
fn job(terminal: &str, payload: &serde_json::Value) -> Option<serde_json::Value> {
    let command = command(payload).filter(|_| payload["tool_name"] == "Bash")?;
    let (what, label) = crate::queue::heavy(&command, payload["cwd"].as_str())?;
    let text = |k: &str| payload[k].as_str().unwrap_or("");
    // SAFETY: getppid takes nothing and can't fail.
    let root = terminal_root(unsafe { libc::getppid() })?;
    Some(serde_json::json!({"ticket": std::process::id(), "root": root, "terminal": terminal, "what": what,
        "session": text("session_id"), "call": text("tool_use_id"), "label": label,
        "part": crate::queue::part(&command)}))
}

/// How long the brain may take to answer one question about a turn: it reads the Mac's processes first.
const TURN_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);

/// Waits for the job's turn in the queue, so the agent waits inside its tool call. No brain, no answer, or `longest`
/// over, and the command starts.
fn wait_for(
    job: &serde_json::Value,
    socket: &Path,
    longest: std::time::Duration,
    alive: &dyn Fn() -> bool,
) -> Option<()> {
    let call = serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "queue.ask", "params": job});
    let start = std::time::Instant::now();
    while start.elapsed() < longest && alive() {
        let mut stream = UnixStream::connect(socket).ok()?;
        stream.set_write_timeout(Some(TURN_TIMEOUT)).ok()?;
        stream.set_read_timeout(Some(TURN_TIMEOUT)).ok()?;
        stream.write_all(format!("{call}\n").as_bytes()).ok()?;
        let mut reply = String::new();
        std::io::BufReader::new(stream).read_line(&mut reply).ok()?;
        let reply: serde_json::Value = serde_json::from_str(&reply).ok()?;
        if reply["result"]["wait"] != true {
            return None;
        }
        std::thread::sleep(crate::queue::ASKS_EVERY);
    }
    Some(())
}

/// The `gate.ask` params of a `PreToolUse` payload. Claude Code runs a subagent's hooks with its parent's
/// `session_id` and adds `agent_id`; the gate answers such a call with nothing.
fn ask_params(kind: &str, terminal: &str, payload: &serde_json::Value) -> serde_json::Value {
    let text = |k: &str| payload.get(k).and_then(serde_json::Value::as_str).unwrap_or("").to_string();
    serde_json::json!({"kind": kind, "terminal": terminal, "session": text("session_id"), "tool": text("tool_name"),
                       "command": gate_command(payload), "agent_id": text("agent_id")})
}

/// `gate.delivered` for the hint `id` just printed, on its own [`CONFIRM_TIMEOUT`], not what is left of the gate's
/// deadline: a hint printed near the deadline is still confirmed.
fn confirm_delivered(socket: &Path, id: &serde_json::Value) -> bool {
    let call = serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "gate.delivered", "params": {"id": id}});
    let Ok(mut line) = serde_json::to_vec(&call) else { return false };
    line.push(b'\n');
    send_within(&line, socket, CONFIRM_TIMEOUT)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::BufRead;

    #[test]
    fn making_room_is_not_the_end_of_a_turn() {
        let event = |source: &str| format!(r#"{{"hook_event_name":"SessionStart","source":"{source}"}}"#);
        assert!(made_room(event("compact").as_bytes()));
        assert!(!made_room(event("startup").as_bytes()) && !made_room(b"") && !made_room(br#"{"source":"compact"}"#));
    }

    #[test]
    fn only_one_of_printing_and_the_watchdog_exit_proceeds() {
        use std::sync::atomic::AtomicU8;
        let race = AtomicU8::new(RUNNING);
        assert!(claim(&race, EXITING), "the watchdog first");
        assert!(!claim(&race, PRINTING), "then nothing is printed");
        let race = AtomicU8::new(RUNNING);
        assert!(claim(&race, PRINTING), "printing first");
        assert!(!claim(&race, EXITING), "then the watchdog waits for it");
    }

    #[test]
    fn a_delivered_hint_is_confirmed_on_its_own_budget_after_the_gate_deadline() {
        let dir = std::env::temp_dir().join(format!("assieme-hook-confirm-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let socket = dir.join("brain.sock");
        let l = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        // the gate's own deadline has long passed: the confirmation does not read it
        assert!(confirm_delivered(&socket, &serde_json::json!("h1")));
        let mut line = String::new();
        std::io::BufReader::new(l.accept().unwrap().0).read_line(&mut line).unwrap();
        let v: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert_eq!(
            (&v["method"], &v["params"]["id"]),
            (&serde_json::json!("gate.delivered"), &serde_json::json!("h1"))
        );
    }

    #[test]
    fn a_full_test_run_waits_until_its_turn_and_starts_when_nobody_answers() {
        let dir = std::env::temp_dir().join(format!("assieme-hook-queue-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let socket = dir.join("brain.sock");
        let l = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        // the brain says "wait" twice, then lets it start
        let brain = std::thread::spawn(move || {
            for wait in [true, true, false] {
                let mut s = std::io::BufReader::new(l.accept().unwrap().0);
                let mut line = String::new();
                s.read_line(&mut line).unwrap();
                assert!(line.contains(r#""method":"queue.ask""#) && line.contains(r#""ticket":7"#), "{line}");
                writeln!(s.get_mut(), "{}", serde_json::json!({"id": 1, "result": {"wait": wait}})).unwrap();
            }
        });
        let (job, long) = (serde_json::json!({"ticket": 7}), std::time::Duration::from_secs(60));
        let start = std::time::Instant::now();
        assert_eq!(wait_for(&job, &socket, long, &|| true), None);
        brain.join().unwrap();
        assert!(start.elapsed() >= crate::queue::ASKS_EVERY * 2);
        let start = std::time::Instant::now();
        wait_for(&job, &socket, long, &|| true); // the brain has gone
        assert!(start.elapsed() < crate::queue::ASKS_EVERY);
    }

    #[test]
    fn only_a_shell_command_asks_for_a_turn() {
        let call = |tool: &str, command: &str| {
            job(
                "t3",
                &serde_json::json!({"session_id": "s", "tool_use_id": "c1", "cwd": "/", "tool_name": tool,
                "tool_input": {"command": command}}),
            )
        };
        assert!(call("apply_patch", "cargo test").is_none() && call("Bash", "ls").is_none());
        // run from a terminal, as an agent's hook is; a test run without one has no root to name
        if let Some(j) = call("Bash", "cargo test") {
            assert_eq!((&j["what"], &j["call"], &j["part"]), (&"test".into(), &"c1".into(), &"cargo test".into()));
        }
    }

    #[test]
    fn a_subagents_call_carries_its_agent_id_to_the_gate() {
        let sub = serde_json::json!({"session_id": "parent", "agent_id": "a7", "agent_type": "Explore",
            "tool_name": "Bash", "tool_input": {"command": "ls"}});
        let p = ask_params("claude", "t3", &sub);
        assert_eq!((&p["session"], &p["agent_id"]), (&serde_json::json!("parent"), &serde_json::json!("a7")));
        let main = serde_json::json!({"session_id": "parent", "tool_name": "Bash", "tool_input": {"command": "ls"}});
        assert_eq!(ask_params("claude", "t3", &main)["agent_id"], "");
    }
}
