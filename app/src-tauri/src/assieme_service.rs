//! Assieme's service: the app installs the launchd job `dev.assieme.service` and runs `asm server start` when it opens,
//! never at login, and the `assieme` core starts the brain because it finds `brain.json`. Install and health check, seen
//! from the app.
use crate::bridge;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const LABEL: &str = "dev.assieme.service";
const BOOTSTRAP_TRIES: u32 = 20; // half a second apart: bootout returns while the old job is still stopping
const LOG_LIMIT: u64 = 5 << 20;

/// Where everything lives, from the app's Resources folder and the person's home.
pub struct Layout {
    pub resources: PathBuf,
    pub home: PathBuf,
    /// `$XDG_STATE_HOME/assieme`, else `~/.local/state/assieme`.
    pub state: PathBuf,
}

impl Layout {
    pub fn new(resources: PathBuf, home: PathBuf, xdg_state_home: Option<String>) -> Layout {
        let base = xdg_state_home
            .filter(|v| !v.is_empty())
            .map_or_else(|| home.join(".local/state"), PathBuf::from);
        Layout {
            resources,
            home,
            state: base.join("assieme"),
        }
    }

    /// The job's program: it hands off to the installed core when there is one.
    pub fn program(&self) -> PathBuf {
        self.resources.join("asm-bin/asm")
    }

    /// The core in this app, which `install_core` copies out.
    fn core(&self) -> PathBuf {
        self.resources
            .join("asm/Assieme Core.app/Contents/MacOS/assieme-core")
    }

    pub fn plist(&self) -> PathBuf {
        self.home
            .join(format!("Library/LaunchAgents/{LABEL}.plist"))
    }

    pub fn core_socket(&self) -> PathBuf {
        bridge::assieme_core_socket(&self.state)
    }

    /// PATH for the job, the brain and every `asm` the app runs: the quiet-send stand-in, the app's asm-bin, the login PATH.
    fn path(&self, login_path: &str) -> String {
        format!(
            "{}:{}:{login_path}",
            self.state.join("bin").display(),
            self.resources.join("asm-bin").display()
        )
    }
}

/// The allow-listed environment, never the app's own. The core passes its brain a similar list (`environment` in
/// runtime/crates/assieme-core/src/brain.rs).
pub fn environment(
    layout: &Layout,
    login_path: &str,
    var: impl Fn(&str) -> Option<String>,
) -> Vec<(String, String)> {
    let mut env = vec![
        ("ASM_SESSION".to_string(), "assieme".to_string()),
        (
            "ASM_SOCKET".into(),
            layout.core_socket().display().to_string(),
        ),
        ("HOME".into(), layout.home.display().to_string()),
        ("PATH".into(), layout.path(login_path)),
    ];
    for name in ["USER", "LANG", "XDG_STATE_HOME"] {
        if let Some(value) = var(name).filter(|v| !v.is_empty()) {
            env.push((name.into(), value));
        }
    }
    env
}

fn xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn program_line(program: &Path) -> String {
    format!(
        "<key>ProgramArguments</key><array><string>{}</string>",
        xml(&program.display().to_string())
    )
}

/// The launchd job for `asm server start`. No RunAtLoad: macOS must not start Assieme at login; opening the app does. No
/// KeepAlive: the holder and the app restart the core.
pub fn plist(layout: &Layout, env: &[(String, String)]) -> String {
    let log = xml(&layout.state.join("service.log").display().to_string());
    let vars: String = env
        .iter()
        .map(|(k, v)| format!("<key>{}</key><string>{}</string>", xml(k), xml(v)))
        .collect::<Vec<_>>()
        .join("");
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\"><dict>\n\
         <key>Label</key><string>{LABEL}</string>\n\
         {}<string>server</string><string>start</string></array>\n\
         <key>EnvironmentVariables</key><dict>{vars}</dict>\n\
         <key>StandardOutPath</key><string>{log}</string>\n\
         <key>StandardErrorPath</key><string>{log}</string>\n\
         </dict></plist>\n",
        program_line(&layout.program())
    )
}

/// `brain.json`: the PATH the core gives its brain. The core reads it as `BrainJson` in
/// runtime/crates/assieme-core/src/brain.rs (the app does not depend on the core crate): change both together.
#[derive(serde::Serialize, serde::Deserialize)]
struct BrainJson {
    path: String,
}

/// The app runs from a place that won't last: macOS's temporary copy of an app opened from Downloads or a disk image
/// (App Translocation), or the disk image itself. A service installed from there breaks after a restart.
pub fn misplaced(resources: &Path) -> bool {
    let p = resources.to_string_lossy();
    p.contains("/AppTranslocation/") || p.starts_with("/Volumes/")
}

/// Copy the app bundle that holds `resources` into `apps` (replacing an older copy there) and return the new bundle.
/// The copy loses the download quarantine, as a Finder move does, so macOS runs it in place.
pub fn move_to(resources: &Path, apps: &Path) -> Result<PathBuf, String> {
    let bundle = resources
        .parent()
        .and_then(Path::parent)
        .ok_or("this app isn't in an app bundle")?;
    let name = bundle
        .file_name()
        .ok_or("this app isn't in an app bundle")?;
    let dest = apps.join(name);
    let tmp = apps.join(format!(".{}.moving", name.to_string_lossy()));
    let _ = std::fs::remove_dir_all(&tmp);
    let copied = Command::new("ditto")
        .arg(bundle)
        .arg(&tmp)
        .status()
        .map_err(|e| e.to_string())?;
    if !copied.success() {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(format!("couldn't copy Assieme to {}", apps.display()));
    }
    let _ = Command::new("xattr")
        .args(["-dr", "com.apple.quarantine"])
        .arg(&tmp)
        .status();
    if dest.exists() {
        std::fs::remove_dir_all(&dest)
            .map_err(|e| format!("can't replace {}: {e}", dest.display()))?;
    }
    std::fs::rename(&tmp, &dest).map_err(|e| e.to_string())?;
    Ok(dest)
}

/// The app moved, was renamed or updated: the job or `brain.json` names another Resources folder. Or the job is from a
/// version that still started at login.
pub fn needs_install(layout: &Layout) -> bool {
    let job_ok = std::fs::read_to_string(layout.plist())
        .is_ok_and(|p| p.contains(&program_line(&layout.program())) && !p.contains("RunAtLoad"));
    let brain_ok = std::fs::read(layout.state.join("brain.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<BrainJson>(&b).ok())
        .is_some_and(|b| b.path.starts_with(&layout.path("")));
    !(job_ok && brain_ok)
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let at = |e: std::io::Error| format!("can't write {}: {e}", path.display());
    std::fs::create_dir_all(path.parent().unwrap_or(Path::new("/"))).map_err(at)?;
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes).map_err(at)?;
    std::fs::rename(&tmp, path).map_err(at)
}

/// `brain.json` and the login job, both holding the PATH in `env`.
fn write_environment(layout: &Layout, env: &[(String, String)]) -> Result<(), String> {
    let path = env
        .iter()
        .find(|(k, _)| k == "PATH")
        .expect("PATH is in the list")
        .1
        .clone();
    write(
        &layout.state.join("brain.json"),
        &serde_json::to_vec(&BrainJson { path }).expect("plain strings"),
    )?;
    write(&layout.plist(), plist(layout, env).as_bytes())
}

/// The core's brain is up or on its way: `starting` and `waiting` count as running, so a normal start never asks.
fn brain_ok(status: &serde_json::Value) -> bool {
    matches!(
        status["brain"]["state"].as_str(),
        Some("starting" | "running" | "waiting")
    )
}

/// The health check: the core answers and its brain is up or on its way; a running brain must answer too.
pub fn running(layout: &Layout) -> bool {
    let Ok(status) = bridge::call_at_with(
        &layout.core_socket(),
        "server.status",
        serde_json::json!({}),
        Duration::from_secs(2),
    ) else {
        return false;
    };
    brain_ok(&status)
        && (status["brain"]["state"] != "running"
            || answers(&layout.state.join("brain.sock"), Duration::from_secs(1)))
}

/// Puts this app's core behind the `assieme-core` command in ~/.local/bin; safe to repeat.
fn install_core(layout: &Layout, env: &[(String, String)]) -> Result<(), String> {
    let core = layout.core();
    let dest = layout.home.join(".local/bin/assieme-core");
    run(
        &core,
        &[
            "--asm-install-bundle".as_ref(),
            core.as_os_str(),
            dest.as_os_str(),
        ],
        env,
    )
}

/// After an update in place (same Applications path, so `needs_install` is false) the running core is still the old
/// build, and no new agent can start on it: restart it on the new binary; its terminals keep running. True when it did.
pub fn restart_if_outdated(
    layout: &Layout,
    login_path: &str,
    var: impl Fn(&str) -> Option<String>,
) -> Result<bool, String> {
    let status = bridge::call_at_with(
        &layout.core_socket(),
        "server.status",
        serde_json::json!({}),
        Duration::from_secs(2),
    )?;
    // A core from before `outdated` existed is older than this app too.
    if status["outdated"] == false {
        return Ok(false);
    }
    let env = environment(layout, login_path, var);
    write_environment(layout, &env)?; // the new brain and the next login get today's PATH, not the install's
    if let Err(e) = install_core(layout, &env) {
        eprintln!("assieme: updating the assieme-core command failed: {e}"); // the service runs without it
    }
    run(
        &layout.program(),
        &["server".as_ref(), "restart".as_ref()],
        &env,
    )?;
    Ok(true)
}

/// Cores an older build left running beside the service: `asm` run without ASM_SESSION starts one for its own session,
/// which `restart_if_outdated` never reaches. Each session's `core.lock` names its socket. Only a core that says it runs
/// no terminal is stopped (a stop ends terminals), and one of this build is left alone; `asm` starts another on demand.
pub fn stop_older(layout: &Layout) {
    let sessions = layout.state.with_file_name("assieme-core");
    for entry in std::fs::read_dir(sessions).into_iter().flatten().flatten() {
        let Ok(sock) = std::fs::read_to_string(entry.path().join("core.lock")).map(PathBuf::from)
        else {
            continue;
        };
        if sock == layout.core_socket() {
            continue;
        }
        let status = bridge::call_at_with(
            &sock,
            "server.status",
            serde_json::json!({}),
            Duration::from_secs(2),
        );
        if !status.is_ok_and(|s| s["outdated"] != false && s["live"] == 0) {
            continue;
        }
        if let Err(e) = bridge::call_at(&sock, "server.stop", serde_json::json!({})) {
            eprintln!("assieme: stopping an older core failed: {e}");
        }
    }
}

/// The service at `sock` answers within `timeout`: any reply line counts, an error reply included. A service that
/// launchd has loaded but that is stuck passes `running` and fails this.
pub fn answers(sock: &Path, timeout: Duration) -> bool {
    let Ok(mut s) = UnixStream::connect(sock) else {
        return false;
    };
    if s.set_read_timeout(Some(timeout)).is_err() || s.set_write_timeout(Some(timeout)).is_err() {
        return false;
    }
    // An unknown method: the brain replies with an error at once and does no work.
    if s.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"service.ping\"}\n")
        .is_err()
    {
        return false;
    }
    let mut line = String::new();
    matches!(BufReader::new(&s).read_line(&mut line), Ok(n) if n > 0)
}

/// The last lines of a log file, at most `n`.
fn tail(path: &Path, n: usize) -> String {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}

/// Whether launchd's `print-disabled` list has `label` turned off: how macOS records a login item switched off in
/// System Settings › General › Login Items (`"dev.assieme.service" => disabled`, or `=> true` on older macOS).
fn disabled_in(listed: &str, label: &str) -> bool {
    let quoted = format!("\"{label}\"");
    listed
        .lines()
        .map(str::trim)
        .any(|l| l.starts_with(&quoted) && (l.ends_with("disabled") || l.ends_with("true")))
}

/// "Likely cause: macOS turned off Assieme in System Settings › General › Login Items."
fn login_items_off(launchctl: &str) -> bool {
    let Ok(domain) = gui_domain() else {
        return false;
    };
    Command::new(launchctl)
        .args(["print-disabled", &domain])
        .output()
        .is_ok_and(|o| disabled_in(&String::from_utf8_lossy(&o.stdout), LABEL))
}

/// The service as "Show details" sees it: its state, each part's state in words, the log's last lines, and
/// `cause` "login_items_off" when it isn't running because macOS turned its login job off.
pub fn details(
    layout: &Layout,
    installing: bool,
    last_error: Option<&str>,
    launchctl: &str,
) -> serde_json::Value {
    let status = bridge::call_at_with(
        &layout.core_socket(),
        "server.status",
        serde_json::json!({}),
        Duration::from_secs(2),
    )
    .ok();
    let brain = status
        .as_ref()
        .and_then(|s| s["brain"]["state"].as_str())
        .unwrap_or("not started")
        .to_string();
    let up = status.as_ref().is_some_and(brain_ok)
        && (brain != "running"
            || answers(&layout.state.join("brain.sock"), Duration::from_secs(1)));
    let state = if installing {
        "setting_up"
    } else if up {
        "running"
    } else if last_error.is_some() {
        "failed"
    } else {
        "stopped"
    };
    let steps = vec![
        format!(
            "Login job: {}",
            if layout.plist().exists() {
                "installed"
            } else {
                "not installed"
            }
        ),
        format!(
            "Core: {}",
            if status.is_some() {
                "answers"
            } else {
                "does not answer"
            }
        ),
        format!("Background service: {brain}"),
    ];
    let off = state != "running" && state != "setting_up" && login_items_off(launchctl);
    serde_json::json!({"state": state, "reason": last_error, "steps": steps,
                       "log": tail(&layout.state.join("service.log"), 40),
                       "cause": off.then_some("login_items_off")})
}

/// Copy diagnostics: what helps someone else see why the service won't start. Versions, the state and the service
/// log's last lines; no project files or settings.
pub fn diagnostics(details: &serde_json::Value, app_version: &str, home: &Path) -> String {
    let macos = Command::new("sw_vers")
        .arg("-productVersion")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    let steps: Vec<&str> = details["steps"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| s.as_str())
        .collect();
    let text = format!(
        "Assieme {app_version}\nmacOS {macos} ({})\nService: {}{}\n{}\n\nService log:\n{}\n",
        std::env::consts::ARCH,
        details["state"].as_str().unwrap_or(""),
        details["reason"]
            .as_str()
            .map_or(String::new(), |r| format!(" ({r})")),
        steps.join("\n"),
        details["log"].as_str().unwrap_or("")
    );
    redact(&text, home)
}

/// Text that may leave the Mac: the home folder becomes `~`, and each word holding an email address `[email]`.
fn redact(text: &str, home: &Path) -> String {
    let home = home.to_string_lossy();
    let text = if home.len() > 1 {
        text.replace(home.as_ref(), "~")
    } else {
        text.to_string()
    };
    let email = |w: &str| {
        w.split_once('@').is_some_and(|(user, host)| {
            !user
                .trim_start_matches(|c: char| !c.is_alphanumeric())
                .is_empty()
                && host.contains('.')
                && host.starts_with(|c: char| c.is_alphanumeric())
        })
    };
    text.split_inclusive(char::is_whitespace)
        .map(|w| {
            let word = w.trim_end();
            if email(word) {
                format!("[email]{}", &w[word.len()..])
            } else {
                w.to_string()
            }
        })
        .collect()
}

/// Marks the PATH line among whatever the person's rc files print.
const PATH_MARK: &str = "__assieme_path__=";

/// The PATH the login shell prints, or None when it fails, prints none or takes over 5 seconds.
fn shell_path(shell: &str) -> Option<String> {
    // -i too, as the brain's setup.rs does: nvm, with npm and node, loads in .zshrc.
    let mut child = Command::new(shell)
        .args(["-ilc", &format!("echo {PATH_MARK}$PATH")])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    // Read line by line on a thread: a program the rc files left running can hold the output open for as long as it runs.
    let (found, path) = std::sync::mpsc::channel();
    let out = child.stdout.take()?;
    std::thread::spawn(move || {
        for line in BufReader::new(out).split(b'\n').map_while(Result::ok) {
            if let Some((_, path)) = String::from_utf8_lossy(&line).split_once(PATH_MARK) {
                let _ = found.send(path.trim().to_string());
            }
        }
    });
    let deadline = Instant::now() + Duration::from_secs(5);
    while child.try_wait().ok()?.is_none() {
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let left = deadline.saturating_duration_since(Instant::now());
    path.recv_timeout(left).ok().filter(|p| !p.is_empty())
}

/// The PATH a login shell has. An app opened from Finder only has /usr/bin:/bin:..., which would hide
/// claude, codex, npm and herdr from the background brain.
pub fn login_path(shell: &str, current: &str) -> String {
    shell_path(shell).unwrap_or_else(|| {
        let home = std::env::var("HOME").unwrap_or_default();
        format!("{current}:/opt/homebrew/bin:/usr/local/bin:{home}/.local/bin:{home}/.cargo/bin")
    })
}

/// Runs `program` with exactly `env`; its stderr is the error.
fn run(program: &Path, args: &[&std::ffi::OsStr], env: &[(String, String)]) -> Result<(), String> {
    let out = Command::new(program)
        .args(args)
        .env_clear()
        .envs(env.iter().map(|(k, v)| (k, v)))
        .output()
        .map_err(|e| format!("can't run {}: {e}", program.display()))?;
    if out.status.success() {
        return Ok(());
    }
    Err(format!(
        "{} failed: {}",
        program.display(),
        String::from_utf8_lossy(&out.stderr).trim()
    ))
}

/// launchd's domain for this person's login session, `gui/<uid>`.
fn gui_domain() -> Result<String, String> {
    let uid = Command::new("id")
        .arg("-u")
        .output()
        .map_err(|e| e.to_string())?
        .stdout;
    Ok(format!("gui/{}", String::from_utf8_lossy(&uid).trim()))
}

/// A complete quit: stops the core and its brain, then removes the login job, so no part of Assieme runs until the app
/// opens again; that start finds the job missing (`needs_install`) and installs it. `detached`: what agents left running
/// outside their terminals ends too (Codex runs each command in its own session). Safe to repeat.
pub fn remove(layout: &Layout, launchctl: &str) -> Result<(), String> {
    let sock = layout.core_socket();
    if bridge::call_at(&sock, "server.stop", serde_json::json!({"detached": true})).is_err()
        && answers(&sock, Duration::from_secs(1))
    {
        return Err("Assieme's background service didn't stop. Try Quit Assieme… again.".into());
    }
    let _ = Command::new(launchctl)
        .args(["bootout", &format!("{}/{LABEL}", gui_domain()?)])
        .output(); // not loaded is fine
    match std::fs::remove_file(layout.plist()) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(format!("can't remove {}: {e}", layout.plist().display()))
        }
        _ => Ok(()),
    }
}

/// Install Assieme's service; safe to repeat. Boots out both jobs, bootstraps the new one, runs `asm server start` and
/// waits for the core, then asks for `brain.restart` only when the brain is down or absent.
pub fn install(
    layout: &Layout,
    login_path: &str,
    launchctl: &str,
    var: impl Fn(&str) -> Option<String>,
) -> Result<(), String> {
    let program = layout.program();
    if !program.exists() {
        return Err(format!(
            "Assieme's runtime is missing at {}; rebuild the app with app/scripts/bundle.sh",
            program.display()
        ));
    }
    let core = layout.core();
    if !core.exists() {
        return Err(format!(
            "Assieme's core is missing at {}; rebuild the app with app/scripts/bundle.sh",
            core.display()
        ));
    }
    let env = environment(layout, login_path, var);
    // `asm` hands off to the installed `current` core, and an older one has no brain supervision: update it first.
    install_core(layout, &env)?;
    let log = layout.state.join("service.log");
    if std::fs::metadata(&log).is_ok_and(|m| m.len() > LOG_LIMIT) {
        let _ = std::fs::rename(&log, layout.state.join("service.log.1"));
    }
    write_environment(layout, &env)?;
    let domain = gui_domain()?;
    let _ = Command::new(launchctl)
        .args(["bootout", &format!("{domain}/{LABEL}")])
        .output(); // not loaded is fine
    let mut tries = 0;
    loop {
        let out = Command::new(launchctl)
            .args(["bootstrap", &domain])
            .arg(layout.plist())
            .output()
            .map_err(|e| format!("can't run launchctl: {e}"))?;
        if out.status.success() {
            break;
        }
        tries += 1;
        if tries >= BOOTSTRAP_TRIES {
            return Err(format!(
                "launchctl bootstrap failed ({}): {}",
                out.status.code().unwrap_or(-1),
                String::from_utf8_lossy(&out.stderr).trim()
            ));
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    run(&program, &["server".as_ref(), "start".as_ref()], &env)?;
    let mut status = bridge::call_at(
        &layout.core_socket(),
        "server.status",
        serde_json::json!({}),
    )?;
    if status.get("brain").is_none() || status["outdated"] == true {
        // An older build's core is still running, perhaps from before the brain moved into it: `start` leaves it be.
        // Restart it on the `current` core just installed; its terminals keep running.
        run(&program, &["server".as_ref(), "restart".as_ref()], &env)?;
        status = bridge::call_at(
            &layout.core_socket(),
            "server.status",
            serde_json::json!({}),
        )?;
        if status.get("brain").is_none() {
            return Err("Assieme's runtime is still an older version after a restart. Quit Assieme and open it again.".into());
        }
    }
    if status["brain"].is_null() || status["brain"]["state"] == "down" {
        bridge::call_at(
            &layout.core_socket(),
            "brain.restart",
            serde_json::json!({}),
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::UnixListener;
    use std::sync::{Arc, Mutex};

    fn root(name: &str) -> PathBuf {
        let d = PathBuf::from("/tmp").join(format!("asv-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn script(path: &Path, body: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn translocated_and_disk_image_copies_are_misplaced() {
        for (path, want) in [
            (
                "/private/var/folders/x/T/AppTranslocation/ABC/d/Assieme.app/Contents/Resources",
                true,
            ),
            ("/Volumes/Assieme/Assieme.app/Contents/Resources", true),
            ("/Applications/Assieme.app/Contents/Resources", false),
            (
                "/Users/me/Applications/Assieme.app/Contents/Resources",
                false,
            ),
        ] {
            assert_eq!(misplaced(Path::new(path)), want, "{path}");
        }
    }

    #[test]
    fn moving_copies_the_bundle_and_replaces_an_older_one() {
        let r = std::env::temp_dir().join(format!("assieme-move-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&r);
        let res = r.join("dl/Assieme.app/Contents/Resources");
        std::fs::create_dir_all(&res).unwrap();
        std::fs::write(res.join("new"), "1").unwrap();
        std::fs::create_dir_all(r.join("apps/Assieme.app/Contents")).unwrap();
        std::fs::write(r.join("apps/Assieme.app/Contents/old"), "0").unwrap();
        let dest = move_to(&res, &r.join("apps")).unwrap();
        assert_eq!(dest, r.join("apps/Assieme.app"));
        assert!(dest.join("Contents/Resources/new").exists());
        assert!(
            !dest.join("Contents/old").exists(),
            "the older copy is replaced, not merged"
        );
        assert!(!r.join("apps/.Assieme.app.moving").exists());
        let _ = std::fs::remove_dir_all(&r);
    }

    fn layout(root: &Path, app: &str) -> Layout {
        Layout::new(
            root.join(app).join("Contents/Resources"),
            root.join("home"),
            None,
        )
    }

    fn var(name: &str) -> Option<String> {
        match name {
            "USER" => Some("me".into()),
            "SECRET" => Some("leaked".into()),
            _ => None,
        }
    }

    /// A core that answers server.status with `brain` and records every method.
    fn fake_core(sock: &Path, brain: Value) -> Arc<Mutex<Vec<String>>> {
        fake_core_answers(sock, vec![json!({ "brain": brain })])
    }

    /// A core whose server.status answers come from `statuses` in turn, the last one repeating.
    fn fake_core_answers(sock: &Path, statuses: Vec<Value>) -> Arc<Mutex<Vec<String>>> {
        let calls = Arc::new(Mutex::new(vec![]));
        let answered = Arc::new(Mutex::new(0usize));
        let listener = UnixListener::bind(sock).unwrap();
        let seen = calls.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut r = BufReader::new(stream);
                let mut line = String::new();
                if r.read_line(&mut line).unwrap_or(0) == 0 {
                    continue;
                }
                let req: Value = serde_json::from_str(&line).unwrap();
                let method = req["method"].as_str().unwrap().to_string();
                seen.lock().unwrap().push(method.clone());
                let result = if method == "server.status" {
                    let mut n = answered.lock().unwrap();
                    *n += 1;
                    statuses[(*n - 1).min(statuses.len() - 1)].clone()
                } else {
                    json!({"state": "starting"})
                };
                let _ = r
                    .get_mut()
                    .write_all(format!("{}\n", json!({"id": 1, "result": result})).as_bytes());
            }
        });
        calls
    }

    /// The core running at install predates the brain's supervision (no `brain` in its status): restart it on the new
    /// core, whose terminals keep running, instead of asking the old one for a method it lacks.
    #[test]
    fn install_restarts_a_core_older_than_the_brain() {
        let r = root("old-core");
        let l = layout(&r, "Assieme.app");
        std::fs::create_dir_all(&l.state).unwrap();
        let log = r.join("log");
        script(
            &l.core(),
            &format!(r#"echo "core $*" >> {}"#, log.display()),
        );
        script(
            &l.program(),
            &format!(r#"echo "asm $*" >> {}"#, log.display()),
        );
        let launchctl = r.join("launchctl");
        script(&launchctl, "true");
        let calls = fake_core_answers(
            &l.core_socket(),
            vec![json!({}), json!({"brain": {"state": "starting"}})],
        );
        install(&l, "/usr/bin", launchctl.to_str().unwrap(), var).unwrap();
        let got = std::fs::read_to_string(&log).unwrap();
        let asm: Vec<&str> = got.lines().filter(|l| l.starts_with("asm ")).collect();
        assert_eq!(asm, ["asm server start", "asm server restart"], "{got}");
        assert_eq!(
            *calls.lock().unwrap(),
            ["server.status", "server.status"],
            "no brain.restart for a starting brain"
        );
        let _ = std::fs::remove_dir_all(&r);
    }

    #[test]
    fn the_environment_is_an_allow_list() {
        let l = Layout::new(
            "/A.app/Contents/Resources".into(),
            "/Users/me".into(),
            Some("/x/state".into()),
        );
        let env = environment(&l, "/opt/homebrew/bin:/usr/bin", var);
        let get = |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(
            get("PATH"),
            Some(
                "/x/state/assieme/bin:/A.app/Contents/Resources/asm-bin:/opt/homebrew/bin:/usr/bin"
            )
        );
        assert_eq!(get("ASM_SOCKET"), Some("/x/state/assieme/asm.sock"));
        assert_eq!(get("ASM_SESSION"), Some("assieme"));
        assert_eq!(get("HOME"), Some("/Users/me"));
        assert_eq!(get("USER"), Some("me"));
        assert_eq!(get("SECRET"), None);
        assert_eq!(env.len(), 5, "{env:?}");
    }

    #[test]
    fn the_job_starts_the_server_but_not_at_login() {
        let l = Layout::new(
            "/My <App>.app/Contents/Resources".into(),
            "/Users/me".into(),
            None,
        );
        let p = plist(&l, &[("PATH".into(), "/a&b".into())]);
        assert!(
            p.contains("<key>Label</key><string>dev.assieme.service</string>"),
            "{p}"
        );
        assert!(
            p.contains("<string>/My &lt;App&gt;.app/Contents/Resources/asm-bin/asm</string><string>server</string><string>start</string>"),
            "{p}"
        );
        assert!(!p.contains("RunAtLoad"));
        assert!(!p.contains("KeepAlive"));
        assert!(p.contains("<key>PATH</key><string>/a&amp;b</string>"));
        assert!(p.contains("/Users/me/.local/state/assieme/service.log"));
        let check = Command::new("plutil")
            .arg("-lint")
            .arg("-")
            .stdin(std::process::Stdio::piped())
            .spawn();
        if let Ok(mut lint) = check {
            lint.stdin.take().unwrap().write_all(p.as_bytes()).unwrap();
            assert!(lint.wait().unwrap().success(), "plutil rejects {p}");
        }
    }

    /// An update in place left the old core running: one that says it is outdated, or is too old to say, is restarted,
    /// once the `assieme-core` command is on the new build too. A failed install of that command doesn't stop the restart.
    #[test]
    fn an_outdated_or_older_core_is_restarted_and_a_current_one_left_alone() {
        let cases = [
            ("outdated-core", json!({"outdated": true}), true),
            ("current-core", json!({"outdated": false}), false),
            ("older-core", json!({}), true),
        ];
        for (name, status, restarted) in cases {
            let r = root(name);
            let l = layout(&r, "Assieme.app");
            let want = if restarted {
                format!(
                    "core --asm-install-bundle {} {}/home/.local/bin/assieme-core\nasm server restart\n",
                    l.core().display(),
                    r.display()
                )
            } else {
                String::new()
            };
            std::fs::create_dir_all(&l.state).unwrap();
            let log = r.join("log");
            let exit = i32::from(name == "older-core");
            script(
                &l.core(),
                &format!(r#"echo "core $*" >> {}; exit {exit}"#, log.display()),
            );
            script(
                &l.program(),
                &format!(r#"echo "asm $*" >> {}"#, log.display()),
            );
            let calls = fake_core_answers(&l.core_socket(), vec![status]);
            assert_eq!(
                restart_if_outdated(&l, "/usr/bin", var).unwrap(),
                restarted,
                "{name}"
            );
            let got = std::fs::read_to_string(&log).unwrap_or_default();
            assert_eq!(got, want, "{name}");
            assert_eq!(*calls.lock().unwrap(), ["server.status"]);
            for file in [l.state.join("brain.json"), l.plist()] {
                let text = std::fs::read_to_string(&file).unwrap_or_default();
                assert_eq!(
                    text.contains("asm-bin:/usr/bin"),
                    restarted,
                    "{name}: {text}"
                );
            }
            let _ = std::fs::remove_dir_all(&r);
        }
    }

    /// An install over a running older build (its brain is up, so nothing else restarts it) ends on the new build.
    #[test]
    fn install_restarts_a_core_an_update_replaced() {
        let r = root("replaced");
        let l = layout(&r, "Assieme.app");
        std::fs::create_dir_all(&l.state).unwrap();
        let log = r.join("log");
        script(&l.core(), "true");
        script(
            &l.program(),
            &format!(r#"echo "asm $*" >> {}"#, log.display()),
        );
        let up = |outdated: bool| json!({"brain": {"state": "running"}, "outdated": outdated});
        fake_core_answers(&l.core_socket(), vec![up(true), up(false)]);
        install(&l, "/usr/bin", "/usr/bin/true", var).unwrap();
        let got = std::fs::read_to_string(&log).unwrap();
        assert_eq!(got, "asm server start\nasm server restart\n");
        let _ = std::fs::remove_dir_all(&r);
    }

    /// Bug 53: `asm ls` without ASM_SESSION had started a core for the `default` session, which no update touched.
    #[test]
    fn a_new_build_stops_older_cores_that_run_no_terminal_and_leaves_the_rest() {
        let r = root("older");
        let l = layout(&r, "Assieme.app");
        std::fs::create_dir_all(&l.state).unwrap();
        let sessions = l.state.parent().unwrap().join("assieme-core");
        let session = |name: &str, status: Value| {
            let dir = sessions.join(name);
            std::fs::create_dir_all(&dir).unwrap();
            let sock = dir.join("s.sock");
            std::fs::write(dir.join("core.lock"), sock.display().to_string()).unwrap();
            fake_core_answers(&sock, vec![status])
        };
        let idle = session("default", json!({"outdated": true, "live": 0}));
        let busy = session("mine", json!({"outdated": true, "live": 2}));
        let unknown = session("odd", json!({"outdated": true}));
        let current = session("new", json!({"outdated": false, "live": 0}));
        let gone = sessions.join("gone");
        std::fs::create_dir_all(&gone).unwrap();
        std::fs::write(gone.join("core.lock"), "/nonexistent/s.sock").unwrap();
        let own = sessions.join("assieme");
        std::fs::create_dir_all(&own).unwrap();
        std::fs::write(own.join("core.lock"), l.core_socket().display().to_string()).unwrap();
        let service =
            fake_core_answers(&l.core_socket(), vec![json!({"outdated": true, "live": 0})]);

        stop_older(&l);
        assert_eq!(*idle.lock().unwrap(), ["server.status", "server.stop"]);
        for (left, why) in [
            (busy, "its terminals keep running"),
            (unknown, "it can't say whether terminals run"),
            (current, "it is this build"),
        ] {
            assert_eq!(*left.lock().unwrap(), ["server.status"], "{why}");
        }
        assert!(
            service.lock().unwrap().is_empty(),
            "the app's own service is restarted, not stopped"
        );
        let _ = std::fs::remove_dir_all(&r);
    }

    #[test]
    fn remove_stops_the_core_and_the_login_start_and_is_safe_to_repeat() {
        let r = root("remove");
        let l = layout(&r, "Assieme.app");
        std::fs::create_dir_all(&l.state).unwrap();
        std::fs::create_dir_all(l.plist().parent().unwrap()).unwrap();
        std::fs::write(l.plist(), "job").unwrap();
        let log = r.join("log");
        let launchctl = r.join("launchctl");
        script(
            &launchctl,
            &format!(r#"echo "launchctl $*" >> {}"#, log.display()),
        );
        let calls = fake_core(&l.core_socket(), Value::Null);

        remove(&l, launchctl.to_str().unwrap()).unwrap();
        assert_eq!(*calls.lock().unwrap(), ["server.stop"]);
        let got = std::fs::read_to_string(&log).unwrap();
        assert!(
            got.starts_with("launchctl bootout gui/")
                && got.trim_end().ends_with("/dev.assieme.service"),
            "{got}"
        );
        assert!(!l.plist().exists());
        assert!(needs_install(&l), "the next start installs the job again");

        // No core and no job left: still fine.
        std::fs::remove_file(l.core_socket()).unwrap();
        remove(&l, launchctl.to_str().unwrap()).unwrap();
        let _ = std::fs::remove_dir_all(&r);
    }

    #[test]
    fn install_is_safe_to_repeat_and_restarts_only_a_missing_brain() {
        let r = root("install");
        let l = layout(&r, "Assieme.app");
        assert!(
            install(&l, "/usr/bin", "/usr/bin/true", var)
                .unwrap_err()
                .contains("bundle.sh")
        );
        std::fs::create_dir_all(&l.state).unwrap();
        let log = r.join("log");
        script(
            &l.core(),
            &format!(r#"echo "core $*" >> {}"#, log.display()),
        );
        script(
            &l.program(),
            &format!(
                r#"echo "asm $* USER=$USER SECRET=$SECRET PATH=$PATH" >> {}"#,
                log.display()
            ),
        );
        let launchctl = r.join("launchctl");
        script(
            &launchctl,
            &format!(r#"echo "launchctl $*" >> {}"#, log.display()),
        );
        let calls = fake_core(&l.core_socket(), Value::Null);
        assert!(needs_install(&l));

        install(&l, "/usr/bin", launchctl.to_str().unwrap(), var).unwrap();
        let got = std::fs::read_to_string(&log).unwrap();
        let lines: Vec<&str> = got.lines().collect();
        assert!(lines[0].starts_with("core --asm-install-bundle "), "{got}");
        assert!(
            lines[1].starts_with("launchctl bootout gui/")
                && lines[1].ends_with("/dev.assieme.service"),
            "{got}"
        );
        assert!(
            lines[2].starts_with("launchctl bootstrap gui/")
                && lines[2].ends_with("dev.assieme.service.plist"),
            "{got}"
        );
        assert!(
            lines[3].starts_with("asm server start USER=me SECRET= PATH="),
            "{got}"
        );
        assert!(
            lines[3].contains("/Assieme.app/Contents/Resources/asm-bin:/usr/bin"),
            "{got}"
        );
        assert_eq!(
            *calls.lock().unwrap(),
            ["server.status", "brain.restart"],
            "absent brain: restarted"
        );
        assert!(!needs_install(&l));

        // A job from a version that started at login is replaced.
        let job = std::fs::read_to_string(l.plist()).unwrap();
        let old = job.replace(
            "</dict></plist>",
            "<key>RunAtLoad</key><true/></dict></plist>",
        );
        std::fs::write(l.plist(), old).unwrap();
        assert!(needs_install(&l));
        std::fs::write(l.plist(), job).unwrap();

        // Again: only a brain that is down is restarted.
        for (state, want) in [
            ("waiting", &["server.status"][..]),
            ("down", &["server.status", "brain.restart"]),
        ] {
            std::fs::remove_file(l.core_socket()).unwrap();
            let calls = fake_core(&l.core_socket(), json!({ "state": state }));
            install(&l, "/usr/bin", launchctl.to_str().unwrap(), var).unwrap();
            assert_eq!(*calls.lock().unwrap(), want, "{state}");
        }

        // The app moved: both the job and brain.json name the old place.
        assert!(needs_install(&layout(&r, "Moved.app")));
        let _ = std::fs::remove_dir_all(&r);
    }

    #[test]
    fn starting_and_waiting_count_as_running() {
        for (state, ok) in [
            ("starting", true),
            ("running", true),
            ("waiting", true),
            ("down", false),
            ("later", false),
        ] {
            assert_eq!(brain_ok(&json!({"brain": {"state": state}})), ok, "{state}");
        }
        assert!(!brain_ok(&json!({"brain": null})));
        let r = root("health");
        let l = layout(&r, "Assieme.app");
        assert!(!running(&l), "no core");
        std::fs::create_dir_all(&l.state).unwrap();
        fake_core(&l.core_socket(), json!({"state": "starting"}));
        assert!(running(&l));
        let _ = std::fs::remove_dir_all(&r);
    }
    fn listener(name: &str) -> (std::os::unix::net::UnixListener, PathBuf) {
        let p =
            std::env::temp_dir().join(format!("assieme-svc-{}-{name}.sock", std::process::id()));
        let _ = std::fs::remove_file(&p);
        (std::os::unix::net::UnixListener::bind(&p).unwrap(), p)
    }

    #[test]
    fn answers_false_when_socket_silent() {
        let (l, p) = listener("silent");
        let t = std::thread::spawn(move || {
            let (s, _) = l.accept().unwrap();
            std::thread::sleep(Duration::from_secs(3)); // accepts, never replies
            drop(s);
        });
        let start = std::time::Instant::now();
        assert!(!answers(&p, Duration::from_secs(1)));
        assert!(start.elapsed() < Duration::from_millis(1500));
        drop(t);
    }

    #[test]
    fn answers_true_on_any_reply() {
        let (l, p) = listener("error");
        std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let mut line = String::new();
            BufReader::new(&s).read_line(&mut line).unwrap();
            s.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"error\":{\"code\":-32601,\"message\":\"no method\"}}\n").unwrap();
        });
        assert!(answers(&p, Duration::from_secs(1)));
    }

    /// Login Items turned off: launchd lists the login job as disabled, in either form macOS writes.
    #[test]
    fn a_login_job_turned_off_in_login_items_is_found() {
        let listed = "disabled services = {\n\t\"com.other\" => enabled\n\t\"dev.assieme.service\" => disabled\n}";
        assert!(disabled_in(listed, LABEL));
        assert!(disabled_in("\t\"dev.assieme.service\" => true", LABEL));
        assert!(!disabled_in("\t\"dev.assieme.service\" => enabled", LABEL));
        assert!(!disabled_in(
            "\t\"dev.assieme.service.other\" => disabled",
            LABEL
        ));
    }

    #[test]
    fn details_say_what_is_missing_and_diagnostics_carry_them() {
        let root = root("details");
        let l = layout(&root, "Assieme.app");
        std::fs::create_dir_all(&l.state).unwrap();
        std::fs::write(l.state.join("service.log"), "one\ntwo\nthree\n").unwrap();
        let d = details(
            &l,
            false,
            Some("the service didn't answer after 30 s"),
            "true",
        );
        assert_eq!(d["state"], "failed");
        assert_eq!(d["steps"][0], "Login job: not installed");
        assert_eq!(d["steps"][1], "Core: does not answer");
        assert_eq!(d["log"], "one\ntwo\nthree");
        assert_eq!(details(&l, true, None, "true")["state"], "setting_up");
        assert!(d["cause"].is_null(), "launchctl listed no disabled job");
        let text = diagnostics(&d, "0.1.0", &l.home);
        assert!(text.starts_with("Assieme 0.1.0\nmacOS"), "{text}");
        assert!(
            text.contains("Service: failed (the service didn't answer after 30 s)")
                && text.ends_with("three\n")
        );
        std::fs::write(
            l.state.join("service.log"),
            format!(
                "signed in as pat@example.com\nread {}/.zshrc\n",
                l.home.display()
            ),
        )
        .unwrap();
        let text = diagnostics(&details(&l, false, None, "true"), "0.1.0", &l.home);
        assert!(
            text.contains("signed in as [email]\nread ~/.zshrc\n"),
            "{text}"
        );
    }

    #[test]
    fn answers_false_when_no_socket() {
        assert!(!answers(
            Path::new("/nonexistent/assieme-brain.sock"),
            Duration::from_secs(1)
        ));
    }

    #[test]
    fn login_path_comes_from_the_login_shell() {
        let r = root("loginsh");
        let shell = r.join("loginsh");
        script(
            &shell,
            // an rc file that prints a line of its own, before and after
            r#"[ "$1" = -ilc ] || exit 1
echo "Welcome back"
PATH=/opt/homebrew/bin:/Users/me/.nvm/bin:/usr/bin
eval "$2"
echo "Bye""#,
        );
        assert_eq!(
            login_path(shell.to_str().unwrap(), "/usr/bin:/bin"),
            "/opt/homebrew/bin:/Users/me/.nvm/bin:/usr/bin"
        );
    }

    /// A program the rc files start keeps the shell's output open after the shell has ended.
    #[test]
    fn login_path_does_not_wait_for_a_program_the_shell_left_running() {
        let r = root("loginbg");
        let shell = r.join("loginsh");
        script(
            &shell,
            r#"sleep 8 &
PATH=/opt/homebrew/bin:/usr/bin
eval "$2""#,
        );
        let started = Instant::now();
        assert_eq!(
            login_path(shell.to_str().unwrap(), "/usr/bin:/bin"),
            "/opt/homebrew/bin:/usr/bin"
        );
        assert!(started.elapsed() < Duration::from_secs(7));
    }

    #[test]
    fn login_path_falls_back_with_common_folders() {
        let p = login_path("/nope/shell", "/usr/bin:/bin");
        assert!(p.starts_with("/usr/bin:/bin:"), "{p}");
        assert!(
            p.contains("/opt/homebrew/bin") && p.contains("/.local/bin"),
            "{p}"
        );
    }

    #[test]
    fn install_updates_the_current_core_first() {
        let r = root("current");
        let l = layout(&r, "Assieme.app");
        std::fs::create_dir_all(&l.state).unwrap();
        let log = r.join("log");
        script(
            &l.program(),
            &format!(r#"echo "server $*" >> {}"#, log.display()),
        );
        script(
            &l.core(),
            &format!(r#"echo "core $*" >> {}"#, log.display()),
        );
        let calls = fake_core(&l.core_socket(), Value::Null);
        install(&l, "/usr/bin", "/usr/bin/true", var).unwrap();
        let got = std::fs::read_to_string(&log).unwrap();
        let want = format!(
            "core --asm-install-bundle {0} {1}/home/.local/bin/assieme-core\nserver server start\n",
            l.core().display(),
            r.display()
        );
        assert_eq!(got, want);
        assert_eq!(
            *calls.lock().unwrap(),
            ["server.status", "brain.restart"],
            "the restart comes after the install"
        );
    }
}
