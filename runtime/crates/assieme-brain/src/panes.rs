//! The Terminals view: one pane per Assieme agent, with its state, the needs-you strip, and the buttons that act.
//!
//! Panes are built from the core's terminal rows (hook status, folder, program), the log agents `status::collect` finds,
//! matched by worktree folder, the same suggestions as the command-line live view (`live::suggest`), the menu on the
//! agent's screen, and suggested answers to a plain-word question (`Answers`).
use crate::prelude::*;
use crate::util::{lock, text};
use crate::{adapters, brief, budget, fixes, launch, live, prompts, reports, settings, status, team};
use serde_json::json;
use sha1::{Digest, Sha1};

// The pane states: what the window shows for an agent, from its log state (`status::ORDER`) and its hook.
pub const ASKING: &str = "asking";
pub const STUCK: &str = "stuck";
pub const WAITING: &str = "waiting";
pub const WORKING: &str = "working";
pub const IDLE: &str = "idle";
pub const EXITED: &str = "exited";
pub const AT_LIMIT: &str = "at-limit"; // set by the team map when the plan's limit is reached
/// The pane states that need the person, in the order the needs-you strip lists them.
pub const NEEDS_YOU: [&str; 3] = [ASKING, STUCK, WAITING];
const ACTIONS: [&str; 3] = ["nudge", "compact", "tell"]; // `quiet` stays in the command line
pub const CHANGED: &str = "This question changed. Take a look.";
pub const ANSWERED: &str = "You answered its question."; // never the question: the action log keeps no words of the agents'
const SAVED: &str = "Saved to the team brief as a decision.";
pub const ANSWERED_BY_ASSISTANT: &str = "Answered from your assistant.";
const RUN_GAP_MS: i64 = 120_000; // agents of one start are created within seconds of each other

use crate::quiet::real_opt as real;

fn ms(r: &Value) -> i64 {
    r["created_ms"].as_i64().unwrap_or(0)
}

fn role_of(r: &Value) -> &str {
    r["labels"][team::ROLE].as_str().filter(|s| !s.is_empty()).unwrap_or_else(|| r["address"].as_str().unwrap_or(""))
}

use crate::quiet::stamp;
use crate::status::BackgroundShell;

/// Terminal address -> the most recent log agent started in that terminal's folder. Not the folder it is in now: a
/// Claude Code log follows the shell's `cd` (bug 42), and the person's own session in a folder inside a terminal's
/// must not take it over. A log whose newest row is older than the terminal tells of an earlier run (the agent was
/// started again), so it is none.
pub fn matching(rows: &[Value], agents: &[Agent]) -> BTreeMap<String, Agent> {
    let mut out: BTreeMap<String, Agent> = BTreeMap::new();
    let start = |a: &Agent| real(a.home());
    let started: Vec<_> = agents.iter().map(|a| (start(a), a)).collect();
    for r in rows {
        let here = real(r["cwd"].as_str());
        let best = started.iter().filter(|(s, _)| s.is_some() && *s == here).map(|(_, a)| *a).max_by_key(|a| a.last);
        let best = best.filter(|a| a.last.is_none_or(|l| l.as_millisecond() >= ms(r)));
        if let (Some(a), Some(address)) = (best, r["address"].as_str()) {
            out.insert(address.into(), a.clone());
        }
    }
    out
}

/// The lines above a permission menu without the agent's own tips ("Tip: auto mode handles these prompts…"), which
/// are about its menu, not what is approved. A tip wrapped onto more lines goes on in lower case.
fn without_tips(text: &str) -> String {
    let mut tip = false;
    text.lines()
        .filter(|l| {
            tip = l.starts_with("Tip:") || (tip && l.starts_with(|c: char| c.is_lowercase()));
            !tip
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Claude Code's own lines between a command and its question: which rule made it ask. Not what is approved.
fn about_mode(l: &str) -> bool {
    l.starts_with("/permissions to ") || (l.starts_with("Rule ") && l.ends_with(" overrides auto mode."))
}

/// A short stable id. Never stored: a button is only ever compared with the ones on the pane right now.
pub fn id(parts: &[&str]) -> String {
    crate::util::hex(&Sha1::digest(parts.join("\u{1f}"))[..5])
}

/// A new prompt's row reaches the log within seconds of its hook's "working".
const PROMPT_LAG_MS: i64 = 15_000;

fn state_of(r: &Value, a: Option<&Agent>, waiting: &BTreeSet<String>, now: Timestamp) -> &'static str {
    let mut hook = r["status"]["state"].as_str();
    let log = a.map_or("", |a| a.state.as_str());
    // a hook's "working" sent before the log showed the turn end is stale: its Stop report can go missing (bug 46),
    // and a turn that ended with a shell left in the background then never turned stuck. The time of its last word,
    // not of the last change: a new prompt's "working" repeats the word (an older core gives only the change). One
    // said after the end is a new prompt only while the log can still be behind it (bug 69: a "working" the log never
    // followed kept a turn that ended with a silent background command working for good).
    let said = r["report_ms"].as_i64().or(r["status_ms"].as_i64());
    let stale = |a: &Agent| {
        a.ended
            .zip(said)
            .is_some_and(|(end, said)| said < end.as_millisecond() || now.as_millisecond() - said > PROMPT_LAG_MS)
    };
    if hook == Some("working") && log == status::IDLE && a.is_some_and(stale) || a.is_some_and(|a| left_question(r, a))
    {
        hook = None;
    }
    if r["state"] == "finished" {
        EXITED
    } else if hook == Some("blocked") || log == status::WAITING_ON_YOU {
        ASKING
    } else if log == status::STUCK {
        STUCK
    } else if log == status::WORK_WAITING || a.is_some_and(|a| waiting.contains(&a.name)) {
        WAITING
    } else if hook == Some("working") || matches!(log, status::WORKING | status::WAITING_ON_SUBAGENTS) {
        WORKING
    } else {
        IDLE
    }
}

/// The subagents it started while any still runs: those, the longest first, then the ones that ended beside them.
/// `state` is "running", "silent" (no output for long) or "done"; `seconds` is how long it has run, or ran.
fn subagents(a: &Agent, run_ms: i64, now: Timestamp) -> Vec<Value> {
    let start = |c: &Agent| {
        // a long log's last turn began above the part of it that is read
        let first = || status::parse_ts(&status::first_row(&c.path).ok()?["timestamp"]);
        c.turn_start.or_else(first).or(c.last)
    };
    let ended = |c: &Agent| if c.state == status::IDLE { c.ended.or(c.last) } else { None };
    let mut all: Vec<_> = a.children.iter().filter_map(|c| Some((start(c)?, ended(c), c))).collect();
    all.retain(|(start, _, _)| start.as_millisecond() >= run_ms);
    let Some(first) = all.iter().filter(|(_, end, _)| end.is_none()).map(|(start, _, _)| *start).min() else {
        return vec![];
    };
    all.retain(|(_, end, _)| end.is_none_or(|e| e > first));
    all.sort_by_key(|(start, end, _)| (end.is_some(), *start));
    let row = |(start, end, c): (Timestamp, Option<Timestamp>, &Agent)| {
        let state = if end.is_some() {
            "done"
        } else if c.state == status::STUCK {
            "silent"
        } else {
            "running"
        };
        json!({"task": status::subagent_task(c), "state": state, "seconds": (end.unwrap_or(now) - start).as_secs().max(0)})
    };
    all.into_iter().map(row).collect()
}

/// The team's steward, when it can act: it runs, and neither a pause nor its plan's limit holds it.
pub(crate) fn steward<'a, 'b>(
    mut panes: impl Iterator<Item = &'a Value>,
    matched: &'b BTreeMap<String, Agent>,
    limits: &Value,
) -> Option<&'b Agent> {
    let can = panes.find(|p| {
        p["role"] == crate::preset::STEWARD
            && [IDLE, WORKING, ASKING].iter().any(|s| p["state"] == *s)
            && p["paused_by_fix"] != true
            && p["fix"]["budget"].is_null()
            && limits[text(p, "agent")]["reached"] != true
    });
    can.and_then(|p| matched.get(text(p, "address")))
}

/// The steward got a message of this agent's last turn, and was not done with it before the agent stopped: it settles
/// the stop, or calls report itself.
pub(crate) fn told(steward: &Agent, role: &str, a: &Agent) -> bool {
    let mut got = steward.wakes.iter().chain(&steward.heard);
    let told = got.any(|(at, by)| by == role && a.turn_start.is_some_and(|t| *at >= t));
    told && steward.ended.zip(a.ended).is_none_or(|(s, a)| s >= a)
}

/// `settling` on each agent that stopped while the steward works on it, or waits for the person about it.
pub(crate) fn mark_settling(panes: &mut [Value], matched: &BTreeMap<String, Agent>, limits: &Value) {
    let busy = panes.iter().filter(|p| p["state"] != IDLE);
    let Some(steward) = steward(busy, matched, limits) else { return };
    // what it works on now: this turn's messages, or the last one while it goes on after the person's answer
    let last = steward.wakes.iter().rev().find(|(_, by)| by != "subagent");
    let on = |role: &str| {
        let mut got = steward.wakes.iter().chain(&steward.heard);
        last.is_some_and(|(_, by)| by == role)
            || got.any(|(at, by)| by == role && steward.turn_start.is_none_or(|t| *at >= t))
    };
    for p in panes.iter_mut().filter(|p| p["state"] == IDLE && p["paused_by_fix"] != true) {
        let agent = matched.get(text(p, "address"));
        if agent.is_some_and(|a| a.said_stop && on(text(p, "role")) && told(steward, text(p, "role"), a)) {
            p["settling"] = json!(true);
        }
    }
}

/// Whether the hook's "blocked" is out of date: the log shows the turn ended after it. Esc on a question or a permission
/// request ends a Claude Code turn, and no hook runs for it.
pub fn left_question(r: &Value, a: &Agent) -> bool {
    let said = r["report_ms"].as_i64().or(r["status_ms"].as_i64());
    r["status"]["state"] == "blocked" && a.ended.zip(said).is_some_and(|(end, said)| said < end.as_millisecond())
}

/// The agents with "No progress" judged for this team's roles that can edit; None when it changes none of them.
pub fn judged(rows: &[Value], agents: &[Agent], edits: &dyn Fn(&str) -> bool) -> Option<Vec<Agent>> {
    let quiet = settings::threshold("quiet_minutes") * 60.0;
    let matched = matching(rows, agents);
    let mut out: Option<Vec<Agent>> = None;
    for r in rows.iter().filter(|r| edits(role_of(r))) {
        let Some(was) = r["address"].as_str().and_then(|t| matched.get(t)) else { continue };
        let mut now = was.clone();
        status::no_progress(&mut now, Timestamp::from_millisecond(ms(r)).unwrap_or_default(), quiet, status::now_utc());
        if now != *was {
            let all = out.get_or_insert_with(|| agents.to_vec());
            all.iter_mut().filter(|a| a.path == now.path).for_each(|a| *a = now.clone());
        }
    }
    out
}

/// Commands that run until stopped: a preview server or a watcher left running is no work in progress.
pub(crate) static SERVES: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(
        r"\b(npm|pnpm|yarn|bun)\s+(run\s+)?(dev|start|serve|preview|watch)\b|\bvite(\s+(dev|serve|preview)\b|\s*$)|--watch\b|\bhttp\.server\b|\bnext\s+(dev|start)\b|\b(nodemon|watchexec|serve)\b|\bcargo\s+watch\b|\btauri\s+dev\b|\btail\s+-[fF]\b",
    )
    .expect("a fixed pattern")
});

/// The newest background shell started in this terminal's run that is still open and not a server or watcher: (its
/// command, seconds since its log or its output last moved).
fn background(a: &Agent, start_ms: i64, now: Timestamp) -> Option<(&str, f64)> {
    let open = |b: &&BackgroundShell| b.at.as_millisecond() >= start_ms && !SERVES.is_match(&b.command);
    let BackgroundShell { at, command: cmd, output: out, .. } = a.background.iter().rfind(open)?;
    let wrote = std::fs::metadata(out).and_then(|m| m.modified()).ok().and_then(|t| Timestamp::try_from(t).ok());
    let moved = [Some(*at), a.last, wrote].into_iter().flatten().max()?;
    Some((cmd, (now - moved).as_secs_f64().max(0.0)))
}

fn since(r: &Value, a: Option<&Agent>, state: &str, now: Timestamp) -> Value {
    let stalled = a.and_then(|a| a.stalled).filter(|_| state == STUCK); // the same time at every look: one problem
    let when = stalled
        .or(a.and_then(|a| a.ask_since.filter(|_| state == ASKING).or(a.ended.filter(|_| state == IDLE)).or(a.last)));
    if let Some(when) = when {
        return json!((now - when).as_secs_f64().max(0.0) as i64);
    }
    // back in its conversation, it has said "idle" since its return, not since it finished
    if state == IDLE && r["labels"][team::SESSION].is_string() {
        return Value::Null;
    }
    // stopped at its first prompt (trust, a hook review), it has reported no state and has no log: it waits since it started
    let started = || r["created_ms"].as_f64().filter(|_| state == ASKING);
    match r["status_ms"].as_f64().filter(|m| *m != 0.0).or_else(started) {
        Some(m) => json!((now.as_millisecond() as f64 / 1000.0 - m / 1000.0).max(0.0) as i64),
        None => Value::Null,
    }
}

/// `cap`, but a sentence that starts with the agent's name keeps the name as it is.
fn cap_but(role: &str, text: &str) -> String {
    if text.starts_with(role) { text.into() } else { cap(text) }
}

fn cap(text: &str) -> String {
    let mut c = text.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

/// The trust prompt's keys only while it is the prompt on screen: nothing after its last option may be another menu
/// or a question (older trust text in the scrollback must not turn a live permission menu into "Trust this folder").
fn current_trust_keys(screen: &str) -> Option<Vec<&'static str>> {
    let keys = prompts::trust_keys(screen)?;
    let lines: Vec<&str> = screen.lines().collect();
    let at = lines.iter().rposition(|l| l.contains("Yes, I trust this folder") || l.contains("Trust and continue"))?;
    let after = lines[at + 1..].join("\n");
    (prompts::menu(&after).is_empty() && prompts::asked_in(&after).is_none()).then_some(keys)
}

/// The panel's words for Claude Code's folder-trust prompt.
const TRUST_QUESTION: &str = "Trust this folder so the agent can read, edit and run files in it?";

/// `about` (the text above a menu) is part of the id: two menus with the same choices are different questions. Where its
/// lines wrap is not: that changes with the terminal's width.
pub fn button(role: &str, kind: &str, label: &str, send: Option<&str>, about: &str) -> Value {
    let words = about.lines().flat_map(|l| l.strip_prefix('│').unwrap_or(l).split_whitespace());
    let about = words.collect::<Vec<_>>().join(" ");
    json!({"id": id(&[role, kind, label, send.unwrap_or("\0"), &about]), "label": label, "kind": kind, "send": send})
}

/// A menu choice the agent marked "(Recommended)": its words without the mark, and true.
fn recommended(label: &str) -> (&str, bool) {
    match label.trim_end().strip_suffix("(Recommended)") {
        Some(rest) => (rest.trim_end(), true),
        None => (label, false),
    }
}

/// `question`: the agent's plain-word question, when that is what it waits on (an answer goes in the team brief).
pub fn fix(role: &str, buttons: Vec<Value>, text: &str, question: Option<&str>) -> Value {
    let ids: Vec<&str> = buttons.iter().filter_map(|b| b["id"].as_str()).collect();
    // a menu's buttons already carry all it asks; `text` can be the last line of a wrapped question
    let named = if buttons.iter().any(|b| b["kind"] == "menu") { "" } else { text };
    json!({"id": id(&[role, named, &ids.join(",")]), "text": text, "buttons": buttons, "question": question})
}

/// The rows of the team's latest start: the core keeps finished terminals of earlier runs under the same name.
/// Every terminal carries its run's start ([`team::RUN`]), so an agent that stopped before the others restarted stays.
pub fn current_run(rows: &[Value]) -> Vec<Value> {
    let run = |r: &Value| r["labels"][team::RUN].as_str().and_then(|s| s.parse::<i64>().ok());
    if let Some(newest) = rows.iter().filter_map(run).max() {
        return rows.iter().filter(|r| r["state"] == "live" || run(r) == Some(newest)).cloned().collect();
    }
    // terminals started before runs were labelled: the run began at the earliest live one
    let live = rows.iter().filter(|r| r["state"] == "live").map(ms);
    let first = live.min().unwrap_or_else(|| rows.iter().map(ms).max().unwrap_or(0));
    rows.iter().filter(|r| r["state"] == "live" || ms(r) >= first - RUN_GAP_MS).cloned().collect()
}

/// One row per role: the live terminal, else the newest (a restarted team keeps its old, finished rows).
fn latest(rows: Vec<Value>) -> Vec<Value> {
    let mut best: Vec<((bool, i64), Value)> = vec![];
    for r in rows {
        let key = (r["state"] == "live", ms(&r));
        match best.iter_mut().find(|b| role_of(&b.1) == role_of(&r)) {
            Some(b) if key > b.0 => *b = (key, r),
            Some(_) => {}
            None => best.push((key, r)),
        }
    }
    best.into_iter().map(|b| b.1).collect()
}

/// The program an argv runs: past a leading `env` and its KEY=VALUE words (the push block wraps agents in them).
pub(crate) fn program(argv: &Value) -> String {
    let words: Vec<&str> = argv.as_array().map_or(vec![], |a| a.iter().filter_map(Value::as_str).collect());
    let base = |w: &str| Path::new(w).file_name().map_or(String::new(), |f| f.to_string_lossy().into());
    let from = words.iter().position(|w| base(w) != "env" && !w.contains('=')).unwrap_or(words.len().saturating_sub(1));
    words.get(from).map_or(String::new(), |w| base(w))
}

/// A background command this long without output, and without CPU, is hung: Assieme tells the agent to stop and
/// rerun it once (§20).
pub const HUNG_S: f64 = 1200.0;
/// A second hang within this long after Assieme's rerun goes to the person.
const RERUN_AGAIN_S: f64 = 3.0 * 3600.0;

/// The CPU, in percent of one core, of the processes that run `cmd` for the agent and their children, from `ps -A -o
/// pid=,ppid=,%cpu=,command=` output; None when none runs. `agent`: the program in the agent's terminal. Its background
/// commands stay below it, without that terminal; one that left it, or runs in a container, gives no reading. The
/// command is matched by its start, up to a quote (the shell that runs it may quote the rest differently).
pub(crate) fn cpu_in(ps: &str, agent: u32, cmd: &str) -> Option<f64> {
    let needle: String = cmd.trim().chars().take_while(|c| !matches!(c, '\'' | '"')).take(60).collect();
    let needle = needle.trim();
    if needle.is_empty() {
        return None;
    }
    let rows: Vec<(u32, u32, f64, &str)> = ps
        .lines()
        .filter_map(|l| {
            let mut w = l.split_whitespace();
            let (pid, ppid, cpu) = (w.next()?.parse().ok()?, w.next()?.parse().ok()?, w.next()?.parse().ok()?);
            let at = l.find(w.next()?)?;
            Some((pid, ppid, cpu, &l[at..]))
        })
        .collect();
    // a coding agent's own command line lists the commands it may run ("Bash(npm test:*)"): it isn't one of them
    let is_agent = |cmd: &str| {
        let bins = cmd.split_whitespace().take(2).filter_map(|w| w.rsplit('/').next());
        bins.into_iter().any(|b| launch::kind_of(b).is_some())
    };
    let below = |of: &BTreeSet<u32>| {
        let mut all = of.clone();
        loop {
            let more: Vec<u32> =
                rows.iter().filter(|r| all.contains(&r.1) && !all.contains(&r.0)).map(|r| r.0).collect();
            if more.is_empty() {
                return all;
            }
            all.extend(more);
        }
    };
    let mut own = below(&BTreeSet::from([agent]));
    own.remove(&agent); // a container's `docker run` lists what its agent may run
    let ours: BTreeSet<u32> =
        rows.iter().filter(|r| own.contains(&r.0) && r.3.contains(needle) && !is_agent(r.3)).map(|r| r.0).collect();
    if ours.is_empty() {
        return None;
    }
    let ours = below(&ours);
    Some(rows.iter().filter(|r| ours.contains(&r.0)).map(|r| r.2).sum())
}

/// The Mac's processes, as [`cpu_in`] reads them.
pub(crate) fn processes() -> Option<String> {
    let out = std::process::Command::new("ps").args(["-A", "-ww", "-o", "pid=,ppid=,%cpu=,command="]).output().ok()?;
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn cpu_of(agent: u32, cmd: &str) -> Option<f64> {
    cpu_in(&processes()?, agent, cmd)
}

pub(crate) fn hhmm(t: Timestamp) -> String {
    t.to_zoned_datetime(jiff::tz::TimeZone::system()).strftime("%H:%M").to_string()
}

/// What a silent background command is, in the panel's words: "test run", "build", or the program in code.
fn shell_what(cmd: &str) -> String {
    match crate::detect::heavy_runs(cmd, &[]).first().map(|h| h.0.as_str()) {
        Some("test") => "test run".into(),
        Some("build") => "build".into(),
        _ => format!("background `{}`", adapters::program(cmd)),
    }
}

/// The one-line reason for a stuck or waiting agent, from its log's detail (status::finish's words), and what it
/// shares with other agents stopped the same way (None: nothing to group by).
fn why_from_detail(detail: &str, command: Option<&str>) -> (String, Option<String>) {
    static SILENT: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"^silent (\d+ (?:min|h)), last (.+)$").expect("a fixed pattern"));
    static SAME: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"^same command x(\d+): (.+)$").expect("a fixed pattern"));
    static NO_REPLY: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"^no reply for (\d+ (?:min|h))").expect("a fixed pattern"));
    if let Some(c) = SILENT.captures(detail) {
        return (format!("No output for {} after `{}`.", &c[1], command.unwrap_or(&c[2])), None);
    }
    if let Some(c) = SAME.captures(detail) {
        let what = command.unwrap_or(&c[2]);
        return (
            format!("It ran `{what}` {} times in a row.", &c[1]),
            Some(format!("keep running `{what}` again and again")),
        );
    }
    if let Some(c) = NO_REPLY.captures(detail) {
        return (format!("No reply for {}: stuck, or the session closed.", &c[1]), None);
    }
    if detail.starts_with("message from ") {
        return (format!("A {detail}."), None);
    }
    if detail.is_empty() { (String::new(), None) } else { (format!("{}.", cap(detail)), None) }
}

/// Two refusals of the same command in the breaker's window: (command, who refused it).
fn refusal_pair(a: &Agent, now: Timestamp) -> Option<(&str, &str)> {
    let recent: Vec<(&str, &str)> = a
        .refused
        .iter()
        .filter(|x| (now - x.at).as_secs_f64() <= live::REFUSAL_WINDOW as f64)
        .map(|x| (x.label.as_str(), x.why.as_str()))
        .collect();
    recent.iter().find(|r| recent.iter().filter(|x| x == r).count() >= 2).copied()
}

/// Assieme's own rerun of `team/role` that this hang came after: within the last 3 h, and before the silence began
/// (one that came after the silence began is the rerun for this same hang, which the agent hasn't acted on yet).
fn earlier_rerun(rows: Vec<Value>, team: &str, role: &str, now: Timestamp, silent_since: Timestamp) -> Option<Value> {
    rows.into_iter().rev().find(|e| {
        e["by"] == "auto"
            && e["team"] == team
            && e["agent"] == role
            && e["rerun"].is_string()
            && status::parse_ts(&e["at"]).is_some_and(|t| (now - t).as_secs_f64() <= RERUN_AGAIN_S && silent_since > t)
    })
}

/// The card for a hung background command: "Tell it to stop and rerun", run by itself only when its CPU reads idle
/// (`idle`) and `earlier` (Assieme's own rerun a short while ago) is none. The button carries its Activity title and
/// what marks it a rerun.
fn rerun_fix(role: &str, program: &str, earlier: Option<&Value>, why: &str, idle: bool) -> Value {
    let mut b = button(role, "action", "Tell it to stop and rerun", Some(live::RERUN), "");
    b["action"] = json!("nudge");
    b["title"] = json!(format!("Told {role} to stop and rerun its hung `{program}`"));
    b["extra"] = json!({"rerun": program});
    let mut why = why.to_string();
    if let Some(e) = earlier {
        b["ask"] = json!(true); // run_automatic leaves it to the person
        let at = status::parse_ts(&e["at"]).map(hhmm).unwrap_or_default();
        why.push_str(&format!(" It hung again after Assieme told it to rerun at {at}."));
    } else if !idle {
        b["ask"] = json!(true); // no CPU reading: the command may have ended, so the person decides
    }
    let mut f = fix(role, vec![b, button(role, "reply", "Reply", None, "")], &format!("Its `{program}` is hung"), None);
    f["why"] = json!(why);
    f
}

/// "Not a problem": the owner closed this problem of `team/role`. Kept beside the action log.
fn dismissed_file() -> PathBuf {
    live::log_path().with_file_name("dismissed.json")
}

fn read_dismissed(file: &Path) -> Map<String, Value> {
    std::fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn is_dismissed(team: &str, role: &str, key: &str) -> bool {
    read_dismissed(&dismissed_file()).get(&format!("{team}/{role}")).is_some_and(|k| k == key)
}

/// A pane the owner closed with "Not a problem" loses its alert while the same problem lasts; a new one shows. A stuck
/// agent reads as working again; one that asked has ended its turn, so it reads as idle and its work can be reviewed.
fn apply_dismissed(p: &mut Value, team: &str, dismissed: &Map<String, Value>) {
    let key = format!("{team}/{}", p["role"].as_str().unwrap_or(""));
    if p["key"].is_null() || dismissed.get(&key) != Some(&p["key"]) {
        return;
    }
    if NEEDS_YOU.contains(&p["state"].as_str().unwrap_or("")) {
        let state = if p["state"] == STUCK { WORKING } else { IDLE };
        (p["state"], p["fix"], p["dismissed"], p["detail"]) = (json!(state), Value::Null, json!(true), json!(""));
    } else {
        p["fix"] = Value::Null; // a fix that asked first; the agent carries on
    }
}

/// `needs.dismiss`: close one Needs you problem and keep the owner's "Not a problem" for the stuck reader. `marks`:
/// the ladder's marks file. Only the owner's click calls this; Assieme never labels its own guesses.
/// `marks`: where the person's own "Not a problem" is kept as a label for the reader; None when an assistant
/// answered, which is not the person's judgment.
pub fn dismiss(team: &str, role: &str, key: &str, marks: Option<&Path>, file: Option<&Path>) -> Value {
    if team.is_empty() || role.is_empty() || key.is_empty() || key.len() > 256 {
        return json!({"ok": false, "detail": "This entry has changed. Take another look."});
    }
    let file = file.map_or_else(dismissed_file, Path::to_path_buf);
    let mut all = read_dismissed(&file);
    all.insert(format!("{team}/{role}"), json!(key));
    let saved = file.parent().is_none_or(|d| std::fs::create_dir_all(d).is_ok())
        && std::fs::write(&file, Value::Object(all).to_string()).is_ok();
    if !saved {
        return json!({"ok": false, "detail": "This could not be saved."});
    }
    let Some(marks) = marks else { return json!({"ok": true}) };
    let mark = json!({"key": format!("needs|{team}|{role}|{key}"), "kind": "needs_you", "useful": false});
    crate::menubar::log_mark(marks, &mark, status::now_utc())
}

/// Whether an asking agent wants permission rather than an answer. Only a question known to be ordinary is not:
/// Claude Code's question tool with a menu of its own, or a decision it reported or asked in its reply, with no
/// prompt on its screen. A menu Assieme can't place, a trust prompt, the hook review and the question about resuming
/// a large conversation are permission requests.
pub fn asks_permission(ask_kind: &str, reported: bool, blocked: bool, special: bool, menu: &[(u32, String)]) -> bool {
    if special {
        return true;
    }
    let permission_menu = !prompts::permission_labels(menu).is_empty() || prompts::is_codex_approval(menu);
    if ask_kind == "a question" {
        return menu.is_empty() || permission_menu;
    }
    !((reported || ask_kind == status::IN_REPLY) && !blocked && menu.is_empty())
}

#[allow(clippy::too_many_arguments)]
pub fn view(
    team_name: &str,
    rows: &[Value],
    agents: &[Agent],
    now: Timestamp,
    read: &dyn Fn(&str) -> String,
    answers: &Answers,
    show_commands: bool,
) -> Value {
    let mut rows = latest(current_run(rows));
    rows.sort_by_key(ms);
    let memory_full = settings::threshold("memory_full"); // Settings › Fixes; read once per view
    let quiet = settings::threshold("quiet_minutes") * 60.0;
    let matched = matching(&rows, agents);
    let addr: BTreeMap<String, String> = matched.iter().map(|(t, a)| (a.name.clone(), t.clone())).collect();
    let stalls = status::stalls(agents, now);
    let queue = status::owner_queue(agents, now);
    let roots: BTreeSet<String> = stalls
        .iter()
        .flat_map(|s| s["roots"].as_array().into_iter().flatten())
        .filter(|r| crate::util::is_set(&r["waiting"]))
        .filter_map(|r| r["agent"].as_str().map(String::from))
        .collect();
    let holds: BTreeMap<&str, Vec<&Value>> =
        queue.iter().filter_map(|q| Some((q["agent"].as_str()?, q["blocks"].as_array()?.iter().collect()))).collect();
    let dismissed = read_dismissed(&dismissed_file());
    let modes = settings::load(None)["fixes"].clone(); // a fix set to Off is neither run nor offered
    let (off, suggestions): (Vec<Value>, Vec<Value>) =
        live::suggest(agents, &stalls, &addr, &queue, &[], Some(now), &[])
            .into_iter()
            .filter(|s| ACTIONS.contains(&s["action"].as_str().unwrap_or("")))
            .partition(|s| modes[s["action"].as_str().unwrap_or("")] == "off");
    let (mut out, mut strip) = (vec![], vec![]);
    let team: BTreeSet<&str> = rows.iter().map(role_of).collect();
    for r in &rows {
        let role = role_of(r);
        let address = r["address"].as_str().unwrap_or("");
        let a = matched.get(address);
        let mut state = state_of(r, a, &roots, now);
        // between turns with a shell still running in the background: working, or stuck once it has long been silent
        let mut silent_shell = None;
        if let (Some((cmd, silent)), IDLE) = (a.and_then(|a| background(a, ms(r), now)), state) {
            state = if silent > quiet { STUCK } else { WORKING };
            silent_shell = (silent > quiet).then_some((cmd, silent));
        }
        // an error ended its turn: it stopped, and has not finished
        let own =
            (r["status"]["state"] == "error").then(|| r["status"]["msg"].as_str().unwrap_or("It reported an error."));
        let error = a.and_then(|a| a.error.as_deref()).or(own).filter(|_| state == IDLE);
        if error.is_some() {
            // Claude Code tries again by itself after some errors, within seconds
            let fresh = a.and_then(|a| a.ended.filter(|_| a.error.is_some()));
            let trying = fresh.is_some_and(|end| now.as_millisecond() - end.as_millisecond() < PROMPT_LAG_MS);
            state = if trying { WORKING } else { STUCK };
        }
        let kind = r["labels"][team::KIND].as_str().map(String::from).unwrap_or_else(|| {
            let argv0 = program(&r["argv"]); // a container runs `docker`
            launch::kind_of(&argv0).unwrap_or("claude").into()
        });
        // Codex's hook review: its hooks can't report until the person answers, so it would read as idle.
        // Claude Code's question about resuming, in an agent back in its conversation: its log can still say working.
        let unsaid = match kind.as_str() {
            "codex" => !matches!(state, EXITED | ASKING | WORKING),
            // a new one has no conversation yet: it can ask about the project's own servers before it reports at all
            "claude" => {
                (r["labels"][team::SESSION].is_string() || !r["status"]["state"].is_string())
                    && !matches!(state, EXITED | ASKING)
                    && r["status"]["state"] != "working"
            }
            _ => false,
        };
        let early = unsaid.then(|| read(address)); // read once per pane
        let asks = |s: &str| match kind.as_str() {
            "codex" => prompts::hook_review(s) || prompts::sign_in(s),
            _ => prompts::resume_question(s) || prompts::server_question(s) || prompts::sign_in(s),
        };
        if early.as_deref().is_some_and(asks) {
            state = ASKING;
        }
        // The agent's own word beats guessing from logs; a real prompt on screen beats both.
        let mut report = None;
        if state == EXITED {
            reports::clear(team_name, role);
        } else if state != ASKING {
            report = reports::current(team_name, role, r);
            let wrote = a.and_then(|a| a.person_at).map(|t| t.as_millisecond() as f64);
            if report.as_ref().is_some_and(|rep| wrote > rep["ms"].as_f64()) {
                reports::clear(team_name, role); // the person answered, in a turn that counts as a teammate's or in none
                report = None;
            }
        }
        if let Some(rep) = &report {
            state = if rep["state"] == "need_decision" { ASKING } else { STUCK };
        }
        let refusals: Vec<Value> = a.map_or(vec![], |a| {
            let window = (live::REFUSAL_WINDOW + fixes::CHECK_S) as f64;
            a.refused
                .iter()
                .filter(|x| (now - x.at).as_secs_f64() <= window)
                .map(|x| json!([stamp(x.at), x.label]))
                .collect()
        });
        let mut p = json!({
            "role": role, "agent": kind, "address": address, "state": state, "since_s": since(r, a, state, now),
            "detail": "", "live": state != EXITED, "fix": null, "command": null,
            "memory_full": a.is_some_and(|a| status::memory_limit(a).is_some_and(|l| a.context as f64 > l as f64 * memory_full)),
            "memory_pct": a.and_then(memory_pct), // brain-only: what a compact row says
            // for fixes::check_outcomes only: Brain::map strips it, as a label can hold command arguments
            "refused": refusals,
            "turn_at": a.and_then(|a| a.turn_start).map(stamp), // brain-only too
            // brain-only: a teammate's message started the turn, not the person
            "turn_from_agent": a.and_then(|a| a.turn_by.as_deref()).is_some_and(|b| b != crate::model::HUMAN),
            // brain-only: the teammate whose message started the turn that runs. Null once the log shows it ended: a
            // hook can say "working" on the next one before the log has it
            "turn_by": a.filter(|a| a.ended.is_none()).and_then(|a| a.turn_by.as_deref()).filter(|b| team.contains(b)),
            "session_id": a.map(status::session_id), // brain-only: which transcript the folder guess picked
            // it goes on working without progress: a fix that didn't help asks the person, and never pauses it
            "moving": state == STUCK && report.is_none() && a.is_some_and(|a| a.detail == status::NO_PROGRESS),
            // brain-only: since when its memory keeps filling up without progress, in seconds
            "filling_s": a.filter(|_| state == STUCK && report.is_none()).and_then(|a| a.filling)
                .map(|t| (now - t).as_secs()),
            "pending_call": a.is_some_and(|a| !a.pending.is_empty()), // brain-only: a pause waits for the tool boundary
            "busy": r["status"]["state"] == "working", // mid-turn by its own hook, whatever the logs suggest
        });
        let started = a.filter(|_| state != EXITED).map_or(vec![], |a| subagents(a, ms(r), now));
        if !started.is_empty() {
            p["subagents"] = json!(started);
        }
        let grok = format!("{}={}", launch::GROK_ALONE.0, launch::GROK_ALONE.1);
        if kind == "cursor" && !r["argv"].as_array().is_some_and(|a| a.contains(&json!(grok))) {
            p["uncounted"] = json!(true); // the Cursor CLI stores no token counts
        }
        if let Some(rep) = &report {
            p["since_s"] = json!(
                (now.as_millisecond() as f64 / 1000.0 - rep["ms"].as_f64().unwrap_or(0.0) / 1000.0).max(0.0) as i64
            );
        }
        let note = report.as_ref().and_then(|r| r["note"].as_str()).or(error.filter(|_| state == STUCK));
        if state == EXITED {
            let screen = read(address);
            p["detail"] = json!(screen.lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or(""));
        } else if state == ASKING {
            let screen = early.unwrap_or_else(|| read(address));
            // Claude Code's folder-trust prompt: its own keys (it may not number its choices), never "Allow once"
            let trust = current_trust_keys(&screen);
            // never answered from Assieme: the person reviews hooks and a project's servers in the agent's own terminal
            let servers = prompts::server_question(&screen);
            let signs_in = prompts::sign_in(&screen);
            let review = prompts::hook_review(&screen) || servers || signs_in;
            let mut menu = if report.is_some() || trust.is_some() || review { vec![] } else { prompts::menu(&screen) };
            let mut q = note.map(String::from);
            if trust.is_some() {
                q = Some(TRUST_QUESTION.into());
            } else if signs_in {
                p["signed_out"] = json!(true);
                q = Some(format!(
                    "{} isn’t signed in. Sign in in its terminal, and it goes on.",
                    launch::name_of(&kind)
                ));
            } else if servers {
                q = Some(format!(
                    "{} asks whether to use this project's MCP servers. Open its terminal to choose.",
                    launch::name_of(&kind)
                ));
            } else if review {
                q = Some(format!(
                    "{} has new hooks to review before they run. Open its terminal to choose.",
                    launch::name_of(&kind)
                ));
            }
            let about = if menu.is_empty() { String::new() } else { prompts::menu_context(&screen) };
            let ask_kind = a.map(|a| a.ask_kind.as_str()).unwrap_or("");
            // its choices can start with Yes and No too: only its own log and its own menu together tell it from a
            // permission request
            let asking = ask_kind == "a question" && trust.is_none() && !review;
            let own = a.filter(|_| asking).and_then(|a| prompts::own_choices(&menu, &a.choices));
            menu.truncate(own.unwrap_or(menu.len()));
            let question = asking && (own.is_some() || prompts::question_menu(&screen));
            let ours = if question { BTreeMap::new() } else { prompts::permission_labels(&menu) };
            // all of a permission request when it is whole on the screen, not the last lines above its menu
            let about = match prompts::request(&screen).filter(|_| !ours.is_empty()) {
                Some(all) => all.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n"),
                None => about,
            };
            // what a permission menu approves (the tool line or command above the question): the card shows it, as
            // the person can't judge "Do you want to proceed?" alone
            if let Some((above, _)) = about.rsplit_once('\n').filter(|_| !ours.is_empty()) {
                p["command"] = json!(without_tips(above));
            }
            let mut buttons: Vec<Value> = menu
                .iter()
                .map(|(n, label)| {
                    let send = n.to_string();
                    match ours.get(n).copied() {
                        // 21 Dec: the permission card's "Don't allow" answers No, and is logged as an answer
                        Some("Block") => button(role, "deny", "Don't allow", Some(&send), &about),
                        Some(ours) => button(role, "menu", ours, Some(&send), &about),
                        None => {
                            let (label, recommended) = recommended(label);
                            let mut b = button(role, "menu", label, Some(&send), &about);
                            if recommended {
                                b["recommended"] = json!(true);
                            }
                            b
                        }
                    }
                })
                .collect();
            if let Some(keys) = &trust {
                buttons = vec![button(role, "menu", "Trust this folder", Some(&keys.join(" ")), "")];
            } else if review {
                // no buttons: its answers stay in its terminal
            } else if menu.is_empty() {
                // the log has all of it; the screen may not: the card with the question makes the terminal shorter
                let logged = a.filter(|a| a.ask_kind == status::IN_REPLY).and_then(|a| a.asked.as_deref());
                let logged = logged.map(prompts::short);
                q = q.or(logged).or_else(|| prompts::question(&screen));
                // a suggested answer is typed, and a terminal with a menu up takes no text: its own choices only
                let typed = q.as_deref().filter(|_| r["status"]["state"] != "blocked");
                let got = typed.and_then(|q| answers.get(&format!("{team_name}/{role}/{}", id(&[q])), q));
                buttons = got
                    .iter()
                    .flat_map(|g| g.as_array().into_iter().flatten().filter_map(Value::as_str))
                    .map(|x| button(role, "answer", x, Some(x), ""))
                    .collect();
            }
            // no number keys on these: a stray digit must never allow one
            let permission = !ours.is_empty() || trust.is_some() || prompts::is_codex_approval(&menu);
            if !review {
                buttons.push(button(role, "reply", "Reply", None, "")); // after the answers: allow, don't allow
            }
            let blocks = a.and_then(|a| holds.get(a.name.as_str())).map_or(0, Vec::len);
            p["detail"] = json!(if blocks > 0 {
                format!("Holding up {blocks} agent{}", if blocks == 1 { "" } else { "s" })
            } else {
                "Waiting for you".into()
            });
            let asks = prompts::menu_question(&about);
            let text = [q.as_deref().unwrap_or(""), &asks, ask_kind, "Waiting for you"]
                .into_iter()
                .find(|t| !t.is_empty())
                .unwrap_or("");
            p["fix"] = fix(role, buttons, text, q.as_deref().filter(|_| menu.is_empty()));
            p["fix"]["ask"] = json!(if permission { "permission" } else { "question" });
            let asked = a
                .and_then(|a| a.ask_since)
                .map(|t| (now - t).as_secs_f64())
                .filter(|&s| s >= 60.0) // not "0 min ago"
                .map(status::ago);
            let mut why = if note.is_some() {
                "It reported that it needs your decision.".to_string()
            } else if trust.is_some() {
                format!("{} asks before it works in a folder it hasn't seen.", launch::name_of(&kind))
            } else if servers {
                "A project's MCP servers can run programs on this Mac. It starts once you choose.".into()
            } else if review {
                "Hooks run only after you review them in its terminal.".into()
            } else if let Some(cmd) =
                p["command"].as_str().and_then(|c| c.lines().map(str::trim).rfind(|l| !l.is_empty() && !about_mode(l)))
            {
                format!("It needs your permission to run `{cmd}`.")
            } else if !menu.is_empty() {
                "It offers a choice and waits for your pick.".into()
            } else {
                match (ask_kind, asked) {
                    ("a plan to approve", Some(t)) => format!("It wrote a plan {t} ago and waits for your approval."),
                    ("an approval", Some(t)) => format!("It asked for your approval {t} ago."),
                    (_, Some(t)) => format!("It asked a question {t} ago and waits for your answer."),
                    _ => "It asked a question and waits for your answer.".into(),
                }
            };
            if blocks > 0 {
                // a count: the queue names agents by their log, a folder path
                why.push_str(&format!(" It holds up {blocks} agent{}.", if blocks == 1 { "" } else { "s" }));
            }
            p["why"] = json!(why);
            let special = trust.is_some() || review || prompts::resume_question(&screen);
            let blocked = r["status"]["state"] == "blocked";
            // the question and when it was asked: the same one asked again is a new problem
            let logged = a.and_then(|a| a.ask_since).map(|t| t.as_millisecond());
            let when = report.as_ref().map(|r| &r["ms"]).or(blocked.then_some(&r["status_ms"])).and_then(Value::as_f64);
            // without its suggested answers: they arrive later, and the question stays the same
            let buttons = p["fix"]["buttons"].as_array().into_iter().flatten();
            let own = buttons.filter(|b| b["kind"] != "answer").cloned().collect();
            let asks = fix(role, own, p["fix"]["text"].as_str().unwrap_or(""), None)["id"].take();
            p["key"] = match when.map(|ms| ms as i64).or(logged) {
                Some(ms) => json!(format!("{}|{ms}", asks.as_str().unwrap_or(""))),
                None => asks,
            };
            p["asks_permission"] = json!(
                !question && asks_permission(ask_kind, report.is_some(), blocked, special, &prompts::menu(&screen))
            );
            strip.push(json!({"role": role, "state": state, "text": format!("{role} is asking: {text}")}));
        } else {
            let s = a.and_then(|a| suggestions.iter().find(|s| s["agent"] == a.name.as_str()));
            let said = match (s, a) {
                (Some(s), Some(a)) => s["text"].as_str().unwrap_or("").replace(&a.name, role), // the log's name for it is a long folder path
                _ => String::new(),
            };
            let mut left: Vec<Value> = (a.into_iter().filter(|_| state != EXITED))
                .flat_map(|a| off.iter().filter(move |s| s["agent"] == a.name.as_str()).map(move |s| (a, s)))
                .map(|(a, s)| json!({"action": s["action"], "text": s["text"].as_str().unwrap_or("").replace(&a.name, role)}))
                .collect();
            let mut hung = None;
            let shell =
                silent_shell.map(|(cmd, s)| format!("Its {} has been silent for {}", shell_what(cmd), status::ago(s)));
            let detail = shell.as_deref().unwrap_or_else(|| a.map_or("", |a| a.detail.as_str()));
            let last = silent_shell.map(|b| b.0).or_else(|| a.and_then(|a| a.cmds.last().map(String::as_str)));
            if let (Some(last), STUCK) = (last, state) {
                p["command"] = json!(if show_commands { last.to_string() } else { adapters::program(last) });
            }
            // the problem's identity for "Not a problem": its state and the turn (or silence) it began in
            let began = a.and_then(|a| a.turn_start.or(a.last)).map_or(ms(r).to_string(), stamp);
            p["key"] = json!(format!("{state}|{began}"));
            let shown = |c: &str| if show_commands { c.to_string() } else { adapters::program(c) };
            let (mut why, mut cause) = match (silent_shell, note) {
                (_, Some(_)) if report.is_none() => ("An error ended its turn.".to_string(), None),
                (_, Some(_)) => ("It reported that it is blocked.".to_string(), None),
                (Some((cmd, silent)), _) => {
                    let since = hhmm(now - jiff::SignedDuration::from_secs_f64(silent));
                    let cpu = r["pid"].as_u64().and_then(|pid| cpu_of(pid as u32, cmd));
                    let idle = cpu.is_some_and(|c| c < 1.0);
                    let why = format!(
                        "`{}` runs in the background with no output{} since {since}.",
                        shown(cmd),
                        if idle { " and no CPU" } else { "" }
                    );
                    if silent >= HUNG_S && cpu.is_none_or(|c| c < 1.0) {
                        hung = Some((cmd, why.clone(), silent, idle));
                    }
                    (
                        why,
                        Some(format!("are silent: `{}` runs in the background with no output", adapters::program(cmd))),
                    )
                }
                _ => why_from_detail(a.map_or("", |a| a.detail.as_str()), p["command"].as_str()),
            };
            if let Some((cmd, why_)) = a.and_then(|a| refusal_pair(a, now)) {
                cause = Some(format!("can't run `{cmd}`: {why_} refused it"));
                if why.is_empty() {
                    why = format!("`{cmd}` was refused twice by {why_}.");
                }
            }
            p["why"] = json!(why);
            p["cause"] = json!(cause);
            if let Some(note) = note {
                p["detail"] = json!(note);
                strip.push(json!({"role": role, "state": state, "text": format!("{role} is stuck: {note}")}));
                if s.is_none() {
                    p["fix"] = fix(role, vec![button(role, "reply", "Reply", None, "")], note, None);
                }
            } else if state == STUCK || state == WAITING {
                p["detail"] = json!(cap_but(role, if detail.is_empty() { &said } else { detail }));
                let verb = if state == STUCK { "seems stuck" } else { "has work waiting" };
                let more = if detail.is_empty() { String::new() } else { format!(": {detail}") };
                strip.push(json!({"role": role, "state": state, "text": format!("{role} {verb}{more}")}));
            }
            if let Some(s) = s {
                let action = s["action"].as_str().unwrap_or("");
                let filling = action == "nudge" && !p["filling_s"].is_null();
                let label = s["label"].as_str().filter(|l| !l.is_empty()).unwrap_or(match action {
                    "nudge" if filling => "Ask it to read less at a time",
                    "nudge" if state == STUCK => "Ask it to try another way",
                    "nudge" => "Nudge",
                    "compact" => "Compact",
                    _ => "Tell it to stop retrying",
                });
                if p["detail"] == "" {
                    p["detail"] = json!(cap_but(role, &said));
                }
                let mut b = button(role, "action", label, s["message"].as_str(), "");
                b["action"] = json!(action);
                if filling {
                    b["title"] = json!(format!("Asked {role} to read less at a time"));
                }
                if s["since"].is_string() {
                    b["since"] = s["since"].clone(); // when what it is about began, for `run_automatic`
                }
                p["fix"] = fix(role, vec![b], &said, None);
            } else if shell.is_some() && state == STUCK && note.is_none() {
                // until the rerun below takes over, its card says why and takes a reply
                p["fix"] = fix(role, vec![button(role, "reply", "Reply", None, "")], detail, None);
            }
            if let (Some((cmd, why, silent, idle)), STUCK) = (hung, state) {
                // §20: one automatic "stop and rerun"; a second hang soon after goes to the person
                let program = adapters::program(cmd);
                let since = now - jiff::SignedDuration::from_secs_f64(silent);
                let earlier = earlier_rerun(live::recent_actions(None, 500), team_name, role, now, since);
                p["fix"] = rerun_fix(role, &program, earlier.as_ref(), &why, idle);
                p["why"] = p["fix"]["why"].take();
                if modes["nudge"] == "off" {
                    p["fix"]["buttons"].as_array_mut().into_iter().for_each(|b| b.retain(|b| b["kind"] == "reply"));
                    left.push(json!({"action": "nudge", "text": p["fix"]["text"]}));
                }
            }
            if !left.is_empty() {
                p["off"] = json!(left); // brain-only: the tick lists it in Activity
            }
            if note.is_none() && p["fix"].is_object() {
                p["fix"]["ask"] = json!("assieme"); // Assieme's own card: no numbered keys
            }
        }
        apply_dismissed(&mut p, team_name, &dismissed);
        out.push(p);
    }
    strip.sort_by_key(|x| NEEDS_YOU.iter().position(|u| x["state"] == *u));
    json!({"team": team_name, "panes": out, "strip": strip})
}

/// How full an agent's memory is, in percent; None when its limit isn't known.
pub(crate) fn memory_pct(a: &Agent) -> Option<i64> {
    let limit = status::memory_limit(a).filter(|_| a.context != 0)?;
    Some((100.0 * a.context as f64 / limit as f64).round().min(100.0) as i64)
}

/// Carry out one button, only if it is still on the pane right now (the person may have answered in the terminal
/// meanwhile). Menus press the digit; answers and actions are sent as a message. Every press is logged.
#[allow(clippy::too_many_arguments)]
pub fn act(
    team_name: &str,
    role: &str,
    fix: &str,
    button: &str,
    view_now: &dyn Fn() -> Value,
    rt: &Runtime,
    log: Option<&Path>,
    now: Option<Timestamp>,
    by: &str,
) -> Value {
    let view = view_now();
    let p = view["panes"].as_array().and_then(|ps| ps.iter().find(|x| x["role"] == role));
    let f = p.map(|p| &p["fix"]).filter(|f| f["id"] == fix);
    let Some((p, f, b)) =
        p.zip(f).and_then(|(p, f)| Some((p, f, f["buttons"].as_array()?.iter().find(|x| x["id"] == button)?)))
    else {
        return json!({"ok": false, "detail": CHANGED});
    };
    let (kind, send, address) =
        (b["kind"].as_str().unwrap_or(""), b["send"].as_str().unwrap_or(""), p["address"].as_str().unwrap_or(""));
    match kind {
        "reply" => return json!({"ok": true, "detail": ""}), // the app opens the pane for typing
        "keep" => return budget::keep(team_name, send),
        // carry on after a pause at a daily limit; it logs its own row
        "budget" => return budget::resume(team_name, send, b["add"].as_i64().unwrap_or(0), rt, now, by, log),
        _ => {}
    }
    let mut held = None;
    let result = if kind == "menu" || kind == "deny" {
        // a digit, or a few keys for a prompt that isn't numbered (the trust prompt: "down enter")
        let mut keys: Vec<&str> = send.split_whitespace().collect();
        // with the pointer in Claude Code's own "Type something else", a digit is typed there: move up to a choice first
        let numbers = f["buttons"].as_array().into_iter().flatten().filter_map(|b| b["send"].as_str()?.parse().ok());
        if let Some(last) = numbers.max().filter(|_| f["ask"] == "question")
            && let Some(at) = rt.read(address, 0).ok().and_then(|s| prompts::pointed(&s))
        {
            keys.splice(0..0, (last..at).map(|_| "up"));
        }
        rt.keys(address, &keys).map(|_| format!("pressed {send}"))
    } else if kind == "answer" {
        rt.send(address, send, 30.0).map(|_| "sent".into()) // never held: the question may be gone by then
    } else {
        let from = crate::quiet::Sender { name: "you", caller: None };
        crate::quiet::send_or_hold(rt, address, send, &from).map(|went| match went {
            crate::quiet::Went::Held(id) => {
                held = Some(id);
                crate::quiet::HELD_APP.into()
            }
            crate::quiet::Went::Now(_) => "sent".into(),
        })
    };
    // a failed press is a message on the pane, never a dead brain call
    let (ok, detail) = match result {
        Ok(d) => (true, d),
        Err(e) => (false, e.message.chars().take(120).collect()),
    };
    // nudge, compact or tell; menu (a deny is an answer too); answer
    let action = b["action"].as_str().unwrap_or(if kind == "deny" { "menu" } else { kind });
    // the fix's own Activity line ("Told builder-2 to stop and rerun …"), as when it runs by itself
    let mut extra = b["extra"].as_object().cloned().unwrap_or_default();
    if let Some(t) = b["title"].as_str() {
        extra.insert("title".into(), json!(t));
    }
    // a permission choice can hold the command, so only an answer to a question is quoted
    let quoted = b["action"].is_null() && f["ask"] == "question";
    if quoted {
        extra.extend(crate::activity::answered(role, b["label"].as_str().unwrap_or("")));
    }
    // an assistant's answer is never kept as the person's decision
    let saved = if let (true, "answer", Some(q), false) = (ok, kind, f["question"].as_str(), by == "assistant") {
        let options: Vec<String> = f["buttons"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|x| x["kind"] == "answer")
            .filter_map(|x| x["label"].as_str().map(String::from))
            .collect();
        brief::add(team_name, role, q, b["label"].as_str().unwrap_or(""), &options, "you", now).is_ok()
    } else {
        false
    };
    if let Some(id) = &held {
        extra.insert("held".into(), json!(id)); // Undo takes it back until the agent reads it
    }
    live::record(live::Record {
        action,
        agent: role,
        reason: match (b["action"].is_null(), by) {
            (true, "assistant") => ANSWERED_BY_ASSISTANT,
            (true, _) if saved => SAVED,
            (true, _) if quoted => "",
            (true, _) => ANSWERED,
            (false, _) => f["text"].as_str().unwrap_or(""),
        },
        failed: !ok,
        detail: &detail,
        team: Some(team_name),
        by,
        address: Some(address),
        log,
        now,
        extra,
    });
    let mut out = json!({"ok": ok, "detail": detail});
    if held.is_some() {
        out["waiting"] = json!(true);
    }
    out
}

/// An answer from the panel waits this long before it reaches the agent, so Undo can take it back (an undo-send).
pub const HOLD: std::time::Duration = std::time::Duration::from_secs(5);
/// The answers still waiting, by id, as kept in `answers_held.json` so a brain restart can say which were lost.
static HELD: Mutex<()> = Mutex::new(());
static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn held_file() -> PathBuf {
    if cfg!(test) {
        return std::env::temp_dir().join(format!("answers-held-{}.json", std::process::id())); // never the person's
    }
    crate::quiet::path(&["answers_held.json"])
}

/// Change the waiting answers under the lock; what `f` returns.
fn with_held<T>(f: impl FnOnce(&mut Map<String, Value>) -> T) -> T {
    let _one = lock(&HELD);
    let mut all = match crate::quiet::read_json(&held_file(), json!({})) {
        Value::Object(o) => o,
        _ => Map::new(),
    };
    let before = all.clone();
    let out = f(&mut all);
    if all != before {
        let _ = crate::quiet::write_json(&held_file(), &Value::Object(all));
    }
    out
}

/// Hold an answer (`what`: its team, role and words). `send` runs after `wait` unless `unhold` takes it back first.
pub fn hold(what: Value, send: impl FnOnce() + Send + 'static, wait: std::time::Duration) -> String {
    let id = format!("held-{}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
    with_held(|all| all.insert(id.clone(), what));
    let key = id.clone();
    std::thread::spawn(move || {
        std::thread::sleep(wait);
        fire(&key, send);
    });
    id
}

/// The window has passed: send it, unless it was taken back.
fn fire(id: &str, send: impl FnOnce()) {
    if with_held(|all| all.remove(id).is_some()) {
        send(); // outside the lock: a send can take seconds
    }
}

/// Take a held answer back. False once its window has passed.
pub fn unhold(id: &str) -> bool {
    with_held(|all| all.remove(id).is_some())
}

/// At the brain's start: answers held when it stopped never reached their agents. Each becomes a failed row.
pub fn lost_answers() {
    let lost = with_held(std::mem::take);
    for (_, a) in lost {
        let role = a["role"].as_str().unwrap_or("");
        live::record(live::Record {
            action: "answer",
            agent: role,
            failed: true,
            detail: "Assieme restarted before your answer was sent. Answer again.", // failed rows show the detail
            team: a["team"].as_str(),
            ..Default::default()
        });
    }
}

#[cfg(test)]
mod hold_tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    #[test]
    fn a_held_answer_goes_unless_taken_back_in_time() {
        let hour = Duration::from_secs(3600); // the timer never fires in this test: `fire` stands in for it
        let sent = Arc::new(AtomicBool::new(false));
        let s = sent.clone();
        let id = hold(json!({}), move || s.store(true, Ordering::SeqCst), hour);
        assert!(unhold(&id));
        let s = sent.clone();
        fire(&id, move || s.store(true, Ordering::SeqCst));
        assert!(!sent.load(Ordering::SeqCst), "taken back: never sent");

        let id = hold(json!({}), || {}, hour);
        let s = sent.clone();
        fire(&id, move || s.store(true, Ordering::SeqCst));
        assert!(sent.load(Ordering::SeqCst));
        assert!(!unhold(&id), "too late: it has gone");
    }
}

#[cfg(test)]
mod run_tests {
    use super::*;

    fn row(role: &str, live: bool, run: i64, created: i64) -> Value {
        json!({"address": format!("{role}-{created}"), "labels": {team::ROLE: role, team::RUN: run.to_string()},
            "state": if live { "live" } else { "finished" }, "created_ms": created})
    }

    #[test]
    fn an_agent_stopped_before_the_others_restarted_stays_in_the_run() {
        let rows = [
            row("old", false, 1_000, 1_000), // an earlier run
            row("lead", false, 10_000, 10_000),
            row("builder", false, 10_000, 10_001), // stopped in this run
            row("lead", true, 10_000, 30_000),     // the lead restarted after the builder stopped
        ];
        let got: Vec<String> = latest(current_run(&rows))
            .iter()
            .map(|r| format!("{}:{}", role_of(r), r["state"].as_str().unwrap_or("")))
            .collect();
        assert_eq!(got, ["lead:live", "builder:finished"]);
    }

    #[test]
    fn a_stopped_team_shows_its_last_run_whole() {
        let rows = [
            row("lead", false, 1_000, 1_000),
            row("lead", false, 10_000, 10_000),
            row("builder", false, 10_000, 40_000),
        ];
        let got: Vec<i64> = current_run(&rows).iter().map(ms).collect();
        assert_eq!(got, [10_000, 40_000]);
    }
}

#[cfg(test)]
mod trust_tests {
    use super::*;
    use crate::testkit::{ENV, Temp};

    #[test]
    fn the_trust_prompt_gets_a_trust_key_not_allow_once() {
        let row = json!({"address": "t1", "state": "live", "created_ms": 1, "status": {"state": "blocked", "kind": "permission"},
            "labels": {team::TEAM: "shop", team::ROLE: "builder"}, "argv": ["claude"]});
        let numbered = "Do you trust the files in this folder?\n ❯ 1. Yes, I trust this folder\n 2. No, exit";
        let plain = "Accessing workspace:\n /tmp/x\n ❯ No, exit\n   Yes, I trust this folder\n Enter to confirm";
        for (screen, keys) in [(numbered, "down enter"), (plain, "down enter")] {
            let v = view(
                "shop",
                std::slice::from_ref(&row),
                &[],
                status::now_utc(),
                &|_: &str| screen.to_string(),
                &Answers::new(),
                false,
            );
            let fix = &v["panes"][0]["fix"];
            assert_eq!(fix["text"], TRUST_QUESTION, "{v}");
            let labels: Vec<&str> =
                fix["buttons"].as_array().unwrap().iter().filter_map(|b| b["label"].as_str()).collect();
            assert_eq!(labels, ["Trust this folder", "Reply"]);
            assert_eq!(fix["buttons"][0]["send"], keys);
            assert_eq!(fix["ask"], "permission", "no number keys");
        }
    }

    #[test]
    fn old_trust_text_above_a_live_permission_menu_gets_no_trust_button() {
        let row = json!({"address": "t1", "state": "live", "created_ms": 1, "status": {"state": "blocked", "kind": "permission"},
            "labels": {team::TEAM: "shop", team::ROLE: "builder"}, "argv": ["claude"]});
        let screen = "Do you trust the files in this folder?\n ❯ 1. Yes, I trust this folder\n 2. No, exit\n\n\
            ● Bash(rm -rf build)\n\n Do you want to proceed?\n ❯ 1. Yes\n   2. No";
        let v = view("shop", &[row], &[], status::now_utc(), &|_: &str| screen.to_string(), &Answers::new(), false);
        let labels: Vec<&str> =
            v["panes"][0]["fix"]["buttons"].as_array().unwrap().iter().filter_map(|b| b["label"].as_str()).collect();
        assert!(!labels.contains(&"Trust this folder"), "{v}");
        assert_eq!(v["panes"][0]["fix"]["buttons"][0]["send"], "1", "{v}");
    }

    #[test]
    fn a_permission_card_shows_what_it_approves() {
        let row = json!({"address": "t1", "state": "live", "created_ms": 1, "status": {"state": "blocked", "kind": "permission"},
            "labels": {team::TEAM: "shop", team::ROLE: "builder"}, "argv": ["claude"]});
        let screen = " Bash command\n\n   python3 -c \"print(add(2, 3))\"\n   Check add\n\n Do you want to proceed?\n \
            ❯ 1. Yes\n   2. Yes, and don't ask again for python3 commands in /work\n   3. No";
        let v = view(
            "shop",
            std::slice::from_ref(&row),
            &[],
            status::now_utc(),
            &|_: &str| screen.to_string(),
            &Answers::new(),
            false,
        );
        let p = &v["panes"][0];
        assert_eq!(p["fix"]["text"], "Do you want to proceed?", "{v}");
        assert_eq!(p["command"], "Bash command\npython3 -c \"print(add(2, 3))\"\nCheck add", "{v}");
        assert_eq!(
            without_tips(
                "Bash command\nTip: auto mode handles these prompts for you — choose \"switch to auto\nmode\" below\nRun the tests\npython3 -m pytest"
            ),
            "Bash command\nRun the tests\npython3 -m pytest"
        );
        // the lines saying which rule made it ask are not the command
        let screen = "⏺ Printing the date\n  ⎿ $ date -u\n────────\n Bash command\n Print the date\n╌╌╌╌\n date -u\n╌╌╌╌\n Rule Bash(date:*) from project local settings overrides \
            auto mode.\n /permissions to let auto mode decide\n\n Do you want to proceed?\n ❯ 1. Yes\n   2. No\n";
        let v = view("shop", &[row], &[], status::now_utc(), &|_: &str| screen.to_string(), &Answers::new(), false);
        assert_eq!(v["panes"][0]["why"], "It needs your permission to run `date -u`.", "{v}");
        let command = v["panes"][0]["command"].as_str().unwrap();
        assert!(command.starts_with("Bash command\nPrint the date\ndate -u\n"), "not the lines before it: {command}");
    }

    /// 23 Dec: a permission card's No is "Don't allow", beside "Allow once"; an agent's own question keeps its
    /// words, and the choice it marked "(Recommended)" says so.
    #[test]
    fn a_permission_card_has_dont_allow_and_a_question_its_recommended_choice() {
        let row = json!({"address": "t1", "state": "live", "created_ms": 1, "status": {"state": "blocked"},
            "labels": {team::TEAM: "shop", team::ROLE: "builder-1", team::KIND: "claude"}, "argv": ["claude"]});
        let ask = |screen: &'static str| {
            let v = view(
                "shop",
                std::slice::from_ref(&row),
                &[],
                status::now_utc(),
                &|_: &str| screen.to_string(),
                &Answers::new(),
                false,
            );
            v["panes"][0]["fix"].clone()
        };
        let fix = ask(
            "● Bash(rm -rf build)\n\n Do you want to proceed?\n ❯ 1. Yes\n   2. Yes, and don't ask again for rm commands in /work\n   3. No, and tell Claude what to do differently (esc)\n",
        );
        let keys: Vec<(&str, &str)> = fix["buttons"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| (b["label"].as_str().unwrap(), b["kind"].as_str().unwrap()))
            .collect();
        assert_eq!(
            keys,
            [
                ("Allow once", "menu"),
                ("Always allow for this agent", "menu"),
                ("Don't allow", "deny"),
                ("Reply", "reply")
            ]
        );
        assert_eq!((&fix["ask"], &fix["buttons"][2]["send"]), (&json!("permission"), &json!("3")));

        let fix = ask("⏺ Where should the flag go?\n ❯ 1. Behind a flag (Recommended)\n   2. To main\n");
        let keys: Vec<(&str, bool)> = fix["buttons"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| (b["label"].as_str().unwrap(), b["recommended"] == true))
            .collect();
        assert_eq!(keys, [("Behind a flag", true), ("To main", false), ("Reply", false)], "{fix}");
        assert_eq!(fix["ask"], "question");
    }

    /// Claude Code's question tool adds choices of its own ("Type something else") and its log says it asks. Without
    /// both, a menu of Yes and No is a permission request.
    #[test]
    fn a_question_with_yes_and_no_is_no_permission_request() {
        let cwd = std::env::temp_dir().to_string_lossy().into_owned();
        let row = json!({"address": "t1", "state": "live", "created_ms": 1, "status": {"state": "blocked"}, "cwd": cwd,
            "labels": {team::TEAM: "shop", team::ROLE: "builder", team::KIND: "claude"}, "argv": ["claude"]});
        let pane = |menu: &str, ask_kind: &str| {
            let agent = Agent {
                state: status::WAITING_ON_YOU.into(),
                ask_kind: ask_kind.into(),
                cwd: Some(cwd.clone()),
                last: Some(status::now_utc()),
                ..Agent::new("b", "claude-code", Path::new("/x.jsonl"))
            };
            let screen = format!("{}\n  Ask · Subtract\n\n  Add subtract too?\n{menu}", "─".repeat(72));
            let rows = std::slice::from_ref(&row);
            let v = view("shop", rows, &[agent], status::now_utc(), &|_: &str| screen.clone(), &Answers::new(), false);
            let p = v["panes"][0].clone();
            let labels = p["fix"]["buttons"].as_array().unwrap().iter();
            let labels: Vec<String> = labels.map(|b| b["label"].as_str().unwrap().into()).collect();
            (labels, p["fix"]["ask"].clone(), p["asks_permission"].clone(), p["command"].clone())
        };
        let own = "  ❯ 1. Yes, add it\n    2. No, leave it out\n    3. Type something else\n";
        let without = "  ❯ 1. Yes, add it\n    2. No, leave it out\n";
        let asked = ["Yes, add it", "No, leave it out", "Reply"].map(String::from).to_vec();
        assert_eq!(pane(own, "a question"), (asked, json!("question"), json!(false), Value::Null));
        for (menu, kind) in [(without, "a question"), (own, ""), (own, "a plan to approve")] {
            let (labels, ask, permission, _) = pane(menu, kind);
            assert_eq!(labels, ["Allow once", "Don't allow", "Reply"], "{kind:?} {menu}");
            assert_eq!((ask, permission), (json!("permission"), json!(true)), "{kind:?} {menu}");
        }
    }

    #[test]
    fn a_codex_tool_approval_is_a_permission_request() {
        let row = json!({"address": "t1", "state": "live", "created_ms": 1, "status": {"state": "blocked"},
            "labels": {team::TEAM: "shop", team::ROLE: "builder-1", team::KIND: "codex"}, "argv": ["codex"]});
        let screen = "  Allow the shop MCP server to run tool \"send\"?\n\n› 1. Allow\n  2. Allow for this session\n  \
            3. Always allow\n  4. Cancel\n";
        let v = view("shop", &[row], &[], status::now_utc(), &|_: &str| screen.to_string(), &Answers::new(), false);
        let fix = &v["panes"][0]["fix"];
        assert_eq!((&fix["buttons"][0]["label"], &fix["ask"]), (&json!("Allow"), &json!("permission")), "{v}");
    }

    /// The terminal takes no text while its menu is up: a suggested answer, typed, would be refused.
    #[test]
    fn a_menu_that_cannot_be_read_offers_no_suggested_answers() {
        let asked = |state: &str| {
            let row = json!({"address": "t1", "state": "live", "created_ms": 1, "status": {"state": state},
                "labels": {team::TEAM: "shop", team::ROLE: "builder", team::KIND: "claude"}, "argv": ["claude"]});
            let agent = Agent {
                state: status::WAITING_ON_YOU.into(),
                ask_kind: status::IN_REPLY.into(),
                asked: Some("Red or blue?".into()),
                started_in: Some("/w".into()),
                last: Some(status::now_utc()),
                ..Default::default()
            };
            let mut row = row;
            row["cwd"] = json!("/w");
            let answers = Answers::new();
            answers.put(&format!("shop/builder/{}", id(&["Red or blue?"])), json!(["Blue", "Red"]));
            let screen = "⏺ Red or blue?\n ❯ 1. Red\n +2 more options\n esc to cancel";
            let v = view("shop", &[row], &[agent], status::now_utc(), &|_: &str| screen.into(), &answers, false);
            let labels = v["panes"][0]["fix"]["buttons"].as_array().unwrap().iter();
            labels.map(|b| b["label"].as_str().unwrap().to_string()).collect::<Vec<_>>()
        };
        assert_eq!(asked("idle"), ["Blue", "Red", "Reply"]);
        assert_eq!(asked("blocked"), ["Reply"]);
    }

    /// "Not a problem" closes the question itself: a suggested answer that arrives later does not bring it back.
    #[test]
    fn a_suggested_answer_leaves_the_question_the_same_problem() {
        let now = status::now_utc();
        let row = json!({"address": "t1", "state": "live", "created_ms": 1, "status": {"state": "idle"}, "cwd": "/w",
            "labels": {team::TEAM: "shop", team::ROLE: "builder", team::KIND: "claude"}, "argv": ["claude"]});
        let answers = Answers::new();
        let key = |question: &str| {
            let agent = Agent {
                state: status::WAITING_ON_YOU.into(),
                ask_kind: status::IN_REPLY.into(),
                asked: Some(question.into()),
                ask_since: Some(now),
                started_in: Some("/w".into()),
                last: Some(now),
                ..Default::default()
            };
            let v = view("shop", std::slice::from_ref(&row), &[agent], now, &|_: &str| String::new(), &answers, false);
            (v["panes"][0]["key"].clone(), v["panes"][0]["fix"]["buttons"].as_array().unwrap().len())
        };
        let before = key("Red or blue?");
        answers.put(&format!("shop/builder/{}", id(&["Red or blue?"])), json!(["Blue", "Red"]));
        let after = key("Red or blue?");
        assert_eq!((before.1, after.1), (1, 3), "the answers arrived");
        assert_eq!(before.0, after.0);
        assert_ne!(key("Green or yellow?").0, after.0, "another question");
    }

    /// Claude Code 2.1.354 draws a question behind a side bar, wrapped, with more text after it (screen recorded 21 Dec).
    #[test]
    fn a_question_behind_a_side_bar_is_read_whole() {
        let row = json!({"address": "t1", "state": "live", "created_ms": 1, "status": {"state": "blocked"},
            "labels": {team::TEAM: "shop", team::ROLE: "builder", team::KIND: "claude"}, "argv": ["claude"]});
        let ask = |screen: String| {
            let v = view(
                "shop",
                std::slice::from_ref(&row),
                &[],
                status::now_utc(),
                &|_: &str| screen.clone(),
                &Answers::new(),
                false,
            );
            v["panes"][0]["fix"].clone()
        };
        let menu = "  ❯ 1. No, fix sum only (Recommended)\n       Change only sum.js to a + b. Smallest diff, and it covers what\n       \
            the test asks for.\n    2. Yes, add subtract too\n       Also export subtract = (a, b) => a - b with its own test,\n       \
            committed separately.\n    3. Type something else\n ↑ 2 more lines\n  ↑/↓ to navigate · enter to select · esc to cancel";
        let screen = format!(
            "\n  │ Should I also add a subtract function to sum.js, alongside the sum\n  │ fix? Current state: sum.js has \
             `sum = (a, b) => a - b`, so the test\n  │ fails with -1 == 5. The fix is to change the operator to `a + b`.\n  \
             │ I have not edited anything yet.\n{menu}"
        );
        let fix = ask(screen.clone());
        assert_eq!(fix["text"], "Should I also add a subtract function to sum.js, alongside the sum fix?", "{fix}");
        let labels: Vec<&str> = fix["buttons"].as_array().unwrap().iter().filter_map(|b| b["label"].as_str()).collect();
        assert_eq!(labels, ["No, fix sum only", "Yes, add subtract too", "Reply"], "{fix}");

        // more than eight lines after the question don't push it out
        let long = screen.replace("  │ I have not", &format!("{}  │ I have not", "  │ More detail.\n".repeat(9)));
        assert_eq!(ask(long)["text"], fix["text"]);
        // the answer hides the card and the terminal grows: lines above the question show, and it is still the same one
        let taller = format!("  Called assieme, ran 3 shell commands\n\n{}\n Ask · Subtract\n{screen}", "─".repeat(72));
        assert_eq!(ask(taller)["id"], fix["id"]);
        // without a question mark, its whole text
        let told = ask(format!("  │ Pick how far to go\n  │ with this change.\n{menu}"));
        assert_eq!(told["text"], "Pick how far to go with this change.");
    }

    /// Opening an agent in the app makes its terminal narrower, and its prompt is drawn again: the lines above a question
    /// wrap, and Claude Code 2.1.354 sets a wrapped question behind a side bar (screens recorded 23 Dec at 120 and 62
    /// columns). It is still the same question, so an answer to it must not be refused.
    #[test]
    fn a_question_is_the_same_one_in_a_narrower_terminal() {
        let row = json!({"address": "t1", "state": "live", "created_ms": 1, "status": {"state": "blocked"},
            "labels": {team::TEAM: "shop", team::ROLE: "builder", team::KIND: "claude"}, "argv": ["claude"]});
        let ask = |screen: String| {
            let rows = std::slice::from_ref(&row);
            let v = view("shop", rows, &[], status::now_utc(), &|_: &str| screen.clone(), &Answers::new(), false);
            v["panes"][0]["fix"].clone()
        };
        let (wide, narrow) = ("─".repeat(120), "─".repeat(62));
        let menu = "  ❯ 1. Keep both\n       Both stay\n    2. Replace\n       Old ones go\n    3. Type something else\n\n  \
            ↑/↓ to navigate · enter to select · esc to cancel";
        let said = "⏺ The brief doesn't cover the import question, so I'm asking it now.";
        let said_narrow = "⏺ The brief doesn't cover the import question, so I'm asking\n  it now.";
        for header in ["  Ask · Import", "  Ask  Import   Day   Submit"] {
            let short = "  Keep the old records?";
            let a = ask(format!("{said}\n\n{wide}\n{header}\n\n{short}\n{menu}"));
            let b = ask(format!("{said_narrow}\n\n{narrow}\n{header}\n\n{short}\n{menu}"));
            assert_eq!(a["text"], "Keep the old records?", "{header}");
            assert_eq!(a["id"], b["id"], "{header}: the lines above it wrapped");
            assert_eq!(a["buttons"], b["buttons"], "{header}");

            let long = "  Should the nightly import keep the old customer records or replace them?";
            let barred = "  │ Should the nightly import keep the old customer records\n  │ or replace them?";
            let a = ask(format!("{said}\n\n{wide}\n{header}\n\n{long}\n{menu}"));
            let b = ask(format!("{said_narrow}\n\n{narrow}\n{header}\n\n{barred}\n{menu}"));
            assert_eq!(a["text"], long.trim(), "{header}");
            assert_eq!(a["text"], b["text"], "{header}");
            assert_eq!(a["id"], b["id"], "{header}: the question wrapped");
            assert_eq!(a["buttons"], b["buttons"], "{header}");
            let other = ask(format!("{said}\n\n{wide}\n{header}\n\n{}\n{menu}", long.replace("nightly", "weekly")));
            assert_ne!(a["id"], other["id"], "another question with the same choices");
        }

        // a permission request wraps too; another command with the same choices is another request
        let yes_no = "\n Do you want to create notes on the nightly import.md?\n ❯ 1. Yes\n   2. No\n";
        let wrapped = yes_no.replace("on the nightly", "on the\n nightly");
        let a = ask(format!("{wide}\n Bash command\n │ echo one two three\n{yes_no}"));
        let b = ask(format!("{narrow}\n Bash command\n │ echo one two\n │ three\n{wrapped}"));
        assert_eq!(a["id"], b["id"], "a wrapped request");
        assert_eq!(a["buttons"], b["buttons"]);
        let other = ask(format!("{wide}\n Bash command\n │ echo one two threefour\n{yes_no}"));
        assert_ne!(a["id"], other["id"], "another command");
    }

    /// Bug 56: Codex's tool approval. Its question is the heading, not the line under it; each option is named
    /// without its description; the option below the fold is kept.
    #[test]
    fn a_codex_tool_approval_asks_its_question_with_every_option() {
        let row = json!({"address": "t1", "state": "live", "created_ms": 1, "status": {"state": "blocked", "kind": "permission"},
            "labels": {team::TEAM: "shop", team::ROLE: "builder-5", team::KIND: "codex"}, "argv": ["codex"]});
        let screen = "• Checking team context (environment local)\n\n  Field 1/1\n  Server: cua_repl (environment local)\n\n  \
            Allow Computer Use to use \u{201c}Assieme\u{201d}?\n  App: Assieme\n\n\
            › 1. Allow                   Run the tool and continue.\n  \
            2. Allow for this session  Run the tool and remember this choice for this session.\n  \
            3. Always allow            Run the tool and remember this choice for future tool calls.\n  option 1/4\n";
        let v = view("shop", &[row], &[], status::now_utc(), &|_: &str| screen.to_string(), &Answers::new(), false);
        let fix = &v["panes"][0]["fix"];
        assert_eq!(fix["text"], "Allow Computer Use to use \u{201c}Assieme\u{201d}?", "{v}");
        let labels: Vec<&str> = fix["buttons"].as_array().unwrap().iter().filter_map(|b| b["label"].as_str()).collect();
        assert_eq!(labels, ["Allow", "Allow for this session", "Always allow", "Cancel", "Reply"], "{v}");
        let sends: Vec<&str> = fix["buttons"].as_array().unwrap().iter().filter_map(|b| b["send"].as_str()).collect();
        assert_eq!(sends, ["1", "2", "3", "4"], "{v}");
    }

    fn ago(now: Timestamp, s: i64) -> Timestamp {
        Timestamp::from_second(now.as_second() - s).unwrap()
    }

    /// One Claude Code terminal started `started` seconds ago in a folder that exists, and its log agent there.
    fn one(now: Timestamp, started: i64, a: Agent) -> Value {
        let cwd = std::env::temp_dir().to_string_lossy().into_owned();
        let row = json!({"address": "t1", "state": "live", "created_ms": ago(now, started).as_millisecond(),
            "status": {"state": "idle"}, "cwd": cwd, "labels": {team::TEAM: "shop", team::ROLE: "builder"}, "argv": ["claude"]});
        let a = Agent { cwd: Some(cwd), ..a };
        view("shop", &[row], &[a], now, &|_: &str| String::new(), &Answers::new(), false)["panes"][0].clone()
    }

    /// "No progress" (19 Dec): 10 minutes of work with no saved edit or passing test, for a role that can edit.
    #[test]
    fn an_agent_that_works_on_without_progress_is_stuck_when_it_can_edit() {
        let now = status::now_utc();
        let cwd = std::env::temp_dir().to_string_lossy().into_owned();
        let row = |started: i64| {
            json!({"address": "t1", "state": "live", "created_ms": ago(now, started).as_millisecond(), "argv": ["claude"],
                "status": {"state": "working"}, "cwd": cwd, "labels": {team::TEAM: "shop", team::ROLE: "builder"}})
        };
        let agent = |since: i64, state: &str, detail: &str| Agent {
            cwd: Some(cwd.clone()),
            state: state.into(),
            detail: detail.into(),
            last: Some(ago(now, 5)),
            turn_start: Some(ago(now, 3000)),
            progress: Some(crate::ladder::events::Progress {
                since: ago(now, since),
                called: ago(now, 20),
                cut: false,
            }),
            ..Agent::new("b", "claude-code", Path::new("/x.jsonl"))
        };
        let pane = |a: Agent, edits: bool, started: i64| {
            let (rows, agents) = ([row(started)], [a]);
            let judged = judged(&rows, &agents, &|_| edits);
            let agents = judged.as_deref().unwrap_or(&agents);
            view("shop", &rows, agents, now, &|_: &str| String::new(), &Answers::new(), false)["panes"][0].clone()
        };
        let p = pane(agent(720, "working", "thinking"), true, 7200);
        assert_eq!((&p["state"], &p["detail"]), (&json!("stuck"), &json!("No saved edit or passing test")), "{p}");
        assert_eq!((&p["since_s"], &p["moving"]), (&json!(720), &json!(true)), "counted from the last progress: {p}");
        let button = &p["fix"]["buttons"][0];
        assert_eq!(button["label"], "Ask it to try another way", "{p}");
        assert!(live::asks_for_progress(button["send"].as_str().unwrap()), "it can't count as progress: {p}");
        // its memory filled up three times meanwhile: told to read less, and paused if that doesn't help
        let full = |s: i64| status::Fill { at: ago(now, s), what: None, size: 0 };
        let p = pane(
            Agent { fills: vec![full(840), full(500), full(60)], ..agent(720, "working", "thinking") },
            true,
            7200,
        );
        assert_eq!((&p["state"], &p["detail"]), (&json!("stuck"), &json!("Its memory filled up 3 times")), "{p}");
        assert_eq!((&p["filling_s"], &p["moving"]), (&json!(840), &json!(false)), "{p}");
        let button = &p["fix"]["buttons"][0];
        assert_eq!(button["label"], "Ask it to read less at a time", "{p}");
        assert_eq!(button["title"], "Asked builder to read less at a time", "{p}");
        assert_eq!(button["send"], live::MEMORY_NUDGE);
        assert!(live::asks_for_progress(live::MEMORY_NUDGE));
        assert_eq!(pane(agent(400, "working", "thinking"), true, 7200)["state"], "working", "not yet");
        assert_eq!(pane(agent(720, "working", "thinking"), false, 7200)["state"], "working", "a reviewer never edits");
        assert_eq!(pane(agent(720, "working", "thinking"), true, 300)["state"], "working", "it started again since");
        // the same command 4 times: a problem only without progress, for an agent that can edit
        let same = "same command x4: Bash";
        assert_eq!(pane(agent(400, "stuck", same), true, 7200)["state"], "working");
        assert_eq!(pane(agent(400, "stuck", same), false, 7200)["state"], "stuck");
        let p = pane(agent(720, "stuck", same), true, 7200);
        assert_eq!((&p["state"], &p["moving"]), (&json!("stuck"), &json!(false)), "{p}");
        assert_eq!(pane(agent(400, "stuck", "silent 12 min, last Bash"), true, 7200)["state"], "stuck", "silence");
    }

    /// A fix set to Off is not offered; the pane keeps what it was about, for its row in Activity.
    #[test]
    fn a_fix_that_is_off_leaves_its_problem_on_the_pane() {
        let _env = crate::util::lock(&ENV);
        let tmp = Temp::new();
        // SAFETY: every test that sets the variable holds testkit::ENV; the rest only read it
        unsafe { std::env::set_var("XDG_STATE_HOME", tmp.state()) };
        let now = status::now_utc();
        let a = Agent {
            state: "stuck".into(),
            detail: "silent 25 min, last Bash: node".into(),
            last: Some(ago(now, 1500)),
            ..Agent::new("b", "claude", Path::new("/x.jsonl"))
        };
        assert!(one(now, 3600, a.clone())["off"].is_null(), "Automatic");
        settings::set_value("fixes.nudge", &json!("off"), None).unwrap();
        let p = one(now, 3600, a);
        assert!(p["fix"].is_null(), "{p}");
        assert_eq!(p["off"], json!([{"action": "nudge", "text": "builder is stuck: silent 25 min, last Bash: node"}]));
        // a hung background command is the same setting's problem: its card takes a reply, without the rerun
        let shell = BackgroundShell {
            task_id: "bjg".into(),
            at: ago(now, 3600),
            command: "assieme-no-such-program test".into(),
            output: String::new(),
        };
        let hung = Agent {
            last: Some(ago(now, 3600)),
            background: vec![shell],
            ..Agent::new("b", "claude", Path::new("/x.jsonl"))
        };
        let p = one(now, 7200, hung);
        assert_eq!(p["off"], json!([{"action": "nudge", "text": "Its `assieme-no-such-program` is hung"}]), "{p}");
        let kinds: Vec<&str> =
            p["fix"]["buttons"].as_array().unwrap().iter().filter_map(|b| b["kind"].as_str()).collect();
        assert_eq!(kinds, ["reply"], "{p}");
    }

    #[test]
    fn an_agent_started_again_is_not_stuck_by_its_silence_from_before() {
        let now = status::now_utc();
        let a = Agent {
            state: "stuck".into(),
            detail: "silent 25 min, last Bash: node".into(),
            last: Some(ago(now, 1500)),
            ..Agent::new("b", "claude", Path::new("/x.jsonl"))
        };
        assert_eq!(one(now, 3600, a.clone())["state"], "stuck", "before the start it still counts");
        let p = one(now, 5, a.clone());
        assert_eq!(p["state"], "idle", "{p}");
        // every reader of the match agrees (the team map's waits, the menu bar's alarms)
        let row = json!({"address": "t1", "created_ms": ago(now, 5).as_millisecond(), "cwd": std::env::temp_dir()});
        let a = Agent { cwd: Some(std::env::temp_dir().to_string_lossy().into_owned()), ..a };
        assert!(matching(&[row], &[a]).is_empty());
    }

    #[test]
    fn a_background_shell_keeps_an_agent_working_between_turns_and_stuck_once_long_silent() {
        let now = status::now_utc();
        let at = |s| Agent {
            last: Some(ago(now, s)),
            background: vec![BackgroundShell {
                task_id: "bjg".into(),
                at: ago(now, s),
                command: "cargo test -p assieme-brain".into(),
                output: String::new(),
            }],
            ..Agent::new("b", "claude", Path::new("/x.jsonl"))
        };
        assert_eq!(one(now, 7200, at(60))["state"], "working");
        let p = one(now, 7200, at(3600));
        assert_eq!(p["state"], "stuck", "{p}");
        assert_eq!(p["command"], "cargo", "{p}");
        assert_eq!(p["detail"], "Its test run has been silent for 60 min", "{p}");
        assert!(p["why"].as_str().unwrap().starts_with("`cargo` runs in the background with no output"), "{p}");
        assert_eq!(p["cause"], "are silent: `cargo` runs in the background with no output", "{p}");
        let early = one(now, 7200, at(1000)); // past the quiet limit, before the rerun
        assert_eq!(early["fix"]["text"], early["detail"], "its card says why it needs you: {early}");
        assert_eq!(early["fix"]["buttons"][0]["kind"], "reply", "{early}");
        assert_eq!(one(now, 60, at(3600))["state"], "idle", "a shell from before the agent was started again is gone");
        for server in ["npm run dev", "python3 -m http.server 8000", "cargo watch -x test", "npx vite"] {
            let shell = BackgroundShell {
                task_id: "s".into(),
                at: ago(now, 60),
                command: server.into(),
                output: String::new(),
            };
            let a = Agent { background: vec![shell], ..at(60) };
            assert_eq!(one(now, 7200, a)["state"], "idle", "{server} runs until stopped: not work in progress");
        }
    }

    #[test]
    fn only_an_agents_own_idle_command_is_rerun_without_asking() {
        let now = status::now_utc();
        let sleep = |s: &str| std::process::Command::new("sleep").arg(s).spawn().unwrap();
        let length = format!("30.{}", std::process::id()); // no other process on this Mac has this command
        let (mut command, mut other) = (sleep(&length), sleep("30"));
        let cwd = std::env::temp_dir().to_string_lossy().into_owned();
        let asks = |pid: Value| {
            let row = json!({"address": "t1", "state": "live", "created_ms": ago(now, 7200).as_millisecond(), "pid": pid,
                "status": {"state": "idle"}, "cwd": cwd, "labels": {team::TEAM: "shop", team::ROLE: "builder"}, "argv": ["claude"]});
            let shell = BackgroundShell {
                task_id: "s".into(),
                at: ago(now, 3600),
                command: format!("sleep {length}"),
                output: String::new(),
            };
            let a = Agent {
                last: Some(ago(now, 3600)),
                background: vec![shell],
                cwd: Some(cwd.clone()),
                ..Agent::new("b", "claude", Path::new("/x.jsonl"))
            };
            let v = view("shop", &[row], &[a], now, &|_: &str| String::new(), &Answers::new(), false);
            let b = v["panes"][0]["fix"]["buttons"][0].clone();
            assert_eq!(b["label"], "Tell it to stop and rerun", "{v}");
            b["ask"] == true
        };
        let asked = [asks(json!(std::process::id())), asks(json!(other.id())), asks(Value::Null)];
        for child in [&mut command, &mut other] {
            child.kill().unwrap();
            child.wait().unwrap();
        }
        assert_eq!(asked, [false, true, true], "its own, someone else's, an unknown agent's");
    }

    /// Log rows as the brain reads them: Claude Code's under `claude/`, Codex's under `codex/`, in a temp folder that is
    /// also the one they ran in.
    fn read_logs(claude: &[Value], codex: &[Value]) -> (tempfile::TempDir, String, Vec<Agent>) {
        let d = tempfile::tempdir().unwrap();
        let cwd = d.path().join("work");
        std::fs::create_dir_all(&cwd).unwrap();
        let cwd = cwd.to_string_lossy().into_owned();
        let fill = |rows: &[Value]| {
            rows.iter().map(|r| format!("{}\n", r.to_string().replace("$CWD", &cwd))).collect::<String>()
        };
        for (dir, rows) in [("claude/-work", claude), ("codex/2026", codex)].into_iter().filter(|(_, r)| !r.is_empty())
        {
            std::fs::create_dir_all(d.path().join(dir)).unwrap();
            std::fs::write(d.path().join(dir).join("log.jsonl"), fill(rows)).unwrap();
        }
        let agents = status::collect(
            &d.path().join("claude"),
            &d.path().join("codex"),
            status::now_utc(),
            12.0,
            false,
            None,
            None,
        );
        (d, cwd, agents)
    }

    /// The pane of an agent's terminal whose hook last said "working": the word changed `changed` seconds ago and
    /// was last said `said` seconds ago (None: a core that keeps only the change).
    fn hooked(kind: &str, cwd: &str, agents: &[Agent], changed: i64, said: Option<i64>) -> Value {
        let now = status::now_utc();
        let mut row = json!({"address": "t1", "state": "live", "created_ms": ago(now, 3000).as_millisecond(),
            "status": {"state": "working"}, "status_ms": ago(now, changed).as_millisecond(), "cwd": cwd,
            "labels": {team::TEAM: "shop", team::ROLE: "builder", team::KIND: kind}, "argv": [kind]});
        if let Some(s) = said {
            row["report_ms"] = json!(ago(now, s).as_millisecond());
        }
        view("shop", &[row], agents, now, &|_: &str| String::new(), &Answers::new(), false)["panes"][0].clone()
    }

    fn at(s: i64) -> String {
        ago(status::now_utc(), s).to_string()
    }

    /// Claude Code ends such a turn with no Stop hook, so its last word stays "working". It can go on by itself at once.
    #[test]
    fn a_claude_turn_that_an_error_ended_is_stuck_with_the_error() {
        const FULL: &str = "Autocompact is thrashing: the context refilled to the limit.";
        let pane = |ago: i64, more: &[Value], quota: Value| {
            let mut rows = vec![
                json!({"type": "user", "timestamp": at(900), "cwd": "$CWD", "message": {"content": "Read the logs."}}),
                json!({"type": "assistant", "timestamp": at(ago), "isApiErrorMessage": true, "error": "invalid_request",
                    "quotaLimits": quota, "message": {"stop_reason": "stop_sequence", "content": [{"type": "text", "text": FULL}]}}),
            ];
            rows.extend_from_slice(more);
            let (_d, cwd, agents) = read_logs(&rows, &[]);
            hooked("claude", &cwd, &agents, 900, Some(900))
        };
        let p = pane(60, &[], Value::Null);
        assert_eq!((&p["state"], &p["detail"]), (&json!(STUCK), &json!(FULL)), "{p}");
        assert_eq!(pane(5, &[], Value::Null)["state"], WORKING, "it may be trying again");
        let limit = pane(60, &[], json!({"status": "rejected"}));
        assert_eq!(
            limit["state"], STUCK,
            "the team map says so of a plan's limit only when it is stuck or working: {limit}"
        );
        let next = |row: Value| pane(60, &[row], Value::Null)["state"].clone();
        let tool = json!({"type": "tool_use", "id": "u1", "name": "Read", "input": {}});
        assert_eq!(
            next(
                json!({"type": "assistant", "timestamp": at(50), "message": {"stop_reason": "tool_use", "content": [tool]}})
            ),
            WORKING,
            "it went on by itself"
        );
        assert_eq!(
            next(
                json!({"type": "user", "isMeta": true, "timestamp": at(50), "message": {"content": "A teammate wrote."}})
            ),
            WORKING,
            "a message woke it"
        );
    }

    /// Bug 46: the turn ended with a shell left in the background, the Stop hook's "idle" never landed, then long
    /// silence: stuck. A prompt typed since (the same word again, its row not in the log yet) is working.
    #[test]
    fn a_missed_stop_report_does_not_hide_a_silent_background_shell() {
        let rows = [
            json!({"type": "user", "timestamp": at(1500), "cwd": "$CWD", "message": {"content": "Run the slow suite."}}),
            json!({"type": "assistant", "timestamp": at(1490), "message": {"stop_reason": "tool_use", "content": [
                {"type": "tool_use", "id": "u1", "name": "Bash", "input": {"command": "pytest -x tests/slow", "run_in_background": true}}]}}),
            json!({"type": "user", "timestamp": at(1489), "toolUseResult": {"backgroundTaskId": "bk1", "backgroundOutputPath": ""},
                "message": {"content": [{"type": "tool_result", "tool_use_id": "u1", "content": "Running in the background"}]}}),
            json!({"type": "assistant", "timestamp": at(1480), "message": {"stop_reason": "end_turn", "content": [
                {"type": "text", "text": "The suite runs in the background; I will report once it ends."}]}}),
        ];
        let (_d, cwd, agents) = read_logs(&rows, &[]);
        let p = hooked("claude", &cwd, &agents, 1500, Some(1500));
        assert_eq!(p["state"], "stuck", "{p}");
        assert_eq!(p["detail"], "Its test run has been silent for 24 min", "{p}");
        assert_eq!(hooked("claude", &cwd, &agents, 1500, None)["state"], "stuck", "an older core: the change's time");
        assert_eq!(
            hooked("claude", &cwd, &agents, 1500, Some(2))["state"],
            "working",
            "a new prompt, not in the log yet"
        );
    }

    /// Bug 69: the turn ended with only a silent background command left, and the terminal's hook word read
    /// "working" said after the turn's end, with no new turn in the log since. After the quiet limit it is stuck, and at
    /// 20 min the rerun is offered.
    #[test]
    fn a_working_word_the_log_never_follows_does_not_hide_a_silent_background_command() {
        let rows = [
            json!({"type": "user", "timestamp": at(1500), "cwd": "$CWD", "message": {"content": "Build the cache."}}),
            json!({"type": "assistant", "timestamp": at(1490), "message": {"stop_reason": "tool_use", "content": [
                {"type": "tool_use", "id": "u1", "name": "Bash", "input": {"command": "npm run check:slow", "run_in_background": true}}]}}),
            json!({"type": "user", "timestamp": at(1489), "toolUseResult": {"backgroundTaskId": "bk1", "backgroundOutputPath": ""},
                "message": {"content": [{"type": "tool_result", "tool_use_id": "u1", "content": "Running in the background"}]}}),
            json!({"type": "assistant", "timestamp": at(1480), "message": {"stop_reason": "end_turn", "content": [
                {"type": "text", "text": "Committed, and the slow check runs in the background."}]}}),
        ];
        let (_d, cwd, agents) = read_logs(&rows, &[]);
        let p = hooked("claude", &cwd, &agents, 1300, Some(1300));
        assert_eq!(p["state"], "stuck", "{p}");
        assert!(p["why"].as_str().unwrap().starts_with("`npm` runs in the background with no output"), "{p}");
        assert_eq!(p["fix"]["buttons"][0]["label"], "Tell it to stop and rerun", "{p}");
        // the same word said a few seconds ago is a new prompt the log hasn't shown yet
        assert_eq!(hooked("claude", &cwd, &agents, 1300, Some(3))["state"], "working");
    }

    /// Bug 65: a turn that ends asking the person is in Needs you, whatever its background shells and hook say.
    #[test]
    fn a_turn_that_ends_with_a_question_asks_whatever_runs_in_the_background() {
        let rows = [
            json!({"type": "user", "timestamp": at(900), "cwd": "$CWD", "message": {"content": "Wait on a slow command."}}),
            json!({"type": "assistant", "timestamp": at(890), "message": {"stop_reason": "tool_use", "content": [
                {"type": "tool_use", "id": "u1", "name": "Bash", "input": {"command": "sleep 1080; echo finished", "run_in_background": true}}]}}),
            json!({"type": "user", "timestamp": at(889), "toolUseResult": {"backgroundTaskId": "bk1", "backgroundOutputPath": ""},
                "message": {"content": [{"type": "tool_result", "tool_use_id": "u1", "content": "Running in the background"}]}}),
            json!({"type": "assistant", "timestamp": at(880), "message": {"stop_reason": "end_turn", "content": [
                {"type": "text", "text": "Waiting for the background command."}]}}),
            json!({"type": "user", "timestamp": at(40), "message": {"content": "New task from the person, card 10 on the board: delete build/"}}),
            json!({"type": "assistant", "timestamp": at(10), "message": {"stop_reason": "end_turn", "content": [
                {"type": "text", "text": "Stopped: `rm -rf build` was denied.\n\nStatus: needs a decision. Do you want me to try the `build/` deletion again, or will you remove it yourself?"}]}}),
        ];
        let (_d, cwd, agents) = read_logs(&rows, &[]);
        for said in [Some(40), Some(3), None] {
            let p = hooked("claude", &cwd, &agents, 40, said);
            assert_eq!(p["state"], "asking", "{said:?} {p}");
        }
    }

    /// A reviewer never edits, so its repeated command alone is the problem: one problem from the first of them, or it
    /// is nudged again after each new one.
    #[test]
    fn a_command_repeated_once_more_is_the_same_problem() {
        let call = |s: i64, cmd: &str| {
            json!({"type": "assistant", "timestamp": at(s), "message": {"stop_reason": "tool_use", "content": [
                {"type": "tool_use", "id": format!("u{s}"), "name": "Bash", "input": {"command": cmd}}]}})
        };
        let mut rows = vec![
            json!({"type": "user", "timestamp": at(900), "cwd": "$CWD", "message": {"content": "Review it."}}),
            call(800, "git diff"),
        ];
        rows.extend([600, 500, 400, 300].map(|s| call(s, "git status")));
        for more in [None, Some(call(100, "git status"))] {
            rows.extend(more);
            let (_d, cwd, agents) = read_logs(&rows, &[]);
            let p = hooked("claude", &cwd, &agents, 900, None);
            assert_eq!(p["state"], "stuck", "{p}");
            let since = p["since_s"].as_i64().unwrap();
            assert!((600..620).contains(&since), "{since}: {p}");
        }
    }

    /// A teammate's messages in the agent's own turn were counted as turns, so the person's answer did not end the report.
    #[test]
    fn a_reported_decision_ends_when_the_person_writes() {
        use crate::testkit::{ENV, Temp};
        let _env = lock(&ENV);
        let tmp = Temp::new();
        // SAFETY: every test that sets the variable holds testkit::ENV; the rest only read it
        unsafe { std::env::set_var("XDG_STATE_HOME", tmp.state()) };
        let now = status::now_utc();
        let user = |s: i64, text: &str| json!({"type": "user", "timestamp": at(s), "cwd": "$CWD", "message": {"content": text}});
        let ended = |s: i64| {
            json!({"type": "assistant", "timestamp": at(s), "message": {"stop_reason": "end_turn", "content": [
                {"type": "text", "text": "I stop here."}]}})
        };
        let queued = |text: &str| {
            json!({"type": "attachment", "timestamp": at(290), "attachment": {"type": "queued_command",
                "origin": {"kind": "human"}, "prompt": text}})
        };
        let state = |after: &[Value]| {
            reports::save("shop", "builder", "need_decision", "Redis or Postgres?", Some(ago(now, 300)), Some(1))
                .unwrap();
            (0..3).for_each(|_| reports::noted("shop", "builder"));
            let rows = [&[user(400, "Add the queue."), ended(295)], after].concat();
            let (_d, cwd, agents) = read_logs(&rows, &[]);
            let row = json!({"address": "t1", "state": "live", "created_ms": ago(now, 3000).as_millisecond(), "turn": 2,
                "status": {"state": "idle"}, "cwd": cwd, "argv": ["claude"],
                "labels": {team::TEAM: "shop", team::ROLE: "builder", team::KIND: "claude"}});
            let read = |_: &str| String::new();
            view("shop", &[row], &agents, now, &read, &Answers::new(), false)["panes"][0]["state"].clone()
        };
        assert_eq!(state(&[]), "asking");
        let note = "<asm from=\"t3 planner\">The schema is in.</asm>";
        assert_eq!(state(&[user(200, note), ended(190)]), "asking", "a teammate's note is no answer");
        let nudge = "assieme: the tests ran for a while. Try another way.";
        assert_eq!(state(&[user(200, nudge), ended(190)]), "asking", "nor is Assieme's own message");
        assert_eq!(state(&[queued(nudge), ended(280)]), "asking", "nor one it typed while the agent worked");
        assert_eq!(state(&[user(200, "Use Postgres."), ended(190)]), "idle");
        assert_eq!(state(&[queued("Use Postgres."), ended(280)]), "idle", "written while the agent still worked");
    }

    /// Esc ends a Claude Code turn without a Stop hook: the hook's "working" from the prompt is stale.
    #[test]
    fn a_turn_stopped_with_esc_is_idle_though_the_hook_still_says_working() {
        let rows = [
            json!({"type": "user", "timestamp": at(600), "cwd": "$CWD", "message": {"content": "Build the docs."}}),
            json!({"type": "assistant", "timestamp": at(590), "message": {"stop_reason": "tool_use", "content": [
                {"type": "tool_use", "id": "u1", "name": "Bash", "input": {"command": "mdbook build"}}]}}),
            json!({"type": "user", "timestamp": at(500), "message": {"content": "[Request interrupted by user for tool use]"}}),
        ];
        let (_d, cwd, agents) = read_logs(&rows, &[]);
        assert_eq!(hooked("claude", &cwd, &agents, 600, Some(600))["state"], "idle");
    }

    /// Nor does a hook run when Esc closes a question: its "blocked" is stale. One asked later still waits.
    #[test]
    fn a_question_closed_with_esc_waits_no_more() {
        let rows = [
            json!({"type": "user", "timestamp": at(600), "cwd": "$CWD", "message": {"content": "Ask me a colour."}}),
            json!({"type": "assistant", "timestamp": at(590), "message": {"stop_reason": "tool_use", "content": [
                {"type": "tool_use", "id": "u1", "name": "AskUserQuestion", "input": {}}]}}),
            json!({"type": "user", "timestamp": at(500), "message": {"content": [
                {"type": "tool_result", "tool_use_id": "u1", "is_error": true, "content": "The tool use was rejected"}]}}),
            json!({"type": "user", "timestamp": at(500), "message": {"content": [
                {"type": "text", "text": "[Request interrupted by user for tool use]"}]}}),
        ];
        let (_d, cwd, agents) = read_logs(&rows, &[]);
        let state = |asked: i64| {
            let now = status::now_utc();
            let ms = ago(now, asked).as_millisecond();
            let row = json!({"address": "t1", "state": "live", "created_ms": ago(now, 3000).as_millisecond(),
                "status": {"state": "blocked", "kind": "permission"}, "status_ms": ms, "report_ms": ms, "cwd": cwd,
                "labels": {team::TEAM: "shop", team::ROLE: "builder", team::KIND: "claude"}, "argv": ["claude"]});
            view("shop", &[row], &agents, now, &|_: &str| String::new(), &Answers::new(), false)["panes"][0]["state"]
                .clone()
        };
        assert_eq!(state(589), "idle");
        assert_eq!(state(400), "asking");
    }

    #[test]
    fn the_subagents_show_while_one_runs() {
        let now = status::now_utc();
        let sub = |state: &str, start: i64, last: i64| Agent {
            state: state.into(),
            turn_start: Some(ago(now, start)),
            last: Some(ago(now, last)),
            ended: (state == status::IDLE).then(|| ago(now, last)),
            ..Agent::default()
        };
        let of = |children: Vec<Agent>| {
            let a = Agent { children, ..Agent::default() };
            let rows = subagents(&a, ago(now, 3000).as_millisecond(), now);
            rows.iter().map(|r| format!("{} {}", text(r, "state"), r["seconds"])).collect::<Vec<_>>()
        };
        let (long, short) = (sub(status::WORKING, 240, 5), sub(status::WAITING_ON_YOU, 120, 5));
        let (beside, before) = (sub(status::IDLE, 240, 180), sub(status::IDLE, 900, 600));
        let left = sub(status::WORKING, 3400, 3300);
        let all = vec![beside.clone(), short, before.clone(), left, long];
        assert_eq!(of(all), ["running 240", "running 120", "done 60"], "not the earlier ones, nor another run's");
        assert_eq!(of(vec![beside, before]), Vec::<String>::new(), "none runs");
        assert_eq!(of(vec![sub(status::STUCK, 900, 700)]), ["silent 900"]);
    }

    #[test]
    fn a_stopped_agent_is_with_the_steward_while_it_works_on_it() {
        let now = status::now_utc();
        let at = |s: i64| Some(ago(now, s));
        let dev = Agent { said_stop: true, turn_start: at(60), ended: at(30), ..Default::default() };
        let settling = |dev: &Agent, dev_state: &str, state: &str, ended: Option<Timestamp>, by: &str| {
            let steward = Agent { wakes: vec![(ago(now, 40), by.into())], ended, ..Default::default() };
            let matched = BTreeMap::from([("w1".to_string(), dev.clone()), ("w2".to_string(), steward)]);
            let mut panes = [
                json!({"role": "dev", "agent": "claude", "state": dev_state, "address": "w1"}),
                json!({"role": "steward", "agent": "codex", "state": state, "address": "w2"}),
            ];
            mark_settling(&mut panes, &matched, &Value::Null);
            assert!(panes[1].get("settling").is_none());
            panes[0]["settling"] == true
        };
        assert!(settling(&dev, IDLE, WORKING, None, "dev"));
        assert!(settling(&dev, IDLE, ASKING, at(10), "dev"), "it waits for the person about it");
        assert!(!settling(&dev, IDLE, IDLE, at(10), "dev"), "it is done with it");
        assert!(!settling(&dev, IDLE, WORKING, None, "qa"), "it works on another agent's message");
        assert!(!settling(&dev, WORKING, WORKING, None, "dev"), "the agent goes on");
        assert!(!settling(&Agent { said_stop: false, ..dev.clone() }, IDLE, WORKING, None, "dev"), "it finished");

        let works_on = |steward: Agent| {
            let matched = BTreeMap::from([("w1".to_string(), dev.clone()), ("w2".to_string(), steward)]);
            let mut panes = [
                json!({"role": "dev", "agent": "claude", "state": IDLE, "address": "w1"}),
                json!({"role": "steward", "agent": "claude", "state": WORKING, "address": "w2"}),
            ];
            mark_settling(&mut panes, &matched, &Value::Null);
            panes[0]["settling"] == true
        };
        let msg = |s: i64, by: &str| (ago(now, s), by.to_string());
        let later = Agent { turn_start: at(5), wakes: vec![msg(40, "dev"), msg(5, "qa")], ..Default::default() };
        assert!(!works_on(later), "it settled this one before, and works on qa's message now");
        let answered =
            Agent { turn_start: at(5), wakes: vec![msg(40, "dev"), msg(20, "subagent")], ..Default::default() };
        assert!(works_on(answered), "it goes on after the person's answer");
        let busy =
            Agent { turn_start: at(90), wakes: vec![msg(90, "qa")], heard: vec![msg(40, "dev")], ..Default::default() };
        assert!(works_on(busy), "the message reached it in the middle of a turn");
    }

    #[test]
    fn an_agent_whose_own_helpers_run_is_working() {
        let a = Agent { state: status::WAITING_ON_SUBAGENTS.into(), ..Agent::default() };
        let row = json!({"state": "live", "status": {"state": "idle"}});
        assert_eq!(state_of(&row, Some(&a), &BTreeSet::new(), status::now_utc()), WORKING);
    }

    /// A long Codex turn: its task_started is above the part of the log read, so the log alone says "idle" while
    /// its calls keep coming. Only a turn end the log shows makes the hook's "working" stale.
    #[test]
    fn a_long_codex_turn_whose_start_is_out_of_reach_stays_working() {
        let rows = [
            json!({"type": "session_meta", "timestamp": at(4000), "payload": {"id": "th1", "cwd": "$CWD"}}),
            json!({"type": "response_item", "timestamp": at(10), "payload": {"type": "function_call", "name": "exec_command",
                "call_id": "c1", "arguments": "{\"cmd\": \"cargo build\"}"}}),
            json!({"type": "response_item", "timestamp": at(5), "payload": {"type": "function_call_output", "call_id": "c1", "output": "ok"}}),
        ];
        let (_d, cwd, agents) = read_logs(&[], &rows);
        assert_eq!(agents.len(), 1, "{agents:?}");
        assert_eq!(hooked("codex", &cwd, &agents, 900, Some(900))["state"], "working");
    }

    #[test]
    fn a_hook_review_needs_the_person_and_offers_no_answer() {
        let now = status::now_utc();
        let row = json!({"address": "t1", "state": "live", "created_ms": ago(now, 600).as_millisecond(), "status": {},
            "labels": {team::TEAM: "shop", team::ROLE: "reviewer", team::KIND: "codex"}, "argv": ["codex"]});
        let screen = "Hooks need review\n1 hook is new or changed.\n› 1. Review hooks\n  2. Trust all and continue\n  3. Continue without trusting (hooks won't run)";
        let v = view("shop", &[row], &[], now, &|_: &str| screen.to_string(), &Answers::new(), false);
        let p = &v["panes"][0];
        assert_eq!(p["state"], "asking", "{v}");
        assert_eq!(p["since_s"], 600, "it has waited since it started: {v}");
        assert!(p["fix"]["text"].as_str().unwrap().starts_with("Codex has new hooks to review"), "{v}");
        assert_eq!(p["fix"]["buttons"], json!([]), "{v}");
    }

    /// Claude Code asks about a project's own MCP servers before its hooks report, so it has no state yet.
    #[test]
    fn a_question_about_a_project_s_servers_needs_the_person_and_offers_no_answer() {
        let now = status::now_utc();
        let several = " 2 new MCP servers found in this project\n\n Select any you wish to enable.\n\n ❯ [✔] docs\n   [✔] tickets\n";
        let one = |screen: &str| {
            let row = json!({"address": "t1", "state": "live", "created_ms": ago(now, 60).as_millisecond(), "status": {},
                "labels": {team::TEAM: "shop", team::ROLE: "lead", team::KIND: "claude"}, "argv": ["claude"]});
            view("shop", &[row], &[], now, &|_: &str| screen.to_string(), &Answers::new(), false)["panes"][0].clone()
        };
        for screen in [crate::prompts::SERVERS, several] {
            let p = one(screen);
            assert_eq!((&p["state"], &p["since_s"]), (&json!("asking"), &json!(60)), "{p}");
            let says = "Claude Code asks whether to use this project's MCP servers. Open its terminal to choose.";
            assert_eq!((&p["fix"]["text"], &p["fix"]["buttons"]), (&json!(says), &json!([])), "{p}");
        }
        let chosen = format!("{}\n⏺ Carrying on.\n────\n❯ ", crate::prompts::SERVERS);
        assert_ne!(one(&chosen)["state"], "asking", "one answered earlier is over");
    }

    /// A coding agent that opens on its own sign-in waits for the person, and says so.
    #[test]
    fn an_agent_at_its_sign_in_needs_the_person() {
        let now = status::now_utc();
        for (kind, screen, name) in [
            ("claude", " Select login method:\n ❯ 1. Claude account with subscription\n", "Claude Code"),
            ("codex", "  Welcome to Codex\n  Sign in with ChatGPT to use Codex as part of your paid plan\n", "Codex"),
        ] {
            let row = json!({"address": "t1", "state": "live", "created_ms": ago(now, 60).as_millisecond(), "status": {},
                "labels": {team::TEAM: "shop", team::ROLE: "lead", team::KIND: kind}, "argv": [kind]});
            let v = view("shop", &[row], &[], now, &|_: &str| screen.to_string(), &Answers::new(), false);
            let p = &v["panes"][0];
            assert_eq!((&p["state"], &p["signed_out"]), (&json!("asking"), &json!(true)), "{p}");
            let says = format!("{name} isn’t signed in. Sign in in its terminal, and it goes on.");
            assert_eq!((&p["fix"]["text"], &p["fix"]["buttons"]), (&json!(says), &json!([])), "{p}");
        }
    }

    /// Back in its conversation, an agent finished when its last turn ended, or at a time that isn't known.
    #[test]
    fn a_return_is_not_the_time_an_agent_finished() {
        let now = status::now_utc();
        let row = |labels: Value| {
            json!({"created_ms": ago(now, 60).as_millisecond(), "labels": labels,
                                         "status_ms": ago(now, 50).as_millisecond()})
        };
        let back = row(json!({team::SESSION: "s1"}));
        assert_eq!(since(&back, None, IDLE, now), Value::Null);
        assert_eq!(since(&row(json!({})), None, IDLE, now), 50, "a new agent");
        let log = Agent { ended: Some(ago(now, 900)), last: Some(ago(now, 55)), ..Default::default() };
        assert_eq!(since(&back, Some(&log), IDLE, now), 900, "a command it ran on its return is no work");
    }

    /// Claude Code asks how to resume a large conversation before, or after, its hooks report.
    #[test]
    fn a_question_about_resuming_needs_the_person() {
        let now = status::now_utc();
        let screen = "Resuming the full session uses a lot of your usage limits.\n\n ❯ 1. Resume from summary (instant, recommended)\n   2. Resume full session as-is\n\n Enter to confirm · Esc to cancel";
        let one = |status: Value, screen: &str| {
            let row = json!({"address": "t1", "state": "live", "created_ms": ago(now, 60).as_millisecond(), "status": status,
                "labels": {team::TEAM: "shop", team::ROLE: "lead", team::KIND: "claude", team::SESSION: "id-1"}, "argv": ["claude"]});
            view("shop", &[row], &[], now, &|_: &str| screen.to_string(), &Answers::new(), false)["panes"][0].clone()
        };
        for status in [json!({}), json!({"state": "idle"})] {
            let p = one(status, screen);
            assert_eq!(p["state"], "asking", "{p}");
            let labels: Vec<&str> =
                p["fix"]["buttons"].as_array().unwrap().iter().filter_map(|b| b["label"].as_str()).collect();
            assert!(labels.contains(&"Resume full session as-is"), "the person can answer it: {p}");
        }
        let answered = format!("{screen}\n{}❯ ", "⏺ Carrying on.\n".repeat(9));
        assert_eq!(one(json!({"state": "idle"}), &answered)["state"], "idle", "one answered earlier is over");
    }
}

#[cfg(test)]
mod needs_tests {
    use super::*;

    #[test]
    fn why_lines_come_from_the_evidence() {
        let (why, cause) = why_from_detail("same command x4: Bash: zig", Some("zig"));
        assert_eq!(why, "It ran `zig` 4 times in a row.");
        assert_eq!(cause.as_deref(), Some("keep running `zig` again and again"));
        assert_eq!(
            why_from_detail("silent 25 min, last Bash: node", Some("node")).0,
            "No output for 25 min after `node`."
        );
        assert_eq!(
            why_from_detail("no reply for 40 min (stuck, or the session closed)", None).0,
            "No reply for 40 min: stuck, or the session closed."
        );
        assert_eq!(
            why_from_detail("message from lead 5 min ago started no turn", None).0,
            "A message from lead 5 min ago started no turn."
        );
        assert_eq!(why_from_detail("", None), (String::new(), None));
    }

    #[test]
    fn a_permission_menu_says_what_it_would_run() {
        let row = json!({"address": "t1", "state": "live", "created_ms": 1, "status": {"state": "blocked"},
            "labels": {team::TEAM: "shop", team::ROLE: "builder", team::KIND: "claude"}, "argv": ["claude"]});
        let screen = "● Bash(rm -rf build)\n\n Do you want to proceed?\n ❯ 1. Yes\n   2. No\n";
        let v = view("shop", &[row], &[], status::now_utc(), &|_: &str| screen.to_string(), &Answers::new(), false);
        assert_eq!(v["panes"][0]["why"], "It needs your permission to run `● Bash(rm -rf build)`.", "{v}");
        assert_eq!(v["panes"][0]["key"], v["panes"][0]["fix"]["id"], "a new question is a new problem");
    }

    /// A model Codex can't use ends every turn at once: the agent has stopped, not finished.
    #[test]
    fn a_turn_an_error_ended_is_stuck_with_the_error() {
        let cwd = std::env::temp_dir().to_string_lossy().into_owned();
        let now = status::now_utc();
        let row = json!({"address": "t1", "state": "live", "created_ms": 1, "status": {"state": "idle"}, "cwd": cwd,
            "labels": {team::TEAM: "shop", team::ROLE: "cody", team::KIND: "codex"}, "argv": ["codex"]});
        let agent = |error: Option<&str>| Agent {
            state: status::IDLE.into(),
            error: error.map(String::from),
            cwd: Some(cwd.clone()),
            last: Some(now),
            ..Agent::new("c", "codex", Path::new("/x.jsonl"))
        };
        let of = |error| {
            view(
                "shop",
                std::slice::from_ref(&row),
                &[agent(error)],
                now,
                &|_: &str| String::new(),
                &Answers::new(),
                false,
            )["panes"][0]
                .clone()
        };
        let p = of(Some("The 'x' model is not supported."));
        assert_eq!((&p["state"], &p["detail"]), (&json!(STUCK), &json!("The 'x' model is not supported.")), "{p}");
        assert_eq!(p["why"], "An error ended its turn.");
        assert_eq!(of(None)["state"], IDLE);
    }

    /// Assieme reads no log of Grok Build's: its own word is all there is.
    #[test]
    fn an_error_grok_build_reports_is_stuck_with_the_error() {
        let pane = |status: Value, argv: Value| {
            let row = json!({"address": "t1", "state": "live", "created_ms": 1, "status": status, "argv": argv,
                "labels": {team::TEAM: "shop", team::ROLE: "gia", team::KIND: "cursor"}});
            let read = |_: &str| String::new();
            view("shop", &[row], &[], status::now_utc(), &read, &Answers::new(), false)["panes"][0].clone()
        };
        let grok = json!(["/usr/bin/env", "GROK_SHARED_DAEMON=0", "/u/grok"]);
        let p = pane(json!({"state": "error", "app": "grok", "msg": "You've hit your usage limit"}), grok.clone());
        assert_eq!((&p["state"], &p["detail"]), (&json!(STUCK), &json!("You've hit your usage limit")), "{p}");
        assert_eq!(pane(json!({"state": "done", "app": "grok"}), grok.clone())["state"], IDLE);
        // Grok Build stores its token counts; the Cursor CLI stores none
        assert!(pane(json!({"state": "idle"}), grok)["uncounted"].is_null());
        assert_eq!(pane(json!({"state": "idle"}), json!(["/u/cursor-agent"]))["uncounted"], true);
    }

    /// "Not a problem" closes one asking: the same question asked again later needs the person again.
    #[test]
    fn a_question_asked_again_is_a_new_problem() {
        let cwd = std::env::temp_dir().to_string_lossy().into_owned();
        let now = status::now_utc();
        let ago = |s: i64| now - jiff::SignedDuration::from_secs(s);
        let key = |blocked: Option<i64>, asked: i64, look: i64| {
            let mut row = json!({"address": "t1", "state": "live", "created_ms": 1, "status": {"state": "idle"},
                "cwd": cwd, "labels": {team::TEAM: "shop", team::ROLE: "builder", team::KIND: "claude"}, "argv": ["claude"]});
            if let Some(s) = blocked {
                (row["status"], row["status_ms"]) = (json!({"state": "blocked"}), json!(ago(s).as_millisecond()));
            }
            let agent = Agent {
                state: status::WAITING_ON_YOU.into(),
                ask_kind: status::IN_REPLY.into(),
                asked: Some("Red or blue?".into()),
                ask_since: Some(ago(asked)),
                cwd: Some(cwd.clone()),
                last: Some(now),
                ..Agent::new("b", "claude-code", Path::new("/x.jsonl"))
            };
            let menu = "● Bash(rm -rf build)\n\n Do you want to proceed?\n ❯ 1. Yes\n   2. No\n";
            let read = |_: &str| if blocked.is_some() { menu.to_string() } else { String::new() };
            let v = view(
                "shop",
                &[row],
                &[agent],
                now + jiff::SignedDuration::from_secs(look),
                &read,
                &Answers::new(),
                false,
            );
            v["panes"][0]["key"].clone()
        };
        assert_eq!(key(None, 900, 0), key(None, 900, 60), "the same at every look");
        assert_ne!(key(None, 900, 0), key(None, 60, 0), "asked again in its reply");
        assert_eq!(key(Some(900), 900, 0), key(Some(900), 900, 60));
        assert_ne!(key(Some(900), 900, 0), key(Some(60), 900, 0), "the same command asks for permission again");
    }

    #[test]
    fn cpu_counts_the_command_and_its_children() {
        let ps = "   5     1   2.0 claude\n\
                  10     5   0.0 /bin/zsh -c eval 'cargo test --workspace' < /dev/null\n\
                  11    10   0.0 cargo test --workspace\n\
                  12    11  87.5 /work/target/debug/deps/brain-1a2b\n\
                  13     5  50.0 cargo build\n";
        assert_eq!(cpu_in(ps, 5, "cargo test --workspace"), Some(87.5));
        assert_eq!(cpu_in(&ps.replace("87.5", "0.0"), 5, "cargo test --workspace"), Some(0.0));
        assert_eq!(cpu_in(ps, 5, "pytest -x"), None, "not running at all");
        assert_eq!(cpu_in(ps, 5, ""), None);
        // an agent allowed to run it isn't running it; what the agent does run still counts
        let allowed = "  20     1   4.3 /usr/local/bin/claude --allowedTools Bash(npm test:*)\n\
                       21    20   3.0 node /usr/local/bin/codex -c npm test\n";
        assert_eq!(cpu_in(allowed, 20, "npm test"), None);
        let runs = format!("{allowed}  22    20   7.0 /bin/zsh -c eval 'npm test'\n");
        assert_eq!(cpu_in(&runs, 20, "npm test"), Some(7.0));
    }

    #[test]
    fn cpu_is_read_for_each_agent_though_another_runs_the_same_command() {
        let ps = "  10     1   1.0 claude\n\
                  11    10   0.0 /bin/zsh -c eval 'npm test'\n\
                  12    11   0.0 npm test\n\
                  20     1   1.0 claude\n\
                  21    20   0.0 /bin/zsh -c eval 'npm test'\n\
                  22    21  95.0 npm test\n";
        assert_eq!(cpu_in(ps, 10, "npm test"), Some(0.0), "hung, whatever the other's does");
        assert_eq!(cpu_in(ps, 20, "npm test"), Some(95.0));
    }

    #[test]
    fn a_command_that_ended_has_no_cpu_reading_beside_an_idle_one_of_someone_else() {
        let ps = "  10     1   1.0 claude\n\
                  20     1   0.0 -zsh\n\
                  21    20   0.0 npm test\n\
                  30     1   0.0 docker run --rm assieme-claude claude --allowedTools Bash(npm test:*)\n\
                  40     1   0.0 npm test\n";
        assert_eq!(cpu_in(ps, 10, "npm test"), None, "the person's own, in a shell");
        assert_eq!(cpu_in(ps, 30, "npm test"), None, "a container's processes are not on this Mac");
        assert_eq!(cpu_in(ps, 99, "npm test"), None, "the agent's program is gone");
    }

    #[test]
    fn a_hung_background_command_gets_one_automatic_rerun() {
        let f =
            rerun_fix("builder-2", "cargo", None, "`cargo` runs in the background with no output since 14:20.", true);
        let b = &f["buttons"][0];
        assert_eq!(
            (b["label"].as_str(), b["action"].as_str(), b["send"].as_str()),
            (Some("Tell it to stop and rerun"), Some("nudge"), Some(live::RERUN))
        );
        assert_eq!(b["title"], "Told builder-2 to stop and rerun its hung `cargo`");
        assert_eq!(b["extra"], json!({"rerun": "cargo"}));
        assert!(b["ask"].is_null(), "the first hang is fixed without asking");
        let earlier = json!({"at": "2026-12-11T14:42:00Z", "rerun": "cargo"});
        let f = rerun_fix(
            "builder-2",
            "cargo",
            Some(&earlier),
            "`cargo` runs in the background with no output since 14:20.",
            true,
        );
        assert_eq!(f["buttons"][0]["ask"], true, "a second hang goes to the person");
        assert!(f["why"].as_str().unwrap().contains(" It hung again after Assieme told it to rerun at "), "{f}");
    }

    #[test]
    fn only_a_silence_that_began_after_assiemes_rerun_is_a_second_hang() {
        let ts = |s: &str| s.parse::<Timestamp>().unwrap();
        let rows = || {
            vec![
                json!({"by": "auto", "team": "shop", "agent": "builder-2", "rerun": "cargo", "at": "2026-12-11T14:42:00Z"}),
                json!({"by": "auto", "team": "shop", "agent": "builder-3", "rerun": "cargo", "at": "2026-12-11T14:45:00Z"}),
            ]
        };
        let now = ts("2026-12-11T15:15:00Z");
        let same = earlier_rerun(rows(), "shop", "builder-2", now, ts("2026-12-11T14:20:00Z"));
        assert!(same.is_none(), "the rerun at 14:42 was for this same silence, begun at 14:20");
        let again = earlier_rerun(rows(), "shop", "builder-2", now, ts("2026-12-11T14:50:00Z"));
        assert_eq!(
            again.map(|e| e["at"].clone()),
            Some(json!("2026-12-11T14:42:00Z")),
            "a silence begun at 14:50 is again"
        );
        let late = ts("2026-12-11T18:00:00Z");
        assert!(earlier_rerun(rows(), "shop", "builder-2", late, ts("2026-12-11T17:30:00Z")).is_none(), "3 h passed");
    }

    #[test]
    fn a_hang_without_a_cpu_reading_asks_the_person_first() {
        let f =
            rerun_fix("builder-2", "cargo", None, "`cargo` runs in the background with no output since 14:20.", false);
        let b = &f["buttons"][0];
        assert_eq!(b["label"], "Tell it to stop and rerun", "still offered");
        assert_eq!(b["ask"], true, "the command may have ended: never run by itself");
        assert!(!f["why"].as_str().unwrap().contains("hung again"), "{f}");
    }

    #[test]
    fn a_dismissed_problem_reads_working_until_it_changes() {
        let d = tempfile::tempdir().unwrap();
        let (file, marks) = (d.path().join("dismissed.json"), d.path().join("ladder/marks.jsonl"));
        assert_eq!(dismiss("shop", "builder", "stuck|2026-12-11T14:20:00Z", Some(&marks), Some(&file))["ok"], true);
        let stored = read_dismissed(&file);
        let pane = |key: &str| json!({"role": "builder", "state": "stuck", "key": key, "fix": {"id": "f"}});
        let mut same = pane("stuck|2026-12-11T14:20:00Z");
        apply_dismissed(&mut same, "shop", &stored);
        assert_eq!((same["state"].as_str(), same["dismissed"].as_bool()), (Some("working"), Some(true)));
        assert!(same["fix"].is_null());
        let mut asked = pane("stuck|2026-12-11T14:20:00Z");
        (asked["state"], asked["detail"]) = (json!("asking"), json!("Waiting for you"));
        apply_dismissed(&mut asked, "shop", &stored);
        assert_eq!((asked["state"].as_str(), asked["detail"].as_str()), (Some("idle"), Some("")), "its turn has ended");
        let mut next = pane("stuck|2026-12-11T15:02:00Z");
        apply_dismissed(&mut next, "shop", &stored);
        assert_eq!(next["state"], "stuck", "a new problem shows again");
        let mut other_team = pane("stuck|2026-12-11T14:20:00Z");
        apply_dismissed(&mut other_team, "web", &stored);
        assert_eq!(other_team["state"], "stuck");
        // the owner's label, beside the nudge marks
        assert_eq!(crate::menubar::mark_counts(&marks), json!({"needs_you": {"useful": 0, "not_useful": 1}}));
        assert_eq!(dismiss("shop", "builder", "", Some(&marks), Some(&file))["ok"], false);
    }
}

#[cfg(test)]
mod matching_tests {
    use super::*;

    /// Logs match a terminal by the folder they were started in: an agent that ran `cd` stays matched (bug 42), and
    /// a session the person started in a folder inside the terminal's doesn't take it over.
    #[test]
    fn a_terminal_matches_the_log_started_in_its_folder_not_one_inside_it() {
        let agent = |name: &str, start: &str, cwd: &str, last: i64| Agent {
            name: name.into(),
            started_in: Some(start.into()),
            cwd: Some(cwd.into()),
            last: Some(Timestamp::from_second(last).unwrap()),
            ..Default::default()
        };
        let copy = "/proj/.assieme/worktrees/builder";
        let rows = [json!({"address": "t1", "cwd": "/proj"}), json!({"address": "t2", "cwd": copy})];
        let agents = [
            agent("planner", "/proj", "/proj", 10),
            agent("outside", "/proj/app", "/proj/app", 30),
            agent("builder", copy, "/proj/.assieme/worktrees/builder/runtime", 20),
            agent("moved-in", "/elsewhere", "/proj", 40),
        ];
        let got = matching(&rows, &agents);
        assert_eq!(got.get("t1").map(|a| a.name.as_str()), Some("planner"));
        assert_eq!(got.get("t2").map(|a| a.name.as_str()), Some("builder"));
    }
}

#[cfg(test)]
mod permission_tests {
    use super::*;

    #[test]
    fn only_a_known_question_is_ordinary() {
        let m = |labels: &[&str]| -> Vec<(u32, String)> {
            labels.iter().enumerate().map(|(i, l)| (i as u32 + 1, l.to_string())).collect()
        };
        let pick = m(&["Postgres", "SQLite"]);
        let yes = m(&["Yes", "No"]);
        let codex = m(&["Allow", "Allow for this session", "Always allow", "Cancel"]);
        let codex_once = m(&["Allow", "Cancel"]);
        let none = m(&[]);
        let (q, reply) = ("a question", "a question in its reply");
        type Case<'a> = (&'a str, bool, bool, bool, &'a Vec<(u32, String)>, bool);
        let cases: [Case; 17] = [
            (q, false, true, false, &pick, false),
            (q, false, true, false, &yes, true),
            (q, false, true, false, &codex, true),
            (q, false, true, false, &codex_once, true),
            (q, false, true, false, &none, true),
            (reply, false, false, false, &none, false),
            (reply, false, true, false, &none, true),
            (reply, false, false, false, &yes, true),
            (reply, false, false, false, &pick, true),
            ("", true, false, false, &none, false),
            ("", true, false, false, &pick, true),
            ("", true, true, false, &none, true),
            ("", true, false, false, &yes, true),
            ("a plan to approve", false, true, false, &none, true),
            ("an approval", false, true, false, &none, true),
            ("", false, true, false, &pick, true),
            (q, false, false, true, &none, true),
        ];
        for (kind, reported, blocked, special, menu, want) in cases {
            assert_eq!(
                asks_permission(kind, reported, blocked, special, menu),
                want,
                "{kind:?} reported={reported} blocked={blocked} special={special} {menu:?}"
            );
        }
    }

    #[test]
    fn a_sentence_that_starts_with_the_agents_name_keeps_it() {
        assert_eq!(cap_but("builder-1", "builder-1 is going in circles"), "builder-1 is going in circles");
        assert_eq!(cap_but("builder-1", "it stopped"), "It stopped");
    }
}
