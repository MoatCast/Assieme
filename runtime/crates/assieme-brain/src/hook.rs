//! Status hook for Claude Code and Codex: `asm hook <idle|working|blocked|event>`, and the gate, `asm hook gate
//! <claude|codex>`, which runs before each tool call (see [`gate`]). `asm hook usage` is Claude Code's status line
//! command (see [`usage`]).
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

/// `asm hook usage [--then <command>]`, Claude Code's status line command: hands the plan's two windows, and only those,
/// to the brain, then runs the person's own status line with the same input. Returns what that printed.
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
    if !windows.is_empty() {
        let call = serde_json::json!({"jsonrpc": "2.0", "method": "signals.add", "params": {"usage": windows}});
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
        return gate(args.get(1).map_or("claude", String::as_str));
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
    if let Some(state) = args.first().filter(|s| STATES.contains(&s.as_str())) {
        report(unsafe { libc::getppid() }, state);
    }
    signal(&stdin);
    0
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

/// `asm hook gate <kind>`, on `PreToolUse`: asks the brain (`gate.ask`) whether to hand the agent a hint, refuse the
/// call, or say nothing, and prints that. A watchdog exits 0 with no output at [`GATE_TIMEOUT`], so no socket, a
/// silent or damaged brain, or a panic always lets the call run. It never prints `allow` or `ask`.
fn gate(kind: &str) -> i32 {
    let deadline = std::time::Instant::now() + GATE_TIMEOUT;
    std::panic::set_hook(Box::new(|_| {})); // a panic is a silent exit 0 below, never text on the agent's screen
    // Codex's own rules first, before the watchdog: a busy Mac must not let a blocked program through
    let mut stdin = None;
    if kind == "codex" {
        let read = read_stdin();
        if std::panic::catch_unwind(|| refuse(&read)).ok().flatten().is_some() {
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

/// Refuses a Codex command that runs a program its rules file forbids; None when it may run. The payload's `cwd` is
/// where the command runs; this process runs in the agent's own folder, where the rules file is.
fn refuse(stdin: &[u8]) -> Option<()> {
    let payload: serde_json::Value = serde_json::from_slice(stdin).ok()?;
    if payload["tool_name"] != "Bash" {
        return None; // an `apply_patch` has a `command` too: the patch
    }
    let why = crate::permissions::codex_refusal(&std::env::current_dir().ok()?, &command(&payload)?)?;
    signal(stdin);
    writeln!(std::io::stdout(), "{}", crate::gate::deny_output(&why)).ok()
}

fn ask(kind: &str, stdin: Vec<u8>, deadline: std::time::Instant) -> Option<()> {
    if kind == "codex" {
        signal(&stdin); // Codex's PreToolUse was `asm hook event`: its ToolStart signal still goes to the brain
    }
    let terminal = std::env::var("ASM_TERMINAL_ID").ok().filter(|t| !t.is_empty())?;
    let payload: serde_json::Value = serde_json::from_slice(&stdin).ok()?;
    let params = ask_params(kind, &terminal, &payload);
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
    if !claim(&RACE, PRINTING) {
        return None; // the watchdog is exiting
    } // held through the confirmation: the watchdog waits
    let printed = std::io::stdout().lock().write_all(&out).and_then(|()| std::io::stdout().flush()).is_ok();
    if printed && output["hookSpecificOutput"].get("additionalContext").is_some() {
        confirm_delivered(&socket, &result["id"]); // fire and forget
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
    fn a_subagents_call_carries_its_agent_id_to_the_gate() {
        let sub = serde_json::json!({"session_id": "parent", "agent_id": "a7", "agent_type": "Explore",
            "tool_name": "Bash", "tool_input": {"command": "ls"}});
        let p = ask_params("claude", "t3", &sub);
        assert_eq!((&p["session"], &p["agent_id"]), (&serde_json::json!("parent"), &serde_json::json!("a7")));
        let main = serde_json::json!({"session_id": "parent", "tool_name": "Bash", "tool_input": {"command": "ls"}});
        assert_eq!(ask_params("claude", "t3", &main)["agent_id"], "");
    }
}
