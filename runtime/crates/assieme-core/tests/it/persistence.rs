// Changed by Assieme: renamed and adapted from herdr-core v0.1.22; see NOTICE.
//! Terminals are still saved and started when neither the disk nor the log can be written.

use crate::common;

use common::*;
use std::fs::{self, File};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

fn state(s: &Session) -> PathBuf {
    let state = s.root.join("state/assieme-core/test");
    fs::create_dir_all(&state).unwrap();
    state
}

fn fifo(path: &Path) {
    assert!(Command::new("mkfifo").arg(path).status().unwrap().success());
}

/// A log whose writes fail once the returned reader is dropped: macOS has no /dev/full.
fn log_to_break(s: &mut Session, name: &str) -> File {
    s.env.push(("SSH_CONNECTION".into(), "test-direct".into())); // the core opens its log itself, not launchd
    let log = state(s).join(name);
    fifo(&log);
    File::options().read(true).custom_flags(libc::O_NONBLOCK).open(log).unwrap()
}

fn saved(s: &Session) -> usize {
    let saved: serde_json::Value = serde_json::from_slice(&fs::read(state(s).join("terminals.json")).unwrap()).unwrap();
    saved["terminals"].as_object().unwrap().len()
}

#[test]
fn failed_registry_and_log_writes_do_not_stop_persistence() {
    let mut s = Session::new();
    let log = log_to_break(&mut s, "core.log");
    let before = run(&s, &["sleep", "600"]);
    drop(log);
    // Both the registry snapshot and its error line fail, without root or a full disk.
    let tmp = state(&s).join("terminals.tmp");
    fs::create_dir(&tmp).unwrap();
    let during = run(&s, &["sleep", "600"]);
    fs::remove_dir(&tmp).unwrap();
    let after = run(&s, &["sleep", "600"]);
    assert_eq!(saved(&s), 3);
    let terminals = [before, during, after];
    let pids: Vec<_> = terminals.iter().map(|id| get(&s, id)["pid"].clone()).collect();
    fs::remove_file(state(&s).join("core.log")).unwrap();
    s.json(&["server", "restart"]);
    for (id, pid) in terminals.iter().zip(pids) {
        assert_eq!(get(&s, id)["pid"], pid, "{id} survives restart");
    }
}

#[test]
fn a_failed_save_reaches_the_disk_without_another_command() {
    let s = Session::new();
    run(&s, &["sleep", "600"]);
    let tmp = state(&s).join("terminals.tmp");
    fs::create_dir(&tmp).unwrap();
    run(&s, &["sleep", "600"]);
    fs::remove_dir(&tmp).unwrap();
    wait_until("the failed save tried again", || saved(&s) == 2);
}

#[test]
fn a_program_that_cannot_start_does_not_break_a_holder_without_a_log() {
    let mut s = Session::new();
    let log = log_to_break(&mut s, "holder.log");
    let before = run(&s, &["sleep", "600"]);
    let pid = get(&s, &before)["pid"].clone();
    drop(log);
    let (_, error) = s.err(&["--json", "run", "--bg", "/nonexistent/program"]);
    assert!(error["error"]["message"].as_str().unwrap().contains("cannot start"), "{error}");
    let after = run(&s, &["sleep", "600"]);
    assert_eq!(get(&s, &before)["pid"], pid);
    assert_eq!(get(&s, &after)["state"], "live");
}

#[test]
fn server_stop_replies_when_its_registry_flush_times_out() {
    let mut s = Session::new();
    let log = log_to_break(&mut s, "core.log");
    s.json(&["server", "status"]);
    wait_until("the first save", || state(&s).join("terminals.json").exists());
    drop(log);
    let tmp = state(&s).join("terminals.tmp");
    // Opening a fifo for writing waits for a reader: a stalled disk.
    fifo(&tmp);
    let mut stop = s.cmd();
    stop.args(["--json", "server", "stop"]).stdout(Stdio::piped()).stderr(Stdio::piped());
    let stop = stop.spawn().unwrap();
    // Past the stop's 10 s flush timeout, before the final flush's.
    std::thread::sleep(Duration::from_secs(15));
    let reader = File::open(&tmp).unwrap();
    let stop = stop.wait_with_output().unwrap();
    drop(reader);
    let _ = fs::remove_file(&tmp);
    let _ = fs::remove_file(state(&s).join("core.log"));
    assert!(stop.status.success(), "{}", String::from_utf8_lossy(&stop.stderr));
    let stop: serde_json::Value = serde_json::from_slice(&stop.stdout).unwrap();
    assert_eq!(stop["stopped"], true);
}
