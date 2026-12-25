//! An isolated environment for every test that starts `asm`: a cleared
//! environment, a temporary HOME and XDG folders, `ASM_SESSION=test`.
#![allow(dead_code)]

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};

pub const BIN: &str = env!("CARGO_BIN_EXE_asm");

pub struct Env {
    pub root: PathBuf,
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl Env {
    /// `asm` with this environment and nothing inherited but PATH, with stand-ins before it (`isolated`).
    pub fn cmd(&self) -> Command {
        let mut cmd = Command::new(BIN);
        cmd.env_clear()
            .env("PATH", format!("{}:{}", self.root.join("bin").display(), std::env::var("PATH").unwrap_or_default()))
            .env("HOME", &self.root)
            .env("ASM_SESSION", "test")
            .env("XDG_RUNTIME_DIR", self.root.join("run"))
            .env("XDG_STATE_HOME", self.root.join("state"))
            .env("XDG_CONFIG_HOME", self.root.join("config"));
        cmd
    }
}

/// /var/tmp keeps socket paths under the macOS limit.
pub fn isolated() -> Env {
    static N: AtomicU32 = AtomicU32::new(0);
    let base = std::env::var_os("ASM_TEST_TMPDIR").map_or_else(|| PathBuf::from("/var/tmp"), Into::into);
    let root = base.join(format!("asm-brain-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&root);
    for dir in ["run", "state", "config", "bin"] {
        std::fs::create_dir_all(root.join(dir)).unwrap();
    }
    // `app.open` and others open apps: a test must never open the installed Assieme, which would start on this folder
    // and take over the person's login job. The stand-ins only write down what was asked.
    for name in ["open", "osascript"] {
        let file = root.join("bin").join(name);
        std::fs::write(&file, format!("#!/bin/sh\necho {name} \"$@\" >> '{}'\n", root.join("opened").display()))
            .unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    Env { root }
}

pub fn asm(env: &Env, args: &[&str]) -> Output {
    env.cmd().args(args).stdin(Stdio::null()).output().unwrap()
}
