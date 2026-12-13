//! Git for review: runs with a time limit, a branch's tip, diff and state, and setting local changes aside.
use super::*;

#[cfg(test)]
thread_local! {
    pub(super) static GIT_LIMIT: std::cell::Cell<Option<Duration>> = const { std::cell::Cell::new(None) };
    pub(super) static GIT_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// `limit`, or in tests the override, which applies to every limit.
pub(super) fn git_limit(limit: Duration) -> Duration {
    #[cfg(test)]
    if let Some(d) = GIT_LIMIT.with(|l| l.get()) {
        return d;
    }
    limit
}

/// What a git call said: exit code (-1 when git could not start), stdout and stderr.
pub(super) struct GitResult {
    pub(super) code: i32,
    pub(super) out: String,
    pub(super) err: String,
}

impl GitResult {
    pub(super) fn ok(&self) -> bool {
        self.code == 0
    }
}

pub(super) fn git(cwd: &str, args: &[&str]) -> GitResult {
    git_for(cwd, args, REVIEW_GIT_TIMEOUT)
}

/// [`git`] with its own limit: writes to the person's checkout and the test checkout get the tests' limit.
pub(super) fn git_for(cwd: &str, args: &[&str], limit: Duration) -> GitResult {
    #[cfg(test)]
    GIT_CALLS.with(|c| c.set(c.get() + 1));
    match worktree::git_within(cwd, args, git_limit(limit)) {
        Ok(o) => GitResult {
            code: o.status.code().unwrap_or(-1),
            out: String::from_utf8_lossy(&o.stdout).into_owned(),
            err: String::from_utf8_lossy(&o.stderr).into_owned(),
        },
        Err(e) => GitResult { code: -1, out: String::new(), err: e.to_string() },
    }
}

/// `git diff --numstat -z`: a rename puts its two paths in the next two fields.
pub(super) fn numstat(text: &str) -> Vec<Value> {
    let (parts, mut files, mut i) = (text.split('\0').collect::<Vec<_>>(), vec![], 0);
    while i < parts.len() && !parts[i].is_empty() {
        let mut f = parts[i].splitn(3, '\t');
        let (Some(added), Some(deleted), Some(path)) = (f.next(), f.next(), f.next()) else { break };
        i += 1;
        let mut path = path;
        if path.is_empty() {
            path = parts.get(i + 1).copied().unwrap_or_default();
            i += 2;
        }
        let n = |s: &str| s.parse::<i64>().unwrap_or(0);
        files.push(json!({"path": path, "add": n(added), "del": n(deleted), "binary": added == "-"}));
    }
    files
}

pub(super) fn has_branch(project: &str, branch: &str) -> bool {
    git(project, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{branch}")]).ok()
}

/// The branch's diff from its base in git's plain format, whatever the person's own git settings say.
pub(super) fn branch_diff(project: &str, base: &str, branch: &str) -> String {
    let plain =
        ["-c", "core.quotepath=off", "diff", "-M", "--no-color", "--no-ext-diff", "--src-prefix=a/", "--dst-prefix=b/"];
    git(project, &[&plain[..], &[&format!("{base}...{branch}")]].concat()).out
}

pub(crate) fn tip(project: &str, branch: &str) -> String {
    // a missing ref makes older git echo the name on stdout
    let r = git(project, &["rev-parse", &format!("refs/heads/{branch}")]);
    if r.ok() { r.out.trim().to_string() } else { String::new() }
}

/// A copy git can't read counts as dirty: callers delete or reset a clean one.
pub(super) fn dirty(path: &str) -> bool {
    Path::new(path).is_dir() && status(path).unwrap_or(true)
}

/// Whether the copy has uncommitted changes; None when it is gone or git can't read it.
pub(crate) fn status(path: &str) -> Option<bool> {
    if !Path::new(path).is_dir() {
        return None;
    }
    let r = git(path, &["status", "--porcelain"]);
    r.ok().then(|| !r.out.trim().is_empty())
}

/// Stash the base checkout's own changes, then `merge`. They stay in the stash for the person; a merge that then
/// fails puts them back.
pub(super) fn set_aside(
    project: &str,
    base: &str,
    role: &str,
    merge: impl FnOnce() -> Result<Value, ReviewError>,
) -> Result<Value, ReviewError> {
    let Some(checkout) = checkout_of(project, base).filter(|c| dirty(c)) else {
        return merge(); // nothing to set aside
    };
    if git(&checkout, &["rev-parse", "--verify", "--quiet", "MERGE_HEAD"]).ok() {
        // stashing would throw away a merge the person resolved and hasn't committed yet
        return Err(err(format!("Your {base} checkout is in the middle of a merge. Finish it, then merge again.")));
    }
    let message = format!("Set aside by Assieme before merging {role}");
    let stashed = git_for(&checkout, &["stash", "push", "--include-untracked", "-m", &message], TESTS_TIMEOUT);
    if !stashed.ok() {
        return Err(err(format!("Couldn't set your changes aside: {}", stashed.err.trim())));
    }
    match merge() {
        Ok(mut out) => {
            out["stash"] = json!(message);
            Ok(out)
        }
        Err(e) => {
            if git_for(&checkout, &["stash", "pop"], TESTS_TIMEOUT).ok() {
                return Err(e);
            }
            Err(err(format!(
                "{} Your changes couldn't be put back: they are in the stash as \"{message}\" (git stash list).",
                e.message
            )))
        }
    }
}

/// Keep the copy's unsaved changes, new files included and ignored ones left out, as a commit under `keep`. An index
/// of its own, so the copy stays as it is.
pub(super) fn keep_unsaved(project: &str, path: &str, keep: &str) -> Result<(), String> {
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let index = dir.path().join("index");
    // a copy of its index, not a fresh one: it knows which files Assieme changed for its own use and hides from git
    let at = git(path, &["rev-parse", "--git-path", "index"]).out;
    std::fs::copy(Path::new(path).join(at.trim()), &index).map_err(|e| e.to_string())?;
    let env = [("GIT_INDEX_FILE", index.as_os_str())];
    let step = |args: &[&str]| {
        let o = worktree::within(path, args, &env, git_limit(REVIEW_GIT_TIMEOUT)).map_err(|e| e.to_string())?;
        let said = |b: &[u8]| String::from_utf8_lossy(b).trim().to_string();
        if o.status.success() { Ok(said(&o.stdout)) } else { Err(said(&o.stderr)) }
    };
    step(&["add", "-A"])?;
    let tree = step(&["write-tree"])?;
    let who = ["-c", "user.name=Assieme", "-c", "user.email=assieme@localhost"]; // the person may have set none
    let head = step(&["rev-parse", "HEAD"])?;
    let made =
        step(&[&who[..], &["commit-tree", &tree, "-p", &head, "-m", "Unsaved changes, kept by Assieme"]].concat())?;
    let r = git(project, &["update-ref", keep, &made]);
    if r.ok() { Ok(()) } else { Err(r.err.trim().to_string()) }
}

/// None when git can't tell (too old, say), else the conflicting files.
pub(super) fn conflicts(project: &str, base: &str, branch: &str) -> Option<Vec<String>> {
    let r = git(project, &["merge-tree", "--write-tree", "--name-only", "--no-messages", base, branch]);
    match r.code {
        0 => Some(vec![]),
        1 => Some(r.out.lines().skip(1).filter(|l| !l.is_empty()).map(String::from).collect()),
        _ => None,
    }
}

/// The folder that has `branch` checked out, if any.
pub(super) fn checkout_of(project: &str, branch: &str) -> Option<String> {
    let (mut at, want) = (None, format!("branch refs/heads/{branch}"));
    for line in git(project, &["worktree", "list", "--porcelain"]).out.lines() {
        if let Some(w) = line.strip_prefix("worktree ") {
            at = Some(w.to_string());
        } else if line == want {
            return at;
        }
    }
    None
}
