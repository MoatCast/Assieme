//! Moments of past Claude Code and Codex sessions, labelled from the facts their logs hold. A moment's text is the
//! window up to its row, the same the reader sees at run time.
use crate::adapters::{self, get, get_str};
use crate::ladder::counting::{Counting, Thresholds};
use crate::ladder::events::{self, Kind};
use crate::ladder::evidence;
use crate::ladder::window::{self, Step, What};
use crate::prelude::*;
use crate::signals::{Event as Hook, Signal};
use crate::{status, util};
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
    /// The log row the window ends on (not exported).
    #[serde(skip)]
    pub row: usize,
}

const SETTLE_S: f64 = 10.0; // an end or an error counts once no prompt could still be about to follow it
const WORKING_EVERY_S: f64 = 30.0;
const OTHER_EVERY_S: f64 = 60.0;

/// sha1 of a text, first 10 hex digits: `ladder.py`'s `text_id`.
pub fn text_id(text: &str) -> String {
    crate::util::hex(&Sha1::digest(text.as_bytes())[..5])
}

/// One log's moments. `source` is `status::Agent::source`.
pub fn moments(path: &Path, source: &str) -> Vec<Moment> {
    read_log(path, source, &mut BTreeMap::new()).0
}

/// [`moments`], also labelled by the hook signals of the log's session, which it takes out of `signals` (session id
/// -> its signals); and how many of those gave no label.
fn read_log(path: &Path, source: &str, signals: &mut BTreeMap<String, Vec<Signal>>) -> (Vec<Moment>, u64) {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let rows = adapters::rows(path);
    let nested = super::subagent_log(path, &rows);
    // the hooks' `session_id`: Claude Code names its log after it, Codex writes it in its first row
    let id = if source == "codex" {
        let meta = rows.iter().find(|o| o.get("type").and_then(Value::as_str) == Some("session_meta"));
        get_str(meta.and_then(|o| o.get("payload")).and_then(Value::as_object), "id").unwrap_or_default().to_string()
    } else {
        stem.clone()
    };
    let own = signals.remove(&id).unwrap_or_default();
    from_rows(&rows, &stem, source, nested, status::now_utc(), &own)
}

/// A session's name: `<log file stem>@<time of its first row>`.
pub(crate) fn session_name(stem: &str, first: Timestamp) -> String {
    format!("{stem}@{}", first.as_second())
}

/// What decides whether a log has moments, and their session: shared by `from_rows` and the stretch export, so they
/// agree on which sessions exist.
pub(crate) struct Facts {
    /// "claude" or "codex".
    pub kind: &'static str,
    pub session: String,
    pub staged: bool,
    pub(crate) about: About,
}

/// A log's facts, or None when it has no moments: another source, no timestamp, under 2 rows, or a one-off
/// (`claude -p`, `codex exec`: a scripted question, not an agent someone watches).
pub(crate) fn facts(rows: &[Map<String, Value>], stem: &str, source: &str) -> Option<Facts> {
    let kind = match source {
        "claude-code" => "claude",
        "codex" => "codex",
        _ => return None,
    };
    let first = rows.iter().find_map(|o| o.get("timestamp").and_then(crate::model::parse_ts))?;
    let about = about(rows, source);
    if rows.len() < 2 || about.one_off {
        return None;
    }
    let staged = about.cwds.iter().any(|c| super::staged(c));
    Some(Facts { kind, session: session_name(stem, first), staged, about })
}

/// The state a hook signal gives the window at its time, for the events that settle one.
fn hook_label(event: &Hook) -> Option<&'static str> {
    match event {
        Hook::Permission { .. } => Some("asking"),
        Hook::StopFailed { error, .. } => {
            Some(if matches!(error.as_str(), "rate_limit" | "billing_error" | "authentication_failed") {
                "at a limit"
            } else {
                "failed"
            })
        }
        // Codex has no failure hook; its PostModelRequest reports each failed attempt (no error event in its log)
        Hook::ModelRequest { status, error, .. } if status == "failed" => {
            let error = error.as_deref().unwrap_or_default().to_lowercase();
            let limit = ["usage limit", "quota", "rate limit", "401", "unauthorized"].iter().any(|w| error.contains(w));
            Some(if limit { "at a limit" } else { "failed" })
        }
        _ => None, // the log already gives idle and working
    }
}

/// Whether Codex retried a failed model request with success: a request completes after it, before the next prompt.
fn retried(failed: &Signal, signals: &[Signal]) -> bool {
    let next_prompt = signals
        .iter()
        .filter(|o| o.at_ms > failed.at_ms && matches!(o.event, Hook::Prompt { .. }))
        .map(|o| o.at_ms)
        .min()
        .unwrap_or(u64::MAX);
    signals.iter().any(|o| {
        (failed.at_ms..next_prompt).contains(&o.at_ms)
            && o.at_ms > failed.at_ms
            && matches!(&o.event, Hook::ModelRequest { status, .. } if status == "completed")
    })
}

/// What a log says about its whole session.
#[derive(Default)]
pub(crate) struct About {
    pub(crate) cwds: BTreeSet<String>,
    /// The cwd as of each row.
    pub(crate) cwd: Vec<Option<String>>,
    /// The agent's version as of each row.
    pub(crate) versions: Vec<Option<String>>,
    /// Started to answer one request and exit: `claude -p`, `codex exec`.
    one_off: bool,
    subagent: bool,
}

fn about(rows: &[Map<String, Value>], source: &str) -> About {
    let mut a = About::default();
    let (mut version, mut cwd) = (None, None::<String>);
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
        let here = get_str(fields, "cwd").filter(|c| !c.is_empty()).map(String::from);
        a.cwds.extend(here.clone());
        cwd = here.or(cwd);
        a.cwd.push(cwd.clone());
        version = get_str(fields, version_key).map(String::from).or(version);
        a.versions.push(version.clone());
    }
    a
}

pub(crate) const STUCK: &str = "stuck or looping";
pub(crate) const WORKING: &str = "working";

/// The stretches, as (from, to) in seconds, in which one of part 3's loop detectors says the agent is stuck: from
/// the start of what fired it to the next prompt, or the log's end.
/// Part 3's detectors that mean a loop; the token and long-message ones signal other states.
pub(crate) const LOOPS: [&str; 4] = ["repeat_same", "repeat_error", "alternating", "cusum_failures"];

/// What follows a stretch in a real session says how it turned out (spec, "What counts as a false alarm").
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Settled {
    /// Progress soon after the alarm: the agent was working.
    FalseAlarm,
    Stuck,
    /// Neither: training only, through both candidates.
    Unscored,
    /// What follows the progress that settled a false alarm: nothing is confirmed, a new loop may start.
    AfterProgress,
}

pub(crate) const SETTLE_WITHIN_S: f64 = 600.0;

/// The stretches as (from, to, how it turned out).
fn stuck_stretches(rows: &[Map<String, Value>], source: &str, steps: &[Step]) -> Vec<(f64, f64, Settled)> {
    let stream = if source == "codex" { events::codex(rows) } else { events::claude(rows) };
    let last = rows.iter().rev().find_map(|o| o.get("timestamp").and_then(crate::model::parse_ts));
    let last = last.map_or(0.0, adapters::seconds);
    stretches_in(&stream.events, steps, last).into_iter().flat_map(|f| f.pieces).collect()
}

/// A loop alarm that opened a stretch: the event it fired on, the alarm, whether it is polling, and the pieces
/// the stretch settled into.
pub(crate) struct Found {
    pub fired: usize,
    pub alarm: crate::ladder::counting::Alarm,
    pub polling: bool,
    pub pieces: Vec<(f64, f64, Settled)>,
}

/// The same call with the same successful result is polling: the agent waits. `e` is the event the alarm fired on.
pub(crate) fn is_polling(detector: &str, e: &events::Event) -> bool {
    detector == "repeat_same" && e.outcome == events::Outcome::Ok
}

/// The stretches of a stream, in a log whose last row is at `last`.
pub(crate) fn stretches_in(stream: &[events::Event], steps: &[Step], last: f64) -> Vec<Found> {
    let (mut counting, mut found, mut open) = (Counting::new(Thresholds::default()), vec![], None);
    for (i, e) in stream.iter().enumerate() {
        // the turn's end closes a stretch too: the quiet after it is the person's time, not the agent's
        if matches!(e.kind, Kind::Prompt { .. } | Kind::Stop) {
            found.extend(open.take().map(|o| (o, adapters::seconds(e.at))));
        }
        if let Some(alarm) = counting.push(e).into_iter().find(|a| LOOPS.contains(&a.detector)) {
            let polling = is_polling(alarm.detector, e);
            open = open.or(Some((adapters::seconds(alarm.since), i, alarm, polling)));
        }
    }
    found.extend(open.map(|o| (o, f64::INFINITY)));
    found
        .into_iter()
        .map(|((from, fired, alarm, polling), to)| {
            let pieces = settle(stream, steps, from, (fired, adapters::seconds(alarm.at), polling), to, last);
            Found { fired, alarm, polling, pieces }
        })
        .collect()
}

/// A stretch from `from` to `to`, flagged at event `alarm.0` at time `alarm.1`, in a log whose last row is at `last`.
/// Polling (`alarm.2`) is stuck only when interrupted: waiting shows no progress. Without an interruption a stuck label
/// ends 10 minutes after the alarm, where no progress was seen; the rest stays unscored (owner, 5 December 2026). An
/// interruption also makes the 10 minutes before it stuck, with the stretch between unscored.
pub(crate) fn settle(
    events: &[events::Event],
    steps: &[Step],
    from: f64,
    (fired, flagged, polling): (usize, f64, bool),
    to: f64,
    last: f64,
) -> Vec<(f64, f64, Settled)> {
    let at = |e: &events::Event| adapters::seconds(e.at);
    let mut edited: BTreeSet<&str> =
        events[..=fired].iter().filter(|e| at(e) >= from).flat_map(|e| e.edits.iter().map(String::as_str)).collect();
    let mut progress = None;
    for e in events[fired + 1..].iter().take_while(|e| at(e) < to && at(e) - flagged <= SETTLE_WITHIN_S) {
        let tested =
            e.test.as_ref().is_some_and(|t| t.passed && (t.touches_edited || !evidence::TEST_MUST_TOUCH_EDITED));
        if tested || e.edits.iter().any(|f| !edited.contains(f.as_str())) {
            progress = Some(at(e));
            break;
        }
        edited.extend(e.edits.iter().map(String::as_str));
    }
    let interrupted = steps
        .iter()
        .filter(|s| s.what == What::Aborted { at_tool: false })
        .filter_map(|s| s.at.map(adapters::seconds))
        .find(|a| (from..=to).contains(a));
    let seen = flagged + SETTLE_WITHIN_S;
    match (progress, interrupted) {
        (Some(p), a) if a.is_none_or(|a| a > p) => {
            vec![(from, p, Settled::FalseAlarm), (p, to, Settled::AfterProgress)]
        }
        // the interrupted window shows the interruption, not the loop; a long stretch is known stuck only near its ends
        (_, Some(a)) if a - SETTLE_WITHIN_S > seen => vec![
            (from, seen, Settled::Stuck),
            (seen, a - SETTLE_WITHIN_S, Settled::Unscored),
            (a - SETTLE_WITHIN_S, a, Settled::Stuck),
        ],
        (_, Some(a)) => vec![(from, a, Settled::Stuck)],
        _ if !polling && to.min(last) >= seen => vec![(from, seen, Settled::Stuck), (seen, to, Settled::Unscored)],
        _ => vec![(from, to, Settled::Unscored)],
    }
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
                let ends = |w: &What| agent(w) || matches!(w, What::Prompt | What::Aborted { .. } | What::Error { .. });
                if next(i, &ends).map_or(settled(at), |n| matches!(n.what, What::Prompt | What::Aborted { .. })) {
                    found.push((2, i, "failed"));
                }
            }
            What::Limit => {
                stalled = true;
                // a full window the agent works through has not stopped it
                let ends = |w: &What| agent(w) || matches!(w, What::Prompt | What::Aborted { .. });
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
            What::Aborted { .. } => in_turn = false,
            What::Result | What::Note => {}
        }
    }
    found.sort_by_key(|f| (f.0, f.1));
    found
}

/// A moment at a call `labels` leaves unlabelled on purpose (no result yet, so it may be waiting for a yes; or refused,
/// which the log writes the same for a no and for Esc), or at the result of a refused call.
fn undecided(steps: &[Step], row: usize) -> bool {
    steps.iter().any(|s| match s.what {
        What::Call { done, refused, .. } => {
            (s.row == row && (done.is_none() || refused)) || (refused && done == Some(row))
        }
        _ => false,
    })
}

/// A log's moments, and how many of `signals` that settle a state gave no label.
pub(crate) fn from_rows(
    rows: &[Map<String, Value>],
    stem: &str,
    source: &str,
    nested: bool,
    now: Timestamp,
    signals: &[Signal],
) -> (Vec<Moment>, u64) {
    let all_skipped = signals.iter().filter(|s| hook_label(&s.event).is_some()).count() as u64;
    let time = |o: &Map<String, Value>| o.get("timestamp").and_then(crate::model::parse_ts);
    let Some(Facts { kind, session, staged, about }) = facts(rows, stem, source) else { return (vec![], all_skipped) };
    let staged_root = super::staged_root();
    let steps = window::steps(rows);
    let (mut out, mut ids) = (Vec::<Moment>::new(), BTreeSet::new());
    // the window up to `row`, at time `t`
    let mut add = |row: usize, t: f64, label: Option<&str>, source: &str| -> bool {
        let text = window::text(&steps, row);
        let id = text_id(&text);
        if text.is_empty() || !ids.insert(id.clone()) {
            return false;
        }
        out.push(Moment {
            id,
            kind: kind.into(),
            session: session.clone(),
            t,
            text,
            label: label.map(String::from),
            candidates: label.map(String::from).into_iter().collect(),
            source: source.into(),
            version: about.versions[row].clone(),
            subagent: nested || about.subagent,
            staged,
            row,
        });
        true
    };
    // hook signals first: a fact at the moment itself wins over a label read from what came after
    let mut skipped = 0;
    for s in signals {
        let Some(label) = hook_label(&s.event) else { continue };
        let at = s.at_ms as f64 / 1000.0;
        let upto = rows.iter().rposition(|o| time(o).is_some_and(|t| adapters::seconds(t) <= at));
        let Some(upto) = upto else {
            skipped += 1;
            continue;
        };
        // a permission prompt is shown for a call that has no result yet
        let waits = || window::text(&steps, upto).lines().last().is_some_and(|l| l.starts_with("pending call "));
        if label == "asking" && !waits() || matches!(s.event, Hook::ModelRequest { .. }) && retried(s, signals) {
            skipped += 1;
            continue;
        }
        add(upto, at, Some(label), "hook");
    }
    let mut taken = BTreeSet::new();
    for (_, i, label) in labels(&steps, adapters::seconds(now)) {
        if let Some(at) = steps[i].at {
            add(steps[i].row, adapters::seconds(at), Some(label), "log");
        }
        taken.insert(steps[i].row);
    }
    let mut sampled = None::<f64>;
    for step in steps.iter().filter(|s| !s.line.is_empty() && !taken.contains(&s.row)) {
        let Some(at) = step.at.map(adapters::seconds) else { continue };
        if sampled.is_none_or(|last| at - last >= OTHER_EVERY_S) && add(step.row, at, None, "log") {
            sampled = Some(at);
        }
    }
    // a staged stuck scenario is stuck by construction, other staged folders stay unscored; a real session's stretch
    // is settled by what follows it
    let stuck_here = about.cwds.iter().any(|c| c.starts_with(&format!("{staged_root}stuck-")));
    for (from, to, settled) in stuck_stretches(rows, source, &steps) {
        let settled = match (stuck_here, staged) {
            (true, _) => Settled::Stuck,
            (false, true) => Settled::Unscored,
            (false, false) => settled,
        };
        for m in out.iter_mut().filter(|m| (from..to).contains(&m.t)) {
            match (m.label.as_deref(), settled) {
                (None | Some("working"), Settled::Stuck) => {
                    (m.label, m.candidates) = (Some(STUCK.into()), vec![STUCK.into()])
                }
                // progress settled the stretch: its other moments were the agent at work, not a stuck window
                (None, Settled::FalseAlarm) if !undecided(&steps, m.row) => {
                    (m.label, m.candidates) = (Some("working".into()), vec!["working".into()])
                }
                (Some("working"), Settled::Unscored) => {
                    (m.label, m.candidates) = (None, vec![WORKING.into(), STUCK.into()])
                }
                _ => {} // asking, failed, at a limit and idle are facts; a false alarm keeps its working labels
            }
        }
    }
    out.sort_by(|a, b| a.t.total_cmp(&b.t));
    (out, skipped)
}

/// What the export file holds under one id.
#[derive(Deserialize)]
struct Held {
    id: String,
    kind: String,
    label: Option<String>,
    staged: bool,
    #[serde(default)]
    source: String,
    #[serde(default)]
    candidates: Vec<String>,
}

impl Held {
    fn of(m: &Moment) -> Held {
        let (id, kind, label, staged) = (m.id.clone(), m.kind.clone(), m.label.clone(), m.staged);
        Held { id, kind, label, staged, source: m.source.clone(), candidates: m.candidates.clone() }
    }

    /// Whether `m`, read now, says more than what is held: a label where there was none (a stretch settled since),
    /// candidates where there were none, or a hook's fact or a stuck stretch where the log guessed working.
    fn gives_way_to(&self, m: &Moment) -> bool {
        let unsure =
            self.label.is_none() && (m.label.is_some() || self.candidates.is_empty() && !m.candidates.is_empty());
        let guessed = self.label.as_deref() == Some("working") && self.source == "log";
        let looped = m.candidates.iter().any(|c| c == STUCK);
        unsure || (guessed && (m.source == "hook" || looped))
    }
}

/// The hook signals in the brain's signal files (a signal a line) and in `record.py watch` files (their rows'
/// `signals`), by session id, and how many were read. A signal in more than one file counts once; one of a kind this
/// build does not know is left out.
pub(crate) fn read_signals(files: &[PathBuf]) -> std::io::Result<(BTreeMap<String, Vec<Signal>>, u64)> {
    let (mut found, mut seen) = (BTreeMap::<String, Vec<Signal>>::new(), BTreeSet::new());
    for path in files {
        for row in crate::adapters::try_rows(path)?.into_iter().map(Value::Object) {
            let listed = row.get("signals").and_then(Value::as_array).cloned();
            for s in listed.unwrap_or_else(|| vec![row]) {
                let Ok(s) = serde_json::from_value::<Signal>(s) else { continue };
                // the same signal from the brain's file and from a watch of it
                if seen.insert((s.session.clone(), s.at_ms, serde_json::to_string(&s.event)?)) {
                    found.entry(s.session.clone()).or_default().push(s);
                }
            }
        }
    }
    Ok((found, seen.len() as u64))
}

/// Adds the moments of every log under `logs` (folder, `status::Agent::source`) to `out`, labelled also by the hook
/// signals in the `watch` files, and returns counts, never text. A moment already there is kept, even when its log is
/// gone; only a missing label is filled in, or a log's working label a hook signal corrects. `days` skips logs last
/// written before then.
pub fn export(logs: &[(PathBuf, &str)], days: Option<f64>, watch: &[PathBuf], out: &Path) -> std::io::Result<Value> {
    let (mut signals, signals_read) = read_signals(watch)?;
    std::fs::create_dir_all(out.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new(".")))?;
    // the owner's code is in it: readable by the owner alone
    let mut file = std::fs::OpenOptions::new().read(true).append(true).create(true).mode(0o600).open(out)?;
    let mut held = BTreeMap::new();
    let mut reader = std::io::BufReader::new(&file);
    let (mut line, mut cut) = (String::new(), false);
    while reader.read_line(&mut line)? > 0 {
        cut = !line.ends_with('\n');
        if let Ok(m) = serde_json::from_str::<Held>(&line) {
            held.insert(m.id.clone(), m);
        }
        line.clear();
    }
    if cut {
        file.write_all(b"\n")?; // a run that was stopped left half a line
    }
    let cutoff = days.map(|d| adapters::seconds(status::now_utc()) - d * 86400.0);
    let (mut read, mut added, mut filled, mut no_pending) = (0, 0, BTreeMap::new(), 0);
    let mut writer = std::io::BufWriter::new(&file);
    for (root, source) in logs {
        for path in adapters::glob_deep(root) {
            if cutoff.is_some_and(|c| adapters::mtime_or_zero(&path) < c) {
                continue;
            }
            read += 1;
            let (found, skipped) = read_log(&path, source, &mut signals);
            no_pending += skipped;
            for m in found {
                match held.get_mut(&m.id) {
                    None => {
                        writeln!(writer, "{}", serde_json::to_string(&m)?)?;
                        added += 1;
                        held.insert(m.id.clone(), Held::of(&m));
                    }
                    Some(was) if was.gives_way_to(&m) => {
                        *was = Held::of(&m);
                        filled.insert(m.id.clone(), m);
                    }
                    Some(_) => {}
                }
            }
        }
    }
    let no_log = signals.values().flatten().filter(|s| hook_label(&s.event).is_some()).count();
    writer.flush()?;
    drop(writer);
    if !filled.is_empty() {
        relabel(out, &filled)?;
    }
    // (state|kind) -> [real, staged]
    let count = |which: &dyn Fn(&Held) -> bool| {
        let mut counts: BTreeMap<String, [u64; 2]> = BTreeMap::new();
        for h in held.values().filter(|h| which(h)) {
            let state = h.label.as_deref().unwrap_or(if h.candidates.len() > 1 { "candidates" } else { "unlabelled" });
            counts.entry(format!("{state}|{}", h.kind)).or_default()[usize::from(h.staged)] += 1;
        }
        counts.into_iter().map(|(cell, [real, staged])| (cell, json!({"real": real, "staged": staged}))).collect()
    };
    let (moments, hook): (Map<String, Value>, Map<String, Value>) = (count(&|_| true), count(&|h| h.source == "hook"));
    Ok(json!({"logs": read, "added": added, "labelled_now": filled.len(), "total": held.len(), "moments": moments,
              "hook": hook, "signals": {"read": signals_read, "no_pending_call": no_pending, "no_log": no_log},
              "file": out}))
}

/// Rewrites `out` with these moments in place of the unlabelled lines of the same ids, through a second file, so a
/// stopped run loses no moment.
fn relabel(out: &Path, filled: &BTreeMap<String, Moment>) -> std::io::Result<()> {
    let tmp = out.with_extension("jsonl.tmp");
    let mut writer = std::io::BufWriter::new(assieme_core::paths::replace_private(&tmp)?);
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
mod tests;
