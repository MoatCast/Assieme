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
use crate::util::lock;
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

const TAIL_FRESH_S: i64 = 5 * 60;

/// An agent's latest "No progress" row: the alarm's time and the minutes since its last edit or passing test.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Tail {
    pub agent: String,
    pub alarm: Timestamp,
    pub minutes: u64,
}

/// The "No progress" rows logged in the last 5 minutes, the latest per agent.
pub(crate) fn tails(log: &Path, now: Timestamp) -> Vec<Tail> {
    let mut latest: BTreeMap<String, (Timestamp, Tail)> = BTreeMap::new();
    // only the newest 64 KiB: this runs on every menu bar poll
    let text = crate::menubar::tail(log, 64 * 1024);
    let rows = text.lines().filter_map(|l| Decision::from_json(&serde_json::from_str(l).ok()?));
    for d in rows.filter(|d| d.detector == "unproductive_tail") {
        let (Some(minutes), true) =
            (d.evidence["value"].as_u64(), now.as_second() - d.logged.as_second() < TAIL_FRESH_S)
        else {
            continue;
        };
        let tail = Tail { agent: d.agent.clone(), alarm: d.at, minutes };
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
    /// The open stretch's alarm time and start, and whether its alarm is polling.
    stretch: Option<(Timestamp, Timestamp)>,
    polling: bool,
    /// The last successful edit or passing test, or the turn's start: where "No progress" counts from.
    progress_at: Option<Timestamp>,
    /// "No progress" fired since `progress_at`.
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
            (self.stretch, self.polling) = (Some((a.at, a.since)), super::moments::is_polling(a.detector, &e));
        }
        let progress = !e.edits.is_empty() || e.test.as_ref().is_some_and(|t| t.passed);
        if matches!(e.kind, Kind::Prompt { .. }) || (e.kind == Kind::Call && progress) || self.progress_at.is_none() {
            (self.progress_at, self.tail_fired) = (Some(e.at), false);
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

    /// "No progress", once: the latest call comes `quiet_s` or more after the last successful edit or passing test (or
    /// the turn's start), outside a polling loop. The call's time, where it counts from, and the whole minutes.
    fn tail_alert(&mut self, quiet_s: f64) -> Option<(Timestamp, Timestamp, u64)> {
        let last = self.trail.last().filter(|e| e.kind == Kind::Call)?;
        let since = self.progress_at.filter(|_| !self.tail_fired && !(self.open && self.polling))?;
        let secs = (last.at - since).as_secs_f64();
        (secs >= quiet_s).then(|| {
            self.tail_fired = true;
            (last.at, since, (secs / 60.0) as u64)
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
        let mut watched = lock(&self.agents);
        let (mut out, mut stuck) = (vec![], vec![]);
        let quiet_s = crate::settings::threshold("quiet_minutes") * 60.0; // Settings › Fixes, "No progress for"
        // the repository normals and their salt sit beside the shadow log
        let dir = file.and_then(Path::parent).map_or_else(quiet::state_dir, Path::to_path_buf);
        let normals_file = dir.join("ladder-repos.json");
        let mut loaded = lock(&self.normals);
        let normals = loaded.get_or_insert_with(|| Normals::load(&normals_file));
        let mut salted = None;
        let mut tracker = self.nudging.as_ref().map(|t| lock(t));
        let mut stages = None;
        let mut pauses = lock(&self.pauses);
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
            // git runs in this folder, so never in one macOS would ask the person about
            let cwd = stream.cwd.as_deref().filter(|c| !teammap::asks_first(Some(c)));
            if let Some(w) = watched.get_mut(path) {
                (w.offset, w.len, w.ino) = (end, len, ino);
            }
            let Some(last) = cursors(&stream.events).max() else { continue }; // damaged: try again later
            let Some(w) = watched.get_mut(path) else {
                let salt = salted.get_or_insert_with(|| salt(&dir));
                let repo = cwd.map(|c| repo_id(&root(c), salt));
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
                    progress_at: None,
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
                    e.tree = tree.get_or_insert_with(|| cwd.and_then(evidence::tree_hash)).clone();
                }
                let at = e.at;
                if let Some(t) = tracker.as_mut() {
                    t.event(path, &e);
                }
                let polling: Vec<&str> =
                    super::moments::LOOPS.iter().copied().filter(|d| super::moments::is_polling(d, &e)).collect();
                let alarms = w.push(e);
                out.extend(alarms.iter().map(|a| Decision::from_alarm(&agent, a, now)));
                if let Some((alarm, since, minutes)) = w.tail_alert(quiet_s) {
                    let evidence = json!({"value": minutes, "threshold": quiet_s / 60.0});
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
mod tests;
