//! The app's settings: a small JSON file in the state folder. No file gives the defaults, which are Automatic: only the exact
//! words 'ask' and 'off' keep a fix on asking or off. A file that cannot be read never means Automatic.
use crate::reviewer::sources::{self, Source};
use crate::server::BrainError;
use crate::util;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The brain serves each call on its own thread: one change at a time.
static WRITE: Mutex<()> = Mutex::new(());

const FIXES: [&str; 4] = ["nudge", "compact", "tell", "quiet"];
const NOTIFY: [&str; 3] = ["needs_you", "stalls", "finished"];

/// What the fixes act on (Settings › Fixes): (name, low, high, the words when out of bounds).
const BOUNDS: [(&str, f64, f64, &str); 2] = [
    ("quiet_minutes", 5.0, 120.0, "Enter a number of minutes from 5 to 120."),
    ("memory_full", 0.5, 0.95, "Enter a share from 50% to 95%."),
];

/// Reviews a day on the person's Claude plan, at most.
pub(crate) const PLAN_CAP: u64 = 50;

/// A review source, written the one way it is kept; a model server must be on this Mac (a computer is paired instead).
fn review_source(v: &Value) -> Option<Value> {
    let source: Source = serde_json::from_value(v.clone()).ok()?;
    if let Source::Server { base, .. } = &source
        && !sources::on_this_mac(base)
    {
        return None;
    }
    serde_json::to_value(source).ok()
}

fn plan_cap_ok(v: &Value) -> bool {
    v.as_u64().is_some_and(|n| n <= PLAN_CAP)
}

/// When Not now on the claim check ends: a time, or null.
fn not_now_ok(v: &Value) -> bool {
    v.is_null() || v.as_str().is_some_and(|t| t.parse::<jiff::Timestamp>().is_ok())
}

/// {source, plan_cap, not_now_until}, each optional.
fn reviewer_ok(v: &Value) -> bool {
    v.as_object().is_some_and(|o| o.keys().all(|k| ["source", "plan_cap", "not_now_until"].contains(&k.as_str())))
        && v.get("source").is_none_or(|s| review_source(s).is_some())
        && v.get("plan_cap").is_none_or(plan_cap_ok)
        && v.get("not_now_until").is_none_or(not_now_ok)
}

/// The ladder's rules that have a switch back to today's: `"ladder"` (default) or `"today"`.
const LADDER: [&str; 2] = ["nudges", "attention"];
/// The ladder's pause rules, each off until switched on.
const PAUSE_RULES: [&str; 2] = ["high_tokens", "keeps_acting"];

/// Whether the ladder's `rule` acts, rather than today's rule.
pub fn ladder_on(st: &Value, rule: &str) -> bool {
    st["ladder"][rule] != "today"
}

pub fn defaults() -> Value {
    json!({"fixes": {"nudge": "auto", "compact": "auto", "tell": "auto", "quiet": "auto"},
           "fixes_notice": false, "fixes_version": 2, "run_found": {},
           "practices": {},
           "notify": {"needs_you": true, "stalls": true, "finished": true},
           "notify_paused_until": null,
           "show_commands": false,
           "show_found_teams": false,
           "groups": {},
           "first_run_done": false,
           "getting_started_done": [], "getting_started_hidden": false,
           "reviewer": {"source": {"kind": "none"}, "plan_cap": PLAN_CAP},
           "thresholds": {"quiet_minutes": 10, "memory_full": 0.75},
           "ladder": {"nudges": "ladder", "attention": "ladder"},
           "pause_rules": {"high_tokens": false, "keeps_acting": false}})
}

pub fn path() -> PathBuf {
    crate::quiet::state_dir().join("settings.json")
}

fn in_bounds(name: &str, value: &Value) -> bool {
    let Some(&(_, lo, hi, _)) = BOUNDS.iter().find(|b| b.0 == name) else { return false };
    !value.is_boolean() && value.is_number() && value.as_f64().is_some_and(|v| lo <= v && v <= hi)
}

fn dict(raw: &Map<String, Value>, key: &str) -> Map<String, Value> {
    raw.get(key).and_then(Value::as_object).cloned().unwrap_or_default()
}

/// A whole number, kept as it is.
fn int(v: Option<&Value>) -> Option<Value> {
    let v = v?;
    let is_int = v.is_i64() || v.is_u64();
    is_int.then(|| v.clone())
}

fn clean(raw: &Map<String, Value>) -> Value {
    let (fixes, notify, thresholds) = (dict(raw, "fixes"), dict(raw, "notify"), dict(raw, "thresholds"));
    let is_true = |k: &str| json!(raw.get(k) == Some(&Value::Bool(true)));
    let mut s = defaults();
    s["fixes"] = FIXES
        .iter()
        .map(|&k| {
            let mode = fixes.get(k).and_then(Value::as_str).filter(|m| ["ask", "off"].contains(m)).unwrap_or("auto");
            (k.to_string(), json!(mode))
        })
        .collect();
    s["notify"] = NOTIFY.iter().map(|&k| (k.to_string(), json!(notify.get(k) != Some(&Value::Bool(false))))).collect();
    s["practices"] = dict(raw, "practices").into_iter().filter(|(_, v)| v.is_boolean()).collect();
    s["groups"] = dict(raw, "groups")
        .into_iter()
        .filter(|(_, v)| v.as_str().is_some_and(|t| !util::words(t).is_empty()))
        .collect();
    s["show_commands"] = is_true("show_commands");
    s["show_found_teams"] = is_true("show_found_teams");
    s["notify_paused_until"] = raw.get("notify_paused_until").filter(|v| v.is_string()).cloned().unwrap_or(Value::Null);
    s["first_run_done"] = is_true("first_run_done");
    s["getting_started_done"] = json!(getting_started(raw.get("getting_started_done")));
    s["getting_started_hidden"] = is_true("getting_started_hidden");
    s["fixes_notice"] = is_true("fixes_notice");
    s["fixes_version"] = int(raw.get("fixes_version")).unwrap_or(json!(1)); // a file without it is from before 2
    s["run_found"] = dict(raw, "run_found").into_iter().filter(|(_, v)| *v == Value::Bool(true)).collect();
    // Keep Mac awake and Defaults for new teams: only once set, so older files read as before
    if let Some(ms) = int(raw.get("recent_cleared_ms")) {
        s["recent_cleared_ms"] = ms; // Clear history in Recent teams: only once set, so older files read as before
    }
    if raw.get("keep_awake") == Some(&Value::Bool(true)) {
        s["keep_awake"] = json!(true);
    }
    if let Some(f) = raw.get("folders").filter(|f| f.is_array()) {
        s["folders"] = clean_folders(f); // the This Mac menu's folders: only once set
    }
    if let Some(d) = raw.get("defaults").filter(|d| team_defaults_ok(d)) {
        s["defaults"] = d.clone();
    }
    let reviewer = dict(raw, "reviewer");
    if let Some(source) = reviewer.get("source").and_then(review_source) {
        s["reviewer"]["source"] = source;
    }
    if let Some(cap) = reviewer.get("plan_cap").filter(|v| plan_cap_ok(v)) {
        s["reviewer"]["plan_cap"] = cap.clone();
    }
    // only once set, so older files read as before
    if let Some(until) = reviewer.get("not_now_until").filter(|v| v.is_string() && not_now_ok(v)) {
        s["reviewer"]["not_now_until"] = until.clone();
    }
    // the pause rules are off until switched on
    let pause_rules = dict(raw, "pause_rules");
    for k in PAUSE_RULES {
        s["pause_rules"][k] = json!(pause_rules.get(k) == Some(&Value::Bool(true)));
    }
    // the switch back to today's rule, per ladder rule
    let ladder = dict(raw, "ladder");
    for k in LADDER {
        if ladder.get(k).is_some_and(|v| v == "today") {
            s["ladder"][k] = json!("today");
        }
    }
    for (name, ..) in BOUNDS {
        if let Some(v) = thresholds.get(name).filter(|v| in_bounds(name, v)) {
            s["thresholds"][name] = v.clone();
        }
    }
    s
}

/// The file's settings object: `Ok(None)` when there is no file, `Err` when it is there but cannot be read.
fn read(file: &Path) -> Result<Option<Map<String, Value>>, ()> {
    let bytes = match std::fs::read(file) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(()),
    };
    match String::from_utf8(bytes).ok().and_then(|t| util::parse_json(&t).ok()) {
        Some(Value::Object(o)) => Ok(Some(o)),
        _ => Err(()),
    }
}

/// The last good load of each file.
static LAST: Mutex<BTreeMap<PathBuf, Value>> = Mutex::new(BTreeMap::new());

/// What a file nobody could read gives when no good load came before: every fix asks.
fn cautious() -> Value {
    let mut s = defaults();
    for k in FIXES {
        s["fixes"][k] = json!("ask");
    }
    s
}

/// Defaults for new teams: {agent, model, level, container, daily_limit}, each optional; `daily_limit` is tokens a day
/// above zero, or null for none.
fn team_defaults_ok(d: &Value) -> bool {
    let text_or_null = |k: &str| d.get(k).is_none_or(|v| v.is_null() || v.is_string());
    let level = d.get("level").is_none_or(|v| v.is_null() || ["safe", "read-only", "trusted"].iter().any(|l| v == l));
    let limit = d.get("daily_limit").is_none_or(|v| v.is_null() || v.as_f64().is_some_and(|n| n > 0.0));
    let keys = ["agent", "model", "level", "container", "daily_limit"];
    d.as_object().is_some_and(|o| o.keys().all(|k| keys.contains(&k.as_str())))
        && limit
        && text_or_null("agent")
        && text_or_null("model")
        && level
        && d.get("container").is_none_or(Value::is_boolean)
}

/// The This Mac menu's folders: the entries `clean_folders` keeps, in its order. A list `folders_ok` accepts is one
/// `clean_folders` leaves as it is.
fn clean_folders(raw: &Value) -> Value {
    let (mut teams, mut names) = (std::collections::HashSet::new(), std::collections::HashSet::new());
    let mut out = vec![];
    for e in raw.as_array().into_iter().flatten() {
        let Some(o) = e.as_object() else { continue };
        let team = |v: &Value| v.as_str().filter(|t| !t.is_empty()).map(str::to_string);
        if o.len() == 1
            && let Some(t) = o.get("team").and_then(team)
        {
            if teams.insert(t.clone()) {
                out.push(json!({"team": t}));
            }
            continue;
        }
        let (Some(name), Some(open), Some(list)) = (
            o.get("folder").and_then(Value::as_str),
            o.get("open").and_then(Value::as_bool),
            o.get("teams").and_then(Value::as_array),
        ) else {
            continue;
        };
        let name_ok = name == name.trim() && (1..=40).contains(&name.chars().count());
        if o.len() != 3 || !name_ok || !list.iter().all(|t| team(t).is_some()) || !names.insert(name.to_lowercase()) {
            continue;
        }
        let kept: Vec<String> = list.iter().filter_map(team).filter(|t| teams.insert(t.clone())).collect();
        out.push(json!({"folder": name, "open": open, "teams": kept}));
    }
    Value::Array(out)
}

/// Getting started's rows, in the order the main window lists them.
const GETTING_STARTED: [&str; 7] = ["first_team", "review", "board", "rules", "steer", "agent_window", "folders"];

/// The ticked Getting started rows, known and once each, in the order they were ticked.
fn getting_started(v: Option<&Value>) -> Vec<&str> {
    let mut out: Vec<&str> = vec![];
    for s in v.and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
        if let Some(k) = GETTING_STARTED.iter().find(|k| **k == s)
            && !out.contains(k)
        {
            out.push(k);
        }
    }
    out
}

/// Ticks a Getting started row the runtime sees done itself ("steer": a team steered from Claude Code).
pub fn tick_getting_started(step: &str) {
    let done = load(None)["getting_started_done"].clone();
    let mut rows = getting_started(Some(&done));
    if !rows.contains(&step) {
        rows.push(step);
        let _ = set_value("getting_started_done", &json!(rows), None);
    }
}

fn folders_ok(value: &Value) -> bool {
    value.is_array() && clean_folders(value) == *value
}

/// (top, sub) of a key that may be set to `value`.
pub fn check(key: &str, value: &Value) -> Result<(String, String), BrainError> {
    let (top, sub) = key.split_once('.').unwrap_or((key, ""));
    if let Some(&(.., words)) = BOUNDS.iter().find(|b| top == "thresholds" && b.0 == sub)
        && !in_bounds(sub, value)
    {
        return Err(BrainError::new(words));
    }
    let good = match top {
        "fixes" => FIXES.contains(&sub) && (value == "ask" || value == "auto" || value == "off"),
        "keep_awake" => sub.is_empty() && value.is_boolean(),
        "folders" => sub.is_empty() && folders_ok(value),
        "recent_cleared_ms" => sub.is_empty() && (value.is_i64() || value.is_u64()),
        "defaults" => sub.is_empty() && team_defaults_ok(value),
        "notify" => NOTIFY.contains(&sub) && value.is_boolean(),
        "practices" | "run_found" => !sub.is_empty() && value.is_boolean(),
        "getting_started_done" => {
            sub.is_empty() && value.as_array().is_some_and(|a| a.len() == getting_started(Some(value)).len())
        }
        "show_commands" | "show_found_teams" | "fixes_notice" | "first_run_done" | "getting_started_hidden" => {
            sub.is_empty() && value.is_boolean()
        }
        "notify_paused_until" => sub.is_empty() && (value.is_null() || value.is_string()),
        "groups" => sub.is_empty() && value.is_object(),
        "reviewer" => match sub {
            "" => reviewer_ok(value),
            "source" => review_source(value).is_some(),
            "plan_cap" => plan_cap_ok(value),
            "not_now_until" => not_now_ok(value),
            _ => false,
        },
        "thresholds" => BOUNDS.iter().any(|b| b.0 == sub),
        "ladder" => LADDER.contains(&sub) && (value == "ladder" || value == "today"),
        "pause_rules" => PAUSE_RULES.contains(&sub) && value.is_boolean(),
        _ => false,
    };
    if !good {
        return Err(BrainError::new(format!("no setting {key:?} with that value")));
    }
    Ok((top.into(), sub.into()))
}

/// The settings, cleaned: no file gives the defaults; a file that cannot be read gives the last good load of it, else
/// every fix asking.
pub fn load(file: Option<&Path>) -> Value {
    let file = file.map_or_else(path, Path::to_path_buf);
    let mut last = util::lock(&LAST);
    match read(&file) {
        Ok(Some(raw)) => {
            let s = clean(&raw);
            last.insert(file, s.clone());
            s
        }
        Ok(None) => defaults(),
        Err(()) => last.get(&file).cloned().unwrap_or_else(cautious),
    }
}

/// Once, for an install from before fixes ran themselves: switch every fix to automatic and owe the notice.
pub fn migrate(file: Option<&Path>) -> bool {
    let _write = util::lock(&WRITE);
    let file = file.map_or_else(path, Path::to_path_buf);
    let Ok(Some(raw)) = read(&file) else { return false };
    let mut s = clean(&raw);
    if s["fixes_version"].as_f64().unwrap_or(0.0) >= 2.0 {
        return false;
    }
    s["fixes"] = FIXES.iter().map(|&k| (k.to_string(), json!("auto"))).collect();
    s["fixes_notice"] = json!(true);
    s["fixes_version"] = json!(2);
    // A failed write is a no.
    crate::quiet::write_json(&file, &s).is_ok()
}

pub fn set_value(key: &str, value: &Value, file: Option<&Path>) -> Result<Value, BrainError> {
    let (top, sub) = check(key, value)?;
    let _write = util::lock(&WRITE);
    let at = file.map_or_else(path, Path::to_path_buf);
    // never write over a file that could not be read
    if read(&at).is_err() {
        return Err(BrainError::new(format!(
            "Assieme can't read its settings file, so it left the file as it is. Fix or delete the file at {}, then try again.",
            at.display()
        )));
    }
    let mut s = load(file);
    if sub.is_empty() {
        s[&top] = value.clone();
    } else {
        s[&top][&sub] = value.clone();
    }
    crate::quiet::write_json(&at, &s).map_err(|e| BrainError::new(e.to_string()))?;
    Ok(load(file))
}

/// The saved value of a fix threshold, or its default.
pub fn threshold(name: &str) -> f64 {
    load(None)["thresholds"][name].as_f64().expect("a fix threshold's name")
}
