//! First-run setup: Apple's developer tools, where the agents are installed, and whether they are signed in.
use crate::prelude::*;
use crate::server::{Method, arg, on_all};
use crate::util::lock;
use regex::Regex;
use serde_json::json;
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// A setup step failed, in words.
#[derive(Debug, Clone, PartialEq)]
pub enum SetupError {
    Failed(String),
    TooLarge(TooLarge),
    Unfinished(Unfinished),
}

/// The folder is too large to save as it is.
#[derive(Debug, Clone, PartialEq)]
pub struct TooLarge(pub String);

/// Saving the folder stopped part way.
#[derive(Debug, Clone, PartialEq)]
pub struct Unfinished(pub String);

impl From<SetupError> for BrainError {
    fn from(e: SetupError) -> BrainError {
        match e {
            SetupError::Failed(m) | SetupError::TooLarge(TooLarge(m)) | SetupError::Unfinished(Unfinished(m)) => {
                BrainError::new(m)
            }
        }
    }
}

impl SetupError {
    fn failed(m: impl Into<String>) -> SetupError {
        SetupError::Failed(m.into())
    }
}

/// Where an agent program is installed, or None: this process's PATH, the login shell's, then ~/.local/bin.
/// `cursor-agent` is Grok Build where that is installed, under its own name or this one.
pub fn agent_path(name: &str) -> Option<PathBuf> {
    let grok = (name == "cursor-agent").then(|| agent_path_with("grok", &kept_login_path)).flatten();
    // other programs are called grok too
    grok.filter(|p| cursor_program(p) == Some(Cursor::Grok)).or_else(|| agent_path_with(name, &kept_login_path))
}

/// The program behind the `cursor` kind. Grok Build 2 replaced the Cursor CLI and takes over its command names, so
/// only the version tells them apart.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cursor {
    Grok,
    Old,
}

/// Which of the two `path` is, or None for a version Assieme doesn't know: its permissions can't be promised.
pub fn cursor_program(path: &Path) -> Option<Cursor> {
    type Known = BTreeMap<(PathBuf, std::time::SystemTime), Option<Cursor>>;
    static KNOWN: Mutex<Known> = Mutex::new(BTreeMap::new());
    static GROK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^grok 2\.\d").expect("a fixed pattern"));
    static OLD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d{4}\.\d{2}\.\d{2}-").expect("a fixed pattern"));
    let file = std::fs::canonicalize(path).ok()?;
    let key = (file.clone(), file.metadata().and_then(|m| m.modified()).ok()?); // an update replaces the file
    if let Some(known) = lock(&KNOWN).get(&key) {
        return *known;
    }
    let mut cmd = Command::new(path);
    cmd.arg("--version");
    let out = run(cmd, None, TIMEOUT).ok()??; // no answer in time: asked again next time
    let version = String::from_utf8_lossy(&out.stdout);
    let found = match version.trim() {
        v if GROK.is_match(v) => Some(Cursor::Grok),
        v if OLD.is_match(v) => Some(Cursor::Old),
        _ => None,
    };
    lock(&KNOWN).insert(key, found);
    found
}

/// Grok Build is what runs as the `cursor` kind on this Mac.
pub fn has_grok() -> bool {
    agent_path("cursor-agent").is_some_and(|p| cursor_program(&p) == Some(Cursor::Grok))
}

/// `login_path`, read again only after `LOGIN_PATH_TTL`.
fn kept_login_path() -> String {
    static LOGIN: Mutex<Option<(std::time::Instant, String)>> = Mutex::new(None);
    let mut cache = lock(&LOGIN);
    match &*cache {
        Some((at, value)) if at.elapsed() < LOGIN_PATH_TTL => value.clone(),
        _ => cache.insert((std::time::Instant::now(), login_path())).1.clone(),
    }
}

/// The PATH for the person's own programs, such as a git hook's: this process's, then their login shell's.
pub(crate) fn person_path() -> String {
    let own = std::env::var("PATH").unwrap_or_default();
    [own, kept_login_path()].iter().flat_map(|p| p.split(':')).filter(|d| !d.is_empty()).collect::<Vec<_>>().join(":")
}

/// How long the login shell's PATH is kept before it is read again.
pub const LOGIN_PATH_TTL: std::time::Duration = std::time::Duration::from_secs(60);

/// `agent_path` with the login shell's PATH from `login` (read only when this process's PATH has no such program).
pub fn agent_path_with(name: &str, login: &dyn Fn() -> String) -> Option<PathBuf> {
    if let Some(found) = crate::util::which(name) {
        return Some(found);
    }
    let local = format!("{}/.local/bin", crate::rules::home());
    for d in login().split(':').chain([local.as_str()]) {
        let p = Path::new(d).join(name);
        if !d.is_empty() && p.is_file() && crate::util::executable(&p) {
            return Some(p);
        }
    }
    None
}

/// Marks the PATH line among whatever the person's rc files print.
const PATH_MARK: &str = "__assieme_path__=";

/// The PATH the person's login shell has; an app opened from Finder only has the short system one.
fn login_path() -> String {
    // -i too: nvm, where npm puts Claude Code and Codex, loads in .zshrc.
    let shell = std::env::var("SHELL").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/bin/zsh".into());
    let Ok(mut child) = Command::new(shell)
        .args(["-ilc", &format!("echo {PATH_MARK}$PATH")])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return String::new();
    };
    let out = drain(child.stdout.take());
    let deadline = Instant::now() + TIMEOUT;
    while child.try_wait().ok().flatten().is_none() {
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            return String::new();
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let text = String::from_utf8_lossy(&drained(&out)).into_owned();
    let last = crate::util::lines(&text).into_iter().rev().find_map(|l| l.split_once(PATH_MARK));
    last.map_or(String::new(), |(_, path)| path.trim_matches(char::is_whitespace).to_string())
}

// --- whether the agents are signed in --------------------------------------------------------------------------------

/// Exit code 1 is what both status commands give when signed out (measured); anything else unclear counts as signed in.
const STATUS: [(&str, Option<&[&str]>); 6] = [
    ("claude", Some(&["auth", "status"])),
    ("codex", Some(&["login", "status"])),
    ("gemini", None),
    ("opencode", Some(&["auth", "list"])),
    ("cursor", Some(&["status"])),
    ("antigravity", None),
];

/// The others' program is their kind.
fn program(kind: &str) -> &str {
    match kind {
        "cursor" => "cursor-agent",
        "antigravity" => "agy",
        k => k,
    }
}

/// Gemini CLI has no status command: only whether its sign-in files exist.
const GEMINI_SIGNIN: [&str; 2] = ["~/.gemini/oauth_creds.json", "~/.gemini/google_accounts.json"];
pub(crate) const TIMEOUT: Duration = Duration::from_secs(5);

use crate::quiet::expanduser;

/// Reads a child's pipe to its end on a thread, piece by piece, so what has come can be taken before the end.
fn drain(pipe: Option<impl Read + Send + 'static>) -> std::sync::mpsc::Receiver<Vec<u8>> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let (Some(mut p), mut buf) = (pipe, vec![0; 64 * 1024]) else { return };
        loop {
            match p.read(&mut buf) {
                Ok(n) if n > 0 => drop(tx.send(buf[..n].to_vec())),
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                _ => return,
            }
        }
    });
    rx
}

/// What an ended command wrote. A background child that kept the pipe open must not hold the answer back for long.
fn drained(rx: &std::sync::mpsc::Receiver<Vec<u8>>) -> Vec<u8> {
    let (mut all, until) = (vec![], Instant::now() + Duration::from_secs(2));
    while let Some(left) = until.checked_duration_since(Instant::now()) {
        let Ok(piece) = rx.recv_timeout(left) else { break };
        all.extend(piece);
    }
    all
}

/// Runs a command in a process group of its own; None when it ran past `timeout`, when the whole group is killed (a git
/// hook's children would otherwise keep its pipes open).
pub(crate) fn run(
    cmd: Command,
    stdin: Option<Vec<u8>>,
    timeout: Duration,
) -> std::io::Result<Option<std::process::Output>> {
    run_until(cmd, stdin, timeout, None)
}

/// [`run`] that also ends, with None, once `stop` says so. With a `stop` the command first gets the interrupt Ctrl+C
/// sends, and five seconds to end by itself: a hook tool that set the person's unstaged changes aside puts them back
/// then. After that it is killed, with every process it started, also one in a group of its own.
pub(crate) fn run_until(
    mut cmd: Command,
    stdin: Option<Vec<u8>>,
    timeout: Duration,
    stop: Option<&dyn Fn() -> bool>,
) -> std::io::Result<Option<std::process::Output>> {
    use std::os::unix::process::CommandExt;
    cmd.stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    cmd.process_group(0);
    let mut child = cmd.spawn()?;
    let group = child.id() as i32;
    if let Some((mut pipe, data)) = child.stdin.take().zip(stdin) {
        std::thread::spawn(move || pipe.write_all(&data)); // ends with the command, or with the last holder of its stdin
    }
    let (out, err) = (drain(child.stdout.take()), drain(child.stderr.take()));
    let deadline = Instant::now() + timeout;
    let status = loop {
        if let Some(s) = child.try_wait()? {
            break Some(s);
        }
        if Instant::now() >= deadline || stop.is_some_and(|s| s()) {
            if stop.is_some() {
                interrupt(&mut child);
            }
            // SAFETY: killpg on the group this function started.
            unsafe { libc::killpg(group, libc::SIGKILL) };
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let Some(status) = status else { return Ok(None) };
    let (stdout, stderr) = (drained(&out), drained(&err));
    Ok(Some(std::process::Output { status, stdout, stderr }))
}

/// The processes that `of` started, and theirs.
fn started_by(of: &[i32]) -> Vec<i32> {
    let mut ps = Command::new("ps");
    ps.args(["-axo", "pid=,ppid="]);
    let listed = run(ps, None, TIMEOUT).ok().flatten().map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
    let pairs: Vec<(i32, i32)> = listed
        .iter()
        .flat_map(|l| l.lines())
        .filter_map(|l| {
            let mut w = l.split_whitespace().map(|n| n.parse().ok());
            Some((w.next()??, w.next()??))
        })
        .collect();
    let mut all = of.to_vec();
    while let Some(&(pid, _)) = pairs.iter().find(|(pid, parent)| all.contains(parent) && !all.contains(pid)) {
        all.push(pid);
    }
    all.split_off(of.len())
}

/// Ctrl+C for a command that leads its own group, and for what it started outside that group. What is left after five
/// seconds outside the group is killed here, the group itself by the caller.
fn interrupt(child: &mut std::process::Child) {
    let group = child.id() as i32;
    // SAFETY: only processes this command started get a signal; signal 0 sends none.
    let alive = |pid: i32| unsafe { libc::kill(pid, 0) } == 0;
    let mut others = started_by(&[group]);
    unsafe { libc::killpg(group, libc::SIGINT) };
    for pid in others.iter().filter(|p| unsafe { libc::getpgid(**p) } != group) {
        unsafe { libc::kill(*pid, libc::SIGINT) };
    }
    let until = Instant::now() + Duration::from_secs(5);
    while Instant::now() < until && (child.try_wait().is_ok_and(|s| s.is_none()) || others.iter().any(|p| alive(*p))) {
        std::thread::sleep(Duration::from_millis(20));
    }
    others.retain(|p| alive(*p));
    others.extend(started_by(&others));
    for pid in others {
        unsafe { libc::kill(pid, libc::SIGKILL) };
    }
}

fn is_exec(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    p.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// Git works. /usr/bin/git is Apple's stub, which opens an installer dialog if run, so it is only asked about.
fn git_ready_with(found: Option<PathBuf>, darwin: bool) -> bool {
    // Linux's /usr/bin/git is git itself.
    if found.as_deref().is_some_and(|f| f != Path::new("/usr/bin/git") || !darwin) {
        return true;
    }
    let mut cmd = Command::new("xcode-select");
    cmd.arg("-p");
    matches!(run(cmd, None, TIMEOUT), Ok(Some(o)) if o.status.success())
}

/// Git works (Apple's stub is only asked about, never run).
pub fn git_ready() -> bool {
    let found =
        std::env::var_os("PATH").and_then(|p| std::env::split_paths(&p).map(|d| d.join("git")).find(|f| is_exec(f)));
    git_ready_with(found, cfg!(target_os = "macos"))
}

/// Exit 0 either way for these two: their words say it. Read in memory and dropped (they can name the account).
fn signed_out_words(name: &str) -> Option<Regex> {
    match name {
        "opencode" => Some(Regex::new(r"\b0 credentials").unwrap()),
        "cursor" => Some(Regex::new(r"(?i)not logged in").unwrap()),
        _ => None,
    }
}

fn signed_in(path: &Path, name: &str) -> bool {
    let Some(args) = STATUS.iter().find(|(n, _)| *n == name).and_then(|(_, a)| *a) else {
        // Antigravity has no way to ask: its first run signs in, in its own terminal.
        return name == "antigravity" || GEMINI_SIGNIN.iter().any(|f| Path::new(&expanduser(f)).exists());
    };
    let mut cmd = Command::new(path);
    cmd.args(args);
    if let Some(words) = signed_out_words(name) {
        cmd.env("NO_COLOR", "1");
        return match run(cmd, None, TIMEOUT) {
            Ok(Some(o)) => !words.is_match(&format!(
                "{}{}",
                String::from_utf8_lossy(&o.stdout),
                String::from_utf8_lossy(&o.stderr)
            )),
            _ => true,
        };
    }
    match run(cmd, None, TIMEOUT) {
        Ok(Some(o)) => o.status.code() != Some(1),
        _ => true,
    }
}

/// `{git, agents: {name: {installed, signed_in, connected?, connect_command?}}}`.
fn status_with(paths: &BTreeMap<&str, Option<PathBuf>>) -> Value {
    // Side by side, so two hanging commands still answer in one timeout.
    let signed: BTreeMap<&str, bool> = std::thread::scope(|s| {
        let tasks: Vec<_> =
            paths.iter().map(|(n, p)| (*n, p.as_deref().map(|p| s.spawn(move || signed_in(p, n))))).collect();
        tasks.into_iter().map(|(n, t)| (n, t.is_some_and(|t| t.join().unwrap_or(false)))).collect()
    });
    let mut agents = Map::new();
    for (name, _) in STATUS {
        agents.insert(name.into(), json!({"installed": paths[name].is_some(), "signed_in": signed[name]}));
    }
    if let Some(agy) = &paths["antigravity"] {
        // its team tools come from Assieme's plugin, installed with the person's OK
        agents["antigravity"]["connected"] = json!(crate::antigravity::connected(agy));
        agents["antigravity"]["connect_command"] = json!(crate::antigravity::connect_command(agy));
    }
    json!({"git": git_ready(), "agents": agents})
}

/// Whether an agent of `kind` is installed and signed in now (a waiting agent starts once it is).
pub fn signed_in_now(kind: &str) -> bool {
    STATUS.iter().any(|(n, _)| *n == kind) && agent_path(program(kind)).is_some_and(|p| signed_in(&p, kind))
}

pub fn status() -> Value {
    let paths = STATUS.iter().map(|(n, _)| (*n, agent_path(program(n)))).collect();
    status_with(&paths)
}

/// Open Apple's own installer for the command line developer tools.
fn install_tools() -> Value {
    let mut cmd = Command::new("xcode-select");
    cmd.arg("--install");
    let _ = run(cmd, None, TIMEOUT);
    json!({"ok": true})
}

// --- turning a folder into a project ---------------------------------------------------------------------------------

/// What a save leaves out because it looks private, by name. The person can tick these for the agents' copies.
const PRIVATE: [&str; 9] =
    [".env", ".env.*", "*.pem", "*.key", "*.p12", "id_rsa*", "id_ed25519*", "credentials*", "secrets*"];
/// What a save leaves out because it was built, downloaded or made by the Mac.
const BUILT: [&str; 5] = ["node_modules", ".venv", "venv", "__pycache__", ".DS_Store"];
/// Folders of installed packages: a certificate or a test key in one came with the package.
const PACKAGES: [&str; 2] = ["site-packages", "vendor"];
const MAX_FILES: usize = 20000;
const LIST_TIMEOUT: Duration = Duration::from_secs(15);
/// Add and commit may run the person's hooks; just under the app's own 120 s.
const SAVE_TIMEOUT: Duration = Duration::from_secs(110);
/// What git leaves in its folder while a merge or similar is unfinished.
pub(crate) const UNFINISHED: [&str; 6] =
    ["MERGE_HEAD", "CHERRY_PICK_HEAD", "REVERT_HEAD", "BISECT_LOG", "rebase-merge", "rebase-apply"];
const ASSIEME_DIR: &str = ".assieme";
pub(crate) const FIRST_MESSAGE: &str = "First version, saved by Assieme";
pub(crate) const BEFORE_TEAM_MESSAGE: &str = "Saved by Assieme before starting a team";

fn exclude() -> impl Iterator<Item = &'static str> {
    PRIVATE.into_iter().chain(BUILT)
}

/// Whether the file or folder at `path` has a private name, as git matches the patterns on a Mac: in any case.
fn looks_private(path: &str) -> bool {
    let name = crate::util::file_name(path).to_lowercase();
    PRIVATE.iter().any(|p| match (p.strip_prefix('*'), p.strip_suffix('*')) {
        (Some(end), _) => name.ends_with(end),
        (_, Some(start)) => name.starts_with(start),
        _ => name == *p,
    })
}

fn real(path: &str) -> String {
    crate::quiet::real(&expanduser(path))
}

/// The home folder or `/`, by resolved path, so `~/`, a trailing slash and a symlink all count.
pub fn too_broad(project: &str) -> bool {
    let real_path = real(project);
    real_path == "/" || real_path == real("~")
}

/// Runs git; returns (stdout bytes, stderr text). Optional locks off, so a read never refreshes the index.
/// Not `worktree::git`: these reads keep locks off and may pass input on stdin, which that runner does not offer.
fn git(cwd: &str, args: &[&str], timeout: Duration, stdin: Option<Vec<u8>>) -> Result<(Vec<u8>, String), SetupError> {
    git_with(cwd, args, timeout, stdin, &[])
}

fn git_with(
    cwd: &str,
    args: &[&str],
    timeout: Duration,
    stdin: Option<Vec<u8>>,
    env: &[(&str, &str)],
) -> Result<(Vec<u8>, String), SetupError> {
    let mut cmd = Command::new("git");
    cmd.args(args).current_dir(cwd).env("GIT_OPTIONAL_LOCKS", "0").envs(env.iter().copied());
    let out = match run(cmd, stdin, timeout) {
        Ok(Some(o)) => o,
        Ok(None) => return Err(SetupError::TooLarge(TooLarge("Listing this folder took too long.".into()))),
        Err(e) => return Err(SetupError::failed(e.to_string())),
    };
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    if !out.status.success() {
        let words = stderr.trim();
        return Err(SetupError::failed(if words.is_empty() {
            format!("git {} failed.", args[0])
        } else {
            words.to_string()
        }));
    }
    Ok((out.stdout, stderr))
}

fn read(cwd: &str, args: &[&str]) -> Result<(Vec<u8>, String), SetupError> {
    git(cwd, args, LIST_TIMEOUT, None)
}

fn names(out: &[u8]) -> Vec<String> {
    out.split(|b| *b == 0).filter(|p| !p.is_empty()).map(|p| String::from_utf8_lossy(p).into_owned()).collect()
}

/// A question git answers by succeeding or failing: only a timeout is an error.
fn works(cwd: &str, args: &[&str]) -> Result<bool, SetupError> {
    match read(cwd, args) {
        Ok(_) => Ok(true),
        Err(e @ SetupError::TooLarge(_)) => Err(e),
        Err(_) => Ok(false),
    }
}

fn is_repo(project: &str) -> Result<bool, SetupError> {
    works(project, &["rev-parse", "--show-toplevel"])
}

fn has_commits(project: &str) -> Result<bool, SetupError> {
    works(project, &["rev-parse", "--verify", "--quiet", "HEAD"])
}

/// (git folder, this folder's path inside the repository, ending in `/` or empty).
fn repo_state(project: &str) -> Result<(String, String), SetupError> {
    let out = read(project, &["rev-parse", "--absolute-git-dir", "--show-prefix"])?.0;
    let text = String::from_utf8_lossy(&out).into_owned();
    let mut lines = text.split('\n');
    Ok((lines.next().unwrap_or("").to_string(), lines.next().unwrap_or("").to_string()))
}

/// Paths `git status --porcelain -z` reports inside this folder, relative to it, leaving out .assieme/.
fn changed_files(project: &str, untracked: &str) -> Result<Vec<String>, SetupError> {
    let prefix = repo_state(project)?.1;
    let out = read(project, &["status", "--porcelain", "-z", &format!("--untracked-files={untracked}"), "--", "."])?.0;
    let (mut paths, mut skip) = (vec![], false);
    for e in names(&out) {
        if skip {
            // the old name of a rename or copy
            skip = false;
            continue;
        }
        skip = e.starts_with(['R', 'C']);
        let path: String = e.chars().skip(3).collect();
        // status paths start at the repository's root
        paths.push(path.strip_prefix(&prefix).unwrap_or(&path).to_string());
    }
    Ok(paths.into_iter().filter(|p| p != ASSIEME_DIR && !p.starts_with(&format!("{ASSIEME_DIR}/"))).collect())
}

struct Plan {
    files: Vec<String>,
    left_out: Vec<String>,
    first: bool,
}

/// The one list of what a save commits, so the preview, the warning and the save cannot disagree.
/// Reads only: not even a .git, index or exclude file is written.
fn plan(project: &str) -> Result<Plan, SetupError> {
    if too_broad(project) {
        return Err(SetupError::TooLarge(TooLarge("This folder is too large.".into())));
    }
    let in_repo = is_repo(project)?;
    if in_repo {
        let gitdir = repo_state(project)?.0;
        let midway = UNFINISHED.iter().any(|m| Path::new(&gitdir).join(m).exists())
            || !read(project, &["ls-files", "-u"])?.0.is_empty();
        if midway {
            return Err(SetupError::Unfinished(Unfinished(
                "A git merge or similar is in progress in this folder. Finish it first, then come back.".into(),
            )));
        }
    }
    let exclude: Vec<&str> = exclude().flat_map(|p| ["-x", p]).collect();
    let scratch = tempfile::tempdir().map_err(|e| SetupError::failed(e.to_string()))?;
    let tmp = scratch.path().to_string_lossy().into_owned();
    let (where_, tracked): (Vec<String>, Vec<String>) = if in_repo {
        (vec![], changed_files(project, "no")?) // tracked files stay tracked whatever the exclusions say
    } else {
        let abs = std::path::absolute(project).map_err(|e| SetupError::failed(e.to_string()))?;
        read(&tmp, &["init", "-q", &tmp])?; // a throwaway repository
        (vec![format!("--git-dir={tmp}/.git"), format!("--work-tree={}", abs.display())], vec![])
    };
    let ls = |head: &[&str], tail: &[&str]| -> Result<Vec<String>, SetupError> {
        let mut args: Vec<&str> = where_.iter().map(String::as_str).collect();
        args.push("ls-files");
        args.extend(head);
        args.extend(&exclude);
        args.extend(tail);
        Ok(names(&read(project, &args)?.0))
    };
    let kept = ls(&["-o", "--exclude-standard"], &["-x", ".assieme/", "-z"])?;
    let left = ls(&["-o", "-i", "--directory"], &["-z"])?;
    let files: Vec<String> = tracked.into_iter().chain(kept).collect::<BTreeSet<_>>().into_iter().collect();
    if files.len() > MAX_FILES {
        return Err(SetupError::TooLarge(TooLarge("This folder has too many files.".into())));
    }
    let mut left_out: Vec<String> = left.iter().map(|p| p.trim_end_matches('/').to_string()).collect();
    left_out.sort();
    Ok(Plan { files, left_out, first: !in_repo || !has_commits(project)? })
}

pub fn folder_preview(project: &str) -> Result<Value, SetupError> {
    let plan = plan(&expanduser(project))?;
    let private: Vec<_> = plan
        .left_out
        .iter()
        .filter(|p| looks_private(p) && !p.split('/').any(|folder| PACKAGES.contains(&folder)))
        .collect();
    Ok(
        json!({"files": plan.files.len(), "sample": plan.files.iter().take(500).collect::<Vec<_>>(), "left_out": plan.left_out,
              "private": private, "empty": plan.files.is_empty(), "first": plan.first}),
    )
}

/// Keep what a save leaves out, and Assieme's own folder, out of git: lines in the repository's info/exclude.
pub(crate) fn add_exclusions(project: &str) -> Result<(), SetupError> {
    let out = read(project, &["rev-parse", "--git-path", "info/exclude"])?.0;
    let path = String::from_utf8_lossy(&out).trim().to_string();
    let path = if Path::new(&path).is_absolute() { PathBuf::from(path) } else { Path::new(project).join(path) };
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let have: Vec<&str> = text.lines().collect();
    let wanted = exclude().chain([".assieme/"]);
    let missing: Vec<&str> = wanted.filter(|p| !have.contains(p)).collect();
    if !missing.is_empty() {
        let io = |e: std::io::Error| SetupError::failed(e.to_string());
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(io)?;
        }
        let lead = if have.last().is_some_and(|l| !l.is_empty()) { "\n" } else { "" };
        let mut f = std::fs::OpenOptions::new().append(true).create(true).open(&path).map_err(io)?;
        f.write_all(format!("{lead}{}\n", missing.join("\n")).as_bytes()).map_err(io)?;
    }
    Ok(())
}

/// A git call that changes the repository. Killed for taking too long, git leaves .git/index.lock, which would fail
/// every later git command, so one that was not there before the call is removed.
fn write(
    project: &str,
    lock: &Path,
    args: &[&str],
    stdin: Option<Vec<u8>>,
    env: &[(&str, &str)],
) -> Result<Vec<u8>, SetupError> {
    let had = lock.exists();
    match git_with(project, args, SAVE_TIMEOUT, stdin, env) {
        Ok((out, _)) => Ok(out),
        Err(SetupError::TooLarge(_)) => {
            // only the timeout gives `git` this error
            if !had {
                let _ = std::fs::remove_file(lock);
            }
            Err(SetupError::failed("Saving took too long. Check for a slow git hook in this folder, then try again."))
        }
        Err(e) => Err(e),
    }
}

pub(crate) fn configured(project: &str, key: &str) -> bool {
    read(project, &["config", key]).is_ok_and(|(out, _)| !out.iter().all(u8::is_ascii_whitespace))
}

/// git init if needed, the exclusions, then the current version plus exactly the previewed files as one commit on
/// `assieme/start` (21 Dec): the person's branch, index and files stay as they are, and new copies start from it
/// (`worktree::base`). Safe to repeat after a failure.
pub fn folder_save(project: &str) -> Result<Value, SetupError> {
    folder_save_without(project, &[])
}

/// [`folder_save`] without these files; without any file left, as [`folder_leave_out`].
pub fn folder_save_without(project: &str, without: &[String]) -> Result<Value, SetupError> {
    let project = expanduser(project);
    let mut plan = plan(&project)?; // refuses a too-broad folder even if the app already checked
    let had = !plan.files.is_empty();
    plan.files.retain(|f| !without.contains(f));
    if had && plan.files.is_empty() {
        return folder_leave_out(&project);
    }
    if !plan.first && plan.files.is_empty() && crate::worktree::base(&project) != crate::worktree::START {
        return Ok(json!({"ok": true})); // nothing a save would commit, and no earlier save to replace
    }
    if !is_repo(&project)? {
        read(&project, &["init", "-q"])?;
    }
    add_exclusions(&project)?;
    // a separate index, so what the person staged stays staged and nothing of theirs is touched
    let index = Path::new(&repo_state(&project)?.0).join("assieme-start.index");
    let _ = std::fs::remove_file(&index);
    let index_s = index.to_string_lossy().into_owned();
    let (env, lock) = ([("GIT_INDEX_FILE", index_s.as_str())], PathBuf::from(format!("{index_s}.lock")));
    let head = has_commits(&project)?;
    let saved = (|| -> Result<String, SetupError> {
        if head {
            write(&project, &lock, &["read-tree", "HEAD"], None, &env)?;
        }
        if !plan.files.is_empty() {
            let names = plan.files.iter().map(|f| f.as_bytes().to_vec()).collect::<Vec<_>>().join(&0u8);
            // -A with a pathspec also stages deletions of those paths
            let args = ["--literal-pathspecs", "add", "-A", "--pathspec-from-file=-", "--pathspec-file-nul"];
            write(&project, &lock, &args, Some(names), &env)?;
        }
        let tree = String::from_utf8_lossy(&write(&project, &lock, &["write-tree"], None, &env)?).trim().to_string();
        let mut args: Vec<&str> = vec![];
        if !["user.name", "user.email"].iter().all(|k| configured(&project, k)) {
            args.extend(["-c", "user.name=Assieme", "-c", "user.email=assieme@localhost"]); // this one commit only
        }
        args.extend(["commit-tree", &tree]);
        if head {
            args.extend(["-p", "HEAD"]);
        } else if crate::worktree::base(&project) == crate::worktree::START {
            args.extend(["-p", crate::worktree::START]); // an earlier save's agents keep their shared history
        }
        args.extend(["-m", if plan.first { FIRST_MESSAGE } else { BEFORE_TEAM_MESSAGE }]);
        Ok(String::from_utf8_lossy(&write(&project, &lock, &args, None, &[])?).trim().to_string())
    })();
    let _ = std::fs::remove_file(&index);
    read(&project, &["update-ref", &format!("refs/heads/{}", crate::worktree::START), &saved?])?;
    Ok(json!({"ok": true, "branch": crate::worktree::START}))
}

/// New copies start from the last saved version, without the folder's unsaved files: an earlier save on `assieme/start`
/// goes. Copies already made keep theirs, as their own branches hold it.
pub fn folder_leave_out(project: &str) -> Result<Value, SetupError> {
    let project = expanduser(project);
    if !has_commits(&project)? {
        return Err(SetupError::failed(crate::newteam::NEEDS_SAVE));
    }
    read(&project, &["update-ref", "-d", &format!("refs/heads/{}", crate::worktree::START)])?;
    Ok(json!({"ok": true}))
}

fn folder_create(path: &str) -> Result<Value, SetupError> {
    let path = expanduser(path);
    if std::fs::symlink_metadata(&path).is_ok() {
        return Err(SetupError::failed("That folder already exists."));
    }
    std::fs::create_dir_all(&path).map_err(|e| {
        // The words without "(os error N)"
        let text = e.to_string();
        SetupError::failed(text.split(" (os error").next().unwrap_or(&text))
    })?;
    Ok(json!({"path": path}))
}

// --- install and sign-in terminals -----------------------------------------------------------------------------------

/// On every install and sign-in terminal; nothing else is ever stopped or read through setup.*.
const LABEL: &str = "assieme.setup";

/// The commands shown to the person are these strings, and these strings are what run (spec section 3).
pub(crate) fn agents() -> Value {
    // the older Cursor CLI, where only that is installed
    let old = agent_path("cursor-agent").is_some_and(|p| !p.ends_with("grok"));
    let grok = if old { "cursor-agent" } else { "grok" };
    json!({
        "claude": {"name": "Claude Code", "install": "curl -fsSL https://claude.ai/install.sh | bash",
                   "signin": "claude auth login", "status": "claude auth status"},
        "codex": {"name": "Codex", "install": "curl -fsSL https://chatgpt.com/codex/install.sh | CODEX_NON_INTERACTIVE=1 sh",
                  "signin": "codex login", "status": "codex login status"},
        "gemini": {"name": "Gemini CLI", "install": "npm install -g @google/gemini-cli", "signin": "gemini", "status": ""},
        "opencode": {"name": "OpenCode", "install": "npm install -g --allow-scripts=opencode-ai opencode-ai",
                     "signin": "opencode auth login", "status": "opencode auth list"},
        "cursor": {"name": "Grok Build", "install": "curl -fsSL https://x.ai/cli/unified/install.sh | bash",
                   "signin": format!("{grok} login"), "status": format!("{grok} status")},
        "antigravity": {"name": "Antigravity", "install": "curl -fsSL https://antigravity.google/cli/install.sh | bash",
                        "signin": "agy", "status": ""},
    })
}

/// One terminal per (agent, kind): pressing the button again reattaches to the one still running.
pub(crate) fn start(rt: &Runtime, agent: &str, kind: &str, command: &str) -> Result<Value, SetupError> {
    let value = format!("{agent}-{kind}");
    let labels = BTreeMap::from([(LABEL.to_string(), value.clone())]);
    for x in rt.list(&labels, false).map_err(|e| SetupError::failed(e.message))? {
        if x["state"] == "live" {
            return Ok(json!({"address": x["address"]}));
        }
    }
    let argv = ["/bin/sh".to_string(), "-c".to_string(), command.to_string()];
    let address = rt
        .start(&argv, &expanduser("~"), &labels, Some(&format!("setup-{value}")), None)
        .map_err(|e| SetupError::failed(e.message))?;
    Ok(json!({"address": address}))
}

fn known(agent: &str) -> Result<Value, SetupError> {
    agents().get(agent).cloned().ok_or_else(|| SetupError::failed("Unknown agent."))
}

fn quote(s: &str) -> String {
    shlex::try_quote(s).map_or_else(|_| s.to_string(), |q| q.into_owned())
}

fn install_agent(rt: &Runtime, agent: &str) -> Result<Value, SetupError> {
    let info = known(agent)?;
    let mut command = info["install"].as_str().unwrap_or("").to_string();
    if command.starts_with("npm ") {
        // nvm's npm and node aren't on a running core's PATH
        let Some(npm) = agent_path("npm") else {
            return Err(SetupError::failed(format!(
                "{} installs with npm, which comes with Node.js. Install Node.js first.",
                info["name"].as_str().unwrap_or("")
            )));
        };
        let dir = npm.parent().map_or(String::new(), |p| p.to_string_lossy().into_owned());
        command = format!("PATH={}:\"$PATH\" {command}", quote(&dir));
    }
    start(rt, agent, "install", &command)
}

/// The shown string with its program resolved to an absolute path: a running core keeps its old PATH.
fn signin_agent(rt: &Runtime, agent: &str) -> Result<Value, SetupError> {
    let info = known(agent)?;
    let Some(path) = agent_path(program(agent)) else {
        return Err(SetupError::failed(format!("{} isn't installed yet.", info["name"].as_str().unwrap_or(""))));
    };
    let signin = info["signin"].as_str().unwrap_or("");
    let mut words = vec![quote(&path.to_string_lossy())];
    words.extend(signin.split_once(' ').map(|(_, rest)| rest.to_string()));
    start(rt, agent, "signin", &words.join(" "))
}

/// How long a sign-in may wait for the person in the browser before it counts as timed out.
pub const SIGNIN_WAIT_S: u64 = 300;
/// When each sign-in terminal was opened, by address: a brain restart forgets it and the wait starts over.
static SIGNIN_STARTED: LazyLock<Mutex<BTreeMap<String, std::time::Instant>>> = LazyLock::new(Mutex::default);

/// Open a sign-in terminal for this kind (as `setup.signin_agent`) and remember when.
pub fn signin(rt: &Runtime, agent: &str) -> Result<Value, BrainError> {
    let got = signin_agent(rt, agent)?;
    let address = got["address"].as_str().unwrap_or("").to_string();
    lock(&SIGNIN_STARTED).entry(address).or_insert_with(std::time::Instant::now);
    Ok(got)
}

/// What a finished sign-in terminal's last lines say went wrong. The plan state shows only when the tool says so.
fn signin_words(screen: &str) -> (&'static str, String) {
    let plan = Regex::new(r"(?i)(plan|subscription)[^\n]{0,80}(not include|doesn.t include|does not include|upgrade|not available|required)|requires? an? (pro|max|plus|paid)").unwrap();
    let cancel = Regex::new(r"(?i)cancel|abort|interrupted|declined|denied").unwrap();
    let last = screen.lines().rev().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").chars().take(200).collect();
    let state = if plan.is_match(screen) {
        "no_plan"
    } else if cancel.is_match(screen) {
        "cancelled"
    } else {
        "failed"
    };
    (state, last)
}

/// The account the status command names, if it prints one; read in memory and only returned to the app.
fn signed_in_email(path: &Path, name: &str) -> Option<String> {
    let args = STATUS.iter().find(|(n, _)| *n == name).and_then(|(_, a)| *a)?;
    let mut cmd = Command::new(path);
    cmd.args(args).env("NO_COLOR", "1");
    let o = run(cmd, None, TIMEOUT).ok()??;
    let text = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    Regex::new(r"[\w.+-]+@[\w-]+(\.[\w-]+)+").unwrap().find(&text).map(|m| m.as_str().to_string())
}

/// A sign-in terminal's outcome: waiting, signed_in (with the account when the tool names it), cancelled,
/// timed_out, no_plan or failed, from the tool's own status command and the terminal's last lines.
pub fn signin_outcome(rt: &Runtime, agent: &str, address: &str) -> Value {
    let (state, email, detail) = match rt.get(address) {
        Ok(info) if info["state"] == "live" => {
            let since = lock(&SIGNIN_STARTED).get(address).copied();
            match since.filter(|t| t.elapsed().as_secs() >= SIGNIN_WAIT_S) {
                Some(_) => ("timed_out", None, String::new()),
                None => ("waiting", None, String::new()),
            }
        }
        _ => match agent_path(program(agent)) {
            Some(path) if signed_in(&path, agent) => ("signed_in", signed_in_email(&path, agent), String::new()),
            Some(_) => {
                let (state, last) = signin_words(&rt.read(address, 30).unwrap_or_default());
                (state, None, last)
            }
            None => ("failed", None, "It isn't installed.".to_string()),
        },
    };
    json!({"state": state, "email": email, "detail": detail})
}

/// The terminal, or None if it is gone. Anything not started for setup is refused: the address comes from the app.
fn setup_terminal(rt: &Runtime, address: &str) -> Result<Option<Value>, SetupError> {
    let Ok(info) = rt.get(address) else { return Ok(None) };
    if !info["labels"].as_object().is_some_and(|l| l.contains_key(LABEL)) {
        return Err(SetupError::failed("That is not a setup terminal."));
    }
    Ok(Some(info))
}

fn terminal_state(rt: &Runtime, address: &str) -> Result<Value, SetupError> {
    let live = setup_terminal(rt, address)?.is_some_and(|i| i["state"] == "live");
    Ok(json!(if live { "running" } else { "finished" }))
}

/// (done, total) from an installer's last lines: "38 of 61 MB", "38.2MB/61MB" or "40%" (out of 100), the latest one.
pub fn progress_words(screen: &str) -> Option<(f64, f64)> {
    let bytes = Regex::new(r"(?i)(\d+(?:\.\d+)?)\s*([kmg]i?b)?\s*(?:/|of)\s*(\d+(?:\.\d+)?)\s*([kmg]i?b)\b").unwrap();
    let unit = |u: Option<&str>| match u.map(|u| u.to_lowercase().chars().next()) {
        Some(Some('k')) => 1e3,
        Some(Some('g')) => 1e9,
        _ => 1e6,
    };
    let sized = bytes.captures_iter(screen).last().and_then(|c| {
        let total_unit = unit(c.get(4).map(|m| m.as_str()));
        let done_unit = c.get(2).map_or(total_unit, |m| unit(Some(m.as_str())));
        let (done, total) = (c[1].parse::<f64>().ok()? * done_unit, c[3].parse::<f64>().ok()? * total_unit);
        (total > 0.0 && done <= total).then_some((c.get(0)?.end(), done, total))
    });
    let pct = Regex::new(r"(\d{1,3}(?:\.\d+)?)\s?%").unwrap();
    let percent = pct.captures_iter(screen).last().and_then(|c| {
        let p = c[1].parse::<f64>().ok().filter(|p| *p <= 100.0)?;
        Some((c.get(0)?.end(), p, 100.0))
    });
    // the one written last wins
    [sized, percent].into_iter().flatten().max_by_key(|(at, ..)| *at).map(|(_, d, t)| (d, t))
}

/// When each install was first seen with progress, by address, for the time left.
static PROGRESS_SEEN: LazyLock<Mutex<BTreeMap<String, (std::time::Instant, f64)>>> = LazyLock::new(Mutex::default);

/// "Downloading Claude Code 38 of 61 MB, about 30 s left": `{done, total, eta_s}` read from the install terminal's
/// screen; nulls while the installer shows no amounts.
fn install_progress(rt: &Runtime, address: &str) -> Result<Value, SetupError> {
    setup_terminal(rt, address)?;
    let Some((done, total)) = progress_words(&rt.read(address, 30).unwrap_or_default()) else {
        return Ok(json!({"done": null, "total": null, "eta_s": null}));
    };
    let mut seen = lock(&PROGRESS_SEEN);
    let (since, first) = *seen.entry(address.to_string()).or_insert((std::time::Instant::now(), done));
    let rate = (done - first) / since.elapsed().as_secs_f64().max(0.001);
    let eta = (rate > 0.0 && since.elapsed().as_secs() >= 2).then(|| ((total - done) / rate).round() as i64);
    Ok(json!({"done": done.round() as i64, "total": total.round() as i64, "eta_s": eta}))
}

fn install_stop(rt: &Runtime, address: &str) -> Result<Value, SetupError> {
    if setup_terminal(rt, address)?.is_some_and(|i| i["state"] == "live") {
        rt.kill(address).map_err(|e| SetupError::failed(e.message))?;
    }
    Ok(json!({"ok": true}))
}

fn container_status(agent: &str) -> Result<Value, SetupError> {
    known(agent)?;
    Ok(crate::container::state(agent))
}

/// Download and build: in a setup terminal, like an install, so it can be watched and survives the app.
fn container_build(rt: &Runtime, agent: &str) -> Result<Value, SetupError> {
    known(agent)?;
    start(rt, agent, "container", &crate::container::build_command(agent).map_err(|e| SetupError::failed(e.0))?)
}

/// Open Docker Desktop, which starts its engine. Never installs anything.
fn container_open() -> Value {
    let mut cmd = Command::new("open");
    cmd.args(["-a", "Docker"]);
    let _ = run(cmd, None, TIMEOUT);
    json!({"ok": true})
}

/// The `setup.*` methods.
pub fn handlers(rt: Runtime) -> Handlers {
    let table: [(&'static str, Method<Runtime>); 16] = [
        ("setup.commands", |_, _| Ok(agents())),
        ("setup.install_agent", |r, p| Ok(install_agent(r, arg(p, "agent")?)?)),
        ("setup.signin_agent", |r, p| signin(r, arg(p, "agent")?)),
        ("setup.terminal_state", |r, p| Ok(terminal_state(r, arg(p, "address")?)?)),
        ("setup.install_stop", |r, p| Ok(install_stop(r, arg(p, "address")?)?)),
        ("setup.install_progress", |r, p| Ok(install_progress(r, arg(p, "address")?)?)),
        ("setup.connect_antigravity", |r, _| Ok(crate::antigravity::connect(r)?)),
        ("setup.status", |_, _| Ok(status())),
        ("setup.signin_outcome", |r, p| Ok(signin_outcome(r, arg(p, "agent")?, arg(p, "address")?))),
        ("setup.install_tools", |_, _| Ok(install_tools())),
        ("setup.folder_preview", |_, p| Ok(folder_preview(arg(p, "project")?)?)),
        ("setup.folder_save", |_, p| {
            let project = arg(p, "project")?;
            if p["leave_out"] == true {
                return Ok(folder_leave_out(project)?);
            }
            let files = p["without"].as_array().into_iter().flatten();
            let without: Vec<String> = files.filter_map(|f| f.as_str().map(String::from)).collect();
            Ok(folder_save_without(project, &without)?)
        }),
        ("setup.folder_create", |_, p| Ok(folder_create(arg(p, "path")?)?)),
        ("container.status", |_, p| Ok(container_status(arg(p, "agent")?)?)),
        ("container.build", |r, p| Ok(container_build(r, arg(p, "agent")?)?)),
        ("container.open", |_, _| Ok(container_open())),
    ];
    on_all(&Arc::new(rt), table)
}

#[cfg(test)]
mod tests;
