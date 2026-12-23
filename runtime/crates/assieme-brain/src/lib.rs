//! Assieme's brain.
#![cfg(unix)]

pub mod appwindow;
pub mod method_names;
mod prelude;
pub mod server;
pub mod util;

/// The test helpers every module's tests share.
#[cfg(test)]
#[path = "../tests/testkit/mod.rs"]
pub(crate) mod testkit;

pub mod actions;
pub mod activity;
pub mod adapters;
pub mod agenttools;
pub mod answers;
pub mod antigravity;
pub mod ask;
pub mod askhook;
pub mod attention;
pub mod bridge;
pub mod brief;
pub mod bringover;
pub mod budget;
pub mod cli;
pub mod codexhooks;
pub mod comeback;
pub mod connect;
pub mod container;
pub mod detect;
pub mod findings;
pub mod fixes;
pub mod gate;
pub mod herdr;
pub mod hook;
pub mod improve;
pub mod ladder;
pub mod launch;
pub mod limits;
pub mod live;
pub mod machine;
pub mod mcpserver;
pub mod mcptools;
pub mod mcpwait;
pub mod menubar;
pub mod model;
pub mod musicians;
pub mod newteam;
pub mod panes;
pub mod permissions;
pub mod plugin;
pub mod preset;
pub mod preview;
pub mod prompts;
pub mod quiet;
pub mod remote;
pub mod report;
pub mod reports;
pub mod review;
pub mod reviewer;
pub mod rules;
pub mod runtime;
pub mod schedule;
pub mod scripts;
pub mod serve;
pub mod settings;
pub mod setup;
pub mod shell;
pub mod signals;
pub mod status;
pub mod steer;
pub mod tasks;
pub mod team;
pub mod teammap;
pub mod tools;
pub mod whole;
pub mod wiring;
pub mod worktree;

use std::ffi::OsString;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

/// The method list the app may call (checked against methods.json), each answering "not ported" until a module
/// registers its handler.
pub fn methods() -> server::Methods {
    let mut methods = server::Methods::default();
    for &name in method_names::METHOD_NAMES {
        methods.insert(name, server::not_ported(name));
    }
    methods
}

/// `asm brain <args>`: the exit code.
pub fn run(args: Vec<OsString>) -> i32 {
    let mut socket = None;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--check") => return 0,
            Some("--socket") => socket = args.next().map(PathBuf::from),
            _ => {
                eprintln!("asm brain: unknown argument {}", arg.to_string_lossy());
                return 2;
            }
        }
    }
    let socket = socket.unwrap_or_else(|| quiet::state_dir().join("brain.sock"));
    let dir = socket.parent().map(PathBuf::from).unwrap_or_default();
    if let Err(e) = assieme_core::platform::private_dir(&dir) {
        eprintln!("asm brain: can't create {}: {e}", dir.display());
        return 1;
    }
    // Held for the whole run: dropped only when the process ends. In the state folder, not beside the socket: a brain
    // on another socket would still share this folder, and its fresh brain.key would lock callers out of the first.
    let state = quiet::state_dir();
    if let Err(e) = assieme_core::platform::private_dir(&state) {
        eprintln!("asm brain: can't create {}: {e}", state.display());
        return 1;
    }
    let lock = match std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(state.join("brain.lock"))
    {
        Ok(f) => f,
        Err(e) => {
            eprintln!("asm brain: can't open brain.lock: {e}");
            return 1;
        }
    };
    if !assieme_core::platform::try_lock(&lock) {
        eprintln!("Another brain is already running here ({}).", state.display());
        return 3;
    }
    if UnixStream::connect(&socket).is_ok() {
        eprintln!("Another program answers on {}; it is left as it is.", socket.display());
        return 4;
    }
    // Agents find `asm` here first: rewrite it for this binary, which also replaces a stand-in from an older install.
    if let Err(e) = quiet::install() {
        eprintln!("asm brain: can't write the asm stand-in: {e}");
    }
    // the assistants' plugin follows this build: rewritten and updated in each app that has it, without holding the start
    std::thread::spawn(connect::refresh);
    // A fresh key each start: only callers that can read this file change state (`server::open` lists the rest).
    let key = format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple());
    // renamed over the key: a caller never finds it missing
    let written = assieme_core::platform::private_dir(&quiet::state_dir()).and_then(|()| {
        assieme_core::paths::write_atomic_private(&quiet::state_dir().join("brain.key"), key.as_bytes())
    });
    if let Err(e) = written {
        eprintln!("asm brain: can't write brain.key: {e}");
        return 1;
    }
    server::set_key(key);
    let _ = std::fs::remove_file(&socket); // a stale file from a brain that died
    let old = unsafe { libc::umask(0o177) }; // created 0600: only this user can talk to the brain
    let bound = std::os::unix::net::UnixListener::bind(&socket);
    unsafe { libc::umask(old) };
    let listener = match bound.and_then(|l| l.set_nonblocking(true).map(|()| l)) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("asm brain: can't listen on {}: {e}", socket.display());
            return 1;
        }
    };
    // The core holds our stdin: when it exits, so does its brain, with the previews it started.
    std::thread::spawn(|| {
        let _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink());
        preview::stop_all();
        std::process::exit(0);
    });
    let (methods, steps, ladder) = wiring::brain();
    steps.start(Duration::from_secs(15));
    ladder.start(Duration::from_secs(15));
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("tokio runtime");
    runtime.block_on(async move {
        let listener = tokio::net::UnixListener::from_std(listener).expect("socket");
        server::serve(listener, methods, runtime::Runtime::new("assieme", None)).await;
    });
    drop(lock);
    0
}
