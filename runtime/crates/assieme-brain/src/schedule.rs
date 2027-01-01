//! Scheduled runs: a small team that starts on its own at set times, works on its own branches and stops when done.
//! The brain's tick fires runs. A time missed while the Mac slept runs once when it wakes; a run still going at the next
//! time is skipped. A run ends when its top agent reports done: the agents stop and their branches wait in Review.
//! Schedules are kept in schedules.json in the state folder.
use crate::live::Record;
use crate::prelude::*;
use crate::server::Method;
use crate::util::{lock, text};
use jiff::{Span, civil::Date, tz::TimeZone};
use regex::Regex;
use serde_json::json;

pub const ENDS_NOW: &str =
    "Reported. This scheduled run ends now: its agents stop and the person reviews the branches later.";

const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const DONE_NOTE: &str = "This is a scheduled run that nobody watches live. Work on your own branch and commit there; \
never merge or push. When the whole job is finished, call report with state \"done\": that ends the run and stops \
every agent of the team. The person reviews the branches later.";
/// For a team whose top agent merges and pushes by itself.
const FULL_NOTE: &str = "This is a scheduled run that nobody watches live. When the whole job is finished, call report \
with state \"done\": that ends the run and stops every agent of the team.";
const FULL_ENDS_NOW: &str = "Reported. This scheduled run ends now: its agents stop.";

/// Whether the top agent of these roles merges and pushes by itself.
fn on_its_own(roles: &[Value]) -> bool {
    roles.iter().any(|r| r["level"] == crate::permissions::FULL && !crate::util::is_set(&r["parent"]))
}

/// [`on_its_own`] for the team of a run, as it is saved.
fn runs_itself(teams: &Path, team: &str) -> bool {
    crate::newteam::team_folder(teams, team)
        .ok()
        .and_then(|f| crate::preset::load(&f, false).ok())
        .is_some_and(|tm| tm.roles.iter().any(crate::preset::decides))
}

/// The brain serves each call on its own thread, and the tick runs on another.
static LOCK: Mutex<()> = Mutex::new(());

/// A problem the form shows next to its field, as `field: message`.
#[derive(Debug, Clone, PartialEq)]
pub struct ScheduleError(pub String);

impl ScheduleError {
    fn new(field: &str, message: &str) -> ScheduleError {
        ScheduleError(format!("{field}: {message}"))
    }
}

impl From<ScheduleError> for BrainError {
    fn from(e: ScheduleError) -> BrainError {
        BrainError::new(e.0)
    }
}

/// Starts a saved team: `(project, task, roles, practices, name)` as `Starter::start`.
pub type StartTeam = dyn Fn(&str, &str, &[Value], &Value, Option<&str>) -> Result<Value, BrainError> + Send + Sync;

// --- the file ------------------------------------------------------------------------------------------------------

/// When the app last said it is open; the brain runs on while it is closed.
/// Wall-clock time: an `Instant` stops while the Mac sleeps, so a heartbeat from before sleep would still look fresh.
static APP_SEEN: Mutex<Option<std::time::SystemTime>> = Mutex::new(None);
/// The loop and `schedule.tick` both tick: one at a time, or one run starts twice.
static TICK: Mutex<()> = Mutex::new(());
/// The app says so every minute: missing two of those counts as closed.
const APP_OPEN: std::time::Duration = std::time::Duration::from_secs(150);

fn file() -> PathBuf {
    crate::quiet::path(&["schedules.json"])
}

/// The saved schedules.
pub fn load() -> Vec<Value> {
    match crate::quiet::read_json(&file(), json!([])) {
        Value::Array(items) => items.into_iter().filter(|s| s.is_object() && crate::util::is_set(&s["id"])).collect(),
        _ => vec![],
    }
}

/// The ones whose last run didn't start and that the person has not seen in Scheduled runs since.
pub fn unseen(items: Vec<Value>) -> Vec<Value> {
    items.into_iter().filter(|s| s["last"]["seen"] == false && !flag(s, "removed")).collect()
}

fn save_all(items: &[Value]) {
    // A write that fails leaves the old file whole; the next tick tries again.
    let _ = crate::quiet::write_json(&file(), &Value::Array(items.to_vec()));
}

/// Sets fields of one schedule.
fn put(s: &mut Value, fields: Value) {
    if let (Some(o), Value::Object(f)) = (s.as_object_mut(), fields) {
        o.extend(f);
    }
}

/// Changes one schedule under the lock, so an edit from the app and the tick never undo each other.
fn update(id: &str, fields: Value) -> Option<Value> {
    let _lock = lock(&LOCK);
    let mut items = load();
    let s = items.iter_mut().find(|x| x["id"] == id)?;
    put(s, fields);
    let s = s.clone();
    save_all(&items);
    Some(s)
}

use crate::quiet::stamp as iso;

/// Our own `iso` strings only: a hand-edited file with another form reads as no time.
fn parse(v: &Value) -> Option<Timestamp> {
    v.as_str()?.parse().ok()
}

fn flag(s: &Value, k: &str) -> bool {
    s[k].as_bool().unwrap_or(false)
}

// --- time ----------------------------------------------------------------------------------------------------------

fn every_n(every: &Value) -> i64 {
    every["n"].as_i64().unwrap_or(1)
}

/// The planned time at or before `t` (it may be before the schedule was made), and the one after it.
fn slot(every: &Value, created: Timestamp, t: Timestamp, tz: &TimeZone) -> (Timestamp, Timestamp) {
    let kind = text(every, "kind");
    if kind == "hours" || kind == "minutes" {
        let step = (if kind == "minutes" { 60 } else { 3600 } * 1_000_000_000 * every_n(every)) as i128;
        let (c, now) = (created.as_nanosecond(), t.as_nanosecond());
        let slot = c + (now - c).div_euclid(step) * step;
        let make = |n: i128| Timestamp::from_nanosecond(n).unwrap_or(t);
        return (make(slot), make(slot + step));
    }
    let (h, m) =
        text(every, "at").split_once(':').map_or((0, 0), |(h, m)| (h.parse().unwrap_or(0), m.parse().unwrap_or(0)));
    let days = if kind == "week" { 7 } else { 1 };
    // The wall-clock time on that day, with that day's own UTC offset (the system's DST rules).
    let at = |d: Date| tz.to_zoned_datetime(d.at(h, m, 0, 0)).map_or(t, |z| z.timestamp());
    let back = |d: Date, n: i64| d.checked_sub(Span::new().days(n)).unwrap_or(d);
    let mut day = t.to_zoned_datetime(tz.clone()).date();
    if kind == "week" {
        let want = every["day"].as_i64().unwrap_or(0);
        day = back(day, (i64::from(day.weekday().to_monday_zero_offset()) - want).rem_euclid(7));
    }
    if at(day) > t {
        day = back(day, days);
    }
    (at(day), at(back(day, -days)))
}

/// The last planned time at or before now, or None before the first one after the schedule was made.
fn latest(every: &Value, created: Timestamp, now: Timestamp, tz: &TimeZone) -> Option<Timestamp> {
    Some(slot(every, created, now, tz).0).filter(|s| *s > created)
}

fn when_words(every: &Value) -> String {
    let at = text(every, "at");
    match text(every, "kind") {
        "day" => format!("Every day at {at}"),
        "week" => format!("{}s at {at}", DAYS[every["day"].as_u64().unwrap_or(0) as usize % 7]),
        k => {
            let (n, unit) = (every_n(every), if k == "hours" { "hour" } else { "minute" });
            if n == 1 { format!("Every {unit}") } else { format!("Every {n} {unit}s") }
        }
    }
}

/// "today", "yesterday", "Monday" within six days, else "5 Dec".
fn day_only(t: Timestamp, now: Timestamp, tz: &TimeZone) -> String {
    let (t, now) = (t.to_zoned_datetime(tz.clone()), now.to_zoned_datetime(tz.clone()));
    match (t.date() - now.date()).get_days() {
        0 => "today".to_string(),
        1 => "tomorrow".to_string(),
        -1 => "yesterday".to_string(),
        -6..=-2 | 2..=6 => DAYS[t.weekday().to_monday_zero_offset() as usize].to_string(),
        _ => format!("{} {}", t.day(), MONTHS[t.month() as usize - 1]),
    }
}

fn day_words(t: Timestamp, now: Timestamp, tz: &TimeZone) -> String {
    let at = t.to_zoned_datetime(tz.clone());
    format!("{} at {:02}:{:02}", day_only(t, now, tz), at.hour(), at.minute())
}

fn parse_every(raw: &Value) -> Result<Value, ScheduleError> {
    let bad = |m: &str| ScheduleError::new("every", m);
    let kind = raw["kind"]
        .as_str()
        .filter(|k| ["day", "week", "hours", "minutes"].contains(k))
        .ok_or_else(|| bad("Choose when it runs."))?;
    if kind == "day" || kind == "week" {
        let at = raw["at"].as_str().filter(|a| Regex::new(r"^([01]\d|2[0-3]):[0-5]\d$").is_ok_and(|r| r.is_match(a)));
        let mut out = json!({"kind": kind, "at": at.ok_or_else(|| bad("Give a time such as 02:00."))?});
        if kind == "week" {
            out["day"] = raw["day"]
                .as_i64()
                .filter(|d| (0..7).contains(d))
                .ok_or_else(|| bad("Choose a day of the week."))?
                .into();
        }
        return Ok(out);
    }
    let (low, high) = if kind == "hours" { (1, 24 * 7) } else { (5, 24 * 60) };
    match raw["n"].as_i64().filter(|n| (low..=high).contains(n)) {
        Some(n) => Ok(json!({"kind": kind, "n": n})),
        None => Err(bad(&format!("Choose between {low} and {high} {kind}."))),
    }
}

/// A path with `~` expanded, made absolute, `.` and `..` folded away.
fn abspath(path: &str) -> String {
    let home = crate::rules::home();
    let joined = match path.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => format!("{home}{rest}"),
        _ if path.starts_with('/') => path.to_string(),
        _ => format!("{}/{path}", std::env::current_dir().unwrap_or_default().display()),
    };
    let mut parts: Vec<&str> = vec![];
    for p in joined.split('/') {
        match p {
            "" | "." => {}
            ".." => drop(parts.pop()),
            p => parts.push(p),
        }
    }
    format!("/{}", parts.join("/"))
}

fn base(path: &str) -> String {
    Path::new(path).file_name().map_or(String::new(), |f| f.to_string_lossy().into_owned())
}

// --- the teams a schedule starts -----------------------------------------------------------------------------------

fn folder(teams: &Path, id: &str) -> Result<PathBuf, ScheduleError> {
    match id.strip_prefix("saved:") {
        _ if crate::newteam::BUILTIN.contains(&id) => Ok(crate::newteam::PRESETS_DIR.join(id)),
        Some(d) if crate::newteam::valid_team_name(d) => Ok(teams.join(d)),
        _ => Err(ScheduleError::new("preset", "Choose a team.")),
    }
}

/// The agents and models a team runs unattended, as the app shows them: "Claude Code, Sonnet and Opus".
fn who(roles: &[crate::preset::Role]) -> String {
    let name = |table: &[(&str, &str)], k: &str| {
        table.iter().find(|(i, _)| *i == k).map_or(k.to_string(), |(_, n)| n.to_string())
    };
    let unique = |xs: Vec<String>| {
        xs.iter().enumerate().filter(|(i, x)| !xs[..*i].contains(x)).map(|(_, x)| x.clone()).collect::<Vec<_>>()
    };
    let join = |xs: Vec<String>| match xs.split_last() {
        Some((last, init)) if !init.is_empty() => format!("{} and {last}", init.join(", ")),
        Some((last, _)) => last.clone(),
        None => String::new(),
    };
    let agents = unique(roles.iter().map(|r| name(crate::launch::NAMES, &r.agent)).collect());
    let models = unique(
        roles
            .iter()
            .map(|r| r.model.as_deref().map_or("its default model".into(), |m| name(crate::newteam::CLAUDE_MODELS, m)))
            .collect(),
    );
    format!("{}, {}", join(agents), join(models))
}

/// A schedule's own one-agent team (21 Dec): `{role, agent, model, level, daily_limit, container?}`, checked as New team would.
fn check_inline(i: &Value) -> Result<(), ScheduleError> {
    let role = text(i, "role");
    let named = !role.is_empty()
        && role.len() <= 40
        && role.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    let agent = crate::launch::CLIS.iter().any(|(k, _)| *k == text(i, "agent"));
    let level = crate::permissions::levels().iter().any(|l| l == text(i, "level"));
    let model = i["model"].is_null() || i["model"].is_string();
    let limit = i["daily_limit"].is_null() || i["daily_limit"].as_f64().is_some_and(|n| n > 0.0);
    if named && agent && level && model && limit {
        Ok(())
    } else {
        Err(ScheduleError::new("preset", "Choose the agent, its permissions and its daily limit again."))
    }
}

/// The row's words for a one-agent team: "One agent", "Claude Code, default model".
fn inline_described(i: &Value) -> Value {
    let model = i["model"].as_str().map_or("default model".into(), |m| {
        crate::newteam::CLAUDE_MODELS.iter().find(|(k, _)| *k == m).map_or(m.to_string(), |(_, n)| n.to_string())
    });
    json!({"preset_label": "One agent", "who": format!("{}, {model}", crate::launch::name_of(text(i, "agent")))})
}

/// What the row says about its team, kept on the schedule so polling the rows reads no team folders.
fn described(teams: &Path, id: &str) -> Value {
    let Some((folder, tm)) = folder(teams, id).ok().and_then(|f| crate::preset::load(&f, false).ok().map(|tm| (f, tm)))
    else {
        return json!({"preset_label": id.strip_prefix("saved:").unwrap_or(id), "who": ""});
    };
    let label = match id.strip_prefix("saved:") {
        Some(d) => format!("{d} (saved)"),
        None => crate::newteam::as_preset(&folder, id, None)
            .ok()
            .and_then(|p| p["label"].as_str().map(String::from))
            .unwrap_or_default(),
    };
    json!({"preset_label": label, "who": who(&tm.roles)})
}

/// The teams a schedule can start: the built-in ones, then every saved team that isn't a schedule's own.
fn options(teams: &Path) -> Vec<Value> {
    let own: BTreeSet<String> = load().iter().map(|s| text(s, "team").to_string()).collect();
    let mut saved: Vec<String> = std::fs::read_dir(teams)
        .map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    saved.retain(|d| {
        crate::newteam::valid_team_name(d) && teams.join(d).join("team.toml").is_file() && !own.contains(d)
    });
    saved.sort();
    let ids = crate::newteam::BUILTIN.iter().map(|i| i.to_string()).chain(saved.iter().map(|d| format!("saved:{d}")));
    // a half-written or hand-edited folder is not offered
    ids.filter_map(|id| {
        let d = described(teams, &id);
        let loaded = crate::preset::load(&folder(teams, &id).ok()?, false).ok()?;
        Some(json!({"id": id, "label": d["preset_label"], "who": who(&loaded.roles)}))
    })
    .collect()
}

// --- the scheduler -------------------------------------------------------------------------------------------------

/// Scheduled runs.
pub struct Scheduler {
    rt: Runtime,
    teams: PathBuf,
    start: Box<StartTeam>,
    starting: Box<dyn Fn() -> Vec<Value> + Send + Sync>,
    announce: Option<Box<Notify>>,
}

impl Scheduler {
    pub fn new(
        rt: Runtime,
        start: Box<StartTeam>,
        starting: Box<dyn Fn() -> Vec<Value> + Send + Sync>,
        announce: Option<Box<Notify>>,
    ) -> Scheduler {
        Scheduler { rt, teams: crate::newteam::teams_dir(), start, starting, announce }
    }

    /// Whether a run of this team is going; None when the core didn't answer and no start is in progress.
    fn going(&self, name: &str) -> Option<bool> {
        if (self.starting)().iter().any(|r| r["team"] == name && !flag(r, "done")) {
            return Some(true);
        }
        let rows = crate::team::status(&self.rt, Some(name)).ok()?;
        Some(rows.iter().any(|r| r["state"] == "live"))
    }

    /// One Activity row.
    fn log(&self, s: &Value, action: &str, title: &str, reason: &str, ok: bool, alert: bool) {
        let extra = json!({"title": title}).as_object().cloned().unwrap_or_default();
        // A row that didn't work shows its detail ("It didn't work: ..."), so the why goes there too.
        let detail = if ok { "" } else { reason };
        crate::live::record(Record {
            action,
            agent: text(s, "name"),
            reason,
            failed: !ok,
            detail,
            team: s["team"].as_str(),
            by: "auto",
            now: Some(Timestamp::now()),
            extra,
            ..Record::default()
        });
        if let (true, Some(announce)) = (alert, &self.announce) {
            announce(title, reason);
        }
    }

    fn notify_finished(&self) -> bool {
        flag(&crate::settings::load(None)["notify"], "finished")
    }

    /// Why the background start of this team failed, or None: New team's start records an error, or agents that
    /// never got going.
    fn start_failure(&self, name: &str) -> Option<String> {
        let records = (self.starting)();
        let rec = records.iter().rev().find(|r| r["team"] == name && flag(r, "done"))?;
        if let Some(e) = rec["error"].as_str().filter(|e| !e.is_empty()) {
            return Some(e.to_string());
        }
        let roles = rec["roles"].as_array().cloned().unwrap_or_default();
        let bad: Vec<String> = roles
            .iter()
            .filter(|r| matches!(r["state"].as_str(), Some("failed" | "exited" | "not-reporting" | "needs-you")))
            .map(|r| match r["detail"].as_str().map(str::trim).filter(|d| !d.is_empty()) {
                Some(d) => format!("{} {}: {d}", text(r, "role"), text(r, "state")),
                None => format!("{} {}", text(r, "role"), text(r, "state")),
            })
            .collect();
        (!bad.is_empty() && bad.len() == roles.len()).then(|| bad.join("; ").chars().take(300).collect())
    }

    /// The app's heartbeat (`schedule.tick`, each minute while it is open): then a due run starts.
    pub fn app_tick(&self) -> Value {
        *lock(&APP_SEEN) = Some(std::time::SystemTime::now());
        self.tick();
        json!({"ok": true})
    }

    pub fn tick(&self) {
        let _one = lock(&TICK);
        let (now, tz) = (Timestamp::now(), TimeZone::system());
        // Runs start only while Assieme is open; a slot missed meanwhile starts once when it opens or the Mac wakes.
        let seen = *lock(&APP_SEEN);
        let open = seen.and_then(|t| t.elapsed().ok()).is_some_and(|d| d < APP_OPEN);
        for s in load() {
            let (id, team) = (text(&s, "id"), text(&s, "team"));
            // A core that doesn't answer: no run is ended or removed this tick, tried again next tick.
            let known = self.going(team);
            let mut going = known.unwrap_or_else(|| flag(&s, "running"));
            if flag(&s, "running") && flag(&s, "done") {
                going = !self.finish(&s, "finished"); // a core that doesn't answer leaves the run going: tried again next tick
            } else if flag(&s, "running") && known == Some(false) {
                match self.start_failure(team) {
                    Some(why) => self.failed(&s, s["last"]["at"].as_str().map(String::from), &why),
                    None => {
                        // its agents ended some other way
                        update(
                            id,
                            json!({"running": false, "done": false, "skipped": null, "last": {"at": s["last"]["at"], "result": "ended"}}),
                        );
                        let reason = "Its agents ended before its top agent said the work was done. What it committed waits in Review.";
                        self.log(
                            &s,
                            "schedule_ended",
                            &format!("{} stopped early", text(&s, "name")),
                            reason,
                            true,
                            self.notify_finished(),
                        );
                    }
                }
            }
            if flag(&s, "removed") {
                if known.is_some() && !going {
                    let _lock = lock(&LOCK);
                    save_all(&load().into_iter().filter(|x| x["id"] != s["id"]).collect::<Vec<_>>());
                }
                continue;
            }
            if !open {
                continue; // not marked handled: it starts once the app is open again
            }
            let Some(created) = parse(&s["created"]) else { continue };
            let Some(slot) = latest(&s["every"], created, now, &tz)
                .filter(|sl| !flag(&s, "paused") && *sl > parse(&s["handled"]).unwrap_or(created))
            else {
                continue;
            };
            update(id, json!({"handled": iso(slot)}));
            let (at, name) = (slot.to_zoned_datetime(tz.clone()).strftime("%H:%M").to_string(), text(&s, "name"));
            if going {
                update(id, json!({"skipped": iso(slot)}));
                let reason = "The last run is still going. Open its team to see what it is waiting for.";
                self.log(&s, "schedule_skip", &format!("Skipped {name} at {at}"), reason, true, false);
            } else {
                self.run(&s, now);
            }
        }
    }

    fn failed(&self, s: &Value, at: Option<String>, why: &str) {
        update(
            text(s, "id"),
            json!({"running": false, "done": false, "skipped": null, "last": {"at": at, "result": "failed", "detail": why, "seen": false}}),
        );
        let reason = format!(
            "{}. It tries again at its next time; fix this in Settings, Scheduled runs.",
            why.trim_end_matches('.')
        );
        // no announcement: the menu bar tells it, also while the app is open
        self.log(s, "schedule_failed", &format!("{} didn’t start", text(s, "name")), &reason, false, false);
    }

    /// The preset's roles, each named after the schedule's team: a role named plain `builder` would share the worktree of
    /// the person's own team's builder in the same project (worktrees are per role name).
    fn roles(&self, preset: &str, team: &str, inline: &Value) -> Result<(Vec<Value>, Value), ScheduleError> {
        if inline.is_object() {
            let role = text(inline, "role");
            let kind = if crate::newteam::kind_known(role) { role } else { "builder" };
            let mut d = json!({"name": format!("{team}-{role}"), "agent": inline["agent"], "job": role, "parent": null,
                               "checkout": if kind == "reviewer" { "read-only" } else { "branch" },
                               "brief": crate::newteam::kind_brief(kind), "kind": kind, "level": inline["level"]});
            if inline["model"].is_string() {
                d["model"] = inline["model"].clone();
            }
            if inline["container"] == true {
                d["container"] = true.into();
            }
            crate::newteam::default_lines(&mut d);
            return Ok((vec![d], crate::settings::load(None)["practices"].clone()));
        }
        let folder = folder(&self.teams, preset)?;
        let tm = crate::preset::load(&folder, false)
            .map_err(|e| ScheduleError::new("preset", &format!("This team can no longer be loaded: {}", e.0)))?;
        let roles = tm.roles.iter().map(|r| {
            let mut d = crate::newteam::role_dict(r);
            d["name"] = format!("{team}-{}", r.name).into();
            d["parent"] = r.parent.as_ref().map_or(Value::Null, |p| format!("{team}-{p}").into());
            // a brought-over agent's own folder and conversation stay the person's: each run works in Assieme's copies
            for k in ["worktree", "branch", "resume"] {
                d.as_object_mut().expect("role_dict makes an object").remove(k);
            }
            if !preset.starts_with("saved:") {
                crate::newteam::default_lines(&mut d);
            }
            d
        });
        let practices = if preset.starts_with("saved:") {
            Value::Object(tm.practices)
        } else {
            crate::settings::load(None)["practices"].clone()
        };
        Ok((roles.collect(), practices))
    }

    fn run(&self, s: &Value, now: Timestamp) {
        let (id, team, preset) = (text(s, "id"), text(s, "team"), text(s, "preset"));
        let started = self
            .roles(preset, team, &s["inline"])
            .map_err(|e| e.0.split_once(": ").map_or(e.0.clone(), |(_, m)| m.into()))
            .and_then(|(roles, practices)| {
                let note = if on_its_own(&roles) { FULL_NOTE } else { DONE_NOTE };
                let task = format!("{}\n\n{note}", text(s, "task").trim());
                (self.start)(text(s, "project"), &task, &roles, &practices, Some(team))
                    .map_err(|e| e.message)
                    .map(|_| roles)
            });
        let roles = match started {
            Ok(roles) => roles,
            Err(why) => return self.failed(s, Some(iso(now)), &why),
        };
        crate::tasks::fresh(team, text(s, "task"));
        crate::findings::fresh(team);
        let review =
            roles.iter().find(|r| r["checkout"].as_str().unwrap_or("branch") == "branch").map(|r| r["name"].clone());
        update(
            id,
            json!({"running": true, "done": false, "skipped": null, "review_role": review, "last": {"at": iso(now), "result": "started"}}),
        );
        // the daily limits the schedule shows apply to every run; "No limit" is null
        if s["inline"].is_object() {
            let limit = json!({crate::budget::TEAM: s["inline"]["daily_limit"]});
            let _ = crate::budget::set_limits(team, &limit, "pause", &self.rt, &BTreeMap::new(), 0, None, None);
        } else {
            if let Some(saved) = preset.strip_prefix("saved:") {
                let _ = crate::budget::copy_limits(saved, team, &self.rt);
            }
            update(id, described(&self.teams, preset));
        }
        let work = if on_its_own(&roles) {
            "its lead merges what passes the full tests"
        } else {
            "their work waits in Review"
        };
        let reason = format!("{}. Its agents stop when they say they are done; {work}.", when_words(&s["every"]));
        self.log(s, "schedule_start", &format!("Started {}", text(s, "name")), &reason, true, false);
    }

    fn finish(&self, s: &Value, result: &str) -> bool {
        let (team, name) = (text(s, "team"), text(s, "name"));
        let Ok(n) = crate::team::stop(&self.rt, team) else { return false }; // tried again at the next tick
        update(
            text(s, "id"),
            json!({"running": false, "done": false, "skipped": null, "last": {"at": s["last"]["at"], "result": result}}),
        );
        if result == "finished" {
            let agents = if n == 1 { "its agent was".to_string() } else { format!("its {n} agents were") };
            let work = if runs_itself(&self.teams, team) {
                "What it merged is in Activity; work it did not merge waits in Review."
            } else {
                "Its work waits in Review; nothing was merged."
            };
            let reason = format!("Its top agent said the work is done, so {agents} stopped. {work}");
            self.log(s, "schedule_done", &format!("{name} finished"), &reason, true, self.notify_finished());
        } else {
            self.log(
                s,
                "schedule_stop",
                &format!("Stopped the run of {name}"),
                "You stopped the run. What it committed waits in Review.",
                true,
                false,
            );
        }
        true
    }

    /// An agent reported done. Some when that ends a scheduled run: only the team's top agent can.
    pub fn done(&self, team: &str, role: &str) -> Option<String> {
        let roster = crate::newteam::roster(team, Some(&self.teams));
        if roster.get(role)?.get("parent").is_some_and(crate::util::is_set) {
            return None;
        }
        let _lock = lock(&LOCK);
        let mut items = load();
        let mine: Vec<&mut Value> = items.iter_mut().filter(|s| s["team"] == team && flag(s, "running")).collect();
        let hit = !mine.is_empty();
        mine.into_iter().for_each(|s| put(s, json!({"done": true})));
        hit.then(|| {
            save_all(&items);
            if runs_itself(&self.teams, team) { FULL_ENDS_NOW } else { ENDS_NOW }.to_string()
        })
    }

    // --- what the app asks -----------------------------------------------------------------------------------------

    /// `inline`: a one-agent team of the schedule's own instead of `preset` (which is then left empty).
    #[allow(clippy::too_many_arguments)]
    pub fn save(
        &self,
        name: &str,
        project: &str,
        preset: &str,
        task: &str,
        every: &Value,
        id: Option<&str>,
        inline: &Value,
    ) -> Result<Value, ScheduleError> {
        let inline = if inline.is_object() { inline.clone() } else { Value::Null };
        let preset = if inline.is_object() { "" } else { preset };
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        if name.is_empty() {
            return Err(ScheduleError::new("name", "Give it a name."));
        }
        if task.trim().is_empty() {
            return Err(ScheduleError::new("task", "Say what the team should do."));
        }
        let every = parse_every(every)?;
        let project = abspath(project);
        let check = crate::newteam::project_check(&project);
        if !flag(&check, "ok") {
            return Err(ScheduleError::new("project", text(&check, "reason")));
        }
        if inline.is_object() {
            check_inline(&inline)?;
        } else {
            folder(&self.teams, preset)?;
        }
        let (team, old) = {
            let _lock = lock(&LOCK);
            let mut items = load();
            let old = id.and_then(|id| items.iter().position(|x| x["id"] == id));
            if id.is_some() && old.is_none() {
                return Err(ScheduleError::new("name", "This schedule was removed."));
            }
            let team = match old {
                Some(i) => text(&items[i], "team").to_string(),
                None => {
                    let mut taken: BTreeSet<String> = std::fs::read_dir(&self.teams)
                        .map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
                        .unwrap_or_default();
                    taken.extend(items.iter().map(|x| text(x, "team").to_string()));
                    crate::newteam::team_name(&name, &taken)
                }
            };
            self.roles(preset, &team, &inline)?; // refuses a saved team that no longer loads
            let mut fields = json!({"name": name.chars().take(60).collect::<String>(), "project": project, "preset": preset,
                                    "task": task.trim(), "every": every, "inline": inline});
            put(
                &mut fields,
                if inline.is_object() { inline_described(&inline) } else { described(&self.teams, preset) },
            );
            match old {
                Some(i) => {
                    if items[i]["every"] != every {
                        // counted afresh, so a new time doesn't fire at once for a past one
                        put(&mut fields, json!({"created": iso(Timestamp::now()), "handled": iso(Timestamp::now())}));
                    }
                    put(&mut items[i], fields);
                }
                None => {
                    let mut item = json!({"id": uuid::Uuid::new_v4().simple().to_string()[..12], "team": team, "created": iso(Timestamp::now()),
                                          "handled": null, "paused": false, "running": false, "done": false, "last": null});
                    put(&mut item, fields);
                    items.push(item);
                }
            }
            save_all(&items);
            (team, old.is_some())
        };
        let extra = json!({"title": format!("{} the schedule {name}", if old { "Changed" } else { "Added" })})
            .as_object()
            .cloned()
            .unwrap_or_default();
        let reason = format!("{}, in {}.", when_words(&every), base(&project));
        crate::live::record(Record {
            action: "schedule_set",
            agent: &name,
            reason: &reason,
            team: Some(&team),
            extra,
            ..Record::default()
        });
        Ok(Value::Array(self.rows()))
    }

    /// Records a change of one schedule that the person made.
    fn said(&self, s: Option<Value>, action: &str, title: &str, reason: &str) {
        let Some(s) = s else { return };
        let extra = json!({"title": format!("{title} {}", text(&s, "name"))}).as_object().cloned().unwrap_or_default();
        crate::live::record(Record {
            action,
            agent: text(&s, "name"),
            reason,
            team: s["team"].as_str(),
            extra,
            ..Record::default()
        });
    }

    pub fn pause(&self, id: &str, paused: bool) -> Result<Value, ScheduleError> {
        // resuming never runs the times it was paused through
        let s = update(
            id,
            if paused { json!({"paused": true}) } else { json!({"paused": false, "handled": iso(Timestamp::now())}) },
        );
        let (title, reason) = if paused {
            ("Paused the schedule", "It won’t start until you resume it.")
        } else {
            ("Resumed the schedule", "It runs again at its next time.")
        };
        self.said(s, "schedule_pause", title, reason);
        Ok(Value::Array(self.rows()))
    }

    /// Stop button: ends the run going now. The schedule carries on at its next time.
    pub fn stop(&self, id: &str) -> Result<Value, ScheduleError> {
        let s = load().into_iter().find(|x| x["id"] == id && flag(x, "running"));
        let s = s.ok_or_else(|| ScheduleError::new("run", "This run has already ended."))?;
        if !self.finish(&s, "stopped") {
            return Err(ScheduleError::new("run", "Couldn't reach its agents. Try again in a moment."));
        }
        Ok(Value::Array(self.rows()))
    }

    /// Try again now, after a run that couldn't start.
    pub fn run_now(&self, id: &str) -> Result<Value, ScheduleError> {
        let s = load().into_iter().find(|x| x["id"] == id && !flag(x, "removed"));
        let s = s.ok_or_else(|| ScheduleError::new("run", "This schedule was removed."))?;
        let Some(going) = self.going(text(&s, "team")) else {
            return Err(ScheduleError::new(
                "run",
                "Assieme's runtime didn't answer, so it can't tell whether this schedule is running. Try again in a moment.",
            ));
        };
        if going {
            return Err(ScheduleError::new("run", "It is running now."));
        }
        self.run(&s, Timestamp::now());
        Ok(Value::Array(self.rows()))
    }

    /// Its saved team and branches stay, so its work stays in Review. A run going now carries on to its end.
    pub fn remove(&self, id: &str) -> Result<Value, ScheduleError> {
        self.said(
            update(id, json!({"removed": true})),
            "schedule_remove",
            "Removed the schedule",
            "Its branches stay in Review.",
        );
        Ok(Value::Array(self.rows()))
    }

    /// Teams of schedules that have run: the app keeps them in its team picker, so a run's Activity and board stay
    /// reachable after its agents stop.
    pub fn run_teams(&self) -> Vec<String> {
        let live = load().into_iter().filter(|s| !flag(s, "removed"));
        live.map(|s| text(&s, "team").to_string())
            .filter(|t| crate::newteam::team_folder(&self.teams, t).is_ok_and(|f| f.is_dir()))
            .collect()
    }

    /// Schedules whose last run didn't start, which the person has not seen yet: `{id, name}`, newest first.
    pub fn failed_unseen() -> Vec<Value> {
        let mut out = unseen(load());
        out.sort_by_key(|s| std::cmp::Reverse(parse(&s["last"]["at"])));
        out.iter().map(|s| json!({"id": s["id"], "name": s["name"]})).collect()
    }

    /// The person opened Scheduled runs, which says why each run didn't start.
    pub fn seen(&self) -> Value {
        let _lock = lock(&LOCK);
        let mut items = load();
        let mut news = false;
        for s in items.iter_mut().filter(|s| s["last"]["seen"] == false) {
            s["last"]["seen"] = json!(true);
            news = true;
        }
        if news {
            save_all(&items);
        }
        json!({"ok": true})
    }

    pub fn rows(&self) -> Vec<Value> {
        let (now, tz) = (Timestamp::now(), TimeZone::system());
        let hhmm = |t: Timestamp| t.to_zoned_datetime(tz.clone()).strftime("%H:%M").to_string();
        let mut out = vec![];
        for s in load().iter().filter(|s| !flag(s, "removed")) {
            let Some(created) = parse(&s["created"]) else { continue };
            let (last, running, paused) = (&s["last"], flag(s, "running"), flag(s, "paused"));
            let at = parse(&last["at"]);
            let nxt = slot(&s["every"], created, parse(&s["handled"]).unwrap_or(created).max(now), &tz).1;
            let result = if running { json!("running") } else { last["result"].clone() };
            let mut note = Value::Null;
            let limit = running && crate::budget::at_limit(text(s, "team"));
            let line = if running {
                if let Some(sk) = parse(&s["skipped"]) {
                    let sk = day_words(sk, now, &tz);
                    note = format!("The run {sk} was skipped because the last run was still going.").into();
                }
                if limit {
                    "Reached its limit today. It goes on after midnight.".to_string()
                } else {
                    format!("Running since {}", at.map_or("just now".into(), hhmm))
                }
            } else if paused {
                "Paused".to_string()
            } else {
                let said = at.zip(result.as_str()).and_then(|(a, r)| {
                    let day = day_only(a, now, &tz);
                    Some(match r {
                        "finished" => format!("Finished {day}. Its work waits in Review."),
                        "ended" => format!("Ended early {day}. What it committed waits in Review."),
                        "stopped" => format!("Stopped by you {day}. What it committed waits in Review."),
                        "failed" => format!("Didn’t start {day}: {}.", text(last, "detail").trim_end_matches('.')),
                        _ => return None,
                    })
                });
                said.unwrap_or_else(|| format!("Next run {}.", day_words(nxt, now, &tz)))
            };
            let (project, preset) = (text(s, "project"), text(s, "preset"));
            let label = Some(text(s, "preset_label"))
                .filter(|l| !l.is_empty())
                .unwrap_or(preset.strip_prefix("saved:").unwrap_or(preset));
            out.push(json!({
                "id": s["id"], "name": s["name"], "team": s["team"], "project": project, "project_name": base(project), "preset": preset,
                "preset_label": label, "who": text(s, "who"), "task": s["task"], "every": s["every"], "when": when_words(&s["every"]),
                "paused": paused, "state": if running { "running" } else if paused { "paused" } else { "waiting" },
                "result": result, "line": line, "limit": limit, "note": note, "next": iso(nxt), "review_role": s["review_role"],
                "inline": s["inline"],
            }));
        }
        out
    }

    pub fn handlers(this: Arc<Scheduler>) -> Handlers {
        let table: [(&'static str, Method<Scheduler>); 8] = [
            ("schedule.tick", |s, _| Ok(s.app_tick())),
            ("schedule.list", |s, p| {
                let mut out = json!({"schedules": s.rows()});
                if crate::util::is_set(&p["teams"]) {
                    out["teams"] = Value::Array(options(&s.teams));
                }
                Ok(out)
            }),
            ("schedule.save", |s, p| {
                let t =
                    |k: &str| p[k].as_str().map(String::from).ok_or_else(|| BrainError::new(format!("Missing {k}.")));
                // a one-agent team of its own needs no preset
                let preset = p["preset"].as_str().unwrap_or("").to_string();
                let inline = &p["inline"];
                if !inline.is_object() && preset.is_empty() {
                    t("preset")?;
                }
                Ok(s.save(&t("name")?, &t("project")?, &preset, &t("task")?, &p["every"], p["id"].as_str(), inline)?)
            }),
            // `paused` defaults to true.
            ("schedule.pause", |s, p| {
                Ok(s.pause(p["id"].as_str().unwrap_or(""), p.get("paused").is_none_or(crate::util::is_set))?)
            }),
            ("schedule.remove", |s, p| Ok(s.remove(p["id"].as_str().unwrap_or(""))?)),
            ("schedule.seen", |s, _| Ok(s.seen())),
            ("schedule.stop", |s, p| Ok(s.stop(p["id"].as_str().unwrap_or(""))?)),
            ("schedule.run_now", |s, p| Ok(s.run_now(p["id"].as_str().unwrap_or(""))?)),
        ];
        crate::server::on_all(&this, table)
    }
}

#[cfg(test)]
mod tests;
