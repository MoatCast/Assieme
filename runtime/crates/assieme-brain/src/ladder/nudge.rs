//! Ladder nudges (row C, step 4): what the gate hook hands an agent at its next tool call when a fixed rule saw it
//! loop or keep hitting a blocker. The text lives only in memory and in Activity; the logs hold no text.
use super::blockers::Blocker;
use super::events::{self, CallText};
use super::ticket::blocker_of;
use crate::prelude::*;
use crate::util::lock;
use regex::Regex;
use sha2::{Digest, Sha256};

/// The loop detectors that nudge, and the only ones held back: their cost is low.
const LOOP_NUDGES: [&str; 4] = ["repeat_same", "repeat_error", "alternating", "cusum_failures"];
/// The most characters a hint may hold.
const HINT_MAX: usize = 600;
const COMMAND_MAX: usize = 120;
const ERROR_MAX: usize = 160;
/// Calls read back for `cusum_failures`' "{failed} of the last {of}".
const CUSUM_WINDOW: usize = 20;
/// The content-free notice: the second arm, and what replaces a hint that fails [`check`].
pub const NOTICE: &str = "Assieme: that approach failed; try a different one.";
const OPTIONS: &str = "Options: read the error and the code it names; reconsider your last edit and try another \
                       approach; or stop and report what blocks you.";
/// Words a hint never carries, from a template or a slot.
const BANNED: [&str; 4] = ["thing", "something", "nothing", "everything"];

/// A nudging detector: the four loop detectors and the four `blocked_*`.
pub fn nudges(detector: &str) -> bool {
    LOOP_NUDGES.contains(&detector) || blocker_of(detector).is_some()
}

/// Which of the three arms an eligible alarm is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Arm {
    Template,
    Notice,
    #[serde(rename = "none")]
    Hold,
}

/// sha256(salt, agent, alarm time) as a number: the same alarm always draws the same.
fn draw(salt: &[u8], agent: &str, at: Timestamp) -> u64 {
    let mut h = Sha256::new();
    h.update(salt);
    h.update(agent.as_bytes());
    h.update(at.as_millisecond().to_be_bytes());
    let d = h.finalize();
    u64::from_be_bytes(std::array::from_fn(|i| d[i]))
}

/// The arm of an eligible alarm: a blocked alarm is never held back (no costly stuck agent is left alone on purpose);
/// a loop alarm goes to one of three equal arms.
pub fn arm(salt: &[u8], agent: &str, at: Timestamp, detector: &str) -> Arm {
    if blocker_of(detector).is_some() {
        return Arm::Template;
    }
    [Arm::Template, Arm::Notice, Arm::Hold][(draw(salt, agent, at) % 3) as usize]
}

/// In stage "live", one loop alarm in ten stays held back (by the same draw), so the realised effect stays measured.
fn live_hold(salt: &[u8], agent: &str, at: Timestamp, detector: &str) -> bool {
    blocker_of(detector).is_none() && draw(salt, agent, at).is_multiple_of(10)
}

/// What a hint says, read from the transcript up to the alarm. Every text slot is [`clean`]ed.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Evidence {
    /// The repeated shell command (normalised), or the tool's name when it has none.
    pub command: String,
    /// Whether `command` is a shell command, which a deny can match.
    pub shell: bool,
    /// [`command_key`] of the shell command: what a deny matches.
    pub key: String,
    /// The other side of an alternation.
    pub other: Option<String>,
    /// The last lines of the latest failed output; "" when the calls did not fail.
    pub error: String,
    pub count: usize,
    pub failed: usize,
    pub of: usize,
    pub blocker: Option<Blocker>,
}

/// The last two non-empty lines of an output, scrubbed before they are cut, as one line.
fn error_of(output: &str) -> String {
    let scrubbed = super::window::scrub_secrets(output);
    let lines: Vec<&str> = scrubbed.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    clean(&lines[lines.len().saturating_sub(2)..].join(" "), ERROR_MAX)
}

fn name_of(c: &CallText) -> (String, bool) {
    if c.command.trim().is_empty() { (clean(&c.tool, COMMAND_MAX), false) } else { (normalise(&c.command), true) }
}

/// The evidence for `detector`'s alarm at `at`, from the turn's calls up to it (as `ticket::build` reads them).
pub fn evidence(rows: &[Map<String, Value>], source: &str, detector: &str, at: Timestamp) -> Evidence {
    let steps = super::window::steps(rows);
    let started = steps.iter().rev().find(|s| s.asked().is_some() && s.at.is_some_and(|t| t <= at)).and_then(|s| s.at);
    let calls: Vec<CallText> = events::call_texts(rows, source)
        .into_iter()
        .filter(|c| c.at <= at && started.is_none_or(|s| c.at >= s))
        .collect();
    let mut e = Evidence::default();
    if let Some(blocker) = blocker_of(detector) {
        let blocked: Vec<_> = events::blocked_calls(rows, source)
            .into_iter()
            .filter(|c| c.blocker == blocker && c.at <= at && started.is_none_or(|s| c.at >= s))
            .collect();
        if let Some(last) = blocked.last() {
            (e.command, e.shell) = (normalise(&last.command), !last.command.trim().is_empty());
            e.key = command_key(&last.command);
            e.error = error_of(&last.output);
        }
        e.count = blocked.len();
        e.blocker = Some(blocker);
        return e;
    }
    let Some(last) = calls.last() else { return e };
    (e.command, e.shell) = name_of(last);
    e.key = command_key(&last.command);
    let key = |c: &CallText| (c.tool.clone(), normalise(&c.command), c.failed);
    match detector {
        "alternating" => {
            let other = calls.iter().rev().map(key).find(|k| *k != key(last));
            let run = other
                .as_ref()
                .map_or(1, |o| calls.iter().rev().take_while(|c| key(c) == key(last) || key(c) == *o).count());
            e.other = calls.iter().rev().find(|c| Some(key(c)) == other).map(|c| name_of(c).0);
            e.count = run;
        }
        "cusum_failures" => {
            let window = &calls[calls.len().saturating_sub(CUSUM_WINDOW)..];
            e.of = window.len();
            e.failed = window.iter().filter(|c| c.failed).count();
            if let Some(f) = calls.iter().rev().find(|c| c.failed) {
                (e.command, e.shell) = name_of(f);
            }
        }
        _ => e.count = calls.iter().rev().take_while(|c| key(c) == key(last)).count(),
    }
    if let Some(f) = calls.iter().rev().find(|c| c.failed && name_of(c).0 == e.command) {
        e.error = error_of(&f.output);
    }
    e
}

/// The templated hint for `detector`, filled from `e`.
pub fn hint(detector: &str, e: &Evidence) -> String {
    let error = if e.error.is_empty() { String::new() } else { format!(": {}", e.error) };
    match detector {
        "alternating" => format!(
            "Assieme: the last {} steps alternate between `{}` and `{}` with the same results. {OPTIONS}",
            e.count,
            e.command,
            e.other.as_deref().unwrap_or("")
        ),
        "cusum_failures" => format!(
            "Assieme: {} of the last {} tool calls failed, most recently `{}`{error}. {OPTIONS}",
            e.failed, e.of, e.command
        ),
        d if blocker_of(d).is_some() => format!(
            "Assieme: `{}` failed {} times{error}. {} Stop retrying it, say what you need, and wait.",
            e.command,
            e.count,
            e.blocker.or(blocker_of(d)).map_or("", Blocker::agent_need)
        ),
        _ => format!(
            "Assieme: `{}` has run {} times in a row with the same result{error}. {OPTIONS}",
            e.command, e.count
        ),
    }
}

/// One detector for each wording of [`deny_reason`], which the owner approves with the templates.
const DENY_WORDINGS: [&str; 2] = ["repeat_same", "alternating"];

/// Why the gate refuses the repeated command.
fn deny_reason(detector: &str, e: &Evidence) -> String {
    match (detector, &e.other) {
        // the count is of both commands together
        ("alternating", Some(other)) => format!(
            "Assieme blocked `{}`: the last {} steps alternate between it and `{other}` with the same results. {OPTIONS}",
            e.command, e.count
        ),
        _ => {
            format!("Assieme blocked `{}`: it already ran {} times with the same result. {OPTIONS}", e.command, e.count)
        }
    }
}

fn has_banned(text: &str) -> bool {
    text.split(|c: char| !c.is_alphanumeric()).any(|w| BANNED.contains(&w.to_lowercase().as_str()))
}

/// The fixed check every filled hint passes before it is sent: at most [`HINT_MAX`] characters, names the observed
/// command, holds no link, no slot spans lines, and none of the banned words in Assieme's own words (a quoted command
/// or error may hold them: git's "nothing to commit").
pub fn check(text: &str, e: &Evidence) -> bool {
    let slots = [Some(e.command.as_str()), e.other.as_deref(), Some(e.error.as_str())];
    text.chars().count() <= HINT_MAX
        && !e.command.is_empty()
        && text.contains(&format!("`{}`", e.command))
        && !text.contains("http://")
        && !text.contains("https://")
        && slots.iter().flatten().all(|s| !s.contains('\n') && !s.contains('\r'))
        && !has_banned(
            &slots.iter().flatten().filter(|s| !s.is_empty()).fold(text.to_string(), |t, s| t.replace(*s, "")),
        )
}

/// The text to send for a templated nudge, and whether the template passed [`check`]: a hint that fails it is
/// replaced by the content-free [`NOTICE`].
pub fn message(detector: &str, e: &Evidence) -> (String, bool) {
    let text = hint(detector, e);
    if check(&text, e) { (text, true) } else { (NOTICE.to_string(), false) }
}

/// One line, secrets scrubbed, links replaced by `<link>`, backticks removed, at most `max` characters.
pub fn clean(slot: &str, max: usize) -> String {
    static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"https?://\S+").expect("a fixed pattern"));
    let line = slot.trim_start().lines().next().unwrap_or("");
    let scrubbed = super::window::scrub_secrets(line);
    let text = LINK.replace_all(&scrubbed, "<link>").replace('`', "");
    text.trim().chars().take(max).collect()
}

/// The form both an alarm's evidence command and the gate's `tool_input.command` pass through, so a deny matches the
/// command it names: the shell commands in it (`crate::shell::commands_of`), whitespace collapsed, then [`clean`] to 120.
fn normalise(command: &str) -> String {
    clean(&whole(command), 120)
}

/// The command with its words rejoined, uncut.
fn whole(command: &str) -> String {
    let commands = crate::shell::commands_of(Some(command));
    commands.iter().map(|c| crate::util::words(c).join(" ")).collect::<Vec<_>>().join(" && ")
}

/// What a deny matches: a hash of the whole normalised command, so commands sharing a long prefix (heredocs,
/// patches) are told apart; [`normalise`] keeps the cut form for display.
pub fn command_key(command: &str) -> String {
    crate::util::hex(&Sha256::digest(whole(command))[..12])
}

// --- stages ---------------------------------------------------------------------------------------------------------

/// Where a ladder rule stands, per agent kind for nudges. Moved by command (`ladder-nudge stage`), never by time; the
/// harm stop and drift move one back by themselves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Shadow,
    Arms,
    Live,
    Off,
}

pub const KINDS: [&str; 2] = ["claude", "codex"];

/// `ladder-stage.json` in the state folder `dir`.
fn stage_path(dir: &Path) -> PathBuf {
    dir.join("ladder-stage.json")
}

/// The stage file, every missing value at its default: every rule in shadow.
pub fn load_stages(dir: &Path) -> Value {
    let mut v = crate::quiet::read_json(&stage_path(dir), serde_json::json!({}));
    if !v.is_object() {
        v = serde_json::json!({});
    }
    for (key, kinds) in [("nudges", &KINDS[..]), ("pause_rules", &["high_tokens", "keeps_acting"][..])] {
        if !v[key].is_object() {
            v[key] = serde_json::json!({});
        }
        for k in kinds {
            if serde_json::from_value::<Stage>(v[key][*k].clone()).is_err() {
                v[key][*k] = serde_json::json!(Stage::Shadow);
            }
        }
    }
    if serde_json::from_value::<Stage>(v["attention"].clone()).is_err() {
        v["attention"] = serde_json::json!(Stage::Shadow);
    }
    v
}

pub fn save_stages(dir: &Path, v: &Value) -> bool {
    crate::quiet::write_json(&stage_path(dir), v).is_ok()
}

pub fn stage_of(v: &Value, key: &str, sub: Option<&str>) -> Stage {
    let x = sub.map_or(&v[key], |s| &v[key][s]);
    serde_json::from_value(x.clone()).unwrap_or(Stage::Shadow)
}

/// "claude" or "codex" from `status::Agent::source`.
pub fn kind_of(source: &str) -> &'static str {
    if source == "codex" { "codex" } else { "claude" }
}

/// The hash of the templates' wording, as the owner approved it: every template filled from one fixed example.
fn wording_hash() -> String {
    let mut e = Evidence {
        command: "cmd".into(),
        shell: true,
        key: String::new(),
        other: Some("other".into()),
        error: "error".into(),
        count: 4,
        failed: 3,
        of: 5,
        blocker: None,
    };
    let mut h = Sha256::new();
    for d in LOOP_NUDGES.iter().copied().chain(Blocker::ALL.map(Blocker::detector)) {
        e.blocker = blocker_of(d);
        h.update(hint(d, &e).as_bytes());
    }
    for d in DENY_WORDINGS {
        h.update(deny_reason(d, &e).as_bytes());
    }
    h.update(NOTICE.as_bytes());
    crate::util::hex(&h.finalize()[..8])
}

/// What Activity says a nudge was for.
pub fn reason(detector: &str) -> &'static str {
    match detector {
        "repeat_same" | "repeat_error" => "It ran the same command again and again with the same result.",
        "alternating" => "It switched between two commands with the same results.",
        "cusum_failures" => "Most of its recent tool calls failed.",
        _ => "It kept retrying a command it is blocked from running.",
    }
}

// --- what the brain must do ------------------------------------------------------------------------------------------

/// What the ladder asks the brain loop to do. Every act names the agent's session, which the brain resolves to a
/// terminal; an act it cannot resolve, or on a team found outside Assieme, comes back through [`Outbox::refused`].
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    Hint {
        agent: PathBuf,
        session: String,
        id: String,
        text: String,
        detector: String,
        arm: Arm,
    },
    /// The no-nudge arm: nothing is sent, but it meets the same filters as a hint.
    Hold {
        agent: PathBuf,
        session: String,
        id: String,
        detector: String,
    },
    Deny {
        agent: PathBuf,
        session: String,
        id: String,
        commands: Vec<String>,
        reason: String,
        shadow: bool,
    },
    /// A deny ends: the agent edited a file or a test passed, or its outcome window closed.
    Lift {
        session: String,
        id: String,
    },
    /// A delivered nudge whose outcome is failed: kept in the ledger, and the agent is paused.
    Failed {
        agent: PathBuf,
        session: String,
        id: String,
        detector: String,
    },
    Pause {
        agent: PathBuf,
        session: String,
        rule: crate::fixes::Reason,
        measured: Value,
    },
}

/// Shared by the ladder's Runner, which decides, and the brain loop, which acts.
#[derive(Default)]
pub struct Outbox {
    acts: Mutex<Vec<Act>>,
    refused: Mutex<Vec<(String, String)>>,
    /// terminal -> (team, role) of each live Assieme agent, set by the brain loop
    terminals: Mutex<BTreeMap<String, (String, String)>>,
}

impl Outbox {
    pub fn put(&self, act: Act) {
        lock(&self.acts).push(act);
    }

    pub fn take(&self) -> Vec<Act> {
        std::mem::take(&mut *lock(&self.acts))
    }

    pub fn is_empty(&self) -> bool {
        lock(&self.acts).is_empty()
    }

    /// The brain could not act on `id`: `why` is logged beside its decision.
    pub fn refuse(&self, id: &str, why: &str) {
        lock(&self.refused).push((id.into(), why.into()));
    }

    pub fn refused(&self) -> Vec<(String, String)> {
        std::mem::take(&mut *lock(&self.refused))
    }

    pub fn set_terminals(&self, t: BTreeMap<String, (String, String)>) {
        *lock(&self.terminals) = t;
    }

    pub fn team_of(&self, terminal: &str) -> Option<(String, String)> {
        lock(&self.terminals).get(terminal).cloned()
    }
}

// --- decisions and outcomes --------------------------------------------------------------------------------------------

/// Tool calls in the turn before an alarm may nudge: harm concentrated at the first steps (Vasudev et al. 2026).
const MIN_STEPS: usize = 5;
/// At most one eligible decision per session in this long, whatever its arm.
const GAP_S: i64 = 600;
/// The false-alarm rule's window: a hint not delivered within it is dropped.
const WINDOW_S: i64 = 600;

/// How an eligible alarm turned out, from the alarm (intention to treat).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Progress,
    Escalated,
    Failed,
    Unscored,
}

pub type Rows = Vec<Map<String, Value>>;

/// The alarm as the Runner saw it.
pub struct Seen<'a> {
    pub agent: &'a Path,
    pub source: &'a str,
    pub session: &'a str,
    pub detector: &'a str,
    pub at: Timestamp,
    /// When the alarm's pattern began: the stretch's start, as `moments::stretches_in` takes it.
    pub since: Timestamp,
    /// It opened a loop stretch (or is a blocked alarm, which opens none).
    pub opens: bool,
    pub polling: bool,
    /// Tool calls in the turn so far, the alarm's own included.
    pub calls: usize,
}

struct Case {
    id: String,
    agent: PathBuf,
    source: String,
    session: String,
    detector: String,
    at: Timestamp,
    since: Timestamp,
    arm: Arm,
    sent: bool,
    deny: bool,
    delivered: bool,
    /// Its hint was dropped, not delivered within [`WINDOW_S`].
    dropped: bool,
}

/// The nudge decisions of the live Runner, and their open cases until each settles.
pub struct Tracker {
    gate: crate::gate::Gate,
    pub outbox: Arc<Outbox>,
    cases: Vec<Case>,
    /// session -> the last eligible decision
    last: BTreeMap<String, Timestamp>,
}

fn sid(agent: &str, at: Timestamp, detector: &str) -> String {
    let d = Sha256::digest(format!("{agent}\u{1f}{}\u{1f}{detector}", at.as_millisecond()));
    crate::util::hex(&d[..6])
}

/// The decision log, `shadow-nudge.jsonl` in the state folder `dir`: ids, names, arms, numbers and times, no text.
pub fn log_path(dir: &Path) -> PathBuf {
    dir.join("shadow-nudge.jsonl")
}

impl Tracker {
    pub fn new(gate: crate::gate::Gate, outbox: Arc<Outbox>) -> Tracker {
        Tracker { gate, outbox, cases: vec![], last: BTreeMap::new() }
    }

    /// The Assieme team and role of the agent whose gate hook ran with `session`; none for an agent found outside
    /// Assieme.
    pub fn team_of(&self, session: &str) -> Option<(String, String)> {
        self.outbox.team_of(&self.gate.terminal_of(session)?)
    }

    /// Why an alarm may not nudge, checked before any arm is drawn; None when it may.
    fn ineligible(&self, s: &Seen, stage: Stage) -> Option<&'static str> {
        let since_last = self.last.get(s.session).map(|t| (s.at - *t).as_secs());
        if !s.opens {
            Some("in_stretch")
        } else if s.polling {
            Some("polling")
        } else if s.calls < MIN_STEPS {
            Some("early")
        } else if since_last.is_some_and(|d| (0..GAP_S).contains(&d)) {
            Some("recent")
        } else if stage == Stage::Off {
            Some("off")
        } else {
            let Some(terminal) = self.gate.terminal_of(s.session) else { return Some("no_gate") };
            let Some((team, role)) = self.outbox.team_of(&terminal) else { return Some("not_ours") };
            crate::fixes::nudged(&team, &role, s.detector).then_some("nudged_before")
        }
    }

    /// One alarm of a nudging detector: eligibility first, then the arm, then what the stage allows. `rows` gives the
    /// transcript for the evidence, read only when needed.
    pub fn alarm(
        &mut self,
        s: &Seen,
        stages: &Value,
        salt: &[u8],
        rows: &mut dyn FnMut() -> Rows,
        now: Timestamp,
        dir: &Path,
    ) {
        let kind = kind_of(s.source);
        let stage = stage_of(stages, "nudges", Some(kind));
        let agent = s.agent.to_string_lossy();
        let id = sid(&agent, s.at, s.detector);
        let mut row = serde_json::json!({"at": s.at.to_string(), "logged": now.to_string(), "agent": agent, "kind": kind,
            "id": id, "detector": s.detector, "stage": stage});
        if let Some(why) = self.ineligible(s, stage) {
            row["eligible"] = false.into();
            row["why"] = why.into();
            super::shadow::append(&log_path(dir), &row);
            return;
        }
        self.last.insert(s.session.to_string(), s.at);
        let arm = match stage {
            Stage::Live if live_hold(salt, &agent, s.at, s.detector) => Arm::Hold,
            Stage::Live => Arm::Template,
            _ => arm(salt, &agent, s.at, s.detector),
        };
        let e = evidence(&rows(), if s.source == "codex" { "codex" } else { "claude-code" }, s.detector, s.at);
        let (text, checked) = match arm {
            Arm::Template => message(s.detector, &e),
            Arm::Notice => (NOTICE.to_string(), check(&hint(s.detector, &e), &e)),
            Arm::Hold => (String::new(), check(&hint(s.detector, &e), &e)),
        };
        let sent = matches!(stage, Stage::Arms | Stage::Live);
        let deny = sent && e.shell && s.detector != "cusum_failures" && arm != Arm::Hold;
        let (agent_path, session) = (s.agent.to_path_buf(), s.session.to_string());
        if sent {
            let act = match arm {
                Arm::Hold => Act::Hold {
                    agent: agent_path.clone(),
                    session: session.clone(),
                    id: id.clone(),
                    detector: s.detector.into(),
                },
                _ => Act::Hint {
                    agent: agent_path.clone(),
                    session: session.clone(),
                    id: id.clone(),
                    text,
                    detector: s.detector.into(),
                    arm,
                },
            };
            self.outbox.put(act);
            if deny {
                self.outbox.put(Act::Deny {
                    agent: agent_path.clone(),
                    session: session.clone(),
                    id: deny_id(&id),
                    commands: vec![e.key.clone()],
                    reason: deny_reason(s.detector, &e),
                    shadow: stage != Stage::Live, // the arms measure the hint alone: the deny waits in shadow
                });
            }
        }
        row["eligible"] = true.into();
        row["arm"] = serde_json::json!(arm);
        row["sent"] = sent.into();
        row["check"] = checked.into();
        super::shadow::append(&log_path(dir), &row);
        self.cases.push(Case {
            id,
            agent: agent_path,
            source: s.source.into(),
            session,
            detector: s.detector.into(),
            at: s.at,
            since: s.since,
            arm,
            sent,
            deny,
            delivered: false,
            dropped: false,
        });
    }

    /// A new event of `agent`: an edit or a passing test lifts its open deny, the progress the outcome looks for.
    pub fn event(&mut self, agent: &Path, e: &super::events::Event) {
        let progress = !e.edits.is_empty() || e.test.as_ref().is_some_and(|t| t.passed);
        for c in self.cases.iter_mut().filter(|c| c.deny && c.agent == agent && e.at > c.at) {
            if progress {
                c.deny = false;
                self.outbox.put(Act::Lift { session: c.session.clone(), id: deny_id(&c.id) });
            }
        }
    }

    /// Each tick: deliveries, refusals and denials go to the log; a hint not delivered in [`WINDOW_S`] is dropped;
    /// each case whose stretch has settled is scored, and a delivered nudge that failed is sent back as
    /// [`Act::Failed`]. `read` gives an agent's transcript rows; `watching` the agents still watched.
    pub fn tick(
        &mut self,
        now: Timestamp,
        dir: &Path,
        read: &mut dyn FnMut(&Path, &str) -> Rows,
        watching: &dyn Fn(&Path) -> bool,
    ) {
        let log = log_path(dir);
        for (id, at) in self.gate.delivered() {
            if let Some(c) = self.cases.iter_mut().find(|c| c.id == id) {
                c.delivered = true;
            }
            super::shadow::append(&log, &serde_json::json!({"id": id, "delivered_at": at.to_string()}));
        }
        for (id, event, at) in self.gate.denials() {
            super::shadow::append(&log, &serde_json::json!({"id": id, "gate": event, "gate_at": at.to_string()}));
        }
        for (id, why) in self.outbox.refused() {
            self.cases.retain(|c| c.id != id);
            super::shadow::append(&log, &serde_json::json!({"id": id, "refused": why}));
        }
        let mut scored = false;
        let mut keep = vec![];
        for mut c in std::mem::take(&mut self.cases) {
            if c.sent && c.arm != Arm::Hold && !c.delivered && !c.dropped && (now - c.at).as_secs() >= WINDOW_S {
                c.dropped = true;
                self.gate.remove(&c.session, &c.id);
                super::shadow::append(&log, &serde_json::json!({"id": c.id, "undelivered": true}));
            }
            let outcome = if watching(&c.agent) {
                let rows = read(&c.agent, &c.source);
                score(&rows, &c.source, c.at, c.since, now)
            } else {
                Some(Outcome::Unscored) // the agent is gone: its stretch can no longer be read
            };
            let Some(outcome) = outcome else {
                keep.push(c);
                continue;
            };
            scored = true;
            super::shadow::append(
                &log,
                &serde_json::json!({"id": c.id, "outcome": outcome, "secs": (now - c.at).as_secs()}),
            );
            if !c.delivered {
                self.gate.remove(&c.session, &c.id); // a hint not yet asked for must not be handed out after scoring
            }
            if c.deny {
                self.outbox.put(Act::Lift { session: c.session.clone(), id: deny_id(&c.id) });
            }
            if outcome == Outcome::Failed && c.delivered && c.arm != Arm::Hold {
                self.outbox.put(Act::Failed { agent: c.agent, session: c.session, id: c.id, detector: c.detector });
            }
        }
        self.cases = keep;
        if scored {
            harm_stop(dir, now);
        }
    }
}

/// The gate id of decision `id`'s deny: its own entry, so lifting the deny never takes the hint with it.
fn deny_id(id: &str) -> String {
    format!("{id}:deny")
}

/// How the stretch an alarm at `at` opened turned out, by the false-alarm rule (`moments::settle`), or None while it
/// is still open. Progress when settle says false alarm; escalated when there was none, and the agent ended its turn
/// or asked the person within the window and before any interruption; failed when settle says stuck; else unscored.
pub(crate) fn score(
    rows: &[Map<String, Value>],
    source: &str,
    at: Timestamp,
    since: Timestamp,
    now: Timestamp,
) -> Option<Outcome> {
    use super::events::Kind;
    use super::window::What;
    use crate::adapters::seconds;
    let source = if source == "codex" { "codex" } else { "claude-code" };
    let events = if source == "codex" { events::codex(rows) } else { events::claude(rows) }.events;
    let steps = super::window::steps(rows);
    let Some(fired) = events.iter().rposition(|e| e.at <= at) else {
        // the alarm is older than the rows read: once its window has passed it can no longer be scored
        return ((now - at).as_secs() >= WINDOW_S).then_some(Outcome::Unscored);
    };
    let flagged = seconds(at);
    let end = events[fired + 1..].iter().find(|e| matches!(e.kind, Kind::Prompt { .. } | Kind::Stop));
    let to = end.map_or(f64::INFINITY, |e| seconds(e.at));
    let last = seconds(now).max(events.last().map_or(0.0, |e| seconds(e.at)));
    let window = WINDOW_S as f64;
    let pieces = super::moments::settle(&events, &steps, seconds(since), (fired, flagged, false), to, last);
    let has = |s: super::moments::Settled| pieces.iter().any(|p| p.2 == s);
    if has(super::moments::Settled::FalseAlarm) {
        return Some(Outcome::Progress);
    }
    if to.is_infinite() && last < flagged + window {
        return None; // still open, and its window has not passed
    }
    let interrupted = steps
        .iter()
        .filter(|s| s.what == What::Aborted { at_tool: false })
        .filter_map(|s| s.at.map(seconds))
        .find(|a| (seconds(since)..=to).contains(a));
    let before = |t: f64| t - flagged <= window && interrupted.is_none_or(|a| a > t);
    let own_end = end.is_some_and(|e| e.kind == Kind::Stop) && before(to);
    let asked = steps
        .iter()
        .filter(|s| matches!(s.what, What::Call { asks: true, .. }))
        .filter_map(|s| s.at.map(seconds))
        .any(|t| t > flagged && t <= to && before(t));
    Some(if own_end || asked {
        Outcome::Escalated
    } else if has(super::moments::Settled::Stuck) {
        Outcome::Failed
    } else {
        Outcome::Unscored
    })
}

// --- the report ----------------------------------------------------------------------------------------------------

/// One-sided 90%: the normal quantile for the Newcombe bound in the pass target.
const Z90: f64 = 1.281_551_565_545;
/// Two-sided 95%, for the Wilson intervals the report prints.
const Z95: f64 = 1.959_963_984_540;
/// The pass target: s_template - s_none at least this, with the Newcombe bound above 0.
pub const TARGET: f64 = 0.10;
/// Scored outcomes per arm before the arms end; the harm stop needs this many first.
const HARM_MIN: usize = 10;

/// The log's eligible decisions joined with what followed, by id.
fn joined(dir: &Path) -> Vec<Map<String, Value>> {
    let mut by: BTreeMap<String, Map<String, Value>> = BTreeMap::new();
    let mut order = vec![];
    for row in crate::adapters::rows(&log_path(dir)) {
        let Some(id) = row.get("id").and_then(Value::as_str).map(String::from) else { continue };
        if row.contains_key("detector") {
            order.push(id.clone());
            by.insert(id, row);
        } else if let Some(d) = by.get_mut(&id) {
            d.extend(row.into_iter().filter(|(k, _)| k != "id"));
        }
    }
    order.into_iter().filter_map(|id| by.remove(&id)).collect()
}

fn resolved(r: &Map<String, Value>) -> Option<bool> {
    match r.get("outcome").and_then(Value::as_str)? {
        "progress" | "escalated" => Some(true),
        "failed" => Some(false),
        _ => None,
    }
}

/// (resolved, scored) of one kind and arm, over eligible loop decisions the brain did not refuse, in the given stages.
fn counts(rows: &[Map<String, Value>], kind: &str, arm: &str, stages: &[&str]) -> (usize, usize) {
    let mine = rows.iter().filter(|r| {
        r.get("kind").and_then(Value::as_str) == Some(kind)
            && r.get("arm").and_then(Value::as_str) == Some(arm)
            && r.get("eligible") == Some(&Value::Bool(true))
            && !r.contains_key("refused")
            && r.get("detector").and_then(Value::as_str).is_some_and(|d| LOOP_NUDGES.contains(&d))
            && r.get("stage").and_then(Value::as_str).is_some_and(|s| stages.contains(&s))
    });
    let scored: Vec<bool> = mine.filter_map(resolved).collect();
    (scored.iter().filter(|x| **x).count(), scored.len())
}

/// Whether the arms' difference meets the pass target, and its Newcombe lower bound.
pub fn pass_target(t: (usize, usize), h: (usize, usize)) -> (bool, f64) {
    let (k1, n1, k2, n2) = (t.0 as f64, t.1 as f64, h.0 as f64, h.1 as f64);
    let lower = newcombe(k1, n1, k2, n2);
    let diff = k1 / n1.max(1.0) - k2 / n2.max(1.0);
    let enough = t.1 >= super::shadow::SHADOW_MIN_DECISIONS && h.1 >= super::shadow::SHADOW_MIN_DECISIONS;
    (enough && diff >= TARGET - 1e-9 && lower > 0.0, lower) // 1e-9: 0.5 - 0.4 is just under 0.1 in floating point
}

fn newcombe(k1: f64, n1: f64, k2: f64, n2: f64) -> f64 {
    super::certify::newcombe_lower(k1, n1, k2, n2, Z90)
}

/// The sample size per arm at which the observed rates would give a Newcombe bound above 0; None when the observed
/// difference is not positive or would need more than 100,000.
fn needed(t: (usize, usize), h: (usize, usize)) -> Option<usize> {
    let (p1, p2) = (t.0 as f64 / t.1.max(1) as f64, h.0 as f64 / h.1.max(1) as f64);
    (p1 > p2).then(|| (1..=100_000).find(|&n| newcombe(p1 * n as f64, n as f64, p2 * n as f64, n as f64) > 0.0))?
}

/// The harm stop, once each arm holds [`HARM_MIN`] scored loop outcomes in stage "arms": a templated arm resolving
/// less often than the no-nudge arm with one-sided Fisher p at most 0.05 turns the nudge off for that kind alone.
fn harm_stop(dir: &Path, now: Timestamp) -> Vec<&'static str> {
    let rows = joined(dir);
    let stages = load_stages(dir);
    let mut stopped = vec![];
    for kind in KINDS {
        if stage_of(&stages, "nudges", Some(kind)) == Stage::Live {
            // drift: the same test on the live stage's 10% hold moves the kind back to shadow mode
            let rule = format!("nudges.{kind}");
            let at = |r: &Map<String, Value>| r.get("at").and_then(Value::as_str)?.parse::<Timestamp>().ok();
            // only since the last move back: the alarms that caused it are settled
            let moved = crate::adapters::rows(&super::drift::log_path(dir))
                .iter()
                .filter(|r| r.get("rule").and_then(Value::as_str) == Some(&rule))
                .filter_map(at)
                .max();
            let new: Vec<_> = rows.iter().filter(|r| at(r) > moved).cloned().collect();
            let (t, h) = (counts(&new, kind, "template", &["live"]), counts(&new, kind, "none", &["live"]));
            if t.1 >= HARM_MIN && h.1 >= HARM_MIN {
                let p = super::certify::fisher_less(t.0, t.1, h.0, h.1);
                if p <= 0.05 {
                    let block = counts(&rows, kind, "template", &["live"]).1 + counts(&rows, kind, "none", &["live"]).1;
                    super::drift::back_to_shadow(dir, &rule, block, t.1, t.1 - t.0, p, now);
                    stopped.push(kind);
                }
            }
            continue;
        }
        if stage_of(&stages, "nudges", Some(kind)) != Stage::Arms {
            continue;
        }
        let (t, h) = (counts(&rows, kind, "template", &["arms"]), counts(&rows, kind, "none", &["arms"]));
        if t.1 < HARM_MIN || h.1 < HARM_MIN {
            continue;
        }
        let p = super::certify::fisher_less(t.0, t.1, h.0, h.1);
        if p <= 0.05 {
            let mut fresh = load_stages(dir); // a kind moved back above is saved already
            fresh["nudges"][kind] = serde_json::json!(Stage::Off);
            save_stages(dir, &fresh);
            super::shadow::append(
                &log_path(dir),
                &serde_json::json!({"at": now.to_string(), "kind": kind, "harm_stop": true, "p": p}),
            );
            stopped.push(kind);
        }
    }
    stopped
}

/// Template against held-back alarms of one stage, by the stuck model's p at the alarm: intention to treat, with
/// progress as outcome `Progress` only (an escalation means the person stepped in). `held_stuck`, the share of scored
/// held alarms that failed or escalated, stands in for p, which comes from a balanced fit and is not calibrated.
fn uplift(rows: &[&Map<String, Value>], p_of: &dyn Fn(&Map<String, Value>) -> Option<f64>) -> Value {
    // (template n, template progress, held n, held progress, held scored, held stuck) per band: all, p < 0.5, p >= 0.5
    let mut c = [[0usize; 6]; 3];
    for r in rows {
        let held = match r.get("arm").and_then(Value::as_str) {
            Some("template") => false,
            Some("none") => true,
            _ => continue,
        };
        let outcome = r.get("outcome").and_then(Value::as_str);
        let progress = outcome == Some("progress");
        let stuck = matches!(outcome, Some("failed" | "escalated"));
        let bands = [Some(0), p_of(r).map(|p| 1 + usize::from(p >= 0.5))];
        for b in bands.into_iter().flatten() {
            let i = if held { 2 } else { 0 };
            c[b][i] += 1;
            c[b][i + 1] += usize::from(progress);
            if held {
                c[b][4] += usize::from(progress || stuck);
                c[b][5] += usize::from(stuck);
            }
        }
    }
    let u = |[n1, k1, n2, k2, scored, stuck]: [usize; 6]| {
        let both = n1 > 0 && n2 > 0;
        let diff = both.then(|| k1 as f64 / n1 as f64 - k2 as f64 / n2 as f64);
        let lower = both.then(|| newcombe(k1 as f64, n1 as f64, k2 as f64, n2 as f64));
        serde_json::json!({"template": n1, "template_progress": k1, "held": n2, "held_progress": k2,
            // held_stuck: the stuck share of held alarms with a scored outcome; pending alarms are excluded
            "held_stuck": (scored > 0).then(|| stuck as f64 / scored as f64), "difference": diff, "lower_90": lower})
    };
    serde_json::json!({"all": u(c[0]), "p_below_0.5": u(c[1]), "p_at_least_0.5": u(c[2])})
}

/// `ladder-nudge report`: per kind and arm, counts, rates and intervals only.
pub fn report(dir: &Path, now: Timestamp) -> Value {
    let rows = joined(dir);
    let stages = load_stages(dir);
    let all = crate::adapters::rows(&log_path(dir));
    let mut out = serde_json::json!({"wording_approved": stages["wording"] == wording_hash(), "kinds": {}});
    // the stuck model's p per agent and alarm time, joined to a nudge row within a second as `stuck::realised` joins
    let mut stuck: BTreeMap<String, Vec<(f64, f64)>> = BTreeMap::new();
    for d in super::stuck::read(&super::stuck::log_beside(Some(&log_path(dir)))) {
        if let (3, "stuck_model", Some(p)) = (d.step, d.detector.as_str(), d.evidence["p"].as_f64()) {
            stuck.entry(d.agent).or_default().push((crate::adapters::seconds(d.at), p));
        }
    }
    let p_of = |r: &Map<String, Value>| {
        let at = crate::adapters::seconds(r.get("at")?.as_str()?.parse().ok()?);
        stuck.get(r.get("agent")?.as_str()?)?.iter().find(|(t, _)| (t - at).abs() <= 1.0).map(|(_, p)| *p)
    };
    for kind in KINDS {
        let mine: Vec<&Map<String, Value>> =
            rows.iter().filter(|r| r.get("kind").and_then(Value::as_str) == Some(kind)).collect();
        let mut arms = serde_json::json!({});
        for arm in ["template", "notice", "none"] {
            let of: Vec<&&Map<String, Value>> = mine
                .iter()
                .filter(|r| {
                    r.get("arm").and_then(Value::as_str) == Some(arm) && r.get("eligible") == Some(&Value::Bool(true))
                })
                .collect();
            let n_out = |o: &str| of.iter().filter(|r| r.get("outcome").and_then(Value::as_str) == Some(o)).count();
            let (k, n) = counts(&rows, kind, arm, &["shadow", "arms", "live"]);
            let (lo, hi) = super::certify::wilson(k as f64, n as f64, Z95);
            let sent: Vec<_> = of.iter().filter(|r| r.get("sent") == Some(&Value::Bool(true))).collect();
            arms[arm] = serde_json::json!({
                "eligible": of.len(), "scored": n, "resolved_rate": (n > 0).then(|| k as f64 / n as f64),
                "resolved_95": [lo, hi], "progress": n_out("progress"), "escalated": n_out("escalated"),
                "failed": n_out("failed"), "unscored": n_out("unscored"),
                "delivered": sent.iter().filter(|r| r.contains_key("delivered_at")).count(),
                "refused": of.iter().filter(|r| r.contains_key("refused")).count(),
                "undelivered": sent.iter().filter(|r| r.contains_key("undelivered")).count(),
            });
        }
        let stages_for = ["arms", "live"];
        let (t, h, n) = (
            counts(&rows, kind, "template", &stages_for),
            counts(&rows, kind, "none", &stages_for),
            counts(&rows, kind, "notice", &stages_for),
        );
        let (met, lower) = pass_target(t, h);
        let rate = |x: (usize, usize)| (x.1 > 0).then(|| x.0 as f64 / x.1 as f64);
        let would = all
            .iter()
            .filter(|r| r.get("gate").and_then(Value::as_str) == Some("would_deny"))
            .filter(|r| {
                let id = r.get("id").and_then(Value::as_str).map(|i| i.trim_end_matches(":deny"));
                mine.iter().any(|m| m.get("id").and_then(Value::as_str) == id)
            })
            .count();
        // the live rate since the arms began: eligible alarms per week, and the weeks until each arm holds 30 scored
        let live: Vec<_> =
            mine.iter().filter(|r| matches!(r.get("stage").and_then(Value::as_str), Some("arms" | "live"))).collect();
        let began = live.iter().filter_map(|r| r.get("at")?.as_str()?.parse::<Timestamp>().ok()).min();
        let eligible = live.iter().filter(|r| r.get("eligible") == Some(&Value::Bool(true))).count();
        let per_week = began
            .filter(|_| eligible > 0)
            .map(|b| eligible as f64 / ((now - b).as_secs_f64() / 604_800.0).max(1.0 / 7.0));
        let scored = t.1 + h.1 + n.1;
        let weeks: Value =
            per_week.map_or("no alarms yet".into(), |w| (90usize.saturating_sub(scored) as f64 / w).into());
        let harm = (t.1 >= HARM_MIN && h.1 >= HARM_MIN).then(|| super::certify::fisher_less(t.0, t.1, h.0, h.1));
        // Shadow rows are never sent, so they are left out; the arms and live stages are separate blocks
        let by_stage = |stage: &str| {
            let of: Vec<_> = mine
                .iter()
                .copied()
                .filter(|r| {
                    r.get("stage").and_then(Value::as_str) == Some(stage)
                        && r.get("eligible") == Some(&Value::Bool(true))
                        && !r.contains_key("refused")
                        && r.get("detector").and_then(Value::as_str).is_some_and(|d| LOOP_NUDGES.contains(&d))
                })
                .collect();
            uplift(&of, &p_of)
        };
        out["kinds"][kind] = serde_json::json!({
            "uplift": {"arms": by_stage("arms"), "live": by_stage("live")},
            "stage": stage_of(&stages, "nudges", Some(kind)),
            "arms": arms,
            "difference": rate(t).zip(rate(h)).map(|(a, b)| a - b),
            "newcombe_lower_90": lower,
            "needed_per_arm": needed(t, h),
            "template_at_least_notice": rate(t).zip(rate(n)).map(|(a, b)| a >= b),
            "harm_p": harm,
            "harm_stopped": all.iter().any(|r| r.get("harm_stop") == Some(&Value::Bool(true)) && r.get("kind").and_then(Value::as_str) == Some(kind)),
            "pass_target_met": met,
            "would_deny": would,
            "eligible_per_week": per_week,
            "weeks_to_30_per_arm": weeks,
        });
    }
    out
}

/// `ladder-nudge stage`: moves a kind's nudges (or both) to `to`, refusing a move whose target is not met.
pub fn set_stage(dir: &Path, to: Stage, kind: Option<&str>) -> Result<String, String> {
    let mut stages = load_stages(dir);
    let rows = joined(dir);
    let kinds: Vec<&str> = kind.map_or(KINDS.to_vec(), |k| vec![k]);
    if kinds.iter().any(|k| !KINDS.contains(k)) {
        return Err("The kind is claude or codex.".into());
    }
    match to {
        Stage::Arms => {
            if stages["wording"] != wording_hash() {
                return Err(
                    "The template wording is not approved: run ladder-nudge preview, then approve-wording.".into()
                );
            }
            let shadow: Vec<_> = rows
                .iter()
                .filter(|r| {
                    r.get("eligible") == Some(&Value::Bool(true))
                        && r.get("stage").and_then(Value::as_str) == Some("shadow")
                })
                .collect();
            // the latest decisions: a check that failed under wording or evidence since fixed does not block for good
            let shadow = &shadow[shadow.len().saturating_sub(super::shadow::SHADOW_MIN_DECISIONS)..];
            let checked = shadow.iter().filter(|r| r.get("check") == Some(&Value::Bool(true))).count();
            if shadow.len() < super::shadow::SHADOW_MIN_DECISIONS || checked < shadow.len() {
                return Err(format!(
                    "Shadow mode needs its latest {} eligible decisions with every check passed; it has {} ({} passed).",
                    super::shadow::SHADOW_MIN_DECISIONS,
                    shadow.len(),
                    checked
                ));
            }
        }
        Stage::Live => {
            for k in &kinds {
                let (t, h) = (counts(&rows, k, "template", &["arms"]), counts(&rows, k, "none", &["arms"]));
                let (met, lower) = pass_target(t, h);
                if !met {
                    return Err(format!(
                        "{k}: the pass target is not met (template {}/{}, no nudge {}/{}, lower bound {lower:.3}).",
                        t.0, t.1, h.0, h.1
                    ));
                }
            }
        }
        Stage::Shadow | Stage::Off => {}
    }
    for k in &kinds {
        stages["nudges"][*k] = serde_json::json!(to);
    }
    if !save_stages(dir, &stages) {
        return Err("The stage file could not be written.".into());
    }
    Ok(format!("Nudges for {} moved to {}.", kinds.join(" and "), serde_json::json!(to).as_str().unwrap_or("")))
}

/// `ladder-nudge approve-wording`: records the templates' hash as approved.
pub fn approve_wording(dir: &Path) -> Result<String, String> {
    let mut stages = load_stages(dir);
    stages["wording"] = wording_hash().into();
    if !save_stages(dir, &stages) {
        return Err("The stage file could not be written.".into());
    }
    Ok(format!("Template wording {} approved.", wording_hash()))
}

/// `ladder-nudge preview`: each template filled from the newest recorded alarm of its detector in `shadow.jsonl` whose
/// transcript still reads, else from a fixed example; and the deny reason.
pub fn preview(dir: &Path) -> String {
    let decisions = super::shadow::read(Some(&dir.join("shadow.jsonl")));
    let mut out = vec![];
    let example = Evidence {
        command: "cargo test -p shop".into(),
        shell: true,
        key: String::new(),
        other: Some("cargo build -p shop".into()),
        error: "error[E0308]: mismatched types".into(),
        count: 4,
        failed: 5,
        of: 8,
        blocker: None,
    };
    for d in LOOP_NUDGES.iter().copied().chain(Blocker::ALL.map(Blocker::detector)) {
        let recorded = decisions.iter().rev().filter(|x| x.detector == d).find_map(|x| {
            let path = Path::new(&x.agent);
            let source = if path.to_string_lossy().contains("/.codex/") { "codex" } else { "claude-code" };
            let rows = events::tail_rows(path, source, Some(crate::status::TAIL_BYTES));
            let e = evidence(&rows, source, d, x.at);
            (!e.command.is_empty()).then_some(e)
        });
        let from = if recorded.is_some() { "a recorded alarm" } else { "an example" };
        let mut e = recorded.unwrap_or_else(|| example.clone());
        e.blocker = e.blocker.or(blocker_of(d));
        let (text, ok) = message(d, &e);
        out.push(format!(
            "{d} (from {from}{}):\n  {text}",
            if ok { "" } else { "; failed the check, the notice is sent" }
        ));
    }
    for d in DENY_WORDINGS {
        out.push(format!("deny reason for {d} (from an example):\n  {}", deny_reason(d, &example)));
    }
    out.push(format!("notice:\n  {NOTICE}"));
    out.push(format!("wording hash: {}", wording_hash()));
    out.join("\n\n")
}

#[cfg(test)]
mod tests;
