//! A labelled point at every `EVERY`-th call of every turn, settled by the ladder's own rule (`moments::settle`).
//! A point holds no text: a session id, label names, times and counts only.
use crate::adapters;
use crate::ladder::counting::Alarm;
use crate::ladder::events::{Kind, Outcome};
use crate::ladder::moments::{self, Settled};
use crate::ladder::stretches::{self, Log};
use crate::ladder::window::What;
use crate::prelude::*;
use serde::Serialize;
use serde_json::json;

pub const EVERY: usize = 5;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Point {
    pub session: String,
    pub kind: String,
    pub public: bool,
    pub staged: bool,
    /// The candidate call's time, unix seconds.
    pub at: f64,
    /// 1-based call number within its turn (a multiple of `every`).
    pub call: usize,
    /// "stuck" | "progress" | None (censored).
    pub label: Option<String>,
    /// "progress" | "interrupted" | "timeout" | "censored".
    pub how: String,
    /// How the turn ended: "stop" | "prompt" | "interrupt" | "log_end".
    pub end: String,
    /// Seconds from the candidate to: the progress ("progress"), the interruption ("interrupted"), 600 ("timeout"),
    /// the turn's end ("censored").
    pub observed: f64,
    /// Seconds from the candidate to the next event (a long-running call shows here).
    pub gap_after: f64,
    pub polling: bool,
    pub features: stretches::Features,
}

/// No alarm fired at a turn point: the five alarm features are 0.
fn no_alarm(at: Timestamp) -> Alarm {
    Alarm { detector: "", at, since: at, value: 0.0, threshold: 0.0 }
}

/// The points of one log, each with the raw row of its call (`stretches::alarm_row`, the alarm windows' contract).
/// A turn runs from a prompt (or the first event) to the earliest of the next prompt or stop, the first plain
/// interruption after its start, and the log's last row; each one is settled over its own events and steps only.
pub(crate) fn points(log: &Log, every: usize, public: bool) -> Vec<(Point, usize)> {
    assert!(every > 0, "every must be positive");
    let events = &log.stream.events;
    let at = |i: usize| adapters::seconds(events[i].at);
    let starts: Vec<usize> =
        (0..events.len()).filter(|&i| i == 0 || matches!(events[i].kind, Kind::Prompt { .. })).collect();
    let mut out = vec![];
    for (n, &s) in starts.iter().enumerate() {
        let next = starts.get(n + 1).copied().unwrap_or(events.len());
        let turn = &events[s..next];
        let start_row = log.event_rows[s];
        let end_row = log.event_rows.get(next).copied().unwrap_or(usize::MAX);
        let steps = {
            // after the opening row: an interruption that opens the turn ends the one before, not this one
            let from = log.steps.partition_point(|st| st.row <= start_row);
            let to = log.steps.partition_point(|st| st.row <= end_row);
            &log.steps[from..to.max(from)]
        };
        // Codex's `turn_aborted` is a step, not an event; Claude's interruption is a prompt event and a step at once
        let interrupt = (steps.iter())
            .filter(|st| st.what == What::Aborted { at_tool: false })
            .find_map(|st| st.at.map(adapters::seconds));
        let ended = (s + 1..next)
            .find(|&i| events[i].kind == Kind::Stop)
            .map(|i| (at(i), "stop"))
            .or((next < events.len()).then(|| (at(next), "prompt")));
        let (end, how_ended) = match (interrupt, ended) {
            (Some(a), e) if e.is_none_or(|(t, _)| a <= t) => (a, "interrupt"),
            (_, Some(e)) => e,
            _ => (log.last, "log_end"),
        };
        // as `moments::stretches_in` does for a stretch still open at the log's end, so its last row is read
        let to = if how_ended == "log_end" { f64::INFINITY } else { end };
        let calls = (s..next).filter(|&i| events[i].kind == Kind::Call);
        let mut previous = None;
        for (k, i) in calls.enumerate() {
            let e = &events[i];
            let polling = e.outcome == Outcome::Ok && previous == Some((&e.tool, e.input));
            previous = Some((&e.tool, e.input));
            let t = at(i);
            if (k + 1) % every != 0 || t >= end {
                continue;
            }
            let pieces = moments::settle(turn, steps, at(s), (i - s, t, polling), to, log.last);
            let progress = pieces.iter().find(|p| p.2 == Settled::FalseAlarm).map(|p| p.1);
            let stuck = pieces.iter().any(|p| p.2 == Settled::Stuck);
            let (label, how, observed) = match (stuck, progress) {
                // a later interruption settles it only through the 10-minute stretch before it: that is a timeout
                (true, _) if how_ended == "interrupt" && end - t <= moments::SETTLE_WITHIN_S => {
                    (Some("stuck"), "interrupted", end - t)
                }
                (true, _) => (Some("stuck"), "timeout", moments::SETTLE_WITHIN_S),
                (false, Some(p)) => (Some("progress"), "progress", p - t),
                _ => (None, "censored", end - t),
            };
            let point = Point {
                session: log.facts.session.clone(),
                kind: log.facts.kind.into(),
                public,
                staged: log.facts.staged,
                at: t,
                call: k + 1,
                label: label.map(String::from),
                how: how.into(),
                end: how_ended.into(),
                observed,
                gap_after: if i + 1 < events.len() { at(i + 1) - t } else { log.last - t },
                polling,
                features: stretches::features(events, i, &no_alarm(e.at), log.codex),
            };
            out.push((point, stretches::alarm_row(&log.event_rows, i)));
        }
    }
    out
}

/// Writes the points of every log under `logs` (folder, `status::Agent::source`, public) to `out`, one JSON line
/// each, and returns counts, never text: rows and sessions per label, kind and public, and points per how and end.
/// Logs are read on every core; lines are written in input order, so the file is the same on every run.
pub fn export(logs: &[(PathBuf, &str, bool)], every: usize, out: &Path) -> std::io::Result<Value> {
    export_chunked(logs, every, out, stretches::CHUNK_LOGS)
}

fn export_chunked(
    logs: &[(PathBuf, &str, bool)],
    every: usize,
    out: &Path,
    chunk_logs: usize,
) -> std::io::Result<Value> {
    use std::io::Write;
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    assert!(every > 0, "every must be positive");
    let folder = out.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(folder)?;
    // the owner's sessions are in it: readable by the owner alone
    let file = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(out)?;
    let mut writer = std::io::BufWriter::new(file);
    let files: Vec<_> = logs
        .iter()
        .flat_map(|(root, source, public)| adapters::glob_deep(root).into_iter().map(move |p| (p, *source, *public)))
        .collect();
    let mut cells: BTreeMap<String, (u64, BTreeSet<String>)> = BTreeMap::new();
    let mut ends: BTreeMap<String, u64> = BTreeMap::new();
    for chunk in files.chunks(chunk_logs) {
        let found = stretches::par_logs(chunk, |path, source, public| {
            stretches::read_log(path, source).map(|log| points(&log, every, public)).unwrap_or_default()
        });
        stretches::held(found.len());
        for (point, _) in found.into_iter().flatten() {
            writeln!(writer, "{}", serde_json::to_string(&point)?)?;
            let label = point.label.as_deref().unwrap_or("censored");
            let cell = format!("{label}|{}|{}", point.kind, if point.public { "public" } else { "owner" });
            let (rows, sessions) = cells.entry(cell).or_default();
            *rows += 1;
            sessions.insert(point.session);
            *ends.entry(format!("{}|{}", point.how, point.end)).or_default() += 1;
        }
    }
    writer.flush()?;
    let counts: Map<String, Value> =
        cells.into_iter().map(|(k, (rows, s))| (k, json!({"rows": rows, "sessions": s.len()}))).collect();
    Ok(json!({"logs": files.len(), "points": counts, "ends": ends, "file": out}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ladder::stretches::fixture::*;

    fn log_of(rows: &[Value], source: &str) -> Option<Log> {
        let dir = tempfile::tempdir().unwrap();
        stretches::read_log(&write(dir.path(), "s.jsonl", rows), source)
    }
    fn got(rows: &[Value]) -> Vec<Point> {
        points(&log_of(rows, "claude-code").unwrap(), EVERY, false).into_iter().map(|p| p.0).collect()
    }
    fn secs(t: i64) -> f64 {
        adapters::seconds(jiff::Timestamp::from_second(1_795_600_800 + t).unwrap())
    }
    /// A failing call whose result, and so its event, is at `t`.
    fn fail(t: i64, n: usize) -> [Value; 2] {
        failure(t - 1, n)
    }
    /// A successful call of `command` whose result is at `t`.
    fn ok(t: i64, n: usize, command: &str) -> [Value; 2] {
        [
            json!({"type": "assistant", "uuid": format!("a{n}"), "timestamp": ts(t - 1), "cwd": "/w", "message": {
                "id": format!("m{n}"), "stop_reason": "tool_use", "content": [
                    {"type": "tool_use", "id": format!("c{n}"), "name": "Bash", "input": {"command": command}}]}}),
            json!({"type": "user", "uuid": format!("r{n}"), "timestamp": ts(t), "cwd": "/w", "message": {
                "content": [{"type": "tool_result", "tool_use_id": format!("c{n}"), "content": "fine"}]}}),
        ]
    }
    /// A successful write of a new file, its result at `t`.
    fn new_file(t: i64, n: usize) -> [Value; 2] {
        [
            json!({"type": "assistant", "uuid": format!("a{n}"), "timestamp": ts(t - 1), "cwd": "/w", "message": {
                "id": format!("m{n}"), "stop_reason": "tool_use", "content": [
                    {"type": "tool_use", "id": format!("c{n}"), "name": "Write",
                     "input": {"file_path": "/w/src/brand_new.rs", "content": "fn main() {}"}}]}}),
            json!({"type": "user", "uuid": format!("r{n}"), "timestamp": ts(t), "cwd": "/w", "message": {
                "content": [{"type": "tool_result", "tool_use_id": format!("c{n}"), "content": "written"}]}}),
        ]
    }
    fn stop(t: i64) -> Value {
        json!({"type": "assistant", "uuid": format!("e{t}"), "timestamp": ts(t), "cwd": "/w", "message": {
            "id": format!("me{t}"), "content": [{"type": "text", "text": "done"}], "stop_reason": "end_turn"}})
    }
    fn said_by_person(t: i64, text: &str) -> Value {
        json!({"type": "user", "uuid": format!("u{t}"), "timestamp": ts(t), "cwd": "/w", "message": {"content": text}})
    }
    /// A prompt at 0 and failing calls at 10, 20, …, 10 × `n`.
    fn five_fails(n: usize) -> Vec<Value> {
        let mut rows = vec![person(0, "p0")];
        (1..=n).for_each(|i| rows.extend(fail(10 * i as i64, i)));
        rows
    }
    fn only(points: &[Point]) -> &Point {
        assert_eq!(points.len(), 1, "{points:?}");
        &points[0]
    }

    #[test]
    fn a_new_file_edit_within_ten_minutes_is_progress() {
        let mut rows = five_fails(5);
        rows.extend(new_file(170, 6));
        let p = only(&got(&rows)).clone();
        assert_eq!((p.call, p.at), (5, secs(50)));
        assert_eq!((p.label.as_deref(), p.how.as_str(), p.observed), (Some("progress"), "progress", 120.0));
    }

    #[test]
    fn ten_minutes_without_progress_is_stuck() {
        let mut rows = vec![person(0, "p0")];
        (1..=20).for_each(|i| rows.extend(fail(60 * i as i64, i)));
        rows.push(stop(1300));
        let points = got(&rows);
        let p = &points[0];
        assert_eq!((p.call, p.at), (5, secs(300)));
        assert_eq!((p.label.as_deref(), p.how.as_str(), p.observed), (Some("stuck"), "timeout", 600.0));
        assert_eq!(p.end, "stop");
        assert_eq!(points.iter().map(|p| p.call).collect::<Vec<_>>(), [5, 10, 15, 20]);
    }

    #[test]
    fn a_turn_ending_early_is_censored() {
        let mut rows = five_fails(5);
        rows.push(person(250, "p1"));
        let p = only(&got(&rows)).clone();
        assert_eq!((p.label, p.how.as_str(), p.observed, p.end.as_str()), (None, "censored", 200.0, "prompt"));
    }

    #[test]
    fn a_declined_prompt_is_censored_esc_or_a_plain_interruption_is_stuck() {
        let marker = "[Request interrupted by user for tool use]";
        let stopped = |out: &str| {
            let mut rows = five_fails(5);
            let [call, mut result] = failure(190, 6);
            result["message"]["content"][0]["content"] = json!(out);
            rows.extend([call, result, said_by_person(200, marker)]);
            only(&got(&rows)).clone()
        };
        let p = stopped("The user doesn't want to proceed with this tool use. The tool use was rejected");
        assert_eq!((p.label, p.how.as_str(), p.observed), (None, "censored", 150.0));
        let p = stopped(marker);
        assert_eq!((p.label.as_deref(), p.how.as_str(), p.observed), (Some("stuck"), "interrupted", 150.0));
        let mut rows = five_fails(5);
        rows.push(said_by_person(200, "[Request interrupted by user]"));
        let p = only(&got(&rows)).clone();
        assert_eq!((p.label.as_deref(), p.how.as_str(), p.observed), (Some("stuck"), "interrupted", 150.0));
        assert_eq!(p.end, "interrupt");
    }

    #[test]
    fn an_interruption_after_ten_minutes_is_a_timeout() {
        let mut rows = five_fails(5);
        rows.push(said_by_person(750, "[Request interrupted by user]"));
        let p = only(&got(&rows)).clone();
        assert_eq!((p.label.as_deref(), p.how.as_str(), p.observed), (Some("stuck"), "timeout", 600.0));
        assert_eq!(p.end, "interrupt");
    }

    #[test]
    fn the_interruption_that_opens_a_turn_does_not_settle_it() {
        let mut rows = five_fails(2);
        rows.push(said_by_person(200, "[Request interrupted by user]"));
        (3..=7).for_each(|i| rows.extend(fail(200 + 10 * (i as i64 - 2), i)));
        rows.extend(new_file(300, 8));
        let p = only(&got(&rows)).clone();
        assert_eq!((p.at, p.end.as_str()), (secs(250), "log_end"));
        assert_eq!((p.label.as_deref(), p.how.as_str(), p.observed), (Some("progress"), "progress", 50.0));
    }

    #[test]
    #[should_panic(expected = "every")]
    fn every_must_be_positive() {
        points(&log_of(&five_fails(6), "claude-code").unwrap(), 0, false);
    }

    #[test]
    fn codex_turn_aborted_ends_the_turn() {
        let call = |t: i64, i: usize| {
            let id = format!("c{i}");
            [
                codex(
                    t - 1,
                    json!({"type": "function_call", "name": "exec_command", "call_id": id,
                    "arguments": "{\"cmd\": \"make\"}"}),
                ),
                codex(t, json!({"type": "function_call_output", "call_id": id, "output": "error: failed"})),
            ]
        };
        let mut rows = vec![
            codex_meta(),
            codex(0, json!({"type": "task_started"})),
            codex(0, json!({"type": "message", "role": "user", "content": [{"type": "input_text", "text": "go"}]})),
        ];
        (1..=5).for_each(|i| rows.extend(call(10 * i as i64, i)));
        rows.push(codex(200, json!({"type": "turn_aborted"})));
        (6..=10).for_each(|i| rows.extend(call(200 + 10 * (i as i64 - 5), i)));
        let points: Vec<Point> =
            points(&log_of(&rows, "codex").unwrap(), EVERY, true).into_iter().map(|p| p.0).collect();
        let p = only(&points);
        assert_eq!((p.call, p.label.as_deref(), p.how.as_str()), (5, Some("stuck"), "interrupted"));
        assert_eq!((p.features.codex, p.end.as_str(), p.observed, p.public), (1.0, "interrupt", 150.0, true));
    }

    #[test]
    fn long_calls_show_in_gap_after() {
        // a call's event is at its result: the long call that shows is the one running after the candidate
        let mut rows = five_fails(5);
        rows.extend(fail(750, 6));
        assert_eq!(only(&got(&rows)).gap_after, 700.0);
    }

    #[test]
    fn polling_is_stuck_only_when_interrupted() {
        let mut rows = vec![person(0, "p0")];
        (1..=5).for_each(|i| rows.extend(ok(10 * i as i64, i, "gh run view")));
        rows.push(stop(950));
        let p = only(&got(&rows)).clone();
        assert!(p.polling);
        assert_eq!((p.label, p.how.as_str(), p.end.as_str(), p.observed), (None, "censored", "stop", 900.0));
        // the same wait, interrupted within ten minutes, is stuck
        let mut rows = vec![person(0, "p0")];
        (1..=5).for_each(|i| rows.extend(ok(10 * i as i64, i, "gh run view")));
        rows.push(said_by_person(600, "[Request interrupted by user]"));
        let p = only(&got(&rows)).clone();
        assert_eq!((p.polling, p.label.as_deref(), p.how.as_str()), (true, Some("stuck"), "interrupted"));
    }

    #[test]
    fn points_hold_no_alarm_and_no_text() {
        let mut rows = five_fails(5);
        rows.extend(new_file(170, 6));
        let p = only(&got(&rows)).clone();
        let f = &p.features;
        assert_eq!([f.repeat_same, f.repeat_error, f.alternating, f.cusum_failures, f.alarm_ratio], [0.0; 5]);
        assert_eq!(f.steps_in_turn, 5.0);
        let json = serde_json::to_string(&p).unwrap();
        for text in ["cargo test", "could not compile", "brand_new", "fn main", "written"] {
            assert!(!json.contains(text), "{text}");
        }
    }

    #[test]
    fn no_timestamps_or_no_calls_give_no_points() {
        assert!(log_of(&[person(0, "p0"), stop(5)], "claude-code").is_none_or(|l| points(&l, EVERY, false).is_empty()));
        let mut rows = five_fails(7);
        rows.iter_mut().skip(1).for_each(|r| _ = r.as_object_mut().unwrap().remove("timestamp"));
        assert!(log_of(&rows, "claude-code").is_none_or(|l| points(&l, EVERY, false).is_empty()));
    }

    #[test]
    fn every_turn_counts_its_own_calls() {
        let mut rows = five_fails(7);
        rows.push(person(100, "p1"));
        (8..=14).for_each(|i| rows.extend(fail(100 + 10 * (i as i64 - 7), i)));
        let points = got(&rows);
        assert_eq!(points.iter().map(|p| (p.call, p.at)).collect::<Vec<_>>(), [(5, secs(50)), (5, secs(150))]);
    }

    #[test]
    fn points_carry_the_raw_row_of_their_call() {
        let mut rows = five_fails(5);
        rows.extend(fail(900, 6));
        // the fifth call's result is row 10
        let log = log_of(&rows, "claude-code").unwrap();
        assert_eq!(points(&log, EVERY, false)[0].1, 10);
        // at the log's last row the turn has ended: no point
        assert!(points(&log_of(&five_fails(5), "claude-code").unwrap(), EVERY, false).is_empty());
    }

    #[test]
    fn export_writes_private_lines_and_counts_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let claude = dir.path().join("claude");
        std::fs::create_dir_all(&claude).unwrap();
        let mut rows = five_fails(5);
        rows.extend(new_file(170, 6));
        write(&claude, "a.jsonl", &rows);
        let mut rows = five_fails(5);
        rows.push(person(250, "p1"));
        write(&claude, "b.jsonl", &rows);
        let out = dir.path().join("new/points.jsonl");
        let counts = export(&[(claude, "claude-code", true)], EVERY, &out).unwrap();
        let lines = std::fs::read_to_string(&out).unwrap();
        assert_eq!(lines.lines().count(), 2);
        assert_eq!(std::fs::metadata(&out).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::metadata(out.parent().unwrap()).unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(counts["logs"], 2);
        assert_eq!(counts["points"]["progress|claude|public"], json!({"rows": 1, "sessions": 1}));
        assert_eq!(counts["points"]["censored|claude|public"], json!({"rows": 1, "sessions": 1}));
        assert_eq!(counts["ends"]["progress|log_end"], 1);
        assert_eq!(counts["ends"]["censored|prompt"], 1);
        assert!(!counts.to_string().contains("cargo"));
    }

    #[test]
    fn export_in_small_chunks_matches_one_chunk_and_holds_at_most_a_chunk() {
        let dir = tempfile::tempdir().unwrap();
        let claude = dir.path().join("claude");
        std::fs::create_dir_all(&claude).unwrap();
        for name in ["a", "b", "c", "d", "e"] {
            let mut rows = five_fails(5);
            rows.push(person(250, "p1"));
            write(&claude, &format!("{name}.jsonl"), &rows);
        }
        let logs = [(claude, "claude-code", true)];
        let out = dir.path().join("points.jsonl");
        let run = |chunk| {
            stretches::MOST_HELD.with(|m| m.set(0));
            let counts = export_chunked(&logs, EVERY, &out, chunk).unwrap();
            (counts, std::fs::read(&out).unwrap(), stretches::MOST_HELD.with(|m| m.get()))
        };
        let (whole, whole_bytes, held_whole) = run(100);
        let (small, small_bytes, held_small) = run(2);
        assert!(!whole_bytes.is_empty());
        assert_eq!((whole, whole_bytes), (small, small_bytes));
        assert_eq!(held_whole, 5);
        assert_eq!(held_small, 2);
    }
}
