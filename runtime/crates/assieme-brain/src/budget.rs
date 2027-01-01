//! Daily token limits for a team and for single agents. At a limit: pause and ask (the default), or only tell.
//!
//! A pause never ends an agent. It presses the agent's own stop key if it is working, and messages sent to it through
//! Assieme wait until the person lets it carry on, or the day's count starts again at midnight. Limits and pauses are kept in budgets.json in the state folder, so a
//! restarted brain still knows who is paused.
use crate::fixes::obj;
use crate::live::{self, Record};
use crate::model::parse_ts;
use crate::prelude::*;
use crate::quiet;
use crate::util::lock;
use serde::{Deserialize, Serialize};
use serde_json::json;

pub const TEAM: &str = "*";
const RESUME: &str = "assieme: you were paused because a daily spend limit was reached. The person has let you carry on. Continue from where you stopped.";
const NEW_DAY: &str = "assieme: you were paused because a daily spend limit was reached. It is a new day and the count has started again. Continue from where you stopped.";
const GONE: &str = "This has already carried on.";
static LOCK: Mutex<()> = Mutex::new(()); // the brain serves each call on its own thread

/// One team's record. Anything damaged reads as no limits and nobody paused, never a pause nobody asked for.
#[derive(Serialize, Deserialize, Default, Clone, PartialEq)]
#[serde(default)]
struct Rec {
    limits: BTreeMap<String, i64>,
    at_limit: String,
    extra: Extra,
    paused: BTreeMap<String, Pause>,
    told: BTreeMap<String, String>,
    /// "Tell me at 80 %": the share of a limit at which the person is told, once a day per limit.
    #[serde(skip_serializing_if = "Option::is_none")]
    warn_at: Option<i64>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    warned: BTreeMap<String, String>,
}

/// What the person added for one day.
#[derive(Serialize, Deserialize, Default, Clone, PartialEq)]
#[serde(default)]
struct Extra {
    #[serde(skip_serializing_if = "Option::is_none")]
    day: Option<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    by: BTreeMap<String, i64>,
}

#[derive(Serialize, Deserialize, Default, Clone, PartialEq)]
#[serde(default)]
struct Pause {
    at: String,
    roles: BTreeMap<String, Held>,
    /// The person chose to keep it paused: it asks them no more. A pause renewed on a later day asks again.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    kept: bool,
}

#[derive(Serialize, Deserialize, Default, Clone, PartialEq)]
#[serde(default)]
struct Held {
    address: String,
    stopped: bool,
    /// It was between turns when it was paused: it has no work to carry on.
    #[serde(skip_serializing_if = "Option::is_none")]
    idle: Option<bool>,
    notes: Vec<Note>,
    /// The day its message to carry on failed: that day the person decides.
    #[serde(skip_serializing_if = "Option::is_none")]
    tried: Option<String>,
}

#[derive(Serialize, Deserialize, Default, Clone, PartialEq)]
#[serde(default)]
struct Note {
    from: String,
    text: String,
    /// The Board cards it is about.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    cards: Vec<String>,
    /// The held note it was, which Undo takes back.
    #[serde(skip_serializing_if = "String::is_empty")]
    id: String,
}

fn all() -> BTreeMap<String, Value> {
    serde_json::from_value(quiet::read_json(&quiet::path(&["budgets.json"]), json!({}))).unwrap_or_default()
}

fn get(team: &str) -> Rec {
    let mut r: Rec = all().remove(team).and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
    r.limits.retain(|_, n| *n > 0);
    if r.at_limit != "tell" {
        r.at_limit = "pause".into();
    }
    r
}

fn save(team: &str, b: &Rec) -> std::io::Result<()> {
    let mut everything = all();
    everything.insert(team.into(), json!(b));
    quiet::write_json(&quiet::path(&["budgets.json"]), &json!(everything))
}

/// Teams the tick has to look at: one with a limit, with someone paused, or with "Tell me at" set.
pub fn teams() -> BTreeSet<String> {
    let looked = |b: &Rec| !b.limits.is_empty() || !b.paused.is_empty() || b.warn_at.is_some();
    all().into_keys().filter(|t| looked(&get(t))).collect()
}

/// Paused at a daily limit, its own or the team's.
pub fn is_paused(team: &str, role: &str) -> bool {
    get(team).paused.values().any(|p| p.roles.contains_key(role))
}

/// Someone in the team is paused at a daily limit.
pub fn at_limit(team: &str) -> bool {
    !get(team).paused.is_empty()
}

/// 4200000 -> 4.2M, as the app writes it.
pub fn words(n: i64) -> String {
    let f = n as f64;
    if f >= 1e6 {
        format!("{:.1}", f / 1e6).trim_end_matches(".0").to_string() + "M"
    } else if f >= 1e3 {
        format!("{}K", (f / 1e3).round())
    } else {
        n.to_string()
    }
}

pub(crate) fn day(now: Timestamp) -> String {
    now.to_zoned_datetime(jiff::tz::TimeZone::system()).strftime("%Y-%m-%d").to_string()
}

use crate::quiet::stamp;

impl Rec {
    /// The limit plus what the person added for today, or None when there is no limit.
    fn allowed(&self, scope: &str, today: &str) -> Option<i64> {
        let extra =
            if self.extra.day.as_deref() == Some(today) { self.extra.by.get(scope).copied().unwrap_or(0) } else { 0 };
        self.limits.get(scope).map(|l| l + extra)
    }
}

fn used_by(scope: &str, used: &BTreeMap<String, i64>, total: i64) -> i64 {
    if scope == TEAM { total } else { used.get(scope).copied().unwrap_or(0) }
}

fn who<'a>(team: &'a str, scope: &'a str) -> &'a str {
    if scope == TEAM { team } else { scope }
}

/// What "Allow … more" adds past today's use: a fifth of the limit in whole millions, at least 1M and never more than
/// the limit itself (3M gives 1M, 10M gives 2M).
pub fn step(limit: i64) -> i64 {
    ((limit as f64 / 5e6).round() as i64 * 1_000_000).max(1_000_000).min(limit.max(1))
}

/// What the Team tab shows: limits, today's use, and one question for each pause. `used` is {role: tokens}.
pub fn view(team: &str, used: &BTreeMap<String, i64>, total: i64, now: Timestamp) -> Value {
    let (b, today) = (get(team), day(now));
    let asks: Vec<Value> = b
        .paused
        .iter()
        .map(|(scope, entry)| {
            let (who, u, allowed) = (who(team, scope), used_by(scope, used, total), b.allowed(scope, &today));
            let over = allowed.is_some_and(|a| u >= a);
            let step = step(b.limits.get(scope).copied().unwrap_or(0));
            let its = if scope == TEAM { "the team’s" } else { "its" };
            let allowed = allowed.unwrap_or(0);
            let add = if over { u - allowed + step } else { 0 }; // past what it already used, then the step
            let detail = if over {
                format!("{who} used {} of {its} {} tokens. ", words(u), words(allowed))
            } else {
                format!("{who} was paused at {its} limit, which no longer applies. ")
            };
            json!({"scope": scope, "who": who, "limit": over.then_some(allowed),
               "roles": entry.roles.iter().filter(|(_, x)| x.stopped).map(|(r, _)| r).collect::<Vec<_>>(),
               "title": format!("{who} is paused at today’s limit"),
               "text": if !over { "Carry on?".into() } else if scope == TEAM { format!("The team reached its {} limit", words(allowed)) }
                       else { format!("`{who}` reached its {} limit", words(allowed)) },
               "detail": detail + if entry.kept { "Messages to it wait until it carries on." } else { "Messages to it wait until you decide." },
               "kept": entry.kept,
               "label": if over { format!("Allow {} more", words(step)) } else { "Carry on".into() },
               "keep": "Wait until midnight",
               "add": add,
               "since_s": parse_ts(&json!(entry.at)).map(|at| (now - at).as_secs().max(0))})
        })
        .collect();
    let told: Vec<Value> = b.told.iter().filter(|(s, d)| **d == today && b.limits.contains_key(*s)).map(|(s, d)| {
        json!({"scope": s, "day": d, "title": format!("{} reached today’s limit", who(team, s)),
               "body": format!("It used {} of {} tokens. It was not paused.", words(used_by(s, used, total)), words(b.allowed(s, &today).unwrap_or(0)))})
    }).collect();
    let warned: Vec<Value> = b
        .warned
        .iter()
        .filter(|(_, d)| **d == today)
        .filter_map(|(key, d)| {
            let pct = b.warn_at?;
            let (title, body) = match key.strip_prefix("plan ") {
                Some(kind) => (format!("The {} plan has reached {pct} %", plan_name(kind)), plan_warning(team)),
                None => scope_warning(who(team, key), pct, used_by(key, used, total), b.allowed(key, &today)?),
            };
            Some(json!({"scope": key, "day": d, "title": title, "body": body}))
        })
        .collect();
    json!({"limit": b.limits.get(TEAM), "allowed": b.allowed(TEAM, &today), "used": total, "at_limit": b.at_limit, "warn_at": b.warn_at,
           "agents": used.iter().map(|(r, n)| json!({"role": r, "used": n, "limit": b.limits.get(r)})).collect::<Vec<_>>(),
           "asks": asks, "told": told, "warned": warned})
}

fn plan_name(kind: &str) -> &str {
    crate::teammap::KIND_NAMES.iter().find(|k| k.0 == kind).map_or(kind, |k| k.1)
}

/// The early warning's title and text, for a daily limit and (its text) for a plan.
fn scope_warning(who: &str, pct: i64, used: i64, allowed: i64) -> (String, String) {
    (
        format!("{who} used {pct} % of today’s limit"),
        format!("It used {} of its {} tokens today.", words(used), words(allowed)),
    )
}

fn plan_warning(team: &str) -> String {
    format!("Agents in {team} use this plan. They stop when it is used up, until it resets.")
}

/// A pause made on an earlier day.
fn of_earlier_day(p: &Pause, today: &str) -> bool {
    parse_ts(&json!(p.at)).is_some_and(|at| day(at) != today)
}

/// Under the lock. After midnight: the agents of an earlier day's pause carry on once today's use is under the limit.
/// One that has left, or asks the person a question, waits.
fn new_day(
    team: &str,
    b: &mut Rec,
    here: &BTreeMap<&str, &Value>,
    under: &dyn Fn(&Rec, &str) -> bool,
    rt: &Runtime,
    now: Timestamp,
    log: Option<&Path>,
) {
    let today = day(now);
    let old: Vec<String> =
        b.paused.iter().filter(|(s, p)| of_earlier_day(p, &today) && under(b, s)).map(|(s, _)| s.clone()).collect();
    for scope in old {
        let Some(Pause { at, roles, kept }) = b.paused.remove(&scope) else { continue };
        let (go, mut wait): (BTreeMap<_, _>, BTreeMap<_, _>) = roles.into_iter().partition(|(r, x)| {
            here.get(r.as_str()).is_some_and(|p| p["state"] != crate::panes::ASKING)
                && x.tried.as_deref() != Some(&today)
        });
        if !go.is_empty() {
            b.paused.insert(scope.clone(), Pause { at: at.clone(), roles: go, kept });
            carry_on(team, b, &scope, 0, rt, now, "auto", "The day’s count started again.", log);
            for (role, mut x) in b.paused.remove(&scope).unwrap_or_default().roles {
                x.tried = Some(today.clone());
                wait.insert(role, x);
            }
        }
        if !wait.is_empty() {
            b.paused.insert(scope, Pause { at, roles: wait, kept: false });
        }
    }
}

/// The brain's tick: pause or tell at a limit, stop paused agents that are still working, and let them carry on after
/// midnight. Returns what it logged.
pub fn check(
    team: &str,
    built: &Value,
    rt: &Runtime,
    now: Timestamp,
    announce: Option<&Notify>,
    log: Option<&Path>,
) -> Vec<Value> {
    let bud = &built["budget"];
    if !crate::util::is_set(bud) || built["spend_ready"] == false {
        return vec![];
    }
    let used: BTreeMap<String, i64> = bud["agents"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| Some((a["role"].as_str()?.to_string(), a["used"].as_i64()?)))
        .collect();
    let (total, today) = (bud["used"].as_i64().unwrap_or(0), day(now));
    let here: BTreeMap<&str, &Value> = built["panes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| p["state"] != crate::panes::EXITED)
        .filter_map(|p| Some((p["role"].as_str()?, p)))
        .collect();
    let mut out = vec![];
    let _one = lock(&LOCK);
    let mut b = get(team);
    let before = b.clone();
    // A live team always has panes, so none means the view could not be built: keep the pauses.
    if !here.is_empty() {
        b.paused.retain(|_, e| {
            // an agent that has gone is no longer paused, unless it may return
            e.roles.retain(|r, x| {
                let stays = here.contains_key(r.as_str()) || crate::comeback::holds(team, r, now.as_millisecond());
                if !stays && !x.notes.is_empty() {
                    out.push(crate::fixes::dropped(team, r, x.notes.len(), now, log));
                }
                stays
            });
            !e.roles.is_empty()
        });
    }
    let mut say = |action: &str, who: &str, title: &str, reason: &str| {
        out.push(live::record(Record {
            action,
            agent: who,
            reason,
            team: Some(team),
            by: "auto",
            log,
            now: Some(now),
            extra: obj(json!({"title": title})),
            ..Default::default()
        }));
        announce.iter().for_each(|f| f(title, reason));
    };
    let under = |b: &Rec, s: &str| b.allowed(s, &today).is_none_or(|a| used_by(s, &used, total) < a);
    new_day(team, &mut b, &here, &under, rt, now, log);
    for (kind, lim) in built["limits"].as_object().into_iter().flatten() {
        let (key, pct) = (format!("plan {kind}"), b.warn_at.unwrap_or(i64::MAX) as f64);
        let Some(u) = lim["used"].as_f64().filter(|u| *u >= pct) else { continue };
        if b.warned.get(&key) == Some(&today) || !here.values().any(|p| p["agent"] == kind.as_str()) {
            continue;
        }
        b.warned.insert(key, today.clone());
        let title = format!("The {} plan is at {} %", plan_name(kind), u.floor());
        say("budget_warn", team, &title, &plan_warning(team));
    }
    for (scope, _) in b.limits.clone() {
        let (u, who) = (used_by(&scope, &used, total), who(team, &scope).to_string());
        let allowed = b.allowed(&scope, &today).unwrap_or(i64::MAX);
        let roles: Vec<&str> = if scope == TEAM {
            here.keys().copied().collect()
        } else {
            here.keys().copied().filter(|r| *r == scope).collect()
        };
        if let Some(pct) = b.warn_at.filter(|_| u < allowed && !roles.is_empty())
            && u * 100 >= allowed.saturating_mul(pct)
            && b.warned.get(&scope) != Some(&today)
        {
            b.warned.insert(scope.clone(), today.clone());
            let (title, reason) = scope_warning(&who, pct, u, allowed);
            say("budget_warn", &who, &title, &reason);
        }
        // an earlier day's pause is renewed only once someone carried on: until then the count may still be yesterday's
        let paused = b
            .paused
            .get(&scope)
            .is_some_and(|p| !of_earlier_day(p, &today) || roles.iter().all(|r| p.roles.contains_key(*r)));
        if u < allowed || paused || roles.is_empty() {
            continue;
        }
        let spent = format!("It used {} of its {} tokens today.", words(u), words(allowed));
        if b.at_limit == "tell" {
            if b.told.get(&scope) != Some(&today) {
                b.told.insert(scope, today.clone());
                say(
                    "budget_reached",
                    &who,
                    &format!("{who} reached today’s limit"),
                    &format!("{spent} You chose to be told only."),
                );
            }
            continue;
        }
        let mut held = b.paused.remove(&scope).unwrap_or_default().roles; // who is left of an earlier day's pause
        for r in roles {
            held.entry(r.to_string()).or_insert_with(|| Held {
                address: here[r]["address"].as_str().unwrap_or("").into(),
                ..Default::default()
            });
        }
        b.paused.insert(scope, Pause { at: stamp(now), roles: held, kept: false });
        say(
            "budget_pause",
            &who,
            &format!("Paused {who} at today’s limit"),
            &format!("{spent} Terminals stay open, and it carries on at midnight, or when you say so."),
        );
    }
    for entry in b.paused.values_mut() {
        for (role, x) in entry.roles.iter_mut() {
            let Some(p) = here.get(role.as_str()) else { continue };
            match p["address"].as_str() {
                // restarted while paused: carry on must reach the new terminal, which is not stopped yet
                Some(a) if !a.is_empty() && a != x.address => (x.address, x.stopped) = (a.into(), false),
                _ => {}
            }
            if x.stopped || p["state"] == crate::panes::ASKING {
                continue; // a real question from its CLI is the person's to answer first
            }
            // an agent that seems stuck is often still mid-turn
            if (crate::util::is_set(&p["busy"]) || p["state"] == crate::panes::WORKING)
                && rt.interrupt(&x.address, 3.0).is_err()
            {
                continue; // tried again at the next tick
            }
            // one restarted while paused looks idle, and may still have been stopped in its work
            x.idle =
                Some(p["state"] == crate::panes::IDLE && !crate::util::is_set(&p["busy"]) && x.idle != Some(false));
            x.stopped = true;
        }
    }
    if b != before {
        let _ = save(team, &b);
    }
    out
}

/// Keep a message for a paused agent. False when it isn't paused, so the caller sends it as usual; an error when the
/// message can't be kept.
pub fn hold(team: &str, role: &str, sender: &str, text: &str) -> std::io::Result<bool> {
    hold_task(team, role, sender, text, &[], "")
}

/// [`hold`] for a message about these cards of the team's board, or that was the held note `id`.
pub fn hold_task(
    team: &str,
    role: &str,
    sender: &str,
    text: &str,
    cards: &[String],
    id: &str,
) -> std::io::Result<bool> {
    let _one = lock(&LOCK);
    let mut b = get(team);
    let Some(x) = b.paused.values_mut().find_map(|e| e.roles.get_mut(role)) else { return Ok(false) };
    x.notes.push(Note { from: sender.into(), text: text.into(), cards: cards.into(), id: id.into() });
    save(team, &b).map(|()| true)
}

/// Whether the message about this card waits in a pause.
pub fn keeps_card(team: &str, card: &str) -> bool {
    let b = get(team);
    b.paused.values().flat_map(|p| p.roles.values()).flat_map(|x| &x.notes).any(|n| n.cards.iter().any(|c| c == card))
}

/// Takes back the message about this card of the team's board, or about any (None). False when none waits here.
pub fn take_card(team: &str, card: Option<&str>) -> bool {
    take(team, |n| n.cards.iter().any(|c| card.is_none_or(|card| card == c)))
}

/// Whether what was the held note `id` waits in a pause.
pub fn keeps_note(id: &str) -> bool {
    let of = |team: &String| get(team).paused.into_values().flat_map(|p| p.roles.into_values()).flat_map(|x| x.notes);
    all().keys().flat_map(of).any(|n| n.id == id)
}

/// Takes back what was the held note `id`. False when it doesn't wait here.
pub fn take_note(id: &str) -> bool {
    all().keys().any(|team| take(team, |n| n.id == id))
}

fn take(team: &str, its: impl Fn(&Note) -> bool) -> bool {
    let _one = lock(&LOCK);
    let mut b = get(team);
    let before = b.clone();
    b.paused.values_mut().flat_map(|p| p.roles.values_mut()).for_each(|x| x.notes.retain(|n| !its(n)));
    b != before && save(team, &b).is_ok()
}

/// Under the lock. Tells each agent of this pause to carry on, unless another limit still holds it.
#[allow(clippy::too_many_arguments)]
fn carry_on(
    team: &str,
    b: &mut Rec,
    scope: &str,
    add: i64,
    rt: &Runtime,
    now: Timestamp,
    by: &str,
    why: &str,
    log: Option<&Path>,
) -> Value {
    let entry = b.paused.remove(scope).unwrap_or_default();
    if add > 0 {
        let today = day(now);
        if b.extra.day.as_deref() != Some(&today) {
            b.extra = Extra { day: Some(today), by: BTreeMap::new() };
        }
        *b.extra.by.entry(scope.into()).or_default() += add;
    }
    let mut failed = vec![];
    let mut kept = BTreeMap::new();
    for (role, x) in entry.roles {
        if let Some(other) = b.paused.values_mut().find_map(|e| e.roles.get_mut(&role)) {
            other.notes.extend(x.notes); // its own limit, or the team's, still holds it: its messages wait there
            continue;
        }
        if x.idle == Some(true) && x.notes.is_empty() {
            continue; // a message would start a turn, and spend tokens, for no work
        }
        let mut text = if by == "auto" { NEW_DAY } else { RESUME }.to_string();
        if !x.notes.is_empty() {
            text += "\n\nMessages that arrived while you were paused:\n";
            text += &x
                .notes
                .iter()
                .map(|n| format!("- from {}: {}", n.from, crate::quiet::entry(&n.text)))
                .collect::<Vec<_>>()
                .join("\n");
        }
        let from = crate::quiet::Sender { name: crate::quiet::JOINED, caller: None };
        let cards: Vec<String> = x.notes.iter().flat_map(|n| n.cards.clone()).collect();
        if let Err(e) = crate::quiet::send_task(rt, &x.address, &text, &from, team, &cards) {
            // the message did not arrive: it stays paused, with its notes, under the same scope
            failed.push(format!(
                "{role} didn't get the message, so it stays paused: {}",
                e.to_string().chars().take(80).collect::<String>()
            ));
            kept.insert(role, x);
        }
    }
    if !kept.is_empty() {
        b.paused.insert(scope.into(), Pause { at: entry.at, roles: kept, kept: false });
    }
    let _ = save(team, b);
    let who = who(team, scope);
    let detail = failed.join("; ");
    // as its key says: `add` also covers what was used past the limit
    let more = step(b.limits.get(scope).copied().unwrap_or(add)).min(add);
    let reason =
        why.to_string() + &if add > 0 { format!(" Added {} tokens for today.", words(more)) } else { String::new() };
    live::record(Record {
        action: "budget_resume",
        agent: who,
        reason: &reason,
        failed: !failed.is_empty(),
        detail: &detail,
        team: Some(team),
        by,
        log,
        now: Some(now),
        extra: obj(json!({"title": format!("Let {who} carry on")})),
        ..Default::default()
    });
    json!({"ok": failed.is_empty(), "detail": detail})
}

/// The person's "Wait until midnight".
pub fn keep(team: &str, scope: &str) -> Value {
    let _one = lock(&LOCK);
    let mut b = get(team);
    let Some(p) = b.paused.get_mut(scope) else { return json!({"ok": false, "detail": GONE}) };
    p.kept = true;
    match save(team, &b) {
        Ok(()) => json!({"ok": true, "detail": ""}),
        Err(e) => json!({"ok": false, "detail": format!("This could not be saved: {e}")}),
    }
}

pub fn resume(
    team: &str,
    scope: &str,
    add: i64,
    rt: &Runtime,
    now: Option<Timestamp>,
    by: &str,
    log: Option<&Path>,
) -> Value {
    let _one = lock(&LOCK);
    let mut b = get(team);
    if !b.paused.contains_key(scope) {
        return json!({"ok": false, "detail": GONE});
    }
    carry_on(team, &mut b, scope, add, rt, now.unwrap_or_else(crate::status::now_utc), by, "You let it carry on.", log)
}

/// A new team's daily limit from Settings › General (`defaults.daily_limit`); a team with limits of its own keeps them.
pub fn apply_default(team: &str, rt: &Runtime) {
    let Some(n) = crate::settings::load(None)["defaults"]["daily_limit"].as_f64().filter(|n| *n > 0.0) else { return };
    if get(team).limits.is_empty() {
        let _ = set_limits(team, &json!({TEAM: n as i64}), "pause", rt, &BTreeMap::new(), 0, None, None);
    }
}

/// A scheduled run of `from` as `to`, its agents named `{to}-{role}`: the same limits, and what happens at them.
pub fn copy_limits(from: &str, to: &str, rt: &Runtime) -> Result<(), BrainError> {
    let b = get(from);
    let name = |s: &str| if s == TEAM { s.to_string() } else { format!("{to}-{s}") };
    let limits: Map<String, Value> = b.limits.iter().map(|(s, n)| (name(s), json!(n))).collect();
    set_limits(to, &Value::Object(limits), &b.at_limit, rt, &BTreeMap::new(), 0, None, None)?;
    set_warn_at(to, b.warn_at)
}

/// Save the limits (tokens a day; none or 0 removes one). A pause the new limits no longer call for carries on.
#[allow(clippy::too_many_arguments)]
pub fn set_limits(
    team: &str,
    limits: &Value,
    at_limit: &str,
    rt: &Runtime,
    used: &BTreeMap<String, i64>,
    total: i64,
    now: Option<Timestamp>,
    log: Option<&Path>,
) -> Result<Value, BrainError> {
    let now = now.unwrap_or_else(crate::status::now_utc);
    if at_limit != "pause" && at_limit != "tell" {
        return Err(BrainError::new("Choose \"Pause and ask me\" or \"Just tell me\"."));
    }
    let mut clean = BTreeMap::new();
    for (scope, n) in limits.as_object().into_iter().flatten() {
        if n.is_null() || n == "" || n.as_f64() == Some(0.0) {
            continue;
        }
        match n.as_f64() {
            Some(f) if n.is_number() && f > 0.0 => clean.insert(scope.clone(), f as i64),
            _ => return Err(BrainError::new("A limit is a number of tokens above zero.")),
        };
    }
    let _one = lock(&LOCK);
    let mut b = get(team);
    let changed = (&b.limits, &b.at_limit) != (&clean, &at_limit.to_string());
    (b.limits, b.at_limit, b.told) = (clean.clone(), at_limit.into(), BTreeMap::new());
    let _ = save(team, &b);
    if changed {
        let mut parts: Vec<String> = clean
            .iter()
            .map(|(s, n)| format!("{}: {} tokens a day.", if s == TEAM { "Team" } else { s }, words(*n)))
            .collect();
        if clean.is_empty() {
            parts.push("No limits.".into());
        } else {
            parts.push(if at_limit == "pause" {
                "At a limit: pause and ask.".into()
            } else {
                "At a limit: just tell me.".into()
            });
        }
        live::record(Record {
            action: "budget_set",
            agent: team,
            reason: &parts.join(" "),
            team: Some(team),
            log,
            now: Some(now),
            extra: obj(json!({"title": format!("Changed {team}’s daily limits")})),
            ..Default::default()
        });
    }
    let today = day(now);
    for scope in b.paused.keys().cloned().collect::<Vec<_>>() {
        let allowed = b.allowed(&scope, &today);
        if at_limit == "tell" || allowed.is_none_or(|a| used_by(&scope, used, total) < a) {
            carry_on(team, &mut b, &scope, 0, rt, now, "you", "You changed the limit.", log);
        }
    }
    Ok(json!(get(team)))
}

/// "Tell me at 80 %": None turns the warning off.
pub fn set_warn_at(team: &str, percent: Option<i64>) -> Result<(), BrainError> {
    if percent.is_some_and(|p| !(1..=100).contains(&p)) {
        return Err(BrainError::new("Choose a share between 1 and 100 %."));
    }
    let _one = lock(&LOCK);
    let mut b = get(team);
    (b.warn_at, b.warned) = (percent, BTreeMap::new());
    let _ = save(team, &b);
    Ok(())
}

/// "Allow 1M more": more tokens for today only. A pause at that limit carries on.
pub fn allow_more(
    team: &str,
    scope: &str,
    add: i64,
    rt: &Runtime,
    now: Option<Timestamp>,
    log: Option<&Path>,
) -> Result<(), BrainError> {
    if add <= 0 {
        return Err(BrainError::new("Add a number of tokens above zero."));
    }
    let now = now.unwrap_or_else(crate::status::now_utc);
    let _one = lock(&LOCK);
    let mut b = get(team);
    if !b.limits.contains_key(scope) {
        return Err(BrainError::new(format!("{} has no daily limit.", who(team, scope))));
    }
    if b.paused.contains_key(scope) {
        carry_on(team, &mut b, scope, add, rt, now, "you", "You allowed more for today.", log);
        return Ok(());
    }
    let today = day(now);
    if b.extra.day.as_deref() != Some(&today) {
        b.extra = Extra { day: Some(today), by: BTreeMap::new() };
    }
    *b.extra.by.entry(scope.into()).or_default() += add;
    let _ = save(team, &b);
    let who = who(team, scope);
    live::record(Record {
        action: "budget_more",
        agent: who,
        reason: &format!("You allowed {} more tokens for today.", words(add)),
        team: Some(team),
        log,
        now: Some(now),
        extra: obj(json!({"title": format!("Allowed {who} more today")})),
        ..Default::default()
    });
    Ok(())
}
