//! Step 32: the brain methods for one agent's skills, plugins and MCP servers.
use crate::live::Record;
use crate::prelude::*;
use crate::{launch, newteam, preset, team, tools, worktree};
use serde_json::json;

pub fn find(kind: &str, project: Option<&str>, own_copy: bool) -> Value {
    tools::find(kind, project, own_copy)
}

pub fn suggest(role_kind: &str, kind: &str, project: Option<&str>, own_copy: bool) -> Value {
    json!(tools::suggest(role_kind, find(kind, project, own_copy)["items"].as_array().map_or(&[], Vec::as_slice)))
}

/// The team's folder, the team as loaded (`practices`: as it runs, not as its file saves it) and the role.
fn role_of(
    teams: &Path,
    team_name: &str,
    role_name: &str,
    practices: bool,
) -> Result<(PathBuf, preset::Team, Role), BrainError> {
    let folder = newteam::team_folder(teams, team_name)?;
    let tm = preset::load(&folder, practices)?;
    let role = tm.roles.iter().find(|r| r.name == role_name).cloned();
    role.map(|r| (folder, tm, r)).ok_or_else(|| BrainError::new(format!("No agent named {role_name} in {team_name}.")))
}

/// What Agent details' picker needs: this agent's kind's items, its saved choice and its role's suggestion.
pub fn for_agent(teams: &Path, team_name: &str, role_name: &str) -> Result<Value, BrainError> {
    let (_, tm, r) = role_of(teams, team_name, role_name, true)?;
    let mut found = tools::find(&r.agent, Some(&tm.project), r.checkout == "branch" && r.worktree.is_none());
    let suggested =
        tools::suggest(r.kind.as_deref().unwrap_or(""), found["items"].as_array().map_or(&[], Vec::as_slice));
    found["value"] = json!({"tools_off": r.tools_off, "tools_new": r.tools_new});
    found["suggested"] = json!(suggested);
    found["role_kind"] = json!(r.kind);
    found["agent"] = json!(r.agent);
    Ok(found)
}

/// Save one agent's choice. It applies the next time the agent starts. Logged with an Undo.
pub fn set_tools(
    teams: &Path,
    team_name: &str,
    role_name: &str,
    tools_off: &[String],
    tools_new: bool,
) -> Result<Value, BrainError> {
    let (folder, tm, r) = role_of(teams, team_name, role_name, false)?;
    let change = json!({"tools_off": tools_off, "tools_new": tools_new});
    let roles: Vec<Value> = tm
        .roles
        .iter()
        .map(|x| {
            let mut d = newteam::role_dict(x);
            if x.name == role_name {
                d.as_object_mut().into_iter().for_each(|m| m.extend(change.as_object().cloned().unwrap_or_default()));
            }
            d
        })
        .collect();
    newteam::validate(&roles)?; // parents too
    // What was there before stays known, so an item uninstalled meanwhile comes back as it was, not as new.
    let known: BTreeSet<String> = if tools_new {
        BTreeSet::new()
    } else {
        let now = tools::find(&r.agent, Some(&tm.project), true);
        let ids = now["items"].as_array().into_iter().flatten().filter_map(|i| i["id"].as_str().map(String::from));
        r.tools_known.iter().cloned().chain(ids).collect()
    };
    let old = json!({"tools_off": r.tools_off, "tools_new": r.tools_new, "tools_known": r.tools_known});
    let new = json!({"tools_off": tools_off, "tools_new": tools_new, "tools_known": known});
    newteam::rewrite_role(&folder, role_name, new.as_object().unwrap_or(&Map::new()))?;
    let extra =
        json!({"title": format!("Changed the skills and servers of {role_name}"), "old": old, "folder": folder});
    Ok(crate::live::record(Record {
        action: "tools",
        agent: role_name,
        reason: "You changed its skills and servers. They apply when it next starts.",
        team: Some(team_name),
        extra: extra.as_object().cloned().unwrap_or_default(),
        ..Record::default()
    }))
}

/// Undo of a `tools` Activity row.
pub fn undo(e: &Value) -> Result<(), BrainError> {
    let folder = match e["folder"].as_str() {
        Some(f) => PathBuf::from(f),
        None => newteam::team_folder(&newteam::teams_dir(), e["team"].as_str().unwrap_or(""))?,
    };
    newteam::rewrite_role(&folder, e["agent"].as_str().unwrap_or(""), e["old"].as_object().unwrap_or(&Map::new()))
}

/// Stop the agent and start it again with its saved choice, picking up its conversation where the kind allows it
/// (Claude Code and Codex). The app asks the person first: anything it is doing right now stops.
pub fn restart(teams: &Path, rt: &Runtime, team_name: &str, role_name: &str) -> Result<Value, BrainError> {
    let (_, mut tm, _) = role_of(teams, team_name, role_name, true)?; // its brief keeps the team practices
    let labels = BTreeMap::from([(team::TEAM.to_string(), team_name.to_string())]);
    let rows = rt.list(&labels, true).unwrap_or_default(); // no core running: nothing of this team is
    let mine: Vec<&Value> = rows.iter().filter(|r| r["labels"][team::ROLE] == role_name).collect();
    // Only a role that got its brief has a conversation to pick up: Try again after a start that failed before then
    // starts it fresh, as `--continue` with nothing to continue ends the agent at once. One that runs in a conversation
    // Assieme chose has it already, also while a question keeps its first message back.
    let ran = mine
        .iter()
        .any(|r| r["labels"][team::BRIEFED] == "1" || (r["state"] == "live" && r["labels"][team::SESSION].is_string()));
    // the other kinds start fresh: they keep the checks and the wait line of a fresh start
    for x in tm.roles.iter_mut().filter(|x| x.name == role_name) {
        x.cont = ran && launch::resumes(&x.agent);
        x.keep_changes = x.cont; // it goes on with the changes it was making (bug 16)
    }
    // What can refuse the start is checked before it stops, so a refusal leaves the agent running.
    if let Some(role) = tm.roles.iter().find(|x| x.name == role_name) {
        if let Some(cli) = launch::missing_clis(std::slice::from_ref(role)).first() {
            return Err(BrainError::new(format!("not installed: {cli}. Install it, then restart {role_name}.")));
        }
        if let Some(p) =
            role.container.then(|| launch::d2::container_problem(&role.agent)).flatten().filter(|p| !p.is_empty())
        {
            return Err(BrainError::new(format!("{role_name} runs in a container. {p}")));
        }
        worktree::ensure(&tm, role)?;
    }
    for row in mine.iter().filter(|r| r["state"] == "live") {
        let _ = rt.kill(row["address"].as_str().unwrap_or(""));
    }
    let title = json!({"title": format!("Restarted {role_name}")});
    crate::live::record(Record {
        action: "restart",
        agent: role_name,
        reason: "You restarted it with its skills and servers.",
        team: Some(team_name),
        extra: title.as_object().cloned().unwrap_or_default(),
        ..Record::default()
    });
    let before = addresses(mine);
    let (rt, team_name, role_name) = (rt.clone(), team_name.to_string(), role_name.to_string());
    std::thread::spawn(move || {
        match team::start(&tm, None, &rt, &|_| true, Some(&role_name)) {
            Ok(started) => notes_follow(&rt, &team_name, &before, &started),
            // a failed start is a row in Activity, not a crash of the brain
            Err(err) => {
                let reason = format!("It didn't start again: {}", err.message);
                crate::live::record(Record {
                    action: "restart",
                    agent: &role_name,
                    reason: &reason,
                    failed: true,
                    team: Some(&team_name),
                    ..Record::default()
                });
            }
        }
    });
    Ok(json!({"ok": true, "detail": ""}))
}

pub(crate) fn addresses<'a>(rows: impl IntoIterator<Item = &'a Value>) -> Vec<String> {
    rows.into_iter().filter_map(|r| r["address"].as_str().map(String::from)).collect()
}

/// What was held for the agent in its terminals `before` goes to the one it started in.
pub(crate) fn notes_follow(rt: &Runtime, team_name: &str, before: &[String], started: &[team::Started]) {
    for s in started {
        let Some(new) = s.address.as_deref() else { continue };
        let created_ms = rt.get(new).ok().and_then(|i| i["created_ms"].as_u64());
        // one that was already running keeps its terminal, and its notes their times
        before
            .iter()
            .filter(|old| *old != new)
            .for_each(|old| crate::quiet::moved(team_name, &s.role, old, new, created_ms, None));
    }
}

/// The task an agent gets when it carries on another kind's work in its own copy.
const CARRY_ON: &str = "Carry on with the work in this copy. It was started by an agent of another kind that stopped \
                        before it finished, as its plan was close to its limit. Read `git status` and `git log` to see \
                        where it got to, then finish the task in your brief.";

/// §16 "Move remaining work to Claude Code": each running agent of kind `from` in the team carries on as Claude Code
/// in the same copy and branch. Its saved kind changes (model and effort cleared) and it starts fresh, as there is no
/// conversation of the new kind to pick up. Logged once per agent.
pub fn move_kind(teams: &Path, rt: &Runtime, team_name: &str, from: &str) -> Result<Value, BrainError> {
    let folder = newteam::team_folder(teams, team_name)?;
    let tm = preset::load(&folder, true)?;
    let rows = rt.list(&BTreeMap::from([(team::TEAM.to_string(), team_name.to_string())]), true).unwrap_or_default();
    let live: Vec<&Value> = rows.iter().filter(|r| r["state"] == "live").collect();
    let moving: Vec<&Role> = tm
        .roles
        .iter()
        .filter(|r| r.agent == from && live.iter().any(|x| x["labels"][team::ROLE] == r.name.as_str()))
        .collect();
    let Some(first) = moving.first() else {
        return Ok(
            json!({"ok": false, "detail": format!("No {} agent of {team_name} is running.", launch::name_of(from))}),
        );
    };
    let claude = Role { agent: "claude".into(), container: false, ..(*first).clone() };
    if let Some(cli) = launch::missing_clis(std::slice::from_ref(&claude)).first() {
        return Err(BrainError::new(format!("not installed: {cli}. Install it, then move the work.")));
    }
    // What can refuse the start is checked before any agent changes or stops, as in `restart`. The new agent goes on
    // with the changes the old one was making.
    for r in &moving {
        if let Some(p) =
            r.container.then(|| launch::d2::container_problem("claude")).flatten().filter(|p| !p.is_empty())
        {
            return Err(BrainError::new(format!("{} runs in a container. {p}", r.name)));
        }
        worktree::ensure(&tm, &Role { agent: "claude".into(), keep_changes: true, ..(*r).clone() })?;
    }
    let names: Vec<String> = moving.iter().map(|r| r.name.clone()).collect();
    let change = json!({"agent": "claude", "model": null, "effort": null});
    for name in &names {
        newteam::rewrite_role(&folder, name, change.as_object().expect("an object"))?;
    }
    let mut tm = preset::load(&folder, true)?;
    for r in tm.roles.iter_mut() {
        r.cont = false;
        r.keep_changes = names.contains(&r.name);
    }
    for name in &names {
        for row in live.iter().filter(|r| r["labels"][team::ROLE] == name.as_str()) {
            let _ = rt.kill(row["address"].as_str().unwrap_or(""));
        }
        let title = json!({"title": format!("Moved {name}'s remaining work to Claude Code")});
        crate::live::record(Record {
            action: "move_kind",
            agent: name,
            reason: &format!("You moved it off {} before its plan's limit.", launch::name_of(from)),
            team: Some(team_name),
            extra: title.as_object().cloned().unwrap_or_default(),
            ..Record::default()
        });
    }
    let before: Vec<Vec<String>> =
        names.iter().map(|name| addresses(rows.iter().filter(|r| r["labels"][team::ROLE] == name.as_str()))).collect();
    let (rt, team_name) = (rt.clone(), team_name.to_string());
    std::thread::spawn(move || {
        for (name, before) in names.iter().zip(&before) {
            match team::start(&tm, Some(CARRY_ON), &rt, &|_| true, Some(name)) {
                Ok(started) => notes_follow(&rt, &team_name, before, &started),
                Err(err) => {
                    let reason = format!("It didn't start as Claude Code: {}", err.message);
                    crate::live::record(Record {
                        action: "move_kind",
                        agent: name,
                        reason: &reason,
                        failed: true,
                        team: Some(&team_name),
                        ..Record::default()
                    });
                }
            }
        }
    });
    Ok(json!({"ok": true, "detail": ""}))
}
