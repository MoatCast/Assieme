//! Review and merge: each agent's branch, its diff and checks, and what the person decides about it.
//!
//! Git is the source of truth: the branches `assieme/<team>/<role>` are the list. The brain keeps only test results
//! per commit and undo records, both in memory. Refusals are a `ReviewError` with a sentence for the screen.
use crate::prelude::*;
use crate::team::{ROLE, TEAM};
use crate::{adapters, live, newteam, preset, scripts, setup, status, tasks, team, worktree};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::any::Any;
use std::process::Command;
use std::sync::MutexGuard;
use std::time::{Duration, SystemTime};

const MAX_DIFF: usize = 2_000_000;
const TEAM_TESTS: &str = "team-tests.json";
const TESTS_TIMEOUT: Duration = Duration::from_secs(900);
const PUSH_TIMEOUT: Duration = Duration::from_secs(120);
const REVIEW_GIT_TIMEOUT: Duration = Duration::from_secs(120);
const DEPENDENCIES: [&str; 3] = ["node_modules", ".venv", "venv"];
const EDITORS: [&str; 4] = ["cursor", "code", "zed", "subl"];
const LOCAL_CHANGES: &str =
    "Your main checkout has uncommitted changes in the same files. Commit or set them aside, then merge again.";

#[cfg(test)]
thread_local! {
    static GIT_LIMIT: std::cell::Cell<Option<Duration>> = const { std::cell::Cell::new(None) };
    static GIT_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// `limit`, or in tests the override, which applies to every limit.
fn git_limit(limit: Duration) -> Duration {
    #[cfg(test)]
    if let Some(d) = GIT_LIMIT.with(|l| l.get()) {
        return d;
    }
    limit
}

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

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn check(state: &str, text: &str, detail: &str) -> Value {
    json!({"state": state, "text": text, "detail": detail})
}

/// What a git call said: exit code (-1 when git could not start), stdout and stderr.
struct G {
    code: i32,
    out: String,
    err: String,
}

impl G {
    fn ok(&self) -> bool {
        self.code == 0
    }
}

fn git(cwd: &str, args: &[&str]) -> G {
    git_for(cwd, args, REVIEW_GIT_TIMEOUT)
}

/// [`git`] with its own limit: writes to the person's checkout and the test checkout get the tests' limit.
fn git_for(cwd: &str, args: &[&str], limit: Duration) -> G {
    #[cfg(test)]
    GIT_CALLS.with(|c| c.set(c.get() + 1));
    match worktree::git_within(cwd, args, git_limit(limit)) {
        Ok(o) => G {
            code: o.status.code().unwrap_or(-1),
            out: String::from_utf8_lossy(&o.stdout).into_owned(),
            err: String::from_utf8_lossy(&o.stderr).into_owned(),
        },
        Err(e) => G { code: -1, out: String::new(), err: e.to_string() },
    }
}

fn text_of(v: &Value) -> String {
    v.as_str().map_or_else(|| v.to_string(), String::from)
}

fn team_file(folder: &Path) -> Option<toml::Table> {
    toml::from_str(&std::fs::read_to_string(folder.join("team.toml")).ok()?).ok()
}

/// The project's test command, read from what is in its folder; None when there isn't one we can run.
pub fn test_command(path: &Path) -> Option<Vec<String>> {
    let has = |name: &str| path.join(name).is_file();
    let cmd = |words: &[&str]| Some(words.iter().map(|w| w.to_string()).collect());
    // the project's own recipe first: it holds the isolation and limits its tests need
    if just_recipe(path, &["test"]).is_some() {
        cmd(&["just", "test"])
    } else if has("uv.lock") {
        cmd(&["uv", "run", "pytest", "-q"])
    } else if has("pytest.ini") || has("tox.ini") || has("pyproject.toml") || has("setup.py") {
        cmd(&["python3", "-m", "pytest", "-q"])
    } else if has("package.json") {
        let script = std::fs::read_to_string(path.join("package.json"))
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|j| j["scripts"]["test"].as_str().map(String::from))
            .unwrap_or_default();
        let runnable =
            !script.is_empty() && !script.contains("no test specified") && path.join("node_modules").is_dir();
        if runnable { cmd(&["npm", "test", "--silent"]) } else { None }
    } else if has("Cargo.toml") {
        cmd(&["cargo", "test"])
    } else if has("go.mod") {
        cmd(&["go", "test", "./..."])
    } else if has("Makefile") {
        let text = String::from_utf8_lossy(&std::fs::read(path.join("Makefile")).unwrap_or_default()).into_owned();
        text.lines().any(|l| l.starts_with("test:")).then(|| vec!["make".into(), "test".into()])
    } else if just_recipe(path, &["check"]).is_some() {
        cmd(&["just", "check"])
    } else if plain_pytest(path) {
        cmd(&["python3", "-m", "pytest", "-q"])
    } else {
        None
    }
}

/// The first of `names` that the folder's justfile has as a recipe.
fn just_recipe(path: &Path, names: &[&'static str]) -> Option<&'static str> {
    let file = ["justfile", "Justfile", ".justfile"].iter().map(|n| path.join(n)).find(|p| p.is_file())?;
    let text = std::fs::read_to_string(file).ok()?;
    // a recipe starts at the margin, `test:` or `test *args:`; `test := ...` is an assignment
    let has = |name: &str| {
        text.lines().any(|l| {
            l.strip_prefix(name)
                .is_some_and(|rest| rest.starts_with([':', ' ']) && rest.contains(':') && !rest.contains(":="))
        })
    };
    names.iter().copied().find(|r| has(r))
}

/// The test commands that cover the changed files, each with its folder relative to `path`, and the folders whose
/// package has tests Assieme can't run. A file's command is the nearest one in its folder or above it; a Cargo package
/// inside a workspace whose root has its own recipe runs that recipe. A `package.json` with no runnable test script
/// stops the climb: its tests are that package's, not a parent's. A file with no command above it is left out.
pub(crate) fn nearest_test(path: &Path, changed: &[String]) -> (Vec<(PathBuf, Vec<String>)>, Vec<PathBuf>) {
    let (mut runs, mut blocked) = (BTreeMap::new(), BTreeSet::new());
    for file in changed {
        let mut dir = Path::new(file).parent().unwrap_or(Path::new("")).to_path_buf();
        // a `..` in a path would leave the agent's folder
        if dir.components().any(|c| !matches!(c, std::path::Component::Normal(_))) {
            continue;
        }
        loop {
            if let Some(cmd) = test_command(&path.join(&dir)) {
                let (dir, cmd) =
                    if cmd[0] == "cargo" { workspace_recipe(path, &dir).unwrap_or((dir, cmd)) } else { (dir, cmd) };
                runs.insert(dir, cmd);
                break;
            }
            if path.join(&dir).join("package.json").is_file() {
                blocked.insert(dir);
                break;
            }
            if !dir.pop() {
                break;
            }
        }
    }
    (runs.into_iter().collect(), blocked.into_iter().collect())
}

/// The root of the Cargo workspace above `dir`, when its own command is not a bare `cargo test`.
fn workspace_recipe(path: &Path, dir: &Path) -> Option<(PathBuf, Vec<String>)> {
    let root = dir.ancestors().skip(1).find(|a| {
        let toml = std::fs::read_to_string(path.join(a).join("Cargo.toml")).unwrap_or_default();
        toml.lines().any(|l| l.trim() == "[workspace]")
    })?;
    test_command(&path.join(root)).filter(|cmd| cmd[0] != "cargo").map(|cmd| (root.to_path_buf(), cmd))
}

/// A folder as the Checks list names it.
fn place(dir: &Path) -> String {
    if dir.as_os_str().is_empty() { "the top folder".into() } else { dir.display().to_string() }
}

fn places(dirs: &[&Path]) -> String {
    dirs.iter().map(|d| place(d)).collect::<Vec<_>>().join(", ")
}

/// Folders whose package has tests that can't run here.
fn blocked_check(blocked: &[PathBuf]) -> Value {
    let dirs: Vec<&Path> = blocked.iter().map(PathBuf::as_path).collect();
    let detail = format!(
        "{} has a package.json without a test script Assieme can run, or without its node_modules installed. {AGAIN}",
        places(&dirs)
    );
    check("none", "Couldn't run the tests", &detail)
}

/// One result from each folder's run: a failure first, then a run that couldn't finish, then the packages that
/// couldn't run. A result names its folder when it is not the top folder's alone.
fn combine(results: Vec<(PathBuf, Value)>, blocked: &[PathBuf]) -> Value {
    let named = |(dir, v): &(PathBuf, Value)| {
        let mut v = v.clone();
        if results.len() > 1 || !blocked.is_empty() || !dir.as_os_str().is_empty() {
            v["text"] = json!(format!("{}: {}", place(dir), v["text"].as_str().unwrap_or("")));
        }
        v
    };
    if let Some(bad) = results.iter().find(|(_, v)| v["state"] == "bad") {
        return named(bad);
    }
    if let Some(other) = results.iter().find(|(_, v)| v["state"] != "ok") {
        return named(other);
    }
    let ran: Vec<&Path> = results.iter().map(|(d, _)| d.as_path()).collect();
    if !blocked.is_empty() {
        let mut v = blocked_check(blocked);
        v["detail"] = json!(format!("Tests pass in {}. {}", places(&ran), v["detail"].as_str().unwrap_or("")));
        return v;
    }
    match &results[..] {
        [one] => named(one),
        _ => check("ok", &format!("Tests pass in {}", places(&ran)), ""),
    }
}

/// What a test run gets besides the person's own variables: four build jobs, and the light nextest profile where the
/// project defines one.
fn run_limits(dir: &Path) -> Vec<(&'static str, &'static str)> {
    let nextest = std::fs::read_to_string(dir.join(".config/nextest.toml")).unwrap_or_default();
    let mut out = vec![("CARGO_BUILD_JOBS", "4")];
    if nextest.lines().any(|l| l.trim() == "[profile.light]") {
        out.push(("NEXTEST_PROFILE", "light"));
    }
    out
}

/// Python tests with no project file: `test_*.py` at the top, or a `tests` folder of them.
fn plain_pytest(path: &Path) -> bool {
    let tests_in = |dir: &Path| {
        std::fs::read_dir(dir).into_iter().flatten().flatten().any(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.starts_with("test_") && name.ends_with(".py")
        })
    };
    tests_in(path) || tests_in(&path.join("tests"))
}

/// Said when the core doesn't answer: `{role}` is the agent's name.
const UNKNOWN: &str =
    "Assieme's runtime didn't answer, so it can't tell whether {role} is still working. Try again in a moment.";

const AGAIN: &str = "Install what it needs, then open Review again to run the tests again.";
/// No test command found: the files Assieme looks for.
const CONTAINER_TESTS: &str = "Tests of a container agent's work don't run on this Mac. Run them in its container.";
const NO_COMMAND: &str = "No test command was found in the changed files' folders or above them: a justfile test or \
                          check recipe, a package.json test script, Cargo.toml, a Makefile test target, or Python \
                          test_*.py files.";

/// What a finished test run means, in words for the Checks list.
fn test_result(cmd: &[String], rc: i32, output: &str) -> Value {
    if rc == 5 && cmd.iter().any(|c| c == "pytest") {
        return check("none", "No tests found", ""); // pytest: nothing collected
    }
    let (passed, failed) = crate::reviewer::runs::counts(&cmd[0], output);
    let total = passed + failed;
    if rc == 127 || (rc != 0 && total == 0 && CANT_START.is_match(output)) {
        // a real failure may log those words too. The line that says what is missing, and what to do about it.
        let why = output
            .lines()
            .find(|l| CANT_START.is_match(l))
            .or_else(|| output.lines().rev().find(|l| !l.trim().is_empty()));
        let why = why.map_or(String::new(), |l| format!(": {}", l.trim()));
        return check("none", "Couldn't run the tests", &format!("`{}` didn't start{why}\n{AGAIN}", cmd.join(" ")));
    }
    if rc == 0 {
        let text = if total > 0 { format!("Tests pass, {passed} of {total}") } else { "Tests pass".into() };
        return counted(check("ok", &text, ""), passed, failed);
    }
    let lines: Vec<&str> = output.trim().lines().collect();
    let tail = lines[lines.len().saturating_sub(15)..].join("\n");
    let bad =
        check("bad", &if failed > 0 { format!("Tests fail, {failed} of {total}") } else { "Tests fail".into() }, &tail);
    counted(bad, passed, failed)
}

/// A run's counts on its check, for the one Tests line and the Done list; none when no summary was read.
fn counted(mut v: Value, passed: i64, failed: i64) -> Value {
    if passed + failed > 0 {
        v["passed"] = json!(passed);
        v["failed"] = json!(failed);
    }
    v
}

/// `git diff --numstat -z`: a rename puts its two paths in the next two fields.
fn numstat(text: &str) -> Vec<Value> {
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

/// What Claude Code said in this transcript.
pub fn claude_said(path: &Path) -> Vec<String> {
    let rows = adapters::rows(path);
    let said = rows.iter().filter(|o| o.get("type").is_some_and(|t| t == "assistant"));
    said.filter_map(|o| adapters::text_of(&o.get("message").unwrap_or(&Value::Null)["content"]))
        .filter(|x| !x.is_empty())
        .collect()
}

/// (its folder, what Codex said) in this transcript.
pub fn codex_said(path: &Path) -> (Option<String>, Vec<String>) {
    let (mut cwd, mut said) = (None, vec![]);
    for o in adapters::rows(path) {
        let p = o.get("payload").unwrap_or(&Value::Null);
        if o.get("type").is_some_and(|t| t == "session_meta") {
            cwd = p["cwd"].as_str().map(String::from);
        } else if p["type"] == "message" && p["role"] == "assistant" {
            said.push(adapters::joined(p.get("content"), " ").unwrap_or_default());
        }
    }
    (cwd, said)
}

/// What Undo needs to bring a merged agent back; it is also the row's `restore` in the Activity log.
#[derive(Clone, Serialize, Deserialize)]
struct Undo {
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
}

type Kept = BTreeMap<String, (String, String)>;

#[derive(Default)]
struct State {
    tests: BTreeMap<(String, String), Value>,
    test_locks: BTreeMap<String, Arc<Mutex<()>>>,
    undos: BTreeMap<String, Undo>,
    transcripts: BTreeMap<PathBuf, (SystemTime, Box<dyn Any + Send>)>,
    /// team -> (its refs as git lists them, its `waiting` rows): reused while no ref moves.
    waiting: BTreeMap<String, (String, Vec<Value>)>,
}

/// Tells the preview of (team, role) to stop; what it answers says whether one was running.
pub type OnArchive = dyn Fn(&str, &str) -> Value + Send + Sync;

/// Review: each agent's branch, its checks, merge, undo and discard.
pub struct Review {
    rt: Runtime,
    teams: PathBuf,
    lock: Mutex<()>, // one merge, undo or discard at a time
    state: Arc<Mutex<State>>,
    on_archive: Mutex<Box<OnArchive>>,
    /// The Activity log; None is the brain's own.
    pub log: Option<PathBuf>,
    /// Each team's test command, as the person chose it (§15).
    pub team_tests: PathBuf,
}

impl Review {
    pub fn new(rt: Runtime, teams: PathBuf) -> Review {
        Review {
            rt,
            teams,
            lock: Mutex::new(()),
            state: Arc::default(),
            on_archive: Mutex::new(Box::new(|_, _| Value::Null)),
            log: None,
            team_tests: crate::quiet::state_dir().join(TEAM_TESTS),
        }
    }

    /// The brain stops the agent's preview before its folder goes.
    pub fn set_on_archive(&self, f: Box<OnArchive>) {
        *lock(&self.on_archive) = f;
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

    /// Bring a team's container branches back; a team that does not load is not synced.
    fn sync(&self, name: &str) {
        let loaded = newteam::team_folder(&self.teams, name).ok().and_then(|f| preset::load(&f, true).ok());
        if let Some(team) = loaded {
            worktree::sync(&team);
        }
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
        let (branch, path) = self
            .kept(team)
            .remove(role)
            .unwrap_or_else(|| (format!("assieme/{team}/{role}"), format!("{project}/.assieme/worktrees/{role}")));
        self.sync(team);
        if !has_branch(&project, &branch) {
            return Err(err(format!("{role} has no branch to review. It may have been merged or discarded.")));
        }
        Ok((project.clone(), self.base(&project)?, branch, path))
    }

    pub fn team_live(&self, team: &str) -> bool {
        self.rows(Some(team)).unwrap_or_default().iter().any(|r| r["state"] == "live")
    }

    fn base(&self, project: &str) -> Result<String, ReviewError> {
        let head = git(project, &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"]);
        let head = head.ok().then(|| head.out.trim().strip_prefix("origin/").map(String::from)).flatten();
        let current = git(project, &["branch", "--show-current"]).out.trim().to_string();
        let names = head.into_iter().chain(["main".into(), "master".into(), current]);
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

    fn ahead(&self, project: &str, base: &str, branch: &str) -> usize {
        let r = git(project, &["rev-list", "--count", &format!("{base}..{branch}")]);
        if r.ok() { r.out.trim().parse().unwrap_or(0) } else { 0 }
    }

    /// Every agent's branch with commits main doesn't have, including those of stopped teams.
    pub fn waiting(&self) -> Vec<Value> {
        let (mut out, teams) = (vec![], self.known_teams());
        for (name, project) in &teams {
            let name = name.as_str();
            self.sync(name);
            // every input below is a ref (branches, origin's HEAD, the current branch) or the kept worktrees: one
            // git call tells whether any moved since the last answer
            let refs = git(
                project,
                &[
                    "for-each-ref",
                    "--format=%(HEAD)%(refname) %(objectname) %(symref)",
                    "refs/heads",
                    "refs/remotes/origin/HEAD",
                ],
            );
            let key = refs.ok().then(|| format!("{project}\n{:?}\n{}", self.kept(name), refs.out));
            // cloned out: `with_tests` takes the same lock
            let cached = key.as_ref().and_then(|key| {
                lock(&self.state).waiting.get(name).filter(|(seen, _)| seen == key).map(|(_, rows)| rows.clone())
            });
            if let Some(rows) = cached {
                out.extend(rows.iter().map(|r| self.with_tests(project, r)));
                continue;
            }
            let mut mine = vec![];
            let Ok(base) = self.base(project) else { continue }; // not a repository any more, or no commits yet
            for (role, branch) in self.team_branches(project, name) {
                let ahead = self.ahead(project, &base, &branch);
                let last = git(project, &["log", "-1", "--format=%H%n%ct%n%s", &format!("refs/heads/{branch}")]).out;
                let mut f = last.lines();
                let (tip, at, subject) = (f.next().unwrap_or(""), f.next().unwrap_or("0"), f.next().unwrap_or(""));
                if ahead > 0 {
                    let names = git(project, &["diff", "--name-only", "-z", &format!("{base}...{branch}")]).out;
                    let files: Vec<&str> = names.split('\0').filter(|f| !f.is_empty()).collect();
                    mine.push(json!({"team": name, "project": base_name(project), "role": role, "branch": branch,
                                    "ahead": ahead, "tip": tip, "at": at.parse::<i64>().unwrap_or(0), "subject": subject,
                                    "files": files}));
                }
            }
            if let Some(key) = key {
                lock(&self.state).waiting.insert(name.to_string(), (key, mine.clone()));
            }
            out.extend(mine.iter().map(|r| self.with_tests(project, r)));
        }
        lock(&self.state).waiting.retain(|name, _| teams.contains_key(name));
        out.sort_by_key(|w| (w["team"].to_string(), w["role"].to_string()));
        out
    }

    /// A waiting row with Assieme's stored run of its tip, for the Done list; a run is never started here.
    fn with_tests(&self, project: &str, row: &Value) -> Value {
        let mut row = row.clone();
        let stored = self.stored_tests(project, row["tip"].as_str().unwrap_or(""));
        row["tests"] = stored
            .filter(|t| t["state"] == "ok" || t["state"] == "bad")
            .map_or(Value::Null, |t| json!({"state": t["state"], "passed": t["passed"], "failed": t["failed"]}));
        row
    }

    fn files(&self, project: &str, base: &str, branch: &str) -> Vec<Value> {
        numstat(&git(project, &["diff", "--numstat", "-z", "-M", &format!("{base}...{branch}")]).out)
    }

    /// The agent's state; an error when the core doesn't answer, which is not the same as "not running".
    fn agent(&self, name: &str, role: &str) -> Result<Value, ReviewError> {
        let mine = |r: &&Value| r["labels"][ROLE] == role && r["state"] == "live";
        let rows = self.rows(Some(name)).map_err(|_| err(UNKNOWN.replace("{role}", role)))?;
        let Some(r) = rows.iter().filter(mine).max_by_key(|r| r["created_ms"].as_i64().unwrap_or(0)) else {
            return Ok(json!({"live": false, "working": false, "address": null}));
        };
        Ok(json!({"live": true, "working": r["status"]["state"] == "working", "address": r["address"]}))
    }

    /// The test result for this commit; the run starts when there is none yet and `start` is set (only Review opening).
    /// `changed`: the branch's files, whose nearest test command runs.
    fn tests_check(
        &self,
        team: &str,
        project: &str,
        path: &str,
        tip: &str,
        changed: &[String],
        retest: bool,
        start: bool,
    ) -> Value {
        let key = (project.to_string(), tip.to_string());
        let mut st = lock(&self.state);
        if retest && start && st.tests.get(&key).is_some_and(|t| matches!(t["state"].as_str(), Some("bad" | "none"))) {
            st.tests.remove(&key); // opening Review again tries again, say after installing what was missing
        }
        if let Some(got) = st.tests.get(&key) {
            return got.clone();
        }
        if worktree::is_clone(path) {
            let none = check("none", "Tests didn't run", CONTAINER_TESTS);
            st.tests.insert(key, none.clone()); // merge reads the stored result; without it container work could never merge
            return none;
        }
        if !start {
            return check("none", "Not tested yet", "Open Review to run the tests.");
        }
        // no changed files: the top folder's command
        let top = [String::new()];
        let changed = if changed.is_empty() { &top[..] } else { changed };
        // the team's own command, once the person chose one, else the one nearest the changed files
        let (runs, blocked) = match self.team_test(team) {
            Some(c) => (vec![(PathBuf::from(c.dir), c.argv)], vec![]),
            None if Path::new(path).is_dir() => nearest_test(Path::new(path), changed),
            None => (vec![], vec![]),
        };
        let first = match (runs.is_empty(), blocked.is_empty()) {
            (false, _) => check("running", "Running the tests…", ""),
            (true, false) => blocked_check(&blocked),
            (true, true) => {
                let mut none = check("none", "Couldn't run the tests", NO_COMMAND);
                none["ask"] = json!(true); // the Review asks once per team which command runs the tests
                none
            }
        };
        st.tests.insert(key, first.clone());
        drop(st);
        self.start_tests(project, path, tip, runs, blocked);
        first
    }

    /// Runs the tests of `tip` in the background; its check holds "running" until they end.
    fn start_tests(
        &self,
        project: &str,
        path: &str,
        tip: &str,
        runs: Vec<(PathBuf, Vec<String>)>,
        blocked: Vec<PathBuf>,
    ) {
        if runs.is_empty() {
            return;
        }
        let (state, project, path, tip) = (self.state.clone(), project.to_string(), path.to_string(), tip.to_string());
        std::thread::spawn(move || {
            run_guarded(&state, &project, &tip, || run_tests(&state, &project, &path, &tip, &runs, &blocked))
        });
    }

    /// Assieme's stored test result for this commit, without starting a run.
    pub(crate) fn stored_tests(&self, project: &str, tip: &str) -> Option<Value> {
        lock(&self.state).tests.get(&(project.to_string(), tip.to_string())).cloned()
    }

    fn team_tests(&self) -> BTreeMap<String, crate::reviewer::runs::Command> {
        std::fs::read(&self.team_tests).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    /// The test command the person chose for this team.
    pub(crate) fn team_test(&self, team: &str) -> Option<crate::reviewer::runs::Command> {
        self.team_tests().remove(team)
    }

    /// `review.test_command`: the team's chosen command, or the one its agents ran most today to offer.
    pub fn test_command(&self, team: &str) -> Result<Value, ReviewError> {
        let project = self.project(team)?;
        if let Some(set) = self.team_test(team) {
            return Ok(json!({"set": set, "suggest": null}));
        }
        let copies: Vec<PathBuf> = self
            .team_branches(&project, team)
            .iter()
            .filter_map(|(role, _)| self.worktree(team, role).ok().map(|w| PathBuf::from(w.3)))
            .collect();
        let now = Timestamp::now();
        let midnight =
            now.to_zoned_datetime(jiff::tz::TimeZone::system()).start_of_day().map_or(now, |z| z.timestamp());
        let home = PathBuf::from(crate::rules::home());
        let extra = crate::detect::project_heavy(Some(&project));
        let found = crate::reviewer::runs::most_run(
            &copies,
            midnight,
            &home.join(".claude/projects"),
            &home.join(".codex/sessions"),
            &extra,
        );
        let suggest = found.map(|(c, runs)| json!({"command": c.text(), "dir": c.dir, "argv": c.argv, "runs": runs}));
        Ok(json!({"set": null, "suggest": suggest}))
    }

    /// `review.set_test_command`: one command, run without a shell; the project's stored "could not run" results go,
    /// so the next Review runs it.
    pub fn set_test_command(&self, team: &str, command: &str) -> Result<Value, ReviewError> {
        let project = self.project(team)?;
        let plain = crate::reviewer::runs::plain(command)
            .ok_or_else(|| err("Enter one command, without pipes, redirects or variables, such as just check."))?;
        let mut all = self.team_tests();
        all.insert(team.to_string(), plain.clone());
        if let Some(dir) = self.team_tests.parent() {
            std::fs::create_dir_all(dir).map_err(|e| err(format!("Assieme could not save the command: {e}")))?;
        }
        std::fs::write(&self.team_tests, json!(all).to_string())
            .map_err(|e| err(format!("Assieme could not save the command: {e}")))?;
        lock(&self.state).tests.retain(|(p, _), v| p != &project || v["state"] != "none");
        Ok(json!({"set": plain}))
    }

    /// `review.run_tests`: "Run the tests now" with the agent's own test command, on a checkout of its last commit.
    pub fn run_agent_tests(&self, team: &str, role: &str, dir: &str, argv: &[String]) -> Result<Value, ReviewError> {
        let wanted = crate::reviewer::runs::Command { dir: dir.into(), argv: argv.to_vec() };
        let text = wanted.text();
        let is_test = crate::reviewer::runs::test_run(&text, &[]).is_some();
        if !is_test || crate::reviewer::runs::plain(&text).as_ref() != Some(&wanted) {
            return Err(err("Assieme runs only a plain test command, without pipes, redirects or variables."));
        }
        let (project, _, branch, path) = self.worktree(team, role)?;
        let tip = tip(&project, &branch);
        let mut running = check("running", "Running the tests…", "");
        running["command"] = json!(wanted.text());
        lock(&self.state).tests.insert((project.clone(), tip.clone()), running.clone());
        self.start_tests(&project, &path, &tip, vec![(PathBuf::from(dir), argv.to_vec())], vec![]);
        Ok(running)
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

    /// What a transcript said, read once per file version: Review polls every few seconds.
    pub fn read_once<T: Clone + Send + 'static>(&self, path: &Path, read: fn(&Path) -> T) -> T {
        let when = std::fs::metadata(path).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
        let cached = lock(&self.state)
            .transcripts
            .get(path)
            .filter(|c| c.0 == when)
            .and_then(|c| c.1.downcast_ref::<T>().cloned());
        cached.unwrap_or_else(|| {
            let got = read(path);
            lock(&self.state).transcripts.insert(path.to_path_buf(), (when, Box::new(got.clone())));
            got
        })
    }

    /// What the agent in this folder said, from the transcripts both CLIs keep. Reviewers can't write files (Claude
    /// Code without Write, Codex in a read-only sandbox), but what they say is always recorded.
    fn said(&self, path: &Path) -> Vec<String> {
        let real = std::fs::canonicalize(path).unwrap_or(path.to_path_buf());
        let home = PathBuf::from(crate::rules::home());
        let slug =
            Regex::new("[^A-Za-z0-9]").expect("a pattern").replace_all(&real.to_string_lossy(), "-").into_owned();
        let mut out = vec![];
        for f in crate::util::glob(&home.join(".claude/projects").join(slug).join("*.jsonl")) {
            out.extend(self.read_once(&f, claude_said));
        }
        let meta = std::fs::metadata(path);
        let since = meta.and_then(|m| m.created().or_else(|_| m.modified())).unwrap_or(SystemTime::UNIX_EPOCH);
        for f in crate::util::glob(&home.join(".codex/sessions/*/*/*/*.jsonl")) {
            // sessions older than this worktree can't be about it
            if std::fs::metadata(&f).and_then(|m| m.modified()).is_ok_and(|m| m >= since) {
                let (cwd, said) = self.read_once(&f, codex_said);
                if cwd.is_some_and(|c| std::fs::canonicalize(c).is_ok_and(|c| c == real)) {
                    out.extend(said);
                }
            }
        }
        out
    }

    /// What reviewers said about this branch. They are agents' words: bad lines are skipped, never fatal.
    fn notes(&self, project: &str, role: &str, branch: &str) -> Vec<Value> {
        let root = Path::new(project).join(".assieme/worktrees");
        let ignored = Self::ignored(project);
        let mut authors: Vec<String> = std::fs::read_dir(&root)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        authors.sort();
        let mut out: Vec<Value> = vec![];
        for author in authors {
            for found in NOTE.captures_iter(&self.said(&root.join(&author)).join("\n")) {
                let Ok(n) = serde_json::from_str::<Value>(&found[1]) else { continue };
                let (Some(line), true) = (n["line"].as_i64(), n["branch"] == role || n["branch"] == branch) else {
                    continue;
                };
                let (file, text) = (text_of(&n["file"]), text_of(&n["text"]));
                let id = sha1::Sha1::digest(format!("{author}\0{file}\0{line}\0{text}"))
                    .iter()
                    .take(5)
                    .map(|b| format!("{b:02x}"))
                    .collect::<String>();
                let note = json!({"author": author, "file": file, "line": line, "text": text, "id": id});
                if !text.trim().is_empty() && !ignored.contains(&id) && !out.contains(&note) {
                    out.push(note);
                }
            }
        }
        out
    }

    pub fn get(&self, team: &str, role: &str, retest: bool, run_tests: bool) -> Result<Value, ReviewError> {
        let (project, base, branch, path) = self.worktree(team, role)?;
        let (tip, mut files) = (tip(&project, &branch), self.files(&project, &base, &branch));
        let diff = branch_diff(&project, &base, &branch);
        let too_big = diff.len() > MAX_DIFF;
        for f in &mut files {
            f["missing"] = json!(!Path::new(&path).join(f["path"].as_str().unwrap_or("")).is_file());
        }
        let changed: Vec<String> = files.iter().filter_map(|f| f["path"].as_str().map(String::from)).collect();
        let mut tests = self.tests_check(team, &project, &path, &tip, &changed, retest, run_tests);
        tests["id"] = json!("tests");
        let mut checks = vec![tests];
        let conflicts = match conflicts(&project, &base, &branch) {
            None => ("none", "Couldn't check for conflicts".to_string()),
            Some(f) if f.is_empty() => ("ok", format!("No conflicts with {base}")),
            Some(f) => {
                let more = if f.len() > 3 { format!(" and {} more", f.len() - 3) } else { String::new() };
                ("bad", format!("Conflicts with {base} in {}{more}", f[..f.len().min(3)].join(", ")))
            }
        };
        checks.push(json!({"id": "conflicts", "state": conflicts.0, "text": conflicts.1, "detail": ""}));
        let overlaps: Vec<String> = self
            .overlaps(&project, &base, team, role, &changed)
            .into_iter()
            .map(|(other, shared)| format!("{other} also changed {}", shared.join(", ")))
            .collect();
        let text = if overlaps.is_empty() { "Only touched its own files".to_string() } else { overlaps.join("; ") };
        checks.push(json!({"id": "own-files", "state": if overlaps.is_empty() { "ok" } else { "warn" }, "text": text, "detail": ""}));
        if dirty(&path) {
            checks.push(json!({"id": "uncommitted", "state": "bad", "text": "Has uncommitted changes", "detail": ""}));
        }
        Ok(
            json!({"team": team, "role": role, "project": base_name(&project), "base": base, "branch": branch, "tip": tip,
                  "ahead": self.ahead(&project, &base, &branch), "files": files, "diff": if too_big { "" } else { &diff },
                  "too_big": too_big, "checks": checks, "notes": self.notes(&project, role, &branch),
                  "agent": self.agent(team, role).unwrap_or_else(|_| json!({"live": false, "working": false, "address": null}))}),
        )
    }

    /// The team's other agents whose branches change some of `mine`, each with those files.
    fn overlaps(
        &self,
        project: &str,
        base: &str,
        team: &str,
        role: &str,
        mine: &[String],
    ) -> Vec<(String, Vec<String>)> {
        let mut out = vec![];
        for (other, other_branch) in self.team_branches(project, team).iter().filter(|(o, _)| o != role) {
            let theirs = git(project, &["diff", "--name-only", "-z", &format!("{base}...{other_branch}")]).out;
            let shared: BTreeSet<String> =
                theirs.split('\0').filter(|p| mine.iter().any(|m| m == p)).map(String::from).collect();
            if !shared.is_empty() {
                out.push((other.clone(), shared.into_iter().collect()));
            }
        }
        out
    }

    /// The plain diff the viewer reads, whatever the person's own git settings say.
    fn plain_diff(cwd: &str, args: &[&str]) -> String {
        let plain =
            ["-c", "core.quotepath=off", "diff", "--no-color", "--no-ext-diff", "--src-prefix=a/", "--dst-prefix=b/"];
        // a container agent's copy runs git with the brain's own config, quotePath off included, and no `-c`
        let plain = if worktree::is_clone(cwd) { &plain[2..] } else { &plain[..] };
        let out = git(cwd, &[plain, args].concat()).out;
        if out.len() > MAX_DIFF { String::new() } else { out }
    }

    /// Show conflicts: what merging would leave in each conflicting file, markers included, against the base.
    pub fn conflict_view(&self, team: &str, role: &str) -> Result<Value, ReviewError> {
        let (project, base, branch, _) = self.worktree(team, role)?;
        let files = conflicts(&project, &base, &branch).unwrap_or_default();
        let tree = git(&project, &["merge-tree", "--write-tree", "--no-messages", &base, &branch]);
        let tree_id = tree.out.split_whitespace().next().unwrap_or("").to_string();
        let mut args = vec![base.as_str(), tree_id.as_str(), "--"];
        args.extend(files.iter().map(String::as_str));
        let diff =
            if files.is_empty() || tree_id.is_empty() { String::new() } else { Self::plain_diff(&project, &args) };
        Ok(json!({"title": format!("Conflicts with {base}"), "files": files, "diff": diff}))
    }

    /// Compare with another agent: the files both changed, from its branch to this one.
    pub fn compare_view(&self, team: &str, role: &str, other: &str) -> Result<Value, ReviewError> {
        let (project, base, branch, _) = self.worktree(team, role)?;
        let Some((_, theirs)) = self.team_branches(&project, team).into_iter().find(|(o, _)| o == other) else {
            return Err(err(format!("{other} has no branch in this team.")));
        };
        let names = |b: &str| git(&project, &["diff", "--name-only", "-z", &format!("{base}...{b}")]).out;
        let (mine, them) = (names(&branch), names(&theirs));
        let shared: Vec<&str> =
            mine.split('\0').filter(|p| !p.is_empty() && them.split('\0').any(|t| t == *p)).collect();
        let mut args = vec![theirs.as_str(), branch.as_str(), "--"];
        args.extend(shared.iter().copied());
        let diff = if shared.is_empty() { String::new() } else { Self::plain_diff(&project, &args) };
        Ok(json!({"title": format!("{role} compared with {other}"), "files": shared, "diff": diff}))
    }

    /// Show unsaved changes: what the agent's copy has not committed yet.
    pub fn unsaved_view(&self, team: &str, role: &str) -> Result<Value, ReviewError> {
        let (_, _, _, path) = self.worktree(team, role)?;
        if !Path::new(&path).is_dir() {
            return Err(err(format!("{role}'s copy is gone.")));
        }
        // -z: "XY path", unquoted, and after a rename or copy (R, C) one more entry with its old path, skipped
        let status = git(&path, &["status", "--porcelain", "-z", "--untracked-files=all"]).out;
        let (mut files, mut entries) = (vec![], status.split('\0'));
        while let Some(e) = entries.next() {
            if let Some(path) = e.get(3..).filter(|p| !p.is_empty()) {
                files.push(path);
            }
            if e.starts_with(['R', 'C']) {
                entries.next();
            }
        }
        Ok(
            json!({"title": format!("{role}'s unsaved changes"), "files": files, "diff": Self::plain_diff(&path, &["HEAD"])}),
        )
    }

    /// Set them aside and merge: the base checkout's own changes are stashed, then the merge runs. They stay in the
    /// stash for the person; a merge that then fails puts them back.
    pub fn merge_set_aside(&self, team: &str, role: &str, tip: &str, force: bool) -> Result<Value, ReviewError> {
        let (project, base, ..) = self.worktree(team, role)?;
        set_aside(&project, &base, role, || self.merge(team, role, tip, force))
    }

    /// What a board card shows about this agent's branch, or None when it has none. The tests never start here.
    pub fn card(&self, team: &str, role: &str) -> Option<Value> {
        let (project, base, branch, path) = self.worktree(team, role).ok()?;
        let (tip, files, ahead) =
            (tip(&project, &branch), self.files(&project, &base, &branch), self.ahead(&project, &base, &branch));
        let sum = |k: &str| files.iter().map(|f| f[k].as_i64().unwrap_or(0)).sum::<i64>();
        let tests = (ahead > 0)
            .then(|| self.tests_check(team, &project, &path, &tip, &[], false, false))
            .map(|t| json!({"state": t["state"], "text": t["text"]}));
        let notes: Vec<Value> = self.notes(&project, role, &branch).iter().map(|n| n["author"].clone()).collect();
        Some(
            json!({"ahead": ahead, "files": files.len(), "add": sum("add"), "del": sum("del"), "tests": tests, "notes": notes}),
        )
    }

    fn write_log(&self, mut entry: Value) {
        entry["at"] = json!(status::now_utc().strftime("%Y-%m-%dT%H:%M:%SZ").to_string());
        entry["by"] = json!("you");
        entry["ok"] = json!(true);
        live::log(&self.log.clone().unwrap_or_else(live::log_path), &entry);
    }

    fn same_tip(project: &str, branch: &str, expected: &str, role: &str) -> Result<(), ReviewError> {
        if tip(project, branch) == expected {
            Ok(())
        } else {
            Err(err(format!("{role} added commits since you looked. Look again first.")))
        }
    }

    /// Keep the tip under refs/assieme, stop the agent, remove its folder and branch. Returns what went wrong, if
    /// anything. The branch must go: `worktree::ensure` refuses a role whose branch has no worktree.
    fn archive(&self, name: &str, role: &str, at: [&str; 3], tip: &str, force: bool) -> Option<String> {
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
        if let Some(address) = agent["address"].as_str()
            && let Err(e) = self.rt.kill(address)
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
    fn archive_script(&self, project: &str, name: &str, role: &str, path: &str) {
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
    fn do_merge(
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
            if merging(&checkout) {
                return Err(err(format!(
                    "Your {base} checkout is in the middle of a merge. Finish it, then merge again."
                )));
            }
            let clean = !dirty(&checkout);
            let r = git_for(&checkout, &["merge", "--no-ff", "--no-edit", "-m", &message, commit], TESTS_TIMEOUT);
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

    pub fn merge(&self, team: &str, role: &str, tip: &str, force: bool) -> Result<Value, ReviewError> {
        let out = self.merged(team, role, tip, force)?;
        tasks::merged(team, role, out["base"].as_str().unwrap_or(""), out["undo"].as_str().unwrap_or(""), None);
        Ok(out)
    }

    fn merged(&self, team: &str, role: &str, expected: &str, force: bool) -> Result<Value, ReviewError> {
        let _op = lock(&self.lock);
        let (project, base, branch, path) = self.worktree(team, role)?;
        Self::same_tip(&project, &branch, expected, role)?;
        if self.ahead(&project, &base, expected) == 0 {
            return Err(err(format!("{role} has nothing new to merge.")));
        }
        if dirty(&path) {
            return Err(err(format!("{role} has uncommitted changes. Ask it to commit them first.")));
        }
        if let Some(found) = conflicts(&project, &base, expected).filter(|f| !f.is_empty()) {
            return Err(err(format!(
                "This conflicts with {base} in {}. Ask {role} to fix that first.",
                found.join(", ")
            )));
        }
        let tests = lock(&self.state).tests.get(&(project.clone(), expected.to_string())).map(|t| t["state"].clone());
        let agent = self.agent(team, role)?; // known even when forced: a core that doesn't answer is never "not running"
        if !force {
            match &tests {
                None => {
                    return Err(err("The tests have not run on this commit yet. Open Review to run them, then merge."));
                }
                Some(s) if s == "bad" || s == "running" => {
                    return Err(err("The tests have not passed on this branch."));
                }
                _ => {}
            }
        }
        if !force && agent["working"] == true {
            return Err(err(format!("{role} is still working.")));
        }
        let notes: BTreeSet<String> =
            self.notes(&project, role, &branch).iter().filter_map(|n| n["id"].as_str().map(String::from)).collect();
        let (clone, kept) = (worktree::is_clone(&path), self.kept(team).contains_key(role));
        let (old, new) = self.do_merge(&project, &base, &branch, expected, role)?;
        // the merge stands: old notes showing again is the lesser problem
        let _ = Self::set_ignored(&project, &Self::ignored(&project).union(&notes).cloned().collect());
        let previewed = (lock(&self.on_archive))(team, role)["stopped"] == true;
        let problem = self.archive(team, role, [&project, &branch, &path], expected, false);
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
            archived: problem.is_none(),
            clone,
            kept,
        };
        self.write_log(json!({"id": uid, "team": team, "agent": role, "action": "merge", "undo": true,
                              "title": format!("Merged {role} into {base}"),
                              "reason": problem.as_deref().unwrap_or("Its copy was cleaned up."), "restore": undo}));
        lock(&self.state).undos.insert(uid.clone(), undo);
        Ok(
            json!({"role": role, "base": base, "problem": problem, "undo": uid, "preview_stopped": previewed, "tests": tests}),
        )
    }

    /// After a brain restart the undo record is only in the Activity row's `restore`: take it back, unless still held.
    pub fn remember(&self, id: &str, restore: &Value) {
        if let Ok(undo) = serde_json::from_value::<Undo>(restore.clone()) {
            lock(&self.state).undos.entry(id.to_string()).or_insert(undo);
        }
    }

    pub fn undo(&self, id: &str) -> Result<Value, ReviewError> {
        let (out, team) = self.undone(id)?;
        tasks::unmerged(&team, id, None);
        Ok(out)
    }

    fn undone(&self, id: &str) -> Result<(Value, String), ReviewError> {
        let _op = lock(&self.lock);
        if !lock(&self.state).undos.contains_key(id)
            && let Some(row) = live::recent_actions(self.log.as_deref(), 500).into_iter().find(|r| r["id"] == id)
        {
            self.remember(id, &row["restore"]); // after a brain restart the record is only in the Activity log
        }
        let rec = lock(&self.state).undos.get(id).cloned().ok_or_else(|| err("This can no longer be undone here."))?;
        let Undo { project, base, branch, path, .. } = &rec;
        if tip(project, base) != rec.new {
            return Err(err(format!("{base} has moved on since the merge, so it can't be undone here.")));
        }
        let remote = format!("refs/remotes/origin/{base}");
        if git(project, &["rev-parse", "--verify", "--quiet", &remote]).ok()
            && git(project, &["merge-base", "--is-ancestor", &rec.new, &remote]).ok()
        {
            return Err(err("This merge has already reached origin, so it can't be undone here."));
        }
        if rec.archived && (has_branch(project, branch) || Path::new(path).exists()) {
            return Err(err(format!("{} has started again, so this can't be undone here.", rec.role)));
        }
        let r = match checkout_of(project, base) {
            Some(checkout) => git(&checkout, &["reset", "--keep", &rec.old]),
            None => git(project, &["update-ref", &format!("refs/heads/{base}"), &rec.old, &rec.new]),
        };
        if !r.ok() {
            return Err(err(format!(
                "Your {base} checkout has uncommitted changes in the same files. Commit or set them aside, then undo again."
            )));
        }
        if !has_branch(project, branch) {
            git(project, &["branch", branch, &rec.tip]);
        }
        if !Path::new(path).is_dir() && !rec.clone {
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
                              "action": "undo-merge", "of": id, "undo": false, "title": format!("Undid the merge of {}", rec.role),
                              "reason": "Its work is back, ready to review."}));
        Ok((json!({"role": rec.role, "base": base}), rec.team))
    }

    pub fn discard(&self, team: &str, role: &str, tip: &str) -> Result<Value, ReviewError> {
        let out = self.discarded(team, role, tip)?;
        tasks::discarded(team, role, None);
        Ok(out)
    }

    fn discarded(&self, team: &str, role: &str, expected: &str) -> Result<Value, ReviewError> {
        let _op = lock(&self.lock);
        let (project, _, branch, path) = self.worktree(team, role)?;
        Self::same_tip(&project, &branch, expected, role)?;
        self.agent(team, role)?;
        let notes: BTreeSet<String> =
            self.notes(&project, role, &branch).iter().filter_map(|n| n["id"].as_str().map(String::from)).collect();
        Self::set_ignored(&project, &Self::ignored(&project).union(&notes).cloned().collect())
            .map_err(|e| err(e.to_string()))?;
        (lock(&self.on_archive))(team, role);
        let problem = self.archive(team, role, [&project, &branch, &path], expected, true);
        self.write_log(
            json!({"id": uuid::Uuid::new_v4().simple().to_string(), "team": team, "agent": role, "action": "discard",
                              "tip": expected, "undo": false, "title": format!("Discarded {role}'s work"),
                              "reason": problem.as_deref().unwrap_or("Its copy was removed.")}),
        );
        Ok(json!({"role": role, "problem": problem}))
    }

    pub fn pull_request(&self, team: &str, role: &str) -> Result<Value, ReviewError> {
        let (project, base, branch, _) = self.worktree(team, role)?;
        let origin = git(&project, &["remote", "get-url", "origin"]);
        if !origin.ok() {
            return Err(err("This project has no remote called origin, so there's nowhere to open a pull request."));
        }
        // a password prompt would hang the brain
        let env = crate::runtime::clean_env(&std::env::vars().collect())
            .into_iter()
            .chain([("GIT_TERMINAL_PROMPT".into(), "0".into())]);
        let mut push = Command::new("git");
        push.args(["-C", &project, "push", "-u", "origin", &branch]).env_clear().envs(env);
        let pushed = setup::run(push, None, PUSH_TIMEOUT).map_err(|e| err(format!("Couldn't push the branch: {e}")))?;
        let pushed = pushed.ok_or_else(|| err("Couldn't push the branch: it took over 2 minutes."))?;
        if !pushed.status.success() {
            return Err(err(format!("Couldn't push the branch: {}", String::from_utf8_lossy(&pushed.stderr).trim())));
        }
        let logged = |title: &str| {
            self.write_log(json!({"id": uuid::Uuid::new_v4().simple().to_string(), "team": team, "agent": role, "undo": false,
                                  "action": "pull-request", "title": title, "reason": format!("Pushed {branch} to origin.")}));
        };
        let elsewhere = json!({"url": null, "detail": "The branch is pushed. Open the pull request on your git host."});
        let Some(gh) = setup::agent_path("gh") else {
            logged(&format!("Pushed {role}'s branch for a pull request"));
            let github = Regex::new(r"github\.com[:/](.+?)(?:\.git)?/?$").expect("a pattern");
            return Ok(github.captures(origin.out.trim()).map_or(
                elsewhere,
                |g| json!({"url": format!("https://github.com/{}/compare/{base}...{branch}?expand=1", &g[1])}),
            ));
        };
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
            return Ok(json!({"url": url}));
        }
        if stderr.contains("known GitHub host") {
            // a remote gh knows nothing about: nothing went wrong
            logged(&format!("Pushed {role}'s branch for a pull request"));
            return Ok(elsewhere);
        }
        logged(&format!("Pushed {role}'s branch; the pull request didn't open"));
        Err(err(format!("The branch is pushed, but the pull request didn't open: {}", stderr.trim())))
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
        if restarted {
            self.rt.send(agent["address"].as_str().unwrap_or(""), text, 30.0).map_err(|e| err(e.message))?;
        } else {
            let stopped = |m: String, detail: Option<String>| ReviewError {
                message: format!("{role} has stopped and couldn't start again: {m}"),
                detail: detail.unwrap_or_default(),
            };
            let folder = newteam::team_folder(&self.teams, team).map_err(|e| stopped(e.message, None))?;
            let tm = crate::preset::load(&folder, true).map_err(|e| stopped(e.0, None))?;
            let started = team::start(&tm, Some(text), &self.rt, &|_| true, Some(role))
                .map_err(|e| stopped(e.message, e.detail))?;
            if let Some(s) = started.first().filter(|s| s.state != "running") {
                return Err(stopped(if s.note.is_empty() { s.state.clone() } else { s.note.clone() }, None));
            }
        }
        // never the words: they can be an agent's
        self.write_log(json!({"id": uuid::Uuid::new_v4().simple().to_string(), "team": team, "agent": role, "action": "ask-changes",
                              "undo": false, "title": format!("Asked {role} for changes"), "reason": ""}));
        Ok(json!({"restarted": !restarted}))
    }

    pub fn note(&self, team: &str, role: &str, note: &str, action: &str) -> Result<Value, ReviewError> {
        let (project, _, branch, _) = self.worktree(team, role)?;
        let n = self
            .notes(&project, role, &branch)
            .into_iter()
            .find(|x| x["id"] == note)
            .ok_or_else(|| err("This note has changed. Take another look."))?;
        match action {
            "fix" => {
                let (author, file, line, text) =
                    (text_of(&n["author"]), text_of(&n["file"]), text_of(&n["line"]), text_of(&n["text"]));
                self.ask(team, role, &format!("{author} on {file} line {line}: {text}\n\nPlease fix it and commit."))?;
            }
            "ignore" => {}
            _ => return Err(err(format!("Unknown action {action:?}."))),
        }
        let ids = Self::ignored(&project).into_iter().chain([note.to_string()]).collect();
        Self::set_ignored(&project, &ids).map_err(|e| err(e.to_string()))?;
        Ok(json!({"ok": true}))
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
        let where_ = match line.filter(|l| *l > 0) {
            Some(l) => format!("{full}:{l}"),
            None => full.clone(),
        };
        let editor = EDITORS.iter().find_map(|e| setup::agent_path(e).map(|p| (*e, p)));
        let (program, args) = match editor {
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
            stash: bool,
            other: String,
            retest: bool,
            run_tests: bool,
            line: Option<i64>,
            command: String,
            dir: String,
            argv: Vec<String>,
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
            (
                "review.merge",
                h(|r, p| {
                    if p.stash {
                        r.merge_set_aside(&p.team, &p.role, &p.tip, p.force)
                    } else {
                        r.merge(&p.team, &p.role, &p.tip, p.force)
                    }
                }),
            ),
            ("review.conflicts", h(|r, p| r.conflict_view(&p.team, &p.role))),
            ("review.compare", h(|r, p| r.compare_view(&p.team, &p.role, &p.other))),
            ("review.unsaved", h(|r, p| r.unsaved_view(&p.team, &p.role))),
            ("review.undo", h(|r, p| r.undo(&p.id))),
            ("review.discard", h(|r, p| r.discard(&p.team, &p.role, &p.tip))),
            ("review.pull_request", h(|r, p| r.pull_request(&p.team, &p.role))),
            ("review.ask", h(|r, p| r.ask(&p.team, &p.role, &p.text))),
            ("review.note", h(|r, p| r.note(&p.team, &p.role, &p.note, &p.action))),
            ("review.open_editor", h(|r, p| r.open_editor(&p.team, &p.role, &p.file, p.line))),
            ("review.test_command", h(|r, p| r.test_command(&p.team))),
            ("review.set_test_command", h(|r, p| r.set_test_command(&p.team, &p.command))),
            ("review.run_tests", h(|r, p| r.run_agent_tests(&p.team, &p.role, &p.dir, &p.argv))),
        ]
    }
}

use crate::server::Handler;
use sha1::Digest;

fn base_name(project: &str) -> String {
    Path::new(project).file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

fn has_branch(project: &str, branch: &str) -> bool {
    git(project, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{branch}")]).ok()
}

/// The branch's diff from its base in git's plain format, whatever the person's own git settings say.
fn branch_diff(project: &str, base: &str, branch: &str) -> String {
    let plain =
        ["-c", "core.quotepath=off", "diff", "-M", "--no-color", "--no-ext-diff", "--src-prefix=a/", "--dst-prefix=b/"];
    git(project, &[&plain[..], &[&format!("{base}...{branch}")]].concat()).out
}

/// What the reviewer's note reads of an agent's branch, as `get` reads it.
pub(crate) struct NoteBranch {
    pub project: String,
    pub branch: String,
    pub path: String,
    pub tip: String,
    /// None over `MAX_DIFF`.
    pub diff: Option<String>,
    /// The branch's files by `git diff --numstat`, known also over `MAX_DIFF`.
    pub changed: Vec<String>,
    pub ahead: usize,
    /// `git status` of the agent's copy; None when the copy is gone or git can't read it.
    pub uncommitted: Option<bool>,
    /// Whether the agent's pane is live; true when the runtime does not answer.
    pub live: bool,
    /// The team's other agents changing some of the same files, with those files.
    pub shared: Vec<(String, Vec<String>)>,
}

impl Review {
    /// The branch, its tip, diff and counts as `get` reads them. Starts no test run.
    pub(crate) fn note_branch(&self, team: &str, role: &str) -> Result<NoteBranch, ReviewError> {
        let (project, base, branch, path) = self.worktree(team, role)?;
        let diff = branch_diff(&project, &base, &branch);
        let (tip, ahead, uncommitted) = (tip(&project, &branch), self.ahead(&project, &base, &branch), status(&path));
        let live = self.agent(team, role).map_or(true, |a| a["live"] == true);
        let files = self.files(&project, &base, &branch);
        let changed: Vec<String> = files.iter().filter_map(|f| f["path"].as_str().map(String::from)).collect();
        Ok(NoteBranch {
            diff: (diff.len() <= MAX_DIFF).then_some(diff),
            shared: self.overlaps(&project, &base, team, role, &changed),
            changed,
            project,
            branch,
            path,
            tip,
            ahead,
            uncommitted,
            live,
        })
    }
}

pub(crate) fn tip(project: &str, branch: &str) -> String {
    // a missing ref makes older git echo the name on stdout
    let r = git(project, &["rev-parse", &format!("refs/heads/{branch}")]);
    if r.ok() { r.out.trim().to_string() } else { String::new() }
}

/// A copy git can't read counts as dirty: callers delete or reset a clean one.
fn dirty(path: &str) -> bool {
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
fn set_aside(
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

/// None when git can't tell (too old, say), else the conflicting files.
fn conflicts(project: &str, base: &str, branch: &str) -> Option<Vec<String>> {
    let r = git(project, &["merge-tree", "--write-tree", "--name-only", "--no-messages", base, branch]);
    match r.code {
        0 => Some(vec![]),
        1 => Some(r.out.lines().skip(1).filter(|l| !l.is_empty()).map(String::from).collect()),
        _ => None,
    }
}

/// The folder that has `branch` checked out, if any.
fn checkout_of(project: &str, branch: &str) -> Option<String> {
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

/// Runs the tests; a crash stores a failed result (so it can be retested) and removes the checkout.
fn run_guarded(state: &Mutex<State>, project: &str, tip: &str, run: impl FnOnce()) {
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)).is_err() {
        let stopped =
            check("bad", "Couldn't finish the tests", "The test run stopped unexpectedly. Run the tests again.");
        lock(state).tests.insert((project.to_string(), tip.to_string()), stopped);
        git(project, &["worktree", "remove", "--force", &format!("{project}/.assieme/test-runs/{tip}")]);
    }
}

/// In a throwaway checkout of the commit: the result is about exactly that commit, and whatever the tests generate
/// can't look like the agent's uncommitted work.
/// `runs`: each folder, relative to the top, and the command run there, one after another; `blocked`: the packages
/// whose tests can't run, named in the result.
fn run_tests(
    state: &Mutex<State>,
    project: &str,
    path: &str,
    tip: &str,
    runs: &[(PathBuf, Vec<String>)],
    blocked: &[PathBuf],
) {
    let gate = lock(state).test_locks.entry(project.to_string()).or_default().clone();
    let _one_suite_at_a_time = lock(&gate);
    let checkout = format!("{project}/.assieme/test-runs/{tip}");
    git(project, &["worktree", "remove", "--force", &checkout]); // left behind if the brain stopped mid-run
    let cant =
        || check("none", "Couldn't run the tests", "Assieme couldn't make a checkout of this commit to test it.");
    let result = if !git_for(project, &["worktree", "add", "--detach", &checkout, tip], TESTS_TIMEOUT).ok() {
        cant()
    } else {
        let mut results = vec![];
        for (dir, cmd) in runs {
            for name in DEPENDENCIES {
                // installed in the agent's worktree, and not part of the commit: at the top and in the command's folder
                for at in [Path::new(""), dir.as_path()] {
                    let (from, to) = (Path::new(path).join(at).join(name), Path::new(&checkout).join(at).join(name));
                    if from.is_dir() && !to.exists() {
                        let _ = std::os::unix::fs::symlink(from, to);
                    }
                }
            }
            let at = Path::new(&checkout).join(dir);
            let env = crate::runtime::clean_env(&std::env::vars().collect()); // no watch mode, no colour codes
            let mut run = Command::new(&cmd[0]);
            run.args(&cmd[1..])
                .current_dir(&at)
                .env_clear()
                .envs(env)
                .envs(run_limits(&at))
                .env("CI", "1")
                .env("NO_COLOR", "1");
            let one = match setup::run(run, None, TESTS_TIMEOUT) {
                Ok(Some(o)) => {
                    let output =
                        format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
                    test_result(cmd, o.status.code().unwrap_or(-1), &output)
                }
                Ok(None) => check("bad", "Tests took over 15 minutes, so they were stopped", ""),
                Err(_) => cant(),
            };
            results.push((dir.clone(), one));
        }
        let mut combined = combine(results, blocked);
        if let [(dir, cmd)] = runs {
            let c = crate::reviewer::runs::Command { dir: dir.to_string_lossy().into_owned(), argv: cmd.clone() };
            combined["command"] = json!(c.text());
        }
        combined
    };
    lock(state).tests.insert((project.to_string(), tip.to_string()), result);
    git(project, &["worktree", "remove", "--force", &checkout]);
}

#[cfg(test)]
#[path = "../tests/testkit/mod.rs"]
pub(crate) mod testkit;

/// Merge safety, against real temporary repositories: what a merge, an undo and an archive do to git, and what
/// they refuse to touch. `merged`, `undone` and `discarded` are the public methods without the board's update.
#[cfg(test)]
mod tests {
    use super::testkit::{FakeCore, Temp};
    use super::*;

    #[test]
    fn tests_that_cant_start_say_why_and_what_to_do() {
        let cmd: Vec<String> = ["python3", "-m", "pytest", "-q"].map(String::from).into();
        let got = test_result(&cmd, 1, "/usr/bin/python3: No module named pytest\n");
        assert_eq!(got["text"], "Couldn't run the tests");
        let detail = got["detail"].as_str().unwrap();
        assert!(
            detail.starts_with("`python3 -m pytest -q` didn't start: /usr/bin/python3: No module named pytest"),
            "{detail}"
        );
        assert!(detail.ends_with("open Review again to run the tests again."), "{detail}");
    }

    #[test]
    fn a_container_agents_unsaved_changes_show_their_diff() {
        let tmp = tempfile::tempdir().unwrap();
        let p = std::fs::canonicalize(tmp.path()).unwrap();
        sh(&p, &["init", "-q", "-b", "main"]);
        sh(&p, &["config", "user.name", "T"]);
        sh(&p, &["config", "user.email", "t@t"]);
        commit(&p, "é.txt", "one\n");
        let project = p.to_string_lossy().into_owned();
        let tm = Team { name: "t".into(), project, ..Team::default() };
        let r = Role { name: "dev".into(), checkout: "branch".into(), container: true, ..Role::default() };
        let clone = worktree::ensure(&tm, &r).unwrap();
        std::fs::write(format!("{clone}/é.txt"), "two\n").unwrap();
        let diff = Review::plain_diff(&clone, &["HEAD"]);
        assert!(diff.contains("diff --git a/é.txt b/é.txt") && diff.contains("+two"), "{diff}");
    }

    #[test]
    fn container_work_tests_do_not_run() {
        let w = world("ct-at", false);
        let project = w.project.to_string_lossy().into_owned();
        let tm = Team { name: w.team.clone(), project, ..Team::default() };
        let r = Role { name: "box".into(), checkout: "branch".into(), container: true, ..Role::default() };
        let clone = worktree::ensure(&tm, &r).unwrap();
        let marker = w.project.join("RAN");
        let script = format!("{{\"scripts\":{{\"test\":\"touch {}\"}}}}", marker.display());
        std::fs::write(format!("{clone}/package.json"), script).unwrap();
        std::fs::create_dir(format!("{clone}/node_modules")).unwrap();
        let got = w.review.tests_check("t", &tm.project, &clone, "tip", &[], false, true);
        assert_eq!(got["state"], "none");
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert!(!marker.exists());
    }

    #[test]
    fn a_copy_git_wont_read_is_left_in_place_by_archive() {
        let w = world("arch-at", false);
        let project = w.project.to_string_lossy().into_owned();
        let tm = Team { name: w.team.clone(), project: project.clone(), ..Team::default() };
        let r = Role { name: "box".into(), checkout: "branch".into(), container: true, ..Role::default() };
        let clone = worktree::ensure(&tm, &r).unwrap();
        // a valid branch name the brain won't read HEAD for, and work not committed yet
        sh(Path::new(&clone), &["checkout", "-q", "-b", "fix@2"]);
        std::fs::write(format!("{clone}/wip.txt"), "unsaved").unwrap();
        let branch = format!("assieme/{}/box", w.team);
        let tip = sh(&w.project, &["rev-parse", &branch]);
        let said = w.review.archive(&w.team, "box", [&project, &branch, &clone], &tip, false);
        assert_eq!(said.as_deref(), Some("Its copy has uncommitted changes, so it was left in place."));
        assert!(Path::new(&clone).join("wip.txt").is_file());
    }

    /// A saved container team with one role `box`, and its clone; `box` has a commit the project doesn't know.
    fn container_world(team: &str) -> (World, String, String, String) {
        let w = world(team, false);
        let project = w.project.to_string_lossy().into_owned();
        let toml = format!(
            "name = {team:?}\nproject = {project:?}\n[[role]]\nname = \"box\"\nagent = \"claude\"\ncontainer = true\n"
        );
        std::fs::write(w.review.teams.join(team).join("team.toml"), toml).unwrap();
        std::fs::write(w.review.teams.join(team).join("box.md"), "Work.\n").unwrap();
        let tm = Team { name: team.into(), project, ..Team::default() };
        let r = Role { name: "box".into(), checkout: "branch".into(), container: true, ..Role::default() };
        let clone = worktree::ensure(&tm, &r).unwrap();
        let branch = format!("assieme/{team}/box");
        let tip = sh(&w.project, &["rev-parse", &branch]);
        sh(Path::new(&clone), &["config", "user.name", "t"]);
        sh(Path::new(&clone), &["config", "user.email", "t@t"]);
        commit(Path::new(&clone), "late.txt", "late\n");
        (w, clone, branch, tip)
    }

    #[test]
    fn archive_fetches_a_clone_commit_made_after_the_last_sync() {
        let _env = testkit::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let (w, clone, branch, tip) = container_world("arch-late");
        let project = w.project.to_string_lossy().into_owned();
        let head = sh(Path::new(&clone), &["rev-parse", "HEAD"]);
        let said = w.review.archive(&w.team, "box", [&project, &branch, &clone], &tip, false);
        assert!(said.as_deref().is_some_and(|s| s.contains("committed after you looked")), "{said:?}");
        let kept = sh(&w.project, &["for-each-ref", "--format=%(refname) %(objectname)", "refs/assieme/archive/"]);
        let prefix = format!("refs/assieme/archive/{}/box/", w.team);
        assert!(kept.lines().any(|l| l.starts_with(&prefix) && l.contains("-late ") && l.ends_with(&head)), "{kept}");
        assert!(!Path::new(&clone).exists());
    }

    #[test]
    fn archive_keeps_a_clone_whose_commits_cannot_be_fetched() {
        let _env = testkit::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let (w, clone, branch, tip) = container_world("arch-skip");
        let project = w.project.to_string_lossy().into_owned();
        sh(&w.project, &["branch", "-m", &branch, "elsewhere"]); // sync skips a role whose branch is gone
        let said = w.review.archive(&w.team, "box", [&project, &branch, &clone], &tip, false);
        assert_eq!(said.as_deref(), Some("Its copy has commits Assieme couldn't bring back, so it was left in place."));
        assert!(Path::new(&clone).is_dir());
    }

    #[test]
    fn a_container_copys_archive_script_does_not_run() {
        let w = world("arch-sc", false);
        let project = w.project.to_string_lossy().into_owned();
        let tm = Team { name: w.team.clone(), project: project.clone(), ..Team::default() };
        let r = Role { name: "box".into(), checkout: "branch".into(), container: true, ..Role::default() };
        let clone = worktree::ensure(&tm, &r).unwrap();
        let marker = w.project.join("RAN");
        let line = format!("touch {}", marker.display());
        let state = w._tmp.0.join("state");
        let _env = super::testkit::ENV.lock().unwrap_or_else(|e| e.into_inner());
        // SAFETY: every test that sets the variable holds testkit::ENV; the rest only read it
        unsafe { std::env::set_var("XDG_STATE_HOME", &state) };
        scripts::allow(&w.team, "archive", &line).unwrap();
        assert!(scripts::allowed(&w.team, "archive", &line), "the yes was not kept");
        let toml = format!("project = {:?}\n[scripts]\narchive = {line:?}\n", project);
        std::fs::write(w.review.teams.join(&w.team).join("team.toml"), toml).unwrap();
        w.review.archive_script(&project, &w.team, "box", &clone);
        assert!(!marker.exists());
    }

    #[test]
    fn plain_python_tests_get_pytest_and_a_folder_without_tests_gets_none() {
        let d = std::env::temp_dir().join(format!("plain-pytest-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("tests")).unwrap();
        std::fs::write(d.join("calc.py"), "").unwrap();
        assert_eq!(test_command(&d), None);
        std::fs::write(d.join("tests/test_calc.py"), "").unwrap();
        assert_eq!(test_command(&d).unwrap().join(" "), "python3 -m pytest -q");
        std::fs::remove_file(d.join("tests/test_calc.py")).unwrap();
        std::fs::write(d.join("test_calc.py"), "").unwrap();
        assert_eq!(test_command(&d).unwrap().join(" "), "python3 -m pytest -q");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_missing_copy_has_no_status() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(status(&d.path().join("gone").to_string_lossy()), None);
        sh(d.path(), &["init", "-q"]);
        assert_eq!(status(&d.path().to_string_lossy()), Some(false));
        std::fs::write(d.path().join("a"), "x").unwrap();
        assert_eq!(status(&d.path().to_string_lossy()), Some(true));
        assert!(dirty(&d.path().to_string_lossy()));
    }

    #[test]
    fn the_test_command_nearest_the_changed_files_runs() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path();
        let write = |f: &str, text: &str| {
            std::fs::create_dir_all(p.join(f).parent().unwrap()).unwrap();
            std::fs::write(p.join(f), text).unwrap();
        };
        write("runtime/Cargo.toml", "[workspace]\n");
        write("runtime/crates/brain/replay/labelling.py", "");
        write("runtime/crates/brain/replay/test_labelling.py", "");
        write("runtime/crates/brain/src/a.rs", "");
        write("tools/justfile", "set shell := [\"sh\"]\ncheck: lint\n\techo ok\n");
        write("tools/x.sh", "");
        let near = |files: &[&str]| {
            let (runs, blocked) = nearest_test(p, &files.iter().map(|f| f.to_string()).collect::<Vec<_>>());
            let runs: Vec<(String, String)> =
                runs.into_iter().map(|(dir, cmd)| (dir.to_string_lossy().into_owned(), cmd.join(" "))).collect();
            (runs, blocked.iter().map(|b| b.to_string_lossy().into_owned()).collect::<Vec<_>>())
        };
        let run = |dir: &str, cmd: &str| (dir.to_string(), cmd.to_string());
        let pytest = run("runtime/crates/brain/replay", "python3 -m pytest -q");
        assert_eq!(near(&["runtime/crates/brain/replay/labelling.py"]), (vec![pytest.clone()], vec![]));
        let both = near(&["runtime/crates/brain/replay/labelling.py", "runtime/crates/brain/src/a.rs"]);
        assert_eq!(both, (vec![run("runtime", "cargo test"), pytest], vec![]), "each file's own command runs");
        assert_eq!(near(&["tools/x.sh"]), (vec![run("tools", "just check")], vec![]));
        assert_eq!(near(&["README.md", "../elsewhere/a.rs"]), (vec![], vec![]));
        write("justfile", "test := \"x\"\n");
        assert_eq!(near(&["README.md"]), (vec![], vec![]), "an assignment is not a recipe");
        write("justfile", "[unix]\ntest *args:\n\tcargo test\ncheck: test\n");
        assert_eq!(near(&["README.md"]), (vec![run("", "just test")], vec![]));
    }

    #[test]
    fn the_projects_own_test_recipe_runs_with_build_limits() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path();
        let write = |f: &str, text: &str| {
            std::fs::create_dir_all(p.join(f).parent().unwrap()).unwrap();
            std::fs::write(p.join(f), text).unwrap();
        };
        write("runtime/Cargo.toml", "[workspace]\nmembers = [\"crates/*\"]\n");
        write("runtime/justfile", "[unix]\ntest: (_test \"\")\n\n_test packages:\n\tcargo nextest run\n");
        write("runtime/.config/nextest.toml", "[profile.light]\ntest-threads = 4\n");
        write("runtime/crates/brain/Cargo.toml", "[package]\nname = \"brain\"\n");
        let (runs, _) = nearest_test(p, &["runtime/crates/brain/src/a.rs".to_string()]);
        assert_eq!(runs, [(PathBuf::from("runtime"), vec!["just".to_string(), "test".to_string()])]);
        assert_eq!(test_command(&p.join("runtime")), Some(vec!["just".to_string(), "test".to_string()]));
        assert_eq!(run_limits(&p.join("runtime")), [("CARGO_BUILD_JOBS", "4"), ("NEXTEST_PROFILE", "light")]);
        assert_eq!(run_limits(&p.join("runtime/crates/brain")), [("CARGO_BUILD_JOBS", "4")]);
        // a Tauri crate checked out without its built frontend didn't run, it didn't fail
        let tauri = "error: proc macro panicked\n  = help: message: The `frontendDist` configuration is set to \
                     `\"../dist\"` but this path doesn't exist\nerror: could not compile `app`";
        let r = test_result(&["cargo".into(), "test".into()], 101, tauri);
        assert_eq!((r["state"].as_str(), r["text"].as_str()), (Some("none"), Some("Couldn't run the tests")));
    }

    #[test]
    fn each_changed_package_is_tested_or_named() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path();
        let write = |f: &str, text: &str| {
            std::fs::create_dir_all(p.join(f).parent().unwrap()).unwrap();
            std::fs::write(p.join(f), text).unwrap();
        };
        write("Cargo.toml", "[package]\nname = \"top\"\n");
        write("app/package.json", r#"{"scripts": {"test": "vitest run"}}"#);
        std::fs::create_dir_all(p.join("app/node_modules")).unwrap();
        write("app/src-tauri/Cargo.toml", "[package]\nname = \"app\"\n");
        write("web/package.json", r#"{"scripts": {"test": "vitest run"}}"#);
        let files = |f: &[&str]| f.iter().map(|f| f.to_string()).collect::<Vec<_>>();
        let (runs, blocked) = nearest_test(p, &files(&["app/src/x.tsx", "app/src-tauri/src/lib.rs"]));
        let dirs: Vec<&Path> = runs.iter().map(|(d, _)| d.as_path()).collect();
        assert_eq!(dirs, [Path::new("app"), Path::new("app/src-tauri")]);
        assert!(blocked.is_empty());
        // web's tests can't run without node_modules: the top folder's cargo test doesn't stand in for them
        let (runs, blocked) = nearest_test(p, &files(&["web/src/y.ts"]));
        assert!(runs.is_empty());
        assert_eq!(blocked, [PathBuf::from("web")]);
        let ok = |text: &str| check("ok", text, "");
        let both = combine(
            vec![(PathBuf::from("app"), ok("Tests pass, 3 of 3")), ("app/src-tauri".into(), ok("Tests pass"))],
            &[],
        );
        assert_eq!(both["text"], "Tests pass in app, app/src-tauri");
        let failed = combine(
            vec![
                (PathBuf::from("app"), ok("Tests pass")),
                ("app/src-tauri".into(), check("bad", "Tests fail, 1 of 4", "")),
            ],
            &[],
        );
        assert_eq!(
            (failed["state"].as_str(), failed["text"].as_str()),
            (Some("bad"), Some("app/src-tauri: Tests fail, 1 of 4"))
        );
        let partly = combine(vec![(PathBuf::new(), ok("Tests pass"))], &[PathBuf::from("web")]);
        assert_eq!((partly["state"].as_str(), partly["text"].as_str()), (Some("none"), Some("Couldn't run the tests")));
        assert!(partly["detail"].as_str().unwrap().starts_with("Tests pass in the top folder. web has a package.json"));
        assert_eq!(combine(vec![(PathBuf::new(), ok("Tests pass"))], &[])["text"], "Tests pass");
    }

    fn sh(dir: &Path, args: &[&str]) -> String {
        let o = Command::new("git").arg("-C").arg(dir).args(args).output().unwrap();
        assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8_lossy(&o.stdout).trim().to_string()
    }

    fn commit(dir: &Path, file: &str, text: &str) {
        std::fs::write(dir.join(file), text).unwrap();
        sh(dir, &["add", file]);
        sh(dir, &["commit", "-q", "-m", file]);
    }

    /// A project with a team `team` whose agent `dev` has a worktree and a branch, and a core with `dev` live or not.
    struct World {
        _tmp: Temp,
        core: FakeCore,
        review: Review,
        project: PathBuf,
        dev: PathBuf,
        team: String,
    }

    fn world(team: &str, live: bool) -> World {
        world_as(team, if live { Some("idle") } else { None })
    }

    /// `state`: the agent's terminal is live and in that state, or there is none.
    fn world_as(team: &str, state: Option<&str>) -> World {
        world_with(team, state, true)
    }

    /// A world whose core has no `terminal.list` answer (it replies "no method"): the core "does not answer".
    fn world_core_down(team: &str) -> World {
        world_with(team, None, false)
    }

    fn world_with(team: &str, state: Option<&str>, lists: bool) -> World {
        let tmp = Temp::new();
        let (project, teams, sock) = (tmp.git_repo("proj"), tmp.0.join("teams"), tmp.0.join("core.sock"));
        std::fs::create_dir_all(teams.join(team)).unwrap();
        std::fs::write(teams.join(team).join("team.toml"), format!("project = {:?}\n", project.display())).unwrap();
        let dev = project.join(".assieme/worktrees/dev");
        sh(&project, &["worktree", "add", "-q", "-b", &format!("assieme/{team}/dev"), dev.to_str().unwrap()]);
        let labels = json!({TEAM: team, ROLE: "dev"});
        let rows = match state {
            Some(s) => json!([{"address": "t1", "labels": labels, "state": "live", "status": {"state": s}}]),
            None => json!([]),
        };
        let mut answers = std::collections::HashMap::from([("terminal.kill", json!(null))]);
        if lists {
            answers.insert("terminal.list", json!({"terminals": rows}));
        }
        let core = FakeCore::start(&sock, answers);
        sh(&project, &["config", "user.name", "t"]);
        sh(&project, &["config", "user.email", "t@t"]);
        let mut review = Review::new(Runtime::new("t", Some(sock)), teams);
        review.log = Some(tmp.0.join("actions.jsonl"));
        review.team_tests = tmp.0.join("team-tests.json");
        World { _tmp: tmp, core, review, project, dev, team: team.into() }
    }

    impl World {
        fn tip(&self) -> String {
            sh(&self.project, &["rev-parse", &format!("refs/heads/assieme/{}/dev", self.team)])
        }
        fn main(&self) -> String {
            sh(&self.project, &["rev-parse", "refs/heads/main"])
        }
        fn merge(&self) -> Result<Value, ReviewError> {
            let key = (self.project.display().to_string(), self.tip());
            lock(&self.review.state).tests.entry(key).or_insert_with(|| json!({"state": "good"}));
            self.review.merged(&self.team, "dev", &self.tip(), false)
        }
        fn branch_exists(&self) -> bool {
            has_branch(self.project.to_str().unwrap(), &format!("assieme/{}/dev", self.team))
        }
    }

    /// The app asks every 3 seconds: while no ref moves, one git call answers; a new commit or a merged branch shows.
    #[test]
    fn waiting_reuses_its_answer_until_a_ref_moves() {
        let w = world("t1", false);
        let calls = || GIT_CALLS.with(|c| c.replace(0));
        commit(&w.dev, "a.txt", "a\n");
        let first = w.review.waiting();
        assert_eq!((first.len(), &first[0]["ahead"]), (1, &json!(1)));
        assert_eq!(
            (&first[0]["files"], &first[0]["tests"]),
            (&json!(["a.txt"]), &Value::Null),
            "files for the merge order"
        );
        calls();
        assert_eq!(w.review.waiting(), first);
        assert_eq!(calls(), 1);
        commit(&w.dev, "b.txt", "b\n");
        assert_eq!(w.review.waiting()[0]["ahead"], 2);
        sh(&w.project, &["merge", "-q", "--ff-only", &format!("assieme/{}/dev", w.team)]);
        assert_eq!(w.review.waiting(), Vec::<Value>::new());
    }

    /// No test command in the project: the Review asks once per team, and the chosen command then runs (§15).
    #[test]
    fn a_teams_chosen_test_command_runs_in_place_of_none() {
        let w = world("t1", false);
        commit(&w.dev, "a.txt", "a\n");
        let (project, dev, tip) = (w.project.display().to_string(), w.dev.display().to_string(), w.tip());
        let none = w.review.tests_check("t1", &project, &dev, &tip, &["a.txt".into()], false, true);
        assert_eq!((&none["state"], &none["ask"]), (&json!("none"), &json!(true)));
        assert!(w.review.set_test_command("t1", "npm test | tail").is_err(), "a pipe needs a shell");
        w.review.set_test_command("t1", "true").unwrap();
        assert_eq!(w.review.test_command("t1").unwrap()["set"]["argv"], json!(["true"]));
        let first = w.review.tests_check("t1", &project, &dev, &tip, &["a.txt".into()], false, true);
        assert_eq!(first["state"], "running", "the stored could-not-run result went with the new command");
        let at = std::time::Instant::now();
        while w.review.stored_tests(&project, &tip).is_some_and(|t| t["state"] == "running") {
            assert!(at.elapsed() < Duration::from_secs(30), "the run never ended");
            std::thread::sleep(Duration::from_millis(20));
        }
        let done = w.review.stored_tests(&project, &tip).unwrap();
        assert_eq!((&done["state"], &done["command"]), (&json!("ok"), &json!("true")));
        let refused = w.review.run_agent_tests("t1", "dev", "", &["rm".into(), "-rf".into(), "x".into()]);
        assert!(refused.is_err(), "Run the tests now runs only a test command");
    }

    /// A merge that cannot go through is refused with a sentence, and leaves main, the branch and the folder as they were.
    #[test]
    fn refuses_what_would_hurt() {
        // (name, how the world is made unsafe, what the refusal says)
        type Setup = fn(&World);
        let cases: [(&str, Setup, &str); 5] = [
            (
                "conflict",
                |w| {
                    commit(&w.dev, "README", "dev\n");
                    commit(&w.project, "README", "main\n");
                },
                "conflicts with main in README",
            ),
            (
                "dirty",
                |w| {
                    commit(&w.dev, "a", "a\n");
                    std::fs::write(w.dev.join("loose"), "x").unwrap();
                },
                "uncommitted changes",
            ),
            (
                "local",
                |w| {
                    commit(&w.dev, "README", "dev\n");
                    std::fs::write(w.project.join("README"), "mine\n").unwrap();
                },
                "uncommitted changes in the same files",
            ),
            ("nothing", |_| {}, "nothing new to merge"),
            (
                "busy",
                |w| {
                    commit(&w.dev, "a", "a\n");
                    std::fs::write(w.project.join(".git/MERGE_HEAD"), w.main()).unwrap();
                },
                "in the middle of a merge",
            ),
        ];
        for (name, unsafe_, says) in cases {
            let w = world(&format!("refuse-{name}"), false);
            unsafe_(&w);
            let (main, tip) = (w.main(), w.tip());
            let e = w.merge().unwrap_err();
            assert!(e.message.contains(says), "{name}: {}", e.message);
            let head = sh(&w.project, &["rev-parse", "HEAD"]);
            assert_eq!((w.main(), w.tip(), head), (main.clone(), tip, main), "{name}: main moved");
            assert!(w.branch_exists() && w.dev.is_dir(), "{name}: the agent's copy went");
            let marker = w.project.join(".git/MERGE_HEAD");
            assert_eq!(marker.exists(), name == "busy", "{name}: a half-done merge was left");
        }
    }

    /// Set them aside and merge: the person's own changes go to the stash and the merge goes through; the views
    /// show the conflicts, another agent's overlap and the copy's unsaved changes.
    #[test]
    fn sets_local_changes_aside_and_shows_the_three_views() {
        let w = world("aside", false);
        commit(&w.dev, "README", "dev\n");
        std::fs::write(w.project.join("README"), "mine\n").unwrap();
        let p = w.project.to_str().unwrap();
        std::fs::write(w.project.join(".git/MERGE_HEAD"), w.main()).unwrap();
        let e = set_aside(p, "main", "dev", || w.merge()).unwrap_err();
        assert!(e.message.contains("middle of a merge"), "{}", e.message);
        assert_eq!(std::fs::read_to_string(w.project.join("README")).unwrap(), "mine\n", "nothing was set aside");
        std::fs::remove_file(w.project.join(".git/MERGE_HEAD")).unwrap();
        let out = set_aside(p, "main", "dev", || w.merge()).unwrap();
        assert!(out["stash"].as_str().unwrap().contains("dev"));
        assert_eq!(std::fs::read_to_string(w.project.join("README")).unwrap(), "dev\n");
        assert_eq!(sh(&w.project, &["stash", "list"]).lines().count(), 1);

        let w = world("views", false);
        commit(&w.dev, "README", "dev\n");
        commit(&w.project, "README", "main\n");
        std::fs::write(w.dev.join("loose"), "x\n").unwrap();
        commit(&w.dev, "a", "a\n");
        sh(&w.dev, &["mv", "a", "ça.txt"]);
        let c = w.review.conflict_view("views", "dev").unwrap();
        assert_eq!(c["files"], json!(["README"]));
        assert!(c["diff"].as_str().unwrap().contains("<<<<<<<"), "{c}");
        let u = w.review.unsaved_view("views", "dev").unwrap();
        assert_eq!(u["files"], json!(["ça.txt", "loose"]), "a rename's old path is not a file");
        assert!(w.review.compare_view("views", "dev", "nobody").is_err());
    }

    /// A git that hangs (a slow hook, a prompt) is stopped, so the merge lock is let go.
    #[test]
    fn a_hanging_git_does_not_hold_the_merge_lock() {
        use std::os::unix::fs::PermissionsExt;
        let w = world("hang", false);
        std::fs::write(w.project.join(".git/info/exclude"), ".assieme/\n").unwrap(); // as worktree::ensure does
        commit(&w.dev, "a", "a\n");
        let hooks = tempfile::tempdir().unwrap();
        let hook = hooks.path().join("pre-merge-commit");
        std::fs::write(&hook, "#!/bin/sh\nsleep 30 & sleep 30\n").unwrap();
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        sh(&w.project, &["config", "core.hooksPath", &hooks.path().to_string_lossy()]);
        let main = w.main();
        GIT_LIMIT.with(|l| l.set(Some(Duration::from_secs(2))));
        let start = std::time::Instant::now();
        let e = w.merge().unwrap_err();
        GIT_LIMIT.with(|l| l.set(None));
        assert!(start.elapsed() < Duration::from_secs(10), "{:?} {}", start.elapsed(), e.message);
        assert!(w.review.get(&w.team, "dev", false, false).is_ok());
        assert_eq!(w.main(), main, "the killed merge moved the base branch");
        assert!(!w.project.join(".git/MERGE_HEAD").exists(), "a killed merge left MERGE_HEAD");
        assert_eq!(sh(&w.project, &["status", "--porcelain"]), "", "a killed merge left files staged");
    }

    /// A merge stopped in a slow `post-merge` hook was already made: it counts as merged, with its Undo.
    #[test]
    fn a_merge_killed_in_post_merge_still_counts_as_merged() {
        use std::os::unix::fs::PermissionsExt;
        let w = world("post", false);
        std::fs::write(w.project.join(".git/info/exclude"), ".assieme/\n").unwrap(); // as worktree::ensure does
        commit(&w.dev, "a", "a\n");
        let hooks = tempfile::tempdir().unwrap();
        let hook = hooks.path().join("post-merge");
        std::fs::write(&hook, "#!/bin/sh\nsleep 30 & sleep 30\n").unwrap();
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        sh(&w.project, &["config", "core.hooksPath", &hooks.path().to_string_lossy()]);
        let main = w.main();
        GIT_LIMIT.with(|l| l.set(Some(Duration::from_secs(2))));
        let done = w.merge();
        GIT_LIMIT.with(|l| l.set(None));
        let done = done.unwrap();
        assert_ne!(w.main(), main, "the base branch did not move");
        let uid = done["undo"].as_str().unwrap();
        assert!(lock(&w.review.state).undos.contains_key(uid), "no Undo record");
        let logged = std::fs::read_to_string(w.review.log.as_ref().unwrap()).unwrap();
        assert!(logged.lines().any(|l| l.contains(uid) && l.contains("\"restore\"")), "the row carries `restore`");
        assert!(!w.project.join(".git/MERGE_HEAD").exists(), "the stopped merge left MERGE_HEAD");
        assert_eq!(sh(&w.project, &["status", "--porcelain"]), "", "the stopped merge left changes");
    }

    /// A commit added after the person looked is never merged unseen.
    #[test]
    fn refuses_a_tip_it_was_not_shown() {
        let w = world("stale", false);
        commit(&w.dev, "a", "a\n");
        let seen = w.tip();
        commit(&w.dev, "b", "b\n");
        let e = w.review.merged(&w.team, "dev", &seen, false).unwrap_err();
        assert!(e.message.contains("added commits since you looked"));
        assert_eq!(sh(&w.project, &["rev-list", "--count", "main"]), "1");
    }

    /// Merge, then undo: main is back where it was, and the agent's branch and folder with its work.
    #[test]
    fn merges_and_undoes_with_main_checked_out_or_not() {
        for detached in [false, true] {
            let w = world(&format!("undo-{detached}"), true);
            commit(&w.dev, "a.txt", "a\n");
            let (before, tip) = (w.main(), w.tip());
            if detached {
                sh(&w.project, &["checkout", "-q", "--detach"]); // main is checked out nowhere
            }
            let done = w.merge().unwrap();
            assert_eq!(done["problem"], Value::Null, "{done}");
            assert_eq!(
                sh(&w.project, &["rev-list", "--parents", "-n1", "main"]).split(' ').count(),
                3,
                "a merge commit"
            );
            assert_eq!(sh(&w.project, &["show", "main:a.txt"]), "a");
            assert!(!w.branch_exists() && !w.dev.exists(), "archived");
            assert_eq!(w.core.calls("terminal.kill"), [json!({"terminal": "t1"})], "its agent was stopped");
            let uid = done["undo"].as_str().unwrap();
            let logged = std::fs::read_to_string(w.review.log.as_ref().unwrap()).unwrap();
            assert!(logged.lines().any(|l| l.contains(uid) && l.contains("\"restore\"")), "the row carries `restore`");
            // a brain restart: the record survives only in the logged row, which undo reads back
            lock(&w.review.state).undos.clear();
            sh(&w.project, &["update-ref", "refs/remotes/origin/main", &before]); // pushed before, not since

            let (out, team) = w.review.undone(uid).unwrap();
            assert_eq!((out["role"].as_str(), team.as_str()), (Some("dev"), w.team.as_str()));
            assert_eq!((w.main(), w.tip()), (before, tip));
            assert!(w.dev.join("a.txt").is_file(), "its copy is back with its work");
            assert!(w.review.undone(uid).is_err(), "an undo is used once");
        }
    }

    /// An undo that would take someone else's work with it, rewrite what was pushed, or run into a restarted agent,
    /// is refused.
    #[test]
    fn refuses_to_undo_over_later_changes() {
        let (w, again, pushed) = (world("moved", false), world("restarted", false), world("pushed", false));
        for (w, make_later, says) in [
            (&w, (|w: &World| commit(&w.project, "later", "x\n")) as fn(&World), "moved on"),
            (&again, |w| drop(sh(&w.project, &["branch", &format!("assieme/{}/dev", w.team)])), "started again"),
            (&pushed, |w| drop(sh(&w.project, &["update-ref", "refs/remotes/origin/main", "main"])), "reached origin"),
        ] {
            commit(&w.dev, "a", "a\n");
            let uid = w.merge().unwrap()["undo"].as_str().unwrap().to_string();
            make_later(w);
            let after = w.main();
            let e = w.review.undone(&uid).unwrap_err();
            assert!(e.message.contains(says), "{}", e.message);
            assert_eq!(w.main(), after, "main was left alone");
        }
    }

    /// Failed or running tests and a working agent hold a merge back, unless the person merges anyway.
    #[test]
    fn waits_for_tests_and_the_agent_unless_forced() {
        for (name, state, tests, says) in [
            ("bad", None, Some("bad"), "tests have not passed"),
            ("running", None, Some("running"), "tests have not passed"),
            ("working", Some("working"), None, "still working"),
        ] {
            let w = world_as(&format!("hold-{name}"), state);
            commit(&w.dev, "a", "a\n");
            if let Some(t) = tests {
                lock(&w.review.state).tests.insert((w.project.display().to_string(), w.tip()), json!({"state": t}));
            }
            let main = w.main();
            let e = w.merge().unwrap_err();
            assert!(e.message.contains(says), "{name}: {}", e.message);
            assert_eq!(w.main(), main, "{name}: main moved");
            w.review.merged(&w.team, "dev", &w.tip(), true).unwrap();
            assert_ne!(w.main(), main, "{name}: merge anyway");
        }
    }

    /// The merge takes the commit the person saw, whichever way main is merged into.
    #[test]
    fn merge_takes_the_seen_commit_not_a_later_one() {
        for checked_out in [true, false] {
            let w = world(&format!("seen-{checked_out}"), true);
            commit(&w.dev, "a", "a\n");
            let seen = w.tip();
            commit(&w.dev, "b", "b\n");
            if !checked_out {
                sh(&w.project, &["checkout", "-q", "--detach"]);
            }
            let branch = format!("assieme/{}/dev", w.team);
            w.review.do_merge(w.project.to_str().unwrap(), "main", &branch, &seen, "dev").unwrap();
            let parents = sh(&w.project, &["rev-parse", "main^1", "main^2"]);
            assert_eq!(parents.lines().nth(1), Some(seen.as_str()), "checked_out={checked_out}");
            assert_ne!(seen, w.tip());
        }
    }

    fn unrun_world(name: &str) -> World {
        let w = world(name, true);
        commit(&w.dev, "a", "a\n");
        w
    }

    #[test]
    fn merge_refuses_when_tests_never_ran() {
        let w = unrun_world("untested");
        let main = w.main();
        let e = w.review.merged(&w.team, "dev", &w.tip(), false).unwrap_err();
        assert_eq!(e.message, "The tests have not run on this commit yet. Open Review to run them, then merge.");
        assert_eq!(w.main(), main);
    }

    #[test]
    fn container_work_merges_after_review_opens() {
        let _env = testkit::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let (w, _clone, _branch, _tip) = container_world("ct-merge");
        w.review.get(&w.team, "box", false, true).unwrap();
        let tip = w.review.worktree(&w.team, "box").map(|(p, _, b, _)| tip(&p, &b)).unwrap();
        let out = w.review.merged(&w.team, "box", &tip, false).unwrap();
        assert_eq!(out["tests"], "none", "{out}");
    }

    #[test]
    fn merge_with_force_skips_missing_tests() {
        let w = unrun_world("forced-untested");
        let out = w.review.merged(&w.team, "dev", &w.tip(), true).unwrap();
        assert_eq!(out["tests"], Value::Null);
    }

    #[test]
    fn merge_allows_tests_none() {
        let w = unrun_world("tests-none");
        lock(&w.review.state).tests.insert((w.project.display().to_string(), w.tip()), json!({"state": "none"}));
        assert_eq!(w.merge().unwrap()["tests"], "none");
    }

    /// Discarding keeps the work under refs/assieme before it removes anything, even from a dirty folder.
    #[test]
    fn discard_keeps_the_tip_and_stops_the_preview() {
        let w = world("discard", true);
        commit(&w.dev, "a", "a\n");
        std::fs::write(w.dev.join("loose"), "x").unwrap();
        let (tip, main) = (w.tip(), w.main());
        let stopped = Arc::new(Mutex::new(vec![]));
        let seen = stopped.clone();
        w.review.set_on_archive(Box::new(move |t, r| {
            seen.lock().unwrap().push(format!("{t}/{r}"));
            json!({"stopped": true})
        }));
        let out = w.review.discarded(&w.team, "dev", &tip).unwrap();
        assert_eq!(out["problem"], Value::Null, "{out}");
        assert_eq!(*stopped.lock().unwrap(), ["discard/dev"]);
        assert!(!w.branch_exists() && !w.dev.exists());
        assert_eq!(w.main(), main);
        let kept = sh(&w.project, &["for-each-ref", "--format=%(objectname)", "refs/assieme/archive/discard/dev/"]);
        assert_eq!(kept, tip, "the work is still in git");
        assert_eq!(w.core.calls("terminal.kill").len(), 1);
        let logged = std::fs::read_to_string(w.review.log.as_ref().unwrap()).unwrap();
        assert!(logged.contains(&format!("\"tip\":\"{tip}\"")), "the discard row names the tip: {logged}");
    }

    /// A commit the agent makes after the person looked (between the tip check and the stop) is kept too.
    #[test]
    fn a_commit_made_after_the_check_is_kept() {
        let w = world("late", true);
        commit(&w.dev, "a", "a\n");
        let tip = w.tip();
        let dev = w.dev.clone();
        w.review.set_on_archive(Box::new(move |_, _| {
            commit(&dev, "b", "b\n");
            json!({})
        }));
        let out = w.review.discarded(&w.team, "dev", &tip).unwrap();
        assert!(out["problem"].as_str().is_some_and(|p| p.contains("committed after you looked")), "{out}");
        let kept = sh(&w.project, &["for-each-ref", "--format=%(objectname)", "refs/assieme/archive/late/dev/"]);
        assert_eq!(kept.lines().count(), 2, "the looked-at tip and the late commit: {kept}");
        assert!(kept.lines().any(|k| k == tip), "{kept}");
    }

    /// A core that does not answer is not "the agent is not running": merge (forced or not) and discard refuse.
    #[test]
    fn refuses_when_core_does_not_answer() {
        let unknown = UNKNOWN.replace("{role}", "dev");
        for force in [false, true] {
            let w = world_core_down(&format!("down-{force}"));
            commit(&w.dev, "a.txt", "a\n");
            let (main, tip) = (w.main(), w.tip());
            let e = w.review.merged(&w.team, "dev", &tip, force).unwrap_err();
            assert_eq!(e.message, unknown, "force={force}");
            assert_eq!(w.main(), main);
            assert!(w.dev.exists() && w.branch_exists());
        }
        let w = world_core_down("down-discard");
        commit(&w.dev, "a.txt", "a\n");
        let tip = w.tip();
        assert_eq!(w.review.discarded(&w.team, "dev", &tip).unwrap_err().message, unknown);
        assert!(w.dev.exists() && w.branch_exists());
    }

    /// The detail view still carries a readable agent (not running) when the core does not answer.
    #[test]
    fn detail_shows_agent_not_running_when_core_does_not_answer() {
        let w = world_core_down("down-get");
        commit(&w.dev, "a.txt", "a\n");
        let got = w.review.get(&w.team, "dev", false, false).unwrap();
        assert_eq!(got["agent"], json!({"live": false, "working": false, "address": null}));
    }

    fn with_makefile(w: &World) {
        std::fs::write(w.dev.join("Makefile"), "test:\n\ttrue\n").unwrap();
        commit(&w.dev, "a.txt", "a\n");
    }

    #[test]
    fn card_does_not_start_tests() {
        let w = world("no-start", false);
        with_makefile(&w);
        let tests = w.review.card(&w.team, "dev").unwrap()["tests"].clone();
        assert_eq!(
            (tests["state"].as_str(), tests["text"].as_str()),
            (Some("none"), Some("Not tested yet")),
            "{tests}"
        );
        assert!(w.review.state.lock().unwrap().tests.is_empty());
        let got = w.review.get(&w.team, "dev", false, false).unwrap();
        assert_eq!(got["checks"][0]["text"], "Not tested yet");
    }

    #[test]
    fn get_with_run_tests_starts_them() {
        let w = world("do-start", false);
        with_makefile(&w);
        let got = w.review.get(&w.team, "dev", false, true).unwrap();
        assert_eq!(got["checks"][0]["state"], "running");
    }

    #[test]
    fn a_test_run_that_panics_ends_as_bad() {
        let w = world("panics", false);
        with_makefile(&w);
        let (project, path) = (w.project.to_string_lossy().into_owned(), w.dev.to_string_lossy().into_owned());
        let tip = sh(&w.dev, &["rev-parse", "HEAD"]);
        let key = (project.clone(), tip.clone());
        w.review.state.lock().unwrap().tests.insert(key.clone(), check("running", "Running the tests…", ""));
        run_guarded(&w.review.state, &project, &tip, || panic!("boom"));
        let got = w.review.state.lock().unwrap().tests[&key].clone();
        assert_eq!(got["state"], "bad");
        assert_eq!(got["text"], "Couldn't finish the tests");
        assert_eq!(got["detail"], "The test run stopped unexpectedly. Run the tests again.");
        assert_eq!(w.review.tests_check("t", &project, &path, &tip, &[], true, true)["state"], "running");
    }

    #[test]
    fn preview_refuses_a_container_copy() {
        let World { _tmp, review, project, dev, team, .. } = world("prev-clone", false);
        let dev = dev.to_string_lossy().into_owned();
        sh(&project, &["worktree", "remove", "--force", &dev]);
        sh(&project, &["clone", "-q", ".", &dev]);
        let previews = crate::preview::Previews::new(Arc::new(review));
        let e = previews.start(&team, "dev", None, false, None).unwrap_err();
        assert_eq!(e.0, "dev works in a container, so its preview can't run on this Mac.");
    }
}
