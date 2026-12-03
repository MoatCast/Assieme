//! Moments of past Claude Code and Codex sessions, labelled from the facts their logs hold. A moment's text is the
//! window up to its row, the same the reader sees at run time.
use crate::adapters::{self, get, get_str};
use crate::ladder::window::{self, Step, What};
use crate::prelude::*;
use crate::{status, util};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha1::{Digest, Sha1};
use std::io::{BufRead, Write};
use std::os::unix::fs::OpenOptionsExt;

/// One row of the ladder's example files (`ladder.py`).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Moment {
    /// sha1 of `text`, first 10 hex digits, as `ladder.py` names a text.
    pub id: String,
    pub kind: String,
    /// `<log file stem>@<time of its first row>`.
    pub session: String,
    pub t: f64,
    pub text: String,
    pub label: Option<String>,
    pub candidates: Vec<String>,
    pub source: String,
    pub version: Option<String>,
    pub subagent: bool,
    pub staged: bool,
}

const SETTLE_S: f64 = 10.0; // an end or an error counts once no prompt could still be about to follow it
const WORKING_EVERY_S: f64 = 30.0;
const OTHER_EVERY_S: f64 = 60.0;

/// sha1 of a text, first 10 hex digits: `ladder.py`'s `text_id`.
pub fn text_id(text: &str) -> String {
    Sha1::digest(text.as_bytes()).iter().take(5).map(|b| format!("{b:02x}")).collect()
}

/// One log's moments. `source` is `status::Agent::source`.
pub fn moments(path: &Path, source: &str) -> Vec<Moment> {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let nested = path.components().any(|c| c.as_os_str() == "subagents");
    from_rows(&adapters::rows(path), &stem, source, nested, status::now_utc())
}

/// A folder made for one question: `answers.rs`'s, or a temporary folder of Python's (`labelling.py`).
fn own_folder(cwd: &str) -> bool {
    static OWN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(/private)?(/tmp|/var/folders)(/[^/]+)*/(assieme-answers|tmp[a-z0-9_]{8})$").unwrap()
    });
    OWN.is_match(cwd)
}

/// What a log says about its whole session.
#[derive(Default)]
struct About {
    cwds: BTreeSet<String>,
    /// The agent's version as of each row.
    versions: Vec<Option<String>>,
    /// Started to answer one request and exit: `claude -p`, `codex exec`.
    one_off: bool,
    subagent: bool,
}

fn about(rows: &[Map<String, Value>], source: &str) -> About {
    let mut a = About::default();
    let mut version = None;
    for o in rows {
        let row_type = o.get("type").and_then(Value::as_str);
        let (fields, version_key) = if source == "codex" {
            let meta = matches!(row_type, Some("session_meta" | "turn_context"));
            let p = o.get("payload").and_then(Value::as_object).filter(|_| meta);
            a.one_off |= get_str(p, "originator") == Some("codex_exec");
            a.subagent |= get(get(p, "source").and_then(Value::as_object), "subagent").is_some_and(util::is_set);
            (p, "cli_version")
        } else {
            a.one_off |= o.get("entrypoint").and_then(Value::as_str) == Some("sdk-cli");
            (Some(o), "version")
        };
        a.cwds.extend(get_str(fields, "cwd").filter(|c| !c.is_empty()).map(String::from));
        version = get_str(fields, version_key).map(String::from).or(version);
        a.versions.push(version.clone());
    }
    a
}

/// The labelled steps as (precedence, step, state): where two give the same text, the first one keeps it.
fn labels(steps: &[Step], now: f64) -> Vec<(u8, usize, &'static str)> {
    let agent = |w: &What| matches!(w, What::Say | What::Call { .. });
    // the first later step that shows how this one turned out, and whether it is far enough away
    let next = |i: usize, ends: &dyn Fn(&What) -> bool| steps[i + 1..].iter().find(|s| ends(&s.what));
    let settled = |at: f64| now - at >= SETTLE_S;
    let mut found = vec![];
    // inside a turn; stopped on an error or a limit; the turn's last working moment
    let (mut in_turn, mut stalled, mut worked) = (false, false, None::<f64>);
    for (i, s) in steps.iter().enumerate() {
        let Some(at) = s.at.map(adapters::seconds) else { continue };
        match s.what {
            What::Prompt => (in_turn, stalled, worked) = (true, false, None),
            What::Say => stalled = false,
            What::Call { done, asks, refused } => {
                stalled = false;
                if asks {
                    found.push((1, i, "asking"));
                // a refused call gets no label: the log writes the same result for a no at a permission prompt and
                // for Esc on a running command
                } else if !refused && in_turn && done.is_some() && worked.is_none_or(|w| at - w >= WORKING_EVERY_S) {
                    // a call with no result yet may be waiting for a yes
                    worked = Some(at);
                    found.push((4, i, "working"));
                }
            }
            What::Error { limit } => {
                stalled = true;
                if limit {
                    found.push((0, i, "at a limit"));
                    continue;
                }
                let ends = |w: &What| agent(w) || matches!(w, What::Prompt | What::Aborted | What::Error { .. });
                if next(i, &ends).map_or(settled(at), |n| matches!(n.what, What::Prompt | What::Aborted)) {
                    found.push((2, i, "failed"));
                }
            }
            What::Limit => {
                stalled = true;
                // a full window the agent works through has not stopped it
                let ends = |w: &What| agent(w) || matches!(w, What::Prompt | What::Aborted);
                if next(i, &ends).map_or(settled(at), |n| !agent(&n.what)) {
                    found.push((0, i, "at a limit"));
                }
            }
            What::End => {
                in_turn = false;
                let ends = |w: &What| agent(w) || *w == What::Prompt;
                let after = next(i, &ends).and_then(|n| n.at).map_or(now, adapters::seconds);
                if !stalled && after - at >= SETTLE_S {
                    found.push((3, i, "idle"));
                }
            }
            What::Aborted => in_turn = false,
            What::Result | What::Note => {}
        }
    }
    found.sort_by_key(|f| (f.0, f.1));
    found
}

fn from_rows(rows: &[Map<String, Value>], stem: &str, source: &str, nested: bool, now: Timestamp) -> Vec<Moment> {
    let kind = match source {
        "claude-code" => "claude",
        "codex" => "codex",
        _ => return vec![],
    };
    let first = rows.iter().find_map(|o| o.get("timestamp").and_then(crate::model::parse_ts));
    let (Some(first), true) = (first, rows.len() >= 2) else { return vec![] };
    let about = about(rows, source);
    if about.one_off && !about.cwds.is_empty() && about.cwds.iter().all(|c| own_folder(c)) {
        return vec![]; // the brain's own question
    }
    let staged_root = format!("{}/.local/share/assieme-dev/staged/", crate::rules::home());
    let staged = about.cwds.iter().any(|c| c.starts_with(&staged_root));
    let session = format!("{stem}@{}", first.as_second());
    let steps = window::steps(rows);
    let (mut out, mut ids) = (Vec::<Moment>::new(), BTreeSet::new());
    let mut add = |step: &Step, label: Option<&str>| -> bool {
        let (Some(at), text) = (step.at, window::text(&steps, step.row)) else { return false };
        let id = text_id(&text);
        if text.is_empty() || !ids.insert(id.clone()) {
            return false;
        }
        out.push(Moment {
            id,
            kind: kind.into(),
            session: session.clone(),
            t: adapters::seconds(at),
            text,
            label: label.map(String::from),
            candidates: label.map(String::from).into_iter().collect(),
            source: "log".into(),
            version: about.versions[step.row].clone(),
            subagent: nested || about.subagent,
            staged,
        });
        true
    };
    let mut taken = BTreeSet::new();
    for (_, i, label) in labels(&steps, adapters::seconds(now)) {
        add(&steps[i], Some(label));
        taken.insert(steps[i].row);
    }
    let mut sampled = None::<f64>;
    for step in steps.iter().filter(|s| !s.line.is_empty() && !taken.contains(&s.row)) {
        let Some(at) = step.at.map(adapters::seconds) else { continue };
        if sampled.is_none_or(|last| at - last >= OTHER_EVERY_S) && add(step, None) {
            sampled = Some(at);
        }
    }
    out.sort_by(|a, b| a.t.total_cmp(&b.t));
    out
}

/// What the export file holds under one id.
#[derive(Deserialize)]
struct Held {
    id: String,
    kind: String,
    label: Option<String>,
    staged: bool,
}

/// Adds the moments of every log under `logs` (folder, `status::Agent::source`) to `out`, and returns counts, never
/// text. A moment already there is kept, even when its log is gone; only a missing label is filled in. `days` skips
/// logs last written before then.
pub fn export(logs: &[(PathBuf, &str)], days: Option<f64>, out: &Path) -> std::io::Result<Value> {
    std::fs::create_dir_all(out.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new(".")))?;
    // the owner's code is in it: readable by the owner alone
    let mut file = std::fs::OpenOptions::new().read(true).append(true).create(true).mode(0o600).open(out)?;
    let mut held = BTreeMap::new();
    let mut reader = std::io::BufReader::new(&file);
    let (mut line, mut cut) = (String::new(), false);
    while reader.read_line(&mut line)? > 0 {
        cut = !line.ends_with('\n');
        if let Ok(m) = serde_json::from_str::<Held>(&line) {
            held.insert(m.id, (m.kind, m.label, m.staged));
        }
        line.clear();
    }
    if cut {
        file.write_all(b"\n")?; // a run that was stopped left half a line
    }
    let cutoff = days.map(|d| adapters::seconds(status::now_utc()) - d * 86400.0);
    let (mut read, mut added, mut filled) = (0, 0, BTreeMap::new());
    let mut writer = std::io::BufWriter::new(&file);
    for (root, source) in logs {
        for path in adapters::glob_deep(root) {
            if cutoff.is_some_and(|c| adapters::mtime_or_zero(&path) < c) {
                continue;
            }
            read += 1;
            for m in moments(&path, source) {
                let now = (m.kind.clone(), m.label.clone(), m.staged);
                match held.get_mut(&m.id) {
                    None => {
                        writeln!(writer, "{}", serde_json::to_string(&m)?)?;
                        added += 1;
                        held.insert(m.id, now);
                    }
                    Some(was) if was.1.is_none() && m.label.is_some() => {
                        *was = now;
                        filled.insert(m.id.clone(), m);
                    }
                    Some(_) => {}
                }
            }
        }
    }
    writer.flush()?;
    drop(writer);
    if !filled.is_empty() {
        relabel(out, &filled)?;
    }
    let mut counts: BTreeMap<String, [u64; 2]> = BTreeMap::new();
    for (kind, label, staged) in held.values() {
        let state = label.as_deref().unwrap_or("unlabelled");
        counts.entry(format!("{state}|{kind}")).or_default()[usize::from(*staged)] += 1;
    }
    let counts: Map<String, Value> =
        counts.into_iter().map(|(cell, [real, staged])| (cell, json!({"real": real, "staged": staged}))).collect();
    Ok(json!({"logs": read, "added": added, "labelled_now": filled.len(), "total": held.len(), "moments": counts,
              "file": out}))
}

/// Rewrites `out` with these moments in place of the unlabelled lines of the same ids, through a second file, so a
/// stopped run loses no moment.
fn relabel(out: &Path, filled: &BTreeMap<String, Moment>) -> std::io::Result<()> {
    let tmp = out.with_extension("jsonl.tmp");
    let mut writer = std::io::BufWriter::new(
        std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp)?,
    );
    for line in std::io::BufReader::new(std::fs::File::open(out)?).split(b'\n') {
        let line = line?;
        match serde_json::from_slice::<Held>(&line).ok().and_then(|h| filled.get(&h.id)) {
            Some(m) => writeln!(writer, "{}", serde_json::to_string(m)?)?,
            None => {
                writer.write_all(&line)?;
                writer.write_all(b"\n")?;
            }
        }
    }
    writer.flush()?;
    std::fs::rename(tmp, out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ladder::window::window;
    use serde_json::json;

    /// 2026-11-25T10:00:00Z, and `s` seconds after it.
    fn at(s: i64) -> String {
        Timestamp::from_second(1_795_600_800 + s).unwrap().to_string()
    }
    fn user(s: i64, content: Value) -> Value {
        json!({"type": "user", "timestamp": at(s), "cwd": "/w", "version": "2.1.0", "message": {"content": content}})
    }
    fn say(s: i64, text: &str) -> Value {
        json!({"type": "assistant", "timestamp": at(s), "cwd": "/w", "version": "2.1.0",
               "message": {"id": format!("m{s}"), "content": [{"type": "text", "text": text}], "stop_reason": null}})
    }
    fn done(s: i64, text: &str) -> Value {
        let mut row = say(s, text);
        row["message"]["stop_reason"] = json!("end_turn");
        row
    }
    fn call(s: i64, id: &str, name: &str, input: Value) -> Value {
        json!({"type": "assistant", "timestamp": at(s), "cwd": "/w",
               "message": {"content": [{"type": "tool_use", "id": id, "name": name, "input": input}]}})
    }
    fn bash(s: i64, id: &str) -> Value {
        call(s, id, "Bash", json!({"command": format!("make {id}")}))
    }
    fn result(s: i64, id: &str, error: bool, out: &str) -> Value {
        user(s, json!([{"type": "tool_result", "tool_use_id": id, "is_error": error, "content": out}]))
    }
    fn api_error(s: i64, error: &str) -> Value {
        json!({"type": "assistant", "timestamp": at(s), "isApiErrorMessage": true, "error": error,
               "message": {"content": [{"type": "text", "text": format!("API Error at {error}")}],
                           "stop_reason": "stop_sequence"}})
    }
    const REFUSAL: &str = "The user doesn't want to proceed with this tool use. The tool use was rejected";

    fn codex(s: i64, payload: Value) -> Value {
        let kind = match payload["type"].as_str() {
            Some("token_count" | "task_started" | "task_complete" | "error" | "turn_aborted") => "event_msg",
            _ => "response_item",
        };
        json!({"type": kind, "timestamp": at(s), "payload": payload})
    }
    fn meta(source: Value, originator: &str, cwd: &str) -> Value {
        json!({"type": "session_meta", "timestamp": at(0),
               "payload": {"cwd": cwd, "cli_version": "0.169.0", "source": source, "originator": originator}})
    }
    fn codex_says(s: i64, role: &str, text: &str) -> Value {
        codex(s, json!({"type": "message", "role": role, "content": [{"type": "input_text", "text": text}]}))
    }
    fn exec(s: i64, id: &str) -> Value {
        codex(
            s,
            json!({"type": "function_call", "name": "exec_command", "call_id": id,
                        "arguments": format!("{{\"cmd\": \"make {id}\"}}")}),
        )
    }
    fn output(s: i64, id: &str, out: &str) -> Value {
        codex(s, json!({"type": "function_call_output", "call_id": id, "output": out}))
    }
    fn used(s: i64, percent: f64) -> Value {
        codex(
            s,
            json!({"type": "token_count", "rate_limits":
                        {"primary": {"used_percent": percent, "resets_at": 1_795_700_000}}}),
        )
    }

    /// Writes rows as a log called `name` and reads its moments; also checks each text against `window`.
    fn read_as(dir: &Path, name: &str, source: &str, rows: &[Value]) -> Vec<Moment> {
        let path = dir.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, rows.iter().map(|r| format!("{r}\n")).collect::<String>()).unwrap();
        let found = moments(&path, source);
        let rows = crate::adapters::rows(&path);
        for m in &found {
            assert!((0..rows.len()).any(|i| window(&rows, i) == m.text), "not a window: {}", m.text);
        }
        found
    }
    fn read(source: &str, rows: &[Value]) -> Vec<Moment> {
        read_as(tempfile::tempdir().unwrap().path(), "s1.jsonl", source, rows)
    }
    /// (seconds after the start, label, the text's last line), labelled moments only.
    fn labelled(found: &[Moment]) -> Vec<(i64, &str, &str)> {
        found
            .iter()
            .filter_map(|m| Some((m.t as i64 - 1_795_600_800, m.label.as_deref()?, m.text.lines().last().unwrap())))
            .collect()
    }
    fn unlabelled(found: &[Moment]) -> Vec<i64> {
        found.iter().filter(|m| m.label.is_none()).map(|m| m.t as i64 - 1_795_600_800).collect()
    }

    #[test]
    fn claude_gives_one_moment_of_each_logged_state() {
        let found = read(
            "claude-code",
            &[
                user(0, json!("fix it")),
                bash(1, "a"),
                result(2, "a", false, "ok"),
                done(3, "fixed"),
                user(100, json!("now ask me")),
                call(101, "q", "AskUserQuestion", json!({"questions": [{"question": "Which?"}]})),
                result(160, "q", false, "answered"),
                api_error(161, "rate_limit"),
                user(300, json!("again")),
                api_error(301, "server_error"),
                user(400, json!("once more")),
            ],
        );
        assert_eq!(
            labelled(&found),
            vec![
                (1, "working", "pending call Bash: make a"),
                (3, "idle", "agent: fixed"),
                (101, "asking", "pending call AskUserQuestion: Which?"),
                (161, "at a limit", "api error: API Error at rate_limit"),
                (301, "failed", "api error: API Error at server_error"),
            ]
        );
        let m = found.iter().find(|m| m.label.is_some()).unwrap();
        assert_eq!(m.id.len(), 10);
        assert_eq!(m.id, crate::ladder::moments::text_id(&m.text));
        assert_eq!((m.kind.as_str(), m.source.as_str(), m.session.as_str()), ("claude", "log", "s1@1795600800"));
        assert_eq!(m.candidates, vec!["working".to_string()]);
        assert_eq!((m.subagent, m.staged), (false, false));
        assert!(found.iter().all(|m| m.version.as_deref() == Some("2.1.0"))); // the last version a row wrote
    }

    #[test]
    fn codex_gives_one_moment_of_each_logged_state() {
        let found = read(
            "codex",
            &[
                meta(json!("cli"), "codex_cli", "/w"),
                codex(0, json!({"type": "task_started"})),
                codex_says(0, "user", "fix it"),
                exec(1, "a"),
                output(2, "a", "ok"),
                codex_says(3, "assistant", "fixed"),
                codex(4, json!({"type": "task_complete"})),
                codex(100, json!({"type": "task_started"})),
                codex_says(100, "user", "and this"),
                codex(
                    101,
                    json!({"type": "function_call", "name": "request_user_input", "call_id": "b",
                           "arguments": "{\"questions\": [{\"question\": \"Proceed?\"}]}"}),
                ),
                output(130, "b", "yes"),
                used(200, 100.0),
                codex(201, json!({"type": "task_complete"})),
                codex(300, json!({"type": "task_started"})),
                codex_says(300, "user", "again"),
                codex(301, json!({"type": "error", "message": "stream broke"})),
                codex(302, json!({"type": "task_complete"})),
            ],
        );
        assert_eq!(
            labelled(&found),
            vec![
                (1, "working", "pending call exec_command: make a"),
                // task complete adds no line: the window is the last message's
                (4, "idle", "agent: fixed"),
                (101, "asking", "pending call request_user_input: Proceed?"),
                (200, "at a limit", "limit: primary, resets in 1650 min"),
                (301, "failed", "api error: stream broke"),
            ]
        );
        assert!(found.iter().all(|m| m.kind == "codex" && m.version.as_deref() == Some("0.169.0")));
    }

    #[test]
    fn a_refused_call_gets_no_label() {
        // the log writes the same result for a no at a permission prompt and for Esc on a running command
        let found = read(
            "claude-code",
            &[
                user(0, json!("go")),
                bash(100, "a"),
                result(200, "a", true, REFUSAL),
                user(201, json!("[Request interrupted by user for tool use]")),
            ],
        );
        assert!(labelled(&found).is_empty(), "{:?}", labelled(&found));
        let open = found.iter().find(|m| m.text.ends_with("pending call Bash: make a")).unwrap();
        assert!(open.label.is_none() && !open.text.contains("want to proceed")); // left for claude-label
        let found = read(
            "codex",
            &[
                meta(json!("cli"), "codex_cli", "/w"),
                codex_says(0, "user", "go"),
                exec(100, "b"),
                output(200, "b", "exec command rejected by user"),
            ],
        );
        assert!(labelled(&found).is_empty(), "{:?}", labelled(&found));
    }

    #[test]
    fn a_question_the_person_refused_is_still_asking() {
        let found = read(
            "claude-code",
            &[
                user(0, json!("go")),
                call(1, "p", "ExitPlanMode", json!({"plan": "do it"})),
                result(50, "p", true, REFUSAL),
            ],
        );
        assert_eq!(labelled(&found).iter().map(|m| (m.0, m.1)).collect::<Vec<_>>(), vec![(1, "asking")]);
    }

    #[test]
    fn a_working_moment_at_most_every_30_seconds_of_a_turn() {
        let mut rows = vec![user(0, json!("go"))];
        for (s, id) in [(1, "a"), (20, "b"), (31, "c"), (50, "d"), (61, "e")] {
            rows.extend([bash(s, id), result(s + 1, id, false, "ok")]);
        }
        rows.push(user(70, json!("and")));
        rows.extend([bash(71, "f"), result(72, "f", false, "ok")]);
        rows.push(bash(200, "never-answered")); // it may still be waiting for a yes
        let found = read("claude-code", &rows);
        let working: Vec<i64> = labelled(&found).iter().map(|m| m.0).collect();
        assert_eq!(working, vec![1, 31, 61, 71]);
    }

    #[test]
    fn a_call_outside_a_turn_is_not_working() {
        let found =
            read("claude-code", &[user(0, json!("go")), done(1, "ok"), bash(30, "a"), result(31, "a", false, "ok")]);
        assert_eq!(labelled(&found), vec![(1, "idle", "agent: ok")]);
    }

    #[test]
    fn idle_needs_10_seconds_without_a_new_prompt() {
        let rows = [user(0, json!("a")), done(1, "one"), user(8, json!("b")), done(9, "two"), user(19, json!("c"))];
        assert_eq!(labelled(&read("claude-code", &rows)), vec![(9, "idle", "agent: two")]);
        let rows: Vec<Map<String, Value>> =
            [user(0, json!("a")), done(1, "one")].iter().map(|v| v.as_object().unwrap().clone()).collect();
        let now = |s: i64| Timestamp::from_second(1_795_600_800 + s).unwrap();
        let count =
            |s| from_rows(&rows, "s", "claude-code", false, now(s)).iter().filter(|m| m.label.is_some()).count();
        assert_eq!((count(5), count(11)), (0, 1)); // a log being written now may still get its prompt
    }

    #[test]
    fn the_end_row_of_a_split_message_is_the_turns_last() {
        let part = |s, block: Value| {
            json!({"type": "assistant", "timestamp": at(s),
                   "message": {"id": "m", "content": [block], "stop_reason": "end_turn"}})
        };
        let found = read(
            "claude-code",
            &[
                user(0, json!("go")),
                part(1, json!({"type": "thinking"})),
                part(2, json!({"type": "text", "text": "all done"})),
            ],
        );
        assert_eq!(labelled(&found), vec![(2, "idle", "agent: all done")]);
    }

    #[test]
    fn an_error_the_agent_gets_past_is_not_failed() {
        let found = read(
            "claude-code",
            &[
                user(0, json!("go")),
                api_error(1, "server_error"),
                say(5, "carrying on"),
                api_error(30, "server_error"),
                api_error(40, "server_error"),
            ],
        );
        assert_eq!(labelled(&found).iter().map(|m| (m.0, m.1)).collect::<Vec<_>>(), vec![(40, "failed")]);
    }

    #[test]
    fn a_full_codex_window_the_agent_works_through_is_not_a_limit() {
        let found = read(
            "codex",
            &[
                meta(json!("cli"), "codex_cli", "/w"),
                codex_says(0, "user", "go"),
                used(1, 100.0),
                exec(2, "a"),
                output(3, "a", "ok"),
                codex(4, json!({"type": "task_complete"})),
            ],
        );
        let states: Vec<&str> = labelled(&found).iter().map(|m| m.1).collect();
        assert_eq!(states, vec!["working", "idle"]);
    }

    #[test]
    fn other_steps_are_sampled_once_a_minute_without_a_label() {
        let rows: Vec<Value> = [0, 10, 59, 60, 90, 125]
            .iter()
            .map(|&s: &i64| say(s, &format!("step {}", "x".repeat(s as usize))))
            .collect();
        let found = read("claude-code", &rows);
        assert_eq!(unlabelled(&found), vec![0, 60, 125]);
        assert!(found.iter().all(|m| m.candidates.is_empty() && m.source == "log"));
    }

    #[test]
    fn a_text_gives_one_moment_and_the_labelled_one_wins() {
        let found = read(
            "codex",
            &[
                meta(json!("cli"), "codex_cli", "/w"),
                codex_says(0, "user", "go"),
                codex_says(100, "assistant", "done"),
                codex(101, json!({"type": "task_complete"})),
            ],
        );
        let ids: BTreeSet<&str> = found.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids.len(), found.len());
        assert_eq!(found.iter().find(|m| m.text.ends_with("agent: done")).unwrap().label.as_deref(), Some("idle"));
    }

    #[test]
    fn the_brains_own_calls_and_tiny_logs_are_skipped() {
        let own = |cwd: &str, entry: &str| {
            let mut rows = vec![user(0, json!("Suggest two answers")), done(1, "{}")];
            for r in &mut rows {
                r["cwd"] = json!(cwd);
                r["entrypoint"] = json!(entry);
            }
            read("claude-code", &rows)
        };
        assert!(own("/private/var/folders/ab/cd/T/assieme-answers", "sdk-cli").is_empty());
        assert!(own("/var/folders/ab/cd/T/tmpa1_b2c3d", "sdk-cli").is_empty());
        assert!(!own("/private/tmp/work/project", "sdk-cli").is_empty());
        assert!(!own("/var/folders/ab/cd/T/tmpa1_b2c3d", "cli").is_empty());
        assert!(!own("/Users/me/tmpa1_b2c3d", "sdk-cli").is_empty());
        let exec = |originator: &str| {
            read("codex", &[meta(json!("exec"), originator, "/tmp/assieme-answers"), codex_says(1, "user", "q")])
        };
        assert!(exec("codex_exec").is_empty() && !exec("codex_cli").is_empty());
        assert!(read("claude-code", &[done(0, "alone")]).is_empty());
        assert!(read("gemini", &[user(0, json!("a")), done(1, "b")]).is_empty());
    }

    #[test]
    fn staged_and_subagent_logs_are_marked() {
        let home = crate::rules::home();
        let mut rows = [user(0, json!("go")), done(1, "ok")];
        rows[0]["cwd"] = json!(format!("{home}/.local/share/assieme-dev/staged/loop/repo"));
        let dir = tempfile::tempdir().unwrap();
        let found = read_as(dir.path(), "p/s1/subagents/agent-a.jsonl", "claude-code", &rows);
        assert!(!found.is_empty() && found.iter().all(|m| m.staged && m.subagent));
        assert!(found[0].session.starts_with("agent-a@"));
        let found = read(
            "codex",
            &[meta(json!({"subagent": {"other": "memory"}}), "codex_cli", "/w"), codex_says(1, "user", "go")],
        );
        assert!(!found.is_empty() && found.iter().all(|m| m.subagent && !m.staged));
    }

    fn write(path: &Path, rows: &[Value]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, rows.iter().map(|r| format!("{r}\n")).collect::<String>()).unwrap();
    }
    fn exported(path: &Path) -> Vec<Moment> {
        std::fs::read_to_string(path).unwrap().lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
    }

    #[test]
    fn export_reads_every_log_and_adds_only_new_moments() {
        let dir = tempfile::tempdir().unwrap();
        let (claude, codex_dir) = (dir.path().join("claude"), dir.path().join("codex"));
        let main = claude.join("p/s1.jsonl");
        let mut rows = vec![user(0, json!("go")), say(100, "half way")];
        write(&main, &rows);
        write(&claude.join("p/s1/subagents/agent-a.jsonl"), &[user(0, json!("a part")), done(1, "part done")]);
        write(
            &codex_dir.join("2026/11/25/rollout-1.jsonl"),
            &[meta(json!("cli"), "codex_cli", "/w"), codex_says(1, "user", "and codex")],
        );
        let logs = [(claude.clone(), "claude-code"), (codex_dir, "codex")];
        let out = dir.path().join("data/ladder/moments.jsonl");
        let report = export(&logs, None, &out).unwrap();
        let first = exported(&out);
        assert_eq!(report["logs"], 3);
        assert_eq!(report["added"], first.len());
        assert_eq!(report["moments"]["idle|claude"], json!({"real": 1, "staged": 0}));
        assert_eq!(report["moments"]["unlabelled|codex"], json!({"real": 1, "staged": 0}));
        assert!(first.iter().any(|m| m.subagent && m.label.as_deref() == Some("idle")));
        assert!(!report.to_string().contains("half way"), "counts only");
        let mode = std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&out).unwrap().permissions());
        assert_eq!(mode & 0o777, 0o600);

        let text = std::fs::read_to_string(&out).unwrap();
        assert_eq!(export(&logs, None, &out).unwrap()["added"], 0);
        assert_eq!(std::fs::read_to_string(&out).unwrap(), text);

        // the turn ends: the moment sampled without a label gets one, in place
        let mut end = done(101, "half way");
        end["message"]["content"] = json!([]);
        rows.push(end);
        write(&main, &rows);
        std::fs::remove_file(claude.join("p/s1/subagents/agent-a.jsonl")).unwrap();
        let report = export(&logs, None, &out).unwrap();
        let after = exported(&out);
        assert_eq!((report["added"].as_u64(), report["labelled_now"].as_u64()), (Some(0), Some(1)));
        assert_eq!(after.len(), first.len()); // a deleted log's moments are kept
        let half = after.iter().find(|m| m.text.ends_with("agent: half way")).unwrap();
        assert_eq!(half.label.as_deref(), Some("idle"));
        assert_eq!(report["moments"]["idle|claude"], json!({"real": 2, "staged": 0}));
    }

    #[test]
    fn export_keeps_lines_it_cannot_read_and_can_skip_old_logs() {
        let dir = tempfile::tempdir().unwrap();
        let claude = dir.path().join("claude");
        write(&claude.join("p/old.jsonl"), &[user(0, json!("old")), done(1, "old done")]);
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(10 * 86400);
        std::fs::File::options().write(true).open(claude.join("p/old.jsonl")).unwrap().set_modified(old).unwrap();
        write(&claude.join("p/new.jsonl"), &[user(0, json!("new")), done(1, "new done")]);
        let out = dir.path().join("moments.jsonl");
        std::fs::write(&out, "half a li").unwrap();
        let report = export(&[(claude, "claude-code")], Some(5.0), &out).unwrap();
        assert_eq!(report["logs"], 1);
        let text = std::fs::read_to_string(&out).unwrap();
        assert!(text.starts_with("half a li\n"));
        assert!(exported(&out).iter().all(|m| m.session.starts_with("new@")));
    }
}
