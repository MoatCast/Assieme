//! The training log: the record every training run reads. Each labelled moment of a past session with its counting
//! features, its scrubbed canonical window, its label and where the label came from, agent kind and version, a salted
//! repository id and the web sites fetched in its window. It is rebuilt from logs on the owner's Mac for each run:
//! labels settle after the moment, and the caps and deduplication are global.
use crate::adapters;
use crate::ladder::counting::Alarm;
use crate::ladder::events;
use crate::ladder::moments;
use crate::ladder::repos;
use crate::ladder::stretches::{self, Features};
use crate::ladder::window::{self, Step, What, scrub_secrets};
use crate::prelude::*;
use crate::signals::Signal;
use crate::status;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

/// One row of the training log. Rows are keyed by `(session, id)`: `id` is a text hash and repeats across sessions.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Row {
    pub id: String,
    pub session: String,
    /// "claude" or "codex".
    pub kind: String,
    pub version: Option<String>,
    pub t: f64,
    pub subagent: bool,
    pub staged: bool,
    /// "owner", or the public set's name.
    pub set: String,
    /// A salted repository id, or `none:<session>`.
    pub repo: String,
    /// Hosts fetched in the window.
    pub sites: Vec<String>,
    pub label: Option<String>,
    pub candidates: Vec<String>,
    /// "log", "hook", "claude" or "probe".
    pub source: String,
    /// The detector of the loop stretch the moment lies in, once it has fired.
    pub alarm: Option<String>,
    pub ends_with: String,
    pub features: Features,
    pub text: String,
}

/// What Claude said of a moment (`claude-labels.jsonl`).
#[derive(Deserialize, Clone, Debug, Default)]
pub struct ClaudeLabel {
    pub label: Option<String>,
    #[serde(default)]
    pub candidates: Vec<String>,
}

/// Why rows left the log, counted.
#[derive(Default, Serialize, Clone, Debug, PartialEq)]
pub struct Drops {
    pub unlabelled: u64,
    pub noise: u64,
    pub claude_unconfirmed: u64,
    pub not_scrubbed: u64,
    pub too_large: u64,
    pub frozen_session: u64,
    pub frozen_family: u64,
    pub frozen_id: u64,
    pub frozen_copy: u64,
    pub near_duplicate: u64,
    pub session_cap: u64,
    pub site_cap: u64,
    pub repo_cap_owner: u64,
    pub repo_cap_public: u64,
    pub unknown_set: u64,
}

/// Where a log comes from and what is known about its labels.
pub struct Log<'a> {
    /// `status::Agent::source`: "claude-code" or "codex".
    pub agent: &'a str,
    pub set: &'a str,
    pub salt: &'a [u8],
    pub claude: &'a HashMap<String, ClaudeLabel>,
    /// "state|kind" cells whose Claude labels passed the fact check.
    pub passing: &'a HashSet<String>,
}

/// The Claude labels by moment id. A missing file gives none.
pub fn claude_labels(path: &Path) -> HashMap<String, ClaudeLabel> {
    let Ok(text) = std::fs::read_to_string(path) else { return HashMap::new() };
    text.lines()
        .filter_map(|l| {
            let v: Value = serde_json::from_str(l).ok()?;
            Some((v.get("id")?.as_str()?.to_string(), serde_json::from_value(v).ok()?))
        })
        .collect()
}

/// The kind of a window's last line.
pub fn ends_with(text: &str) -> &'static str {
    let last = text.lines().last().unwrap_or_default();
    let starts = |p: &[&str]| p.iter().any(|p| last.starts_with(p));
    if starts(&["pending call "]) {
        "pending call"
    } else if starts(&["result "]) {
        "result"
    } else if starts(&["agent: "]) {
        "agent"
    } else if starts(&["person: ", "team: "]) {
        "person"
    } else if starts(&["api error:"]) {
        "error"
    } else if starts(&["limit:"]) {
        "limit"
    } else {
        "other"
    }
}

static URL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"https?://[^\s'"<>)\\]+"#).unwrap());
static FETCHER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(curl|wget)\b").unwrap());

/// The host of a URL, lowercase, without `user:pass@` and port; None for a host that is not public.
fn public_host(url: &str) -> Option<String> {
    let rest = url.split_once("://")?.1;
    let auth = rest.split(['/', '?', '#']).next()?;
    let auth = auth.rsplit('@').next()?;
    let host = match auth.strip_prefix('[') {
        Some(v6) => v6.split(']').next()?,
        None => auth.split(':').next()?,
    };
    let host = host.trim_end_matches('.').to_lowercase();
    if host.is_empty() || host == "localhost" || host.ends_with(".localhost") || host.ends_with(".local") {
        return None;
    }
    if host.ends_with(".ts.net") || host.contains(':') {
        return None; // an IPv6 literal is loopback, link-local or private far more often than not
    }
    let octets: Vec<u8> = host.split('.').map_while(|p| p.parse().ok()).collect();
    if octets.len() == 4 && host.split('.').count() == 4 {
        let [a, b, ..] = octets[..] else { return None };
        let private = a == 10
            || a == 127
            || a == 0
            || (a == 172 && (16..32).contains(&b))
            || (a == 192 && b == 168)
            || (a == 169 && b == 254)
            || (a == 100 && (64..128).contains(&b));
        return (!private).then_some(host);
    }
    Some(host)
}

/// The tool calls of one log row: (tool, command, url argument).
fn calls_of(o: &Map<String, Value>) -> Vec<(String, String, Option<String>)> {
    let mut out = vec![];
    if let Some(p) = o.get("payload").and_then(Value::as_object) {
        if matches!(p.get("type").and_then(Value::as_str), Some("function_call" | "custom_tool_call")) {
            let raw = p.get("arguments").or_else(|| p.get("input"));
            let parsed = raw.and_then(Value::as_str).and_then(|s| crate::util::parse_json(s).ok());
            let url = parsed.as_ref().and_then(|a| a.get("url")?.as_str().map(String::from));
            let tool = p.get("name").and_then(Value::as_str).unwrap_or_default().to_string();
            out.push((tool, adapters::codex_command(p).unwrap_or_default(), url));
        }
    } else if let Some(blocks) = o.get("message").and_then(|m| m.get("content")).and_then(Value::as_array) {
        for b in blocks.iter().filter(|b| b.get("type").and_then(Value::as_str) == Some("tool_use")) {
            let input = b.get("input");
            let get = |k: &str| input.and_then(|i| i.get(k)?.as_str()).map(String::from);
            out.push((
                b.get("name").and_then(Value::as_str).unwrap_or_default().to_string(),
                get("command").unwrap_or_default(),
                get("url"),
            ));
        }
    }
    out
}

/// The sorted, lowercased public hosts fetched by calls whose step is in the window of `text` (the window ending at
/// row `upto`): Claude `WebFetch`, a browser navigation tool, or a `curl` or `wget` command. A web search with no URL
/// adds no site.
// shortcut: a row holding several calls counts all of them when one is in the window; the rows are nearly always one call
pub(crate) fn sites(rows: &[Map<String, Value>], steps: &[Step], upto: usize, text: &str) -> Vec<String> {
    let end = steps.partition_point(|s| s.row <= upto);
    let (mut found, mut seen) = (BTreeSet::new(), BTreeSet::new());
    for s in steps[..end].iter().rev().filter(|s| !s.line.is_empty()).take(text.lines().count()) {
        if !matches!(s.what, What::Call { .. }) || !seen.insert(s.row) {
            continue;
        }
        for (tool, command, url) in calls_of(&rows[s.row]) {
            let lower = tool.to_lowercase();
            let navigates = lower == "webfetch" || ["navigate", "goto", "open_url"].iter().any(|n| lower.contains(n));
            let mut urls: Vec<String> = url.into_iter().filter(|_| navigates).collect();
            if FETCHER.is_match(&command) {
                urls.extend(URL.find_iter(&command).map(|m| m.as_str().to_string()));
            }
            found.extend(urls.iter().filter_map(|u| public_host(u)));
        }
    }
    found.into_iter().collect()
}

/// A folder no project is meant by.
fn generic(cwd: &str) -> bool {
    let c = cwd.trim_end_matches('/');
    let parts: Vec<&str> = c.split('/').collect();
    c.is_empty()
        || ["/tmp", "/private/tmp", "/root", "/workspace", "/app", "/code", "/src", "/repo", "/project"].contains(&c)
        || (parts.len() == 3 && parts[0].is_empty() && matches!(parts[1], "Users" | "home"))
}

static GIT_ROOTS: LazyLock<Mutex<HashMap<String, Option<String>>>> = LazyLock::new(Mutex::default);

/// A salted repository id: the main working tree `git` finds for `cwd`, else the cwd as written with its worktree
/// suffix cut (a public contributor's paths do not exist on this Mac), so one project's sessions share an id;
/// `none:<session>` when there is no cwd or it is a generic folder.
pub fn repo(cwd: Option<&str>, session: &str, salt: &[u8]) -> String {
    let Some(cwd) = cwd.filter(|c| !generic(c)) else { return format!("none:{session}") };
    let found = {
        let mut cache = GIT_ROOTS.lock().unwrap_or_else(|e| e.into_inner());
        cache.entry(cwd.to_string()).or_insert_with(|| repos::git_root(cwd)).clone()
    };
    repos::repo_id(&found.unwrap_or_else(|| repos::cut(cwd).to_string()), salt)
}

/// A hook's row whose window cannot show its label is noise: `asking` needs a last line that is a pending call;
/// `failed` and `at a limit` need an error or limit line among the last 3.
fn hidden(source: &str, label: Option<&str>, text: &str) -> bool {
    let last: Vec<&str> = text.lines().rev().take(3).collect();
    let shows = |p: &str| last.iter().any(|l| l.starts_with(p));
    source == "hook"
        && match label {
            Some("asking") => !last.first().is_some_and(|l| l.starts_with("pending call ")),
            Some("failed" | "at a limit") => !(shows("api error:") || shows("limit:")),
            _ => false,
        }
}

fn blank(codex: bool) -> Features {
    Features { codex: f64::from(codex), ..Features::default() }
}

/// One log's training rows: every moment with a label or candidates, the facts first, then the Claude labels that
/// passed the fact check. `signals` gives up the log's session's hook signals.
pub fn rows(path: &Path, log: &Log, signals: &mut BTreeMap<String, Vec<Signal>>, drops: &mut Drops) -> Vec<Row> {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let raw = adapters::rows(path);
    let nested = super::subagent_log(path, &raw);
    // the hooks' `session_id`: Claude Code names its log after it, Codex writes it in its first row
    let id = if log.agent == "codex" {
        let meta = raw.iter().find(|o| o.get("type").and_then(Value::as_str) == Some("session_meta"));
        adapters::get_str(meta.and_then(|o| o.get("payload")).and_then(Value::as_object), "id")
            .unwrap_or_default()
            .to_string()
    } else {
        stem.clone()
    };
    let own = signals.remove(&id).unwrap_or_default();
    let Some(facts) = moments::facts(&raw, &stem, log.agent) else { return vec![] };
    let (found, _) = moments::from_rows(&raw, &stem, log.agent, nested, status::now_utc(), &own);
    let codex = facts.kind == "codex";
    let steps = window::steps(&raw);
    let stream = if codex { events::codex(&raw) } else { events::claude(&raw) };
    let last = raw.iter().rev().find_map(|o| o.get("timestamp").and_then(crate::model::parse_ts));
    let spans: Vec<_> = moments::stretches_in(&stream.events, &steps, last.map_or(0.0, adapters::seconds))
        .into_iter()
        .filter_map(|f| Some((f.pieces.first()?.0, f.pieces.last()?.1, f)))
        .collect();
    let mut out = vec![];
    for m in found {
        let (mut label, mut candidates, mut source) = (m.label.clone(), m.candidates.clone(), m.source.clone());
        if label.is_none()
            && let Some(said) = log.claude.get(&m.id)
        {
            let states: Vec<&String> = said.candidates.iter().chain(&said.label).collect();
            let passes = !states.is_empty() && states.iter().all(|s| log.passing.contains(&format!("{s}|{}", m.kind)));
            if candidates.is_empty() && passes {
                (label, candidates, source) = (said.label.clone(), said.candidates.clone(), "claude".into());
            } else {
                drops.claude_unconfirmed += 1;
            }
        }
        if label.is_none() && candidates.is_empty() {
            drops.unlabelled += 1;
            continue;
        }
        if hidden(&source, label.as_deref(), &m.text) {
            drops.noise += 1;
            continue;
        }
        if m.text != scrub_secrets(&m.text) {
            drops.not_scrubbed += 1;
            continue;
        }
        let upto = stream.events.partition_point(|e| adapters::seconds(e.at) <= m.t).checked_sub(1);
        let span =
            spans.iter().find(|(from, to, f)| (*from..*to).contains(&m.t) && m.t >= adapters::seconds(f.alarm.at));
        let features = match upto {
            None => blank(codex),
            Some(upto) => {
                let alarm = span.map(|s| s.2.alarm.clone()).unwrap_or(Alarm {
                    detector: "",
                    at: stream.events[upto].at,
                    since: stream.events[upto].at,
                    value: 0.0,
                    threshold: 0.0,
                });
                stretches::features(&stream.events, upto, &alarm, codex)
            }
        };
        let cwd = facts.about.cwd.get(m.row).cloned().flatten();
        out.push(Row {
            sites: sites(&raw, &steps, m.row, &m.text),
            repo: repo(cwd.as_deref(), &m.session, log.salt),
            alarm: span.map(|s| s.2.alarm.detector.to_string()),
            ends_with: ends_with(&m.text).into(),
            id: m.id,
            session: m.session,
            kind: m.kind,
            version: m.version,
            t: m.t,
            subagent: m.subagent,
            staged: m.staged,
            set: log.set.into(),
            label,
            candidates,
            source,
            features,
            text: m.text,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const SALT: &[u8] = b"salt";
    fn at(s: i64) -> String {
        Timestamp::from_second(1_795_600_800 + s).unwrap().to_string()
    }
    fn user(s: i64, content: Value) -> Value {
        json!({"type": "user", "timestamp": at(s), "cwd": "/w/p", "version": "2.1.0", "message": {"content": content}})
    }
    fn say(s: i64, text: &str) -> Value {
        json!({"type": "assistant", "timestamp": at(s), "cwd": "/w/p", "version": "2.1.0",
               "message": {"id": format!("m{s}"), "content": [{"type": "text", "text": text}], "stop_reason": null}})
    }
    fn call(s: i64, id: &str, name: &str, input: Value) -> Value {
        json!({"type": "assistant", "timestamp": at(s), "cwd": "/w/p",
               "message": {"content": [{"type": "tool_use", "id": id, "name": name, "input": input}]}})
    }
    fn result(s: i64, id: &str, error: bool, out: &str) -> Value {
        user(s, json!([{"type": "tool_result", "tool_use_id": id, "is_error": error, "content": out}]))
    }
    fn bash(s: i64, id: &str, cmd: &str) -> Vec<Value> {
        vec![call(s, id, "Bash", json!({"command": cmd})), result(s + 1, id, false, "ok")]
    }
    fn write(dir: &Path, name: &str, rows: &[Value]) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, rows.iter().map(|r| format!("{r}\n")).collect::<String>()).unwrap();
        path
    }
    fn read_with(
        rows: &[Value],
        claude: &HashMap<String, ClaudeLabel>,
        passing: &[&str],
    ) -> (Vec<Row>, Drops, Vec<moments::Moment>) {
        let dir = tempfile::tempdir().unwrap();
        let path = write(dir.path(), "s1.jsonl", rows);
        let passing = passing.iter().map(|s| s.to_string()).collect();
        let log = Log { agent: "claude-code", set: "owner", salt: SALT, claude, passing: &passing };
        let mut drops = Drops::default();
        let found = rows_of(&path, &log, &mut drops);
        (found, drops, moments::moments(&path, "claude-code"))
    }
    fn rows_of(path: &Path, log: &Log, drops: &mut Drops) -> Vec<Row> {
        rows(path, log, &mut BTreeMap::new(), drops)
    }
    fn read(rows: &[Value]) -> Vec<Row> {
        read_with(rows, &HashMap::new(), &[]).0
    }
    /// Three failures of one command (the alarm fires on the third, at 91), then a new prompt.
    fn looping() -> Vec<Value> {
        let mut rows = vec![user(0, json!("make the test pass"))];
        for k in 0..crate::ladder::counting::REPEAT_ERROR as i64 {
            let (s, id) = (10 + 40 * k, format!("t{k}"));
            rows.push(call(s, &id, "Bash", json!({"command": "cargo test parser"})));
            rows.push(result(s + 1, &id, true, "test parser ... FAILED"));
            rows.push(say(s + 20, &format!("trying again {}", "x".repeat(k as usize))));
        }
        rows.extend([say(150, "still stuck"), say(230, "and again")]);
        rows.push(user(800, json!("try another way")));
        for r in &mut rows {
            r["cwd"] = json!("/Users/me/project");
        }
        rows
    }
    fn done(s: i64, text: &str) -> Value {
        let mut row = say(s, text);
        row["message"]["stop_reason"] = json!("end_turn");
        row
    }
    fn secs(r: &Row) -> i64 {
        r.t as i64 - 1_795_600_800
    }

    #[test]
    fn features_ignore_events_after_the_moment() {
        let mut rows = vec![user(0, json!("go"))];
        for k in 0..3 {
            rows.extend(bash(10 + 40 * k, &format!("c{k}"), &format!("make {k}")));
        }
        let found = read(&rows);
        let steps: Vec<(i64, f64)> = found
            .iter()
            .filter(|r| r.label.as_deref() == Some("working"))
            .map(|r| (secs(r), r.features.steps_in_turn))
            .collect();
        assert_eq!(steps.first(), Some(&(10, 0.0)));
        assert_eq!(steps.last().map(|s| s.1), Some(2.0)); // an event counts once its result is in
        assert!(steps.iter().all(|(t, n)| *n == ((t - 10) / 40) as f64), "{steps:?}");
    }

    #[test]
    fn alarm_fields_are_zero_before_the_alarm_fires() {
        let found = read(&looping());
        let before: Vec<_> = found.iter().filter(|r| secs(r) < 91).collect();
        let after: Vec<_> = found.iter().filter(|r| secs(r) >= 91 && secs(r) < 800).collect();
        assert!(!before.is_empty() && !after.is_empty());
        for r in before {
            assert!(r.alarm.is_none() && r.features.repeat_error == 0.0 && r.features.alarm_ratio == 0.0, "{r:?}");
        }
        // a moment inside the fired stretch names its alarm and carries its fields
        for r in after {
            assert_eq!(r.alarm.as_deref(), Some("repeat_error"));
            assert_eq!(r.features.repeat_error, 1.0);
            assert!(r.features.alarm_ratio > 0.0);
        }
    }

    #[test]
    fn a_moment_before_any_event_gets_zero_features() {
        assert_eq!(blank(false), Features::default());
        assert_eq!(blank(true).codex, 1.0);
        let err = json!({"type": "assistant", "timestamp": at(0), "isApiErrorMessage": true, "error": "rate_limit",
                         "message": {"content": [{"type": "text", "text": "limit"}], "stop_reason": "stop_sequence"}});
        let found = read(&[err, user(5, json!("hi"))]);
        assert!(found.iter().all(|r| r.features == Features::default()), "{found:?}");
    }

    /// The id of the first unscored moment-without-label of a log, or of one with candidates.
    fn unlabelled(found: &[moments::Moment]) -> Vec<&moments::Moment> {
        found.iter().filter(|m| m.label.is_none() && m.candidates.is_empty()).collect()
    }
    fn plain() -> Vec<Value> {
        vec![user(0, json!("go")), say(5, "first"), say(100, "second"), say(200, "third")]
    }
    fn said(label: Option<&str>, candidates: &[&str]) -> ClaudeLabel {
        ClaudeLabel { label: label.map(String::from), candidates: candidates.iter().map(|s| s.to_string()).collect() }
    }

    #[test]
    fn a_claude_label_needs_every_candidate_cell_to_pass() {
        let (_, _, found) = read_with(&plain(), &HashMap::new(), &[]);
        let id = unlabelled(&found)[0].id.clone();
        let one = HashMap::from([(id.clone(), said(Some("asking"), &["asking"]))]);
        let (rows, drops, _) = read_with(&plain(), &one, &["asking|claude"]);
        let row = rows.iter().find(|r| r.id == id).unwrap();
        assert_eq!((row.label.as_deref(), row.source.as_str()), (Some("asking"), "claude"));
        assert_eq!(drops.claude_unconfirmed, 0);
        let two = HashMap::from([(id.clone(), said(None, &["asking", "idle"]))]);
        let (rows, drops, _) = read_with(&plain(), &two, &["asking|claude"]);
        assert!(rows.iter().all(|r| r.id != id));
        assert_eq!((drops.claude_unconfirmed, drops.unlabelled > 0), (1, true));
    }

    #[test]
    fn a_claude_label_never_settles_an_unscored_stretch() {
        let (_, _, found) = read_with(
            &{
                let mut r = looping();
                r.truncate(r.len() - 1);
                r
            },
            &HashMap::new(),
            &[],
        );
        let both = found.iter().find(|m| m.label.is_none() && m.candidates.len() == 2).expect("an unscored moment");
        let claude = HashMap::from([(both.id.clone(), said(Some("working"), &["working"]))]);
        let mut rows = looping();
        rows.truncate(rows.len() - 1);
        let (out, drops, _) = read_with(&rows, &claude, &["working|claude"]);
        let row = out.iter().find(|r| r.id == both.id).unwrap();
        assert_eq!((row.label.clone(), row.candidates.len(), row.source.as_str()), (None, 2, "log"));
        assert_eq!(drops.claude_unconfirmed, 1);
    }

    #[test]
    fn a_fact_label_wins_over_a_claude_label() {
        let mut rows = vec![user(0, json!("go"))];
        rows.extend(bash(10, "c", "make"));
        let (_, _, found) = read_with(&rows, &HashMap::new(), &[]);
        let fact = found.iter().find(|m| m.label.as_deref() == Some("working")).unwrap();
        let claude = HashMap::from([(fact.id.clone(), said(Some("idle"), &["idle"]))]);
        let (out, _, _) = read_with(&rows, &claude, &["idle|claude"]);
        let row = out.iter().find(|r| r.id == fact.id).unwrap();
        assert_eq!((row.label.as_deref(), row.source.as_str()), (Some("working"), "log"));
    }

    #[test]
    fn a_hook_asking_row_without_a_pending_call_is_noise() {
        assert!(hidden("hook", Some("asking"), "person: go\nagent: ok"));
        assert!(!hidden("hook", Some("asking"), "person: go\npending call Bash: make"));
        assert!(!hidden("log", Some("asking"), "person: go\nagent: ok"));
    }

    #[test]
    fn a_codex_hook_failure_with_no_error_line_is_noise() {
        assert!(hidden("hook", Some("failed"), "person: go\nagent: a\nagent: b\nagent: c"));
        assert!(!hidden("hook", Some("failed"), "person: go\napi error: boom\nagent: b"));
        assert!(!hidden("hook", Some("at a limit"), "person: go\nlimit: five_hour\nagent: b"));
    }

    #[test]
    fn ends_with_names_each_line_kind() {
        for (text, kind) in [
            ("a\npending call Bash: x", "pending call"),
            ("a\nresult Bash ok: x", "result"),
            ("a\nagent: x", "agent"),
            ("a\nperson: x", "person"),
            ("a\nteam: x", "person"),
            ("a\napi error: x", "error"),
            ("a\nlimit: x", "limit"),
            ("a\ncompact", "other"),
        ] {
            assert_eq!(ends_with(text), kind, "{text}");
        }
    }

    fn sites_of(rows: &[Value]) -> Vec<String> {
        let dir = tempfile::tempdir().unwrap();
        let path = write(dir.path(), "s.jsonl", rows);
        let raw = adapters::rows(&path);
        let steps = window::steps(&raw);
        let upto = raw.len() - 1;
        sites(&raw, &steps, upto, &window::text(&steps, upto))
    }

    #[test]
    fn sites_lists_fetched_public_hosts_in_the_window() {
        let mut rows = vec![user(0, json!("read"))];
        rows.push(call(10, "w", "WebFetch", json!({"url": "https://Example.org/a", "prompt": "x"})));
        rows.push(result(11, "w", false, "page"));
        for (k, cmd) in [
            "curl https://u:p@docs.rs/x",
            "curl http://localhost:3000",
            "curl http://192.168.1.4",
            "wget http://100.101.1.2/x",
            "curl http://pc.local",
            "curl http://box.ts.net/x",
            "git clone https://github.com/a/b",
        ]
        .iter()
        .enumerate()
        {
            rows.extend(bash(20 + 10 * k as i64, &format!("b{k}"), cmd));
        }
        rows.push(call(100, "s", "WebSearch", json!({"query": "rust sftp"})));
        rows.push(result(101, "s", false, "results"));
        assert_eq!(sites_of(&rows), ["docs.rs", "example.org"]);
    }

    #[test]
    fn a_fetch_cut_out_of_the_window_gives_none() {
        let mut rows = vec![user(0, json!("read"))];
        rows.push(call(10, "w", "WebFetch", json!({"url": "https://example.org/a"})));
        rows.push(result(11, "w", false, "page"));
        for k in 0..60 {
            rows.push(say(20 + k, &format!("{}{}", "word ".repeat(55), "z".repeat(k as usize % 7))));
        }
        assert!(sites_of(&rows).is_empty());
    }

    #[test]
    fn codex_sites_come_from_curl_and_a_web_search_adds_none() {
        let codex = |s: i64, p: Value| json!({"type": "response_item", "timestamp": at(s), "payload": p});
        let rows = vec![
            codex(1, json!({"type": "message", "role": "user", "content": [{"type": "input_text", "text": "go"}]})),
            codex(
                2,
                json!({"type": "function_call", "name": "exec_command", "call_id": "c",
                            "arguments": "{\"cmd\": \"curl -s https://api.example.com/v1\"}"}),
            ),
            codex(3, json!({"type": "function_call_output", "call_id": "c", "output": "ok"})),
            codex(4, json!({"type": "web_search_call", "action": {"type": "search", "query": "https://other.org"}})),
        ];
        assert_eq!(sites_of(&rows), ["api.example.com"]);
    }

    #[test]
    fn repo_ids_follow_the_cwd() {
        let a = repo(Some("/home/u/proj"), "s1", SALT);
        assert_eq!(a, repo(Some("/home/u/proj"), "s2", SALT));
        assert_ne!(a, repo(Some("/home/u/proj"), "s1", b"other"));
        assert_ne!(a, repo(Some("/home/u/proj2"), "s1", SALT));
        assert_eq!(a, repo(Some("/home/u/proj/.claude/worktrees/x"), "s3", SALT));
        let none =
            [repo(None, "s1", SALT), repo(Some("/workspace"), "s2", SALT), repo(Some("/workspace/"), "s3", SALT)];
        assert!(none.iter().all(|r| r.starts_with("none:")) && none.iter().collect::<BTreeSet<_>>().len() == 3);
        assert!(repo(Some("/Users/me"), "s4", SALT).starts_with("none:"));
    }

    #[test]
    fn a_session_whose_rows_change_cwd_gives_each_row_its_own_repo() {
        let mut rows = vec![user(0, json!("go"))];
        rows.extend(bash(10, "a", "make"));
        rows.extend(bash(60, "b", "make again"));
        for r in &mut rows[3..] {
            r["cwd"] = json!("/home/u/other");
        }
        let found = read(&rows);
        let repos: BTreeSet<_> = found.iter().map(|r| r.repo.clone()).collect();
        assert_eq!(repos.len(), 2, "{repos:?}");
    }

    #[test]
    fn a_row_holds_no_raw_web_text_beyond_the_window() {
        let mut rows = vec![user(0, json!("read"))];
        rows.push(call(10, "w", "WebFetch", json!({"url": "https://example.org/a"})));
        rows.push(result(11, "w", false, &"Q".repeat(10_000)));
        rows.push(done(100, "done"));
        assert!(read(&rows).iter().any(|r| r.text.contains("result Bash") || r.text.contains("result WebFetch")));
        for r in read(&rows) {
            assert!(!serde_json::to_string(&r).unwrap().contains(&"Q".repeat(300)));
            assert!(r.text.len() <= window::WINDOW_BYTES);
        }
    }

    #[test]
    fn a_secret_in_a_result_never_reaches_a_row() {
        let secrets = [
            format!("{}{}", "sk-", "ant-api03-abcdefabcdef"),
            format!("{}={}", "PASSWOR", "D=hunter2hunter2"),
            format!("{}{}", "hf", "_abcdefghijabcdefghijabcdefghijab"),
        ];
        let mut rows = vec![user(0, json!("go"))];
        rows.push(call(10, "c", "Bash", json!({"command": "env"})));
        rows.push(result(11, "c", false, &format!("{}\nend", secrets.join("\n"))));
        rows.push(done(100, "ok"));
        let all = serde_json::to_string(&read(&rows)).unwrap();
        assert!(all.contains("<secret>"));
        for s in ["abcdefabcdef", "hunter2hunter2", "abcdefghijabcdefghij"] {
            assert!(!all.contains(s), "{s}");
        }
    }
}
