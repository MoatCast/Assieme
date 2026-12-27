//! Which agents ran, in which conversation, and which were cut off by a restart, a crash or a quit, or stopped by the
//! person: `conversations.json` in the state folder, so a team can return to its own conversations, also days later.
//!
//! The file is changed under a file lock, as the command line stops teams from its own process. Git, log searches and
//! calls into other modules never happen under that lock. `holds` takes none: `fixes` and `budget` call it under
//! their own.
use crate::panes;
use crate::prelude::*;
use crate::util::{lock, text};
use crate::{adapters, fixes, ladder, preset, quiet, team, worktree};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

const DAY_MS: i64 = 86_400_000;
/// Prompts kept per terminal: the newest few, as other conversations can prompt there too.
const PROMPTS_KEEP: usize = 8;
/// A conversation's log can appear a little after its first prompt.
const LOG_WAIT_MS: i64 = 120_000;
/// How the core ends a terminal nobody stopped.
const CUT_OFF: [&str; 4] = ["server_stop", "host_shutdown", "stopped_by_restart", "holder_lost"];
/// `Entry::cut` of an agent the person stopped: it can return, but Assieme does not offer it as cut off.
const STOPPED: &str = "stopped";

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Cause {
    MacRestart,
    Quit,
    Unexpected,
}

/// What kept an agent from returning.
#[derive(Serialize, Deserialize, Clone, Copy, Default, PartialEq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    Conversation,
    Branch,
    Copy,
    #[default]
    Start,
}

/// A copy left on another branch, which Assieme can put back on the agent's own.
#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
#[serde(default)]
pub struct Switch {
    /// Empty on no branch.
    pub now: String,
    pub own: String,
    /// The commits made there, which stay.
    pub commits: u32,
}

/// Why an agent couldn't return. Every field has a default: a record that can't be read loses each conversation in it.
#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
#[serde(default)]
pub struct Problem {
    pub text: String,
    pub why: Why,
    /// Start it fresh helps; else Try again.
    pub fresh: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub switch: Option<Switch>,
}

#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
#[serde(default)]
pub struct Entry {
    pub kind: String,
    pub folder: String,
    pub address: String,
    pub created_ms: u64,
    pub container: bool,
    pub briefed: bool,
    /// The pane's state, as in panes.rs.
    pub state: String,
    /// When `state` last changed.
    pub state_ms: i64,
    pub session: Option<String>,
    /// The core's end reason, "gone" when it has no record, or "stopped" by the person; None: it runs.
    pub cut: Option<String>,
    pub problem: Option<Problem>,
    /// Its copy had unsaved changes when it was cut off, or at the last try.
    pub unsaved: bool,
    /// When it last returned, or last failed to; 0: never.
    pub back_ms: i64,
    /// When the person's stop began, until its end is seen: this brain may die or get no answer in between. 0: none.
    pub stop_ms: i64,
    /// The version of `practices.toml` whose lines its conversation holds; 0: from before this was recorded.
    pub practices: u32,
}

impl Entry {
    /// The person stopped it: it was not cut off.
    pub fn stopped(&self) -> bool {
        self.cut.as_deref() == Some(STOPPED)
    }

    /// Nobody stopped it.
    pub fn cut_off(&self) -> bool {
        self.cut.is_some() && !self.stopped()
    }

    fn held(&self, as_of_ms: i64) -> bool {
        !self.stopped() && (self.cut.is_some() || self.back_ms >= as_of_ms)
    }
}

/// One team's run. `cause` is None until settled, and until then no agent that was cut off can return.
#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
#[serde(default)]
pub struct Run {
    pub run: String,
    pub boot: Option<String>,
    pub cause: Option<Cause>,
    pub roles: BTreeMap<String, Entry>,
}

impl Run {
    /// Whether this agent of the run can be brought back now.
    pub fn returns(&self, e: &Entry) -> bool {
        e.stopped() || e.cut_off() && self.cause.is_some()
    }

    fn offered(&self) -> bool {
        self.roles.values().any(|e| self.returns(e))
    }
}

#[derive(Serialize, Deserialize, Clone, Default, PartialEq)]
#[serde(default)]
struct Record {
    boot_id: Option<String>,
    teams: BTreeMap<String, Run>,
    /// Each terminal's conversations as its prompts named them, oldest first: (when, id).
    prompts: BTreeMap<String, Vec<(u64, String)>>,
    /// Terminals Assieme stopped in the last day: a list read before the stop still has them live.
    ended: Vec<(String, i64)>,
    /// When the person last stopped each team, for a day: also from the command line, a process of its own.
    stops: BTreeMap<String, i64>,
}

/// Where Claude Code and Codex keep their logs.
pub struct Dirs<'a> {
    pub claude: &'a Path,
    pub codex: &'a Path,
}

/// The time just before the terminals were listed, and the Mac's boot id.
pub struct Now<'a> {
    pub ms: i64,
    pub boot: Option<&'a str>,
}

/// The brain has started and has not looked yet: an agent that isn't live may have been cut off.
static UNSEEN: AtomicBool = AtomicBool::new(false);
/// (team, role) being started again now, and by which [`Bringing`].
static BRINGING: Mutex<BTreeMap<(String, String), u64>> = Mutex::new(BTreeMap::new());
/// A stop that failed: an agent that still runs this long after it was not stopped.
const STOP_MS: i64 = 60_000;
/// (terminal, conversation) that stayed without a log of the agent's own: each search walks all Codex logs.
static REFUSED: Mutex<BTreeSet<(String, String)>> = Mutex::new(BTreeSet::new());

/// The brain has just started: its next look settles what was cut off while no brain ran.
#[doc(hidden)]
pub fn forget_look() {
    UNSEEN.store(true, Ordering::SeqCst);
    lock(&REFUSED).clear();
}

fn clock() -> i64 {
    Timestamp::now().as_millisecond()
}

fn read() -> Record {
    let bytes = std::fs::read(quiet::path(&["conversations.json"])).unwrap_or_default();
    serde_json::from_slice(&bytes).unwrap_or_default()
}

/// Reads the record, lets `edit` change it and writes it back when its value changed, under its lock.
fn update<T>(edit: impl FnOnce(&mut Record) -> T) -> T {
    let _lock = quiet::lock_file("conversations.lock")
        .inspect_err(|e| eprintln!("brain: no lock for conversations.json ({e})"));
    let mut rec = read();
    let before = rec.clone();
    let out = edit(&mut rec);
    if rec != before {
        let bytes = serde_json::to_vec(&rec).unwrap_or_default();
        if let Err(e) = assieme_core::paths::write_atomic_private(&quiet::path(&["conversations.json"]), &bytes) {
            eprintln!("brain: conversations.json wasn't saved ({e})");
        }
    }
    out
}

/// A live terminal of a team, with what had to be asked outside the lock.
struct Seen<'a> {
    team: &'a str,
    role: &'a str,
    address: &'a str,
    created_ms: u64,
    run: &'a str,
    row: &'a Value,
    pane: Option<&'a Value>,
    /// Assieme still has its message: it was cut off again before it took it.
    owes: bool,
    /// A newer conversation of its own.
    session: Option<String>,
}

impl Seen<'_> {
    /// The conversation it was started in, when Assieme chose it.
    fn label(&self) -> Option<String> {
        self.row["labels"][team::SESSION].as_str().filter(|s| !s.is_empty()).map(String::from)
    }

    fn is(&self, e: &Entry) -> bool {
        e.address == self.address && e.created_ms == self.created_ms
    }

    /// What this look says of the agent.
    fn fill(&self, e: &mut Entry, now: i64) {
        if !self.is(e) {
            // shortcut: a conversation continued in a terminal with no entry before counts as old, and is told the
            // rules once more; the version would have to be on the terminal to know better
            let practices = if resumed(self.row) { e.practices } else { *preset::PRACTICES_VERSION };
            *e = Entry { address: self.address.into(), created_ms: self.created_ms, practices, ..Entry::default() };
            e.session = self.label();
        }
        let label = |k: &str| text(&self.row["labels"], k);
        let pane = self.pane.unwrap_or(&Value::Null);
        e.kind = [text(pane, "agent"), label(team::KIND), "claude"].into_iter().find(|k| !k.is_empty()).unwrap().into();
        e.folder = text(self.row, "cwd").into();
        e.container = panes::program(&self.row["argv"]) == "docker";
        e.briefed = self.owes || pane["briefed"].as_bool().unwrap_or_else(|| label(team::BRIEFED) == "1");
        let state = if self.owes { panes::WORKING } else { text(pane, "state") };
        if !state.is_empty() && e.state != state {
            (e.state, e.state_ms) = (state.into(), now);
        }
        if self.session.is_some() {
            e.session = self.session.clone();
        }
        if now - e.stop_ms > STOP_MS {
            e.stop_ms = 0;
        }
    }
}

/// Whether a terminal's agent went on with an earlier conversation, as its command says.
pub(crate) fn resumed(row: &Value) -> bool {
    let argv = row["argv"].as_array().into_iter().flatten();
    argv.filter_map(Value::as_str).any(|a| ["--resume", "--continue", "resume"].contains(&a))
}

/// The newest conversation prompted in this terminal that is the agent's own, unless it is the one recorded.
fn newer_session(rec: &Record, s: &Seen, dirs: &Dirs, now: i64) -> Option<String> {
    let e = rec.teams.get(s.team).and_then(|r| r.roles.get(s.role)).filter(|e| s.is(e));
    let known = e.map_or_else(|| s.label(), |e| e.session.clone());
    let (kind, folder) = (text(&s.row["labels"], team::KIND), text(s.row, "cwd"));
    for (at, id) in rec.prompts.get(s.address)?.iter().rev().filter(|(at, _)| *at >= s.created_ms) {
        if known.as_ref() == Some(id) {
            return None;
        }
        let asked = (s.address.to_string(), id.clone());
        if lock(&REFUSED).contains(&asked) {
            continue;
        }
        if own_log(dirs, if kind.is_empty() { "claude" } else { kind }, folder, id) {
            return Some(id.clone());
        }
        if now - *at as i64 >= LOG_WAIT_MS {
            lock(&REFUSED).insert(asked);
        }
    }
    None
}

/// What the brain's loop does with each list of terminals that the core answered: records the agents that run, and
/// decides which of the others were cut off.
pub fn look(
    rt: &Runtime,
    rows: &[Value],
    views: &BTreeMap<String, Value>,
    scheduled: &BTreeSet<String>,
    dirs: &Dirs,
    now: &Now,
) {
    let first = UNSEEN.load(Ordering::SeqCst);
    let before = read();
    let seen: Vec<Seen> = rows
        .iter()
        .filter(|r| r["state"] == "live")
        .filter_map(|row| {
            let l = &row["labels"];
            let (team, role, address) = (text(l, team::TEAM), text(l, team::ROLE), text(row, "address"));
            let ours = !team.is_empty() && !role.is_empty() && !address.contains('/');
            if !ours || scheduled.contains(team) || ladder::staged(text(row, "cwd")) {
                return None;
            }
            let panes = views.get(team).and_then(|v| v["panes"].as_array());
            let pane = panes.and_then(|p| p.iter().find(|p| p["address"] == row["address"]));
            let created_ms = row["created_ms"].as_u64().unwrap_or(0);
            let owes = team::owes_message(rt, address);
            let mut s =
                Seen { team, role, address, created_ms, run: text(l, team::RUN), row, pane, owes, session: None };
            s.session = newer_session(&before, &s, dirs, now.ms);
            Some(s)
        })
        .collect();
    let (cut, found, left) = update(|rec| decide(rec, rows, &seen, scheduled, now, first));
    for (team, role) in left {
        crate::live::record(crate::live::Record {
            action: "ended",
            agent: &role,
            reason: "Nobody stopped it. Its branch and files stay.",
            team: Some(&team),
            by: "agent",
            ..Default::default()
        });
    }
    UNSEEN.store(false, Ordering::SeqCst);
    cut.into_iter().for_each(note_unsaved);
    // the brain stopped while it brought these back: they run, and are not brought back twice
    for s in found.into_iter().map(|i| &seen[i]) {
        returned(s.team, s.role, s.address, s.created_ms, s.label());
    }
}

type Cut = (String, String, String);

/// The look's rules, on the record as it is now. Returns the agents just cut off (team, role, folder), which of `seen`
/// were cut off yet run, and the agents that ended by themselves (team, role).
fn decide(
    rec: &mut Record,
    rows: &[Value],
    seen: &[Seen],
    scheduled: &BTreeSet<String>,
    now: &Now,
    first: bool,
) -> (Vec<Cut>, Vec<usize>, Vec<(String, String)>) {
    let (bringing, stopping) = (lock(&BRINGING).clone(), lock(&STOPPING).clone());
    // this list is older than what was done to these, or is being done
    let kept = |team: &str, role: &str, e: &Entry| {
        e.back_ms >= now.ms
            || bringing.contains_key(&(team.to_string(), role.to_string()))
            || stopping.contains(&e.address)
    };
    let (mut cut, mut found, mut left) = (vec![], vec![], vec![]);
    rec.teams.retain(|t, _| !scheduled.contains(t));
    rec.ended.retain(|(_, at)| now.ms - at < DAY_MS);
    rec.stops.retain(|_, at| now.ms - *at < DAY_MS);
    rec.prompts.retain(|a, p| {
        rows.iter().any(|r| r["address"] == a.as_str())
            || p.last().is_some_and(|(at, _)| now.ms - (*at as i64) < DAY_MS)
    });
    let ended = rec.ended.clone();
    let stopped = |s: &Seen| ended.iter().any(|(a, at)| a == s.address && *at >= s.created_ms as i64);
    let live: Vec<(usize, &Seen)> = seen.iter().enumerate().filter(|(_, s)| !stopped(s)).collect();
    let mut runs: BTreeMap<&str, &Seen> = BTreeMap::new();
    for (_, s) in &live {
        if runs.get(s.team).is_none_or(|r| r.created_ms < s.created_ms) {
            runs.insert(s.team, s);
        }
    }
    for (team, newest) in &runs {
        let r = rec.teams.entry(team.to_string()).or_default();
        if r.run != newest.run && !r.roles.iter().any(|(role, e)| kept(team, role, e)) {
            *r = Run { run: newest.run.into(), ..Run::default() };
        }
        for (i, s) in live.iter().filter(|(_, s)| s.team == *team && s.run == r.run) {
            match r.roles.get(s.role) {
                Some(e) if kept(team, s.role, e) => {}
                Some(e) if e.cut.is_some() => found.push(*i),
                _ => s.fill(r.roles.entry(s.role.into()).or_default(), now.ms),
            }
        }
    }
    for (team, r) in &mut rec.teams {
        let mut just_cut = false;
        r.roles.retain(|role, e| {
            let runs = live.iter().any(|(_, s)| s.team == team && s.role == role && s.is(e));
            if e.cut.is_some() || runs || kept(team, role, e) {
                return true;
            }
            if e.stop_ms > 0 {
                e.cut = Some(STOPPED.into());
                cut.push((team.clone(), role.clone(), e.folder.clone()));
                return true;
            }
            let row = rows.iter().find(|r| r["address"] == e.address.as_str() && r["created_ms"] == e.created_ms);
            e.cut = match row {
                Some(row) => {
                    CUT_OFF.iter().find(|c| row["state"] != "live" && row["reason"] == **c).map(|c| c.to_string())
                }
                // the core forgets after a day; while the brain runs, only a person removes a record
                None => first.then(|| "gone".into()),
            };
            if e.cut.is_some() {
                just_cut = true;
                cut.push((team.clone(), role.clone(), e.folder.clone()));
            } else if row.is_some_and(|r| r["state"] != "live") {
                left.push((team.clone(), role.clone())); // Assieme's own ends have no entry any more (`ended`)
            }
            e.cut.is_some()
        });
        if just_cut {
            r.cause = None;
        }
        // One look later, so that quitting in order to restart reads as a restart when this brain saw the stop.
        if r.cause.is_none() && (first || !just_cut) && r.roles.values().any(Entry::cut_off) {
            let rebooted = matches!((now.boot, r.boot.as_deref()), (Some(a), Some(b)) if a != b);
            let quit = r.roles.values().any(|e| e.cut.as_deref() == Some("server_stop"));
            r.cause = Some(match (rebooted, quit) {
                (true, _) => Cause::MacRestart,
                (_, true) => Cause::Quit,
                _ => Cause::Unexpected,
            });
        }
        if let (Some(boot), true) = (now.boot, runs.get(team.as_str()).is_some_and(|s| s.run == r.run)) {
            r.boot = Some(boot.into());
        }
    }
    rec.teams.retain(|_, r| !r.roles.is_empty());
    if let Some(boot) = now.boot {
        rec.boot_id = Some(boot.into());
    }
    (cut, found, left)
}

fn entry<'a>(rec: &'a mut Record, team: &str, role: &str) -> Option<&'a mut Entry> {
    rec.teams.get_mut(team)?.roles.get_mut(role)
}

fn edit_cut(team: &str, role: &str, edit: impl FnOnce(&mut Entry)) {
    update(|rec| entry(rec, team, role).filter(|e| e.cut.is_some()).map(edit));
}

/// Reads whether the copy of an agent that no longer runs has unsaved changes.
fn note_unsaved((team, role, folder): Cut) {
    let dirty = unsaved(&folder);
    edit_cut(&team, &role, |e| e.unsaved = dirty);
}

/// Whether the copy has unsaved changes; one that can't be read reads as none.
fn unsaved(folder: &str) -> bool {
    worktree::git_within(folder, &["status", "--porcelain"], Duration::from_secs(5))
        .is_ok_and(|o| o.status.success() && !o.stdout.is_empty())
}

/// A prompt in a terminal names the conversation it went to.
pub fn prompted(address: &str, session: &str, at_ms: u64) {
    if address.is_empty() || address.contains('/') || session.is_empty() {
        return; // another machine's terminal
    }
    update(|rec| {
        let p = rec.prompts.entry(address.into()).or_default();
        if p.last().is_none_or(|(_, id)| id != session) {
            p.push((at_ms, session.into()));
            p.drain(..p.len().saturating_sub(PROMPTS_KEEP));
        }
    });
}

/// The terminals Assieme is stopping now.
static STOPPING: Mutex<Vec<String>> = Mutex::new(vec![]);

/// Held while a terminal is being stopped, until `ended` or `stopped` has recorded it or the stop has failed.
pub(crate) struct Stopping(String);

pub(crate) fn stopping(address: &str) -> Stopping {
    lock(&STOPPING).push(address.into());
    Stopping(address.into())
}

impl Drop for Stopping {
    fn drop(&mut self) {
        let mut all = lock(&STOPPING);
        if let Some(i) = all.iter().position(|a| *a == self.0) {
            all.remove(i);
        }
    }
}

/// The person's stop of the agent in this terminal begins.
pub(crate) fn stop_begins(address: &str) {
    update(|rec| {
        let all = rec.teams.values_mut().flat_map(|r| r.roles.values_mut());
        all.filter(|e| e.address == address && e.cut.is_none()).for_each(|e| e.stop_ms = clock());
    });
}

/// The person stops this team: none of its agents that is about to start again may do so.
pub fn stop_asked(team: &str) {
    update(|rec| rec.stops.insert(team.into(), clock()));
}

pub(crate) fn stopped_since(team: &str, ms: i64) -> bool {
    read().stops.get(team).is_some_and(|at| *at > ms)
}

/// Whether the end of the terminal at an address, at that time (ms), is Assieme's doing and not a crash.
pub(crate) fn stopped_by_assieme() -> impl Fn(&str, i64) -> bool {
    let now = lock(&STOPPING).clone(); // before the record: one that has gone from here is in it
    let ended = read().ended;
    move |address, ended_ms| {
        now.iter().any(|a| a == address) || ended.iter().any(|(a, at)| a == address && *at >= ended_ms)
    }
}

/// Assieme ended this terminal for a restart, a removal or an undo: its agent was not cut off, and has no record.
pub fn ended(address: &str) {
    if address.contains('/') {
        return;
    }
    update(|rec| {
        for r in rec.teams.values_mut() {
            // ids repeat when a core lost its state: one already cut off ran in an earlier terminal
            r.roles.retain(|_, e| e.address != address || e.cut.is_some());
        }
        rec.teams.retain(|_, r| !r.roles.is_empty());
        rec.ended.push((address.into(), clock()));
    });
}

/// The person stopped the agent in this terminal: like `ended`, but it can still return to its conversation.
pub fn stopped(address: &str) {
    if address.contains('/') {
        return;
    }
    let mut found: Vec<Cut> = vec![];
    update(|rec| {
        for (team, r) in &mut rec.teams {
            for (role, e) in r.roles.iter_mut().filter(|(_, e)| e.address == address && e.cut.is_none()) {
                e.cut = Some(STOPPED.into());
                found.push((team.clone(), role.clone(), e.folder.clone()));
            }
        }
        rec.ended.push((address.into(), clock()));
    });
    found.into_iter().for_each(note_unsaved);
}

/// The person leaves this team, or this one agent, stopped: no offer any more, but it can still be brought back.
pub fn leave(team: &str, role: Option<&str>) {
    update(|rec| {
        let roles = rec.teams.get_mut(team).into_iter().flat_map(|r| &mut r.roles);
        for (_, e) in roles.filter(|(name, e)| e.cut.is_some() && role.is_none_or(|x| x == name.as_str())) {
            (e.cut, e.problem) = (Some(STOPPED.into()), None);
        }
    });
}

/// No record of this team, or this one agent, any more. One that runs is recorded again at the next look.
pub fn withdraw(team: &str, role: Option<&str>) {
    update(|rec| {
        if let Some(r) = rec.teams.get_mut(team) {
            r.roles.retain(|name, _| role.is_some_and(|x| x != name));
        }
        rec.teams.retain(|_, r| !r.roles.is_empty());
    });
}

/// Agents being started again: no look changes their entries until each is `returned`, gets its problem, or this drops.
pub struct Bringing(u64);

impl Drop for Bringing {
    fn drop(&mut self) {
        lock(&BRINGING).retain(|_, id| *id != self.0);
    }
}

/// None while another start of one of these agents runs: two would put two programs in one copy.
pub fn bringing(team: &str, roles: &[String]) -> Option<Bringing> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let keys: Vec<(String, String)> = roles.iter().map(|r| (team.to_string(), r.clone())).collect();
    let mut all = lock(&BRINGING);
    if keys.iter().any(|k| all.contains_key(k)) {
        return None;
    }
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    all.extend(keys.into_iter().map(|k| (k, id)));
    Some(Bringing(id))
}

/// The agent runs again at `address`, in conversation `session` (None: a new one, not known yet), with its pause and
/// the notes held for it.
pub fn returned(team: &str, role: &str, address: &str, created_ms: u64, session: Option<String>) {
    // moved first, while the entry still says cut off: no clean-up comes in between
    if let Some(old) = read().teams.remove(team).and_then(|mut r| r.roles.remove(role)).map(|e| e.address) {
        fixes::moved(team, role, address);
        quiet::moved(team, role, &old, address, Some(created_ms), None);
    }
    update(|rec| {
        // stopped again before its return was recorded
        let stopped = rec.ended.iter().any(|(a, at)| a == address && *at >= created_ms as i64);
        if let Some(e) = entry(rec, team, role) {
            let cut = stopped.then(|| STOPPED.into());
            (e.cut, e.problem, e.address, e.created_ms) = (cut, None, address.into(), created_ms);
            (e.back_ms, e.session, e.stop_ms) = (clock(), session, 0);
        }
    });
    lock(&BRINGING).remove(&(team.into(), role.into()));
}

/// Its conversation has, or is about to get, the rules of this version.
pub(crate) fn has_present_rules(team: &str, role: &str) {
    update(|rec| {
        if let Some(e) = entry(rec, team, role) {
            e.practices = *preset::PRACTICES_VERSION;
        }
    });
}

/// Whether clean-ups must leave this agent alone: it is cut off, it returned after `as_of_ms` (when the caller's view
/// was read), or this brain has not looked yet. Takes no lock: `fixes` and `budget` ask under their own.
pub fn holds(team: &str, role: &str, as_of_ms: i64) -> bool {
    UNSEEN.load(Ordering::SeqCst)
        || read().teams.get(team).and_then(|r| r.roles.get(role)).is_some_and(|e| e.held(as_of_ms))
}

/// [`holds`] for a held note: by its `team` and `role`, else by `to`, an address. An agent's own note may name its
/// receiver by terminal name, but then it carries both.
pub fn holds_note(note: &Value, as_of_ms: i64) -> bool {
    match (note["team"].as_str(), note["role"].as_str()) {
        (Some(team), Some(role)) => holds(team, role, as_of_ms),
        _ => {
            UNSEEN.load(Ordering::SeqCst)
                || read()
                    .teams
                    .values()
                    .flat_map(|r| r.roles.values())
                    .any(|e| note["to"] == e.address.as_str() && e.held(as_of_ms))
        }
    }
}

/// The team's run, while at least one of its agents can be brought back.
pub fn run_of(team: &str) -> Option<Run> {
    read().teams.remove(team).filter(Run::offered)
}

/// What is known of this agent, also while it runs, and the run it is of.
pub(crate) fn known(team: &str, role: &str) -> Option<(String, Entry)> {
    let mut r = read().teams.remove(team)?;
    r.roles.remove(role).map(|e| (r.run, e))
}

/// Every team with at least one agent to bring back.
pub fn offers() -> Vec<(String, Run)> {
    read().teams.into_iter().filter(|(_, r)| r.offered()).collect()
}

/// Why this agent couldn't return; None clears it. Whether its copy has unsaved changes is read again.
pub fn set_problem(team: &str, role: &str, p: Option<Problem>) {
    if let Some(folder) = run_of(team).and_then(|mut r| r.roles.remove(role)).map(|e| e.folder) {
        let dirty = unsaved(&folder);
        // a look that listed the terminals before this leaves the row alone
        edit_cut(team, role, |e| (e.problem, e.unsaved, e.back_ms) = (p, dirty, clock()));
    }
    lock(&BRINGING).remove(&(team.into(), role.into()));
}

/// The conversation's own log: not a Codex subagent's.
fn log(dirs: &Dirs, kind: &str, folder: &str, session: &str) -> Option<PathBuf> {
    if session.is_empty() || session.contains('/') {
        return None;
    }
    match kind {
        "claude" => {
            let project = adapters::claude_project_name(&quiet::real(folder));
            Some(dirs.claude.join(project).join(format!("{session}.jsonl"))).filter(|p| p.is_file())
        }
        "codex" => adapters::glob_deep(dirs.codex).into_iter().find(|p| {
            p.file_name().is_some_and(|n| n.to_string_lossy().ends_with(&format!("-{session}.jsonl")))
                && first_row(p).is_some_and(|row| !ladder::subagent_log(p, &[row]))
        }),
        "cursor" => Some(adapters::grok_sessions().join(session).join("meta.json")).filter(|p| p.is_file()),
        _ => None,
    }
}

fn first_row(log: &Path) -> Option<Map<String, Value>> {
    adapters::rows_iter(log).ok()?.next()
}

/// Whether this is a conversation the agent itself holds in its folder: asked before an id is recorded. One an agent
/// runs for itself (`claude -p`, `codex exec`) is not.
pub fn own_log(dirs: &Dirs, kind: &str, folder: &str, session: &str) -> bool {
    let Some(path) = log(dirs, kind, folder, session) else { return false };
    if kind == "cursor" {
        let meta = quiet::read_json(&path, Value::Null);
        let mut folders = meta["workspacePaths"].as_array().into_iter().flatten().filter_map(Value::as_str);
        return folders.any(|f| quiet::real(f) == quiet::real(folder));
    }
    if kind == "claude" {
        let entry = adapters::rows_iter(&path).ok().and_then(|mut rows| rows.find_map(|mut r| r.remove("entrypoint")));
        return entry != Some(json!("sdk-cli"));
    }
    let meta = first_row(&path).and_then(|mut r| r.remove("payload")).unwrap_or_default();
    let source = &meta["source"];
    quiet::real(text(&meta, "cwd")) == quiet::real(folder) && *source != "exec" && source["subagent"].is_null()
}

/// Whether the conversation can be opened: asked before a recorded id is resumed. One brought in from elsewhere still
/// names its old folder.
pub fn has_log(dirs: &Dirs, kind: &str, folder: &str, session: &str) -> bool {
    log(dirs, kind, folder, session).is_some()
}

#[cfg(test)]
mod grok_tests {
    use super::*;

    #[test]
    fn grok_build_conversations_are_found_by_id_and_folder() {
        let _env = lock(&crate::testkit::ENV);
        let t = crate::testkit::Temp::new();
        // SAFETY: under ENV
        unsafe { std::env::set_var("HOME", &t.0) };
        let folder = t.0.join("copy");
        let dir = t.0.join(".grok/agent-host/sessions/c1fad17f");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(dir.join("meta.json"), json!({"workspacePaths": [folder]}).to_string()).unwrap();
        let dirs = Dirs { claude: &t.0, codex: &t.0 };
        let folder = folder.to_string_lossy();
        assert!(has_log(&dirs, "cursor", &folder, "c1fad17f") && own_log(&dirs, "cursor", &folder, "c1fad17f"));
        assert!(!own_log(&dirs, "cursor", "/elsewhere", "c1fad17f"), "another folder's conversation");
        assert!(!has_log(&dirs, "cursor", &folder, "other") && !has_log(&dirs, "cursor", &folder, "../x"));
    }
}
