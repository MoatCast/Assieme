//! Activity: the action log as rows in plain words, and Undo.
//!
//! Undo exists only where it really undoes something. A message already delivered, or memory already freed, has none.
//! The brain checks the time limit, never the app.
use crate::prelude::*;
use crate::util::{is_set, lock, text};
use crate::{launch, live, newteam, permissions, preset, quiet, settings, status, team};
use serde_json::json;

const UNDO_S: f64 = 24.0 * 3600.0;
/// Rows older than this leave the log (21 Dec: replaces the 500-row cap).
pub const KEEP_DAYS: i64 = 30;
const NO_WORDS: [&str; 2] = ["menu", "answer"]; // older rows of these held the agent's question: it stays out of what is shown
const NEVER_WORDS: [&str; 1] = ["ask-changes"]; // older rows of this held a request, or a reviewer's note
const EVERY_TEAM: [&str; 4] = ["fix_mode", "practice", "lines", "undo"]; // settings apply to all teams
/// What an entry keeps of its own besides its title, for Activity's row.
const FACTS: [&str; 8] = ["task", "files", "file", "base", "actor", "host", "no_tests", "said"];
const TITLES: [(&str, &str); 19] = [
    ("finding", "{} checked a finding"),
    ("interrupt", "Interrupted {}"),
    ("keys", "Pressed keys for {}"),
    ("quiet", "Started holding notes from {}"),
    ("compact", "Freed up memory for {}"),
    ("nudge", "Asked {} to try another way"),
    ("tell", "Asked {} to wait for another agent's heavy job"),
    ("add_agent", "Added {}"),
    ("menu", "You answered {}"),
    ("start_waiting", "Started {}"),
    ("answer", "You answered {}"),
    ("deliver", "Delivered held notes to {}"),
    ("dropped", "Couldn't deliver held notes to {}"),
    ("run_found", "Let Assieme run {}"),
    ("send", "Sent a message to {}"),
    ("stop_agent", "Stopped {}"),
    ("ended", "{} ended by itself"),
    ("setup", "Ran the team setup for {}"),
    ("archive-script", "Ran the team archive script for {}"),
];
const FIX_NAMES: [(&str, &str); 3] = [
    ("nudge", "Ask stuck agents to try another way"),
    ("compact", "Free up memory between tasks"),
    ("quiet", "Hold routine notes until the receiver is free"),
];
/// Files Assieme wrote whole into a folder.
const OWN_FILES: [&str; 3] = [permissions::RULES_FILE, permissions::GEMINI_POLICY, launch::CURSOR_OURS];

/// Why Undo has ended when its merge is no longer there, or can't be told.
pub const GONE: &str = "this can no longer be undone here.";

/// Step 9's merges: the Review object holds what an Undo needs, and logs its own row.
static MERGES: Mutex<Option<Arc<Review>>> = Mutex::new(None);

pub fn register_merge(review: Arc<Review>) {
    *lock(&MERGES) = Some(review);
}

/// The Activity log's entries of the last `KEEP_DAYS` days, oldest first. Older ones are removed from the file, and so
/// are those that a clear only left for their Undo, once that has ended.
pub fn entries(path: Option<&Path>, now: Option<Timestamp>) -> Vec<Value> {
    let now = now.unwrap_or_else(status::now_utc);
    let before = |e: &Value, s: f64| status::parse_ts(&e["at"]).is_some_and(|t| (now - t).as_secs_f64() > s);
    let old = |e: &Value| {
        let ended = || match e["held"].as_str() {
            Some(id) => !quiet::is_held(id),
            None => before(e, UNDO_S),
        };
        before(e, 24.0 * 3600.0 * KEEP_DAYS as f64) || (e["cleared"] == true && ended())
    };
    let all = live::recent_actions(path, 0);
    if all.iter().any(old) {
        live::forget(path, &|e| old(e));
    }
    all.into_iter().filter(|e| !old(e)).collect()
}

/// Settings › Privacy › "Clear activity…": every row goes, but one with an open Undo only once that has ended.
pub fn clear(path: Option<&Path>) -> Value {
    let now = status::now_utc();
    let entries = entries(path, Some(now));
    let undone = undone(&entries);
    let open = |e: &Value| kind_of(e).is_some_and(|k| k.0 == "Undo") && unavailable(e, &undone, now).is_none();
    let kept: BTreeSet<&str> = entries.iter().filter(|e| open(e)).filter_map(|e| e["id"].as_str()).collect();
    live::rewrite(path, &|mut e| {
        let its_outcome = e["action"] == "outcome" && e["of"].as_str().is_some_and(|id| kept.contains(id));
        // asked again for each row: one written meanwhile keeps its Undo too
        (its_outcome || open(&e)).then(|| {
            e["cleared"] = json!(true);
            e
        })
    });
    json!({"ok": true})
}

/// The ids of entries an undo already took back.
pub fn undone(entries: &[Value]) -> BTreeSet<String> {
    let undoes = |e: &&Value| matches!(e["action"].as_str(), Some("undo" | "undo-merge"));
    entries.iter().filter(undoes).filter_map(|e| e["of"].as_str()).map(String::from).collect()
}

fn ok(e: &Value) -> bool {
    e.get("ok").is_none_or(is_set)
}

fn title(e: &Value) -> String {
    if let Some(t) = e["title"].as_str().filter(|t| !t.is_empty()) {
        return t.into();
    }
    let action = text(e, "action");
    let agent = e["agent"].as_str().unwrap_or("?");
    match action {
        "fix_mode" => {
            let fix = text(e, "fix");
            let name = FIX_NAMES.iter().find(|f| f.0 == fix).map_or(fix, |f| f.1);
            format!(
                "Set \"{name}\" to {}",
                match e["new"].as_str() {
                    Some("auto") => "Automatic",
                    Some("off") => "Off",
                    _ => "Ask first",
                }
            )
        }
        "practice" => format!("Turned {agent} {}", if is_set(&e["new"]) { "on" } else { "off" }),
        "nudge" if e["route"] == "hook" => format!("Gave {agent} a hint before its next step"),
        "undo" => format!("Undid: {}", e["undid"].as_str().filter(|u| !u.is_empty()).unwrap_or("an action")),
        _ => TITLES.iter().find(|t| t.0 == action).map_or(format!("{action} {agent}"), |t| t.1.replace("{}", agent)),
    }
}

/// `undo_kind` for an entry: an answer still held for its agent can be taken back until the agent reads it.
fn kind_of(e: &Value) -> Option<(&'static str, Option<f64>)> {
    if e["held"].is_string() { Some(("Undo", None)) } else { undo_kind(text(e, "action")) }
}

/// (button label, seconds it stays available or None for as long as it applies); None where nothing can be undone.
fn undo_kind(action: &str) -> Option<(&'static str, Option<f64>)> {
    match action {
        "quiet" => Some(("Stop", None)),
        "add_agent" => Some(("Stop", Some(UNDO_S))),
        "merge" | "discard" => lock(&MERGES).is_some().then_some(("Undo", Some(UNDO_S))),
        "tools" | "bringover" | "fix_mode" | "run_found" | "practice" | "lines" => Some(("Undo", Some(UNDO_S))),
        _ => None,
    }
}

fn confirm(e: &Value) -> Option<String> {
    let agent = e["agent"].as_str().unwrap_or("?");
    match text(e, "action") {
        "add_agent" => Some(format!("This ends `{agent}` and its current work. Its branch and files stay.")),
        "bringover" => Some("Stop this team's agents and forget the team? Branches and folders stay.".into()),
        _ => None, // never kill without asking
    }
}

/// The person's own rows start with "You": "Gave builder a hint" reads "You gave builder a hint".
fn told(title: String, by: &str) -> String {
    let as_is = ["You ", "Couldn't ", "Did not "].iter().any(|w| title.starts_with(w));
    match title.chars().next() {
        Some(c) if by == "you" && !as_is && c.is_ascii_uppercase() => {
            format!("You {}{}", c.to_ascii_lowercase(), &title[1..])
        }
        _ => title,
    }
}

/// The title of an answer to an agent's question: the person's own words, never the question.
pub fn answered(role: &str, words: &str) -> Map<String, Value> {
    let said = crate::reports::short(crate::ladder::window::scrub_secrets(words).trim());
    crate::fixes::obj(json!({"title": format!("You answered {role}: “{said}”"), "said": said}))
}

/// Why this entry can't be undone now, or None if it can.
fn unavailable(e: &Value, undone: &BTreeSet<String>, now: Timestamp) -> Option<&'static str> {
    let action = text(e, "action");
    let id = text(e, "id");
    let Some((_, limit)) = kind_of(e).filter(|_| !id.is_empty() && ok(e)) else {
        return Some("This can't be undone.");
    };
    if undone.contains(id) {
        return Some("This was already undone.");
    }
    let at = status::parse_ts(&e["at"]);
    if limit.is_some_and(|l| at.is_none_or(|at| (now - at).as_secs_f64() > l)) {
        return Some("It has been more than 24 hours, so this can no longer be undone.");
    }
    let applies = match action {
        _ if e["held"].is_string() => quiet::is_held(text(e, "held")),
        "quiet" => e["pair"]
            .as_array()
            .is_some_and(|p| p.len() > 1 && quiet::is_quiet(p[0].as_str().unwrap_or(""), p[1].as_str().unwrap_or(""))),
        "merge" | "discard" => is_set(&e["restore"]), // after a brain restart the record is only in the log
        _ => true,
    };
    (!applies).then_some("This has already stopped.")
}

/// Why Undo has ended, in the words after "Undo has ended: ", for a row that had one; None while it is open, for an
/// undone row (its "Undid" row says so) and for a Stop.
fn ended(e: &Value, entries: &[Value], undone: &BTreeSet<String>, now: Timestamp) -> Option<String> {
    let (label, _) = kind_of(e).filter(|_| ok(e) && !undone.contains(text(e, "id")))?;
    let why = unavailable(e, undone, now).filter(|_| label == "Undo")?;
    let agent = e["agent"].as_str().unwrap_or("the agent");
    if e["held"].is_string() && why == "This has already stopped." {
        // the first delivery to that agent after the answer is when it read it
        let at = status::parse_ts(&e["at"]);
        let read = entries.iter().find(|d| {
            d["action"] == "deliver"
                && d["agent"] == e["agent"]
                && d["team"] == e["team"]
                && status::parse_ts(&d["at"]).zip(at).is_some_and(|(d, a)| d >= a)
        });
        return Some(match read.and_then(|d| hhmm(status::parse_ts(&d["at"])).as_str().map(String::from)) {
            Some(t) => format!("{agent} read it at {t}."),
            None if quiet::joined_waits(text(e, "team"), agent) => {
                format!("it was joined with {agent}'s other messages.")
            }
            None => format!("{agent} read it."),
        });
    }
    Some(match why {
        "It has been more than 24 hours, so this can no longer be undone." => "24 hours have passed.".into(),
        _ => GONE.into(),
    })
}

pub(crate) fn hhmm(t: Option<Timestamp>) -> Value {
    t.map_or(Value::Null, |t| json!(t.to_zoned_datetime(jiff::tz::TimeZone::system()).strftime("%H:%M").to_string()))
}

/// The names in a held-notes row's label: "reviewer to planner" (Assieme's), or "reviewer -> planner" (Settings').
fn held_names(label: &str) -> Option<(&str, &str)> {
    label.split_once(" -> ").or_else(|| label.split_once(" to "))
}

/// When a held-notes row's messages reached their agent: the first later delivery between the same two folders.
fn delivered(held: &Value, later: &[Value]) -> Option<Timestamp> {
    let folder = |i: usize| quiet::real_opt(held["pair"][i].as_str());
    let (from, to) = (folder(0)?, folder(1)?);
    let sent = |k: &String| Path::new(k).starts_with(&from); // the sender may run from a subfolder, as in `is_quiet`
    later
        .iter()
        .filter(|e| e["action"] == "deliver" && e["to_cwd"] == to.as_str())
        .find(|e| e["from"].as_object().is_some_and(|m| m.keys().any(sent)))
        .and_then(|e| status::parse_ts(&e["at"]))
}

/// The finding a check's entry is about, as it is now, with that check's result; None once it is gone. A finding made
/// after the check is another one: a new team counts them from 1 again.
fn checked(e: &Value, findings: &[Value]) -> Option<Value> {
    let at = status::parse_ts(&e["at"])?.as_second();
    let f = findings.iter().find(|f| f["id"] == e["finding"] && f["at_ms"].as_i64().unwrap_or(0) / 1000 <= at)?;
    Some(json!({"title": f["title"], "priority": f["priority"], "file": f["file"], "line": f["line"],
                "result": e["result"]}))
}

/// The action log as rows, newest first. `filter` is "all", "you", "auto" or "agent".
pub fn list_rows(team: Option<&str>, filter: &str, path: Option<&Path>, now: Option<Timestamp>) -> Value {
    list_rows_of(team, filter, None, path, now)
}

/// Whether an entry, or its row, belongs on this team's Activity.
pub(crate) fn is_of(e: &Value, team: &str) -> bool {
    e["team"] == team || (e["team"].is_null() && EVERY_TEAM.contains(&text(e, "action")))
}

/// `list_rows` for one agent ("About one agent"), also the messages held from and for it, or every agent for None.
pub fn list_rows_of(
    team: Option<&str>,
    filter: &str,
    agent: Option<&str>,
    path: Option<&Path>,
    now: Option<Timestamp>,
) -> Value {
    let now = now.unwrap_or_else(status::now_utc);
    let entries = entries(path, Some(now));
    let undone = undone(&entries);
    let outcomes: BTreeMap<&str, &Value> =
        entries.iter().filter(|e| e["action"] == "outcome").filter_map(|e| Some((e["of"].as_str()?, e))).collect();
    let waiting = std::cell::LazyCell::new(quiet::held);
    let (mut findings, mut decisions) = (BTreeMap::new(), BTreeMap::new()); // each team's, read once
    let mut rows = vec![];
    for (i, e) in entries.iter().enumerate().rev().filter(|(_, e)| e["action"] != "outcome") {
        let by = match e["by"].as_str().unwrap_or("you") {
            "assieme" => "auto", // some rows name Assieme itself: they are "By Assieme" too
            by => by,
        };
        let action = text(e, "action");
        if (filter != "all" && by != filter) || team.is_some_and(|t| !t.is_empty() && !is_of(e, t)) {
            continue;
        }
        let held = e["pair"][2].as_str().filter(|_| action == "quiet");
        let names = held.and_then(held_names);
        let (from, held_for) = (names.map(|n| n.0), names.map(|n| n.1).or(held));
        if agent.is_some_and(|a| ![e["agent"].as_str(), from, held_for].contains(&Some(a))) {
            continue;
        }
        let of = text(e, "team");
        let finding =
            (action == "finding").then(|| checked(e, findings.entry(of).or_insert_with(|| crate::findings::all(of))));
        if finding == Some(None) {
            continue;
        }
        let at = status::parse_ts(&e["at"]).map(|t| t.to_zoned_datetime(jiff::tz::TimeZone::system()));
        let mut reason = match (NEVER_WORDS.contains(&action), NO_WORDS.contains(&action) && e.get("id").is_none()) {
            (false, false) => text(e, "reason"),
            _ => "",
        }
        .to_string();
        if !ok(e) {
            reason = format!(
                "It didn't work: {}",
                Some(text(e, "detail")).filter(|d| !d.is_empty()).unwrap_or("no reason given")
            );
        }
        let out = e["id"].as_str().and_then(|id| outcomes.get(id));
        let until = status::parse_ts(&e["check_until"]);
        let outcome = match (out, until) {
            (Some(o), _) => o["result"].clone(),
            (None, Some(u)) if now < u => json!("checking"),
            _ => Value::Null,
        };
        let open = unavailable(e, &undone, now).is_none();
        if e["cleared"] == true && !open {
            continue;
        }
        let undo_until = kind_of(e)
            .and_then(|(_, limit)| {
                Some(*status::parse_ts(&e["at"]).as_ref()? + jiff::SignedDuration::from_secs_f64(limit?))
            })
            .filter(|_| open)
            .map(quiet::stamp);
        let undo = open.then(|| {
            let mut u = json!({"label": kind_of(e).map_or("Undo", |k| k.0)});
            if let Some(c) = confirm(e) {
                u["confirm"] = json!(c);
            }
            u
        });
        let mut row = json!({
            "id": e["id"], "at": at.as_ref().map_or(String::new(), |t| t.strftime("%H:%M").to_string()),
            "day": at.as_ref().map_or(String::new(), |t| t.strftime("%Y-%m-%d").to_string()),
            "title": told(title(e), by), "reason": reason, "by": by, "ok": ok(e), "agent": e["agent"], "action": e["action"],
            "outcome": outcome, "outcome_at": out.map_or(Value::Null, |o| hhmm(status::parse_ts(&o["at"]))),
            "check_until": hhmm(until), "measured": e["measured"], "problem": e["problem"], "sent": e["sent"], "undo": undo,
            "undo_until": undo_until, "undo_ended": ended(e, &entries, &undone, now),
            "team": e["team"],
            // a held-notes row: who sent them, who they are held for, when they were delivered, and whether any wait now
            "from": from, "held_for": held_for,
            "held_until": held.map_or(Value::Null, |_| hhmm(delivered(e, &entries[i + 1..]))),
            "waiting": held.map(|_| e["pair"][1].as_str().is_some_and(|to| quiet::waits_for(&waiting, to))),
            "count": e["count"],
            "kind": match action { "not_merged" => "merge", "finished" | "merge" | "discard" | "push" | "decision" | "finding" => action, "menu" | "answer" => "answer", _ => "fix" },
        });
        for k in ["from", "count", "waiting"] {
            if row[k].is_null() {
                row.as_object_mut().unwrap().remove(k); // the app's type has them present or absent, never null
            }
        }
        for k in FACTS.into_iter().filter(|k| !e[*k].is_null()) {
            row[k] = e[k].clone();
        }
        if let Some(f) = finding.flatten() {
            row["finding"] = f;
        }
        if let Some(id) = e["decision"].as_str() {
            let all = decisions.entry(of).or_insert_with(|| crate::brief::load(of)["decisions"].clone());
            if let Some(d) = all.as_array().into_iter().flatten().find(|d| d["id"] == id) {
                row["decision"] = d["a"].clone();
            }
        }
        rows.push(row);
    }
    json!({"rows": rows})
}

/// `list_rows` without Stop on an added agent that has stopped. When the core doesn't answer the button stays, and
/// pressing it says why it can't.
pub fn without_stopped(mut out: Value, rt: &Runtime) -> Value {
    let added = |r: &Value| r["action"] == "add_agent" && !r["undo"].is_null();
    let rows = out["rows"].as_array_mut().map(Vec::as_mut_slice).unwrap_or_default();
    if rows.iter().any(added)
        && let Ok(running) = rt.list(&BTreeMap::new(), false)
    {
        for r in rows.iter_mut().filter(|r| added(r)) {
            let same = |t: &Value| {
                t["state"] == "live" && t["labels"][team::TEAM] == r["team"] && t["labels"][team::ROLE] == r["agent"]
            };
            if !running.iter().any(same) {
                r["undo"] = Value::Null;
            }
        }
    }
    out
}

/// `list_rows` without Undo on a merge or discard that git no longer lets anyone undo, with why it ended. It runs git
/// for each, so only the Activity list asks, not every look at a team. A row that a clear only left for its Undo goes.
pub fn without_ended(mut out: Value, path: Option<&Path>) -> Value {
    let open = |r: &Value| matches!(text(r, "action"), "merge" | "discard") && !r["undo"].is_null();
    let rows = out["rows"].as_array_mut().map(Vec::as_mut_slice).unwrap_or_default();
    let Some(review) = lock(&MERGES).clone().filter(|_| rows.iter().any(open)) else { return out };
    let entries = live::recent_actions(path, 0);
    let ends = |r: &mut Value| {
        let e = entries.iter().find(|e| e["id"] == r["id"]).unwrap_or(&Value::Null);
        let Some(why) = review.later(&e["restore"]) else { return true };
        (r["undo"], r["undo_until"], r["undo_ended"]) = (Value::Null, Value::Null, json!(why));
        e["cleared"] != true
    };
    if let Some(rows) = out["rows"].as_array_mut() {
        rows.retain_mut(|r| !open(r) || ends(r));
    }
    out
}

/// Where taking a merge out again stands.
#[derive(Debug, PartialEq)]
pub enum Removal {
    /// No agent is at it.
    Open,
    By(String),
    Done,
}

/// From the newest `remove-merge` entry about `merge`: its agent is at it until its work is merged into the same
/// branch, discarded, or the agent is removed from the team, also by the Undo of its own "Added" row. Another Stop
/// leaves it in the team.
pub fn removal(merge: &Value, entries: &[Value], undone: &BTreeSet<String>) -> Removal {
    let started = |e: &Value| e["action"] == "remove-merge" && e["of"] == merge["id"];
    let Some(at) = entries.iter().rposition(started) else { return Removal::Open };
    let start = &entries[at];
    let its = |e: &&Value| {
        e["agent"] == start["agent"] && e["team"] == start["team"] && ok(e) && !undone.contains(text(e, "id"))
    };
    let added = |id: &Value| entries.iter().any(|e| e["action"] == "add_agent" && e["id"] == *id);
    let ended = entries[at + 1..].iter().filter(its).find_map(|e| match text(e, "action") {
        "merge" if e["restore"]["base"] == merge["restore"]["base"] => Some(Removal::Done),
        "merge" | "discard" => Some(Removal::Open),
        "undo" if added(&e["of"]) => Some(Removal::Open),
        "stop_agent" if text(e, "reason").starts_with(crate::teammap::REMOVED) => Some(Removal::Open),
        _ => None,
    });
    ended.unwrap_or_else(|| Removal::By(text(start, "agent").into()))
}

/// Whether an entry's 24 hours for Undo are still running.
pub fn within_undo(e: &Value) -> bool {
    status::parse_ts(&e["at"]).is_some_and(|t| (status::now_utc() - t).as_secs_f64() <= UNDO_S)
}

/// `list_rows` with, on each merge row, whether "Remove it from main…" is offered (its Undo has ended, the merge is
/// still there and its team runs) and the agent that is removing it.
pub fn with_removals(mut out: Value, rt: &Runtime, path: Option<&Path>) -> Value {
    let rows = out["rows"].as_array_mut().map(Vec::as_mut_slice).unwrap_or_default();
    if !rows.iter().any(|r| r["action"] == "merge") {
        return out;
    }
    let entries = live::recent_actions(path, 0);
    let undone = undone(&entries);
    let running = rt.list(&BTreeMap::new(), false).unwrap_or_default();
    for r in rows.iter_mut().filter(|r| r["action"] == "merge") {
        let state =
            entries.iter().find(|e| e["id"] == r["id"]).map_or(Removal::Open, |e| removal(e, &entries, &undone));
        let runs = running.iter().any(|t| t["state"] == "live" && t["labels"][team::TEAM] == r["team"]);
        let ended = r["undo_ended"].as_str().is_some_and(|why| why != GONE);
        r["remove"] = json!(state == Removal::Open && ended && runs);
        r["removing"] = match state {
            Removal::By(name) => json!(name),
            _ => Value::Null,
        };
    }
    out
}

pub fn undo(id: &str, rt: &Runtime, path: Option<&Path>, now: Option<Timestamp>) -> Value {
    let now = now.unwrap_or_else(status::now_utc);
    let entries = entries(path, Some(now));
    let Some(e) = entries.iter().find(|x| x["id"] == id) else {
        return json!({"ok": false, "detail": "This can't be undone."});
    };
    if let Some(why) = unavailable(e, &undone(&entries), now) {
        return json!({"ok": false, "detail": why});
    }
    let done = match run_undo(e, rt) {
        Ok(done) => done,
        // a failed Undo is a message on the row, and stays available to try again
        Err(err) => return json!({"ok": false, "detail": err.message.chars().take(120).collect::<String>()}),
    };
    if let Some(clashes) = done["clashes"].as_array() {
        let files: Vec<String> = clashes.iter().map(|c| text(c, "file").to_string()).collect();
        let files = crate::util::and_list(&files, 3);
        let detail = format!("Not undone: your edits change the same lines in {files}.");
        return json!({"ok": false, "detail": detail, "clashes": clashes});
    }
    if text(e, "action") != "merge" {
        // a merge logs its own undo row
        let mut extra = Map::new();
        extra.extend([("of".into(), json!(id)), ("undid".into(), json!(title(e)))]);
        let agent = e["agent"].as_str().unwrap_or("?");
        let (undid, reason) = match text(e, "action") {
            "discard" => (format!("You undid the discard of {agent}'s work"), "Its branch and copy are back."),
            "add_agent" => (format!("You stopped {agent}"), "Its branch and files stay."),
            _ => (String::new(), "You undid this."),
        };
        if !undid.is_empty() {
            extra.insert("title".into(), json!(undid));
        }
        live::record(live::Record {
            action: "undo",
            agent: e["agent"].as_str().unwrap_or(""),
            reason,
            team: e["team"].as_str(),
            log: path,
            now: Some(now),
            extra,
            ..Default::default()
        });
    }
    let mut out = json!({"ok": true, "detail": ""});
    if !done["kept"].is_null() {
        out["kept"] = done["kept"].clone();
    }
    out
}

/// The undo's own answer: `kept` and `clashes` of a merge's (`Review::undo`), else null.
fn run_undo(e: &Value, rt: &Runtime) -> Result<Value, BrainError> {
    let s = |k: &str| e[k].as_str().unwrap_or("");
    if let Some(id) = e["held"].as_str() {
        return match quiet::take_back(id) {
            true => Ok(Value::Null),
            false if quiet::joined_waits(s("team"), s("agent")) => {
                Err(BrainError::new(format!("It was joined with {}'s other messages.", s("agent"))))
            }
            false => Err(BrainError::new(format!("{} has already read it.", s("agent")))),
        };
    }
    match s("action") {
        "quiet" => {
            let p = e["pair"].as_array().ok_or_else(|| BrainError::new("This has already stopped."))?;
            let at = |i: usize| p.get(i).and_then(Value::as_str).unwrap_or("");
            quiet::set_pair(at(0), at(1), at(2), false); // notes already held are still delivered
        }
        "tools" => crate::agenttools::undo(e, rt)?,
        "bringover" => {
            // Stop the team, forget it, and take back the files Assieme wrote into the brought-over folders.
            // Branches, commits, folders and the other tool's own files stay as they are.
            team::stop(rt, s("team"))?;
            crate::comeback::withdraw(s("team"), None); // forgotten, so never brought back
            if let Ok(folder) = newteam::team_folder(&newteam::teams_dir(), s("team")) {
                let _ = std::fs::remove_dir_all(folder);
            }
            for folder in e["adopted"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                if Path::new(folder).is_dir() {
                    launch::unmerge(folder);
                }
                OWN_FILES.iter().for_each(|rel| drop(std::fs::remove_file(Path::new(folder).join(rel))));
            }
        }
        "fix_mode" => drop(settings::set_value(&format!("fixes.{}", s("fix")), &e["old"], None)?),
        "run_found" => drop(settings::set_value(&format!("run_found.{}", s("team")), &json!(is_set(&e["old"])), None)?),
        "practice" => drop(settings::set_value(&format!("practices.{}", s("group")), &json!(is_set(&e["old"])), None)?),
        "lines" => drop(apply_lines(s("group"), &e["old"], rt)?),
        "add_agent" => {
            let info = rt.get(s("address"))?;
            let label = |k: &str| info["labels"][k].as_str().unwrap_or("");
            if info["state"] != "live" {
                return Err(BrainError::new("This agent has already stopped."));
            }
            if label(team::TEAM) != s("team") || label(team::ROLE) != s("agent") {
                return Err(BrainError::new("That terminal is no longer this agent.")); // only remove terminals you started
            }
            rt.kill(s("address"))?;
            // no saved folder to tidy is fine: the agent itself has stopped
            if let Ok(folder) = newteam::team_folder(&newteam::teams_dir(), s("team")) {
                let gone = || newteam::forget_role(&folder, s("agent"));
                let _ = crate::agenttools::others_follow(&folder, rt, s("agent"), gone);
            }
        }
        "merge" => {
            let review = lock(&MERGES).clone();
            return Ok(review.ok_or_else(|| BrainError::new("This can't be undone."))?.undo(s("id"))?);
        }
        "discard" => {
            let review = lock(&MERGES).clone();
            review.ok_or_else(|| BrainError::new("This can't be undone."))?.undo_discard(&e["restore"])?;
            crate::tasks::undiscarded(s("team"), s("id"), None);
        }
        _ => return Err(BrainError::new("This can't be undone.")),
    }
    Ok(Value::Null)
}

/// A preset for bigger teams, on or off for the next team that starts.
pub fn change_practice(key: &str, on: bool, log: Option<&Path>, now: Option<Timestamp>) -> Result<Value, BrainError> {
    let old = is_set(&settings::load(None)["practices"][key]);
    settings::set_value(&format!("practices.{key}"), &json!(on), None)?;
    let presets = preset::practices(None);
    let found = presets["bigger"].as_array().into_iter().flatten().find(|b| b["id"] == key);
    let extra = Map::from_iter([("group".into(), json!(key)), ("old".into(), json!(old)), ("new".into(), json!(on))]);
    Ok(live::record(live::Record {
        action: "practice",
        agent: found.map_or(key, |b| text(b, "title")),
        reason: "You changed this in Settings.",
        log,
        now,
        extra,
        ..Default::default()
    }))
}

fn apply_lines(kind: &str, new: &Value, rt: &Runtime) -> Result<Value, BrainError> {
    let read = |v: &Value| preset::Lines::read(v).unwrap_or_default();
    let old = settings::load(None)["lines"][kind].clone();
    let saved = read(new).saved();
    let key = format!("lines.{kind}");
    settings::set_value(&key, &saved, None)?;
    if let Err(e) = crate::agenttools::follow_default(&newteam::teams_dir(), rt, kind, &read(&old), &read(&saved)) {
        settings::set_value(&key, &old, None)?;
        return Err(e);
    }
    Ok(old)
}

/// The person's own lines for the agents of a role: what new agents start with, and the running ones follow at their
/// next task.
pub fn change_lines(
    kind: &str,
    new: &Value,
    rt: &Runtime,
    log: Option<&Path>,
    now: Option<Timestamp>,
) -> Result<Value, BrainError> {
    let old = apply_lines(kind, new, rt)?;
    let title = format!("Changed the instructions for new {kind}s");
    let extra = json!({"group": kind, "old": old, "title": title});
    Ok(live::record(live::Record {
        action: "lines",
        agent: kind,
        reason: "You changed this. Running agents get it at their next task.",
        log,
        now,
        extra: extra.as_object().cloned().unwrap_or_default(),
        ..Default::default()
    }))
}

pub fn change_fix(fix: &str, mode: &str, log: Option<&Path>, now: Option<Timestamp>) -> Result<Value, BrainError> {
    let old = settings::load(None)["fixes"][fix].as_str().unwrap_or("ask").to_string();
    settings::set_value(&format!("fixes.{fix}"), &json!(mode), None)?;
    let extra = Map::from_iter([("fix".into(), json!(fix)), ("old".into(), json!(old)), ("new".into(), json!(mode))]);
    Ok(live::record(live::Record {
        action: "fix_mode",
        agent: fix,
        reason: "You changed this in Settings.",
        log,
        now,
        extra,
        ..Default::default()
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::{ENV, Temp};

    fn write(log: &Path, entries: &[Value]) {
        std::fs::write(log, entries.iter().map(|e| format!("{e}\n")).collect::<String>()).unwrap();
    }

    fn ts(s: &str) -> Timestamp {
        s.parse().unwrap()
    }

    /// 30 days replace the 500-row cap: older rows leave the file; Clear removes every row.
    #[test]
    fn rows_older_than_30_days_leave_the_log() {
        let tmp = Temp::new();
        let log = tmp.0.join("actions.jsonl");
        let row = |id: &str, at: &str| json!({"id": id, "at": at, "action": "stop_agent", "agent": "a", "team": "t"});
        write(
            &log,
            &[row("old", "2026-11-20T11:00:00Z"), row("new", "2026-11-22T11:00:00Z"), json!({"id": "no time"})],
        );
        let now = ts("2026-12-21T12:00:00Z");
        let ids: Vec<Value> = entries(Some(&log), Some(now)).iter().map(|e| e["id"].clone()).collect();
        assert_eq!(ids, [json!("new"), json!("no time")]);
        assert!(!std::fs::read_to_string(&log).unwrap().contains("\"old\""), "removed from the file too");
        assert_eq!(clear(Some(&log)), json!({"ok": true}));
        assert!(entries(Some(&log), Some(now)).is_empty());
    }

    /// Which agent takes a merge out again, from the log alone: until its work is merged, discarded or it is removed.
    #[test]
    fn a_removal_stands_until_its_agents_work_is_merged_or_gone() {
        let merge = json!({"id": "m", "action": "merge", "team": "t", "agent": "x", "restore": {"base": "main"}});
        let by = |id: &str, action: &str, more: Value| {
            let mut e = json!({"id": id, "action": action, "team": "t", "agent": "builder-4"});
            more.as_object().unwrap().iter().for_each(|(k, v)| e[k] = v.clone());
            e
        };
        let into = |id: &str, base: &str| by(id, "merge", json!({"restore": {"base": base}}));
        let start = by("r", "remove-merge", json!({"of": "m"}));
        let stopped = |why: &str| by("s", "stop_agent", json!({"reason": why}));
        let of = |later: &[Value]| {
            let all = [&[into("before", "main"), merge.clone(), start.clone()], later].concat();
            removal(&merge, &all, &undone(&all))
        };
        let on = || Removal::By("builder-4".into());
        assert_eq!(removal(&merge, std::slice::from_ref(&merge), &BTreeSet::new()), Removal::Open);
        assert_eq!(of(&[]), on());
        assert_eq!(of(&[into("d", "main")]), Removal::Done);
        assert_eq!(of(&[into("d", "other")]), Removal::Open, "main still has it");
        assert_eq!(of(&[into("d", "main"), json!({"id": "u", "action": "undo-merge", "of": "d"})]), on());
        assert_eq!(of(&[by("d", "discard", json!({}))]), Removal::Open);
        assert_eq!(of(&[by("d", "discard", json!({"ok": false}))]), on());
        assert_eq!(of(&[stopped("You removed it from the team. Its branch and files stay.")]), Removal::Open);
        assert_eq!(of(&[stopped("You stopped it. Its copy and changes stay, ready to review.")]), on());
        // Stop on the row "Added builder-4" takes it out of the team, and logs only that Undo
        let added = by("a", "add_agent", json!({}));
        assert_eq!(of(&[added.clone(), by("u", "undo", json!({"of": "a"}))]), Removal::Open);
        assert_eq!(of(&[added, by("q", "quiet", json!({})), by("u", "undo", json!({"of": "q"}))]), on());
        let other = json!({"id": "d", "action": "discard", "team": "other", "agent": "builder-4"});
        assert_eq!(of(&[other]), on(), "another team's");
        let next = json!({"id": "r2", "action": "remove-merge", "of": "m", "team": "t", "agent": "builder-5"});
        assert_eq!(of(&[by("d", "discard", json!({})), next]), Removal::By("builder-5".into()));
    }

    /// A held answer keeps its row while it can be taken back, a setting its row and outcome; a Stop is cleared.
    #[test]
    fn clear_keeps_only_what_undo_can_still_take_back() {
        let _env = lock(&ENV);
        let tmp = Temp::new();
        tmp.set_env();
        let log = tmp.0.join("actions.jsonl");
        let held = json!([{"id": "h1", "why": "draft", "to": "t1", "to_cwd": "/w", "text": "x", "at": 1.0}]);
        quiet::write_json(&quiet::path(&["held.json"]), &held).unwrap();
        let at = quiet::stamp(status::now_utc() - jiff::SignedDuration::from_hours(1));
        let row = |id: &str, action: &str, more: Value| {
            let mut e = json!({"id": id, "at": at, "action": action, "agent": "x", "team": "t", "by": "you"});
            more.as_object().unwrap().iter().for_each(|(k, v)| e[k] = v.clone());
            e
        };
        write(
            &log,
            &[
                row("held", "answer", json!({"held": "h1"})),
                row("read", "answer", json!({"held": "h0"})),
                row("set", "fix_mode", json!({"fix": "nudge", "old": "ask", "new": "off"})),
                row("o", "outcome", json!({"of": "set", "result": "fixed"})),
                row("taken", "fix_mode", json!({"fix": "compact", "old": "ask", "new": "off"})),
                row("u", "undo", json!({"of": "taken"})),
                row("failed", "fix_mode", json!({"fix": "compact", "old": "ask", "new": "off", "ok": false})),
                row("added", "add_agent", json!({"address": "t9"})),
            ],
        );
        clear(Some(&log));
        let ids = || entries(Some(&log), None).iter().map(|e| e["id"].clone()).collect::<Vec<_>>();
        assert_eq!(ids(), [json!("held"), json!("set"), json!("o")]);
        let rows = list_rows(None, "all", Some(&log), None)["rows"].clone();
        assert_eq!(
            (&rows[0]["id"], &rows[0]["outcome"], &rows[1]["id"]),
            (&json!("set"), &json!("fixed"), &json!("held"))
        );
        quiet::write_json(&quiet::path(&["held.json"]), &json!([])).unwrap(); // its agent reads the answer
        assert_eq!(list_rows(None, "all", Some(&log), None)["rows"].as_array().unwrap().len(), 1);
        assert_eq!(ids(), [json!("set"), json!("o")]);
    }

    /// "By agents" and "Show activity for" one agent.
    #[test]
    fn filters_by_agents_and_by_one_agent() {
        let tmp = Temp::new();
        let log = tmp.0.join("actions.jsonl");
        let row = |id: &str, by: &str, agent: &str| json!({"id": id, "at": "2026-12-21T11:00:00Z", "action": "finished", "agent": agent, "team": "t", "by": by});
        write(&log, &[row("a", "agent", "tester"), row("b", "you", "tester"), row("c", "agent", "builder-2")]);
        let now = Some(ts("2026-12-21T12:00:00Z"));
        let ids = |v: Value| v["rows"].as_array().unwrap().iter().map(|r| r["id"].clone()).collect::<Vec<_>>();
        assert_eq!(ids(list_rows_of(Some("t"), "agent", None, Some(&log), now)), [json!("c"), json!("a")]);
        assert_eq!(ids(list_rows_of(Some("t"), "all", Some("tester"), Some(&log), now)), [json!("b"), json!("a")]);
        assert_eq!(ids(list_rows_of(Some("t"), "agent", Some("tester"), Some(&log), now)), [json!("a")]);
    }

    /// A timed Undo says until when; past it, why it ended.
    #[test]
    fn a_timed_undo_says_until_when_and_then_why_it_ended() {
        let tmp = Temp::new();
        let log = tmp.0.join("actions.jsonl");
        let e = json!({"id": "p1", "at": "2026-12-21T11:00:00Z", "action": "practice", "agent": "Small steps",
                       "by": "you", "ok": true, "group": "g", "old": true, "new": false});
        write(&log, &[e]);
        let row = |now: &str| list_rows(None, "all", Some(&log), Some(ts(now)))["rows"][0].clone();
        let open = row("2026-12-21T12:00:00Z");
        assert_eq!((&open["undo_until"], &open["undo_ended"]), (&json!("2026-12-22T11:00:00Z"), &Value::Null));
        let late = row("2026-12-22T11:00:01Z");
        assert_eq!((&late["undo"], &late["undo_until"]), (&Value::Null, &Value::Null));
        assert_eq!(late["undo_ended"], "24 hours have passed.");
        write(
            &log,
            &[json!({"id": "c1", "at": "2026-12-21T11:00:00Z", "action": "setup", "agent": "x", "by": "assieme"})],
        );
        assert_eq!(list_rows(None, "auto", Some(&log), Some(ts("2026-12-21T12:00:00Z")))["rows"][0]["by"], "auto");
        let never = json!({"id": "s1", "at": "2026-12-21T11:00:00Z", "action": "send", "agent": "x", "by": "you"});
        write(&log, &[never]);
        assert_eq!(row("2026-12-21T12:00:00Z")["undo_ended"], Value::Null, "a row with no Undo has nothing ended");
    }

    /// An answer held for its agent has Undo until the agent reads it; Undo takes it back. Once delivered, the row
    /// says when it was read.
    #[test]
    fn a_held_answer_can_be_taken_back_until_the_agent_reads_it() {
        let _env = lock(&ENV);
        let tmp = Temp::new();
        tmp.set_env();
        let log = tmp.0.join("actions.jsonl");
        let held = |id: &str| json!([{"id": id, "why": "draft", "to": "t1", "to_cwd": "/w", "text": "x", "at": 1.0}]);
        quiet::write_json(&quiet::path(&["held.json"]), &held("h1")).unwrap();
        let answer = |id: &str, h: &str| {
            json!({"id": id, "at": "2026-12-21T11:40:00Z", "action": "hint", "agent": "reviewer", "team": "t",
                   "by": "you", "ok": true, "held": h})
        };
        write(&log, &[answer("a1", "h1")]);
        let now = Some(ts("2026-12-21T11:41:00Z"));
        let row = || list_rows(Some("t"), "all", Some(&log), now)["rows"][0].clone();
        let open = row();
        assert_eq!((&open["undo"]["label"], &open["undo_until"]), (&json!("Undo"), &Value::Null), "{open}");
        let rt = Runtime::new("t", Some(tmp.0.join("none.sock")));
        assert_eq!(undo("a1", &rt, Some(&log), now)["ok"], true);
        assert!(!quiet::is_held("h1"), "taken back");

        // it waited in a pause, and the agent's go-on joined it with others: they wait, not read yet
        let joined = json!([{"id": "j1", "from": quiet::JOINED, "team": "t", "role": "reviewer", "to_cwd": "/w"}]);
        quiet::write_json(&quiet::path(&["held.json"]), &joined).unwrap();
        write(&log, &[answer("a3", "h3")]);
        assert_eq!(row()["undo_ended"], "it was joined with reviewer's other messages.");

        // delivered at 11:41 before Undo: the row says so
        let deliver = json!({"id": "d1", "at": "2026-12-21T11:41:00Z", "action": "deliver", "agent": "reviewer",
                             "team": "t", "by": "auto"});
        write(&log, &[answer("a2", "h2"), deliver]);
        let read = list_rows(Some("t"), "all", Some(&log), Some(ts("2026-12-21T11:42:00Z")))["rows"][1].clone();
        assert_eq!(read["undo"], Value::Null);
        let at = hhmm(Some(ts("2026-12-21T11:41:00Z")));
        assert_eq!(read["undo_ended"], format!("reviewer read it at {}.", at.as_str().unwrap()));
        assert_eq!(undo("a2", &rt, Some(&log), now)["detail"], "This has already stopped.");
    }

    /// A held message names both agents, and says when it was delivered: the first delivery between the same folders.
    #[test]
    fn a_held_message_names_both_agents_and_its_end() {
        let tmp = Temp::new();
        let log = tmp.0.join("actions.jsonl");
        let held = |label: &str| {
            json!({"id": "q", "at": "2026-12-21T11:00:00Z", "action": "quiet", "agent": label, "team": "t",
                   "by": "auto", "pair": ["/w/reviewer", "/w/planner", label]})
        };
        let deliver = |at: &str, from: &str, to: &str| {
            json!({"id": at, "at": at, "action": "deliver", "agent": "x", "team": "t", "by": "auto", "to_cwd": to,
                   "from": {from: 1}})
        };
        let row = |entries: &[Value]| {
            write(&log, entries);
            let got = list_rows(Some("t"), "all", Some(&log), Some(ts("2026-12-21T15:00:00Z")));
            let row = got["rows"].as_array().unwrap().iter().find(|r| r["id"] == "q").unwrap().clone();
            assert_eq!((&row["from"], &row["held_for"]), (&json!("reviewer"), &json!("planner")), "{row}");
            row["held_until"].clone()
        };
        let label = "reviewer to planner";
        let before = deliver("2026-12-21T10:00:00Z", "/w/reviewer", "/w/planner");
        let (first, later) = ("2026-12-21T12:58:00Z", "2026-12-21T13:30:00Z");
        assert_eq!(row(&[before.clone(), held(label)]), Value::Null, "an earlier delivery is another hold's");
        assert_eq!(row(&[held("reviewer -> planner")]), Value::Null, "one turned on in Settings");
        assert_eq!(row(&[held(label), deliver(first, "/w/reviewer", "/w/tester")]), Value::Null, "another receiver");
        assert_eq!(row(&[held(label), deliver(first, "/w/tester", "/w/planner")]), Value::Null, "another sender");
        let to_planner = |at, from| deliver(at, from, "/w/planner");
        let told = [held(label), to_planner(first, "/w/reviewer"), to_planner(later, "/w/reviewer")];
        assert_eq!(row(&told), hhmm(Some(ts(first))));
        assert_eq!(
            row(&[held(label), to_planner(first, "/w/reviewer/src")]),
            hhmm(Some(ts(first))),
            "from a subfolder"
        );
        write(&log, &[before]);
        let other = &list_rows(Some("t"), "all", Some(&log), Some(ts("2026-12-21T15:00:00Z")))["rows"][0];
        assert!(other.get("held_until").is_none_or(Value::is_null) && other.get("from").is_none(), "{other}");
        assert!(other.get("count").is_none(), "{other}");
    }

    /// Only while a routine message for its receiver is held does a held-notes row offer to deliver it: again for the
    /// next one, after a first delivery.
    #[test]
    fn a_held_notes_row_says_whether_a_message_waits_now() {
        let _env = lock(&ENV);
        let tmp = Temp::new();
        tmp.set_env();
        let log = tmp.0.join("actions.jsonl");
        let label = "reviewer to planner";
        write(
            &log,
            &[
                json!({"id": "q", "at": "2026-12-21T11:00:00Z", "action": "quiet", "agent": label, "team": "t",
                       "by": "auto", "pair": ["/w/reviewer", "/w/planner", label]}),
                json!({"id": "d", "at": "2026-12-21T12:00:00Z", "action": "deliver", "agent": "planner", "team": "t",
                       "by": "auto", "to_cwd": "/w/planner", "from": {"/w/reviewer": 1}}),
            ],
        );
        let waiting = |held: Value| {
            quiet::write_json(&quiet::path(&["held.json"]), &held).unwrap();
            let got = list_rows(Some("t"), "all", Some(&log), Some(ts("2026-12-21T15:00:00Z")));
            let rows = got["rows"].as_array().unwrap();
            assert!(rows.iter().find(|r| r["id"] == "d").unwrap().get("waiting").is_none(), "no held-notes row");
            rows.iter().find(|r| r["id"] == "q").unwrap()["waiting"].clone()
        };
        let note = |to: &str| json!({"to": "t1", "to_cwd": to, "text": "x", "at": 1.0});
        assert_eq!(waiting(json!([])), false, "delivered");
        assert_eq!(waiting(json!([note("/w/planner")])), true, "the next one");
        assert_eq!(waiting(json!([note("/w/tester")])), false, "for another agent");
        let mut draft = note("/w/planner");
        draft["why"] = json!("draft");
        assert_eq!(waiting(json!([draft])), false, "it waits for the person's own text, with its own bar");
    }

    /// What the log entries of a merge, an answer and the like say of themselves reaches the row, and a row written
    /// before they did lists as it was.
    #[test]
    fn a_row_has_the_facts_its_entry_kept() {
        let tmp = Temp::new();
        let log = tmp.0.join("actions.jsonl");
        let merge = |id: &str| {
            json!({"id": id, "at": "2026-12-21T11:00:00Z", "action": "merge", "agent": "dev", "team": "t",
                   "title": "You merged dev's “Retry” into main"})
        };
        let facts = json!({"task": "Retry", "files": 2, "file": "a.ts", "base": "main", "actor": "planner",
                           "host": "GitHub", "no_tests": "No tests ran: none were found.", "said": "Postgres"});
        let mut full = merge("new");
        full.as_object_mut().unwrap().extend(facts.as_object().unwrap().clone());
        write(&log, &[merge("old"), full]);
        let rows = list_rows(Some("t"), "all", Some(&log), Some(ts("2026-12-21T12:00:00Z")))["rows"].clone();
        for (k, v) in facts.as_object().unwrap() {
            assert_eq!(&rows[0][k], v, "{k}");
            assert!(rows[1].get(k).is_none(), "{k}: {}", rows[1]);
        }
        assert_eq!(rows[1]["title"], "You merged dev's “Retry” into main");
    }

    /// The log keeps only which finding and which decision: their words come from the findings and the team brief, and
    /// go with them.
    #[test]
    fn a_check_and_a_decision_take_their_words_from_where_they_are_kept() {
        let _env = lock(&ENV);
        let tmp = Temp::new();
        tmp.set_env();
        let log = tmp.0.join("actions.jsonl");
        let found = json!({"title": "Retries never stop", "priority": "medium", "file": "retry.py", "line": 41,
                           "explanation": "They go on."});
        std::fs::write(tmp.0.join("retry.py"), "x\n").unwrap();
        let before = ts("2026-12-21T10:00:00Z");
        crate::findings::report("t", "builder", &[&tmp.0.to_string_lossy()], &found, Some(before)).unwrap();
        let brief = crate::brief::add("t", "planner", "Where?", "In one file", &[], "agent", None).unwrap().unwrap();
        let check = |id: &str, finding: i64, at: &str| {
            json!({"id": id, "at": at, "action": "finding", "agent": "reviewer", "team": "t", "by": "agent",
                   "finding": finding, "result": "confirmed"})
        };
        let decided = |id: &str, decision: &Value| {
            json!({"id": id, "at": "2026-12-21T11:00:00Z", "action": "decision", "agent": "planner", "team": "t",
                   "by": "agent", "title": "planner decided without asking you", "decision": decision})
        };
        write(
            &log,
            &[
                check("earlier", 1, "2026-12-21T09:00:00Z"), // another finding 1, of the team that had this name before
                check("gone", 7, "2026-12-21T11:00:00Z"),
                decided("lost", &json!("no-such-decision")),
                decided("kept", &brief["decisions"][0]["id"]),
                check("f", 1, "2026-12-21T11:00:00Z"),
            ],
        );
        let rows = list_rows(Some("t"), "all", Some(&log), Some(ts("2026-12-21T12:00:00Z")))["rows"].clone();
        let ids: Vec<_> = rows.as_array().unwrap().iter().map(|r| r["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["f", "kept", "lost"], "{rows}");
        assert_eq!((&rows[0]["kind"], &rows[0]["agent"]), (&json!("finding"), &json!("reviewer")));
        let shown = json!({"title": "Retries never stop", "priority": "medium", "file": "retry.py", "line": 41,
                           "result": "confirmed"});
        assert_eq!(rows[0]["finding"], shown);
        assert_eq!(rows[1]["decision"], "In one file");
        assert!(rows[2].get("decision").is_none(), "{rows}");
    }

    /// "About one agent" has the messages it sent and those held for it, which name both agents.
    #[test]
    fn an_agents_rows_include_the_messages_held_from_and_for_it() {
        let tmp = Temp::new();
        let log = tmp.0.join("actions.jsonl");
        let label = "reviewer to planner";
        let held = json!({"id": "q", "at": "2026-12-21T11:00:00Z", "action": "quiet", "agent": label, "team": "t",
                          "by": "auto", "pair": ["/w/reviewer", "/w/planner", label]});
        write(&log, &[held]);
        let of = |agent: &str| {
            let now = Some(ts("2026-12-21T12:00:00Z"));
            list_rows_of(Some("t"), "all", Some(agent), Some(&log), now)["rows"].as_array().unwrap().len()
        };
        assert_eq!((of("reviewer"), of("planner"), of("tester")), (1, 1, 0));
    }

    #[test]
    fn stop_on_an_added_agent_says_what_it_ends() {
        let asked = confirm(&json!({"action": "add_agent", "agent": "builder-4"}));
        assert_eq!(asked.unwrap(), "This ends `builder-4` and its current work. Its branch and files stay.");
    }

    /// A start's rows keep how many agents or rules they are about.
    #[test]
    fn a_start_row_keeps_its_count() {
        let tmp = Temp::new();
        let log = tmp.0.join("actions.jsonl");
        write(
            &log,
            &[json!({"id": "s", "at": "2026-12-21T11:00:00Z", "action": "start_copies", "team": "t", "count": 2})],
        );
        assert_eq!(list_rows(Some("t"), "all", Some(&log), Some(ts("2026-12-21T12:00:00Z")))["rows"][0]["count"], 2);
    }
}
