//! New team in the app: the starting teams, checks, saving a team folder, starting it in the background, and
//! Help me choose. The app sends the form; this module turns it into an ordinary team folder for `preset::load`.
use crate::launch::d2;

use crate::prelude::*;
use crate::quiet::expanduser;
use crate::util::lock;
use crate::{launch, musicians, preset, scripts, team, worktree};
use regex::Regex;
use serde_json::json;

mod bring_back;
mod draft;
mod save;
mod start;
mod waiting;
#[cfg(test)]
use draft::*;
pub use draft::{edit_draft, improve_brief, rule_draft, suggest};
use save::*;
pub(crate) use save::{Changed, changed, set_changed};
pub use save::{clear_resume, clear_worktree, forget_role, rewrite_role, save, team_folder};
#[cfg(test)]
use start::*;
pub use start::{Starter, failed as start_failed, one_lead};
pub use waiting::{met as wait_met, waiting, waits_for};

pub const BUILTIN: &[&str] = &["one-agent", "builder-reviewer", "full"];

pub const CLAUDE_MODELS: &[(&str, &str)] =
    &[("fable", "Fable"), ("opus", "Opus"), ("sonnet", "Sonnet"), ("haiku", "Haiku")];

/// Kind -> (its brief file, its checkout).
pub const KINDS: &[(&str, (&str, &str))] = &[
    ("planner", ("planner.md", "read-only")),
    ("builder", ("builder.md", "branch")),
    ("reviewer", ("reviewer.md", "read-only")),
    ("tester", ("tester.md", "branch")),
];

/// Kind -> what it does, in words.
pub const KIND_JOBS: &[(&str, &str)] = &[
    ("planner", "reads the project, splits the task and hands out pieces; never edits"),
    ("builder", "makes one change at a time with tests, on its own branch"),
    ("reviewer", "reads every diff and gives a verdict; never edits"),
    ("tester", "writes tests and runs the full suite, on its own branch"),
];

/// The built-in teams and briefs, compiled into the binary.
const EMBEDDED: &[(&str, &str)] = &[
    ("briefs/builder.md", include_str!("../../assets/presets/briefs/builder.md")),
    ("briefs/critic.md", include_str!("../../assets/presets/briefs/critic.md")),
    ("briefs/planner.md", include_str!("../../assets/presets/briefs/planner.md")),
    ("briefs/reviewer.md", include_str!("../../assets/presets/briefs/reviewer.md")),
    ("briefs/steward.md", include_str!("../../assets/presets/briefs/steward.md")),
    ("briefs/tester.md", include_str!("../../assets/presets/briefs/tester.md")),
    ("builder-reviewer/team.toml", include_str!("../../assets/presets/builder-reviewer/team.toml")),
    ("full/team.toml", include_str!("../../assets/presets/full/team.toml")),
    ("one-agent/team.toml", include_str!("../../assets/presets/one-agent/team.toml")),
];

/// A tool id's pattern.
pub const TOOL_ID: &str = r"^(server|plugin|skill|extension):[^\x00-\x1f\x7f]{1,200}$";

/// A role's keys in team.toml, besides its brief (a file of its own).
const ROLE_KEYS: [&str; 24] = [
    "name",
    "agent",
    "job",
    "checkout",
    "parent",
    "model",
    "effort",
    "group",
    "kind",
    "level",
    "worktree",
    "branch",
    "resume",
    "musician",
    "container",
    "share_signin",
    "secrets",
    "tools_new",
    "tools_off",
    "tools_known",
    "private_files",
    "owns",
    "rules",
    "lines",
];

pub(crate) const NEEDS_SAVE: &str =
    "This folder has no saved version yet. Agents work from a saved version of your project, so it needs one.";

const TOO_LARGE: &str = "This folder is very large. Choose the folder for just this project.";
const SUGGEST_S: f64 = 170.0;
const MAX_ROLES: usize = 8;

/// A New team problem, tied to the form field it is about.
#[derive(Debug, Clone, PartialEq)]
pub struct NewTeamError {
    pub field: String,
    pub message: String,
    pub detail: String,
}

impl NewTeamError {
    fn new(field: &str, message: impl Into<String>) -> NewTeamError {
        NewTeamError { field: field.into(), message: message.into(), detail: String::new() }
    }
}

impl From<NewTeamError> for BrainError {
    fn from(e: NewTeamError) -> BrainError {
        BrainError { message: e.message, detail: Some(e.detail).filter(|d| !d.is_empty()) }
    }
}

/// Anything a start meets is shown next to the form's start button.
impl From<BrainError> for NewTeamError {
    fn from(e: BrainError) -> NewTeamError {
        NewTeamError { field: "start".into(), message: e.message, detail: e.detail.unwrap_or_default() }
    }
}

impl From<preset::PresetError> for NewTeamError {
    fn from(e: preset::PresetError) -> NewTeamError {
        BrainError::from(e).into()
    }
}

impl From<worktree::WorktreeError> for NewTeamError {
    fn from(e: worktree::WorktreeError) -> NewTeamError {
        BrainError::from(e).into()
    }
}

/// The built-in team presets, as a folder: written out of the binary (see `presets_dir`), so `preset::load` reads
/// them like any saved team.
pub static PRESETS_DIR: LazyLock<PathBuf> = LazyLock::new(|| crate::quiet::state_dir().join("presets"));

/// `PRESETS_DIR` with every built-in file in it: what is missing or has changed is written again.
fn presets_dir() -> PathBuf {
    for (rel, text) in EMBEDDED {
        let path = PRESETS_DIR.join(rel);
        if std::fs::read_to_string(&path).ok().as_deref() != Some(text) {
            let _ = std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")));
            let _ = std::fs::write(&path, text);
        }
    }
    PRESETS_DIR.clone()
}

pub fn teams_dir() -> PathBuf {
    crate::quiet::state_dir().join("teams")
}

pub fn kind_brief(kind: &str) -> String {
    let file = KINDS.iter().find(|(k, _)| *k == kind).map_or("builder.md", |(_, (f, _))| *f);
    EMBEDDED.iter().find(|(r, _)| *r == format!("briefs/{file}")).map_or_else(String::new, |(_, t)| t.to_string())
}

/// Whether `kind` is one of New team's roles (builder, reviewer, …).
pub fn kind_known(kind: &str) -> bool {
    kind_checkout(kind).is_some()
}

fn kind_checkout(kind: &str) -> Option<&'static str> {
    KINDS.iter().find(|(k, _)| *k == kind).map(|(_, (_, c))| *c)
}

fn kind_job(kind: &str) -> &'static str {
    KIND_JOBS.iter().find(|(k, _)| *k == kind).map_or("", |(_, j)| *j)
}

/// A role as the form holds it: the keys only brought-over or chosen roles have are left out when empty.
pub fn role_dict(r: &Role) -> Value {
    let mut m = json!({"name": r.name, "agent": r.agent, "job": r.job, "checkout": r.checkout, "parent": r.parent,
        "brief": r.brief, "model": r.model, "effort": r.effort, "group": r.group, "kind": r.kind, "owns": r.owns,
        "level": r.level, "rules": r.rules, "container": r.container, "share_signin": r.share_signin});
    if r.secrets {
        m["secrets"] = json!(true);
    }
    for (k, v) in [("worktree", &r.worktree), ("branch", &r.branch), ("resume", &r.resume), ("musician", &r.musician)] {
        if let Some(v) = v.as_ref().filter(|v| !v.is_empty()) {
            m[k] = json!(v);
        }
    }
    for (k, v) in [("tools_off", &r.tools_off), ("tools_known", &r.tools_known), ("private_files", &r.private_files)] {
        if !v.is_empty() {
            m[k] = json!(v);
        }
    }
    if !r.tools_new {
        m["tools_new"] = json!(false);
    }
    let lines = r.lines.saved();
    if !lines.is_null() {
        m["lines"] = lines;
    }
    m
}

/// A form's roles as `preset::Role`s, with the wrong ones left out: `validate` is what says why.
fn roles_of(roles: &[Value]) -> Vec<Role> {
    let known = |r: &Value| {
        let set = r.as_object()?.iter().filter(|(_, v)| !v.is_null()).map(|(k, v)| (k.clone(), v.clone()));
        serde_json::from_value(Value::Object(set.collect())).ok()
    };
    roles.iter().filter_map(known).collect()
}

/// `rules.lines`: what Assieme writes for each agent of a form (`roles`, `practices`, `project`), or of the saved
/// `team`, whose agent `role` would have the settings in `change`.
pub fn lines(p: &Value, teams: &Path) -> Result<Value, BrainError> {
    let none = Map::new();
    let chosen = p["practices"].as_object().unwrap_or(&none);
    let Some(team) = str_of(p, "team") else {
        let roles = roles_of(p["roles"].as_array().map_or(&[], Vec::as_slice));
        return Ok(preset::lines_of(roles, chosen, "", str_of(p, "project").unwrap_or("")));
    };
    let tm = preset::load(&team_folder(teams, team)?, false)?;
    let mut roles: Vec<Value> = tm.roles.iter().map(role_dict).collect();
    for r in roles.iter_mut().filter(|r| r["name"] == p["role"]).filter_map(Value::as_object_mut) {
        r.extend(p["change"].as_object().cloned().unwrap_or_default());
    }
    Ok(preset::lines_of(roles_of(&roles), &tm.practices, &tm.name, &tm.project))
}

/// The role an agent's default lines are kept under; None for a custom one. As in the app (`guessKind`).
pub fn kind_of<'a>(kind: Option<&'a str>, name: &'a str) -> Option<&'a str> {
    let known = |k: &str| KINDS.iter().map(|(x, _)| *x).find(|x| *x == k);
    kind.map_or_else(|| KINDS.iter().map(|(k, _)| *k).find(|k| name.starts_with(k)), known)
}

/// Gives a new agent the person's own lines for its role, unless it comes with lines.
pub fn default_lines(role: &mut Value) {
    let kind = kind_of(str_of(role, "kind"), str_of(role, "name").unwrap_or(""));
    let lines = kind.map(|k| crate::settings::load(None)["lines"][k].clone()).filter(|l| !l.is_null());
    if let Some(lines) = lines.filter(|_| role["lines"].is_null()) {
        role["lines"] = lines;
    }
}

fn read_toml(path: &Path) -> Option<toml::Table> {
    toml::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

/// A saved team folder as New team's preset.
pub fn as_preset(folder: &Path, id: &str, label: Option<&str>) -> Result<Value, BrainError> {
    let tm = preset::load(folder, false)?;
    let data = read_toml(&folder.join("team.toml")).unwrap_or_default();
    let label = label.or_else(|| data.get("label")?.as_str()).unwrap_or(id);
    // load orders parents first; the form keeps the file's order
    let roles: Vec<Value> = data["role"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| tm.roles.iter().find(|x| Some(x.name.as_str()) == r["name"].as_str()))
        .map(role_dict)
        .collect();
    Ok(json!({"id": id, "label": label, "roles": roles}))
}

pub fn presets(teams: Option<&Path>) -> Value {
    let teams = teams.map_or_else(teams_dir, Path::to_path_buf);
    let builtin: Vec<Value> =
        BUILTIN.iter().filter_map(|id| as_preset(&presets_dir().join(id), id, None).ok()).collect();
    let mut saved: Vec<PathBuf> = std::fs::read_dir(&teams)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir() && !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')))
        .collect();
    saved.sort_by_key(|p| std::cmp::Reverse(std::fs::metadata(p).and_then(|m| m.modified()).ok()));
    // a half-written or hand-edited folder: try the next one
    // with its folder: New team offers it there only, since its briefs were written for that project (row 50)
    let last = saved.iter().find_map(|f| {
        let mut p = as_preset(f, &f.file_name()?.to_string_lossy(), Some("Same as last time")).ok()?;
        p["project"] = json!(read_toml(&f.join("team.toml"))?.get("project")?.as_str());
        p["task"] = crate::brief::load(p["id"].as_str()?)["goal"].clone();
        p["at"] = json!(saved_at(f)); // "checkout-service, yesterday"
        Some(p)
    });
    // the Project step's recent folders: newest first, each once
    let mut recent: Vec<String> = vec![];
    for f in &saved {
        let project = read_toml(&f.join("team.toml")).and_then(|d| d.get("project")?.as_str().map(String::from));
        // a project folder since deleted would be the default and push out projects whose teams still work
        // shortcut: a folder on a mounted disk is listed unchecked, since asking about a stale network mount can hang
        let exists = |p: &str| p.starts_with("/Volumes/") || p.starts_with("/Network/") || Path::new(p).is_dir();
        recent.extend(project.filter(|p| !p.is_empty() && !recent.contains(p) && exists(p)));
    }
    recent.truncate(8);
    let kinds: Map<String, Value> = KINDS
        .iter()
        .map(|(k, (_, c))| (k.to_string(), json!({"brief": kind_brief(k), "job": kind_job(k), "checkout": c})))
        .collect();
    json!({"presets": builtin, "practices": preset::practices(None), "last": last, "recent": recent, "models": model_options(),
           "practice_defaults": crate::settings::load(None)["practices"], "kinds": kinds, "permissions": d2::table()})
}

/// When the team in `folder` was last saved (started), ISO.
fn saved_at(folder: &Path) -> Option<String> {
    let t = std::fs::metadata(folder).and_then(|m| m.modified()).ok()?;
    Some(crate::quiet::stamp(jiff::Timestamp::try_from(t).ok()?))
}

/// `projects.list`: the folders teams used, newest first with when, then the git repositories in the home folder and
/// one level below it (`~/code/shop`), by name. shortcut: two levels deep only; go deeper if people keep code lower.
pub fn projects_list(teams: Option<&Path>, home: &Path) -> Value {
    let teams = teams.map_or_else(teams_dir, Path::to_path_buf);
    let mut used: Vec<(String, String)> = vec![];
    for f in std::fs::read_dir(&teams).into_iter().flatten().flatten().map(|e| e.path()) {
        let Some(project) = read_toml(&f.join("team.toml")).and_then(|d| d.get("project")?.as_str().map(String::from))
        else {
            continue;
        };
        let at = saved_at(&f).unwrap_or_default();
        match used.iter_mut().find(|(p, _)| *p == project) {
            Some(u) => u.1 = u.1.clone().max(at),
            None if Path::new(&project).is_dir() => used.push((project, at)),
            None => {}
        }
    }
    used.sort_by(|a, b| b.1.cmp(&a.1));
    let hidden = |p: &Path| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'));
    let dirs = |p: &Path| -> Vec<PathBuf> {
        let mut d: Vec<PathBuf> = std::fs::read_dir(p)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir() && !hidden(p) && !p.ends_with("Library"))
            .collect();
        d.sort();
        d
    };
    let mut repos = vec![];
    for d in dirs(home) {
        if d.join(".git").exists() {
            repos.push(d);
        } else {
            repos.extend(dirs(&d).into_iter().filter(|s| s.join(".git").exists()));
        }
    }
    let entry = |path: &str, at: Option<&str>| {
        let name = Path::new(path).file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
        json!({"path": path, "name": name, "git": Path::new(path).join(".git").exists(), "last_used": at})
    };
    let mut out: Vec<Value> =
        used.iter().map(|(p, at)| entry(p, Some(at.as_str()).filter(|a| !a.is_empty()))).collect();
    for r in repos.iter().map(|r| r.to_string_lossy().into_owned()) {
        if !used.iter().any(|(p, _)| *p == r) {
            out.push(entry(&r, None));
        }
    }
    json!({"projects": out})
}

/// The models and thinking efforts New team offers. Codex's come from the list Codex keeps on this Mac (an
/// internal file: if it's missing or changes shape, Codex agents get their default only).
pub fn model_options_at(cache: &Path) -> Value {
    let (claude, all) = (launch::efforts("claude"), launch::efforts("codex"));
    let model_re = Regex::new(launch::MODEL).expect("a fixed pattern");
    let read: Value = std::fs::read(cache).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let codex: Vec<Value> = read["models"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| model_re.is_match(m["slug"].as_str().unwrap_or("")) && m["visibility"] != "hide") // as in its own menu
        .map(|m| {
            let levels: Vec<&str> = m["supported_reasoning_levels"].as_array().into_iter().flatten().filter_map(|x| x["effort"].as_str()).collect();
            let efforts: Vec<&str> = all.iter().copied().filter(|e| levels.contains(e)).collect();
            json!({"id": m["slug"], "label": m["slug"], "about": m["description"].as_str().unwrap_or(""), "efforts": efforts})
        })
        .collect();
    let common: Vec<&&str> = all
        .iter()
        .filter(|e| {
            !codex.is_empty()
                && codex.iter().all(|m| m["efforts"].as_array().is_some_and(|a| a.iter().any(|x| x == **e)))
        })
        .collect();
    let models: Vec<Value> =
        CLAUDE_MODELS.iter().map(|(i, n)| json!({"id": i, "label": n, "efforts": claude})).collect();
    let none = json!({"models": [], "efforts": []}); // their own default only
    json!({"claude": {"models": models, "efforts": claude}, "codex": {"models": codex, "efforts": common},
           "gemini": none, "opencode": none, "cursor": none, "antigravity": none})
}

pub fn model_options() -> Value {
    let home = std::env::var_os("CODEX_HOME").filter(|v| !v.is_empty()).map(PathBuf::from);
    let home = home.unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".codex"));
    model_options_at(&home.join("models_cache.json"))
}

pub fn project_check(path: &str) -> Value {
    use crate::setup::{self, SetupError};
    if !setup::git_ready() {
        // a remote machine: nothing to click here
        let remote =
            !cfg!(target_os = "macos") || std::env::var_os("ASSIEME_ASM_SOCKET").is_some_and(|v| !v.is_empty());
        return if remote {
            json!({"ok": false, "reason": "This machine needs git. Install it there, then choose the folder again."})
        } else {
            json!({"ok": false, "reason": "This needs Apple's developer tools first.", "tools": true})
        };
    }
    let path = expanduser(path);
    if !Path::new(&path).is_dir() {
        return json!({"ok": false, "reason": "This folder doesn't exist."});
    }
    let too_large = json!({"ok": false, "reason": TOO_LARGE, "too_large": true});
    if setup::too_broad(&path) {
        return too_large; // before anything walks the folder
    }
    if worktree::check_repo(&path).is_err() {
        // no repository, or no commits: counts the files a first version would hold
        return match setup::folder_preview(&path) {
            Err(SetupError::TooLarge(_)) => too_large,
            _ => json!({"ok": false, "reason": NEEDS_SAVE, "setup": true}),
        };
    }
    match setup::folder_preview(&path) {
        Err(SetupError::TooLarge(_)) => too_large,
        // shown as the folder's problem; nothing is offered to save
        Err(SetupError::Unfinished(u)) => json!({"ok": false, "reason": u.0}),
        Err(SetupError::Failed(_)) => json!({"ok": true}),
        Ok(p) => {
            let mut out = json!({"ok": true});
            // every unsaved file, also one saved for an earlier team: each start includes them again
            if p["files"] != 0 {
                out["uncommitted"] = p["files"].clone();
            }
            let private = p["private"].as_array().map_or(0, Vec::len);
            if private > 0 {
                out["private"] = json!(private);
            }
            out
        }
    }
}

fn str_of<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

pub fn validate(roles: &[Value]) -> Result<(), NewTeamError> {
    if roles.is_empty() {
        return Err(NewTeamError::new("roles", "Add at least one agent."));
    }
    let names: Vec<&str> = roles.iter().map(|r| str_of(r, "name").unwrap_or("")).collect();
    let (name_re, branch_re, resume_re, tool_re) =
        (r"^[a-z0-9-]+$", r"^[A-Za-z0-9._/-]+$", r"^[A-Za-z0-9][A-Za-z0-9-]*$", TOOL_ID);
    let is = |re: &str, s: &str| Regex::new(re).is_ok_and(|r| r.is_match(s));
    for (i, r) in roles.iter().enumerate() {
        let get = |k: &str| str_of(r, k).filter(|s| !s.is_empty());
        let flag = |k: &str| matches!(r.get(k), None | Some(Value::Null | Value::Bool(_)));
        let list_ok = |k: &str| {
            r.get(k).is_none_or(|v| {
                v.is_null()
                    || v.as_array().is_some_and(|a| a.iter().all(|x| x.as_str().is_some_and(|s| is(tool_re, s))))
            })
        };
        let checkout = str_of(r, "checkout").unwrap_or("branch");
        let agent = str_of(r, "agent").unwrap_or("");
        let bad_tools = "That list of skills and servers can't be used.";
        let problem = if !is(name_re, names[i]) || names[..i].contains(&names[i]) {
            Some("Names use lower-case letters, digits and dashes, and must differ.".to_string())
        } else if !preset::AGENTS.contains(&agent) {
            Some("Choose which agent runs this.".into())
        } else if !flag("container") || !flag("share_signin") {
            Some("Choose where this agent works.".into())
        } else if !flag("secrets") {
            Some("Choose whether this agent may read the folders with passwords and keys.".into())
        } else if r["container"] == true && !crate::container::supports(agent) {
            let name = launch::name_of(agent);
            Some(format!("{name} can't run in a container. Turn off the container, or choose another coding agent."))
        } else if !["branch", "read-only"].contains(&checkout) {
            Some(format!("Unknown checkout '{checkout}'."))
        } else if get("worktree").is_some_and(|w| !w.starts_with('/')) {
            Some("Its folder needs a full path.".into())
        } else if get("branch").is_some_and(|b| !is(branch_re, b) || b.starts_with('-') || b.contains("..")) {
            Some(format!("'{}' isn't a branch name Assieme can use.", get("branch").unwrap_or("")))
        } else if get("resume").is_some_and(|s| !is(resume_re, s)) {
            Some("That conversation can't be picked up.".into()) // it goes on the agent's command line
        } else if !list_ok("tools_off") || !list_ok("tools_known") || !flag("tools_new") {
            Some(bad_tools.into())
        } else if r
            .get("musician")
            .is_some_and(|m| !m.is_null() && !m.as_str().is_some_and(|m| musicians::INSTRUMENTS.contains(&m)))
        {
            Some("That instrument isn't one Assieme draws.".into())
        } else if get("parent").is_some_and(|p| !names.contains(&p)) {
            Some(format!("Reports to '{}', which isn't in this team.", get("parent").unwrap_or("")))
        } else if r.get("lines").is_some_and(|l| preset::Lines::read(l).is_none()) {
            Some("Those lines of its instructions can't be used.".into())
        } else if str_of(r, "brief").is_none_or(|b| b.trim().is_empty()) {
            Some("Every agent needs instructions.".into())
        } else {
            let owns: Vec<String> =
                r["owns"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
            let rules: Vec<Value> = r["rules"].as_array().cloned().unwrap_or_default();
            launch::check_model_effort(agent, str_of(r, "model"), str_of(r, "effort"))
                .or_else(|| {
                    str_of(r, "kind").filter(|k| kind_checkout(k).is_none()).map(|k| format!("Unknown role '{k}'."))
                })
                .or_else(|| {
                    str_of(r, "level")
                        .filter(|l| !d2::levels().iter().any(|x| x == l))
                        .map(|l| format!("Unknown permission level '{l}'."))
                })
                .or_else(|| d2::check_owns(&owns))
                .or_else(|| d2::check_rules(&rules))
        };
        if let Some(p) = problem {
            return Err(NewTeamError::new(&format!("role:{i}"), p));
        }
    }
    Ok(())
}

pub fn team_name(project: &str, taken: &BTreeSet<String>) -> String {
    let base = Path::new(project.trim_end_matches('/'))
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let slug = Regex::new("[^a-z0-9]+").expect("a fixed pattern").replace_all(&base, "-");
    let slug = slug.trim_matches('-');
    let base = if slug.is_empty() { "team" } else { slug };
    let mut name = base.to_string();
    for n in 2.. {
        if !taken.contains(&name) {
            break;
        }
        name = format!("{base}-{n}");
    }
    name
}

/// The saved teams of other projects than `project`: a new team never takes the name, and so the folder, of one.
pub fn saved_elsewhere(teams: &Path, project: &str) -> BTreeSet<String> {
    let real = |p: &str| std::fs::canonicalize(p).unwrap_or_else(|_| p.into());
    let project = real(project);
    std::fs::read_dir(teams)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| load_saved(n, Some(teams), false).is_ok_and(|t| real(&t.project) != project))
        .collect()
}

/// A role as team.toml holds it: what is empty or default is left out.
fn role_table(r: &Value) -> toml::Value {
    let mut m = toml::Table::new();
    for k in ROLE_KEYS {
        let keep = match (&r[k], k) {
            (Value::Null, _) => false,
            (Value::String(s), _) => !s.is_empty() || k == "job",
            (Value::Array(a), _) => !a.is_empty(),
            (Value::Bool(b), "tools_new") => !b,
            (Value::Bool(b), _) => *b,
            (Value::Object(o), _) => !o.is_empty(),
            _ => false,
        };
        if keep && let Ok(v) = toml::Value::try_from(&r[k]) {
            m.insert(k.into(), v);
        }
    }
    m.entry("checkout").or_insert_with(|| "branch".into());
    toml::Value::Table(m)
}

/// Step 32: an agent that doesn't take newly installed tools remembers what was there, so a later one is told apart.
fn with_known(mut r: Value, project: &str) -> Value {
    if r["tools_new"] == false && r["tools_known"].as_array().is_none_or(Vec::is_empty) {
        let items = crate::agenttools::find(str_of(&r, "agent").unwrap_or(""), Some(project), false);
        r["tools_known"] = items["items"].as_array().into_iter().flatten().map(|i| i["id"].clone()).collect();
    }
    r
}

fn instruments(roles: &[Value]) -> Vec<String> {
    musicians::pick(&roles.iter().map(|r| (str_of(r, "kind"), str_of(r, "musician"))).collect::<Vec<_>>())
}

/// Review's rule for a team name: no `/`, no leading `.`, not empty.
pub fn valid_team_name(name: &str) -> bool {
    let mut c = name.chars();
    c.next().is_some_and(|f| f.is_ascii_alphanumeric()) && c.all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
}

fn load_saved(name: &str, teams: Option<&Path>, practices: bool) -> Result<Team, preset::PresetError> {
    let folder = team_folder(&teams.map_or_else(teams_dir, Path::to_path_buf), name)
        .map_err(|e| preset::PresetError(e.message))?;
    preset::load(&folder, practices)
}

/// {role: {job, group, parent, agent, kind, edits}}; {} for a team started from the command line.
pub fn roster(name: &str, teams: Option<&Path>) -> BTreeMap<String, Value> {
    // with the roles bigger-team presets add
    let roles = load_saved(name, teams, true).map(|t| t.roles).unwrap_or_default();
    let one = |r: Role| {
        let edits = !crate::permissions::read_only(&r);
        let of = json!({"job": r.job, "group": r.group, "parent": r.parent, "agent": r.agent, "kind": r.kind, "edits": edits});
        (r.name, of)
    };
    roles.into_iter().map(one).collect()
}

/// Step 31: each role's instrument and colours, for the app to draw. {} for a team with no saved folder.
pub fn band(name: &str, teams: Option<&Path>) -> Value {
    let Ok(tm) = load_saved(name, teams, true) else { return json!({}) };
    let kinds: Vec<Option<&str>> = tm.roles.iter().map(|r| r.kind.as_deref()).collect();
    let (assigned, rules) = (musicians::assign(&tm.roles), musicians::rules(&kinds));
    // chosen_for: why the rule picked it, only while the person hasn't picked another
    let one = |i: usize| {
        (
            tm.roles[i].name.clone(),
            json!({"musician": assigned[i], "palette": musicians::palette(&kinds, i), "chosen_for": (assigned[i] == rules[i].0).then_some(&rules[i].1)}),
        )
    };
    Value::Object((0..tm.roles.len()).map(one).collect())
}

/// Step 31: the instrument picked in Agent details, saved with the role. Only how it looks changes.
pub fn set_musician(name: &str, role: &str, musician: &str, teams: Option<&Path>) -> Result<Value, NewTeamError> {
    let field = |m: &str| NewTeamError::new("musician", m);
    if !musicians::INSTRUMENTS.contains(&musician) {
        return Err(field("That instrument isn't one Assieme draws."));
    }
    let tm = load_saved(name, teams, false)
        .map_err(|_| field("This team was started from the command line, so it has no saved instruments."))?;
    if !tm.roles.iter().any(|r| r.name == role) {
        return Err(field(&format!("{role} is not in this team.")));
    }
    rewrite_role(
        &team_folder(&teams.map_or_else(teams_dir, Path::to_path_buf), name)?,
        role,
        &change("musician", json!(musician)),
    )?;
    Ok(json!({"ok": true}))
}

fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

#[cfg(test)]
mod edit_tests;
