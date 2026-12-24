//! Saving teams: the team folder, writing team.toml and the role files, and changing one role in place.
use super::*;
use serde::{Deserialize, Serialize};

/// The folder of team `name` in `teams`; a name that is a path never gets one.
pub fn team_folder(teams: &Path, name: &str) -> Result<PathBuf, BrainError> {
    if valid_team_name(name) {
        Ok(teams.join(name))
    } else {
        Err(BrainError::new(format!("{name} is not a team name.")))
    }
}

/// One write to a team folder at a time: a read-modify-write holds it across the read and the write.
pub(super) static TEAM_FILES: Mutex<()> = Mutex::new(());

/// Write the team folder `preset::load` reads. `scripts`: setup, run and archive lines brought over from another
/// tool (step 30).
pub fn save(
    project: &str,
    roles: &[Value],
    practices: &Map<String, Value>,
    name: &str,
    teams: &Path,
    scripts: Option<&BTreeMap<String, String>>,
) -> Result<PathBuf, BrainError> {
    let _one = lock(&TEAM_FILES);
    write_team(project, roles, practices, name, teams, scripts, &[])
}

/// `keep`: the files of the folder that stay in it.
pub(super) fn write_team(
    project: &str,
    roles: &[Value],
    practices: &Map<String, Value>,
    name: &str,
    teams: &Path,
    scripts: Option<&BTreeMap<String, String>>,
    keep: &[&str],
) -> Result<PathBuf, BrainError> {
    let scripts: BTreeMap<_, _> = scripts.into_iter().flatten().filter(|(_, v)| !v.is_empty()).collect();
    if let Some(k) = scripts.keys().find(|k| !preset::SCRIPTS.contains(&k.as_str())) {
        return Err(BrainError::new(format!("Unknown script {k}.")));
    }
    let picked = instruments(roles); // step 31: saved once
    let roles: Vec<Value> = roles
        .iter()
        .zip(picked)
        .map(|(r, m)| {
            let mut r = with_known(r.clone(), project);
            r["musician"] = json!(m);
            r
        })
        .collect();
    let folder = team_folder(teams, name)?;
    let io = |e: std::io::Error| BrainError::new(e.to_string());
    // a save that died between its two renames left the team only in `.old`: bring it back before anything removes it
    let old = folder.with_file_name(format!(".{name}.old"));
    if !folder.exists() && old.is_dir() {
        std::fs::rename(&old, &folder).map_err(io)?;
    }
    // a preset's own label is the person's: saving the team again keeps it
    let label = read_toml(&folder.join("team.toml")).and_then(|d| Some(d.get("label")?.as_str()?.to_string()));
    // written whole beside the team, then swapped in: a failed write leaves the old folder as it was. The leading dot
    // keeps `valid_team_name` from ever matching these, so no listing offers them as a team.
    let side = |ext: &str| folder.with_file_name(format!(".{name}.{ext}"));
    let (new, old) = (side("new"), side("old"));
    let _ = std::fs::remove_dir_all(&new);
    let _ = std::fs::remove_dir_all(&old);
    std::fs::create_dir_all(&new).map_err(io)?;
    let kept = || {
        let mut there = keep.iter().filter(|f| folder.join(f).is_file());
        there.try_for_each(|f| std::fs::copy(folder.join(f), new.join(f)).map(drop)).map_err(io)
    };
    let written = write_files(&new, project, &roles, practices, name, scripts, label).and_then(|()| kept());
    if let Err(e) = written.and_then(|()| swap(&folder, &new, &old).map_err(io)) {
        let _ = std::fs::remove_dir_all(&new);
        return Err(e);
    }
    Ok(folder)
}

/// `new` becomes `folder`; the old folder goes through `old`, and comes back if the second rename fails.
pub(super) fn swap(folder: &Path, new: &Path, old: &Path) -> std::io::Result<()> {
    let had = folder.is_dir();
    if had {
        std::fs::rename(folder, old)?;
    }
    if let Err(e) = std::fs::rename(new, folder) {
        if had {
            let _ = std::fs::rename(old, folder);
        }
        return Err(e);
    }
    let _ = std::fs::remove_dir_all(old);
    Ok(())
}

pub(super) fn write_files(
    folder: &Path,
    project: &str,
    roles: &[Value],
    practices: &Map<String, Value>,
    name: &str,
    scripts: BTreeMap<&String, &String>,
    label: Option<String>,
) -> Result<(), BrainError> {
    let io = |e: std::io::Error| BrainError::new(e.to_string());
    let on =
        |v: &Value| !matches!(v, Value::Null | Value::Bool(false)) && v.as_str() != Some("") && v.as_f64() != Some(0.0);
    let mut file = toml::Table::from_iter([
        ("name".to_string(), name.into()),
        ("project".to_string(), preset::absolute(Path::new(project)).to_string_lossy().as_ref().into()),
        ("role".to_string(), toml::Value::Array(roles.iter().map(role_table).collect())),
    ]);
    if let Some(l) = label {
        file.insert("label".into(), l.into());
    }
    if !practices.is_empty() {
        file.insert(
            "practices".into(),
            toml::Value::Table(practices.iter().map(|(k, v)| (k.clone(), on(v).into())).collect()),
        );
    }
    if !scripts.is_empty() {
        file.insert(
            "scripts".into(),
            toml::Value::Table(scripts.iter().map(|(k, v)| (k.to_string(), v.as_str().into())).collect()),
        );
    }
    for r in roles {
        let brief = str_of(r, "brief").unwrap_or("").trim_end_matches('\n');
        std::fs::write(folder.join(format!("{}.md", str_of(r, "name").unwrap_or(""))), format!("{brief}\n"))
            .map_err(io)?;
    }
    std::fs::write(folder.join("team.toml"), toml::to_string(&file).map_err(|e| BrainError::new(e.to_string()))?)
        .map_err(io)?;
    Ok(())
}

/// The saved team and its roles as the form holds them, in the file's order.
pub(super) fn saved(folder: &Path) -> Result<(Team, Vec<Value>), BrainError> {
    let tm = preset::load(folder, false)?;
    let order = read_toml(&folder.join("team.toml"))
        .map(|d| d["role"].as_array().cloned().unwrap_or_default())
        .unwrap_or_default();
    let roles = order
        .iter()
        .filter_map(|r| tm.roles.iter().find(|x| Some(x.name.as_str()) == r["name"].as_str()))
        .map(role_dict)
        .collect();
    Ok((tm, roles))
}

pub(super) fn resave(tm: &Team, roles: &[Value], folder: &Path) -> Result<(), BrainError> {
    let teams = folder.parent().unwrap_or(Path::new("."));
    let keep = [waiting::FILE, CHANGED]; // about agents, not about their roles
    write_team(&tm.project, roles, &tm.practices, &tm.name, teams, Some(&tm.scripts), &keep).map(|_| ())
}

const CHANGED: &str = "changed.json";

/// An agent that does not have its changed settings yet: saved with its team, so it gets them also after a restart of
/// the brain.
#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
#[serde(default)]
pub(crate) struct Changed {
    pub role: String,
    pub address: String,
    pub created_ms: u64,
    /// `agenttools::settings` as it was started with them, and the instructions it knows.
    pub was: Map<String, Value>,
    /// When Assieme ended its terminal to restart it (ms); 0: it did not.
    pub ending: i64,
    /// Why it couldn't restart, once Activity says so.
    pub said: String,
}

fn read_changed(folder: &Path) -> Vec<Changed> {
    serde_json::from_slice(&std::fs::read(folder.join(CHANGED)).unwrap_or_default()).unwrap_or_default()
}

pub(crate) fn changed(folder: &Path) -> Vec<Changed> {
    let _one = lock(&TEAM_FILES);
    read_changed(folder)
}

/// Puts `now` in the place of what is kept for this agent.
pub(crate) fn set_changed(folder: &Path, role: &str, now: Option<Changed>) -> Result<(), BrainError> {
    let _one = lock(&TEAM_FILES);
    let before = read_changed(folder);
    let mut all = before.clone();
    all.retain(|x| x.role != role);
    all.extend(now);
    if all == before || !folder.is_dir() {
        return Ok(());
    }
    let file = folder.join(CHANGED);
    let done = if all.is_empty() { std::fs::remove_file(&file) } else { crate::quiet::write_json(&file, &json!(all)) };
    done.map_err(|e| BrainError::new(e.to_string()))
}

/// The teams with an agent that does not have its changed settings yet.
pub(super) fn with_changes(teams: &Path) -> Vec<String> {
    let dirs = std::fs::read_dir(teams).into_iter().flatten().flatten();
    let named = dirs.filter(|d| d.path().join(CHANGED).is_file()).map(|d| d.file_name().to_string_lossy().into_owned());
    named.filter(|n| valid_team_name(n)).collect()
}

/// Take a role back out of a saved team, so it doesn't return at the next start and its name is free again.
pub fn forget_role(folder: &Path, name: &str) -> Result<(), BrainError> {
    let _one = lock(&TEAM_FILES);
    let (tm, mut roles) = saved(folder)?;
    let up = tm.roles.iter().find(|r| r.name == name).and_then(|g| g.parent.clone());
    roles.retain(|r| r["name"] != name);
    for r in &mut roles {
        // whoever reported to it now reports one level up, or the saved team would no longer load
        if r["parent"] == name {
            r["parent"] = json!(up);
        }
    }
    resave(&tm, &roles, folder)
}

/// Save the team again with one role's fields changed. `changes` holds the fields by their saved names.
pub fn rewrite_role(folder: &Path, name: &str, changes: &Map<String, Value>) -> Result<(), BrainError> {
    let _one = lock(&TEAM_FILES);
    let (tm, mut roles) = saved(folder)?;
    if let Some(m) = roles.iter_mut().find(|r| r["name"] == name).and_then(|r| r.as_object_mut()) {
        m.extend(changes.clone());
    }
    resave(&tm, &roles, folder)
}

pub(super) fn change(field: &str, value: Value) -> Map<String, Value> {
    Map::from_iter([(field.to_string(), value)])
}

/// After a brought-over agent's first start: later starts don't resume that conversation again.
pub fn clear_resume(folder: &Path, name: &str) -> Result<(), BrainError> {
    rewrite_role(folder, name, &change("resume", Value::Null))
}

/// After merging a brought-over agent: its next start makes an Assieme copy; the old folder stays where it is.
pub fn clear_worktree(folder: &Path, name: &str) -> Result<(), BrainError> {
    let mut gone = change("worktree", Value::Null);
    gone.insert("branch".into(), Value::Null);
    rewrite_role(folder, name, &gone)
}

/// What the start record says about brought-over agents whose folder has gone: they get a new copy.
pub(super) fn gone_notes(roles: &[Role]) -> Vec<String> {
    roles
        .iter()
        .filter_map(|r| {
            let (w, b) = (
                r.worktree.as_deref().filter(|w| !w.is_empty() && !Path::new(w).is_dir())?,
                r.branch.as_deref().filter(|b| !b.is_empty())?,
            );
            let base = Path::new(w.trim_end_matches('/')).file_name()?.to_string_lossy().into_owned();
            Some(format!("{base}'s folder isn't there any more. Its branch {b} is kept: start gives it a new copy."))
        })
        .collect()
}
