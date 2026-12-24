// Changed by Assieme: renamed and adapted from herdr-core v0.1.19; see NOTICE.
//! Other machines: their profiles, and the pipe to the core on each.

use crate::addr::check_name;
use crate::rpc::RpcError;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

#[derive(Serialize, Deserialize, JsonSchema, Clone)]
pub struct Machine {
    /// What this core calls it: `rohan` in `rohan/t7`.
    pub name: String,
    /// How it is reached: an ssh target, or (`via`) a command.
    pub target: String,
    /// `target` is a command that runs a shell line there, given as its last
    /// argument, like ssh (a provider's own CLI, ssh with its options).
    #[serde(default)]
    pub via: bool,
    /// Short-lived (a sandbox for a task): clients may show it apart from the
    /// machines that stay. asm treats it like any other.
    #[serde(default)]
    pub temporary: bool,
    /// The asm session there (null: its default).
    pub session: Option<String>,
    /// The other core's permanent id.
    pub id: String,
    /// What that core calls itself (its hostname).
    pub host: String,
    /// Its asm version when last seen.
    pub version: String,
    /// Last observed systemd logout protection; null for old or unsupported cores.
    #[serde(default)]
    pub keeps_running_after_logout: Option<bool>,
    /// Remote account for loginctl enable-linger, when applicable.
    #[serde(default)]
    pub logout_linger_user: Option<String>,
}

impl Machine {
    pub fn reach(&self) -> Reach<'_> {
        Reach { target: &self.target, via: self.via }
    }
}

/// How asm gets there: `ssh <target> <line>`, or `<target> <line>` (`via`).
#[derive(Clone, Copy)]
pub struct Reach<'a> {
    pub target: &'a str,
    pub via: bool,
}

impl Reach<'_> {
    /// Says how to add it again, for hints.
    fn add(&self) -> String {
        match self.via {
            true => format!("asm machine add --via '{}' --name <name>", self.target.replace('\'', r"'\''")),
            false => format!("asm machine add {}", self.target),
        }
    }

    /// The command that runs `line` there.
    fn command(&self, paths: &crate::paths::Paths, extra: &[&str], line: &str) -> std::process::Command {
        if self.via {
            let mut cmd = std::process::Command::new("sh");
            cmd.arg("-c").arg(format!("{} \"$1\"", self.target)).arg("sh").arg(line);
            return cmd;
        }
        let mut cmd = ssh(&paths.socket, self.target, extra);
        if std::env::var_os("ASM_SSH").is_none() {
            cmd.arg("-T");
        }
        cmd.arg(self.target).arg(line);
        cmd
    }
}

/// No machine by that name: the error lists the ones there are.
pub fn unknown(machines: &[Machine], name: &str) -> crate::rpc::RpcError {
    let names: Vec<&str> = machines.iter().map(|m| m.name.as_str()).collect();
    let hint = if names.is_empty() {
        "no machines yet: asm machine add <ssh-target>".into()
    } else {
        format!("machines: {}", names.join(", "))
    };
    crate::rpc::RpcError::new("machine_unknown", format!("unknown machine {name:?}"), hint)
}

pub fn save(state: &Path, machines: &[Machine]) {
    let bytes = serde_json::to_vec_pretty(machines).expect("machines serialize");
    if let Err(e) = crate::paths::write_atomic(&state.join("machines.json"), &bytes) {
        logln!("core: cannot save machines: {e}");
    }
}

/// `can@rohan:2222`, as people write a port, in the form ssh takes it
/// (`ssh://can@rohan:2222`): ssh reads a plain `rohan:2222` as a host name.
pub fn ssh_target(target: String) -> String {
    let host = target.rsplit_once('@').map_or(target.as_str(), |(_, host)| host);
    match host.split_once(':') {
        Some((h, port))
            if !target.starts_with("ssh://")
                && !h.is_empty()
                && !port.is_empty()
                && port.bytes().all(|b| b.is_ascii_digit()) =>
        {
            format!("ssh://{target}")
        }
        _ => target,
    }
}

/// A free name from the target's host: `can@rohan.lan` -> `rohan`; IPs stay whole.
pub fn default_name(target: &str, taken: impl Fn(&str) -> bool) -> Option<String> {
    let t = target.strip_prefix("ssh://").unwrap_or(target);
    let host = t.rsplit_once('@').map_or(t, |(_, host)| host);
    let host = host.split(':').next()?.to_ascii_lowercase();
    let ip = host.split('.').all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()));
    let mut name = if ip { host } else { host.split('.').next()?.to_string() };
    if name.len() > 32 {
        name = name.chars().take(32).collect::<String>().trim_end_matches('-').into();
    }
    if !crate::terminals::id_shaped(&name) {
        check_name(&name).ok()?;
    }
    let base = name.clone();
    let mut number = 1;
    while crate::terminals::id_shaped(&name) || taken(&name) {
        number += 1;
        let suffix = format!("-{number}");
        name = format!("{}{}", base[..base.len().min(32 - suffix.len())].trim_end_matches('-'), suffix);
    }
    Some(name)
}

/// An ssh target goes to ssh as one argument: never an option, never two
/// words. A command (`via`) is a shell line here, on one line.
pub fn check_target(to: Reach) -> Result<(), RpcError> {
    let target = to.target;
    if to.via {
        if target.trim().is_empty() || target.chars().any(char::is_control) {
            return Err(RpcError::invalid_params(format!("bad command {target:?}: one line, run by sh here")));
        }
        return Ok(());
    }
    if target.is_empty() || target.starts_with('-') || target.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(RpcError::invalid_params(format!("bad ssh target {target:?}")));
    }
    Ok(())
}

/// One login per target, shared: a person logs in once in a terminal (codes,
/// passwords), and the core's connections ride that login. Short, private path.
fn control_path(socket: &Path, target: &str) -> std::path::PathBuf {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    target.hash(&mut h);
    socket.parent().expect("socket has a dir").join(format!("ssh-{:012x}", h.finish() & 0xffff_ffff_ffff))
}

/// `ssh` riding the shared login when there is one, with `extra` options; or
/// `$ASM_SSH` in its place (tests), which takes only the target and the remote
/// command. Only `login` creates the shared login: one made by the line (or
/// an install) would end with it, and take every connection riding it along
/// (an update restarting asm there ended its own upload that way).
fn ssh(socket: &Path, target: &str, extra: &[&str]) -> std::process::Command {
    if let Some(fake) = std::env::var_os("ASM_SSH") {
        return std::process::Command::new(fake);
    }
    let mut ssh = std::process::Command::new("ssh");
    let master = if extra.iter().any(|o| o.starts_with("ControlPersist")) { "auto" } else { "no" };
    ssh.arg("-S").arg(control_path(socket, target)).args(["-o", &format!("ControlMaster={master}")]);
    for option in extra {
        ssh.args(["-o", option]);
    }
    ssh
}

/// Logs in from this terminal, so ssh can ask for a password or a code. The
/// login stays up for the core's connections (10 minutes once unused). A
/// command (`via`) logs in its own way: nothing to do.
pub fn login(paths: &crate::paths::Paths, to: Reach) -> Result<(), RpcError> {
    check_target(to)?;
    let target = to.target;
    if to.via {
        return Ok(());
    }
    paths.create_dirs().map_err(|e| RpcError::internal(e.to_string()))?;
    let mut cmd = ssh(&paths.socket, target, &["BatchMode=no", "ControlPersist=600"]);
    cmd.env_remove("SSH_ASKPASS").env("SSH_ASKPASS_REQUIRE", "never").arg(target).arg("exit");
    match cmd.status() {
        Ok(s) if s.success() => Ok(()),
        Ok(_) => Err(RpcError::new("needs_login", format!("logging in to {target} failed"), "ssh said why, above")),
        Err(e) => Err(unreachable(to, &format!("cannot run ssh: {e}"))),
    }
}

/// Ends the shared login to `target`, if one is up (a forgotten machine).
pub fn logout(paths: &crate::paths::Paths, to: Reach) {
    let target = to.target;
    if std::env::var_os("ASM_SSH").is_none() && !to.via {
        let mut cmd = ssh(&paths.socket, target, &[]);
        cmd.args(["-O", "exit", target])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        let _ = cmd.status();
    }
}

/// This Mac's port `here`, carried to port `there` on the target until the command's stdin closes. `socket` is the
/// core's: a shared login beside it is used.
pub fn forward(socket: &Path, target: &str, here: u16, there: u16) -> std::process::Command {
    let options = [
        "BatchMode=yes",
        "ConnectTimeout=10",
        "ServerAliveInterval=15",
        "ExitOnForwardFailure=yes",
        "LogLevel=ERROR", // a line for each refused connection would fill the pipe nobody reads
    ];
    let mut cmd = ssh(socket, target, &options);
    cmd.args(["-L", &format!("127.0.0.1:{here}:localhost:{there}"), target, "cat"]);
    cmd
}

/// Ends a [`forward`] that rode the shared login: the login keeps the port open after the command has ended.
pub fn end_forward(socket: &Path, target: &str, here: u16, there: u16) {
    if std::env::var_os("ASM_SSH").is_none() && control_path(socket, target).exists() {
        let mut cmd = ssh(socket, target, &[]);
        cmd.args(["-O", "cancel", "-L", &format!("127.0.0.1:{here}:localhost:{there}"), target])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        let _ = cmd.status();
    }
}

/// The pipe to the core there: `assieme-core connect`, found on PATH, else in
/// ~/.local/bin. Never prompts: a login a person must type fails fast.
fn pipe(paths: &crate::paths::Paths, to: Reach, session: Option<&str>) -> tokio::process::Command {
    let session = session.map(|s| format!("ASM_SESSION={s} ")).unwrap_or_default();
    let remote = format!(
        "sh -c 'p=$(command -v assieme-core) || p=$HOME/.local/bin/assieme-core; [ -x \"$p\" ] || {{ echo \"{NOT_HERE}\" >&2; exit 127; }}; {session}exec \"$p\" connect'"
    );
    let options = ["BatchMode=yes", "ConnectTimeout=10", "ServerAliveInterval=15", "ServerAliveCountMax=4"];
    let mut cmd = tokio::process::Command::from(to.command(paths, &options, &remote));
    cmd.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    cmd.kill_on_drop(true);
    cmd
}

/// What the pipe's line says when there is no asm there.
const NOT_HERE: &str = "assieme-core is not installed here";

fn unreachable(to: Reach, why: &str) -> RpcError {
    let target = to.target;
    let hint = match to.via {
        true => format!("check that `{target} echo ok` prints ok without asking anything"),
        false => format!("check that `ssh {target}` logs in without a password prompt (keys or an agent)"),
    };
    RpcError::new("unreachable", format!("cannot reach {target}: {why}"), hint)
}

/// What ssh said when it refused us a login only a person can give (code, password, key), from its own words on.
fn wants_login(err: &str) -> Option<&str> {
    // Too many keys offered (sshd's MaxAuthTries) fails auth the same way; retrying fast gets banned.
    const TOO_MANY: &str = "Too many authentication failures";
    const DENIED: &str = "Permission denied";
    let refused = err.contains(TOO_MANY)
        || err.contains(DENIED) && ["publickey", "keyboard-interactive", "password"].iter().any(|k| err.contains(k));
    if !refused {
        return None;
    }
    // ssh's verdict comes last: an earlier line may be a key file it couldn't read
    let line = err.lines().rfind(|l| l.contains(TOO_MANY) || l.contains(DENIED))?;
    let at = line.find(DENIED).or_else(|| line.find(TOO_MANY))?;
    Some(line[at..].trim_end())
}

/// An open pipe to the core there, past its hello.
pub struct Dialed {
    pub child: tokio::process::Child,
    pub stdin: tokio::process::ChildStdin,
    /// Framed from here on (when dialed framed); may hold bytes already read.
    pub stdout: BufReader<tokio::process::ChildStdout>,
    pub stderr: tokio::process::ChildStderr,
    pub hello: Value,
}

/// Dials, says hello and hangs up: the other core's hello, or why not.
pub async fn hello(paths: &crate::paths::Paths, to: Reach<'_>, session: Option<&str>) -> Result<Value, RpcError> {
    Ok(dial(paths, to, session, json!({})).await?.hello)
}

/// Dials and says hello, with `hello` added to its params (`framed`, who we are).
pub async fn dial(
    paths: &crate::paths::Paths,
    to: Reach<'_>,
    session: Option<&str>,
    hello: Value,
) -> Result<Dialed, RpcError> {
    let target = to.target;
    let mut child = pipe(paths, to, session).spawn().map_err(|e| unreachable(to, &format!("cannot run it: {e}")))?;
    let (mut stdin, stdout, mut stderr) =
        (child.stdin.take().unwrap(), child.stdout.take().unwrap(), child.stderr.take().unwrap());
    let mut params = json!({"generation": crate::api::GENERATION});
    params.as_object_mut().unwrap().extend(hello.as_object().cloned().unwrap_or_default());
    let req = json!({"jsonrpc": "2.0", "id": 1, "method": "hello", "params": params});
    let _ = stdin.write_all(format!("{req}\n").as_bytes()).await;
    // A login may print a banner first: the reply is the first line that is one.
    let mut lines = BufReader::new(stdout);
    let reply = async {
        let mut line = String::new();
        loop {
            line.clear();
            match lines.read_line(&mut line).await {
                Ok(1..) => match serde_json::from_str::<Value>(&line) {
                    Ok(reply) if reply["id"] == 1 => return Some(reply),
                    _ => continue,
                },
                _ => return None,
            }
        }
    };
    let reply = tokio::time::timeout(Duration::from_secs(20), reply).await;
    let reply = match reply {
        Err(_) => return Err(unreachable(to, "no answer within 20 s")),
        Ok(Some(reply)) => reply,
        Ok(None) => {
            // Bounded: something it started may hold stderr open, and a dial
            // that never ends leaves the machine "connecting" for good.
            let mut err = String::new();
            let status = tokio::time::timeout(Duration::from_secs(5), async {
                let _ = stderr.read_to_string(&mut err).await;
                child.wait().await.ok().and_then(|s| s.code())
            })
            .await
            .ok()
            .flatten();
            // Some connection wrappers collapse all remote failures to exit code 1.
            if status == Some(127) || err.contains(NOT_HERE) {
                return Err(RpcError::new(
                    "asm_missing",
                    format!("asm is not installed on {target}"),
                    format!("in a terminal, `{}` offers to copy this asm there", to.add()),
                ));
            }
            if let Some(said) = wants_login(&err) {
                return Err(RpcError::new(
                    "needs_login",
                    format!("{target} wants a login typed by a person (a password or a code): {said}"),
                    format!("run `{}` in a terminal", to.add()),
                ));
            }
            // ssh boxes this warning in `@` and ends with a line that doesn't say what happened
            let changed = err.lines().find(|l| l.contains("IDENTIFICATION HAS CHANGED"));
            let why = changed.or(err.lines().rfind(|l| !l.trim().is_empty())).unwrap_or("the connection closed");
            return Err(unreachable(to, why.trim_matches(['@', ' ', '\r'])));
        }
    };
    match reply.get("error") {
        Some(e) if e["data"]["kind"] == "unsupported_generation" => Err(RpcError::new(
            "incompatible",
            format!("asm on {target} speaks another protocol generation"),
            format!("in a terminal, `{}` offers to update it", to.add()),
        )),
        Some(e) => Err(RpcError::from_json(e)),
        None => Ok(Dialed { child, stdin, stdout: lines, stderr, hello: reply["result"].clone() }),
    }
}

/// `uname -sm` as this binary names platforms: `linux x86_64`, `macos aarch64`.
fn platform(uname: &str) -> String {
    let mut words = uname.split_whitespace();
    let os = match words.next() {
        Some("Linux") => "linux",
        Some("Darwin") => "macos",
        Some(os) if os.starts_with("MINGW") || os.starts_with("MSYS") => "windows",
        other => other.unwrap_or("?"),
    };
    let arch = match words.next() {
        Some("arm64" | "aarch64") => "aarch64",
        Some("x86_64" | "amd64") => "x86_64",
        other => other.unwrap_or("?"),
    };
    format!("{os} {arch}")
}

/// Runs `command` there as its login shell takes it (riding the shared
/// login), feeding it `input`: the last line it printed.
fn run_there(paths: &crate::paths::Paths, to: Reach, command: &str, input: &[u8]) -> Result<String, RpcError> {
    let out = run_raw(paths, to, command, input)?;
    match out.status.success() {
        true => Ok(last_line(&out.stdout)),
        false => Err(RpcError::new(
            "install_failed",
            format!("on {}: {}", to.target, last_line(&out.stderr)),
            "nothing was changed there",
        )),
    }
}

fn last_line(b: &[u8]) -> String {
    String::from_utf8_lossy(b).lines().rfind(|l| !l.trim().is_empty()).unwrap_or_default().trim().to_string()
}

fn run_raw(
    paths: &crate::paths::Paths,
    to: Reach,
    command: &str,
    input: &[u8],
) -> Result<std::process::Output, RpcError> {
    use std::io::Write;
    let mut cmd = to.command(paths, &["BatchMode=yes", "ConnectTimeout=10"], command);
    cmd.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| unreachable(to, &format!("cannot run it: {e}")))?;
    let mut stdin = child.stdin.take().expect("piped");
    let input = input.to_vec();
    let feeder = std::thread::spawn(move || stdin.write_all(&input));
    let out = child.wait_with_output().map_err(|e| unreachable(to, &e.to_string()))?;
    let _ = feeder.join();
    Ok(out)
}

/// Copies this very asm to `target` (same OS and CPU only), swaps it in at
/// ~/.local/bin/assieme-core (adding `asm` beside it only if there is none),
/// and restarts asm there in `session`, so terminals there keep running.
/// Returns what the installed one says it is.
pub fn install(paths: &crate::paths::Paths, to: Reach, session: Option<&str>) -> Result<String, RpcError> {
    check_target(to)?;
    let target = to.target;
    if let Some(s) = session {
        check_name(s)?;
    }
    let probe = run_raw(paths, to, "uname -sm", b"")?;
    let there = platform(&last_line(&probe.stdout));
    if probe.status.success() && there.starts_with("windows ") {
        return Err(RpcError::new("install_failed", format!("{target} runs Windows"), "install asm there yourself"));
    }
    if !probe.status.success() {
        return Err(RpcError::new(
            "install_failed",
            format!("on {target}: {}", last_line(&probe.stderr)),
            "nothing was changed there",
        ));
    }
    // Same OS and CPU: this very asm. There are no release downloads.
    let scratch = Scratch::new()?;
    let macos = there.starts_with("macos ");
    let bundle = !macos || run_there(paths, to, "id -u", b"")? != "0";
    let current = std::env::current_exe()
        .and_then(|path| path.canonicalize())
        .map_err(|e| RpcError::internal(format!("cannot find this asm: {e}")))?;
    // A root install takes no bundled macOS copy; a Linux build is a plain file.
    let bin = match build_for(&current, &there) {
        Some(bin) if bin != current || bundle || !current.ends_with("Assieme Core.app/Contents/MacOS/assieme-core") => {
            bin
        }
        _ => {
            return Err(RpcError::new(
                "install_failed",
                format!("{target} is {there}, and this asm has no build for it"),
                "install asm there yourself",
            ));
        }
    };
    let (exe, bundled) = install_payload(&bin, &scratch.0)?;
    let n = exe.len();
    let session = session.map(|s| format!("ASM_SESSION={s} ")).unwrap_or_default();
    if bundled {
        let script = format!(
            "set -e; d=$HOME/.local/bin; mkdir -p \"$d\"; t=$(mktemp -d); trap \"rm -rf \\\"$t\\\"\" EXIT; \
             head -c {n} > \"$t/core.tar\"; [ $(wc -c < \"$t/core.tar\") -eq {n} ]; \
             tar -xf \"$t/core.tar\" -C \"$t\"; b=\"$t/Assieme Core.app/Contents/MacOS/assieme-core\"; \
             \"$b\" --asm-install-bundle \"$b\" \"$d/assieme-core\"; \
             {session}\"$d/assieme-core\" server restart > /dev/null; \"$d/assieme-core\" --version"
        );
        return run_there(paths, to, &format!("sh -c '{script}'"), &exe);
    }
    let guard = if macos {
        "case $(readlink \"$d/assieme-core\" || true) in */Contents/MacOS/assieme-core) \
         echo \"a bundled remote core needs a complete bundle; run asm update on that machine\" >&2; exit 5;; esac; "
    } else {
        ""
    };
    // Into a temp file beside the target, checked whole and running, then swapped.
    let script = format!(
        "set -e; d=$HOME/.local/bin; mkdir -p $d; {guard}rm -f $d/.assieme-core.new.*; t=$d/.assieme-core.new.$$; \
         head -c {n} > $t; [ $(($(wc -c < $t))) -eq {n} ] || {{ rm -f $t; echo \"the copy arrived incomplete\" >&2; exit 3; }}; \
         chmod 755 $t; $t --version > /dev/null || {{ rm -f $t; echo \"this asm does not run there\" >&2; exit 4; }}; \
         mv -f $t $d/assieme-core; command -v asm > /dev/null 2>&1 || [ -e $d/asm ] || ln -s assieme-core $d/asm; \
         {session}$d/assieme-core server restart > /dev/null; $d/assieme-core --version"
    );
    run_there(paths, to, &format!("sh -c '{script}'"), &exe)
}

/// The build to copy to a machine that is `there` ("linux x86_64"): this one
/// when it matches this machine, else a Linux build the app bundles beside it
/// at `Contents/Resources/linux/<arch>/assieme-core`.
fn build_for(current: &Path, there: &str) -> Option<PathBuf> {
    if there == format!("{} {}", std::env::consts::OS, std::env::consts::ARCH) {
        return Some(current.to_path_buf());
    }
    let arch = there.strip_prefix("linux ").filter(|a| matches!(*a, "aarch64" | "x86_64"))?;
    let linux = current.parent()?.parent()?.join("Resources/linux").join(arch).join("assieme-core");
    linux.is_file().then_some(linux)
}

fn install_payload(bin: &Path, scratch: &Path) -> Result<(Vec<u8>, bool), RpcError> {
    let bundled = bin.ends_with("Assieme Core.app/Contents/MacOS/assieme-core");
    let path = if bundled {
        let root = bin.parent().unwrap().parent().unwrap().parent().unwrap();
        let archive = scratch.join("core-bundle.tar");
        let status = std::process::Command::new("tar")
            .arg("-cf")
            .arg(&archive)
            .arg("-C")
            .arg(root.parent().unwrap())
            .arg("Assieme Core.app")
            .env("COPYFILE_DISABLE", "1")
            .status()
            .map_err(|e| RpcError::internal(e.to_string()))?;
        if !status.success() {
            return Err(RpcError::internal("cannot pack the core bundle"));
        }
        archive
    } else {
        bin.to_path_buf()
    };
    let bytes = std::fs::read(path).map_err(|e| RpcError::internal(e.to_string()))?;
    Ok((bytes, bundled))
}

/// A private folder for packing a bundle, removed when dropped.
struct Scratch(std::path::PathBuf);

impl Scratch {
    fn new() -> Result<Scratch, RpcError> {
        let dir =
            std::env::temp_dir().join(format!("asm-install-{}-{}", std::process::id(), crate::platform::random_hex()));
        std::fs::create_dir_all(&dir).map_err(|e| RpcError::internal(e.to_string()))?;
        Ok(Scratch(dir))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn here() -> String {
        format!("{} {}", std::env::consts::OS, std::env::consts::ARCH)
    }

    #[test]
    fn a_refused_login_keeps_sshs_verdict() {
        let err = "Load key \"k\": Permission denied\r\ndev@box: Permission denied (publickey,password).\r\n";
        assert_eq!(wants_login(err), Some("Permission denied (publickey,password)."));
        let many = "Received disconnect from 10.0.0.2 port 22:2: Too many authentication failures\nDisconnected\n";
        assert_eq!(wants_login(many), Some("Too many authentication failures"));
        assert_eq!(wants_login("ssh: connect to host box port 22: Connection refused"), None);
    }

    /// A bundle-shaped tree: `Contents/MacOS/assieme-core`, with the Linux x86_64 build beside it when `linux`.
    fn tree(linux: bool) -> (std::path::PathBuf, std::path::PathBuf) {
        let root = std::env::temp_dir().join(format!("asm-build-for-{}", crate::platform::random_hex()));
        let current = root.join("Contents/MacOS/assieme-core");
        std::fs::create_dir_all(current.parent().unwrap()).unwrap();
        std::fs::write(&current, b"").unwrap();
        if linux {
            let built = root.join("Contents/Resources/linux/x86_64/assieme-core");
            std::fs::create_dir_all(built.parent().unwrap()).unwrap();
            std::fs::write(built, b"").unwrap();
        }
        (root, current)
    }

    #[test]
    fn build_for_same_platform_is_current() {
        let (root, current) = tree(false);
        assert_eq!(build_for(&current, &here()), Some(current.clone()));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn build_for_linux_finds_sibling() {
        let (root, current) = tree(true);
        let want = root.join("Contents/Resources/linux/x86_64/assieme-core");
        if here() != "linux x86_64" {
            assert_eq!(build_for(&current, "linux x86_64"), Some(want));
        }
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn build_for_linux_missing_is_none() {
        let (root, current) = tree(true);
        if here() != "linux aarch64" {
            assert_eq!(build_for(&current, "linux aarch64"), None);
        }
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn build_for_windows_is_none() {
        let (root, current) = tree(true);
        assert_eq!(build_for(&current, "windows x86_64"), None);
        assert_eq!(build_for(&current, "linux riscv64"), None);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_name_comes_from_the_target_host() {
        let default_name = |target| super::default_name(target, |_| false);
        assert_eq!(default_name("rohan").as_deref(), Some("rohan"));
        assert_eq!(default_name("can@Rohan.lan").as_deref(), Some("rohan"));
        assert_eq!(default_name("ssh://can@rohan:2222").as_deref(), Some("rohan"));
        assert_eq!(ssh_target("can@10.0.0.7:4396".into()), "ssh://can@10.0.0.7:4396");
        assert_eq!(ssh_target("rohan:2222".into()), "ssh://rohan:2222");
        for unchanged in ["rohan", "can@rohan", "ssh://can@rohan:2222", "can@fe80::1", "[::1]:22x", "can@rohan:"] {
            assert_eq!(ssh_target(unchanged.into()), unchanged);
        }
        assert_eq!(default_name("root@10.0.0.7").as_deref(), Some("10.0.0.7"));
        assert_eq!(default_name("[::1]"), None);
        assert_eq!(default_name(&format!("{}-extra.example.com", "a".repeat(31))), Some("a".repeat(31)));
        assert_eq!(super::default_name("rohan", |name| name == "rohan"), Some("rohan-2".into()));
        let ssh = |target| Reach { target, via: false };
        assert!(check_target(ssh("-oProxyCommand=x")).is_err() && check_target(ssh("a b")).is_err());
        assert!(check_target(Reach { target: "fly ssh console -C", via: true }).is_ok());
        assert_eq!(platform("Darwin arm64"), "macos aarch64");
        assert_eq!(platform("Linux x86_64"), "linux x86_64");
        assert_eq!(platform("MINGW64_NT-10.0 x86_64"), "windows x86_64");
        assert_eq!(platform("MSYS_NT-10.0 x86_64"), "windows x86_64");
    }

    #[test]
    fn id_shaped_hosts_get_a_free_name() {
        for host in ["t440s", "t14", &format!("t1{}", "b".repeat(30))] {
            let expected = format!("{}-2", &host[..host.len().min(30)]);
            assert_eq!(default_name(host, |_| false), Some(expected));
            assert_eq!(
                default_name(host, |name| name.ends_with("-2")),
                Some(format!("{}-3", &host[..host.len().min(30)]))
            );
        }
        assert_eq!(default_name("t14!", |_| false), None);
    }
}
