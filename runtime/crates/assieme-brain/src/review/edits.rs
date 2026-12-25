//! The person's own edits: kept without touching a file, compared with an agent's version line by line, and committed.
use super::*;
use std::collections::HashSet;
use std::ffi::OsStr;

/// A file both sides changed, and the lines of the person's version that differ; no lines for a binary or deleted file.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub(crate) struct Clash {
    pub(crate) file: String,
    pub(crate) lines: Vec<(u32, u32)>,
}

/// Why the person's edits were not committed: git's or the check's words, and the listed files the check changed.
#[derive(Debug)]
pub(super) struct NotCommitted {
    pub(super) said: String,
    pub(super) check: bool,
    pub(super) changed: Vec<String>,
}

/// `GitResult::code` of a git stopped at its limit.
const STOPPED: i32 = -2;

/// git as in the person's terminal: with their login shell's PATH, which hooks and filters look their programs up in,
/// and with input. Never in a container agent's copy, whose own settings and hooks must not run here.
pub(super) fn run(checkout: &str, args: &[&str], env: &[(&str, &OsStr)], input: Vec<u8>, limit: Duration) -> GitResult {
    run_until(checkout, args, env, input, limit, None)
}

/// [`run`] that also ends once `stop` says so ([`setup::run_until`]), with the code of one stopped at its limit.
fn run_until(
    checkout: &str,
    args: &[&str],
    env: &[(&str, &OsStr)],
    input: Vec<u8>,
    limit: Duration,
    stop: Option<&dyn Fn() -> bool>,
) -> GitResult {
    let said = |code, err| GitResult { code, out: String::new(), err };
    if worktree::is_clone(checkout) {
        return said(-1, "This copy belongs to a container.".into());
    }
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(checkout).args(args).env("PATH", setup::person_path()).envs(env.iter().copied());
    match setup::run_until(cmd, Some(input), git_limit(limit), stop) {
        Ok(Some(o)) => GitResult {
            code: o.status.code().unwrap_or(-1),
            out: String::from_utf8_lossy(&o.stdout).into_owned(),
            err: String::from_utf8_lossy(&o.stderr).into_owned(),
        },
        Ok(None) => {
            said(STOPPED, format!("git took longer than {} seconds and was stopped.", git_limit(limit).as_secs()))
        }
        Err(e) => said(-1, e.to_string()),
    }
}

/// Tell git again what is on the disk: `reset --keep`, `reset --merge` and `read-tree -u` refuse a file saved again with
/// the same content. A lock another git holds for a moment is waited for; the next step tells of any other failure.
pub(super) fn refresh(checkout: &str) {
    again(&|| run(checkout, &["update-index", "-q", "--refresh"], &[], vec![], REVIEW_GIT_TIMEOUT).code != 128);
}

/// Try `f` for up to a second.
fn again(f: &dyn Fn() -> bool) {
    for _ in 0..10 {
        if f() {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn names(out: &str) -> impl Iterator<Item = &str> {
    out.split('\0').filter(|f| !f.is_empty())
}

/// `files` as input for `--pathspec-from-file=- --pathspec-file-nul`. Not `git --literal-pathspecs`: hooks inherit it,
/// and their own patterns, such as `*.py`, would match no file.
fn literal(files: &[String]) -> Vec<u8> {
    files.iter().map(|f| format!(":(literal){f}\0")).collect::<String>().into_bytes()
}

/// The files with a staged version that differs from the file itself; one of the two would be lost.
pub(crate) fn two_versions(checkout: &str, files: &[String]) -> Result<Vec<String>, String> {
    let r = git(checkout, &STATUS);
    if !r.ok() {
        return Err(r.err.trim().to_string());
    }
    let (mut both, mut removed) = (BTreeSet::new(), vec![]);
    for (xy, file) in names(&r.out).filter_map(|e| e.split_at_checked(3)) {
        match xy {
            "D  " => removed.push(file.to_string()),
            _ if !xy[..2].contains(' ') => drop(both.insert(file.to_string())),
            _ => {}
        }
    }
    // staged as deleted, while the file is still there
    let there = untracked(checkout, &removed).ok_or("git could not list the files.")?;
    both.extend(there.into_iter().filter(|f| removed.contains(f)));
    both.retain(|f| files.contains(f));
    Ok(both.into_iter().collect())
}

/// Those of `files` that are untracked and that git ignores, by any of its lists.
pub(super) fn ignored(checkout: &str, files: &[String]) -> Result<Vec<String>, String> {
    let mut there = untracked(checkout, files).ok_or("git could not list the files.")?;
    // git does not say it of a file behind a link to a folder: an ordinary edit, which git never writes or commits
    let linked = |f: &str| Path::new(f).ancestors().skip(1).any(|a| Path::new(checkout).join(a).is_symlink());
    there.retain(|f| files.contains(f) && !linked(f));
    // without the index, in which `[a]*.py` would also find a tracked `aa.py`; `./` as a name can start with `:`
    let args = ["check-ignore", "--no-index", "-z", "--stdin"];
    let input: String = there.iter().map(|f| format!("./{f}\0")).collect();
    let r = run(checkout, &args, &[], input.into_bytes(), REVIEW_GIT_TIMEOUT);
    match r.code {
        0 | 1 => Ok(names(&r.out).filter_map(|f| f.strip_prefix("./")).map(String::from).collect()),
        _ => Err(r.err.trim().to_string()),
    }
}

/// Those of `merging` that git would write over without a word in the project folder once the person switches it back to
/// `base`: ignored and untracked there, and not in `base` yet. None when the folder has `base` checked out (`checkout`).
pub(super) fn ignored_away(
    project: &str,
    base: &str,
    checkout: Option<&str>,
    merging: &[String],
) -> Result<Vec<String>, String> {
    let top = git(project, &["rev-parse", "--show-toplevel"]).out;
    let top = top.trim_end_matches('\n');
    if merging.is_empty() || top.is_empty() || checkout == Some(top) {
        return Ok(vec![]);
    }
    let has = git(top, &["ls-tree", "-r", "-z", "--name-only", "--full-tree", base]);
    if !has.ok() {
        return Err(has.err.trim().to_string());
    }
    let has: HashSet<&str> = names(&has.out).collect();
    let new: Vec<String> = merging.iter().filter(|f| !has.contains(f.as_str())).cloned().collect();
    ignored(top, &untracked(top, &new).ok_or("git could not list the files.")?)
}

/// Those of `files`, named from the top of the repository, that are private files the person ticked for the team
/// (`ticked`, where an empty name is every file): their project folder ignores them and `base` doesn't have them. An agent's own .gitignore has no say.
pub(super) fn private(project: &str, ticked: &[String], base: &str, mut files: Vec<String>) -> Vec<String> {
    if ticked.is_empty() {
        return vec![];
    }
    let prefix = git(project, &["rev-parse", "--show-prefix"]).out; // the project may be a folder in its repository
    let prefix = prefix.trim_end_matches('\n');
    files.retain(|f| f.strip_prefix(prefix).is_some_and(|f| ticked.iter().any(|t| Path::new(f).starts_with(t))));
    if files.is_empty() {
        return files;
    }
    let tracked = git(project, &["ls-tree", "-r", "-z", "--name-only", "--full-tree", base]).out;
    let tracked: HashSet<&str> = names(&tracked).collect();
    files.retain(|f| !tracked.contains(f.as_str()));
    let input: String = files.iter().map(|f| format!("./{}\0", &f[prefix.len()..])).collect();
    let args = ["check-ignore", "--no-index", "-z", "--stdin"];
    let r = run(project, &args, &[], input.into_bytes(), REVIEW_GIT_TIMEOUT);
    if [0, 1].contains(&r.code) {
        let ignored: HashSet<&str> = names(&r.out).filter_map(|f| f.strip_prefix("./")).collect();
        files.retain(|f| ignored.contains(&f[prefix.len()..]));
    } // else git can't tell, so all of them count as private
    files.sort();
    files.dedup();
    files
}

/// `parent` with `files` as they are in `checkout`, as a commit no branch has. No file, index or branch changes, and no
/// hook runs.
pub(super) fn snapshot(checkout: &str, parent: &str, files: &[String], message: &str) -> Result<String, String> {
    snapshot_at(checkout, parent, files, message, &[])
}

/// [`snapshot`] with the date of `parent`: the same edits are the same commit, however often the review looks.
pub(super) fn look_at(checkout: &str, parent: &str, files: &[String], message: &str) -> Result<String, String> {
    let date = format!("{} +0000", git(checkout, &["log", "-1", "--format=%ct", parent, "--"]).out.trim());
    snapshot_at(
        checkout,
        parent,
        files,
        message,
        &["GIT_AUTHOR_DATE", "GIT_COMMITTER_DATE"].map(|k| (k, date.as_ref())),
    )
}

fn snapshot_at(
    checkout: &str,
    parent: &str,
    files: &[String],
    message: &str,
    date: &[(&str, &OsStr)],
) -> Result<String, String> {
    let (_dir, index) = index_copy(checkout).map_err(|e| e.to_string())?;
    let step = |args: &[&str], input: Vec<u8>| {
        let env = [date, &[("GIT_INDEX_FILE", index.as_os_str())]].concat();
        let r = run(checkout, args, &env, input, REVIEW_GIT_TIMEOUT);
        if r.ok() { Ok(r.out.trim().to_string()) } else { Err(r.err.trim().to_string()) }
    };
    step(&["read-tree", parent], vec![])?;
    step(&["update-index", "--add", "--remove", "--replace", "-z", "--stdin"], files.join("\0").into_bytes())?;
    let tree = step(&["write-tree"], vec![])?;
    step(&[identity(checkout), &["commit-tree", &tree, "-p", parent, "-m", message]].concat(), vec![])
}

/// `tree` with `files` as commit `from` has them.
pub(super) fn with_files(project: &str, tree: &str, from: &str, files: &[String]) -> Result<String, String> {
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let index = dir.path().join("index");
    let step = |args: &[&str], input: String| {
        let env = [("GIT_INDEX_FILE", index.as_os_str())];
        let r = run(project, args, &env, input.into_bytes(), REVIEW_GIT_TIMEOUT);
        if r.ok() { Ok(r.out) } else { Err(r.err.trim().to_string()) }
    };
    // `:<mode> <mode> <id> <id> <status>`, then the file
    let differ = step(&["diff-tree", "-r", "-z", "--no-renames", "--no-abbrev", tree, from], String::new())?;
    let mut entries = String::new();
    let differ: Vec<&str> = names(&differ).collect();
    for [about, file] in differ.as_chunks::<2>().0.iter().filter(|[_, file]| files.iter().any(|f| f == file)) {
        let about: Vec<&str> = about.split(' ').collect();
        entries += &format!("{} {}\t{file}\0", about[1], about[3]);
    }
    step(&["read-tree", tree], String::new())?;
    step(&["update-index", "-z", "--replace", "--index-info"], entries)?;
    Ok(step(&["write-tree"], String::new())?.trim().to_string())
}

/// Whether git can write the files that differ in `to`, tried in a folder of its own: a filter that fails or a full
/// disk stops git half way, with some files written and others gone.
pub(super) fn can_write(checkout: &str, from: &str, to: &str) -> Result<(), String> {
    let (_dir, index) = index_copy(checkout).map_err(|e| e.to_string())?;
    let scratch = tempfile::tempdir().map_err(|e| e.to_string())?;
    let env = [("GIT_INDEX_FILE", index.as_os_str())];
    let step = |args: &[&str], input: String, limit: Duration| {
        let r = run(checkout, args, &env, input.into_bytes(), limit);
        if r.ok() { Ok(r.out) } else { Err(r.err.trim().to_string()) }
    };
    let args = ["diff-tree", "-r", "-z", "--name-only", "--no-renames", "--diff-filter=d", from, to];
    let files = step(&args, String::new(), REVIEW_GIT_TIMEOUT)?;
    step(&["read-tree", to], String::new(), REVIEW_GIT_TIMEOUT)?;
    let prefix = format!("--prefix={}/", scratch.path().display());
    step(&["checkout-index", "--quiet", &prefix, "-z", "--stdin"], files, TESTS_TIMEOUT).map(drop)
}

pub(super) fn kept_name(team: &str, role: &str) -> String {
    format!("refs/assieme/edits/{team}/{role}/{}", uuid::Uuid::new_v4().simple())
}

/// Keep a commit no branch has under a name of its own, so git never cleans it up. Never pruned.
pub(super) fn keep(project: &str, team: &str, role: &str, commit: &str) -> Result<(), String> {
    let r = git(project, &["update-ref", &kept_name(team, role), commit]);
    if r.ok() { Ok(()) } else { Err(r.err.trim().to_string()) }
}

/// The files the commits `mine` and `theirs` can't be merged in, with the lines as `mine` counts them.
pub(super) fn clashes(project: &str, mine: &str, theirs: &str) -> Result<Vec<Clash>, String> {
    let plain = "merge.conflictStyle=merge"; // `clash_lines` reads its markers
    let args = ["-c", plain, "merge-tree", "--write-tree", "--name-only", "--no-messages", "-z", mine, theirs];
    let r = git(project, &args);
    match r.code {
        0 => return Ok(vec![]),
        1 => {}
        _ => return Err(r.err.trim().to_string()),
    }
    let mut listed = names(&r.out);
    let tree = listed.next().unwrap_or_default();
    let clash = |f: &str| {
        let (from, to) = (format!("{mine}:{f}"), format!("{tree}:{f}"));
        // fails when a side has no such file, which has no lines to name either
        let d = git(project, &["diff", "-U0", "--no-color", "--no-ext-diff", "--no-textconv", &from, &to]);
        // a file where the other side has a folder is listed as `file~side`
        let sides = [mine, theirs].map(|side| format!("~{}", side.replace('/', "_")));
        let file = sides.iter().find_map(|side| f.strip_suffix(side.as_str())).unwrap_or(f);
        Clash { file: file.to_string(), lines: if d.ok() { clash_lines(&d.out) } else { vec![] } }
    };
    Ok(listed.map(clash).collect())
}

/// The lines between `<<<<<<<` and `=======` as the old side of `diff` numbers them: the diff adds the markers around
/// lines both sides have. A range without lines, of lines the person deleted, is left out.
fn clash_lines(diff: &str) -> Vec<(u32, u32)> {
    let (mut out, mut before, mut start) = (vec![], 0, None);
    for line in diff.lines() {
        if let Some(old) = line.strip_prefix("@@ -").and_then(|l| l.split(' ').next()) {
            let (at, n) = old.split_once(',').unwrap_or((old, "1"));
            let (at, n) = (at.parse().unwrap_or(0u32), n.parse().unwrap_or(0u32));
            before = if n == 0 { at } else { at + n - 1 }; // the last old line above what the hunk adds
        } else if start.is_none() && line.starts_with("+<<<<<<<") {
            start = Some(before + 1);
        } else if line.starts_with("+=======")
            && let Some(from) = start.take()
            && from <= before
        {
            out.push((from, before));
        }
    }
    out
}

/// Take the checkout's files from commit `from` to `to` and keep its uncommitted edits, now unstaged. `point` moves the
/// branch or HEAD, after the files; the edits are kept in git as `kept` first. With a clash, no file, index or branch
/// has changed. Ask `two_versions` and `untracked` first: neither a second version nor a file in the way is looked for.
pub(crate) fn carry(
    checkout: &str,
    from: &str,
    to: &str,
    kept: &str,
    point: &dyn Fn() -> Result<(), String>,
) -> Result<Vec<Clash>, String> {
    let step = |args: &[&str], input: Vec<u8>, limit: Duration| {
        let r = run(checkout, args, &[], input, limit);
        if r.ok() { Ok(r.out) } else { Err(r.err.trim().to_string()) }
    };
    let git = |args: &[&str]| step(args, vec![], REVIEW_GIT_TIMEOUT);
    let edits = folder_edits(checkout, &[]).ok_or("git could not read the folder.")?;
    let mine = snapshot(checkout, from, &edits, &edits_message(&edits))?;
    let tree = format!("{to}^{{tree}}");
    let args = ["commit-tree", &tree, "-p", from, "-m", "The version to go to"];
    let theirs = git(&[identity(checkout), &args].concat())?.trim().to_string();
    let found = clashes(checkout, &mine, &theirs)?;
    if !found.is_empty() {
        return Ok(found);
    }
    let result = git(&["merge-tree", "--write-tree", &mine, &theirs])?.trim().to_string();
    can_write(checkout, &mine, &result)?;
    git(&["update-ref", kept, &mine])?;

    let index = git(&["rev-parse", "--git-path", "index"])?;
    let (_dir, was) = index_copy(checkout).map_err(|e| e.to_string())?;
    // the marks `git update-index` hides a file's local edits with, by Assieme itself and by people; `read-tree` drops
    // them, and then they would show as edits
    let marks = git(&["ls-files", "-v", "-z"])?;
    // the index as if the edits were committed: git now sees a file changed since then, and refuses to write over it
    let ready = git(&["read-tree", &mine]).map(|_| refresh(checkout));
    let moved = ready.and_then(|()| step(&["read-tree", "-m", "-u", &mine, &result], vec![], TESTS_TIMEOUT));
    if let Err(e) = moved {
        let _ = std::fs::copy(&was, Path::new(checkout).join(index.trim()));
        return Err(format!("{e}\nYour edits from before are kept in git as {kept}."));
    }
    point()?;
    // the branch has moved: from here on a failure only leaves edits staged or hidden files showing
    again(&|| git(&["reset", "--quiet"]).is_ok());
    let there: HashSet<String> = names(&git(&["ls-files", "-z"]).unwrap_or_default()).map(String::from).collect();
    let hide = |mark: &str, is: fn(char) -> bool| {
        let of = names(&marks).filter_map(|l| l.split_once(' ')).filter(|(m, _)| m.starts_with(is));
        let files = of.map(|(_, f)| f).filter(|f| there.contains(*f)).map(|f| format!("{f}\0")).collect::<String>();
        again(&|| {
            step(&["update-index", mark, "-z", "--stdin"], files.clone().into_bytes(), REVIEW_GIT_TIMEOUT).is_ok()
        });
    };
    hide("--skip-worktree", |m| m.eq_ignore_ascii_case(&'S'));
    hide("--assume-unchanged", |m| m.is_ascii_lowercase());
    Ok(vec![])
}

/// What a file holds, to see whether a check changed it; None when it is gone.
fn content(path: &Path) -> Option<Vec<u8>> {
    if let Ok(to) = std::fs::read_link(path) {
        return Some(to.into_os_string().into_encoded_bytes());
    }
    Some(sha1::Sha1::digest(std::fs::read(path).ok()?).to_vec())
}

/// The locks a stopped `git commit --only` leaves behind, which would fail every later git command.
fn locks(checkout: &str) -> HashSet<PathBuf> {
    let dir = git(checkout, &["rev-parse", "--absolute-git-dir"]).out;
    let is_lock = |name: &str| name == "index.lock" || name.starts_with("next-index-") && name.ends_with(".lock");
    let entries = std::fs::read_dir(dir.trim()).into_iter().flatten().flatten();
    entries.filter(|e| e.file_name().to_str().is_some_and(is_lock)).map(|e| e.path()).collect()
}

/// The commits of `since`, oldest first, each with its first line.
pub(super) fn made(checkout: &str, since: &str) -> Vec<(String, String)> {
    let args = ["log", "--reverse", "--first-parent", "--no-show-signature", "--format=%H %s", since];
    let log = run(checkout, &args, &[], vec![], REVIEW_GIT_TIMEOUT);
    let lines = log.out.lines().filter(|_| log.ok()).filter_map(|l| l.split_once(' '));
    lines.map(|(id, said)| (id.to_string(), said.to_string())).collect()
}

/// The one of the commits `made` that took the edits in `files`: by its message, or by its files when a hook wrote
/// another message. A commit a hook makes of its own is neither.
pub(super) fn ours<'a>(
    checkout: &str,
    made: &'a [(String, String)],
    message: &str,
    files: &[String],
) -> Option<&'a String> {
    let subject = message.lines().next().unwrap_or_default();
    let takes_all = |id: &str| {
        let args = ["diff-tree", "--root", "--no-commit-id", "--name-only", "--no-renames", "-r", "-z", id];
        let r = run(checkout, &args, &[], vec![], REVIEW_GIT_TIMEOUT);
        let taken: HashSet<_> = names(&r.out).collect();
        r.ok() && !files.is_empty() && files.iter().all(|f| taken.contains(f.as_str()))
    };
    let said = made.iter().find(|(_, said)| said.contains(subject));
    said.or_else(|| made.iter().find(|(id, _)| takes_all(id))).map(|(id, _)| id)
}

/// Whether the project has a hook that can refuse a commit.
pub(super) fn has_checks(checkout: &str) -> bool {
    let at = run(checkout, &["rev-parse", "--git-path", "hooks"], &[], vec![], REVIEW_GIT_TIMEOUT).out;
    let hooks = Path::new(checkout).join(at.trim());
    ["pre-commit", "commit-msg"].iter().any(|h| util::executable(&hooks.join(h)))
}

/// Commit exactly `files` as they are in `checkout`, on its branch, with the person's own hooks; the new commit. What
/// else is staged stays staged. When it fails, no file, index or branch has changed, except what a hook itself changed.
/// Ask `two_versions` first: a staged version that differs from its file is not kept. Once `stop` says so the commit
/// ends as it does at `limit`.
pub(super) fn commit_edits(
    checkout: &str,
    files: &[String],
    message: &str,
    limit: Duration,
    stop: &dyn Fn() -> bool,
) -> Result<String, NotCommitted> {
    let refused = |said: &str| NotCommitted { said: said.trim().to_string(), check: false, changed: vec![] };
    let git = |args: &[&str]| run(checkout, args, &[], vec![], REVIEW_GIT_TIMEOUT);
    // without a file, `reset` and `commit` would take every file there is
    let on_until = |args: &[&str], files: &[String], limit: Duration, stop: Option<&dyn Fn() -> bool>| {
        let from_input = ["--pathspec-from-file=-", "--pathspec-file-nul"];
        let args = [args, &from_input].concat();
        (!files.is_empty()).then(|| run_until(checkout, &args, &[], literal(files), limit, stop))
    };
    let on = |args: &[&str], files: &[String], limit: Duration| on_until(args, files, limit, None);
    let head = git(&["rev-parse", "--quiet", "--verify", "HEAD"]);
    let since = match head.code {
        0 => format!("{}..HEAD", head.out.trim()),
        1 => "HEAD".to_string(), // the branch has no commit yet
        _ => return Err(refused(&head.err)),
    };
    let staged = git(&["diff", "--cached", "--name-only", "--no-renames", "-z"]);
    let Some(mut new) = untracked(checkout, files).filter(|_| staged.ok()) else { return Err(refused(&staged.err)) };
    new.retain(|f| files.contains(f));
    let was: Vec<_> = files.iter().map(|f| content(&Path::new(checkout).join(f))).collect();
    let had = locks(checkout);
    // after any other failure a lock belongs to a git command of the person's own
    let unlock = |r: &GitResult| {
        for lock in locks(checkout).difference(&had).filter(|_| r.code == STOPPED) {
            let _ = std::fs::remove_file(lock);
        }
    };

    if let Some(added) = on(&["add", "-N", "-f"], &new, REVIEW_GIT_TIMEOUT).filter(|r| !r.ok()) {
        unlock(&added);
        return Err(refused(&added.err));
    }
    let commit = [identity(checkout), &["commit", "--only", "--quiet", "-m", message]].concat();
    let Some(r) = on_until(&commit, files, limit, Some(stop)) else {
        return Err(refused("There are no edits to commit."));
    };
    unlock(&r);

    // a hook that fails or hangs after the commit was made does not undo it, and may add commits of its own
    let made = made(checkout, &since);
    if let Some(commit) = ours(checkout, &made, message, files).or(made.last().map(|c| &c.0).filter(|_| r.ok())) {
        // hooks work on an index of git's own: what they formatted or added is not in the folder's index yet
        let theirs: HashSet<_> = names(&staged.out).collect();
        let whole = git(&["diff-tree", "--root", "--no-commit-id", "--name-only", "--no-renames", "-r", "-z", commit]);
        let others = names(&whole.out).filter(|f| !theirs.contains(f)).map(String::from);
        let reset: Vec<_> = files.iter().cloned().chain(others).collect();
        on(&["reset", "--quiet"], &reset, REVIEW_GIT_TIMEOUT);
        return Ok(commit.to_string());
    }

    on(&["reset", "--quiet"], &new, REVIEW_GIT_TIMEOUT);
    let same = |(f, was): &(&String, &Option<Vec<u8>>)| content(&Path::new(checkout).join(f)) == **was;
    let changed = files.iter().zip(&was).filter(|f| !same(f)).map(|(f, _)| f.clone()).collect();
    let said = [r.err.trim(), r.out.trim()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n");
    Err(NotCommitted { said, check: has_checks(checkout), changed })
}

/// Commit every edit in an agent's copy, new files too, without the project's checks: the work still goes through the
/// tests and the person's review. When it fails, the copy is as it was.
pub(super) fn commit_all(copy: &str, message: &str) -> Result<(), String> {
    let git = |args: &[&str]| run(copy, args, &[], vec![], REVIEW_GIT_TIMEOUT);
    let head = || git(&["rev-parse", "--verify", "HEAD"]).out;
    let (before, had) = (head(), locks(copy));
    let index = Path::new(copy).join(git(&["rev-parse", "--git-path", "index"]).out.trim());
    let (_dir, was) = index_copy(copy).map_err(|e| e.to_string())?;
    let step = |args: &[&str]| {
        let r = git(args);
        for lock in locks(copy).difference(&had).filter(|_| r.code == STOPPED) {
            let _ = std::fs::remove_file(lock);
        }
        let said = [r.err.trim(), r.out.trim()].into_iter().find(|s| !s.is_empty()).unwrap_or_default().to_string();
        if r.ok() { Ok(r.out) } else { Err(said) }
    };
    let done = step(&["add", "-A"]).and_then(|_| {
        // git commits a repository inside the copy as a link only: its files would go with the copy at the merge
        let staged = step(&["diff", "--cached", "--raw", "--no-renames", "-z"])?;
        let staged: Vec<&str> = names(&staged).collect();
        let inner = staged.chunks(2).find(|c| c[0].split(' ').nth(1) == Some("160000")).map(|c| c[1]);
        if let Some(inner) = inner {
            return Err(format!("{inner} is a git repository of its own."));
        }
        step(&[identity(copy), &["commit", "--no-verify", "--quiet", "-m", message]].concat())
    });
    // a hook that fails or hangs after the commit was made does not undo it
    match done {
        Err(e) if head() == before => {
            std::fs::copy(&was, index).map_err(|io| format!("{e} {io}"))?;
            Err(e)
        }
        _ => Ok(()),
    }
}
