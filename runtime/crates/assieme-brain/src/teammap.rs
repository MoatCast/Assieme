//! The Team tab: who wakes whom, what needs you, what could be saved and today's spend.
//!
//! Nothing is detected here. Cards come from `panes::view` (so the same advice as the command line), counts from
//! `report::aggregate` run on one team's sessions, and notes from `quiet`. Polling must stay cheap: only the brain's
//! tick reads whole logs (`Today`); `build` uses the copy it left.
use crate::prelude::*;
use crate::util::{self, text};
use crate::{activity, adapters, agenttools, budget, fixes, improve, limits, live, newteam, panes, quiet, report};
use crate::{settings, status, tasks, team};
use jiff::tz::TimeZone;
use serde_json::json;
use std::cell::RefCell;

const GROUPS_ABOVE: usize = 8; // agents; above this the map draws groups
const REFRESH_S: f64 = 120.0;
const RECENT_TEAMS: usize = 10; // the no-team screen and the This Mac menu show a few
const DONE_FOR_YOU: [&str; 4] = ["nudge", "compact", "tell", "quiet"]; // fixes; what the person did is in Activity
const WORDS: [&str; 11] = ["No", "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine", "Ten"];
pub const NEEDS_YOU: [&str; 3] = ["asking", "stuck", "waiting"];
pub const KIND_NAMES: [(&str, &str); 2] = [("claude", "Claude"), ("codex", "Codex")]; // the kinds whose logs carry plan limits
const DONE_ROWS: usize = 50; // fix rows sent with the map: Team overview shows 3, an agent's panel shows its own

/// A pane waiting for the person: its state, or a pause after a fix (which usually reads idle).
pub fn needs_you(p: &Value) -> bool {
    NEEDS_YOU.iter().any(|s| p["state"] == *s) || p["paused_by_fix"] == true
}

use crate::quiet::real_opt as real;

fn word(n: usize) -> String {
    WORDS.get(n).map_or(n.to_string(), |w| w.to_string())
}

fn local(t: Timestamp) -> jiff::ZonedDateTime {
    t.to_zoned_datetime(TimeZone::system())
}

/// "14:40" today, "14:40 on 28 Nov" another day: when a team stopped. Empty when it is unknown.
fn stopped_at(ms: i64, now: Timestamp) -> String {
    let Some(t) = Some(ms).filter(|ms| *ms > 0).and_then(|ms| Timestamp::from_millisecond(ms).ok()).map(local) else {
        return String::new();
    };
    t.strftime(if t.date() == local(now).date() { "%H:%M" } else { "%H:%M on %-d %b" }).to_string()
}

fn midnight(now: Timestamp) -> Timestamp {
    local(now).start_of_day().map_or(now, |z| z.timestamp())
}

fn arg<'a>(p: &'a Value, k: &str) -> Result<&'a str, BrainError> {
    p[k].as_str().ok_or_else(|| BrainError::new(format!("Missing {k}.")))
}

fn objects(v: &Value, k: &str) -> Vec<Value> {
    v[k].as_array().cloned().unwrap_or_default()
}

/// Today's sessions, refreshed by the brain's tick at most once per `REFRESH_S`.
pub struct Today {
    claude_dir: PathBuf,
    codex_dir: PathBuf,
    /// (sessions, when last read, whether any read finished)
    got: Mutex<(Arc<Vec<Session>>, Option<Timestamp>, bool)>,
    claude_reuse: adapters::ClaudeReuse,
    codex_reuse: adapters::CodexReuse,
}

impl Today {
    fn new(claude_dir: &Path, codex_dir: &Path) -> Today {
        Today {
            claude_dir: claude_dir.into(),
            codex_dir: codex_dir.into(),
            got: Mutex::default(),
            claude_reuse: Default::default(),
            codex_reuse: Default::default(),
        }
    }

    /// Reads outside the lock: readers keep the last sessions meanwhile, and the time set first stops a second refresh.
    fn refresh(&self, now: Timestamp) {
        {
            let mut got = self.got.lock().unwrap_or_else(|e| e.into_inner());
            if got.1.is_some_and(|at| (now - at).as_secs_f64() < REFRESH_S) {
                return;
            }
            got.1 = Some(now);
        }
        let since = midnight(now);
        let (gemini, opencode) =
            (adapters::home().join(".gemini"), adapters::home().join(".local/share/opencode/opencode.db"));
        let mut all = vec![];
        if self.claude_dir.is_dir() {
            let reuse = Some(&self.claude_reuse);
            all.extend(adapters::claude_code(&self.claude_dir, since, false, None, None, &[], reuse));
        }
        if self.codex_dir.is_dir() {
            all.extend(adapters::codex(&self.codex_dir, since, false, Some(&self.codex_reuse)));
        }
        if gemini.join("tmp").is_dir() {
            all.extend(adapters::gemini(&gemini, since, false));
        }
        if opencode.is_file() {
            all.extend(adapters::opencode(&opencode, since, false));
        }
        *self.got.lock().unwrap_or_else(|e| e.into_inner()) = (Arc::new(all), Some(now), true);
    }

    fn sessions(&self) -> Arc<Vec<Session>> {
        self.got.lock().unwrap_or_else(|e| e.into_inner()).0.clone()
    }

    pub fn ready(&self) -> bool {
        self.got.lock().unwrap_or_else(|e| e.into_inner()).2
    }
}

/// Every name a sender is tagged with: its terminal's address, its terminal's name, its role.
fn aliases(rows: &[Value]) -> BTreeMap<String, String> {
    let role = |r: &Value| {
        r["labels"][team::ROLE].as_str().filter(|s| !s.is_empty()).unwrap_or(text(r, "address")).to_string()
    };
    rows.iter()
        .flat_map(|r| {
            ["address", "name"].map(|k| (text(r, k).to_string(), role(r))).into_iter().chain([(role(r), role(r))])
        })
        .filter(|(k, _)| !k.is_empty())
        .collect()
}

/// `report::aggregate` on this team's sessions, with agents and senders named by role. A folder belongs to one role.
pub fn team_report(rows: &[Value], today: &[Session], now: Timestamp) -> Value {
    let mine = sessions_of(rows, today);
    let hours = ((now - midnight(now)).as_secs_f64() / 3600.0).max(1.0);
    report::aggregate(&mine, Some(now), Some(hours), &[], &[])
}

/// Today's sessions of a team's agents, each named by its role.
fn sessions_of(rows: &[Value], today: &[Session]) -> Vec<Session> {
    let alias = aliases(rows);
    let mut by_cwd: BTreeMap<String, &String> = BTreeMap::new();
    for r in rows {
        if let (Some(c), Some(role)) = (real(r["cwd"].as_str()), alias.get(text(r, "address"))) {
            by_cwd.entry(c).or_insert(role);
        }
    }
    today
        .iter()
        .filter_map(|x| {
            let role = by_cwd.get(&real(x.cwd.as_deref())?)?;
            let mut x = x.clone();
            x.agent = role.to_string();
            x.turns.iter_mut().for_each(|t| t.sender = alias.get(&t.sender).unwrap_or(&t.sender).clone());
            Some(x)
        })
        .collect()
}

/// Agents ("team/role") whose sign-in is being watched, so Sign in pressed twice restarts the agent once.
static SIGNIN_WATCHED: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// Ends a watch however its thread ends.
struct Unwatch(String);

impl Drop for Unwatch {
    fn drop(&mut self) {
        SIGNIN_WATCHED.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.0);
    }
}

/// A gap shorter than this between two busy stretches is drawn as one.
const SPAN_GAP_S: i64 = 120;

/// Busy spans of one agent today: each turn from its start to its last call before the next turn, joined when
/// close. Times as epoch ms.
fn busy_spans(sessions: &[&Session], since: Timestamp) -> Vec<(i64, i64)> {
    let mut starts: Vec<i64> =
        sessions.iter().flat_map(|x| x.turns.iter().filter_map(|t| t.ts)).map(|t| t.as_millisecond()).collect();
    let mut calls: Vec<i64> = sessions.iter().flat_map(|x| x.samples.iter().map(|(t, _)| t.as_millisecond())).collect();
    starts.sort_unstable();
    calls.sort_unstable();
    let mut out: Vec<(i64, i64)> = vec![];
    for (i, &start) in starts.iter().enumerate() {
        let next = starts.get(i + 1).copied().unwrap_or(i64::MAX);
        let end = calls.iter().copied().filter(|&c| c >= start && c < next).max().unwrap_or(start);
        let (start, end) = (start.max(since.as_millisecond()), end.max(start));
        if end < since.as_millisecond() {
            continue;
        }
        match out.last_mut() {
            Some(last) if start - last.1 <= SPAN_GAP_S * 1000 => last.1 = last.1.max(end),
            _ => out.push((start, end)),
        }
    }
    out
}

fn edges_of(rep: &Value, roles: &BTreeSet<String>) -> Vec<Value> {
    let num = |e: &Value, k: &str| e[k].as_i64().unwrap_or(0);
    objects(rep, "edges")
        .iter()
        .filter(|e| roles.contains(text(e, "from")) && roles.contains(text(e, "to")) && e["from"] != e["to"])
        .map(|e| {
            let noisy = num(e, "last_hour") >= report::NOISY_LAST_HOUR && num(e, "empty") * 2 > num(e, "wakes");
            json!({"from": e["from"], "to": e["to"], "wakes": e["wakes"], "empty": e["empty"],
                   "noisy": noisy.then(|| json!({"per_hour": e["last_hour"]}))})
        })
        .collect()
}

/// Groups for a big team, or None. A role's own `group` wins, then a lead and those reporting to it, then the first
/// word of the name.
pub fn groups(nodes: &[Value], edges: &[Value]) -> Option<Vec<Value>> {
    if nodes.len() <= GROUPS_ABOVE {
        return None;
    }
    let parent: BTreeMap<&str, &str> = nodes.iter().map(|n| (text(n, "role"), text(n, "parent"))).collect();
    let has_children: BTreeSet<&str> = parent.values().copied().filter(|p| !p.is_empty()).collect();
    let mut leads: BTreeSet<&str> = parent
        .iter()
        .filter(|(_, p)| p.is_empty() || !parent.contains_key(*p))
        .map(|(r, _)| *r)
        .filter(|r| has_children.contains(r))
        .collect();
    if let (1, Some(&boss)) = (leads.len(), leads.iter().next()) {
        // one coordinator over several leads: each of them is a group, and it stands alone
        let under: BTreeSet<&str> =
            parent.iter().filter(|(r, p)| **p == boss && has_children.contains(*r)).map(|(r, _)| *r).collect();
        if !under.is_empty() {
            leads = under.into_iter().chain([boss]).collect();
        }
    }
    let key = |n: &Value| -> String {
        if !text(n, "group").is_empty() {
            return text(n, "group").into();
        }
        let (mut r, mut seen) = (text(n, "role"), BTreeSet::new());
        while !r.is_empty() && seen.insert(r) {
            if leads.contains(r) {
                return r.into();
            }
            r = parent.get(r).copied().unwrap_or("");
        }
        text(n, "role").split('-').next().unwrap_or("").into()
    };
    let (mut out, mut where_): (Vec<(String, Value)>, BTreeMap<&str, String>) = (vec![], BTreeMap::new());
    for n in nodes {
        let k = key(n);
        where_.insert(text(n, "role"), k.clone());
        let at = out.iter().position(|g| g.0 == k).unwrap_or_else(|| {
            out.push((k.clone(), json!({"name": k, "roles": [], "states": {}, "need_you": 0, "edges": []})));
            out.len() - 1
        });
        let g = &mut out[at].1;
        g["roles"].as_array_mut()?.push(n["role"].clone());
        g["states"][text(n, "role")] = n["state"].clone();
        g["need_you"] = json!(g["need_you"].as_i64()? + NEEDS_YOU.iter().any(|x| n["state"] == *x) as i64);
    }
    let mut summed: Vec<((String, String), Value)> = vec![];
    for e in edges {
        let (Some(a), Some(b)) = (where_.get(text(e, "from")), where_.get(text(e, "to"))) else { continue };
        if a == b {
            continue;
        }
        let at = summed.iter().position(|x| x.0 == (a.clone(), b.clone())).unwrap_or_else(|| {
            summed.push(((a.clone(), b.clone()), json!({"to": b, "wakes": 0, "noisy": null})));
            summed.len() - 1
        });
        let t = &mut summed[at].1;
        t["wakes"] = json!(t["wakes"].as_i64()? + e["wakes"].as_i64().unwrap_or(0));
        if !e["noisy"].is_null()
            && (t["noisy"].is_null() || e["noisy"]["per_hour"].as_i64() > t["noisy"]["per_hour"].as_i64())
        {
            t["noisy"] = e["noisy"].clone();
        }
    }
    for ((a, _), t) in summed {
        out.iter_mut().find(|g| g.0 == a)?.1["edges"].as_array_mut()?.push(t);
    }
    Some(out.into_iter().map(|g| g.1).collect())
}

fn subtitle(pane_list: &[Value], groups: &Option<Vec<Value>>, need: usize) -> String {
    let (total, mut rest) = (pane_list.len(), pane_list.len() - need);
    if need == 0 {
        let working = pane_list.iter().filter(|p| p["state"] == "working").count();
        rest = total - working;
        let head = match (working, rest) {
            (w, r) if w > 0 && r > 0 => format!("{} working, {} idle or done.", word(w), word(r).to_lowercase()),
            (w, _) if w > 0 => format!("{} working.", word(w)),
            (_, r) if r > 0 => format!("{} idle or done.", word(r)),
            _ => String::new(),
        };
        return format!("{head} You'll get a notification if one needs you.").trim().into();
    }
    match (groups, rest) {
        (Some(g), _) => format!("{total} agents in {} groups. The other {rest} are working or done.", g.len()),
        (_, 0) => String::new(),
        (_, 1) => "The other one is working or done.".into(),
        _ => format!("The other {} are working or done.", word(rest).to_lowercase()),
    }
}

/// When the first live agent started, epoch ms; a row with no start time is left out. The window's "started at"
/// reads this, never now minus whole minutes, which moves a minute on its own.
fn started_ms(rows: &[Value]) -> Option<i64> {
    rows.iter().filter(|r| r["state"] == "live").filter_map(|r| r["created_ms"].as_i64()).filter(|m| *m != 0).min()
}

/// Minutes since the first live agent started.
fn running_min(rows: &[Value], now: Timestamp) -> Value {
    started_ms(rows).map_or(Value::Null, |f| json!((now.as_millisecond() - f).max(0) / 60_000))
}

/// An Activity row's local day and minute, as epoch ms (rows carry no finer time).
fn row_ms(r: &Value) -> Option<i64> {
    let at = jiff::civil::DateTime::strptime("%Y-%m-%d %H:%M", format!("{} {}", text(r, "day"), text(r, "at"))).ok()?;
    Some(at.to_zoned_datetime(TimeZone::system()).ok()?.timestamp().as_millisecond())
}

/// The team's latest Activity row. While it runs, only one from this run: a new team named like an old one would
/// otherwise read "Last on 8 Nov" until it does something. Rows carry minutes, so the start's own minute counts.
/// A running team with no start Assieme knows (one it only watches) shows only a row from today (`today_ms`).
fn last_row<'a>(every: &'a [Value], rows: &[Value], stopped: bool, today_ms: i64) -> Option<&'a Value> {
    let first = every.first()?;
    match (stopped, started_ms(rows), row_ms(first)) {
        (false, Some(start), Some(at)) if at < start - 60_000 => None,
        (false, None, Some(at)) if at < today_ms => None,
        _ => Some(first),
    }
}

/// A stopped team's last run: from its first agent's start to its last agent's stop, with the fixes and the board
/// cards finished inside it (not every card the board ever finished, nor today's fixes before it).
fn run_of(rows: &[Value], done: &[Value], team_name: &str) -> Value {
    let run = panes::current_run(rows);
    let starts: Vec<i64> = run.iter().filter_map(|r| r["created_ms"].as_i64()).filter(|m| *m != 0).collect();
    let ends: Vec<i64> = run
        .iter()
        .filter_map(|r| r["status_ms"].as_i64().filter(|m| *m != 0).or(r["created_ms"].as_i64().filter(|m| *m != 0)))
        .collect();
    let (Some(&start), Some(&end)) = (starts.iter().min(), ends.iter().max()) else { return Value::Null };
    let inside = |ms: Option<i64>| ms.is_some_and(|ms| start - 60_000 < ms && ms <= end); // rows are to the minute
    let fixed = done
        .iter()
        .filter(|r| r["by"] == "auto" && (r["outcome"] == "fixed" || r["action"] == "quiet") && inside(row_ms(r)))
        .count();
    let finished = objects(&tasks::board(team_name), "cards")
        .iter()
        .filter(|c| c["status"] == "done" && inside(c["moved_ms"].as_i64()))
        .count();
    let stopped_at = Timestamp::from_millisecond(end).map_or(String::new(), |t| local(t).strftime("%H:%M").to_string());
    json!({"minutes": ((end - start) / 60_000).max(0), "fixed": fixed, "tasks_done": finished, "stopped_at": stopped_at})
}

/// A role taken out of the saved team (Remove, or an added agent's Undo) leaves its finished terminal in the core's
/// list: it isn't the team's to start again, so it isn't shown. A team with no saved folder keeps every row.
fn forget_removed(panes: &mut Vec<Value>, roster: &BTreeMap<String, Value>) {
    if !roster.is_empty() {
        panes.retain(|p| p["state"] != "exited" || roster.contains_key(text(p, "role")));
    }
}

/// The window's data for one team.
#[allow(clippy::too_many_arguments)]
fn build(
    team_name: &str,
    rows: &[Value],
    agents: &[Agent],
    now: Timestamp,
    read: &dyn Fn(&str) -> String,
    answers: &Answers,
    today: &Today,
    st: &Value,
    found: bool,
    roster: &BTreeMap<String, Value>,
    plan_limits: &Value,
) -> Value {
    let v = panes::view(team_name, rows, agents, now, read, answers, st["show_commands"] == true);
    let alias = aliases(rows);
    let by_address: BTreeMap<&str, &Value> = rows.iter().map(|r| (text(r, "address"), r)).collect();
    let log_of = panes::matching(rows, agents);
    let log_name: BTreeMap<&str, &String> =
        log_of.iter().filter_map(|(t, a)| Some((a.name.as_str(), alias.get(t)?))).collect();
    let mut pane_list = objects(&v, "panes");
    forget_removed(&mut pane_list, roster);
    let mut strip = objects(&v, "strip");
    let mut nodes: Vec<Value> = vec![];
    for p in &mut pane_list {
        let r = by_address.get(text(p, "address")).copied().unwrap_or(&Value::Null);
        p["reachable"] = json!(!text(p, "address").starts_with("log:"));
        p["session"] = json!(if found { "default" } else { "assieme" });
        if r.is_object() {
            p["briefed"] = json!(r["labels"][team::BRIEFED] == "1"); // a start can end before the brief (row 44)
        }
        if p["reachable"] == false && !p["fix"].is_null() {
            p["fix"]["buttons"] = json!([]);
        }
        let group = roster.get(text(p, "role")).map(|x| x["group"].clone()).unwrap_or(Value::Null);
        nodes.push(json!({"role": p["role"], "state": p["state"], "since_s": p["since_s"], "agent": p["agent"],
                          "parent": r["parent"].as_str().and_then(|x| alias.get(x)), "group": group}));
    }
    let roles: BTreeSet<String> = nodes.iter().map(|n| text(n, "role").to_string()).collect();
    let rep = team_report(rows, &today.sessions(), now);
    let edges = edges_of(&rep, &roles);
    let waits: Vec<Value> = log_of
        .values()
        .flat_map(|a| {
            a.waits_on
                .iter()
                .filter_map(|w| Some(json!({"from": log_name.get(a.name.as_str())?, "to": log_name.get(w.as_str())?})))
        })
        .collect();
    let map_groups = groups(&nodes, &edges);
    let tokens_of = |role: &str| rep["agents"][role]["tokens"].as_i64().unwrap_or(0);
    let total: i64 =
        rep["agents"].as_object().map_or(0, |a| a.values().map(|x| x["tokens"].as_i64().unwrap_or(0)).sum());
    let cwd: BTreeMap<&str, &str> =
        rows.iter().filter_map(|r| Some((alias.get(text(r, "address"))?.as_str(), r["cwd"].as_str()?))).collect();
    let mut tips = vec![];
    if !found {
        for x in objects(&rep, "send_less") {
            let (a, b) = (text(&x, "from"), text(&x, "to"));
            if let (true, true, Some(ca), Some(cb)) = (roles.contains(a), roles.contains(b), cwd.get(a), cwd.get(b))
                && !quiet::is_quiet(ca, cb)
            {
                tips.push(json!({"id": format!("{a}>{b}"), "from": a, "to": b, "share": x["share"], "from_cwd": ca, "to_cwd": cb}));
            }
        }
    }
    let mut bud = Value::Null;
    if !found {
        // agents found on this Mac get no limit: their messages can't be held
        let used = nodes.iter().map(|n| (text(n, "role").to_string(), tokens_of(text(n, "role")))).collect();
        bud = budget::view(team_name, &used, total, now);
        for ai in 0..objects(&bud, "asks").len() {
            let ask = bud["asks"][ai].clone();
            for (p, n) in pane_list.iter_mut().zip(nodes.iter_mut()) {
                if !ask["roles"].as_array().is_some_and(|r| r.contains(&p["role"]))
                    || p["state"] == "asking"
                    || p["state"] == "exited"
                {
                    continue;
                }
                let role = text(p, "role").to_string();
                let mut b = panes::button(&role, "budget", text(&ask, "label"), ask["scope"].as_str(), "");
                b["add"] = ask["add"].clone();
                let mut f = panes::fix(&role, vec![b], text(&ask, "text"), None);
                f["budget"] = ask["scope"].clone();
                f["who"] = ask["who"].clone();
                f["detail"] = ask["detail"].clone();
                p["detail"] = json!("Paused at today’s limit");
                n["paused"] = json!(true);
                let a = &mut bud["asks"][ai];
                a["fix"] = a.get("fix").cloned().unwrap_or(f["id"].clone());
                a["role"] = a.get("role").cloned().unwrap_or(json!(role));
                a["buttons"] = a.get("buttons").cloned().unwrap_or(f["buttons"].clone());
                p["fix"] = f;
            }
        }
    }
    for (p, n) in pane_list.iter_mut().zip(nodes.iter_mut()) {
        // paused after a fix that didn't work; a budget pause wins
        let role = text(p, "role").to_string();
        let card = if n["paused"] == true || p["state"] == "asking" || p["state"] == "exited" {
            None
        } else {
            fixes::pane_fix(team_name, &role, now)
        };
        p["paused_by_fix"] = json!(card.is_some());
        if let Some(card) = card {
            // after Esc it usually reads idle, yet it is waiting for the person
            (p["fix"], p["detail"], n["paused"]) = (card, json!("Paused: still stuck after a fix"), json!(true));
            strip.retain(|x| x["role"] != role.as_str());
            strip.push(
                json!({"role": role, "state": "stuck", "text": format!("{role} is paused: still stuck after a fix")}),
            );
        }
    }
    strip.sort_by_key(|x| panes::URGENT.iter().position(|u| x["state"] == *u));
    for (p, n) in pane_list.iter_mut().zip(nodes.iter_mut()) {
        // at its plan's limit an agent waits for the reset: the person can do nothing about it
        let lim = &plan_limits[text(p, "agent")];
        if lim["reached"] == true
            && (p["state"] == "working" || p["state"] == "stuck")
            && p["paused_by_fix"] != true
            && p["fix"]["budget"].is_null()
        {
            let back = lim["resets_at"]
                .as_f64()
                .and_then(|t| Timestamp::from_second(t as i64).ok())
                .map(|t| local(t).strftime("%H:%M").to_string());
            let name = KIND_NAMES.iter().find(|k| p["agent"] == k.0).map_or(text(p, "agent"), |k| k.1);
            p["detail"] = json!(format!(
                "Stopped: {name} plan limit reached{}",
                back.map_or(String::new(), |b| format!(", back at {b}"))
            ));
            (p["state"], n["state"], p["fix"]) = (json!("at-limit"), json!("at-limit"), Value::Null);
            strip.retain(|x| x["role"] != p["role"]);
        }
    }
    let need = pane_list.iter().filter(|p| needs_you(p)).count();
    let (mut title, mut sub) = (
        if need == 0 {
            "All quiet".to_string()
        } else {
            format!(
                "{} agent{} need{} you",
                word(need),
                if need == 1 { "" } else { "s" },
                if need == 1 { "s" } else { "" }
            )
        },
        subtitle(&pane_list, &map_groups, need),
    );
    let asks = objects(&bud, "asks");
    if !asks.is_empty() && need == 0 {
        let who: Vec<&str> = asks.iter().map(|a| text(a, "who")).collect();
        let covered: BTreeSet<String> =
            asks.iter().flat_map(|a| a["roles"].as_array().into_iter().flatten()).map(Value::to_string).collect();
        title = "Paused at today’s limit".into();
        sub = if asks.iter().any(|a| a["scope"] == budget::TEAM) {
            "The agents stopped where they were. Nothing is lost, and nothing was closed.".into()
        } else {
            format!(
                "{} stopped where {}.{}",
                who.join(" and "),
                if asks.len() == 1 { "it was" } else { "they were" },
                if nodes.len() > covered.len() { " The others carry on." } else { "" }
            )
        };
    }
    let today_date = local(now).strftime("%Y-%m-%d").to_string();
    let every = objects(&activity::list_rows(Some(team_name), "all", None, Some(now)), "rows");
    let done: Vec<Value> =
        every.iter().filter(|r| DONE_FOR_YOU.iter().any(|a| r["action"] == *a)).take(DONE_ROWS).cloned().collect();
    let mine: Vec<&Value> = done.iter().filter(|r| text(r, "day") == today_date && r["by"] == "auto").collect();
    let fixes_today = json!({"fixed": mine.iter().filter(|r| r["outcome"] == "fixed" || r["action"] == "quiet").count(),
                             "checking": mine.iter().filter(|r| r["outcome"] == "checking").count()});
    let stopped = !rows.iter().any(|r| r["state"] == "live");
    let today_ms = local(now).start_of_day().map_or(0, |d| d.timestamp().as_millisecond());
    let last = last_row(&every, rows, stopped, today_ms);
    let open_tasks = objects(&tasks::board(team_name), "cards").iter().filter(|c| c["status"] != "done").count();
    let shares: Map<String, Value> = if total == 0 {
        Map::new()
    } else {
        roles.iter().map(|r| (r.clone(), json!((100.0 * tokens_of(r) as f64 / total as f64).round() as i64))).collect()
    };
    let spend = (total != 0).then(|| {
        let waste = rep["empty_tokens"].as_f64().unwrap_or(0.0) / total as f64;
        json!({"tokens": total, "waste_share": (waste * 1e4).round() / 1e4})
    });
    let mut out = json!({
        "team": team_name, "found": found, "stopped": stopped, "fixes_today": fixes_today,
        "last_at": last.map_or(Value::Null, |r| r["at"].clone()),
        "last_day": last.map_or(Value::Null, |r| r["day"].clone()),
        "running_min": if stopped { Value::Null } else { running_min(rows, now) },
        "started_ms": if stopped { None } else { started_ms(rows) },
        "open_tasks": open_tasks, "run": if stopped && !rows.is_empty() { run_of(rows, &done, team_name) } else { Value::Null },
        "title": title, "subtitle": sub, "budget": bud, "panes": pane_list, "strip": strip, "nodes": nodes, "edges": edges,
        "waits": waits, "groups": map_groups, "tips": tips, "done": done, "limits": plan_limits, "shares": shares, "spend": spend,
        "spend_ready": today.ready(),
        // brain-only (Brain::map strips it): the sessions with a tool call still open, for a pause's tool boundary
        "open_calls": agents.iter().filter(|a| !a.pending.is_empty()).map(status::session_id).collect::<Vec<_>>(),
    });
    if found {
        out["run_by_assieme"] = json!(st["run_found"][team_name] == true);
    }
    out
}

fn hold_pair(team_name: &str, t: &Value, now: Option<Timestamp>, by: &str, mut extra: Map<String, Value>) -> Value {
    let label = format!("{} to {}", text(t, "from"), text(t, "to"));
    quiet::set_pair(text(t, "from_cwd"), text(t, "to_cwd"), &label, true);
    extra.insert("pair".into(), json!([t["from_cwd"], t["to_cwd"], label]));
    let reason =
        format!("{}% of today's tokens went on these wake-ups.", (t["share"].as_f64().unwrap_or(0.0) * 100.0).round());
    live::record(live::Record {
        action: "quiet",
        agent: &label,
        reason: &reason,
        team: Some(team_name),
        by,
        now,
        extra,
        ..Default::default()
    })
}

fn apply_tip(team_name: &str, tip_id: &str, built: &Value) -> Value {
    match objects(built, "tips").iter().find(|x| x["id"] == tip_id) {
        Some(t) => {
            hold_pair(team_name, t, None, "", Map::new());
            json!({"ok": true, "detail": ""})
        }
        None => json!({"ok": false, "detail": "This tip has changed. Take another look."}),
    }
}

/// The first tip of each team, held at once: it works from the next note, so it is judged fixed straight away.
fn hold_automatically(views: &BTreeMap<String, Value>, now: Timestamp) -> Vec<Value> {
    let mut out = vec![];
    for (name, built) in views.iter().filter(|(_, v)| v["found"] != true) {
        // a pair the person un-held is never held again by itself (quiet::opted_out)
        let Some(t) = objects(built, "tips").into_iter().find(|x| {
            !quiet::is_quiet(text(x, "from_cwd"), text(x, "to_cwd"))
                && !quiet::opted_out(text(x, "from_cwd"), text(x, "to_cwd"))
        }) else {
            continue;
        };
        let edge = objects(built, "edges")
            .into_iter()
            .find(|e| e["from"] == t["from"] && e["to"] == t["to"])
            .unwrap_or(Value::Null);
        let what = match edge["noisy"]["per_hour"].as_i64() {
            Some(n) => format!("{n} wake-ups an hour with no work"),
            None => "Repeated wake-ups with no work".into(),
        };
        let extra = Map::from_iter([
            (
                "title".into(),
                json!(format!("Held {}'s routine notes until {} was free", text(&t, "from"), text(&t, "to"))),
            ),
            ("measured".into(), json!({"what": what, "minutes": null, "tokens": null})),
        ]);
        let e = hold_pair(name, &t, Some(now), "auto", extra);
        let of = Map::from_iter([("of".into(), e["id"].clone()), ("result".into(), json!("fixed"))]);
        let outcome = live::record(live::Record {
            action: "outcome",
            agent: text(&e, "agent"),
            team: Some(name),
            by: "auto",
            now: Some(now),
            extra: of,
            ..Default::default()
        });
        out.extend([e, outcome]);
    }
    out
}

fn wakers(a: &Agent, alias: &BTreeMap<String, String>, now: Timestamp) -> Vec<Value> {
    let mut counts: BTreeMap<&str, i64> = BTreeMap::new();
    for (ts, sender) in &a.wakes {
        if (now - *ts).as_secs_f64() <= 3600.0 && sender != crate::model::HUMAN {
            *counts.entry(alias.get(sender).map_or(sender.as_str(), String::as_str)).or_default() += 1;
        }
    }
    let mut counts: Vec<_> = counts.into_iter().collect();
    counts.sort_by_key(|(r, n)| (-n, *r));
    counts.into_iter().map(|(r, n)| json!({"role": r, "count": n})).collect()
}

fn named(text: &str, alias: &BTreeMap<String, String>) -> String {
    match text.rsplit_once("Took a note from ") {
        Some((head, who)) => format!("{head}Took a note from {}", alias.get(who).map_or(who, String::as_str)),
        None => text.into(),
    }
}

fn detail_of(
    role: &str,
    built: &Value,
    agents: &[Agent],
    roster: &BTreeMap<String, Value>,
    now: Timestamp,
    rows: &[Value],
    show_commands: bool,
) -> Value {
    let Some(p) = objects(built, "panes").into_iter().find(|x| x["role"] == role) else { return Value::Null };
    let alias = aliases(rows);
    let here = rows.iter().find(|r| r["address"] == p["address"]).and_then(|r| real(r["cwd"].as_str()));
    let matched = panes::matching(rows, agents);
    let a = matched.get(p["address"].as_str().unwrap_or_default()).or_else(|| {
        agents.iter().filter(|a| here.is_none() && a.cwd.is_some() && a.name == role).max_by_key(|a| a.last)
    });
    let memory = a.filter(|a| a.context != 0).and_then(|a| {
        let pct = (100.0 * a.context as f64 / status::memory_limit(a)? as f64).round().min(100.0) as i64;
        Some(json!({"pct": pct, "amber": pct > 75}))
    });
    let recent = a.map_or(vec![], |a| status::recent_actions(&a.path, &a.source, show_commands, 4));
    let empty_wakes: i64 =
        objects(built, "edges").iter().filter(|e| e["to"] == role).filter_map(|e| e["empty"].as_i64()).sum();
    json!({"role": role, "cli": p["agent"], "job": roster.get(role).map_or("", |r| text(r, "job")), "state": p["state"],
           "since_s": p["since_s"], "detail": p["detail"], "fix": p["fix"], "address": p["address"],
           "reachable": p["reachable"], "session": p["session"], "command": p["command"], "memory": memory,
           "recent": recent.iter().map(|(ts, t)| json!({"at": local(*ts).strftime("%H:%M").to_string(), "text": named(t, &alias)})).collect::<Vec<_>>(),
           "wakers": a.map_or(vec![], |a| wakers(a, &alias, now)), "empty_wakes": empty_wakes})
}

/// Whether the ladder's nudges take over today's fix: while they reach an agent kind (stage arms or live, and not
/// switched back to today's rule), today's same-command nudge is the ladder's `repeat_same`. Its other nudges stay.
fn ladder_takes(action: &str, sent: &str, kind: &str, st: &Value, stages: &Value) -> bool {
    use crate::ladder::nudge::{Stage, kind_of, stage_of};
    action == "nudge"
        && sent == live::SAME_COMMAND_NUDGE
        && settings::ladder_on(st, "nudges")
        && matches!(stage_of(stages, "nudges", Some(kind_of(kind))), Stage::Arms | Stage::Live)
}

/// Carry out the fixes switched to automatic on teams started in Assieme. Only buttons that are fixes: a question is
/// the person's to answer. One attempt per problem (`fixes::problem_key`), measured as it starts. `tokens` is
/// (team, role) -> (tokens now, tokens when the problem began).
fn run_automatic(
    views: &BTreeMap<String, Value>,
    st: &Value,
    rt: &Runtime,
    now: Timestamp,
    tokens: &Tokens,
) -> Vec<Value> {
    let mut out = vec![];
    let _one = fixes::LOCK.lock().unwrap_or_else(|e| e.into_inner()); // a failed try counts as the attempt too
    let mut entries = live::recent_actions(None, 500);
    let stages = crate::ladder::nudge::load_stages(&quiet::state_dir());
    for (name, built) in views {
        for p in objects(built, "panes") {
            for b in p["fix"]["buttons"].as_array().into_iter().flatten() {
                let action = text(b, "action");
                if b["kind"] != "action"
                    || b["ask"] == true // a second hang of a rerun command: the person's to decide
                    || st["fixes"][action] != "auto"
                    || (action == "compact" && p["memory_full"] != true)
                {
                    continue; // asking can come sooner; doing it without asking waits until memory really is full
                }
                if ladder_takes(action, text(b, "send"), text(&p, "agent"), st, &stages) {
                    continue;
                }
                let role = text(&p, "role");
                let started = now - jiff::SignedDuration::from_secs(p["since_s"].as_i64().unwrap_or(0));
                let key = fixes::problem_key(name, role, action, started);
                // since_s jitters by seconds between ticks, so a start near a minute edge may key a minute off
                if (-1..=1).any(|k| {
                    fixes::attempted(
                        &fixes::problem_key(name, role, action, started + jiff::SignedDuration::from_mins(k)),
                        &entries,
                    )
                }) {
                    continue;
                }
                let sent = text(b, "send");
                let (ok, detail) = match rt.send(text(&p, "address"), sent, 30.0) {
                    Ok(_) => (true, "sent".to_string()),
                    Err(e) => (false, e.message.chars().take(120).collect()), // a failed fix is a row in Activity, and the others still run
                };
                let (now_t, start_t) = tokens.get(&(name.clone(), role.to_string())).copied().unwrap_or_default();
                let mut extra = Map::from_iter([
                    ("problem".into(), json!(key)),
                    ("refused".into(), json!(fixes::refused_command(sent))),
                    ("measured".into(), fixes::measure(&p, now_t, start_t)),
                    ("check_until".into(), json!(fixes::check_until(now))),
                ]);
                if action == "nudge" {
                    extra.insert("sent".into(), json!(sent)); // a nudge's words are the same for every agent; a tell's can name a refused command
                }
                if let Some(t) = b["title"].as_str() {
                    extra.insert("title".into(), json!(t)); // the Activity line: "Told builder-2 to stop and rerun …"
                }
                extra.extend(b["extra"].as_object().cloned().unwrap_or_default());
                let reason = text(&p["fix"], "text");
                let entry = live::record(live::Record {
                    action,
                    agent: role,
                    reason,
                    failed: !ok,
                    detail: &detail,
                    team: Some(name),
                    by: "auto",
                    address: p["address"].as_str(),
                    now: Some(now),
                    extra,
                    ..Default::default()
                });
                entries.push(entry.clone());
                out.push(entry);
            }
        }
    }
    out
}

/// Remove Agent on a start that failed: stop its terminal if one runs and take it out of the saved team.
fn remove_agent(rt: &Runtime, team_name: &str, role: &str) -> Result<Value, BrainError> {
    let rows = rt.list(&BTreeMap::from([(team::TEAM.to_string(), team_name.to_string())]), false).unwrap_or_default();
    for r in rows.iter().filter(|r| r["state"] == "live" && r["labels"][team::ROLE] == role) {
        rt.kill(text(r, "address"))?;
    }
    // no saved folder to tidy when the team name isn't one: the agent itself has stopped
    if let Ok(folder) = newteam::team_folder(&newteam::teams_dir(), team_name) {
        let _ = newteam::forget_role(&folder, role);
    }
    let reason = "You removed it from the team. Its branch and files stay.";
    live::record(live::Record {
        action: "stop_agent",
        agent: role,
        reason,
        team: Some(team_name),
        ..Default::default()
    });
    Ok(json!({"ok": true, "detail": ""}))
}

/// The found team an agent belongs to: the person's choice, else its repository (a worktree counts as the project it
/// was made from), else its folder.
pub fn group_of(a: &Agent, st_groups: &Map<String, Value>) -> String {
    if let Some(chosen) =
        real(a.cwd.as_deref()).and_then(|c| st_groups.get(&c)).and_then(Value::as_str).filter(|c| !c.is_empty())
    {
        return chosen.into();
    }
    let cwd = a.cwd.as_deref().unwrap_or("").trim_end_matches('/');
    // the worktree of a team that's no longer running
    let cwd = cwd.split("/.assieme/worktrees/").next().unwrap_or(cwd);
    let repo = repository(cwd);
    Path::new(&repo).file_name().map_or("Other folders".into(), |f| f.to_string_lossy().into())
}

/// The main checkout of the repository a folder is in; the folder itself outside git. Asked once per folder: the
/// team view polls every few seconds. shortcut: a folder that later moves into another repository keeps its first
/// answer until the brain restarts.
fn repository(cwd: &str) -> String {
    static KNOWN: LazyLock<Mutex<BTreeMap<String, String>>> = LazyLock::new(Mutex::default);
    if let Some(hit) = KNOWN.lock().unwrap_or_else(|e| e.into_inner()).get(cwd) {
        return hit.clone();
    }
    let asked = (!cwd.is_empty() && Path::new(cwd).is_dir())
        .then(|| {
            std::process::Command::new("git")
                .args(["-C", cwd, "rev-parse", "--path-format=absolute", "--git-common-dir"])
                .output()
                .ok()
        })
        .flatten()
        .filter(|o| o.status.success())
        .map(|o| PathBuf::from(String::from_utf8_lossy(&o.stdout).trim()))
        .filter(|c| !c.as_os_str().is_empty());
    let got = match asked {
        Some(c) if c.file_name().is_some_and(|f| f == ".git") => c.parent().map(|p| p.to_string_lossy().into_owned()),
        Some(c) => Some(c.to_string_lossy().into_owned()),
        None => None,
    };
    let got = got.unwrap_or_else(|| cwd.to_string());
    KNOWN.lock().unwrap_or_else(|e| e.into_inner()).insert(cwd.into(), got.clone());
    got
}

/// Suggested answers run the person's own agent in a folder of ours: that session isn't one of their agents.
pub fn is_own_session(a: &Agent) -> bool {
    is_own_cwd(a.cwd.as_deref())
}

pub fn is_own_cwd(cwd: Option<&str>) -> bool {
    real(cwd) == real(crate::answers::default_workdir().to_str())
}

/// The folders Assieme's own agents work in: running terminals', and those of terminals that ended within the time
/// a closed session still reads as open (`EXIT_GRACE`). Without the second, a read-only agent, which works in the
/// project folder itself, shows as an agent started outside Assieme for a while after its team stops.
pub fn assieme_cwds(rows: &[Value], now_ms: u64) -> BTreeSet<String> {
    let grace_ms = (status::EXIT_GRACE * 1000.0) as u64 + 60_000;
    rows.iter()
        .filter(|r| {
            r["state"] == "live" || r["finished_ms"].as_u64().is_some_and(|f| now_ms.saturating_sub(f) <= grace_ms)
        })
        .filter_map(|r| r["cwd"].as_str().map(String::from))
        .collect()
}

/// Teams of agents started outside Assieme, in the order they first appear. Closed sessions don't make a team.
pub fn found_groups(
    agents: &[Agent],
    st_groups: &Map<String, Value>,
    taken_cwds: &BTreeSet<String>,
) -> Vec<(String, Vec<Agent>)> {
    let taken: BTreeSet<String> = taken_cwds.iter().filter_map(|c| real(Some(c))).collect();
    let mut out: Vec<(String, Vec<Agent>)> = vec![];
    // An agent in one of Assieme's own copies is a team's, even after its terminal stopped (a merge, say).
    let in_copy = |a: &Agent| a.cwd.as_deref().is_some_and(|c| c.contains("/.assieme/worktrees/"));
    for a in agents.iter().filter(|a| {
        a.state != "exited"
            && !real(a.cwd.as_deref()).is_some_and(|c| taken.contains(&c))
            && !is_own_session(a)
            && !in_copy(a)
    }) {
        let g = group_of(a, st_groups);
        match out.iter_mut().find(|x| x.0 == g) {
            Some(x) => x.1.push(a.clone()),
            None => out.push((g, vec![a.clone()])),
        }
    }
    out
}

/// Agents started outside Assieme, in the shape of the core's rows. They can only be watched.
fn found_rows(name: &str, agents: &[Agent]) -> Vec<Value> {
    agents
        .iter()
        .map(|a| json!({"address": format!("log:{}", a.name), "state": if a.state == "exited" { "finished" } else { "live" },
                        "status": null, "cwd": a.cwd, "created_ms": 0, "argv": [if a.source == "codex" { "codex" } else { "claude" }],
                        "labels": {team::TEAM: name, team::ROLE: a.name}}))
        .collect()
}

/// (team, role) -> (tokens now, tokens when its problem began).
type Tokens = BTreeMap<(String, String), (Option<i64>, Option<i64>)>;
type Call = Box<dyn Fn(&Brain, &Value) -> Result<Value, BrainError> + Send + Sync>;
type ViewMemo = BTreeMap<String, Box<dyn std::any::Any>>;

thread_local! {
    static VIEW_MEMO: RefCell<Option<ViewMemo>> = const { RefCell::new(None) };
}

/// Within `Brain::one_view`, on this thread, `read` runs once per key; outside it, every call is fresh.
fn per_view<T: Clone + 'static>(key: &str, read: impl FnOnce() -> T) -> T {
    let hit =
        VIEW_MEMO.with(|s| s.borrow().as_ref().and_then(|m| m.get(key)).and_then(|b| b.downcast_ref::<T>()).cloned());
    hit.unwrap_or_else(|| {
        let got = read();
        VIEW_MEMO.with(|s| s.borrow_mut().as_mut().map(|m| m.insert(key.into(), Box::new(got.clone()))));
        got
    })
}

struct ViewMemoGuard;

impl Drop for ViewMemoGuard {
    fn drop(&mut self) {
        VIEW_MEMO.with(|s| *s.borrow_mut() = None);
    }
}

/// The window's data: teams, agents, their states and the fixes. One object so that `team.view`, `team.map` and the
/// buttons see the same team.
pub struct Brain {
    claude_dir: PathBuf,
    codex_dir: PathBuf,
    rt: Runtime,
    starter: Arc<Starter>,
    answers: Arc<Answers>,
    pub today: Today,
    /// Ladder nudges: the gate the hook asks, and what the ladder's Runner decided.
    nudges: Option<(crate::gate::Gate, Arc<crate::ladder::nudge::Outbox>)>,
    /// hint id -> (team, role, address, arm, detector, text): what its Activity row says once delivered
    hinted: Mutex<BTreeMap<String, [String; 6]>>,
}

impl Brain {
    pub fn new(
        claude_dir: PathBuf,
        codex_dir: PathBuf,
        rt: Runtime,
        starter: Arc<Starter>,
        answers: Arc<Answers>,
    ) -> Brain {
        let today = Today::new(&claude_dir, &codex_dir);
        Brain { claude_dir, codex_dir, rt, starter, answers, today, nudges: None, hinted: Mutex::default() }
    }

    /// The brain also acts on the ladder's nudges, through `gate`.
    pub fn with_nudges(self, gate: crate::gate::Gate, outbox: Arc<crate::ladder::nudge::Outbox>) -> Brain {
        Brain { nudges: Some((gate, outbox)), ..self }
    }

    /// Each tick: tells the ladder which terminals are Assieme agents, then acts on what it decided. Every act names
    /// a session; it is resolved to the terminal whose gate hook ran with that session, never to a folder's guess. An
    /// act with no Assieme terminal is refused back to the ladder, which logs why.
    fn act_on_nudges(&self, st: &Value, now: Timestamp) {
        use crate::gate::Pending;
        use crate::ladder::nudge::Act;
        let Some((gate, outbox)) = &self.nudges else { return };
        let terminals: BTreeMap<String, (String, String)> = self
            .assieme_rows(None)
            .iter()
            .filter(|r| r["state"] == "live")
            .map(|r| {
                (
                    text(r, "address").to_string(),
                    (text(&r["labels"], team::TEAM).into(), text(&r["labels"], team::ROLE).into()),
                )
            })
            .collect();
        outbox.set_terminals(terminals.clone());
        let on = settings::ladder_on(st, "nudges");
        gate.set_off(!on);
        let mut hinted = self.hinted.lock().unwrap_or_else(|e| e.into_inner());
        for act in outbox.take() {
            let (session, id) = match &act {
                Act::Hint { session, id, .. }
                | Act::Hold { session, id, .. }
                | Act::Deny { session, id, .. }
                | Act::Lift { session, id }
                | Act::Failed { session, id, .. } => (session.clone(), id.clone()),
                Act::Pause { session, .. } => (session.clone(), String::new()),
            };
            // a lift only clears the gate: applied with the switch off too, or an old deny answers once it is back on
            if let Act::Lift { .. } = act {
                gate.remove(&session, &id);
                continue;
            }
            if !on {
                outbox.refuse(&id, "today");
                continue;
            }
            let found = gate.terminal_of(&session).and_then(|t| Some((terminals.get(&t)?.clone(), t)));
            let Some(((team_name, role), terminal)) = found else {
                outbox.refuse(&id, "not ours");
                continue;
            };
            match act {
                Act::Hint { text, detector, arm, .. } => {
                    if fixes::nudged(&team_name, &role, &detector) {
                        outbox.refuse(&id, "nudged_before");
                        continue;
                    }
                    let arm =
                        serde_json::to_value(arm).ok().and_then(|a| a.as_str().map(String::from)).unwrap_or_default();
                    hinted.insert(id.clone(), [team_name, role, terminal.clone(), arm, detector, text.clone()]);
                    gate.put(&session, Pending::Hint { text, id, terminal });
                }
                Act::Hold { detector, .. } if fixes::nudged(&team_name, &role, &detector) => {
                    outbox.refuse(&id, "nudged_before");
                }
                Act::Deny { commands, reason, shadow, .. } => {
                    gate.put(&session, Pending::Deny { commands, reason, id, terminal, shadow });
                }
                Act::Failed { detector, .. } => {
                    if fixes::keep_failed_nudge(&team_name, &role, &detector, &id, now) {
                        let measured = json!({"pattern": detector});
                        fixes::request_pause(
                            &team_name,
                            &role,
                            &terminal,
                            Some(&session),
                            fixes::Reason::Nudge,
                            &id,
                            &measured,
                            now,
                            None,
                        );
                    }
                }
                Act::Pause { rule, measured, .. } => {
                    fixes::request_pause(&team_name, &role, &terminal, Some(&session), rule, "", &measured, now, None);
                }
                Act::Hold { .. } | Act::Lift { .. } => {}
            }
        }
        for (id, at) in gate.to_record() {
            let Some([team_name, role, address, arm, detector, text]) = hinted.remove(&id) else { continue };
            let extra = Map::from_iter([
                ("route".into(), json!("hook")),
                ("arm".into(), json!(arm)),
                ("pattern".into(), json!(detector)),
                ("sent".into(), json!(text)),
                ("nudge_id".into(), json!(id)),
            ]);
            // no `problem` or `check_until`: `fixes::check_outcomes` never judges a ladder nudge, the ladder does
            live::record(live::Record {
                action: "nudge",
                agent: &role,
                reason: crate::ladder::nudge::reason(&detector),
                team: Some(&team_name),
                by: "auto",
                address: Some(&address),
                now: Some(at),
                extra,
                ..Default::default()
            });
        }
        // a hint no longer waiting at the gate was dropped undelivered: its row is never written
        hinted.retain(|id, _| gate.waiting(id));
    }

    /// Within this, on this thread, logs and terminals are read once: a poll asks about every team, and each would read
    /// them all again; the logs' reading may be up to 5 s old. Outside it, every call is fresh, so a press always acts
    /// on what is true now.
    pub fn one_view<T>(&self, f: impl FnOnce() -> T) -> T {
        VIEW_MEMO.with(|s| *s.borrow_mut() = Some(ViewMemo::new()));
        let _end = ViewMemoGuard;
        f()
    }

    fn assieme_rows(&self, name: Option<&str>) -> Vec<Value> {
        let labels: BTreeMap<String, String> =
            name.map(|n| (team::TEAM.to_string(), n.to_string())).into_iter().collect();
        let rows = per_view(&format!("rows:{name:?}"), || self.rt.list(&labels, true).unwrap_or_default());
        rows.into_iter()
            .filter(|r| r["labels"][team::TEAM].as_str().is_some_and(|t| !t.is_empty() && name.is_none_or(|n| n == t)))
            .collect()
    }

    /// Every agent the logs show, read once per view. A view (a poll) shares the brain's reading of the last 5 s.
    pub fn collect(&self, now: Timestamp) -> Vec<Agent> {
        per_view("agents", || {
            if VIEW_MEMO.with(|s| s.borrow().is_some()) {
                return status::LIVE.get(&self.claude_dir, &self.codex_dir, now, std::time::Instant::now()).to_vec();
            }
            status::collect(&self.claude_dir, &self.codex_dir, now, 12.0, false, status::running_cwds().as_ref(), None)
        })
    }

    fn found(&self, now: Timestamp) -> (Vec<Agent>, Vec<(String, Vec<Agent>)>) {
        let agents = self.collect(now);
        let taken = assieme_cwds(&self.assieme_rows(None), now.as_millisecond().max(0) as u64);
        let st = settings::load(None);
        if st["show_found_teams"] != true {
            return (agents, vec![]); // Settings › Teams: agents started outside Assieme are not teams
        }
        let groups = found_groups(&agents, st["groups"].as_object().unwrap_or(&Map::new()), &taken);
        (agents, groups)
    }

    /// `(rows, agents, found)` of a team: `found` when it was started outside Assieme (they can only be watched).
    pub fn resolve(&self, name: &str, now: Timestamp) -> (Vec<Value>, Vec<Agent>, bool) {
        let rows = self.assieme_rows(Some(name));
        if rows.iter().any(|r| r["state"] == "live") {
            return (rows, self.collect(now), false);
        }
        // A stopped team and the person's own agents in that folder usually share a name: the running ones win.
        let (agents, groups) = self.found(now);
        match groups.into_iter().find(|g| g.0 == name) {
            None => (rows, agents, false),
            Some((_, group)) => (found_rows(name, &group), agents, true),
        }
    }

    fn read(&self) -> impl Fn(&str) -> String + '_ {
        // a terminal that just went away reads as empty, never as a failed poll
        |address| {
            if address.starts_with("log:") { String::new() } else { self.rt.read(address, 40).unwrap_or_default() }
        }
    }

    /// The team's data, its terminal rows and its agents. The menu bar reads all three.
    pub fn built(&self, team_name: &str, now: Timestamp) -> (Value, Vec<Value>, Vec<Agent>) {
        let (rows, agents, found) = self.resolve(team_name, now);
        let roster = newteam::roster(team_name, None);
        let mut built = build(
            team_name,
            &rows,
            &agents,
            now,
            &self.read(),
            &self.answers,
            &self.today,
            &settings::load(None),
            found,
            &roster,
            &self.limits(now),
        );
        for p in built["panes"].as_array_mut().into_iter().flatten().filter(|p| p["briefed"] == false) {
            match team::pending_brief(&self.rt, text(p, "address")) {
                Some(true) => p["briefed"] = json!(true), // typed; only its label is still to set
                coming => p["brief_coming"] = json!(coming.is_some()), // else the person restarts it
            }
        }
        (built, rows, agents)
    }

    pub fn limits(&self, now: Timestamp) -> Value {
        per_view("limits", || limits::read(&self.claude_dir, &self.codex_dir, now).unwrap_or_else(|_| json!({})))
    }

    /// What leaves the brain: refused-command labels can hold arguments, so only the tick reads them.
    pub fn map(&self, team_name: &str) -> Result<Value, BrainError> {
        let mut built = self.built(team_name, status::now_utc()).0;
        for p in built["panes"].as_array_mut().into_iter().flatten().filter_map(Value::as_object_mut) {
            p.remove("refused");
            p.remove("turn_at");
            p.remove("turn_from_agent");
            p.remove("session_id");
            p.remove("pending_call");
        }
        if let Some(b) = built.as_object_mut() {
            b.remove("open_calls");
        }
        Ok(built)
    }

    pub fn view(&self, team_name: &str) -> Result<Value, BrainError> {
        let built = self.map(team_name)?;
        let reachable: Vec<Value> = objects(&built, "panes").into_iter().filter(|p| p["reachable"] == true).collect();
        Ok(json!({"team": team_name, "strip": built["strip"], "panes": reachable}))
    }

    pub fn act(&self, team_name: &str, role: &str, fix: &str, button: &str, by: &str) -> Result<Value, BrainError> {
        if fix == format!("fixpause:{team_name}/{role}") && button == "resume" {
            return Ok(fixes::resume(team_name, role, &self.rt, None, None, by)); // it logs its own row; a second press does nothing
        }
        let now = &|| self.map(team_name).unwrap_or_default();
        Ok(panes::act(team_name, role, fix, button, now, &self.rt, None, None, by))
    }

    pub fn detail(&self, team_name: &str, role: &str) -> Result<Value, BrainError> {
        let now = status::now_utc();
        let (rows, agents, found) = self.resolve(team_name, now);
        let (st, roster) = (settings::load(None), newteam::roster(team_name, None));
        let built = build(
            team_name,
            &rows,
            &agents,
            now,
            &self.read(),
            &self.answers,
            &self.today,
            &st,
            found,
            &roster,
            &self.limits(now),
        );
        Ok(detail_of(role, &built, &agents, &roster, now, &rows, st["show_commands"] == true))
    }

    pub fn tip(&self, team_name: &str, tip: &str) -> Result<Value, BrainError> {
        Ok(apply_tip(team_name, tip, &self.map(team_name)?))
    }

    pub fn stop(&self, team_name: &str) -> Result<Value, BrainError> {
        let n = team::stop(&self.rt, team_name)?;
        let extra = Map::from_iter([("title".into(), json!(format!("Stopped {team_name}")))]);
        let reason = format!("You stopped its {n} agent(s).");
        live::record(live::Record {
            action: "stop_team",
            agent: team_name,
            reason: &reason,
            team: Some(team_name),
            extra,
            ..Default::default()
        });
        Ok(json!({"stopped": n}))
    }

    /// "Today, agent by agent": each agent's busy spans from its logs, and its current wait (asking, stuck,
    /// waiting) as an open span. shortcut: only the current wait is known; earlier waits aren't recorded, so they
    /// show as gaps. Record pane states over time if the timeline needs them.
    pub fn timeline(&self, team_name: &str) -> Result<Value, BrainError> {
        let now = status::now_utc();
        let built = self.map(team_name)?;
        let rows = self.assieme_rows(Some(team_name));
        let sessions = sessions_of(&rows, &self.today.sessions());
        let iso = |ms: i64| Timestamp::from_millisecond(ms).map_or(Value::Null, |t| json!(t.to_string()));
        let out: Vec<Value> = objects(&built, "panes")
            .iter()
            .map(|p| {
                let role = text(p, "role");
                let mine: Vec<&Session> = sessions.iter().filter(|x| x.agent == role).collect();
                let busy = busy_spans(&mine, midnight(now));
                let open = p["state"] == "working";
                let mut spans: Vec<Value> = busy
                    .iter()
                    .enumerate()
                    .map(|(i, &(a, b))| {
                        let last = open && i + 1 == busy.len();
                        json!({"from": iso(a), "to": if last { Value::Null } else { iso(b) }, "state": "busy"})
                    })
                    .collect();
                if panes::URGENT.contains(&text(p, "state")) {
                    let since = now.as_millisecond() - p["since_s"].as_i64().unwrap_or(0) * 1000;
                    spans.push(json!({"from": iso(since), "to": null, "state": "waiting"}));
                }
                json!({"role": role, "spans": spans})
            })
            .collect();
        Ok(json!({"roles": out}))
    }

    /// Send the notes held for an agent now, instead of with its next turn.
    pub fn send_held(&self, team_name: &str, role: &str) -> Result<Value, BrainError> {
        let Some(row) = self.live_row(team_name, role) else {
            return Err(BrainError::new(format!("{role} isn't running.")));
        };
        let sent = quiet::send_now(&quiet::real(text(&row, "cwd")));
        if sent > 0 {
            live::record(live::Record {
                action: "deliver",
                agent: role,
                reason: "You sent the held notes now.",
                team: Some(team_name),
                ..Default::default()
            });
        }
        Ok(json!({"sent": sent}))
    }

    /// Saved teams that aren't running, last stopped first, with their last run. Teams last active before Clear
    /// history are left out until they run again.
    pub fn recent(&self) -> Value {
        let mut out: Vec<(i64, Value)> = vec![];
        let cleared = crate::settings::load(None)["recent_cleared_ms"].as_i64().unwrap_or(0);
        let now = status::now_utc();
        let Ok(dirs) = std::fs::read_dir(newteam::teams_dir()) else { return json!({"teams": []}) };
        for dir in dirs.flatten() {
            let name = dir.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue; // a team folder being swapped in
            }
            let Ok(tm) = crate::preset::load(&dir.path(), false) else { continue };
            let rows = self.assieme_rows(Some(&name));
            if rows.iter().any(|r| r["state"] == "live") {
                continue;
            }
            let done = activity::list_rows(Some(&name), "all", None, None);
            let run = run_of(&rows, &objects(&done, "rows"), &name);
            let saved = std::fs::metadata(dir.path().join("team.toml")).and_then(|m| m.modified()).ok();
            let ms = rows.iter().filter_map(|r| r["status_ms"].as_i64()).max().unwrap_or_else(|| {
                saved.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as i64)
            });
            if ms <= cleared {
                continue;
            }
            let goal = crate::brief::load(&name)["goal"].clone();
            out.push((
                ms,
                json!({"name": name, "project": tm.project, "task": goal,
                                 "stopped_at": stopped_at(ms, now),
                                 "minutes": run["minutes"].as_i64().unwrap_or(0),
                                 "tasks_done": run["tasks_done"].as_i64().unwrap_or(0)}),
            ));
        }
        out.sort_by_key(|(ms, _)| -ms);
        json!({"teams": out.into_iter().take(RECENT_TEAMS).map(|(_, t)| t).collect::<Vec<_>>()})
    }

    /// Clear history: hide the teams listed now from Recent teams. Nothing else changes.
    pub fn clear_recent(&self) -> Result<Value, BrainError> {
        crate::settings::set_value("recent_cleared_ms", &json!(status::now_utc().as_millisecond()), None)?;
        Ok(json!({"teams": []}))
    }

    /// The live terminal row of one agent.
    fn live_row(&self, team_name: &str, role: &str) -> Option<Value> {
        let labels = BTreeMap::from([(team::TEAM.to_string(), team_name.to_string())]);
        let rows = self.rt.list(&labels, false).unwrap_or_default();
        rows.into_iter().find(|r| r["labels"][team::ROLE] == role && r["state"] == "live")
    }

    /// Stop one agent from the app. Unlike `mcp.stop_agent` it stays in the saved team, so Start again restarts it.
    pub fn stop_agent(&self, team_name: &str, role: &str) -> Result<Value, BrainError> {
        let Some(row) = self.live_row(team_name, role) else {
            return Err(BrainError::new(format!("{role} isn't running.")));
        };
        let address = text(&row, "address");
        self.rt.kill(address)?;
        live::record(live::Record {
            action: "stop_agent",
            agent: role,
            reason: "You stopped it. Its copy and changes stay, ready to review.",
            team: Some(team_name),
            address: Some(address),
            ..Default::default()
        });
        Ok(json!({"ok": true, "detail": format!("{role} stopped.")}))
    }

    /// Give a paused or stuck agent a hint in the person's words; one paused after a fix is let go on first.
    pub fn hint(&self, team_name: &str, role: &str, text: &str) -> Result<Value, BrainError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(BrainError::new("Write the hint first."));
        }
        let Some(row) = self.live_row(team_name, role) else {
            return Err(BrainError::new(format!("{role} isn't running.")));
        };
        let _ = fixes::resume(team_name, role, &self.rt, None, None, "you"); // not paused: nothing to resume
        let address = util::text(&row, "address");
        let sent = self.rt.send(address, text, 30.0);
        live::record(live::Record {
            action: "hint",
            agent: role,
            reason: "You gave it a hint.",
            failed: sent.is_err(),
            team: Some(team_name),
            address: Some(address),
            extra: fixes::obj(json!({"title": format!("Gave {role} a hint")})),
            ..Default::default()
        });
        sent?;
        let at = status::now_utc().to_zoned_datetime(TimeZone::system()).strftime("%H:%M").to_string();
        Ok(json!({"ok": true, "detail": format!("Sent your hint. {role} is working again."), "at": at}))
    }

    /// What the agent works on (its card in Doing) and, once it reported done, its own summary.
    pub fn work(&self, team_name: &str, role: &str) -> Value {
        let board = tasks::board(team_name);
        let card = objects(&board, "cards").into_iter().find(|c| c["status"] == "doing" && c["role"] == role);
        let finished = crate::reports::finished(team_name, role, self.live_row(team_name, role).as_ref());
        let at =
            finished.as_ref().and_then(|f| f["ms"].as_f64()).and_then(|ms| Timestamp::from_millisecond(ms as i64).ok());
        json!({
            "task": card.as_ref().map(|c| c["title"].clone()), "part": card.as_ref().map(|c| c["id"].clone()),
            "summary": finished.as_ref().map(|f| f["note"].clone()),
            "finished_at": at.map(|t| t.to_zoned_datetime(TimeZone::system()).strftime("%H:%M").to_string()),
        })
    }

    /// Bring an agent started outside Assieme in: a new agent in its own copy that picks up the same conversation.
    /// The outside session is left running.
    pub fn bring_in(&self, name: &str) -> Result<Value, BrainError> {
        let (_, groups) = self.found(status::now_utc());
        let Some((group, a)) = groups.iter().find_map(|(g, xs)| xs.iter().find(|a| a.name == name).map(|a| (g, a)))
        else {
            return Err(BrainError::new(format!("{name} isn't running outside Assieme any more.")));
        };
        let kind = a.source.as_str();
        if !["claude", "codex"].contains(&kind) {
            return Err(BrainError::new("Only Claude Code and Codex conversations can be picked up."));
        }
        let cwd = a.cwd.clone().unwrap_or_default();
        let top = crate::worktree::run(&cwd, &["rev-parse", "--show-toplevel"]);
        if !top.ok {
            return Err(BrainError::new(format!(
                "{name} isn't working in a git project, so it can't get its own copy."
            )));
        }
        let session = match kind {
            "claude" => a.path.file_stem().map(|s| s.to_string_lossy().into_owned()),
            _ => a.thread.clone(),
        };
        // a running team of that name joins only when it works in the same project: elsewhere `--resume` wouldn't
        // find the conversation copied for this project's copy
        let same =
            self.starter.project_of(group).is_some_and(|p| real(Some(p.as_str())) == real(Some(top.out.as_str())));
        let running = same && self.assieme_rows(Some(group)).iter().any(|r| r["state"] == "live");
        let taken: BTreeSet<String> = newteam::roster(group, None).into_keys().collect();
        let role_name = (1..)
            .map(|n| if n == 1 { "builder".to_string() } else { format!("builder-{n}") })
            .find(|n| !taken.contains(n))
            .unwrap_or_default();
        let mut role = json!({"name": role_name, "agent": kind, "job": "builder", "checkout": "branch", "parent": null,
                              "brief": newteam::kind_brief("builder"), "kind": "builder", "level": "safe"});
        if let Some(id) = &session {
            role["resume"] = json!(id);
            if kind == "claude" {
                // Claude Code finds a conversation by the folder it runs in: copy it to the new copy's folder.
                let copy = format!("{}/.assieme/worktrees/{role_name}", top.out);
                let dir = self.claude_dir.join(crate::adapters::claude_project_name(&copy));
                let _ =
                    std::fs::create_dir_all(&dir).and_then(|_| std::fs::copy(&a.path, dir.join(format!("{id}.jsonl"))));
            }
        }
        let got = if running {
            self.starter.add_agent(group, &role)?
        } else {
            // a stopped saved team of that name keeps its agents: the new team gets a name of its own
            let saved = newteam::team_folder(&newteam::teams_dir(), group).is_ok_and(|f| f.join("team.toml").exists())
                || self.assieme_rows(Some(group)).iter().any(|r| r["state"] == "live");
            self.starter.start(
                &top.out,
                "",
                &[role],
                &json!({}),
                (!saved && newteam::valid_team_name(group)).then_some(group.as_str()),
                None,
                &[],
            )?
        };
        Ok(json!({"team": got["team"].as_str().unwrap_or(group), "role": role_name}))
    }

    /// Sign in for an agent that couldn't start; it restarts by itself once its tool says it is signed in.
    pub fn signin(self: &Arc<Self>, team_name: &str, role: &str) -> Result<Value, BrainError> {
        let roster = newteam::roster(team_name, None);
        let Some(kind) = roster.get(role).and_then(|r| r["agent"].as_str()).map(String::from) else {
            return Err(BrainError::new(format!("No agent named {role} in {team_name}.")));
        };
        let opened = crate::setup::signin(&self.rt, &kind)?;
        let address = opened["address"].as_str().unwrap_or("").to_string();
        let key = format!("{team_name}/{role}");
        if !SIGNIN_WATCHED.lock().unwrap_or_else(|e| e.into_inner()).insert(key.clone()) {
            return Ok(opened); // Sign in pressed again: the watcher already running restarts it, once
        }
        let (brain, team_name, role) = (self.clone(), team_name.to_string(), role.to_string());
        std::thread::spawn(move || {
            let _done = Unwatch(key);
            for _ in 0..crate::setup::SIGNIN_WAIT_S / 3 {
                std::thread::sleep(std::time::Duration::from_secs(3));
                if crate::setup::signin_outcome(&brain.rt, &kind, &address)["state"] != "waiting" {
                    break;
                }
            }
            if crate::setup::signin_outcome(&brain.rt, &kind, &address)["state"] == "signed_in" {
                brain.starter.forget(&team_name, &role);
                let _ = agenttools::restart(&newteam::teams_dir(), &brain.rt, &team_name, &role);
            }
        });
        Ok(opened)
    }

    /// pane.act from the app: an answer waits `panes::HOLD` so Undo can take it back; anything else acts now.
    pub fn act_held(
        self: &Arc<Self>,
        team_name: &str,
        role: &str,
        fix: &str,
        button: &str,
    ) -> Result<Value, BrainError> {
        let view = self.map(team_name)?;
        let b = objects(&view, "panes")
            .into_iter()
            .find(|p| p["role"] == role && p["fix"]["id"] == fix)
            .and_then(|p| objects(&p["fix"], "buttons").into_iter().find(|b| b["id"] == button));
        let Some(b) = b.filter(|b| b["kind"] == "answer" || b["kind"] == "menu") else {
            return self.act(team_name, role, fix, button, "you");
        };
        let (brain, args) = (self.clone(), [team_name, role, fix, button].map(String::from));
        let send = move || {
            // a failed press already logs its row; an answer that couldn't be sent at all gets one here
            let why = match brain.act(&args[0], &args[1], &args[2], &args[3], "you") {
                Err(e) => Some(e.message),
                Ok(v) if v["detail"] == panes::CHANGED => {
                    Some("Its question changed before your answer was sent. Take a look.".to_string())
                }
                Ok(_) => None,
            };
            if let Some(detail) = why {
                live::record(live::Record {
                    action: "answer",
                    agent: &args[1],
                    detail: &detail, // failed rows show the detail
                    failed: true,
                    team: Some(&args[0]),
                    ..Default::default()
                });
            }
        };
        let id = panes::hold(json!({"team": team_name, "role": role}), send, panes::HOLD);
        let now = status::now_utc();
        let until = (now + jiff::SignedDuration::try_from(panes::HOLD).unwrap_or_default()).as_millisecond();
        let at = now.to_zoned_datetime(TimeZone::system()).strftime("%H:%M").to_string();
        Ok(
            json!({"ok": true, "detail": "", "held": {"id": id, "role": role, "text": b["label"], "at": at, "until": until}}),
        )
    }

    pub fn teams(&self) -> Value {
        let (_, groups) = self.found(status::now_utc());
        let mut out: Vec<Value> = vec![];
        for r in self.assieme_rows(None) {
            let name = text(&r["labels"], team::TEAM);
            let at = out.iter().position(|t| t["name"] == name).unwrap_or_else(|| {
                out.push(json!({"name": name, "kind": "assieme", "agents": 0}));
                out.len() - 1
            });
            out[at]["agents"] = json!(out[at]["agents"].as_i64().unwrap_or(0) + (r["state"] == "live") as i64);
        }
        for (name, agents) in &groups {
            match out.iter_mut().find(|t| t["name"] == name.as_str()) {
                Some(t) if t["agents"] != 0 => {}
                Some(t) => *t = json!({"name": name, "kind": "found", "agents": agents.len()}),
                None => out.push(json!({"name": name, "kind": "found", "agents": agents.len()})),
            }
        }
        let found_agents: Vec<Value> = groups
            .iter()
            .flat_map(|(g, xs)| {
                xs.iter().map(move |a| json!({"name": a.name, "cwd": real(a.cwd.as_deref()), "group": g}))
            })
            .collect();
        for t in out.iter_mut().filter(|t| t["agents"] != 0) {
            // the This Mac menu and the menu bar: who needs the person, and the roles running; a team started outside
            // Assieme too, so the window's "another team needs you" dot agrees with the menu bar
            let panes = self.map(text(t, "name")).map(|b| objects(&b, "panes")).unwrap_or_default();
            let asking: Vec<&Value> = panes.iter().filter(|p| needs_you(p)).map(|p| &p["role"]).collect();
            t["need"] = json!(asking.len());
            t["asking"] = json!(asking); // the stop sheet names whose question waits
            t["roles"] =
                json!(panes.iter().filter(|p| p["state"] != "exited").map(|p| p["role"].clone()).collect::<Vec<_>>());
            t["host"] = Value::Null; // this Mac; a team on another machine carries its machine
        }
        json!({"teams": out.into_iter().filter(|t| t["agents"] != 0).collect::<Vec<_>>(), "found_agents": found_agents})
    }

    pub fn change_setting(&self, key: &str, value: &Value) -> Result<Value, BrainError> {
        match key.split_once('.') {
            Some(("fixes", sub)) => {
                settings::check(key, value)?;
                activity::change_fix(sub, value.as_str().unwrap_or(""), None, None)?;
            }
            Some(("practices", sub)) => {
                settings::check(key, value)?;
                activity::change_practice(sub, value == true, &self.rt, None, None)?;
            }
            _ => drop(settings::set_value(key, value, None)?),
        }
        Ok(settings::load(None))
    }

    pub fn run_found(&self, team_name: &str, on: bool) -> Result<Value, BrainError> {
        let old = settings::load(None)["run_found"][team_name] == true;
        settings::set_value(&format!("run_found.{team_name}"), &json!(on), None)?;
        let mut extra = Map::from_iter([("old".into(), json!(old)), ("new".into(), json!(on))]);
        if !on {
            extra.insert("title".into(), json!(format!("Stopped running {team_name}")));
        }
        let reason = if on { "You let Assieme run this team." } else { "You took this team back." };
        live::record(live::Record {
            action: "run_found",
            agent: team_name,
            reason,
            team: Some(team_name),
            extra,
            ..Default::default()
        });
        Ok(json!({"ok": true}))
    }

    pub fn pairs(&self, team_name: Option<&str>) -> Value {
        let now = status::now_utc();
        let rows = self.assieme_rows(None);
        let day = midnight(now);
        let today_only: Vec<Value> = live::recent_actions(None, activity::MAX_ROWS)
            .into_iter()
            .filter(|e| status::parse_ts(&e["at"]).unwrap_or(day) >= day)
            .collect();
        let mut out = vec![];
        for mut p in quiet::pairs() {
            let mut saved = Value::Null;
            let names: BTreeSet<&str> = rows
                .iter()
                .filter(|r| real(r["cwd"].as_str()).as_deref() == p["to_cwd"].as_str())
                .map(|r| text(&r["labels"], team::TEAM))
                .collect();
            for name in names {
                let mine: Vec<Value> =
                    rows.iter().filter(|r| text(&r["labels"], team::TEAM) == name).cloned().collect();
                let by_cwd: BTreeMap<String, String> = mine
                    .iter()
                    .filter_map(|r| {
                        Some((real(r["cwd"].as_str())?, aliases(std::slice::from_ref(r)).remove(text(r, "address"))?))
                    })
                    .collect();
                let rep = team_report(&mine, &self.today.sessions(), now);
                let at = |k: &str| p[k].as_str().and_then(|c| by_cwd.get(c));
                let edge = objects(&rep, "edges").into_iter().find(|e| {
                    at("from_cwd").is_some_and(|f| e["from"] == f.as_str())
                        && at("to_cwd").is_some_and(|t| e["to"] == t.as_str())
                });
                let total: i64 =
                    rep["agents"].as_object().map_or(0, |a| a.values().filter_map(|x| x["tokens"].as_i64()).sum());
                saved = json!(quiet::savings(&p, &today_only, &edge.unwrap_or(Value::Null), total));
            }
            p["saved"] = saved;
            out.push(p);
        }
        let choices: Vec<Value> = rows
            .iter()
            .filter(|r| {
                r["state"] == "live" && team_name.is_none_or(|t| t.is_empty() || text(&r["labels"], team::TEAM) == t)
            })
            .map(|r| json!({"role": r["labels"][team::ROLE], "cwd": real(r["cwd"].as_str())}))
            .collect();
        json!({"pairs": out, "agents": choices, "held": quiet::held().values().map(Vec::len).sum::<usize>()})
    }

    pub fn set_pair(&self, from_cwd: &str, to_cwd: &str, label: &str, on: bool) -> Result<Value, BrainError> {
        quiet::set_pair(from_cwd, to_cwd, label, on);
        if on {
            let to = real(Some(to_cwd));
            let rows = self.assieme_rows(None);
            let owner =
                rows.iter().find(|r| real(r["cwd"].as_str()) == to).and_then(|r| r["labels"][team::TEAM].as_str());
            let extra = Map::from_iter([("pair".into(), json!([real(Some(from_cwd)), to, label]))]);
            live::record(live::Record {
                action: "quiet",
                agent: label,
                reason: "You added this in Settings.",
                team: owner,
                extra,
                ..Default::default()
            });
        }
        Ok(json!({"ok": true}))
    }

    pub fn set_budget(&self, team_name: &str, limits: &Value, at_limit: &str) -> Result<Value, BrainError> {
        let bud = self.map(team_name)?["budget"].take();
        if bud.is_null() {
            return Err(BrainError::new("Limits are for teams started in Assieme."));
        }
        let used = objects(&bud, "agents")
            .iter()
            .map(|a| (text(a, "role").to_string(), a["used"].as_i64().unwrap_or(0)))
            .collect();
        budget::set_limits(
            team_name,
            limits,
            at_limit,
            &self.rt,
            &used,
            bud["used"].as_i64().unwrap_or(0),
            None,
            None,
        )?;
        self.map(team_name)
    }

    /// The loop's step: fixes, budgets, notifications. Returns what it logged.
    pub fn tick(&self, now: Option<Timestamp>, announce: Option<&Notify>) -> Vec<Value> {
        let now = now.unwrap_or_else(status::now_utc);
        self.today.refresh(now);
        let st = settings::load(None);
        self.act_on_nudges(&st, now);
        let (limited, paused) = (budget::teams(), fixes::paused_teams()); // a pause ends by itself even once every fix asks first
        let auto = st["fixes"].as_object().is_some_and(|f| f.values().any(|v| v == "auto"));
        if limited.is_empty() && !auto && paused.is_empty() {
            return vec![];
        }
        let names: BTreeSet<String> = self
            .assieme_rows(None)
            .iter()
            .filter(|r| r["state"] == "live")
            .map(|r| text(&r["labels"], team::TEAM).to_string())
            .collect();
        let views: BTreeMap<String, Value> = names
            .iter()
            .filter(|n| auto || limited.contains(*n) || paused.contains(*n))
            .map(|n| (n.clone(), self.built(n, now).0))
            .collect();
        for n in names.intersection(&limited) {
            budget::check(n, &views[n], &self.rt, now, announce, None);
        }
        if !auto && paused.is_empty() {
            return vec![];
        }
        let mut done =
            if auto { run_automatic(&views, &st, &self.rt, now, &self.problem_tokens(&views, now)) } else { vec![] };
        if st["fixes"]["quiet"] == "auto" {
            done.extend(hold_automatically(&views, now));
        }
        let all: Vec<Value> = views.into_values().collect();
        done.extend(fixes::check_outcomes(&all, &self.rt, None, Some(now)));
        fixes::press_pending(&all, &self.rt, now, None);
        done
    }

    /// (team, role) -> (tokens now, tokens when its problem began), for the panes that have a problem.
    fn problem_tokens(&self, views: &BTreeMap<String, Value>, now: Timestamp) -> Tokens {
        let mut out = BTreeMap::new();
        for (n, built) in views {
            let rep = team_report(&self.assieme_rows(Some(n)), &self.today.sessions(), now);
            for p in objects(built, "panes").iter().filter(|p| !p["fix"].is_null()) {
                let role = text(p, "role");
                let t = rep["agents"][role]["tokens"].as_i64();
                let began = now - jiff::SignedDuration::from_secs(p["since_s"].as_i64().unwrap_or(0));
                out.insert(
                    (n.clone(), role.to_string()),
                    (t, t.and_then(|t| fixes::start_tokens(n, role, began, Some(t), now))),
                );
            }
        }
        out
    }

    /// Today's sessions, read at most once per tick.
    pub fn today(&self) -> Arc<Vec<Session>> {
        self.today.sessions()
    }

    pub fn handlers(this: Arc<Brain>) -> Handlers {
        let mut out: Handlers = vec![];
        let mut add = |name: &'static str, f: Call| {
            let brain = this.clone();
            out.push((name, Box::new(move |p, _| f(&brain, &p))));
        };
        let teams_dir = newteam::teams_dir;
        add("team.improve", Box::new(|b, p| improve::check(b, arg(p, "team")?, None, None, None)));
        add(
            "team.improve_apply",
            Box::new(|b, p| {
                let ids: Vec<String> =
                    p["ids"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect();
                improve::apply(b, arg(p, "team")?, &ids, None, None, None)
            }),
        );
        add("team.view", Box::new(|b, p| b.view(arg(p, "team")?)));
        add("team.map", Box::new(|b, p| b.map(arg(p, "team")?)));
        add("agent.detail", Box::new(|b, p| b.detail(arg(p, "team")?, arg(p, "role")?)));
        add(
            "tools.find",
            Box::new(|_, p| Ok(agenttools::find(arg(p, "kind")?, p["project"].as_str(), p["own_copy"] != false))),
        );
        add(
            "tools.suggest",
            Box::new(|_, p| {
                Ok(agenttools::suggest(
                    arg(p, "role_kind")?,
                    arg(p, "kind")?,
                    p["project"].as_str(),
                    p["own_copy"] != false,
                ))
            }),
        );
        add(
            "agent.set_tools",
            Box::new(move |_, p| {
                let off: Vec<String> = p["tools_off"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(String::from)
                    .collect();
                let saved = agenttools::set_tools(
                    &teams_dir(),
                    arg(p, "team")?,
                    arg(p, "role")?,
                    &off,
                    p["tools_new"] == true,
                )?;
                Ok(json!({"ok": true, "id": saved["id"]}))
            }),
        );
        add(
            "agent.restart",
            Box::new(move |b, p| {
                b.starter.forget(arg(p, "team")?, arg(p, "role")?); // Try again on a failed start
                agenttools::restart(&teams_dir(), &b.rt, arg(p, "team")?, arg(p, "role")?)
            }),
        );
        add(
            "team.move_kind",
            Box::new(move |b, p| agenttools::move_kind(&teams_dir(), &b.rt, arg(p, "team")?, arg(p, "from")?)),
        );
        add(
            "agent.remove",
            Box::new(|b, p| {
                b.starter.forget(arg(p, "team")?, arg(p, "role")?);
                remove_agent(&b.rt, arg(p, "team")?, arg(p, "role")?)
            }),
        );
        add("agent.tools", Box::new(move |_, p| agenttools::for_agent(&teams_dir(), arg(p, "team")?, arg(p, "role")?)));
        add("team.band", Box::new(|_, p| Ok(newteam::band(arg(p, "team")?, None))));
        add(
            "agent.set_musician",
            Box::new(|_, p| Ok(newteam::set_musician(arg(p, "team")?, arg(p, "role")?, arg(p, "musician")?, None)?)),
        );
        add("tip.apply", Box::new(|b, p| b.tip(arg(p, "team")?, arg(p, "tip")?)));
        add(
            "team.add_agent",
            Box::new(|b, p| {
                // Add agent's First task: in its brief, so it starts on it, and on the board, given to it
                let (team_name, task) = (arg(p, "team")?, p["task"].as_str().unwrap_or("").trim());
                let mut role = p["role"].clone();
                if !task.is_empty() {
                    let brief = role["brief"]
                        .as_str()
                        .filter(|b| !b.trim().is_empty())
                        .map_or_else(|| newteam::kind_brief(role["kind"].as_str().unwrap_or("")), String::from);
                    role["brief"] = json!(format!("{}\n\n{}{task}", brief.trim_end(), team::FIRST_TASK));
                }
                let got = b.starter.add_agent(team_name, &role)?;
                if !task.is_empty() {
                    tasks::add(team_name, task, role["name"].as_str(), "you", None)?;
                }
                Ok(got)
            }),
        );
        add("team.stop", Box::new(|b, p| b.stop(arg(p, "team")?)));
        add(
            "budget.set",
            Box::new(|b, p| b.set_budget(arg(p, "team")?, &p["limits"], p["at_limit"].as_str().unwrap_or("pause"))),
        );
        add("teams.list", Box::new(|b, _| Ok(b.teams())));
        add(
            "activity.list",
            Box::new(|_, p| {
                Ok(activity::list_rows(p["team"].as_str(), p["filter"].as_str().unwrap_or("all"), None, None))
            }),
        );
        add("activity.undo", Box::new(|b, p| Ok(activity::undo(arg(p, "id")?, &b.rt, None, None))));
        add("settings.get", Box::new(|_, _| Ok(settings::load(None))));
        add("settings.set", Box::new(|b, p| b.change_setting(arg(p, "key")?, &p["value"])));
        add("quiet.pairs", Box::new(|b, p| Ok(b.pairs(p["team"].as_str()))));
        add("ladder.status", Box::new(|_, _| Ok(crate::ladder::pauserules::status(&crate::quiet::state_dir()))));
        add(
            "quiet.set",
            Box::new(|b, p| {
                b.set_pair(arg(p, "from_cwd")?, arg(p, "to_cwd")?, p["label"].as_str().unwrap_or(""), p["on"] != false)
            }),
        );
        add("team.run_found", Box::new(|b, p| b.run_found(arg(p, "team")?, p["on"] == true)));
        add("groups.set", Box::new(|_, p| settings::set_value("groups", &p["groups"], None)));
        add("agent.stop", Box::new(|b, p| b.stop_agent(arg(p, "team")?, arg(p, "role")?)));
        add(
            "fix.stop",
            Box::new(|_, p| {
                let (team_name, role) = (arg(p, "team")?, arg(p, "role")?);
                let n = fixes::stop_checking(team_name, role, None, None);
                let detail = if n == 0 { format!("Assieme isn't fixing {role} now.") } else { String::new() };
                Ok(json!({"ok": n > 0, "detail": detail}))
            }),
        );
        add(
            "answer.undo",
            Box::new(|_, p| {
                let ok = panes::unhold(arg(p, "id")?);
                Ok(json!({"ok": ok, "detail": if ok { "" } else { "It can no longer be undone." }}))
            }),
        );
        add("agent.hint", Box::new(|b, p| b.hint(arg(p, "team")?, arg(p, "role")?, arg(p, "text")?)));
        add("agent.bring_in", Box::new(|b, p| b.bring_in(arg(p, "name")?)));
        add("team.timeline", Box::new(|b, p| b.timeline(arg(p, "team")?)));
        add("held.send_now", Box::new(|b, p| b.send_held(arg(p, "team")?, arg(p, "role")?)));
        add(
            "budget.warn_at",
            Box::new(|b, p| {
                budget::set_warn_at(arg(p, "team")?, p["percent"].as_i64())?;
                b.map(arg(p, "team")?)
            }),
        );
        add(
            "budget.allow_more",
            Box::new(|b, p| {
                let add = p["tokens"].as_i64().unwrap_or(0);
                budget::allow_more(arg(p, "team")?, arg(p, "scope")?, add, &b.rt, None, None)?;
                b.map(arg(p, "team")?)
            }),
        );
        add("teams.recent", Box::new(|b, _| Ok(b.recent())));
        add("teams.clear_recent", Box::new(|b, _| b.clear_recent()));
        add("agent.work", Box::new(|b, p| Ok(b.work(arg(p, "team")?, arg(p, "role")?))));
        let b = this.clone();
        out.push((
            "pane.act",
            Box::new(move |p: Value, _: &crate::server::Call| {
                b.act_held(arg(&p, "team")?, arg(&p, "role")?, arg(&p, "fix")?, arg(&p, "button")?)
            }),
        ));
        let b = this.clone();
        out.push((
            "agent.signin",
            Box::new(move |p: Value, _: &crate::server::Call| b.signin(arg(&p, "team")?, arg(&p, "role")?)),
        ));
        out
    }
}

#[cfg(test)]
mod found_tests {
    use super::*;

    #[test]
    fn a_removed_agents_finished_terminal_is_not_listed() {
        let pane = |role: &str, state: &str| json!({"role": role, "state": state});
        let roster = BTreeMap::from([("builder".to_string(), json!({}))]);
        let mut panes = vec![pane("builder", "exited"), pane("gone", "exited"), pane("gone-live", "working")];
        forget_removed(&mut panes, &roster);
        assert_eq!(panes, vec![pane("builder", "exited"), pane("gone-live", "working")]);
        let mut found = vec![pane("x", "exited")];
        forget_removed(&mut found, &BTreeMap::new()); // no saved team: nothing to compare with
        assert_eq!(found.len(), 1);
    }

    /// Recent teams: a team with no terminal rows left still says when it stopped, with the day when not today.

    #[test]
    fn todays_same_command_nudge_is_skipped_while_the_ladder_nudges() {
        let stages = |claude: &str| json!({"nudges": {"claude": claude, "codex": "shadow"}});
        let (on, today) = (settings::defaults(), json!({"ladder": {"nudges": "today"}}));
        let same = live::SAME_COMMAND_NUDGE;
        assert!(ladder_takes("nudge", same, "claude", &on, &stages("arms")));
        assert!(ladder_takes("nudge", same, "claude", &on, &stages("live")));
        assert!(!ladder_takes("nudge", same, "claude", &on, &stages("shadow")), "shadow sends nothing");
        assert!(!ladder_takes("nudge", same, "codex", &on, &stages("live")), "per agent kind");
        assert!(!ladder_takes("nudge", same, "claude", &today, &stages("live")), "today's rule");
        assert!(!ladder_takes("nudge", "assieme: no progress for a while.", "claude", &on, &stages("live")));
        assert!(!ladder_takes("compact", same, "claude", &on, &stages("live")));
    }

    #[test]
    fn stopped_at_names_the_day_unless_it_is_today() {
        let now = Timestamp::from_second(1_800_000_000).unwrap();
        assert_eq!(stopped_at(0, now), "");
        let today = stopped_at(now.as_millisecond() - 60_000, now);
        assert_eq!(today.len(), 5, "{today}");
        let earlier = stopped_at(now.as_millisecond() - 3 * 86_400_000, now);
        assert!(earlier.contains(" on ") && !earlier.contains(" 0"), "{earlier}");
    }

    /// A read-only agent works in the project folder itself: just after its team stops, its session is still
    /// Assieme's, not an agent started outside; long after, an agent there is the person's own.
    #[test]
    fn a_folder_assieme_just_stopped_in_is_still_assieme_s() {
        let now = 10_000_000u64;
        let rows = [
            json!({"cwd": "/p/live", "state": "live", "finished_ms": null}),
            json!({"cwd": "/p/just", "state": "finished", "finished_ms": now - 30_000}),
            json!({"cwd": "/p/long", "state": "finished", "finished_ms": now - 3_600_000}),
        ];
        let got: Vec<String> = assieme_cwds(&rows, now).into_iter().collect();
        assert_eq!(got, ["/p/just", "/p/live"]);
    }

    /// A merged agent's log lives on in its old copy: it is no found team, while the person's own agent is.
    #[test]
    fn an_agent_in_assieme_s_copy_is_never_a_found_team() {
        let agent = |name: &str, cwd: &str| {
            let mut a = Agent::new(name, "claude", Path::new("/x.jsonl"));
            a.cwd = Some(cwd.into());
            a
        };
        let agents = [agent("mine", "/p/app"), agent("builder", "/p/app/.assieme/worktrees/builder")];
        let names: Vec<String> = found_groups(&agents, &Map::new(), &BTreeSet::new())
            .into_iter()
            .flat_map(|(_, a)| a)
            .map(|a| a.name)
            .collect();
        assert_eq!(names, ["mine"]);
    }

    /// A running team's "Last at" is from this run only; a stopped team keeps its last row, however old.
    #[test]
    fn a_new_run_never_shows_an_older_team_s_last_activity() {
        let old = json!({"day": "2026-11-08", "at": "10:00"});
        let ms = row_ms(&json!({"day": "2026-11-29", "at": "15:00"})).unwrap();
        let running = [json!({"state": "live", "created_ms": ms})];
        let today = row_ms(&json!({"day": "2026-11-29", "at": "00:00"})).unwrap();
        assert!(last_row(std::slice::from_ref(&old), &running, false, today).is_none());
        assert!(last_row(std::slice::from_ref(&old), &running, true, today).is_some());
        let now = json!({"day": "2026-11-29", "at": "15:00"});
        assert!(
            last_row(std::slice::from_ref(&now), &running, false, today).is_some(),
            "the start's own minute counts"
        );
        let watched = [json!({"state": "live"})]; // no start Assieme knows: only today's rows
        assert!(last_row(std::slice::from_ref(&old), &watched, false, today).is_none());
        assert!(last_row(std::slice::from_ref(&now), &watched, false, today).is_some());
    }
}

#[cfg(test)]
mod press_tests {
    use super::*;
    use crate::review::testkit::{ENV, FakeCore, Temp};

    /// A poll reuses the shared reading for 5 s; a press right after it reads the logs again.
    #[test]
    fn a_press_reads_fresh() {
        let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = Temp::new();
        // SAFETY: every test that sets the variable holds testkit::ENV; the rest only read it
        unsafe { std::env::set_var("XDG_STATE_HOME", tmp.state()) };
        let sock = tmp.0.join("core.sock");
        let _core = FakeCore::start(&sock, [("terminal.list", json!({"terminals": []}))].into());
        let rt = Runtime::new("t", Some(sock));
        let starter = Arc::new(Starter::new(rt.clone(), tmp.0.join("teams"), Box::new(Default::default)));
        let brain = Brain::new(tmp.0.join("claude"), tmp.0.join("codex"), rt, starter, Arc::new(Answers::new()));
        let now = status::now_utc();
        let at = |min: i64| (now - jiff::SignedDuration::from_mins(min)).to_string();
        let log = tmp.0.join("claude/-p/s1.jsonl");
        std::fs::create_dir_all(log.parent().unwrap()).unwrap();
        let rows = [
            json!({"type": "user", "timestamp": at(10), "cwd": tmp.0.join("work"), "message": {"role": "user", "content": "go"}}),
            json!({"type": "assistant", "timestamp": at(9), "message": {"content": [{"type": "text", "text": "ok"}],
                   "stop_reason": "end_turn"}}),
        ];
        std::fs::write(&log, rows.iter().map(|r| format!("{r}\n")).collect::<String>()).unwrap();
        // `last`, not the state: the state also depends on which agents run on this machine
        let last = |agents: Vec<Agent>| agents[0].last.map(|t| t.as_second());
        assert_eq!(
            last(brain.one_view(|| brain.collect(now))),
            Some((now - jiff::SignedDuration::from_mins(9)).as_second())
        );
        let more = json!({"type": "user", "timestamp": at(0), "message": {"role": "user", "content": "more"}});
        std::fs::write(&log, std::fs::read_to_string(&log).unwrap() + &format!("{more}\n")).unwrap();
        let (_, agents, _) = brain.resolve("crew", now + std::time::Duration::from_secs(1));
        assert_eq!(last(agents), Some(now.as_second()));
    }
}

#[cfg(test)]
mod briefed_tests {
    use super::*;
    use crate::review::testkit::{ENV, FakeCore, Temp};

    /// Row 44: the window can tell an agent that never had its brief from one that waits for its parent.
    #[test]
    fn each_team_pane_says_whether_it_had_its_brief() {
        let _env = ENV.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = Temp::new();
        // SAFETY: every test that sets the variable holds testkit::ENV; the rest only read it
        unsafe { std::env::set_var("XDG_STATE_HOME", tmp.state()) };
        let sock = tmp.0.join("core.sock");
        let row = |role: &str, briefed: &str| {
            json!({"address": format!("crew-{role}"), "state": "live", "status": {"state": "idle"}, "cwd": tmp.0,
                   "labels": {team::TEAM: "crew", team::ROLE: role, team::BRIEFED: briefed}})
        };
        let terminals = json!({"terminals": [row("builder", "1"), row("codex-1", "")]});
        let _core = FakeCore::start(
            &sock,
            [("terminal.list", terminals), ("terminal.read", json!({"text": "> "})), ("terminal.get", json!({}))]
                .into(),
        );
        let rt = Runtime::new("t", Some(sock));
        let starter = Arc::new(Starter::new(rt.clone(), tmp.0.join("teams"), Box::new(Default::default)));
        let brain = Brain::new(tmp.0.join("claude"), tmp.0.join("codex"), rt, starter, Arc::new(Answers::new()));
        let (built, _, _) = brain.built("crew", status::now_utc());
        let briefed: BTreeMap<String, Value> =
            objects(&built, "panes").iter().map(|p| (text(p, "role").to_string(), p["briefed"].clone())).collect();
        assert_eq!(briefed.get("builder"), Some(&json!(true)), "{built}");
        assert_eq!(briefed.get("codex-1"), Some(&json!(false)), "{built}");
        let coming =
            objects(&built, "panes").into_iter().find(|p| p["role"] == "codex-1").unwrap()["brief_coming"].clone();
        assert_eq!(coming, json!(false), "no brief is on its way: the window says to restart it");
    }
}

#[cfg(test)]
mod timeline_tests {
    use super::*;
    use crate::model::Turn;

    #[test]
    fn busy_spans_run_from_each_turn_to_its_last_call_and_join_when_close() {
        let t = |hm: &str| -> Timestamp { format!("2026-11-28T{hm}:00Z").parse().unwrap() };
        let turn = |hm: &str| Turn { ts: Some(t(hm)), ..Turn::default() };
        let x = Session {
            turns: vec![turn("10:00"), turn("10:11"), turn("11:00")],
            samples: vec![(t("10:05"), 1), (t("10:10"), 1), (t("10:20"), 1), (t("11:00"), 1)],
            ..Session::default()
        };
        let ms = |hm: &str| t(hm).as_millisecond();
        // 10:00-10:10 and 10:11-10:20 are a minute apart: one span; 11:00 has no later call
        assert_eq!(busy_spans(&[&x], t("00:00")), vec![(ms("10:00"), ms("10:20")), (ms("11:00"), ms("11:00"))]);
        assert_eq!(busy_spans(&[&x], t("10:30")), vec![(ms("11:00"), ms("11:00"))], "before `since` is left out");
    }
}

#[cfg(test)]
mod today_tests {
    use super::*;
    use crate::adapters::{PARSES, tests::fixture};

    #[test]
    fn one_adapter_does_not_evict_the_other() {
        let d = fixture();
        let today = Today::new(&d.path().join("claude"), &d.path().join("codex"));
        // local midday of the fixture's second day: both refreshes share one midnight, and its rows are that day's
        let at = jiff::civil::date(2026, 12, 2).at(12, 0, 0, 0);
        let now = at.to_zoned_datetime(TimeZone::system()).unwrap().timestamp();
        PARSES.with(|c| c.set(0));
        today.refresh(now);
        assert_eq!(PARSES.with(|c| c.replace(0)), 6, "four Claude Code logs and two Codex logs");
        let first = today.sessions();
        assert!(first.iter().filter(|s| s.calls > 0).count() >= 6, "{first:?}");
        today.refresh(now + std::time::Duration::from_secs(REFRESH_S as u64 + 1));
        assert_eq!(PARSES.with(|c| c.get()), 0, "neither adapter's call dropped the other's sessions");
        assert_eq!(today.sessions(), first);
    }

    #[test]
    fn refresh_releases_the_lock_while_parsing() {
        let d = tempfile::tempdir().unwrap();
        let row = json!({"type": "user", "timestamp": "2026-12-01T10:00:00Z", "message": {"content": "x".repeat(200)}});
        let log = (row.to_string() + "\n").repeat(1 << 20 >> 8);
        for i in 0..60 {
            let p = d.path().join(format!("claude/-p{i}/s.jsonl"));
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, &log).unwrap();
        }
        let today = Today::new(&d.path().join("claude"), &d.path().join("codex"));
        std::thread::scope(|scope| {
            scope.spawn(|| today.refresh(Timestamp::now()));
            while today.got.lock().unwrap().1.is_none() {
                std::thread::yield_now();
            }
            // while not ready the refresh is parsing; it must not hold the lock then
            assert!(today.got.try_lock().is_ok(), "the lock is held during the parse");
            assert!(!today.ready(), "the refresh was still reading");
            today.sessions();
        });
        assert!(today.ready());
    }
}
