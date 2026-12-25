// Changed by Assieme: renamed and adapted from herdr-core v0.1.19; see NOTICE.

use crate::common;

use common::*;
use std::os::unix::process::CommandExt;

/// `server status` run, and so its core started, with these limits on open files.
fn status_with_limits(s: &Session, soft: libc::rlim_t, hard: Option<libc::rlim_t>) -> std::process::Output {
    let mut cmd = s.cmd();
    cmd.args(["server", "status"]);
    unsafe {
        cmd.pre_exec(move || {
            let mut limit = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
            if libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            limit.rlim_cur = soft;
            limit.rlim_max = hard.unwrap_or(limit.rlim_max);
            if libc::setrlimit(libc::RLIMIT_NOFILE, &limit) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    cmd.output().unwrap()
}

#[test]
fn running_out_of_open_files_does_not_end_the_core() {
    let s = Session::new();
    let out = status_with_limits(&s, 64, Some(64));
    assert!(out.status.success(), "{out:?}");
    let pid = serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap()["pid"].clone();
    let full: Vec<_> = (0..100).map_while(|_| std::os::unix::net::UnixStream::connect(s.socket()).ok()).collect();
    std::thread::sleep(std::time::Duration::from_millis(500));
    let log = std::fs::read_to_string(s.root.join("state/assieme-core/test/core.log")).unwrap_or_default();
    drop(full);
    assert_eq!(s.json(&["server", "status"])["pid"], pid, "the same core answers once there is room: {log}");
    assert_eq!(log.matches("cannot take a connection").count(), 1, "it says so once: {log}");
}

#[test]
fn low_nofile_startup_can_hold_one_hundred_terminals() {
    let s = Session::new();
    let out = status_with_limits(&s, 256, None);
    if !out.status.success() {
        eprintln!("core log: {:?}", std::fs::read_to_string(s.root.join("state/assieme-core/test/core.log")));
    }
    assert!(out.status.success(), "{out:?}");
    let status: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let pid = status["pid"].as_u64().unwrap();
    for n in 0..100 {
        let out = s.asm(&["run", "--bg", "sleep", "600"]);
        if n % 10 == 0 || !out.status.success() {
            let fds = std::fs::read_dir(format!("/proc/{pid}/fd")).map(|fds| fds.count()).ok();
            let opened = n + usize::from(out.status.success());
            let holder = s.json(&["server", "status"])["holder"]["pid"].as_u64().unwrap();
            let holder_fds = std::fs::read_dir(format!("/proc/{holder}/fd")).map(|fds| fds.count()).ok();
            eprintln!("{opened} terminals: core fds={fds:?}, holder fds={holder_fds:?}");
        }
        assert!(out.status.success(), "terminal {} failed: {}", n + 1, String::from_utf8_lossy(&out.stderr));
    }
    let out = s.asm(&["exec", "sh", "-c", "ulimit -Sn"]);
    assert!(out.status.success(), "{out:?}");
    let limit: u64 = String::from_utf8(out.stdout).unwrap().trim().parse().unwrap();
    eprintln!("program inherited NOFILE={limit}");
    assert!(limit >= 1024, "program inherited NOFILE={limit}");
}
