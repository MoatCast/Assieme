//! Git for review: runs with a time limit, a branch's tip, diff and state, and the person's own edits.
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

/// The person's branch `base` stands for: the open one while it has no commit and work is compared with assieme/start.
pub(super) fn own_branch(project: &str, base: &str) -> String {
    let open = if base == worktree::START { git(project, &["branch", "--show-current"]).out } else { String::new() };
    if open.trim().is_empty() { base.to_string() } else { open.trim().to_string() }
}

/// Start the person's branch from the version saved on assieme/start, so a merge can go into it. No file changes, and
/// what they staged stays staged.
pub(super) fn start_own_branch(project: &str, base: &str) -> Result<String, String> {
    let own = own_branch(project, base);
    if own == base {
        return Ok(own);
    }
    let made = git(project, &["update-ref", &format!("refs/heads/{own}"), base, ""]); // "": only while it has no commit
    if !made.ok() {
        return Err(format!("Couldn't start {own} from the saved version: {}", made.err.trim()));
    }
    if git(project, &["ls-files"]).out.is_empty() {
        git(project, &["reset", "-q"]);
    }
    Ok(own)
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

/// The person's uncommitted edits in their checkout, which a merge never touches: every changed tracked file, and an
/// untracked file the merge would write (`merging`). Assieme's own folder is left out. None when git can't read it.
pub(crate) fn folder_edits(checkout: &str, merging: &[String]) -> Option<Vec<String>> {
    let r = git(checkout, &["-c", "core.quotepath=off", "status", "--porcelain=v1", "-z", "--untracked-files=all"]);
    if !r.ok() {
        return None;
    }
    let (mut out, mut entries) = (BTreeSet::new(), r.out.split('\0'));
    while let Some(e) = entries.next().filter(|e| e.len() > 3) {
        let (xy, path) = e.split_at(3);
        if xy.starts_with('R') || xy.starts_with('C') {
            entries.next(); // the path it was renamed or copied from
        }
        let untracked = xy.starts_with("??");
        if !path.starts_with(".assieme/") && (!untracked || merging.iter().any(|m| m == path)) {
            out.insert(path.to_string());
        }
    }
    Some(out.into_iter().collect())
}

/// The files a merge of `commit` into `base` changes.
pub(super) fn merge_files(project: &str, base: &str, commit: &str) -> Vec<String> {
    let names = git(project, &["-c", "core.quotepath=off", "diff", "--name-only", "-z", &format!("{base}...{commit}")]);
    names.out.split('\0').filter(|f| !f.is_empty()).map(String::from).collect()
}

/// The commit `branch`'s team started from when it was saved on assieme/start: the branch's oldest commit not on
/// `base`, when Assieme wrote it (`setup::folder_save`). None for a team that started from the folder's own commits.
pub(super) fn start_commit(project: &str, base: &str, branch: &str) -> Option<String> {
    let listed = git(project, &["rev-list", "--reverse", branch, "--not", base, "--"]);
    let first = listed.out.lines().next().filter(|_| listed.ok())?.trim().to_string();
    let said = git(project, &["log", "-1", "--format=%s", &first]).out;
    [crate::setup::FIRST_MESSAGE, crate::setup::BEFORE_TEAM_MESSAGE].contains(&said.trim()).then_some(first)
}

/// Whether each file in `checkout` holds what it held in `commit`: content alike, or absent from both.
pub(super) fn same_as_commit(checkout: &str, commit: &str, files: &[String]) -> bool {
    files.iter().all(|f| {
        let there = git(checkout, &["rev-parse", "--verify", "--quiet", &format!("{commit}:{f}")]);
        let here = Path::new(checkout).join(f);
        if !here.exists() {
            return !there.ok();
        }
        let now = git(checkout, &["hash-object", "--", f]);
        there.ok() && now.ok() && there.out.trim() == now.out.trim()
    })
}

/// The files a refusal names: those the merge changes, else every uncommitted edit.
pub(super) fn refused_files(edits: &[String], merging: &[String]) -> Vec<String> {
    let same: Vec<String> = edits.iter().filter(|e| merging.contains(e)).cloned().collect();
    if same.is_empty() { edits.to_vec() } else { same }
}

/// The refusal when every refused file still holds the uncommitted edits the team started from (assieme/start).
pub(super) fn start_edits_refusal(files: &[String]) -> String {
    format!(
        "{} still {} the uncommitted edits this team started from. Commit them in your folder, then merge again.",
        util::and_list(files, 3),
        if files.len() == 1 { "has" } else { "have" }
    )
}

/// Why a merge into a checkout with the person's own edits is refused, naming the files.
pub(super) fn edits_refusal(edits: &[String], merging: &[String]) -> String {
    let same: Vec<String> = edits.iter().filter(|e| merging.contains(e)).cloned().collect();
    let first = if same.is_empty() {
        format!("Your project folder has uncommitted edits in {}.", util::and_list(edits, 3))
    } else {
        let verb = if same.len() == 1 { "has" } else { "have" };
        format!("This merge changes {}, which {verb} uncommitted edits in your folder.", util::and_list(&same, 3))
    };
    format!("{first} Assieme does not change your folder. Commit or set those edits aside.")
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
