//! Step 32: the brain methods for one agent's skills, plugins and MCP servers.
use crate::live::Record;
use crate::newteam::Changed;
use crate::prelude::*;
use crate::util::{lock, text};
use crate::{comeback, launch, newteam, preset, quiet, team, tools, worktree};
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

/// The skills and servers that are not new to the agent, now of this `kind`; none when it gets new ones anyway.
fn known_tools(tm: &preset::Team, r: &Role, kind: &str, tools_new: bool) -> BTreeSet<String> {
    if tools_new {
        return BTreeSet::new();
    }
    let now = tools::find(kind, Some(&tm.project), true);
    let ids = now["items"].as_array().into_iter().flatten().filter_map(|i| i["id"].as_str().map(String::from));
    // What was there before stays known, so an item uninstalled meanwhile comes back as it was, not as new.
    let before = r.tools_known.iter().filter(|_| kind == r.agent).cloned();
    before.chain(ids).collect()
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
    let known = known_tools(&tm, &r, &r.agent, tools_new);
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

/// The settings an agent has from its start, as they are saved. Its instructions it can also be told.
const AT_START: [&str; 8] = ["agent", "level", "rules", "model", "effort", "tools_off", "tools_new", "secrets"];

/// Set while the agent has the team rules of Full control, which are others than those of every other level.
const FULL_RULES: &str = "full_rules";

/// What an agent is told about while it runs.
const TELLS: [&str; 3] = ["brief", "lines", FULL_RULES];

/// What a change of an agent's instructions tells it, before them.
const TOLD: &str = "Your instructions changed";

/// After `TOLD` when they follow from a change of another agent: a change of its own that is taken back leaves these.
const BY_TEAM: &str = " because the team changed";

/// After `TOLD` when Assieme's own rules are other than those the conversation started with.
const BY_RULES: &str = " because Assieme's rules changed";

/// One change of settings at a time, also against an agent that is about to restart with them.
pub(crate) static CHANGING: Mutex<()> = Mutex::new(());

/// One saved setting in the form two are compared in.
fn plain(key: &str, v: &Value) -> Value {
    match key {
        "brief" => json!(v.as_str().unwrap_or("").trim_end()),
        "tools_off" | "tools_known" => {
            json!(v.as_array().into_iter().flatten().filter_map(Value::as_str).collect::<BTreeSet<_>>())
        }
        "tools_new" => json!(*v != false),
        "secrets" => json!(*v == true),
        "rules" => json!(v.as_array().cloned().unwrap_or_default()),
        "lines" => preset::Lines::read(v).unwrap_or_default().saved(),
        _ if v == "" => Value::Null,
        _ => v.clone(),
    }
}

/// The agent's settings that a change waits for.
pub(crate) fn settings(r: &Role) -> Map<String, Value> {
    let saved = newteam::role_dict(r);
    let all = AT_START.iter().chain(&["brief", "container"]).map(|k| (k.to_string(), plain(k, &saved[*k])));
    // only when it has some, so what waited before lines could be changed still compares
    let lines = Some(r.lines.saved()).filter(|l| !l.is_null()).map(|l| ("lines".to_string(), l));
    all.chain(lines).chain(crate::permissions::full(r).then(|| (FULL_RULES.into(), json!(true)))).collect()
}

/// Whether an agent that `was` started with these must start again to have `now`, and whether in a new conversation.
pub(crate) fn restarts(was: &Map<String, Value>, now: &Map<String, Value>) -> (bool, bool) {
    let restart = AT_START.iter().any(|k| was.get(*k) != now.get(*k));
    let kind = now.get("agent").and_then(Value::as_str).unwrap_or("");
    (
        restart,
        restart
            && (was.get("agent") != now.get("agent")
                || !launch::resumes(kind, now.get("container") == Some(&json!(true)))),
    )
}

/// Whether the agent must be told its instructions: its next start says them when that is a new conversation.
fn must_tell(was: &Map<String, Value>, now: &Map<String, Value>) -> bool {
    TELLS.iter().any(|k| was.get(*k) != now.get(*k)) && !restarts(was, now).1
}

/// The new instructions the agent must be told, with the lines on how it works when these changed.
fn to_tell(folder: &Path, role: &str, was: &Map<String, Value>, now: &Map<String, Value>) -> Option<String> {
    if !must_tell(was, now) {
        return None;
    }
    if ["lines", FULL_RULES].iter().all(|k| was.get(*k) == now.get(*k)) {
        return now.get("brief").and_then(Value::as_str).map(String::from);
    }
    let brief = |t: preset::Team| t.roles.into_iter().find(|r| r.name == role).map(|r| r.brief);
    preset::load(folder, true).ok().and_then(brief)
}

/// As `to_tell`, for an agent that may not have read an earlier message with lines that follow from another agent's
/// change: it gets all its lines as they are now, and that message goes.
fn still_to_tell(
    folder: &Path,
    role: &str,
    address: &str,
    was: &Map<String, Value>,
    now: &Map<String, Value>,
) -> Option<String> {
    let unread = told(address).iter().any(by_others);
    if unread && !restarts(was, now).1 { instructions(folder).remove(role) } else { to_tell(folder, role, was, now) }
}

/// `was`, with the instructions of `now`.
fn with_instructions(mut was: Map<String, Value>, now: &Map<String, Value>) -> Map<String, Value> {
    for k in TELLS {
        match now.get(k) {
            Some(v) => was.insert(k.into(), v.clone()),
            None => was.remove(k),
        };
    }
    was
}

fn marked(n: &Value, why: &str) -> bool {
    text(n, "text").strip_prefix(TOLD).is_some_and(|t| t.starts_with(why))
}

/// A held message that its own settings don't account for.
fn by_others(n: &Value) -> bool {
    marked(n, BY_TEAM) || marked(n, BY_RULES)
}

/// The messages about its instructions held for the agent in this terminal.
fn told(address: &str) -> Vec<Value> {
    let ours = |n: &Value| n["to"] == address && n["from"] == "assieme" && text(n, "text").starts_with(TOLD);
    quiet::held().into_values().flatten().filter(ours).collect()
}

/// The agents that still have to read their changed instructions.
pub fn waiting() -> usize {
    let held = quiet::held();
    let ours = held.values().flatten().filter(|n| n["from"] == "assieme" && text(n, "text").starts_with(TOLD));
    ours.filter_map(|n| n["to"].as_str()).collect::<BTreeSet<_>>().len()
}

/// The default lines of `kind` went from `old` to `new`: its running agents follow, each at its next task. All or, on
/// an error, none.
pub fn follow_default(
    teams: &Path,
    rt: &Runtime,
    kind: &str,
    old: &preset::Lines,
    new: &preset::Lines,
) -> Result<(), BrainError> {
    // no core running means no agents to tell
    let rows = rt.list(&BTreeMap::new(), false).unwrap_or_default();
    let mut done: Vec<(&str, &str, Map<String, Value>)> = vec![];
    for r in rows.iter().filter(|r| r["state"] == "live") {
        let (team_name, role) = (text(&r["labels"], team::TEAM), text(&r["labels"], team::ROLE));
        let Ok((_, _, saved)) = role_of(teams, team_name, role, false) else { continue }; // not one of Assieme's teams
        if newteam::kind_of(saved.kind.as_deref(), &saved.name) != Some(kind) {
            continue;
        }
        let follow =
            |_: &preset::Team, x: &Role| Ok(Map::from_iter([("lines".to_string(), x.lines.follow(old, new).saved())]));
        match apply(teams, rt, team_name, role, follow) {
            Ok(Some(a)) => done.push((team_name, role, a.old)),
            Ok(None) => {}
            Err(e) => {
                for (t, r, was) in done {
                    let _ = apply(teams, rt, t, r, |_, _| Ok(was));
                }
                return Err(BrainError::new(format!(
                    "{role} couldn't be told, so the text stays as it was: {}",
                    e.message
                )));
            }
        }
    }
    Ok(())
}

/// Holds one message with these instructions for the agent, in the place of an earlier one it has not read.
fn tell(rt: &Runtime, address: &str, cwd: &str, brief: Option<&str>, why: &str) -> Result<(), BrainError> {
    let old = told(address);
    let kept = || [BY_TEAM, BY_RULES].into_iter().find(|w| old.iter().any(|n| marked(n, w))).unwrap_or("");
    let why = if why.is_empty() { kept() } else { why };
    let gone = if old.is_empty() { Ok(()) } else { quiet::forget_delivered(&old) };
    let held = |b: &str| {
        quiet::hold_for_all(&[(address, cwd, format!("{TOLD}{why}. From your next task, follow these:\n\n{b}"))], rt)
    };
    gone.and_then(|()| brief.map_or(Ok(()), held)).map_err(|e| BrainError::new(e.to_string()))
}

/// The instructions of each agent of a team, as a start would give them.
fn instructions(folder: &Path) -> BTreeMap<String, String> {
    let team = preset::load(folder, true).map(|t| t.roles).unwrap_or_default();
    // a first task is given once, by the start
    let but_task = |b: String| match (b.find(team::FIRST_TASK), b.find(preset::LINES_HEAD)) {
        (Some(from), Some(to)) if from < to => format!("{}{}", &b[..from], &b[to..]),
        _ => b,
    };
    team.into_iter().map(|r| (r.name, but_task(r.brief))).collect()
}

/// Saves a change of the team with `save`, then tells the running agents whose lines follow from it: whom they ask or
/// send their work to. `role` is the one that changed, which is told where that is done.
pub(crate) fn others_follow<T>(folder: &Path, rt: &Runtime, role: &str, save: impl FnOnce() -> T) -> T {
    let was = instructions(folder);
    let out = save();
    let now = instructions(folder);
    let mut new = now.iter().filter(|(n, b)| *n != role && was.get(*n).is_some_and(|w| w != *b)).peekable();
    if new.peek().is_none() {
        return out;
    }
    let team = preset::load(folder, false).map(|t| t.name).unwrap_or_default();
    let rows = rt.list(&BTreeMap::from([(team::TEAM.to_string(), team.clone())]), false).unwrap_or_default();
    for (name, brief) in new {
        // one that doesn't run reads it once its conversation is brought back
        let live = live_row(&rows, name).map(|r| (text(r, "address").to_string(), text(r, "cwd").to_string()));
        let place = live.or_else(|| comeback::known(&team, name).map(|(_, e)| (e.address, e.folder)));
        let Some((address, cwd)) = place else { continue };
        if let Err(e) = tell(rt, &address, &cwd, Some(brief), BY_TEAM) {
            eprintln!("brain: {name} wasn't told its new instructions ({})", e.message);
        }
    }
    out
}

/// What the agent in a live terminal has by now: it has read new instructions once no message with them is held.
fn has(x: &Changed, saved: &Map<String, Value>) -> Map<String, Value> {
    let read = must_tell(&x.was, saved) && told(&x.address).is_empty();
    if read { with_instructions(x.was.clone(), saved) } else { x.was.clone() }
}

fn is_at(x: &Changed, address: &str, created_ms: u64) -> bool {
    x.address == address && x.created_ms == created_ms
}

fn live_row<'a>(rows: &'a [Value], role: &str) -> Option<&'a Value> {
    rows.iter().find(|r| r["state"] == "live" && r["labels"][team::ROLE] == role)
}

/// What the person asks to change, by the saved names.
fn wanted(tm: &preset::Team, r: &Role, given: &Map<String, Value>) -> Result<Map<String, Value>, BrainError> {
    let mut out = Map::new();
    for (k, v) in given {
        let ok = match k.as_str() {
            "brief" | "agent" | "musician" => v.is_string(),
            "level" | "model" | "effort" => v.is_string() || v.is_null(),
            "rules" => v.is_array(),
            "lines" => preset::Lines::read(v).is_some(),
            "tools_off" => v.as_array().is_some_and(|a| a.iter().all(Value::is_string)),
            "tools_new" | "secrets" => v.is_boolean(),
            _ => false,
        };
        if !ok {
            return Err(BrainError::new(format!("The setting `{k}` can't be changed to this.")));
        }
        out.insert(k.clone(), plain(k, v));
    }
    let kind = out.get("agent").and_then(Value::as_str).unwrap_or(&r.agent).to_string();
    if kind != r.agent {
        // these are of the other coding agent
        for (k, v) in
            [("model", Value::Null), ("effort", Value::Null), ("tools_off", json!([])), ("resume", Value::Null)]
        {
            out.entry(k).or_insert(v);
        }
    }
    if r.secrets && out.get("level").is_some_and(|l| l != crate::permissions::FULL) {
        out.insert("secrets".into(), json!(false)); // a later Full control asks for these folders again
    }
    if kind != r.agent || out.contains_key("tools_off") || out.contains_key("tools_new") {
        let new = out.get("tools_new").map_or(r.tools_new, |v| *v == true);
        out.insert("tools_known".into(), json!(known_tools(tm, r, &kind, new)));
    }
    Ok(out)
}

/// What came of a change: the settings it replaced, when the agent has it, and whether in a new conversation.
struct Applied {
    old: Map<String, Value>,
    when: &'static str,
    new_conversation: bool,
}

/// Saves the changed settings. The agent goes on as it is: it gets them between two tasks. None: no setting differs.
fn apply(
    teams: &Path,
    rt: &Runtime,
    team_name: &str,
    role_name: &str,
    change: impl FnOnce(&preset::Team, &Role) -> Result<Map<String, Value>, BrainError>,
) -> Result<Option<Applied>, BrainError> {
    let _one = lock(&CHANGING);
    let (folder, tm, r) = role_of(teams, team_name, role_name, false)?;
    let (before, mut change) = (newteam::role_dict(&r), change(&tm, &r)?);
    change.retain(|k, v| plain(k, v) != plain(k, &before[k.as_str()]));
    if !["agent", "tools_off", "tools_new"].iter().any(|k| change.contains_key(*k)) {
        change.remove("tools_known"); // installed since: no change of the person's
    }
    if change.is_empty() {
        return Ok(None);
    }
    let old: Map<String, Value> = change.keys().map(|k| (k.clone(), plain(k, &before[k.as_str()]))).collect();
    let mut roles: Vec<Value> = tm.roles.iter().map(newteam::role_dict).collect();
    for m in roles.iter_mut().filter(|x| x["name"] == role_name).filter_map(Value::as_object_mut) {
        m.extend(change.clone());
    }
    newteam::validate(&roles)?;
    if let Some(kind) = change.get("agent").and_then(Value::as_str) {
        let new = Role { agent: kind.into(), ..r.clone() };
        if let Some(cli) = launch::missing_clis(std::slice::from_ref(&new)).first() {
            return Err(BrainError::new(format!("not installed: {cli}. Install it, then change {role_name}.")));
        }
    }
    if change.keys().all(|k| k == "musician") {
        newteam::rewrite_role(&folder, role_name, &change)?;
        return Ok(Some(Applied { old, when: "now", new_conversation: false }));
    }

    let labels = BTreeMap::from([(team::TEAM.to_string(), team_name.to_string())]);
    let rows = match rt.list(&labels, false) {
        Err(e) if !["not_running", "asm_missing"].contains(&e.kind.as_str()) => return Err(e.into()),
        got => got.unwrap_or_default(), // no core: no agent runs
    };
    let live = live_row(&rows, role_name);
    // where it runs, or ran last in a conversation it can go back to
    let place = match live {
        Some(r) => Some((text(r, "address").to_string(), r["created_ms"].as_u64().unwrap_or(0), text(r, "cwd").into())),
        None => comeback::known(team_name, role_name).map(|(_, e)| (e.address, e.created_ms, e.folder)),
    };
    let saved = settings(&r);
    // it ends by itself, and none of its agents is started again
    let scheduled = crate::schedule::load().iter().any(|s| s["team"] == team_name);
    let waits = newteam::changed(&folder).into_iter().find(|x| x.role == role_name);
    if waits.as_ref().is_some_and(|x| x.ending > 0) {
        return Err(BrainError::new(format!(
            "{role_name} is starting with its changed settings. Try again in a moment."
        )));
    }
    let waits = waits.filter(|x| place.as_ref().is_some_and(|(a, ms, _)| is_at(x, a, *ms)));
    let was = match &waits {
        Some(x) if live.is_some() => has(x, &saved),
        Some(x) => x.was.clone(),
        None => saved,
    };
    others_follow(&folder, rt, role_name, || newteam::rewrite_role(&folder, role_name, &change))?;
    let finish = || -> Result<(bool, &'static str), BrainError> {
        let saved = settings(&role_of(teams, team_name, role_name, false)?.2);
        let (restart, new) = restarts(&was, &saved);
        let waits = was != saved && !(scheduled && restart);
        let when = match live {
            Some(_) if waits => "next_task",
            Some(_) if was == saved => "now",
            _ => "next_start",
        };
        let Some((address, created_ms, cwd)) = &place else { return Ok((false, when)) };
        let brief = still_to_tell(&folder, role_name, address, &was, &saved);
        // one that doesn't run is told of its own change once it is back
        let brief = brief.filter(|_| live.is_some() || told(address).iter().any(by_others));
        tell(rt, address, cwd, brief.as_deref(), "")?;
        let x = Changed {
            role: role_name.into(),
            address: address.clone(),
            created_ms: *created_ms,
            was: was.clone(),
            ..Changed::default()
        };
        newteam::set_changed(&folder, role_name, waits.then_some(x))?;
        Ok((new, when))
    };
    let (new_conversation, when) = match finish() {
        Ok(got) => got,
        Err(e) => {
            others_follow(&folder, rt, role_name, || newteam::rewrite_role(&folder, role_name, &old))?;
            return Err(e);
        }
    };
    Ok(Some(Applied { old, when, new_conversation }))
}

/// Changes the settings of one agent, by their saved names. One that runs is never disturbed: it gets them between two
/// tasks (`Brain::give_settings`). Logged with an Undo.
pub fn set_role(
    teams: &Path,
    rt: &Runtime,
    team_name: &str,
    role_name: &str,
    change: &Map<String, Value>,
) -> Result<Value, BrainError> {
    let Some(a) = apply(teams, rt, team_name, role_name, |tm, r| wanted(tm, r, change))? else {
        return Ok(json!({"ok": true, "id": "", "when": "now", "new_conversation": false}));
    };
    let gets = match a.when {
        "next_task" => "You changed its settings. It gets them at its next task.",
        "next_start" => "You changed its settings. They apply when it next starts.",
        _ => "You changed its settings.",
    };
    let extra = json!({"title": format!("Changed the settings of {role_name}"), "old": a.old, "settings": true,
                       "folder": newteam::team_folder(teams, team_name)?});
    let row = crate::live::record(Record {
        action: "tools",
        agent: role_name,
        reason: gets,
        team: Some(team_name),
        extra: extra.as_object().cloned().unwrap_or_default(),
        ..Record::default()
    });
    Ok(json!({"ok": true, "id": row["id"], "when": a.when, "new_conversation": a.new_conversation}))
}

/// The settings `agent.detail` shows, and the change that waits for the agent in `row`, its live terminal.
pub(crate) fn shown(teams: &Path, team_name: &str, role_name: &str, row: Option<&Value>) -> Option<Map<String, Value>> {
    let (folder, tm, r) = role_of(teams, team_name, role_name, false).ok()?;
    let saved = settings(&r);
    let mine = |x: &Changed| {
        x.role == role_name && row.is_some_and(|r| is_at(x, text(r, "address"), r["created_ms"].as_u64().unwrap_or(0)))
    };
    let was = newteam::changed(&folder).into_iter().find(mine).map(|x| has(&x, &saved)).filter(|was| *was != saved);
    let pending = was.map(|was| {
        let (restart, new) = restarts(&was, &saved);
        json!({"restart": restart, "new_conversation": new})
    });
    let mut out: Map<String, Value> = saved
        .into_iter()
        .filter(|(k, _)| ["brief", "lines", "level", "rules", "model", "effort", "secrets"].contains(&k.as_str()))
        .collect();
    out.extend([
        ("project".to_string(), json!(tm.project)),
        // these two are only read: set_role doesn't change them
        ("checkout".to_string(), json!(r.checkout)),
        ("owns".to_string(), json!(r.owns)),
        ("pending".to_string(), json!(pending)),
    ]);
    Some(out)
}

/// How long the restart of an agent that a brain left half done is finished by the next one. Later, it stays stopped,
/// and the person can bring it back.
const FINISH_MS: i64 = 600_000;

/// The agents of the team that must restart to have their settings. `rows`: its live terminals. Forgets the changes
/// that every agent has by now.
pub(crate) fn to_restart(folder: &Path, team_name: &str, rows: &[Value], now_ms: i64) -> Vec<Changed> {
    let _one = lock(&CHANGING);
    let Ok(tm) = preset::load(folder, false) else { return vec![] };
    let mut out = vec![];
    for x in newteam::changed(folder) {
        let mut keep = tm.roles.iter().find(|r| r.name == x.role).map(|r| (x.clone(), settings(r)));
        if let Some(row) = live_row(rows, &x.role) {
            keep = keep.filter(|_| is_at(&x, text(row, "address"), row["created_ms"].as_u64().unwrap_or(0)));
            keep = keep.map(|(x, saved)| (Changed { was: has(&x, &saved), ending: 0, ..x }, saved));
            keep = keep.filter(|(x, saved)| x.was != *saved);
            out.extend(keep.iter().filter(|(x, saved)| restarts(&x.was, saved).0).map(|(x, _)| x.clone()));
        } else {
            let ran = comeback::known(team_name, &x.role).filter(|(_, e)| is_at(&x, &e.address, e.created_ms));
            keep = keep.filter(|_| ran.is_some());
            if x.ending > 0 && now_ms - x.ending < FINISH_MS && ran.is_some_and(|(_, e)| e.stopped()) {
                out.extend(keep.iter().map(|(x, _)| x.clone()));
            } else {
                keep = keep.map(|(x, saved)| (Changed { ending: 0, ..x }, saved));
            }
        }
        let _ = newteam::set_changed(folder, &x.role, keep.map(|(x, _)| x));
    }
    out
}

/// The agent runs at `address` since a moment, started with the settings `with`. What it still has to get waits on:
/// its instructions when its conversation goes on, which `had` the rules of that version (`before`: what it had there),
/// and any change made meanwhile.
pub(crate) fn started(
    folder: &Path,
    rt: &Runtime,
    role_name: &str,
    (address, created_ms, cwd): (&str, u64, &str),
    with: &Map<String, Value>,
    had: Option<u32>,
    before: Option<&Changed>,
) {
    let _one = lock(&CHANGING);
    let Ok(tm) = preset::load(folder, false) else { return };
    let Some(saved) = tm.roles.iter().find(|r| r.name == role_name).map(settings) else { return };
    let mut was = with.clone();
    if let Some(x) = before {
        was = with_instructions(was, &x.was);
    }
    // a new conversation starts with all its lines
    let other_rules = had.is_some_and(|v| v != *preset::PRACTICES_VERSION) && !restarts(&was, &saved).1;
    let (brief, why) = match had {
        Some(_) if other_rules => (instructions(folder).remove(role_name), BY_RULES),
        Some(_) => (still_to_tell(folder, role_name, address, &was, &saved), ""),
        None => (to_tell(folder, role_name, &was, &saved), ""),
    };
    let hold =
        |name: &str, address: &str, cwd: &str, brief: Option<&str>, why: &str| match tell(rt, address, cwd, brief, why)
        {
            Ok(()) => comeback::has_present_rules(&tm.name, name),
            Err(e) => eprintln!("brain: {name} wasn't told its new instructions ({})", e.message),
        };
    hold(role_name, address, cwd, brief.as_deref(), why);
    // a teammate that runs on with other rules would not fit this one, which now has the present ones
    let rows = rt.list(&BTreeMap::from([(team::TEAM.to_string(), tm.name.clone())]), false).unwrap_or_default();
    for (name, brief) in instructions(folder) {
        let Some(row) = live_row(&rows, &name).filter(|_| name != role_name) else { continue };
        let at = text(row, "address");
        let other = |(_, e): (String, comeback::Entry)| e.address == at && e.practices != *preset::PRACTICES_VERSION;
        if comeback::known(&tm.name, &name).is_some_and(other) {
            hold(&name, at, text(row, "cwd"), Some(&brief), BY_RULES);
        }
    }
    let x = Changed { role: role_name.into(), address: address.into(), created_ms, was, ..Changed::default() };
    let waits = x.was != saved;
    let _ = newteam::set_changed(folder, role_name, waits.then_some(x));
}

/// Undo of a `tools` Activity row.
pub fn undo(e: &Value, rt: &Runtime) -> Result<(), BrainError> {
    let folder = match e["folder"].as_str() {
        Some(f) => PathBuf::from(f),
        None => newteam::team_folder(&newteam::teams_dir(), e["team"].as_str().unwrap_or(""))?,
    };
    if e["settings"] == true {
        let teams = folder.parent().unwrap_or(Path::new("."));
        let old = || e["old"].as_object().cloned().unwrap_or_default();
        return apply(teams, rt, text(e, "team"), text(e, "agent"), |_, _| Ok(old())).map(drop);
    }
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
    let last = mine
        .iter()
        .filter(|r| {
            r["labels"][team::BRIEFED] == "1" || (r["state"] == "live" && r["labels"][team::SESSION].is_string())
        })
        .max_by_key(|r| r["created_ms"].as_u64());
    let ran = last.is_some();
    // one whose coding agent was changed since has no conversation of the new one
    let same = |x: &Role| last.is_some_and(|r| r["labels"][team::KIND].as_str().is_none_or(|k| k == x.agent));
    // the other kinds start fresh: they keep the checks and the wait line of a fresh start
    for x in tm.roles.iter_mut().filter(|x| x.name == role_name) {
        x.cont = ran && launch::resumes(&x.agent, x.container) && same(x);
        x.keep_changes = x.cont || ran && !same(x); // it goes on with the changes it was making (bug 16)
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
    let Some(guard) = comeback::bringing(team_name, &[role_name.to_string()]) else {
        return Err(BrainError::new(format!("{role_name} is starting. Try again once it runs.")));
    };
    for row in mine.iter().filter(|r| r["state"] == "live") {
        let _ = rt.replace(row);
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
        let _guard = guard; // until it has started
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
    let Some(guard) = comeback::bringing(team_name, &names) else {
        return Err(BrainError::new(format!("{team_name} is starting. Try again once it runs.")));
    };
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
            let _ = rt.replace(row);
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
        let _guard = guard; // until they have started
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::{ENV, FakeCore, Temp};

    /// The builder's own report no longer names the reviewer, so its lead has to ask for the reviews again.
    #[test]
    fn a_change_of_one_agent_reaches_those_whose_lines_follow_from_it() {
        let _env = lock(&ENV);
        let tmp = Temp::new();
        // SAFETY: every test that sets the variable holds testkit::ENV; the rest only read it
        unsafe { std::env::set_var("XDG_STATE_HOME", tmp.state()) };
        let role = |name: &str, more: &str| {
            std::fs::write(tmp.0.join(format!("{name}.md")), "Work.").unwrap();
            format!("[[role]]\nname = \"{name}\"\nagent = \"claude\"\nkind = \"{name}\"\n{more}\n")
        };
        let write = |own: &str| {
            let roles = [
                role("planner", "checkout = \"read-only\""),
                role("builder", &format!("parent = \"planner\"\n{own}")),
                role("reviewer", "checkout = \"read-only\"\nparent = \"planner\""),
            ];
            std::fs::write(tmp.0.join("team.toml"), format!("name = \"shop\"\n{}", roles.concat())).unwrap();
        };
        write("");
        let row = |address: &str, name: &str| {
            json!({"address": address, "state": "live", "created_ms": 1, "cwd": tmp.0,
                   "labels": {"assieme.team": "shop", "assieme.role": name}})
        };
        let sock = tmp.0.join("core.sock");
        let rows = json!({"terminals": [row("t1", "planner"), row("t2", "builder")]});
        let _core = FakeCore::start(&sock, [("terminal.list", rows)].into());
        let rt = Runtime::new("assieme", Some(sock));
        others_follow(&tmp.0, &rt, "builder", || write("job = \"builds\""));
        assert_eq!(waiting(), 0, "no line follows from its job");
        others_follow(&tmp.0, &rt, "builder", || write("[role.lines.changed]\nreport-line = \"Tell `{lead}`.\""));
        assert_eq!(told("t1").len(), 1);
        assert!(text(&told("t1")[0], "text").contains("ask `reviewer` to review its commit"));
        assert!(told("t2").is_empty(), "the one that changed is told by its own change");
        let (was, now) = (
            Map::from_iter([("agent".into(), json!("claude"))]),
            Map::from_iter([("agent".into(), json!("claude")), ("model".into(), json!("haiku"))]),
        );
        let still = still_to_tell(&tmp.0, "planner", "t1", &was, &now).unwrap();
        assert!(still.contains("ask `reviewer` to review its commit"), "a new model does not take it back");
        std::fs::write(tmp.0.join("builder.md"), format!("Work.\n\n{}Go.", team::FIRST_TASK)).unwrap();
        assert!(!instructions(&tmp.0)["builder"].contains("Go."), "its first task is given once");
    }
}
