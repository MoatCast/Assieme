// Changed by Assieme: renamed and adapted from herdr-core v0.1.19; see NOTICE.
//! Normal terminal ends spare detached programs; losing the holder still
//! cleans up its abandoned programs, including those ignoring hangup.

use crate::common;

use common::*;
use std::time::Duration;

/// A Python process that ignores hangup (and with `term`, terminate too),
/// writing its pid to `file`; with `own_session`, it leaves the terminal's
/// session first, like agents' tool shells. Python, not perl or sh: macOS
/// hides the environment of its own binaries, ours or not.
fn python(s: &Session, file: &str, own_session: bool, term: bool) -> String {
    let setsid = if own_session { "os.setsid(); " } else { "" };
    let ignore_term = if term { "signal.signal(signal.SIGTERM, signal.SIG_IGN); " } else { "" };
    format!(
        "python3 -c 'import os, signal, time; {setsid}signal.signal(signal.SIGHUP, signal.SIG_IGN); {ignore_term}open(\"{}\", \"w\").write(str(os.getpid())); time.sleep(300)'",
        s.root.join(file).display()
    )
}

fn stubborn(s: &Session, file: &str, own_session: bool) -> String {
    format!("{} &", python(s, file, own_session, true))
}

fn pid_in(s: &Session, file: &str) -> Option<i64> {
    std::fs::read_to_string(s.root.join(file)).ok()?.trim().parse().ok()
}

/// Alive and not a zombie.
fn running(pid: i64) -> bool {
    match std::fs::read_to_string(format!("/proc/{pid}/stat")) {
        Ok(stat) => !stat.rsplit(')').next().unwrap_or("").trim_start().starts_with('Z'),
        Err(_) => cfg!(target_os = "macos") && pid_alive(pid),
    }
}

fn started(s: &Session, files: &[&str]) -> Vec<i64> {
    wait_until("helpers started", || files.iter().all(|f| pid_in(s, f).is_some()));
    files.iter().map(|f| pid_in(s, f).unwrap()).collect()
}

fn gone(pids: &[i64]) {
    wait_until("every process it started ended", || !pids.iter().any(|p| running(*p)));
}

fn run(s: &Session, script: &str) -> String {
    s.json(&["run", "--bg", "sh", "-c", script])["address"].as_str().unwrap().to_string()
}

#[test]
fn kill_spares_programs_that_ignore_hangup() {
    let s = Session::new();
    let script = format!("{} {} sleep 300", stubborn(&s, "same", false), stubborn(&s, "detached", true));
    let t = run(&s, &script);
    let pids = started(&s, &["same", "detached"]);
    let survivors = Survivors(pids);
    s.json(&["kill", &t]);
    assert!(survivors.0.iter().all(|p| running(*p)), "a detached program was killed");
}

#[test]
fn kill_wakes_stopped_foreground_job_after_foreground_poll() {
    let mut s = Session::new();
    s.env.push(("ASM_FOREGROUND_MS".into(), "10".into()));
    let helper = s.root.join("stopped_fg_poll.py");
    let pid_file = s.root.join("stopped-fg-poll");
    // Mimic an interactive shell whose foreground job (in its own process group)
    // catches SIGHUP and stops before the shell exits after reclaiming the PTY.
    // Double-forking orphans the job's process group up front so the shell's
    // later exit does not trigger the kernel's orphaned-pgrp SIGHUP+SIGCONT,
    // and SIGSTOP stops the job deterministically before teardown runs.
    std::fs::write(
        &helper,
        r#"import os, signal, sys, time

pid_file = sys.argv[1]
r_fd, w_fd = os.pipe()
c_r, c_w = os.pipe()
mid = os.fork()
if mid == 0:
    os.close(r_fd)
    os.close(w_fd)
    child = os.fork()
    if child == 0:
        os.close(c_r)
        os.setpgid(0, 0)
        got_hup = []
        signal.signal(signal.SIGHUP, lambda *_: got_hup.append(1))
        os.write(c_w, str(os.getpid()).encode())
        os.close(c_w)
        while not got_hup:
            time.sleep(0.01)
        os.kill(os.getpid(), signal.SIGSTOP)
        os._exit(0)
    os.close(c_r)
    os.close(c_w)
    os._exit(0)
os.close(c_w)
os.waitpid(mid, 0)
child = int(os.read(c_r, 32).decode())
os.close(c_r)
signal.signal(signal.SIGTTOU, signal.SIG_IGN)
try:
    os.setpgid(child, child)
except OSError:
    pass
os.tcsetpgrp(0, child)
def on_hup(*_):
    try:
        os.tcsetpgrp(0, os.getpid())
    except OSError:
        pass
    time.sleep(0.1)
    os._exit(0)
signal.signal(signal.SIGHUP, on_hup)
with open(pid_file, "w") as f:
    f.write(str(child))
os.read(r_fd, 1)
"#,
    )
    .unwrap();
    let t = run(&s, &format!("exec python3 {helper:?} {pid_file:?}"));
    let pids = started(&s, &["stopped-fg-poll"]);
    let _cleanup = Survivors(pids.clone());
    s.json(&["kill", &t]);
    gone(&pids);
}

#[test]
fn kill_escalation_spares_former_foreground_job_ignoring_hangup() {
    let mut s = Session::new();
    s.env.push(("ASM_FOREGROUND_MS".into(), "60000".into()));
    let helper = s.root.join("turnover_fg.py");
    let pid_file = s.root.join("turnover-fg");
    std::fs::write(
        &helper,
        r#"import os, signal, sys, time

pid_file = sys.argv[1]
r_fd, w_fd = os.pipe()
child = os.fork()
if child == 0:
    os.close(w_fd)
    os.setpgid(0, 0)
    os.read(r_fd, 1)
    os.close(r_fd)
    signal.signal(signal.SIGHUP, signal.SIG_IGN)
    with open(pid_file, "w") as f:
        f.write(str(os.getpid()))
    time.sleep(300)
else:
    os.close(r_fd)
    signal.signal(signal.SIGTTOU, signal.SIG_IGN)
    try:
        os.setpgid(child, child)
    except OSError:
        pass
    os.tcsetpgrp(0, child)
    os.close(w_fd)
    def on_hup(*_):
        try:
            os.tcsetpgrp(0, os.getpid())
        except OSError:
            pass
        time.sleep(300)
    signal.signal(signal.SIGHUP, on_hup)
    os.waitpid(child, 0)
"#,
    )
    .unwrap();
    let t = run(&s, &format!("exec python3 {helper:?} {pid_file:?}"));
    let pids = started(&s, &["turnover-fg"]);
    let survivors = Survivors(pids);
    s.json(&["kill", &t]);
    assert!(survivors.0.iter().all(|p| running(*p)), "escalation killed a former foreground job that ignores hangup");
}

#[test]
fn detached_programs_survive_a_normal_exit() {
    let s = Session::new();
    let script = format!("{} {} sleep 0.3", stubborn(&s, "same", false), stubborn(&s, "detached", true));
    let t = run(&s, &script);
    let pids = started(&s, &["same", "detached"]);
    let survivors = Survivors(pids);
    wait_until("finished", || s.json(&["get", &t])["state"] == "finished");
    assert!(survivors.0.iter().all(|p| running(*p)), "a detached program was killed");
}

struct Survivors(Vec<i64>);

impl Drop for Survivors {
    fn drop(&mut self) {
        for &pid in &self.0 {
            unsafe { libc::kill(pid as i32, libc::SIGKILL) };
        }
        gone(&self.0);
    }
}

#[test]
fn the_next_start_does_not_sweep_after_a_normal_stop() {
    let s = Session::new();
    let script = format!("{} sleep 300", stubborn(&s, "detached", true));
    run(&s, &script);
    let survivors = Survivors(started(&s, &["detached"]));
    s.json(&["server", "stop"]);
    assert!(survivors.0.iter().all(|p| running(*p)), "stop killed a detached program");
    s.json(&["server", "status"]);
    s.json(&["server", "restart"]);
    assert!(survivors.0.iter().all(|p| running(*p)), "the next start killed a detached program");
}

/// An agent's restart: the commands it left running end with it, and another terminal's stay.
#[test]
fn a_kill_that_asks_for_it_ends_detached_programs_too() {
    let s = Session::new();
    let t = run(&s, &format!("{} sleep 300", stubborn(&s, "detached", true)));
    run(&s, &format!("{} sleep 300", stubborn(&s, "neighbour", true)));
    let pids = Survivors(started(&s, &["detached", "neighbour"]));
    let killed = s.connect().call(1, "terminal.kill", serde_json::json!({"terminal": t, "detached": true}));
    assert_eq!(killed["result"]["state"], "finished", "{killed}");
    assert!(!running(pids.0[0]), "its detached program is alive");
    assert!(running(pids.0[1]), "another terminal's program was ended");
}

/// "Stop agents and quit": Codex runs each command in a session of its own, so a normal stop spares it.
#[test]
fn a_stop_that_asks_for_it_ends_detached_programs_too() {
    let s = Session::new();
    // As Codex runs a command: macOS hides this one's environment, so only its parent, which ends first, gives it away.
    let codex = format!(
        "python3 -c 'import subprocess, time; p = subprocess.Popen([\"/bin/sleep\", \"300\"], start_new_session=True); \
         open(\"{}\", \"w\").write(str(p.pid)); time.sleep(300)'",
        s.root.join("command").display()
    );
    run(&s, &format!("{} exec {codex}", stubborn(&s, "detached", true)));
    let pids = started(&s, &["detached", "command"]);
    let left = Survivors(pids);
    let mut other = std::process::Command::new("sleep").arg("300").spawn().unwrap();
    let stopped = s.connect().call(1, "server.stop", serde_json::json!({"detached": true}));
    let spared = other.try_wait().unwrap().is_none();
    other.kill().unwrap();
    other.wait().unwrap();
    assert_eq!(stopped["result"]["stopped"], true, "{stopped}");
    assert!(!left.0.iter().any(|p| running(*p)), "stop returned with a detached program alive");
    assert!(spared, "a program from outside its terminals was ended");
}

#[test]
#[cfg(target_os = "linux")]
fn closing_detached_terminals_releases_the_holders_pty_masters() {
    let s = Session::new();
    let warm = run(&s, "true");
    wait_until("warm terminal ended", || s.json(&["get", &warm])["state"] == "finished");
    let holder = s.json(&["server", "status"])["holder"]["pid"].as_u64().unwrap();
    let masters = || {
        std::fs::read_dir(format!("/proc/{holder}/fd"))
            .unwrap()
            .flatten()
            .filter_map(|fd| std::fs::read_link(fd.path()).ok())
            .filter(|path| path.ends_with("ptmx"))
            .count()
    };
    wait_until("warm PTY released", || masters() == 0);
    eprintln!("holder {holder}: before closing detached terminals, {} PTY masters", masters());
    let mut survivors = Survivors(Vec::new());
    for i in 0..3 {
        let file = format!("detached-{i}");
        let t = run(&s, &format!("{} exec sleep 300", stubborn(&s, &file, true)));
        survivors.0.extend(started(&s, &[&file]));
        s.json(&["kill", &t]);
    }
    assert!(survivors.0.iter().all(|p| running(*p)), "a detached program was killed");
    wait_until("closed terminals released every PTY master", || masters() == 0);
    eprintln!("holder {holder}: after closing three detached terminals, {} PTY masters", masters());
}

#[test]
fn a_program_whose_holder_was_lost_before_it_reported_is_cleaned_up() {
    let s = Session::new();
    let t = run(&s, "sleep 300");
    s.json(&["server", "stop"]);
    // What a crash leaves: a holder had claimed the program but
    // never reported it started, and something it launched is still running.
    let path = s.root.join("state/assieme-core/test/terminals.json");
    let mut reg: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let token = format!("0-replacement-{}", std::process::id());
    let rec = reg["terminals"].as_object_mut().unwrap().values_mut().next().unwrap();
    rec["pid"] = serde_json::Value::Null;
    rec["state"] = "live".into();
    rec["reason"] = serde_json::Value::Null;
    rec["finished_ms"] = serde_json::Value::Null;
    rec["holder"] = "a-holder-that-is-gone".into();
    rec["scope"] = token.clone().into();
    std::fs::write(&path, serde_json::to_vec(&reg).unwrap()).unwrap();
    let launched = std::process::Command::new("sh")
        .args(["-c", &format!("{} &", python(&s, "left", false, false))])
        .env("ASM_SCOPE", &token)
        .status()
        .unwrap();
    assert!(launched.success());
    let left = started(&s, &["left"]);
    s.json(&["server", "status"]);
    gone(&left);
    let r = get(&s, &t);
    assert_eq!((r["state"].as_str(), r["reason"].as_str()), (Some("finished"), Some("stopped_by_restart")), "{r}");
}

#[test]
fn a_lost_holder_takes_its_programs_with_it() {
    let s = Session::new();
    let t = run(&s, &format!("{} exec {}", stubborn(&s, "detached", true), python(&s, "leader", false, false)));
    let pids = started(&s, &["leader", "detached"]);
    let holder = s.json(&["server", "status"])["holder"]["pid"].as_i64().unwrap();
    unsafe { libc::kill(holder as i32, libc::SIGKILL) };
    wait_until("holder lost", || s.json(&["get", &t])["reason"] == "holder_lost");
    gone(&pids);
}

#[test]
fn a_stop_right_after_a_lost_holder_still_ends_its_programs() {
    let s = Session::new();
    run(&s, &format!("{} exec {}", stubborn(&s, "detached", true), python(&s, "leader", false, true)));
    let pids = started(&s, &["leader", "detached"]);
    let holder = s.json(&["server", "status"])["holder"]["pid"].as_i64().unwrap();
    unsafe { libc::kill(holder as i32, libc::SIGKILL) };
    wait_until("holder lost", || s.json(&["server", "status"])["holders"].as_array().unwrap().is_empty());
    s.json(&["server", "stop"]);
    assert!(!pids.iter().any(|p| running(*p)), "stop returned with the lost holder's programs alive");
}

#[test]
fn a_holder_dying_during_stop_still_has_its_programs_ended_before_stop_returns() {
    let s = Session::new();
    run(&s, &format!("{} sleep 300", stubborn(&s, "detached", true)));
    let pids = started(&s, &["detached"]);
    let holder = s.json(&["server", "status"])["holder"]["pid"].as_i64().unwrap() as i32;
    unsafe { libc::kill(holder, libc::SIGSTOP) }; // frozen: stop gets past killing into its goodbye
    let stop = s.cmd().args(["server", "stop"]).spawn().unwrap();
    std::thread::sleep(Duration::from_secs(4));
    unsafe { libc::kill(holder, libc::SIGKILL) };
    let out = stop.wait_with_output().unwrap();
    assert!(out.status.success());
    assert!(!pids.iter().any(|p| running(*p)), "stop returned with the dead holder's programs alive");
}

#[test]
fn a_terminal_that_started_another_hc_session_does_not_take_it_down() {
    let s = Session::new();
    // Ending a terminal's own job must not take down the core that job started.
    let inner = format!("ASM_SESSION=inner {} events", s.bin.display());
    let t = run(&s, &format!("({inner}) & exec sleep 300"));
    let mut status = s.cmd();
    status.env("ASM_SESSION", "inner").args(["server", "status"]);
    wait_until("inner core", || status.output().unwrap().status.success());
    let inner_core =
        serde_json::from_slice::<serde_json::Value>(&status.output().unwrap().stdout).unwrap()["pid"].as_i64().unwrap();
    s.json(&["kill", &t]);
    std::thread::sleep(Duration::from_millis(1500));
    let alive = running(inner_core);
    let mut stop = s.cmd();
    stop.env("ASM_SESSION", "inner").args(["server", "stop"]);
    stop.output().unwrap();
    assert!(alive, "ending the terminal killed the other session's core");
}

#[test]
fn a_run_while_stopping_is_refused() {
    let s = Session::new();
    // Ends only on KILL, so the stop takes a moment.
    let t = run(&s, "trap '' HUP TERM; while :; do sleep 1; done");
    wait_until("running", || s.json(&["get", &t])["pid"].is_number());
    let stop = {
        let mut cmd = s.cmd();
        cmd.args(["server", "stop"]);
        std::thread::spawn(move || cmd.output().unwrap())
    };
    std::thread::sleep(Duration::from_millis(300));
    let (_, err) = s.err(&["run", "--bg", "sleep", "300"]);
    assert_eq!(err["error"]["kind"], "unavailable", "{err}");
    assert!(stop.join().unwrap().status.success());
}

#[test]
fn a_program_that_starts_after_its_run_gave_up_is_ended() {
    let mut s = Session::new();
    s.env.push(("ASM_SPAWN_MS".into(), "500".into()));
    s.json(&["run", "--bg", "true"]); // a holder now runs
    let holder = s.json(&["server", "status"])["holder"]["pid"].as_i64().unwrap();
    unsafe { libc::kill(holder as i32, libc::SIGSTOP) };
    let (_, err) =
        s.err(&["run", "--bg", "sh", "-c", &format!("echo $$ > {}; sleep 300", s.root.join("late").display())]);
    unsafe { libc::kill(holder as i32, libc::SIGCONT) };
    assert_eq!(err["error"]["kind"], "spawn_failed", "{err}");
    // It may die before it even writes its pid; either way it must not live on.
    std::thread::sleep(Duration::from_millis(1000));
    if let Some(pid) = pid_in(&s, "late") {
        gone(&[pid]);
    }
}

#[test]
fn a_viewer_of_a_run_that_gave_up_sees_its_stream_end() {
    use assieme_core::wire;
    let mut s = Session::new();
    s.env.push(("ASM_SPAWN_MS".into(), "1500".into()));
    assert_eq!(common::run(&s, &["true"]), "t1"); // a holder now runs
    let holder = s.json(&["server", "status"])["holder"]["pid"].as_i64().unwrap();
    unsafe { libc::kill(holder as i32, libc::SIGSTOP) };
    let started = {
        let mut cmd = s.cmd();
        cmd.args(["run", "--bg", "sleep", "300"]);
        std::thread::spawn(move || cmd.output().unwrap())
    };
    // Recorded while its holder doesn't answer: a viewer attaches meanwhile.
    let mut conn = common::framed::Framed::open(&s);
    let start = std::time::Instant::now();
    let channel = loop {
        let reply = conn.call("terminal.attach", serde_json::json!({"terminal": "t2", "cols": 80, "rows": 24}));
        if let Some(channel) = reply["result"]["channel"].as_u64() {
            break channel as u32;
        }
        assert!(start.elapsed() < Duration::from_secs(1), "{reply}");
        std::thread::sleep(Duration::from_millis(20));
    };
    let output = started.join().unwrap();
    unsafe { libc::kill(holder as i32, libc::SIGCONT) };
    assert!(String::from_utf8_lossy(&output.stderr).contains("spawn_failed"), "{output:?}");
    let ended = std::iter::from_fn(|| conn.stash.pop_front().or_else(|| conn.read(Duration::from_secs(5))))
        .any(|(ch, kind, _)| ch == channel && kind == wire::CLOSE);
    assert!(ended, "the viewer's stream must end with the run");
}
