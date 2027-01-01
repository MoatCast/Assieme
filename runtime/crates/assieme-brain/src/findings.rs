//! What a team's agents found: the problems they report, and their teammates' checks of them. Kept in one small file,
//! like the board. Every text and path here is an agent's word, so a path is kept only when it stays in the team's copies.
use crate::ladder::window::{self, scrub_secrets};
use crate::prelude::*;
use crate::reviewer::{note, turn};
use crate::tasks::{self, Board};
use crate::util::{and_list, lock, text, words};
use crate::{quiet, team};
use serde_json::json;
use std::path::Component;

const PRIORITIES: [&str; 3] = ["high", "medium", "low"];
const RESULTS: [&str; 4] = ["confirmed", "not_reproduced", "fixed", "not_fixed"];
const MAX_TITLE: usize = 115; // "Fix: " and the title fit a card's title
const MAX_EXPLANATION: usize = 500;
const MAX_EVIDENCE: usize = 300;
const CODE_LINES: usize = 4;
const MAX_CODE_LINE: usize = 300; // a minified file has all its code on one line
const MAX_FILE: u64 = 5_000_000;
static WRITE: Mutex<()> = Mutex::new(()); // the brain serves each call on its own thread

fn file() -> PathBuf {
    quiet::path(&["findings.json"])
}

fn of(everything: &Value, team: &str) -> Value {
    match &everything[team] {
        t if t["findings"].is_array() && t["next"].is_i64() => t.clone(),
        _ => json!({"next": 1, "findings": []}),
    }
}

/// Change one team's findings. Nothing is written when the change fails.
fn edit<T>(team: &str, change: impl FnOnce(&mut Value) -> Result<T, BrainError>) -> Result<T, BrainError> {
    let _one = lock(&WRITE);
    let mut everything = crate::fixes::obj(quiet::read_json(&file(), json!({})));
    let mut t = of(&Value::Object(everything.clone()), team);
    let got = change(&mut t)?;
    everything.insert(team.into(), t);
    quiet::write_json(&file(), &Value::Object(everything)).map_err(|e| BrainError::new(e.to_string()))?;
    Ok(got)
}

/// A team's findings as they are stored, oldest first.
pub fn all(team: &str) -> Vec<Value> {
    of(&quiet::read_json(&file(), json!({})), team)["findings"].as_array().cloned().unwrap_or_default()
}

/// A new team has no findings yet, and counts them from 1.
pub fn fresh(team: &str) {
    let _ = edit(team, |t| {
        *t = json!({"next": 1, "findings": []});
        Ok(())
    });
}

fn needs(tool: &str, k: &str) -> BrainError {
    BrainError::new(format!("{tool} needs {k}. Send the call again with every field."))
}

fn said<'a>(tool: &str, p: &'a Value, k: &str) -> Result<&'a str, BrainError> {
    Some(text(p, k).trim()).filter(|t| !t.is_empty()).ok_or_else(|| needs(tool, k))
}

fn one_of<'a>(tool: &str, p: &'a Value, k: &str, known: &[&str]) -> Result<&'a str, BrainError> {
    said(tool, p, k).ok().filter(|v| known.contains(v)).ok_or_else(|| needs(tool, k))
}

fn number(tool: &str, p: &Value, k: &str) -> Result<i64, BrainError> {
    p[k].as_i64().filter(|n| *n > 0).ok_or_else(|| needs(tool, k))
}

fn fits(k: &str, text: &str, limit: usize) -> Result<(), BrainError> {
    match text.chars().count() {
        n if n > limit => Err(BrainError::new(format!(
            "{k} can have up to {limit} characters and this one has {n}. Send the call again with a shorter one."
        ))),
        _ => Ok(()),
    }
}

/// The file's path in the copy that holds it, and the file itself when a copy has it. None for a path that leads out
/// of the team's copies, by `..` or through a link, or that is a folder.
fn place(file: &str, copies: &[&str]) -> Option<(String, Option<PathBuf>)> {
    let roots: Vec<PathBuf> =
        copies.iter().filter(|c| !c.is_empty()).map(|c| PathBuf::from(quiet::real(c))).filter(|r| r.is_dir()).collect();
    let file = quiet::expanduser(file);
    let mut absent = None;
    for root in &roots {
        let full = PathBuf::from(quiet::real(&root.join(&file).to_string_lossy()));
        // the deepest: a copy can be inside the project, which is another agent's copy
        let copy = roots.iter().filter(|r| full.starts_with(r)).max_by_key(|r| r.as_os_str().len())?;
        // what does not exist is not resolved: a `..` or a link left in it can lead out later
        if full.is_dir()
            || full.components().any(|c| c == Component::ParentDir)
            || full.ancestors().any(Path::is_symlink)
        {
            return None;
        }
        let inside = full.strip_prefix(copy).ok()?.to_string_lossy().into_owned();
        if full.is_file() {
            return Some((inside, Some(full)));
        }
        absent.get_or_insert((inside, None));
    }
    absent
}

/// The lines a finding is about, without their secrets; null when the file has no such line.
fn code(path: &Path, line: i64) -> Value {
    if !std::fs::metadata(path).is_ok_and(|m| m.len() <= MAX_FILE) {
        return Value::Null;
    }
    let Ok(bytes) = std::fs::read(path) else { return Value::Null };
    let text = String::from_utf8_lossy(&bytes);
    let lines: Vec<&str> = text.lines().collect();
    let from = usize::try_from(line - 1).unwrap_or(usize::MAX);
    if from >= lines.len() {
        return Value::Null;
    }
    let to = lines.len().min(from + CODE_LINES);
    // a private key that starts higher up is only known by its first line
    let key = lines[..from].iter().rposition(|l| l.contains("PRIVATE KEY-----"));
    let start = key.filter(|i| lines[*i].contains("-----BEGIN ")).unwrap_or(from);
    let clean = scrub_secrets(&lines[start..to].join("\n"));
    let clean: Vec<&str> = clean.split('\n').collect();
    let shown: Vec<String> = if clean.len() == to - start {
        clean[from - start..].iter().map(|l| l.chars().take(MAX_CODE_LINE).collect()).collect()
    } else {
        vec!["<secret>".into()] // one secret over several lines: which line each other text was on is lost
    };
    json!({"from": line, "lines": shown})
}

/// An agent reports a problem. `copies`: the folders of the team's agents, the reporting agent's first.
pub fn report(team: &str, by: &str, copies: &[&str], p: &Value, now: Option<Timestamp>) -> Result<Value, BrainError> {
    const TOOL: &str = "report_finding";
    let title = words(said(TOOL, p, "title")?).join(" ");
    let priority = one_of(TOOL, p, "priority", &PRIORITIES)?;
    let file = said(TOOL, p, "file")?;
    let line = number(TOOL, p, "line")?;
    let explanation = said(TOOL, p, "explanation")?;
    fits("title", &title, MAX_TITLE)?;
    fits("explanation", explanation, MAX_EXPLANATION)?;
    let (inside, found) =
        place(file, copies).ok_or_else(|| BrainError::new(format!("{file} is not a file in this project.")))?;
    let code = found.map_or(Value::Null, |f| code(&f, line));
    let at = now.unwrap_or_else(Timestamp::now).as_millisecond();
    edit(team, |t| {
        let f = json!({"id": t["next"], "title": title, "priority": priority, "file": inside, "line": line,
                       "explanation": explanation, "code": code, "by": by, "at_ms": at, "checks": []});
        t["next"] = json!(t["next"].as_i64().unwrap_or(1) + 1);
        t["findings"].as_array_mut().into_iter().for_each(|all| all.push(f.clone()));
        Ok(f)
    })
}

/// An agent says what it saw when it tried a finding, or its fix, itself.
pub fn check(team: &str, by: &str, p: &Value, now: Option<Timestamp>) -> Result<Value, BrainError> {
    const TOOL: &str = "check_finding";
    let id = number(TOOL, p, "finding")?;
    let result = one_of(TOOL, p, "result", &RESULTS)?;
    let evidence = said(TOOL, p, "evidence")?;
    fits("evidence", evidence, MAX_EVIDENCE)?;
    let at = now.unwrap_or_else(Timestamp::now).as_millisecond();
    let f = edit(team, |t| {
        let f = one(t, id)?;
        // no fix yet, by a task or an earlier check of one: the problem is there, which confirms it
        let untouched =
            f["card"].is_null() && !f["checks"].as_array().into_iter().flatten().any(|c| tried(text(c, "result")));
        let result = if result == "not_fixed" && untouched { "confirmed" } else { result };
        let tried_fix = tried(result);
        if f["by"] == by && !tried_fix {
            return Err(BrainError::new("You found it. Ask a teammate to check it."));
        }
        if tried_fix && card(&tasks::board(team), f).is_some_and(|c| c["role"] == by) {
            return Err(BrainError::new("You fixed it. Ask a teammate to check it."));
        }
        let c = json!({"by": by, "result": result, "evidence": evidence, "at_ms": at});
        f["checks"].as_array_mut().into_iter().for_each(|all| all.push(c.clone()));
        Ok(f.clone())
    })?;
    // the log keeps no agent words: Activity reads the finding's own from here
    let result = f["checks"].as_array().and_then(|c| c.last()).map(|c| &c["result"]);
    crate::live::record(crate::live::Record {
        action: "finding",
        agent: by,
        team: Some(team),
        by: "agent",
        now,
        extra: crate::fixes::obj(json!({"finding": id, "result": result})),
        ..Default::default()
    });
    Ok(f)
}

/// A check of the fix, not of the finding.
fn tried(result: &str) -> bool {
    result == "fixed" || result == "not_fixed"
}

/// The finding with this number, in a team's findings.
fn one(t: &mut Value, id: i64) -> Result<&mut Value, BrainError> {
    let ids: Vec<String> = t["findings"].as_array().into_iter().flatten().map(|f| f["id"].to_string()).collect();
    t["findings"].as_array_mut().into_iter().flatten().find(|f| f["id"] == id).ok_or_else(|| {
        let has = if ids.is_empty() { "none".into() } else { and_list(&ids, usize::MAX) };
        BrainError::new(format!("No finding {id} in this team. Its findings: {has}."))
    })
}

/// The finding's task: its card, while that is on the board. A finished card taken off the board stays its task until
/// the finding opens again, which can then get a new one.
fn card<'a>(board: &'a Value, f: &Value) -> Option<&'a Value> {
    let id = f["card"].as_str()?;
    let c = board["cards"].as_array()?.iter().find(|c| c["id"] == id)?;
    (c["cleared"] != true || state(f, Some(c)) == "fixed").then_some(c)
}

/// The cards of a team's findings.
pub fn cards(team: &str) -> Vec<String> {
    all(team).iter().filter_map(|f| f["card"].as_str().map(String::from)).collect()
}

/// The last agent that tried the fix decides, until the person moves the task to Done; untried, its task does. A check
/// from before the fix was discarded says nothing about the next one.
fn state(f: &Value, card: Option<&Value>) -> &'static str {
    let card = card.unwrap_or(&Value::Null);
    let of_this_fix =
        |c: &&Value| card["discarded_ms"].is_null() || c["at_ms"].as_i64() > card["discarded_ms"].as_i64();
    let checks = f["checks"].as_array().into_iter().flatten();
    let last = checks.filter(of_this_fix).rfind(|c| tried(text(c, "result")));
    let fixed = match last {
        Some(c) => c["result"] == "fixed" || card["closed_ms"].as_i64() >= Some(c["at_ms"].as_i64().unwrap_or(0)),
        None => card["status"] == "review" || card["status"] == "done",
    };
    if f["ignored"] == true {
        "ignored"
    } else if fixed {
        "fixed"
    } else {
        "open"
    }
}

/// What `list_findings` shows an agent.
pub fn listed(team: &str) -> Vec<Value> {
    let keys = ["id", "title", "priority", "file", "line", "explanation", "by", "checks"];
    let board = tasks::board(team);
    let short = |f: &Value| {
        let mut out: Map<String, Value> = keys.iter().map(|k| (k.to_string(), f[*k].clone())).collect();
        out.insert("state".into(), state(f, card(&board, f)).into());
        Value::Object(out)
    };
    all(team).iter().map(short).collect()
}

/// The person sets a finding aside, or takes that back.
pub fn ignore(team: &str, id: i64, on: bool) -> Result<(), BrainError> {
    edit(team, |t| {
        one(t, id)?["ignored"] = json!(on);
        Ok(())
    })
}

/// Makes a finding's task with `add`, which answers the new card. The findings stay locked meanwhile, so one finding
/// never gets two.
pub fn link(team: &str, id: i64, add: impl FnOnce() -> Result<Value, BrainError>) -> Result<Value, BrainError> {
    edit(team, |t| {
        let f = one(t, id)?;
        if card(&tasks::board(team), f).is_some() {
            return Err(BrainError::new("This finding already has a task."));
        }
        let c = add()?;
        if let Some(removed) = f["card"].as_str() {
            tasks::forget_undo(team, removed); // brought back, it would be a second task
        }
        f["card"] = c["id"].clone();
        Ok(c)
    })
}

/// What an agent did, as far as a check's step needs it.
enum Did {
    /// A new turn starts.
    Turn,
    /// The row of the call, and the command it ran.
    Command(usize, String),
    /// The arguments of a recorded `check_finding`, and when.
    Check(Value, i64),
}

/// A session's commands and checks in order. A check that was refused is left out: the agent sent it again.
fn did(rows: &[Map<String, Value>]) -> Vec<Did> {
    let turns: BTreeSet<usize> =
        window::steps(rows).iter().filter(|s| s.what == window::What::Prompt).map(|s| s.row).collect();
    let blocks = |r: &Map<String, Value>| -> Vec<Value> {
        let content = r.get("message").map(|m| m["content"].clone());
        content.and_then(|c| c.as_array().cloned()).unwrap_or_default()
    };
    let refused: BTreeSet<String> = rows
        .iter()
        .flat_map(blocks)
        .filter(|b| b["type"] == "tool_result" && b["is_error"] == true)
        .map(|b| b["tool_use_id"].to_string())
        .collect();
    let (mut out, mut call) = (vec![], 0);
    for (i, r) in rows.iter().enumerate() {
        if turns.contains(&i) {
            out.push(Did::Turn);
        }
        let at = r.get("timestamp").and_then(crate::model::parse_ts).map_or(0, |t| t.as_millisecond());
        for b in blocks(r).iter().filter(|b| b["type"] == "tool_use") {
            match text(b, "name") {
                "Bash" => out.push(Did::Command(i, text(&b["input"], "command").into())),
                n if n.ends_with("__check_finding") && !refused.contains(&b["id"].to_string()) => {
                    out.push(Did::Check(b["input"].clone(), at));
                }
                _ => {}
            }
        }
        // Codex: a call is a script, and each command and tool it ran has a row of its own after it
        let Some(p) = r.get("payload") else { continue };
        let item = &p["item"];
        match (text(p, "type"), text(item, "type")) {
            ("function_call" | "custom_tool_call", _) => call = i,
            ("item_completed", "CommandExecution") => {
                let words: Vec<&str> =
                    item["command"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                let command = match words[..] {
                    [_, "-lc" | "-c", script] => script.to_string(), // run through a shell
                    _ => words.join(" "),
                };
                out.push(Did::Command(call, command));
            }
            ("item_completed", "McpToolCall") if item["tool"] == "check_finding" && item["status"] == "completed" => {
                out.push(Did::Check(item["arguments"].clone(), at));
            }
            _ => {}
        }
    }
    out
}

/// The command an agent ran before a check, from its own log; null when no one command is known to be the check's:
/// none ran in that turn since the check before it, or another check follows with no command between them. `cwd` gives
/// an agent's folder.
pub fn step(
    team: &str,
    id: i64,
    check: usize,
    cwd: impl Fn(&str) -> Option<String>,
    claude_dir: &Path,
    codex_dir: &Path,
) -> Result<Value, BrainError> {
    let mut t = json!({"findings": all(team)});
    let f = one(&mut t, id)?;
    let c = &f["checks"][check];
    let Some(folder) = c["by"].as_str().and_then(cwd) else { return Ok(Value::Null) };
    let since = Timestamp::from_millisecond(f["at_ms"].as_i64().unwrap_or(0)).unwrap_or(Timestamp::UNIX_EPOCH);
    let is_it = |said: &Value| {
        let same = said["result"] == c["result"] || (said["result"] == "not_fixed" && c["result"] == "confirmed"); // see `check`
        said["finding"] == id && same && text(said, "evidence").trim() == text(c, "evidence")
    };
    let mut best: Option<(u64, Value)> = None; // agents that share a folder can use the same words: the nearest in time
    for s in turn::sessions(Path::new(&quiet::real(&folder)), since, claude_dir, codex_dir) {
        let rows = turn::rows(&[&s]);
        let did = did(&rows);
        let mut last = None;
        for (i, d) in did.iter().enumerate() {
            match d {
                Did::Turn => last = None,
                Did::Command(row, command) => last = Some((*row, command)),
                Did::Check(said, at) => {
                    let ran = last.take().filter(|_| !matches!(did.get(i + 1), Some(Did::Check(..))));
                    let away = at.abs_diff(c["at_ms"].as_i64().unwrap_or(0));
                    if is_it(said) && best.as_ref().is_none_or(|b| away < b.0) {
                        best = Some((
                            away,
                            ran.map_or(Value::Null, |(row, command)| ran_as(&rows, s.source, row, command)),
                        ));
                    }
                }
            }
        }
    }
    Ok(best.map_or(Value::Null, |b| b.1))
}

/// A command as the app shows it, without its secrets.
fn ran_as(rows: &[Map<String, Value>], source: &str, row: usize, command: &str) -> Value {
    let mut out = note::step(rows, source, row);
    let Some(n) = turn::step_number(rows, row).filter(|_| out["title"].is_string()) else { return Value::Null };
    out["step"] = json!(n);
    out["program"] = json!(scrub_secrets(&crate::shell::program(command).unwrap_or_default()));
    out["command"] = json!(scrub_secrets(command));
    out
}

/// When the work done in this copy last changed each of these files, in seconds: an edit not committed yet, or a commit
/// made here. A merge or a checkout that brought a change in doesn't count. A container agent's copy tells no commits.
fn last_changed(cwd: &str, files: &[&str]) -> BTreeMap<String, i64> {
    let paths: Vec<String> = files.iter().map(|f| format!(":(literal){f}")).collect();
    let git = |args: &[&str]| {
        let args: Vec<&str> = args.iter().copied().chain(["--"]).chain(paths.iter().map(String::as_str)).collect();
        let out = crate::worktree::git(cwd, &args).ok().filter(|o| o.status.success());
        out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
    };
    let mut changed: BTreeMap<String, i64> = BTreeMap::new();
    let mut note = |file: &str, at: i64| {
        let last = changed.entry(file.to_string()).or_insert(at);
        *last = at.max(*last);
    };
    let edited = git(&["diff", "--name-only", "--relative", "-z", "HEAD"]) + &git(&["ls-files", "--others", "-z"]);
    for f in edited.split('\0').filter(|f| !f.is_empty()) {
        let at = std::fs::metadata(Path::new(cwd).join(f)).and_then(|m| m.modified()).ok();
        if let Some(at) = at.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()) {
            note(f, i64::try_from(at.as_secs()).unwrap_or(0));
        }
    }
    let mut commit = None; // the copy's own log of what it did, each commit followed by its files
    for l in git(&["log", "-g", "--name-only", "--relative", "--format=%x01%ct %gs"]).lines() {
        if let Some((at, did)) = l.strip_prefix('\u{1}').and_then(|l| l.split_once(' ')) {
            commit = at.parse().ok().filter(|_| did.starts_with("commit") && !did.starts_with("commit (merge)"));
        } else if let Some(at) = commit.filter(|_| !l.is_empty()) {
            note(l, at);
        }
    }
    changed
}

/// Gives each open finding without a task its `fixer`, the running agent to fix it; null when none can edit files. First
/// the one that last changed the file, then the one that found the problem, then a free one.
fn choose_fixers(findings: &mut [Value], panes: &[Value], rows: &[Value]) {
    let can = |p: &&Value| {
        p["live"] == true && p["reachable"] != false && p["edits"] != false && p["state"] != crate::panes::EXITED
    };
    let editors: Vec<&Value> = panes.iter().filter(can).collect();
    let mut open: Vec<&mut Value> =
        findings.iter_mut().filter(|f| f["state"] == "open" && f["task"].is_null()).collect();
    let files: BTreeSet<String> = open.iter().map(|f| text(f, "file").to_string()).collect();
    let files: Vec<&str> = files.iter().map(String::as_str).collect();
    let changed = |p: &&Value| {
        let cwd = rows.iter().find(|r| r["address"] == p["address"]).map_or("", |r| text(r, "cwd"));
        // in a folder that agents share, whose change it was is not known
        let shared = rows.iter().filter(|r| r["state"] == "live" && text(r, "cwd") == cwd).count() > 1;
        if cwd.is_empty() || shared || files.is_empty() || editors.len() < 2 {
            return BTreeMap::new();
        }
        last_changed(cwd, &files)
    };
    let changed: Vec<BTreeMap<String, i64>> = editors.iter().map(changed).collect();
    for f in &mut open {
        let best = editors.iter().zip(&changed).min_by_key(|(p, changed)| {
            let last = changed.get(text(f, "file"));
            (std::cmp::Reverse(last), p["role"] != f["by"], p["state"] != crate::panes::IDLE)
        });
        f["fixer"] = best.map_or(Value::Null, |(p, _)| p["role"].clone());
    }
}

impl Board {
    /// The Findings page: each finding with its task as it is now, and whether the team changed any file.
    pub fn findings(&self, team: &str) -> Result<Value, BrainError> {
        let (built, rows, _) = self.brain.one_view(|| self.brain.built(team, Timestamp::now()));
        let panes = built["panes"].as_array().cloned().unwrap_or_default();
        self.finished_to_review(team, &panes); // a commit counts though nobody opened the Board
        let (board, rows) = (tasks::board(team), crate::panes::current_run(&rows));
        let running =
            |role: &Value| panes.iter().any(|p| p["role"] == *role && p["live"] == true && p["reachable"] != false);
        let has = |r: &&Value, file: &str| {
            r["state"] == "live"
                && r["cwd"].as_str().is_some_and(|c| !c.is_empty() && Path::new(c).join(file).is_file())
        };
        let shown = |mut f: Value| {
            let card = card(&board, &f);
            let task = card.map(|c| {
                let mut told = tasks::told(team, c, running(&c["role"]));
                let row = rows.iter().find(|r| r["state"] == "live" && r["labels"][team::ROLE] == c["role"]);
                if told == tasks::Told::NotRunning && row.is_some_and(|r| team::brief_to_come(&self.rt, r).is_none()) {
                    told = tasks::Told::NoBrief;
                }
                json!({"id": c["id"], "status": c["status"], "role": c["role"], "told": told,
                       "told_ms": c["told_ms"], "finished_ms": c["finished_ms"], "closed_ms": c["closed_ms"],
                       "merged": c["merge"].is_string(), "discarded_ms": c["discarded_ms"]})
            });
            let state = state(&f, card);
            let holders = rows.iter().filter(|r| has(r, text(&f, "file")));
            let holder = holders.min_by_key(|r| r["labels"][team::ROLE] != f["by"]); // the finder first
            let address = holder.map(|r| r["address"].clone());
            (f["task"], f["state"], f["address"]) = (json!(task), json!(state), json!(address));
            f.as_object_mut().into_iter().for_each(|o| o.retain(|k, _| k != "card" && k != "ignored"));
            f
        };
        let mut findings: Vec<Value> = all(team).into_iter().map(shown).collect();
        choose_fixers(&mut findings, &panes, &rows);
        Ok(json!({"findings": findings, "files_changed": self.files_changed(team, &panes, &rows)}))
    }

    /// Whether the team changed a file in this run; None while an agent works, and when that can't be known.
    fn files_changed(&self, team: &str, panes: &[Value], rows: &[Value]) -> Option<bool> {
        let finished = |p: &Value| p["state"] == crate::panes::IDLE || p["state"] == crate::panes::EXITED;
        if panes.is_empty() || !panes.iter().all(finished) {
            return None;
        }
        let run = rows.iter().filter_map(|r| r["labels"][team::RUN].as_str()?.parse::<i64>().ok()).max();
        let start = run.or_else(|| rows.iter().filter_map(|r| r["created_ms"].as_i64()).min())?;
        let since = |e: &Value| crate::model::parse_ts(&e["at"]).is_some_and(|t| t.as_millisecond() >= start);
        let merged = |e: &Value| e["team"] == team && e["action"] == "merge" && since(e);
        if crate::activity::entries(None, None).iter().any(merged)
            || self.reviews.waiting().iter().any(|w| w["team"] == team)
        {
            return Some(true);
        }
        let mut known = true;
        for p in panes {
            let row = rows.iter().find(|r| r["address"] == p["address"]);
            match crate::review::status(row.map_or("", |r| text(r, "cwd"))) {
                Some(true) => return Some(true),
                clean => known &= clean.is_some(),
            }
            known &= p["edits"] == false || self.never_moved(team, text(p, "role"), start);
        }
        known.then_some(false)
    }

    /// Whether the agent's branch is where it was at `start`. One that moved and is not ahead was merged outside
    /// Assieme, or only took in its base: which of them is not known.
    fn never_moved(&self, team: &str, role: &str, start: i64) -> bool {
        let Ok((project, _, branch, _)) = self.reviews.worktree(team, role) else { return false };
        let args = ["reflog", "show", "--date=unix", "--format=%gd", &format!("refs/heads/{branch}")];
        let Ok(out) = crate::worktree::git(&project, &args) else { return false };
        let log = String::from_utf8_lossy(&out.stdout);
        let time = |l: &str| l.rsplit_once("@{")?.1.strip_suffix('}')?.parse::<i64>().ok();
        let moves: Vec<i64> = log.lines().filter_map(time).collect(); // newest first; the last made the branch
        moves.split_last().is_some_and(|(_, later)| later.iter().all(|s| *s < start / 1000))
    }

    /// The command an agent ran before its `check`th check of a finding.
    pub fn finding_step(&self, team: &str, id: i64, check: usize) -> Result<Value, BrainError> {
        let label = BTreeMap::from([(team::TEAM.to_string(), team.to_string())]);
        let rows = self.rt.list(&label, true).unwrap_or_default();
        let cwd = |role: &str| {
            let mine = rows.iter().filter(|r| r["labels"][team::ROLE] == role);
            mine.max_by_key(|r| r["created_ms"].as_i64())?["cwd"].as_str().map(String::from)
        };
        let home = PathBuf::from(crate::rules::home());
        step(team, id, check, cwd, &home.join(".claude/projects"), &home.join(".codex/sessions"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::team;
    use crate::testkit::{ENV, FakeCore, Scratch, Temp, scratch};

    /// The copies of reviewer and builder; `auth/login.py` (45 lines) is in both.
    fn copies(s: &Scratch) -> [String; 2] {
        ["reviewer", "builder"].map(|name| {
            let dir = s.dir.join(name);
            std::fs::create_dir_all(dir.join("auth")).unwrap();
            let text: String = (1..=45).map(|n| format!("line {n}\n")).collect();
            std::fs::write(dir.join("auth/login.py"), text).unwrap();
            dir.to_string_lossy().into_owned()
        })
    }

    fn found(file: &str, line: i64) -> Value {
        json!({"title": "The password is logged", "priority": "high", "file": file, "line": line, "explanation": "Anyone who reads the log has it."})
    }

    fn send(copies: &[String; 2], p: &Value) -> Result<Value, BrainError> {
        report("crew", "reviewer", &[&copies[0], &copies[1]], p, None)
    }

    #[test]
    fn a_missing_field_is_named() {
        let s = scratch("findings-fields");
        let c = copies(&s);
        let without = |p: &Value, k: &str, v: Value| {
            let mut p = p.clone();
            p[k] = v;
            p
        };
        let good = found("auth/login.py", 42);
        let mut bad: Vec<(&str, Value)> =
            vec![("priority", json!("urgent")), ("line", json!(0)), ("title", json!("  "))];
        bad.extend(["title", "priority", "file", "line", "explanation"].map(|k| (k, Value::Null)));
        for (k, v) in bad {
            let e = send(&c, &without(&good, k, v)).unwrap_err().message;
            assert_eq!(e, format!("report_finding needs {k}. Send the call again with every field."));
        }
        send(&c, &good).unwrap();
        let good = json!({"finding": 1, "result": "confirmed", "evidence": "The log shows it."});
        let mut bad: Vec<(&str, Value)> = vec![("result", json!("maybe"))];
        bad.extend(["finding", "result", "evidence"].map(|k| (k, Value::Null)));
        for (k, v) in bad {
            let e = check("crew", "builder", &without(&good, k, v), None).unwrap_err().message;
            assert_eq!(e, format!("check_finding needs {k}. Send the call again with every field."));
        }
        assert_eq!(all("crew").len(), 1);
        assert_eq!(all("crew")[0]["checks"], json!([]));
    }

    #[test]
    fn a_long_text_is_refused_with_its_limit() {
        let s = scratch("findings-limits");
        let c = copies(&s);
        let mut p = found("auth/login.py", 42);
        (p["title"], p["explanation"]) = (json!("é".repeat(115)), json!("x".repeat(500)));
        send(&c, &p).unwrap();
        for (k, limit) in [("title", 115), ("explanation", 500)] {
            let mut p = p.clone();
            p[k] = json!("x".repeat(limit + 1));
            let e = send(&c, &p).unwrap_err().message;
            assert!(e.contains(k) && e.contains(&format!("{limit} characters")), "{e}");
        }
        let check = |n: usize| {
            check("crew", "builder", &json!({"finding": 1, "result": "confirmed", "evidence": "x".repeat(n)}), None)
        };
        check(300).unwrap();
        assert!(check(301).unwrap_err().message.contains("300 characters"));
    }

    #[test]
    fn a_finding_keeps_its_place_and_code() {
        let s = scratch("findings-code");
        let c = copies(&s);
        let f = send(&c, &found("auth/login.py", 42)).unwrap();
        assert_eq!((&f["file"], &f["line"], &f["by"]), (&json!("auth/login.py"), &json!(42), &json!("reviewer")));
        assert_eq!(f["code"], json!({"from": 42, "lines": ["line 42", "line 43", "line 44", "line 45"]}));
        assert_eq!(send(&c, &found("auth/login.py", 46)).unwrap()["code"], Value::Null);
        let f = send(&c, &found(&format!("{}/auth/login.py", c[0]), 45)).unwrap();
        assert_eq!((&f["file"], &f["code"]["lines"]), (&json!("auth/login.py"), &json!(["line 45"])));
        assert_eq!(all("crew").last(), Some(&f));
        assert!(all("other").is_empty());
    }

    #[test]
    fn a_findings_code_holds_no_secret() {
        let s = scratch("findings-secret");
        let c = copies(&s);
        let key = "-----BEGIN PRIVATE KEY-----\nMIIabc\nMIIdef\nMIIghi\nMIIjkl\n-----END PRIVATE KEY-----\n";
        std::fs::write(s.dir.join("reviewer/env"), format!("PORT=80\nAPI_KEY=hunter2hunter2\n{key}DEBUG=1\n")).unwrap();
        for line in 1..=8 {
            let code = send(&c, &found("env", line)).unwrap()["code"].to_string();
            assert!(!code.contains("hunter2") && !code.contains("MII"), "line {line}: {code}");
        }
        assert_eq!(send(&c, &found("env", 9)).unwrap()["code"]["lines"], json!(["DEBUG=1"]));
    }

    #[test]
    fn a_path_outside_the_team_is_refused() {
        let s = scratch("findings-outside");
        let c = copies(&s);
        std::fs::write(s.dir.join("private"), "secret\n").unwrap();
        let link = |to: &str, name: &str| std::os::unix::fs::symlink(s.dir.join(to), s.dir.join("reviewer").join(name));
        link("private", "notes.txt").unwrap();
        link("not-there-yet", "later.txt").unwrap();
        link("", "up").unwrap();
        let elsewhere = s.dir.join("private").to_string_lossy().into_owned();
        for file in [
            "../../.ssh/config",
            "../private",
            "no-such-folder/../../private",
            "~/.ssh/config",
            &elsewhere,
            "notes.txt",
            "later.txt",
            "up/private",
            "auth",
        ] {
            let e = send(&c, &found(file, 1)).unwrap_err().message;
            assert_eq!(e, format!("{file} is not a file in this project."));
        }
        assert!(all("crew").is_empty());
    }

    #[test]
    fn a_file_only_a_teammate_has_is_kept() {
        let s = scratch("findings-teammate");
        let c = copies(&s);
        std::fs::create_dir_all(s.dir.join("builder/src")).unwrap();
        std::fs::write(s.dir.join("builder/src/new.py"), "one\ntwo\n").unwrap();
        for file in ["src/new.py", &format!("{}/src/new.py", c[1])] {
            let f = send(&c, &found(file, 2)).unwrap();
            assert_eq!((&f["file"], &f["code"]["lines"]), (&json!("src/new.py"), &json!(["two"])));
        }
        let f = send(&c, &found("src/gone.py", 2)).unwrap();
        assert_eq!((&f["file"], &f["code"]), (&json!("src/gone.py"), &Value::Null));
    }

    /// An agent that works in the project's own folder: its teammates' copies are inside that folder.
    #[test]
    fn a_copy_inside_the_project_is_the_teammates() {
        let s = scratch("findings-nested");
        let copy = s.dir.join("proj/.assieme/worktrees/builder");
        std::fs::create_dir_all(&copy).unwrap();
        std::fs::write(copy.join("new.py"), "one\n").unwrap();
        let (project, copy) = (s.dir.join("proj").to_string_lossy().into_owned(), copy.to_string_lossy().into_owned());
        for file in [".assieme/worktrees/builder/new.py", &format!("{copy}/new.py"), "new.py"] {
            let f = report("crew", "reviewer", &[&project, &copy], &found(file, 1), None).unwrap();
            assert_eq!((&f["file"], &f["code"]["lines"]), (&json!("new.py"), &json!(["one"])));
        }
    }

    #[test]
    fn another_agent_confirms() {
        let s = scratch("findings-check");
        let c = copies(&s);
        report("crew", "builder", &[&c[1]], &found("auth/login.py", 42), None).unwrap();
        let say = |by: &str, id: i64, result: &str| {
            check("crew", by, &json!({"finding": id, "result": result, "evidence": "I ran it."}), None)
        };
        for result in ["confirmed", "not_reproduced"] {
            let e = say("builder", 1, result).unwrap_err().message;
            assert_eq!(e, "You found it. Ask a teammate to check it.");
        }
        say("reviewer", 1, "confirmed").unwrap();
        assert_eq!(listed("crew")[0]["state"], "open");
        let f = say("reviewer", 1, "fixed").unwrap();
        let checks: Vec<_> = f["checks"].as_array().unwrap().iter().map(|c| (&c["by"], &c["result"])).collect();
        assert_eq!(checks, [(&json!("reviewer"), &json!("confirmed")), (&json!("reviewer"), &json!("fixed"))]);
        assert_eq!((&f["checks"][0]["evidence"], f["checks"][0]["at_ms"].is_i64()), (&json!("I ran it."), true));
        assert_eq!(listed("crew")[0]["state"], "fixed");
        say("reviewer", 1, "not_fixed").unwrap();
        assert_eq!(listed("crew")[0]["state"], "open");
        report("crew", "builder", &[&c[1]], &found("auth/login.py", 1), None).unwrap();
        let e = say("reviewer", 9, "confirmed").unwrap_err().message;
        assert!(e.contains('9') && e.contains("1 and 2"), "{e}");
    }

    /// The log says who checked which finding, not what the agent saw.
    #[test]
    fn a_check_is_one_row_in_activity_without_its_evidence() {
        let s = scratch("findings-row");
        let c = copies(&s);
        let rows = || crate::live::recent_actions(None, 0);
        report("crew", "builder", &[&c[1]], &found("auth/login.py", 42), None).unwrap();
        let p = |result: &str| json!({"finding": 1, "result": result, "evidence": "500 wrong passwords"});
        check("crew", "builder", &p("confirmed"), None).unwrap_err();
        assert!(rows().is_empty(), "a refused check: {:?}", rows());
        // without a fix yet it confirms the finding
        check("crew", "reviewer", &p("not_fixed"), None).unwrap();
        let logged = rows();
        assert_eq!(logged.len(), 1, "{logged:?}");
        let r = &logged[0];
        assert_eq!((&r["action"], &r["agent"], &r["by"]), (&json!("finding"), &json!("reviewer"), &json!("agent")));
        assert_eq!((&r["finding"], &r["result"], &r["team"]), (&json!(1), &json!("confirmed"), &json!("crew")));
        assert!(!r.to_string().contains("passwords"), "{r}");
        let shown = crate::activity::list_rows(Some("crew"), "all", None, None)["rows"][0].clone();
        assert_eq!(shown["finding"]["title"], listed("crew")[0]["title"], "{shown}");
    }

    #[test]
    fn a_new_team_has_no_old_findings() {
        let s = scratch("findings-fresh");
        let c = copies(&s);
        let p = found("auth/login.py", 42);
        send(&c, &p).unwrap();
        report("other", "reviewer", &[&c[0]], &p, None).unwrap();
        fresh("crew");
        assert!(all("crew").is_empty());
        assert_eq!(all("other").len(), 1);
        assert_eq!(send(&c, &p).unwrap()["id"], 1);
    }

    #[test]
    fn two_agents_report_at_once() {
        let s = scratch("findings-race");
        let c = copies(&s);
        std::thread::scope(|t| {
            for _ in 0..2 {
                t.spawn(|| (0..10).for_each(|_| drop(send(&c, &found("auth/login.py", 1)).unwrap())));
            }
        });
        let ids: Vec<i64> = all("crew").iter().filter_map(|f| f["id"].as_i64()).collect();
        assert_eq!(ids, (1..=20).collect::<Vec<_>>());
    }

    /// Team "crew": an idle builder and a reviewer that only reads, each in its own copy. `row`: more terminal fields.
    struct Crew {
        board: crate::tasks::Board,
        core: FakeCore,
        rows: Vec<Value>,
        tmp: Temp,
        project: PathBuf,
        _env: std::sync::MutexGuard<'static, ()>,
    }

    const STARTED: i64 = 1000;

    fn git(dir: &Path, args: &[&str]) -> String {
        let user = ["-c", "user.name=t", "-c", "user.email=t@t"];
        let o = std::process::Command::new("git").arg("-C").arg(dir).args(user).args(args).output().unwrap();
        assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8_lossy(&o.stdout).trim().to_string()
    }

    fn crew() -> Crew {
        let _env = lock(&ENV);
        let tmp = Temp::new();
        // SAFETY: the Crew holds ENV
        unsafe { std::env::set_var("XDG_STATE_HOME", tmp.state()) };
        let project = tmp.git_repo("proj");
        let role = |name: &str, checkout: &str| json!({"name": name, "agent": "claude", "job": name, "kind": name, "checkout": checkout});
        let (roles, teams) = ([role("builder", "branch"), role("reviewer", "read-only")], crate::newteam::teams_dir());
        crate::newteam::save(project.to_str().unwrap(), &roles, &Map::new(), "crew", &teams, None).unwrap();
        let row = |name: &str, branch: &[&str]| {
            let copy = project.join(".assieme/worktrees").join(name);
            let copy = copy.to_str().unwrap();
            git(&project, &[&["worktree", "add", "-q"], branch, &[copy]].concat());
            json!({"address": format!("t-{name}"), "state": "live", "status": {"state": "idle"}, "cwd": copy, "created_ms": STARTED,
                   "argv": ["claude"], "labels": {team::TEAM: "crew", team::ROLE: name, team::BRIEFED: "1", team::RUN: STARTED.to_string()}})
        };
        let rows = vec![row("builder", &["-b", "assieme/crew/builder"]), row("reviewer", &["--detach"])];
        let sock = tmp.0.join("core.sock");
        let screen = json!({"text": format!("{0}\n❯ \n{0}\n", "─".repeat(100))});
        let core = FakeCore::start(
            &sock,
            [("terminal.list", json!({"terminals": rows})), ("terminal.read", screen), ("terminal.send", json!({}))]
                .into(),
        );
        let rt = Runtime::new("t", Some(sock));
        let starter = Arc::new(crate::newteam::Starter::new(rt.clone(), teams.clone(), Box::new(Default::default)));
        let answers = Arc::new(crate::answers::Answers::new());
        let brain = Brain::new(tmp.0.join("claude"), tmp.0.join("codex"), rt.clone(), starter, answers);
        let reviews = Arc::new(Review::new(rt.clone(), teams));
        let board = crate::tasks::Board { brain: Arc::new(brain), reviews, me: Box::new(|_| None), rt };
        Crew { board, core, rows, tmp, project, _env }
    }

    impl Crew {
        fn copy(&self, role: &str) -> PathBuf {
            self.project.join(".assieme/worktrees").join(role)
        }

        fn found(&self) {
            report("crew", "reviewer", &[self.copy("reviewer").to_str().unwrap()], &found("README", 1), None).unwrap();
        }

        fn list(&self) -> Value {
            self.board.findings("crew").unwrap()
        }

        /// The first finding's task, as a new card for builder.
        fn task(&self) -> Result<Value, BrainError> {
            self.board.add_new("crew", "Fix: The password is logged", Some("builder"), "", &json!(1))
        }

        /// One terminal of the crew, changed.
        fn terminal(&self, i: usize, change: impl FnOnce(&mut Value)) {
            let mut rows = self.rows.clone();
            change(&mut rows[i]);
            self.core.answer("terminal.list", json!({"terminals": rows}));
        }
    }

    fn at(ms: i64) -> Option<Timestamp> {
        Some(Timestamp::from_millisecond(ms).unwrap())
    }

    fn says(by: &str, result: &str, ms: i64) -> Result<Value, BrainError> {
        check("crew", by, &json!({"finding": 1, "result": result, "evidence": "I ran it."}), at(ms))
    }

    #[test]
    fn a_findings_state_comes_from_its_card() {
        let c = crew();
        let one = || c.list()["findings"][0].clone();
        let state = |want: &str| {
            let f = one();
            assert_eq!(f["state"], want, "{f}");
            assert_eq!(listed("crew")[0]["state"], want, "an agent reads another state");
        };
        let go = |status: &str| crate::tasks::r#move("crew", "1", status, None, false, None).unwrap();
        let now = Timestamp::now().as_millisecond();
        c.found();
        state("open");
        assert_eq!(one()["task"], Value::Null);
        assert_eq!(one()["address"], "t-reviewer");
        c.task().unwrap();
        let task = one()["task"].clone();
        assert_eq!((&task["id"], &task["status"], &task["role"]), (&json!("1"), &json!("todo"), &json!("builder")));
        assert_eq!((&task["told"], task["told_ms"].is_i64()), (&json!("now"), true), "{task}");
        assert_eq!((&task["finished_ms"], &task["closed_ms"]), (&Value::Null, &Value::Null));
        for (status, want) in [("todo", "open"), ("doing", "open"), ("review", "fixed"), ("done", "fixed")] {
            go(status);
            state(want);
        }
        assert!(one()["task"]["finished_ms"].is_i64());
        says("reviewer", "not_fixed", now - 9000).unwrap();
        for status in ["todo", "doing", "review", "done"] {
            go(status);
            state("open");
        }
        go("doing");
        says("reviewer", "fixed", now - 8000).unwrap();
        go("review");
        state("fixed");
        crate::tasks::merged("crew", "builder", "main", "m1", None);
        state("fixed");
        go("review");
        says("reviewer", "not_fixed", now - 7000).unwrap();
        crate::tasks::merged("crew", "builder", "main", "m2", None);
        state("open");
        go("review");
        c.board.r#move("crew", "1", "done").unwrap(); // the person's word
        assert!(one()["task"]["closed_ms"].is_i64());
        state("fixed");
        says("reviewer", "not_fixed", now + 60_000).unwrap();
        state("open");
        ignore("crew", 1, true).unwrap();
        state("ignored");
        ignore("crew", 1, false).unwrap();
        state("open");
        c.board.remove("crew", "1").unwrap();
        assert_eq!(one()["task"], Value::Null, "open again, it can get a new task");
        c.board.undo("crew", "1").unwrap();
        assert_eq!(one()["task"]["id"], "1");
        says("reviewer", "fixed", now + 61_000).unwrap();
        c.board.remove("crew", "1").unwrap();
        assert_eq!(one()["task"]["id"], "1", "a finished card taken off the board leaves its finding fixed");
        state("fixed");
        c.board.undo("crew", "1").unwrap();
        go("doing");
        c.board.remove("crew", "1").unwrap();
        assert_eq!(one()["task"], Value::Null);
        c.board.undo("crew", "1").unwrap();
        assert_eq!(one()["task"]["id"], "1");
        assert!(ignore("crew", 9, true).unwrap_err().message.contains("No finding 9"));
    }

    /// The state, card status and `discarded_ms` of the first finding.
    fn stands(c: &Crew) -> (Value, Value, Value) {
        let f = c.list()["findings"][0].clone();
        (f["state"].clone(), f["task"]["status"].clone(), f["task"]["discarded_ms"].clone())
    }

    fn go(status: &str, ms: i64) {
        crate::tasks::r#move("crew", "1", status, None, false, at(ms)).unwrap();
    }

    fn discard(undo: &str, ms: i64) {
        crate::tasks::discarded("crew", "builder", Some(undo), &cards("crew"), at(ms));
    }

    #[test]
    fn a_discarded_fix_opens_its_finding_until_it_is_fixed_again() {
        let c = crew();
        c.found();
        c.task().unwrap(); // card 1, builder's
        go("review", 5);
        says("reviewer", "fixed", 10).unwrap();
        assert_eq!(stands(&c), (json!("fixed"), json!("review"), Value::Null));
        discard("u1", 20);
        assert_eq!(stands(&c), (json!("open"), json!("todo"), json!(20)));
        assert_eq!(listed("crew")[0]["state"], "open", "an agent reads another state");
        crate::tasks::undiscarded("crew", "u1", at(30));
        assert_eq!(stands(&c), (json!("fixed"), json!("review"), Value::Null));

        // fixed once more, by a new commit
        discard("u2", 40);
        go("doing", 50);
        assert_eq!(stands(&c), (json!("open"), json!("doing"), json!(40)));
        go("review", 60);
        assert_eq!(stands(&c).0, "fixed", "its card says so: the checks were of the discarded fix");
        says("reviewer", "not_fixed", 70).unwrap();
        assert_eq!(stands(&c).0, "open");
        // discarded a second time: the undo brings back the second fix, not the first one's checks
        go("review", 71);
        discard("u3", 80);
        crate::tasks::undiscarded("crew", "u3", at(90));
        assert_eq!(stands(&c), (json!("open"), json!("review"), json!(40)));

        ignore("crew", 1, true).unwrap();
        discard("u4", 100);
        assert_eq!(stands(&c).0, "ignored");
    }

    #[test]
    fn a_fix_in_done_opens_again_only_when_it_was_never_merged() {
        let c = crew();
        c.found();
        c.task().unwrap();
        let merged = || c.list()["findings"][0]["task"]["merged"].clone();
        c.board.r#move("crew", "1", "done").unwrap(); // the person's word, before any merge
        let before = c.list()["findings"][0]["task"].clone();
        assert_eq!(merged(), false);
        discard("u1", 20);
        assert_eq!(stands(&c), (json!("open"), json!("todo"), json!(20)));
        crate::tasks::undiscarded("crew", "u1", at(30));
        assert_eq!(c.list()["findings"][0]["task"], before, "with when it was finished and closed");

        crate::tasks::merged("crew", "builder", "main", "m1", at(40));
        assert_eq!(merged(), true);
        assert_eq!(crate::tasks::board("crew")["cards"][0]["said"], "", "its words stay");
        discard("u2", 50); // builder's next work
        assert_eq!((stands(&c).0, merged()), (json!("fixed"), json!(true)));
        c.board.r#move("crew", "1", "done").unwrap(); // said again: still merged
        discard("u3", 60);
        assert_eq!((stands(&c).0, merged()), (json!("fixed"), json!(true)));

        // the merge after it is undone: this fix is still in main
        crate::tasks::merged("crew", "builder", "main", "m2", at(70));
        crate::tasks::unmerged("crew", "m2", at(80));
        assert_eq!(merged(), true);
        crate::tasks::unmerged("crew", "m1", at(90));
        assert_eq!((stands(&c).1, merged()), (json!("done"), json!(false)));
    }

    #[test]
    fn a_card_changed_after_the_discard_is_left_alone_by_the_undo() {
        let c = crew();
        c.found();
        c.task().unwrap();
        for (undo, change) in [("u1", "moved"), ("u2", "given")] {
            go("review", 5);
            discard(undo, 20);
            match change {
                "moved" => go("todo", 25),
                _ => drop(c.board.assign("crew", "1", None).unwrap()),
            }
            crate::tasks::undiscarded("crew", undo, at(30));
            assert_eq!(stands(&c).1, "todo", "{change}");
        }
        // one that can't be undone is discarded all the same
        crate::tasks::add("crew", "Another", Some("builder"), "you", at(40)).unwrap();
        crate::tasks::r#move("crew", "2", "review", None, false, at(41)).unwrap();
        crate::tasks::discarded("crew", "builder", None, &[], at(50));
        assert_eq!(crate::tasks::board("crew")["cards"][1]["status"], "todo");
    }

    #[test]
    fn the_fixer_last_changed_the_file_or_found_it_or_is_free() {
        let c = crew();
        c.found(); // by reviewer, which only reads
        let fixer = |why: &str, want: Value| assert_eq!(c.list()["findings"][0]["fixer"], want, "{why}");
        fixer("the only one that edits", json!("builder"));

        let helper = c.copy("helper");
        git(&c.project, &["worktree", "add", "-q", "-b", "assieme/crew/helper", helper.to_str().unwrap()]);
        let states = |builder: &str, helper_is: &str| {
            let mut rows = c.rows.clone();
            rows[0]["status"]["state"] = json!(builder);
            let mut row = rows[0].clone();
            (row["address"], row["cwd"], row["labels"][team::ROLE]) =
                (json!("t-helper"), json!(helper), json!("helper"));
            row["status"]["state"] = json!(helper_is);
            rows.push(row);
            c.core.answer("terminal.list", json!({"terminals": rows}));
        };
        states("working", "idle");
        fixer("a free one before a busy one", json!("helper"));
        states("idle", "working");
        fixer("the free one is builder", json!("builder"));

        let edit = |copy: &Path, text: &str, at: u64| {
            std::fs::write(copy.join("README"), text).unwrap();
            let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(at);
            std::fs::File::options().write(true).open(copy.join("README")).unwrap().set_modified(at).unwrap();
        };
        edit(&helper, "helper's\n", 1000);
        fixer("it has an edit to the file, though it is busy", json!("helper"));
        edit(&c.copy("builder"), "builder's\n", 2000);
        fixer("a later edit", json!("builder"));
        git(&c.copy("builder"), &["checkout", "-q", "README"]);
        git(&helper, &["commit", "-qam", "helper's"]);
        states("idle", "working");
        fixer("a commit", json!("helper"));
        git(&c.copy("builder"), &["merge", "-q", "assieme/crew/helper"]);
        fixer("a merge brings the change in, and is not builder's", json!("helper"));

        c.board.add_new("crew", "Fix it", Some("helper"), "", &json!(1)).unwrap();
        fixer("it has a task", Value::Null);
        c.board.remove("crew", "1").unwrap();
        c.terminal(0, |r| r["state"] = json!("finished"));
        fixer("nobody that runs can edit", Value::Null);
    }

    #[test]
    fn the_finder_fixes_a_file_nobody_changed() {
        let c = crew();
        let helper = c.copy("helper");
        git(&c.project, &["worktree", "add", "-q", "-b", "assieme/crew/helper", helper.to_str().unwrap()]);
        let mut rows = c.rows.clone();
        let mut row = rows[0].clone();
        (row["address"], row["cwd"], row["labels"][team::ROLE]) = (json!("t-helper"), json!(helper), json!("helper"));
        row["status"]["state"] = json!("working");
        rows.push(row);
        c.core.answer("terminal.list", json!({"terminals": rows}));
        report("crew", "helper", &[helper.to_str().unwrap()], &found("README", 1), None).unwrap();
        assert_eq!(c.list()["findings"][0]["fixer"], "helper", "it found it, though builder is free");
    }

    /// A finding nobody confirmed fixed is open again once its card is removed.
    #[test]
    fn a_findings_removed_card_leaves_it_open() {
        let c = crew();
        c.found();
        c.task().unwrap();
        crate::tasks::r#move("crew", "1", "review", None, false, None).unwrap();
        assert_eq!(c.list()["findings"][0]["state"], "fixed");
        c.board.remove("crew", "1").unwrap();
        let f = c.list()["findings"][0].clone();
        assert_eq!((&f["state"], &f["task"]), (&json!("open"), &Value::Null));
    }

    #[test]
    fn one_finding_has_one_task() {
        let c = crew();
        c.found();
        let cards = || crate::tasks::board("crew")["cards"].as_array().unwrap().len();
        let made: Vec<_> = std::thread::scope(|t| {
            let both = [(); 2].map(|()| t.spawn(|| c.task()));
            both.into_iter().map(|h| h.join().unwrap()).collect()
        });
        assert_eq!(made.iter().filter(|r| r.is_ok()).count(), 1, "{made:?}");
        assert_eq!(c.task().unwrap_err().message, "This finding already has a task.");
        assert_eq!(cards(), 1);
        c.board.remove("crew", "1").unwrap();
        assert_eq!(c.task().unwrap()["card"]["id"], "2");
        assert!(c.board.undo("crew", "1").is_err(), "the removed task would be its second");
        assert_eq!(cards(), 1);
        let unknown = c.board.add_new("crew", "Fix it", None, "", &json!(9)).unwrap_err().message;
        assert!(unknown.contains("No finding 9"), "{unknown}");
        assert!(c.board.add_new("crew", "Fix it", None, "", &json!("1")).is_err());
        assert!(c.board.add_new("crew", " ", None, "", &json!(1)).is_err());
        assert_eq!(cards(), 1);
    }

    #[test]
    fn a_commit_shows_without_the_board() {
        let c = crew();
        c.found();
        c.task().unwrap();
        assert_eq!(c.list()["findings"][0]["state"], "open");
        git(&c.copy("builder"), &["commit", "-q", "--allow-empty", "-m", "fix"]);
        let f = c.list()["findings"][0].clone();
        assert_eq!((&f["state"], &f["task"]["status"]), (&json!("fixed"), &json!("review")), "{f}");
    }

    /// A checker said not_fixed of a problem nobody had tried to fix (a real run, 23 December 2026).
    #[test]
    fn not_fixed_before_any_fix_confirms_the_finding() {
        let s = scratch("findings-unfixed");
        let c = copies(&s);
        report("crew", "builder", &[&c[1]], &found("auth/login.py", 42), None).unwrap();
        let say = |by: &str, result: &str| {
            let f = check("crew", by, &json!({"finding": 1, "result": result, "evidence": "I ran it."}), None)?;
            Ok::<_, BrainError>(f["checks"].as_array().unwrap().last().unwrap()["result"].clone())
        };
        assert_eq!(say("builder", "not_fixed").unwrap_err().message, "You found it. Ask a teammate to check it.");
        assert_eq!(say("reviewer", "not_fixed").unwrap(), "confirmed");
        say("reviewer", "fixed").unwrap();
        assert_eq!(say("reviewer", "not_fixed").unwrap(), "not_fixed");
    }

    #[test]
    fn the_agent_with_the_task_cannot_check_its_fix() {
        let c = crew();
        c.found();
        c.task().unwrap();
        for result in ["fixed", "not_fixed"] {
            let e = says("builder", result, 5000).unwrap_err().message;
            assert_eq!(e, "You fixed it. Ask a teammate to check it.");
            says("reviewer", result, 5000).unwrap();
        }
        says("builder", "confirmed", 5000).unwrap();
        crate::tasks::remove("crew", "1").unwrap();
        says("builder", "fixed", 6000).unwrap();
    }

    #[test]
    fn no_files_changed_is_only_said_when_known() {
        let c = crew();
        let changed = |why: &str, want: Value| assert_eq!(c.list()["files_changed"], want, "{why}");
        changed("two idle agents", json!(false));
        c.terminal(1, |r| r["status"]["state"] = json!("working"));
        std::fs::write(c.copy("builder").join("new.py"), "one\n").unwrap();
        changed("reviewer works", Value::Null);
        c.terminal(1, |r| r["state"] = json!("finished"));
        changed("an uncommitted edit", json!(true));
        std::fs::remove_file(c.copy("builder").join("new.py")).unwrap();
        changed("the edit is gone", json!(false));
        c.terminal(1, |r| r["cwd"] = json!(c.project.join("gone")));
        changed("a copy that can't be read", Value::Null);
        c.terminal(1, |_| ());
        std::fs::write(c.copy("builder").join("README"), "fixed\n").unwrap();
        git(&c.copy("builder"), &["commit", "-qam", "fix"]);
        changed("one commit ahead", json!(true));
        git(&c.project, &["merge", "-q", "--ff-only", "assieme/crew/builder"]);
        changed("merged outside Assieme: ahead of nobody, yet it did change files", Value::Null);
        let merge = |at: i64| {
            let at = quiet::stamp(Timestamp::from_millisecond(at).unwrap());
            crate::live::log(
                &crate::live::log_path(),
                &json!({"id": "m", "team": "crew", "action": "merge", "at": at}),
            );
        };
        merge(STARTED - 1000);
        changed("a merge of an earlier run", Value::Null);
        merge(Timestamp::now().as_millisecond());
        changed("merged", json!(true));
    }

    /// A Claude Code log's rows, one second apart: `$ command`, `> prompt`, or the evidence of a check of finding 1.
    fn claude_log(dir: &Path, cwd: &Path, name: &str, from: i64, says: &[&str]) {
        let mut rows = vec![];
        for (i, s) in says.iter().enumerate() {
            let (id, i) = (format!("{name}{i}"), i as i64);
            let stamp = |ms: i64| quiet::stamp(Timestamp::from_millisecond(from + i * 1000 + ms).unwrap());
            let (tool, input) = match s.split_at(2) {
                ("> ", text) => {
                    rows.push(json!({"type": "user", "uuid": id, "timestamp": stamp(0), "message": {"role": "user", "content": text}}));
                    continue;
                }
                ("$ ", command) => ("Bash", json!({"command": command})),
                _ => (
                    "mcp__assieme__check_finding",
                    json!({"finding": 1, "result": if s.starts_with("unfixed") { "not_fixed" } else { "confirmed" },
                           "evidence": format!(" {s} ")}),
                ),
            };
            let refused = s.starts_with("refused");
            rows.push(
                json!({"type": "assistant", "uuid": id, "timestamp": stamp(0), "message": {"id": id, "content": [
                {"type": "tool_use", "id": id, "name": tool, "input": input}]}}),
            );
            rows.push(json!({"type": "user", "uuid": format!("{id}r"), "timestamp": stamp(500), "message": {"content": [
                {"type": "tool_result", "tool_use_id": id, "is_error": refused, "content": format!("output of {s}")}]}}));
        }
        let dir = dir.join(crate::adapters::claude_project_name(&quiet::real(cwd.to_str().unwrap())));
        std::fs::create_dir_all(&dir).unwrap();
        let text: String = rows.iter().map(|r| format!("{r}\n")).collect();
        std::fs::write(dir.join(format!("{name}.jsonl")), text).unwrap();
    }

    /// The crew's first finding with one check for each evidence, by reviewer, and the step before each.
    fn steps(c: &Crew, checks: &[(&str, i64)]) -> Vec<Value> {
        fresh("crew");
        let copy = c.copy("reviewer");
        report("crew", "reviewer", &[copy.to_str().unwrap()], &found("README", 1), at(STARTED)).unwrap();
        for (evidence, ms) in checks {
            let p = json!({"finding": 1, "result": "confirmed", "evidence": evidence});
            check("crew", "builder", &p, at(*ms)).unwrap();
        }
        let dirs = (c.tmp.0.join("claude"), c.tmp.0.join("codex"));
        let step = |i| step("crew", 1, i, |_| copy.to_str().map(String::from), &dirs.0, &dirs.1).unwrap();
        (0..checks.len()).map(step).collect()
    }

    #[test]
    fn the_step_is_the_command_before_the_check() {
        let c = crew();
        let log = |name: &str, says: &[&str]| {
            claude_log(&c.tmp.0.join("claude"), &c.copy("reviewer"), name, 100_000, says);
        };
        log("a", &["> Check it", "$ ls", "$ API_KEY=hunter2hunter2 python3 try.py", "It printed 1.5."]);
        let got = steps(&c, &[("It printed 1.5.", 103_100)]).remove(0);
        assert_eq!(
            (&got["program"], &got["title"], &got["step"]),
            (&json!("python3"), &json!("Bash"), &json!(4)), // a result is a step too
            "{got}"
        );
        let command = got["command"].as_str().unwrap();
        assert!(command.ends_with("python3 try.py") && !got.to_string().contains("hunter2"), "{got}");
        assert!(got["output"].as_str().unwrap().starts_with("output of"), "{got}");
        assert!(got["at"].is_string());

        log("a", &["> Check it", "$ python3 try.py", "> And now?", "It printed 1.5."]);
        assert_eq!(steps(&c, &[("It printed 1.5.", 103_100)]), [Value::Null], "an earlier turn's command");

        log("a", &["> Check it", "$ one", "$ two", "$ three", "First.", "Second.", "Third."]);
        let got = steps(&c, &[("First.", 104_100), ("Second.", 105_100), ("Third.", 106_100)]);
        assert_eq!(got, [Value::Null, Value::Null, Value::Null], "which command belongs to which check is not known");

        log("a", &["> Check it", "$ one", "refused", "$ two", "refused"]);
        assert_eq!(steps(&c, &[("refused", 104_100)]), [Value::Null], "a check that was not recorded");

        // two agents in one folder, with the same words
        log("a", &["> Check it", "$ python3 try.py", "I ran it."]);
        claude_log(
            &c.tmp.0.join("claude"),
            &c.copy("reviewer"),
            "b",
            200_000,
            &["> Check it", "$ node try.js", "I ran it."],
        );
        let got = steps(&c, &[("I ran it.", 102_100), ("I ran it.", 202_100), ("Never said.", 202_100)]);
        assert_eq!(
            (&got[0]["program"], &got[1]["program"], &got[2]),
            (&json!("python3"), &json!("node"), &Value::Null)
        );
    }

    /// Codex runs its calls from a script; the log names each command and Assieme call it made in a row of its own.
    #[test]
    fn a_not_fixed_kept_as_a_confirmation_has_its_step() {
        let c = crew();
        claude_log(&c.tmp.0.join("claude"), &c.copy("reviewer"), "a", STARTED, &["> go", "$ just try", "unfixed"]);
        assert_eq!(steps(&c, &[("unfixed", STARTED + 2000)])[0]["command"], "just try");
    }

    #[test]
    fn a_codex_step_is_the_command_before_the_check() {
        let c = crew();
        let cwd = quiet::real(c.copy("reviewer").to_str().unwrap());
        let row = |s: i64, kind: &str, payload: Value| {
            let at = quiet::stamp(Timestamp::from_millisecond(100_000 + s * 1000).unwrap());
            json!({"timestamp": at, "type": kind, "payload": payload})
        };
        let exec = |s: i64, id: &str, js: &str| {
            row(s, "response_item", json!({"type": "custom_tool_call", "call_id": id, "name": "exec", "input": js}))
        };
        let item = |s: i64, item: Value| row(s, "event_msg", json!({"type": "item_completed", "item": item}));
        let out = |s: i64, id: &str| {
            let text = json!([{"type": "input_text", "text": "Script completed\nOutput:\n"}, {"type": "input_text", "text": "retry: 1.5\n"}]);
            row(s, "response_item", json!({"type": "custom_tool_call_output", "call_id": id, "output": text}))
        };
        let write = |status: &str| {
            let check = json!({"type": "McpToolCall", "server": "assieme", "tool": "check_finding", "status": status,
                               "arguments": {"finding": 1, "result": "confirmed", "evidence": "It said \"1.5\"."}});
            let rows = [
                row(0, "session_meta", json!({"cwd": cwd})),
                row(1, "event_msg", json!({"type": "task_started"})),
                row(
                    1,
                    "response_item",
                    json!({"type": "message", "role": "user", "content": [{"type": "input_text", "text": "Check it"}]}),
                ),
                exec(2, "c1", "const r=await tools.exec_command({cmd:\"python3 try.py\"}); text(r.output);"),
                item(
                    3,
                    json!({"type": "CommandExecution", "command": ["/bin/zsh", "-lc", "python3 try.py"], "status": "completed"}),
                ),
                out(3, "c1"),
                exec(
                    4,
                    "c2",
                    "text(await tools.mcp__assieme__check_finding({finding:1,result:\"confirmed\",evidence:\"It said \\\"1.5\\\".\"}));",
                ),
                item(5, check),
                out(5, "c2"),
            ];
            let dir = c.tmp.0.join("codex/2026/12/23");
            std::fs::create_dir_all(&dir).unwrap();
            let text: String = rows.iter().map(|r| format!("{r}\n")).collect();
            std::fs::write(dir.join("rollout.jsonl"), text).unwrap();
        };
        write("completed");
        let got = steps(&c, &[("It said \"1.5\".", 105_000)]).remove(0);
        assert_eq!((&got["program"], &got["command"]), (&json!("python3"), &json!("python3 try.py")), "{got}");
        assert!(got["output"].as_str().unwrap().contains("retry: 1.5"), "{got}");
        write("failed");
        assert_eq!(steps(&c, &[("It said \"1.5\".", 105_000)]), [Value::Null]);
    }

    #[test]
    fn a_step_that_is_not_there_is_null_and_an_unknown_finding_an_error() {
        let c = crew();
        assert_eq!(steps(&c, &[("It printed 1.5.", 103_100)]), [Value::Null], "no log");
        assert_eq!(c.board.finding_step("crew", 1, 7).unwrap(), Value::Null);
        assert!(c.board.finding_step("crew", 9, 0).unwrap_err().message.contains("No finding 9"));
    }
}
