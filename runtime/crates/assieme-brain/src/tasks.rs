//! The task board: what a team is doing, as cards in To do, Doing, Review and Done.
//!
//! A card's status is said, never guessed: an agent says it through the MCP server, the person moves the card, or the
//! brain acts on a fact it has about the branch (merged, discarded, not merged yet). One exception: the team's own first
//! card starts in Doing, as its agent starts with it. Its `note` is its creator's; what
//! its agent or Assieme says of it is `said`. Kept in one small file, like reports, so it survives a brain restart.
use crate::fixes::{self, obj};
use crate::live::{self, Record};
use crate::prelude::*;
use crate::quiet;
use crate::server::{Method, on_all};
use crate::util::{lines, lock, text, words};
use crate::{budget, findings};
use serde_json::json;

const STATUSES: [&str; 4] = ["todo", "doing", "review", "done"];
const MAX_TITLE: usize = 120;
const MAX_NOTE: usize = 2000;
const MAX_SAID: usize = 200;
const MAX_CARDS: usize = 200;
/// How the line a merge writes on a card starts; the Board reads "Merged at …" from it.
const MERGED_INTO: &str = "merged into ";
const SETTLED_S: i64 = 30; // a finished agent's result can still be on its way to a teammate
const MAX_SUGGESTED: usize = 6; // the Task page shows a row of chips
static WRITE: Mutex<()> = Mutex::new(()); // the brain serves each call on its own thread

/// An agent's terminal address -> (team, role, its row).
pub type Me = dyn Fn(&str) -> Option<(String, String, Value)> + Send + Sync;

fn all() -> Map<String, Value> {
    obj(quiet::read_json(&quiet::path(&["tasks.json"]), json!({})))
}

fn of(all: &Map<String, Value>, team: &str) -> Value {
    match all.get(team) {
        Some(b) if b["cards"].is_array() && b["next"].is_i64() => b.clone(),
        _ => json!({"title": "", "next": 1, "cards": []}),
    }
}

pub fn board(team: &str) -> Value {
    of(&all(), team)
}

/// Today's cards that `role` gave to teammates, newest first; those of one minute together, as (time, [(teammate,
/// title)]). A cleared card counts too: giving it out took place.
pub fn given_out(team: &str, role: &str, now: Timestamp) -> Vec<(Timestamp, Vec<(String, String)>)> {
    let day = |t: Timestamp| t.to_zoned_datetime(jiff::tz::TimeZone::system()).date();
    let mut by_minute: BTreeMap<i64, (Timestamp, Vec<(String, String)>)> = BTreeMap::new();
    for c in board(team)["cards"].as_array().into_iter().flatten() {
        let to = s_of(c, "role");
        let Some(at) = c["ms"].as_i64().and_then(|ms| Timestamp::from_millisecond(ms).ok()) else { continue };
        if c["by"] != role || to.is_empty() || to == role || day(at) != day(now) {
            continue;
        }
        let step = by_minute.entry(at.as_second() / 60).or_insert((at, vec![]));
        step.0 = step.0.max(at);
        step.1.push((to.into(), s_of(c, "title").into()));
    }
    by_minute.into_values().rev().collect()
}

/// Change one team's board. Nothing is written when the change fails, or changes nothing.
fn edit<T>(team: &str, change: impl FnOnce(&mut Value) -> Result<T, BrainError>) -> Result<T, BrainError> {
    let _one = lock(&WRITE);
    let mut everything = all();
    let mut b = of(&everything, team);
    let got = change(&mut b)?;
    if everything.get(team) != Some(&b) {
        everything.insert(team.into(), b);
        quiet::write_json(&quiet::path(&["tasks.json"]), &Value::Object(everything))
            .map_err(|e| BrainError::new(e.to_string()))?;
    }
    Ok(got)
}

fn ms(now: Option<Timestamp>) -> i64 {
    now.unwrap_or_else(Timestamp::now).as_millisecond()
}

fn card<'a>(b: &'a mut Value, id: &str) -> Result<&'a mut Value, BrainError> {
    let want = id.trim().trim_start_matches('#');
    let cards = b["cards"].as_array_mut().into_iter().flatten();
    cards.into_iter().find(|c| c["id"] == want).ok_or_else(|| BrainError::new(format!("No task {id} on this board.")))
}

/// One line of at most `n` characters; a longer one ends in "…".
fn clip(text: &str, n: usize) -> String {
    let line = words(text).join(" ");
    if line.chars().count() <= n {
        return line;
    }
    let kept: String = line.chars().take(n - 1).collect();
    format!("{}…", kept.trim_end())
}

/// The creator's notes, as typed: refused when too long, never cut.
fn note_of(text: &str) -> Result<&str, BrainError> {
    let note = text.trim();
    if note.chars().count() > MAX_NOTE {
        return Err(BrainError::new("Notes can have up to 2,000 characters."));
    }
    Ok(note)
}

/// Every status change. `finished_ms`: when the card's work was finished, so when it entered Review or Done.
/// `closed_ms`, which only [`Board::r#move`] sets, and `cleared` ([`remove`]) end with Done.
fn set_status(c: &mut Value, status: &str, now: Option<Timestamp>) {
    if c["status"] == status {
        return;
    }
    let finished = |s: &Value| s == "review" || s == "done";
    let was = finished(&c["status"]);
    (c["status"], c["moved_ms"]) = (json!(status), json!(ms(now)));
    if !finished(&c["status"]) {
        drop_keys(c, &["finished_ms"]);
    } else if !was {
        c["finished_ms"] = json!(ms(now));
    }
    if status != "done" {
        drop_keys(c, &["closed_ms", "cleared"]);
    }
}

fn drop_keys(c: &mut Value, keys: &[&str]) {
    c.as_object_mut().into_iter().for_each(|o| keys.iter().for_each(|k| drop(o.remove(*k))));
}

/// "From this project's Board": open cards (To do and Doing) of every team that worked in `project`, newest first.
pub fn for_project(project: &str, teams: &Path) -> Value {
    let want = quiet::real(project);
    let mut out: Vec<(i64, Value)> = vec![];
    for (team, b) in all() {
        let file = crate::newteam::team_folder(teams, &team)
            .and_then(|f| std::fs::read_to_string(f.join("team.toml")).map_err(|e| BrainError::new(e.to_string())))
            .unwrap_or_default();
        let saved = file.parse::<toml::Table>().ok().and_then(|t| t.get("project")?.as_str().map(quiet::real));
        if saved.as_deref() != Some(want.as_str()) {
            continue;
        }
        for c in b["cards"].as_array().into_iter().flatten().filter(|c| c["status"] == "todo" || c["status"] == "doing")
        {
            out.push((c["ms"].as_i64().unwrap_or(0), json!({"id": c["id"], "title": c["title"], "team": team})));
        }
    }
    out.sort_by_key(|(ms, _)| -ms);
    json!({"cards": out.into_iter().map(|(_, c)| c).take(MAX_SUGGESTED).collect::<Vec<_>>()})
}

/// A new team's board: empty, titled with the first sentence of its task.
pub fn fresh(team: &str, task: &str) {
    let line = lines(task.trim()).first().map_or("", |l| l.trim());
    // up to the first space that follows . ! or ?
    let end = line
        .char_indices()
        .zip(line.chars().skip(1))
        .find(|((_, a), b)| ".!?".contains(*a) && b.is_whitespace())
        .map_or(line.len(), |((i, a), _)| i + a.len_utf8());
    let title = clip(line[..end].trim_end_matches('.'), MAX_TITLE);
    // its cards are numbered from 1 again: a message that waits is about none of them
    take_messages(team, None);
    let _ = edit(team, |b| {
        *b = json!({"title": title, "next": 1, "cards": []});
        Ok(())
    });
}

/// A new card.
pub fn add(team: &str, title: &str, role: Option<&str>, by: &str, now: Option<Timestamp>) -> Result<Value, BrainError> {
    add_noted(team, title, role, by, "", now)
}

fn add_noted(
    team: &str,
    title: &str,
    role: Option<&str>,
    by: &str,
    note: &str,
    now: Option<Timestamp>,
) -> Result<Value, BrainError> {
    let (title, note) = (clip(title, MAX_TITLE), note_of(note)?);
    if title.is_empty() {
        return Err(BrainError::new("Say what needs doing."));
    }
    edit(team, |b| {
        if b["cards"].as_array().into_iter().flatten().filter(|c| c["cleared"] != true).count() >= MAX_CARDS {
            return Err(BrainError::new("This board is full. Remove some finished cards first."));
        }
        let c = json!({"id": b["next"].to_string(), "title": title, "role": role.filter(|r| !r.is_empty()), "status": "todo", "by": by,
                       "note": note, "said": "", "needs_you": false, "ms": ms(now), "moved_ms": ms(now)});
        b["next"] = json!(b["next"].as_i64().unwrap_or(1) + 1);
        b["cards"].as_array_mut().into_iter().for_each(|cards| cards.push(c.clone()));
        Ok(c)
    })
}

/// The team's task as its first card, for its lead to move: a team started again with the same task, whose card is
/// still open, keeps that card instead of getting a second. `own` marks it as the team's own task. `doing`: its lead
/// starts on it now; one that waits for a sign-in or Docker has it in To do.
pub fn add_once(team: &str, title: &str, role: Option<&str>, doing: bool) -> Result<Value, BrainError> {
    let want = clip(title, MAX_TITLE);
    let open = board(team)["cards"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|c| c["title"] == want.as_str() && c["status"] != "done")
        .cloned();
    open.map_or_else(
        || {
            let made = add(team, title, role, "you", None)?;
            edit(team, |b| {
                let c = card(b, s_of(&made, "id"))?;
                c["own"] = json!(true);
                if doing {
                    set_status(c, "doing", None);
                }
                Ok(c.clone())
            })
        },
        Ok,
    )
}

/// The agent's own part of a First task given to several agents at once ("…by your name: builder-1 wrap.js,
/// builder-2 csv.js"): what follows its name up to the next comma, semicolon or line, after the words before the colon.
fn part_for(task: &str, role: &str) -> Option<String> {
    let named = regex::Regex::new(&format!(r"(?:^|[^A-Za-z0-9-])({})(?:[^A-Za-z0-9-]|$)", regex::escape(role))).ok()?;
    let start = named.captures(task)?.get(1)?.start();
    let rest = &task[start..];
    let part = rest[..rest.find([',', ';', '\n']).unwrap_or(rest.len())].trim().trim_end_matches('.');
    // a list is what is split; a name followed only by a comma ("builder-1, fix login") is not a part
    if part == role || !task.contains([',', ';', '\n']) {
        return None;
    }
    let lead = task[..start].find(':').map(|i| task[..i].trim()).filter(|l| !l.is_empty());
    Some(lead.map_or_else(|| part.to_string(), |l| format!("{l}: {part}")))
}

/// Add agent's First task as its card. Given to several agents at once, each card holds that agent's own part; a text
/// that can't be split is one card they share, nobody's in particular, that any of them moves.
pub fn add_for(team: &str, task: &str, role: &str) -> Result<Value, BrainError> {
    if let Some(part) = part_for(task, role) {
        return add(team, &part, Some(role), "you", None);
    }
    let want = clip(task, MAX_TITLE);
    let shared = edit(team, |b| {
        let open = b["cards"]
            .as_array_mut()
            .into_iter()
            .flatten()
            .find(|c| c["title"] == want.as_str() && c["status"] == "todo");
        Ok(open.map(|c| {
            if c["role"] != role {
                c["role"] = Value::Null;
            }
            c.clone()
        }))
    })?;
    shared.map_or_else(|| add(team, task, Some(role), "you", None), Ok)
}

/// Set a card's status. `said` None keeps the line it has.
pub fn r#move(
    team: &str,
    id: &str,
    status: &str,
    said: Option<&str>,
    needs_you: bool,
    now: Option<Timestamp>,
) -> Result<Value, BrainError> {
    if !STATUSES.contains(&status) {
        return Err(BrainError::new(format!("status is one of: {}.", STATUSES.join(", "))));
    }
    edit(team, |b| {
        let c = card(b, id)?;
        let stays_done = c["status"] == "done" && status == "done";
        set_status(c, status, now);
        c["needs_you"] = json!(needs_you);
        if let Some(line) = said {
            c["said"] = json!(clip(line, MAX_SAID));
        }
        drop_keys(c, &["was", "discard"]); // said again since the merge or discard: an undo no longer moves it
        if !stays_done && !c["merge"].is_null() {
            drop_keys(c, &["merge"]); // more work on it, that no merge has yet
            if said.is_none() && s_of(c, "said").starts_with(MERGED_INTO) {
                c["said"] = json!("");
            }
        }
        if said.is_none() && s_of(c, "said") == COMMITTED && status != "review" {
            c["said"] = json!(""); // back in work
        }
        Ok(c.clone())
    })
}

/// How long the person's change to a card can be undone: as long as its toast with Undo shows.
const UNDO_MS: i64 = 30_000;

/// The person's change to a card; once it worked, the card as it was is kept for Undo (the last change only).
fn undoable<T>(team: &str, id: &str, change: impl FnOnce() -> Result<T, BrainError>) -> Result<T, BrainError> {
    let before = card(&mut board(team), id)?.clone();
    let got = change()?;
    let key = before["id"].as_str().unwrap_or("").to_string();
    let _ = edit(team, |b| {
        if !b["undo"].is_object() {
            b["undo"] = json!({});
        }
        b["undo"][key] = json!({"card": before, "ms": ms(None)});
        Ok(())
    }); // the change stands even if its Undo can't be kept
    Ok(got)
}

/// An agent wrote the card, or its finding has a newer one: the person's last change to it can no longer be taken back.
pub(crate) fn forget_undo(team: &str, id: &str) {
    let _ = edit(team, |b| {
        if let Some(u) = b["undo"].as_object_mut() {
            u.remove(id.trim().trim_start_matches('#'));
        }
        Ok(())
    });
}

/// Put the card back as it was before the person's last change to it: (the card now, the card it replaced, if any,
/// whether that change took back the message about it).
fn restore(team: &str, id: &str, now: Option<Timestamp>) -> Result<(Value, Option<Value>, bool), BrainError> {
    edit(team, |b| {
        let id = id.trim().trim_start_matches('#');
        let kept = b["undo"].as_object_mut().and_then(|u| u.remove(id));
        let Some(kept) = kept.filter(|k| ms(now) - k["ms"].as_i64().unwrap_or(0) <= UNDO_MS) else {
            return Err(BrainError::new("This change can no longer be undone."));
        };
        let mut was = kept["card"].clone();
        let cards = b["cards"].as_array_mut().ok_or_else(|| BrainError::new("This board is damaged."))?;
        let replaced = match cards.iter_mut().find(|c| c["id"] == id) {
            Some(c) => {
                if c["role"] == was["role"] && c["told_ms"].is_i64() {
                    was["told_ms"] = c["told_ms"].clone(); // its agent got the message since
                }
                Some(std::mem::replace(c, was.clone()))
            }
            None => {
                cards.push(was.clone());
                None
            }
        };
        Ok((was, replaced, kept["waited"] == true))
    })
}

/// Undo the person's last change to a card, within `UNDO_MS`.
pub fn undo(team: &str, id: &str, now: Option<Timestamp>) -> Result<Value, BrainError> {
    restore(team, id, now).map(|(was, ..)| shown(&was))
}

/// The person's Edit…: a new title or note; None keeps it.
pub fn change(team: &str, id: &str, title: Option<&str>, note: Option<&str>) -> Result<Value, BrainError> {
    if title.is_some_and(|t| clip(t, MAX_TITLE).is_empty()) {
        return Err(BrainError::new("Say what needs doing."));
    }
    let note = note.map(note_of).transpose()?;
    undoable(team, id, || {
        edit(team, |b| {
            let c = card(b, id)?;
            if let Some(t) = title {
                c["title"] = json!(clip(t, MAX_TITLE));
            }
            if let Some(n) = note {
                c["note"] = json!(n);
            }
            Ok(shown(c))
        })
    })
}

/// Take a card off the board. A finished one stays in the file as `cleared`: the team's progress still counts it, and an
/// undone merge brings it back.
pub fn remove(team: &str, id: &str) -> Result<Value, BrainError> {
    undoable(team, id, || {
        edit(team, |b| {
            let c = card(b, id)?;
            if c["status"] == "done" {
                c["cleared"] = json!(true);
                return Ok(json!({"ok": true}));
            }
            let id = c["id"].clone();
            b["cards"].as_array_mut().into_iter().for_each(|cards| cards.retain(|c| c["id"] != id));
            Ok(json!({"ok": true}))
        })
    })
}

/// What the brain knows about a branch. The merge or discard stands even if the card can't be saved.
fn fact(team: &str, change: impl Fn(&mut Value)) {
    let _ = edit(team, |b| {
        b["cards"].as_array_mut().into_iter().flatten().for_each(change);
        Ok(())
    });
}

/// The title of this agent's one card that `pick` keeps; None for several, as no one card is meant then.
fn only(team: &str, role: &str, pick: impl Fn(&Value) -> bool) -> Option<String> {
    let b = board(team);
    let mut mine = b["cards"].as_array().into_iter().flatten().filter(|c| c["role"] == role && pick(c));
    let title = mine.next()?["title"].as_str()?.to_string();
    mine.next().is_none().then_some(title)
}

/// The task whose work is being merged or finished: the card `merged` moves.
pub fn in_hand(team: &str, role: &str) -> Option<String> {
    only(team, role, |c| c["status"] == "doing" || c["status"] == "review")
}

/// The task an agent's "done" report is about: the card it moved to Done in the last 5 minutes, else the one in hand,
/// else its only one in To do.
pub fn finishing(team: &str, role: &str, now: Option<Timestamp>) -> Option<String> {
    let just = ms(now) - 5 * 60_000;
    only(team, role, |c| c["status"] == "done" && c["moved_ms"].as_i64().unwrap_or(0) >= just)
        .or_else(|| in_hand(team, role))
        .or_else(|| only(team, role, |c| c["status"] == "todo"))
}

/// Review merged this agent's branch: its cards in Doing and Review are done. `undo` names the merge, also on its cards
/// that were in Done already.
pub fn merged(team: &str, role: &str, base: &str, undo: &str, now: Option<Timestamp>) {
    fact(team, |c| {
        if c["role"] == role && (c["status"] == "doing" || c["status"] == "review") {
            c["was"] = json!([c["status"], c["said"]]);
            (c["merge"], c["said"]) = (json!(undo), json!(format!("{MERGED_INTO}{base}")));
            c["needs_you"] = json!(false);
            drop_keys(c, &["discard"]); // `was` is this merge's now
            set_status(c, "done", now);
        } else if c["role"] == role && c["status"] == "done" && c["merge"].is_null() {
            c["merge"] = json!(undo);
        }
    });
}

pub fn unmerged(team: &str, undo: &str, now: Option<Timestamp>) {
    fact(team, |c| {
        if c["merge"] == undo {
            if c["was"].is_array() {
                let was = c["was"].take();
                c["said"] = was[1].clone();
                set_status(c, was[0].as_str().unwrap_or("review"), now);
            }
            drop_keys(c, &["was", "merge"]);
        }
    });
}

/// Between turns or stopped, and not paused: a paused agent is idle too, and has more to do.
fn at_rest(p: &Value) -> bool {
    [crate::panes::IDLE, crate::panes::EXITED].contains(&s_of(p, "state"))
        && p["paused_by_fix"] != true
        && p["fix"]["budget"].is_null()
}

const COMMITTED: &str = "Committed. Ready to review.";

/// The agent finished after a commit made since its card was made or last moved: that card is in Review, whether or not
/// it said so (row 63). One commit finishes one card: its only open one, or its only one in Doing, unless another card
/// of its was finished since the commit. Whether one moved.
pub fn committed(team: &str, role: &str, commit_ms: i64, now: Option<Timestamp>) -> bool {
    edit(team, |b| {
        let mut mine: Vec<&mut Value> =
            b["cards"].as_array_mut().into_iter().flatten().filter(|c| c["role"] == role).collect();
        // a commit's time is in whole seconds
        if mine.iter().any(|c| c["finished_ms"].as_i64().is_some_and(|at| at / 1000 >= commit_ms / 1000)) {
            return Ok(false);
        }
        mine.retain(|c| c["status"] == "todo" || c["status"] == "doing");
        if mine.len() > 1 {
            mine.retain(|c| c["status"] == "doing");
        }
        let [c] = mine.as_mut_slice() else { return Ok(false) };
        if c["moved_ms"].as_i64().unwrap_or(0) > commit_ms {
            return Ok(false);
        }
        (c["said"], c["needs_you"]) = (json!(COMMITTED), json!(false));
        set_status(c, "review", now);
        Ok(true)
    })
    .unwrap_or(false)
}

/// The whole team has finished: a read-only agent's only open card, which it worked on since the card was last moved, is
/// done, as it has no commit to review. While a teammate works it can still get more to do.
pub fn read_only_finished(team: &str, panes: &[Value], now: Timestamp) {
    let settled = |p: &Value| {
        [crate::panes::IDLE, crate::panes::EXITED].contains(&s_of(p, "state"))
            && p["briefed"] != false
            && p["paused_by_fix"] != true
            && p["waiting"].is_null()
            && p["since_s"].as_i64().is_none_or(|s| s >= SETTLED_S)
    };
    if !panes.iter().all(settled) {
        return;
    }
    let open = |c: &Value| c["status"] == "todo" || c["status"] == "doing";
    for p in panes.iter().filter(|p| p["edits"] == false && p["state"] == crate::panes::IDLE) {
        let (role, Some(since)) = (s_of(p, "role"), p["since_s"].as_i64()) else { continue };
        let last = now.as_millisecond() - since * 1000;
        let ready = |c: &Value| open(c) && c["needs_you"] != true && c["moved_ms"].as_i64().unwrap_or(0) < last;
        if only(team, role, open).is_none() || only(team, role, ready).is_none() {
            continue;
        }
        fact(team, |c| {
            if c["role"] == role && ready(c) {
                (c["said"], c["needs_you"]) = (json!("Finished. No changes to review."), json!(false));
                set_status(c, "done", Some(now));
            }
        });
    }
}

/// Review discarded this agent's branch: its cards in Doing and Review are to do again, and so are those in Done that
/// are in `fixes` (the cards of findings) and that no merge has. `undo` names the discard, when it can be undone.
pub fn discarded(team: &str, role: &str, undo: Option<&str>, fixes: &[String], now: Option<Timestamp>) {
    let lost =
        |c: &Value| c["status"] == "done" && c["merge"].is_null() && fixes.iter().any(|id| c["id"] == id.as_str());
    fact(team, |c| {
        if c["role"] == role && (c["status"] == "doing" || c["status"] == "review" || lost(c)) {
            drop_keys(c, &["was", "discard"]);
            if let Some(undo) = undo {
                (c["was"], c["discard"]) = (c.clone(), json!(undo));
            }
            (c["said"], c["needs_you"]) = (json!("Its work was discarded."), json!(false));
            set_status(c, "todo", now);
            c["discarded_ms"] = json!(ms(now));
        }
    });
}

/// The discard is undone: its cards that nobody changed since are as they were before it.
pub fn undiscarded(team: &str, undo: &str, now: Option<Timestamp>) {
    fact(team, |c| {
        if c["discard"] != undo {
            return;
        }
        let was = c["was"].take();
        drop_keys(c, &["was", "discard"]);
        if c["status"] != "todo" || c["role"] != was["role"] {
            return;
        }
        set_status(c, s_of(&was, "status"), now);
        for k in ["said", "needs_you", "finished_ms", "closed_ms", "discarded_ms"] {
            match was.get(k) {
                Some(v) => c[k] = v.clone(),
                None => drop_keys(c, &[k]),
            }
        }
    });
}

fn shown(c: &Value) -> Value {
    let mut out: Map<String, Value> = ["id", "title", "role", "status", "by", "note", "needs_you"]
        .iter()
        .map(|k| (k.to_string(), c[*k].clone()))
        .collect();
    out.insert("said".into(), json!(s_of(c, "said")));
    out.insert("moved_s".into(), json!(((ms(None) - c["moved_ms"].as_i64().unwrap_or(0)) / 1000).max(0)));
    for k in ["own", "cleared"].into_iter().filter(|k| c[*k] == true) {
        out.insert(k.into(), json!(true));
    }
    Value::Object(out)
}

fn s_of<'a>(c: &'a Value, k: &str) -> &'a str {
    c[k].as_str().unwrap_or("")
}

/// What happened when the Board told an agent of a card, in the app's words.
#[derive(serde::Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Told {
    Now,
    UnsentText,
    Question,
    Brief,
    Paused,
    NoBrief,
    NotRunning,
    Nobody,
}

/// What became of telling the card's agent, `live` or not. Only that it was told is kept (`told_ms`); until then it is
/// where the message waits now, and one that waits nowhere, or for an agent that stopped, was not told.
pub fn told(team: &str, c: &Value, live: bool) -> Told {
    let Some(role) = c["role"].as_str().filter(|r| !r.is_empty()) else { return Told::Nobody };
    if c["told_ms"].is_i64() {
        return Told::Now;
    }
    if !live {
        return Told::NotRunning;
    }
    let id = s_of(c, "id");
    if budget::keeps_card(team, id) || fixes::keeps_card(team, role, id) {
        return Told::Paused;
    }
    match quiet::of_card(team, id) {
        Some(_) if budget::is_paused(team, role) || fixes::is_paused(team, role) => Told::Paused, // it goes there next
        Some(n) if quiet::is_question(&n) => Told::Question,
        Some(n) if quiet::is_for_brief(&n) => Told::Brief,
        Some(_) => Told::UnsentText,
        None => Told::NotRunning,
    }
}

/// The message about these cards went in: their agent is told.
pub fn reached(team: &str, cards: &[impl AsRef<str>], now: Option<Timestamp>) {
    if cards.is_empty() {
        return;
    }
    fact(team, |c| {
        if cards.iter().any(|id| c["id"] == id.as_ref()) {
            c["told_ms"] = json!(ms(now));
        }
    });
}

/// Takes back what waits to tell an agent of this card, or of any (None), wherever it waits.
fn take_messages(team: &str, id: Option<&str>) -> bool {
    [quiet::take_card, budget::take_card, fixes::take_card].map(|take| take(team, id)).contains(&true)
}

/// Takes the message about this card back, if it still waits: its agent never gets it, and Undo sends it again.
fn taken_back(team: &str, id: &str) -> bool {
    let id = id.trim().trim_start_matches('#');
    let got = take_messages(team, Some(id));
    if got {
        let _ = edit(team, |b| {
            if b["undo"][id].is_object() {
                b["undo"][id]["waited"] = json!(true);
            }
            Ok(())
        });
    }
    got
}

/// Given to `role`, this open card leaves the agent that has it.
fn left(c: &Value, role: Option<&str>) -> bool {
    c["status"] != "done" && !s_of(c, "role").is_empty() && c["role"].as_str() != role
}

const TOLD: &str = "New task, card {id} on the board: {title}\n\nCall set_task when you start it (doing) and when it is committed and ready to look at (review).";

/// The team boards: each card joined with what is true right now about its agent and branch.
pub struct Board {
    pub(crate) brain: Arc<Brain>,
    pub(crate) reviews: Arc<Review>,
    pub(crate) me: Box<Me>,
    pub(crate) rt: Runtime,
}

impl Board {
    pub fn new(brain: Arc<Brain>, reviews: Arc<Review>, me: Box<Me>) -> Board {
        Board { brain, reviews, me, rt: Runtime::new("assieme", None) }
    }

    fn who(&self, address: &str) -> Result<(String, String), BrainError> {
        (self.me)(address)
            .map(|(team, role, _)| (team, role))
            .ok_or_else(|| BrainError::new("This terminal is not an agent of an Assieme team."))
    }

    pub fn get(&self, team: &str) -> Result<Value, BrainError> {
        let built = self.brain.map(team)?;
        let panes = built["panes"].as_array().cloned().unwrap_or_default();
        self.finished_to_review(team, &panes);
        let b = board(team);
        let doing = |c: &Value| c["status"] == "doing" && !s_of(c, "role").is_empty();
        let any_doing = b["cards"].as_array().is_some_and(|cards| cards.iter().any(doing));
        let waiting = if any_doing { self.reviews.waiting() } else { vec![] };
        let cards: Vec<Value> = b["cards"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|c| {
                let mut c = shown(c);
                let pane = panes.iter().find(|p| !c["role"].is_null() && p["role"] == c["role"]);
                if let Some(p) = pane.filter(|_| c["status"] == "doing") {
                    c["agent"] = json!(
                        ["role", "state", "since_s", "detail", "fix", "reachable", "key", "asks_permission"]
                            .iter()
                            .map(|k| (*k, p[*k].clone()))
                            .collect::<BTreeMap<_, _>>()
                    );
                }
                if let Some(role) = c["role"].as_str().filter(|r| !r.is_empty()).map(String::from) {
                    if c["status"] == "review" {
                        c["branch"] = json!(self.reviews.card(team, &role));
                    } else if c["status"] == "doing" {
                        let row = waiting.iter().find(|w| w["team"] == team && w["role"] == role.as_str());
                        c["branch"] = json!(row.and_then(|w| self.doing_branch(team, &role, w)));
                    }
                }
                c
            })
            .collect();
        Ok(json!({"team": team, "title": b["title"], "cards": cards, "spend": built["spend"],
                  "spend_ready": built.get("spend_ready").unwrap_or(&json!(true))}))
    }

    /// `Review::card` of an agent still at work, read again only once `row`, its line in the review list, has changed: ten
    /// reads take over a second, and the Board asks every 5 s. shortcut: `tests` and `notes` can be as old as its last
    /// commit; read them as Review does if a card in Doing ever shows them.
    fn doing_branch(&self, team: &str, role: &str, row: &Value) -> Option<Value> {
        static READ: Mutex<BTreeMap<(String, String), (Value, Value)>> = Mutex::new(BTreeMap::new());
        let key = (team.to_string(), role.to_string());
        let kept = lock(&READ).get(&key).filter(|(seen, _)| seen == row).map(|(_, branch)| branch.clone());
        kept.or_else(|| {
            let branch = self.reviews.card(team, role)?;
            lock(&READ).insert(key, (row.clone(), branch.clone()));
            Some(branch)
        })
    }

    /// Cards of agents that committed and finished go to Review, as their branch shows (row 63); those of read-only
    /// agents go to Done.
    pub(crate) fn finished_to_review(&self, team: &str, panes: &[Value]) {
        let cards = board(team)["cards"].as_array().cloned().unwrap_or_default();
        let open: BTreeSet<&str> = cards
            .iter()
            .filter(|c| c["status"] == "todo" || c["status"] == "doing")
            .filter_map(|c| c["role"].as_str())
            .collect();
        let done = |role: &str| panes.iter().any(|p| p["role"] == role && at_rest(p));
        if open.iter().any(|r| done(r)) {
            for w in self.reviews.waiting().iter().filter(|w| w["team"] == team) {
                if let Some(role) = w["role"].as_str().filter(|r| open.contains(r) && done(r)) {
                    // a commit's time is in seconds: one made in the card's own second counts
                    committed(team, role, w["at"].as_i64().unwrap_or(0) * 1000 + 999, None);
                }
            }
        }
        read_only_finished(team, panes, Timestamp::now());
    }

    /// Send a running agent `text`: `card` when it tells the agent of that card. What happened.
    fn tell(
        &self,
        team: &str,
        role: Option<&str>,
        text: &str,
        why: &str,
        card: Option<&str>,
    ) -> Result<Told, BrainError> {
        let Some(role) = role.filter(|r| !r.is_empty()) else { return Ok(Told::Nobody) };
        let built = self.brain.map(team)?;
        let pane = built["panes"].as_array().and_then(|ps| ps.iter().find(|p| p["role"] == role));
        let Some(p) = pane.filter(|p| p["live"] == true && p["reachable"] != false) else {
            return Ok(Told::NotRunning);
        };
        let address = p["address"].as_str().unwrap_or("");
        let row = self.rt.get(address);
        if row.as_ref().is_ok_and(|r| crate::team::brief_to_come(&self.rt, r).is_none()) {
            return Ok(Told::NoBrief); // it would be lost
        }
        let cards: Vec<String> = card.map(String::from).into_iter().collect();
        // a paused agent gets the note when it carries on; a prompt on screen could take the text as its answer
        let held = |r: std::io::Result<bool>| r.map_err(|e| BrainError::new(e.to_string()));
        if held(budget::hold_task(team, role, "you", text, &cards, ""))?
            || held(fixes::hold_task(team, role, "you", text, &cards, ""))?
        {
            return Ok(Told::Paused);
        }
        let Ok(screen) = self.rt.read(address, 0) else { return Ok(Told::NotRunning) };
        let from = quiet::Sender { name: "the board", caller: None };
        let starting = crate::team::brief_to_come(&self.rt, &row.unwrap_or_default()) == Some(true);
        let sent = if starting {
            Some(quiet::Went::Held(quiet::hold_for_brief(&self.rt, address, text, &from, &cards)?))
        } else if crate::prompts::prompt_on_screen(&screen) {
            None
        } else {
            match quiet::send_task(&self.rt, address, text, &from, team, &cards) {
                Err(e) if e.kind == "blocked" => None, // a question since the look at its screen
                sent => Some(sent?),
            }
        };
        let told = match sent {
            Some(quiet::Went::Now(_)) => Told::Now,
            Some(quiet::Went::Held(id)) if quiet::waits_for_answer(&id) => Told::Question,
            Some(quiet::Went::Held(_)) if starting && !crate::team::brief_waits(&self.rt, address) => Told::Brief,
            Some(quiet::Went::Held(_)) => Told::UnsentText,
            None => {
                quiet::hold_for_question(&self.rt, address, text, &from, card)?;
                Told::Question
            }
        };
        let detail = if told == Told::Now { String::new() } else { quiet::held_line(role) };
        live::record(Record {
            action: "send",
            agent: role,
            reason: why,
            detail: &detail,
            team: Some(team),
            address: p["address"].as_str(),
            ..Default::default()
        });
        Ok(told)
    }

    /// Tell the card's agent of it, with its notes. Otherwise nobody would know. A finished card is no new task.
    fn tell_task(&self, team: &str, c: &Value) -> Result<Told, BrainError> {
        if c["status"] == "done" {
            return Ok(Told::Nobody);
        }
        let mut text = TOLD.replace("{id}", s_of(c, "id")).replace("{title}", s_of(c, "title"));
        if !s_of(c, "note").is_empty() {
            text = format!("{text}\n\nNotes: {}", s_of(c, "note"));
        }
        self.tell(team, c["role"].as_str(), &text, "You gave it a task on the board.", Some(s_of(c, "id")))
    }

    /// Tell the card's agent to stop working on it, unless the message about it still waited: then it never knew.
    fn tell_stop(&self, team: &str, c: &Value, text: &str, why: &str) -> Result<Told, BrainError> {
        if taken_back(team, s_of(c, "id")) {
            return Ok(Told::Nobody);
        }
        self.tell(team, c["role"].as_str(), text, why, None)
    }

    /// The person's New task, with its notes. A card given to a running agent is also sent to it.
    pub fn add(&self, team: &str, title: &str, role: Option<&str>, note: &str) -> Result<Value, BrainError> {
        self.add_new(team, title, role, note, &Value::Null)
    }

    /// `add`, or with the number of a finding, that finding's one task.
    pub fn add_new(
        &self,
        team: &str,
        title: &str,
        role: Option<&str>,
        note: &str,
        finding: &Value,
    ) -> Result<Value, BrainError> {
        let reads = |r: &&str| crate::newteam::roster(team, None).get(*r).is_some_and(|x| x["edits"] == false);
        if let Some(r) = role.filter(|_| !finding.is_null()).filter(reads) {
            return Err(BrainError::new(format!("{r} only reads, so it can't fix this.")));
        }
        let add = || add_noted(team, title, role, "you", note, None);
        let c = match finding {
            Value::Null => add(),
            n => findings::link(team, n.as_i64().unwrap_or(0), add),
        }?;
        // the card is saved: an error here would have the person add it again
        let told = self.tell_task(team, &c).unwrap_or(Told::NotRunning);
        Ok(json!({"card": shown(&c), "told": told}))
    }

    /// The person moves a card. Moved to Done, its running agent is told to stop working on it.
    pub fn r#move(&self, team: &str, id: &str, status: &str) -> Result<Value, BrainError> {
        let was = card(&mut board(team), id)?.clone();
        let c = undoable(team, id, || {
            let c = r#move(team, id, status, None, false, None)?;
            if status != "done" || was["status"] == "done" {
                return Ok(c);
            }
            edit(team, |b| {
                let c = card(b, id)?;
                c["closed_ms"] = c["moved_ms"].clone();
                Ok(c.clone())
            })
        })?;
        let mut out = shown(&c);
        let text = format!("Card {} was moved to Done: {}. Stop working on it.", s_of(&c, "id"), s_of(&c, "title"));
        let told = match status {
            "done" => self.tell_stop(team, &c, &text, "You moved its task to Done.")?,
            _ => Told::Nobody,
        };
        out["told"] = json!(told);
        Ok(out)
    }

    /// The person removes a card. An agent that has it open is told to stop that task; its edits stay in its copy.
    pub fn remove(&self, team: &str, id: &str) -> Result<Value, BrainError> {
        let c = card(&mut board(team), id)?.clone();
        let mut out = remove(team, id)?;
        let text =
            format!("Card {} was removed from the board: {}. Stop working on it.", s_of(&c, "id"), s_of(&c, "title"));
        let told = match s_of(&c, "status") {
            "done" => {
                taken_back(team, s_of(&c, "id"));
                Told::Nobody
            }
            _ => self.tell_stop(team, &c, &text, "You removed its task.")?,
        };
        out["told"] = json!(told);
        Ok(out)
    }

    /// The card is no longer its agent's.
    fn tell_taken(&self, team: &str, c: &Value) -> Result<Told, BrainError> {
        let (id, title) = (s_of(c, "id"), s_of(c, "title"));
        let text = format!("Card {id} was taken back: {title}. It is no longer yours; stop working on it.");
        self.tell_stop(team, c, &text, "You took the task back.")
    }

    /// Give it to…: a running agent is sent the card; None takes it back to nobody. The agent that had it is told to
    /// stop.
    pub fn assign(&self, team: &str, id: &str, role: Option<&str>) -> Result<Value, BrainError> {
        let role = role.filter(|r| !r.is_empty());
        let was = card(&mut board(team), id)?.clone();
        undoable(team, id, || {
            edit(team, |b| {
                card(b, id)?["role"] = json!(role);
                Ok(())
            })
        })?;
        let stopped = if left(&was, role) {
            self.tell_taken(team, &was)
        } else {
            taken_back(team, id); // sent again below, or finished
            Ok(Told::Nobody)
        };
        let c = edit(team, |b| {
            let c = card(b, id)?;
            drop_keys(c, &["told_ms"]);
            Ok(c.clone())
        })?;
        let mut out = shown(&c);
        out["told"] = json!(self.tell_task(team, &c)?);
        stopped?; // only now: its new agent has the task all the same
        Ok(out)
    }

    /// The toast's Undo. A card taken back out of Done: its running agent is told it is open again. One whose message
    /// still waited when it was changed, or whose agent was told to stop as it went to another, is told as a new task. One put back after its removal: its agent
    /// is told that too.
    pub fn undo(&self, team: &str, id: &str) -> Result<Value, BrainError> {
        let (was, replaced, waited) = restore(team, id, None)?;
        // Undo of Give it to…: the agent it was given to is told the card is no longer its.
        let given = replaced.as_ref().filter(|r| left(r, was["role"].as_str()));
        let stopped = given.map(|c| self.tell_taken(team, c)).transpose();
        let removed = replaced.is_none() && was["status"] != "done"; // its agent was told to stop
        let back = replaced.as_ref().is_some_and(|r| left(&was, r["role"].as_str()));
        if back {
            edit(team, |b| {
                drop_keys(card(b, id)?, &["told_ms"]); // told anew
                Ok(())
            })?;
        }
        let mut out = shown(&was);
        let reopened = replaced.as_ref().is_some_and(|r| r["status"] == "done") && was["status"] != "done";
        let told = if waited || back {
            self.tell_task(team, &was)?
        } else if removed {
            let (id, status, title) = (s_of(&was, "id"), s_of(&was, "status"), s_of(&was, "title"));
            let go = if status == "review" { "" } else { " Carry on with it." };
            let text = format!("Card {id} is back on the board ({status}): {title}. It is yours again.{go}");
            self.tell(team, was["role"].as_str(), &text, "You put its task back.", None)?
        } else if reopened {
            let text = format!(
                "Card {} was moved back out of Done ({}): {}.",
                s_of(&was, "id"),
                s_of(&was, "status"),
                s_of(&was, "title")
            );
            self.tell(team, was["role"].as_str(), &text, "You took its task back out of Done.", None)?
        } else {
            Told::Nobody
        };
        out["told"] = json!(told);
        stopped?; // only now, as in `assign`
        Ok(out)
    }

    // --- agents, each for its own team only ---

    pub fn tasks(&self, address: &str) -> Result<Value, BrainError> {
        let (team, me) = self.who(address)?;
        Ok(
            json!({"team": team, "you": me, "tasks": board(&team)["cards"].as_array().into_iter().flatten().filter(|c| c["cleared"] != true).map(shown).collect::<Vec<_>>()}),
        )
    }

    pub fn task_add(&self, address: &str, title: &str, assignee: &str) -> Result<Value, BrainError> {
        let (team, me) = self.who(address)?;
        let rows =
            self.rt.list(&BTreeMap::from([(crate::team::TEAM.to_string(), team.clone())]), true).unwrap_or_default();
        let roles: Vec<&str> = rows
            .iter()
            .filter(|r| r["state"] == "live")
            .filter_map(|r| r["labels"][crate::team::ROLE].as_str())
            .collect();
        let assignee =
            if ["me", "myself", "self"].contains(&assignee.trim().to_lowercase().as_str()) { &me } else { assignee };
        if !assignee.is_empty() && !roles.contains(&assignee) {
            return Err(BrainError::new(format!(
                "No running agent named {assignee}. You are {me}. Your team: {}.",
                roles.join(", ")
            )));
        }
        Ok(json!({"task": shown(&add(&team, title, Some(assignee), &me, None)?)}))
    }

    pub fn task_set(
        &self,
        address: &str,
        task: &str,
        status: &str,
        note: &str,
        waiting_for_person: bool,
    ) -> Result<Value, BrainError> {
        let (team, me) = self.who(address)?;
        let mut detail = "Done.".to_string();
        let mut role = card(&mut board(&team), task)?["role"].as_str().unwrap_or("").to_string();
        if role.is_empty() && (status == "doing" || status == "review") {
            // the agent working on it: its branch is the card's
            edit(&team, |b| {
                card(b, task)?["role"] = json!(me);
                Ok(())
            })?;
            role = me;
        }
        let mut status = status;
        if status == "done"
            && !role.is_empty()
            && self.reviews.card(&team, &role).is_some_and(|c| crate::util::is_set(&c["ahead"]))
        {
            status = "review"; // a fact about the branch beats the agent's word
            detail = format!("{role}'s branch isn't merged yet, so the card is in Review. The person merges it there.");
        }
        let moved = r#move(&team, task, status, Some(note), waiting_for_person, None)?;
        forget_undo(&team, task); // the agent's word now: the person's earlier change can't be taken back over it
        Ok(json!({"task": shown(&moved), "detail": detail}))
    }

    pub fn handlers(this: Arc<Board>) -> Handlers {
        let table: [(&'static str, Method<Board>); 14] = [
            ("board.get", |b, p| b.get(text(p, "team"))),
            ("board.add", |b, p| {
                b.add_new(text(p, "team"), text(p, "title"), p["role"].as_str(), text(p, "note"), &p["finding"])
            }),
            ("board.assign", |b, p| b.assign(text(p, "team"), text(p, "id"), p["role"].as_str())),
            ("board.edit", |_, p| change(text(p, "team"), text(p, "id"), p["title"].as_str(), p["note"].as_str())),
            ("board.undo", |b, p| b.undo(text(p, "team"), text(p, "id"))),
            ("board.for_project", |_, p| Ok(for_project(text(p, "project"), &crate::newteam::teams_dir()))),
            ("board.move", |b, p| b.r#move(text(p, "team"), text(p, "id"), text(p, "status"))),
            ("board.remove", |b, p| b.remove(text(p, "team"), text(p, "id"))),
            ("findings.list", |b, p| b.findings(text(p, "team"))),
            ("findings.ignore", |_, p| {
                findings::ignore(text(p, "team"), p["id"].as_i64().unwrap_or(0), p["on"] != false)?;
                Ok(json!({"ok": true}))
            }),
            ("findings.step", |b, p| {
                let check = p["check"].as_u64().and_then(|n| usize::try_from(n).ok());
                b.finding_step(text(p, "team"), p["id"].as_i64().unwrap_or(0), check.unwrap_or(usize::MAX))
            }),
            ("mcp.tasks", |b, p| b.tasks(text(p, "address"))),
            ("mcp.task_add", |b, p| b.task_add(text(p, "address"), text(p, "title"), text(p, "assignee"))),
            ("mcp.task_set", |b, p| {
                b.task_set(
                    text(p, "address"),
                    text(p, "task"),
                    text(p, "status"),
                    text(p, "note"),
                    crate::util::is_set(&p["waiting_for_person"]),
                )
            }),
        ];
        on_all(&this, table)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_too_long_for_a_card_ends_in_an_ellipsis() {
        assert_eq!(clip("Add  a\ttest", 10), "Add a test", "one that fits stays whole");
        assert_eq!(clip("Add a test to it", 11), "Add a test…");
    }

    #[test]
    fn a_paused_agent_has_not_finished_its_task() {
        let idle = json!({"state": "idle", "paused_by_fix": false, "fix": null});
        assert!(at_rest(&idle));
        assert!(at_rest(&json!({"state": "exited"})));
        assert!(!at_rest(&json!({"state": "working"})));
        assert!(!at_rest(&json!({"state": "idle", "fix": {"budget": "tester"}})), "at its daily limit");
        assert!(!at_rest(&json!({"state": "idle", "paused_by_fix": true})), "after a fix that did not help");
    }
}
