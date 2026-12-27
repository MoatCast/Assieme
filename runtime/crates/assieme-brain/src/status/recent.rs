//! The recent actions an agent took, in short words for the window.
use super::*;

pub(super) fn short(command: &Value, show_text: bool) -> String {
    let command = match command {
        Value::Array(a) => a.iter().map(as_text).collect::<Vec<_>>().join(" "),
        Value::String(s) => s.clone(),
        _ => String::new(),
    };
    if show_text { util::words(&command).join(" ") } else { program(&command) }
}

/// What Claude Code's `<task-notification>` tells, by its summary ("Background command …", "Agent …", "Monitor …"):
/// a background shell, subagent or watch ended or reported. Without a summary, a subagent's carries its `<result>`.
pub(super) fn notice(text: &str, monitors: &BTreeSet<String>) -> String {
    let tag = |t: &str| {
        let (_, rest) = text.split_once(&format!("<{t}>"))?;
        rest.split_once(&format!("</{t}>")).map(|(v, _)| v.trim())
    };
    let summary = tag("summary").unwrap_or("");
    let ended = match tag("status") {
        Some("failed") => "failed",
        Some("killed" | "stopped") => "stopped",
        _ => "finished",
    };
    let watch = tag("tool-use-id").is_some_and(|id| monitors.contains(id)); // a Monitor call's, whatever its summary
    if watch || summary.starts_with("Monitor") || text.contains("<event>") {
        return if tag("status").is_some() || !text.contains("<event>") {
            format!("Background watch {ended}")
        } else {
            "Background watch sent an update".into()
        };
    }
    let agent = summary.starts_with("Agent ") || summary.starts_with("Background agent");
    if agent || (summary.is_empty() && text.contains("<result>")) {
        return if ended == "finished" { "Took a note from subagent".into() } else { format!("Subagent {ended}") };
    }
    format!("Background command {ended}")
}

/// A step in the panel's words: "Committed" and "Ran the tests" by name, any other command by its program.
pub(super) fn step(command: &Value, show_text: bool) -> String {
    static COMMIT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bgit\s+(?:-C\s+\S+\s+)?commit\b").unwrap());
    let full = match command {
        Value::Array(a) => a.iter().map(as_text).collect::<Vec<_>>().join(" "),
        v => as_text(v),
    };
    if COMMIT.is_match(&full) {
        "Committed".into()
    } else if detect::heavy_runs(&full, &[]).iter().any(|h| h.0 == "test") {
        TESTS.into()
    } else {
        format!("Ran {}", short(command, show_text))
    }
}

pub(super) const TESTS: &str = "Ran the tests";

/// "708 passed" or "706 passed, 2 failed" from a test run's output: cargo's `test result:` lines add up; other
/// runners end with their own total (vitest and jest list files or suites before tests).
pub(super) fn test_counts(output: &str) -> Option<String> {
    static PASSED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\d+) passed").unwrap());
    static FAILED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\d+) failed").unwrap());
    let n = |re: &Regex, l: &str| re.captures(l).and_then(|c| c[1].parse::<u64>().ok()).unwrap_or(0);
    let cargo: Vec<&str> = output.lines().filter(|l| l.contains("test result:")).collect();
    let lines =
        if cargo.is_empty() { output.lines().rfind(|l| PASSED.is_match(l)).into_iter().collect() } else { cargo };
    if lines.is_empty() {
        return None;
    }
    let (passed, failed): (u64, u64) =
        lines.iter().map(|l| (n(&PASSED, l), n(&FAILED, l))).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
    Some(if failed > 0 { format!("{passed} passed, {failed} failed") } else { format!("{passed} passed") })
}

/// A step a person or a rule stopped before it ran: "Ran date" becomes "Not allowed to run date".
fn not_allowed(step: &str) -> String {
    let said = [("Ran ", "run "), ("Edited ", "edit "), ("Committed", "commit")];
    let to = said.iter().find_map(|(did, what)| step.strip_prefix(did).map(|rest| format!("{what}{rest}")));
    format!("Not allowed to {}", to.unwrap_or_else(|| step.into()))
}

const SUBAGENT: &str = "Started a subagent";

/// Repeats in a row fold into one line: "Ran git 4 times", at the newest one's time.
pub(super) fn fold(steps: Vec<(Timestamp, String)>) -> Vec<(Timestamp, String)> {
    let mut out: Vec<(Timestamp, String, usize)> = vec![];
    for (ts, text) in steps {
        match out.last_mut() {
            Some(last) if last.1 == text => (last.0, last.2) = (ts, last.2 + 1),
            _ => out.push((ts, text, 1)),
        }
    }
    let said = |t: String, n: usize| match n {
        1 => t,
        _ if t == SUBAGENT => format!("Started {n} subagents"),
        _ => format!("{t} {n} times"),
    };
    out.into_iter().map(|(ts, t, n)| (ts, said(t, n))).collect()
}

/// An agent's last few commands and edits, newest first, as (time, plain words). Program and file names only unless
/// show_text: arguments can hold secrets. Messages are never included. `asking`: the agent waits for permission, so a
/// call with no result yet has not run and is left out.
pub fn recent_actions(path: &Path, source: &str, show_text: bool, n: usize, asking: bool) -> Vec<(Timestamp, String)> {
    let Ok(rows) = tail_rows(path, TAIL_BYTES) else { return vec![] };
    let mut out: Vec<(Timestamp, String)> = vec![];
    let mut by_id: BTreeMap<String, usize> = BTreeMap::new();
    let mut answered: BTreeSet<usize> = BTreeSet::new();
    let mut monitors: BTreeSet<String> = BTreeSet::new();
    for o in &rows {
        let Some(ts) = o.get("timestamp").and_then(crate::model::parse_ts) else { continue };
        if source == "codex" {
            let Ok(p) = or_obj(o.get("payload")) else { return vec![] };
            let kind = get(p, "type").and_then(Value::as_str);
            if let (Some("function_call" | "custom_tool_call"), Some(p)) = (kind, p) {
                let raw = [p.get("arguments"), p.get("input")].into_iter().flatten().find(|v| util::is_set(v));
                let args = match raw {
                    Some(Value::String(s)) => util::parse_json(s).unwrap_or_else(|_| json!({})),
                    Some(v) => v.clone(),
                    None => json!(""),
                };
                let cmd = args
                    .as_object()
                    .and_then(|a| [a.get("cmd"), a.get("command")].into_iter().flatten().find(|v| util::is_set(v)));
                let name = p.get("name").and_then(Value::as_str);
                if let Some(cmd) = cmd {
                    out.push((ts, step(cmd, show_text)));
                    by_id.insert(id_of(p.get("call_id")), out.len() - 1);
                } else if name == Some("apply_patch") {
                    out.push((ts, "Edited files".into()));
                } else if name == Some("spawn_agent") {
                    out.push((ts, SUBAGENT.into()));
                } else if let (Some("exec"), Some(Value::String(js))) = (name, raw) {
                    // Codex code mode: one JavaScript script per call; the commands it runs are what it did
                    let ran = if js.contains("tools.") { crate::shell::commands_of(Some(js)) } else { vec![] };
                    out.extend(ran.into_iter().map(|c| (ts, step(&Value::String(c), show_text))));
                }
            } else if let (Some("function_call_output"), Some(p)) = (kind, p)
                && let Some(&i) = by_id.get(&id_of(p.get("call_id")))
            {
                answered.insert(i);
                if out[i].1 == TESTS
                    && let Some(counts) = test_counts(&as_text(p.get("output").unwrap_or(&Value::Null)))
                {
                    out[i].1 = format!("{TESTS}: {counts}");
                }
            }
            continue;
        }
        let Ok(msg) = or_obj(o.get("message")) else { return vec![] };
        let content = get(msg, "content");
        let blocks: Vec<&Map<String, Value>> = match content {
            Some(Value::Array(a)) => a.iter().filter_map(Value::as_object).collect(),
            _ => vec![],
        };
        let kind = o.get("type").and_then(Value::as_str);
        if kind == Some("assistant") {
            for b in blocks.iter().filter(|b| b.get("type").and_then(Value::as_str) == Some("tool_use")) {
                let Ok(inp) = or_obj(b.get("input")) else { return vec![] };
                let name = b.get("name").and_then(Value::as_str).unwrap_or("");
                if name == "Monitor" {
                    monitors.insert(id_of(b.get("id")));
                }
                if name == "Bash" {
                    out.push((ts, step(get(inp, "command").unwrap_or(&Value::Null), show_text)));
                } else if EDITS.contains(&name) {
                    let file = [get(inp, "file_path"), get(inp, "notebook_path")]
                        .into_iter()
                        .flatten()
                        .find(|v| util::is_set(v))
                        .map_or("a file".into(), as_text);
                    out.push((ts, format!("Edited {}", util::base_name(&file))));
                } else if matches!(name, "Agent" | "Task") {
                    out.push((ts, SUBAGENT.into()));
                } else {
                    continue;
                }
                by_id.insert(id_of(b.get("id")), out.len() - 1);
            }
        } else if kind == Some("user") && !o.get("isMeta").is_some_and(util::is_set) {
            let Ok(text) = user_text(content) else { return vec![] };
            let (sender, channel) = wake_sender(&text);
            if channel == "notify" {
                out.push((ts, notice(&text, &monitors)));
            } else if !text.is_empty() && sender != HUMAN {
                out.push((ts, format!("Took a note from {sender}")));
            }
            for b in &blocks {
                let Some(&i) = b.get("tool_use_id").map(|v| id_of(Some(v))).as_ref().and_then(|id| by_id.get(id))
                else {
                    continue;
                };
                if b.get("type").and_then(Value::as_str) != Some("tool_result") {
                    continue;
                }
                answered.insert(i);
                let text = match b.get("content") {
                    Some(Value::Array(parts)) => {
                        parts.iter().map(|x| as_text(&x["text"])).collect::<Vec<_>>().join("\n")
                    }
                    Some(v) => as_text(v),
                    None => String::new(),
                };
                match (out[i].1 == TESTS, test_counts(&text)) {
                    (true, Some(counts)) => out[i].1 = format!("{TESTS}: {counts}"),
                    _ if !get_true(Some(b), "is_error") => {}
                    _ if get_true(Some(o), "toolDenialBeforeRun") || crate::rules::REFUSED.is_match(&text) => {
                        out[i].1 = not_allowed(&out[i].1);
                    }
                    _ => out[i].1.push_str(", failed"),
                }
            }
        }
    }
    if asking {
        let waiting: BTreeSet<usize> = by_id.into_values().filter(|i| !answered.contains(i)).collect();
        let mut i = 0..;
        out.retain(|_| !waiting.contains(&i.next().unwrap()));
    }
    fold(out).into_iter().rev().take(n).collect()
}
