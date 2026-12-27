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
    // only looking takes no lock: the review looks every few seconds, and an undo or the person's own git would fail on it
    let env = [("GIT_OPTIONAL_LOCKS", std::ffi::OsStr::new("0"))];
    match worktree::within(cwd, args, &env, git_limit(limit)) {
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

/// The branch's diff from its base in git's plain format, whatever the person's own git settings say. None when git
/// could not make it, which is not a branch without changes.
pub(super) fn branch_diff(project: &str, base: &str, branch: &str) -> Option<String> {
    let plain =
        ["-c", "core.quotepath=off", "diff", "-M", "--no-color", "--no-ext-diff", "--src-prefix=a/", "--dst-prefix=b/"];
    Some(git(project, &[&plain[..], &[&format!("{base}...{branch}")]].concat())).filter(GitResult::ok).map(|r| r.out)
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

pub(super) const STATUS: [&str; 6] =
    ["status", "--porcelain=v1", "-z", "--no-renames", "--untracked-files=no", "--ignore-submodules=dirty"];

/// The person's uncommitted edits in their checkout: every changed tracked file, a renamed one under both its names,
/// and each untracked file the merge would write over (`merging`), also one git ignores. Assieme's own folder is left
/// out, and so are changes inside a submodule, which no commit or merge here takes along. None when git can't read it.
pub(crate) fn folder_edits(checkout: &str, merging: &[String]) -> Option<Vec<String>> {
    let r = git(checkout, &STATUS);
    if !r.ok() {
        return None;
    }
    let mut out: BTreeSet<String> = untracked(checkout, merging)?.into_iter().collect();
    out.extend(r.out.split('\0').filter_map(|e| e.get(3..)).map(String::from));
    out.retain(|f| !f.starts_with(".assieme/"));
    Some(out.into_iter().collect())
}

/// The untracked files, ignored ones too, that writing `files` in `checkout` would replace: those files themselves,
/// what is in a folder of such a name, and a file where one of them needs a folder. One that git does not list, for the
/// capitals in its name or a repository of its own around it, is named as in `files`.
pub(crate) fn untracked(checkout: &str, files: &[String]) -> Option<Vec<String>> {
    let is_file = |p: &&Path| Path::new(checkout).join(p).symlink_metadata().is_ok_and(|m| !m.is_dir());
    let above = files.iter().flat_map(|f| Path::new(f).ancestors().skip(1).filter(is_file));
    let written: BTreeSet<&str> = files.iter().map(String::as_str).chain(above.filter_map(Path::to_str)).collect();
    let listed = |args: &[&str], magic: &str, of: &[&str]| {
        let mut out = vec![];
        for some in of.chunks(500) {
            let specs: Vec<String> = some.iter().map(|f| format!(":({magic}){f}")).collect();
            let specs: Vec<&str> = specs.iter().map(String::as_str).collect();
            let r = git(checkout, &[&["ls-files", "-z"], args, &["--"], &specs[..]].concat());
            if !r.ok() {
                return None;
            }
            out.extend(r.out.split('\0').filter(|f| !f.is_empty()).map(String::from));
        }
        Some(out)
    };
    let written: Vec<&str> = written.into_iter().collect();
    let mut out: Vec<String> = listed(&["--others"], "literal", &written)?;
    // what else is on the disk there and not git's
    let there = |f: &&str| {
        let path = Path::new(checkout).join(f);
        let folder = path.symlink_metadata().map(|m| m.is_dir());
        folder.is_ok_and(|folder| !folder || std::fs::read_dir(&path).is_ok_and(|mut d| d.next().is_some()))
    };
    let there: Vec<&str> = written.into_iter().filter(there).collect();
    let tracked = listed(&[], "literal,icase", &there)?;
    let known: std::collections::HashSet<String> = (tracked.iter().chain(&out))
        .flat_map(|f| Path::new(f).ancestors().filter_map(Path::to_str))
        .map(str::to_lowercase)
        .collect();
    out.extend(there.into_iter().filter(|f| !known.contains(&f.to_lowercase())).map(String::from));
    Some(out)
}

/// Who a commit is by when the person set no name for git.
pub(super) fn identity(project: &str) -> &'static [&'static str] {
    let known = ["user.name", "user.email"].iter().all(|k| setup::configured(project, k));
    if known { &[] } else { &["-c", "user.name=Assieme", "-c", "user.email=assieme@localhost"] }
}

/// The files a merge of `commit` into `base` changes.
pub(super) fn merge_files(project: &str, base: &str, commit: &str) -> Vec<String> {
    let names = git(project, &["-c", "core.quotepath=off", "diff", "--name-only", "-z", &format!("{base}...{commit}")]);
    names.out.split('\0').filter(|f| !f.is_empty()).map(String::from).collect()
}

/// The commit `branch`'s team started from when it was saved on assieme/start: the branch's newest commit not on
/// `base` that Assieme wrote (`setup::folder_save`). None for a team that started from the folder's own commits.
pub(super) fn start_commit(project: &str, base: &str, branch: &str) -> Option<String> {
    // by date: of two lines merged into the branch, the files saved last (`start_resolving`)
    let listed = git(project, &["log", "--date-order", "--format=%H %s", branch, "--not", base, "--"]);
    let mut commits = listed.out.lines().filter_map(|l| l.split_once(' '));
    let saved = [setup::FIRST_MESSAGE, setup::BEFORE_TEAM_MESSAGE];
    commits.find(|(_, said)| saved.contains(said)).map(|(id, _)| id.to_string())
}

/// What the agent's own work is counted and compared from: the files saved for its team, which are the person's, until
/// the branch takes a later version of `base` in; else `base`.
pub(super) fn own_from(project: &str, base: &str, branch: &str) -> String {
    let Some(start) = start_commit(project, base, branch) else { return base.to_string() };
    let met = git(project, &["merge-base", base, branch]);
    let later = met.ok() && !git(project, &["merge-base", "--is-ancestor", met.out.trim(), &start]).ok();
    if later { base.to_string() } else { start }
}

/// `base` with the files saved for `branch`'s team (`start_commit`) in its history, so git compares the agent's later
/// edits with the version it started from. Merged without it, a saved file the person committed on their own, or a
/// first commit of their own, conflicts with the same lines changed by the agent.
pub(super) struct Joined {
    pub(super) commit: String,
    /// The saved files `base` lacks; empty when it has them all.
    pub(super) brings: Vec<String>,
}

/// `later`: files whose version in `base` came after the saved one, so a saved line it lacks was taken out again.
pub(super) fn joined(project: &str, base: &str, branch: &str, later: &[String]) -> Option<Joined> {
    let start = start_commit(project, base, branch)?;
    let line = |args: &[&str]| Some(git(project, args)).filter(|r| r.ok()).map(|r| r.out.trim().to_string());
    let now = line(&["rev-parse", "--verify", "--quiet", &format!("{base}^{{commit}}")])?;
    let met = git(project, &["merge-base", &now, &start]);
    let commit = if met.out.trim() == now {
        start
    } else {
        let tree = match met.code {
            0 => {
                // the person's committed version of a saved line is the later one; git before 2.44 has no -X here
                let tree = |x: &[&str]| line(&[&["merge-tree", "--write-tree"], x, &[&now, &start]].concat());
                let tree = tree(&["-X", "ours"]).or_else(|| tree(&[]))?;
                if later.is_empty() { tree } else { with_files(project, &tree, &now, later).ok()? }
            }
            1 => line(&["rev-parse", &format!("{now}^{{tree}}")])?, // the person's own first commit: a later version
            _ => return None,
        };
        // the saved commit's date: asked again, it is the same commit, not one more
        let date = format!("{} +0000", line(&["log", "-1", "--format=%ct", &start])?);
        let env = ["GIT_AUTHOR_DATE", "GIT_COMMITTER_DATE"].map(|k| (k, std::ffi::OsStr::new(&date)));
        let said = "Take in the files saved before starting a team";
        let args = [identity(project), &["commit-tree", &tree, "-p", &now, "-p", &start, "-m", said]];
        let made = worktree::within(project, &args.concat(), &env, git_limit(REVIEW_GIT_TIMEOUT)).ok()?;
        made.status.success().then(|| String::from_utf8_lossy(&made.stdout).trim().to_string())?
    };
    let names = git(project, &["diff", "--name-only", "--no-renames", "-z", &now, &commit]);
    let brings = names.out.split('\0').filter(|f| !f.is_empty()).map(String::from).collect();
    names.ok().then_some(Joined { commit, brings })
}

/// A copy of the index of the checkout at `path`, to try a change on.
pub(super) fn index_copy(path: &str) -> std::io::Result<(tempfile::TempDir, PathBuf)> {
    let dir = tempfile::tempdir()?;
    let index = dir.path().join("index");
    let at = git(path, &["rev-parse", "--git-path", "index"]).out;
    std::fs::copy(Path::new(path).join(at.trim()), &index)?;
    Ok((dir, index))
}

/// Whether the files in `checkout`, which is at `from`, are exactly those of `to`, with no other version staged:
/// `move_base` then commits the person's edits and changes no file.
pub(super) fn holds(checkout: &str, from: &str, to: &str) -> bool {
    let Ok((_dir, index)) = index_copy(checkout) else { return false };
    let env = [("GIT_INDEX_FILE", index.as_os_str())];
    let run = |args: &[&str]| worktree::within(checkout, args, &env, git_limit(REVIEW_GIT_TIMEOUT)).ok();
    if !run(&["read-tree", "-i", "-m", from, to]).is_some_and(|o| o.status.success()) {
        return false;
    }
    run(&["update-index", "-q", "--refresh"]); // it fails when a file differs, which the next line tells
    run(&["diff-files", "--quiet"]).is_some_and(|o| o.status.success())
}

/// Move `base` on to `onto` (`Plan::onto`) before a merge; the commit it was at. Refused when it has a commit made since
/// `onto` was worked out, which would be left behind.
pub(super) fn take_in(project: &str, base: &str, onto: &str) -> Result<String, String> {
    let old = tip(project, base);
    if !git(project, &["merge-base", "--is-ancestor", &old, onto]).ok() {
        return Err(format!("{base} has a new commit. Try again."));
    }
    move_base(project, base, &old, onto).map(|()| old)
}

/// Move `base` from one commit to another, and the index of its checkout along with it. No file changes; what else is
/// staged stays staged.
pub(super) fn move_base(project: &str, base: &str, from: &str, to: &str) -> Result<(), String> {
    let checkout = checkout_of(project, base);
    let index = |a: &str, b: &str| {
        checkout.as_ref().map(|c| git_for(c, &["read-tree", "-i", "-m", a, b], TESTS_TIMEOUT)).filter(|r| !r.ok())
    };
    if let Some(r) = index(from, to) {
        return Err(r.err.trim().to_string());
    }
    let moved = git(project, &["update-ref", "-m", "assieme: saved files", &format!("refs/heads/{base}"), to, from]);
    if !moved.ok() {
        index(to, from);
        return Err(moved.err.trim().to_string());
    }
    Ok(())
}

/// The person's commit `branch` was made from, by git's own log of the branch; under the files saved for a team, the
/// version they were saved on. None when git kept no log, or the folder had no commit yet.
pub(super) fn made_from(project: &str, branch: &str) -> Option<String> {
    let log = git(project, &["reflog", "show", "--format=%H %s", &format!("refs/heads/{branch}"), "--"]);
    // the oldest entry still in the branch: an agent may have reset it to another commit
    let held = |id: &str| git(project, &["merge-base", "--is-ancestor", id, &format!("refs/heads/{branch}")]).ok();
    let (first, said) = log.out.lines().rev().filter_map(|l| l.split_once(' ')).find(|(id, _)| held(id))?;
    if said == setup::FIRST_MESSAGE {
        return None;
    }
    if said != setup::BEFORE_TEAM_MESSAGE {
        return Some(first.to_string());
    }
    let under = git(project, &["rev-parse", "--verify", "--quiet", &format!("{first}^")]);
    under.ok().then(|| under.out.trim().to_string())
}

/// Bring a branch back at `tip`, its log starting where it left `from` (a branch or a commit; may be empty), so
/// `made_from` still answers. `born`: when it was first made, so that the agent's steps from before still count.
pub(super) fn restore_branch(project: &str, branch: &str, from: &str, tip: &str, born: Option<i64>) -> GitResult {
    let met = if from.is_empty() { None } else { Some(git(project, &["merge-base", from, tip])).filter(|m| m.ok()) };
    let at = born.map(|s| format!("@{s} +0000"));
    let env: Vec<(&str, &std::ffi::OsStr)> = at.iter().map(|a| ("GIT_COMMITTER_DATE", a.as_ref())).collect();
    let args = ["branch", branch, met.as_ref().map_or(tip, |m| m.out.trim())];
    let made = run(project, &args, &env, vec![], REVIEW_GIT_TIMEOUT);
    if !made.ok() {
        return made;
    }
    git(project, &["update-ref", &format!("refs/heads/{branch}"), tip])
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

/// What the person can do about a merge refused outside the review, by an agent's session or the command line.
const REVIEW_COMMITS: &str = "Merge from the review to commit those edits first.";

/// The refusal for files with a staged version that differs from the file (`two_versions`); `again`: merge or undo.
pub(crate) fn staged_refusal(files: &[String], again: &str) -> String {
    let named: Vec<String> = files.iter().map(|f| format!("`{f}`")).collect();
    let (has, it) = if files.len() == 1 { ("has", "it") } else { ("have", "them") };
    let named = util::and_list(&named, 3);
    format!("{named} {has} a staged version that differs from the file. Commit or unstage {it}, then {again} again.")
}

/// Whether the checkout is in the middle of a merge, rebase or the like, by what git leaves in its folder.
pub(crate) fn unfinished(checkout: &str) -> bool {
    // `git` reads a container's copy through a git folder of its own, without these
    let dir = match worktree::clone_root(checkout) {
        Some(root) => root.join(".git"),
        None => PathBuf::from(git(checkout, &["rev-parse", "--absolute-git-dir"]).out.trim()),
    };
    // conflicts without a marker: `git stash pop` leaves those
    setup::UNFINISHED.iter().any(|m| dir.join(m).exists()) || !git(checkout, &["ls-files", "-u"]).out.is_empty()
}

/// Whether a merge, rebase or the like of the person's own holds `branch`, which is checked out at `checkout`. git
/// lists the folder of a rebase or bisect as on no branch.
pub(super) fn under_way(project: &str, branch: &str, checkout: Option<&str>) -> bool {
    if let Some(checkout) = checkout {
        return unfinished(checkout);
    }
    let holds = |folder: &str| {
        let dir = git(folder, &["rev-parse", "--absolute-git-dir"]).out;
        ["rebase-merge/head-name", "rebase-apply/head-name", "BISECT_START"].iter().any(|f| {
            let held = std::fs::read_to_string(Path::new(dir.trim()).join(f)).unwrap_or_default();
            held.trim().strip_prefix("refs/heads/").unwrap_or(held.trim()) == branch
        })
    };
    let listed = git(project, &["worktree", "list", "--porcelain"]).out;
    let mut folders = listed.split("\n\n").filter(|w| w.lines().any(|l| l == "detached"));
    folders.any(|w| w.lines().next().and_then(|l| l.strip_prefix("worktree ")).is_some_and(holds))
}

/// The files a refusal names: those the merge changes, else every uncommitted edit.
pub(super) fn refused_files(edits: &[String], merging: &[String]) -> Vec<String> {
    let same: Vec<String> = edits.iter().filter(|e| merging.contains(e)).cloned().collect();
    if same.is_empty() { edits.to_vec() } else { same }
}

/// The refusal for files the merge would write or commit that git ignores: no commit of them first, as they can hold
/// passwords.
pub(super) fn ignored_refusal(files: &[String]) -> String {
    let named: Vec<String> = files.iter().map(|f| format!("`{f}`")).collect();
    let them = if files.len() == 1 { "it" } else { "them" };
    let named = util::and_list(&named, 3);
    format!("This merge changes {named}, which git ignores in your project folder. Move {them}, then merge again.")
}

/// The refusal when every refused file still holds the uncommitted edits the team started from (assieme/start).
pub(super) fn start_edits_refusal(files: &[String]) -> String {
    format!(
        "{} still {} the uncommitted edits this team started from. {REVIEW_COMMITS}",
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
    format!("{first} {REVIEW_COMMITS}")
}

/// The changed files in an agent's copy, each new one by its own name.
pub(super) fn changed_in(path: &str) -> Vec<String> {
    let r = git(path, &["status", "--porcelain=v1", "-z", "--no-renames", "--untracked-files=all"]);
    r.out.split('\0').filter_map(|e| e.get(3..)).map(String::from).collect()
}

/// Keep the copy's unsaved changes, new files included and ignored and `private` ones left out, as a commit under
/// `keep`. An index of its own, so the copy stays as it is.
pub(super) fn keep_unsaved(project: &str, path: &str, keep: &str, private: &[String]) -> Result<(), String> {
    // a copy of its index, not a fresh one: it knows which files Assieme changed for its own use and hides from git
    let (_dir, index) = index_copy(path).map_err(|e| e.to_string())?;
    let env = [("GIT_INDEX_FILE", index.as_os_str())];
    let step = |args: &[&str]| {
        let o = worktree::within(path, args, &env, git_limit(REVIEW_GIT_TIMEOUT)).map_err(|e| e.to_string())?;
        let said = |b: &[u8]| String::from_utf8_lossy(b).trim().to_string();
        if o.status.success() { Ok(said(&o.stdout)) } else { Err(said(&o.stderr)) }
    };
    let except: Vec<String> = private.iter().map(|f| format!(":(top,exclude,literal){f}")).collect();
    step(&[&["add", "-A", "--", "."][..], &except.iter().map(String::as_str).collect::<Vec<_>>()].concat())?;
    if !private.is_empty() {
        // one the agent staged itself
        let staged: Vec<String> = private.iter().map(|f| format!(":(top,literal){f}")).collect();
        step(&[&["reset", "-q", "--"][..], &staged.iter().map(String::as_str).collect::<Vec<_>>()].concat())?;
    }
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
    let r = git(project, &["merge-tree", "--write-tree", "--name-only", "--no-messages", "-z", base, branch]);
    match r.code {
        0 => Some(vec![]),
        1 => Some(r.out.split('\0').skip(1).filter(|f| !f.is_empty()).map(String::from).collect()),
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
