//! Merging, undoing and discarding a branch, archiving its copy, and opening a pull request.
use super::agent::{ByAgent, MOVED, merge_result, passed};
use super::*;
use crate::activity::{self, GONE, Removal};
use crate::newteam::Starter;

/// What Undo needs to bring a merged agent back; it is also the row's `restore` in the Activity log.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Undo {
    team: String,
    role: String,
    project: String,
    base: String,
    branch: String,
    path: String,
    tip: String,
    old: String,
    new: String,
    notes: Vec<String>,
    archived: bool,
    clone: bool,
    kept: bool,
    /// The commit that took in the person's saved edits before the merge: Undo makes them uncommitted again.
    #[serde(default)]
    saved: Option<String>,
    #[serde(default)]
    born: Option<i64>,
}

/// One removal at a time, so a double click starts one agent.
static REMOVING: Mutex<()> = Mutex::new(());

/// git starts taking a merge out in an agent's new copy; the agent resolves what conflicts and commits it.
fn start_revert(rec: &Undo, copy: &str) -> Result<(), BrainError> {
    let Undo { project, base, new, .. } = rec;
    if !git(copy, &["merge-base", "--is-ancestor", new, "HEAD"]).ok() {
        let on = git(project, &["branch", "--show-current"]).out.trim().to_string();
        return Err(BrainError::new(if on == *base {
            format!("`{base}` no longer has this merge, so there is no work to remove.")
        } else if on.is_empty() {
            format!(
                "Your project folder is on no branch, and its version doesn't have this merge. Switch it to `{base}`, then try again."
            )
        } else {
            format!(
                "Your project folder is on `{on}`, which doesn't have this merge. Switch it to `{base}`, then try again."
            )
        }));
    }
    let r = run(copy, &["revert", "-m", "1", "--no-commit", new], &[], vec![], REVIEW_GIT_TIMEOUT);
    if !git(copy, &["rev-parse", "--verify", "--quiet", "REVERT_HEAD"]).ok() {
        return Err(BrainError::new(format!("Git could not start removing this merge: {}", r.err.trim())));
    }
    if git(copy, &["diff", "--cached", "--quiet", "HEAD", "--"]).ok() {
        return Err(BrainError::new(format!("`{base}` no longer has these changes, so there is no work to remove.")));
    }
    Ok(())
}

/// What a merge does with the person's folder and the files they saved for the team.
#[derive(Default)]
pub(super) struct Plan {
    /// The commit `base` moves to before the merge (`Joined`), when that is needed.
    pub(super) onto: Option<String>,
    /// The saved files the merge brings into `base`: committed first with `onto`, else by the merge itself.
    pub(super) saved: Vec<String>,
    /// The person's edits the merge waits for.
    pub(super) edits: Vec<String>,
    /// Those of `edits` that git ignores: a merge never takes them (owner, 24 Dec).
    pub(super) ignored: Vec<String>,
    /// The files the merge changes.
    pub(super) merging: Vec<String>,
}

/// What Undo needs to bring discarded work back: its branch at `tip`, its copy, and the unsaved edits kept under
/// `unsaved`. It is the discard row's `restore` in the Activity log.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Discarded {
    team: String,
    role: String,
    project: String,
    base: String,
    branch: String,
    path: String,
    tip: String,
    /// The commit its branch was made from (`made_from`); a record from before it was kept has none.
    #[serde(default)]
    made: Option<String>,
    unsaved: Option<String>,
    #[serde(default)]
    born: Option<i64>,
    clone: bool,
    /// The reviewer comments the discard hid: Undo shows them again.
    #[serde(default)]
    notes: BTreeSet<String>,
}

/// Why a merge or discard can no longer be undone.
enum Ended {
    MovedOn,
    Pushed,
    StartedAgain,
    Gone,
}

/// What this merge's Undo can never get past again, unlike an edit in the way; None while it can work. Undo asks it
/// before anything else and Activity before it offers one, so no row offers an Undo that fails for one of these.
fn merge_ended(rec: &Undo) -> Option<Ended> {
    let Undo { project, base, branch, path, .. } = rec;
    let back = rec.saved.as_ref().unwrap_or(&rec.old);
    let now = tip(project, base);
    if now.is_empty() {
        return Some(Ended::Gone);
    }
    // an undo that was stopped right after it moved the branch: what is left is to bring the agent's work back
    let moved = now == *back && !has_branch(project, branch);
    if !moved && now != rec.new {
        return Some(Ended::MovedOn);
    }
    let remote = format!("refs/remotes/origin/{base}");
    if git(project, &["rev-parse", "--verify", "--quiet", &remote]).ok()
        && git(project, &["merge-base", "--is-ancestor", &rec.new, &remote]).ok()
    {
        return Some(Ended::Pushed);
    }
    (rec.archived && (has_branch(project, branch) || Path::new(path).exists())).then_some(Ended::StartedAgain)
}

fn discard_ended(rec: &Discarded) -> Option<Ended> {
    let back = has_branch(&rec.project, &rec.branch) || (!rec.path.is_empty() && Path::new(&rec.path).exists());
    match Path::new(&rec.project).is_dir() {
        false => Some(Ended::Gone),
        true => back.then_some(Ended::StartedAgain),
    }
}

/// What came into the base after this merge, for "Undo has ended: …". A merge counts once, whatever it brought.
fn since(rec: &Undo) -> String {
    let Undo { project, base, old, new, .. } = rec;
    if !git(project, &["merge-base", "--is-ancestor", new, base]).ok() {
        return GONE.into(); // the branch was rewritten: the merge is no longer in it
    }
    let quoted = ["-c", "core.quotepath=on"]; // both lists name a file the same way, one a line
    let names = ["--name-only", "--no-renames", "--no-ext-diff"];
    let brought = git(project, &[&quoted[..], &["diff"], &names, &[old, new, "--"]].concat()).out;
    let brought: BTreeSet<&str> = brought.lines().collect();
    let range = format!("{new}..{base}");
    let log = ["log", "--first-parent", "--merges", "-m", "--format=%x00"];
    let merges = git(project, &[&quoted[..], &log, &names, &[&range, "--"]].concat()).out;
    let same = merges.split('\0').filter(|m| m.lines().any(|f| brought.contains(f))).count();
    let commits = git(project, &["rev-list", "--count", "--first-parent", &range, "--"]).out;
    match (same, commits.trim()) {
        (1, _) => "1 later merge changes the same files.".into(),
        (0, "1") => format!("{base} has 1 later commit."),
        (0, n) => format!("{base} has {n} later commits."),
        (n, _) => format!("{n} later merges change the same files."),
    }
}

/// The app shows its list of edits again after these words.
const EDITS_CHANGED: &str = "Your edits changed since.";

/// The message of the commit that holds the person's own edits.
pub(super) fn edits_message(files: &[String]) -> String {
    match files.len() {
        0..=3 => format!("Edits to {}", util::and_list(files, 3)),
        n => format!("Edits to {n} files"),
    }
}

/// The person's edits as a commit on `base` that no branch has, and the lines `theirs` changes too.
fn compared(
    project: &str,
    base: &str,
    checkout: &str,
    edits: &[String],
    theirs: &str,
) -> Result<(String, Vec<Clash>), String> {
    let mine = look_at(checkout, &tip(project, base), edits, &edits_message(edits))?;
    let onto = joined(project, &mine, theirs, edits).map_or(mine.clone(), |j| j.commit);
    Ok((mine, clashes(project, &onto, theirs)?))
}

/// git with the project's remote, within 2 minutes.
pub(super) fn remote_git(project: &str, args: &[&str], failed: &str) -> Result<std::process::Output, ReviewError> {
    let mut cmd = Command::new("git");
    let env = crate::runtime::clean_env(&std::env::vars().collect());
    // a password prompt would hang the brain
    cmd.args(["-C", project]).args(args).env_clear().envs(env).env("GIT_TERMINAL_PROMPT", "0");
    let out = setup::run(cmd, None, PUSH_TIMEOUT).map_err(|e| err(format!("{failed}: {e}")))?;
    out.ok_or_else(|| err(format!("{failed}: it took over 2 minutes.")))
}

/// Until when a merge or discard made now can be undone, as Activity counts it.
fn undo_until() -> String {
    crate::quiet::stamp(status::now_utc() + jiff::SignedDuration::from_hours(24))
}

impl Review {
    /// How `commit` merges into `base`. The person's uncommitted edits in the checkout of `base` keep it back, except
    /// the ones saved for the team and unchanged since: those are committed first (owner, 22 Dec).
    pub(super) fn plan(&self, project: &str, base: &str, commit: &str) -> Result<Plan, ReviewError> {
        self.plan_after(project, base, commit, &[])
    }

    /// [`Self::plan`] once `base` has the person's edits in the files `own`.
    fn plan_after(&self, project: &str, base: &str, commit: &str, own: &[String]) -> Result<Plan, ReviewError> {
        let joined = joined(project, base, commit, own);
        let has_them = joined.as_ref().filter(|j| j.brings.is_empty());
        let merging = merge_files(project, has_them.map_or(base, |j| &j.commit), commit);
        let checkout = checkout_of(project, base);
        let mut edits = match &checkout {
            None => vec![],
            Some(c) => folder_edits(c, &merging)
                .ok_or_else(|| err(format!("Couldn't read your {base} checkout with git, so nothing was merged.")))?,
        };
        let mut private = match &checkout {
            Some(c) if !edits.is_empty() => ignored(c, &edits).map_err(err)?,
            _ => vec![],
        };
        for file in ignored_away(project, base, checkout.as_deref(), &merging).map_err(err)? {
            for list in [&mut edits, &mut private] {
                if !list.contains(&file) {
                    list.push(file.clone());
                    list.sort();
                }
            }
        }
        let mut plan = Plan { edits, merging, ignored: private, ..Plan::default() };
        let Some(Joined { commit: onto, brings }) = joined else { return Ok(plan) };
        if brings.is_empty() {
            // without it, a saved line the person took out would come back with no conflict to tell
            let needed = !own.is_empty() || conflicts(project, base, commit).is_none_or(|f| !f.is_empty());
            plan.onto = needed.then_some(onto);
            return Ok(plan);
        }
        if let Some(c) = checkout.filter(|_| !plan.edits.is_empty()) {
            if plan.ignored.is_empty() && plan.edits.iter().all(|e| brings.contains(e)) && holds(&c, base, &onto) {
                (plan.onto, plan.edits) = (Some(onto), vec![]);
            } else {
                // name what keeps it back, not the saved files that would be committed
                let same = |e: &String| {
                    let unchanged = || same_as_commit(&c, &onto, std::slice::from_ref(e));
                    brings.contains(e) && !plan.ignored.contains(e) && unchanged()
                };
                let since: Vec<String> = plan.edits.iter().filter(|e| !same(e)).cloned().collect();
                if !since.is_empty() {
                    plan.edits = since;
                }
            }
        }
        plan.saved = brings;
        Ok(plan)
    }

    /// `review.folder_edits`: what the review watches while a merge is refused for the person's own edits.
    pub fn folder_edits(&self, team: &str, role: &str) -> Result<Value, ReviewError> {
        let (project, base, branch, _) = self.worktree(team, role)?;
        let Plan { edits, ignored, .. } = self.plan(&project, &base, &branch)?;
        // to compare a file is to copy it into git: never one git ignores
        let rest: Vec<String> = edits.iter().filter(|e| !ignored.contains(e)).cloned().collect();
        let mut clashes = match checkout_of(&project, &base).filter(|_| !rest.is_empty()) {
            Some(c) => compared(&project, &base, &c, &rest, &branch).map_err(err)?.1,
            None => vec![],
        };
        clashes.retain(|c| !ignored.contains(&c.file));
        Ok(json!({"files": edits, "ignored": ignored, "clashes": clashes}))
    }

    /// Commit the person's edits a merge waits for, when `listed` names exactly those; the commit and the one before
    /// it. A refusal changes no file, index or branch; `commit_edits` says what a failed commit leaves.
    fn commit_own(
        &self,
        [team, role]: [&str; 2],
        [project, base, checkout]: [&str; 3],
        Plan { edits, saved, merging, .. }: &Plan,
        expected: &str,
        listed: &[String],
        steps: Option<&Steps>,
    ) -> Result<(String, String), ReviewError> {
        let staged = two_versions(checkout, &[&edits[..], &saved[..]].concat()).map_err(err)?;
        if !staged.is_empty() {
            return Err(err(staged_refusal(&staged, "merge")));
        }
        if listed.is_empty() {
            let named = refused_files(edits, merging);
            let start = start_commit(project, base, expected);
            return Err(err(match start.is_some_and(|s| same_as_commit(checkout, &s, &named)) {
                true => start_edits_refusal(&named),
                false => edits_refusal(edits, merging),
            }));
        }
        if edits.iter().collect::<BTreeSet<_>>() != listed.iter().collect() {
            return Err(err(EDITS_CHANGED));
        }
        let (copy, clashes) = compared(project, base, checkout, edits, expected).map_err(err)?;
        if !clashes.is_empty() {
            let files: Vec<String> = clashes.into_iter().map(|c| c.file).collect();
            return Err(err(format!(
                "Your uncommitted edits and {role}'s work change the same lines in {}.",
                util::and_list(&files, 3)
            )));
        }
        let failed = |check: bool, changed: &[String], said: String| {
            let first = if check { "Your edits could not be committed." } else { "Git could not commit your edits." };
            let more = if changed.is_empty() { String::new() } else { format!(" Changed: {}.", changed.join(", ")) };
            ReviewError { message: format!("{first}{more}"), detail: said }
        };
        keep(project, team, role, &copy).map_err(|e| failed(false, &[], e))?; // from before a check can change a file
        let message = edits_message(edits);
        steps.map_or(Ok(()), |s| s.committing(checkout, &message, edits))?;
        let ends = || steps.is_some_and(Steps::ends);
        let made = commit_edits(checkout, edits, &message, TESTS_TIMEOUT, &ends).map_err(|e| {
            steps.and_then(|s| s.ended(&e.changed)).unwrap_or_else(|| failed(e.check, &e.changed, e.said))
        })?;
        steps.map_or(Ok(()), Steps::merging)?;
        let old = git(project, &["rev-parse", &format!("{made}^")]).out.trim().to_string();
        Ok((made, old))
    }

    /// Refused when `expected` conflicts with what `base` holds before the merge.
    fn no_conflict(project: &str, base: &str, plan: &Plan, expected: &str, role: &str) -> Result<(), ReviewError> {
        let found = conflicts(project, plan.onto.as_deref().unwrap_or(base), expected).unwrap_or_default();
        if found.is_empty() {
            return Ok(());
        }
        Err(err(format!("This conflicts with {base} in {}. Ask {role} to fix that first.", found.join(", "))))
    }

    pub(super) fn write_log(&self, mut entry: Value) {
        entry["at"] = json!(crate::quiet::stamp(status::now_utc()));
        if entry["by"].is_null() {
            entry["by"] = json!("you");
        }
        entry["ok"] = json!(true);
        live::log(&self.log.clone().unwrap_or_else(live::log_path), &entry);
    }

    pub(super) fn same_tip(project: &str, branch: &str, expected: &str, role: &str) -> Result<(), ReviewError> {
        if expected.is_empty() {
            return Err(err(format!("Pass tip: the commit review.get shows for {role}.")));
        }
        if tip(project, branch) == expected {
            Ok(())
        } else {
            Err(err(format!("{role} added commits since you looked. Look again first.")))
        }
    }

    /// Keep the tip under refs/assieme, stop the agent, remove its folder and branch. Returns what went wrong, if
    /// anything. The branch must go: `worktree::ensure` refuses a role whose branch has no worktree.
    /// `discard`: the copy goes even with unsaved changes, which are kept under this ref; None leaves such a copy.
    pub(super) fn archive(
        &self,
        name: &str,
        role: &str,
        at: [&str; 3],
        tip: &str,
        discard: Option<&str>,
    ) -> Option<String> {
        let force = discard.is_some();
        let [project, branch, path] = at;
        let secs = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let keep = format!("refs/assieme/archive/{name}/{role}/{secs}");
        if !git(project, &["update-ref", &keep, tip]).ok() {
            return Some("Couldn't set its work aside, so its copy was left in place.".into());
        }
        let agent = match self.agent(name, role) {
            Ok(a) => a,
            Err(e) => return Some(e.message),
        };
        // no note to its lead: that would cost it a turn for work the person has just dealt with
        if agent["live"] == true
            && let Err(e) = self.rt.replace(&agent)
        {
            return Some(format!("Couldn't stop {role}: {e}"));
        }
        if worktree::is_clone(path) {
            self.sync(name); // its last commits live only in the copy until now
        }
        // a commit made after the person looked, before the agent stopped: `branch -D` below would lose it
        let late = self::tip(project, branch);
        let mut late_note = None;
        if !late.is_empty() && late != tip {
            if !git(project, &["update-ref", &format!("{keep}-late"), &late]).ok() {
                return Some(format!(
                    "{role} committed after you looked, and that commit couldn't be set aside, so its copy was left in place."
                ));
            }
            late_note = Some(format!("{role} committed after you looked; that commit is kept under {keep}-late."));
        }
        if self.kept(name).contains_key(role) {
            // brought over (step 30): its folder and branch belong to the other tool
            if let Err(e) = newteam::team_folder(&self.teams, name).and_then(|f| newteam::clear_worktree(&f, role)) {
                return Some(e.message);
            }
            let short = path.replacen(&crate::rules::home(), "~", 1);
            return Some(format!(
                "Its folder stays in {short}: {} owns it.",
                worktree::tool_name(path).unwrap_or("the tool it came from")
            ));
        }
        // shortcut: not a container agent's, as git never adds files in a copy a container wrote; keep those once a
        // safe way to read them exists
        if let Some(keep) = discard.filter(|_| !worktree::is_clone(path) && dirty(path))
            && let base = self.base(project, branch).unwrap_or(tip.into())
            && let Err(e) =
                keep_unsaved(project, path, keep, &private(project, &self.ticked(name), &base, changed_in(path)))
        {
            return Some(format!("Couldn't keep its unsaved changes, so its copy was left in place: {e}"));
        }
        self.archive_script(project, name, role, path);
        if worktree::is_clone(path) {
            // a container agent's copy: its commits are already in the project
            if dirty(path) && !force {
                return Some("Its copy has uncommitted changes, so it was left in place.".into());
            }
            let head = git(path, &["rev-parse", "HEAD"]);
            let safe = head.ok() && {
                let (h, to) = (head.out.trim(), if late.is_empty() { tip } else { &late });
                h.is_empty() || git(project, &["merge-base", "--is-ancestor", h, to]).ok()
            };
            if !safe {
                return Some("Its copy has commits Assieme couldn't bring back, so it was left in place.".into());
            }
            let _ = std::fs::remove_dir_all(path);
        } else if Path::new(path).is_dir() {
            let r =
                git(project, &[&["worktree", "remove"][..], if force { &["--force"] } else { &[] }, &[path]].concat());
            if !r.ok() {
                return Some(format!("Couldn't clean up its copy: {}", r.err.trim()));
            }
        }
        if !branch.starts_with(&format!("assieme/{name}/")) {
            // brought over, its folder gone meanwhile: never theirs
            return Some(format!("Its branch {branch} isn't Assieme's, so it was left as it is."));
        }
        let r = git(project, &["branch", "-D", branch]);
        (!r.ok()).then(|| format!("Couldn't delete its branch: {}", r.err.trim())).or(late_note)
    }

    /// The team's archive script (brought over, step 30) in the copy about to go, if the person said yes to it.
    pub(super) fn archive_script(&self, project: &str, name: &str, role: &str, path: &str) {
        if worktree::is_clone(path) {
            return; // a container agent wrote these files; they never run on the Mac
        }
        let line = newteam::team_folder(&self.teams, name)
            .ok()
            .and_then(|f| team_file(&f))
            .and_then(|t| t.get("scripts")?.get("archive")?.as_str().map(String::from));
        let Some(line) =
            line.filter(|l| !l.is_empty() && Path::new(path).is_dir() && scripts::allowed(name, "archive", l))
        else {
            return;
        };
        let got = scripts::run(&line, path, project, None, 300.0);
        let ok = got["ok"] == true;
        let reason = if ok { "Ran the team archive script" } else { "The archive script didn't finish" };
        let detail = got["output"].as_str().unwrap_or("");
        live::record(live::Record {
            action: "archive-script",
            agent: role,
            reason,
            failed: !ok,
            detail,
            team: Some(name),
            by: "assieme",
            ..Default::default()
        });
    }

    /// Merges `commit`, the one the person saw; `branch` only names the work in the message.
    pub(super) fn do_merge(
        &self,
        project: &str,
        base: &str,
        branch: &str,
        commit: &str,
        role: &str,
    ) -> Result<(String, String), ReviewError> {
        let message = format!("Merge {role}'s work ({branch})");
        let old = tip(project, base);
        if let Some(checkout) = checkout_of(project, base) {
            let merging = |c: &str| git(c, &["rev-parse", "--verify", "--quiet", "MERGE_HEAD"]).ok();
            let clean = !dirty(&checkout);
            // a conflict is for git merge to report
            let result = git(project, &["merge-tree", "--write-tree", base, commit]);
            if result.ok() {
                can_write(&checkout, base, result.out.trim())
                    .map_err(|e| err(format!("Couldn't merge: git can't write the files. {e}")))?;
            }
            let args = ["merge", "--no-ff", "--no-edit", "-m", &message, commit];
            let r = run(&checkout, &args, &[], vec![], TESTS_TIMEOUT);
            if !r.ok() {
                let said = format!("{}{}", r.err, r.out);
                let new = tip(project, base);
                if new != old && git(project, &["merge-base", "--is-ancestor", commit, &new]).ok() {
                    if merging(&checkout) {
                        git(&checkout, &["merge", "--quit"]); // the commit is made; its MERGE_HEAD would block the next merge
                    }
                    return Ok((old, new)); // stopped after the merge commit was made (a slow post-merge hook): it stands
                }
                // a hook that failed or was stopped before the commit leaves the merge's files staged and no MERGE_HEAD;
                // `reset --merge` clears them, and only a checkout that was clean has none of the person's own to lose
                refresh(&checkout); // a hook may have saved the merge's files again
                let cleared = if merging(&checkout) {
                    Some(git(&checkout, &["merge", "--abort"]))
                } else {
                    clean.then(|| git(&checkout, &["reset", "--merge"]))
                };
                if let Some(c) = cleared.as_ref().filter(|c| !c.ok()) {
                    let why = if c.err.contains("index.lock") {
                        "git left .git/index.lock behind. If no git command is running there, delete that file, then run git reset --merge.".to_string()
                    } else {
                        format!("{} Run git reset --merge there.", c.err.trim())
                    };
                    return Err(err(format!(
                        "Couldn't merge: {} The stopped merge couldn't be cleared from your {base} checkout: {why}",
                        said.trim()
                    )));
                }
                if said.contains("local changes") || said.contains("untracked working tree files") {
                    return Err(err(LOCAL_CHANGES));
                }
                if cleared.is_none() {
                    return Err(err(format!(
                        "Couldn't merge: {} Check git status in your {base} checkout: the stopped merge may have left files staged there.",
                        said.trim()
                    )));
                }
                return Err(err(format!("Couldn't merge: {}", said.trim())));
            }
        } else {
            // main isn't checked out anywhere, so no files to update
            let tree = git(project, &["merge-tree", "--write-tree", base, commit]);
            if !tree.ok() {
                // exit 1 still prints a tree, with conflict markers in its files
                return Err(err(format!(
                    "Couldn't merge: {}",
                    if tree.err.is_empty() { &tree.out } else { &tree.err }.trim()
                )));
            }
            let tree_id = tree.out.split_whitespace().next().unwrap_or("");
            let made = git(project, &["commit-tree", tree_id, "-p", base, "-p", commit, "-m", &message]);
            let done = git(project, &["update-ref", &format!("refs/heads/{base}"), made.out.trim(), &old]);
            if !made.ok() || !done.ok() {
                return Err(err(format!(
                    "Couldn't merge: {}",
                    if made.err.is_empty() { &done.err } else { &made.err }.trim()
                )));
            }
        }
        Ok((old, tip(project, base)))
    }

    /// `commit`: the person's own uncommitted edits, as `folder_edits` listed them, to commit first.
    pub fn merge(
        &self,
        team: &str,
        role: &str,
        tip: &str,
        force: bool,
        commit: &[String],
    ) -> Result<Value, ReviewError> {
        let out = self.merged(team, role, tip, force, commit)?;
        tasks::merged(team, role, out["base"].as_str().unwrap_or(""), out["undo"].as_str().unwrap_or(""), None);
        Ok(out)
    }

    pub(super) fn merged(
        &self,
        team: &str,
        role: &str,
        expected: &str,
        force: bool,
        commit: &[String],
    ) -> Result<Value, ReviewError> {
        self.merged_by(team, role, expected, force, commit, None)
    }

    /// `by`: an agent with Full control asks for it, after its own tests. That agent goes on in its copy, so the copy
    /// and the branch stay.
    pub(super) fn merged_by(
        &self,
        team: &str,
        role: &str,
        expected: &str,
        force: bool,
        commit: &[String],
        by: Option<&ByAgent>,
    ) -> Result<Value, ReviewError> {
        let steps = (!commit.is_empty()).then(|| self.begin_steps(team, role)).transpose()?;
        let _op = match &steps {
            Some(s) => s.turn(&self.lock)?,
            None => lock(&self.lock),
        };
        let (project, compared, branch, path) = self.worktree(team, role)?;
        Self::same_tip(&project, &branch, expected, role)?;
        let base = self.goes_to(&project, &branch)?;
        if self.ahead(&project, &base, &own_from(&project, &base, expected), expected) == 0 {
            return Err(err(format!("{role} has nothing new to merge.")));
        }
        if dirty(&path) {
            return Err(err(format!("{role} has uncommitted changes. Ask it to commit them first.")));
        }
        let base = start_own_branch(&project, &base).map_err(err)?;
        let checkout = checkout_of(&project, &base);
        if under_way(&project, &base, checkout.as_deref()) {
            return Err(err(format!(
                "Your {base} checkout is in the middle of a merge or rebase. Finish it, then merge again."
            )));
        }
        let mut plan = self.plan(&project, &base, expected)?;
        Self::no_conflict(&project, &base, &plan, expected, role)?;
        let onto = plan.onto.as_deref().unwrap_or(&base);
        let stored = self.stored_tests(&project, expected).filter(|t| t["untested"] != true);
        let tests = stored.as_ref().map(|t| t["state"].clone());
        let agent = self.agent(team, role)?; // known even when forced: a core that doesn't answer is never "not running"
        if let Some(by) = by {
            if merge_result(&project, onto, expected).as_deref() != Ok(by.tested) {
                return Err(err(MOVED));
            }
        } else if !force {
            // the branch is no worse than its base, proven for both as they are now
            let covered = || {
                tip(&project, &compared) == tip(&project, &base)
                    && self.claim_check_at(team, role, Some(expected))["covers"] == true
            };
            let ran = stored.as_ref().filter(|t| t["state"] != "none" && t["state"] != "running");
            let on = tests_run::tested_on(&project, onto, expected);
            if ran.is_some_and(|t| !tests_run::is_on(&project, t, expected, &on)) {
                return Err(err(format!(
                    "{base} has changed since the tests ran. Open Review to test this work together with it, then merge."
                )));
            }
            match &tests {
                None => {
                    return Err(err("The tests have not run on this commit yet. Open Review to run them, then merge."));
                }
                Some(s) if s == "bad" && covered() => {}
                Some(s) if s == "bad" || s == "running" => {
                    let together = if on == expected { "" } else { &format!(" together with {base}") };
                    return Err(err(format!("The tests have not passed on this branch{together}.")));
                }
                Some(s) if s == "none" => {
                    return Err(err("The tests did not run on this change. Open Review to see why, then merge."));
                }
                _ => {}
            }
        }
        if !force && by.is_none() && agent["working"] == true {
            return Err(err(format!("{role} is still working.")));
        }
        if !force && by.is_none() && self.claim_check(team, role)["state"] == "pending" {
            return Err(err(format!(
                "Assieme is still checking on {base} whether the tests {role} named fail there too."
            )));
        }
        let notes: BTreeSet<String> =
            self.notes(&project, role, &branch).iter().filter_map(|n| n["id"].as_str().map(String::from)).collect();
        let (clone, kept) = (worktree::is_clone(&path), self.kept(team).contains_key(role));
        self.no_private(team, role, [&project, &base, expected], "merge")?;
        if !plan.ignored.is_empty() {
            return Err(err(ignored_refusal(&plan.ignored)));
        }
        // the person's own edits: never stashed, reset or merged over, whatever `force` says
        let committed = std::mem::take(&mut plan.edits);
        let mut own = None;
        // uncommitted again, as before
        let take_back = |now: &str, to: &str, e: ReviewError| match move_base(&project, &base, now, to) {
            Ok(()) => e,
            Err(_) => {
                ReviewError { message: format!("{} Your edits stay committed on {base}.", e.message), detail: e.detail }
            }
        };
        if let Some(checkout) = checkout.filter(|_| !committed.is_empty()) {
            plan.edits = committed.clone();
            let (made, old) =
                self.commit_own([team, role], [&project, &base, &checkout], &plan, expected, commit, steps.as_ref())?;
            // what the merge does now that they are committed; a check may also have changed another file
            let again = self.plan_after(&project, &base, expected, &committed).and_then(|p| match &p.edits[..] {
                [] => Self::no_conflict(&project, &base, &p, expected, role).map(|()| p),
                // the list is not new, so asking again would not help
                left if left.iter().all(|f| committed.contains(f)) => Err(err(format!(
                    "Git could not commit your edits. Still uncommitted: {}.",
                    util::and_list(left, 3)
                ))),
                _ => Err(err(EDITS_CHANGED)),
            });
            plan = again.map_err(|e| take_back(&made, &old, e))?;
            own = Some((made, old));
        }
        steps.as_ref().map_or(Ok(()), Steps::merging)?; // the edits it was to commit may be gone
        let Plan { onto, saved, .. } = plan;
        let uncommit = |now: Option<&String>, before: Option<&String>, e: ReviewError| {
            let to = own.as_ref().map(|(_, old)| old).or(before);
            match (now.or(own.as_ref().map(|(made, _)| made)), to) {
                (Some(now), Some(to)) => take_back(now, to, e),
                _ => e,
            }
        };
        let before = onto.as_ref().map(|o| take_in(&project, &base, o)).transpose().map_err(|e| {
            uncommit(None, None, err(format!("Couldn't commit your saved files, so nothing was merged: {e}")))
        })?;
        let (at, new) = self
            .do_merge(&project, &base, &branch, expected, role)
            .map_err(|e| uncommit(onto.as_ref(), before.as_ref(), e))?;
        let (made, old) = own.unzip();
        let (was, old) = (at.clone(), old.or(before).unwrap_or(at));
        let took_in = onto.filter(|_| !saved.is_empty());
        let files = git(&project, &["diff", "--name-only", "-z", "-M", &was, &new]).out;
        let files = files.split('\0').filter(|f| !f.is_empty()).count();
        // the merge stands: old notes showing again is the lesser problem
        let _ = Self::set_ignored(&project, &Self::ignored(&project).union(&notes).cloned().collect());
        let previewed = by.is_none() && (lock(&self.on_archive))(team, role)["stopped"] == true;
        let born = crate::reviewer::turn::branch_born(&project, &branch).map(|t| t.as_second());
        let problem = match by {
            Some(_) => None,
            None => self.archive(team, role, [&project, &branch, &path], expected, None),
        };
        let uid = uuid::Uuid::new_v4().simple().to_string();
        let undo = Undo {
            team: team.into(),
            role: role.into(),
            project,
            base: base.clone(),
            branch,
            path,
            tip: expected.into(),
            old,
            new,
            notes: notes.into_iter().collect(),
            archived: by.is_none() && problem.is_none(),
            clone,
            kept,
            saved: took_in.clone().or(made),
            born,
        };
        let first = |whose: &str, files: &[String]| match files {
            [] => String::new(),
            _ => format!("{whose} edits in {} were committed first. ", util::and_list(files, 3)),
        };
        let first = first("Your saved", if took_in.is_some() { &saved } else { &[] }) + &first("Your", &committed);
        let task = tasks::in_hand(team, role);
        let work = task.as_ref().map_or("work".into(), |t| format!("“{t}”"));
        let untested = match by {
            Some(a) => Some(a.tests.to_string()),
            None => stored.as_ref().and_then(|t| passed(t, &base, true).ok()),
        };
        let untested = untested.filter(|t| t.starts_with("No tests ran")).map(|t| format!("{t}."));
        let (who, whose, reason) = match by {
            None => ("You", format!("{role}'s"), problem.as_deref().unwrap_or("Its copy was cleaned up.").to_string()),
            Some(a) if a.name == role => (a.name, "its".into(), format!("{}.", a.tests)),
            Some(a) => (a.name, format!("{role}'s"), format!("{}.", a.tests)),
        };
        self.write_log(json!({"id": uid, "team": team, "agent": role, "action": "merge", "undo": true,
                              "by": by.map(|_| "agent"), "title": format!("{who} merged {whose} {work} into {base}"),
                              "reason": first + &reason, "restore": undo, "task": task, "files": files, "base": base,
                              "actor": by.map(|a| a.name), "no_tests": untested}));
        lock(&self.state).undos.insert(uid.clone(), undo);
        Ok(
            json!({"role": role, "base": base, "problem": problem, "undo": uid, "preview_stopped": previewed, "tests": tests,
                   "undo_until": undo_until(), "committed": committed}),
        )
    }

    /// After a brain restart the undo record is only in the Activity row's `restore`: take it back, unless still held.
    pub fn remember(&self, id: &str, restore: &Value) {
        if let Ok(undo) = serde_json::from_value::<Undo>(restore.clone()) {
            lock(&self.state).undos.entry(id.to_string()).or_insert(undo);
        }
    }

    /// The person's edits an undo from `new` to `back` must keep. Refused before any change when git could not keep
    /// them: another git operation under way, a staged version of its own, or an untracked file where the undo writes.
    fn can_go_back(&self, checkout: &str, base: &str, new: &str, back: &str) -> Result<Vec<String>, ReviewError> {
        let unread = || err(format!("Couldn't read your {base} checkout with git, so nothing was undone."));
        let made = git(checkout, &["diff", "--name-only", "--no-renames", "--diff-filter=A", "-z", new, back]);
        let made: Vec<String> = made.out.split('\0').filter(|f| !f.is_empty() && made.ok()).map(String::from).collect();
        let in_way = untracked(checkout, &made).ok_or_else(unread)?;
        if !in_way.is_empty() {
            let named: Vec<String> = in_way.iter().map(|f| format!("`{f}`")).collect();
            let (is, it) = if named.len() == 1 { ("is", "it") } else { ("are", "them") };
            return Err(err(format!(
                "{} in your project folder {is} in the way. Move {it}, then undo again.",
                util::and_list(&named, 3)
            )));
        }
        let edits = folder_edits(checkout, &[]).ok_or_else(unread)?;
        match two_versions(checkout, &edits).map_err(err)?.as_slice() {
            [] => Ok(edits),
            staged => Err(err(staged_refusal(staged, "undo"))),
        }
    }

    /// Why the merge or discard with this `restore` can't be undone although its 24 hours have not passed, in the words
    /// after "Undo has ended: "; None while it can. It asks git each time: origin and the agent's branch move too.
    pub fn later(&self, restore: &Value) -> Option<String> {
        let merge: Option<Undo> = serde_json::from_value(restore.clone()).ok();
        let role = text_of(&restore["role"]);
        let ended = match &merge {
            Some(rec) => merge_ended(rec)?,
            None => match serde_json::from_value::<Discarded>(restore.clone()) {
                Ok(rec) => discard_ended(&rec)?,
                Err(_) => Ended::Gone,
            },
        };
        Some(match (ended, &merge) {
            (Ended::MovedOn, Some(rec)) => since(rec),
            (Ended::Pushed, _) => "this merge has already been pushed.".into(),
            (Ended::StartedAgain, _) => format!("{role} has started again."),
            _ => GONE.into(),
        })
    }

    /// `review.remove`: a new builder takes out a merge that can no longer be undone, in its own copy. The person
    /// reviews and merges its work like any other.
    pub fn remove(&self, id: &str, starter: &Starter) -> Result<Value, BrainError> {
        let _one = lock(&REMOVING);
        let entries = activity::entries(self.log.as_deref(), None);
        let merge = entries.iter().find(|e| e["id"] == id && e["action"] == "merge");
        let (merge, rec) = merge
            .and_then(|e| Some((e, serde_json::from_value::<Undo>(e["restore"].clone()).ok()?)))
            .ok_or_else(|| BrainError::new("This merge is no longer in Activity."))?;
        let Undo { team, role, base, .. } = &rec;
        let undone = activity::undone(&entries);
        match activity::removal(merge, &entries, &undone) {
            Removal::By(name) => return Err(BrainError::new(format!("{name} is removing this merge already."))),
            Removal::Open if !undone.contains(id) => {}
            _ => {
                return Err(BrainError::new(format!(
                    "`{base}` no longer has this merge, so there is no work to remove."
                )));
            }
        }
        if activity::within_undo(merge) && self.later(&merge["restore"]).is_none() {
            return Err(BrainError::new("This merge can still be undone. Choose Undo in Activity."));
        }
        // "tester's “Flaky test cleanup”", as the merge's own row has it
        let title =
            merge["title"].as_str().and_then(|t| t.split_once(" merged ")?.1.strip_suffix(&format!(" into {base}")));
        let work = title.map_or_else(
            || format!("{role}'s work"),
            |w| match w.strip_prefix("its ") {
                Some(own) => format!("{role}'s {own}"), // an agent that merged its own
                None => w.into(),
            },
        );
        let (name, agent) = starter.next_builder(team, role)?;
        let brief = format!(
            "{}\n\n{}Remove {work} from the project. Assieme has started git revert in your copy. Keep the later work: \
             resolve the files git status lists, run the tests, then git add those files and run git commit --no-edit.",
            newteam::kind_brief("builder").trim_end(),
            team::FIRST_TASK
        );
        let new = json!({"name": name, "agent": agent, "kind": "builder", "brief": brief});
        starter.add_agent_with(team, &new, &|copy| start_revert(&rec, copy))?;
        self.write_log(json!({"id": uuid::Uuid::new_v4().simple().to_string(), "team": team, "agent": name, "action": "remove-merge", "of": id,
                              "title": format!("You started {name} to remove {work} from {base}"),
                              "reason": "You review the result before it is merged."}));
        Ok(json!({"role": name}))
    }

    pub fn undo(&self, id: &str) -> Result<Value, ReviewError> {
        let (out, team) = self.undone(id)?;
        if out["clashes"].is_null() {
            tasks::unmerged(&team, id, None);
        }
        Ok(out)
    }

    /// With `clashes` in its answer it is not undone, and no file, index or branch has changed.
    pub(super) fn undone(&self, id: &str) -> Result<(Value, String), ReviewError> {
        let _op = lock(&self.lock);
        if !lock(&self.state).undos.contains_key(id)
            && let Some(row) = live::recent_actions(self.log.as_deref(), 0).into_iter().find(|r| r["id"] == id)
        {
            self.remember(id, &row["restore"]); // after a brain restart the record is only in the Activity log
        }
        let rec = lock(&self.state).undos.get(id).cloned().ok_or_else(|| err("This can no longer be undone here."))?;
        let Undo { project, base, branch, path, .. } = &rec;
        let back = rec.saved.as_ref().unwrap_or(&rec.old);
        if let Some(ended) = merge_ended(&rec) {
            return Err(err(match ended {
                Ended::MovedOn => format!("{base} has moved on since the merge, so it can't be undone here."),
                Ended::Pushed => "This merge has already reached origin, so it can't be undone here.".into(),
                Ended::StartedAgain => format!("{} has started again, so this can't be undone here.", rec.role),
                Ended::Gone => "This can no longer be undone here.".into(),
            }));
        }
        let moved = tip(project, base) == *back && !has_branch(project, branch);
        let checkout = checkout_of(project, base);
        if under_way(project, base, checkout.as_deref()) {
            return Err(err(format!(
                "Your {base} checkout is in the middle of a merge or rebase. Finish it, then undo again."
            )));
        }
        let point = || {
            let r = git(project, &["update-ref", &format!("refs/heads/{base}"), back, &rec.new]);
            if r.ok() { Ok(()) } else { Err(r.err.trim().to_string()) }
        };
        let failed = |detail: String| ReviewError {
            message: format!("The merge could not be undone in your {base} checkout. Try again."),
            detail,
        };
        let mut kept = vec![];
        if let Some(checkout) = checkout.as_ref().filter(|_| !moved) {
            let edits = self.can_go_back(checkout, base, &rec.new, back)?;
            can_write(checkout, &rec.new, back).map_err(failed)?;
            // enough while no edited file is in the merge; it changes no file when it refuses
            refresh(checkout);
            let r = run(checkout, &["reset", "--keep", back], &[], vec![], TESTS_TIMEOUT);
            if !r.ok() {
                // with other edits now, it stopped while writing: those are not the person's to carry
                if edits.is_empty() || folder_edits(checkout, &[]).as_ref() != Some(&edits) {
                    return Err(failed(r.err));
                }
                let name = kept_name(&rec.team, &rec.role);
                let clashes = carry(checkout, &rec.new, back, &name, &point).map_err(failed)?;
                if !clashes.is_empty() {
                    return Ok((json!({"role": rec.role, "base": base, "clashes": clashes}), rec.team));
                }
                kept = edits;
            }
        } else if !moved {
            point().map_err(failed)?;
        }
        // the edits it committed are uncommitted again, unless no folder is there to hold them
        let still =
            rec.saved.as_ref().is_some_and(|s| checkout.is_none() || move_base(project, base, s, &rec.old).is_err());
        if !has_branch(project, branch) {
            restore_branch(project, branch, base, &rec.tip, rec.born);
            if branch.starts_with("assieme/") {
                worktree::set_started_from(project, branch, base); // it went with the branch
            }
        }
        if !path.is_empty() && !Path::new(path).is_dir() && !rec.clone {
            // a container's copy is cloned again when it starts
            let r = git(project, &["worktree", "add", path, branch]);
            if !r.ok() {
                return Err(err(format!("The merge is undone, but its copy didn't come back: {}", r.err.trim())));
            }
        }
        if rec.kept {
            // brought over: it works in that folder on that branch again
            let back = Map::from_iter([("worktree".to_string(), json!(path)), ("branch".to_string(), json!(branch))]);
            newteam::team_folder(&self.teams, &rec.team)
                .and_then(|f| newteam::rewrite_role(&f, &rec.role, &back))
                .map_err(|e| err(e.message))?;
        }
        let rest = Self::ignored(project).difference(&rec.notes.iter().cloned().collect()).cloned().collect();
        let _ = Self::set_ignored(project, &rest);
        lock(&self.state).undos.remove(id);
        self.write_log(json!({"id": uuid::Uuid::new_v4().simple().to_string(), "team": rec.team, "agent": rec.role,
                              "action": "undo-merge", "of": id, "undo": false, "title": format!("You undid the merge of {}'s work", rec.role),
                              "reason": if still { format!("Its work is back, ready to review. Your saved edits stay committed on {base}.") }
                                        else { "Its work is back, ready to review.".into() }}));
        self.tell_lead_undone(&rec.team, &rec.role, &rec.tip, base);
        let mut out = json!({"role": rec.role, "base": base});
        if !kept.is_empty() {
            out["kept"] = json!(kept);
        }
        Ok((out, rec.team))
    }

    pub fn discard(&self, team: &str, role: &str, tip: &str) -> Result<Value, ReviewError> {
        let out = self.discarded(team, role, tip)?;
        tasks::discarded(team, role, out["undo"].as_str(), &findings::cards(team), None);
        Ok(out)
    }

    /// Every file the work changed, also what its copy has not committed.
    fn all_files(&self, project: &str, from: &str, branch: &str, copy: &str) -> BTreeSet<String> {
        let args = ["status", "--porcelain=v1", "-z", "--no-renames", "--untracked-files=all"];
        let unsaved = if Path::new(copy).is_dir() { git(copy, &args).out } else { String::new() };
        let unsaved = unsaved.split('\0').filter_map(|e| e.get(3..)).filter(|f| !f.starts_with(".assieme/"));
        self.files(project, from, branch).iter().map(|f| text_of(&f["path"])).chain(unsaved.map(String::from)).collect()
    }

    pub(super) fn discarded(&self, team: &str, role: &str, expected: &str) -> Result<Value, ReviewError> {
        let _op = lock(&self.lock);
        let (project, _, branch, path) = self.worktree(team, role)?;
        Self::same_tip(&project, &branch, expected, role)?;
        self.agent(team, role)?;
        // for an undo, which notes the branch again: never a guess, so it may be empty
        let base = self.goes_to(&project, &branch).ok().or(worktree::started_from(&project, &branch));
        let (base, made) = (base.unwrap_or_default(), made_from(&project, &branch));
        let (clone, kept_folder) = (worktree::is_clone(&path), self.kept(team).contains_key(role));
        let notes: BTreeSet<String> =
            self.notes(&project, role, &branch).iter().filter_map(|n| n["id"].as_str().map(String::from)).collect();
        Self::set_ignored(&project, &Self::ignored(&project).union(&notes).cloned().collect())
            .map_err(|e| err(e.to_string()))?;
        (lock(&self.on_archive))(team, role);
        let task = tasks::in_hand(team, role);
        let from = match &made {
            Some(made) if base.is_empty() => made.clone(),
            _ => own_from(&project, &base, &branch),
        };
        let changed = self.all_files(&project, &from, &branch, &path);
        let keep = format!("refs/assieme/unsaved/{team}/{role}/{}", uuid::Uuid::new_v4().simple());
        let born = crate::reviewer::turn::branch_born(&project, &branch).map(|t| t.as_second());
        let problem = self.archive(team, role, [&project, &branch, &path], expected, Some(&keep));
        let kept = git(&project, &["rev-parse", "--verify", "--quiet", &keep]).ok().then_some(keep);
        let reason = problem.clone().unwrap_or("Its copy was removed.".into())
            + &kept.as_ref().map_or(String::new(), |k| format!(" Its unsaved changes are kept in git as {k}."));
        // Undo only when the branch and its folder went: a copy left in place, or another team's copy in that folder,
        // would be in the way. The unsaved commit sits on the last tip.
        let undoable = !kept_folder && !has_branch(&project, &branch) && !Path::new(&path).exists();
        let tip_now = kept.as_ref().map(|k| git(&project, &["rev-parse", &format!("{k}^")]).out.trim().to_string());
        let restore = Discarded {
            team: team.into(),
            role: role.into(),
            project,
            base,
            branch,
            path,
            made,
            tip: tip_now.filter(|t| !t.is_empty()).unwrap_or_else(|| expected.to_string()),
            unsaved: kept.clone(),
            born,
            clone,
            notes,
        };
        let uid = uuid::Uuid::new_v4().simple().to_string();
        let mut row = json!({"id": uid, "team": team, "agent": role, "action": "discard", "tip": expected, "undo": undoable,
                             "title": format!("You discarded {role}'s work"), "reason": reason, "task": task,
                             "files": (!changed.is_empty()).then_some(changed.len()),
                             "file": changed.first().filter(|_| changed.len() == 1)});
        if undoable {
            row["restore"] = json!(restore);
        }
        self.write_log(row);
        Ok(json!({"role": role, "problem": problem, "unsaved": kept, "undo": undoable.then_some(&uid),
                  "undo_until": undoable.then(undo_until)}))
    }

    /// Undo of a discard, from its Activity row's `restore`: the branch, its copy and its unsaved edits come back,
    /// ready to review; the agent stays stopped.
    pub fn undo_discard(&self, restore: &Value) -> Result<Value, ReviewError> {
        let _op = lock(&self.lock);
        let rec: Discarded =
            serde_json::from_value(restore.clone()).map_err(|_| err("This can no longer be undone here."))?;
        let Discarded { project, base, branch, path, made, tip, unsaved, clone, role, notes, .. } = &rec;
        match discard_ended(&rec) {
            Some(Ended::Gone) => return Err(err("This can no longer be undone here.")),
            Some(_) => return Err(err(format!("{role} has started again, so this can't be undone here."))),
            None => {}
        }
        let r = restore_branch(project, branch, made.as_ref().unwrap_or(base), tip, rec.born);
        if !r.ok() {
            return Err(err(format!("Couldn't bring back {role}'s branch: {}", r.err.trim())));
        }
        let _ = Self::set_ignored(project, &Self::ignored(project).difference(notes).cloned().collect());
        if branch.starts_with("assieme/") && !base.is_empty() {
            worktree::set_started_from(project, branch, base);
        }
        if !path.is_empty() && !clone {
            // a container's copy is cloned again when it starts
            let r = git(project, &["worktree", "add", path, branch]);
            if !r.ok() {
                return Err(err(format!("Its branch is back, but its copy didn't come back: {}", r.err.trim())));
            }
            if let Some(u) = unsaved {
                refresh(path); // a post-checkout hook may have saved files again
                // the kept tree into the copy, then the index back to the branch: the edits are unsaved again
                if !(git(path, &["read-tree", "-m", "-u", u]).ok() && git(path, &["reset", "-q"]).ok()) {
                    return Err(err(format!(
                        "Its branch and copy are back, but not its unsaved edits: they are kept in git as {u}."
                    )));
                }
            }
        }
        Ok(json!({"role": role, "base": base}))
    }

    /// Publishes the work up to `tip`, the commit the person looked at. `include_saved`: they agreed to publish the
    /// edits they saved for the team but never committed, which the agent's branch starts from.
    pub fn pull_request(&self, team: &str, role: &str, tip: &str, include_saved: bool) -> Result<Value, ReviewError> {
        let (project, _, branch, _) = self.worktree(team, role)?;
        Self::same_tip(&project, &branch, tip, role)?;
        let base = self.goes_to(&project, &branch)?;
        let origin = git(&project, &["remote", "get-url", "origin"]);
        if !origin.ok() {
            return Err(err("This project has no remote called origin, so there's nowhere to open a pull request."));
        }
        let met = git(&project, &["merge-base", &base, tip]);
        if base == worktree::START || !met.ok() {
            let own = own_branch(&project, &base);
            return Err(err(format!(
                "{role}'s work and {own} have no commit in common yet, so a pull request can't compare them. Merge it here instead."
            )));
        }
        let saved = self.plan(&project, &base, tip)?.saved;
        if !include_saved && !saved.is_empty() {
            return Err(err(format!(
                "This pull request would publish the edits you saved for this team in {}, which you haven't committed. Agree to that first.",
                util::and_list(&saved, 3)
            )));
        }
        self.no_private(team, role, [&project, &base, tip], "open the pull request")?;
        Self::no_ignored(role, [&project, &base, tip], "open the pull request")?;
        let remote = |args: &[&str], failed: &str| remote_git(&project, args, failed);
        let push = |args: &[&str], what: &str| {
            let failed = format!("Couldn't push {what}");
            let out = remote(&[&["push"], args].concat(), &failed)?;
            let said = String::from_utf8_lossy(&out.stderr).trim().to_string();
            if out.status.success() { Ok(()) } else { Err(err(format!("{failed}: {said}"))) }
        };
        // The pull request goes into the branch the work started from. One that origin lacks is pushed first, up to
        // the commit the work left it at: the agent's branch holds that already, so no later commit is published.
        let there =
            remote(&["ls-remote", "--exit-code", "origin", &format!("refs/heads/{base}")], "Couldn't ask origin")?;
        let base_pushed = match there.status.code() {
            Some(0) => false,
            Some(2) => {
                push(&["origin", &format!("{}:refs/heads/{base}", met.out.trim())], &base)?;
                true
            }
            _ => {
                let said = String::from_utf8_lossy(&there.stderr).trim().to_string();
                return Err(err(format!("Couldn't ask origin for {base}: {said}")));
            }
        };
        // that commit and not the branch: the agent can add another while this runs
        push(&["origin", &format!("{tip}:refs/heads/{branch}")], "the branch")?;
        git(&project, &["branch", "-q", &format!("--set-upstream-to=origin/{branch}"), &branch]);
        let sent = if base_pushed { format!("{base} and {branch}") } else { branch.clone() };
        let base_pushed = base_pushed.then_some(&base);
        let logged = |title: &str| {
            self.write_log(json!({"id": uuid::Uuid::new_v4().simple().to_string(), "team": team, "agent": role, "undo": false,
                                  "action": "pull-request", "title": title, "reason": format!("Pushed {sent} to origin.")}));
        };
        let elsewhere = json!({"url": null, "base": base, "base_pushed": base_pushed, "detail": "The branch is pushed. Open the pull request on your git host."});
        let Some(gh) = setup::agent_path("gh") else {
            logged(&format!("Pushed {role}'s branch for a pull request"));
            let github = Regex::new(r"github\.com[:/](.+?)(?:\.git)?/?$").expect("a pattern");
            return Ok(github.captures(origin.out.trim()).map_or(
                elsewhere,
                |g| json!({"url": format!("https://github.com/{}/compare/{base}...{branch}?expand=1", &g[1]), "base": base, "base_pushed": base_pushed}),
            ));
        };
        // shortcut: gh writes the text from the local branch, so a commit made during the push can be named in it (its
        // files are not published). Pass the title and body when that matters.
        let mut pr = Command::new(gh);
        pr.args(["pr", "create", "--fill", "--base", &base, "--head", &branch]).current_dir(&project);
        let Some(r) = setup::run(pr, None, PUSH_TIMEOUT).map_err(|e| err(e.to_string()))? else {
            return Err(err("The branch is pushed, but the pull request didn't open: it took over 2 minutes."));
        };
        let (stdout, stderr) = (String::from_utf8_lossy(&r.stdout), String::from_utf8_lossy(&r.stderr));
        let url = Regex::new(r"https://\S+")
            .expect("a pattern")
            .find(&format!("{stdout}{stderr}"))
            .map(|m| m.as_str().to_string());
        if let Some(url) = url.filter(|_| r.status.success() || stderr.contains("already exists")) {
            logged(&format!("Opened a pull request for {role}"));
            return Ok(json!({"url": url, "base": base, "base_pushed": base_pushed}));
        }
        if stderr.contains("known GitHub host") {
            // a remote gh knows nothing about: nothing went wrong
            logged(&format!("Pushed {role}'s branch for a pull request"));
            return Ok(elsewhere);
        }
        logged(&format!("Pushed {role}'s branch; the pull request didn't open"));
        Err(err(format!("The branch is pushed, but the pull request didn't open: {}", stderr.trim())))
    }
}
