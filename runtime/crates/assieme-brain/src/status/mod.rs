//! F1 live health and F2 stall alarm: what each agent is doing right now, read from its own logs.
//! States: working, stuck, waiting on subagents, waiting on you, idle with work waiting, idle, exited. Only the tail of
//! each log is read, so polling stays cheap on large sessions.
use crate::adapters::{
    Bad, Read, as_text, command_label, decode_ignore, get, get_str, get_true, id_of, int, loads, or_obj, output_text,
    program, secs, wake_sender,
};

use crate::detect;
use crate::model::HUMAN;
use crate::prelude::*;
use crate::util;
use regex::Regex;
use serde_json::json;
use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Instant, SystemTime};

pub use crate::model::parse_ts;

mod read;
mod recent;
mod waits;
#[cfg(test)]
pub(crate) use read::BETWEEN_BYTES;
pub use read::transcripts;
use read::*;
pub(crate) use read::{
    Stamp, Stamped, first_row, ino, message_targets, recording, rows_between, rules_stamped, tail_rows, unchanged,
};
pub use recent::recent_actions;
#[cfg(test)]
use recent::*;
pub use waits::stalls;
use waits::*;

/// The `ask_kind` of a turn that ended with a question in the agent's own reply.
pub const IN_REPLY: &str = "a question in its reply";

/// One agent read from its log, with its health state.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Agent {
    pub name: String,
    pub source: String,
    pub path: PathBuf,
    /// "idle" when new.
    pub state: String,
    pub last: Option<Timestamp>,
    pub turn_start: Option<Timestamp>,
    pub detail: String,
    /// The calls still open, in the order they started, by tool id. A missing id or name is "", a missing label "?".
    pub pending: Vec<(String, Call)>,
    pub cmds: Vec<String>,
    /// When the first of the same commands in a row at the end of `cmds` ran.
    // shortcut: only in the part of the log read, so a longer run seems to start later at each look; keep the earlier
    // start in `kept`, as for `progress`, if that proves common
    pub repeats_since: Option<Timestamp>,
    /// Codex: the command that still ran when its call was answered; a later look at it brings its result.
    // shortcut: only the newest one; key by session id once agents run several long commands at once
    pub running: Option<String>,
    /// (time, target) messages this agent sent
    pub sends: Vec<(Timestamp, String)>,
    pub sent_at: Option<Timestamp>,
    /// (time, sender) messages from other agents that started a turn
    pub wakes: Vec<(Timestamp, String)>,
    /// (time, sender) messages from other agents that reached it in the middle of a turn
    pub heard: Vec<(Timestamp, String)>,
    pub waits_on: Vec<String>,
    pub peers: BTreeSet<String>,
    pub thread: Option<String>,
    pub parent_thread: Option<String>,
    /// Its subagents, read the same way.
    pub children: Vec<Agent>,
    /// The folder it works in now: a Claude Code log records the shell's, so it follows `cd`.
    pub cwd: Option<String>,
    /// The folder a Claude Code log was started in, its first `cwd`. None for Codex, whose `cwd` never moves.
    pub started_in: Option<String>,
    /// The question its last reply ends with. In memory only: the person's card shows it.
    pub asked: Option<String>,
    /// Its last reply starts with "Stopped:": it could not go on. In memory only, as `asked`.
    pub said_stop: bool,
    /// The choices of each question in its last call of Claude Code's question tool. In memory only, as `asked`.
    pub choices: Vec<Vec<String>>,
    /// Who started its turn: "subagent" when its own background job ended.
    pub turn_by: Option<String>,
    /// Who gave it the work it is on: its question at the end of a turn is for them.
    pub work_for: Option<String>,
    /// When the person last wrote to it.
    pub person_at: Option<Timestamp>,
    pub ask_kind: String,
    pub ask_since: Option<Timestamp>,
    pub context: i64,
    pub refused: Vec<Refusal>,
    pub context_limit: Option<i64>,
    pub heavy: Vec<HeavyRun>,
    pub heavy_end: BTreeMap<String, Timestamp>,
    pub failures: Vec<Failure>,
    pub samples: Vec<(Timestamp, i64)>,
    /// Claude Code's shells still running in the background.
    pub background: Vec<BackgroundShell>,
    /// When the log showed its turn end (Claude Code's end_turn, an error or an Esc, Codex's task_complete or turn_aborted);
    /// None while a turn runs, and when the end isn't in the part of the log read (a long Codex turn's start is not).
    pub ended: Option<Timestamp>,
    /// The agent's own words when an error ended its last turn (a model it can't use). Without Codex's for a plan's limit.
    pub error: Option<String>,
    pub progress: Option<crate::ladder::events::Progress>,
    /// What went into its memory in the last hour of its log, oldest first.
    pub fills: Vec<Fill>,
    /// Since when its memory keeps filling up while it makes no progress (`no_progress`).
    pub filling: Option<Timestamp>,
    /// Where being stuck counts from while its calls go on: its first repeated command, or its last progress.
    pub stalled: Option<Timestamp>,
}

impl Agent {
    /// The folder its program was started in: its terminal's, wherever its shell went since.
    pub fn home(&self) -> Option<&str> {
        self.started_in.as_deref().or(self.cwd.as_deref()).filter(|c| !c.is_empty())
    }
}

/// A tool call still open: the tool's name, its label and its command.
#[derive(Debug, Clone, PartialEq)]
pub struct Call {
    pub name: String,
    pub label: String,
    pub command: String,
}

/// What went into an agent's memory: a call's output and about how many characters it takes. No `what`: the memory was
/// full, and summarised.
#[derive(Debug, Clone, PartialEq)]
pub struct Fill {
    pub at: Timestamp,
    /// "the output of `npm test`", or "" where the card has no words for it.
    pub what: Option<String>,
    pub size: usize,
}

/// A refused call: when, its label, who refused it and the advice they gave.
#[derive(Debug, Clone, PartialEq)]
pub struct Refusal {
    pub at: Timestamp,
    pub label: String,
    pub why: String,
    pub advice: String,
}

/// A heavy job the agent started: its kind (test, build, ...), whether it ran the full suite, and its tool id.
#[derive(Debug, Clone, PartialEq)]
pub struct HeavyRun {
    pub at: Timestamp,
    pub kind: String,
    pub full: bool,
    pub label: String,
    pub call_id: String,
}

/// A failed call: its fingerprint, when its turn began, and what a later pass must run to end it (`detect::check_of`).
#[derive(Debug, Clone, PartialEq)]
pub struct Failure {
    pub check: String,
    pub at: Timestamp,
    pub sig: String,
    pub turn_start: Option<Timestamp>,
    pub label: String,
}

/// A Claude Code shell sent to the background: when it went there, its command and its output file.
#[derive(Debug, Clone, PartialEq)]
pub struct BackgroundShell {
    pub task_id: String,
    pub at: Timestamp,
    pub command: String,
    pub output: String,
}

/// The hooks' `session_id` of an agent's log: Claude Code names its log after it, Codex writes it as the thread id.
pub fn session_id(a: &Agent) -> String {
    match (a.source.as_str(), &a.thread) {
        ("codex", Some(t)) => t.clone(),
        _ => a.path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
    }
}

/// How an agent's last reply starts when it could not go on, by its rules; the group is the reason.
pub(crate) static STOPPED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)^\W*stopped:\W*(.*)").expect("a fixed pattern"));

/// What a subagent works on: the description Claude Code keeps beside its log, or the task's name in Codex's own path
/// for it ("/root/find_callers"), else the nickname Codex gave it.
pub fn subagent_task(a: &Agent) -> String {
    let named = if a.source == "codex" {
        let row = first_row(&a.path).unwrap_or_default();
        let spawn = &row["payload"]["source"]["subagent"]["thread_spawn"];
        let task = spawn["agent_path"].as_str().map(|p| util::base_name(p).replace('_', " "));
        task.or_else(|| spawn["agent_nickname"].as_str().map(String::from))
    } else {
        subagent_meta(&a.path)["description"].as_str().map(String::from)
    };
    let named = named.unwrap_or_default();
    let mut letters = named.trim().chars();
    letters.next().map_or("Subagent".into(), |c| c.to_uppercase().chain(letters).collect())
}

/// What Claude Code keeps beside a subagent's log: its description, and `finished` once it is done.
fn subagent_meta(log: &Path) -> Value {
    std::fs::read_to_string(log.with_extension("meta.json")).ok().and_then(|t| loads(&t)).unwrap_or_default()
}

pub const REPEATS: usize = 4; // the same command this many times in a row within one turn
pub const GRACE: f64 = 120.0; // a message this old that started no turn is "work waiting"
pub const SUBAGENT_WINDOW: f64 = 3600.0; // unfinished subagents older than this are abandoned, not running

pub const TAIL_BYTES: u64 = 512 * 1024;
// The log states: what an agent's own logs say it is doing (`Agent.state`). `panes::state_of` turns them into the
// pane states the window shows.
pub const WORKING: &str = "working";

pub const STUCK: &str = "stuck";
pub const WAITING_ON_SUBAGENTS: &str = "waiting on subagents";
pub const WAITING_ON_YOU: &str = "waiting on you";
pub const WORK_WAITING: &str = "idle, work waiting";
pub const IDLE: &str = "idle";
pub const EXITED: &str = "exited";
/// Every log state, most urgent first.
pub const ORDER: [&str; 7] = [STUCK, WAITING_ON_YOU, WORK_WAITING, WAITING_ON_SUBAGENTS, WORKING, IDLE, EXITED];

pub const EXIT_GRACE: f64 = 120.0; // an agent seen this recently is never called exited
pub(crate) const ASK_TOOLS: [&str; 2] = ["AskUserQuestion", "ExitPlanMode"];
const EDITS: [&str; 4] = ["Edit", "Write", "NotebookEdit", "MultiEdit"];
const VALUE_FLAGS: [&str; 5] = ["--if", "--output", "--timeout", "--children", "--lines"];

impl Agent {
    pub fn new(name: &str, source: &str, path: &Path) -> Agent {
        Agent { name: name.into(), source: source.into(), path: path.into(), state: IDLE.into(), ..Agent::default() }
    }

    /// It ran `cmds` at `ts`.
    fn ran(&mut self, ts: Timestamp, cmds: Vec<String>) {
        for cmd in cmds {
            if self.cmds.last() != Some(&cmd) {
                self.repeats_since = Some(ts);
            }
            self.cmds.push(cmd);
        }
    }

    /// The first call still open.
    fn tool(&self) -> Option<&Call> {
        self.pending.first().map(|(_, t)| t)
    }

    fn pop(&mut self, id: &str) -> Option<Call> {
        let i = self.pending.iter().position(|(k, _)| k == id)?;
        Some(self.pending.remove(i).1)
    }

    /// `pending[id] = tool`: a known id keeps its place.
    fn open(&mut self, id: String, tool: Call) {
        match self.pending.iter_mut().find(|(k, _)| *k == id) {
            Some(slot) => slot.1 = tool,
            None => self.pending.push((id, tool)),
        }
    }

    pub fn as_dict(&self, now: Timestamp) -> Value {
        json!({"agent": self.name, "source": self.source, "state": self.state, "detail": self.detail,
               "seconds": self.last.map(|l| secs(now, l) as i64)})
    }
}

/// `5 min`, or `3 h` past two hours.
pub(crate) fn ago(seconds: f64) -> String {
    let m = (seconds / 60.0).floor() as i64;
    if m < 120 { format!("{m} min") } else { format!("{} h", m.div_euclid(60)) }
}

/// Turn raw turn state into the health state the owner reads. An agent's subagents are finished before it. `held`: when
/// it last waited for its turn to run the full tests or a build, which is not silence.
fn finish(agent: &mut Agent, now: Timestamp, stuck_after: f64, held: Option<Timestamp>) {
    static WAIT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(?:asm|hc)\s+wait\b").unwrap());
    if agent.state != WORKING {
        return;
    }
    let age = agent.last.map_or(0.0, |l| secs(now, l));
    // a helper at work writes to its own log, and its agent's stays silent meanwhile
    let helper = agent.children.iter().filter(|c| c.state == WORKING).filter_map(|c| c.last).max();
    let silent = helper.max(held).map_or(age, |h| age.min(secs(now, h)));
    let tool = agent.tool().cloned();
    match &tool {
        Some(Call { name, label, .. }) if ASK_TOOLS.contains(&name.as_str()) || label == "approval" => {
            agent.state = WAITING_ON_YOU.into();
            agent.detail = format!("asked {} ago", ago(age));
            agent.ask_kind = match name.as_str() {
                "AskUserQuestion" => "a question",
                "ExitPlanMode" => "a plan to approve",
                _ => "an approval",
            }
            .into();
            agent.ask_since = agent.last;
        }
        Some(Call { command, .. }) if WAIT.is_match(command) => agent.detail = "waiting".into(), // never "stuck" by silence
        _ if silent > stuck_after => {
            agent.state = STUCK.into();
            agent.detail = match &tool {
                Some(Call { label, .. }) => format!("silent {}, last {label}", ago(age)),
                None => format!("no reply for {} (stuck, or the session closed)", ago(age)),
            };
        }
        _ if agent.cmds.len() >= REPEATS
            && agent.cmds[agent.cmds.len() - REPEATS..].iter().all(|c| *c == agent.cmds[agent.cmds.len() - 1]) =>
        {
            (agent.state, agent.stalled) = (STUCK.into(), agent.repeats_since);
            agent.detail = format!("same command x{REPEATS}: {}", tool.map_or("Bash".into(), |t| t.label));
        }
        Some(Call { label, .. }) => agent.detail = format!("running {label}"),
        None => agent.detail = "thinking".into(),
    }
}

/// What `no_progress` says of an agent that goes on working without progress.
pub const NO_PROGRESS: &str = "no saved edit or passing test";

/// "its memory filled up 3 times, mostly with the output of `npm test`", and the first of those times: three times or
/// more in the last 15 minutes (27 Dec). It counts from `since` when that is earlier.
fn memory_fills(a: &Agent, since: Timestamp, now: Timestamp) -> Option<(String, Timestamp)> {
    let full = |from: Timestamp| {
        let mut times: Vec<Timestamp> = vec![];
        let mut last = None;
        for f in a.fills.iter().filter(|f| f.what.is_none() && f.at >= from) {
            // a Codex log can hold copies of the row, seconds apart
            if last.replace(f.at).is_none_or(|l| secs(f.at, l) >= 20.0) {
                times.push(f.at);
            }
        }
        times
    };
    let quarter = now - jiff::SignedDuration::from_mins(15);
    if full(quarter).len() < 3 {
        return None;
    }
    let from = quarter.min(since);
    let mut sizes = BTreeMap::<&str, usize>::new();
    for f in a.fills.iter().filter(|f| f.at >= from) {
        *sizes.entry(f.what.as_deref().unwrap_or("")).or_default() += f.size;
    }
    let all: usize = sizes.values().sum();
    let most = sizes.into_iter().find(|(what, size)| !what.is_empty() && size * 2 > all);
    let most = most.map(|(what, _)| format!(", mostly with {what}")).unwrap_or_default();
    let times = full(from);
    Some((format!("its memory filled up {} times{most}", times.len()), *times.first()?))
}

/// "No progress" (19 Dec) for an agent that can edit: its calls go on for `quiet` seconds after its last saved edit or
/// passing test, counted from `start` at the earliest. A repeated command alone is no longer enough; silence still is.
/// `finish` alone judges any other agent, as a reviewer or planner never edits.
// shortcut: an agent that polls a long build counts too, and gets one message; use the ladder's polling check if that
// proves common
pub fn no_progress(a: &mut Agent, start: Timestamp, quiet: f64, now: Timestamp) {
    let Some(p) = a.progress else { return };
    let since = p.since.max(start).max(crate::queue::held_until(&session_id(a)).unwrap_or(Timestamp::MIN));
    let long = secs(p.called, since) >= quiet;
    let repeats = a.state == STUCK && a.detail.starts_with("same command");
    if repeats && !long {
        (a.state, a.stalled) = (WORKING.into(), None);
        a.detail = a.tool().map_or("thinking".into(), |t| format!("running {}", t.label));
    } else if long && (repeats || (a.state == WORKING && a.detail != "waiting")) {
        match memory_fills(a, since, now) {
            Some((full, first)) => (a.detail, a.filling) = (full, Some(first)),
            None if !repeats => a.detail = NO_PROGRESS.into(),
            None => {}
        }
        (a.state, a.stalled) = (STUCK.into(), Some(since));
    }
}

/// How much context this agent can hold, or None if its log doesn't say. Claude Code's is 200K, or 1M once a session
/// has gone past that.
pub fn memory_limit(agent: &Agent) -> Option<i64> {
    if agent.source == "codex" {
        return agent.context_limit;
    }
    Some(if agent.context <= 200_000 { 200_000 } else { 1_000_000 })
}

/// Read recent logs -> agents with health states. `rules_for`: the deny rules for a folder; None reads each folder's and the person's.
#[allow(clippy::too_many_arguments)]
pub fn collect(
    claude_dir: &Path,
    codex_dir: &Path,
    now: Timestamp,
    hours: f64,
    show_text: bool,
    running: Option<&BTreeSet<String>>,
    rules_for: Option<&RulesFor>,
) -> Vec<Agent> {
    let cutoff = crate::adapters::seconds(now) - hours * 3600.0;
    let keep = rules_for.is_none(); // rules given by the caller may differ from call to call
    let user = crate::adapters::home().join(".claude/settings.json");
    let cache: Mutex<BTreeMap<String, Stamped>> = Mutex::default();
    let rules_for = |cwd: &str| -> Stamped {
        if let Some(r) = rules_for {
            return (r(cwd), vec![]); // not kept: nothing to stamp
        }
        cache.lock().unwrap().entry(cwd.into()).or_insert_with(|| rules_stamped(cwd, &user)).clone()
    };
    let mtime = crate::adapters::mtime_or_zero;
    let mut agents: Vec<Agent> = vec![];

    let mut latest: Vec<(String, PathBuf)> = vec![];
    for p in crate::adapters::claude_logs(claude_dir) {
        if mtime(&p) < cutoff {
            continue;
        }
        let d = p.parent().and_then(Path::file_name).map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
        match latest.iter_mut().find(|(k, _)| *k == d) {
            Some(slot) if mtime(&p) > mtime(&slot.1) => slot.1 = p,
            Some(_) => {}
            None => latest.push((d, p)),
        }
    }
    let mut folders: Vec<String> = latest.iter().map(|(d, _)| d.clone()).collect();
    folders.sort();
    let names = crate::adapters::strip_common_prefix(&folders);
    let claude = |path: &Path| claude_log(path, show_text, keep, &rules_for);
    for (d, path) in &latest {
        let read = || -> Read<Vec<Agent>> {
            let mut children = vec![];
            let base = path.to_string_lossy();
            for sp in util::glob(&PathBuf::from(format!("{}/subagents/*.jsonl", base.trim_end_matches(".jsonl")))) {
                if crate::adapters::seconds(now) - mtime(&sp) > SUBAGENT_WINDOW {
                    continue;
                }
                children.push(sp);
            }
            let mut out = vec![];
            for sp in children {
                let (mut child, _) = claude(&sp)?;
                child.name = format!("{}/sub", names[d]);
                // its log often ends with a tool result, as if it went on; one resumed later writes on after the mark
                // (its last row, not the file's time: old logs are touched later without a new row)
                let last = child.last.map_or(0.0, crate::adapters::seconds);
                let marked = mtime(&sp.with_extension("meta.json")) + 5.0 > last;
                if child.state == WORKING && marked && subagent_meta(&sp)["finished"] == true {
                    (child.state, child.ended) = (IDLE.into(), child.last);
                    child.pending.clear();
                }
                if child.last.is_some() {
                    out.push(child);
                }
            }
            Ok(out)
        };
        let Ok((mut a, _)) = claude(path) else { continue }; // one damaged log loses that agent, never the whole view
        a.name = names[d].clone();
        let Ok(children) = read() else { continue };
        a.children = children;
        if a.last.is_some() {
            agents.push(a);
        }
    }

    // Codex: every log once, then subagents under their parent thread
    let mut all: Vec<Agent> = vec![];
    let mut by_thread: Vec<(Option<String>, usize)> = vec![];
    let mut names: Vec<(String, usize)> = vec![];
    for path in crate::adapters::glob_deep(codex_dir) {
        if mtime(&path) < cutoff {
            continue;
        }
        let read = codex_log(&path, show_text, keep);
        let Ok((mut a, Some(meta))) = read else { continue }; // one damaged log loses that agent, never the whole view
        if a.last.is_none() {
            continue;
        }
        let src = meta.get("source").and_then(Value::as_object);
        let sub = src.and_then(|s| s.get("subagent")).and_then(Value::as_object);
        let kind = if a.parent_thread.is_some() {
            "subagent".to_string()
        } else {
            sub.and_then(|s| s.get("other")).filter(|v| util::is_set(v)).map(as_text).unwrap_or_default()
        };
        let cwd = meta.get("cwd").filter(|v| util::is_set(v)).map(as_text);
        let folder = cwd.as_deref().map(util::base_name).filter(|b| !b.is_empty()).unwrap_or("?");
        a.name = format!("codex:{folder}") + &if kind.is_empty() { String::new() } else { format!("/{kind}") };
        a.cwd = meta.get("cwd").and_then(Value::as_str).map(String::from);
        let i = all.len();
        match by_thread.iter_mut().find(|(t, _)| *t == a.thread) {
            Some(slot) => slot.1 = i,
            None => by_thread.push((a.thread.clone(), i)),
        }
        let newer = |n: &(String, usize)| a.last > all[n.1].last;
        if kind != "subagent" {
            match names.iter().position(|(n, _)| *n == a.name) {
                Some(k) if newer(&names[k]) => names[k].1 = i,
                Some(_) => {}
                None => names.push((a.name.clone(), i)),
            }
        }
        all.push(a);
    }
    let mut children: Vec<Vec<usize>> = vec![vec![]; all.len()];
    for (_, i) in &by_thread {
        let parent = all[*i].parent_thread.as_ref();
        if let Some(&(_, p)) = by_thread.iter().find(|(t, _)| parent.is_some() && t.as_ref() == parent) {
            children[p].push(*i);
        }
    }
    let mut slots: Vec<Option<Agent>> = all.into_iter().map(Some).collect();
    fn build(i: usize, slots: &mut [Option<Agent>], children: &[Vec<usize>], seen: &mut Vec<usize>) -> Option<Agent> {
        if seen.contains(&i) {
            return None; // a thread that names itself, or a loop of them: no one's child twice
        }
        seen.push(i);
        let mut a = slots[i].clone()?;
        a.children = children[i].iter().filter_map(|&c| build(c, slots, children, seen)).collect();
        Some(a)
    }
    for (_, i) in &names {
        let a = build(*i, &mut slots, &children, &mut vec![]);
        if let Some(a) = a.filter(|a| !(a.name.ends_with("/guardian") && a.state != WORKING)) {
            agents.push(a);
        }
    }

    let stuck_after = crate::settings::threshold("quiet_minutes") * 60.0;
    for a in agents.iter_mut() {
        let held = crate::queue::held_until(&session_id(a)); // a subagent's hooks carry its parent's session
        for c in a.children.iter_mut() {
            finish(c, now, stuck_after, held);
        }
        finish(a, now, stuck_after, held);
    }
    for a in agents.iter_mut() {
        let busy = a.children.iter().filter(|c| c.state == WORKING || c.state == WAITING_ON_YOU).count();
        let lost = a.children.iter().find(|c| c.state == STUCK).map(|c| c.detail.clone());
        if a.state == IDLE && busy > 0 {
            a.state = WAITING_ON_SUBAGENTS.into();
            a.detail = format!("{busy} running");
        } else if let (true, Some(detail)) = (a.state == IDLE, lost) {
            a.state = STUCK.into();
            a.detail = format!("subagent {detail}");
        }
    }

    if let Some(running) = running {
        // no Claude or Codex process in the folder it started in, nor where its shell is: the session was closed
        for a in agents.iter_mut() {
            let quiet = a.last.is_some_and(|l| secs(now, l) > EXIT_GRACE);
            let open = [a.home(), a.cwd.as_deref()].into_iter().flatten().any(|c| running.contains(c));
            if a.home().is_some() && !open && quiet && matches!(a.state.as_str(), IDLE | STUCK | WORK_WAITING) {
                a.state = EXITED.into();
                a.detail = String::new();
            }
        }
    }
    for a in agents.iter_mut() {
        // it ended its turn with a question, on work a person gave it: the person owes an answer. No known sender
        // (the work began before the part of the log that was read, as a long brief does) is the person too.
        if a.state == IDLE && a.asked.is_some() && a.work_for.as_deref().is_none_or(|t| t == HUMAN) {
            a.state = WAITING_ON_YOU.into();
            a.ask_kind = IN_REPLY.into();
            let since = a.ask_since.or(a.last).unwrap_or(now);
            a.detail = format!("asked you a question {} ago", ago(secs(now, since)));
        }
    }
    let alias = aliases(&agents);
    work_waiting(&mut agents, now, &alias);
    wait_edges(&mut agents, &alias);
    let rank = |s: &str| ORDER.iter().position(|o| *o == s).unwrap_or(ORDER.len());
    agents.sort_by(|a, b| (rank(&a.state), &a.name).cmp(&(rank(&b.state), &b.name)));
    util::lock(&READ).retain(|_, k| k.used.elapsed() < std::time::Duration::from_secs(3600));
    agents
}

/// Working folders of running Claude Code and Codex processes, or None when that can't be told.
pub fn running_cwds() -> Option<BTreeSet<String>> {
    use std::process::Command;
    static AGENT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(^|/)(claude|codex|gemini|opencode|cursor-agent|grok)(\s|$)").unwrap());
    // A listing that hangs counts as "can't be told".
    let run = |cmd: Command| crate::setup::run(cmd, None, std::time::Duration::from_secs(10)).ok().flatten();
    let mut cmd = Command::new("ps");
    cmd.args(["-axo", "pid=,command="]);
    let ps = run(cmd)?;
    let ps = String::from_utf8_lossy(&ps.stdout);
    let pids: Vec<&str> = util::lines(&ps)
        .into_iter()
        .filter_map(|line| {
            let mut words = line.trim_matches(char::is_whitespace).splitn(2, char::is_whitespace);
            let pid = words.next().filter(|p| !p.is_empty())?;
            AGENT.is_match(words.next().unwrap_or("").trim_start()).then_some(pid)
        })
        .collect();
    if pids.is_empty() {
        return Some(BTreeSet::new());
    }
    if Path::new("/proc").is_dir() {
        // Linux
        let cwd = |pid: &str| std::fs::read_link(format!("/proc/{pid}/cwd")).ok();
        return Some(pids.iter().filter_map(|p| cwd(p)).map(|p| p.to_string_lossy().into_owned()).collect());
    }
    // macOS: one lsof call for all of them
    let mut cmd = Command::new("lsof");
    cmd.args(["-a", "-d", "cwd", "-p", &pids.join(","), "-Fn"]);
    let lsof = run(cmd)?;
    let out = String::from_utf8_lossy(&lsof.stdout);
    Some(util::lines(&out).into_iter().filter_map(|l| l.strip_prefix('n')).map(String::from).collect())
}

/// One `collect` that polls and the brain's tick share: within `ttl` they get the same reading. Presses call `collect`.
pub(crate) struct LiveCollect {
    ttl: std::time::Duration,
    slot: Mutex<Option<LiveReading>>,
    #[cfg(test)]
    collects: std::sync::atomic::AtomicUsize,
}

/// (claude dir, codex dir), when it was read, the agents.
type LiveReading = ((PathBuf, PathBuf), Instant, Arc<Vec<Agent>>);

pub(crate) static LIVE: LazyLock<LiveCollect> = LazyLock::new(|| LiveCollect::new(std::time::Duration::from_secs(5)));

impl LiveCollect {
    pub(crate) fn new(ttl: std::time::Duration) -> LiveCollect {
        #[cfg(test)]
        return LiveCollect { ttl, slot: Mutex::default(), collects: Default::default() };
        #[cfg(not(test))]
        LiveCollect { ttl, slot: Mutex::default() }
    }

    /// The kept reading of these dirs when it is younger than `ttl` at `at`, else a new one. The lock is held while
    /// reading, so callers at the same moment wait for one reading instead of each running `ps` and `lsof`.
    pub(crate) fn get(&self, claude: &Path, codex: &Path, now: Timestamp, at: Instant) -> Arc<Vec<Agent>> {
        let mut slot = util::lock(&self.slot);
        if let Some(((c, x), when, got)) = slot.as_ref()
            && c == claude
            && x == codex
            && at.saturating_duration_since(*when) < self.ttl
        {
            return got.clone();
        }
        #[cfg(test)]
        self.collects.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let got = Arc::new(collect(claude, codex, now, 12.0, false, running_cwds().as_ref(), None));
        *slot = Some(((claude.into(), codex.into()), at, got.clone()));
        got
    }
}

/// F9: decisions that are truly the owner's, each with how long it has waited and which agents it holds up.
pub fn owner_queue(agents: &[Agent], now: Timestamp) -> Vec<Value> {
    let by: BTreeMap<&str, usize> = agents.iter().enumerate().map(|(i, a)| (a.name.as_str(), i)).collect();
    let mut blocks: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for a in agents {
        if !a.waits_on.is_empty() && a.waits_on != ["you"] {
            let (r, _) = root(a, agents, &by);
            if !std::ptr::eq(&agents[r], a) && agents[r].state == WAITING_ON_YOU {
                blocks.entry(&agents[r].name).or_default().push(&a.name);
            }
        }
    }
    let mut items: Vec<(usize, i64, Value)> = vec![];
    for a in agents.iter().filter(|a| a.state == WAITING_ON_YOU) {
        let Some(since) = a.ask_since.or(a.last) else { continue };
        let mut held = blocks.get(a.name.as_str()).cloned().unwrap_or_default();
        held.sort();
        let seconds = secs(now, since) as i64;
        let kind = if a.ask_kind.is_empty() { "an answer" } else { &a.ask_kind };
        let key = format!("{}|{}|{}", a.name, a.ask_kind, crate::quiet::isoformat(since));
        items.push((
            held.len(),
            seconds,
            json!({"agent": a.name, "kind": kind, "seconds": seconds, "blocks": held, "key": key}),
        ));
    }
    items.sort_by_key(|(n, s, _)| (std::cmp::Reverse(*n), std::cmp::Reverse(*s)));
    items.into_iter().map(|x| x.2).collect()
}

pub fn now_utc() -> Timestamp {
    // The replay harness pins the clock.
    std::env::var("ASSIEME_NOW").ok().and_then(|v| v.parse().ok()).unwrap_or_else(Timestamp::now)
}

/// (headline, alerts).
pub fn summary(agents: &[Agent]) -> (String, Vec<String>) {
    let head: Vec<String> = ORDER
        .iter()
        .map(|s| (s, agents.iter().filter(|a| a.state == *s).count()))
        .filter(|(_, n)| *n > 0)
        .map(|(s, n)| format!("{n} {s}"))
        .collect();
    let head = if head.is_empty() { "no active agents".into() } else { head.join(", ") };
    let alerts = agents
        .iter()
        .filter(|a| ORDER[..3].contains(&a.state.as_str()))
        .map(|a| format!("{}: {} ({})", a.state, a.name, a.detail))
        .collect();
    (head, alerts)
}

pub fn to_json(agents: &[Agent], now: Timestamp) -> String {
    let (head, alerts) = summary(agents);
    let out = json!({"at": crate::quiet::stamp(now), "summary": head, "alerts": alerts,
                     "queue": owner_queue(agents, now), "stalls": stalls(agents, now),
                     "warnings": detect::live_findings(agents, now),
                     "agents": agents.iter().map(|a| a.as_dict(now)).collect::<Vec<_>>()});
    serde_json::to_string_pretty(&out).unwrap_or_default()
}

pub fn to_text(agents: &[Agent], now: Timestamp) -> String {
    let (head, alerts) = summary(agents);
    let at = now.to_zoned_datetime(jiff::tz::TimeZone::system()).strftime("%H:%M");
    let mut lines = vec![format!("assieme status  {at}  {head}")];
    lines.extend(stalls(agents, now).iter().map(|s| format!("  !! {}", s["text"].as_str().unwrap_or(""))));
    lines.extend(alerts.iter().map(|x| format!("  ! {x}")));
    lines
        .extend(detect::live_findings(agents, now).iter().map(|w| format!("  ! {}", w["line"].as_str().unwrap_or(""))));
    lines.push(String::new());
    lines.extend(table(agents, now));
    lines.join("\n") + "\n"
}

/// The agents as columns.
pub fn table(agents: &[Agent], now: Timestamp) -> Vec<String> {
    let mut rows = vec![["STATE".to_string(), "AGENT".into(), "FOR".into(), "DETAIL".into()]];
    for a in agents {
        let since = a.last.map_or(0.0, |t| secs(now, t));
        rows.push([a.state.clone(), a.name.clone(), ago(since), a.detail.clone()]);
    }
    let width = |i: usize| rows.iter().map(|r| r[i].chars().count()).max().unwrap_or(0);
    let widths: Vec<usize> = (0..3).map(width).collect();
    rows.iter()
        .map(|r| {
            let cells: Vec<String> = r[..3].iter().zip(&widths).map(|(c, w)| format!("{c:<w$}")).collect();
            format!("{}  {}", cells.join("  "), r[3])
        })
        .collect()
}

#[cfg(test)]
mod first_row_tests {
    use super::*;

    fn write(bytes: &[u8]) -> (tempfile::TempDir, PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("log.jsonl");
        std::fs::write(&p, bytes).unwrap();
        (d, p)
    }

    #[test]
    fn first_row_reads_only_the_first_line() {
        let mut b = br#"{"type":"session_meta","payload":{"cwd":"/x"}}"#.to_vec();
        b.push(b'\n');
        b.extend(std::iter::repeat_n(b'x', 5 * 1024 * 1024));
        let (_d, p) = write(&b);
        FIRST_ROW_BYTES.with(|c| c.set(u64::MAX));
        assert_eq!(first_row(&p).unwrap(), json!({"type":"session_meta","payload":{"cwd":"/x"}}));
        assert!(FIRST_ROW_BYTES.with(|c| c.get()) < 64 * 1024);
    }

    #[test]
    fn first_row_without_line_end_is_parsed() {
        let (_d, p) = write(br#"{"a":1}"#);
        assert_eq!(first_row(&p).unwrap(), json!({"a":1}));
    }

    #[test]
    fn first_row_over_the_cap_is_empty_object() {
        let mut b = b"{\"a\":\"".to_vec();
        b.extend(std::iter::repeat_n(b'x', FIRST_ROW_MAX as usize));
        b.extend(b"\"}");
        let (_d, p) = write(&b);
        assert_eq!(first_row(&p).unwrap(), json!({}));
    }

    #[test]
    fn first_row_keeps_today_s_decoding() {
        let b = b"{\"a\":\"x\xffy\"}\r\n{\"b\":2}\n".to_vec();
        let (_d, p) = write(&b);
        let text = decode_ignore(&b);
        let want = loads(crate::adapters::text_lines(&text)[0]).unwrap();
        assert_eq!(first_row(&p).unwrap(), want);
        assert_eq!(want, json!({"a":"xy"}));
    }
}

#[cfg(test)]
mod collect_cache_tests {
    use super::*;

    fn at(min_ago: i64) -> String {
        (now_utc() - jiff::SignedDuration::from_mins(min_ago)).to_string()
    }

    fn write(path: &Path, rows: &[Value]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, rows.iter().map(|r| format!("{r}\n")).collect::<String>()).unwrap();
    }

    fn append(path: &Path, row: Value) {
        use std::io::Write;
        writeln!(std::fs::File::options().append(true).open(path).unwrap(), "{row}").unwrap();
    }

    fn user(cwd: &Path) -> Value {
        json!({"type": "user", "timestamp": at(5), "cwd": cwd, "message": {"role": "user", "content": "go"}})
    }

    fn done() -> Value {
        json!({"type": "assistant", "timestamp": at(4), "message": {"content": [{"type": "text", "text": "ok"}],
               "stop_reason": "end_turn"}})
    }

    fn bash(cmd: &str) -> Value {
        json!({"type": "assistant", "timestamp": at(3), "message": {"content": [{"type": "tool_use", "id": "t1",
               "name": "Bash", "input": {"command": cmd}}], "stop_reason": "tool_use"}})
    }

    /// Only a log's last part is read, so the folder it started in comes from its first rows.
    #[test]
    fn a_long_log_keeps_the_folder_it_started_in_after_the_shell_moved() {
        let d = tempfile::tempdir().unwrap();
        let (start, now) = (d.path().join("work"), d.path().join("work/app"));
        let p = d.path().join("claude/-a-one/s1.jsonl");
        let mut long = user(&now);
        long["message"]["content"] = json!("x".repeat(TAIL_BYTES as usize));
        write(&p, &[json!({"type": "summary"}), user(&start), long, user(&now), done()]);
        let (a, _) = claude_log(&p, false, false, &|_: &str| (vec![], vec![])).unwrap();
        assert_eq!(a.cwd.as_deref(), now.to_str());
        assert_eq!(a.started_in.as_deref(), start.to_str());
    }

    /// Its shell moved into a folder of the project (`cd app`): its program still runs in the folder it started in.
    #[test]
    fn an_agent_whose_shell_moved_still_asks_its_question() {
        let d = tempfile::tempdir().unwrap();
        let (start, app) = (d.path().join("work"), d.path().join("work/app"));
        let mut asks = done();
        asks["message"]["content"][0]["text"] = json!("The folder has one file. Should I also list the main folder?");
        write(&d.path().join("claude/-a-one/s1.jsonl"), &[user(&start), user(&app), asks]);
        let state = |running: &[&Path]| {
            let running = running.iter().map(|p| p.to_string_lossy().into_owned()).collect();
            let (claude, codex) = (d.path().join("claude"), d.path().join("codex"));
            collect(&claude, &codex, now_utc(), 12.0, false, Some(&running), None)[0].state.clone()
        };
        assert_eq!(state(&[&start]), WAITING_ON_YOU);
        assert_eq!(state(&[&app]), WAITING_ON_YOU, "a program that moved with its shell");
        assert_eq!(state(&[]), EXITED);
    }

    fn claude(root: &Path, project: &str, cwd: &Path) -> PathBuf {
        let p = root.join("claude").join(project).join("s1.jsonl");
        write(&p, &[user(cwd), done()]);
        write(&root.join("claude").join(project).join("s1/subagents/agent-a.jsonl"), &[user(cwd), bash("ls")]);
        p
    }

    fn codex(root: &Path, file: &str, cwd: &Path, id: &str, source: Value) -> PathBuf {
        let p = root.join("codex/2026/12/08").join(file);
        let meta = json!({"type": "session_meta", "payload": {"id": id, "cwd": cwd, "source": source}});
        let row = |m, t: &str| json!({"timestamp": at(m), "type": "event_msg", "payload": {"type": t}});
        write(&p, &[meta, row(7, "task_started"), row(6, "task_complete")]);
        p
    }

    #[test]
    fn an_error_that_ended_a_codex_turn_is_kept_until_the_next_one() {
        let d = tempfile::tempdir().unwrap();
        let cwd = d.path().join("p");
        std::fs::create_dir_all(&cwd).unwrap();
        let p = codex(d.path(), "rollout-a.jsonl", &cwd, "a", json!("cli"));
        let first = std::fs::read_to_string(&p).unwrap();
        let end = |m, info: &str| {
            json!({"timestamp": at(m), "type": "event_msg", "payload":
                {"type": "task_complete", "error": {"message": "no such model", "codex_error_info": info}}})
        };
        let error = |rows: &[Value]| {
            let more: String = rows.iter().map(|r| format!("{r}\n")).collect();
            std::fs::write(&p, format!("{}\n{more}", first.trim_end())).unwrap();
            run(d.path(), None)[0].error.clone()
        };
        assert_eq!(error(&[end(5, "model_not_found")]).as_deref(), Some("no such model"));
        assert_eq!(error(&[end(5, "usage_limit_exceeded")]), None, "the plan's limit has its own line");
        let next = json!({"timestamp": at(4), "type": "event_msg", "payload": {"type": "task_started"}});
        assert_eq!(error(&[end(5, "model_not_found"), next]), None);
    }

    fn run(root: &Path, rules: Option<&RulesFor>) -> Vec<Agent> {
        collect(&root.join("claude"), &root.join("codex"), now_utc(), 12.0, false, None, rules)
    }

    fn view(agents: &[Agent]) -> Value {
        Value::Array(
            agents
                .iter()
                .map(|a| {
                    json!([
                        a.name,
                        a.source,
                        a.state,
                        a.detail,
                        a.last.map(|t| t.to_string()),
                        a.cwd,
                        view(&a.children)
                    ])
                })
                .collect(),
        )
    }

    fn reads() -> usize {
        READS.with(|c| c.get())
    }

    /// Two Claude projects with a subagent each and two Codex threads, one the other's subagent.
    fn six(root: &Path) {
        let cwd = root.join("work");
        claude(root, "-a-one", &cwd);
        claude(root, "-a-two", &cwd);
        codex(root, "rollout-1.jsonl", &cwd, "th1", json!("cli"));
        let spawn = json!({"subagent": {"thread_spawn": {"parent_thread_id": "th1"}}});
        codex(root, "rollout-2.jsonl", &cwd, "th2", spawn);
    }

    #[test]
    fn a_subagent_is_named_by_its_task() {
        let d = tempfile::tempdir().unwrap();
        let cwd = d.path().join("work");
        claude(d.path(), "-a-one", &cwd);
        let task = |i: usize| subagent_task(&run(d.path(), None)[i].children[0]);
        assert_eq!(task(0), "Subagent", "nothing names it");
        let meta = d.path().join("claude/-a-one/s1/subagents/agent-a.meta.json");
        std::fs::write(meta, json!({"agentType": "Explore", "description": "Find every caller"}).to_string()).unwrap();
        assert_eq!(task(0), "Find every caller");
        codex(d.path(), "rollout-1.jsonl", &cwd, "th1", json!("cli"));
        let spawned = |more: Value| {
            let mut spawn = json!({"parent_thread_id": "th1"});
            spawn.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            codex(d.path(), "rollout-2.jsonl", &cwd, "th2", json!({"subagent": {"thread_spawn": spawn}}));
            task(1)
        };
        assert_eq!(spawned(json!({"agent_path": "/root/find_callers", "agent_nickname": "Euclid"})), "Find callers");
        assert_eq!(spawned(json!({"agent_path": null, "agent_nickname": "Euclid"})), "Euclid");
    }

    /// Most subagents' logs end with a tool result, as if they went on: Claude Code's own mark says they are done.
    #[test]
    fn a_subagent_marked_finished_is_done_until_it_is_resumed() {
        let d = tempfile::tempdir().unwrap();
        claude(d.path(), "-a-one", &d.path().join("work"));
        let log = d.path().join("claude/-a-one/s1/subagents/agent-a.jsonl");
        let state = || {
            let a = run(d.path(), None).remove(0);
            (a.children[0].state.clone(), a.children[0].ended.is_some(), a.state)
        };
        assert_eq!(state(), (WORKING.into(), false, WAITING_ON_SUBAGENTS.into()));
        std::fs::write(log.with_extension("meta.json"), json!({"finished": true}).to_string()).unwrap();
        assert_eq!(state(), (IDLE.into(), true, IDLE.into()));
        let set = |ago: u64| {
            let to = std::time::SystemTime::now() - std::time::Duration::from_secs(ago);
            std::fs::File::options()
                .append(true)
                .open(log.with_extension("meta.json"))
                .unwrap()
                .set_modified(to)
                .unwrap();
        };
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
        std::fs::File::options().append(true).open(&log).unwrap().set_modified(later).unwrap();
        assert_eq!(state().0, IDLE, "a touch adds no work");
        set(150); // before its next row, 2 minutes ago
        let mut more = bash("ls");
        more["timestamp"] = json!(at(2));
        append(&log, more);
        assert_eq!(state().0, WORKING, "its log went on after the mark");
    }

    /// The log's last 512 KB are read: a longer turn began above them.
    #[test]
    fn the_start_of_a_long_turn_is_remembered() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("claude/-a-one/s1.jsonl");
        write(&p, &[user(&d.path().join("work"))]);
        let start = run(d.path(), None)[0].turn_start;
        assert!(start.is_some());
        let mut long = done();
        long["message"]["content"] = json!("x".repeat(TAIL_BYTES as usize));
        for _ in 0..3 {
            // a finished command: the reader looks no further back
            let result = json!({"type": "user", "timestamp": at(3), "message": {"content": [{"type": "tool_result", "tool_use_id": "t1", "content": "ok"}]}});
            [long.clone(), bash("ls"), result, done()].into_iter().for_each(|r| append(&p, r));
            assert_eq!(run(d.path(), None)[0].turn_start, start);
        }
    }

    #[test]
    fn a_reply_that_starts_with_stopped_is_a_stop_until_the_next_turn() {
        let d = tempfile::tempdir().unwrap();
        let cwd = d.path().join("work");
        let p = d.path().join("claude/-a-one/s1.jsonl");
        let mut stop = done();
        stop["message"]["content"][0]["text"] = json!("**Stopped:** no API key.");
        write(&p, &[user(&cwd), stop]);
        assert!(run(d.path(), None)[0].said_stop);
        append(&p, user(&cwd));
        assert!(!run(d.path(), None)[0].said_stop);
        append(&p, done());
        assert!(!run(d.path(), None)[0].said_stop);
        let said = |text: &str| {
            let row = |t: &str, p: Value| json!({"timestamp": at(5), "type": t, "payload": p});
            let codex = d.path().join("codex/2026/12/08/rollout-1.jsonl");
            write(
                &codex,
                &[
                    json!({"type": "session_meta", "payload": {"id": "th1", "cwd": cwd, "source": "cli"}}),
                    row("event_msg", json!({"type": "task_started"})),
                    row("response_item", json!({"type": "message", "role": "assistant", "content": [{"text": text}]})),
                    row("event_msg", json!({"type": "task_complete"})),
                ],
            );
            run(d.path(), None)[1].said_stop
        };
        assert!(said("Stopped: the tests need a database."));
        assert!(!said("The server stopped: I started it again."));
    }

    /// Its helper runs in the foreground: its own log is silent until the helper is done.
    #[test]
    fn an_agent_waiting_for_a_working_helper_is_not_stuck() {
        let d = tempfile::tempdir().unwrap();
        let cwd = d.path().join("work");
        let call = |min_ago: i64, name: &str| {
            json!({"type": "assistant", "timestamp": at(min_ago), "message": {"content": [{"type": "tool_use",
                   "id": "t1", "name": name, "input": {}}], "stop_reason": "tool_use"}})
        };
        let state = |helper: Value| {
            write(&d.path().join("claude/-a-one/s1.jsonl"), &[user(&cwd), call(25, "Task")]);
            write(&d.path().join("claude/-a-one/s1/subagents/agent-a.jsonl"), &[user(&cwd), helper]);
            let a = run(d.path(), None).remove(0);
            (a.state, a.detail)
        };
        assert_eq!(state(call(2, "Read")), (WORKING.into(), "running Task".into()));
        let stuck = (STUCK.to_string(), "silent 25 min, last Task".to_string());
        assert_eq!(state(call(15, "Read")), stuck, "the helper is silent too");
        let mut ended = done();
        ended["timestamp"] = json!(at(2));
        assert_eq!(state(ended), stuck, "the helper is done, and the agent did not go on");
    }

    #[test]
    fn collect_twice_is_identical() {
        let d = tempfile::tempdir().unwrap();
        six(d.path());
        codex(d.path(), "rollout-3.jsonl", &d.path().join("work"), "th3", json!({"subagent": {"other": "review"}}));
        let first = view(&run(d.path(), None));
        assert_eq!(first.as_array().unwrap().len(), 4);
        assert_eq!(first, view(&run(d.path(), None)));
    }

    #[test]
    fn collect_reads_an_unchanged_file_once() {
        let d = tempfile::tempdir().unwrap();
        six(d.path());
        let before = reads();
        run(d.path(), None);
        run(d.path(), None);
        assert_eq!(reads() - before, 6);
    }

    #[test]
    fn collect_rereads_a_grown_file() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("claude/-a-one/s1.jsonl");
        write(&p, &[user(&d.path().join("work")), done()]);
        assert_eq!(run(d.path(), None)[0].state, "idle");
        append(&p, json!({"type": "user", "timestamp": at(1), "message": {"role": "user", "content": "more"}}));
        assert_eq!(run(d.path(), None)[0].state, "working");
    }

    /// The log's last 512 KB are read: once the last progress is further back, its time is remembered.
    #[test]
    fn the_last_progress_keeps_its_time_after_it_leaves_the_tail() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("claude/-a-one/s1.jsonl");
        let read = |id: &str, ago: i64, out: String| {
            let row =
                |kind: &str, block: Value| json!({"type": kind, "timestamp": at(ago), "message": {"content": [block]}});
            let call = json!({"type": "tool_use", "id": id, "name": "Read", "input": {"file_path": "a.rs"}});
            let result = json!({"type": "tool_result", "tool_use_id": id, "content": out});
            [row("assistant", call), row("user", result)]
        };
        let prompt = at(1200);
        let said = json!({"type": "user", "timestamp": prompt, "cwd": d.path(), "message": {"content": "do it"}});
        write(&p, &[vec![said], read("a", 900, "x".into()).to_vec()].concat());
        let first = run(d.path(), None)[0].progress.unwrap();
        assert!(!first.cut);
        read("b", 600, "x".repeat(TAIL_BYTES as usize)).into_iter().for_each(|r| append(&p, r));
        run(d.path(), None); // all that is new is read once, however long
        read("c", 60, "x".into()).into_iter().for_each(|r| append(&p, r));
        let later = run(d.path(), None)[0].progress.unwrap();
        assert!(later.cut && later.called > first.called, "{later:?}");
        assert_eq!(later.since, first.since);
    }

    /// Its memory filled up three times in 15 minutes: each time takes megabytes of log, so earlier ones are remembered.
    #[test]
    fn no_progress_says_when_the_memory_keeps_filling_up() {
        let d = tempfile::tempdir().unwrap();
        let at = |s_ago: i64| (now_utc() - jiff::SignedDuration::from_secs(s_ago)).to_string();
        let p = d.path().join("claude/-a-one/s1.jsonl");
        let step = |id: &str, ago: i64, tool: &str, input: Value, out: Value| {
            let row =
                |kind: &str, block: Value| json!({"type": kind, "timestamp": at(ago), "message": {"content": [block]}});
            let call = json!({"type": "tool_use", "id": id, "name": tool, "input": input});
            [
                row("assistant", call),
                row(
                    "user",
                    json!({"type": "tool_result", "tool_use_id": id, "is_error": id.starts_with('t'), "content": out}),
                ),
            ]
        };
        let full = |ago: i64, trigger: &str| {
            json!({"type": "system", "subtype": "compact_boundary", "timestamp": at(ago),
                "compactMetadata": {"trigger": trigger}})
        };
        let judged_in = |minutes: i64| {
            let mut a = run(d.path(), None).remove(0);
            (a.state, a.detail) = (WORKING.into(), "thinking".into());
            let then = now_utc() + jiff::SignedDuration::from_mins(minutes);
            no_progress(&mut a, Timestamp::UNIX_EPOCH, 600.0, then);
            a.detail
        };
        let judged = || judged_in(0);
        let said = json!({"type": "user", "timestamp": at(1500), "cwd": d.path(), "message": {"content": "do it"}});
        write(
            &p,
            &[
                vec![said, full(1400, "auto")],
                step("r", 860, "Read", json!({"file_path": "a.rs"}), json!("x")).to_vec(),
            ]
            .concat(),
        );
        let picture = json!([{"type": "image", "source": {"data": "x".repeat(400_000)}}]);
        judged(); // the first look, while the person's message is still in the tail
        for (i, ago) in [800, 500].into_iter().enumerate() {
            let test = json!({"command": "cd app && TOKEN=secret npm test 2>&1"});
            step(&format!("t{i}"), ago, "Bash", test, json!("x".repeat(TAIL_BYTES as usize * 3 / 4)))
                .into_iter()
                .for_each(|r| append(&p, r));
            append(&p, full(ago - 10, "auto"));
            assert_eq!(judged(), NO_PROGRESS, "{ago}: not three times in 15 minutes yet");
        }
        step("s", 90, "Screenshot", json!({}), picture).into_iter().for_each(|r| append(&p, r));
        append(&p, full(80, "manual"));
        step("u", 70, "Bash", json!({"command": "ls"}), json!("x")).into_iter().for_each(|r| append(&p, r));
        assert_eq!(judged(), NO_PROGRESS, "the person asked for that one");
        append(&p, full(60, "auto"));
        append(&p, full(59, "auto")); // a copied row
        step("v", 30, "Bash", json!({"command": "ls"}), json!("x")).into_iter().for_each(|r| append(&p, r));
        assert_eq!(judged(), "its memory filled up 4 times, mostly with the output of `npm test`");
        // what counts is the last 15 minutes, also while a long command writes no log
        assert_eq!(judged_in(8), NO_PROGRESS);
        // a command that can't be read names no source: its first word can hold a secret
        let secret = json!({"command": "API_KEY=sk-1 psql -c $'it\\'s'"});
        for id in ["w", "y"] {
            let out = json!("x".repeat(TAIL_BYTES as usize * 9 / 10));
            step(id, 20, "Bash", secret.clone(), out).into_iter().for_each(|r| append(&p, r));
            judged();
        }
        step("x", 10, "Bash", json!({"command": "ls"}), json!("x")).into_iter().for_each(|r| append(&p, r));
        assert_eq!(judged(), "its memory filled up 4 times");
    }

    /// Claude Code writes over 512 KB of notes after each full memory, before the next call ends (seen 27 Dec).
    #[test]
    fn the_notes_after_a_full_memory_hide_neither_it_nor_the_last_progress() {
        let d = tempfile::tempdir().unwrap();
        let at = |s_ago: i64| (now_utc() - jiff::SignedDuration::from_secs(s_ago)).to_string();
        let p = d.path().join("claude/-a-one/s1.jsonl");
        let note = |ago: i64, size: usize| json!({"type": "attachment", "timestamp": at(ago), "attachment": {"content": "x".repeat(size)}});
        let call = |id: &str, ago: i64| {
            let row =
                |kind: &str, block: Value| json!({"type": kind, "timestamp": at(ago), "message": {"content": [block]}});
            let input = json!({"command": format!("cat {id}")});
            [
                row("assistant", json!({"type": "tool_use", "id": id, "name": "Bash", "input": input})),
                row("user", json!({"type": "tool_result", "tool_use_id": id, "content": "x"})),
            ]
        };
        let judged = || {
            let mut a = run(d.path(), None).remove(0);
            (a.state, a.detail) = (WORKING.into(), "thinking".into());
            no_progress(&mut a, Timestamp::UNIX_EPOCH, 600.0, now_utc());
            a.detail
        };
        let said =
            |ago: i64| json!({"type": "user", "timestamp": at(ago), "cwd": d.path(), "message": {"content": "do it"}});
        write(&p, &[vec![said(1500)], call("a", 1490).to_vec()].concat());
        judged();
        for (id, ago) in [("b", 840), ("c", 500), ("d", 100)] {
            let full = json!({"type": "system", "subtype": "compact_boundary", "timestamp": at(ago),
                "compactMetadata": {"trigger": "auto"}});
            // one write, as Claude Code does it: no reading falls in between
            let burst = format!("{full}\n{}\n", note(ago, TAIL_BYTES as usize + 90_000));
            std::io::Write::write_all(&mut std::fs::File::options().append(true).open(&p).unwrap(), burst.as_bytes())
                .unwrap();
            assert_ne!(run(d.path(), None)[0].state, IDLE, "{ago}");
            append(&p, note(ago - 1, 10));
            assert_ne!(run(d.path(), None)[0].state, IDLE, "{ago}");
            call(id, ago - 20).into_iter().for_each(|r| append(&p, r));
            judged();
        }
        assert_eq!(judged(), "its memory filled up 3 times, mostly with the output of `cat`");
        append(&p, note(70, TAIL_BYTES as usize + 90_000));
        append(&p, said(60));
        assert_eq!(judged(), "thinking", "a new message counts at once");
        // a call can start in one reading and end in the next, before more than 512 KB of notes
        let row = |ago: i64, kind: &str, block: Value| json!({"type": kind, "timestamp": at(ago), "message": {"content": [block]}});
        let edit = json!({"type": "tool_use", "id": "e", "name": "Edit", "input": {"file_path": "a.rs"}});
        append(&p, row(50, "assistant", edit));
        let since = run(d.path(), None)[0].progress.unwrap().since;
        append(&p, row(40, "user", json!({"type": "tool_result", "tool_use_id": "e", "content": "ok"})));
        append(&p, note(40, TAIL_BYTES as usize + 90_000));
        assert!(run(d.path(), None)[0].progress.unwrap().since > since, "a saved edit is progress");
    }

    #[test]
    fn collect_rereads_after_a_rule_change() {
        let d = tempfile::tempdir().unwrap();
        let cwd = d.path().join("work");
        let settings = cwd.join(".claude/settings.json");
        write(&settings, &[json!({"permissions": {"deny": ["Bash(zzqx-frob:*)"]}})]);
        let p = d.path().join("claude/-a-one/s1.jsonl");
        let refusal = json!({"type": "user", "timestamp": at(7), "message": {"content": [{"type": "tool_result",
            "tool_use_id": "t1", "is_error": true,
            "content": "Permission to use Bash with command zzqx-frob x has been denied."}]}});
        write(&p, &[user(&cwd), bash("zzqx-frob x"), refusal]);
        codex(d.path(), "rollout-1.jsonl", &cwd, "th1", json!("cli"));
        let why = |agents: Vec<Agent>| {
            agents.iter().find(|a| a.source == "claude-code").unwrap().refused.iter().map(|r| r.why.clone()).collect()
        };
        let first: Vec<String> = why(run(d.path(), None));
        assert!(first[0].starts_with("deny rule `Bash(zzqx-frob:*)`"), "{first:?}");
        std::fs::write(&settings, "{}").unwrap();
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(10);
        std::fs::File::options().write(true).open(&settings).unwrap().set_modified(later).unwrap();
        let before = reads();
        let second: Vec<String> = why(run(d.path(), None));
        assert_eq!(second, ["deny rule (not found in readable settings)"]);
        assert_eq!(reads() - before, 1, "only the Claude log is read again");
    }

    #[test]
    fn collect_rereads_after_heavy_txt_changes() {
        let d = tempfile::tempdir().unwrap();
        let cwd = d.path().join("work");
        write(&d.path().join("claude/-a-one/s1.jsonl"), &[user(&cwd), bash("zzqx-build all")]);
        assert!(run(d.path(), None)[0].heavy.is_empty());
        std::fs::create_dir_all(cwd.join(".assieme")).unwrap();
        std::fs::write(cwd.join(".assieme/heavy.txt"), "zzqx-build\n").unwrap();
        assert_eq!(run(d.path(), None)[0].heavy.len(), 1);
    }

    /// The log at `p` rewritten by `change`, keeping its mtime, so only the size or the inode can tell.
    fn rewritten(root: &Path, p: &Path, change: impl FnOnce()) {
        let t = std::fs::metadata(p).unwrap().modified().unwrap();
        assert_eq!(run(root, None)[0].state, "idle");
        change();
        std::fs::File::options().write(true).open(p).unwrap().set_modified(t).unwrap();
        let none = |_: &str| -> Vec<(String, String)> { vec![] };
        let got = run(root, None);
        assert_eq!(got[0].state, "working");
        assert_eq!(view(&got), view(&run(root, Some(&none))));
    }

    #[test]
    fn collect_rereads_a_file_replaced_by_another() {
        let d = tempfile::tempdir().unwrap();
        let (p, cwd) = (d.path().join("claude/-a-one/s1.jsonl"), d.path().join("work"));
        write(&p, &[user(&cwd), done()]);
        rewritten(d.path(), &p, || {
            let other = std::fs::read_to_string(&p).unwrap().replace("end_turn", "tool_use"); // the same length
            let tmp = d.path().join("new.jsonl");
            std::fs::write(&tmp, other).unwrap();
            assert_eq!(std::fs::metadata(&tmp).unwrap().len(), std::fs::metadata(&p).unwrap().len());
            std::fs::rename(&tmp, &p).unwrap();
        });
    }

    #[test]
    fn collect_rereads_a_file_rewritten_shorter() {
        let d = tempfile::tempdir().unwrap();
        let (p, cwd) = (d.path().join("claude/-a-one/s1.jsonl"), d.path().join("work"));
        write(&p, &[user(&cwd), done()]);
        rewritten(d.path(), &p, || std::fs::write(&p, format!("{}\n", user(&cwd))).unwrap());
    }

    #[test]
    fn rules_are_stamped_before_they_are_loaded() {
        let d = tempfile::tempdir().unwrap();
        let cwd = d.path().join("work");
        let settings = cwd.join(".claude/settings.json");
        write(&settings, &[json!({"permissions": {"deny": ["Bash(zzqx-frob:*)"]}})]);
        let before = stat(&settings);
        let cache: Mutex<BTreeMap<String, Stamped>> = Mutex::default();
        let user = d.path().join("user.json");
        let once =
            |cwd: &str| cache.lock().unwrap().entry(cwd.into()).or_insert_with(|| rules_stamped(cwd, &user)).clone();
        once(cwd.to_str().unwrap());
        std::fs::write(&settings, "{\"permissions\": {\"deny\": []}}").unwrap();
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(10);
        std::fs::File::options().write(true).open(&settings).unwrap().set_modified(later).unwrap();
        // a later log asking within the same call gets the rules loaded before the write, and their mtime
        let stamp = RefCell::default();
        assert_eq!(recording(&once, &stamp)(cwd.to_str().unwrap()).len(), 1);
        assert!(stamp.borrow().contains(&(settings.clone(), before)));
        assert_ne!(stat(&settings), before);
    }

    #[test]
    fn collect_with_own_rules_bypasses_the_cache() {
        let d = tempfile::tempdir().unwrap();
        six(d.path());
        let none = |_: &str| -> Vec<(String, String)> { vec![] };
        let before = reads();
        run(d.path(), Some(&none));
        run(d.path(), Some(&none));
        assert_eq!(reads() - before, 12);
    }

    #[test]
    fn live_collect_reuses_within_ttl() {
        let (d, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        six(d.path());
        six(other.path());
        let live = LiveCollect::new(std::time::Duration::from_secs(5));
        let get = |root: &Path, at| live.get(&root.join("claude"), &root.join("codex"), now_utc(), at);
        let t0 = Instant::now();
        let first = get(d.path(), t0);
        assert!(Arc::ptr_eq(&first, &get(d.path(), t0 + std::time::Duration::from_secs(4))));
        let later = get(d.path(), t0 + std::time::Duration::from_secs(6));
        assert!(!Arc::ptr_eq(&first, &later));
        assert!(!Arc::ptr_eq(&later, &get(other.path(), t0 + std::time::Duration::from_secs(6))));
        assert_eq!(live.collects.load(std::sync::atomic::Ordering::Relaxed), 3);
    }

    #[test]
    fn live_collect_is_single_flight() {
        let d = tempfile::tempdir().unwrap();
        six(d.path());
        let live = LiveCollect::new(std::time::Duration::from_secs(5));
        let (start, t0) = (std::sync::Barrier::new(2), Instant::now());
        let got: Vec<Arc<Vec<Agent>>> = std::thread::scope(|s| {
            let one = || {
                start.wait();
                live.get(&d.path().join("claude"), &d.path().join("codex"), now_utc(), t0)
            };
            let threads = [s.spawn(one), s.spawn(one)];
            threads.map(|t| t.join().unwrap()).into()
        });
        assert_eq!(live.collects.load(std::sync::atomic::Ordering::Relaxed), 1);
        assert!(Arc::ptr_eq(&got[0], &got[1]));
    }

    #[test]
    fn transcripts_lists_two_sessions_in_one_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let cwd = root.join("work");
        let one = claude(root, "-a-one", &cwd);
        let two = root.join("claude/-a-one/s2.jsonl");
        write(&two, &[user(&cwd), done()]);
        let mut got: Vec<_> = transcripts(&root.join("claude"), &root.join("codex"), now_utc(), 1.0)
            .into_iter()
            .map(|(p, s, c)| (p, s, c.unwrap()))
            .collect();
        got.sort();
        let cwd = cwd.to_string_lossy().into_owned();
        assert_eq!(got, vec![(one, "claude-code".into(), cwd.clone()), (two, "claude-code".into(), cwd)]);
        assert_eq!(run(root, None).len(), 1);
    }

    #[test]
    fn transcripts_skips_subagents_and_internal_codex_kinds() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let cwd = root.join("work");
        let main = claude(root, "-a-one", &cwd); // also writes a subagents/ log
        let cli = codex(root, "rollout-1.jsonl", &cwd, "th1", json!("cli"));
        codex(root, "rollout-2.jsonl", &cwd, "th2", json!({"subagent": {"thread_spawn": {"parent_thread_id": "th1"}}}));
        codex(root, "rollout-3.jsonl", &cwd, "th3", json!({"subagent": {"other": "guardian"}}));
        // another internal kind is an agent of its own in `collect`, so the ladder watches it too
        let review = codex(root, "rollout-4.jsonl", &cwd, "th4", json!({"subagent": {"other": "review"}}));
        let mut got: Vec<_> =
            transcripts(&root.join("claude"), &root.join("codex"), now_utc(), 1.0).into_iter().map(|t| t.0).collect();
        got.sort();
        let mut want = vec![main, cli, review];
        want.sort();
        assert_eq!(got, want);
    }
}

#[cfg(test)]
mod reader_tests {
    use super::*;

    fn rows(lines: &[Value]) -> Vec<Map<String, Value>> {
        lines.iter().map(|l| l.as_object().unwrap().clone()).collect()
    }

    fn claude(lines: &[Value]) -> Agent {
        let mut a = Agent::new("b", "claude", Path::new("/x.jsonl"));
        read_claude(&mut a, &rows(lines), false, &|_: &str| vec![], &RefCell::new(vec![])).unwrap();
        a
    }

    fn moved(ts: &str, task: &str) -> [Value; 3] {
        [
            json!({"type": "assistant", "timestamp": ts, "message": {"stop_reason": "tool_use", "content": [
                {"type": "tool_use", "id": "u1", "name": "Bash", "input": {"command": "cargo test -p brain"}}]}}),
            json!({"type": "user", "timestamp": ts, "toolUseResult": {"backgroundTaskId": task, "backgroundOutputPath": "/tmp/o"},
                "message": {"content": [{"type": "tool_result", "tool_use_id": "u1", "content": "moved to the background"}]}}),
            json!({"type": "assistant", "timestamp": ts, "message": {"stop_reason": "end_turn", "content": [
                {"type": "text", "text": "I'll commit once it passes."}]}}),
        ]
    }

    #[test]
    fn a_shell_moved_to_the_background_stays_open_until_it_ends_or_is_stopped() {
        let a = claude(&moved("2026-12-08T21:41:48Z", "bjg"));
        assert_eq!(a.state, "idle");
        assert_eq!(a.background.len(), 1, "{a:?}");
        assert_eq!(
            (a.background[0].task_id.as_str(), a.background[0].command.as_str()),
            ("bjg", "cargo test -p brain")
        );

        let done = json!({"type": "user", "timestamp": "2026-12-08T22:18:54Z",
            "message": {"content": "<task-notification>\n<task-id>bjg</task-id>\n<status>completed</status>"}});
        assert_eq!(claude(&[moved("2026-12-08T21:41:48Z", "bjg").as_slice(), &[done]].concat()).background, vec![]);

        // mid-turn, Claude Code queues the notes as an attachment (with queue-operation rows); one note can name two shells
        let queued = [
            json!({"type": "queue-operation", "operation": "enqueue", "timestamp": "2026-12-08T22:18:54.604Z",
                "content": "<task-notification>\n<task-id>bjg</task-id>"}),
            json!({"type": "attachment", "timestamp": "2026-12-08T22:18:54.736Z", "attachment": {"type": "queued_command",
                "prompt": "<task-notification>\n<task-id>bjg</task-id>\n<status>completed</status>\n</task-notification>\n\
                    <task-notification>\n<task-id>b2</task-id>\n<status>completed</status>\n</task-notification>"}}),
        ];
        let two =
            [moved("2026-12-08T21:41:48Z", "bjg").as_slice(), &moved("2026-12-08T21:41:49Z", "b2"), &queued].concat();
        assert_eq!(claude(&two).background, vec![]);

        let stop = json!({"type": "assistant", "timestamp": "2026-12-08T22:38:51Z", "message": {"stop_reason": "tool_use",
            "content": [{"type": "tool_use", "id": "u2", "name": "TaskStop", "input": {"task_id": "bjg"}}]}});
        assert_eq!(claude(&[moved("2026-12-08T21:41:48Z", "bjg").as_slice(), &[stop]].concat()).background, vec![]);
    }

    #[test]
    fn a_compaction_or_a_command_claude_code_runs_itself_starts_no_turn() {
        let user = |s: i64, text: &str| json!({"type": "user", "timestamp": format!("2026-12-22T12:0{s}:00Z"), "message": {"content": text}});
        let ended = [
            user(0, "Add the parser."),
            json!({"type": "assistant", "timestamp": "2026-12-22T12:01:00Z", "message": {"stop_reason": "end_turn",
                "content": [{"type": "text", "text": "The parser is in."}]}}),
        ];
        let mut summary = user(2, "This session is being continued from a previous conversation.");
        summary["isCompactSummary"] = json!(true);
        let command = user(3, "<command-name>/compact</command-name>\n<command-message>compact</command-message>");
        let printed = user(4, "<local-command-stdout>Compacted</local-command-stdout>");
        let a = claude(&[ended.as_slice(), &[summary, command, printed]].concat());
        assert_eq!((a.state.as_str(), a.turn_start, a.ended.is_some()), ("idle", claude(&ended).turn_start, true));
        // a command that is a prompt for the agent names its message first
        let review = user(5, "<command-message>review</command-message>\n<command-name>/review</command-name>");
        let a = claude(&[ended.as_slice(), &[review]].concat());
        assert_eq!((a.state.as_str(), a.turn_start), ("working", a.last));
    }

    #[test]
    fn a_message_the_person_sends_mid_turn_makes_the_turn_theirs() {
        let queued = |kind: &str, prompt: &str| {
            json!({"type": "attachment", "timestamp": "2026-12-22T12:35:12Z",
                "attachment": {"type": "queued_command", "origin": {"kind": kind}, "prompt": prompt}})
        };
        let from_builder = "<asm from=\"builder\">Please review my change.</asm>";
        let held = crate::quiet::batch_text(&[json!({"from": "reviewer", "text": "Tests pass."})]);
        let started = json!({"type": "user", "timestamp": "2026-12-22T12:35:00Z", "message": {"content": &held}});
        assert_eq!(claude(&[started]).work_for.as_deref(), Some("reviewer"), "a held note is its sender's");
        let heard = |row: Value| claude(&[row]).heard.into_iter().map(|(_, by)| by).collect::<Vec<_>>();
        assert_eq!(heard(queued("human", from_builder)), ["builder"]);
        assert_eq!(heard(queued("human", &held)), ["reviewer"]);
        assert_eq!(heard(queued("human", "Should add.js stay as it is?")), Vec::<String>::new());
        assert_eq!(
            heard(queued("task-notification", "<task-notification>\n<task-id>b1</task-id>")),
            Vec::<String>::new()
        );
        for (row, by) in [
            (queued("human", "Should add.js stay as it is?"), HUMAN),
            (queued("human", from_builder), "builder"), // a teammate's, typed into the terminal
            (queued("human", &held), "builder"),
            (queued("task-notification", "<task-id>b1</task-id>"), "builder"),
        ] {
            let started =
                json!({"type": "user", "timestamp": "2026-12-22T12:35:00Z", "message": {"content": from_builder}});
            let a = claude(&[started, row.clone()]);
            assert_eq!((a.turn_by.as_deref(), a.work_for.as_deref()), (Some(by), Some(by)), "{row}");
        }
    }

    #[test]
    fn a_finished_background_job_goes_on_with_the_work_of_whoever_gave_it() {
        let user =
            |text: &str| json!({"type": "user", "timestamp": "2026-12-22T12:55:41Z", "message": {"content": text}});
        let done = user("<task-notification>\n<task-id>b1</task-id>");
        for (text, by) in [("Ask me when it ends.", HUMAN), ("<asm from=\"reviewer\">Run it.</asm>", "reviewer")] {
            let a = claude(&[user(text), done.clone()]);
            assert_eq!(a.work_for.as_deref(), Some(by), "{text}");
            assert_eq!(a.turn_by.as_deref(), Some("subagent"), "no person started it: a queued pause stays");
        }
    }

    #[test]
    fn a_codex_code_mode_script_counts_the_commands_inside_it() {
        let js = "const r = await tools.exec_command({cmd: \"cargo test -p brain\"});\ntext(await r.output);";
        let mut a = Agent::new("c", "codex", Path::new("/x.jsonl"));
        let row = json!({"type": "response_item", "timestamp": "2026-12-08T21:00:00Z",
            "payload": {"type": "custom_tool_call", "name": "exec", "call_id": "c1", "input": js}});
        read_codex(&mut a, &rows(&[row]), false, &RefCell::new(vec![])).unwrap();
        assert_eq!(a.cmds, ["cargo test -p brain"]);
        let js = "const cmd = 'cargo test';\nconst note = 'run the tests now';\nawait tools.exec_command({cmd});";
        let mut a = Agent::new("c", "codex", Path::new("/x.jsonl"));
        let row = json!({"type": "response_item", "timestamp": "2026-12-08T21:00:00Z",
            "payload": {"type": "custom_tool_call", "name": "exec", "call_id": "c1", "input": js}});
        read_codex(&mut a, &rows(&[row]), false, &RefCell::new(vec![])).unwrap();
        assert_eq!(a.cmds, [js], "a string that is not passed as cmd is no command");
    }

    /// Codex looks at its own long command again and again (26 December: four looks at one test run called it stuck).
    #[test]
    fn looking_at_a_running_command_is_no_repeated_command() {
        let look = "const r = await tools.write_stdin({session_id:44207,yield_time_ms:30000}); text(r.output);";
        let empty = "const r = await tools.write_stdin({session_id:44207,chars:\"\"}); text(r.output);";
        let typed = "const r = await tools.write_stdin({session_id:44207,chars:\"y\\n\"}); text(r.output);";
        let test = "const r = await tools.exec_command({cmd:\"just test\"}); text(r.output);";
        let read = |scripts: &[&str]| {
            let now: Timestamp = "2026-12-26T15:35:00Z".parse().unwrap();
            let row = |(i, js): (usize, &&str)| {
                json!({"type": "response_item", "timestamp": "2026-12-26T15:34:50Z",
                    "payload": {"type": "custom_tool_call", "name": "exec", "call_id": format!("c{i}"), "input": js}})
            };
            let mut a = Agent::new("c", "codex", Path::new("/x.jsonl"));
            let mut lines = vec![json!({"type": "event_msg", "timestamp": "2026-12-26T15:32:00Z",
                "payload": {"type": "task_started"}})];
            lines.extend(scripts.iter().enumerate().map(row));
            read_codex(&mut a, &rows(&lines), false, &RefCell::new(vec![])).unwrap();
            finish(&mut a, now, 600.0, None);
            (a.state.clone(), a.detail.clone(), a.cmds.len())
        };
        assert_eq!(read(&[test, look, look, look, look]), (WORKING.into(), "running exec: write_stdin".into(), 1));
        assert_eq!(read(&[test, empty, empty, empty, empty]).2, 1);
        assert_eq!(read(&[typed; 4]).0, STUCK, "the same text sent again is a repeat");
        assert_eq!(read(&[test; 4]), (STUCK.into(), "same command x4: exec: just".into(), 4));
        let shell = crate::adapters::codex_label("exec_command", "python tools.py", false);
        assert_eq!(shell, "exec_command: python", "a shell command is no script");
    }

    fn actions(source: &str, lines: &[Value]) -> Vec<String> {
        actions_of(source, lines, false)
    }

    fn actions_of(source: &str, lines: &[Value], asking: bool) -> Vec<String> {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("log.jsonl");
        std::fs::write(&path, lines.iter().map(|l| format!("{l}\n")).collect::<String>()).unwrap();
        recent_actions(&path, source, false, 10, asking).into_iter().map(|(_, t)| t).collect()
    }

    #[test]
    fn starting_subagents_is_a_step_and_repeats_are_counted() {
        let ts = "2026-12-11T14:00:00Z";
        let call = |name: &str, input: Value| {
            json!({"type": "assistant", "timestamp": ts, "message": {"content": [
                {"type": "tool_use", "id": name, "name": name, "input": input}]}})
        };
        let one = call("Agent", json!({"description": "Find every caller"}));
        assert_eq!(actions_of("claude", std::slice::from_ref(&one), false), ["Started a subagent"]);
        let older = call("Task", json!({}));
        let edit = call("Edit", json!({"file_path": "/x/retry.py"}));
        let all = [edit, one.clone(), one, older];
        assert_eq!(actions_of("claude", &all, false), ["Started 3 subagents", "Edited retry.py"]);
        let codex = json!({"timestamp": ts, "payload": {"type": "function_call", "name": "spawn_agent",
                           "call_id": "c1", "arguments": "{\"task_name\": \"find_callers\"}"}});
        assert_eq!(actions_of("codex", &[codex], false), ["Started a subagent"]);
    }

    /// §25: repeats fold, and commits and test runs are named, with the test run's count from its output.
    #[test]
    fn steps_fold_and_name_commits_and_test_runs() {
        let ts = "2026-12-11T14:00:00Z";
        let call = |id: &str, cmd: &str| {
            json!({"type": "assistant", "timestamp": ts, "message": {"content": [
            {"type": "tool_use", "id": id, "name": "Bash", "input": {"command": cmd}}]}})
        };
        let result = |id: &str, text: &str| {
            json!({"type": "user", "timestamp": ts, "message": {"content": [
            {"type": "tool_result", "tool_use_id": id, "content": text}]}})
        };
        let edit = |id: &str, file: &str| {
            json!({"type": "assistant", "timestamp": ts, "message": {"content": [
            {"type": "tool_use", "id": id, "name": "Edit", "input": {"file_path": file}}]}})
        };
        let lines = [
            call("a", "git status"),
            call("b", "git diff"),
            call("c", "git log -3"),
            call("d", "git add -A"),
            edit("e", "/w/a.rs"),
            edit("f", "/w/b.rs"),
            call("g", "cargo test -p brain"),
            result("g", "test result: ok. 700 passed; 0 failed\ntest result: ok. 8 passed; 0 failed"),
            call("h", "git commit -m 'Fold steps'"),
        ];
        assert_eq!(
            actions("claude", &lines),
            ["Committed", "Ran the tests: 708 passed", "Edited b.rs", "Edited a.rs", "Ran git 4 times"]
        );
        assert_eq!(
            test_counts("Test Files  12 passed (12)\n      Tests  706 passed | 2 failed (708)").as_deref(),
            Some("706 passed, 2 failed")
        );
        assert_eq!(test_counts("no tests ran"), None);
        let codex = [
            json!({"timestamp": ts, "type": "response_item", "payload": {"type": "function_call", "name": "exec_command",
                "call_id": "c1", "arguments": "{\"cmd\": \"npm test\"}"}}),
            json!({"timestamp": ts, "type": "response_item", "payload": {"type": "function_call_output", "call_id": "c1",
                "output": "Tests: 1 failed, 41 passed, 42 total"}}),
        ];
        assert_eq!(actions("codex", &codex), ["Ran the tests: 41 passed, 1 failed"]);
    }

    /// The person said no three times: the agent did not fail three times, so it is not going in circles.
    #[test]
    fn a_command_the_person_refused_is_no_failure() {
        let failures = |denied: bool| {
            let mut a = Agent::new("c", "claude-code", Path::new("/x.jsonl"));
            let lines = [
                json!({"type": "assistant", "timestamp": "2026-12-22T00:03:20Z", "message": {"content": [
                    {"type": "tool_use", "id": "a", "name": "Bash", "input": {"command": "date"}}]}}),
                json!({"type": "user", "timestamp": "2026-12-22T00:03:27Z", "toolDenialBeforeRun": denied, "message": {"content": [
                    {"type": "tool_result", "tool_use_id": "a", "is_error": true,
                     "content": "The user doesn't want to proceed with this tool use. The tool use was rejected."}]}}),
            ];
            read_claude(&mut a, &rows(&lines), false, &|_: &str| vec![], &RefCell::new(vec![])).unwrap();
            a.failures.len()
        };
        assert_eq!((failures(true), failures(false)), (0, 1));
    }

    /// The messages about retries an agent gets for the runs of `(command, passes)`, a minute apart; `more` is what
    /// its log says after them.
    fn retry_messages(runs: &[(&str, bool)], more: &[Value]) -> Vec<String> {
        let mut a = Agent::new("c", "claude-code", Path::new("/x.jsonl"));
        let mut lines = vec![];
        for (i, (command, passes)) in runs.iter().enumerate() {
            let at = |s: usize| format!("2026-12-22T00:{i:02}:{s:02}Z");
            lines.push(
                json!({"type": "assistant", "timestamp": at(0), "message": {"stop_reason": "tool_use", "content": [
                {"type": "tool_use", "id": format!("t{i}"), "name": "Bash", "input": {"command": command}}]}}),
            );
            lines.push(json!({"type": "user", "timestamp": at(30), "message": {"content": [
                {"type": "tool_result", "tool_use_id": format!("t{i}"), "is_error": !passes,
                 "content": "error: test failed, to rerun pass `-p shop --lib`"}]}}));
        }
        lines.extend_from_slice(more);
        read_claude(&mut a, &rows(&lines), false, &|_: &str| vec![], &RefCell::new(vec![])).unwrap();
        let now = "2026-12-22T00:10:00Z".parse().unwrap();
        let found = detect::live_findings(&[a], now);
        found.iter().filter(|f| f["kind"] == "loop").filter_map(|f| f["message"].as_str().map(String::from)).collect()
    }

    #[test]
    fn a_retry_message_needs_failures_with_no_pass_in_between() {
        let fails = ("cargo test -p shop", false);
        let said = retry_messages(&[fails, fails, fails], &[]);
        assert_eq!(said.len(), 1);
        assert!(!said[0].contains("the same way"), "the outputs are alike, not known to be the same: {said:?}");
        // one test after another written and made to pass is ordinary work
        assert!(retry_messages(&[fails, fails, ("cargo test -p shop cart", true), fails], &[]).is_empty());
        assert_eq!(retry_messages(&[fails, fails, ("cargo fmt", true), fails], &[]).len(), 1, "another command passed");
        let sent_off = [
            json!({"type": "assistant", "timestamp": "2026-12-22T00:05:00Z", "message": {"stop_reason": "tool_use", "content": [
                {"type": "tool_use", "id": "bg", "name": "Bash", "input": {"command": "cargo test -p shop"}}]}}),
            json!({"type": "user", "timestamp": "2026-12-22T00:05:01Z", "toolUseResult": {"backgroundTaskId": "b1"},
                "message": {"content": [{"type": "tool_result", "tool_use_id": "bg", "content": "Running in the background"}]}}),
        ];
        assert_eq!(retry_messages(&[fails, fails, fails], &sent_off).len(), 1, "in the background is not a pass");
    }

    /// Codex answers before a long command ends; only an exit code of 0 says that it passed.
    #[test]
    fn a_codex_command_that_still_runs_or_failed_is_no_pass() {
        let left = |second: Value, look: Option<(Value, Value)>| {
            let failed = json!("Process exited with code 1\nOutput:\nassertion failed: the cart total is 3, not 4");
            let run = |id: &str, output: Value| {
                let row = |payload: Value| json!({"type": "response_item", "timestamp": "2026-12-26T15:34:50Z", "payload": payload});
                let js = "const r = await tools.exec_command({cmd:\"cargo test -p shop\"}); text(r.output);";
                [
                    row(json!({"type": "custom_tool_call", "name": "exec", "call_id": id, "input": js})),
                    row(json!({"type": "custom_tool_call_output", "call_id": id, "output": output})),
                ]
            };
            let mut a = Agent::new("c", "codex", Path::new("/x.jsonl"));
            let mut lines = [run("c1", failed), run("c2", second)].concat();
            if let Some((call, output)) = look {
                for mut payload in [call, json!({"type": "custom_tool_call_output", "output": output})] {
                    payload["call_id"] = json!("c3");
                    lines.push(
                        json!({"type": "response_item", "timestamp": "2026-12-26T15:35:50Z", "payload": payload}),
                    );
                }
            }
            read_codex(&mut a, &rows(&lines), false, &RefCell::new(vec![])).unwrap();
            a.failures.len()
        };
        let texts = |last: &str| {
            json!([{"type": "input_text", "text": "Script completed\nWall time 30.0 seconds\nOutput:\n"},
                {"type": "input_text", "text": last}])
        };
        let running = || json!("Script running with cell ID 1\nWall time 31.0 seconds\nOutput:\n");
        assert_eq!(left(running(), None), 1);
        assert_eq!(left(json!("Process running with session ID 7\nOutput:\n"), None), 1);
        assert_eq!(left(texts("SESSION_ID=52565"), None), 1);
        assert!(left(texts("EXIT_CODE=1"), None) >= 1);
        assert_eq!(left(texts("EXIT_CODE=0"), None), 0);
        assert_eq!(left(json!("Process exited with code 0\nOutput:\nok"), None), 0);
        // the result comes with a later look at it
        let wait = json!({"type": "function_call", "name": "wait", "arguments": "{\"cell_id\":\"1\"}"});
        let look = json!({"type": "custom_tool_call", "name": "exec",
            "input": "const r = await tools.write_stdin({session_id:52565}); text(r.output);"});
        assert_eq!(left(running(), Some((wait, texts("EXIT_CODE=0")))), 0);
        assert_eq!(left(texts("SESSION_ID=52565"), Some((look.clone(), texts("SESSION_ID=52565")))), 1);
        assert_eq!(left(texts("SESSION_ID=52565"), Some((look, texts("EXIT_CODE=0")))), 0);
    }

    #[test]
    fn an_agent_that_has_stopped_gets_no_retry_message() {
        let fails = ("cargo test -p shop", false);
        let end = json!({"type": "assistant", "timestamp": "2026-12-22T00:05:00Z", "message": {
            "stop_reason": "end_turn", "content": [{"type": "text", "text": "The test needs a key."}]}});
        assert!(retry_messages(&[fails, fails, fails], &[end]).is_empty());
    }

    /// An agent that waits for its turn to run the full tests is neither silent nor without progress, and its job does
    /// not run beside the other one yet.
    #[test]
    fn an_agent_that_waits_for_its_turn_raises_no_alarm() {
        let _scratch = crate::testkit::scratch("status-queue");
        let now = now_utc();
        let ago = |min: i64| now - jiff::SignedDuration::from_mins(min);
        let agent = |name: &str| {
            let mut a = Agent::new(name, "claude-code", Path::new(&format!("/{name}.jsonl")));
            let label = "cargo test".to_string();
            a.state = WORKING.into();
            a.last = Some(ago(12));
            a.pending = vec![(name.into(), Call { name: "Bash".into(), label: label.clone(), command: label.clone() })];
            a.heavy = vec![HeavyRun { at: ago(12), kind: "test".into(), full: true, label, call_id: name.into() }];
            a
        };
        let ask = |name: &str, root: u32| {
            crate::queue::ask(crate::queue::Job {
                ticket: root.into(),
                root,
                session: name.into(),
                call: "exec-1".into(), // Codex's hook has another id than its log
                ..Default::default()
            })
        };
        let state = |name: &str| {
            let mut a = agent(name);
            finish(&mut a, now, 600.0, crate::queue::held_until(name));
            a.state
        };
        let overlaps = |now: Timestamp| {
            let found = detect::live_findings(&[agent("first"), agent("second")], now);
            found.iter().filter(|f| f["kind"] == "overlap").count()
        };
        assert_eq!((state("second").as_str(), overlaps(now)), (STUCK, 1), "without the queue");
        // each message names when its cause began, so a new line in the log doesn't send it again (`run_automatic`)
        let mut often = agent("often");
        often.heavy =
            (0..6).map(|i| HeavyRun { at: ago(50 - i), call_id: format!("h{i}"), ..often.heavy[0].clone() }).collect();
        let found = detect::live_findings(&[agent("first"), agent("second"), often], now);
        let since = |kind: &str| found.iter().find(|f| f["kind"] == kind).unwrap()["since"].clone();
        assert_eq!((since("overlap"), since("repeats")), (json!(ago(12).to_string()), json!(ago(50).to_string())));
        assert!(ask("first", 900_001) && !ask("second", 900_002));
        assert_eq!((state("second").as_str(), overlaps(now)), (WORKING, 0));
        assert_eq!(state("first"), STUCK, "it had its turn at once");
        let mut a = agent("second");
        a.progress = Some(crate::ladder::events::Progress { since: ago(30), called: ago(1), cut: false });
        no_progress(&mut a, ago(60), 600.0, now);
        assert_eq!(a.state, WORKING);
        // let through beside the other: nobody is told to wait
        assert!(crate::queue::handlers().len() == 1 && !crate::queue::start_now("elsewhere"));
        crate::queue::start_now("");
        assert!(ask("second", 900_002));
        assert_eq!(overlaps(now), 0);
    }

    /// A command that waits for the person's permission has not run, so the history leaves it out.
    #[test]
    fn a_step_that_waits_for_permission_is_left_out() {
        let ts = "2026-12-22T00:13:27Z";
        let call = |id: &str| {
            json!({"type": "assistant", "timestamp": ts, "message": {"content": [
                {"type": "tool_use", "id": id, "name": "Bash", "input": {"command": "date"}}]}})
        };
        let result = json!({"type": "user", "timestamp": ts, "message": {"content": [
            {"type": "tool_result", "tool_use_id": "a", "content": "Tue"}]}});
        let lines = [call("a"), result, call("b")];
        assert_eq!(actions_of("claude", &lines, true), ["Ran date"]);
        assert_eq!(actions_of("claude", &lines, false), ["Ran date 2 times"], "a running command still shows");
    }

    /// A step the person or a rule stopped never ran, so it doesn't say "Ran date, failed".
    #[test]
    fn a_refused_step_says_it_was_not_allowed() {
        let ts = "2026-12-22T00:03:27Z";
        let step = |name: &str, input: Value, said: &str, denied: bool| {
            [
                json!({"type": "assistant", "timestamp": ts, "message": {"content": [
                    {"type": "tool_use", "id": said, "name": name, "input": input}]}}),
                json!({"type": "user", "timestamp": ts, "toolDenialBeforeRun": denied, "message": {"content": [
                    {"type": "tool_result", "tool_use_id": said, "content": said, "is_error": true}]}}),
            ]
        };
        let lines = [
            step("Bash", json!({"command": "ls /none"}), "Exit code 1", false),
            step("Bash", json!({"command": "date -u"}), "The user doesn't want to proceed with this tool use.", true),
            step(
                "Bash",
                json!({"command": "curl x.org"}),
                "Permission to use Bash with command curl x.org has been denied.",
                false,
            ),
            step("Edit", json!({"file_path": "/w/b.rs"}), "The user doesn't want to proceed.", true),
            step("Bash", json!({"command": "git commit -m x"}), "The user does not want to proceed.", true),
        ];
        assert_eq!(
            actions("claude", &lines.concat()),
            [
                "Not allowed to commit",
                "Not allowed to edit b.rs",
                "Not allowed to run curl",
                "Not allowed to run date",
                "Ran ls, failed"
            ]
        );
    }

    /// Row 45: Codex 0.174 logs each command inside a JavaScript `exec` script; the list shows those commands.
    #[test]
    fn a_codex_code_mode_script_lists_the_commands_it_ran() {
        let js = "const a = await tools.exec_command({cmd: \"cargo fmt --check\"});\n\
                  const b = await tools.exec_command({cmd: \"ls src\"});\ntext(a.output + b.output);";
        let row = |input: &str| {
            json!({"type": "response_item", "timestamp": "2026-03-02T09:10:00Z",
            "payload": {"type": "custom_tool_call", "name": "exec", "call_id": "c1", "input": input}})
        };
        assert_eq!(actions("codex", &[row(js)]), ["Ran ls", "Ran cargo"]);
        assert_eq!(actions("codex", &[row("text('no commands here');")]), Vec::<String>::new());
    }

    /// Row 48: a background shell's notice is no note from a subagent; a stopped or failed one says so.
    #[test]
    fn a_task_notice_says_which_kind_of_task_ended_and_how() {
        let note = |summary: &str, status: &str, extra: &str| {
            json!({"type": "user", "timestamp": "2026-03-02T09:14:00Z",
            "message": {"content": format!("<task-notification>\n<task-id>k7</task-id>\n<status>{status}</status>\n\
                <summary>{summary}</summary>\n{extra}</task-notification>")}})
        };
        let shell = "Background command \"Run the slow suite\" completed (exit code 0)";
        let agent = "Agent \"Draft the changelog\" completed";
        let cases = [
            (note(shell, "completed", ""), "Background command finished"),
            (note("Background shell \"Watch the build\" was stopped", "killed", ""), "Background command stopped"),
            (
                note("Background command \"Run the slow suite\" failed with exit code 1", "failed", ""),
                "Background command failed",
            ),
            (note(agent, "completed", "<result>Drafted.</result>\n"), "Took a note from subagent"),
            (note("Agent \"Draft the changelog\" was stopped", "killed", ""), "Subagent stopped"),
            (note("Agent \"Draft the changelog\" failed", "failed", ""), "Subagent failed"),
            (note("Background agent \"Draft\" was stopped", "stopped", ""), "Subagent stopped"),
            (
                json!({"type": "user", "timestamp": "2026-03-02T09:14:00Z", "message": {"content":
                "<task-notification>\n<task-id>m1</task-id>\n<summary>Monitor event: \"Watch the queue\"</summary>\n<event>3 jobs left</event>\n</task-notification>"}}),
                "Background watch sent an update",
            ),
        ];
        for (row, want) in cases {
            assert_eq!(actions("claude-code", std::slice::from_ref(&row)), [want], "{row}");
        }
        // a Monitor call's notice with no status and no event, whose summary doesn't name it
        let watch = json!({"type": "assistant", "timestamp": "2026-03-02T09:13:00Z", "message": {"content": [
            {"type": "tool_use", "id": "w9", "name": "Monitor", "input": {"command": "tail -f queue.log"}}]}});
        let quiet = json!({"type": "user", "timestamp": "2026-03-02T09:14:00Z", "message": {"content":
            "<task-notification>\n<task-id>m2</task-id>\n<tool-use-id>w9</tool-use-id>\n<summary>Watch \"queue\" timed out</summary>\n</task-notification>"}});
        assert_eq!(actions("claude-code", &[watch, quiet]), ["Background watch finished"]);
    }
}
