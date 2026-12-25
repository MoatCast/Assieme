//! One git worktree per role, under <project>/.assieme/worktrees/<role>. Uses the git command.
//!
//! A role that runs in a container gets a clone at that path instead: a worktree's `.git` points into the project's
//! own, and the container could write hooks there that later run on the Mac. Its commits come back with `sync`.
use crate::prelude::*;
use crate::util;
use std::ffi::OsStr;
use std::process::Output;

#[derive(Debug, Clone, PartialEq)]
pub struct WorktreeError {
    pub message: String,
    pub detail: String,
}

impl WorktreeError {
    fn new(message: impl Into<String>, detail: impl Into<String>) -> WorktreeError {
        WorktreeError { message: message.into(), detail: detail.into() }
    }
}

impl std::fmt::Display for WorktreeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl From<WorktreeError> for BrainError {
    fn from(e: WorktreeError) -> BrainError {
        BrainError { message: e.message, detail: Some(e.detail).filter(|d| !d.is_empty()) }
    }
}

pub(crate) fn real(path: &str) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| PathBuf::from(path))
}

const CLONES: &str = "/.assieme/worktrees/";

/// The container agent's copy `path` is in: <project>/.assieme/worktrees/<name>, unless the project's own git lists that
/// folder as a worktree. The folder's own contents never decide it: the container can rewrite all of them.
pub fn clone_root(path: &str) -> Option<PathBuf> {
    let found = |p: &str| {
        let i = p.find(CLONES)?;
        let name = p[i + CLONES.len()..].split('/').next().filter(|n| !["", ".", ".."].contains(n))?;
        Some((p[..i].to_string(), PathBuf::from(format!("{}{CLONES}{name}", &p[..i]))))
    };
    let (project, root) = found(path).or_else(|| found(&real(path).to_string_lossy()))?;
    if !root.is_dir() {
        return None;
    }
    // plain git in the project, which the container cannot write; a failed list counts the folder as a copy
    let list = std::process::Command::new("git")
        .args(["-C", &project, "worktree", "list", "--porcelain"])
        .stdin(std::process::Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    let me = real(&root.to_string_lossy());
    let listed = list.lines().filter_map(|l| l.strip_prefix("worktree ")).any(|w| real(w) == me);
    (!listed).then_some(root)
}

/// A container agent's copy: a repository of its own at <project>/.assieme/worktrees/<role>.
pub fn is_clone(path: &str) -> bool {
    clone_root(path).is_some()
}

/// `git -C cwd args`; in a container agent's copy, only with the brain's own settings (see `clone_git`).
pub fn git(cwd: &str, args: &[&str]) -> std::io::Result<Output> {
    git_env(cwd, args, &[])
}

/// [`git`] with these variables set.
pub fn git_env(cwd: &str, args: &[&str], env: &[(&str, &OsStr)]) -> std::io::Result<Output> {
    let (mut cmd, _shadow) = git_command(cwd, args, env)?;
    cmd.output()
}

/// [`git`] stopped, with its whole process group, when it runs past `limit` (a hook or a prompt can hang for ever).
pub fn git_within(cwd: &str, args: &[&str], limit: std::time::Duration) -> std::io::Result<Output> {
    within(cwd, args, &[], limit)
}

pub(crate) fn within(
    cwd: &str,
    args: &[&str],
    env: &[(&str, &OsStr)],
    limit: std::time::Duration,
) -> std::io::Result<Output> {
    let (cmd, _shadow) = git_command(cwd, args, env)?;
    crate::setup::run(cmd, None, limit)?.ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            format!("git took longer than {} seconds and was stopped.", limit.as_secs()),
        )
    })
}

/// The command, and for a container copy the throwaway git folder it uses, which must live until the command ends.
type Prepared = (std::process::Command, Option<tempfile::TempDir>);

fn git_command(cwd: &str, args: &[&str], env: &[(&str, &OsStr)]) -> std::io::Result<Prepared> {
    if let Some(root) = clone_root(cwd) {
        return clone_git(&root, cwd, args, env);
    }
    let mut cmd = std::process::Command::new("git");
    cmd.arg("-C").arg(cwd).args(args).envs(env.iter().copied()).stdin(std::process::Stdio::null());
    Ok((cmd, None))
}

/// What review, launch and herdr run in an agent's folder; `checkout` only with `--`.
const IN_CLONE: &[&str] = &[
    "rev-parse",
    "branch",
    "status",
    "diff",
    "log",
    "show",
    "ls-files",
    "update-index",
    "checkout",
    "for-each-ref",
    "cat-file",
    "write-tree",
    "count-objects",
];

const NOT_OURS: &str = "This agent's copy isn't one Assieme made, so Assieme won't run git in it.";

/// Git in a container agent's copy, reading none of its settings: a throwaway git folder (`shadow`) holds the brain's
/// own config and points at the copy's objects, index and work tree. A `.git` swapped for a link after the checks can
/// redirect index writes but never runs a command: config and hooks live only in the throwaway folder.
fn clone_git(root: &Path, cwd: &str, args: &[&str], env: &[(&str, &OsStr)]) -> std::io::Result<Prepared> {
    let command = args.first().copied().unwrap_or("");
    if !IN_CLONE.contains(&command) || (command == "checkout" && !args.contains(&"--")) {
        return Err(std::io::Error::other(format!("Assieme doesn't run git {command} in a container agent's copy.")));
    }
    let index = root.join(".git").join("index");
    if std::fs::symlink_metadata(&index).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(std::io::Error::other(NOT_OURS));
    }
    let project = root.ancestors().nth(3).unwrap_or(root).to_string_lossy().into_owned();
    let tmp = shadow(root, &project)?;
    let mut all = vec![command];
    if ["status", "diff"].contains(&command) {
        // a submodule the container planted has its own config; only this flag keeps git out of it
        all.push("--ignore-submodules=all");
    }
    all.extend(&args[1..]);
    let mut cmd = std::process::Command::new("git");
    cmd.arg("-C")
        .arg(cwd)
        .arg(format!("--git-dir={}", tmp.path().display()))
        .arg(format!("--work-tree={}", root.display()))
        .args(all)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_INDEX_FILE", root.join(".git").join("index"))
        // the caller's env is applied last and may override GIT_INDEX_FILE (ladder evidence does so by design)
        .envs(env.iter().copied())
        .stdin(std::process::Stdio::null());
    Ok((cmd, Some(tmp)))
}

fn real_dir(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir())
}

/// A regular file the container may have written, never through a link, at most 1 MiB.
fn read_small(p: &Path) -> Option<Vec<u8>> {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    // O_NONBLOCK: a planted FIFO must not hang the brain
    let f = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(p).ok()?;
    if !f.metadata().ok()?.is_file() {
        return None;
    }
    let mut out = vec![];
    f.take(1 << 20).read_to_end(&mut out).ok()?;
    Some(out)
}

fn is_id(s: &str) -> bool {
    matches!(s.len(), 40 | 64) && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The object id ref `name` holds in `git_dir`: its loose file, else its line in packed-refs.
fn read_ref(git_dir: &Path, name: &str) -> Option<String> {
    let loose = read_small(&git_dir.join(name)).map(|b| String::from_utf8_lossy(&b).trim().to_string());
    if let Some(id) = loose.filter(|id| is_id(id)) {
        return Some(id);
    }
    let packed = read_small(&git_dir.join("packed-refs"))?;
    String::from_utf8_lossy(&packed)
        .lines()
        .find_map(|l| l.split_once(' ').filter(|(id, n)| *n == name && is_id(id)).map(|(id, _)| id.to_string()))
}

/// A throwaway git folder for the copy at `root`: the brain's own config, the copy's HEAD, the ref it names, the
/// copy's objects as an alternate and its info/exclude. Nothing else of the copy's is read; HEAD's ref is the only ref.
fn shadow(root: &Path, project: &str) -> std::io::Result<tempfile::TempDir> {
    let not_ours = || std::io::Error::other(NOT_OURS);
    let git = root.join(".git");
    if !real_dir(&git) || !real_dir(&git.join("objects")) {
        return Err(not_ours());
    }
    let head = read_small(&git.join("HEAD")).ok_or_else(not_ours)?;
    let head = String::from_utf8_lossy(&head).trim().to_string();
    let named = match head.strip_prefix("ref: ") {
        Some(name) => {
            let branch = name.strip_prefix("refs/heads/").unwrap_or("");
            let fine = |c: char| c.is_ascii_alphanumeric() || "._/-".contains(c);
            if branch.is_empty() || branch.contains("..") || !branch.chars().all(fine) {
                return Err(not_ours());
            }
            Some(name)
        }
        None if is_id(&head) => None,
        None => return Err(not_ours()),
    };
    let tmp = tempfile::tempdir()?;
    let sha256 = run(project, &["config", "--get", "extensions.objectformat"]).out == "sha256";
    let (version, extensions) = if sha256 { (1, "[extensions]\n\tobjectformat = sha256\n") } else { (0, "") };
    let config = format!(
        "[core]\n\trepositoryformatversion = {version}\n\tbare = false\n\tfsmonitor = false\n\thooksPath = /dev/null\n\
         \tuntrackedCache = false\n\tquotePath = false\n[diff]\n\tignoreSubmodules = all\n{extensions}"
    );
    let dir = tmp.path();
    std::fs::write(dir.join("config"), config)?;
    std::fs::write(dir.join("HEAD"), format!("{head}\n"))?;
    if let Some(name) = named {
        // a branch with no commits yet has no ref file
        if let Some(id) = read_ref(&git, name) {
            let file = dir.join(name);
            std::fs::create_dir_all(file.parent().unwrap_or(dir))?;
            std::fs::write(file, format!("{id}\n"))?;
        }
    }
    std::fs::create_dir_all(dir.join("refs"))?;
    std::fs::create_dir_all(dir.join("objects").join("info"))?;
    let objects = std::path::absolute(git.join("objects"))?;
    std::fs::write(dir.join("objects/info/alternates"), format!("{}\n", objects.display()))?;
    std::fs::create_dir_all(dir.join("info"))?;
    if let Some(text) = read_small(&git.join("info").join("exclude")) {
        std::fs::write(dir.join("info").join("exclude"), text)?;
    }
    Ok(tmp)
}

/// A git call's outcome: did it succeed, what it printed (trimmed) and what it said on stderr (trimmed).
pub struct Git {
    pub ok: bool,
    pub out: String,
    pub err: String,
}

/// `git` with its answer read; a git that cannot start is a failed call.
pub fn run(cwd: &str, args: &[&str]) -> Git {
    match git(cwd, args) {
        Ok(o) => Git {
            ok: o.status.success(),
            out: String::from_utf8_lossy(&o.stdout).trim().to_string(),
            err: String::from_utf8_lossy(&o.stderr).trim().to_string(),
        },
        Err(e) => Git { ok: false, out: String::new(), err: e.to_string() },
    }
}

/// The branch `setup::folder_save` saves a folder's unsaved files on.
pub const START: &str = "assieme/start";

/// What a new copy starts from: `assieme/start` when it holds the current version plus the files saved for this
/// start (its parent is HEAD, and the folder still has some of those edits), or the first version while the branch has
/// none; otherwise the current version.
pub fn base(project: &str) -> &'static str {
    let rev = |r: &str| Some(run(project, &["rev-parse", "--verify", "--quiet", r])).filter(|o| o.ok).map(|o| o.out);
    match (rev(&format!("refs/heads/{START}^{{commit}}")), rev("HEAD^{commit}")) {
        (None, _) => "HEAD",
        (Some(_), None) => START,
        (Some(_), Some(head)) if rev(&format!("refs/heads/{START}^")).as_ref() == Some(&head) => {
            if thrown_away(project) { "HEAD" } else { START }
        }
        _ => "HEAD",
    }
}

/// Whether the folder no longer has a change in any file saved on assieme/start: the person threw those edits away,
/// and a new copy must not bring them back. False when git can't tell.
fn thrown_away(project: &str) -> bool {
    let names = |args: &[&str], skip: usize| -> Option<BTreeSet<String>> {
        let o = git(project, args).ok().filter(|o| o.status.success())?;
        let out = String::from_utf8_lossy(&o.stdout).into_owned();
        Some(out.split('\0').filter_map(|e| e.get(skip..)).filter(|f| !f.is_empty()).map(String::from).collect())
    };
    let start = format!("refs/heads/{START}");
    let saved = names(&["diff", "--name-only", "--no-renames", "-z", "HEAD", &start], 0);
    // "XY path": the two letters and the space go
    let changed = names(&["status", "--porcelain=v1", "--no-renames", "--untracked-files=all", "-z"], 3);
    saved.zip(changed).is_some_and(|(saved, changed)| saved.is_disjoint(&changed))
}

pub fn check_repo(project: &str) -> Result<(), WorktreeError> {
    if !run(project, &["rev-parse", "--show-toplevel"]).ok {
        return Err(WorktreeError::new(
            format!(
                "{} isn't set up to keep versions yet. Choose it in New team to set it up.",
                util::file_name(project)
            ),
            "",
        ));
    }
    if !run(project, &["rev-parse", "--verify", "--quiet", "HEAD"]).ok && base(project) != START {
        return Err(WorktreeError::new(
            format!(
                "{} has no saved version yet. Choose it in New team to save a first version.",
                util::file_name(project)
            ),
            "",
        ));
    }
    Ok(())
}

/// Keep a file Assieme writes out of every commit: one line in the repository's own info/exclude.
pub fn exclude(project: &str, line: &str) {
    let (path, flags) = match clone_root(project) {
        Some(root) => {
            // a container agent's copy: written directly, never through a link it planted
            let info = root.join(".git").join("info");
            if !real_dir(&root.join(".git")) {
                return;
            }
            let _ = std::fs::create_dir(&info);
            if !real_dir(&info) {
                return;
            }
            (info.join("exclude"), libc::O_NOFOLLOW | libc::O_NONBLOCK)
        }
        None => {
            let rel = run(project, &["rev-parse", "--git-path", "info/exclude"]).out;
            if rel.is_empty() {
                return;
            }
            let path = Path::new(project).join(&rel); // an absolute path stays as it is
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            (path, 0)
        }
    };
    let text = if flags == 0 {
        std::fs::read_to_string(&path).unwrap_or_default()
    } else {
        read_small(&path).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default()
    };
    let lines: Vec<&str> = text.lines().collect();
    if lines.contains(&line) {
        return;
    }
    let lead = if lines.last().is_some_and(|l| !l.is_empty()) { "\n" } else { "" };
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).custom_flags(flags).open(&path)
        && f.metadata().is_ok_and(|m| m.is_file())
    {
        let _ = writeln!(f, "{lead}{line}");
    }
}

/// The branch an agent's work started from, kept in the project's own git config under the agent's branch, so
/// `git branch -D` removes it too. Review compares with it and merges into it.
pub fn started_from(project: &str, branch: &str) -> Option<String> {
    Some(run(project, &["config", "--get", &format!("branch.{branch}.assieme-base")]).out).filter(|b| !b.is_empty())
}

pub fn set_started_from(project: &str, branch: &str, base: &str) {
    let r = run(project, &["config", &format!("branch.{branch}.assieme-base"), base]);
    if !r.ok {
        eprintln!("brain: {project}: couldn't note that {branch} started from {base}: {}", r.err);
    }
}

/// A new branch made from HEAD, or from the files saved on top of it (`START`), started from the branch the person has
/// open; a detached HEAD has none.
fn note_start(project: &str, branch: &str) {
    let open = run(project, &["branch", "--show-current"]).out;
    if !open.is_empty() {
        set_started_from(project, branch, &open);
    }
}

/// Where the role works.
pub fn folder(team: &Team, role: &Role) -> String {
    let path = format!("{}/.assieme/worktrees/{}", team.project, role.name);
    if role.checkout == "read-only" { path } else { own_folder(path, &team.name) }
}

/// `path`, an agent's copy, or one with the team in its name while another team's agent of this name has that one. Once
/// made it stays this agent's, also after the other copy has gone.
pub fn own_folder(path: String, team_name: &str) -> String {
    let own = format!("{path}@{team_name}");
    let head = |p: &str| {
        let git = Path::new(p).join(".git");
        let dir = match std::fs::read_to_string(&git) {
            Ok(link) => PathBuf::from(link.trim().strip_prefix("gitdir: ")?), // a worktree; a container's copy has a folder
            Err(_) => git,
        };
        std::fs::read_to_string(dir.join("HEAD")).ok()
    };
    let others = |h: String| {
        h.trim()
            .strip_prefix("ref: refs/heads/assieme/")
            .and_then(|b| b.split_once('/'))
            .is_some_and(|(team, _)| team != team_name)
    };
    if Path::new(&own).is_dir() || head(&path).is_some_and(others) { own } else { path }
}

/// A brought-over role's own folder (step 30), while it is still there.
fn kept(role: &Role) -> Option<&str> {
    role.worktree.as_deref().filter(|w| !w.is_empty() && Path::new(w).is_dir())
}

const TOOL_PATHS: &[(&str, &str)] = &[
    ("/conductor/", "Conductor"),
    ("/.conductor/", "Conductor"),
    ("/.claude-squad/", "Claude Squad"),
    ("/vibe-kanban/", "Vibe Kanban"),
    ("/.vibe-kanban-workspaces/", "Vibe Kanban"),
];

/// The tool a brought-over folder belongs to, from where it is; None when the path doesn't say.
pub fn tool_name(folder: &str) -> Option<&'static str> {
    let with_end = format!("{folder}/");
    TOOL_PATHS.iter().find(|(part, _)| with_end.contains(part)).map(|(_, name)| *name)
}

/// The branch the role works on: the one it was brought over with while its folder is there, else Assieme's.
pub fn branch_of(team: &Team, role: &Role) -> String {
    match &role.branch {
        Some(b) if kept(role).is_some() && !b.is_empty() => b.clone(),
        _ => format!("assieme/{}/{}", team.name, role.name),
    }
}

/// The main checkout that `git rev-parse --git-common-dir`'s answer belongs to; None for a repository without one
/// above it (a bare one, a submodule). Callers ask git themselves: their time limits, container guard and fallback
/// differ.
pub fn checkout_of(common_dir: &str) -> Option<String> {
    (util::base_name(common_dir) == ".git").then(|| util::dir_name(common_dir))
}

fn same_repo(project: &str, path: &str) -> bool {
    let common = |p: &str| run(p, &["rev-parse", "--path-format=absolute", "--git-common-dir"]);
    let (a, b) = (common(project), common(path));
    a.ok && b.ok && real(&a.out) == real(&b.out)
}

fn failed(name: &str, args: &[&str], r: &Git) -> WorktreeError {
    WorktreeError::new(format!("Assieme couldn't make {name}'s copy."), format!("git {}\n{}", args.join(" "), r.err))
}

/// Copies the private files the person ticked at setup from `project` into an agent's copy, where git must ignore them:
/// then no agent's `git add` takes one. A folder brings the files in it. A file that is in the copy already stays as it
/// is, and one gone from the project is passed over. For a copy no container has run in: it reads the copy's settings.
pub fn copy_private(project: &str, copy: &str, files: &[String]) -> Result<(), WorktreeError> {
    if files.is_empty() {
        return Ok(());
    }
    let refused = |file: &str, why: &str| WorktreeError::new(format!("{file} {why}"), "");
    let away = "leads out of this project, so it can't be copied for the agents. Leave it out, then start again.";
    let odd = "isn't a plain file, so it can't be copied for the agents. Leave it out, then start again.";
    let inside = |f: &&String| Path::new(f).components().all(|c| matches!(c, std::path::Component::Normal(_)));
    if let Some(f) = files.iter().find(|f| !inside(f)) {
        return Err(refused(f, away));
    }
    crate::setup::add_exclusions(copy).map_err(|e| WorktreeError::new(BrainError::from(e).message, ""))?;
    let top = real(project);
    let prefix = run(project, &["rev-parse", "--show-prefix"]).out; // the project may be a folder in its repository
    for ticked in files {
        let Ok(real) = std::fs::canonicalize(top.join(ticked)) else { continue };
        if !real.starts_with(&top) {
            return Err(refused(ticked, away));
        }
        if !real.is_file() && !real.is_dir() {
            return Err(refused(ticked, odd)); // a pipe, which git doesn't list and a copy would wait on for ever
        }
        // the files themselves, also for a folder; a tracked one is in the copy already
        let listed = run(project, &["--literal-pathspecs", "ls-files", "-o", "-z", "--", ticked]);
        if !listed.ok {
            return Err(refused(ticked, away)); // behind a link
        }
        for file in listed.out.split('\0').filter(|f| !f.is_empty()) {
            let Ok(from) = std::fs::canonicalize(top.join(file)) else { continue };
            if !from.starts_with(&top) {
                return Err(refused(file, away));
            }
            let in_repo = format!("{prefix}{file}");
            let to = Path::new(copy).join(&in_repo);
            if std::fs::symlink_metadata(&to).is_ok() {
                continue;
            }
            if !from.is_file() {
                return Err(refused(file, odd));
            }
            // `./`, as a name can start with `:`
            let args = ["-C", copy, "check-ignore", "-q", "--", &format!("./{in_repo}")];
            let ignored = std::process::Command::new("git").args(args).stdin(std::process::Stdio::null()).status();
            if !ignored.is_ok_and(|s| s.success()) {
                let why = "isn't ignored by git in this project, so an agent could commit it. Add it to .gitignore, or \
                           leave it out, then start again.";
                return Err(refused(file, why));
            }
            let made = to.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::copy(&from, &to));
            if let Err(e) = made {
                let _ = std::fs::remove_file(&to); // half a file would count as there already
                return Err(WorktreeError::new(format!("{file} couldn't be copied for the agents."), e.to_string()));
            }
        }
    }
    Ok(())
}

/// The role's worktree path: created on first use, reused while clean, never reset. A brought-over role works in
/// its own folder as it is, uncommitted work included; when that folder has gone, it gets an Assieme copy that
/// starts from its branch.
pub fn ensure(team: &Team, role: &Role) -> Result<String, WorktreeError> {
    check_repo(&team.project)?;
    if let Some(kept) = kept(role) {
        if !same_repo(&team.project, kept) {
            return Err(WorktreeError::new(
                format!("{kept} isn't a copy of this project. Bring it over again from its own project."),
                "",
            ));
        }
        let now = run(kept, &["branch", "--show-current"]).out;
        if let Some(want) = role.branch.as_deref().filter(|b| !b.is_empty() && **b != now) {
            // Review would follow the old branch and miss the agent's commits
            let there = if now.is_empty() { "no branch" } else { &now };
            return Err(WorktreeError::new(
                format!(
                    "{} is on {there} now, not {want}. Switch it back, or bring it over again.",
                    util::file_name(kept)
                ),
                "",
            ));
        }
        return Ok(kept.to_string());
    }
    let path = folder(team, role);
    let branch = format!("assieme/{}/{}", team.name, role.name);
    let exists = |b: &str| run(&team.project, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{b}")]).ok;
    let start = match &role.branch {
        Some(b) if !b.is_empty() && !Path::new(&path).is_dir() && exists(b) => b.as_str(),
        _ => base(&team.project),
    };
    let private = team.private_files();
    exclude(&team.project, ".assieme/");
    if Path::new(&path).is_dir() {
        let top = run(&path, &["rev-parse", "--show-toplevel"]);
        if !top.ok || real(&top.out) != real(&path) {
            return Err(WorktreeError::new(
                format!("A folder is in the way of {}'s copy. Move it, then start again.", role.name),
                path,
            ));
        }
        let st = run(&path, &["status", "--porcelain"]);
        if !st.ok || (!st.out.is_empty() && !role.keep_changes && !as_prepared(role, &path)) {
            return Err(WorktreeError::new(
                format!(
                    "{}'s copy has changes that aren't saved yet. Save or remove them, then start again.",
                    role.name
                ),
                path,
            ));
        }
        // the folder has no team in its path: another team's role of the same name may have left it on its branch
        let now = run(&path, &["branch", "--show-current"]).out;
        if role.checkout != "read-only" && !role.container && now != branch {
            let there = if now.is_empty() { "no branch" } else { &now };
            return Err(WorktreeError::new(
                format!(
                    "{}'s copy is on {there}, another team's work. Rename this agent, or remove the old copy.",
                    role.name
                ),
                path,
            ));
        }
        // shortcut: a container's read-only copy stays at its first version, upgrade by fetching into the clone safely
        if role.checkout == "read-only" && !role.container && st.out.is_empty() {
            bring_up_to_date(team, role, &path)?;
        }
        fill_submodules(&team.project, &path); // a copy made before submodules were filled
        if !role.container {
            copy_private(&team.project, &path, &private)?; // ticked for this start, while the copy is from an earlier one
        }
        return Ok(path);
    }
    let read_only = role.checkout == "read-only";
    if role.container {
        let had = exists(&branch);
        let path = clone(&team.project, &path, &branch, read_only, &role.name)?;
        if let Err(e) = copy_private(&team.project, &path, &private) {
            // the next start makes a new one: this one would look ready without them
            let _ = std::fs::remove_dir_all(&path);
            if !read_only && !had {
                run(&team.project, &["branch", "-D", &branch]);
            }
            return Err(e);
        }
        return Ok(path);
    }
    let args: Vec<&str> = if read_only {
        vec!["worktree", "add", "--detach", &path, base(&team.project)]
    } else {
        if exists(&branch) {
            return Err(WorktreeError::new(
                format!(
                    "A copy named {branch} is left over from an earlier team. Rename this team, or remove the old copy."
                ),
                format!("git branch -D {branch}"),
            ));
        }
        vec!["worktree", "add", "-b", &branch, &path, start]
    };
    let r = run(&team.project, &args);
    if !r.ok {
        return Err(failed(&role.name, &args, &r));
    }
    if !read_only && ["HEAD", START].contains(&start) {
        note_start(&team.project, &branch);
    }
    fill_submodules(&team.project, &path);
    if let Err(e) = copy_private(&team.project, &path, &private) {
        // made a moment ago: a new start makes it again, with the team's setup script
        unmake(&team.project, &path, (!read_only).then_some(&branch));
        return Err(e);
    }
    Ok(path)
}

/// Takes a copy made a moment ago, before any agent worked in it, away again with its branch.
fn unmake(project: &str, path: &str, branch: Option<&String>) {
    run(project, &["worktree", "remove", "--force", path]);
    if let Some(branch) = branch {
        run(project, &["branch", "-D", branch]);
    }
}

/// The note in a copy's git folder of what `ensure_prepared` left changed in it.
fn prepared_note(copy: &str) -> Option<PathBuf> {
    let dir = run(copy, &["rev-parse", "--absolute-git-dir"]);
    dir.ok.then(|| Path::new(&dir.out).join("assieme-prepared"))
}

/// The commit a copy is at, what is staged in it, and the content of each changed file and each new one, as one hash.
fn changes_in(copy: &str) -> Option<String> {
    use sha1::{Digest, Sha1};
    // `--branch`: its line comes first, so no file's line loses its leading space
    let status = ["status", "--porcelain=v1", "-z", "--branch", "--no-renames", "--untracked-files=all"];
    let (status, index, head) = (run(copy, &status), run(copy, &["ls-files", "-s"]), run(copy, &["rev-parse", "HEAD"]));
    if ![&status, &index, &head].iter().all(|r| r.ok) {
        return None;
    }
    let reverting = run(copy, &["rev-parse", "--verify", "--quiet", "REVERT_HEAD"]).out;
    let mut all = Sha1::new();
    for part in [&head.out, &reverting, &index.out] {
        all.update(format!("{part}\0"));
    }
    for line in status.out.split('\0').skip(1).filter(|l| !l.is_empty()) {
        let path = Path::new(copy).join(line.get(3..)?);
        let held = match std::fs::symlink_metadata(&path) {
            Err(_) => "gone".into(),
            Ok(m) if m.is_symlink() => std::fs::read_link(&path).ok()?.to_string_lossy().into_owned().into_bytes(),
            Ok(m) if m.is_dir() => return None, // a repository of its own: what is in it can't be told
            Ok(_) => std::fs::read(&path).ok()?,
        };
        all.update(format!("{line}\0{}\0", held.len()));
        all.update(held);
    }
    Some(util::hex(&all.finalize()))
}

/// Whether the changes in a copy are only what `ensure_prepared` left for the agent's first task, and no agent was
/// handed that task yet (its brief drops it then).
fn as_prepared(role: &Role, copy: &str) -> bool {
    let noted = || std::fs::read_to_string(prepared_note(copy)?).ok();
    !role.container
        && role.brief.contains(crate::team::FIRST_TASK)
        && noted().is_some_and(|n| changes_in(copy).as_ref() == Some(&n))
}

/// `ensure` for an agent added to the team, then `prepare` in its copy: when that fails, a copy made here goes again.
/// What it leaves changed there is noted, so that a start that fails can be tried again.
pub(crate) fn ensure_prepared(
    team: &Team,
    role: &Role,
    prepare: &dyn Fn(&str) -> Result<(), BrainError>,
) -> Result<(), BrainError> {
    let made = !Path::new(&folder(team, role)).is_dir() && role.checkout != "read-only" && !role.container;
    let path = ensure(team, role)?;
    prepare(&path).inspect_err(|_| {
        if made {
            unmake(&team.project, &path, Some(&format!("assieme/{}/{}", team.name, role.name)));
        }
    })?;
    if !role.container
        && !run(&path, &["status", "--porcelain"]).out.is_empty()
        && let (Some(note), Some(changes)) = (prepared_note(&path), changes_in(&path))
    {
        let _ = std::fs::write(note, changes); // without it the next start refuses the copy, as any with changes
    }
    Ok(())
}

/// Whether a copy or branch of this name is left from an agent that was removed: a new agent would go on in it.
pub(crate) fn left_over(team: &Team, name: &str) -> bool {
    let role = Role { name: name.into(), ..Role::default() };
    let branch = format!("refs/heads/assieme/{}/{name}", team.name);
    Path::new(&folder(team, &role)).exists() || run(&team.project, &["rev-parse", "--verify", "--quiet", &branch]).ok
}

/// Moves a clean read-only copy to the version a new one would start from. One an agent runs in stays as it is, and an
/// agent back in its conversation only moves forward, never off other work it was reading.
fn bring_up_to_date(team: &Team, role: &Role, path: &str) -> Result<(), WorktreeError> {
    let want = run(&team.project, &["rev-parse", "--verify", &format!("{}^{{commit}}", base(&team.project))]).out;
    if want.is_empty() || run(path, &["rev-parse", "HEAD"]).out == want {
        return Ok(());
    }
    if role.keep_changes && !run(path, &["merge-base", "--is-ancestor", "HEAD", &want]).ok {
        return Ok(());
    }
    // when that can't be told, the copy counts as in use
    let here = real(path);
    if crate::status::running_cwds().is_none_or(|all| all.iter().any(|c| real(c).starts_with(&here))) {
        return Ok(());
    }
    let r = run(path, &["checkout", "--quiet", "--detach", &want]);
    if !r.ok {
        return Err(WorktreeError::new(
            format!("Assieme couldn't bring {}'s copy up to the project's current version.", role.name),
            r.err,
        ));
    }
    update_submodules(&team.project, path, true);
    Ok(())
}

/// A new copy for an agent whose copy is gone, on its own branch when that is still there. Its path.
pub fn check_out_again(team: &Team, role: &Role) -> Result<String, WorktreeError> {
    let (path, branch) = (folder(team, role), branch_of(team, role));
    if Path::new(&path).exists() || role.container {
        return ensure(team, role); // a container's copy is a clone, on the branch that is there
    }
    check_repo(&team.project)?;
    // git still lists the missing copy, or never did: either way it is free again
    run(&team.project, &["worktree", "remove", "--force", &path]);
    let there = run(&team.project, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{branch}")]).ok;
    if role.checkout == "read-only" || !there {
        return ensure(team, role);
    }
    let args = ["worktree", "add", &path, &branch]; // never -f: that takes a branch checked out elsewhere too
    let r = run(&team.project, &args);
    if !r.ok {
        return Err(failed(&role.name, &args, &r));
    }
    fill_submodules(&team.project, &path);
    copy_private(&team.project, &path, &team.private_files())?;
    Ok(path)
}

/// Each submodule the project has checked out is filled from that copy, never downloaded: a new worktree has them
/// empty, and a build that needs one fails. The project's own settings are left as they are.
fn fill_submodules(project: &str, path: &str) {
    update_submodules(project, path, false);
}

/// `moved`: the copy is at another version now, so the ones it already has are brought to that version too.
fn update_submodules(project: &str, path: &str, moved: bool) {
    let listed = run(path, &["config", "-f", ".gitmodules", "--get-regexp", r"^submodule\..*\.path$"]);
    for line in listed.out.lines() {
        let Some((key, sub)) = line.split_once(' ') else { continue };
        let Some(name) = key.strip_prefix("submodule.").and_then(|k| k.strip_suffix(".path")) else { continue };
        let own = format!("{project}/{sub}");
        if !Path::new(&own).join(".git").exists() || (!moved && Path::new(path).join(sub).join(".git").exists()) {
            continue; // the project hasn't checked it out either, or this copy already has it
        }
        let url = format!("submodule.{name}.url={own}");
        let args = ["-c", "protocol.file.allow=always", "-c", &url, "submodule", "update", "--init", "--", sub];
        let r = run(path, &args);
        if !r.ok {
            eprintln!("brain: {path}: git {} failed: {}", args.join(" "), r.err);
        }
    }
}

/// The container's copy: its own branch, made in the project first so Review knows it.
fn clone(project: &str, path: &str, branch: &str, read_only: bool, name: &str) -> Result<String, WorktreeError> {
    // A branch already there (its work brought back by an undo) is where the copy starts.
    let has = run(project, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{branch}")]).ok;
    let start = base(project);
    if !read_only && !has {
        let args = ["branch", branch, start];
        let r = run(project, &args);
        if !r.ok {
            return Err(failed(name, &args, &r));
        }
        note_start(project, branch);
    }
    // No hard links: the container must not be able to change the project's own object files.
    let mut args = vec!["clone", "--quiet", "--no-hardlinks"];
    // who the agent's commits are by, as in a worktree
    let who: Vec<String> = ["user.name", "user.email"]
        .iter()
        .map(|key| (key, run(project, &["config", key]).out))
        .filter(|(_, v)| !v.is_empty())
        .map(|(key, v)| format!("{key}={v}"))
        .collect();
    for c in &who {
        args.extend(["--config", c]);
    }
    if !read_only {
        args.extend(["--branch", branch]);
    } else if start != "HEAD" {
        args.extend(["--branch", start]);
    }
    args.extend([project, path]);
    let r = run(project, &args);
    if !r.ok {
        return Err(failed(name, &args, &r));
    }
    if read_only {
        // the brain made this folder a moment ago; no agent has run in it
        let _ = std::process::Command::new("git")
            .args(["-C", path, "checkout", "--quiet", "--detach"])
            .stdin(std::process::Stdio::null())
            .output();
    }
    Ok(path.to_string())
}

/// Fetch each container agent's own branch from its clone into the project, so Review and the board see its commits.
/// Git never runs on the clone's own `.git`: the fetch reads a throwaway folder that holds only that one ref.
pub fn sync(team: &Team) {
    for role in team.roles.iter().filter(|r| r.container && r.checkout != "read-only") {
        let Some(root) = clone_root(&folder(team, role)) else { continue };
        let name = format!("refs/heads/assieme/{}/{}", team.name, role.name);
        if !run(&team.project, &["rev-parse", "--verify", "--quiet", &name]).ok {
            continue;
        }
        let Some(id) = read_ref(&root.join(".git"), &name) else { continue };
        let Ok(tmp) = shadow(&root, &team.project) else { continue };
        let file = tmp.path().join(&name);
        let wrote = std::fs::create_dir_all(file.parent().unwrap_or(tmp.path()))
            .and_then(|()| std::fs::write(&file, format!("{id}\n")));
        if wrote.is_ok() {
            let spec = format!("+{name}:{name}");
            let from = tmp.path().to_string_lossy();
            run(&team.project, &["-c", "fetch.fsckObjects=true", "fetch", "--quiet", "--no-tags", &from, &spec]);
        }
    }
}

#[cfg(test)]
mod tests;
