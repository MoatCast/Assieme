//! The menu bar panel and Mac notifications: what the icon counts, what its panel shows, what should pop up.
//!
//! Nothing is detected here. Teams and buttons come from `Brain` (the same cards as the Team tab), finished work
//! from `Review::waiting`, stalls from `status`. The app only draws what this returns.
use crate::attention::{self, Choice, Policy};
use crate::ladder::shadow::{Tail, tails};
use crate::panes::NEEDS_YOU;
use crate::prelude::*;
use crate::server::on;
use crate::teammap::{KIND_NAMES, needs_you, stopped_at};
use crate::util::{lock, text};
use crate::{live, panes, quiet, settings, status};
use regex::Regex;
use serde_json::json;
use std::fmt::Write as _;

const PAUSE_S: i64 = 3600;
const ANSWER_WAIT_S: i64 = 30; // a plain-word question waits this long for its suggested answers, so they're on the notification
const TESTS_WAIT_S: f64 = 120.0; // finished work waits this long for its tests, so the notification can say how they went
const FORGET_S: i64 = 600; // a key is forgotten this long after it stops being true: a flicker doesn't notify twice
const STAMP_S: i64 = 60; // how old a key still true may be on disk
const APP_GONE_S: f64 = 60.0; // without a poll for this long the brain's plain notifications take over again
const MAX_BODY: usize = 200;
const MAX_LABEL: usize = 40; // a menu item, not a paragraph: Claude Code's menu choices can be long
const YOURS: [&str; 4] = ["merge", "discard", "stop_agent", "stop_team"]; // you ended this agent: no need to tell you

type Teams = Vec<(String, Value, BTreeMap<String, Agent>)>;
type Events = Vec<(String, Value)>;

fn short(text: &str, limit: usize) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match text.chars().count() > limit {
        true => format!("{}…", text.chars().take(limit - 1).collect::<String>().trim_end()),
        false => text,
    }
}

fn says(state: &str) -> &'static str {
    match state {
        panes::STUCK => "seems stuck",
        panes::WAITING => "has work waiting",
        _ => "",
    }
}

/// The attention rule beside `events`: in shadow it logs what it would do and today's rule decides (`choose` gives
/// None); live, and not switched back to today's rule, it decides.
struct Ladder<'a> {
    dir: PathBuf,
    policy: Policy,
    stage: crate::ladder::nudge::Stage,
    live: bool,
    teams: &'a Teams,
    /// transcript -> the stuck model's last p, read once per poll when a stuck item needs it
    stuck: Option<BTreeMap<String, f64>>,
}

impl<'a> Ladder<'a> {
    fn new(dir: &Path, teams: &'a Teams, st: &Value) -> Ladder<'a> {
        use crate::ladder::nudge::{Stage, load_stages, stage_of};
        let stage = stage_of(&load_stages(dir), "attention", None);
        let policy = Policy::load(&dir.join("attention.json"), &crate::ladder::repos::salt(dir));
        let live = stage == Stage::Live && settings::ladder_on(st, "attention");
        Ladder { dir: dir.to_path_buf(), policy, stage, live, teams, stuck: None }
    }

    fn pane(&self, team: &str, role: &str) -> Option<(&'a Value, Option<&'a Agent>)> {
        let (_, built, matched) = self.teams.iter().find(|t| t.0 == team)?;
        let p = panes_of(built).find(|p| p["role"] == role)?;
        Some((p, matched.get(text(p, "address"))))
    }

    /// The stuck model's p for a transcript, from the newest 64 KiB of its log, decided in the last 30 minutes.
    fn stuck_p(&mut self, agent: &Agent, now: Timestamp) -> Option<f64> {
        let file = crate::ladder::stuck::log_beside(Some(&self.dir.join("shadow.jsonl")));
        let ps = self.stuck.get_or_insert_with(|| {
            let mut out = BTreeMap::new();
            for line in tail(&file, 64 * 1024).lines() {
                let Ok(r) = serde_json::from_str::<Value>(line) else { continue };
                let fresh = r["at"]
                    .as_str()
                    .and_then(|t| t.parse::<Timestamp>().ok())
                    .is_some_and(|t| (now - t).as_secs() < 1800);
                if let (true, Some(agent), Some(p)) = (fresh, r["agent"].as_str(), r["evidence"]["p"].as_f64()) {
                    out.insert(agent.to_string(), p);
                }
            }
            out
        });
        ps.get(agent.path.to_string_lossy().as_ref()).copied()
    }

    fn choose(&mut self, key: &str, e: &Value, now: Timestamp) -> Option<Choice> {
        let kind = attention::kind_of(key);
        let (team, role) = (text(e, "team"), text(e, "role"));
        let found = self.pane(team, role);
        let (pane, agent) = (found.map(|f| f.0), found.and_then(|f| f.1));
        let never = attention::never_suppressed(kind, pane);
        let p = match (kind, agent) {
            ("stuck", Some(a)) => self.stuck_p(a, now),
            _ => None,
        };
        let score = attention::score(kind, attention::sureness(kind, p));
        let at_break = pane.is_none_or(|p| p["state"] == panes::IDLE || p["pending_call"] != true);
        let who = if role.is_empty() { key.to_string() } else { format!("{team}/{role}") };
        let held = self.policy.held(key);
        let choice = self.policy.decide(key, &who, score, never, at_break, now);
        if !(held && choice == Choice::Hold) {
            let row = attention::row(&self.policy, key, &who, kind, score, choice, true, self.stage, now);
            crate::ladder::shadow::append(&attention::log_path(&self.dir), &row);
        }
        self.live.then_some(choice)
    }

    fn save(&self) {
        self.policy.save();
    }
}

/// What Assieme does by itself about an agent without progress, for the two notifications about that.
struct Nudging {
    auto: bool,
    now: Timestamp,
    log: std::cell::OnceCell<Vec<Value>>,
}

impl Nudging {
    fn new(st: &Value, now: Timestamp) -> Nudging {
        Nudging { auto: st["fixes"]["nudge"] == "auto", now, log: Default::default() }
    }

    /// Whether Assieme still takes care of it: its nudge is still to come or being checked. Not for an agent it can't
    /// message, a fix the person decides on, or a nudge already judged: there is one per problem. `began`: when the
    /// progress stopped.
    fn on_it(&self, team: &str, built: &Value, p: &Value, began: Timestamp) -> bool {
        if !self.auto || built["found"] == true || p["reachable"] == false {
            return false;
        }
        let log = self.log.get_or_init(|| live::recent_actions(None, 500));
        let since = began - jiff::SignedDuration::from_mins(1); // it jitters
        let tried = log.iter().rev().find(|e| {
            e["action"] == "nudge"
                && !e["check_until"].is_null() // not the ladder's own hint, which gets no outcome
                && e["by"] == "auto"
                && e["team"] == team
                && e["agent"] == p["role"]
                && status::parse_ts(&e["at"]).is_some_and(|at| at >= since)
        });
        match tried {
            Some(e) => e["ok"] != false && !log.iter().any(|o| o["action"] == "outcome" && o["of"] == e["id"]),
            None => {
                let will = |b: &Value| b["action"] == "nudge" && b["ask"] != true;
                // unsent text in the agent's prompt holds the nudge back: past the time its check takes, say so
                let late = crate::settings::threshold("quiet_minutes") * 60.0 + crate::fixes::CHECK_S as f64;
                (self.now - began).as_secs_f64() < late
                    && (p["state"] != panes::STUCK || p["fix"]["buttons"].as_array().into_iter().flatten().any(will))
            }
        }
    }
}

/// The last `max` bytes of `file`, from a whole line; empty when it can't be read.
pub(crate) fn tail(file: &Path, max: u64) -> String {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(file) else { return String::new() };
    let len = f.metadata().map_or(0, |m| m.len());
    let mut buf = vec![];
    if f.seek(SeekFrom::Start(len.saturating_sub(max))).is_err() || f.read_to_end(&mut buf).is_err() {
        return String::new();
    }
    let text = String::from_utf8_lossy(&buf).into_owned();
    if len > max { text.split_once('\n').map_or(String::new(), |(_, rest)| rest.to_string()) } else { text }
}

/// An event for the app to show. `view`: where Open goes.
#[allow(clippy::too_many_arguments)]
fn event(
    kind: &str,
    team: Option<&str>,
    role: Option<&str>,
    view: Option<&str>,
    fix: &Value,
    title: &str,
    body: &str,
    buttons: Vec<Value>,
) -> Value {
    json!({"kind": kind, "team": team, "role": role, "view": view, "fix": fix, "title": title, "body": short(body, MAX_BODY), "buttons": buttons})
}

/// The two marks a judgment notification (stalls, progress) asks the owner for.
fn mark_buttons(mut buttons: Vec<Value>) -> Vec<Value> {
    buttons.push(json!({"id": "mark:useful", "label": "Useful"}));
    buttons.push(json!({"id": "mark:not_useful", "label": "Not useful"}));
    buttons
}

/// `menu.mark`: the owner's answer to a judgment notification, kept in `file` for `ladder-stuck report`. It changes no
/// team state.
pub fn log_mark(file: &Path, p: &Value, now: Timestamp) -> Value {
    use std::io::Write;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let (key, kind, useful) = (p["key"].as_str().unwrap_or_default(), text(p, "kind"), p["useful"].as_bool());
    if key.is_empty() || key.len() > 512 || !["stalls", "progress", "needs_you"].contains(&kind) || useful.is_none() {
        return json!({"ok": false, "detail": "This mark isn't one Assieme asked for."});
    }
    let line = format!("{}\n", json!({"at": iso(now), "key": key, "kind": kind, "useful": useful}));
    let kept = file
        .parent()
        .is_none_or(|d| std::fs::create_dir_all(d).is_ok())
        .then(|| std::fs::OpenOptions::new().append(true).create(true).mode(0o600).open(file))
        .and_then(Result::ok)
        // `mode` applies only to a new file; an older one may have been created wider
        .is_some_and(|mut f| {
            f.set_permissions(std::fs::Permissions::from_mode(0o600)).is_ok() && f.write_all(line.as_bytes()).is_ok()
        });
    if kept { json!({"ok": true}) } else { json!({"ok": false, "detail": "This mark could not be saved."}) }
}

/// `{kind: {useful, not_useful}}` over the marks kept in `file`: each key counts once, by its last mark.
pub fn mark_counts(file: &Path) -> Value {
    let mut last = BTreeMap::new();
    for row in crate::adapters::rows(file).into_iter().map(Value::Object) {
        let (Some(key), Some(kind), Some(useful)) =
            (row["key"].as_str(), row["kind"].as_str(), row["useful"].as_bool())
        else {
            continue;
        };
        last.insert(key.to_string(), (kind.to_string(), useful));
    }
    let mut out = Map::new();
    for (kind, useful) in last.into_values() {
        let n = out.entry(kind).or_insert_with(|| json!({"useful": 0, "not_useful": 0}));
        let which = if useful { "useful" } else { "not_useful" };
        n[which] = json!(n[which].as_u64().unwrap_or(0) + 1);
    }
    Value::Object(out)
}

/// Notification buttons. The first is always Open, so a slip on the Options menu can never answer an agent.
fn labels(buttons: &[Value]) -> Vec<Value> {
    let mut out = vec![json!({"id": "open", "label": "Open"})];
    let mut seen = BTreeSet::from(["Open".to_string()]);
    for b in buttons.iter().filter(|b| b["kind"] != "reply") {
        let label = short(text(b, "label"), MAX_LABEL);
        if seen.insert(label.clone()) {
            out.push(json!({"id": b["id"], "label": label}));
        }
    }
    out
}

fn panes_of(built: &Value) -> impl Iterator<Item = &Value> {
    built["panes"].as_array().into_iter().flatten()
}

/// Pauses at a daily limit that can be answered now: at least one of their agents has stopped.
fn asks(built: &Value) -> Vec<&Value> {
    let listed: BTreeSet<&str> = panes_of(built).filter(|p| needs_you(p)).map(|p| text(p, "role")).collect(); // those already count, with the same button
    built["budget"]["asks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|a| a["kept"] != true && !a["fix"].is_null() && !listed.contains(text(a, "role")))
        .collect()
}

fn plain(buttons: &Value) -> Vec<Value> {
    buttons
        .as_array()
        .into_iter()
        .flatten()
        .map(|b| json!({"id": b["id"], "label": b["label"], "kind": b["kind"]}))
        .collect()
}

/// Changes ready to review in a team, as the window's "7 to review" counts them (`listModel` in app/src/listModel.ts):
/// its agents in Done whose branch has commits main doesn't have.
fn to_review(team: &str, built: &Value, waiting: &[Value]) -> usize {
    panes_of(built)
        .filter(|p| [panes::IDLE, panes::WAITING, panes::EXITED].iter().any(|s| p["state"] == *s))
        .filter(|p| p["briefed"] != false || p["state"] == panes::EXITED)
        .filter(|p| waiting.iter().any(|w| w["team"] == team && w["role"] == p["role"]))
        .count()
}

/// Today's tokens, as each team's overview counts them, over the teams Assieme runs. A found team is the person's
/// own sessions, which Assieme only watches: counting them made "Today" hundreds of times any overview.
fn spent(teams: &Teams) -> i64 {
    teams
        .iter()
        .filter(|(_, b, _)| b["found"] != true)
        .map(|(_, b, _)| b["spend"]["tokens"].as_i64().unwrap_or(0))
        .sum()
}

/// When a pause ends, or None. A damaged or finished pause is no pause.
pub fn pause_until() -> Option<Timestamp> {
    status::parse_ts(&settings::load(None)["notify_paused_until"]).filter(|at| *at > status::now_utc())
}

/// The menu bar's data and the app's notifications.
pub struct Menubar {
    brain: Arc<Brain>,
    reviews: Arc<Review>,
    store: PathBuf,
    lock: Mutex<()>,
    polled: Mutex<Option<Timestamp>>,
}

impl Menubar {
    pub fn new(brain: Arc<Brain>, reviews: Arc<Review>) -> Menubar {
        Menubar {
            brain,
            reviews,
            store: quiet::state_dir().join("notified-app.json"),
            lock: Mutex::default(),
            polled: Mutex::default(),
        }
    }

    fn load(&self) -> Map<String, Value> {
        quiet::read_json(&self.store, json!({})).as_object().cloned().unwrap_or_default()
    }

    /// What the agent said last, from the transcript both CLIs keep, read again only when it changes.
    fn last_words(&self, a: &Agent) -> String {
        self.reviews.heard(&a.path, a.source == "codex").last().cloned().unwrap_or_default()
    }

    /// (name, built, agent by address) for every team the Team tab lists. An ended pane says when, as `ended_ms`.
    fn teams(&self, now: Timestamp) -> Teams {
        let names: Vec<String> =
            self.brain.teams()["teams"].as_array().into_iter().flatten().map(|t| text(t, "name").to_string()).collect();
        names
            .into_iter()
            .map(|name| {
                let (mut built, rows, agents) = self.brain.built(&name, now);
                for p in built["panes"].as_array_mut().into_iter().flatten() {
                    if let Some(r) = rows.iter().find(|r| r["address"] == p["address"] && r["state"] != "live") {
                        p["ended_ms"] = json!(r["finished_ms"].as_i64().or(r["created_ms"].as_i64()));
                    }
                }
                (name, built, panes::matching(&rows, &agents))
            })
            .collect()
    }

    /// `waiting`: `Review::waiting`, the changes ready to review.
    fn panel(&self, teams: &Teams, st: &Value, waiting: &[Value]) -> Value {
        let dir = self.store.parent().unwrap_or(Path::new("."));
        let stage = crate::ladder::nudge::load_stages(dir)["attention"].clone();
        let sorts_by_score = stage == "live" && settings::ladder_on(st, "attention");
        let mut shown: Vec<Value> = vec![];
        for (name, built, _) in teams {
            let mut items: Vec<Value> = panes_of(built)
                .filter(|p| needs_you(p))
                .map(|p| {
                    let asking = p["state"] == panes::ASKING || p["paused_by_fix"] == true;
                    let f = &p["fix"]; // after a failed fix, what still fails
                    let body = [text(f, "why"), text(f, "text")].into_iter().find(|t| !t.is_empty());
                    let body = body.unwrap_or(text(p, "detail"));
                    json!({"role": p["role"], "state": p["state"], "since_s": p["since_s"], "text": if asking { short(body, MAX_BODY) } else { String::new() },
                           "says": says(text(p, "state")), "fix": p["fix"]["id"], "buttons": plain(&p["fix"]["buttons"]),
                           "failed": p["fix"]["failed"]})
                })
                .collect();
            items.extend(asks(built).iter().map(|a| {
                json!({"role": a["role"], "state": panes::ASKING, "since_s": a["since_s"], "text": short(text(a, "title"), MAX_BODY), "says": "",
                       "fix": a["fix"], "buttons": plain(&a["buttons"])})
            }));
            if sorts_by_score {
                // what costs most to miss first; stable, so equal items keep the Team tab's order
                items.sort_by_key(|i| {
                    let kind = if i["fix"].as_str().is_some_and(|f| f.starts_with("fixpause:")) {
                        "paused"
                    } else {
                        text(i, "state")
                    };
                    -((attention::cost(kind) * 1000.0) as i64)
                });
            }
            shown.push(json!({"name": name, "where": "This Mac", "need": items.len(), "items": items,
                              "review": to_review(name, built, waiting)}));
        }
        shown.sort_by_key(|t| -t["need"].as_i64().unwrap_or(0)); // stable: what needs you first, otherwise as the Team tab lists them
        json!({"count": shown.iter().map(|t| t["need"].as_i64().unwrap_or(0)).sum::<i64>(), "teams": shown,
               "spend_tokens": self.brain.today.ready().then_some(spent(teams)),
               "auto_fixes": st["fixes"].as_object().map_or(0, |f| f.values().filter(|v| *v == "auto").count()),
               "paused_until": pause_until().map(|p| p.to_zoned_datetime(jiff::tz::TimeZone::system()).strftime("%H:%M").to_string()),
               "limits": self.brain.limits(status::now_utc())})
    }

    pub fn state(&self) -> Value {
        self.panel(&self.teams(status::now_utc()), &settings::load(None), &self.reviews.waiting())
    }

    fn needs(teams: &Teams, nudging: &Nudging, now: Timestamp) -> Events {
        let mut out = vec![];
        for (name, built, _) in teams {
            for p in
                panes_of(built).filter(|p| needs_you(p) && p["since_s"].as_i64().unwrap_or(0) <= live::NOTIFY_MAX_AGE)
            {
                let (f, role, state) = (&p["fix"], text(p, "role"), text(p, "state"));
                let buttons = f["buttons"].as_array().cloned().unwrap_or_default();
                let text = [text(f, "text"), text(p, "detail"), "Waiting for you"]
                    .into_iter()
                    .find(|t| !t.is_empty())
                    .unwrap_or("");
                let mk = |title: &str, body: &str| {
                    event(
                        "needs_you",
                        Some(name),
                        Some(role),
                        Some("terminals"),
                        &f["id"],
                        title,
                        body,
                        labels(&buttons),
                    )
                };
                if p["paused_by_fix"] == true {
                    // it usually reads idle after Esc
                    let body = match self::text(f, "why") {
                        _ if f["pause"]["memory"] == true => self::text(f, "text").to_string(),
                        "" => "Assieme’s fix didn’t work. Give it a hint.".to_string(),
                        why => {
                            format!("Assieme’s fix didn’t work: {}. Give it a hint.", why.trim_end_matches('.'))
                        }
                    };
                    out.push((format!("need|{name}|{role}|paused|"), mk(&format!("{role} is paused"), &body)));
                    continue;
                }
                if p["asks_fix"] == true {
                    out.push((
                        format!("need|{name}|{role}|fix|{}", self::text(p, "key")),
                        mk(&format!("Assieme can fix a problem with {role}"), text),
                    ));
                    continue;
                }
                if state == panes::ASKING {
                    if !buttons.iter().any(|b| b["kind"] != "reply")
                        && p["since_s"].as_i64().filter(|s| *s != 0).unwrap_or(ANSWER_WAIT_S) < ANSWER_WAIT_S
                    {
                        continue; // its answers may be on the way
                    }
                    // Only a question's words identify it: a stuck agent's detail changes as the minutes pass.
                    out.push((
                        format!("need|{name}|{role}|{state}|{text}"),
                        mk(&format!("{role} is asking you"), text),
                    ));
                } else if p["moving"] == true {
                    let quiet_s = p["since_s"].as_i64().unwrap_or(0);
                    if nudging.on_it(name, built, p, now - jiff::SignedDuration::from_secs(quiet_s)) {
                        continue;
                    }
                    let min = quiet_s / 60;
                    let body = format!("{role} in {name} has had no saved edit or passing test for {min} minutes.");
                    out.push((
                        format!("need|{name}|{role}|{state}|"),
                        mk(&format!("{role} is not making progress"), &body),
                    ));
                } else {
                    // silent, and Assieme's nudge is still to come or being checked
                    let quiet_s = p["since_s"].as_i64().unwrap_or(0);
                    if state == panes::STUCK
                        && nudging.on_it(name, built, p, now - jiff::SignedDuration::from_secs(quiet_s))
                    {
                        continue;
                    }
                    out.push((format!("need|{name}|{role}|{state}|"), mk(&format!("{role} {}", says(state)), text)));
                }
            }
        }
        out
    }

    fn budgets(teams: &Teams) -> Events {
        let mut out = vec![];
        for (name, built, _) in teams {
            for a in asks(built) {
                // without its fix: the button names an amount, which moves while the last of its use is still read
                let key = format!("budget|{name}|{}|", text(a, "scope"));
                out.push((
                    key,
                    event(
                        "needs_you",
                        Some(name),
                        a["role"].as_str(),
                        Some("terminals"),
                        &a["fix"],
                        text(a, "title"),
                        text(a, "detail"),
                        labels(a["buttons"].as_array().map_or(&[], Vec::as_slice)),
                    ),
                ));
            }
            for list in ["told", "warned"] {
                for t in built["budget"][list].as_array().into_iter().flatten() {
                    let key = format!("budget-{list}|{name}|{}|{}", text(t, "scope"), text(t, "day"));
                    let (title, body) = (text(t, "title"), text(t, "body"));
                    out.push((key, event("needs_you", Some(name), None, None, &Value::Null, title, body, vec![])));
                }
            }
        }
        out
    }

    /// One notification per kind per reset, once agents wait for it.
    fn limits(teams: &Teams, plan_limits: &Value, now: Timestamp) -> Events {
        let mut out = vec![];
        for (kind, lim) in plan_limits.as_object().into_iter().flatten() {
            let n = teams
                .iter()
                .flat_map(|t| panes_of(&t.1))
                .filter(|p| p["state"] == panes::AT_LIMIT && p["agent"] == kind.as_str())
                .count();
            if lim["reached"] != true || n == 0 {
                continue;
            }
            let back =
                lim["resets_at"].as_f64().map(|t| stopped_at((t * 1000.0) as i64, now)).filter(|t| !t.is_empty());
            let wait = if n == 1 { "1 agent waits".to_string() } else { format!("{n} agents wait") };
            let body = back.map_or(format!("{wait} for it to reset."), |b| format!("{wait} until {b}."));
            let name = KIND_NAMES.iter().find(|k| k.0 == kind).map_or(kind.as_str(), |k| k.1);
            let key = format!("limit|{kind}|{}", lim["resets_at"]);
            out.push((
                key,
                event("stalls", None, None, None, &Value::Null, &format!("{name} reached its limit"), &body, vec![]),
            ));
        }
        out
    }

    fn stops(&self, teams: &Teams, ready_roles: &BTreeSet<(String, String)>, plan_limits: &Value) -> Events {
        static STOPPED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)^\W*stopped:\W*(.*)").unwrap());
        let by_assieme = crate::comeback::stopped_by_assieme(); // also a restart, a move, or a stop that failed partway
        let mut yours = live::recent_actions(None, 200);
        // an agent goes on after its lead merged its work
        yours.retain(|e| YOURS.contains(&text(e, "action")) && e["by"] != "agent");
        // the row is written once the agent has ended, to the second: an older one is about an earlier run
        let ended = |team: &str, p: &Value| {
            let ended_s = p["ended_ms"].as_i64().unwrap_or(0) / 1000;
            yours.iter().any(|e| {
                e["team"] == team
                    && (e["agent"] == p["role"] || e["action"] == "stop_team")
                    && status::parse_ts(&e["at"]).is_some_and(|at| at.as_second() >= ended_s)
            }) || ready_roles.contains(&(team.to_string(), text(p, "role").to_string()))
                || by_assieme(text(p, "address"), p["ended_ms"].as_i64().unwrap_or(0))
        };
        let mut out = vec![];
        for (name, built, matched) in teams {
            let steward = panes_of(built)
                .find(|p| {
                    p["role"] == crate::preset::STEWARD
                        && [panes::IDLE, panes::WORKING, panes::ASKING].contains(&text(p, "state"))
                        && p["paused_by_fix"] != true
                        && p["fix"]["budget"].is_null()
                        && plan_limits[text(p, "agent")]["reached"] != true
                })
                .and_then(|p| matched.get(text(p, "address")));
            // The steward got a message of this agent's last turn, and was not done with it before the agent stopped: it
            // settles the stop, or calls report itself.
            let settles = |role: &str, a: &Agent| {
                steward.is_some_and(|s| {
                    let told = s.wakes.iter().any(|(at, by)| by == role && a.turn_start.is_some_and(|t| *at >= t));
                    told && s.ended.zip(a.ended).is_none_or(|(s, a)| s >= a)
                })
            };
            for p in panes_of(built) {
                if p["since_s"].as_i64().is_none_or(|s| s > live::NOTIFY_MAX_AGE) || p["paused_by_fix"] == true {
                    continue; // no age: an old terminal this app has never seen, not news; a paused agent isn't done
                }
                let (role, address) = (text(p, "role"), text(p, "address"));
                let agent = (p["state"] == panes::IDLE).then(|| matched.get(address)).flatten();
                let said = agent.map(|a| self.last_words(a));
                let said = said.as_deref().and_then(|w| STOPPED.captures(w)).map(|c| c[1].to_string());
                if said.is_some() && agent.is_some_and(|a| settles(role, a)) {
                    continue;
                }
                let (key, body) = if let Some(said) = said {
                    (
                        format!("stop|{name}|{role}|{}", said.chars().take(80).collect::<String>()),
                        said.lines().next().unwrap_or("").to_string(),
                    )
                } else if p["state"] == panes::EXITED && !ended(name, p) {
                    (format!("stop|{name}|{role}|{address}"), "It has stopped running.".to_string())
                } else {
                    continue;
                };
                let body = if body.is_empty() { "It stopped and reported back." } else { &body };
                out.push((
                    key,
                    event(
                        "needs_you",
                        Some(name),
                        Some(role),
                        Some("terminals"),
                        &Value::Null,
                        &format!("{role} stopped"),
                        body,
                        vec![json!({"id": "open", "label": "Open"})],
                    ),
                ));
            }
        }
        out
    }

    /// Asking Review starts the project's tests and reads its whole diff, so only for a notification still to come.
    fn ready(
        &self,
        waiting: &[Value],
        teams: &Teams,
        now: Timestamp,
        known: &Map<String, Value>,
        showing: bool,
    ) -> Events {
        let states: BTreeMap<(&str, &str), &str> = teams
            .iter()
            .flat_map(|(name, b, _)| {
                panes_of(b).map(move |p| {
                    (
                        (name.as_str(), text(p, "role")),
                        if p["paused_by_fix"] == true { panes::STUCK } else { text(p, "state") },
                    )
                })
            })
            .collect();
        let mut out = vec![];
        for w in waiting {
            let age = now.as_second() as f64 - w["at"].as_f64().unwrap_or(0.0);
            let state = states.get(&(text(w, "team"), text(w, "role"))).copied().unwrap_or("");
            if state == panes::WORKING || NEEDS_YOU.contains(&state) || age > live::NOTIFY_MAX_AGE as f64 {
                continue; // a busy agent's commit is routine progress; a question notifies on its own
            }
            let key = format!("ready|{}|{}|{}", text(w, "team"), text(w, "role"), text(w, "tip"));
            if known.contains_key(&key) {
                out.push((key, Value::Null)); // still true: remembered, so it can't pop up again
                continue;
            }
            if !showing {
                continue;
            }
            // Says how the tests went only when Review already ran them; it never starts them. Its folder may be
            // gone: the work is still ready.
            let tests = self
                .reviews
                .get(text(w, "team"), text(w, "role"), false, false)
                .ok()
                .and_then(|r| r["checks"].as_array()?.iter().find(|c| c["id"] == "tests").cloned())
                .unwrap_or_default();
            if tests["state"] == "running" && age < TESTS_WAIT_S {
                continue;
            }
            let said = tests_said(&tests);
            let body = format!("{} finished “{}”.{said}", text(w, "role"), text(w, "subject"));
            out.push((
                key,
                event(
                    "finished",
                    Some(text(w, "team")),
                    Some(text(w, "role")),
                    Some("review"),
                    &Value::Null,
                    "Ready to review",
                    &body,
                    vec![],
                ),
            ));
        }
        out
    }

    /// "Not making progress": each working agent's tail row, once per alarm. An agent shown as stuck gets its stuck
    /// notification alone, and one that has recovered, that never edits (a reviewer, a planner), or that Assieme is
    /// helping gets none.
    fn progress(teams: &Teams, tails: &[Tail], nudging: &Nudging) -> Events {
        let mut out = vec![];
        for (name, built, matched) in teams {
            for p in panes_of(built).filter(|p| p["state"] == panes::WORKING && p["edits"] != false) {
                let Some(a) = matched.get(text(p, "address")) else { continue };
                let path = a.path.to_string_lossy();
                let Some(t) = tails.iter().find(|t| t.agent == path) else { continue };
                let began = t.alarm - jiff::SignedDuration::from_secs(60 * i64::try_from(t.minutes).unwrap_or(0));
                if nudging.on_it(name, built, p, began) {
                    continue;
                }
                let role = text(p, "role");
                let body = format!("{role} in {name} has had no saved edit or passing test for {} minutes.", t.minutes);
                out.push((
                    format!("tail|{path}|{}", &iso(t.alarm)[..16]),
                    event(
                        "progress",
                        Some(name),
                        Some(role),
                        Some("terminals"),
                        &Value::Null,
                        &format!("{role} is not making progress"),
                        &body,
                        mark_buttons(labels(&[])),
                    ),
                ));
            }
        }
        out
    }

    /// A scheduled run that didn't start, until the person has seen it. Nothing else says so while the app is open.
    fn schedules() -> Events {
        let failed = crate::schedule::unseen(crate::schedule::load());
        let one = |s: Value| {
            let (last, title) = (&s["last"], format!("{} didn’t start", text(&s, "name")));
            let e = event(
                "needs_you",
                None,
                None,
                Some("schedules"),
                &Value::Null,
                &title,
                text(last, "detail"),
                vec![json!({"id": "open", "label": "Open"})],
            );
            (format!("sched|{}|{}", text(&s, "id"), text(last, "at")), e)
        };
        failed.into_iter().map(one).collect()
    }

    fn stalls(stalls: &[Value]) -> Events {
        stalls
            .iter()
            .filter(|st| st["quiet_seconds"].as_i64().unwrap_or(0) <= live::NOTIFY_MAX_AGE)
            // a team that waits only for the person's answer: the question has its own notification
            .filter(|st| st["roots"].as_array().into_iter().flatten().any(|r| r["state"] != status::WAITING_ON_YOU))
            .map(|st| {
                let mut roots: Vec<&str> =
                    st["roots"].as_array().into_iter().flatten().map(|r| text(r, "agent")).collect();
                roots.sort();
                (
                    format!("stall|{}", roots.join("|")),
                    event(
                        "stalls",
                        None,
                        None,
                        None,
                        &Value::Null,
                        "Team stalled",
                        text(st, "text"),
                        mark_buttons(labels(&[])),
                    ),
                )
            })
            .collect()
    }

    /// What should pop up now, once each. Paused: nothing is marked sent, so what's still true when it ends notifies
    /// then, and what was resolved meanwhile never does.
    fn events(
        &self,
        teams: &Teams,
        waiting: &[Value],
        stalls: &[Value],
        now: Timestamp,
        st: &Value,
        plan_limits: &Value,
    ) -> Vec<Value> {
        let ready_roles: BTreeSet<(String, String)> =
            waiting.iter().map(|w| (text(w, "team").to_string(), text(w, "role").to_string())).collect();
        let paused = pause_until();
        let showing = paused.is_none() && st["notify"]["finished"] != false;
        let nudging = Nudging::new(st, now);
        let mut found = Self::needs(teams, &nudging, now);
        found.extend(Self::schedules());
        found.extend(Self::budgets(teams));
        found.extend(self.stops(teams, &ready_roles, plan_limits));
        found.extend(self.ready(waiting, teams, now, &self.load(), showing));
        found.extend(Self::stalls(stalls));
        if st["notify"]["needs_you"] != false {
            let dir = self.store.parent().unwrap_or(Path::new("."));
            found.extend(Self::progress(teams, &tails(&dir.join("shadow.jsonl"), now), &nudging));
        }
        found.extend(Self::limits(teams, plan_limits, now));
        let _lock = lock(&self.lock);
        let mut seen = self.load();
        let before: BTreeSet<String> = seen.keys().cloned().collect();
        let ago = |s: i64| iso(now - jiff::SignedDuration::from_secs(s));
        let (stamp, stale, forget) = (iso(now), ago(STAMP_S), ago(FORGET_S));
        let mut old = false;
        let mut ladder = Ladder::new(self.store.parent().unwrap_or(Path::new(".")), teams, st);
        ladder.policy.forget_closed(&found.iter().map(|(k, _)| k.as_str()).collect());
        let mut out = vec![];
        for (key, mut e) in found {
            let on = e.is_object() && st["notify"][text(&e, "kind")] != false;
            if let Some(at) = seen.get_mut(&key) {
                old |= at.as_str().is_none_or(|at| at < stale.as_str());
                *at = json!(stamp);
            } else if paused.is_none() && on {
                e["key"] = json!(key);
                match ladder.choose(&key, &e, now) {
                    // listed quietly, or part of a notification already shown
                    Some(Choice::Quiet | Choice::Merged) => drop(seen.insert(key, json!(stamp))),
                    Some(Choice::Hold) => {} // asked again next poll, until the agent's break or five minutes
                    Some(Choice::Notify | Choice::Explore) | None => {
                        seen.insert(key, json!(stamp));
                        out.push(e);
                    }
                }
            }
        }
        ladder.save();
        seen.retain(|_, v| v.as_str().is_some_and(|v| v >= forget.as_str()));
        if old || seen.keys().cloned().collect::<BTreeSet<_>>() != before {
            let _ = quiet::write_json(&self.store, &Value::Object(seen));
        }
        out
    }

    /// The app's regular call: the count for the icon and what to pop up.
    pub fn poll(&self) -> Value {
        let now = status::now_utc();
        *lock(&self.polled) = Some(now);
        let st = settings::load(None);
        let (teams, agents) =
            self.brain.one_view(|| (self.teams(now), crate::ladder::not_staged(self.brain.collect(now))));
        let stalls = status::stalls(&agents, now);
        // The brain's plain notifications take over if the app quits: they mustn't repeat what's been shown.
        live::announce(
            &status::owner_queue(&agents, now),
            &stalls,
            now,
            Some(&|_: &str, _: &str| {}),
            Some(&st["notify"]),
        );
        let waiting = self.reviews.waiting();
        self.brain.note_to_review(&waiting);
        let panel = self.panel(&teams, &st, &waiting);
        let events = self.events(&teams, &waiting, &stalls, now, &st, &panel["limits"]);
        json!({"count": panel["count"], "panel": panel, "events": events})
    }

    /// The app polled recently, so it shows notifications itself.
    pub fn app_watching(&self, now: Option<Timestamp>) -> bool {
        let polled = *lock(&self.polled);
        polled.is_some_and(|p| (now.unwrap_or_else(status::now_utc) - p).as_secs_f64() < APP_GONE_S)
    }

    pub fn pause(&self) -> Value {
        let until = status::now_utc() + jiff::SignedDuration::from_secs(PAUSE_S);
        let _ = settings::set_value("notify_paused_until", &json!(crate::quiet::stamp(until)), None);
        self.state()
    }

    pub fn resume(&self) -> Value {
        let _ = settings::set_value("notify_paused_until", &Value::Null, None);
        self.state()
    }

    pub fn handlers(this: Arc<Menubar>) -> Handlers {
        let marks = this.store.parent().unwrap_or(Path::new(".")).join("ladder/marks.jsonl");
        vec![
            ("menu.state", on(&this, |m, _| Ok(m.state()))),
            ("menu.poll", on(&this, |m, _| Ok(m.poll()))),
            (
                "menu.mark",
                Box::new({
                    let marks = marks.clone();
                    move |p, _| Ok(log_mark(&marks, &p, status::now_utc()))
                }),
            ),
            // "Not a problem" on a Needs you entry: closes it and keeps the owner's label beside the marks
            (
                "needs.dismiss",
                Box::new(move |p, _| {
                    Ok(crate::panes::dismiss(text(&p, "team"), text(&p, "role"), text(&p, "key"), Some(&marks), None))
                }),
            ),
            ("notifications.pause", on(&this, |m, _| Ok(m.pause()))),
            ("notifications.resume", on(&this, |m, _| Ok(m.resume()))),
        ]
    }
}

/// A time that sorts as text, for the keys remembered between polls.
fn iso(t: Timestamp) -> String {
    let mut out = String::new();
    let _ = write!(out, "{}", t.strftime("%Y-%m-%dT%H:%M:%S%.6fZ"));
    out
}

/// What the "Ready to review" notification says of the tests; empty when no run ended.
fn tests_said(tests: &Value) -> &'static str {
    match tests["state"].as_str() {
        Some("ok") if tests["none_ran"] == true => " No test ran.",
        Some("ok") => " Tests pass.",
        Some("bad") if tests["none_failed"] == true => " Some tests did not finish.",
        Some("bad") => " Tests fail.",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notification_says_how_the_tests_went_only_as_far_as_they_ran() {
        for (tests, said) in [
            (json!({"state": "ok"}), " Tests pass."),
            (json!({"state": "ok", "none_ran": true}), " No test ran."),
            (json!({"state": "bad", "failed": 1}), " Tests fail."),
            (json!({"state": "bad", "unfinished": true, "failed": 1}), " Tests fail."),
            (json!({"state": "bad", "unfinished": true}), " Tests fail."),
            (json!({"state": "bad", "unfinished": true, "none_failed": true}), " Some tests did not finish."),
            (json!({"state": "none"}), ""),
        ] {
            assert_eq!(tests_said(&tests), said, "{tests}");
        }
    }

    #[test]
    fn today_counts_only_teams_assieme_runs() {
        let team = |found: bool, tokens: i64| {
            ("t".to_string(), json!({"found": found, "spend": {"tokens": tokens}}), BTreeMap::new())
        };
        assert_eq!(spent(&vec![team(false, 401_651), team(true, 303_964_630), team(false, 1)]), 401_652);
    }

    fn ladder_dir(name: &str, stage: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("assieme-menubar-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("ladder-stage.json"), json!({"attention": stage}).to_string()).unwrap();
        dir
    }

    fn shop() -> Teams {
        let built = json!({"panes": [{"role": "dev", "state": "waiting", "address": "w1", "pending_call": true}]});
        vec![("shop".to_string(), built, BTreeMap::new())]
    }

    #[test]
    fn shadow_stage_returns_todays_events_unchanged() {
        let dir = ladder_dir("shadow", "shadow");
        let teams = shop();
        let mut ladder = Ladder::new(&dir, &teams, &settings::defaults());
        let e = json!({"team": "shop", "role": "dev"});
        let now = Timestamp::from_second(1_795_600_800).unwrap();
        assert_eq!(ladder.choose("need|shop|dev|waiting|", &e, now), None, "today's rule decides");
        let rows = crate::adapters::rows(&attention::log_path(&dir));
        assert_eq!(rows.len(), 1, "the ladder's choice is logged beside it");
        assert_eq!((&rows[0]["kind"], &rows[0]["today"]), (&json!("waiting"), &json!("notify")));
    }

    #[test]
    fn the_live_stage_decides_unless_switched_back_to_todays_rule() {
        let now = Timestamp::from_second(1_795_600_800).unwrap();
        let e = json!({"team": "shop", "role": "dev"});
        let teams = shop();
        let dir = ladder_dir("live", "live");
        let mut ladder = Ladder::new(&dir, &teams, &settings::defaults());
        // a waiting agent scores 0.25, under the bar: quiet, or shown anyway
        let choice = ladder.choose("need|shop|dev|waiting|", &e, now);
        assert!(matches!(choice, Some(Choice::Quiet | Choice::Explore)), "{choice:?}");
        assert_eq!(ladder.choose("need|shop|dev|asking|Which one?", &e, now), Some(Choice::Notify));
        let today = json!({"ladder": {"attention": "today"}});
        let mut ladder = Ladder::new(&ladder_dir("today", "live"), &teams, &today);
        assert_eq!(ladder.choose("need|shop|dev|waiting|", &e, now), None);
    }

    /// The window's "7 to review" (listModel.ts): agents in Done with a change, not commits, and not one still working
    /// or already removed (bug 70).
    #[test]
    fn a_team_counts_the_agents_with_a_change_to_review_as_the_window_does() {
        let w = [
            json!({"team": "flow", "role": "done", "ahead": 2}),
            json!({"team": "flow", "role": "stopped", "ahead": 1}),
            json!({"team": "flow", "role": "busy", "ahead": 3}),
            json!({"team": "flow", "role": "removed", "ahead": 1}),
            json!({"team": "x", "role": "nothing-yet", "ahead": 5}),
        ];
        let built = json!({"panes": [
            {"role": "done", "state": "idle"}, {"role": "stopped", "state": "exited"},
            {"role": "busy", "state": "working"}, {"role": "nothing-yet", "state": "idle"},
        ]});
        assert_eq!(to_review("flow", &built, &w), 2);
        assert_eq!(to_review("shop", &built, &w), 0);
    }

    /// Ask first: the question an agent that still runs has is a notification, one for each problem.
    #[test]
    fn a_fix_that_asks_first_is_a_notification() {
        let pane = json!({"role": "dev", "state": "working", "since_s": 60, "key": "working|1", "asks_fix": true,
                          "fix": {"id": "f", "text": "dev: `git push` refused 2 times", "buttons": []}});
        let teams = vec![("shop".to_string(), json!({"panes": [pane]}), BTreeMap::new())];
        let found = Menubar::needs(&teams, &Nudging::new(&json!({}), now()), now());
        assert_eq!((found.len(), found[0].0.as_str()), (1, "need|shop|dev|fix|working|1"));
        assert_eq!(found[0].1["title"], "Assieme can fix a problem with dev");
        assert_eq!(found[0].1["body"], "dev: `git push` refused 2 times");
    }

    /// "Tell me at 80 %" is a notification of its own, once a day.
    #[test]
    fn an_early_warning_is_a_notification() {
        let built = json!({"budget": {"warned": [{"scope": "*", "day": "2026-12-22", "title": "shop used 80 % of today’s limit",
                                                  "body": "It used 1.6M of its 2M tokens today."}]}});
        let found = Menubar::budgets(&vec![("shop".to_string(), built, BTreeMap::new())]);
        assert_eq!((found.len(), found[0].0.as_str()), (1, "budget-warned|shop|*|2026-12-22"));
        assert_eq!(
            (&found[0].1["kind"], &found[0].1["title"]),
            (&json!("needs_you"), &json!("shop used 80 % of today’s limit"))
        );
    }

    /// The amount on a pause's button can move while the pause lasts: that is still one notification.
    #[test]
    fn a_pause_whose_amount_changes_notifies_once() {
        let key = |fix: &str| {
            let built = json!({"budget": {"asks": [{"scope": "dev", "role": "dev", "fix": fix, "buttons": []}]}});
            Menubar::budgets(&vec![("t".to_string(), built, BTreeMap::new())])[0].0.clone()
        };
        assert_eq!(key("add-267K"), key("add-268K"));
    }

    use crate::ladder::shadow::{Decision, record};
    use crate::testkit::{ENV, Temp};

    /// A menu bar whose state folder is `tmp`'s, over one team `t` with agent `solo` (a transcript path) in `state`.
    fn bar(tmp: &Temp, state: &str) -> (Menubar, Teams, StateHome) {
        let dir = tmp.state().join("assieme");
        std::fs::create_dir_all(&dir).unwrap();
        let home = StateHome(std::env::var_os("XDG_STATE_HOME"));
        // SAFETY: the caller holds testkit::ENV
        unsafe { std::env::set_var("XDG_STATE_HOME", tmp.state()) };
        let rt = Runtime::new("t", Some(tmp.0.join("core.sock")));
        let starter = Arc::new(Starter::new(rt.clone(), tmp.0.join("teams"), Box::new(Default::default)));
        let brain = Arc::new(Brain::new(
            tmp.0.join("claude"),
            tmp.0.join("codex"),
            rt.clone(),
            starter,
            Arc::new(Answers::new()),
        ));
        let reviews = Arc::new(Review::new(rt, tmp.0.join("teams")));
        let bar = Menubar::new(brain, reviews);
        let built = json!({"panes": [{"role": "solo", "state": state, "address": "w1"}]});
        let agent = Agent { path: "/logs/solo.jsonl".into(), ..Default::default() };
        (bar, vec![("t".to_string(), built, BTreeMap::from([("w1".to_string(), agent)]))], home)
    }

    /// Puts XDG_STATE_HOME back as it was when the test ends.
    struct StateHome(Option<std::ffi::OsString>);
    impl Drop for StateHome {
        fn drop(&mut self) {
            // SAFETY: the test holds testkit::ENV until it ends
            unsafe {
                match &self.0 {
                    Some(v) => std::env::set_var("XDG_STATE_HOME", v),
                    None => std::env::remove_var("XDG_STATE_HOME"),
                }
            }
        }
    }

    fn now() -> Timestamp {
        Timestamp::from_second(1_795_600_800).unwrap()
    }

    /// A "No progress" row for `agent`, as the runner logs it.
    fn tail_row(tmp: &Temp, agent: &str, minutes: u64) {
        let d = Decision {
            at: now() - jiff::SignedDuration::from_secs(90),
            logged: now(),
            agent: agent.into(),
            step: 2,
            detector: "unproductive_tail".into(),
            since: now() - jiff::SignedDuration::from_secs(600),
            evidence: json!({"value": minutes, "threshold": 10.0}),
        };
        assert!(record(&d, Some(&tmp.state().join("assieme/shadow.jsonl"))));
    }

    fn poll(bar: &Menubar, teams: &Teams, st: &Value) -> Vec<Value> {
        bar.events(teams, &[], &[], now(), st, &Value::Null)
    }

    #[test]
    fn a_tail_notifies_a_team_of_one_once() {
        let _env = lock(&ENV);
        let tmp = Temp::new();
        let (bar, teams, _home) = bar(&tmp, "working");
        tail_row(&tmp, "/logs/solo.jsonl", 10);
        let st = json!({});
        let sent = poll(&bar, &teams, &st);
        assert_eq!(sent.len(), 1, "{sent:?}");
        let (e, key) = (&sent[0], sent[0]["key"].as_str().unwrap());
        assert_eq!(
            (text(e, "kind"), text(e, "title"), text(e, "body")),
            (
                "progress",
                "solo is not making progress",
                "solo in t has had no saved edit or passing test for 10 minutes."
            )
        );
        assert_eq!(key, format!("tail|/logs/solo.jsonl|{}", &iso(now() - jiff::SignedDuration::from_secs(90))[..16]));
        assert!(poll(&bar, &teams, &st).is_empty(), "a second poll");
        // a restarted app, and the same alarm logged again
        let (again, teams, _again_home) = self::bar(&tmp, "working");
        tail_row(&tmp, "/logs/solo.jsonl", 43);
        assert!(poll(&again, &teams, &st).is_empty(), "after a restart");
    }

    #[test]
    fn a_tail_for_an_agent_outside_assieme_is_skipped() {
        let _env = lock(&ENV);
        let tmp = Temp::new();
        let (bar, teams, _home) = bar(&tmp, "working");
        tail_row(&tmp, "/logs/other.jsonl", 10);
        assert!(poll(&bar, &teams, &json!({})).is_empty());
    }

    #[test]
    fn tails_respect_the_needs_you_switch() {
        let _env = lock(&ENV);
        let tmp = Temp::new();
        let (bar, teams, _home) = bar(&tmp, "working");
        tail_row(&tmp, "/logs/solo.jsonl", 10);
        assert!(poll(&bar, &teams, &json!({"notify": {"needs_you": false}})).is_empty());
        assert_eq!(poll(&bar, &teams, &json!({"notify": {"needs_you": true}})).len(), 1);
    }

    #[test]
    fn a_pane_already_stuck_gets_no_tail_notification() {
        let _env = lock(&ENV);
        let tmp = Temp::new();
        let (bar, teams, _home) = bar(&tmp, "stuck");
        tail_row(&tmp, "/logs/solo.jsonl", 10);
        let sent = poll(&bar, &teams, &json!({}));
        assert!(sent.iter().all(|e| text(e, "kind") != "progress"), "{sent:?}");
        // the same row notifies while the pane is working and the alarm is recent
        let (bar, teams, _home) = self::bar(&tmp, "working");
        let n = |at| {
            bar.events(&teams, &[], &[], at, &json!({}), &Value::Null)
                .iter()
                .filter(|e| text(e, "kind") == "progress")
                .count()
        };
        assert_eq!(n(now()), 1);
        // and not once the agent has recovered, whose row is more than 5 minutes old
        assert_eq!(n(now() + jiff::SignedDuration::from_secs(301)), 0);
    }

    /// An action of yours, `s` seconds before `now()`.
    fn yours(action: &str, agent: &str, s: i64) {
        let now = Some(now() - jiff::SignedDuration::from_secs(s));
        live::record(live::Record { action, agent, team: Some("t"), now, ..Default::default() });
    }

    /// The notifications for `solo`, which ended 30 s before `now()` in its own terminal.
    fn stopped(bar: &Menubar) -> Vec<String> {
        let ended = (now() - jiff::SignedDuration::from_secs(30)).as_millisecond();
        let built =
            json!({"panes": [{"role": "solo", "state": "exited", "address": "w1", "since_s": 30, "ended_ms": ended}]});
        let teams = vec![("t".to_string(), built, BTreeMap::new())];
        bar.stops(&teams, &BTreeSet::new(), &Value::Null)
            .into_iter()
            .map(|(_, e)| text(&e, "title").to_string())
            .collect()
    }

    #[test]
    fn an_agent_you_stopped_is_not_announced() {
        let _env = lock(&ENV);
        for (action, agent) in [("stop_agent", "solo"), ("stop_team", "t"), ("discard", "solo")] {
            let tmp = Temp::new();
            let (bar, _, _home) = bar(&tmp, "exited");
            assert_eq!(stopped(&bar), ["solo stopped"], "a crash");
            yours(action, agent, 29);
            assert!(stopped(&bar).is_empty(), "{action}");
        }
    }

    /// The panel can poll after the agent has ended and before Activity says who ended it. A stop that fails says
    /// nothing of an agent that has ended by itself.
    #[test]
    fn an_agent_you_are_stopping_is_not_announced() {
        let _env = lock(&ENV);
        let tmp = Temp::new();
        let (bar, _, _home) = bar(&tmp, "exited");
        let bar = Arc::new(bar);
        let row = json!({"address": "w1", "state": "live", "labels": {"assieme.team": "t", "assieme.role": "solo"}});
        let listed = [("terminal.list", json!({"terminals": [row]}))];
        let core = crate::testkit::FakeCore::start(&tmp.0.join("core.sock"), listed.into());
        let told = Arc::new(Mutex::new(vec![]));
        let (polled, at_kill) = (told.clone(), bar.clone());
        core.answer_each("terminal.kill", move |_, _| {
            lock(&polled).push(stopped(&at_kill));
            Value::Null
        });
        bar.brain.stop_agent("t", "solo").unwrap();
        std::fs::remove_file(live::log_path()).unwrap();
        bar.brain.stop("t", true).unwrap();
        assert_eq!(*lock(&told), [Vec::<String>::new(), vec![]]);
        assert!(stopped(&bar).is_empty(), "its row is in Activity now");

        std::fs::remove_file(live::log_path()).unwrap();
        std::fs::remove_file(crate::quiet::path(&["conversations.json"])).unwrap(); // a new terminal, at the same address
        core.refuse("terminal.kill", "internal", "no");
        assert!(bar.brain.stop_agent("t", "solo").is_err());
        assert_eq!(stopped(&bar), ["solo stopped"], "a crash");
    }

    /// No Activity row says it: the stop of a team that failed partway, a restart, a move.
    #[test]
    fn an_agent_assieme_ended_is_not_announced_without_an_activity_row() {
        let _env = lock(&ENV);
        let tmp = Temp::new();
        let (bar, _, _home) = bar(&tmp, "exited");
        let _core = crate::testkit::FakeCore::start(&tmp.0.join("core.sock"), [("terminal.kill", Value::Null)].into());
        assert_eq!(stopped(&bar), ["solo stopped"], "a crash");
        crate::runtime::Runtime::new("t", Some(tmp.0.join("core.sock"))).kill("w1").unwrap();
        assert!(live::recent_actions(None, 10).is_empty());
        assert!(stopped(&bar).is_empty());
    }

    #[test]
    fn an_agent_whose_work_you_merge_or_discard_is_not_announced() {
        let _env = lock(&ENV);
        for discard in [false, true] {
            let tmp = Temp::new();
            let (bar, _, _home) = bar(&tmp, "exited");
            let bar = Arc::new(bar);
            let project = tmp.git_repo("proj");
            std::fs::create_dir_all(tmp.0.join("teams/t")).unwrap();
            std::fs::write(tmp.0.join("teams/t/team.toml"), format!("project = {:?}\n", project.display())).unwrap();
            let git = |args: &[&str]| {
                let me = ["-c", "user.name=t", "-c", "user.email=t@t"];
                let out = std::process::Command::new("git").arg("-C").arg(&project).args(me).args(args).output();
                let out = out.unwrap();
                assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
                String::from_utf8_lossy(&out.stdout).trim().to_string()
            };
            git(&["config", "user.name", "t"]);
            git(&["config", "user.email", "t@t"]);
            git(&["worktree", "add", "-q", "-b", "assieme/t/solo", ".assieme/worktrees/solo"]);
            git(&["-C", ".assieme/worktrees/solo", "commit", "-q", "--allow-empty", "-m", "work"]);
            let row =
                json!({"address": "w1", "state": "live", "labels": {"assieme.team": "t", "assieme.role": "solo"}});
            let listed = [("terminal.list", json!({"terminals": [row]}))];
            let core = crate::testkit::FakeCore::start(&tmp.0.join("core.sock"), listed.into());
            let told = Arc::new(Mutex::new(vec![]));
            let (polled, at_kill) = (told.clone(), bar.clone());
            core.answer_each("terminal.kill", move |_, _| {
                lock(&polled).push(stopped(&at_kill));
                Value::Null
            });
            let tip = git(&["rev-parse", "assieme/t/solo"]);
            let done = if discard {
                bar.reviews.discard("t", "solo", &tip)
            } else {
                bar.reviews.merge("t", "solo", &tip, true, &[])
            };
            done.unwrap();
            assert_eq!(*lock(&told), [Vec::<String>::new()], "discard: {discard}");
            assert!(stopped(&bar).is_empty());
        }
    }

    #[test]
    fn a_crash_after_an_earlier_merge_or_stop_is_announced() {
        let _env = lock(&ENV);
        for (action, agent) in [("merge", "solo"), ("stop_team", "t")] {
            let tmp = Temp::new();
            let (bar, _, _home) = bar(&tmp, "exited");
            yours(action, agent, 3600);
            assert_eq!(stopped(&bar), ["solo stopped"], "{action}");
        }
    }

    #[test]
    fn a_team_says_when_each_agent_ended() {
        let _env = lock(&ENV);
        let tmp = Temp::new();
        let (bar, _, _home) = bar(&tmp, "exited");
        let row = |role: &str, state: &str, ended: Value| {
            json!({"address": role, "state": state, "created_ms": 1000, "finished_ms": ended, "cwd": "/repo", "argv": ["claude"],
                   "labels": {"assieme.team": "t", "assieme.role": role, "assieme.briefed": "1"}})
        };
        let rows =
            [row("a", "live", Value::Null), row("b", "finished", json!(5000)), row("c", "finished", Value::Null)];
        let _core = crate::testkit::listing_core(&tmp.0.join("core.sock"), json!(rows));
        let teams = bar.teams(now());
        let ended: Vec<_> = panes_of(&teams[0].1).map(|p| (text(p, "role"), p["ended_ms"].as_i64())).collect();
        assert_eq!(ended, [("a", None), ("b", Some(5000)), ("c", Some(1000))]);
    }

    /// A question that shows for longer than a key is remembered, gone for one poll and back: still one notification.
    #[test]
    fn a_long_question_that_flickers_notifies_once() {
        let _env = lock(&ENV);
        let tmp = Temp::new();
        let (bar, _, _home) = bar(&tmp, "asking");
        let at = |min: i64, state: &str| {
            let built = json!({"panes": [{"role": "solo", "state": state, "address": "w1", "since_s": 60, "detail": "Which?"}]});
            let teams: Teams = vec![("t".to_string(), built, BTreeMap::new())];
            let now = now() + jiff::SignedDuration::from_mins(min);
            bar.events(&teams, &[], &[], now, &json!({}), &Value::Null).len()
        };
        assert_eq!((0..=20).map(|min| at(min, "asking")).sum::<usize>(), 1);
        assert_eq!(at(21, "working"), 0);
        assert_eq!(at(22, "asking"), 0, "after a flicker");
        assert_eq!((at(23, "working"), at(40, "working"), at(41, "asking")), (0, 0, 1), "another question, later");
    }

    #[test]
    fn a_limit_that_resets_another_day_names_the_day() {
        let _env = lock(&ENV);
        let tmp = Temp::new();
        let (bar, ..) = bar(&tmp, "limit");
        let built = json!({"panes": [{"role": "solo", "agent": "claude", "state": panes::AT_LIMIT, "address": "w1"}]});
        let teams: Teams = vec![("t".to_string(), built, BTreeMap::new())];
        let body = |hours: i64| {
            let resets = (now() + jiff::SignedDuration::from_hours(hours)).as_second();
            let limits = json!({"claude": {"reached": true, "resets_at": resets}});
            let sent = bar.events(&teams, &[], &[], now(), &json!({}), &limits);
            (text(&sent[0], "body").to_string(), crate::teammap::stopped_at(resets * 1000, now()))
        };
        let (today, day) = (body(0), body(72));
        assert_eq!(today.0, format!("1 agent waits until {}.", today.1));
        assert!(day.1.contains(" on "), "{day:?}");
        assert_eq!(day.0, format!("1 agent waits until {}.", day.1));
    }

    #[test]
    fn a_tail_older_than_five_minutes_does_not_notify() {
        let _env = lock(&ENV);
        let tmp = Temp::new();
        let (bar, teams, _home) = bar(&tmp, "working");
        tail_row(&tmp, "/logs/solo.jsonl", 10);
        let later = now() + jiff::SignedDuration::from_secs(301);
        assert!(bar.events(&teams, &[], &[], later, &json!({}), &Value::Null).is_empty());
    }

    fn marks() -> Value {
        json!([{"id": "mark:useful", "label": "Useful"}, {"id": "mark:not_useful", "label": "Not useful"}])
    }

    #[test]
    fn judgment_notifications_carry_the_mark_buttons() {
        let _env = lock(&ENV);
        let tmp = Temp::new();
        let (bar, teams, _home) = bar(&tmp, "working");
        tail_row(&tmp, "/logs/solo.jsonl", 10);
        let sent = poll(&bar, &teams, &json!({}));
        let tail = sent.iter().find(|e| text(e, "kind") == "progress").unwrap();
        assert_eq!(tail["buttons"].as_array().unwrap()[1..], *marks().as_array().unwrap());
        assert!(tail["key"].as_str().is_some_and(|k| k.starts_with("tail|")));
        let stall = json!({"quiet_seconds": 0, "text": "Team stalled.", "roots": [{"agent": "a"}]});
        let asks = |state: &str| json!({"quiet_seconds": 0, "text": "", "roots": [{"agent": "a", "state": state}]});
        assert!(Menubar::stalls(&[asks(status::WAITING_ON_YOU)]).is_empty(), "its question notifies already");
        assert_eq!(Menubar::stalls(&[asks(status::STUCK)]).len(), 1);
        let sent = Menubar::stalls(&[stall]);
        assert_eq!(sent[0].1["buttons"].as_array().unwrap()[1..], *marks().as_array().unwrap());
        assert_eq!(sent[0].1["buttons"][0]["label"], "Open");
        let other = event("ready", None, None, None, &Value::Null, "Ready to review", "", vec![]);
        assert_eq!(other["buttons"], json!([]));
    }

    #[test]
    fn menu_mark_logs_a_label() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("ladder/marks.jsonl");
        let p = json!({"key": "tail|/logs/solo.jsonl|2026-12-08T10:00", "kind": "progress", "useful": true});
        assert_eq!(log_mark(&file, &p, now()), json!({"ok": true}));
        let line: Value = serde_json::from_str(std::fs::read_to_string(&file).unwrap().trim()).unwrap();
        assert_eq!(line, json!({"at": iso(now()), "key": p["key"], "kind": "progress", "useful": true}));
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    }

    #[test]
    fn mark_counts_take_the_last_mark_for_each_key() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("marks.jsonl");
        for (key, useful) in [("a", true), ("a", false), ("b", true), ("a", true)] {
            log_mark(&file, &json!({"key": key, "kind": "progress", "useful": useful}), now());
        }
        assert_eq!(mark_counts(&file), json!({"progress": {"useful": 2, "not_useful": 0}}));
    }

    #[test]
    fn mark_counts_read_past_a_line_that_is_not_text() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("marks.jsonl");
        let row = |key: &str| json!({"key": key, "kind": "progress", "useful": true}).to_string();
        std::fs::write(&file, [row("a").as_bytes(), b"\n\xff\xfe\n", row("b").as_bytes(), b"\n"].concat()).unwrap();
        assert_eq!(mark_counts(&file), json!({"progress": {"useful": 2, "not_useful": 0}}));
    }

    #[test]
    fn menu_mark_narrows_an_existing_file_to_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("marks.jsonl");
        std::fs::write(&file, "").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(
            log_mark(&file, &json!({"key": "k", "kind": "stalls", "useful": false}), now()),
            json!({"ok": true})
        );
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    }

    #[test]
    fn menu_mark_refuses_an_unknown_kind() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("marks.jsonl");
        let refused = json!({"ok": false, "detail": "This mark isn't one Assieme asked for."});
        for p in [
            json!({"key": "k", "kind": "review", "useful": true}),
            json!({"key": "", "kind": "stalls", "useful": true}),
            json!({"key": "k".repeat(513), "kind": "stalls", "useful": true}),
            json!({"key": "k", "kind": "stalls", "useful": "yes"}),
            json!({"kind": "stalls", "useful": true}),
        ] {
            assert_eq!(log_mark(&file, &p, now()), refused, "{p}");
        }
        assert!(!file.exists());
    }

    /// Team `t` with `solo` stuck without progress for 12 minutes, still at work.
    fn no_progress() -> Teams {
        let nudge = json!({"id": "b", "kind": "action", "action": "nudge", "label": "Ask it to try another way"});
        let built = json!({"panes": [{"role": "solo", "state": "stuck", "moving": true, "address": "w1", "since_s": 720,
                                      "reachable": true, "fix": {"id": "f", "text": "", "buttons": [nudge]}}]});
        vec![("t".to_string(), built, BTreeMap::new())]
    }

    fn nudged(outcome: Option<&str>) {
        let at = |s: i64| Some(now() - jiff::SignedDuration::from_secs(s));
        let extra =
            json!({"check_until": crate::fixes::check_until(now(), &Value::Null)}).as_object().cloned().unwrap();
        let e = live::record(live::Record {
            action: "nudge",
            agent: "solo",
            team: Some("t"),
            by: "auto",
            now: at(60),
            extra,
            ..Default::default()
        });
        if let Some(result) = outcome {
            let extra = json!({"of": e["id"], "result": result}).as_object().cloned().unwrap();
            live::record(live::Record {
                action: "outcome",
                agent: "solo",
                team: Some("t"),
                by: "auto",
                now: at(5),
                extra,
                ..Default::default()
            });
        }
    }

    fn fixes_nudge(mode: &str) -> Value {
        json!({"fixes": {"nudge": mode}})
    }

    #[test]
    fn no_progress_is_quiet_while_assieme_fixes_it() {
        let _env = lock(&ENV);
        for (mode, sent) in [("auto", 0), ("ask", 1), ("off", 1)] {
            let tmp = Temp::new();
            let (bar, working, _home) = bar(&tmp, "working");
            let st = fixes_nudge(mode);
            assert_eq!(poll(&bar, &no_progress(), &st).len(), sent, "{mode}: a nudge still to come");
            let mut silent = no_progress();
            silent[0].1["panes"][0]["moving"] = json!(false);
            assert_eq!(poll(&bar, &silent, &st).len(), 0, "{mode}: the same problem, told once at most");
            tail_row(&tmp, "/logs/solo.jsonl", 10);
            assert_eq!(poll(&bar, &working, &st).len(), sent, "{mode}: the alarm of an agent at work");
        }
        let tmp = Temp::new();
        let (bar, _, _home) = bar(&tmp, "stuck");
        nudged(None);
        assert!(poll(&bar, &no_progress(), &fixes_nudge("auto")).is_empty(), "being checked");
    }

    #[test]
    fn a_fix_that_did_not_work_notifies() {
        let _env = lock(&ENV);
        let tmp = Temp::new();
        let (bar, _, _home) = bar(&tmp, "stuck");
        nudged(Some("still_stuck"));
        let st = fixes_nudge("auto");
        let sent = poll(&bar, &no_progress(), &st);
        assert_eq!(sent.len(), 1, "{sent:?}");
        assert_eq!(sent[0]["title"], "solo is not making progress");
        assert!(poll(&bar, &no_progress(), &st).is_empty(), "once");
    }

    /// One nudge per problem: whatever its check said, an agent still without progress is the person's to look at.
    #[test]
    fn a_nudge_that_is_no_longer_checked_leaves_it_to_the_person() {
        let _env = lock(&ENV);
        for outcome in ["fixed", "stopped"] {
            let tmp = Temp::new();
            let (bar, _, _home) = bar(&tmp, "stuck");
            nudged(Some(outcome));
            assert_eq!(poll(&bar, &no_progress(), &fixes_nudge("auto")).len(), 1, "{outcome}");
        }
    }

    /// The ladder's own hints are nudges by Assieme too, but no fix that `check_outcomes` judges.
    #[test]
    fn a_later_hint_does_not_hide_a_fix_that_failed() {
        let _env = lock(&ENV);
        let tmp = Temp::new();
        let (bar, _, _home) = bar(&tmp, "stuck");
        nudged(Some("still_stuck"));
        live::record(live::Record {
            action: "nudge",
            agent: "solo",
            team: Some("t"),
            by: "auto",
            now: Some(now()),
            ..Default::default()
        });
        assert_eq!(poll(&bar, &no_progress(), &fixes_nudge("auto")).len(), 1);
    }

    /// Text the person left in the agent's prompt holds the nudge back for as long as it is there.
    #[test]
    fn a_nudge_that_does_not_come_notifies() {
        let _env = lock(&ENV);
        let tmp = Temp::new();
        let (bar, _, _home) = bar(&tmp, "stuck");
        let mut teams = no_progress();
        teams[0].1["panes"][0]["since_s"] = json!(21 * 60); // due after 10 minutes, and 10 more have passed
        assert_eq!(poll(&bar, &teams, &fixes_nudge("auto")).len(), 1);
    }

    /// `run_automatic` logs a nudge it could not send with a check time all the same, and it never gets an outcome.
    #[test]
    fn a_nudge_that_could_not_be_sent_notifies_at_once() {
        let _env = lock(&ENV);
        let tmp = Temp::new();
        let (bar, _, _home) = bar(&tmp, "stuck");
        live::record(live::Record {
            action: "nudge",
            agent: "solo",
            failed: true,
            team: Some("t"),
            by: "auto",
            now: Some(now()),
            extra: json!({"check_until": crate::fixes::check_until(now(), &Value::Null)}).as_object().cloned().unwrap(),
            ..Default::default()
        });
        assert_eq!(poll(&bar, &no_progress(), &fixes_nudge("auto")).len(), 1);
    }

    #[test]
    fn an_agent_assieme_cannot_nudge_notifies() {
        let _env = lock(&ENV);
        let st = fixes_nudge("auto");
        // a team of the person's own terminals, one read from its log alone, and a second hang, which is theirs to decide
        for (at, value) in
            [("/found", json!(true)), ("/panes/0/reachable", json!(false)), ("/panes/0/fix/buttons/0/ask", json!(true))]
        {
            let tmp = Temp::new();
            let (bar, _, _home) = bar(&tmp, "stuck");
            let mut teams = no_progress();
            teams[0].1["found"] = json!(false);
            teams[0].1["panes"][0]["fix"]["buttons"][0]["ask"] = json!(false);
            *teams[0].1.pointer_mut(at).unwrap() = value;
            assert_eq!(poll(&bar, &teams, &st).len(), 1, "{at}");
        }
    }

    /// The person hears of a stop unless the agent told a steward that can act on it.
    #[test]
    fn a_stop_that_the_steward_heard_of_is_not_announced() {
        let _env = lock(&ENV);
        let tmp = Temp::new();
        let (bar, _, _home) = bar(&tmp, "idle");
        let log = tmp.0.join("dev.jsonl");
        let said =
            json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "Stopped: no API key."}]}});
        std::fs::write(&log, format!("{said}\n")).unwrap();
        let ago = |s: i64| now() - jiff::SignedDuration::from_secs(s);
        let dev = Agent { path: log.clone(), turn_start: Some(ago(60)), ended: Some(ago(30)), ..Default::default() };
        let run = |dev_state: &str, steward: Value, wakes: Vec<(Timestamp, String)>, done: i64, limits: Value| {
            let pane = json!({"role": "dev", "state": dev_state, "address": "w1", "since_s": 30,
                              "ended_ms": ago(30).as_millisecond()});
            let steward_log = Agent { path: log.clone(), wakes, ended: Some(ago(done)), ..Default::default() };
            let agents = BTreeMap::from([("w1".to_string(), dev.clone()), ("w2".to_string(), steward_log)]);
            let teams = vec![("t".to_string(), json!({"panes": [pane, steward]}), agents)];
            let sent = bar.stops(&teams, &BTreeSet::new(), &limits);
            sent.into_iter().map(|(_, e)| text(&e, "title").to_string()).collect::<Vec<_>>()
        };
        let told = |dev_state: &str, steward: Value, wakes| run(dev_state, steward, wakes, 10, Value::Null);
        // no age: the steward's own stop is not news here
        let steward = |state: &str| json!({"role": "steward", "agent": "codex", "state": state, "address": "w2"});
        let heard = || vec![(ago(40), "dev".to_string())];
        for state in ["idle", "working", "asking"] {
            assert!(told("idle", steward(state), heard()).is_empty(), "{state}");
        }
        let news = ["dev stopped"];
        assert_eq!(told("idle", steward("idle"), vec![]), news, "it was not told");
        assert_eq!(told("idle", steward("idle"), vec![(ago(40), "qa".into())]), news, "of another agent");
        assert_eq!(told("idle", steward("idle"), vec![(ago(90), "dev".into())]), news, "of an earlier turn");
        assert_eq!(told("idle", steward("exited"), heard()), news, "no steward to settle it");
        assert_eq!(run("idle", steward("idle"), heard(), 35, Value::Null), news, "it had only answered a question");
        let limits = json!({"codex": {"reached": true}});
        assert_eq!(run("idle", steward("idle"), heard(), 10, limits), news, "its plan has no more to give");
        let mut paused = steward("idle");
        paused["fix"] = json!({"budget": "*"});
        assert_eq!(told("idle", paused, heard()), news, "its messages wait for tomorrow");
        assert_eq!(told("exited", steward("idle"), heard()), news, "it ended");
        let mut own = steward("idle");
        own["since_s"] = json!(30);
        assert_eq!(told("working", own, vec![]), ["steward stopped"]);
    }

    #[test]
    fn a_stopped_agent_is_needs_you() {
        let _env = lock(&ENV);
        let tmp = Temp::new();
        let (bar, _, _home) = bar(&tmp, "exited");
        let ended = (now() - jiff::SignedDuration::from_secs(30)).as_millisecond();
        let built =
            json!({"panes": [{"role": "solo", "state": "exited", "address": "w1", "since_s": 30, "ended_ms": ended}]});
        let teams: Teams = vec![("t".to_string(), built, BTreeMap::new())];
        assert!(poll(&bar, &teams, &json!({"notify": {"needs_you": false}})).is_empty());
        let sent = poll(&bar, &teams, &json!({"notify": {"finished": false}}));
        assert_eq!((sent.len(), &sent[0]["kind"]), (1, &json!("needs_you")), "{sent:?}");
        assert_eq!(attention::kind_of(text(&sent[0], "key")), "waiting");
    }

    #[test]
    fn a_paused_agent_says_what_still_fails() {
        let _env = lock(&ENV);
        let body = |fix: Value| {
            let tmp = Temp::new();
            let (bar, _, _home) = bar(&tmp, "idle");
            let built =
                json!({"panes": [{"role": "solo", "state": "idle", "paused_by_fix": true, "since_s": 60, "fix": fix}]});
            let teams: Teams = vec![("t".to_string(), built, BTreeMap::new())];
            let shown = bar.panel(&teams, &json!({}), &[])["teams"][0]["items"][0]["text"].clone();
            (poll(&bar, &teams, &json!({}))[0]["body"].clone(), shown)
        };
        let why = "test_retry_backoff still fails.";
        assert_eq!(
            body(json!({"text": "No progress.", "why": why})),
            (json!("Assieme’s fix didn’t work: test_retry_backoff still fails. Give it a hint."), json!(why))
        );
        assert_eq!(
            body(json!({"text": "No progress."})),
            (json!("Assieme’s fix didn’t work. Give it a hint."), json!("No progress."))
        );
    }

    #[test]
    fn a_schedule_that_did_not_start_is_told_once() {
        let _env = lock(&ENV);
        let tmp = Temp::new();
        let (bar, _, _home) = bar(&tmp, "idle");
        let save = |seen: Value| {
            let last = json!({"at": "2026-12-21T07:00:00Z", "result": "failed", "detail": "A team was already running in shop-api.", "seen": seen});
            let s = json!([{"id": "s1", "name": "Update dependencies", "team": "deps", "last": last}]);
            quiet::write_json(&quiet::path(&["schedules.json"]), &s).unwrap();
        };
        save(json!(false));
        *lock(&bar.polled) = Some(status::now_utc()); // the app is watching
        assert!(poll(&bar, &vec![], &json!({"notify": {"needs_you": false}})).is_empty());
        let sent = poll(&bar, &vec![], &json!({}));
        assert_eq!(sent.len(), 1, "{sent:?}");
        let e = &sent[0];
        assert_eq!(
            (text(e, "key"), text(e, "title"), text(e, "body"), text(e, "view")),
            (
                "sched|s1|2026-12-21T07:00:00Z",
                "Update dependencies didn’t start",
                "A team was already running in shop-api.",
                "schedules"
            )
        );
        assert_eq!(attention::kind_of(text(e, "key")), "waiting");
        assert!(poll(&bar, &vec![], &json!({})).is_empty(), "once");
        std::fs::remove_file(&bar.store).unwrap();
        save(json!(true));
        assert!(poll(&bar, &vec![], &json!({})).is_empty(), "seen in Scheduled runs");
    }
}
