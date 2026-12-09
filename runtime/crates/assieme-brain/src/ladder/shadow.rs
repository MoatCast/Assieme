//! The shadow log: one line per decision the ladder would have made. It holds names, numbers and times, no text.
use super::certify;
use super::counting::{Alarm, Counting, Thresholds};
use super::events::{self, Event, Kind};
use super::evidence::{self, Verdict};
use super::repos::{Normals, repo_id, root, salt};
use super::stuck::{self, Stuck};
use super::ticket;
use crate::model::parse_ts;
use crate::prelude::*;
use crate::{quiet, status, teammap};
use serde_json::json;
use std::io::Write as _;
use std::os::unix::fs::OpenOptionsExt;

pub const SHADOW_MAX_BYTES: u64 = 8 * 1024 * 1024; // over this, keep the newest half from a whole line
pub const SHADOW_MIN_DECISIONS: usize = 30; // per detector, before shadow mode can end

#[derive(Debug, Clone, PartialEq)]
pub struct Decision {
    /// The event that fired.
    pub at: Timestamp,
    /// When it was written.
    pub logged: Timestamp,
    /// The transcript path.
    pub agent: String,
    /// The ladder step that decided: 2 here.
    pub step: u8,
    /// A `counting::DETECTORS` name, or "test_evidence".
    pub detector: String,
    /// The start of the stretch that fired.
    pub since: Timestamp,
    /// `{value, threshold}` for an alarm, `{verdict}` for the check.
    pub evidence: Value,
}

impl Decision {
    pub fn from_alarm(agent: &str, a: &Alarm, now: Timestamp) -> Decision {
        Decision {
            at: a.at,
            logged: now,
            agent: agent.into(),
            step: 2,
            detector: a.detector.into(),
            since: a.since,
            evidence: json!({"value": a.value, "threshold": a.threshold}),
        }
    }

    pub fn from_verdict(agent: &str, at: Timestamp, since: Timestamp, v: &Verdict, now: Timestamp) -> Decision {
        let verdict = match v {
            Verdict::Ran { passed: true } => "ran: passed",
            Verdict::Ran { passed: false } => "ran: failed",
            Verdict::NotRun => "not run",
            Verdict::CannotTell => "cannot tell",
        };
        Decision {
            at,
            logged: now,
            agent: agent.into(),
            step: 2,
            detector: "test_evidence".into(),
            since,
            evidence: json!({"verdict": verdict}),
        }
    }

    pub fn to_json(&self) -> Value {
        json!({"at": self.at.to_string(), "logged": self.logged.to_string(), "agent": self.agent, "step": self.step,
               "detector": self.detector, "since": self.since.to_string(), "evidence": self.evidence})
    }

    pub fn from_json(v: &Value) -> Option<Decision> {
        Some(Decision {
            at: parse_ts(&v["at"])?,
            logged: parse_ts(&v["logged"])?,
            agent: v["agent"].as_str()?.into(),
            step: u8::try_from(v["step"].as_u64()?).ok()?,
            detector: v["detector"].as_str()?.into(),
            since: parse_ts(&v["since"])?,
            evidence: v.get("evidence")?.clone(),
        })
    }
}

pub fn log_path() -> PathBuf {
    quiet::state_dir().join("shadow.jsonl")
}

/// Append one decision. Returns whether it did. Never fatal.
pub fn record(d: &Decision, file: Option<&Path>) -> bool {
    append_capped(&file.map_or_else(log_path, Path::to_path_buf), &d.to_json().to_string(), SHADOW_MAX_BYTES, false)
}

/// Append one JSON line to a log capped at `SHADOW_MAX_BYTES`. Returns whether it did. Never fatal.
pub(crate) fn append(file: &Path, v: &Value) -> bool {
    append_capped(file, &v.to_string(), SHADOW_MAX_BYTES, false)
}

/// Append `line` to `file`; over `max` bytes, the newest half from a whole line stays first. `private`: only the owner
/// reads the file. Returns whether it did. Never fatal.
pub fn append_capped(file: &Path, line: &str, max: u64, private: bool) -> bool {
    let mode = if private { 0o600 } else { 0o644 };
    // `mode` applies only on create: a file left from before keeps its own unless it is set
    let open = |path: &Path, options: &mut std::fs::OpenOptions| -> Option<std::fs::File> {
        let f = options.create(true).mode(mode).open(path).ok()?;
        if private {
            f.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o600)).ok()?;
        }
        Some(f)
    };
    let write = || -> Option<()> {
        let line = format!("{line}\n");
        std::fs::create_dir_all(file.parent()?).ok()?;
        if std::fs::metadata(file).is_ok_and(|m| m.len() + line.len() as u64 > max) {
            // Keep the newest half, from the next whole line.
            let bytes = std::fs::read(file).ok()?;
            let half = &bytes[bytes.len().saturating_sub((max / 2) as usize)..];
            let keep = half.iter().position(|&b| b == b'\n').map_or(&half[half.len()..], |i| &half[i + 1..]);
            let tmp = file.with_extension("tmp");
            let mut t = open(&tmp, std::fs::OpenOptions::new().write(true).truncate(true))?;
            t.write_all(keep).ok()?;
            t.sync_all().ok()?;
            std::fs::rename(tmp, file).ok()?;
        }
        let mut f = open(file, std::fs::OpenOptions::new().append(true))?;
        f.write_all(line.as_bytes()).ok()
    };
    write().is_some()
}

/// The log's decisions; a line that doesn't parse is skipped.
pub fn read(file: Option<&Path>) -> Vec<Decision> {
    let file = file.map_or_else(log_path, Path::to_path_buf);
    crate::adapters::rows(&file).into_iter().filter_map(|row| Decision::from_json(&Value::Object(row))).collect()
}

const FORGET_AFTER: i64 = 12 * 3600; // an agent not seen for this long is dropped

const LISTED_HOURS: f64 = 1.0; // a quiet session keeps its state (`FORGET_AFTER`) for when it resumes

/// The transcripts the brain watches, as (transcript, source): every active main one, not only each folder's newest.
/// Only Claude Code and Codex have one.
pub fn agents_now(claude: &Path, codex: &Path, now: Timestamp) -> Vec<(PathBuf, String)> {
    status::transcripts(claude, codex, now, LISTED_HOURS)
        .into_iter()
        .filter(|(.., cwd)| !cwd.as_deref().is_some_and(super::staged) && !teammap::is_own_cwd(cwd.as_deref()))
        .map(|(p, s, _)| (p, s))
        .collect()
}

/// A time, and how many earlier events share it.
type Cursor = (Timestamp, usize);

/// Each event's place in its stream.
fn cursors(events: &[Event]) -> impl Iterator<Item = Cursor> + '_ {
    let mut at_time: BTreeMap<Timestamp, usize> = BTreeMap::new();
    events.iter().map(move |e| {
        let n = at_time.entry(e.at).or_default();
        *n += 1;
        (e.at, *n - 1)
    })
}

const TRAIL_MAX: usize = 20_000;

/// Calls without a successful edit or a passing test, inside an open non-polling stretch, that raise "No progress".
pub(crate) const TAIL_ALERT: usize = 40;
const TAIL_FRESH_S: i64 = 5 * 60;

/// An agent's latest "No progress" row: the alarm's time and the calls since its last edit or passing test.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Tail {
    pub agent: String,
    pub alarm: Timestamp,
    pub calls: u64,
}

/// The "No progress" rows logged in the last 5 minutes, the latest per agent.
pub(crate) fn tails(log: &Path, now: Timestamp) -> Vec<Tail> {
    let mut latest: BTreeMap<String, (Timestamp, Tail)> = BTreeMap::new();
    // only the newest 64 KiB: this runs on every menu bar poll
    let text = crate::menubar::tail(log, 64 * 1024);
    let rows = text.lines().filter_map(|l| Decision::from_json(&serde_json::from_str(l).ok()?));
    for d in rows.filter(|d| d.detector == "unproductive_tail") {
        let (Some(calls), true) = (d.evidence["value"].as_u64(), now.as_second() - d.logged.as_second() < TAIL_FRESH_S)
        else {
            continue;
        };
        let tail = Tail { agent: d.agent.clone(), alarm: d.at, calls };
        if latest.get(&d.agent).is_none_or(|(l, _)| d.logged >= *l) {
            latest.insert(d.agent, (d.logged, tail));
        }
    }
    latest.into_values().map(|(_, t)| t).collect()
}

struct Watched {
    cursor: Cursor,
    /// Just past the last whole line read, and the log's length and inode as stated before that read.
    offset: u64,
    len: u64,
    ino: u64,
    counting: Counting,
    /// The events since the last prompt, for the turn-end check.
    turn: Vec<Event>,
    /// The turn and the 10 calls before it: what `stretches::features` reads, so live features equal replay's.
    trail: Vec<Event>,
    /// A loop stretch is open, as in `moments::stretches_in`: only the alarm that opens one may act.
    open: bool,
    /// The index, among the last `push`'s alarms, of the loop alarm that opened a stretch.
    opened: Option<usize>,
    /// The open stretch's alarm time and start, whether its alarm is polling, and whether "No progress" fired for it.
    stretch: Option<(Timestamp, Timestamp)>,
    polling: bool,
    tail_fired: bool,
    seen: Timestamp,
    /// The repository id, from the folder the agent was first seen in; none without one.
    repo: Option<String>,
    /// Steps closed since the last fold, with when each closed.
    closed: Vec<(Timestamp, i64)>,
    /// The pause rules' view of the agent.
    pause: super::pauserules::Watch,
}

impl Watched {
    fn push(&mut self, e: Event) -> Vec<Alarm> {
        let alarms = self.counting.push(&e);
        let steps = self.counting.take_steps();
        self.pause.event(&e);
        self.pause.steps(steps.iter().copied());
        if let Some(b) = alarms.iter().find_map(|a| ticket::blocker_of(a.detector)) {
            self.pause.blocked(Some(b));
        }
        self.closed.extend(steps.into_iter().map(|t| (e.at, t)));
        // the turn's end closes a stretch, as replay's does
        if matches!(e.kind, Kind::Prompt { .. } | Kind::Stop) {
            self.open = false;
        }
        self.opened = None;
        if !self.open
            && let Some(i) = alarms.iter().position(|a| super::moments::LOOPS.contains(&a.detector))
        {
            (self.open, self.opened) = (true, Some(i));
            let a = &alarms[i];
            (self.stretch, self.polling, self.tail_fired) =
                (Some((a.at, a.since)), super::moments::is_polling(a.detector, &e), false);
        }
        if matches!(e.kind, Kind::Prompt { .. }) {
            self.turn.clear();
            let calls: Vec<usize> = (0..self.trail.len()).filter(|&i| self.trail[i].kind == Kind::Call).collect();
            self.trail.drain(..calls.len().checked_sub(10).map_or(0, |i| calls[i]));
        }
        // shortcut: a turn past TRAIL_MAX events loses its oldest, so its turn features differ from replay's; raise
        // the cap if such turns show up in the stuck log
        if self.trail.len() >= TRAIL_MAX {
            self.trail.drain(..self.trail.len() + 1 - TRAIL_MAX);
        }
        self.trail.push(e.clone());
        self.turn.push(e);
        alarms
    }

    /// The stretch's alarm time and start and the tail's length, once, when the open stretch's tail reaches
    /// `TAIL_ALERT` without polling.
    fn tail_alert(&mut self) -> Option<(Timestamp, Timestamp, usize)> {
        let (at, since) = self.stretch.filter(|_| self.open && !self.polling && !self.tail_fired)?;
        let n = super::stretches::unproductive_tail(&self.trail, self.trail.len().checked_sub(1)?);
        (n >= TAIL_ALERT).then(|| {
            self.tail_fired = true;
            (at, since, n)
        })
    }
}

/// The live shadow run: each agent's counting state between the brain's ticks.
pub struct Runner {
    th: Thresholds,
    agents: Mutex<BTreeMap<PathBuf, Watched>>,
    /// The repository normals, read from beside the log on the first tick.
    normals: Mutex<Option<Normals>>,
    pub(super) stuck: Stuck,
    /// Nudge decisions and their outcomes; none when the brain gives the ladder no gate.
    nudging: Option<Mutex<super::nudge::Tracker>>,
    /// The pause rules' decisions, in shadow whether or not the brain can act on them.
    pauses: Mutex<super::pauserules::Pauses>,
}

/// The rows from byte `start` and the offset just past the last whole line, as `events::tail_rows` gives them: a
/// Codex read starts with the log's first row.
fn rows_from(path: &Path, source: &str, start: u64) -> std::io::Result<(super::nudge::Rows, u64)> {
    let (mut rows, end) = status::rows_between(path, start)?;
    if source == "codex"
        && let Some(first) = crate::adapters::into_object(status::first_row(path)?)
    {
        rows.insert(0, first);
    }
    Ok((rows, end))
}

/// The stream `events::read` builds from these rows.
fn stream_of(source: &str, rows: &[Map<String, Value>]) -> events::Stream {
    if source == "codex" { events::codex(rows) } else { events::claude(rows) }
}

/// The session id a transcript's path names: a Claude Code transcript's file name, a Codex rollout's trailing id.
// shortcut: Codex's id is read from its file name, which ends in the `session_meta` id; read the row if that changes
fn session_of(path: &Path, source: &str) -> String {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    if source == "codex" && stem.len() > 36 { stem[stem.len() - 36..].to_string() } else { stem }
}

impl Runner {
    pub fn new(th: Thresholds) -> Runner {
        // tests never read the person's own model
        let dir = if cfg!(test) { PathBuf::from("/nonexistent/assieme-stuck") } else { certify::default_dir() };
        Runner {
            th,
            agents: Mutex::default(),
            normals: Mutex::default(),
            stuck: Stuck::new(dir),
            nudging: None,
            pauses: Mutex::default(),
        }
    }

    /// A Runner that also decides nudges, handing what to do to the brain through `outbox`.
    pub fn with_nudges(th: Thresholds, gate: crate::gate::Gate, outbox: Arc<super::nudge::Outbox>) -> Runner {
        Runner { nudging: Some(Mutex::new(super::nudge::Tracker::new(gate, outbox))), ..Runner::new(th) }
    }

    /// Feed each agent's new events; log alarms and turn-end verdicts. Returns the decisions written. An agent's
    /// history, as first seen, only warms the counters up.
    pub fn tick(&self, agents: &[(PathBuf, String)], now: Timestamp, file: Option<&Path>) -> Vec<Decision> {
        let mut watched = self.agents.lock().unwrap_or_else(|e| e.into_inner());
        let (mut out, mut stuck) = (vec![], vec![]);
        // the repository normals and their salt sit beside the shadow log
        let dir = file.and_then(Path::parent).map_or_else(quiet::state_dir, Path::to_path_buf);
        let normals_file = dir.join("ladder-repos.json");
        let mut loaded = self.normals.lock().unwrap_or_else(|e| e.into_inner());
        let normals = loaded.get_or_insert_with(|| Normals::load(&normals_file));
        let mut salted = None;
        let mut tracker = self.nudging.as_ref().map(|t| t.lock().unwrap_or_else(|e| e.into_inner()));
        let mut stages = None;
        let mut pauses = self.pauses.lock().unwrap_or_else(|e| e.into_inner());
        let mut settings = None;
        let mut closed = vec![]; // (closed at, repository, tokens, first sight), from every agent this tick
        let mut take = |w: &mut Watched, first: bool| match &w.repo {
            Some(r) => closed.extend(w.closed.drain(..).map(|(at, t)| (at, r.clone(), t, first))),
            None => w.closed.clear(),
        };
        for (path, source) in agents {
            if let Some(w) = watched.get_mut(path) {
                w.seen = now;
            }
            if !matches!(source.as_str(), "claude-code" | "codex") {
                continue;
            }
            // stated before the read: a write during it shows next tick; a same-length in-place rewrite goes
            // unnoticed, as transcripts are only appended to
            let Ok(m) = std::fs::metadata(path) else { continue };
            let (len, ino) = (m.len(), status::ino(&m));
            if let Some(w) = watched.get(path) {
                if (w.len, w.ino) == (len, ino) {
                    continue; // unchanged
                }
                if len < w.offset || w.ino != ino {
                    watched.remove(path); // replaced or truncated: seen afresh
                }
            }
            // the old offset's 512 KiB of context and every byte since; at first sight, today's tail
            let offset = watched.get(path).map_or(len, |w| w.offset);
            let Ok((rows, end)) = rows_from(path, source, offset.saturating_sub(status::TAIL_BYTES)) else { continue };
            let stream = stream_of(source, &rows);
            if let Some(w) = watched.get_mut(path) {
                (w.offset, w.len, w.ino) = (end, len, ino);
            }
            let Some(last) = cursors(&stream.events).max() else { continue }; // damaged: try again later
            let Some(w) = watched.get_mut(path) else {
                let salt = salted.get_or_insert_with(|| salt(&dir));
                let repo = stream.cwd.as_deref().map(|c| repo_id(&root(c), salt));
                let mut w = Watched {
                    cursor: last,
                    offset: end,
                    len,
                    ino,
                    counting: Counting::new(self.th),
                    turn: vec![],
                    trail: vec![],
                    open: false,
                    opened: None,
                    stretch: None,
                    polling: false,
                    tail_fired: false,
                    seen: now,
                    repo,
                    closed: vec![],
                    pause: Default::default(),
                };
                w.counting.set_repo_mean(w.repo.as_ref().and_then(|r| normals.0.get(r)?.usable()));
                for e in stream.events {
                    w.push(e);
                }
                take(&mut w, true);
                watched.insert(path.clone(), w);
                continue;
            };
            // the normal stays as at first sight, as replay judges a session against the steps before it: folding the
            // agent's own steps in would let a costly session raise its own baseline
            // the cursor decides what is new, as the read overlaps rows already counted; a row written with a time
            // before it is not counted (18 of 7,008 recorded rows run backwards)
            let new: Vec<bool> = cursors(&stream.events).map(|c| c > w.cursor).collect();
            w.cursor = w.cursor.max(last);
            let agent = path.to_string_lossy();
            let mut tree = None; // hashed at most once a tick, and only when a test or a stop needs it
            for (mut e, _) in stream.events.into_iter().zip(new).filter(|(_, new)| *new) {
                let stopped = e.kind == Kind::Stop;
                if stopped || e.test.is_some() {
                    e.tree = tree.get_or_insert_with(|| stream.cwd.as_deref().and_then(evidence::tree_hash)).clone();
                }
                let at = e.at;
                if let Some(t) = tracker.as_mut() {
                    t.event(path, &e);
                }
                let polling: Vec<&str> =
                    super::moments::LOOPS.iter().copied().filter(|d| super::moments::is_polling(d, &e)).collect();
                let alarms = w.push(e);
                out.extend(alarms.iter().map(|a| Decision::from_alarm(&agent, a, now)));
                if let Some((alarm, since, n)) = w.tail_alert() {
                    let evidence = json!({"value": n, "threshold": TAIL_ALERT});
                    out.push(Decision {
                        at: alarm,
                        logged: now,
                        agent: agent.to_string(),
                        step: 2,
                        detector: "unproductive_tail".into(),
                        since,
                        evidence,
                    });
                }
                let opened = w.opened;
                stuck.extend(
                    alarms
                        .iter()
                        .enumerate()
                        .filter_map(|(i, a)| self.stuck.decide(&agent, source, &w.trail, a, opened == Some(i), now)),
                );
                if let Some(t) = tracker.as_mut() {
                    let calls = w.turn.iter().filter(|e| e.kind == Kind::Call).count();
                    let session = session_of(path, source);
                    for (i, a) in alarms.iter().enumerate().filter(|(_, a)| super::nudge::nudges(a.detector)) {
                        let seen = super::nudge::Seen {
                            agent: path,
                            source,
                            session: &session,
                            detector: a.detector,
                            at: a.at,
                            since: a.since,
                            opens: opened == Some(i) || ticket::blocker_of(a.detector).is_some(),
                            polling: polling.contains(&a.detector),
                            calls,
                        };
                        let stages = stages.get_or_insert_with(|| super::nudge::load_stages(&dir));
                        let salt = salted.get_or_insert_with(|| salt(&dir)).clone();
                        let mut rows = || rows.clone();
                        t.alarm(&seen, stages, &salt, &mut rows, now, &dir);
                    }
                }
                // the pause rules, on every new event; a nudging pattern again after its failed nudge is Keeps acting
                let session = session_of(path, source);
                let team = tracker.as_ref().and_then(|t| t.team_of(&session));
                let normal = w.repo.as_ref().and_then(|r| normals.0.get(r)?.usable());
                let stages = stages.get_or_insert_with(|| super::nudge::load_stages(&dir));
                let mut fired = w.pause.check(&super::pauserules::Rules::load(stages), normal);
                let again = team.as_ref().and_then(|(t, r)| {
                    alarms.iter().find(|a| super::nudge::nudges(a.detector) && crate::fixes::nudged(t, r, a.detector))
                });
                if let Some(a) = again.filter(|_| w.pause.repeat_after_cap()) {
                    fired.push(("keeps_acting", 0.0, serde_json::json!({"repeated": a.detector})));
                }
                for (rule, value, mut detail) in fired {
                    let since = w.turn.first().map_or(at, |e| e.at);
                    // the blocked command, for the card: read only when Keeps acting fires after a blocked call
                    if let Some(b) = detail["blocker"].as_str().and_then(super::blockers::Blocker::of_name) {
                        let kind = if source == "codex" { "codex" } else { "claude-code" };
                        detail["command"] = super::nudge::evidence(&rows, kind, b.detector(), at).command.into();
                    }
                    let f = super::pauserules::Fired {
                        rule,
                        value,
                        detail,
                        agent: path,
                        source,
                        session: &session,
                        at,
                        since,
                        team: team.clone(),
                    };
                    let settings = settings.get_or_insert_with(|| crate::settings::load(None));
                    pauses.fire(&f, stages, settings, tracker.as_ref().map(|t| t.outbox.as_ref()), now, &dir);
                }
                if stopped && let Some(verdict) = evidence::verdict(&w.turn) {
                    let since = w.turn.first().map_or(at, |e| e.at);
                    out.push(Decision::from_verdict(&agent, at, since, &verdict, now));
                }
            }
            take(w, false);
        }
        // In time order over all agents. A watched agent's steps are new by its cursor; history read at first sight
        // counts only after the repository's newest folded step as the tick began, as it may have been folded before.
        closed.sort_by_key(|s| s.0);
        let mut cut: BTreeMap<String, Option<Timestamp>> = BTreeMap::new();
        let mut changed = false;
        for (at, repo, tokens, first) in closed {
            let normal = normals.0.entry(repo.clone()).or_default();
            let cut = *cut.entry(repo).or_insert(normal.last); // before this tick's first fold of the repository
            if !first || cut.is_none_or(|c| at > c) {
                normal.fold(tokens);
                normal.last = normal.last.max(Some(at));
                changed = true;
            }
        }
        if changed {
            normals.save(&normals_file);
        }
        watched.retain(|_, w| now.as_second() - w.seen.as_second() <= FORGET_AFTER);
        let mut read = |p: &Path, source: &str| events::tail_rows(p, source, Some(status::TAIL_BYTES));
        if let Some(t) = tracker.as_mut() {
            t.tick(now, &dir, &mut read, &|p: &Path| watched.contains_key(p));
        }
        pauses.tick(now, &dir, &mut read, &|p: &Path| watched.contains_key(p));
        out.retain(|d| record(d, file));
        for d in &stuck {
            stuck::record(d, &stuck::log_beside(file));
        }
        // a blocked alarm's text goes to its ticket, never to the shadow log
        let tickets = ticket::tickets_path(file);
        let mut read: BTreeMap<&str, Vec<_>> = BTreeMap::new();
        for d in &out {
            let (Some(blocker), Some(w)) = (ticket::blocker_of(&d.detector), watched.get(Path::new(&d.agent))) else {
                continue;
            };
            let Some((path, source)) = agents.iter().find(|(p, _)| p.to_string_lossy() == d.agent) else { continue };
            let rows =
                read.entry(&d.agent).or_insert_with(|| events::tail_rows(path, source, Some(status::TAIL_BYTES)));
            let t = ticket::build(rows, source, blocker, d.at, &d.agent, w.repo.as_deref().unwrap_or(""));
            append_capped(&tickets, &t.to_string(), SHADOW_MAX_BYTES, true);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(t: i64) -> Timestamp {
        Timestamp::from_second(t).unwrap()
    }
    fn alarm(detector: &'static str) -> Alarm {
        Alarm { detector, at: at(20), since: at(10), value: 4.0, threshold: 4.0 }
    }
    fn decision(detector: &'static str) -> Decision {
        Decision::from_alarm("/a.jsonl", &alarm(detector), at(30))
    }

    #[test]
    fn record_then_read_round_trips() {
        let tmp = tempfile::tempdir().unwrap();
        let log = tmp.path().join("state/shadow.jsonl");
        let two = [decision("repeat_same"), decision("novelty")];
        assert!(two.iter().all(|d| record(d, Some(&log))));
        assert_eq!(read(Some(&log)), two);
    }

    #[test]
    fn read_skips_bad_lines() {
        let tmp = tempfile::tempdir().unwrap();
        let log = tmp.path().join("shadow.jsonl");
        let good = decision("monologue").to_json().to_string();
        let cut = &good[..good.len() / 2];
        std::fs::write(&log, format!("{good}\n{{\n{cut}\n{good}\n")).unwrap();
        assert_eq!(read(Some(&log)).len(), 2);
    }

    #[test]
    fn log_is_capped() {
        let tmp = tempfile::tempdir().unwrap();
        let log = tmp.path().join("shadow.jsonl");
        let line = format!("{}\n", decision("monologue").to_json());
        std::fs::write(&log, line.repeat(SHADOW_MAX_BYTES as usize / line.len() + 2)).unwrap();
        assert!(record(&decision("novelty"), Some(&log)));
        let text = std::fs::read_to_string(&log).unwrap();
        assert!(text.len() as u64 <= SHADOW_MAX_BYTES);
        let parse = |l: &str| Decision::from_json(&serde_json::from_str(l).unwrap()).unwrap();
        assert_eq!(parse(text.lines().next().unwrap()).detector, "monologue");
        assert_eq!(parse(text.lines().last().unwrap()).detector, "novelty");
    }

    /// Claude Code rows: a prompt, a Bash call or an edit with its result, and the end of a turn.
    struct Log {
        path: PathBuf,
        rows: usize,
        cwd: String,
    }
    impl Log {
        fn add(&mut self, mut row: Value) {
            self.rows += 1;
            row["timestamp"] = json!(at(self.rows as i64).to_string());
            row["cwd"] = json!(self.cwd);
            let mut f = std::fs::OpenOptions::new().append(true).create(true).open(&self.path).unwrap();
            writeln!(f, "{row}").unwrap();
        }
        fn prompt(&mut self) {
            self.add(json!({"type": "user", "message": {"content": "go on"}}));
        }
        fn call(&mut self, name: &str, input: Value) {
            let id = format!("t{}", self.rows);
            self.add(json!({"type": "assistant", "message":
                {"content": [{"type": "tool_use", "id": id, "name": name, "input": input}]}}));
            self.add(json!({"type": "user", "message":
                {"content": [{"type": "tool_result", "tool_use_id": id, "content": "ok"}]}}));
        }
        fn denied(&mut self, command: &str) {
            let id = format!("t{}", self.rows);
            self.add(json!({"type": "assistant", "message":
                {"content": [{"type": "tool_use", "id": id, "name": "Bash", "input": {"command": command}}]}}));
            self.add(json!({"type": "user", "message": {"content": [
                {"type": "tool_result", "tool_use_id": id, "is_error": true, "content": "Permission denied"}]}}));
        }
        fn stop(&mut self) {
            self.add(json!({"type": "assistant", "message": {"stop_reason": "end_turn", "content": []}}));
        }
        fn failing(&mut self, command: &str) {
            let id = format!("t{}", self.rows);
            self.add(json!({"type": "assistant", "message":
                {"content": [{"type": "tool_use", "id": id, "name": "Bash", "input": {"command": command}}]}}));
            self.add(json!({"type": "user", "message": {"content": [
                {"type": "tool_result", "tool_use_id": id, "is_error": true, "content": "exit 1"}]}}));
        }
    }
    fn setup(tmp: &tempfile::TempDir) -> (Log, Vec<(PathBuf, String)>, PathBuf) {
        let path = tmp.path().join("agent.jsonl");
        let agents = vec![(path.clone(), "claude-code".to_string())];
        (Log { path, rows: 0, cwd: "/no/such/folder".into() }, agents, tmp.path().join("shadow.jsonl"))
    }

    #[test]
    fn first_sight_warms_up_without_logging() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut t, agents, log) = setup(&tmp);
        (0..5).for_each(|_| t.call("Bash", json!({"command": "ls"})));
        let r = Runner::new(Thresholds::default());
        assert!(r.tick(&agents, at(100), Some(&log)).is_empty());
        assert!(!log.exists());
    }

    #[test]
    fn new_events_after_warmup_are_logged_once() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut t, agents, log) = setup(&tmp);
        t.prompt();
        let r = Runner::new(Thresholds::default());
        r.tick(&agents, at(100), Some(&log));
        t.prompt();
        (0..4).for_each(|_| t.call("Bash", json!({"command": "ls"})));
        let written = r.tick(&agents, at(100), Some(&log));
        assert_eq!(written.iter().map(|d| d.detector.as_str()).collect::<Vec<_>>(), ["repeat_same"]);
        assert!(r.tick(&agents, at(100), Some(&log)).is_empty());
        assert_eq!(read(Some(&log)), written);
    }

    #[test]
    fn the_runner_logs_each_nudging_alarm_beside_its_log_without_text() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut t, agents, log) = setup(&tmp);
        t.prompt();
        let gate = crate::gate::Gate::default();
        let r = Runner::with_nudges(Thresholds::default(), gate, Arc::default());
        r.tick(&agents, at(100), Some(&log));
        t.prompt();
        (0..4).for_each(|_| t.call("Bash", json!({"command": "ls"})));
        r.tick(&agents, at(100), Some(&log));
        let rows = crate::adapters::rows(&super::super::nudge::log_path(tmp.path()));
        assert_eq!(rows.len(), 1, "{rows:?}");
        let row = &rows[0];
        // the same call with the same result is the agent waiting: never nudged
        assert_eq!(
            (&row["detector"], &row["eligible"], &row["why"]),
            (&json!("repeat_same"), &json!(false), &json!("polling"))
        );
        assert!(!serde_json::to_string(row).unwrap().contains("\"ls\""), "no command text");
        assert!(Runner::new(Thresholds::default()).nudging.is_none());
    }

    #[test]
    fn stop_after_edit_without_tests_logs_not_run() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut t, agents, log) = setup(&tmp);
        t.prompt();
        let r = Runner::new(Thresholds::default());
        r.tick(&agents, at(100), Some(&log));
        t.call("Edit", json!({"file_path": "src/foo.rs"}));
        r.tick(&agents, at(100), Some(&log));
        t.stop(); // the edit was seen a tick before the stop
        let written = r.tick(&agents, at(100), Some(&log));
        assert_eq!(written.len(), 1);
        assert_eq!(written[0].detector, "test_evidence");
        assert_eq!(written[0].evidence["verdict"], "not run");
        assert_eq!(written[0].since, at(1));
    }

    #[test]
    fn the_runner_keeps_repository_normals_beside_its_log() {
        use crate::ladder::repos::{Normals, repo_id, root, salt};
        let tmp = tempfile::tempdir().unwrap();
        let (mut t, agents, _) = setup(&tmp);
        let repo = tmp.path().join("repo");
        std::fs::create_dir(&repo).unwrap();
        t.cwd = repo.to_string_lossy().into_owned();
        let init = crate::worktree::git_env(&t.cwd, &["init", "-q"], &[]).unwrap();
        assert!(init.status.success());
        (0..3).for_each(|_| t.call("Bash", json!({"command": "ls"})));
        let log = tmp.path().join("state/shadow.jsonl");
        Runner::new(Thresholds::default()).tick(&agents, at(100), Some(&log));
        let dir = tmp.path().join("state");
        let file = dir.join("ladder-repos.json");
        let normals = Normals::load(&file);
        let id = repo_id(&root(&t.cwd), &salt(&dir));
        assert_eq!(normals.0.keys().collect::<Vec<_>>(), [&id]);
        assert_eq!(normals.0[&id].steps, 3);
        // a restarted brain sees the same history again and does not fold it twice
        Runner::new(Thresholds::default()).tick(&agents, at(100), Some(&log));
        assert_eq!(Normals::load(&file).0[&id].steps, 3);
    }

    #[test]
    fn a_watched_agents_older_step_seen_late_is_folded() {
        use crate::ladder::repos::Normals;
        let tmp = tempfile::tempdir().unwrap();
        let (mut a, mut agents, log) = setup(&tmp);
        let repo = tmp.path().join("repo");
        std::fs::create_dir(&repo).unwrap();
        a.cwd = repo.to_string_lossy().into_owned();
        assert!(crate::worktree::git_env(&a.cwd, &["init", "-q"], &[]).unwrap().status.success());
        let mut b = Log { path: tmp.path().join("b.jsonl"), rows: 0, cwd: a.cwd.clone() };
        agents.push((b.path.clone(), "claude-code".into()));
        (0..3).for_each(|_| a.call("Bash", json!({"command": "ls"}))); // steps closed up to 6 s
        b.prompt();
        let r = Runner::new(Thresholds::default());
        r.tick(&agents, at(100), Some(&log));
        let file = tmp.path().join("ladder-repos.json");
        assert_eq!(Normals::load(&file).0.values().map(|n| n.steps).collect::<Vec<_>>(), [3]);
        // b's rows, written at 2-5 s, show up a tick later: older than a's newest step, still new
        (0..2).for_each(|_| b.call("Bash", json!({"command": "ls"})));
        r.tick(&agents, at(100), Some(&log));
        let n = Normals::load(&file).0.into_values().next().unwrap();
        assert!(n.steps > 3, "{n:?}");
        assert_eq!(n.last, Some(at(6))); // an older step does not move it back
    }

    #[test]
    fn the_runner_reads_the_normals_once_and_folds_new_steps() {
        use crate::ladder::repos::Normals;
        let tmp = tempfile::tempdir().unwrap();
        let (mut t, agents, log) = setup(&tmp);
        let repo = tmp.path().join("repo");
        std::fs::create_dir(&repo).unwrap();
        t.cwd = repo.to_string_lossy().into_owned();
        assert!(crate::worktree::git_env(&t.cwd, &["init", "-q"], &[]).unwrap().status.success());
        (0..3).for_each(|_| t.call("Bash", json!({"command": "ls"})));
        let r = Runner::new(Thresholds::default());
        r.tick(&agents, at(100), Some(&log));
        let file = tmp.path().join("ladder-repos.json");
        std::fs::write(&file, "{ damaged").unwrap(); // not read again: the runner keeps its own
        r.tick(&agents, at(100), Some(&log));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ damaged"); // nothing new, nothing written
        (0..2).for_each(|_| t.call("Bash", json!({"command": "ls"})));
        r.tick(&agents, at(100), Some(&log));
        assert_eq!(Normals::load(&file).0.values().map(|n| n.steps).collect::<Vec<_>>(), [5]);
    }

    #[test]
    fn an_agents_repository_normal_stays_as_at_first_sight() {
        use crate::ladder::repos::{Normal, Normals, repo_id, root, salt};
        let tmp = tempfile::tempdir().unwrap();
        let (mut t, agents, log) = setup(&tmp);
        let repo = tmp.path().join("repo");
        std::fs::create_dir(&repo).unwrap();
        t.cwd = repo.to_string_lossy().into_owned();
        assert!(crate::worktree::git_env(&t.cwd, &["init", "-q"], &[]).unwrap().status.success());
        let id = repo_id(&root(&t.cwd), &salt(tmp.path()));
        let normal = Normal { mean: 100.0, steps: 60, last: None };
        assert!(Normals([(id.clone(), normal)].into()).save(&tmp.path().join("ladder-repos.json")));
        t.call("Bash", json!({"command": "ls"}));
        let r = Runner::new(Thresholds::default());
        let path = t.path.clone();
        let mean = |r: &Runner| r.agents.lock().unwrap()[&path].counting.repo_mean();
        r.tick(&agents, at(100), Some(&log));
        assert_eq!(mean(&r), Some(100.0));
        (0..3).for_each(|_| t.call("Bash", json!({"command": "ls"})));
        r.tick(&agents, at(100), Some(&log));
        assert!(Normals::load(&tmp.path().join("ladder-repos.json")).0[&id].steps > 61); // still folded for others
        assert_eq!(mean(&r), Some(100.0));
    }

    #[test]
    fn a_blocked_alarm_writes_one_private_ticket() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let (mut t, agents, log) = setup(&tmp);
        t.prompt();
        let r = Runner::new(Thresholds::default());
        r.tick(&agents, at(100), Some(&log));
        t.denied("./deploy.sh");
        t.denied("sh deploy.sh");
        let written = r.tick(&agents, at(100), Some(&log));
        assert_eq!(written.iter().map(|d| d.detector.as_str()).collect::<Vec<_>>(), ["blocked_permission"]);
        let tickets = tmp.path().join("blocked-tickets.jsonl");
        let text = std::fs::read_to_string(&tickets).unwrap();
        let ticket: Value = serde_json::from_str(text.trim_end()).unwrap();
        assert_eq!((text.lines().count(), ticket["blocker"].as_str()), (1, Some("permission")));
        assert_eq!(ticket["evidence"][0]["command"], "./deploy.sh");
        assert_eq!(std::fs::metadata(&tickets).unwrap().permissions().mode() & 0o777, 0o600);
        let shadow = std::fs::read_to_string(&log).unwrap();
        assert!(!shadow.contains("deploy.sh") && !shadow.contains("Permission denied"));
    }

    #[test]
    fn five_calls_after_a_blocked_alarm_log_a_shadow_keeps_acting_pause() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut t, agents, log) = setup(&tmp);
        t.prompt();
        let r = Runner::new(Thresholds::default());
        r.tick(&agents, at(100), Some(&log));
        t.denied("./deploy.sh");
        t.denied("sh deploy.sh");
        (0..4).for_each(|i| t.call("Read", json!({"file_path": format!("src/{i}.rs")})));
        r.tick(&agents, at(100), Some(&log));
        let pauses = tmp.path().join("shadow-pause.jsonl");
        assert!(!pauses.exists(), "four calls after it");
        t.call("Read", json!({"file_path": "src/4.rs"}));
        r.tick(&agents, at(100), Some(&log));
        let rows = crate::adapters::rows(&pauses);
        assert_eq!(rows.len(), 1, "{rows:?}");
        let row = &rows[0];
        assert_eq!(
            (&row["rule"], &row["value"], &row["acted"], &row["ours"]),
            (&json!("keeps_acting"), &json!(5.0), &json!(false), &json!(false))
        );
    }

    #[test]
    fn the_ticket_file_is_capped() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("blocked-tickets.jsonl");
        let line = format!("{{\"n\":\"{}\"}}", "x".repeat(99));
        let full = format!("{line}\n").repeat(100);
        let mode = |f: &Path| std::fs::metadata(f).unwrap().permissions().mode() & 0o777;
        let open_to_all = |f: &Path| std::fs::set_permissions(f, std::fs::Permissions::from_mode(0o644)).unwrap();
        std::fs::write(&file, &full).unwrap();
        let stale = file.with_extension("tmp"); // left by a crash, readable by all
        std::fs::write(&stale, "old").unwrap();
        open_to_all(&stale);
        assert!(append_capped(&file, "{\"n\":\"last\"}", full.len() as u64, true));
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.len() < full.len());
        assert!(text.lines().next().unwrap().ends_with("xx\"}") && text.ends_with("{\"n\":\"last\"}\n"));
        assert_eq!(mode(&file), 0o600);
        // a ticket file readable by all is made private on the next append
        open_to_all(&file);
        assert!(append_capped(&file, "{}", full.len() as u64 * 2, true));
        assert_eq!(mode(&file), 0o600);
    }

    #[test]
    fn verdict_decision_names_test_evidence() {
        let d = Decision::from_verdict("/a.jsonl", at(20), at(10), &Verdict::CannotTell, at(30));
        assert_eq!(d.detector, "test_evidence");
        assert_eq!(d.evidence["verdict"], "cannot tell");
        assert_eq!(d.step, 2);
    }

    /// A loop alarm that is not polling, then `n` more failing calls in ticks of ten; `edit` puts a successful edit
    /// after that many of them. Returns the log.
    fn tail_run(n: usize, edit: Option<usize>, alarm: bool) -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let (mut t, agents, log) = setup(&tmp);
        t.prompt();
        let r = Runner::new(Thresholds::default());
        r.tick(&agents, at(100), Some(&log));
        t.prompt();
        if alarm {
            (0..4).for_each(|_| t.failing("make"));
        }
        for i in 0..n {
            match (edit == Some(i), alarm) {
                (true, _) => t.call("Edit", json!({"file_path": "src/foo.rs"})),
                (_, true) => t.failing(&format!("make step{i}")),
                _ => t.call("Read", json!({"file_path": format!("src/{i}.rs")})),
            }
            if i % 10 == 9 {
                r.tick(&agents, at(100), Some(&log));
            }
        }
        r.tick(&agents, at(100), Some(&log));
        (tmp, log)
    }
    fn tail_rows(log: &Path) -> Vec<Decision> {
        read(Some(log)).into_iter().filter(|d| d.detector == "unproductive_tail").collect()
    }

    #[test]
    fn a_long_tail_in_a_stretch_logs_once() {
        let (_tmp, log) = tail_run(45, None, true);
        let rows = tail_rows(&log);
        assert_eq!(rows.len(), 1, "{rows:?}");
        let (value, threshold) = (rows[0].evidence["value"].as_u64().unwrap(), &rows[0].evidence["threshold"]);
        assert!(value >= 40 && *threshold == json!(40) && rows[0].step == 2, "{rows:?}");
        let (_tmp, log) = tail_run(45, Some(30), true);
        assert!(tail_rows(&log).is_empty());
    }

    #[test]
    fn a_tail_outside_a_stretch_does_not_fire() {
        let (_tmp, log) = tail_run(45, None, false);
        assert!(tail_rows(&log).is_empty());
    }

    #[test]
    fn tails_keep_the_latest_fresh_row_per_agent() {
        let tmp = tempfile::tempdir().unwrap();
        let log = tmp.path().join("shadow.jsonl");
        let row = |agent: &str, logged: i64, calls: u64| Decision {
            at: at(logged - 5),
            logged: at(logged),
            agent: agent.into(),
            step: 2,
            detector: "unproductive_tail".into(),
            since: at(0),
            evidence: json!({"value": calls, "threshold": 40}),
        };
        for d in [row("/a", 100, 41), row("/a", 200, 50), row("/b", 100, 42), row("/c", 10, 43)] {
            assert!(record(&d, Some(&log)));
        }
        assert!(record(&decision("repeat_error"), Some(&log)));
        // a row near the end of a log over 64 KiB is still found; the cut first line is dropped
        let filler = format!("{}\n", decision("monologue").to_json()).repeat(600);
        let mut text = std::fs::read_to_string(&log).unwrap();
        text.insert_str(0, &filler);
        std::fs::write(&log, text).unwrap();
        assert!(std::fs::metadata(&log).unwrap().len() > 64 * 1024);
        let mut found = tails(&log, at(399));
        found.sort_by(|x, y| x.agent.cmp(&y.agent));
        assert_eq!(
            found,
            [
                Tail { agent: "/a".into(), alarm: at(195), calls: 50 },
                Tail { agent: "/b".into(), alarm: at(95), calls: 42 }
            ]
        );
    }

    fn log(path: &Path, cwd: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let at = |m: i64| (status::now_utc() - jiff::SignedDuration::from_mins(m)).to_string();
        let rows = [
            json!({"type": "user", "timestamp": at(10), "cwd": cwd, "message": {"role": "user", "content": "go"}}),
            json!({"type": "assistant", "timestamp": at(9), "message": {"content": [{"type": "text", "text": "ok"}],
                   "stop_reason": "end_turn"}}),
        ];
        std::fs::write(path, rows.iter().map(|r| format!("{r}\n")).collect::<String>()).unwrap();
    }

    #[test]
    fn agents_now_lists_only_the_last_hour() {
        let tmp = tempfile::tempdir().unwrap();
        let (new, old) = (tmp.path().join("claude/-p/new.jsonl"), tmp.path().join("claude/-p/old.jsonl"));
        log(&new, "/tmp/p");
        log(&old, "/tmp/p");
        let ago = std::time::SystemTime::now() - std::time::Duration::from_secs(2 * 3600);
        std::fs::File::options().write(true).open(&old).unwrap().set_modified(ago).unwrap();
        let got = agents_now(&tmp.path().join("claude"), &tmp.path().join("codex"), status::now_utc());
        assert_eq!(got, vec![(new, "claude-code".to_string())]);
    }

    #[test]
    fn agents_now_skips_staged_and_own() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("claude");
        log(&root.join("-a/s.jsonl"), &format!("{}run1", super::super::staged_root()));
        log(&root.join("-b/s.jsonl"), crate::answers::default_workdir().to_str().unwrap());
        let keep = root.join("-c/s.jsonl");
        log(&keep, "/tmp/p");
        let got = agents_now(&root, &tmp.path().join("codex"), status::now_utc());
        assert_eq!(got, vec![(keep, "claude-code".to_string())]);
    }

    /// Rows that build no event, `kib` KiB in all.
    fn filler(t: &mut Log, kib: usize) {
        (0..kib / 10).for_each(|_| t.add(json!({"type": "progress", "data": "x".repeat(10 * 1024)})));
    }
    fn watched<T>(r: &Runner, path: &Path, f: impl FnOnce(&Watched) -> T) -> T {
        f(&r.agents.lock().unwrap()[path])
    }

    #[test]
    fn a_burst_larger_than_the_tail_is_not_lost() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut t, agents, log) = setup(&tmp);
        t.prompt();
        let r = Runner::new(Thresholds::default());
        r.tick(&agents, at(100), Some(&log));
        (0..3).for_each(|_| t.call("Bash", json!({"command": "cargo test"})));
        filler(&mut t, 700);
        r.tick(&agents, at(100), Some(&log));
        let runs = watched(&r, &t.path, |w| w.turn.iter().filter(|e| e.test.is_some()).count());
        assert_eq!(runs, 3);
    }

    /// A Codex rollout with its `session_meta` and a prompt.
    fn codex_log(tmp: &tempfile::TempDir) -> (PathBuf, Vec<(PathBuf, String)>) {
        let path = tmp.path().join("rollout-2026-12-08T00-00-00-0193a2b4-0000-7000-8000-000000000000.jsonl");
        let rows = [
            json!({"type": "session_meta", "timestamp": at(1).to_string(), "payload": {"id": "s", "cwd": "/no/such"}}),
            json!({"type": "response_item", "timestamp": at(2).to_string(), "payload":
                {"type": "message", "role": "user", "content": [{"type": "input_text", "text": "go on"}]}}),
        ];
        std::fs::write(&path, rows.iter().map(|r| format!("{r}\n")).collect::<String>()).unwrap();
        (path.clone(), vec![(path, "codex".to_string())])
    }

    #[test]
    fn a_partial_line_waits_for_its_end() {
        let tmp = tempfile::tempdir().unwrap();
        let (path, agents) = codex_log(&tmp);
        let log = tmp.path().join("shadow.jsonl");
        let r = Runner::new(Thresholds::default());
        r.tick(&agents, at(100), Some(&log));
        let stop = json!({"type": "event_msg", "timestamp": at(3).to_string(), "payload": {"type": "task_complete"}});
        let mut f = std::fs::OpenOptions::new().append(true).open(&path).unwrap();
        write!(f, "{stop}").unwrap();
        let stops = |r: &Runner| watched(r, &path, |w| w.trail.iter().filter(|e| e.kind == Kind::Stop).count());
        r.tick(&agents, at(100), Some(&log));
        assert_eq!(stops(&r), 0);
        writeln!(f).unwrap();
        r.tick(&agents, at(100), Some(&log));
        assert_eq!(stops(&r), 1);
        // a later row makes the next read cover the stop again: the cursor keeps it from counting twice
        let pad = json!({"type": "response_item", "timestamp": at(4).to_string(), "payload": {"type": "reasoning"}});
        writeln!(f, "{pad}").unwrap();
        r.tick(&agents, at(100), Some(&log));
        assert_eq!(stops(&r), 1);
    }

    #[test]
    fn an_idle_transcript_costs_a_stat() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut t, agents, log) = setup(&tmp);
        t.prompt();
        filler(&mut t, 1024);
        t.call("Bash", json!({"command": "ls"}));
        let r = Runner::new(Thresholds::default());
        r.tick(&agents, at(100), Some(&log));
        let read = |r: &Runner| {
            status::BETWEEN_BYTES.with(|c| c.set(0));
            r.tick(&agents, at(100), Some(&log));
            status::BETWEEN_BYTES.with(|c| c.get())
        };
        assert_eq!(read(&r), 0);
        filler(&mut t, 10);
        assert!(read(&r) < 600 * 1024);
    }

    #[test]
    fn a_replaced_or_truncated_log_starts_over() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut t, agents, log) = setup(&tmp);
        t.prompt();
        let r = Runner::new(Thresholds::default());
        r.tick(&agents, at(100), Some(&log));
        let short = std::fs::read(&t.path).unwrap();
        t.prompt();
        (0..4).for_each(|_| t.call("Bash", json!({"command": "ls"})));
        assert_eq!(r.tick(&agents, at(100), Some(&log)).len(), 1); // repeat_same
        let len = |p: &Path| std::fs::metadata(p).unwrap().len();
        // the same bytes under a new inode: seen afresh, nothing counted again
        let copy = tmp.path().join("copy.jsonl");
        std::fs::copy(&t.path, &copy).unwrap();
        std::fs::rename(&copy, &t.path).unwrap();
        assert!(r.tick(&agents, at(100), Some(&log)).is_empty());
        assert_eq!(watched(&r, &t.path, |w| w.offset), len(&t.path));
        // cut back to its first row: seen afresh, then new rows count
        std::fs::write(&t.path, &short).unwrap();
        assert!(r.tick(&agents, at(100), Some(&log)).is_empty());
        assert_eq!(watched(&r, &t.path, |w| (w.offset, w.cursor)), (short.len() as u64, (at(1), 0)));
        t.prompt();
        (0..4).for_each(|_| t.call("Bash", json!({"command": "ls"})));
        assert_eq!(r.tick(&agents, at(100), Some(&log)).len(), 1);
        assert_eq!(read(Some(&log)).len(), 2);
    }

    #[test]
    fn live_events_match_today_s_tail_read() {
        let tmp = tempfile::tempdir().unwrap();
        let (mut t, _, _) = setup(&tmp);
        for i in 0..40 {
            t.prompt();
            t.call("Bash", json!({"command": format!("cargo test step{i}")}));
            filler(&mut t, 20);
            t.stop();
        }
        let (codex, _) = codex_log(&tmp);
        let mut f = std::fs::OpenOptions::new().append(true).open(&codex).unwrap();
        for i in 0..40 {
            let row = |kind: &str, p: Value| json!({"type": kind, "timestamp": at(10 + i).to_string(), "payload": p});
            let pad = json!({"type": "message", "role": "developer", "content": "x".repeat(20 * 1024)});
            writeln!(f, "{}", row("response_item", pad)).unwrap();
            writeln!(f, "{}", row("event_msg", json!({"type": "task_complete"}))).unwrap();
        }
        for (path, source) in [(&t.path, "claude-code"), (&codex, "codex")] {
            let len = std::fs::metadata(path).unwrap().len();
            assert!(len > status::TAIL_BYTES);
            let (rows, end) = rows_from(path, source, len.saturating_sub(status::TAIL_BYTES)).unwrap();
            assert_eq!(end, len);
            let today = events::read(path, source, Some(status::TAIL_BYTES)).events;
            assert!(today.len() > 20, "{source}");
            assert_eq!(stream_of(source, &rows).events, today, "{source}");
        }
    }
}
