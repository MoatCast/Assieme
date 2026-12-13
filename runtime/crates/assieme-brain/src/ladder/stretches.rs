//! Settled alarm stretches as rows of numbers: the counting features at the alarm, and how the stretch settled.
//! A row holds no text: names of detectors, a session id, times and counts only.
use crate::adapters;
use crate::ladder::counting::Alarm;
use crate::ladder::events::{self, Event, Kind, Outcome};
use crate::ladder::moments::{self, Settled};
use crate::ladder::score;
use crate::ladder::window::{self, Step};
use crate::prelude::*;
use crate::util::lock;
use serde::Serialize;
use serde_json::json;
use std::collections::HashSet;

/// What the model sees of the agent at an alarm.
#[derive(Debug, Clone, PartialEq, Default, Serialize, serde::Deserialize)]
pub struct Features {
    pub repeat_same: f64,
    pub repeat_error: f64,
    pub alternating: f64,
    pub cusum_failures: f64,
    /// The alarm's value over its threshold.
    pub alarm_ratio: f64,
    /// Calls since the turn began (the last prompt).
    pub steps_in_turn: f64,
    pub secs_in_turn: f64,
    /// Calls since the last successful edit to a file not edited before in the turn (`steps_in_turn` when none).
    pub steps_since_new_edit: f64,
    pub secs_since_new_edit: f64,
    /// Seconds since a test run in the turn passed (`secs_in_turn` when none).
    pub secs_since_pass: f64,
    /// Failed calls among the last 10.
    pub fails_last10: f64,
    /// Distinct (tool, input) among the last 10 calls.
    pub distinct_inputs_last10: f64,
    /// Trailing calls with the same tool and input as the last one.
    pub same_input_run: f64,
    /// Output tokens per call, over the last 10 calls.
    pub tokens_per_step_last10: f64,
    /// 1.0 for a Codex session.
    pub codex: f64,
    /// Calls since the last successful edit or passing test in the turn (`steps_in_turn` when none).
    pub unproductive_tail: f64,
    /// Successful edits among the last 10 calls.
    pub edits_last10: f64,
    /// Failed calls among the last 10 with the signature of the most recent failed call that has one.
    pub failing_repeats_last10: f64,
}

impl Features {
    pub const NAMES: [&'static str; 18] = [
        "repeat_same",
        "repeat_error",
        "alternating",
        "cusum_failures",
        "alarm_ratio",
        "steps_in_turn",
        "secs_in_turn",
        "steps_since_new_edit",
        "secs_since_new_edit",
        "secs_since_pass",
        "fails_last10",
        "distinct_inputs_last10",
        "same_input_run",
        "tokens_per_step_last10",
        "codex",
        "unproductive_tail",
        "edits_last10",
        "failing_repeats_last10",
    ];

    /// The values in `NAMES` order (a renamed or added field breaks this build, not the model).
    pub fn values(&self) -> [f64; 18] {
        let f = self;
        [
            f.repeat_same,
            f.repeat_error,
            f.alternating,
            f.cusum_failures,
            f.alarm_ratio,
            f.steps_in_turn,
            f.secs_in_turn,
            f.steps_since_new_edit,
            f.secs_since_new_edit,
            f.secs_since_pass,
            f.fails_last10,
            f.distinct_inputs_last10,
            f.same_input_run,
            f.tokens_per_step_last10,
            f.codex,
            f.unproductive_tail,
            f.edits_last10,
            f.failing_repeats_last10,
        ]
    }
}

/// Calls since the last successful edit or passing test, counted back from `upto` within the current turn (the whole
/// turn when there is none). Looser than `settle`'s progress rule: any edit and any passing test count.
pub(crate) fn unproductive_tail(events: &[Event], upto: usize) -> usize {
    let mut n = 0;
    for e in events[..=upto].iter().rev().take_while(|e| !matches!(e.kind, Kind::Prompt { .. })) {
        if e.kind != Kind::Call {
            continue;
        }
        if !e.edits.is_empty() || e.test.as_ref().is_some_and(|t| t.passed) {
            break;
        }
        n += 1;
    }
    n
}

/// The features at event `upto`, from the events up to and including it: nothing after the alarm is read.
pub fn features(events: &[Event], upto: usize, alarm: &Alarm, codex: bool) -> Features {
    let events = &events[..=upto];
    let secs = |a: &Event, b: &Event| (adapters::seconds(a.at) - adapters::seconds(b.at)).max(0.0);
    let calls = |r: &[Event]| r.iter().filter(|e| e.kind == Kind::Call).count() as f64;
    let start = events.iter().rposition(|e| matches!(e.kind, Kind::Prompt { .. })).unwrap_or(0);
    let (turn, last) = (&events[start..], &events[upto]);
    let (steps_in_turn, secs_in_turn) = (calls(turn), secs(last, &turn[0]));
    let (mut seen, mut fresh) = (HashSet::new(), None);
    for (i, e) in turn.iter().enumerate() {
        if e.edits.iter().filter(|f| seen.insert(f.as_str())).count() > 0 {
            fresh = Some(i);
        }
    }
    let (steps_since_new_edit, secs_since_new_edit) =
        fresh.map_or((steps_in_turn, secs_in_turn), |i| (calls(&turn[i + 1..]), secs(last, &turn[i])));
    let secs_since_pass =
        turn.iter().rfind(|e| e.test.as_ref().is_some_and(|t| t.passed)).map_or(secs_in_turn, |e| secs(last, e));
    let recent: Vec<usize> = (0..=upto).rev().filter(|&i| events[i].kind == Kind::Call).take(10).collect();
    let window = recent.last().map_or(&events[upto..], |&i| &events[i..]);
    let key = |e: &Event| (e.tool.clone(), e.input);
    let distinct = recent.iter().map(|&i| key(&events[i])).collect::<HashSet<_>>().len() as f64;
    let same_input_run = recent.iter().take_while(|&&i| key(&events[i]) == key(&events[recent[0]])).count() as f64;
    let fails = recent.iter().filter(|&&i| events[i].outcome == Outcome::Error).count() as f64;
    let edits = recent.iter().filter(|&&i| !events[i].edits.is_empty()).count() as f64;
    let failed_sig =
        recent.iter().find_map(|&i| events[i].sig.as_ref().filter(|_| events[i].outcome == Outcome::Error));
    let repeats = failed_sig.map_or(0, |s| {
        recent.iter().filter(|&&i| events[i].outcome == Outcome::Error && events[i].sig.as_ref() == Some(s)).count()
    });
    let tokens: i64 = window.iter().map(|e| e.tokens).sum();
    let on = |d: &str| f64::from(alarm.detector == d);
    Features {
        repeat_same: on("repeat_same"),
        repeat_error: on("repeat_error"),
        alternating: on("alternating"),
        cusum_failures: on("cusum_failures"),
        alarm_ratio: if alarm.threshold == 0.0 { 0.0 } else { alarm.value / alarm.threshold },
        steps_in_turn,
        secs_in_turn,
        steps_since_new_edit,
        secs_since_new_edit,
        secs_since_pass,
        fails_last10: fails,
        distinct_inputs_last10: distinct,
        same_input_run: if recent.is_empty() { 0.0 } else { same_input_run },
        tokens_per_step_last10: if recent.is_empty() { 0.0 } else { tokens as f64 / recent.len() as f64 },
        codex: f64::from(codex),
        unproductive_tail: unproductive_tail(events, upto) as f64,
        edits_last10: edits,
        failing_repeats_last10: repeats as f64,
    }
}

/// One alarm that opened a stretch, with how the stretch settled.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Stretch {
    /// As `moments::Moment::session`.
    pub session: String,
    /// "claude" or "codex".
    pub kind: String,
    pub public: bool,
    pub staged: bool,
    /// The alarm's time, unix seconds.
    pub at: f64,
    pub detector: String,
    /// The session's agent hours, the same on each of its rows.
    pub hours: f64,
    /// "stuck" when any piece of the stretch settled stuck, else "false alarm" when one did; null otherwise.
    pub label: Option<String>,
    pub features: Features,
}

/// The raw row of the call the alarm at event `fired` closes: the window to show ends there, so nothing after the
/// alarm is read. `event_rows` is `events::event_rows` of the same log.
///
/// Contract for serving: the window is `window::text`/`window::window` over all the raw rows read up to and including
/// this row, never chosen by timestamp and never built from trail events alone (they carry no raw row). A live tail
/// that holds the rows up to the alarm call's result gives the same window as this export.
pub(crate) fn alarm_row(event_rows: &[usize], fired: usize) -> usize {
    event_rows[fired]
}

/// The stretches of a stream, each with the raw row of its opening alarm. Polling alarms are left out.
fn rows_of(
    stream: &[Event],
    event_rows: &[usize],
    steps: &[Step],
    last: f64,
    codex: bool,
    base: &Stretch,
) -> Vec<(Stretch, usize)> {
    let hours = score::agent_hours(stream);
    moments::stretches_in(stream, steps, last)
        .into_iter()
        .filter(|f| !f.polling)
        .map(|f| {
            let pieces = || f.pieces.iter().map(|p| p.2);
            let label = if pieces().any(|s| s == Settled::Stuck) {
                Some("stuck")
            } else if pieces().any(|s| s == Settled::FalseAlarm) {
                Some("false alarm")
            } else {
                None
            };
            let stretch = Stretch {
                at: adapters::seconds(f.alarm.at),
                detector: f.alarm.detector.into(),
                hours,
                label: label.map(String::from),
                features: features(stream, f.fired, &f.alarm, codex),
                ..base.clone()
            };
            (stretch, alarm_row(event_rows, f.fired))
        })
        .collect()
}

/// One log's stretches. `source` is `status::Agent::source`. Subagent logs are left out: the live runner never
/// watches them.
pub fn stretches(path: &Path, source: &str, public: bool) -> Vec<Stretch> {
    with_alarm_rows(path, source, public).into_iter().map(|(s, _)| s).collect()
}

/// One log, read once for every export. A new source adds a branch here that fills the same fields.
pub(crate) struct Log {
    pub facts: moments::Facts,
    pub codex: bool,
    pub stream: events::Stream,
    pub event_rows: Vec<usize>,
    pub steps: Vec<Step>,
    /// Unix seconds of the last row with a timestamp, 0.0 when none.
    pub last: f64,
}

/// A log's rows, facts, events and steps. `None` for a subagent log or a log `moments::facts` cannot read. A new
/// source adds a branch here that fills the same fields.
pub(crate) fn read_log(path: &Path, source: &str) -> Option<Log> {
    let rows = adapters::rows(path);
    if crate::ladder::subagent_log(path, &rows) {
        return None;
    }
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let facts = moments::facts(&rows, &stem, source)?;
    let codex = facts.kind == "codex";
    let stream = if codex { events::codex(&rows) } else { events::claude(&rows) };
    let last = rows.iter().rev().find_map(|o| o.get("timestamp").and_then(crate::model::parse_ts));
    let event_rows = events::event_rows(&rows, codex);
    let steps = window::steps(&rows);
    Some(Log { facts, codex, stream, event_rows, steps, last: last.map_or(0.0, adapters::seconds) })
}

/// [`stretches`], each with the raw row of its opening alarm.
pub(crate) fn with_alarm_rows(path: &Path, source: &str, public: bool) -> Vec<(Stretch, usize)> {
    let Some(log) = read_log(path, source) else { return vec![] };
    let base = Stretch {
        session: log.facts.session,
        kind: log.facts.kind.into(),
        public,
        staged: log.facts.staged,
        at: 0.0,
        detector: String::new(),
        hours: 0.0,
        label: None,
        features: Features::default(),
    };
    rows_of(&log.stream.events, &log.event_rows, &log.steps, log.last, log.codex, &base)
}

/// Most logs read at once, and the file bytes allowed in flight: one parsed log peaks near six times its size.
const MAX_WORKERS: usize = 4;
const BUDGET_BYTES: u64 = 256 * 1024 * 1024;
/// Logs an export reads before it writes and folds their results, so results never pile up.
pub(crate) const CHUNK_LOGS: usize = 64;

/// `f` over every log on up to `MAX_WORKERS` workers, results in input order. A worker waits before reading a log
/// until its file fits `BUDGET_BYTES` beside the logs in flight (a log over the budget runs alone).
/// `logs` is (path, `status::Agent::source`, public).
pub(crate) fn par_logs<T: Send>(logs: &[(PathBuf, &str, bool)], f: impl Fn(&Path, &str, bool) -> T + Sync) -> Vec<T> {
    let workers = worker_count(std::thread::available_parallelism().map_or(1, |n| n.get()));
    par_logs_with(logs, f, workers, BUDGET_BYTES)
}

fn worker_count(cores: usize) -> usize {
    cores.min(MAX_WORKERS)
}

fn par_logs_with<T: Send>(
    logs: &[(PathBuf, &str, bool)],
    f: impl Fn(&Path, &str, bool) -> T + Sync,
    workers: usize,
    budget: u64,
) -> Vec<T> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Condvar, Mutex};
    /// Holds a log's bytes in flight; dropping it (also on a panic) frees them and wakes the waiting workers.
    struct Held<'a>(&'a (Mutex<u64>, Condvar), u64);
    impl Drop for Held<'_> {
        fn drop(&mut self) {
            *lock(&self.0.0) -= self.1;
            self.0.1.notify_all();
        }
    }
    let gate = (Mutex::new(0u64), Condvar::new());
    let next = AtomicUsize::new(0);
    let workers = workers.min(logs.len().max(1));
    let mut done: Vec<(usize, T)> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(|| {
                    let mut mine = vec![];
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some((path, source, public)) = logs.get(i) else { break };
                        let size = std::fs::metadata(path).map_or(0, |m| m.len());
                        let mut flying = lock(&gate.0);
                        while *flying != 0 && *flying + size > budget {
                            flying = gate.1.wait(flying).unwrap_or_else(|e| e.into_inner());
                        }
                        *flying += size;
                        drop(flying);
                        let _held = Held(&gate, size);
                        mine.push((i, f(path, source, *public)));
                    }
                    mine
                })
            })
            .collect();
        handles.into_iter().flat_map(|h| h.join().expect("a log worker panicked")).collect()
    });
    done.sort_by_key(|(i, _)| *i);
    done.into_iter().map(|(_, t)| t).collect()
}

/// Writes the stretches of every log under `logs` (folder, `status::Agent::source`, public) to `out`, one JSON line
/// each, and returns counts, never text: rows and sessions per label, kind and public.
pub fn export(logs: &[(PathBuf, &str, bool)], out: &Path) -> std::io::Result<Value> {
    export_chunked(logs, out, CHUNK_LOGS)
}

// Records the largest batch of results an export holds at once (tests only); it counts logs per batch, not memory.
#[cfg(test)]
thread_local!(pub(crate) static MOST_HELD: std::cell::Cell<usize> = const { std::cell::Cell::new(0) });
pub(crate) fn held(_batch: usize) {
    #[cfg(test)]
    MOST_HELD.with(|m| m.set(m.get().max(_batch)));
}

fn export_chunked(logs: &[(PathBuf, &str, bool)], out: &Path, chunk_logs: usize) -> std::io::Result<Value> {
    use std::io::Write;
    let folder = out.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    assieme_core::platform::private_dir(folder)?;
    // the owner's sessions are in it: readable by the owner alone
    let file = assieme_core::paths::replace_private(out)?;
    let mut writer = std::io::BufWriter::new(file);
    let mut cells: BTreeMap<String, (u64, BTreeSet<String>)> = BTreeMap::new();
    let mut read = 0;
    let files: Vec<_> = logs
        .iter()
        .flat_map(|(root, source, public)| adapters::glob_deep(root).into_iter().map(move |p| (p, *source, *public)))
        .collect();
    read += files.len();
    for chunk in files.chunks(chunk_logs) {
        let batch = par_logs(chunk, stretches);
        held(batch.len());
        for found in batch {
            for row in found {
                writeln!(writer, "{}", serde_json::to_string(&row)?)?;
                let cell = format!(
                    "{}|{}|{}",
                    row.label.as_deref().unwrap_or("unsettled"),
                    row.kind,
                    if row.public { "public" } else { "owner" }
                );
                let (rows, sessions) = cells.entry(cell).or_default();
                *rows += 1;
                sessions.insert(row.session);
            }
        }
    }
    writer.flush()?;
    let counts: Map<String, Value> =
        cells.into_iter().map(|(k, (rows, s))| (k, json!({"rows": rows, "sessions": s.len()}))).collect();
    Ok(json!({"logs": read, "stretches": counts, "file": out}))
}

/// Synthetic Claude Code logs for tests here and in `reader`.
#[cfg(test)]
pub(crate) mod fixture {
    use serde_json::{Value, json};

    pub fn ts(t: i64) -> String {
        jiff::Timestamp::from_second(1_795_600_800 + t).unwrap().to_string()
    }
    pub fn person(t: i64, uuid: &str) -> Value {
        json!({"type": "user", "uuid": uuid, "timestamp": ts(t), "cwd": "/w", "message": {"content": "go"}})
    }
    pub fn say(t: i64, uuid: &str, text: &str) -> Value {
        json!({"type": "assistant", "uuid": uuid, "timestamp": ts(t), "cwd": "/w", "message": {
            "id": format!("m-{uuid}"), "content": [{"type": "text", "text": text}], "stop_reason": null}})
    }
    /// A failing call of one command and its result row.
    pub fn failure(t: i64, n: usize) -> [Value; 2] {
        [
            json!({"type": "assistant", "uuid": format!("a{n}"), "timestamp": ts(t), "cwd": "/w", "message": {
                "id": format!("m{n}"), "stop_reason": "tool_use", "content": [
                    {"type": "tool_use", "id": format!("c{n}"), "name": "Bash", "input": {"command": "cargo test"}}]}}),
            json!({"type": "user", "uuid": format!("r{n}"), "timestamp": ts(t + 1), "cwd": "/w", "message": {
                "content": [{"type": "tool_result", "tool_use_id": format!("c{n}"), "is_error": true,
                    "content": "error: could not compile"}]}}),
        ]
    }
    /// A prompt and three failures (rows 0 to 6; the third result, row 6, opens the stretch), then `after`.
    pub fn loop_log(after: Vec<Value>) -> Vec<Value> {
        let mut rows = vec![person(0, "p0")];
        (1..=3).for_each(|n| rows.extend(failure(n as i64 * 10, n)));
        rows.extend(after);
        rows
    }
    pub fn codex(t: i64, payload: Value) -> Value {
        let kind = match payload["type"].as_str() {
            Some("token_count" | "task_started" | "task_complete" | "error" | "turn_aborted") => "event_msg",
            _ => "response_item",
        };
        json!({"type": kind, "timestamp": ts(t), "payload": payload})
    }
    pub fn codex_meta() -> Value {
        json!({"type": "session_meta", "timestamp": ts(0),
               "payload": {"cwd": "/w", "cli_version": "0.169.0", "source": "cli", "originator": "codex_cli"}})
    }
    /// A Codex log of `n` failing calls of one command after a prompt.
    pub fn codex_loop(n: usize) -> Vec<Value> {
        let mut rows = vec![
            codex_meta(),
            codex(0, json!({"type": "task_started"})),
            codex(0, json!({"type": "message", "role": "user", "content": [{"type": "input_text", "text": "go"}]})),
        ];
        for i in 0..n {
            let id = format!("c{i}");
            let t = 10 * (i as i64 + 1);
            rows.push(codex(
                t,
                json!({"type": "function_call", "name": "exec_command", "call_id": id,
                "arguments": "{\"cmd\": \"make\"}"}),
            ));
            rows.push(codex(t + 1, json!({"type": "function_call_output", "call_id": id, "output": "error: failed"})));
        }
        rows
    }
    pub fn write(dir: &std::path::Path, name: &str, rows: &[Value]) -> std::path::PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, rows.iter().map(|r| r.to_string() + "\n").collect::<String>()).unwrap();
        path
    }
}

#[cfg(test)]
mod tests;
