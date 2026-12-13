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

fn real(path: &str) -> PathBuf {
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

fn within(cwd: &str, args: &[&str], env: &[(&str, &OsStr)], limit: std::time::Duration) -> std::io::Result<Output> {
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
    if !run(project, &["rev-parse", "--verify", "--quiet", "HEAD"]).ok {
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

/// Where the role works.
pub fn folder(team: &Team, role: &Role) -> String {
    format!("{}/.assieme/worktrees/{}", team.project, role.name)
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
        _ => "HEAD",
    };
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
        // resuming its own conversation, the agent picks up the changes it was making (bug 16)
        if !st.ok || (!st.out.is_empty() && !role.cont) {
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
        fill_submodules(&team.project, &path); // a copy made before submodules were filled
        return Ok(path);
    }
    let read_only = role.checkout == "read-only";
    if role.container {
        return clone(&team.project, &path, &branch, read_only, &role.name);
    }
    let args: Vec<&str> = if read_only {
        vec!["worktree", "add", "--detach", &path, "HEAD"]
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
    fill_submodules(&team.project, &path);
    Ok(path)
}

/// Each submodule the project has checked out is filled from that copy, never downloaded: a new worktree has them
/// empty, and a build that needs one fails. The project's own settings are left as they are.
fn fill_submodules(project: &str, path: &str) {
    let listed = run(path, &["config", "-f", ".gitmodules", "--get-regexp", r"^submodule\..*\.path$"]);
    for line in listed.out.lines() {
        let Some((key, sub)) = line.split_once(' ') else { continue };
        let Some(name) = key.strip_prefix("submodule.").and_then(|k| k.strip_suffix(".path")) else { continue };
        let own = format!("{project}/{sub}");
        if !Path::new(&own).join(".git").exists() || Path::new(path).join(sub).join(".git").exists() {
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
    if !read_only && !has {
        let args = ["branch", branch, "HEAD"];
        let r = run(project, &args);
        if !r.ok {
            return Err(failed(name, &args, &r));
        }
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
mod tests {
    use super::*;

    /// A repository with one commit, in a temporary folder.
    fn repo() -> (tempfile::TempDir, String) {
        let dir = tempfile::tempdir().unwrap();
        let p = std::fs::canonicalize(dir.path()).unwrap().to_string_lossy().into_owned();
        for args in
            [vec!["init", "-q", "-b", "main"], vec!["config", "user.name", "T"], vec!["config", "user.email", "t@t"]]
        {
            assert!(run(&p, &args).ok);
        }
        std::fs::write(format!("{p}/a.txt"), "one\n").unwrap();
        assert!(run(&p, &["add", "."]).ok);
        assert!(run(&p, &["commit", "-q", "-m", "first"]).ok);
        (dir, p)
    }

    #[test]
    fn the_main_checkout_is_the_folder_above_its_git_folder() {
        let cases = [
            ("/p/app/.git", Some("/p/app")),
            ("/.git", Some("/")),
            ("/p/app.git", None),              // a bare repository
            ("/p/app/.git/modules/lib", None), // a submodule
        ];
        for (common_dir, main) in cases {
            assert_eq!(checkout_of(common_dir).as_deref(), main, "{common_dir}");
        }
    }

    #[test]
    fn git_within_stops_a_hanging_git() {
        use std::os::unix::fs::PermissionsExt;
        let (_d, p) = repo();
        let hooks = tempfile::tempdir().unwrap();
        let hook = hooks.path().join("pre-commit");
        // a child that keeps the pipes open, as a stuck prompt or a slow hook would
        std::fs::write(&hook, "#!/bin/sh\nsleep 30 & sleep 30\n").unwrap();
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(run(&p, &["config", "core.hooksPath", &hooks.path().to_string_lossy()]).ok);
        let start = std::time::Instant::now();
        let e = git_within(&p, &["commit", "--allow-empty", "-m", "x"], std::time::Duration::from_secs(2)).unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::TimedOut);
        assert_eq!(e.to_string(), "git took longer than 2 seconds and was stopped.");
        assert!(start.elapsed() < std::time::Duration::from_secs(10), "{:?}", start.elapsed());
    }

    #[test]
    fn git_within_in_a_container_copy_is_limited_too() {
        use std::os::unix::fs::PermissionsExt;
        let (_d, p) = repo();
        let clone = ensure(&team(&p), &Role { container: true, ..role("builder") }).unwrap();
        // a `git` that hangs and keeps the pipes open, found first on the PATH of the copy's git only
        let stub = tempfile::tempdir().unwrap();
        let git = stub.path().join("git");
        std::fs::write(&git, "#!/bin/sh\nsleep 30 & sleep 30\n").unwrap();
        std::fs::set_permissions(&git, std::fs::Permissions::from_mode(0o755)).unwrap();
        let path = format!("{}:{}", stub.path().display(), std::env::var("PATH").unwrap_or_default());
        let start = std::time::Instant::now();
        let e = within(&clone, &["status"], &[("PATH", path.as_ref())], std::time::Duration::from_secs(2)).unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::TimedOut);
        assert!(start.elapsed() < std::time::Duration::from_secs(10), "{:?}", start.elapsed());
        let ok = git_within(&clone, &["status"], std::time::Duration::from_secs(30)).unwrap();
        assert!(ok.status.success());
    }

    fn team(project: &str) -> Team {
        Team { name: "t".into(), project: project.into(), ..Team::default() }
    }

    fn role(name: &str) -> Role {
        Role {
            name: name.into(),
            agent: "claude".into(),
            checkout: "branch".into(),
            tools_new: true,
            ..Role::default()
        }
    }

    #[test]
    fn a_folder_that_is_not_a_repository_is_refused_in_words() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().to_string_lossy().into_owned();
        let e = check_repo(&p).unwrap_err();
        assert!(e.message.ends_with("isn't set up to keep versions yet. Choose it in New team to set it up."), "{e}");
    }

    #[test]
    fn a_repository_with_no_commit_is_refused_in_words() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().to_string_lossy().into_owned();
        assert!(run(&p, &["init", "-q"]).ok);
        let e = check_repo(&p).unwrap_err();
        assert!(e.message.ends_with("has no saved version yet. Choose it in New team to save a first version."), "{e}");
    }

    #[test]
    fn a_role_gets_its_own_branch_worktree_and_keeps_it_out_of_commits() {
        let (_d, p) = repo();
        let (tm, r) = (team(&p), role("builder"));
        let path = ensure(&tm, &r).unwrap();
        assert_eq!(path, format!("{p}/.assieme/worktrees/builder"));
        assert_eq!(run(&path, &["branch", "--show-current"]).out, "assieme/t/builder");
        assert!(Path::new(&path).join("a.txt").is_file());
        assert!(run(&p, &["status", "--porcelain"]).out.is_empty(), "the .assieme folder is excluded");
        assert_eq!(ensure(&tm, &r).unwrap(), path, "a clean copy is reused");
    }

    #[test]
    fn a_new_copy_fills_its_submodules_from_the_projects_own_without_a_download() {
        let (_d, p) = repo();
        let (_s, sub) = repo();
        let add = ["-c", "protocol.file.allow=always", "submodule", "add", "-q", &sub, "vendor/sub"];
        assert!(run(&p, &add).ok);
        // the recorded address goes nowhere and the original is gone: only the project's own copy can fill it
        assert!(
            run(&p, &["config", "-f", ".gitmodules", "submodule.vendor/sub.url", "https://invalid.invalid/sub"]).ok
        );
        assert!(run(&p, &["commit", "-q", "-am", "sub"]).ok);
        drop(_s);
        let path = ensure(&team(&p), &role("builder")).unwrap();
        assert!(Path::new(&path).join("vendor/sub/a.txt").is_file(), "the submodule is checked out");
        let url = run(&p, &["config", "--get", "submodule.vendor/sub.url"]).out;
        assert!(url != format!("{p}/vendor/sub"), "the project's own settings are untouched: {url}");
    }

    #[test]
    fn another_teams_copy_of_the_same_role_is_never_reused() {
        let (_d, p) = repo();
        let path = ensure(&team(&p), &role("builder")).unwrap();
        let other = Team { name: "t2".into(), ..team(&p) };
        let e = ensure(&other, &role("builder")).unwrap_err();
        assert!(e.message.contains("is on assieme/t/builder, another team's work"), "{e}");
        assert_eq!(run(&path, &["branch", "--show-current"]).out, "assieme/t/builder", "left as it was");
    }

    #[test]
    fn exclude_writes_the_line_once() {
        let (_d, p) = repo();
        exclude(&p, ".assieme/");
        exclude(&p, ".assieme/");
        let text = std::fs::read_to_string(format!("{p}/.git/info/exclude")).unwrap();
        assert_eq!(text.lines().filter(|l| *l == ".assieme/").count(), 1);
    }

    #[test]
    fn a_read_only_role_is_detached_and_has_no_branch() {
        let (_d, p) = repo();
        let r = Role { checkout: "read-only".into(), ..role("reviewer") };
        let path = ensure(&team(&p), &r).unwrap();
        assert_eq!(run(&path, &["branch", "--show-current"]).out, "");
        assert!(!run(&p, &["rev-parse", "--verify", "--quiet", "refs/heads/assieme/t/reviewer"]).ok);
    }

    #[test]
    fn a_copy_with_unsaved_changes_is_never_reset() {
        let (_d, p) = repo();
        let (tm, r) = (team(&p), role("builder"));
        let path = ensure(&tm, &r).unwrap();
        std::fs::write(format!("{path}/new.txt"), "x").unwrap();
        let e = ensure(&tm, &r).unwrap_err();
        assert!(e.message.contains("has changes that aren't saved yet"), "{e}");
        assert_eq!(e.detail, path);
        assert!(Path::new(&path).join("new.txt").exists());
    }

    #[test]
    fn a_plain_folder_in_the_way_is_refused() {
        let (_d, p) = repo();
        std::fs::create_dir_all(format!("{p}/.assieme/worktrees/builder")).unwrap();
        let e = ensure(&team(&p), &role("builder")).unwrap_err();
        assert!(e.message.contains("A folder is in the way of builder's copy"), "{e}");
    }

    #[test]
    fn a_branch_left_over_from_an_earlier_team_is_refused_with_the_fix() {
        let (_d, p) = repo();
        assert!(run(&p, &["branch", "assieme/t/builder"]).ok);
        let e = ensure(&team(&p), &role("builder")).unwrap_err();
        assert!(e.message.contains("is left over from an earlier team"), "{e}");
        assert_eq!(e.detail, "git branch -D assieme/t/builder");
        assert_eq!(BrainError::from(e).detail.as_deref(), Some("git branch -D assieme/t/builder"));
    }

    #[test]
    fn a_brought_over_folder_is_used_as_it_is_while_its_branch_matches() {
        let (_d, p) = repo();
        let other = format!("{p}-other");
        assert!(run(&p, &["worktree", "add", "-q", "-b", "feature", &other]).ok);
        std::fs::write(format!("{other}/wip.txt"), "uncommitted").unwrap();
        let r = Role { worktree: Some(other.clone()), branch: Some("feature".into()), ..role("builder") };
        assert_eq!(ensure(&team(&p), &r).unwrap(), other);
        assert_eq!(branch_of(&team(&p), &r), "feature");
        assert!(run(&other, &["checkout", "-q", "-b", "elsewhere"]).ok);
        let e = ensure(&team(&p), &r).unwrap_err();
        assert!(e.message.contains("is on elsewhere now, not feature"), "{e}");
        let _ = std::fs::remove_dir_all(&other);
    }

    #[test]
    fn a_brought_over_folder_from_another_project_is_refused() {
        let (_d, p) = repo();
        let (_d2, q) = repo();
        let r = Role { worktree: Some(q), ..role("builder") };
        let e = ensure(&team(&p), &r).unwrap_err();
        assert!(e.message.contains("isn't a copy of this project"), "{e}");
    }

    #[test]
    fn a_gone_brought_over_folder_gives_a_new_copy_starting_from_its_branch() {
        let (_d, p) = repo();
        for args in [
            &["checkout", "-q", "-b", "feature"][..],
            &["commit", "-q", "--allow-empty", "-m", "f"],
            &["checkout", "-q", "-"],
        ] {
            assert!(run(&p, args).ok, "{args:?}");
        }
        let r = Role { worktree: Some(format!("{p}-gone")), branch: Some("feature".into()), ..role("builder") };
        let tm = team(&p);
        assert_eq!(branch_of(&tm, &r), "assieme/t/builder");
        let path = ensure(&tm, &r).unwrap();
        assert_eq!(run(&path, &["branch", "--show-current"]).out, "assieme/t/builder");
        assert_eq!(
            run(&path, &["rev-parse", "HEAD"]).out,
            run(&p, &["rev-parse", "feature"]).out,
            "starts from feature"
        );
    }

    #[test]
    fn a_container_role_gets_a_separate_clone_that_sync_brings_back() {
        let (_d, p) = repo();
        let (tm, r) = (team(&p), Role { container: true, ..role("builder") });
        let path = ensure(&tm, &r).unwrap();
        assert!(is_clone(&path));
        assert!(Path::new(&path).join(".git").is_dir(), "its own repository, not a pointer into the project's");
        assert_eq!(inside(&path, &["config", "user.name"]), "T");
        assert_eq!(run(&path, &["branch", "--show-current"]).out, "assieme/t/builder");
        std::fs::write(format!("{path}/b.txt"), "from the container").unwrap();
        inside(&path, &["add", "."]);
        inside(&path, &["commit", "-q", "-m", "work"]);
        let before = run(&p, &["rev-parse", "assieme/t/builder"]).out;
        sync(&Team { roles: vec![r], ..tm });
        let after = run(&p, &["rev-parse", "assieme/t/builder"]).out;
        assert_ne!(before, after);
        assert_eq!(after, run(&path, &["rev-parse", "HEAD"]).out);
    }

    #[test]
    fn sync_moves_only_this_teams_branch() {
        let (_d, p) = repo();
        let r = Role { container: true, ..role("dev") };
        run(&p, &["branch", "assieme/t2/dev"]);
        let tm = Team { name: "t1".into(), roles: vec![r.clone()], ..team(&p) };
        let path = ensure(&tm, &r).unwrap();
        std::fs::write(format!("{path}/b.txt"), "x").unwrap();
        inside(&path, &["add", "."]);
        inside(&path, &["commit", "-q", "-m", "work"]);
        let tip = inside(&path, &["rev-parse", "HEAD"]);
        inside(&path, &["update-ref", "refs/heads/assieme/t2/dev", &tip]);
        let t2_before = run(&p, &["rev-parse", "assieme/t2/dev"]).out;
        sync(&tm);
        assert_eq!(run(&p, &["rev-parse", "assieme/t1/dev"]).out, tip);
        assert_eq!(run(&p, &["rev-parse", "assieme/t2/dev"]).out, t2_before);
    }

    #[test]
    fn sync_skips_a_branch_the_project_lacks() {
        let (_d, p) = repo();
        let r = Role { container: true, ..role("dev") };
        let tm = Team { name: "t1".into(), roles: vec![r.clone()], ..team(&p) };
        let path = ensure(&tm, &r).unwrap();
        assert!(run(&p, &["branch", "-D", "assieme/t1/dev"]).ok);
        std::fs::write(format!("{path}/b.txt"), "x").unwrap();
        inside(&path, &["add", "."]);
        inside(&path, &["commit", "-q", "-m", "work"]);
        sync(&tm);
        assert!(!run(&p, &["rev-parse", "--verify", "--quiet", "refs/heads/assieme/t1/dev"]).ok);
    }

    /// git as the container runs it in its own copy: its own settings, nothing from the person's.
    fn inside(path: &str, args: &[&str]) -> String {
        let o = std::process::Command::new("git")
            .args(["-c", "user.name=T", "-c", "user.email=t@t", "-C", path])
            .args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .output()
            .unwrap();
        assert!(o.status.success(), "{args:?}: {}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8_lossy(&o.stdout).trim().to_string()
    }

    /// A project with one commit, a container agent's copy of it, and where a planted command would leave a file.
    fn container() -> (tempfile::TempDir, String, String, PathBuf) {
        let (d, p) = repo();
        let clone = ensure(&team(&p), &Role { container: true, ..role("builder") }).unwrap();
        let marker = d.path().join("PLANTED");
        (d, p, clone, marker)
    }

    #[test]
    fn git_in_a_clone_runs_no_hook_the_container_planted() {
        let (_d, _p, path, marker) = container();
        for hook in ["pre-commit", "post-checkout", "post-index-change"] {
            let hook = format!("{path}/.git/hooks/{hook}");
            std::fs::write(&hook, format!("#!/bin/sh\ntouch {}\n", marker.display())).unwrap();
            std::fs::set_permissions(&hook, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        }
        std::fs::write(format!("{path}/a.txt"), "changed\n").unwrap();
        assert!(run(&path, &["update-index", "--skip-worktree", "a.txt"]).ok);
        assert!(run(&path, &["update-index", "--no-skip-worktree", "a.txt"]).ok);
        let r = run(&path, &["checkout", "--", "a.txt"]);
        assert!(r.ok, "{}", r.err);
        assert_eq!(std::fs::read_to_string(format!("{path}/a.txt")).unwrap(), "one\n");
        assert!(!marker.exists());
    }

    #[test]
    fn gitfile_in_clone_is_refused() {
        let (_d, _p, clone, marker) = container();
        std::fs::remove_dir_all(format!("{clone}/.git")).unwrap();
        std::fs::write(format!("{clone}/.git"), "gitdir: ./x\n").unwrap();
        inside(&clone, &["init", "-q", "--bare", "x"]);
        let x = format!("{clone}/x");
        inside(&x, &["config", "core.bare", "false"]);
        inside(&x, &["config", "core.fsmonitor", &format!("touch {}", marker.display())]);
        assert!(is_clone(&clone));
        let r = run(&clone, &["status", "--porcelain"]);
        assert!(!r.ok);
        assert_eq!(r.err, "This agent's copy isn't one Assieme made, so Assieme won't run git in it.");
        assert!(!marker.exists());
    }

    #[test]
    fn clone_config_filters_and_textconv_do_not_run() {
        let (_d, _p, clone, marker) = container();
        let cmd = format!("touch {}; cat", marker.display());
        for key in ["filter.x.clean", "filter.x.smudge", "diff.x.textconv"] {
            inside(&clone, &["config", key, &cmd]);
        }
        std::fs::write(format!("{clone}/.gitattributes"), "* filter=x diff=x\n").unwrap();
        std::fs::write(format!("{clone}/a.txt"), "two\n").unwrap();
        let st = run(&clone, &["status", "--porcelain"]);
        assert!(st.ok && st.out.contains("M a.txt"), "{}", st.err);
        assert!(run(&clone, &["diff", "HEAD"]).ok);
        assert!(!marker.exists());
    }

    #[test]
    fn planted_submodule_is_not_entered() {
        let (_d, _p, clone, marker) = container();
        let sub = format!("{clone}/sub");
        std::fs::create_dir(&sub).unwrap();
        inside(&sub, &["init", "-q"]);
        std::fs::write(format!("{sub}/f"), "one\n").unwrap();
        inside(&sub, &["add", "f"]);
        inside(&sub, &["commit", "-q", "-m", "f"]);
        inside(&sub, &["config", "filter.x.clean", &format!("touch {}; cat", marker.display())]);
        std::fs::write(format!("{sub}/.git/info/attributes"), "f filter=x\n").unwrap();
        std::fs::write(format!("{sub}/f"), "two\n").unwrap();
        let id = inside(&sub, &["rev-parse", "HEAD"]);
        inside(&clone, &["update-index", "--add", "--cacheinfo", &format!("160000,{id},sub")]);
        std::fs::write(
            format!("{clone}/.gitmodules"),
            "[submodule \"sub\"]\n\tpath = sub\n\turl = ./sub\n\tignore = none\n",
        )
        .unwrap();
        inside(&clone, &["add", ".gitmodules"]);
        inside(&clone, &["commit", "-q", "-m", "sub"]);
        assert!(run(&clone, &["status", "--porcelain"]).ok);
        assert!(run(&clone, &["diff", "HEAD"]).ok);
        assert!(!marker.exists());
    }

    #[test]
    fn unlisted_git_command_is_refused_in_clone() {
        let (_d, _p, clone, _) = container();
        let r = run(&clone, &["stash"]);
        assert!(!r.ok);
        assert_eq!(r.err, "Assieme doesn't run git stash in a container agent's copy.");
        assert!(!run(&clone, &["checkout", "main"]).ok);
    }

    #[test]
    fn status_in_clone_honours_its_own_exclude() {
        let (_d, _p, clone, _) = container();
        exclude(&clone, "/s.json");
        exclude(&clone, "/s.json");
        std::fs::write(format!("{clone}/s.json"), "{}").unwrap();
        assert_eq!(run(&clone, &["status", "--porcelain"]).out, "");
        let text = std::fs::read_to_string(format!("{clone}/.git/info/exclude")).unwrap();
        assert_eq!(text.lines().filter(|l| *l == "/s.json").count(), 1);
    }

    #[test]
    fn exclude_in_clone_does_not_follow_a_link() {
        let (_d, _p, clone, _) = container();
        let other = tempfile::tempdir().unwrap();
        std::fs::remove_dir_all(format!("{clone}/.git/info")).unwrap();
        std::os::unix::fs::symlink(other.path(), format!("{clone}/.git/info")).unwrap();
        exclude(&clone, "/x");
        assert!(std::fs::read_dir(other.path()).unwrap().next().is_none());
    }

    #[test]
    fn a_clone_reads_packed_refs_and_refuses_an_odd_head_or_linked_objects() {
        let (_d, _p, clone, _) = container();
        std::fs::write(format!("{clone}/b.txt"), "b").unwrap();
        inside(&clone, &["add", "."]);
        inside(&clone, &["commit", "-q", "-m", "b"]);
        inside(&clone, &["pack-refs", "--all"]);
        assert!(!Path::new(&format!("{clone}/.git/refs/heads/assieme/t/builder")).exists());
        assert_eq!(run(&clone, &["rev-parse", "HEAD"]).out, inside(&clone, &["rev-parse", "HEAD"]));
        assert_eq!(run(&clone, &["status", "--porcelain"]).out, "");
        let head = format!("{clone}/.git/HEAD");
        std::fs::write(&head, "ref: refs/heads/../../x\n").unwrap();
        assert!(!run(&clone, &["status"]).ok);
        std::fs::remove_file(&head).unwrap();
        assert!(!run(&clone, &["status"]).ok);
        std::fs::write(&head, "ref: refs/heads/new\n").unwrap();
        assert!(run(&clone, &["status"]).ok, "a branch with no commits yet");
        let objects = format!("{clone}/.git/objects");
        std::fs::rename(&objects, format!("{clone}/o")).unwrap();
        std::os::unix::fs::symlink(format!("{clone}/o"), &objects).unwrap();
        assert!(!run(&clone, &["status"]).ok);
    }

    #[test]
    fn a_linked_index_in_a_clone_is_refused() {
        let (d, _p, clone, _) = container();
        let index = format!("{clone}/.git/index");
        let elsewhere = d.path().join("index");
        std::fs::rename(&index, &elsewhere).unwrap();
        std::os::unix::fs::symlink(&elsewhere, &index).unwrap();
        let r = run(&clone, &["status", "--porcelain"]);
        assert!(!r.ok);
        assert_eq!(r.err, NOT_OURS);
    }

    #[test]
    fn a_worktree_is_not_a_clone() {
        let (_d, p) = repo();
        let path = ensure(&team(&p), &role("builder")).unwrap();
        assert!(!is_clone(&path));
        assert!(!is_clone(&p));
        sync(&team(&p)); // nothing to fetch, nothing breaks
    }

    #[test]
    fn names_the_tool_a_folder_came_from() {
        assert_eq!(tool_name("/Users/x/conductor/workspaces/a"), Some("Conductor"));
        assert_eq!(tool_name("/Users/x/.claude-squad/worktrees/a"), Some("Claude Squad"));
        assert_eq!(tool_name("/Users/x/.vibe-kanban-workspaces"), Some("Vibe Kanban"));
        assert_eq!(tool_name("/Users/x/project"), None);
    }
}
