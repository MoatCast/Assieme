//! The Terminals view: one pane per Assieme agent, with its state, the needs-you strip, and the buttons that act.
//!
//! Panes are built from the core's terminal rows (hook status, folder, program), the log agents `status::collect` finds,
//! matched by worktree folder, the same suggestions as the command-line live view (`live::suggest`), the menu on the
//! agent's screen, and suggested answers to a plain-word question (`Answers`).
use crate::prelude::*;
use crate::{adapters, brief, budget, fixes, launch, live, prompts, reports, settings, status, team};
use serde_json::json;
use sha1::{Digest, Sha1};

pub const URGENT: [&str; 3] = ["asking", "stuck", "waiting"]; // what the needs-you strip lists, in this order
const ACTIONS: [&str; 3] = ["nudge", "compact", "tell"]; // `quiet` stays in the command line
pub const CHANGED: &str = "This question changed. Take a look.";
pub const ANSWERED: &str = "You answered its question."; // never the question: the action log keeps no words of the agents'
const RUN_GAP_MS: i64 = 120_000; // agents of one start are created within seconds of each other

use crate::quiet::real_opt as real;

fn ms(r: &Value) -> i64 {
    r["created_ms"].as_i64().unwrap_or(0)
}

fn role_of(r: &Value) -> &str {
    r["labels"][team::ROLE].as_str().filter(|s| !s.is_empty()).unwrap_or_else(|| r["address"].as_str().unwrap_or(""))
}

use crate::quiet::stamp;

/// Terminal address -> the most recent log agent started in that terminal's folder. Not the folder it is in now: a
/// Claude Code log follows the shell's `cd` (bug 42), and the person's own session in a folder inside a terminal's
/// must not take it over. A log whose newest row is older than the terminal tells of an earlier run (the agent was
/// started again), so it is none.
pub fn matching(rows: &[Value], agents: &[Agent]) -> BTreeMap<String, Agent> {
    let mut out: BTreeMap<String, Agent> = BTreeMap::new();
    let start = |a: &Agent| real(a.started_in.as_deref().or(a.cwd.as_deref()));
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

/// A short stable id. Never stored: a button is only ever compared with the ones on the pane right now.
pub fn id(parts: &[&str]) -> String {
    Sha1::digest(parts.join("\u{1f}")).iter().take(5).map(|b| format!("{b:02x}")).collect()
}

fn state_of(r: &Value, a: Option<&Agent>, waiting: &BTreeSet<String>) -> &'static str {
    let mut hook = r["status"]["state"].as_str();
    let log = a.map_or("", |a| a.state.as_str());
    // a hook's "working" sent before the log showed the turn end is stale: its Stop report can go missing (bug 46),
    // and a turn that ended with a shell left in the background then never turned stuck. The time of its last word,
    // not of the last change: a new prompt's "working" repeats the word (an older core gives only the change).
    let said = r["report_ms"].as_i64().or(r["status_ms"].as_i64());
    let stale = |a: &Agent| a.ended.zip(said).is_some_and(|(end, said)| said < end.as_millisecond());
    if hook == Some("working") && log == "idle" && a.is_some_and(stale) {
        hook = None;
    }
    if r["state"] == "finished" {
        "exited"
    } else if hook == Some("blocked") || log == "waiting on you" {
        "asking"
    } else if log == "stuck" {
        "stuck"
    } else if log == "idle, work waiting" || a.is_some_and(|a| waiting.contains(&a.name)) {
        "waiting"
    } else if hook == Some("working") || log == "working" {
        "working"
    } else {
        "idle"
    }
}

/// Commands that run until stopped: a preview server or a watcher left running is no work in progress.
static SERVES: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(
        r"\b(npm|pnpm|yarn|bun)\s+(run\s+)?(dev|start|serve|preview|watch)\b|\bvite(\s+(dev|serve|preview)\b|\s*$)|--watch\b|\bhttp\.server\b|\bnext\s+(dev|start)\b|\b(nodemon|watchexec|serve)\b|\bcargo\s+watch\b|\btauri\s+dev\b|\btail\s+-[fF]\b",
    )
    .expect("a fixed pattern")
});

/// The newest background shell started in this terminal's run that is still open and not a server or watcher: (its
/// command, seconds since its log or its output last moved).
fn background(a: &Agent, start_ms: i64, now: Timestamp) -> Option<(&str, f64)> {
    let open = |b: &&(String, Timestamp, String, String)| b.1.as_millisecond() >= start_ms && !SERVES.is_match(&b.2);
    let (_, at, cmd, out) = a.background.iter().rfind(open)?;
    let wrote = std::fs::metadata(out).and_then(|m| m.modified()).ok().and_then(|t| Timestamp::try_from(t).ok());
    let moved = [Some(*at), a.last, wrote].into_iter().flatten().max()?;
    Some((cmd, (now - moved).as_secs_f64().max(0.0)))
}

fn since(r: &Value, a: Option<&Agent>, state: &str, now: Timestamp) -> Value {
    let when = a.and_then(|a| a.ask_since.filter(|_| state == "asking").or(a.last));
    if let Some(when) = when {
        return json!((now - when).as_secs_f64().max(0.0) as i64);
    }
    match r["status_ms"].as_f64().filter(|m| *m != 0.0) {
        Some(m) => json!((now.as_millisecond() as f64 / 1000.0 - m / 1000.0).max(0.0) as i64),
        None => Value::Null,
    }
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

/// `about` (the text above a menu) is part of the id: two menus with the same choices are different questions.
pub fn button(role: &str, kind: &str, label: &str, send: Option<&str>, about: &str) -> Value {
    json!({"id": id(&[role, kind, label, send.unwrap_or("\0"), about]), "label": label, "kind": kind, "send": send})
}

/// `question`: the agent's plain-word question, when that is what it waits on (an answer goes in the team brief).
pub fn fix(role: &str, buttons: Vec<Value>, text: &str, question: Option<&str>) -> Value {
    let ids: Vec<&str> = buttons.iter().filter_map(|b| b["id"].as_str()).collect();
    json!({"id": id(&[role, text, &ids.join(",")]), "text": text, "buttons": buttons, "question": question})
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
fn program(argv: &Value) -> String {
    let words: Vec<&str> = argv.as_array().map_or(vec![], |a| a.iter().filter_map(Value::as_str).collect());
    let base = |w: &str| Path::new(w).file_name().map_or(String::new(), |f| f.to_string_lossy().into());
    let from = words.iter().position(|w| base(w) != "env" && !w.contains('=')).unwrap_or(words.len().saturating_sub(1));
    words.get(from).map_or(String::new(), |w| base(w))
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
    let modes = settings::load(None)["fixes"].clone(); // a fix set to Off is neither run nor offered
    let suggestions: Vec<Value> = live::suggest(agents, &stalls, &addr, &queue, &[], Some(now), &[])
        .into_iter()
        .filter(|s| ACTIONS.contains(&s["action"].as_str().unwrap_or("")))
        .filter(|s| modes[s["action"].as_str().unwrap_or("")] != "off")
        .collect();
    let (mut out, mut strip) = (vec![], vec![]);
    for r in &rows {
        let role = role_of(r);
        let address = r["address"].as_str().unwrap_or("");
        let a = matched.get(address);
        let mut state = state_of(r, a, &roots);
        // between turns with a shell still running in the background: working, or stuck once it has long been silent
        let mut silent_shell = None;
        if let (Some((cmd, silent)), "idle") = (a.and_then(|a| background(a, ms(r), now)), state) {
            state = if silent > quiet { "stuck" } else { "working" };
            silent_shell = (silent > quiet).then_some((cmd, silent));
        }
        let kind = r["labels"][team::KIND].as_str().map(String::from).unwrap_or_else(|| {
            let argv0 = program(&r["argv"]); // a container runs `docker`
            launch::CLIS.iter().find(|c| c.1 == argv0).map_or("claude", |c| c.0).into()
        });
        // Codex's hook review: its hooks can't report until the person answers, so it would read as idle.
        let early = (kind == "codex" && !matches!(state, "exited" | "asking" | "working")).then(|| read(address)); // read once per pane
        if early.as_deref().is_some_and(prompts::hook_review) {
            state = "asking";
        }
        // The agent's own word beats guessing from logs; a real prompt on screen beats both.
        let mut report = None;
        if state == "exited" {
            reports::clear(team_name, role);
        } else if state != "asking" {
            report = reports::current(team_name, role, r);
        }
        if let Some(rep) = &report {
            state = if rep["state"] == "need_decision" { "asking" } else { "stuck" };
        }
        let refusals: Vec<Value> = a.map_or(vec![], |a| {
            let window = (live::REFUSAL_WINDOW + fixes::CHECK_S) as f64;
            a.refused.iter().filter(|x| (now - x.0).as_secs_f64() <= window).map(|x| json!([stamp(x.0), x.1])).collect()
        });
        let mut p = json!({
            "role": role, "agent": kind, "address": address, "state": state, "since_s": since(r, a, state, now),
            "detail": "", "live": state != "exited", "fix": null, "command": null,
            "memory_full": a.is_some_and(|a| status::memory_limit(a).is_some_and(|l| a.context as f64 > l as f64 * memory_full)),
            // for fixes::check_outcomes only: Brain::map strips it, as a label can hold command arguments
            "refused": refusals,
            "turn_at": a.and_then(|a| a.turn_start).map(stamp), // brain-only too
            // brain-only: a teammate's message started the turn, not the person
            "turn_from_agent": a.and_then(|a| a.turn_by.as_deref()).is_some_and(|b| b != crate::model::HUMAN),
            "session_id": a.map(status::session_id), // brain-only: which transcript the folder guess picked
            "pending_call": a.is_some_and(|a| !a.pending.is_empty()), // brain-only: a pause waits for the tool boundary
            "busy": r["status"]["state"] == "working", // mid-turn by its own hook, whatever the logs suggest
        });
        if let Some(rep) = &report {
            p["since_s"] = json!(
                (now.as_millisecond() as f64 / 1000.0 - rep["ms"].as_f64().unwrap_or(0.0) / 1000.0).max(0.0) as i64
            );
        }
        let note = report.as_ref().and_then(|r| r["note"].as_str());
        if state == "exited" {
            let screen = read(address);
            p["detail"] = json!(screen.lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or(""));
        } else if state == "asking" {
            let screen = early.unwrap_or_else(|| read(address));
            // Claude Code's folder-trust prompt: its own keys (it may not number its choices), never "Allow once"
            let trust = current_trust_keys(&screen);
            // never answered from Assieme: the person reviews hooks in the agent's own terminal
            let review = prompts::hook_review(&screen);
            let menu = if report.is_some() || trust.is_some() || review { vec![] } else { prompts::menu(&screen) };
            let mut q = note.map(String::from);
            if trust.is_some() {
                q = Some(TRUST_QUESTION.into());
            } else if review {
                q = Some(format!(
                    "{} has new hooks to review before they run. Open its terminal to choose.",
                    launch::name_of(&kind)
                ));
            }
            let about = if menu.is_empty() { String::new() } else { prompts::menu_context(&screen) };
            let ours = prompts::permission_labels(&menu);
            // what a permission menu approves (the tool line or command above the question): the card shows it, as
            // the person can't judge "Do you want to proceed?" alone
            if let Some((above, _)) = about.rsplit_once('\n').filter(|_| !ours.is_empty()) {
                p["command"] = json!(without_tips(above));
            }
            let mut buttons: Vec<Value> = menu
                .iter()
                .map(|(n, label)| {
                    button(role, "menu", ours.get(n).copied().unwrap_or(label), Some(&n.to_string()), &about)
                })
                .collect();
            if let Some(keys) = &trust {
                buttons = vec![button(role, "menu", "Trust this folder", Some(&keys.join(" ")), "")];
            } else if review {
                // no buttons: its answers stay in its terminal
            } else if menu.is_empty() {
                q = q.or_else(|| prompts::question(&screen));
                let got = q.as_deref().and_then(|q| answers.get(&format!("{team_name}/{role}/{}", id(&[q])), q));
                buttons = got
                    .iter()
                    .flat_map(|g| g.as_array().into_iter().flatten().filter_map(Value::as_str))
                    .map(|x| button(role, "answer", x, Some(x), ""))
                    .collect();
            }
            if !review {
                buttons.push(button(role, "reply", "Reply", None, ""));
            }
            let blocks = a.and_then(|a| holds.get(a.name.as_str())).map_or(0, Vec::len);
            p["detail"] = json!(if blocks > 0 {
                format!("Holding up {blocks} agent{}", if blocks == 1 { "" } else { "s" })
            } else {
                "Waiting for you".into()
            });
            let ask_kind = a.map(|a| a.ask_kind.as_str()).unwrap_or("");
            let text = [q.as_deref().unwrap_or(""), about.lines().last().unwrap_or(""), ask_kind, "Waiting for you"]
                .into_iter()
                .find(|t| !t.is_empty())
                .unwrap_or("");
            p["fix"] = fix(role, buttons, text, q.as_deref().filter(|_| menu.is_empty()));
            strip.push(json!({"role": role, "state": state, "text": format!("{role} is asking: {text}")}));
        } else {
            let s = a.and_then(|a| suggestions.iter().find(|s| s["agent"] == a.name.as_str()));
            let said = match (s, a) {
                (Some(s), Some(a)) => s["text"].as_str().unwrap_or("").replace(&a.name, role), // the log's name for it is a long folder path
                _ => String::new(),
            };
            let shell = silent_shell
                .map(|(cmd, s)| format!("silent {}, waiting on background {}", status::ago(s), adapters::program(cmd)));
            let detail = shell.as_deref().unwrap_or_else(|| a.map_or("", |a| a.detail.as_str()));
            let last = silent_shell.map(|b| b.0).or_else(|| a.and_then(|a| a.cmds.last().map(String::as_str)));
            if let (Some(last), "stuck") = (last, state) {
                p["command"] = json!(if show_commands { last.to_string() } else { adapters::program(last) });
            }
            if let Some(note) = note {
                p["detail"] = json!(note);
                strip.push(json!({"role": role, "state": state, "text": format!("{role} is stuck: {note}")}));
                if s.is_none() {
                    p["fix"] = fix(role, vec![button(role, "reply", "Reply", None, "")], note, None);
                }
            } else if state == "stuck" || state == "waiting" {
                p["detail"] = json!(cap(if detail.is_empty() { &said } else { detail }));
                let verb = if state == "stuck" { "seems stuck" } else { "has work waiting" };
                let more = if detail.is_empty() { String::new() } else { format!(": {detail}") };
                strip.push(json!({"role": role, "state": state, "text": format!("{role} {verb}{more}")}));
            }
            if let Some(s) = s {
                let action = s["action"].as_str().unwrap_or("");
                let label = s["label"].as_str().filter(|l| !l.is_empty()).unwrap_or(match action {
                    "nudge" if state == "stuck" => "Ask it to try another way",
                    "nudge" => "Nudge",
                    "compact" => "Compact",
                    _ => "Tell it to stop retrying",
                });
                if p["detail"] == "" {
                    p["detail"] = json!(cap(&said));
                }
                let mut b = button(role, "action", label, s["message"].as_str(), "");
                b["action"] = json!(action);
                p["fix"] = fix(role, vec![b], &said, None);
            }
        }
        out.push(p);
    }
    strip.sort_by_key(|x| URGENT.iter().position(|u| x["state"] == *u));
    json!({"team": team_name, "panes": out, "strip": strip})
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
        // carry on after a pause at a daily limit; it logs its own row
        "budget" => return budget::resume(team_name, send, b["add"].as_i64().unwrap_or(0), rt, now, by, log),
        _ => {}
    }
    let result = if kind == "menu" {
        // a digit, or a few keys for a prompt that isn't numbered (the trust prompt: "down enter")
        rt.keys(address, &send.split_whitespace().collect::<Vec<_>>()).map(|_| format!("pressed {send}"))
    } else {
        rt.send(address, send, 30.0).map(|_| "sent".into())
    };
    // a failed press is a message on the pane, never a dead brain call
    let (ok, detail) = match result {
        Ok(d) => (true, d),
        Err(e) => (false, e.message.chars().take(120).collect()),
    };
    let action = b["action"].as_str().unwrap_or(kind); // nudge, compact or tell; menu; answer
    live::record(live::Record {
        action,
        agent: role,
        reason: if b["action"].is_null() { ANSWERED } else { f["text"].as_str().unwrap_or("") },
        failed: !ok,
        detail: &detail,
        team: Some(team_name),
        by,
        address: Some(address),
        log,
        now,
        ..Default::default()
    });
    if let (true, "answer", Some(q)) = (ok, kind, f["question"].as_str()) {
        let _ = brief::add(team_name, role, q, b["label"].as_str().unwrap_or(""), "you", now);
    }
    json!({"ok": ok, "detail": detail})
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
    let _one = HELD.lock().unwrap_or_else(|e| e.into_inner());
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
        let v = view("shop", &[row], &[], status::now_utc(), &|_: &str| screen.to_string(), &Answers::new(), false);
        let p = &v["panes"][0];
        assert_eq!(p["fix"]["text"], "Do you want to proceed?", "{v}");
        assert_eq!(p["command"], "Bash command\npython3 -c \"print(add(2, 3))\"\nCheck add", "{v}");
        assert_eq!(
            without_tips(
                "Bash command\nTip: auto mode handles these prompts for you — choose \"switch to auto\nmode\" below\nRun the tests\npython3 -m pytest"
            ),
            "Bash command\nRun the tests\npython3 -m pytest"
        );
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
            background: vec![("bjg".into(), ago(now, s), "cargo test -p assieme-brain".into(), String::new())],
            ..Agent::new("b", "claude", Path::new("/x.jsonl"))
        };
        assert_eq!(one(now, 7200, at(60))["state"], "working");
        let p = one(now, 7200, at(3600));
        assert_eq!(p["state"], "stuck", "{p}");
        assert_eq!(p["command"], "cargo", "{p}");
        assert!(p["detail"].as_str().unwrap().contains("waiting on background cargo"), "{p}");
        assert_eq!(one(now, 60, at(3600))["state"], "idle", "a shell from before the agent was started again is gone");
        for server in ["npm run dev", "python3 -m http.server 8000", "cargo watch -x test", "npx vite"] {
            let a = Agent { background: vec![("s".into(), ago(now, 60), server.into(), String::new())], ..at(60) };
            assert_eq!(one(now, 7200, a)["state"], "idle", "{server} runs until stopped: not work in progress");
        }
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
        assert!(p["detail"].as_str().unwrap().contains("waiting on background pytest"), "{p}");
        assert_eq!(hooked("claude", &cwd, &agents, 1500, None)["state"], "stuck", "an older core: the change's time");
        assert_eq!(
            hooked("claude", &cwd, &agents, 1500, Some(2))["state"],
            "working",
            "a new prompt, not in the log yet"
        );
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
        let row = json!({"address": "t1", "state": "live", "created_ms": 1, "status": {},
            "labels": {team::TEAM: "shop", team::ROLE: "reviewer", team::KIND: "codex"}, "argv": ["codex"]});
        let screen = "Hooks need review\n1 hook is new or changed.\n› 1. Review hooks\n  2. Trust all and continue\n  3. Continue without trusting (hooks won't run)";
        let v = view("shop", &[row], &[], status::now_utc(), &|_: &str| screen.to_string(), &Answers::new(), false);
        let p = &v["panes"][0];
        assert_eq!(p["state"], "asking", "{v}");
        assert!(p["fix"]["text"].as_str().unwrap().starts_with("Codex has new hooks to review"), "{v}");
        assert_eq!(p["fix"]["buttons"], json!([]), "{v}");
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
