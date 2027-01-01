//! The Team tab: who wakes whom, what needs you, what could be saved and today's spend.
//!
//! Nothing is detected here. Cards come from `panes::view` (so the same advice as the command line), counts from
//! `report::aggregate` run on one team's sessions, and notes from `quiet`. Polling must stay cheap: only the brain's
//! tick reads whole logs (`Today`); `build` uses the copy it left.
use crate::panes::NEEDS_YOU;
use crate::prelude::*;
use crate::quiet::real_opt as real;
use crate::server::arg;
use crate::util::{self, lock, text};
use crate::{
    activity, adapters, agenttools, budget, comeback, fixes, improve, limits, live, newteam, panes, prompts, quiet,
    report,
};
use crate::{settings, status, tasks, team};
use jiff::tz::TimeZone;
use serde_json::json;
use std::cell::RefCell;

mod auto;
mod found;
mod handlers;
mod view;
use auto::*;
use found::*;
pub use found::{asks_first, assieme_cwds, found_groups, guard_folders, is_own_cwd, is_own_session, note_folders};
pub(crate) use view::stopped_at;
use view::*;
pub use view::{Today, groups, team_report};

const GROUPS_ABOVE: usize = 8; // agents; above this the map draws groups
const REFRESH_S: f64 = 120.0;
const RECENT_TEAMS: usize = 10; // the no-team screen and the This Mac menu show a few
// fixes, and what a start did; what the person did is in Activity
const DONE_FOR_YOU: [&str; 6] = ["nudge", "compact", "tell", "quiet", "start_copies", "start_rules"];
const WORDS: [&str; 11] = ["No", "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine", "Ten"];
pub const KIND_NAMES: [(&str, &str); 2] = [("claude", "Claude"), ("codex", "Codex")]; // the kinds whose logs carry plan limits
const DONE_ROWS: usize = 50; // fix rows sent with the map: Team overview shows 3, an agent's panel shows its own

/// A pane waiting for the person: its state, a pause after a fix (which usually reads idle), or a fix that asks first.
pub fn needs_you(p: &Value) -> bool {
    NEEDS_YOU.iter().any(|s| p["state"] == *s) || p["paused_by_fix"] == true || p["asks_fix"] == true
}

/// `needs_you`, or the first agent of a pause at a daily limit that still asks the person. The menu bar counts that pause
/// from the budget's own question, and so asks `needs_you`.
pub fn waits_for_you(p: &Value) -> bool {
    needs_you(p) || (!p["fix"]["budget"].is_null() && p["fix"]["asks"] == true)
}

/// Whose work an agent is reading: a reviewer at work, in a turn that agent's message started.
fn reads(p: &Value) -> Option<&str> {
    (p["kind"] == "reviewer" && p["state"] == panes::WORKING).then(|| p["turn_by"].as_str())?
}

/// The reviewer whose current turn a message from `role` started; None when Assieme can't tell.
pub(crate) fn reading(panes: &[Value], role: &str) -> Option<String> {
    panes.iter().find(|p| reads(p) == Some(role)).map(|p| text(p, "role").to_string())
}

fn midnight(now: Timestamp) -> Timestamp {
    local(now).start_of_day().map_or(now, |z| z.timestamp())
}

fn objects(v: &Value, k: &str) -> Vec<Value> {
    v[k].as_array().cloned().unwrap_or_default()
}

/// Agents ("team/role") whose sign-in is being watched, so Sign in pressed twice restarts the agent once.
static SIGNIN_WATCHED: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// Ends a watch however its thread ends.
struct Unwatch(String);

impl Drop for Unwatch {
    fn drop(&mut self) {
        lock(&SIGNIN_WATCHED).remove(&self.0);
    }
}

/// A gap shorter than this between two busy stretches is drawn as one.
const SPAN_GAP_S: i64 = 120;

/// A message that waits for the person's text, as the app shows it. Its sender is named as it is named now.
fn waiting_note(n: &Value, rows: &[Value]) -> Value {
    let sender = rows.iter().find(|r| !n["caller"].is_null() && r["address"] == n["caller"]);
    let role = sender.map(|r| text(&r["labels"], team::ROLE)).filter(|r| !r.is_empty());
    let at = Timestamp::from_second(n["at"].as_f64().unwrap_or(0.0) as i64).map_or_else(|_| String::new(), panes::hhmm);
    json!({"from": role.unwrap_or(text(n, "from")), "text": n["text"], "at": at})
}

/// When the first live agent started, epoch ms; a row with no start time is left out. The window's "started at"
/// reads this, never now minus whole minutes, which moves a minute on its own.
fn started_ms(rows: &[Value]) -> Option<i64> {
    rows.iter().filter(|r| r["state"] == "live").filter_map(|r| r["created_ms"].as_i64()).filter(|m| *m != 0).min()
}

/// An Activity row's local day and minute, as epoch ms (rows carry no finer time).
fn row_ms(r: &Value) -> Option<i64> {
    let at = jiff::civil::DateTime::strptime("%Y-%m-%d %H:%M", format!("{} {}", text(r, "day"), text(r, "at"))).ok()?;
    Some(at.to_zoned_datetime(TimeZone::system()).ok()?.timestamp().as_millisecond())
}

/// The processes of the old agents (kind, folder) that are alone of their kind in their folder, and how many old agents
/// share theirs with another.
fn old_agents(procs: &[crate::bringover::Proc], olds: &[(String, String)]) -> (Vec<i32>, usize) {
    let (mut alone, mut shared) = (vec![], 0);
    for (kind, cwd) in olds {
        let mut here = procs.iter().filter(|p| p.kind == *kind && real(Some(p.cwd.as_str())).as_deref() == Some(cwd));
        match (here.next(), here.next()) {
            (Some(one), None) => alone.push(one.pid),
            (Some(_), Some(_)) => shared += 1,
            _ => {}
        }
    }
    (alone, shared)
}

/// The coding agent a found agent runs, as roles and processes name it; its log's own name is "claude-code".
fn kind_of(a: &status::Agent) -> &str {
    if a.source == "claude-code" { "claude" } else { &a.source }
}

/// The old agents of a bring-in that wait for the new ones to run: their kinds and folders, what the new ones are
/// called, and their project's folder as `setup::folder_save` left it.
struct Olds {
    team: String,
    group: String,
    roles: Vec<String>,
    /// (kind, folder)
    from: Vec<(String, String)>,
    /// Their processes as the bring-in found them: only these may be stopped, as hours later another session of the
    /// person's, or an agent of Assieme's, can be the only one in the folder.
    pids: BTreeSet<i32>,
    /// Their conversations' logs, each with its size when the new agent's copy was made; a Codex one has no copy.
    logs: Vec<(PathBuf, Option<u64>)>,
    saved: Saved,
}

/// Bring-ins whose old sessions stop later, by the old conversation's log, with the answer they gave: asked for again, no
/// second agent takes the conversation, and its copy isn't written over.
static BRINGING: Mutex<BTreeMap<PathBuf, Value>> = Mutex::new(BTreeMap::new());

/// An agent's log and its size now, for `Olds::logs`.
fn log_now(a: &status::Agent) -> (PathBuf, Option<u64>) {
    let size = || std::fs::metadata(&a.path).map_or(0, |m| m.len());
    (a.path.clone(), (kind_of(a) == "claude").then(size))
}

/// Ends its entries however the watch ends.
struct Brought(Vec<PathBuf>);

impl Drop for Brought {
    fn drop(&mut self) {
        let mut all = lock(&BRINGING);
        self.0.iter().for_each(|log| drop(all.remove(log)));
    }
}

impl Olds {
    fn row(&self, action: &str, title: &str, why: &str) {
        live::record(live::Record {
            action,
            agent: &self.group,
            reason: why,
            team: Some(&self.team),
            by: "assieme",
            extra: json!({"title": title}).as_object().cloned().unwrap_or_default(),
            ..Default::default()
        });
    }

    fn kept(&self, which: &str, why: &str) {
        self.row("bring_in_kept", &format!("Kept {which} of {} running", self.group), why);
    }

    fn agents(&self) -> &'static str {
        if self.from.len() == 1 { "the old agent" } else { "the old agents" }
    }

    fn names(&self) -> Vec<&str> {
        self.roles.iter().map(String::as_str).collect()
    }
}

/// How long a new agent may be away, as while its core starts again, before its old one is left running for good.
const NEW_AGENT_GONE: std::time::Duration = std::time::Duration::from_secs(if cfg!(test) { 2 } else { 60 });

/// A folder whose unsaved files are on `assieme/start`.
struct Saved {
    top: String,
    since: std::time::SystemTime,
    state: String,
    /// The files a save leaves out, as they may hold passwords or keys.
    private: Vec<String>,
}

impl Saved {
    fn save(top: &str) -> Result<Saved, BrainError> {
        let since = std::time::SystemTime::now();
        let left = crate::setup::folder_preview(top)?["left_out"].take();
        crate::setup::folder_save(top)?;
        // tools make these again, and no edit of the person's is in them
        let made = ["node_modules", ".venv", "venv", "__pycache__", ".DS_Store"];
        let private = |p: &&str| p.rsplit('/').next().is_some_and(|name| !made.contains(&name));
        let left = left.as_array().into_iter().flatten().filter_map(Value::as_str);
        let private = left.filter(private).map(String::from).collect();
        Ok(Saved { top: top.into(), since, state: Self::state(top), private })
    }

    /// The folder's commit and its unsaved files.
    fn state(top: &str) -> String {
        let git = |args: &[&str]| crate::worktree::git(top, args).map(|o| o.stdout).unwrap_or_default();
        let files = git(&["status", "--porcelain", "-z", "--no-renames", "--untracked-files=all"]);
        String::from_utf8_lossy(&[git(&["rev-parse", "HEAD"]), files].join(&0)).into_owned()
    }

    /// Whether a file changed, or a commit was made, since the save began.
    fn changed(&self) -> bool {
        let now = Self::state(&self.top);
        let newer = |f: &str| {
            let at = Path::new(&self.top).join(f).symlink_metadata().and_then(|m| m.modified());
            at.is_ok_and(|at| at > self.since)
        };
        now != self.state || now.split('\0').skip(1).filter_map(|e| e.get(3..)).any(newer)
    }
}

/// Asks these programs to stop, and says whether every one has ended within 10 seconds.
fn end_all(pids: &BTreeSet<i32>) -> bool {
    pids.iter().for_each(|p| unsafe { _ = libc::kill(*p, libc::SIGTERM) });
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        if pids.iter().all(|p| unsafe { libc::kill(*p, 0) } != 0) {
            return true;
        }
        if std::time::Instant::now() > until {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// The person's own agents usually share their folder's name with Assieme's team there. While that team is stopped both
/// are listed, so theirs gets another name.
fn beside_stopped<T>(groups: &mut [(String, T)], rows: &[Value]) {
    for (name, _) in groups {
        let mut ours = rows.iter().filter(|r| r["labels"][team::TEAM] == name.as_str()).peekable();
        if ours.peek().is_some() && ours.all(|r| r["state"] != "live") {
            name.push_str("-outside");
        }
    }
}

/// How the Activity row of a removal begins.
pub(crate) const REMOVED: &str = "You removed it from the team.";

/// When each name was last freed today, by its agent's removal: what was done before is another agent's.
fn freed(team_name: &str) -> BTreeMap<String, i64> {
    let gone =
        |e: &Value| e["action"] == "stop_agent" && e["team"] == team_name && text(e, "reason").starts_with(REMOVED);
    let all = activity::entries(None, None); // oldest first
    let at = |e: &Value| Some((text(e, "agent").to_string(), status::parse_ts(&e["at"])?.as_millisecond()));
    all.iter().filter(|e| gone(e)).filter_map(at).collect()
}

/// Remove Agent on a start that failed: stop its terminal if one runs and take it out of the saved team.
fn remove_agent(rt: &Runtime, team_name: &str, role: &str) -> Result<Value, BrainError> {
    let rows = rt.list(&BTreeMap::from([(team::TEAM.to_string(), team_name.to_string())]), false).map_err(|_| {
        BrainError::new(format!("Assieme's runtime didn't answer, so {role} wasn't removed. Try again in a moment."))
    })?;
    for r in rows.iter().filter(|r| r["state"] == "live" && r["labels"][team::ROLE] == role) {
        rt.kill(text(r, "address"))?;
    }
    // no saved folder to tidy when the team name isn't one: the agent itself has stopped
    if let Ok(folder) = newteam::team_folder(&newteam::teams_dir(), team_name) {
        let _ = crate::agenttools::others_follow(&folder, rt, role, || newteam::forget_role(&folder, role));
    }
    comeback::withdraw(team_name, Some(role));
    let reason = &format!("{REMOVED} Its branch and files stay.");
    live::record(live::Record {
        action: "stop_agent",
        agent: role,
        reason,
        team: Some(team_name),
        ..Default::default()
    });
    Ok(json!({"ok": true, "detail": ""}))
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
    /// address -> (a screen whose menu is folded, the same prompt read whole): read once, not at every poll
    whole: Mutex<BTreeMap<String, (String, String)>>,
    /// (team, role) -> (its question, why the person's answer to it never arrived): on its card while it still asks that
    unanswered: Mutex<BTreeMap<(String, String), (String, String)>>,
    /// team -> its agents with changes to review; None until the review list was first asked for
    to_review: Mutex<Option<BTreeMap<String, usize>>>,
    /// Changed settings are being given now.
    giving: std::sync::atomic::AtomicBool,
}

/// The logs are read up to 5 s late: what a turn left running in the background shows only then.
const LOGS_LATE_MS: i64 = 10_000;

/// Whether the agent of this pane has ended its last turn and no work of it goes on. `r`: its terminal.
fn between_tasks(p: &Value, r: &Value, now: Timestamp) -> bool {
    let said = r["report_ms"].as_i64().or(r["status_ms"].as_i64()).unwrap_or(0);
    p["state"] == panes::IDLE
        && p["busy"] != true
        && p["briefed"] == true
        // a sign that it is idle, not only none that it works
        && (r["status"]["state"] == "idle" || p["session_id"].is_string())
        && now.as_millisecond() - said > LOGS_LATE_MS
        && p["paused_by_fix"] != true
        && p["fix"]["budget"].is_null()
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
        Brain {
            claude_dir,
            codex_dir,
            rt,
            starter,
            answers,
            today,
            nudges: None,
            hinted: Mutex::default(),
            whole: Mutex::default(),
            unanswered: Mutex::default(),
            to_review: Mutex::default(),
            giving: Default::default(),
        }
    }

    /// The brain also acts on the ladder's nudges, through `gate`.
    pub fn with_nudges(self, gate: crate::gate::Gate, outbox: Arc<crate::ladder::nudge::Outbox>) -> Brain {
        Brain { nudges: Some((gate, outbox)), ..self }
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
        let mut groups = found_groups(&agents, st["groups"].as_object().unwrap_or(&Map::new()), &taken);
        beside_stopped(&mut groups, &self.assieme_rows(None));
        (agents, groups)
    }

    /// `(rows, agents, found)` of a team: `found` when it was started outside Assieme (they can only be watched).
    pub fn resolve(&self, name: &str, now: Timestamp) -> (Vec<Value>, Vec<Agent>, bool) {
        let rows = self.assieme_rows(Some(name));
        if rows.iter().any(|r| r["state"] == "live") {
            return (rows, self.collect(now), false);
        }
        let (agents, groups) = self.found(now);
        match groups.into_iter().find(|g| g.0 == name) {
            None => (rows, agents, false),
            Some((_, group)) => (found_rows(name, &group), group, true), // with the names they have in this team
        }
    }

    fn read(&self) -> impl Fn(&str) -> String + '_ {
        // a terminal that just went away reads as empty, never as a failed poll
        |address| {
            if address.starts_with("log:") {
                return String::new();
            }
            // the screen only: for its history the core scrolls a full-screen agent, seconds for each one
            self.unfolded(address, self.rt.read(address, 0).unwrap_or_default())
        }
    }

    /// The screen, or its prompt read whole when a short terminal folds the menu's options.
    fn unfolded(&self, address: &str, screen: String) -> String {
        if !prompts::menu_cut(&screen) {
            lock(&self.whole).remove(address);
            return screen;
        }
        if let Some((_, whole)) = lock(&self.whole).get(address).filter(|(cut, _)| *cut == screen) {
            return whole.clone();
        }
        let whole = |s: &str| !prompts::menu(s).is_empty() && !prompts::menu_cut(s);
        let got = crate::whole::read(&self.rt, address, whole).unwrap_or_else(|| screen.clone());
        lock(&self.whole).insert(address.into(), (screen, got.clone()));
        got
    }

    /// Tells the core that an agent whose question was closed with Esc is idle: no hook does, and the core refuses
    /// messages to a blocked agent.
    fn unblock(&self, team_name: &str, rows: &[Value], agents: &[Agent]) {
        let logs = panes::matching(rows, agents);
        let left = |r: &Value| logs.get(text(r, "address")).is_some_and(|a| panes::left_question(r, a));
        if !rows.iter().any(left) {
            return;
        }
        // listed again: a new turn can have started since
        let labels = BTreeMap::from([(team::TEAM.to_string(), team_name.to_string())]);
        for r in self.rt.list(&labels, false).unwrap_or_default().iter().filter(|r| left(r)) {
            if let Some(pid) = r["pid"].as_i64() {
                crate::hook::report(pid as i32, "idle");
            }
        }
    }

    /// The team's data, its terminal rows and its agents. The menu bar reads all three.
    pub fn built(&self, team_name: &str, now: Timestamp) -> (Value, Vec<Value>, Vec<Agent>) {
        let (rows, agents, found) = self.resolve(team_name, now);
        if rows.iter().any(|r| r["status"]["state"] == "blocked") {
            self.unblock(team_name, &rows, &agents);
        }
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
                coming => {
                    let row = rows.iter().find(|r| r["address"] == p["address"]);
                    let made = row.and_then(|r| r["created_ms"].as_i64());
                    // else the person restarts it
                    p["brief_coming"] = json!(coming.is_some() || team::starting(made, now.as_millisecond()));
                }
            }
        }
        for p in built["panes"].as_array_mut().into_iter().flatten().filter(|p| p["live"] == true) {
            let mut notes = quiet::draft_notes(&self.rt.session, text(p, "address"));
            // `waiting` is about the person's unsent text
            notes.retain(|n| !quiet::is_question(n) && !quiet::is_for_brief(n));
            if let Some(row) = rows.iter().find(|r| r["address"] == p["address"]) {
                notes.retain(|n| quiet::same_terminal(n, row));
            }
            let brief = team::brief_waits(&self.rt, text(p, "address"));
            if brief || !notes.is_empty() {
                let shown: Vec<Value> = notes.iter().map(|n| waiting_note(n, &rows)).collect();
                p["waiting"] = json!({"notes": shown, "brief": brief});
            }
        }
        let mut unanswered = lock(&self.unanswered);
        for p in built["panes"].as_array_mut().into_iter().flatten() {
            let who = (team_name.to_string(), text(p, "role").to_string());
            match unanswered.get(&who) {
                Some((fix, why)) if p["fix"]["id"] == *fix => p["fix"]["failed"] = json!(why),
                _ => drop(unanswered.remove(&who)),
            }
        }
        drop(unanswered);
        (built, rows, agents)
    }

    pub fn limits(&self, now: Timestamp) -> Value {
        per_view("limits", || limits::read(&self.claude_dir, &self.codex_dir, now).unwrap_or_else(|_| json!({})))
    }

    /// The reviewer that reads `role`'s work now; None when Assieme can't tell.
    pub fn reviewer_reading(&self, team_name: &str, role: &str) -> Option<String> {
        reading(&objects(&self.built(team_name, status::now_utc()).0, "panes"), role)
    }

    /// What leaves the brain: what only the tick reads stays here.
    pub fn map(&self, team_name: &str) -> Result<Value, BrainError> {
        let mut built = self.built(team_name, status::now_utc()).0;
        for p in built["panes"].as_array_mut().into_iter().flatten() {
            if let Some(whose) = reads(p).map(String::from) {
                p["reading"] = json!(whose);
            }
            let Some(p) = p.as_object_mut() else { continue };
            p.remove("turn_by");
            p.remove("memory_pct");
            p.remove("off");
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

    /// The last of what an agent started outside Assieme did, from its log: its terminal is another app's. `address`: its
    /// row's, "log:" and its name.
    pub fn log_screen(&self, address: &str) -> Result<Value, BrainError> {
        let (_, groups) = self.found(status::now_utc());
        let mut all = groups.into_iter().flat_map(|(_, agents)| agents);
        let Some(a) = all.find(|a| address.strip_prefix("log:") == Some(a.name.as_str())) else {
            return Err(BrainError::new("This agent isn't running any more."));
        };
        let steps = crate::ladder::window::steps(&crate::adapters::rows(&a.path));
        Ok(json!({"text": found::screen(&steps)}))
    }

    pub fn view(&self, team_name: &str) -> Result<Value, BrainError> {
        let built = self.map(team_name)?;
        let reachable: Vec<Value> = objects(&built, "panes").into_iter().filter(|p| p["reachable"] == true).collect();
        Ok(json!({"team": team_name, "strip": built["strip"], "panes": reachable}))
    }

    #[cfg(test)]
    pub(crate) fn answers(&self) -> &Answers {
        &self.answers
    }

    pub fn act(&self, team_name: &str, role: &str, fix: &str, button: &str, by: &str) -> Result<Value, BrainError> {
        if fix == format!("fixpause:{team_name}/{role}") && button == "resume" {
            return Ok(fixes::resume(team_name, role, &self.rt, None, None, by)); // it logs its own row; a second press does nothing
        }
        if fix == format!("fixpause:{team_name}/{role}") && button == "split" {
            return Ok(ask_to_split(&self.rt, team_name, role, by));
        }
        if let Some(tip) = fix.strip_prefix("tip:") {
            return self.tip(team_name, tip); // Ask first for messages with no new work: hold them
        }
        // two prompts can look the same once folded: a press is checked against a fresh reading, never a kept one
        lock(&self.whole).clear();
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
        let mut d = detail_of(role, &built, &agents, &roster, now, &rows, st["show_commands"] == true);
        if let Some(recent) = d["recent"].as_array_mut() {
            recent.extend(tasks::given_out(team_name, role, now).into_iter().map(|(at, parts)| {
                let n = parts.len();
                json!({"at": local(at).strftime("%H:%M").to_string(), "ms": at.as_millisecond(),
                       "text": format!("Gave out {n} {}", if n == 1 { "task" } else { "tasks" }),
                       "parts": parts.into_iter().map(|(role, text)| json!({"role": role, "text": text})).collect::<Vec<_>>()})
            }));
            recent.sort_by_key(|r| -r["ms"].as_i64().unwrap_or(0));
        }
        let row = rows.iter().find(|r| r["state"] == "live" && r["labels"][team::ROLE] == role);
        let set = (!found).then(|| crate::agenttools::shown(&newteam::teams_dir(), team_name, role, row)).flatten();
        if let (Some(d), Some(set)) = (d.as_object_mut(), set) {
            d.extend(set);
        }
        Ok(d)
    }

    /// The loop's step: [`Brain::give_settings`] in its own thread, as a start can take a minute; one at a time.
    pub fn give_settings_aside(self: &Arc<Self>) {
        use std::sync::atomic::Ordering::SeqCst;
        if self.giving.swap(true, SeqCst) {
            return;
        }
        let brain = self.clone();
        std::thread::spawn(move || {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| brain.give_settings()));
            brain.giving.store(false, SeqCst);
        });
    }

    /// Each agent whose settings changed starts again with them once it is between two tasks.
    pub fn give_settings(&self) {
        for team in self.starter.with_changes() {
            let labels = BTreeMap::from([(team::TEAM.to_string(), team.clone())]);
            let (Ok(folder), Ok(rows)) = (self.starter.folder(&team), self.rt.list(&labels, false)) else { continue };
            let now = status::now_utc();
            let waits = crate::agenttools::to_restart(&folder, &team, &rows, now.as_millisecond());
            if waits.is_empty() {
                continue;
            }
            let (built, _, agents) = self.built(&team, now);
            // a server too: it would end with the terminal.
            // shortcut: Claude Code's only, as Codex's log doesn't say when a command it left running ends; read Codex's
            // once it does
            let leaves = |p: &Value, r: &Value| {
                let since = r["created_ms"].as_i64().unwrap_or(0);
                agents
                    .iter()
                    .filter(|a| p["session_id"] == status::session_id(a))
                    .any(|a| a.background.iter().any(|b| b.at.as_millisecond() >= since))
            };
            for x in &waits {
                let of = |rows: &[Value]| rows.iter().find(|r| r["address"] == x.address.as_str()).cloned();
                let (row, pane) =
                    (of(&rows), objects(&built, "panes").into_iter().find(|p| p["address"] == x.address.as_str()));
                let rests = |r: &Value| {
                    r["state"] == "live"
                        && r["draft"] == false // an older core doesn't say: the person may be typing
                        && !team::owes_message(&self.rt, &x.address)
                        && !fixes::is_paused(&team, &x.role)
                        && !budget::is_paused(&team, &x.role)
                };
                let free = row
                    .as_ref()
                    .zip(pane)
                    .is_some_and(|(r, p)| rests(r) && between_tasks(&p, r, now) && !leaves(&p, r));
                let still = || {
                    let same = |r: &Value| {
                        ["created_ms", "status", "report_ms"]
                            .iter()
                            .all(|k| row.as_ref().is_some_and(|x| x[*k] == r[*k]))
                    };
                    self.rt.list(&labels, false).is_ok_and(|rows| of(&rows).is_some_and(|r| same(&r) && rests(&r)))
                };
                if x.ending > 0 || free {
                    self.starter.restart_changed(&team, x, &still);
                }
            }
        }
    }

    pub fn tip(&self, team_name: &str, tip: &str) -> Result<Value, BrainError> {
        Ok(apply_tip(team_name, tip, &self.map(team_name)?))
    }

    /// Stop a team: working agents get `team::STOP_WAIT_S` to finish their step, and those still working are named
    /// in `running`. `force` ends every agent at once, without saving its last step.
    pub fn stop(&self, team_name: &str, force: bool) -> Result<Value, BrainError> {
        let (n, running) = if force {
            (team::stop(&self.rt, team_name)?, vec![])
        } else {
            team::stop_gently(&self.rt, team_name, team::STOP_WAIT_S)?
        };
        if n == 0 && !running.is_empty() {
            return Ok(json!({"stopped": 0, "running": running}));
        }
        if running.is_empty() {
            self.starter.stopped(team_name);
        }
        let (title, reason) = if running.is_empty() {
            (format!("Stopped {team_name}"), format!("You stopped its {n} agent{}.", if n == 1 { "" } else { "s" }))
        } else {
            let (names, one) = (util::and_list(&running, running.len()), running.len() == 1);
            let still = if one { "was still working and keeps running" } else { "were still working and keep running" };
            (format!("Stopped {n} of {} agents in {team_name}", n + running.len()), format!("{names} {still}."))
        };
        let extra = Map::from_iter([("title".into(), json!(title))]);
        live::record(live::Record {
            action: "stop_team",
            agent: team_name,
            reason: &reason,
            team: Some(team_name),
            extra,
            ..Default::default()
        });
        Ok(json!({"stopped": n, "running": running}))
    }

    /// "Today, agent by agent": each agent's busy spans from its logs, and its current wait (asking, stuck,
    /// waiting) as an open span, with the work handed from one to another and each one's step in that order. shortcut: only the current wait is known; earlier waits aren't recorded, so they
    /// show as gaps. Record pane states over time if the timeline needs them.
    pub fn timeline(&self, team_name: &str) -> Result<Value, BrainError> {
        let now = status::now_utc();
        let built = self.map(team_name)?;
        let rows = self.assieme_rows(Some(team_name));
        let freed = freed(team_name);
        // a new run of the team begins without the last one's work
        let run = rows.iter().filter_map(|r| r["labels"][team::RUN].as_str()?.parse().ok()).max();
        let since = |role: &str| {
            let from = freed.get(role).copied().max(run).and_then(|ms| Timestamp::from_millisecond(ms).ok());
            from.map_or(midnight(now), |t| t.max(midnight(now)))
        };
        let began = |p: &Value| turn_began(rows.iter().find(|r| r["address"] == p["address"])?);
        let busy_of = |sessions: &[Session], p: &Value| {
            let mine: Vec<&Session> = sessions.iter().filter(|x| x.agent == text(p, "role")).collect();
            let since = since(text(p, "role"));
            busy_spans(&mine, since)
        };
        let (mut sessions, mut read_at, mut ready) = self.today.last();
        let mut mine = sessions_of(&rows, &sessions);
        if objects(&built, "panes").iter().any(|p| unread_work(p, read_at, now)) {
            self.today.refresh_after(now, 5.0); // a finished agent's bar would be missing or end early for up to `REFRESH_S`
            (sessions, read_at, ready) = self.today.last();
            mine = sessions_of(&rows, &sessions);
        }
        let iso = |ms: i64| Timestamp::from_millisecond(ms).map_or(Value::Null, |t| json!(t.to_string()));
        let roles: Vec<String> = objects(&built, "panes").iter().map(|p| text(p, "role").to_string()).collect();
        let mut handed = handovers(&mine, &roles.iter().cloned().collect());
        handed.retain(|h| h.2 >= since(&h.0).max(since(&h.1))); // the logs last read may still be yesterday's
        let steps = steps(&handed, &roles);
        let out: Vec<Value> = objects(&built, "panes")
            .iter()
            .map(|p| {
                let role = text(p, "role");
                let mut busy = busy_of(&mine, p);
                let open = p["state"] == panes::WORKING;
                if open {
                    busy.extend(unread_span(&busy, began(p), read_at, now));
                }
                let mut spans: Vec<Value> = busy
                    .iter()
                    .enumerate()
                    .map(|(i, &(a, b))| {
                        let last = open && i + 1 == busy.len();
                        json!({"from": iso(a), "to": if last { Value::Null } else { iso(b) }, "state": "busy"})
                    })
                    .collect();
                if panes::NEEDS_YOU.contains(&text(p, "state")) {
                    let since = now.as_millisecond() - p["since_s"].as_i64().unwrap_or(0) * 1000;
                    spans.push(json!({"from": iso(since), "to": null, "state": "waiting"}));
                }
                json!({"role": role, "spans": spans, "step": steps.get(role)})
            })
            .collect();
        let handed: Vec<Value> =
            handed.iter().map(|(from, to, at)| json!({"from": from, "to": to, "at": at.to_string()})).collect();
        Ok(json!({"roles": out, "handovers": handed, "ready": ready}))
    }

    /// Send now: sends what is held for an agent, with the person's unsent text set aside.
    pub fn send_held(&self, team_name: &str, role: &str) -> Result<Value, BrainError> {
        let Some(row) = self.live_row(team_name, role) else {
            return Err(BrainError::new(format!("{role} isn't running.")));
        };
        let (address, cwd) = (text(&row, "address"), quiet::real(text(&row, "cwd")));
        crate::steer::check(team_name, role, address, &self.rt)?;
        let got = quiet::send_now(&self.rt, address, &cwd, role, quiet::SEND_NOW_FOR);
        if got.sent > 0 {
            live::record(live::Record {
                action: "deliver",
                agent: role,
                reason: "You sent the held notes now.",
                team: Some(team_name),
                ..Default::default()
            });
        }
        Ok(json!({"sent": got.sent, "at": panes::hhmm(Timestamp::now()), "text": got.text, "detail": got.detail}))
    }

    /// Saved teams that aren't running, last stopped first, with their last run and what bringing them back does.
    /// Teams last active before Clear history are left out until they run again.
    pub fn recent(&self) -> Value {
        let mut out: Vec<(i64, Value)> = vec![];
        let cleared = crate::settings::load(None)["recent_cleared_ms"].as_i64().unwrap_or(0);
        let now = status::now_utc();
        let Ok(dirs) = std::fs::read_dir(newteam::teams_dir()) else { return json!({"teams": []}) };
        let mut runs: BTreeMap<String, comeback::Run> = comeback::offers().into_iter().collect();
        let offered = self.starter.cut_off();
        let done = objects(&crate::activity::list_rows(None, "all", None, Some(now)), "rows");
        for dir in dirs.flatten() {
            let name = dir.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue; // a team folder being swapped in
            }
            let Ok(tm) = crate::preset::load(&dir.path(), false) else { continue };
            let rows = self.assieme_rows(Some(&name));
            let back = runs.remove(&name);
            let returning = || back.is_some() && self.starter.starting(&name);
            if rows.iter().any(|r| r["state"] == "live") || offered.iter().any(|o| o["team"] == *name) || returning() {
                continue; // running, or offered back
            }
            let done: Vec<Value> = done.iter().filter(|r| crate::activity::is_of(r, &name)).cloned().collect();
            let run = run_of(&rows, &done, &name);
            let asked = |e: &comeback::Entry| e.stopped() && e.state == panes::ASKING;
            let asks: Vec<&String> =
                back.iter().flat_map(|r| &r.roles).filter(|(_, e)| asked(e)).map(|(role, _)| role).collect();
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
                                 "bring_back": back.is_some(), "asks": asks,
                                 "fixed": run["fixed"].as_i64().unwrap_or(0),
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

    /// Stop one agent from the app. It stays in the saved team and keeps its record, so it can be brought back.
    pub fn stop_agent(&self, team_name: &str, role: &str) -> Result<Value, BrainError> {
        let Some(row) = self.live_row(team_name, role) else {
            return Err(BrainError::new(format!("{role} isn't running.")));
        };
        let address = text(&row, "address");
        self.rt.stop(address)?;
        self.starter.forget(team_name, role);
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
        let address = util::text(&row, "address");
        crate::steer::check(team_name, role, address, &self.rt)?;
        let _ = fixes::resume(team_name, role, &self.rt, None, None, "you"); // not paused: nothing to resume
        let sent = quiet::send_or_hold(&self.rt, address, text, &quiet::Sender { name: "you", caller: None });
        let mut extra = fixes::obj(json!({"title": format!("Gave {role} a hint")}));
        if let Ok(quiet::Went::Held(id)) = &sent {
            extra.insert("held".into(), json!(id)); // Undo takes it back until the agent reads it
        }
        live::record(live::Record {
            action: "hint",
            agent: role,
            reason: &format!("“{}”", crate::reports::short(crate::ladder::window::scrub_secrets(text).trim())),
            failed: sent.is_err(),
            team: Some(team_name),
            address: Some(address),
            extra,
            ..Default::default()
        });
        let at = status::now_utc().to_zoned_datetime(TimeZone::system()).strftime("%H:%M").to_string();
        Ok(match sent? {
            quiet::Went::Now(_) => {
                json!({"ok": true, "detail": format!("Sent your hint. {role} is working again."), "at": at})
            }
            quiet::Went::Held(_) => json!({"ok": true, "detail": quiet::HELD_APP, "at": at, "waiting": true}),
        })
    }

    /// What the agent works on (the card it last took up, else the last it finished that is still in Review; `doing` tells
    /// them apart) and, once it reported done, its own summary.
    pub fn work(&self, team_name: &str, role: &str) -> Value {
        let board = tasks::board(team_name);
        let card = objects(&board, "cards")
            .into_iter()
            .filter(|c| (c["status"] == "doing" || c["status"] == "review") && c["role"] == role)
            .max_by_key(|c| (c["status"] == "doing", c["moved_ms"].as_i64()));
        let finished = crate::reports::finished(team_name, role, self.live_row(team_name, role).as_ref());
        let at =
            finished.as_ref().and_then(|f| f["ms"].as_f64()).and_then(|ms| Timestamp::from_millisecond(ms as i64).ok());
        json!({
            "task": card.as_ref().map(|c| c["title"].clone()), "part": card.as_ref().map(|c| c["id"].clone()),
            "doing": card.as_ref().is_some_and(|c| c["status"] == "doing"),
            "summary": finished.as_ref().map(|f| f["note"].clone()),
            "finished_at": at.map(|t| t.to_zoned_datetime(TimeZone::system()).strftime("%H:%M").to_string()),
        })
    }

    /// Bring an agent started outside Assieme in: a new agent in its own copy that picks up the same conversation.
    /// Its folder's unsaved edits come along. `stop_old`: the outside session stops once the new agent runs, which this
    /// waits for. `old` says how that went: `stopped`; `starting` or `asks`, when it stops later; or `kept`.
    pub fn bring_in(self: &Arc<Self>, name: &str, stop_old: bool) -> Result<Value, BrainError> {
        let (_, groups) = self.found(status::now_utc());
        let Some((group, a)) = groups.iter().find_map(|(g, xs)| xs.iter().find(|a| a.name == name).map(|a| (g, a)))
        else {
            return Err(BrainError::new(format!("{name} isn't running outside Assieme any more.")));
        };
        if let Some(answer) = lock(&BRINGING).get(&a.path) {
            return Ok(answer.clone());
        }
        let top = Self::project_of_agent(a)?;
        let from = vec![(kind_of(a).to_string(), real(a.cwd.as_deref()).unwrap_or_default())];
        let pids = old_agents(&crate::bringover::running_agents(), &from).0.into_iter().collect();
        let logs = vec![log_now(a)];
        let saved = Saved::save(&top)?;
        // a running team of that name joins only when it works in the same project: elsewhere `--resume` wouldn't
        // find the conversation copied for this project's copy
        let same = self.starter.project_of(group).is_some_and(|p| real(Some(p.as_str())) == real(Some(top.as_str())));
        let running = same && self.assieme_rows(Some(group)).iter().any(|r| r["state"] == "live");
        let mut taken = copies(&top);
        taken.extend(newteam::roster(group, None).into_keys());
        let role_name = free_builder(&taken);
        let role = self.picked_up(a, &role_name, &top);
        let got = if running {
            self.starter.add_agent(group, &role)?
        } else {
            // a stopped saved team of that name keeps its agents: the new team gets a name of its own
            let saved = newteam::team_folder(&newteam::teams_dir(), group).is_ok_and(|f| f.join("team.toml").exists())
                || self.assieme_rows(Some(group)).iter().any(|r| r["state"] == "live");
            self.starter.start(
                &top,
                "",
                &[role],
                &json!({}),
                (!saved && newteam::valid_team_name(group)).then_some(group.as_str()),
                None,
                &[],
            )?
        };
        let team = got["team"].as_str().unwrap_or(group).to_string();
        let mut old = "kept";
        if stop_old {
            let roles = vec![role_name.clone()];
            let olds = Olds { team: team.clone(), group: group.clone(), roles, from, pids, logs, saved };
            old = self.stop_old_after_start(olds)?;
        }
        Ok(json!({"team": team, "role": role_name, "old": old}))
    }

    /// The git project an agent started outside Assieme works in; only Claude Code and Codex conversations go on.
    fn project_of_agent(a: &status::Agent) -> Result<String, BrainError> {
        if !["claude", "codex"].contains(&kind_of(a)) {
            return Err(BrainError::new("Only Claude Code and Codex conversations can be picked up."));
        }
        let top = crate::worktree::run(&a.cwd.clone().unwrap_or_default(), &["rev-parse", "--show-toplevel"]);
        if !top.ok {
            return Err(BrainError::new(format!(
                "{} isn't working in a git project, so it can't get its own copy.",
                a.name
            )));
        }
        Ok(top.out)
    }

    /// The New team role that picks `a`'s conversation up as `role_name`, in its own copy of `top`.
    fn picked_up(&self, a: &status::Agent, role_name: &str, top: &str) -> Value {
        let kind = kind_of(a);
        let session = match kind {
            "claude" => a.path.file_stem().map(|s| s.to_string_lossy().into_owned()),
            _ => a.thread.clone(),
        };
        let mut role = json!({"name": role_name, "agent": kind, "job": "builder", "checkout": "branch", "parent": null,
                              "brief": format!("{}\n\n{MOVED}\n", newteam::kind_brief("builder").trim_end()),
                              "kind": "builder", "level": "safe"});
        if let Some(id) = &session {
            role["resume"] = json!(id);
            if kind == "claude" {
                // Claude Code finds a conversation by the folder it runs in: copy it to the new copy's folder.
                let copy = format!("{top}/.assieme/worktrees/{role_name}");
                let dir = self.claude_dir.join(crate::adapters::claude_project_name(&copy));
                let _ =
                    std::fs::create_dir_all(&dir).and_then(|_| std::fs::copy(&a.path, dir.join(format!("{id}.jsonl"))));
            }
        }
        role
    }

    /// "Bring notes into Assieme?": every agent of a team found on this Mac starts again in Assieme, in one new team,
    /// each in its own copy with the team rules on. `stop_old`: once the new team has started, the old agents' own
    /// processes get a stop signal, for an agent alone in its folder only (another program there may be the person's).
    pub fn bring_team_in(self: &Arc<Self>, group: &str, stop_old: bool) -> Result<Value, BrainError> {
        let (_, groups) = self.found(status::now_utc());
        let Some((_, agents)) = groups.into_iter().find(|(g, _)| g == group) else {
            return Err(BrainError::new(format!("{group} isn't running outside Assieme any more.")));
        };
        if agents.iter().any(|a| lock(&BRINGING).contains_key(&a.path)) {
            return Err(BrainError::new(format!("{group} is already being brought into Assieme.")));
        }
        let mut picked: Vec<(&status::Agent, String)> = vec![];
        for a in &agents {
            picked.push((a, Self::project_of_agent(a)?));
        }
        let Some(top) = picked.first().map(|p| p.1.clone()) else {
            return Err(BrainError::new(format!("{group} has no agents to bring in.")));
        };
        if picked.iter().any(|(_, t)| real(Some(t.as_str())) != real(Some(top.as_str()))) {
            return Err(BrainError::new(format!(
                "{group}'s agents work in different projects. Bring them in one at a time."
            )));
        }
        let from: Vec<(String, String)> =
            agents.iter().filter_map(|a| Some((kind_of(a).to_string(), real(a.cwd.as_deref())?))).collect();
        let pids = old_agents(&crate::bringover::running_agents(), &from).0.into_iter().collect();
        let logs = agents.iter().map(log_now).collect();
        let saved = Saved::save(&top)?;
        let mut taken = copies(&top);
        let roles: Vec<Value> = picked
            .iter()
            .map(|(a, _)| {
                let own = a.name.to_lowercase();
                let fits = !own.is_empty()
                    && own.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
                    && !taken.contains(&own);
                let name = if fits { own } else { free_builder(&taken) };
                taken.insert(name.clone());
                self.picked_up(a, &name, &top)
            })
            .collect();
        let live = self.assieme_rows(Some(group)).iter().any(|r| r["state"] == "live");
        let known = newteam::team_folder(&newteam::teams_dir(), group).is_ok_and(|f| f.join("team.toml").exists());
        let name = (!known && !live && newteam::valid_team_name(group)).then_some(group);
        let got = self.starter.start(&top, "", &newteam::one_lead(&roles), &json!({}), name, None, &[])?;
        let team = got["team"].as_str().unwrap_or(group).to_string();
        if stop_old {
            let roles = roles.iter().map(|r| text(r, "name").to_string()).collect();
            let olds = Olds { team: team.clone(), group: group.to_string(), roles, from, pids, logs, saved };
            let brain = self.clone();
            std::thread::spawn(move || brain.stop_old_after_start(olds));
        }
        Ok(json!({"team": team, "agents": roles.len()}))
    }

    /// Stops the old agents once the new ones run, and says how that went (`bring_in`'s `old`). New ones that are slow or
    /// ask first are followed on: the old ones stop later. Err when the new ones didn't start.
    fn stop_old_after_start(self: &Arc<Self>, olds: Olds) -> Result<&'static str, BrainError> {
        let names = olds.names();
        let first = std::time::Duration::from_secs(1);
        let (old, why) = match start_settled(&olds.team, &names, &|| self.starter.records(), 120, first) {
            Ok(()) => return Ok(if self.stop_olds(&olds) { "stopped" } else { "kept" }),
            Err(NotSettled::Failed) => {
                olds.kept(olds.agents(), "The new team didn't start, so the old agents keep running.");
                let who = if let [one] = &names[..] { one } else { "The new team" };
                return Err(BrainError::new(format!("{who} didn't start, so its old session keeps running.")));
            }
            Err(NotSettled::Lost) => {
                let why = "Assieme lost track of the new team's start, so the old agents keep running.";
                olds.kept(olds.agents(), why);
                return Ok("kept");
            }
            Err(NotSettled::Asks) => ("asks", "A new agent has a question for you first."),
            Err(NotSettled::Slow | NotSettled::Quiet) => ("starting", "The new agent takes long to start."),
        };
        let then = if names.len() == 1 { "the new one runs" } else { "all new ones run" };
        olds.kept(olds.agents(), &format!("{why} Assieme stops {} once {then}.", olds.agents()));
        let answer = |role: &str| json!({"team": olds.team, "role": role, "old": old});
        let logs: Vec<PathBuf> = olds.logs.iter().map(|(log, _)| log.clone()).collect();
        lock(&BRINGING).extend(logs.iter().cloned().zip(names.iter().map(|n| answer(n))));
        let (brain, brought) = (self.clone(), Brought(logs));
        std::thread::spawn(move || {
            let _brought = brought;
            brain.stop_old_later(&olds);
        });
        Ok(old)
    }

    /// Follows new agents that were slow or asked first: the old ones stop once each new one goes on with its conversation and
    /// has its first instruction. They stay when a new one ends before that, starts afresh or needs more than a day, and when an
    /// old one went on working, which the new one doesn't know.
    /// shortcut: a service started again forgets this and the old ones stay, until people are seen to meet that.
    fn stop_old_later(&self, olds: &Olds) {
        let (names, since, mut gone) = (olds.names(), std::time::Instant::now(), None::<std::time::Instant>);
        let stays = loop {
            let never = "The new agent never got to work. Close the old one in its own terminal if you don't need it.";
            let Some(every) = team::poll_every(since.elapsed().as_millis() as i64, false, false) else {
                break Some(never);
            };
            std::thread::sleep(every);
            // The start's record says only that it failed: it stays at a question, goes after a while, and may be of another
            // start of that team. Whether the new ones work, their terminals tell.
            let records = self.starter.records();
            if start_settled(&olds.team, &names, &|| records.clone(), 1, std::time::Duration::ZERO)
                == Err(NotSettled::Failed)
            {
                break Some(never);
            }
            let rows: Vec<Value> = names.iter().filter_map(|n| self.live_row(&olds.team, n)).collect();
            let mut briefed = rows.iter().filter(|r| r["labels"][team::BRIEFED] == "1");
            if briefed.clone().any(|r| !comeback::resumed(r)) {
                break Some("The new agent started without the conversation, so the old one keeps running.");
            }
            if briefed.by_ref().count() == names.len() {
                let longer = |(log, was): &(PathBuf, Option<u64>)| {
                    was.is_some_and(|was| std::fs::metadata(log).is_ok_and(|m| m.len() > was))
                };
                let more = "The old conversation went on after the move, and the new agent doesn't know that part. Close the old one in its own terminal when you're done with it.";
                break olds.logs.iter().any(longer).then_some(more);
            }
            let starts = records.iter().any(|r| r["team"] == olds.team.as_str() && r["done"] == false);
            if starts || rows.len() == names.len() {
                gone = None;
            } else if gone.get_or_insert_with(std::time::Instant::now).elapsed() >= NEW_AGENT_GONE {
                break Some(never);
            }
        };
        if let Some(why) = stays {
            olds.kept(olds.agents(), why);
        } else if self.stop_olds(olds) {
            olds.row(
                "bring_in_stopped",
                &format!("Stopped {} of {}", olds.agents(), olds.group),
                "It runs in Assieme now.",
            );
        }
    }

    /// Stops the old agents and says whether each has ended: one whose program can't be told from another in its folder is
    /// left running, which Activity says.
    fn stop_olds(&self, olds: &Olds) -> bool {
        let Olds { roles, from, saved, .. } = olds;
        let agents = olds.agents();
        // Both lists must have the folder: this one knows whole command lines, the other also programs whose name only
        // begins like an agent's.
        let running = status::running_cwds()
            .map(|all| all.iter().filter_map(|c| real(Some(c.as_str()))).collect::<BTreeSet<String>>());
        let procs = crate::bringover::running_agents();
        let (seen, unseen): (Vec<_>, Vec<_>) =
            from.iter().cloned().partition(|(_, f)| running.as_ref().is_some_and(|all| all.contains(f)));
        let (alone, shared) = old_agents(&procs, &seen);
        let alone: BTreeSet<i32> = alone.into_iter().filter(|pid| olds.pids.contains(pid)).collect();
        let mut stopped = end_all(&alone);
        if !stopped {
            olds.kept(agents, "It didn't close when Assieme asked it to. Close it in its own terminal.");
        }
        if shared > 0 {
            stopped = false;
            let which = if shared == 1 { "1 old agent".to_string() } else { format!("{shared} old agents") };
            let why = "Other agents run in the same folder, so Assieme can't tell which ones to stop. Stop the old ones in their own terminals.";
            olds.kept(&which, why);
        } else if stopped {
            // neither list has the folder: the session has ended by itself
            let unsure = |old: &(String, String)| {
                running.is_none() || old_agents(&procs, std::slice::from_ref(old)) != (vec![], 0)
            };
            if alone.len() < seen.iter().collect::<BTreeSet<_>>().len() || unseen.iter().any(unsure) {
                stopped = false;
                olds.kept(
                    agents,
                    "Assieme couldn't tell which program it is. Close it in its own terminal if it still runs.",
                );
            }
        }
        let named: Vec<String> = roles.iter().map(|r| format!("`{r}`")).collect();
        if !saved.private.is_empty() {
            let files: Vec<String> = saved.private.iter().map(|f| format!("`{f}`")).collect();
            let stay = if files.len() == 1 { "stays" } else { "stay" };
            let title =
                format!("{} {stay} in the old folder of {}", util::and_list(&files, 3), util::and_list(&named, 3));
            let why = "Files that may hold passwords or keys are not saved in git. Copy them over yourself if the new agent needs them.";
            olds.row("bring_in_late", &title, why);
        }
        if saved.changed() {
            let its = if named.len() == 1 { "its" } else { "their" };
            let title = format!("Edits {} made after the move stay in {its} old folder.", util::and_list(&named, 3));
            olds.row("bring_in_late", &title, "Copy them over yourself if the new agent needs them.");
        }
        stopped
    }

    /// Sign in for an agent that couldn't start; it restarts by itself once its tool says it is signed in.
    pub fn signin(self: &Arc<Self>, team_name: &str, role: &str) -> Result<Value, BrainError> {
        let roster = newteam::roster(team_name, None);
        let Some(kind) = roster.get(role).and_then(|r| r["agent"].as_str()).map(String::from) else {
            return Err(BrainError::new(format!("No agent named {role} in {team_name}.")));
        };
        let opened = crate::setup::signin(&self.rt, &kind)?;
        let waits =
            newteam::team_folder(&newteam::teams_dir(), team_name).map(|f| newteam::waiting(&f)).unwrap_or_default();
        if waits.iter().any(|w| w["role"] == role) {
            return Ok(opened); // it hasn't started yet: the tick starts it once signed in, and a restart here would start it twice
        }
        let address = opened["address"].as_str().unwrap_or("").to_string();
        let key = format!("{team_name}/{role}");
        if !lock(&SIGNIN_WATCHED).insert(key.clone()) {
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

    /// A held answer goes now. One that doesn't arrive leaves a failed row, and its reason on the agent's card: the app
    /// already said it was sent.
    fn send_answer(&self, team_name: &str, role: &str, fix: &str, button: &str, label: &str) {
        let why = match self.act(team_name, role, fix, button, "you") {
            Ok(v) if v["ok"] == true => return,
            // this press already logged its row
            Ok(v) if v["detail"] != panes::CHANGED => {
                format!("Your answer “{label}” didn’t reach {role}. Answer in its terminal.")
            }
            got => {
                let why = got.map_or_else(
                    |e| e.message,
                    |_| "Its question changed before your answer was sent. Take a look.".into(),
                );
                live::record(live::Record {
                    action: "answer",
                    agent: role,
                    detail: &why, // failed rows show the detail
                    failed: true,
                    team: Some(team_name),
                    ..Default::default()
                });
                why
            }
        };
        let view = self.map(team_name).unwrap_or_default();
        let asks =
            objects(&view, "panes").into_iter().find(|p| p["role"] == role).map(|p| text(&p["fix"], "id").into());
        if let Some(asks) = asks {
            lock(&self.unanswered).insert((team_name.into(), role.into()), (asks, why));
        }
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
        lock(&self.unanswered).remove(&(team_name.into(), role.into()));
        let (brain, args) = (self.clone(), [team_name, role, fix, button, text(&b, "label")].map(String::from));
        let send = move || brain.send_answer(&args[0], &args[1], &args[2], &args[3], &args[4]);
        let id = panes::hold(json!({"team": team_name, "role": role}), send, panes::HOLD);
        let now = status::now_utc();
        let until = (now + jiff::SignedDuration::try_from(panes::HOLD).unwrap_or_default()).as_millisecond();
        let at = now.to_zoned_datetime(TimeZone::system()).strftime("%H:%M").to_string();
        Ok(
            json!({"ok": true, "detail": "", "held": {"id": id, "role": role, "text": b["label"], "at": at, "until": until}}),
        )
    }

    /// The review list's latest answer (`Review::waiting`), so `teams` can count without a git command of its own.
    pub fn note_to_review(&self, rows: &[Value]) {
        let mut counts = BTreeMap::new();
        rows.iter().for_each(|r| *counts.entry(text(r, "team").to_string()).or_insert(0) += 1);
        *lock(&self.to_review) = Some(counts);
    }

    pub fn teams(&self) -> Value {
        // off (the default): no team to find, so the app's regular call reads no logs
        let show = settings::load(None)["show_found_teams"] == true;
        let groups = if show { self.found(status::now_utc()).1 } else { vec![] };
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
                Some(_) => {} // a team that runs under the same name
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
            t["need"] = json!(panes.iter().filter(|p| waits_for_you(p)).count());
            // the stop sheet names whose question waits: one stuck or at its daily limit asks none
            t["asking"] = json!(
                panes.iter().filter(|p| p["state"] == panes::ASKING).map(|p| p["role"].clone()).collect::<Vec<_>>()
            );
            t["roles"] =
                json!(panes.iter().filter(|p| p["state"] != "exited").map(|p| p["role"].clone()).collect::<Vec<_>>());
            t["working"] = json!(
                panes.iter().filter(|p| p["state"] == panes::WORKING).map(|p| p["role"].clone()).collect::<Vec<_>>()
            );
            t["host"] = Value::Null; // this Mac; a team on another machine carries its machine
            if let (Some(counts), true) = (lock(&self.to_review).as_ref(), t["kind"] == "assieme") {
                t["to_review"] = json!(counts.get(text(t, "name")).unwrap_or(&0));
            }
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
                activity::change_practice(sub, value == true, None, None)?;
            }
            Some(("lines", sub)) => {
                settings::check(key, value)?;
                activity::change_lines(sub, value, &self.rt, None, None)?;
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
        let today_only: Vec<Value> = activity::entries(None, Some(now))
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
            p["team"] = json!(names.first()); // the pair's own team, whichever team the window shows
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

    /// Tokens Assieme's running agents used today, against the default daily limit (Team and start, before a team
    /// exists). shortcut: a team stopped earlier today no longer counts; keep a day's total per team if that matters.
    pub fn usage_today(&self) -> Value {
        let now = status::now_utc();
        self.today.refresh(now);
        let rows: Vec<Value> = self
            .rt
            .list(&BTreeMap::new(), true)
            .unwrap_or_default()
            .into_iter()
            .filter(|r| !text(&r["labels"], team::TEAM).is_empty())
            .collect();
        let rep = team_report(&rows, &self.today.sessions(), now);
        let used: i64 = rep["agents"].as_object().map_or(0, |a| a.values().filter_map(|x| x["tokens"].as_i64()).sum());
        let limit = settings::load(None)["defaults"]["daily_limit"].as_f64().filter(|n| *n > 0.0).map(|n| n as i64);
        json!({"used": used, "limit": limit, "reached": limit.is_some_and(|l| used >= l)})
    }

    /// The loop's step: fixes, budgets, notifications. Returns what it logged.
    pub fn tick(&self, now: Option<Timestamp>, announce: Option<&Notify>) -> Vec<Value> {
        let now = now.unwrap_or_else(status::now_utc);
        self.today.refresh(now);
        let st = settings::load(None);
        self.act_on_nudges(&st, now);
        let (limited, paused) = (budget::teams(), fixes::paused_teams()); // a pause ends by itself even once every fix asks first
        // a fix set to Off lists its problem, so those teams are looked at too
        let auto = st["fixes"].as_object().is_some_and(|f| f.values().any(|v| v == "auto" || v == "off"));
        let listed = status::now_utc().as_millisecond(); // before the list: what is done after it, it doesn't show
        let Ok(rows) = self.rt.list(&BTreeMap::new(), true) else { return vec![] }; // no answer decides nothing
        let names: BTreeSet<String> = rows
            .iter()
            .filter(|r| r["state"] == "live")
            .map(|r| text(&r["labels"], team::TEAM).to_string())
            .filter(|n| !n.is_empty())
            .collect();
        let mut views: BTreeMap<String, Value> = names.iter().map(|n| (n.clone(), self.built(n, now).0)).collect();
        let boot = assieme_core::platform::boot_id().ok().flatten();
        let dirs = comeback::Dirs { claude: &self.claude_dir, codex: &self.codex_dir };
        let at = comeback::Now { ms: listed, boot: boot.as_deref() };
        comeback::look(&self.rt, &rows, &views, &self.starter.scheduled(), &dirs, &at);
        if limited.is_empty() && !auto && paused.is_empty() {
            return vec![];
        }
        views.retain(|n, _| auto || limited.contains(n) || paused.contains(n));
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
        done.extend(list_off(&views, now));
        if st["fixes"]["quiet"] == "off" {
            done.extend(list_off_pairs(&views, now));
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
        // one brought in: its copied log still says it works in the old folder
        let mut moved = agent("moved", "/p/app");
        moved.path = "/c/projects/-p-app--assieme-worktrees-moved/1.jsonl".into();
        let agents = [agent("mine", "/p/app"), agent("builder", "/p/app/.assieme/worktrees/builder"), moved];
        let names: Vec<String> = found_groups(&agents, &Map::new(), &BTreeSet::new())
            .into_iter()
            .flat_map(|(_, a)| a)
            .map(|a| a.name)
            .collect();
        assert_eq!(names, ["mine"]);
    }

    #[test]
    fn two_agents_found_in_one_folder_each_get_their_own_name() {
        let agent = |name: &str| {
            let mut a = Agent::new(name, "claude", Path::new("/x.jsonl"));
            a.cwd = Some("/p/app".into());
            a
        };
        let groups = found_groups(&[agent("app"), agent("app"), agent("app-2")], &Map::new(), &BTreeSet::new());
        let names: Vec<&str> = groups.iter().flat_map(|(_, a)| a).map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["app", "app-2", "app-2-2"]);
    }

    #[test]
    fn the_last_screen_of_an_agent_found_shows_what_it_said_and_did() {
        let rows = crate::ladder::fixtures::rows(&[
            json!({"type": "user", "message": {"content": "Add a search"}}),
            json!({"type": "assistant", "message": {"content": [
                {"type": "text", "text": "Reading it."},
                {"type": "tool_use", "id": "c1", "name": "Read", "input": {"file_path": "search.py"}}]}}),
            json!({"type": "user", "message": {"content": [
                {"type": "tool_result", "tool_use_id": "c1", "content": "def search():"}]}}),
        ]);
        let text = found::screen(&crate::ladder::window::steps(&rows));
        assert_eq!(text, "> Add a search\nReading it.\n• Read: search.py");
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
    use crate::testkit::{ENV, FakeCore, Temp};

    /// A poll reuses the shared reading for 5 s; a press right after it reads the logs again.
    #[test]
    fn a_press_reads_fresh() {
        let _env = lock(&ENV);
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
    use crate::testkit::{ENV, FakeCore, Temp};

    /// Row 44: the window can tell an agent that never had its brief from one that waits for its parent.
    #[test]
    fn each_team_pane_says_whether_it_had_its_brief() {
        let _env = lock(&ENV);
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
        assert!(team::starting(Some(1_000), 60_000), "its start is still under way");
        assert!(!team::starting(Some(1_000), 200_000));
        assert!(!team::starting(None, 60_000));
    }

    /// A short terminal folds the menu's options: the prompt is read whole once, and again for a press.
    #[test]
    fn a_folded_permission_menu_is_read_whole_once_and_again_for_a_press() {
        use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
        let _env = lock(&ENV);
        let tmp = Temp::new();
        // SAFETY: the environment lock is held
        unsafe { std::env::set_var("XDG_STATE_HOME", tmp.state()) };
        let sock = tmp.0.join("core.sock");
        let row = json!({"address": "t1", "state": "live", "created_ms": 1, "cols": 80, "rows": 12, "cwd": tmp.0,
            "status": {"state": "blocked", "kind": "permission"}, "argv": ["claude"],
            "labels": {team::TEAM: "crew", team::ROLE: "builder", team::KIND: "claude", team::BRIEFED: "1"}});
        let core =
            FakeCore::start(&sock, [("terminal.list", json!({"terminals": [row]})), ("terminal.get", row)].into());
        let tall = Arc::new(AtomicUsize::new(0));
        let t = tall.clone();
        core.answer_each("terminal.attach", move |_, _| {
            t.store(2, SeqCst); // drawn at 400 rows for the two readings that must agree
            json!({"channel": 1})
        });
        core.answer_each("terminal.read", move |_, _| {
            let whole = tall.try_update(SeqCst, SeqCst, |n| n.checked_sub(1)).is_ok();
            let options = if whole { "❯ 1. Yes\n   2. No\n" } else { "❯ 1. Yes\n ↑ 5 more lines\n" };
            let above = if whole { "──────\n Bash command\n date -u\n\n" } else { "" };
            json!({"text": format!("{above} Do you want to proceed?\n {options} esc to cancel")})
        });
        let rt = Runtime::new("t", Some(sock));
        let starter = Arc::new(Starter::new(rt.clone(), tmp.0.join("teams"), Box::new(Default::default)));
        let brain = Brain::new(tmp.0.join("claude"), tmp.0.join("codex"), rt, starter, Arc::new(Answers::new()));
        for _ in 0..3 {
            let p = brain.map("crew").unwrap()["panes"][0].take();
            assert_eq!(p["command"], "Bash command\ndate -u", "{p}");
            let kinds: Vec<&str> =
                p["fix"]["buttons"].as_array().unwrap().iter().filter_map(|b| b["kind"].as_str()).collect();
            assert_eq!(kinds, ["menu", "deny", "reply"], "{p}");
        }
        assert_eq!(core.calls("terminal.attach").len(), 1, "three polls, one tall reading");
        brain.act("crew", "builder", "none", "none", "person").unwrap();
        assert_eq!(core.calls("terminal.attach").len(), 2, "a press reads afresh");
    }

    #[test]
    fn an_answer_that_never_arrived_says_so_on_the_card() {
        let _env = lock(&ENV);
        let tmp = Temp::new();
        // SAFETY: every test that sets the variable holds testkit::ENV; the rest only read it
        unsafe { std::env::set_var("XDG_STATE_HOME", tmp.state()) };
        let sock = tmp.0.join("core.sock");
        let row = json!({"address": "t1", "state": "live", "created_ms": 1, "cwd": tmp.0,
            "status": {"state": "blocked", "kind": "permission"}, "argv": ["claude"],
            "labels": {team::TEAM: "crew", team::ROLE: "asker", team::KIND: "claude", team::BRIEFED: "1"}});
        let asks = |q: &str| json!({"text": format!(" {q}\n ❯ 1. Red\n   2. Blue\n esc to cancel")});
        let rows = ("terminal.list", json!({"terminals": [row]}));
        let core = FakeCore::start(&sock, [rows, ("terminal.read", asks("Red or blue?"))].into());
        core.refuse("terminal.keys", "unavailable", "the terminal is busy");
        let rt = Runtime::new("t", Some(sock));
        let starter = Arc::new(Starter::new(rt.clone(), tmp.0.join("teams"), Box::new(Default::default)));
        let brain = Brain::new(tmp.0.join("claude"), tmp.0.join("codex"), rt, starter, Arc::new(Answers::new()));
        let fix = || brain.map("crew").unwrap()["panes"][0]["fix"].take();
        let f = fix();
        assert_eq!((&f["buttons"][1]["label"], &f["failed"]), (&json!("Blue"), &Value::Null), "{f}");
        let (id, blue) = (text(&f, "id"), text(&f["buttons"][1], "id"));
        brain.send_answer("crew", "asker", id, blue, "Blue");
        assert_eq!(fix()["failed"], "Your answer “Blue” didn’t reach asker. Answer in its terminal.");
        assert_eq!(fix()["failed"], "Your answer “Blue” didn’t reach asker. Answer in its terminal.", "at every look");
        core.answer_each("terminal.read", move |_, _| asks("Which size?"));
        assert_eq!(fix()["failed"], Value::Null, "another question");
        // it changed while the answer waited
        brain.send_answer("crew", "asker", id, blue, "Blue");
        assert_eq!(fix()["failed"], "Its question changed before your answer was sent. Take a look.");
    }

    #[test]
    fn waiting_messages_are_on_the_pane() {
        let _env = lock(&ENV);
        let tmp = Temp::new();
        // SAFETY: every test that sets the variable holds testkit::ENV; the rest only read it
        unsafe { std::env::set_var("XDG_STATE_HOME", tmp.state()) };
        let sock = tmp.0.join("core.sock");
        let row = |address: &str, role: &str, briefed: &str| {
            json!({"address": address, "state": "live", "status": {"state": "idle"}, "cwd": tmp.0,
                   "labels": {team::TEAM: "crew", team::ROLE: role, team::BRIEFED: briefed}})
        };
        let mut again = row("t2", "builder-1", "1"); // its address had another terminal before
        again["created_ms"] = json!(2);
        let mut stopped = row("t4", "reviewer", "1");
        (stopped["state"], stopped["created_ms"]) = (json!("finished"), json!(4));
        let rows = json!([row("t1", "planner", ""), again, row("t3", "tester", "1"), stopped]);
        let _core = FakeCore::start(
            &sock,
            [("terminal.list", json!({"terminals": rows})), ("terminal.read", json!({"text": "> "}))].into(),
        );
        let rt = Runtime::new("t", Some(sock.clone()));
        let starter = Arc::new(Starter::new(rt.clone(), tmp.0.join("teams"), Box::new(Default::default)));
        let brain = Brain::new(tmp.0.join("claude"), tmp.0.join("codex"), rt, starter, Arc::new(Answers::new()));
        let note = |to: &str, from: &str, caller: Option<&str>, text: &str, session: &str| {
            json!({"at": 1_800_000_000.5, "why": "draft", "from": from, "caller": caller, "to": to, "text": text,
                   "session": session})
        };
        let mut next_turn = note("t3", "planner", Some("t1"), "With its next turn", "t");
        next_turn["why"] = json!(null);
        let of_terminal = |created_ms: u64, mut n: Value| {
            n["created_ms"] = json!(created_ms);
            n
        };
        let held = json!([
            note("t2", "an old name", Some("t1"), "First", "t"), // its sender has another name now
            note("t2", "gone", Some("t9"), "Second", "t"),       // its sender has left the team
            of_terminal(1, note("t2", "you", None, "For the terminal before", "t")),
            of_terminal(2, note("t2", "you", None, "Third", "t")),
            of_terminal(4, note("t4", "you", None, "For a stopped agent", "t")),
            note("t3", "you", None, "Another core's t3", "other"),
            next_turn,
        ]);
        quiet::write_json(&quiet::path(&["held.json"]), &held).unwrap();
        let brief = json!({(format!("t|{}|t1", sock.display())): {"session": "t", "sock": sock, "address": "t1",
            "folder": tmp.0, "role": "planner", "task": null, "goal": false, "cont": false, "trusted": false,
            "since_ms": 1, "sent": false, "draft": true}});
        let pending = quiet::path(&["briefs", ".pending", "pending.json"]);
        std::fs::create_dir_all(pending.parent().unwrap()).unwrap();
        quiet::write_json(&pending, &brief).unwrap();

        let built = brain.map("crew").unwrap();
        let pane = |role: &str| objects(&built, "panes").into_iter().find(|p| p["role"] == role).unwrap();
        let at = panes::hhmm(Timestamp::from_second(1_800_000_000).unwrap());
        let shown = |from: &str, text: &str| json!({"from": from, "text": text, "at": at});
        assert_eq!(
            pane("builder-1")["waiting"],
            json!({"notes": [shown("planner", "First"), shown("gone", "Second"), shown("you", "Third")], "brief": false})
        );
        assert_eq!(pane("planner")["waiting"], json!({"notes": [], "brief": true}));
        assert_eq!(pane("planner")["brief_coming"], json!(true));
        assert!(pane("tester").get("waiting").is_none(), "{built}");
        assert_eq!(pane("reviewer")["live"], json!(false));
        assert!(pane("reviewer").get("waiting").is_none(), "no text of theirs is in a stopped agent's prompt: {built}");
        let still = |address: &str| quiet::draft_notes("t", address).len();
        assert_eq!((still("t2"), still("t4")), (4, 1), "every note stays held");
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

    fn at(hm: &str) -> Timestamp {
        format!("2026-11-28T{hm}:00Z").parse().unwrap()
    }

    #[test]
    fn a_message_that_led_to_work_is_a_handover() {
        let row = |address: &str, role: &str| json!({"address": address, "cwd": format!("/w/{role}"), "labels": {team::TEAM: "crew", team::ROLE: role}});
        let rows = [row("t1", "planner"), row("t2", "builder"), row("t3", "reviewer")];
        // each text as it is typed into the reviewer's terminal, and the calls its turn made
        let got = |turns: &[(&str, &str, i64)]| {
            let mut x = Session { cwd: Some("/w/reviewer".into()), ..Session::default() };
            for (hm, text, calls) in turns {
                let (sender, channel) = crate::adapters::wake_sender(text);
                x.wake(&sender, &channel, text, false, Some(at(hm)), None);
                (0..*calls).for_each(|_| x.call(1, 1, None));
            }
            let roles = ["planner", "builder", "reviewer"].map(String::from).into();
            handovers(&sessions_of(&rows, &[x]), &roles)
        };
        let mine = "<asm from=\"t2 builder\">Ready to review</asm>";
        let one = |from: &str, hm: &str| vec![(from.to_string(), "reviewer".to_string(), at(hm))];
        assert_eq!(got(&[("10:00", mine, 2), ("10:05", mine, 3)]), one("builder", "10:05"));
        assert_eq!(got(&[("10:00", "<asm from=\"t1\">Go</asm>", 3)]), one("planner", "10:00"), "by its address alone");
        for (who, text) in [
            ("the person", "Look at the log"),
            ("the board", "New task, card 1 on the board: Look at the log"),
            ("another team's builder", "<asm from=\"t9 builder\">Ready to review</asm>"),
            ("another machine's builder", "<asm from=\"rohan/t2 builder\">Ready to review</asm>"),
            ("itself", "<asm from=\"t3 reviewer\">Ready to review</asm>"),
        ] {
            assert_eq!(got(&[("10:00", text, 3)]), [], "{who}");
        }
        let both = got(&[("10:05", mine, 3), ("10:01", "<asm from=\"t1 planner\">Go</asm>", 3)]);
        assert_eq!(both.iter().map(|h| h.0.as_str()).collect::<Vec<_>>(), ["planner", "builder"], "oldest first");
    }

    #[test]
    fn steps_follow_the_first_handover() {
        let roles = ["planner", "builder-1", "builder-2", "tester", "reviewer"].map(String::from);
        let made = |pairs: &[(&str, &str)]| -> BTreeMap<String, usize> {
            let at = |i: usize| at(&format!("10:{i:02}"));
            let all: Vec<_> =
                pairs.iter().enumerate().map(|(i, (a, b))| (a.to_string(), b.to_string(), at(i))).collect();
            steps(&all, &roles)
        };
        let want = |n: [usize; 5]| -> BTreeMap<String, usize> { roles.iter().cloned().zip(n).collect() };
        let work = [
            ("planner", "builder-1"),
            ("planner", "builder-2"),
            ("builder-1", "reviewer"),
            ("builder-2", "tester"),
            ("tester", "reviewer"),
            ("reviewer", "builder-1"),
        ];
        assert_eq!(made(&work), want([1, 2, 2, 3, 4]));
        assert_eq!(made(&[]), want([1; 5]));
        // a longer way round found later moves everyone after it on
        let late = [("builder-1", "tester"), ("tester", "reviewer"), ("planner", "builder-1"), ("reviewer", "planner")];
        assert_eq!(made(&late), want([1, 2, 1, 3, 4]));
    }

    /// Row 82: an agent at work whose log hasn't been read yet still has a bar.
    #[test]
    fn a_working_agent_with_no_read_log_is_busy_since_the_later_of_its_start_and_the_last_read() {
        let t = |hm: &str| -> Timestamp { format!("2026-11-28T{hm}:00Z").parse().unwrap() };
        let ms = |hm: &str| t(hm).as_millisecond();
        let started = Some(ms("10:05") as f64);
        let span = |busy: &[(i64, i64)], read: &str, now: &str| unread_span(busy, started, Some(t(read)), t(now));
        assert_eq!(span(&[], "10:04", "10:06"), Some((ms("10:05"), ms("10:06"))));
        assert_eq!(span(&[], "10:20", "10:21"), Some((ms("10:20"), ms("10:21"))));
        let before = [(ms("09:00"), ms("09:10"))];
        assert_eq!(span(&before, "10:04", "10:06"), Some((ms("10:05"), ms("10:06"))), "started again: the gap stays");
        assert_eq!(
            span(&[(ms("10:05"), ms("10:06"))], "10:20", "10:21"),
            None,
            "its own work is read: that bar runs on"
        );
        assert_eq!(unread_span(&[], None, None, t("10:21")), None, "no start known: no bar is made up");
        // a second turn after a pause is a bar of its own; one within the gap that joins two bars runs on
        let began = |hm: &str| turn_began(&json!({"created_ms": ms("10:05"), "status_ms": ms(hm)}));
        let first = [(ms("10:05"), ms("10:10"))];
        let turn = |hm: &str| unread_span(&first, began(hm), Some(t("10:12")), t("10:21"));
        assert_eq!(turn("10:20"), Some((ms("10:20"), ms("10:21"))));
        assert_eq!(turn("10:11"), None);
        assert_eq!(turn_began(&json!({"created_ms": 5, "status_ms": null})), Some(5.0), "it has reported no state yet");
        // one that finished since the read has the logs read again, once: a read after its last activity settles it
        let unread =
            |state: &str, read: &str| unread_work(&json!({"state": state, "since_s": 60}), Some(t(read)), t("10:08"));
        assert!(unread(panes::IDLE, "10:04"), "last active 10:07, read 10:04: also with a bar, whose end is old");
        assert!(!unread(panes::IDLE, "10:08"), "read since");
        assert!(!unread(panes::WORKING, "10:04"), "at work: its bar runs on");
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

#[cfg(test)]
mod headline_tests {
    use super::*;

    /// Row 83: an agent paused at a daily limit counts in the title, as it does in the window's list. Alone, the pause
    /// is the title.
    #[test]
    fn the_title_counts_an_agent_paused_at_its_limit() {
        let pane = |role: &str, state: &str| json!({"role": role, "state": state});
        let mut paused = pane("tester", panes::IDLE);
        paused["fix"] = json!({"budget": "tester", "asks": true});
        let bud = json!({"asks": [{"who": "tester", "scope": "tester", "roles": ["tester"]}]});
        let all = [pane("dev", panes::ASKING), paused.clone(), pane("lead", panes::IDLE)];
        let (title, sub) = view::headline(&all, &None, &bud);
        assert_eq!((title.as_str(), sub.as_str()), ("Two agents need you", "The other one is working or done."));
        let (title, _) = view::headline(&[paused.clone(), pane("lead", panes::IDLE)], &None, &bud);
        assert_eq!(title, "Paused at today’s limit");
        // kept paused: the person has answered
        paused["fix"]["asks"] = json!(false);
        let (title, _) = view::headline(&[pane("dev", panes::ASKING), paused, pane("lead", panes::IDLE)], &None, &bud);
        assert_eq!(title, "One agent needs you");
    }
}

#[cfg(test)]
mod saved_team_tests {
    use super::*;
    use crate::testkit::{ENV, FakeCore, Temp};

    /// Team "crew" saved to disk, as New team saves it: a planner and a reviewer that only read, and a builder. Its
    /// terminals are `rows`. The caller holds testkit::ENV.
    fn saved(rows: &[(&str, &str)]) -> (Arc<Brain>, FakeCore, Temp) {
        let tmp = Temp::new();
        // SAFETY: the caller holds testkit::ENV
        unsafe { std::env::set_var("XDG_STATE_HOME", tmp.state()) };
        let project = tmp.git_repo("proj");
        let role = |name: &str, checkout: &str| json!({"name": name, "agent": "claude", "job": name, "kind": name, "checkout": checkout});
        let roles = [role("planner", "read-only"), role("builder", "branch"), role("reviewer", "read-only")];
        newteam::save(project.to_str().unwrap(), &roles, &Map::new(), "crew", &newteam::teams_dir(), None).unwrap();
        let rows: Vec<Value> = rows
            .iter()
            .map(|(role, state)| {
                json!({"address": format!("crew-{role}"), "state": state, "status": {"state": "idle"}, "cwd": project,
                       "created_ms": 1000, "argv": ["claude"],
                       "labels": {team::TEAM: "crew", team::ROLE: role, team::BRIEFED: "1"}})
            })
            .collect();
        let sock = tmp.0.join("core.sock");
        let core = FakeCore::start(
            &sock,
            [("terminal.list", json!({"terminals": rows})), ("terminal.read", json!({"text": "> "}))].into(),
        );
        let rt = Runtime::new("t", Some(sock));
        let starter = Arc::new(Starter::new(rt.clone(), newteam::teams_dir(), Box::new(Default::default)));
        let brain = Brain::new(tmp.0.join("claude"), tmp.0.join("codex"), rt, starter, Arc::new(Answers::new()));
        (Arc::new(brain), core, tmp)
    }

    #[test]
    fn a_saved_team_says_who_edits_and_each_agents_kind() {
        let _env = lock(&ENV);
        let (brain, _core, _tmp) = saved(&[("planner", "live"), ("builder", "live"), ("reviewer", "live")]);
        let built = brain.map("crew").unwrap();
        let pane = |role: &str| objects(&built, "panes").into_iter().find(|p| p["role"] == role).unwrap();
        assert_eq!(pane("builder")["edits"], true, "{built}");
        assert_eq!(pane("reviewer")["edits"], false, "{built}");
        assert_eq!(pane("planner")["kind"], "planner", "{built}");
    }

    /// Only tasks for a teammate count, and only today's; a task it kept, and one the person gave, are not its step.
    #[test]
    fn the_details_list_the_tasks_an_agent_gave_out() {
        let _env = lock(&ENV);
        let (brain, _core, _tmp) = saved(&[("planner", "live"), ("builder", "live"), ("reviewer", "live")]);
        let now = status::now_utc();
        let add = |title: &str, role: &str, by: &str, at: Timestamp| {
            crate::tasks::add("crew", title, Some(role), by, Some(at)).unwrap();
        };
        add("Add retry metrics", "builder", "planner", now);
        add("Check the retry tests", "reviewer", "planner", now);
        add("Write the plan", "planner", "planner", now);
        add("Fix the login page", "builder", "you", now);
        add("Yesterday's task", "builder", "planner", now - jiff::SignedDuration::from_hours(26));
        let gave = |role: &str| -> Vec<Value> {
            let d = brain.detail("crew", role).unwrap();
            objects(&d, "recent").into_iter().filter(|r| r["parts"].is_array()).collect()
        };
        let steps = gave("planner");
        assert_eq!(steps.len(), 1, "{steps:?}");
        assert_eq!(steps[0]["text"], "Gave out 2 tasks");
        assert_eq!(steps[0]["ms"], now.as_millisecond());
        assert_eq!(
            steps[0]["parts"],
            json!([{"role": "builder", "text": "Add retry metrics"}, {"role": "reviewer", "text": "Check the retry tests"}])
        );
        assert!(gave("builder").is_empty());
    }

    #[test]
    fn a_reviewer_reads_only_the_work_whose_agent_asked_it() {
        let pane = |kind: &str, state: &str, by: Value| json!([{"role": "reviewer", "kind": kind, "state": state, "turn_by": by}]);
        let of = |p: Value| reading(p.as_array().unwrap(), "tester");
        assert_eq!(of(pane("reviewer", "working", json!("tester"))), Some("reviewer".into()));
        assert_eq!(of(pane("reviewer", "working", json!("builder"))), None);
        assert_eq!(of(pane("reviewer", "working", Value::Null)), None);
        assert_eq!(of(pane("reviewer", "idle", json!("tester"))), None);
        assert_eq!(of(pane("builder", "working", json!("tester"))), None);
    }

    /// A turn the log hasn't shown yet is not the last one's: the hook says "working" first.
    #[test]
    fn the_view_says_whose_work_a_reviewer_reads() {
        let _env = lock(&ENV);
        let (brain, core, tmp) = saved(&[]);
        let now = status::now_utc();
        let copy = |role: &str| {
            let dir = tmp.0.join(role);
            std::fs::create_dir_all(&dir).unwrap();
            dir
        };
        let rows: Vec<Value> = ["builder", "reviewer"]
            .iter()
            .map(|role| {
                json!({"address": format!("crew-{role}"), "state": "live", "cwd": copy(role), "argv": ["claude"],
                       "status": {"state": "working"}, "status_ms": now.as_millisecond() - 1000, "created_ms": 1000,
                       "labels": {team::TEAM: "crew", team::ROLE: role, team::BRIEFED: "1"}})
            })
            .collect();
        core.answer_each("terminal.list", move |_, _| json!({"terminals": rows}));
        let logs = tmp.0.join("claude/-reviewer");
        std::fs::create_dir_all(&logs).unwrap();
        let at = |s: i64| (now - jiff::SignedDuration::from_secs(s)).to_string();
        let shown = |text: &str, stop: Value| {
            let cwd = copy("reviewer");
            let log = [
                json!({"type": "user", "timestamp": at(20), "cwd": cwd, "message": {"content": text}}),
                json!({"type": "assistant", "timestamp": at(10), "cwd": cwd, "requestId": "1",
                       "message": {"id": "m", "stop_reason": stop, "usage": {"input_tokens": 1, "output_tokens": 1},
                                   "content": [{"type": "text", "text": "Reading it now."}]}}),
            ];
            std::fs::write(logs.join("s.jsonl"), log.map(|r| format!("{r}\n")).concat()).unwrap();
            let map = brain.map("crew").unwrap();
            assert!(objects(&map, "panes").iter().all(|p| p.get("turn_by").is_none()), "{map}");
            let reviewer = objects(&map, "panes").into_iter().find(|p| p["role"] == "reviewer").unwrap();
            assert_eq!(reviewer["state"], "working", "{map}");
            let reading = reviewer.get("reading").cloned();
            assert_eq!(brain.reviewer_reading("crew", "builder").is_some(), reading.is_some());
            reading
        };
        let from_builder = "<asm from=\"t2 builder\">Ready to review</asm>";
        assert_eq!(shown(from_builder, Value::Null), Some(json!("builder")));
        assert_eq!(shown(from_builder, json!("end_turn")), None, "a newer turn runs, and its sender isn't known yet");
        assert_eq!(shown("<asm from=\"t9 stranger\">Look</asm>", Value::Null), None, "not in this team");
        assert_eq!(shown("What does retry.py do?", Value::Null), None, "the person asked");
    }

    #[test]
    fn an_outside_session_leaves_a_stopped_teams_name() {
        let row = |team: &str, state: &str| json!({"state": state, "labels": {team::TEAM: team}});
        let rows = [row("shop", "finished"), row("api", "finished"), row("api", "live")];
        let mut groups = ["shop", "api", "docs"].map(|n| (n.to_string(), ()));
        beside_stopped(&mut groups, &rows);
        assert_eq!(groups.map(|g| g.0), ["shop-outside", "api", "docs"]);
    }

    #[test]
    fn the_timeline_has_todays_handovers_and_each_agents_step() {
        let _env = lock(&ENV);
        let (brain, _core, tmp) = saved(&[("planner", "live"), ("builder", "live")]);
        let now = status::now_utc();
        let asked = midnight(now);
        let logs = tmp.0.join("claude/-proj");
        std::fs::create_dir_all(&logs).unwrap();
        // the agents share a folder here, which is the planner's: the first row's
        let text = "<asm from=\"crew-builder builder\">Ready</asm>";
        let mut log = vec![json!({"type": "user", "timestamp": asked.to_string(), "cwd": tmp.0.join("proj"),
                                  "message": {"content": text}})];
        log.extend((0..3).map(|i| {
            json!({"type": "assistant", "timestamp": asked.to_string(), "cwd": tmp.0.join("proj"), "requestId": i,
                   "message": {"id": format!("m{i}"), "usage": {"input_tokens": 1, "output_tokens": 1}, "content": []}})
        }));
        let log: String = log.iter().map(|r| format!("{r}\n")).collect();
        std::fs::write(logs.join("s.jsonl"), log).unwrap();
        brain.today.refresh(now);
        let got = brain.timeline("crew").unwrap();
        assert_eq!(got["handovers"], json!([{"from": "builder", "to": "planner", "at": asked.to_string()}]), "{got}");
        let step = |role: &str| objects(&got, "roles").iter().find(|r| r["role"] == role).unwrap()["step"].clone();
        assert_eq!((step("builder"), step("planner")), (json!(1), json!(2)), "{got}");
        let spans = |t: &Value| objects(t, "roles").iter().find(|r| r["role"] == "planner").unwrap()["spans"].clone();
        assert_ne!(spans(&got), json!([]), "{got}");
        // a new agent under a removed one's name starts with an empty line
        live::record(live::Record {
            action: "stop_agent",
            agent: "planner",
            reason: REMOVED,
            team: Some("crew"),
            ..Default::default()
        });
        let got = brain.timeline("crew").unwrap();
        assert_eq!((spans(&got), &got["handovers"]), (json!([]), &json!([])), "{got}");
    }

    #[test]
    fn sign_in_finds_an_agent_of_a_saved_team() {
        let _env = lock(&ENV);
        let (brain, _core, _tmp) = saved(&[]);
        // the fake core opens no terminal, so a found agent fails later, with other words
        let said = |role: &str| brain.signin("crew", role).unwrap_err().message;
        assert_eq!(said("ghost"), "No agent named ghost in crew.");
        assert!(!said("builder").starts_with("No agent named"), "{}", said("builder"));
    }

    #[test]
    fn an_agents_work_is_the_card_it_took_up_last() {
        let _env = lock(&ENV);
        let (brain, _core, _tmp) = saved(&[("builder", "live")]);
        let at = |ms: i64| Some(Timestamp::from_millisecond(ms).unwrap());
        let add = |title: &str, status: &str, ms: i64| {
            let c = tasks::add("crew", title, Some("builder"), "you", at(ms)).unwrap();
            tasks::r#move("crew", c["id"].as_str().unwrap(), status, None, false, at(ms)).unwrap();
        };
        let work = || brain.work("crew", "builder");
        add("Old", "review", 1000);
        add("Newer", "review", 2000);
        assert_eq!((&work()["task"], &work()["doing"]), (&json!("Newer"), &json!(false)), "finished: its last one");
        add("Now", "doing", 3000);
        add("Later", "review", 4000);
        assert_eq!((&work()["task"], &work()["doing"]), (&json!("Now"), &json!(true)));
    }

    #[test]
    fn the_map_counts_done_review_and_all_tasks() {
        let _env = lock(&ENV);
        let (brain, _core, _tmp) = saved(&[("planner", "live")]);
        tasks::add_once("crew", "Retry backoff for payments", Some("planner"), true).unwrap();
        let built = brain.map("crew").unwrap();
        assert!(built.get("tasks").is_none(), "the team's own card alone counts none: {built}");
        for (title, status) in [("Backoff", "done"), ("Tests", "review"), ("Metrics", "todo"), ("Docs", "doing")] {
            let c = tasks::add("crew", title, None, "you", None).unwrap();
            tasks::r#move("crew", text(&c, "id"), status, None, false, None).unwrap();
        }
        let built = brain.map("crew").unwrap();
        assert_eq!(built["tasks"], json!({"done": 1, "review": 1, "total": 4, "todo": ["Metrics"]}), "{built}");
        assert_eq!((&built["open_tasks"], &built["own_task_open"]), (&json!(4), &json!(true)), "{built}");
        // a removed card that comes back goes to the end of the board, not of this list
        let later = Timestamp::now() + jiff::SignedDuration::from_hours(1);
        tasks::add("crew", "Traces", None, "you", Some(later)).unwrap();
        let metrics = objects(&tasks::board("crew"), "cards").into_iter().find(|c| c["title"] == "Metrics").unwrap();
        tasks::remove("crew", text(&metrics, "id")).unwrap();
        tasks::undo("crew", text(&metrics, "id"), None).unwrap();
        assert_eq!(brain.map("crew").unwrap()["tasks"]["todo"], json!(["Metrics", "Traces"]), "oldest first");
        // a finished card taken off the board still counts as done
        let backoff = objects(&tasks::board("crew"), "cards").into_iter().find(|c| c["title"] == "Backoff").unwrap();
        tasks::remove("crew", text(&backoff, "id")).unwrap();
        let counts = brain.map("crew").unwrap()["tasks"].clone();
        assert_eq!((&counts["done"], &counts["total"]), (&json!(1), &json!(5)), "{counts}");
        assert!(tasks::undo("crew", text(&backoff, "id"), None).unwrap()["cleared"].is_null(), "Undo puts it back");
    }

    #[test]
    fn an_asking_agent_names_the_card_that_waits() {
        let _env = lock(&ENV);
        let (brain, _core, _tmp) = saved(&[("planner", "live"), ("builder", "live")]);
        let holds = || {
            let built = brain.map("crew").unwrap();
            let pane = |role: &str| objects(&built, "panes").into_iter().find(|p| p["role"] == role).unwrap();
            assert!(pane("builder").get("holds").is_none(), "{built}");
            pane("planner").get("holds").cloned()
        };
        let waits = |title: &str, role: Option<&str>, by: &str, status: &str| {
            let c = tasks::add("crew", title, role, by, None).unwrap();
            tasks::r#move("crew", text(&c, "id"), status, None, true, None).unwrap();
        };
        waits("Add retry metrics", None, "planner", "done");
        waits("Rename the module", Some("builder"), "planner", "todo");
        let asks = || crate::reports::save("crew", "planner", "need_decision", "Flag or main?", None, None).unwrap();
        asks();
        assert_eq!(holds(), None, "a done card, and another agent's");
        let title = "Add retry metrics to the dashboard";
        waits(title, None, "planner", "todo");
        assert_eq!(holds(), Some(json!(title)));
        crate::reports::clear("crew", "planner");
        assert_eq!(holds(), None, "it no longer asks");
    }

    /// The switcher's dot: how many agents of a running team have changes to review, from the review list's last answer.
    #[test]
    fn a_running_team_says_how_many_agents_have_changes_to_review() {
        let _env = lock(&ENV);
        let (brain, _core, _tmp) = saved(&[("planner", "live"), ("builder", "live")]);
        let to_review = || brain.teams()["teams"][0].get("to_review").cloned();
        assert_eq!(to_review(), None, "not known yet");
        let row = |team: &str, role: &str| json!({"team": team, "role": role});
        brain.note_to_review(&[row("crew", "builder"), row("crew", "builder-2"), row("shop", "dev")]);
        assert_eq!(to_review(), Some(json!(2)));
        brain.note_to_review(&[row("shop", "dev")]);
        assert_eq!(to_review(), Some(json!(0)), "reviewed since");
    }

    #[test]
    fn the_teams_own_open_task_is_told_apart() {
        let _env = lock(&ENV);
        let (brain, _core, _tmp) = saved(&[("reviewer", "finished")]);
        let own = tasks::add_once("crew", "Review the sign-in code", Some("reviewer"), true).unwrap();
        let built = brain.map("crew").unwrap();
        assert_eq!((&built["open_tasks"], &built["own_task_open"]), (&json!(1), &json!(true)), "{built}");
        tasks::add("crew", "Fix the timeout", None, "you", None).unwrap();
        tasks::r#move("crew", own["id"].as_str().unwrap(), "done", None, false, None).unwrap();
        let built = brain.map("crew").unwrap();
        assert_eq!((&built["open_tasks"], &built["own_task_open"]), (&json!(1), &json!(false)), "{built}");
    }
}

/// Why a bring-in may not stop the old agents.
#[derive(Debug, PartialEq)]
enum NotSettled {
    Failed,
    /// A new agent has a question for the person first.
    Asks,
    /// Still starting at the last look.
    Slow,
    /// It started and had not reported when the start ended: it runs, and gets its first instruction once it does.
    Quiet,
    /// No record of the start.
    Lost,
}

/// Added to the brief of an agent brought in: it has a conversation to go on with, and no task of its own.
const MOVED: &str = "You were moved into Assieme in the middle of the conversation above. Go on with what you were \
     doing there, now in this copy. When that work is done, or if it was done already, say so and wait for a message: \
     having no task assigned here is not a problem to report.";

/// Whether a bring-in may stop the old agents: only once `team`'s latest start with one of `roles` is found and done
/// without a failed agent. `records` is asked up to `tries` times, `pause` apart.
fn start_settled(
    team: &str,
    roles: &[&str],
    records: &dyn Fn() -> Vec<Value>,
    tries: u32,
    pause: std::time::Duration,
) -> Result<(), NotSettled> {
    // a running team has a record for each agent added to it
    let ours = |r: &Value| r["team"] == team && objects(r, "roles").iter().any(|x| roles.contains(&text(x, "role")));
    let asks = |x: &Value| x["state"] == "needs-you" && roles.contains(&text(x, "role"));
    for n in 0..tries {
        match records().into_iter().rfind(ours) {
            None => return Err(NotSettled::Lost),
            Some(r) if r["done"] == true && newteam::start_failed(&r) => {
                let bad = |x: &Value| ["failed", "exited"].contains(&text(x, "state"));
                // no agent reported in time, so the start took the last line of one's screen for its error: that one runs
                let screen = |x: &Value| x["state"] == "not-reporting" && x["detail"] == r["error"];
                let error = !r["error"].is_null() && !objects(&r, "roles").iter().any(screen);
                let ended = error || objects(&r, "roles").iter().any(bad);
                return Err(if ended { NotSettled::Failed } else { NotSettled::Quiet });
            }
            Some(r) if objects(&r, "roles").iter().any(asks) => return Err(NotSettled::Asks),
            Some(r) if r["done"] == true => return Ok(()),
            Some(_) if n + 1 < tries => std::thread::sleep(pause),
            Some(_) => {}
        }
    }
    Err(NotSettled::Slow)
}

/// The agents' names in use as folders of copies in `project`: a brought-in agent's conversation is copied for the
/// folder of its name, so it takes one that is free.
fn copies(project: &str) -> BTreeSet<String> {
    let all = std::fs::read_dir(Path::new(project).join(".assieme/worktrees")).into_iter().flatten().flatten();
    all.map(|e| e.file_name().to_string_lossy().into_owned()).collect()
}

/// The first of builder, builder-2, … not in `taken`.
fn free_builder(taken: &BTreeSet<String>) -> String {
    (1..)
        .map(|n| if n == 1 { "builder".to_string() } else { format!("builder-{n}") })
        .find(|n| !taken.contains(n))
        .unwrap_or_default()
}

/// Asks the agent that hands `role` its work to split its task, and tells `role`, paused as its memory keeps filling up,
/// to wait for a smaller part.
fn ask_to_split(rt: &Runtime, team_name: &str, role: &str, by: &str) -> Value {
    let labels = BTreeMap::from([(team::TEAM.to_string(), team_name.to_string())]);
    let rows = match rt.list(&labels, true) {
        Ok(rows) => rows,
        Err(e) => return json!({"ok": false, "detail": e.message}),
    };
    // its lead can run at another address by now, so it is looked up by name
    let names = view::aliases(&rows);
    let runs = |name: &str| rows.iter().find(|x| x["state"] == "live" && x["labels"][team::ROLE] == name);
    let lead = runs(role).and_then(|m| names.get(m["parent"].as_str()?));
    let Some(to) = lead.and_then(|l| runs(l)) else {
        return json!({"ok": false, "detail": format!("The agent that hands {role} its work no longer runs.")});
    };
    let lead = text(&to["labels"], team::ROLE);
    let words = format!(
        "assieme: `{role}`'s memory kept filling up, so its task is likely too large for one agent. It commits what it \
         has and waits for you. Split the rest of its task into smaller parts and send it the first one."
    );
    let ask = || -> Result<(), String> {
        // one that is paused gets it once it carries on
        let held = |e: std::io::Error| e.to_string();
        if budget::hold(team_name, lead, "Assieme", &words).map_err(held)?
            || fixes::hold(team_name, lead, "Assieme", &words).map_err(held)?
        {
            return Ok(());
        }
        let from = quiet::Sender { name: "Assieme", caller: None };
        quiet::send_or_hold(rt, text(to, "address"), &words, &from).map(drop).map_err(|e| e.message)
    };
    let done = fixes::split(team_name, role, lead, rt, ask);
    if done["detail"] == fixes::GONE {
        return done; // a second press
    }
    live::record(live::Record {
        action: "send",
        agent: lead,
        reason: "Its memory kept filling up.",
        failed: done["ok"] == false,
        detail: text(&done, "detail"),
        team: Some(team_name),
        by,
        extra: Map::from_iter([("title".into(), json!(format!("Asked {lead} to split {role}’s task")))]),
        ..Default::default()
    });
    done
}

#[cfg(test)]
mod bring_in_tests {
    use super::*;

    fn rec(done: bool, failed: bool) -> Value {
        let state = if failed { "failed" } else { "live" };
        json!({"team": "notes-2", "done": done, "roles": [{"role": "builder", "state": state}]})
    }

    /// The old agents stop only once the new team's start is found, done and not failed.
    #[test]
    fn the_old_agents_stop_only_after_a_good_start() {
        let pause = std::time::Duration::ZERO;
        let settled = |recs: Vec<Value>| start_settled("notes-2", &["builder"], &move || recs.clone(), 3, pause);
        assert_eq!(settled(vec![rec(true, false)]), Ok(()));
        assert!(settled(vec![rec(true, true)]) == Err(NotSettled::Failed));
        let mut quiet = rec(true, false);
        quiet["roles"][0]["state"] = json!("not-reporting");
        assert_eq!(settled(vec![quiet.clone()]), Err(NotSettled::Quiet), "it runs, and may report later");
        (quiet["roles"][0]["detail"], quiet["error"]) = (json!("Which one?"), json!("Which one?"));
        assert_eq!(settled(vec![quiet.clone()]), Err(NotSettled::Quiet), "it waits at a question of its own");
        quiet["error"] = json!("no folder");
        assert_eq!(settled(vec![quiet]), Err(NotSettled::Failed));
        assert_eq!(settled(vec![rec(false, false)]), Err(NotSettled::Slow));
        assert_eq!(settled(vec![json!({"team": "other", "done": true})]), Err(NotSettled::Lost));
        // done on the third look: it waits for it
        let looks = std::sync::atomic::AtomicU32::new(0);
        let later = || vec![rec(looks.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 2, false)];
        assert_eq!(start_settled("notes-2", &["builder"], &later, 3, pause), Ok(()));
    }

    use crate::testkit::{ENV, FakeCore, Temp, wait_until};
    use std::process::Command;
    use std::time::Duration;

    /// Agents started outside Assieme in `proj`, a fresh repository with an edited and a new file: `terminals` programs
    /// named `claude` run there, and one conversation is in Claude Code's logs. A start in Assieme works.
    struct Outside {
        brain: Arc<Brain>,
        core: FakeCore,
        project: PathBuf,
        pids: Vec<i32>,
        tmp: Temp,
        _env: std::sync::MutexGuard<'static, ()>,
    }

    impl Drop for Outside {
        fn drop(&mut self) {
            self.pids.iter().for_each(|p| unsafe { _ = libc::kill(*p, libc::SIGKILL) });
        }
    }

    fn out(cmd: &mut Command) -> String {
        String::from_utf8_lossy(&cmd.output().unwrap().stdout).trim().to_string()
    }

    fn outside(terminals: usize) -> Outside {
        let env = lock(&ENV);
        let tmp = Temp::new();
        tmp.set_env();
        let project = tmp.git_repo("proj").canonicalize().unwrap();
        std::fs::write(project.join("README"), "edited\n").unwrap();
        std::fs::write(project.join("new.txt"), "new\n").unwrap();
        for dir in ["bin", "own"] {
            std::fs::create_dir(tmp.0.join(dir)).unwrap();
        }
        let cli = tmp.0.join("bin/claude");
        std::fs::write(&cli, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&cli, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        // SAFETY: the test holds testkit::ENV
        unsafe { std::env::set_var("PATH", format!("{}:/usr/bin:/bin:/usr/sbin", tmp.0.join("bin").display())) };
        let program = tmp.0.join("own/claude");
        // macOS ends a copy of its own programs, so one is built with the compiler that links these tests
        let source = tmp.0.join("own/claude.c");
        std::fs::write(&source, "#include <unistd.h>\nint main(void) { return sleep(300); }\n").unwrap();
        assert!(Command::new("cc").arg("-o").arg(&program).arg(&source).status().unwrap().success());
        // from a shell that ends, so that an ended one leaves no process behind for this test to collect
        let start = || {
            let mut sh = Command::new("sh");
            sh.args(["-c", "\"$0\" >/dev/null 2>&1 & echo $!"]).arg(&program).current_dir(&project);
            out(&mut sh).parse().unwrap()
        };
        let pids: Vec<i32> = (0..terminals).map(|_| start()).collect();
        let dir = tmp.0.join("claude/-proj");
        std::fs::create_dir_all(&dir).unwrap();
        let line = json!({"type": "user", "cwd": project, "sessionId": "old", "timestamp": Timestamp::now().to_string(),
                          "message": {"role": "user", "content": "Fix the timeout"}});
        std::fs::write(dir.join("old.jsonl"), format!("{line}\n")).unwrap();
        settings::set_value("show_found_teams", &json!(true), None).unwrap();
        let sock = tmp.0.join("core.sock");
        let core = FakeCore::start(
            &sock,
            [
                ("terminal.list", json!({"terminals": []})),
                ("terminal.run", json!({"address": "t-new"})),
                ("terminal.get", json!({"state": "live", "status": {"state": "idle"}})),
                ("terminal.read", json!({"text": "> "})),
                ("terminal.send", json!({})),
                ("terminal.label", json!({})),
                ("terminal.keys", json!({})),
                ("terminal.kill", json!({})),
            ]
            .into(),
        );
        let rt = Runtime::new("t", Some(sock));
        let starter = Arc::new(newteam::Starter::new(rt.clone(), newteam::teams_dir(), Box::new(Default::default)));
        let answers = Arc::new(crate::answers::Answers::new());
        let brain = Arc::new(Brain::new(tmp.0.join("claude"), tmp.0.join("codex"), rt, starter, answers));
        Outside { brain, core, project, pids, tmp, _env: env }
    }

    impl Outside {
        fn call(&self, method: &str, params: Value) -> Result<Value, BrainError> {
            let table = Brain::handlers(self.brain.clone());
            let (_, run) = table.iter().find(|(name, _)| *name == method).unwrap();
            run(params, &crate::server::Call { by: crate::server::By::You })
        }

        /// The found agent's name and its group's.
        fn names(&self) -> (String, String) {
            let (_, groups) = self.brain.found(status::now_utc());
            assert_eq!((groups.len(), groups[0].1.len()), (1, 1), "{groups:?}");
            (groups[0].1[0].name.clone(), groups[0].0.clone())
        }

        fn bring_in(&self, stop_old: bool) -> Result<Value, BrainError> {
            self.call("agent.bring_in", json!({"name": self.names().0, "stop_old": stop_old}))
        }

        fn alive(&self) -> Vec<bool> {
            self.pids.iter().map(|p| unsafe { libc::kill(*p, 0) } == 0).collect()
        }

        fn git(&self, args: &[&str]) -> String {
            out(Command::new("git").arg("-C").arg(&self.project).args(args))
        }
    }

    fn titles() -> Vec<String> {
        live::recent_actions(None, 0).iter().map(|r| text(r, "title").to_string()).collect()
    }

    #[test]
    fn unsaved_edits_come_along() {
        for whole_team in [false, true] {
            let o = outside(1);
            let was = || (o.git(&["status", "--porcelain"]), o.git(&["rev-parse", "HEAD"]), o.git(&["diff"]));
            let before = was();
            if whole_team {
                let got = o.call("team.bring_in", json!({"team": o.names().1, "stop_old": true})).unwrap();
                assert_eq!(got["agents"], 1);
                wait_until("the old one's stop", Duration::from_secs(20), || o.alive() == [false]);
            } else {
                let got = o.bring_in(true).unwrap();
                assert_eq!((&got["role"], &got["old"]), (&json!("builder"), &json!("stopped")));
                assert_eq!(o.alive(), [false]);
            }
            let copies = o.project.join(".assieme/worktrees");
            let copy = std::fs::read_dir(copies).unwrap().next().unwrap().unwrap().path();
            assert_eq!(std::fs::read_to_string(copy.join("README")).unwrap(), "edited\n");
            assert_eq!(std::fs::read_to_string(copy.join("new.txt")).unwrap(), "new\n");
            assert_eq!(was(), before, "the old folder stays as it was");
            assert!(!titles().iter().any(|t| t.contains("after the move")), "{:?}", titles());
        }
    }

    #[test]
    fn edits_after_the_save_are_named_in_activity() {
        let o = outside(1);
        let file = o.project.join("README");
        o.core.answer_each("terminal.run", move |_, _| {
            std::fs::write(&file, "edited later\n").unwrap();
            json!({"address": "t-new"})
        });
        assert_eq!(o.bring_in(true).unwrap()["old"], "stopped");
        let line = "Edits `builder` made after the move stay in its old folder.";
        assert!(titles().iter().any(|t| t == line), "{:?}", titles());
    }

    #[test]
    fn a_folder_that_cannot_be_saved_refuses_first() {
        let o = outside(1);
        let (name, group) = o.names();
        let refused = |why: &str| {
            for (method, key, value) in [("agent.bring_in", "name", &name), ("team.bring_in", "team", &group)] {
                let e = o.call(method, json!({key: value, "stop_old": true})).unwrap_err();
                assert!(e.message.contains(why), "{method}: {}", e.message);
            }
            assert!(o.core.calls("terminal.run").is_empty() && o.alive() == [true]);
            assert!(!o.project.join(".assieme").exists() && !newteam::teams_dir().join(&group).exists());
            assert_eq!(std::fs::read_dir(o.tmp.0.join("claude")).unwrap().count(), 1, "a copied conversation");
        };
        let merging = o.project.join(".git/MERGE_HEAD");
        std::fs::write(&merging, o.git(&["rev-parse", "HEAD"])).unwrap();
        refused("Finish it first");
        std::fs::remove_file(&merging).unwrap();
        // SAFETY: the test holds testkit::ENV
        unsafe { std::env::set_var("HOME", &o.project) };
        refused("too large");
    }

    #[test]
    fn the_old_session_stops_only_once_the_new_one_runs() {
        let o = outside(1);
        o.core.refuse("terminal.run", "internal", "no terminal");
        let e = o.bring_in(true).unwrap_err();
        assert!(e.message.contains("builder didn't start"), "{}", e.message);
        assert_eq!(o.alive(), [true]);
        assert!(titles().iter().any(|t| t.starts_with("Kept the old agent of")), "{:?}", titles());
    }

    #[test]
    fn two_of_one_kind_in_one_folder_are_kept() {
        let o = outside(2);
        assert_eq!(o.bring_in(true).unwrap()["old"], "kept");
        assert_eq!(o.alive(), [true, true]);
        assert!(titles().iter().any(|t| t.starts_with("Kept 1 old agent")), "{:?}", titles());
    }

    #[test]
    fn the_old_session_stays_unless_the_app_asks_to_stop_it() {
        let o = outside(1);
        let got = o.call("agent.bring_in", json!({"name": o.names().0})).unwrap();
        assert_eq!(got["old"], "kept");
        wait_until("the start", Duration::from_secs(20), || {
            o.brain.starter.records().iter().all(|r| r["done"] == true)
        });
        assert_eq!(o.alive(), [true]);
    }

    impl Outside {
        /// Brought in, and the new one asks first.
        fn asks(&self) -> Value {
            self.core.answer("terminal.get", json!({"state": "live", "status": {"state": "blocked"}}));
            let got = self.bring_in(true).unwrap();
            assert_eq!(got["old"], "asks");
            got
        }

        /// The new one's terminal from now on: whether it has its first instruction, and its command.
        fn new_one(&self, got: &Value, briefed: &str, argv: &[&str]) {
            let labels = json!({team::TEAM: got["team"], team::ROLE: "builder", team::BRIEFED: briefed});
            let row = json!({"address": "t-new", "state": "live", "labels": labels, "argv": argv});
            self.core.answer("terminal.list", json!({"terminals": [row]}));
        }
    }

    const RESUMED: [&str; 3] = ["claude", "--resume", "old"];

    fn said(what: &str) -> bool {
        let row = |r: &Value| text(r, "title").contains(what) || text(r, "reason").contains(what);
        live::recent_actions(None, 0).iter().any(row)
    }

    /// It asks to sign in, about a long conversation or for a review of its hooks: the old one stays until the new one has
    /// its first instruction.
    #[test]
    fn the_old_session_stops_once_the_new_ones_question_is_answered() {
        let o = outside(1);
        let (agent, group) = o.names();
        let got = o.asks();
        o.new_one(&got, "0", &RESUMED);
        assert!(said("has a question for you first"), "{:?}", live::recent_actions(None, 0));
        let again = o.call("agent.bring_in", json!({"name": agent, "stop_old": true})).unwrap();
        assert_eq!(again, got, "asked again: the same answer");
        assert!(o.call("team.bring_in", json!({"team": group})).unwrap_err().message.contains("already being"));
        assert_eq!(o.core.calls("terminal.run").len(), 1, "and no second agent");
        std::thread::sleep(NEW_AGENT_GONE + Duration::from_secs(3)); // looked at twice, and there all the time
        assert_eq!(o.alive(), [true]);
        o.new_one(&got, "1", &RESUMED);
        wait_until("the old one's stop", Duration::from_secs(20), || o.alive() == [false]);
        wait_until("its row", Duration::from_secs(20), || said("Stopped the old agent of"));
        wait_until("the end of the watch", Duration::from_secs(20), || lock(&BRINGING).is_empty());
    }

    /// The person stopped the new one at its question: what they do in the old one from then on is not cut short.
    #[test]
    fn the_old_session_stays_when_the_new_one_ends_at_its_question() {
        let o = outside(1);
        o.asks();
        wait_until("the end of the watch", Duration::from_secs(20), || said("never got to work"));
        assert_eq!(o.alive(), [true]);
    }

    /// Start fresh, or a second restart: the new one works, and doesn't know the conversation.
    #[test]
    fn the_old_session_stays_when_the_new_one_starts_without_the_conversation() {
        let o = outside(1);
        let got = o.asks();
        o.new_one(&got, "1", &["claude"]);
        wait_until("the end of the watch", Duration::from_secs(20), || said("without the conversation"));
        assert_eq!(o.alive(), [true]);
    }

    /// The person kept working in the old one while the question waited: its last part is only there.
    #[test]
    fn the_old_session_stays_when_its_conversation_went_on() {
        let o = outside(1);
        let got = o.asks();
        let log = std::fs::OpenOptions::new().append(true).open(o.tmp.0.join("claude/-proj/old.jsonl"));
        std::io::Write::write_all(&mut log.unwrap(), b"{}\n").unwrap();
        o.new_one(&got, "1", &RESUMED);
        wait_until("the end of the watch", Duration::from_secs(20), || said("went on after the move"));
        assert_eq!(o.alive(), [true]);
    }

    /// The person closed the old one while the question waited, and began another in the same folder.
    #[test]
    fn a_session_begun_since_is_never_stopped() {
        let mut o = outside(1);
        let got = o.asks();
        o.new_one(&got, "0", &RESUMED);
        assert!(end_all(&o.pids.iter().copied().collect()));
        o.also_runs("claude", "2.1.99");
        o.new_one(&got, "1", &RESUMED);
        wait_until("the end of the watch", Duration::from_secs(20), || lock(&BRINGING).is_empty());
        assert_eq!(o.alive(), [false, true]);
    }

    #[test]
    fn files_that_may_hold_passwords_are_named() {
        let o = outside(1);
        for f in [".env", "secrets.py"] {
            std::fs::write(o.project.join(f), "x\n").unwrap();
        }
        std::fs::create_dir(o.project.join("node_modules")).unwrap();
        std::fs::write(o.project.join("node_modules/a.js"), "x\n").unwrap();
        assert_eq!(o.bring_in(true).unwrap()["old"], "stopped");
        let line = "`.env` and `secrets.py` stay in the old folder of `builder`";
        assert!(titles().iter().any(|t| t == line), "{:?}", titles());
    }

    impl Outside {
        /// Another program running in `proj`: `name`, a link to a file named `file`.
        fn also_runs(&mut self, name: &str, file: &str) {
            let dir = self.tmp.0.join("other bin");
            std::fs::create_dir_all(dir.join("versions")).unwrap();
            let (link, real) = (dir.join(name), dir.join("versions").join(file));
            let source = self.tmp.0.join("own/claude.c");
            assert!(Command::new("cc").arg("-o").arg(&real).arg(source).status().unwrap().success());
            std::os::unix::fs::symlink(&real, &link).unwrap();
            let mut sh = Command::new("sh");
            sh.args(["-c", "\"$0\" >/dev/null 2>&1 & echo $!"]).arg(&link).current_dir(&self.project);
            self.pids.push(out(&mut sh).parse().unwrap());
        }
    }

    /// Claude Code's own installer makes `claude` a link to a file named after its version, and macOS names the
    /// program after that file.
    #[test]
    fn a_session_of_claude_codes_own_installer_is_stopped() {
        let mut o = outside(0);
        o.also_runs("claude", "2.1.99");
        assert_eq!(o.bring_in(true).unwrap()["old"], "stopped", "{:?}", titles());
        assert_eq!(o.alive(), [false]);
    }

    #[test]
    fn two_sessions_of_different_installers_are_kept() {
        let mut o = outside(1);
        o.also_runs("claude", "2.1.99");
        assert_eq!(o.bring_in(true).unwrap()["old"], "kept");
        assert_eq!(o.alive(), [true, true]);
        assert!(titles().iter().any(|t| t.starts_with("Kept 1 old agent")), "{:?}", titles());
    }

    /// The session has ended by itself, and a program whose name only begins the same runs in its folder.
    #[test]
    fn a_program_with_a_longer_name_is_not_stopped() {
        let mut o = outside(0);
        o.also_runs("claude-monitor", "claude-monitor");
        assert_eq!(o.bring_in(true).unwrap()["old"], "kept");
        assert_eq!(o.alive(), [true]);
    }

    /// A running team's records hold every start of it: only the one of the agent that was added counts.
    #[test]
    fn an_added_agents_own_start_decides() {
        let rec = |role: &str, done: bool, failed: bool| {
            let mut r = rec(done, failed);
            r["roles"][0]["role"] = json!(role);
            r
        };
        let settled =
            |recs: Vec<Value>| start_settled("notes-2", &["builder-2"], &move || recs.clone(), 2, Duration::ZERO);
        assert!(settled(vec![rec("builder", true, false), rec("builder-2", false, false)]).is_err());
        assert!(settled(vec![rec("builder", true, false), rec("builder-2", true, true)]).is_err());
        assert_eq!(settled(vec![rec("builder", true, true), rec("builder-2", true, false)]), Ok(()));
        assert_eq!(settled(vec![rec("builder-2", true, true), rec("builder-2", true, false)]), Ok(()), "a second try");
    }
}
