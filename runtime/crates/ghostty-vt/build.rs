// Changed by Assieme: renamed and adapted from herdr-core v0.1.19; see NOTICE.
//! Builds libghostty-vt from the pinned Ghostty submodule with Zig.

use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let src = manifest
        .join("../../vendor/ghostty")
        .canonicalize()
        .expect("vendor/ghostty missing: run `git submodule update --init --depth 1`");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    for path in ["src", "build.zig", "build.zig.zon", "include"] {
        println!("cargo:rerun-if-changed={}", src.join(path).display());
    }
    println!("cargo:rerun-if-env-changed=ZIG");

    let (target, host) = (std::env::var("TARGET").unwrap(), std::env::var("HOST").unwrap());
    let windows = target.contains("windows");
    let mut zig = PathBuf::from(std::env::var("ZIG").unwrap_or_else(|_| "zig".into()));
    // Zig on Windows fails starting its helpers when PATH holds certain links
    // (the folder junctions some installers make): it only
    // needs Windows itself and its own folder.
    let mut clean_path = None;
    if cfg!(windows) {
        zig = which(&zig).unwrap_or_else(|| panic!("{zig:?} not found on PATH (Zig 0.16 required; or set ZIG)"));
        let root = PathBuf::from(std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()));
        clean_path =
            Some(std::env::join_paths([zig.parent().unwrap().to_path_buf(), root.join("System32"), root]).unwrap());
    }
    let mut build = Command::new(&zig);
    // Baseline CPU, never this machine's: asm is copied to other machines
    // (releases, `asm machine add`), whose CPUs may lack this one's features.
    // The XCFramework needs full Xcode, and only the static library below is used.
    build.current_dir(&src).args([
        "build",
        "-Demit-lib-vt",
        "-Demit-xcframework=false",
        "-Doptimize=ReleaseFast",
        "-Dcpu=baseline",
    ]);
    if let Some(path) = clean_path {
        build.env("PATH", path);
    }
    // Building for another target than this machine (the static musl Linux
    // release), or for Windows (its libc must be named): Zig must build for it too.
    if target != host || windows {
        build.arg(format!("-Dtarget={}", zig_target(&target)));
    }
    // Keep only the static archive in the search path so the linker can't pick
    // the shared one. On Windows (MSVC) the static one has its own name.
    let lib = out.join("lib");
    std::fs::create_dir_all(&lib).unwrap();
    let name = if windows { "ghostty-vt-static.lib" } else { "libghostty-vt.a" };
    // Built once per machine: Zig's global cache serves other target folders of this checkout, but Zig keys it by the
    // sources' full paths, so other checkouts and worktrees take the finished library kept beside it, one per Ghostty
    // commit, Zig version and build options. A build publishes its copy by a rename: builds running at the same time
    // never read half a file.
    let zig_cache = zig_env(&zig, "global_cache_dir").map(PathBuf::from);
    let shared =
        zig_cache.as_ref().zip(shared_key(&src, &zig, &build)).map(|(c, k)| c.join("assieme-ghostty-vt").join(k));
    if let Some(dir) = shared.as_ref().filter(|d| d.join(name).is_file()) {
        std::fs::copy(dir.join(name), lib.join(name)).unwrap();
    } else {
        let status = build
            .arg("--prefix")
            .arg(out.join("zig-out"))
            .arg("--cache-dir")
            .arg(zig_cache.unwrap_or_else(|| out.join("zig-cache")))
            .status()
            .unwrap_or_else(|e| panic!("cannot run {zig:?} (Zig 0.16 required): {e}"));
        assert!(status.success(), "zig build of libghostty-vt failed: {status}");
        std::fs::copy(out.join("zig-out/lib").join(name), lib.join(name)).unwrap();
        if let Some(dir) = shared {
            let tmp = dir.with_extension(format!("tmp{}", std::process::id()));
            let copied = std::fs::create_dir_all(&tmp).and_then(|()| std::fs::copy(lib.join(name), tmp.join(name)));
            // a build that loses the race leaves the first copy in place
            if copied.and_then(|_| std::fs::rename(&tmp, &dir)).is_err() {
                let _ = std::fs::remove_dir_all(&tmp);
            }
        }
    }
    println!("cargo:rustc-link-search=native={}", lib.display());
    println!("cargo:rustc-link-lib=static={}", if windows { "ghostty-vt-static" } else { "ghostty-vt" });
}

/// Cargo's target triple as Zig names it: `x86_64-unknown-linux-musl` ->
/// `x86_64-linux-musl`, `aarch64-apple-darwin` -> `aarch64-macos`,
/// `x86_64-pc-windows-msvc` -> `x86_64-windows-msvc`.
fn zig_target(triple: &str) -> String {
    let arch = triple.split('-').next().unwrap_or("native");
    let os = if triple.contains("apple") {
        "macos"
    } else if triple.contains("windows") {
        "windows"
    } else {
        "linux"
    };
    let abi = ["musl", "gnu", "msvc"].into_iter().find(|abi| triple.ends_with(abi));
    abi.map_or(format!("{arch}-{os}"), |abi| format!("{arch}-{os}-{abi}"))
}

/// A field of `zig env` (ZON: a string has its backslashes escaped, as in Windows paths).
fn zig_env(zig: &Path, field: &str) -> Option<String> {
    let env = String::from_utf8(Command::new(zig).arg("env").output().ok()?.stdout).ok()?;
    let value = env.lines().find_map(|l| l.trim().strip_prefix(&format!(".{field} = ")))?;
    Some(value.trim_end_matches(',').trim_matches('"').replace("\\\\", "\\"))
}

/// The shared library's folder name: a hash of the Ghostty commit, the Zig version and the build's arguments. None
/// when the sources have changes of their own, which are built here only, or git cannot tell.
fn shared_key(src: &Path, zig: &Path, build: &Command) -> Option<String> {
    let git = |args: &[&str]| {
        let out = Command::new("git").arg("-C").arg(src).args(args).output().ok()?;
        out.status.success().then_some(out.stdout)
    };
    let commit = git(&["rev-parse", "HEAD"])?;
    if !git(&["status", "--porcelain"])?.is_empty() {
        return None;
    }
    let mut hash = std::hash::DefaultHasher::new();
    (commit, zig_env(zig, "version"), build.get_args().collect::<Vec<_>>()).hash(&mut hash);
    Some(format!("{:016x}", hash.finish()))
}

/// A program's full path, as the shell would find it.
fn which(program: &PathBuf) -> Option<PathBuf> {
    if program.components().count() > 1 {
        return Some(program.clone());
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .flat_map(|dir| [dir.join(program), dir.join(program).with_extension("exe")])
        .find(|p| p.is_file())
}
