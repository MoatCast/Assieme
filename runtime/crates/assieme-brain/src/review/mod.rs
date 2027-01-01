//! Review and merge: each agent's branch, its diff and checks, and what the person decides about it.
//!
//! Git is the source of truth: the branches `assieme/<team>/<role>` are the list. The brain keeps only test results
//! per commit and undo records, both in memory. Refusals are a `ReviewError` with a sentence for the screen.
use crate::prelude::*;
use crate::server::Handler;
use crate::team::{ROLE, TEAM};
use crate::util::{self, lock};
use crate::{adapters, agenttools, findings, live, newteam, preset, scripts, setup, status, tasks, team, worktree};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha1::Digest;
use std::process::Command;
use std::time::{Duration, SystemTime};

mod agent;
mod claim;
mod edits;
mod git;
mod merge;
mod steps;
mod tests_run;
mod views;
pub use agent::agent_handlers;
use edits::*;
pub(crate) use edits::{Clash, carry, two_versions};
use git::*;
pub(crate) use git::{folder_edits, staged_refusal, status, tip, unfinished, untracked};
use merge::*;
use steps::*;
pub(crate) use tests_run::chosen_tests;
pub use tests_run::test_command;
use tests_run::*;
use views::Heard;
pub(crate) use views::NoteBranch;

const MAX_DIFF: usize = 2_000_000;
const TEAM_TESTS: &str = "team-tests.json";
const TESTS_TIMEOUT: Duration = Duration::from_secs(900);
const PUSH_TIMEOUT: Duration = Duration::from_secs(120);
const REVIEW_GIT_TIMEOUT: Duration = Duration::from_secs(120);
const DEPENDENCIES: [&str; 3] = ["node_modules", ".venv", "venv"];
/// Each editor's command, and where its app keeps that command when the person never put it on the PATH.
const EDITORS: [(&str, &str); 4] = [
    ("cursor", "Cursor.app/Contents/Resources/app/bin/cursor"),
    ("code", "Visual Studio Code.app/Contents/Resources/app/bin/code"),
    ("zed", "Zed.app/Contents/MacOS/cli"),
    ("subl", "Sublime Text.app/Contents/SharedSupport/bin/subl"),
];

/// The first editor whose command is on the PATH, else the first whose app is in one of `apps`.
fn editor(apps: &[PathBuf], on_path: &dyn Fn(&str) -> Option<PathBuf>) -> Option<(&'static str, PathBuf)> {
    let named = || EDITORS.iter().find_map(|(e, _)| Some((*e, on_path(e)?)));
    let in_app = |(e, at): &(&'static str, &str)| Some((*e, apps.iter().map(|d| d.join(at)).find(|p| p.is_file())?));
    named().or_else(|| EDITORS.iter().find_map(in_app))
}
const LOCAL_CHANGES: &str =
    "Your main checkout has uncommitted changes in the same files. Commit or set them aside, then merge again.";

static NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9._-]*$").expect("a fixed pattern"));
static NOTE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?m)^[\s`>]*ASSIEME-NOTE\s+(\{.*\})").expect("a fixed pattern"));

static CANT_START: LazyLock<Regex> =
    // a Tauri crate checked out without its built frontend (`frontendDist`, gitignored) can't compile
    LazyLock::new(|| {
        Regex::new(
            r"(?i)No module named pytest|Failed to spawn|command not found|`frontendDist` configuration is set to",
        )
        .expect("a pattern")
    });

#[derive(Debug, Clone, PartialEq)]
pub struct ReviewError {
    pub message: String,
    pub detail: String,
}

impl From<ReviewError> for BrainError {
    fn from(e: ReviewError) -> BrainError {
        BrainError { message: e.message, detail: Some(e.detail).filter(|d| !d.is_empty()) }
    }
}

fn err(message: impl Into<String>) -> ReviewError {
    ReviewError { message: message.into(), detail: String::new() }
}

fn check(state: &str, text: &str, detail: &str) -> Value {
    json!({"state": state, "text": text, "detail": detail})
}

fn text_of(v: &Value) -> String {
    v.as_str().map_or_else(|| v.to_string(), String::from)
}

fn team_file(folder: &Path) -> Option<toml::Table> {
    toml::from_str(&std::fs::read_to_string(folder.join("team.toml")).ok()?).ok()
}

type Kept = BTreeMap<String, (String, String)>;

const NO_MERGE: &str = "Don't run git merge: it is blocked for you.";

/// A merge left in the agent's copy for it to finish: what to ask it, and whether this call started the merge.
#[derive(Debug)]
struct Resolving {
    path: String,
    text: String,
    started: bool,
}

#[derive(Default)]
struct State {
    tests: BTreeMap<(String, String), Value>,
    test_locks: BTreeMap<String, Arc<Mutex<()>>>,
    undos: BTreeMap<String, Undo>,
    /// (project, "<base tip> <tests>") -> how the "already failing on main" check of those tests stands.
    claims: BTreeMap<(String, String), claim::Checked>,
    /// (team, role) of the work an agent with Full control is merging now.
    agent_merges: BTreeSet<(String, String)>,
    /// (team, role) -> the merge that runs with the person's edits to commit first.
    merging: BTreeMap<(String, String), Arc<Mutex<Now>>>,
    transcripts: BTreeMap<PathBuf, Heard>,
    /// The folder each Codex session works in, from its first line, which never changes.
    codex_folders: BTreeMap<PathBuf, String>,
    /// team -> (its refs as git lists them, its `waiting` rows): reused while no ref moves.
    waiting: BTreeMap<String, (String, Vec<Value>)>,
    /// (project, branch) -> what its result was of, for `waiting`.
    tested: BTreeMap<(String, String), Tested>,
}

/// An answer of `Review::tested_state`, which holds while no ref moved, the result ran on `on` and, for a team that
/// started from saved edits, a merge into the branch `saved.0` still goes on top of `saved.1`.
#[derive(Clone)]
struct Tested {
    refs: String,
    on: Value,
    saved: Option<(String, String)>,
    answer: &'static str,
}

/// Tells the preview of (team, role) to stop; what it answers says whether one was running.
pub type OnArchive = dyn Fn(&str, &str) -> Value + Send + Sync;
/// The reviewer that reads the work of (team, role) now, if any.
pub type Reading = dyn Fn(&str, &str) -> Option<String> + Send + Sync;

/// Review: each agent's branch, its checks, merge, undo and discard.
pub struct Review {
    rt: Runtime,
    teams: PathBuf,
    lock: Mutex<()>, // one merge, undo or discard at a time
    state: Arc<Mutex<State>>,
    on_archive: Mutex<Box<OnArchive>>,
    reading: Mutex<Box<Reading>>,
    /// The Activity log; None is the brain's own.
    pub log: Option<PathBuf>,
    /// Each team's test command, as the person chose it (§15).
    pub team_tests: PathBuf,
}

/// Every file these commits add or change, also one taken out again since.
fn brought(project: &str, commits: &[&str]) -> Result<Vec<String>, String> {
    let log = ["log", "-m", "-z", "--format=", "--name-only", "--no-renames", "--diff-filter=d"];
    let brought = git(project, &[&log[..], commits, &["--"]].concat());
    if !brought.ok() {
        return Err(brought.err.trim().into());
    }
    let files = brought.out.split('\0').map(|f| f.trim_start_matches('\n')).filter(|f| !f.is_empty());
    Ok(files.map(String::from).collect())
}

/// [`brought`] by the commits of the work.
fn committed(role: &str, [project, base, tip]: [&str; 3]) -> Result<Vec<String>, ReviewError> {
    brought(project, &[&format!("{base}..{tip}")]).map_err(|e| err(format!("Couldn't read {role}'s commits: {e}")))
}

/// The refusal for `files`, if any: `why` they can't go, and `then`, what the person asked for.
fn no_committed(role: &str, files: &[String], why: &str, then: &str) -> Result<(), ReviewError> {
    if files.is_empty() {
        return Ok(());
    }
    let named: Vec<String> = files.iter().map(|f| format!("`{f}`")).collect();
    let it = if files.len() == 1 { "it" } else { "them" };
    Err(err(format!(
        "`{role}` committed {}, {why}. Ask `{role}` to take {it} out of its commits, then {then} again.",
        util::and_list(&named, 3)
    )))
}

impl Review {
    pub fn new(rt: Runtime, teams: PathBuf) -> Review {
        Review {
            rt,
            teams,
            lock: Mutex::new(()),
            state: Arc::default(),
            on_archive: Mutex::new(Box::new(|_, _| Value::Null)),
            reading: Mutex::new(Box::new(|_, _| None)),
            log: None,
            team_tests: crate::quiet::state_dir().join(TEAM_TESTS),
        }
    }

    /// The brain stops the agent's preview before its folder goes.
    pub fn set_on_archive(&self, f: Box<OnArchive>) {
        *lock(&self.on_archive) = f;
    }

    /// The brain knows from the agents' sessions which reviewer reads whose work.
    pub fn set_reading(&self, f: Box<Reading>) {
        *lock(&self.reading) = f;
    }

    fn rows(&self, name: Option<&str>) -> Result<Vec<Value>, ReviewError> {
        let labels = name.map(|n| BTreeMap::from([(TEAM.to_string(), n.to_string())])).unwrap_or_default();
        let rows = self.rt.list(&labels, true).map_err(|_| err("The runtime did not answer."))?; // `agent` re-maps this to the UNKNOWN text
        let of = |r: &Value| r["labels"][TEAM].as_str().map(String::from);
        Ok(rows.into_iter().filter(|r| of(r).is_some_and(|t| name.is_none_or(|n| n == t))).collect())
    }

    fn known_teams(&self) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        for e in std::fs::read_dir(&self.teams).into_iter().flatten().flatten() {
            if e.file_name().to_string_lossy().starts_with('.') {
                continue; // a team folder being swapped in
            }
            let project = team_file(&e.path()).and_then(|t| t.get("project")?.as_str().map(String::from));
            if let Some(p) = project.filter(|p| Path::new(p).is_dir()) {
                out.insert(e.file_name().to_string_lossy().into_owned(), p);
            }
        }
        for r in self.rows(None).unwrap_or_default() {
            // started from the command line: no saved folder
            if let Some((head, _)) = r["cwd"].as_str().unwrap_or("").split_once("/.assieme/worktrees/")
                && Path::new(head).is_dir()
            {
                out.entry(r["labels"][TEAM].as_str().unwrap_or("").to_string()).or_insert(head.to_string());
            }
        }
        out
    }

    /// Removes the checkouts of test runs that were cut short, at brain start. The refs of a discard stay: they hold the
    /// person's only copy of its unsaved edits.
    pub(crate) fn tidy(&self) {
        let projects: BTreeSet<String> = self.known_teams().into_values().collect();
        for project in projects {
            let gate = lock(&self.state).test_locks.entry(project.clone()).or_default().clone();
            let _no_run_meanwhile = lock(&gate);
            remove_left_checkouts(&project);
        }
    }

    /// Bring a team's container branches back; a team that does not load is not synced.
    fn sync(&self, name: &str) {
        let loaded = newteam::team_folder(&self.teams, name).ok().and_then(|f| preset::load(&f, true).ok());
        if let Some(team) = loaded {
            worktree::sync(&team);
        }
    }

    /// The private files the person ticked for the team, also while the rest of its team.toml can't be used.
    fn ticked(&self, team: &str) -> Vec<String> {
        let all = newteam::team_folder(&self.teams, team).ok().and_then(|f| team_file(&f));
        let Some(all) = all else { return vec![] };
        let roles = all.get("role").and_then(|r| r.as_array()).into_iter().flatten();
        let files = roles.filter_map(|r| r.get("private_files")?.as_array()).flatten();
        files.filter_map(|f| f.as_str()).map(String::from).collect::<BTreeSet<_>>().into_iter().collect()
    }

    /// Refuses work with a private file the person ticked in any of its commits, also one taken out again since: a
    /// merge and a push bring them all. `then`: what the person asked for.
    fn no_private(&self, team: &str, role: &str, at: [&str; 3], then: &str) -> Result<(), ReviewError> {
        let ([project, base, _], ticked) = (at, self.ticked(team));
        if ticked.is_empty() {
            return Ok(());
        }
        let files = private(project, &ticked, base, committed(role, at)?);
        let kind = if files.len() == 1 { "a private file" } else { "private files" };
        no_committed(role, &files, &format!("{kind} you ticked for this team"), then)
    }

    /// Refuses to publish a file git ignores in the project folder, ticked or not: it can hold passwords.
    fn no_ignored(role: &str, [project, base, tip]: [&str; 3], then: &str) -> Result<(), ReviewError> {
        let top = git(project, &["rev-parse", "--show-toplevel"]).out; // a push also brings the files beside the project
        let top = top.trim_end_matches('\n');
        let all = [String::new()]; // the folder that every file is in
        let files = private(top, &all, base, committed(role, [project, base, tip])?);
        no_committed(role, &files, "which git ignores in your project folder", then)
    }

    fn project(&self, name: &str) -> Result<String, ReviewError> {
        if !newteam::valid_team_name(name) {
            return Err(err(format!("{name} is not a team name.")));
        }
        self.known_teams().remove(name).ok_or_else(|| err(format!("Can't find the project for team {name}.")))
    }

    /// An agent's project, base branch, branch and worktree folder; an error when it has no branch.
    pub fn worktree(&self, team: &str, role: &str) -> Result<(String, String, String, String), ReviewError> {
        if !NAME.is_match(role) {
            return Err(err(format!("{role:?} is not an agent name.")));
        }
        let project = self.project(team)?;
        let (branch, path) = self.kept(team).remove(role).unwrap_or_else(|| {
            let (branch, path) = (format!("assieme/{team}/{role}"), format!("{project}/.assieme/worktrees/{role}"));
            // no folder of its own any more: nothing here may read, or remove, the other team's
            let path = if self.taken(team, &branch, &path) { String::new() } else { path };
            (branch, path)
        });
        self.sync(team);
        if !has_branch(&project, &branch) {
            return Err(err(format!("{role} has no branch to review. It may have been merged or discarded.")));
        }
        Ok((project.clone(), self.base(&project, &branch)?, branch, path))
    }

    /// Whether another team's agent of the same name works in `path` now: the folders carry no team name.
    fn taken(&self, team: &str, branch: &str, path: &str) -> bool {
        if !Path::new(path).is_dir() {
            return false;
        }
        let on = git(path, &["branch", "--show-current"]).out.trim().to_string();
        let same =
            |cwd: &str| std::fs::canonicalize(cwd).ok().is_some_and(|c| std::fs::canonicalize(path).ok() == Some(c));
        (on != branch && on.starts_with("assieme/") && !on.starts_with(&format!("assieme/{team}/")))
            // a read-only agent is on no branch
            || self.rows(None).unwrap_or_default().iter().any(|r| {
                r["state"] == "live" && r["labels"][TEAM] != team && r["cwd"].as_str().is_some_and(same)
            })
    }

    /// Whether an agent of the team runs; an error when the core doesn't answer, which is not the same as "stopped".
    pub fn team_live(&self, team: &str) -> Result<bool, ReviewError> {
        Ok(self.rows(Some(team))?.iter().any(|r| r["state"] == "live"))
    }

    /// What the agent's work is compared with: the branch it goes back to, or while Assieme can't tell which that is
    /// (`goes_to`), the commit it was made from.
    fn base(&self, project: &str, branch: &str) -> Result<String, ReviewError> {
        self.goes_to(project, branch).or_else(|e| made_from(project, branch).ok_or(e))
    }

    /// The branch the agent's work started from, which a merge goes into. With none noted, or that one gone, only a
    /// branch that holds the commit the work was made from will do: any other would get the person's own commits.
    fn goes_to(&self, project: &str, branch: &str) -> Result<String, ReviewError> {
        let noted = worktree::started_from(project, branch);
        if let Some(b) = noted.as_ref().filter(|b| has_branch(project, b)) {
            return Ok(b.clone());
        }
        let main = self.main_branch(project);
        let Some(from) = made_from(project, branch) else { return main };
        let listed = git(project, &["for-each-ref", "--format=%(refname)", "--contains", &from, "refs/heads"]).out;
        let holding: Vec<&str> = listed
            .lines()
            .filter_map(|r| r.strip_prefix("refs/heads/"))
            .filter(|b| *b != branch && !b.starts_with("assieme/"))
            .collect();
        match (main, &holding[..], noted) {
            (Ok(main), _, _) if holding.contains(&main.as_str()) => Ok(main),
            (_, [one], _) => Ok(one.to_string()),
            (_, _, Some(b)) => Err(err(format!(
                "This work started from {b}, which is no longer a branch in this project. Make {b} again, then merge."
            ))),
            _ => Err(err(format!(
                "Assieme can't tell which of your branches this work started from. Merge {branch} into it with git."
            ))),
        }
    }

    fn main_branch(&self, project: &str) -> Result<String, ReviewError> {
        let head = git(project, &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"]);
        let head = head.ok().then(|| head.out.trim().strip_prefix("origin/").map(String::from)).flatten();
        let current = git(project, &["branch", "--show-current"]).out.trim().to_string();
        // no commit on the person's own branch yet: the version Assieme saved for the team
        let names = head.into_iter().chain(["main".into(), "master".into(), current, worktree::START.into()]);
        names
            .into_iter()
            .find(|n| !n.is_empty() && has_branch(project, n))
            .ok_or_else(|| err("This project has no main branch to compare with."))
    }

    /// {role: (branch, folder)} of the team's agents brought over in their own worktree (step 30), while that folder
    /// is there.
    fn kept(&self, name: &str) -> Kept {
        let roles = newteam::team_folder(&self.teams, name)
            .ok()
            .and_then(|f| team_file(&f))
            .and_then(|t| t.get("role")?.as_array().cloned());
        let field = |r: &toml::Value, k: &str| r.get(k)?.as_str().filter(|s| !s.is_empty()).map(String::from);
        let found = roles
            .unwrap_or_default()
            .iter()
            .filter_map(|r| Some((field(r, "name")?, (field(r, "branch")?, field(r, "worktree")?))))
            .collect::<Kept>();
        found.into_iter().filter(|(_, v)| Path::new(&v.1).is_dir()).collect()
    }

    fn team_branches(&self, project: &str, name: &str) -> Vec<(String, String)> {
        let prefix = format!("refs/heads/assieme/{name}/");
        let out = git(project, &["for-each-ref", "--format=%(refname)", &prefix]).out;
        let kept = self.kept(name);
        let own = out.split_whitespace().filter_map(|r| r.strip_prefix(&prefix)).filter(|r| !kept.contains_key(*r));
        let mut all: Vec<(String, String)> = own.map(|r| (r.to_string(), format!("assieme/{name}/{r}"))).collect();
        all.extend(kept.into_iter().map(|(k, v)| (k, v.0)));
        all
    }

    /// How many commits of its own the branch has, `from` being `own_from`.
    fn ahead(&self, project: &str, base: &str, from: &str, branch: &str) -> usize {
        let r = git(project, &["rev-list", "--count", branch, "--not", base, from, "--"]);
        if r.ok() { r.out.trim().parse().unwrap_or(0) } else { 0 }
    }

    /// What the answers of `waiting` and `tested_again` rest on: the project's refs (branches, origin's HEAD, the
    /// current branch) and the team's kept worktrees. None when git can't tell.
    fn refs(&self, project: &str, team: &str) -> Option<String> {
        let format = "--format=%(HEAD)%(refname) %(objectname) %(symref)";
        let refs = git(project, &["for-each-ref", format, "refs/heads", "refs/remotes/origin/HEAD"]);
        refs.ok().then(|| format!("{project}\n{:?}\n{}", self.kept(team), refs.out))
    }

    /// Every agent's branch with commits its base doesn't have, including those of stopped teams.
    pub fn waiting(&self) -> Vec<Value> {
        let (mut out, teams) = (vec![], self.known_teams());
        for (name, project) in &teams {
            let name = name.as_str();
            self.sync(name);
            // every input below is in it: one git call tells whether any moved since the last answer
            let key = self.refs(project, name);
            // cloned out: `with_tests` takes the same lock
            let cached = key.as_ref().and_then(|key| {
                lock(&self.state).waiting.get(name).filter(|(seen, _)| seen == key).map(|(_, rows)| rows.clone())
            });
            if let Some(rows) = cached {
                out.extend(rows.iter().map(|r| self.with_tests(project, key.as_deref(), r)));
                continue;
            }
            let mut mine = vec![];
            for (role, branch) in self.team_branches(project, name) {
                let Ok(base) = self.base(project, &branch) else { continue }; // no branch to compare with
                let from = own_from(project, &base, &branch);
                let ahead = self.ahead(project, &base, &from, &branch);
                let last = git(project, &["log", "-1", "--format=%H%n%ct%n%s", &format!("refs/heads/{branch}")]).out;
                let mut f = last.lines();
                let (tip, at, subject) = (f.next().unwrap_or(""), f.next().unwrap_or("0"), f.next().unwrap_or(""));
                if ahead > 0 {
                    let names = git(project, &["diff", "--name-only", "-z", &format!("{from}...{branch}")]).out;
                    let files: Vec<&str> = names.split('\0').filter(|f| !f.is_empty()).collect();
                    mine.push(json!({"team": name, "project": util::file_name(project), "role": role, "branch": branch,
                                    "ahead": ahead, "tip": tip, "at": at.parse::<i64>().unwrap_or(0), "subject": subject,
                                    "files": files}));
                }
            }
            if let Some(key) = &key {
                lock(&self.state).waiting.insert(name.to_string(), (key.clone(), mine.clone()));
            }
            out.extend(mine.iter().map(|r| self.with_tests(project, key.as_deref(), r)));
        }
        lock(&self.state).waiting.retain(|name, _| teams.contains_key(name));
        out.sort_by_key(|w| (w["team"].to_string(), w["role"].to_string()));
        out
    }

    /// A waiting row with Assieme's stored run of its tip, for the Done list; a run is never started here.
    fn with_tests(&self, project: &str, refs: Option<&str>, row: &Value) -> Value {
        let mut row = row.clone();
        let (branch, tip) = (text_of(&row["branch"]), text_of(&row["tip"]));
        let stored = self.stored_tests(project, &tip);
        row["tests"] = stored.filter(|t| t["state"] == "ok" || t["state"] == "bad").map_or(Value::Null, |t| {
            json!({"state": t["state"], "passed": t["passed"], "failed": t["failed"], "on": t["on"],
                   "none_ran": t["none_ran"], "unfinished": t["unfinished"], "none_failed": t["none_failed"], "tested": self.tested_again(project, refs, &branch, &tip, &t)})
        });
        row
    }

    /// [`Self::tested_state`] for a waiting row or a board card, worked out again only when something it depends on
    /// moved. `refs`: [`Self::refs`].
    fn tested_again(
        &self,
        project: &str,
        refs: Option<&str>,
        branch: &str,
        tip: &str,
        stored: &Value,
    ) -> Option<&'static str> {
        let key = (project.to_string(), branch.to_string());
        let seen = lock(&self.state).tested.get(&key).cloned();
        let seen = seen.filter(|t| refs == Some(&t.refs) && t.on == stored["on"]);
        if let Some(t) = seen
            && t.saved.is_none_or(|(to, onto)| self.onto(project, &to, tip) == Some(onto))
        {
            return Some(t.answer);
        }
        let to = self.goes_to(project, branch).ok()?;
        let onto = self.onto(project, &to, tip)?;
        let answer = tests_run::tested_on_top(project, &onto, tip, stored)?;
        if let Some(refs) = refs {
            let saved = start_commit(project, &to, branch).map(|_| (to, onto));
            let now = Tested { refs: refs.into(), on: stored["on"].clone(), saved, answer };
            lock(&self.state).tested.insert(key, now);
        }
        Some(answer)
    }

    fn files(&self, project: &str, from: &str, branch: &str) -> Vec<Value> {
        numstat(&git(project, &["diff", "--numstat", "-z", "-M", &format!("{from}...{branch}")]).out)
    }

    /// The agent's state; an error when the core doesn't answer, which is not the same as "not running".
    fn agent(&self, name: &str, role: &str) -> Result<Value, ReviewError> {
        let mine = |r: &&Value| r["labels"][ROLE] == role && r["state"] == "live";
        let rows = self.rows(Some(name)).map_err(|_| err(UNKNOWN.replace("{role}", role)))?;
        let Some(r) = rows.iter().filter(mine).max_by_key(|r| r["created_ms"].as_i64().unwrap_or(0)) else {
            return Ok(json!({"live": false, "working": false, "address": null}));
        };
        Ok(
            json!({"live": true, "working": r["status"]["state"] == "working", "address": r["address"], "parent": r["parent"]}),
        )
    }

    fn ignored(project: &str) -> BTreeSet<String> {
        let text = std::fs::read_to_string(Path::new(project).join(".assieme/review-ignored.json")).unwrap_or_default();
        serde_json::from_str(&text).unwrap_or_default()
    }

    fn set_ignored(project: &str, ids: &BTreeSet<String>) -> std::io::Result<()> {
        let path = Path::new(project).join(".assieme/review-ignored.json");
        std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")))?;
        std::fs::write(path, json!(ids).to_string())
    }

    pub fn get(&self, team: &str, role: &str, retest: bool, run_tests: bool) -> Result<Value, ReviewError> {
        let (project, base, branch, path) = self.worktree(team, role)?;
        let from = own_from(&project, &base, &branch);
        let (tip, mut files) = (tip(&project, &branch), self.files(&project, &from, &branch));
        let diff = branch_diff(&project, &from, &branch);
        let too_big = diff.as_ref().is_some_and(|d| d.len() > MAX_DIFF);
        for f in &mut files {
            f["missing"] = json!(!Path::new(&path).join(f["path"].as_str().unwrap_or("")).is_file());
            // lines are gone from a test that was there: the tests that pass may ask for less than before
            let test = crate::reviewer::facts::test_path(f["path"].as_str().unwrap_or(""));
            f["test_changed"] = json!(test && f["del"].as_i64() > Some(0) && f["missing"] == false);
        }
        let changed: Vec<String> = files.iter().filter_map(|f| f["path"].as_str().map(String::from)).collect();
        let (goes_to, noted) = (self.goes_to(&project, &branch), worktree::started_from(&project, &branch));
        let own = match &goes_to {
            Ok(_) => own_branch(&project, &base),
            Err(_) => noted.clone().unwrap_or("its branch".into()),
        };
        let plan = self.plan(&project, &base, &tip).unwrap_or_default();
        // work that is all merged is not tested again each time the branch moves
        let ahead = self.ahead(&project, &base, &from, &branch);
        let on = (ahead > 0).then(|| self.combined(&project, &branch, &base, &tip));
        let mut tests = self.tests_check(team, &project, &path, &tip, on.as_deref(), &changed, retest, run_tests);
        tests["id"] = json!("tests");
        if tests.as_object_mut().and_then(|t| t.remove("on")).is_some_and(|on| on != tip) {
            tests["with"] = json!(own);
        }
        let extra = tests.as_object_mut().and_then(|t| t.remove("extra"));
        let mut checks = vec![tests];
        if let Some(mut x) = extra {
            // the command names its folder already
            let mut said = x["text"].as_str().unwrap_or("").rsplit(": ").next().unwrap_or("").to_string();
            if x["state"] == "none" {
                said.truncate(said.find(" in ").unwrap_or(said.len()));
            }
            x["text"] = json!(format!("{}: {said}", x["command"].as_str().unwrap_or("")));
            x["id"] = json!("extra-tests");
            checks.push(x);
        }
        let mut conflicting = vec![];
        if let Err(e) = &goes_to {
            checks.push(json!({"id": "base", "state": "bad", "text": e.message, "detail": ""}));
        } else {
            let found = conflicts(&project, plan.onto.as_ref().unwrap_or(&base), &branch);
            conflicting = found.clone().unwrap_or_default();
            let conflicts = match found {
                None => ("none", "Couldn't check for conflicts".to_string()),
                Some(f) if f.is_empty() => ("ok", format!("No conflicts with {own}")),
                Some(f) => {
                    let more = if f.len() > 3 { format!(" and {} more", f.len() - 3) } else { String::new() };
                    ("bad", format!("Conflicts with {own} in {}{more}", f[..f.len().min(3)].join(", ")))
                }
            };
            checks.push(json!({"id": "conflicts", "state": conflicts.0, "text": conflicts.1, "detail": ""}));
            if let Some(gone) = noted.filter(|b| *b != base) {
                let text = format!("{gone} is no longer a branch, so this merges into {own}");
                checks.push(json!({"id": "base", "state": "warn", "text": text, "detail": ""}));
            }
        }
        let overlaps: Vec<String> = self
            .overlaps(&project, team, role, &changed)
            .into_iter()
            .map(|(other, shared)| format!("{other} also changed {}", shared.join(", ")))
            .collect();
        if !overlaps.is_empty() {
            checks.push(json!({"id": "own-files", "state": "warn", "text": overlaps.join("; "), "detail": ""}));
        } else if !changed.is_empty() && changed.iter().all(|f| crate::reviewer::facts::test_path(f)) {
            checks.push(json!({"id": "own-files", "state": "ok", "text": "Changes test files only", "detail": ""}));
        }
        let on = git(&path, &["branch", "--show-current"]).out.trim().to_string();
        let other = Some(on).filter(|on| !on.is_empty() && *on != branch && Path::new(&path).is_dir());
        if dirty(&path) {
            checks.push(json!({"id": "uncommitted", "state": "bad", "text": format!("{role} has uncommitted edits in its copy"), "detail": ""}));
        }
        // the diff leaves the saved edits out, so they are named; with other edits in the folder the merge waits anyway
        if !plan.saved.is_empty() && plan.edits.is_empty() {
            let does = if plan.onto.is_some() { "first commits" } else { "also brings" };
            let text =
                format!("Merging {does} the edits you saved for this team in {}", util::and_list(&plan.saved, 3));
            checks.push(json!({"id": "saved-edits", "state": "warn", "text": text, "detail": ""}));
        }
        let reading = (lock(&self.reading))(team, role);
        if let Some(reader) = &reading {
            checks.push(json!({"id": "reviewer", "state": "running", "text": format!("{reader} is still reading"), "detail": ""}));
        }
        let agent = self.agent(team, role).ok();
        Ok(
            json!({"team": team, "role": role, "project": util::file_name(&project), "base": own, "branch": branch, "tip": tip,
                  "ahead": ahead, "files": files, "diff": diff.as_deref().filter(|_| !too_big).unwrap_or(""),
                  "too_big": too_big, "unread": diff.is_none(), "checks": checks, "conflicts": conflicting, "notes": self.notes(&project, role, &branch), "uncommitted": plan.edits, "ignored": plan.ignored, "saved": plan.saved,
                  "unsaved": Self::unsaved(&path, &branch, agent.as_ref()), "container": worktree::is_clone(&path), "copy_on": other,
                  "claim_check": self.claim_check(team, role), "reading": reading,
                  "agent": agent.unwrap_or_else(|| json!({"live": false, "working": false, "address": null}))}),
        )
    }

    /// What a board card shows about this agent's branch, or None when it has none. The tests never start here.
    pub fn card(&self, team: &str, role: &str) -> Option<Value> {
        let (project, base, branch, path) = self.worktree(team, role).ok()?;
        let from = own_from(&project, &base, &branch);
        let (refs, name) = (self.refs(&project, team), format!("refs/heads/{branch} "));
        // read from the refs, so that judging the result below costs no git call more
        let tip = refs.iter().flat_map(|r| r.lines()).find_map(|l| l.get(1..)?.strip_prefix(&name)?.split(' ').next());
        let tip = tip.unwrap_or("");
        let (files, ahead) = (self.files(&project, &from, &branch), self.ahead(&project, &base, &from, &branch));
        let sum = |k: &str| files.iter().map(|f| f[k].as_i64().unwrap_or(0)).sum::<i64>();
        let tests =
            (ahead > 0).then(|| self.tests_check(team, &project, &path, tip, None, &[], false, false)).map(|t| {
                // "none": no tick for a run without a test, and no failure for a stopped one
                if t["none_ran"] == true || t["none_failed"] == true {
                    return json!({"state": "none", "text": t["text"]});
                }
                if t["state"] != "ok" {
                    return json!({"state": t["state"], "text": t["text"]});
                }
                // a pass is one only of the work as it merges now; the words are those of the team's card
                match self.tested_again(&project, refs.as_deref(), &branch, tip, &t) {
                    Some("together") => {
                        let mut v = json!({"state": "ok", "text": t["text"]});
                        for k in ["passed", "failed"].into_iter().filter(|k| t.get(*k).is_some()) {
                            v[k] = t[k].clone();
                        }
                        v
                    }
                    Some("earlier") => json!({"state": "none", "text": "Tests passed earlier"}),
                    _ => json!({"state": "none", "text": "Tested on its own branch only"}),
                }
            });
        let notes: Vec<Value> = self.notes(&project, role, &branch).iter().map(|n| n["author"].clone()).collect();
        Some(
            json!({"ahead": ahead, "files": files.len(), "add": sum("add"), "del": sum("del"), "tests": tests, "notes": notes}),
        )
    }

    /// Send the agent back to work; one that stopped starts again in the same worktree.
    pub fn ask(&self, team: &str, role: &str, text: &str) -> Result<Value, ReviewError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(err("Say what should change."));
        }
        self.worktree(team, role)?;
        let agent = self.agent(team, role)?;
        let restarted = agent["live"] == true;
        let mut out = json!({"restarted": !restarted});
        if restarted {
            let from = crate::quiet::Sender { name: "you", caller: None };
            let went = crate::quiet::send_or_hold(&self.rt, agent["address"].as_str().unwrap_or(""), text, &from);
            if matches!(went.map_err(|e| err(e.message))?, crate::quiet::Went::Held(_)) {
                out["waiting"] = json!(true);
            }
        } else {
            let stopped = |m: String, detail: Option<String>| ReviewError {
                message: format!("{role} has stopped and couldn't start again: {m}"),
                detail: detail.unwrap_or_default(),
            };
            let folder = newteam::team_folder(&self.teams, team).map_err(|e| stopped(e.message, None))?;
            let mut tm = crate::preset::load(&folder, true).map_err(|e| stopped(e.0, None))?;
            // its own edits, or the merge Assieme has just started for it, are what it goes on with
            tm.roles.iter_mut().filter(|r| r.name == role).for_each(|r| r.keep_changes = true);
            let rows = self.rows(Some(team)).map_err(|e| stopped(e.message, None))?;
            let before = agenttools::addresses(rows.iter().filter(|r| r["labels"][ROLE] == role));
            let started = team::start(&tm, Some(text), &self.rt, &|_| true, Some(role))
                .map_err(|e| stopped(e.message, e.detail))?;
            agenttools::notes_follow(&self.rt, team, &before, &started); // also to one that now asks a question
            if let Some(s) = started.first().filter(|s| s.state != "running") {
                return Err(stopped(if s.note.is_empty() { s.state.clone() } else { s.note.clone() }, None));
            }
        }
        // never the words: they can be an agent's
        self.write_log(json!({"id": uuid::Uuid::new_v4().simple().to_string(), "team": team, "agent": role, "action": "ask-changes",
                              "undo": false, "title": format!("Asked {role} for changes"), "reason": ""}));
        Ok(out)
    }

    /// Ask the agent to resolve its conflicts, in the merge `start_resolving` left in its copy. `mine`: its conflicts
    /// with the person's own uncommitted edits.
    pub fn resolve(&self, team: &str, role: &str, mine: bool) -> Result<Value, ReviewError> {
        let _op = lock(&self.lock);
        let Resolving { path, text, started } = self.start_resolving(team, role, mine)?;
        self.ask(team, role, &text).inspect_err(|_| {
            if started {
                git(&path, &["merge", "--abort"]);
            }
        })
    }

    /// An agent may not run `git merge`, so the merge of its base is started in its copy, and the agent edits the
    /// files, adds them and commits. Asked again, a merge already started stands. The person's own edits (`mine`) go in
    /// as files saved for the team (`setup::BEFORE_TEAM_MESSAGE`): the merge then commits them itself, unless they
    /// change again.
    fn start_resolving(&self, team: &str, role: &str, mine: bool) -> Result<Resolving, ReviewError> {
        self.start_resolving_for(team, role, mine, false)
    }

    /// `itself`: the agent asks for it, so it works now and waits for this.
    fn start_resolving_for(&self, team: &str, role: &str, mine: bool, itself: bool) -> Result<Resolving, ReviewError> {
        let (project, _, branch, path) = self.worktree(team, role)?;
        let base = self.goes_to(&project, &branch)?;
        let own = own_branch(&project, &base);
        if worktree::is_clone(&path) {
            return Err(err(format!(
                "{role} works in a container. Merge {own} into {branch} with git, then merge here."
            )));
        }
        if !Path::new(&path).is_dir() {
            return Err(err(format!("{role}'s copy is gone.")));
        }
        let plan = self.plan(&project, &base, &branch)?;
        let with_edits = checkout_of(&project, &base).filter(|_| mine && !plan.edits.is_empty());
        let onto = match &with_edits {
            Some(checkout) => {
                // with the files saved for the team that are still uncommitted, which `plan` does not name
                let edits = folder_edits(checkout, &plan.merging).unwrap_or(plan.edits);
                let staged = two_versions(checkout, &edits).map_err(err)?;
                if !staged.is_empty() {
                    return Err(err(staged_refusal(&staged, "merge")));
                }
                // before any copy of them is made: they can hold passwords (owner, 24 Dec)
                let private = ignored(checkout, &edits).map_err(err)?;
                if !private.is_empty() {
                    let named: Vec<String> = private.iter().map(|f| format!("`{f}`")).collect();
                    let (is, they, them) =
                        if named.len() == 1 { ("is", "it is", "it") } else { ("are", "they are", "them") };
                    return Err(err(format!(
                        "{} in your project folder {is} ignored by git, so {they} not sent to `{role}`. Move {them}, then \
                         ask again.",
                        util::and_list(&named, 3)
                    )));
                }
                let theirs = snapshot(checkout, &tip(&project, &base), &edits, setup::BEFORE_TEAM_MESSAGE);
                let theirs = theirs.map_err(err)?;
                joined(&project, &theirs, &branch, &edits).map_or(theirs, |j| j.commit)
            }
            None => plan.onto.unwrap_or(base),
        };
        let files = conflicts(&project, &onto, &branch).unwrap_or_default();
        if files.is_empty() {
            let with = if mine { "your edits" } else { &own };
            return Err(err(format!("{role}'s work no longer conflicts with {with}.")));
        }
        let merging = || git(&path, &["rev-parse", "--verify", "--quiet", "MERGE_HEAD"]).ok();
        let started = !merging();
        // another merge, or one of edits that have changed since: it does not hold the person's version
        if !started && with_edits.is_some() && !git(&path, &["diff", "--quiet", "MERGE_HEAD", &onto, "--"]).ok() {
            return Err(err(format!(
                "`{role}`'s copy is in the middle of a merge or rebase. Ask it to finish that first."
            )));
        }
        if started {
            if !itself && self.agent(team, role)?["working"] == true {
                return Err(err(format!("{role} is still working. Ask it again when it has finished.")));
            }
            if dirty(&path) {
                return Err(err(format!("{role} has uncommitted changes. Ask it to commit them first.")));
            }
            let r = git_for(&path, &["merge", "--no-ff", "--no-commit", &onto], TESTS_TIMEOUT);
            if !merging() {
                return Err(err(format!("Couldn't start the merge in {role}'s copy: {}{}", r.err, r.out.trim())));
            }
        }
        let files = files.join(", ");
        let (why, version, how) = if with_edits.is_some() {
            (
                format!("Your work and the person's own uncommitted edits change the same lines in {files}."),
                "their version",
                "Keep their edits and fit your work around them,",
            )
        } else {
            (format!("Your work conflicts with {own} in {files}."), &*own, "Edit them so that both changes work,")
        };
        let text = format!(
            "{why} Assieme has started merging {version} into your copy, so git status lists the files to resolve. {how} \
             remove the conflict markers, and run the tests. Then git add those files and run git commit --no-edit. \
             {NO_MERGE}"
        );
        Ok(Resolving { path, text, started })
    }

    /// What can be done about the uncommitted edits in an agent's copy; None also when the copy is on another branch or
    /// the agent's state is unknown.
    fn unsaved(path: &str, branch: &str, agent: Option<&Value>) -> Option<&'static str> {
        let agent = agent.filter(|_| dirty(path))?;
        let on = git(path, &["branch", "--show-current"]).out;
        if !["", branch].contains(&on.trim()) {
            return None;
        }
        if unfinished(path) {
            return Some(if agent["working"] == true { "resolving" } else { "finish" });
        }
        if on.trim().is_empty() {
            return None;
        }
        Some(if agent["live"] == true || worktree::is_clone(path) { "ask" } else { "commit" })
    }

    /// Commit what a stopped agent left uncommitted in its copy, on the commit the person looked at.
    pub fn commit_unsaved(&self, team: &str, role: &str, expected: &str) -> Result<Value, ReviewError> {
        let _op = lock(&self.lock);
        let (project, _, branch, path) = self.worktree(team, role)?;
        Self::same_tip(&project, &branch, expected, role)?;
        if self.agent(team, role)?["live"] == true {
            return Err(err(format!("{role} is running. Ask it to commit them.")));
        }
        if worktree::is_clone(&path) {
            return Err(err(format!("{role} works in a container. Ask it to commit them.")));
        }
        let on = git(&path, &["branch", "--show-current"]);
        let on = if on.ok() { on.out.trim() } else { return Err(err(format!("{role}'s copy can't be read."))) };
        if !["", &branch].contains(&on) {
            return Err(err(format!("`{role}`'s copy is on `{on}`, so its edits can't be committed for this work.")));
        }
        if unfinished(&path) {
            return Err(err(format!(
                "`{role}`'s copy is in the middle of a merge or rebase. Ask it to finish that first."
            )));
        }
        if on.is_empty() {
            return Err(err(format!(
                "`{role}`'s copy is on no branch, so its edits can't be committed for this work."
            )));
        }
        if status(&path) != Some(true) {
            return Err(err(format!("{role} has no uncommitted edits.")));
        }
        let base = self.base(&project, &branch)?;
        let private = private(&project, &self.ticked(team), &base, changed_in(&path));
        if !private.is_empty() {
            let named: Vec<String> = private.iter().map(|f| format!("`{f}`")).collect();
            let (are, them) =
                if named.len() == 1 { ("is a private file", "it") } else { ("are private files", "them") };
            return Err(err(format!(
                "{} {are} you ticked for this team, and `{role}`'s copy no longer ignores {them}. Ask `{role}` to \
                 ignore {them} again, then try again.",
                util::and_list(&named, 3)
            )));
        }
        commit_all(&path, "Uncommitted edits, committed by Assieme").map_err(|detail| ReviewError {
            message: format!("Git could not commit {role}'s edits. Its copy is unchanged."),
            detail,
        })?;
        Ok(json!({"tip": tip(&project, &branch)}))
    }

    pub fn note(&self, team: &str, role: &str, note: &str, action: &str) -> Result<Value, ReviewError> {
        let (project, _, branch, _) = self.worktree(team, role)?;
        let n = self
            .notes(&project, role, &branch)
            .into_iter()
            .find(|x| x["id"] == note)
            .ok_or_else(|| err("This note has changed. Take another look."))?;
        let mut out = json!({"ok": true});
        match action {
            "fix" => {
                let (author, file, line, text) =
                    (text_of(&n["author"]), text_of(&n["file"]), text_of(&n["line"]), text_of(&n["text"]));
                let asked = self.ask(
                    team,
                    role,
                    &format!("{author} on {file} line {line}: {text}\n\nPlease fix it and commit."),
                )?;
                if asked["waiting"] == true {
                    out["waiting"] = json!(true);
                }
            }
            "ignore" => {}
            _ => return Err(err(format!("Unknown action {action:?}."))),
        }
        let ids = Self::ignored(&project).into_iter().chain([note.to_string()]).collect();
        Self::set_ignored(&project, &ids).map_err(|e| err(e.to_string()))?;
        Ok(out)
    }

    pub fn open_editor(&self, team: &str, role: &str, file: &str, line: Option<i64>) -> Result<Value, ReviewError> {
        let (project, base, branch, path) = self.worktree(team, role)?;
        if !self.files(&project, &base, &branch).iter().any(|f| f["path"] == file) {
            return Err(err("That file isn't in this diff.")); // the app's word isn't enough to open a path
        }
        let full = Path::new(&path).join(file).to_string_lossy().into_owned();
        if !Path::new(&full).is_file() {
            return Err(err("This file was deleted on this branch."));
        }
        Self::launch_editor(full, line)
    }

    /// The real paths of the files a terminal's output names, each from the agent's own folder. None for a path that
    /// is not a file inside that folder or the team's project, wherever a link or `..` leads: output is not trusted.
    fn terminal_files(&self, terminal: &str, paths: &[String]) -> Result<Vec<Option<PathBuf>>, ReviewError> {
        let rows = self.rows(None)?;
        let gone = || err("This terminal has no files on this Mac.");
        let row = rows.iter().find(|r| r["address"] == terminal).ok_or_else(gone)?;
        let cwd = PathBuf::from(row["cwd"].as_str().filter(|c| !c.is_empty()).ok_or_else(gone)?);
        let project = self.project(row["labels"][TEAM].as_str().unwrap_or_default()).ok().map(PathBuf::from);
        let roots: Vec<PathBuf> =
            [Some(cwd.clone()), project].into_iter().flatten().filter_map(|r| r.canonicalize().ok()).collect();
        let real = |p: &String| {
            let full = cwd.join(crate::quiet::expanduser(p)).canonicalize().ok()?;
            (full.is_file() && roots.iter().any(|r| full.starts_with(r))).then_some(full)
        };
        Ok(paths.iter().map(real).collect())
    }

    pub fn has_files(&self, terminal: &str, paths: &[String]) -> Result<Value, ReviewError> {
        let found = self.terminal_files(terminal, &paths[..paths.len().min(50)])?;
        Ok(json!({"found": found.iter().map(Option::is_some).collect::<Vec<_>>()}))
    }

    pub fn open_file(&self, terminal: &str, path: &str, line: Option<i64>) -> Result<Value, ReviewError> {
        let full = self.terminal_files(terminal, &[path.to_string()])?.remove(0);
        let full = full.ok_or_else(|| err(format!("{path} isn't a file in this agent's copy or project.")))?;
        Self::launch_editor(full.to_string_lossy().into_owned(), line)
    }

    /// Open a tracked file of the team's project folder in the person's editor.
    pub fn show_line(&self, team: &str, path: &str, line: i64) -> Result<Value, ReviewError> {
        // the review's paths start at the root of the repository, which can be above the project
        let root = git(&self.project(team)?, &["rev-parse", "--show-toplevel"]).out;
        let root = root.trim_end_matches('\n');
        let listed = git(root, &["ls-files", "-z", "--", &format!(":(literal){path}")]);
        let full = Path::new(root).join(path);
        // the app's word isn't enough to open a path
        if root.is_empty() || path.is_empty() || !listed.out.split('\0').any(|f| f == path) || !full.is_file() {
            return Err(err("That file isn't in this project."));
        }
        Self::launch_editor(full.to_string_lossy().into_owned(), Some(line))
    }

    fn launch_editor(full: String, line: Option<i64>) -> Result<Value, ReviewError> {
        let where_ = match line.filter(|l| *l > 0) {
            Some(l) => format!("{full}:{l}"),
            None => full.clone(),
        };
        let apps = ["/Applications".into(), PathBuf::from(crate::rules::home()).join("Applications")];
        let (program, args) = match editor(&apps, &setup::agent_path) {
            None => (PathBuf::from("open"), vec!["-t".to_string(), full]),
            Some(("cursor" | "code", p)) => (p, vec!["--goto".into(), where_]),
            Some((_, p)) => (p, vec![where_]),
        };
        let mut cmd = Command::new(program);
        cmd.args(args);
        let r =
            setup::run(cmd, None, Duration::from_secs(15)).map_err(|e| err(format!("Couldn't open an editor: {e}")))?;
        let r = r.ok_or_else(|| err("Couldn't open an editor: it took too long."))?;
        if !r.status.success() {
            return Err(err(format!("Couldn't open an editor: {}", String::from_utf8_lossy(&r.stderr).trim())));
        }
        Ok(json!({"ok": true}))
    }

    pub fn handlers(this: Arc<Review>) -> Handlers {
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct P {
            team: String,
            role: String,
            tip: String,
            id: String,
            text: String,
            note: String,
            action: String,
            file: String,
            force: bool,
            commit_edits: Vec<String>,
            include_saved: bool,
            conflicts: bool,
            mine: bool,
            other: String,
            retest: bool,
            run_tests: bool,
            line: Option<i64>,
            command: String,
            dir: String,
            argv: Vec<String>,
            terminal: String,
            path: String,
            paths: Vec<String>,
        }
        let h = |f: fn(&Review, P) -> Result<Value, ReviewError>| -> Handler {
            let this = this.clone();
            Box::new(move |p, _| {
                let p = if p.is_null() { json!({}) } else { p };
                Ok(f(&this, serde_json::from_value(p).map_err(|e| BrainError::new(e.to_string()))?)?)
            })
        };
        vec![
            ("review.waiting", h(|r, _| Ok(json!(r.waiting())))),
            ("review.get", h(|r, p| r.get(&p.team, &p.role, p.retest, p.run_tests))),
            ("review.merge", h(|r, p| r.merge(&p.team, &p.role, &p.tip, p.force, &p.commit_edits))),
            ("review.merge_step", h(|r, p| r.merge_step(&p.team, &p.role))),
            ("review.merge_stop", h(|r, p| r.merge_stop(&p.team, &p.role))),
            ("review.folder_edits", h(|r, p| r.folder_edits(&p.team, &p.role))),
            ("review.conflicts", h(|r, p| r.conflict_view(&p.team, &p.role))),
            ("review.compare", h(|r, p| r.compare_view(&p.team, &p.role, &p.other))),
            ("review.unsaved", h(|r, p| r.unsaved_view(&p.team, &p.role))),
            ("review.undo", h(|r, p| r.undo(&p.id))),
            ("review.discard", h(|r, p| r.discard(&p.team, &p.role, &p.tip))),
            ("review.pull_request", h(|r, p| r.pull_request(&p.team, &p.role, &p.tip, p.include_saved))),
            (
                "review.ask",
                h(
                    |r, p| {
                        if p.conflicts { r.resolve(&p.team, &p.role, p.mine) } else { r.ask(&p.team, &p.role, &p.text) }
                    },
                ),
            ),
            ("review.note", h(|r, p| r.note(&p.team, &p.role, &p.note, &p.action))),
            ("review.open_editor", h(|r, p| r.open_editor(&p.team, &p.role, &p.file, p.line))),
            ("review.commit_unsaved", h(|r, p| r.commit_unsaved(&p.team, &p.role, &p.tip))),
            ("review.show_line", h(|r, p| r.show_line(&p.team, &p.path, p.line.unwrap_or(0)))),
            ("review.test_command", h(|r, p| r.test_command(&p.team))),
            ("review.set_test_command", h(|r, p| r.set_test_command(&p.team, &p.command))),
            ("review.run_tests", h(|r, p| r.run_agent_tests(&p.team, &p.role, &p.command, &p.dir, &p.argv))),
            ("terminal.has_files", h(|r, p| r.has_files(&p.terminal, &p.paths))),
            ("terminal.open_file", h(|r, p| r.open_file(&p.terminal, &p.path, p.line))),
        ]
    }
}

/// Merge safety, against real temporary repositories: what a merge, an undo and an archive do to git, and what
/// they refuse to touch. `merged`, `undone` and `discarded` are the public methods without the board's update.
#[cfg(test)]
mod tests;
