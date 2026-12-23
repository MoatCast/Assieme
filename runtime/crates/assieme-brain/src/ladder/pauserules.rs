//! The pause rules (ladder row C, step 4): "High token use" pauses an agent whose tokens per step over its last 20
//! steps stay above B times its repository's normal; "Keeps acting when blocked" pauses one that makes K more tool calls
//! in a turn after a `blocked_*` alarm, or whose nudging pattern fires again after its one nudge for it failed. Both
//! always run in shadow mode. A rule pauses only when its setting is on, its stage is live (its shadow target met),
//! the agent is in an Assieme team, and the team has had fewer than 3 of its pauses today. The log holds paths, rule
//! names, numbers and times.
use super::events::{Event, Kind};
use super::nudge::{self, Act, Outbox, Stage};
use crate::fixes::Reason;
use crate::prelude::*;
use serde_json::json;

/// The steps High token use averages over.
pub const WINDOW: usize = 20;
/// B and K as measured on the recordings (Task 8, Step 5); `ladder-stage.json` may hold others, B within [2, 10].
const BOUND: f64 = 3.0;
const AFTER_BLOCKED: usize = 5;
/// Pauses per rule per team in a day.
const DAILY_CAP: usize = 3;
/// The shadow target: at least this many scored shadow pauses, and the wrong-pause rate's upper bound at most 0.1.
const TARGET_N: usize = 22;
const RULES: [&str; 2] = ["high_tokens", "keeps_acting"];

pub struct Rules {
    pub bound: f64,
    pub after_blocked: usize,
}

impl Rules {
    /// From `ladder-stage.json`'s `pause_rules`: B clamped to [2, 10], K at least 1.
    pub fn load(stages: &Value) -> Rules {
        let r = &stages["pause_rules"];
        Rules {
            bound: r["bound"].as_f64().unwrap_or(BOUND).clamp(2.0, 10.0),
            after_blocked: r["after_blocked"].as_u64().map_or(AFTER_BLOCKED, |k| (k as usize).max(1)),
        }
    }
}

/// The last [`WINDOW`] steps' mean above `bound` times the repository's normal. No normal, no decision.
pub fn high_tokens(steps: &[i64], normal: Option<f64>, bound: f64) -> bool {
    let Some(normal) = normal.filter(|n| *n > 0.0) else { return false };
    let Some(last) = steps.len().checked_sub(WINDOW).map(|i| &steps[i..]) else { return false };
    last.iter().sum::<i64>() as f64 / WINDOW as f64 > bound * normal
}

/// The `after`-th tool call after a blocked alarm in the same turn.
pub fn keeps_acting(calls_after_blocked: usize, after: usize) -> bool {
    calls_after_blocked >= after
}

/// One agent's state for the rules, kept by the Runner beside its counting.
#[derive(Default)]
pub struct Watch {
    steps: Vec<i64>,
    /// Calls since a blocked alarm in this turn; none without one.
    after_blocked: Option<usize>,
    /// What blocked it, for the pause card.
    blocker: Option<super::blockers::Blocker>,
    /// Rules that fired in this turn: each fires once per turn.
    fired: BTreeSet<&'static str>,
}

impl Watch {
    /// A new event: a prompt from the person starts over; a call after a blocked alarm counts.
    pub fn event(&mut self, e: &Event) {
        match e.kind {
            Kind::Prompt { .. } => (self.after_blocked, self.blocker, self.fired) = (None, None, BTreeSet::new()),
            Kind::Call => {
                if let Some(n) = self.after_blocked.as_mut() {
                    *n += 1;
                }
            }
            _ => {}
        }
    }

    pub fn steps(&mut self, closed: impl IntoIterator<Item = i64>) {
        self.steps.extend(closed);
        let over = self.steps.len().saturating_sub(WINDOW);
        self.steps.drain(..over);
    }

    /// A blocked alarm, with what blocked the call: the first in a turn counts.
    pub fn blocked(&mut self, blocker: Option<super::blockers::Blocker>) {
        if self.after_blocked.is_none() {
            (self.after_blocked, self.blocker) = (Some(0), blocker);
        }
    }

    /// The rules that fire now, each with its measured value and what the pause card shows: High token use's ratio
    /// to the normal and the tokens of its last [`WINDOW`] steps, Keeps acting's calls after the blocked alarm and what
    /// blocked it.
    pub fn check(&mut self, rules: &Rules, normal: Option<f64>) -> Vec<(&'static str, f64, Value)> {
        let mut out = vec![];
        if !self.fired.contains("high_tokens") && high_tokens(&self.steps, normal, rules.bound) {
            let tokens = self.steps.iter().sum::<i64>();
            out.push((
                "high_tokens",
                tokens as f64 / self.steps.len() as f64 / normal.unwrap_or(1.0),
                json!({"tokens": tokens}),
            ));
        }
        if let Some(n) =
            self.after_blocked.filter(|n| !self.fired.contains("keeps_acting") && keeps_acting(*n, rules.after_blocked))
        {
            out.push(("keeps_acting", n as f64, json!({"blocker": self.blocker.map(|b| b.name())})));
        }
        self.fired.extend(out.iter().map(|r| r.0));
        out
    }

    /// A nudging pattern fired again on an agent whose one nudge for it failed: Keeps acting, once per turn.
    pub fn repeat_after_cap(&mut self) -> bool {
        self.fired.insert("keeps_acting")
    }
}

/// `shadow-pause.jsonl` in the state folder `dir`.
pub fn log_path(dir: &Path) -> PathBuf {
    dir.join("shadow-pause.jsonl")
}

fn reason(rule: &str) -> Reason {
    if rule == "high_tokens" { Reason::HighTokens } else { Reason::KeepsActing }
}

struct Case {
    id: String,
    agent: PathBuf,
    source: String,
    at: Timestamp,
    since: Timestamp,
}

/// The rules' decisions and their open cases until each settles.
#[derive(Default)]
pub struct Pauses {
    cases: Vec<Case>,
    /// (team, rule, day) -> pauses acted
    today: BTreeMap<(String, &'static str, String), usize>,
}

/// One firing as the Runner saw it.
pub struct Fired<'a> {
    pub rule: &'static str,
    pub value: f64,
    /// What the pause card shows: `tokens`, or the blocked `command` and its `blocker`. Never logged.
    pub detail: Value,
    pub agent: &'a Path,
    pub source: &'a str,
    pub session: &'a str,
    pub at: Timestamp,
    pub since: Timestamp,
    /// The agent's Assieme team and role; none for an agent found outside Assieme.
    pub team: Option<(String, String)>,
}

impl Pauses {
    /// Logs a firing, and asks the brain to pause the agent when the rule may act.
    pub fn fire(
        &mut self,
        f: &Fired,
        stages: &Value,
        settings: &Value,
        outbox: Option<&Outbox>,
        now: Timestamp,
        dir: &Path,
    ) {
        let stage = nudge::stage_of(stages, "pause_rules", Some(f.rule));
        let rules = Rules::load(stages);
        let bound = if f.rule == "high_tokens" { rules.bound } else { rules.after_blocked as f64 };
        let day = now.strftime("%Y-%m-%d").to_string();
        let count = f.team.as_ref().map_or(0, |(t, _)| {
            // after a restart, today's acted pauses are read back from the log once, so the cap holds
            *self.today.entry((t.clone(), f.rule, day.clone())).or_insert_with(|| {
                crate::adapters::rows(&log_path(dir))
                    .iter()
                    .filter(|r| {
                        r.get("acted") == Some(&Value::Bool(true))
                            && r.get("rule").and_then(Value::as_str) == Some(f.rule)
                    })
                    .filter(|r| r.get("team").and_then(Value::as_str) == Some(t))
                    .filter(|r| r.get("logged").and_then(Value::as_str).is_some_and(|l| l.starts_with(&day)))
                    .count()
            })
        });
        let acted = settings["pause_rules"][f.rule] == true
            && stage == Stage::Live
            && f.team.is_some()
            && count < DAILY_CAP
            && outbox.is_some();
        let id = {
            use sha2::{Digest, Sha256};
            let d = Sha256::digest(format!("{}\u{1f}{}\u{1f}{}", f.agent.display(), f.at.as_millisecond(), f.rule));
            crate::util::hex(&d[..6])
        };
        let row = json!({"at": f.at.to_string(), "logged": now.to_string(), "agent": f.agent.to_string_lossy(),
            "id": id, "rule": f.rule, "value": (f.value * 100.0).round() / 100.0, "bound": bound, "stage": stage,
            "acted": acted, "ours": f.team.is_some(), "capped": count >= DAILY_CAP,
            "team": if acted { f.team.as_ref().map(|t| t.0.clone()) } else { None }});
        super::shadow::append(&log_path(dir), &row);
        if let (true, Some(outbox), Some((team, _))) = (acted, outbox, &f.team) {
            *self.today.entry((team.clone(), f.rule, day)).or_default() += 1;
            let mut measured = json!({"rule": f.rule, "value": row["value"], "bound": bound});
            if let (Some(m), Some(d)) = (measured.as_object_mut(), f.detail.as_object()) {
                m.extend(d.clone());
            }
            outbox.put(Act::Pause {
                agent: f.agent.to_path_buf(),
                session: f.session.into(),
                rule: reason(f.rule),
                measured,
            });
        }
        self.cases.push(Case { id, agent: f.agent.to_path_buf(), source: f.source.into(), at: f.at, since: f.since });
    }

    /// Scores each case whose stretch has settled: "working" (the false-alarm rule saw progress within 10 minutes: a
    /// wrong pause), "stuck", "escalated" (the agent stopped or asked by itself) or "unscored". Then tests each live
    /// rule for drift.
    pub fn tick(
        &mut self,
        now: Timestamp,
        dir: &Path,
        read: &mut dyn FnMut(&Path, &str) -> super::nudge::Rows,
        watching: &dyn Fn(&Path) -> bool,
    ) {
        let mut scored = false;
        let mut keep = vec![];
        for c in std::mem::take(&mut self.cases) {
            let outcome = if watching(&c.agent) {
                nudge::score(&read(&c.agent, &c.source), &c.source, c.at, c.since, now)
            } else {
                Some(nudge::Outcome::Unscored)
            };
            let Some(outcome) = outcome else {
                keep.push(c);
                continue;
            };
            let word = match outcome {
                nudge::Outcome::Progress => "working",
                nudge::Outcome::Failed => "stuck",
                nudge::Outcome::Escalated => "escalated",
                nudge::Outcome::Unscored => "unscored",
            };
            super::shadow::append(
                &log_path(dir),
                &json!({"id": c.id, "outcome": word, "secs": (now - c.at).as_secs()}),
            );
            scored = true;
        }
        self.cases = keep;
        if scored {
            let stages = nudge::load_stages(dir);
            let outcomes = super::drift::pause_outcomes(dir);
            for rule in RULES.into_iter().filter(|r| nudge::stage_of(&stages, "pause_rules", Some(r)) == Stage::Live) {
                let wrong: Vec<bool> = outcomes.iter().filter(|o| o.0 == rule).map(|o| o.1).collect();
                super::drift::check(dir, rule, &wrong, now);
            }
        }
    }
}

/// Per rule: shadow pauses, scored outcomes, wrong ones, the upper bound and whether the shadow target is met.
pub fn report(dir: &Path, settings: &Value) -> Value {
    let rows = crate::adapters::rows(&log_path(dir));
    let stages = nudge::load_stages(dir);
    let outcomes = super::drift::pause_outcomes(dir);
    let rules = Rules::load(&stages);
    let mut out = Map::new();
    for rule in RULES {
        let of: Vec<_> = rows.iter().filter(|r| r.get("rule").and_then(Value::as_str) == Some(rule)).collect();
        let wrong: Vec<bool> = outcomes.iter().filter(|o| o.0 == rule).map(|o| o.1).collect();
        let n_wrong = wrong.iter().filter(|w| **w).count();
        let upper = super::certify::upper_bound(n_wrong, wrong.len(), super::drift::DELTA);
        out.insert(
            rule.into(),
            json!({"stage": nudge::stage_of(&stages, "pause_rules", Some(rule)), "switched_on": settings["pause_rules"][rule] == true,
                   "shadow_pauses": of.len(), "acted": of.iter().filter(|r| r.get("acted") == Some(&json!(true))).count(),
                   "found_agents": of.iter().filter(|r| r.get("ours") == Some(&json!(false))).count(),
                   "scored": wrong.len(), "wrong": n_wrong, "wrong_upper_bound": upper,
                   "target_met": wrong.len() >= TARGET_N && upper <= super::drift::EPSILON}),
        );
    }
    json!({"bound": rules.bound, "after_blocked": rules.after_blocked, "rules": out})
}

/// `ladder.status`, for Settings › Fixes: each pause rule's shadow evidence as counts only, and the bounds the rules
/// use. `ready` once the rule has met its shadow target, `live` while it may act.
pub fn status(dir: &Path) -> Value {
    let r = report(dir, &json!({}));
    let rules: Map<String, Value> = RULES
        .iter()
        .map(|k| {
            let x = &r["rules"][k];
            (
                k.to_string(),
                json!({"scored": x["scored"], "wrong": x["wrong"], "ready": x["target_met"],
                       "live": x["stage"] == json!(Stage::Live)}),
            )
        })
        .collect();
    json!({"bound": r["bound"], "after_blocked": r["after_blocked"], "target": TARGET_N, "rules": rules})
}

/// The rule's switch in Settings › Fixes, turned on: it may act from now on, once it is ready.
pub fn turn_on(dir: &Path, rule: &str) -> Result<(), String> {
    let r = &status(dir)["rules"][rule];
    let (scored, wrong) = (r["scored"].as_u64().unwrap_or(0), r["wrong"].as_u64().unwrap_or(0));
    if r["ready"] != true && scored >= TARGET_N as u64 {
        return Err(format!(
            "This rule paused an agent that was fine in {wrong} of {scored} earlier runs. You can turn it on once its \
             results show that this happens at most 1 time in 10."
        ));
    }
    if r["ready"] != true {
        return Err(format!(
            "This rule is still learning: {scored} of {TARGET_N} earlier runs seen. You can turn it on once it is ready."
        ));
    }
    set_stage(dir, rule, Stage::Live).map(drop)
}

/// `ladder-pause stage`: live only once the rule's shadow target is met.
pub fn set_stage(dir: &Path, rule: &str, to: Stage) -> Result<String, String> {
    if !RULES.contains(&rule) {
        return Err("The rule is high_tokens or keeps_acting.".into());
    }
    if !matches!(to, Stage::Live | Stage::Shadow) {
        return Err("A pause rule moves between shadow and live only.".into());
    }
    if to == Stage::Live {
        let r = &report(dir, &json!({}))["rules"][rule];
        if r["target_met"] != true {
            return Err(format!(
                "{rule}: the shadow target is not met ({} scored, {} wrong, upper bound {:.3}; needs {TARGET_N} and at most 0.1).",
                r["scored"],
                r["wrong"],
                r["wrong_upper_bound"].as_f64().unwrap_or(1.0)
            ));
        }
    }
    let mut stages = nudge::load_stages(dir);
    stages["pause_rules"][rule] = json!(to);
    if !nudge::save_stages(dir, &stages) {
        return Err("The stage file could not be written.".into());
    }
    Ok(format!("{rule} moved to {}.", if to == Stage::Live { "live" } else { "shadow" }))
}

/// `ladder-pause measure`: replays transcripts and gives, for each B and K, would-pause counts per agent-hour and the
/// wrong share by the false-alarm rule, for the owner's logs and the public ones apart. Writes nothing.
pub fn measure(logs: &[(PathBuf, &str, bool)]) -> Value {
    use super::counting::{Counting, Thresholds};
    const BS: [f64; 7] = [2.0, 3.0, 4.0, 5.0, 6.0, 8.0, 10.0];
    const KS: [usize; 4] = [3, 5, 8, 11];
    let mut out = Map::new();
    for public in [false, true] {
        let mut streams = vec![];
        let mut sources = BTreeMap::new();
        for (dir, source, _) in logs.iter().filter(|l| l.2 == public) {
            for path in crate::adapters::glob_deep(dir) {
                let rows = super::events::tail_rows(&path, source, None);
                if super::subagent_log(&path, &rows) {
                    continue;
                }
                let stream =
                    if *source == "codex" { super::events::codex(&rows) } else { super::events::claude(&rows) };
                if stream.cwd.as_deref().is_some_and(super::staged) {
                    continue; // the staged runs are built to get stuck
                }
                let key = path.to_string_lossy().into_owned();
                sources.insert(key.clone(), *source);
                streams.push((key, stream));
            }
        }
        if streams.is_empty() {
            continue;
        }
        let means = super::score::repo_means(&streams);
        let hours: f64 = streams.iter().map(|s| super::score::agent_hours(&s.1.events)).sum();
        // (B or K index) -> firings (agent, at, since)
        let mut fires_b: Vec<Vec<(String, Timestamp, Timestamp)>> = vec![vec![]; BS.len()];
        let mut fires_k: Vec<Vec<(String, Timestamp, Timestamp)>> = vec![vec![]; KS.len()];
        for (agent, stream) in &streams {
            let normal = means.get(agent.as_str()).copied();
            let mut counting = Counting::new(Thresholds::default());
            counting.set_repo_mean(normal);
            let (mut watches_b, mut watches_k): (Vec<Watch>, Vec<Watch>) =
                (BS.iter().map(|_| Watch::default()).collect(), KS.iter().map(|_| Watch::default()).collect());
            let mut turn_start = stream.events.first().map(|e| e.at);
            for e in &stream.events {
                if matches!(e.kind, Kind::Prompt { .. }) {
                    turn_start = Some(e.at);
                }
                let alarms = counting.push(e);
                let steps = counting.take_steps();
                let blocked = alarms.iter().any(|a| super::ticket::blocker_of(a.detector).is_some());
                for (i, b) in BS.iter().enumerate() {
                    let w = &mut watches_b[i];
                    w.event(e);
                    w.steps(steps.iter().copied());
                    let rules = Rules { bound: *b, after_blocked: usize::MAX };
                    if w.check(&rules, normal).iter().any(|r| r.0 == "high_tokens") {
                        fires_b[i].push((agent.clone(), e.at, turn_start.unwrap_or(e.at)));
                    }
                }
                for (i, k) in KS.iter().enumerate() {
                    let w = &mut watches_k[i];
                    w.event(e);
                    if blocked {
                        w.blocked(None);
                    }
                    let rules = Rules { bound: f64::INFINITY, after_blocked: *k };
                    if w.check(&rules, None).iter().any(|r| r.0 == "keeps_acting") {
                        fires_k[i].push((agent.clone(), e.at, turn_start.unwrap_or(e.at)));
                    }
                }
            }
        }
        let far = Timestamp::MAX;
        let mut rows_of: BTreeMap<String, Vec<Map<String, Value>>> = BTreeMap::new();
        let mut judge = |fires: &[(String, Timestamp, Timestamp)]| {
            let (mut scored, mut wrong) = (0, 0);
            for (agent, at, since) in fires {
                let source = sources[agent];
                let rows = rows_of
                    .entry(agent.clone())
                    .or_insert_with(|| super::events::tail_rows(Path::new(agent), source, None));
                match nudge::score(rows, source, *at, *since, far) {
                    Some(nudge::Outcome::Progress) => (scored, wrong) = (scored + 1, wrong + 1),
                    Some(nudge::Outcome::Failed | nudge::Outcome::Escalated) => scored += 1,
                    _ => {}
                }
            }
            json!({"would_pause": fires.len(), "per_agent_hour": (hours > 0.0).then(|| fires.len() as f64 / hours),
                   "scored": scored, "wrong": wrong, "wrong_share": (scored > 0).then(|| wrong as f64 / scored as f64)})
        };
        let b: Map<String, Value> = BS.iter().zip(&fires_b).map(|(b, f)| (format!("B={b}"), judge(f))).collect();
        let k: Map<String, Value> = KS.iter().zip(&fires_k).map(|(k, f)| (format!("K={k}"), judge(f))).collect();
        out.insert(
            if public { "public" } else { "owner" }.into(),
            json!({"sessions": streams.len(), "agent_hours": hours, "high_tokens": b, "keeps_acting": k}),
        );
    }
    Value::Object(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: i64) -> Timestamp {
        Timestamp::from_second(1_795_600_800 + s).unwrap()
    }
    fn call(s: i64) -> Event {
        Event { tool: "Bash".into(), ..Event::new(t(s), Kind::Call) }
    }
    fn prompt(s: i64) -> Event {
        Event::new(t(s), Kind::Prompt { person: true })
    }

    #[test]
    fn no_normal_no_high_token_decision() {
        let steps = vec![10_000; WINDOW];
        assert!(!high_tokens(&steps, None, 3.0));
        assert!(!high_tokens(&steps, Some(0.0), 3.0));
        assert!(high_tokens(&steps, Some(100.0), 3.0));
        assert!(!high_tokens(&steps[1..], Some(100.0), 3.0), "fewer than 20 steps");
        assert!(!high_tokens(&steps, Some(10_000.0 / 3.0), 3.0), "at the bound, not above it");
    }

    #[test]
    fn the_bound_is_clamped_to_two_and_ten() {
        let at = |b: f64| Rules::load(&json!({"pause_rules": {"bound": b}})).bound;
        assert_eq!((at(1.0), at(3.5), at(40.0)), (2.0, 3.5, 10.0));
        assert_eq!(Rules::load(&json!({})).bound, BOUND);
        assert_eq!(Rules::load(&json!({})).after_blocked, AFTER_BLOCKED);
    }

    #[test]
    fn the_fifth_call_after_a_blocked_alarm_fires_keeps_acting_and_a_prompt_resets_it() {
        let rules = Rules { bound: 3.0, after_blocked: 5 };
        let mut w = Watch::default();
        w.blocked(None);
        let fired: Vec<bool> = (0..6)
            .map(|i| {
                w.event(&call(i));
                !w.check(&rules, None).is_empty()
            })
            .collect();
        assert_eq!(fired, [false, false, false, false, true, false], "the fifth, once");
        w.event(&prompt(10));
        (0..8).for_each(|i| w.event(&call(20 + i)));
        assert!(w.check(&rules, None).is_empty(), "a prompt from the person ends it");
    }

    #[test]
    fn each_rule_carries_what_the_card_shows() {
        let rules = Rules { bound: 3.0, after_blocked: 2 };
        let mut w = Watch::default();
        w.blocked(Some(super::super::blockers::Blocker::Network));
        w.event(&call(0));
        w.event(&call(1));
        assert_eq!(w.check(&rules, None), [("keeps_acting", 2.0, json!({"blocker": "network"}))]);
        let mut w = Watch::default();
        w.steps(vec![1_000; WINDOW]);
        let fired = w.check(&rules, Some(250.0));
        assert_eq!(fired, [("high_tokens", 4.0, json!({"tokens": 20_000}))]);
    }

    #[test]
    fn a_repeat_alarm_after_the_cap_fires_keeps_acting() {
        let mut w = Watch::default();
        assert!(w.repeat_after_cap());
        assert!(!w.repeat_after_cap(), "once per turn");
        w.event(&prompt(0));
        assert!(w.repeat_after_cap());
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("assieme-pauserules-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn fired(team: Option<&str>) -> Fired<'static> {
        Fired {
            rule: "high_tokens",
            value: 4.2,
            detail: json!({"tokens": 84_000}),
            agent: Path::new("/a/agent.jsonl"),
            source: "claude-code",
            session: "s1",
            at: t(0),
            since: t(-60),
            team: team.map(|t| (t.to_string(), "dev".to_string())),
        }
    }

    fn stages(stage: &str) -> Value {
        json!({"pause_rules": {"high_tokens": stage, "keeps_acting": stage}})
    }

    fn on() -> Value {
        json!({"pause_rules": {"high_tokens": true, "keeps_acting": true}})
    }

    #[test]
    fn a_rule_switched_off_or_in_shadow_never_pauses() {
        let dir = scratch("off");
        let outbox = Outbox::default();
        let mut p = Pauses::default();
        p.fire(&fired(Some("shop")), &stages("live"), &json!({}), Some(&outbox), t(0), &dir);
        p.fire(&fired(Some("shop")), &stages("shadow"), &on(), Some(&outbox), t(1), &dir);
        assert!(outbox.take().is_empty());
        p.fire(&fired(Some("shop")), &stages("live"), &on(), Some(&outbox), t(2), &dir);
        assert!(matches!(&outbox.take()[..], [Act::Pause { rule: Reason::HighTokens, .. }]));
        let rows = crate::adapters::rows(&log_path(&dir));
        let acted: Vec<_> = rows.iter().map(|r| r["acted"].clone()).collect();
        assert_eq!(acted, [json!(false), json!(false), json!(true)], "every firing is logged");
    }

    #[test]
    fn the_fourth_pause_of_a_day_on_one_team_is_logged_not_acted() {
        let dir = scratch("cap");
        let outbox = Outbox::default();
        let mut p = Pauses::default();
        for i in 0..4 {
            p.fire(&fired(Some("shop")), &stages("live"), &on(), Some(&outbox), t(i), &dir);
        }
        assert_eq!(outbox.take().len(), 3);
        p.fire(&fired(Some("cafe")), &stages("live"), &on(), Some(&outbox), t(5), &dir);
        assert_eq!(outbox.take().len(), 1, "another team has its own count");
        let rows = crate::adapters::rows(&log_path(&dir));
        assert_eq!((&rows[3]["acted"], &rows[3]["capped"]), (&json!(false), &json!(true)));
        p.fire(&fired(Some("shop")), &stages("live"), &on(), Some(&outbox), t(86_400), &dir);
        assert_eq!(outbox.take().len(), 1, "a new day");
    }

    #[test]
    fn the_daily_cap_survives_a_brain_restart() {
        let dir = scratch("cap-restart");
        let outbox = Outbox::default();
        let mut p = Pauses::default();
        for i in 0..3 {
            p.fire(&fired(Some("shop")), &stages("live"), &on(), Some(&outbox), t(i), &dir);
        }
        assert_eq!(outbox.take().len(), 3);
        let mut restarted = Pauses::default();
        restarted.fire(&fired(Some("shop")), &stages("live"), &on(), Some(&outbox), t(10), &dir);
        assert!(outbox.take().is_empty(), "today's three pauses are read back from the log");
        restarted.fire(&fired(Some("cafe")), &stages("live"), &on(), Some(&outbox), t(11), &dir);
        assert_eq!(outbox.take().len(), 1, "another team has its own count");
    }

    #[test]
    fn a_found_team_is_never_paused_by_a_rule() {
        let dir = scratch("found");
        let outbox = Outbox::default();
        let mut p = Pauses::default();
        p.fire(&fired(None), &stages("live"), &on(), Some(&outbox), t(0), &dir);
        assert!(outbox.take().is_empty());
        assert_eq!(crate::adapters::rows(&log_path(&dir))[0]["ours"], false);
    }

    #[test]
    fn live_is_refused_below_the_shadow_target() {
        let dir = scratch("stage");
        assert!(set_stage(&dir, "high_tokens", Stage::Live).unwrap_err().contains("not met"));
        for i in 0..22 {
            let id = format!("p{i}");
            super::super::shadow::append(&log_path(&dir), &json!({"id": id, "rule": "high_tokens"}));
            super::super::shadow::append(&log_path(&dir), &json!({"id": id, "outcome": "stuck"}));
        }
        assert!(set_stage(&dir, "high_tokens", Stage::Live).is_ok());
        assert!(set_stage(&dir, "keeps_acting", Stage::Live).is_err());
    }

    /// The switch in Settings › Fixes: a rule that is ready acts once it is turned on; one still learning says so.
    #[test]
    fn the_switch_turns_on_a_ready_rule_only() {
        let dir = scratch("switch");
        let e = turn_on(&dir, "high_tokens").unwrap_err();
        assert!(e.contains("still learning") && !e.contains("shadow"), "{e}");
        for i in 0..22 {
            let id = format!("p{i}");
            super::super::shadow::append(&log_path(&dir), &json!({"id": id, "rule": "high_tokens"}));
            super::super::shadow::append(&log_path(&dir), &json!({"id": id, "outcome": "stuck"}));
        }
        assert_eq!(status(&dir)["rules"]["high_tokens"]["live"], false);
        turn_on(&dir, "high_tokens").unwrap();
        assert_eq!(status(&dir)["rules"]["high_tokens"]["live"], true);
        let outbox = Outbox::default();
        Pauses::default().fire(&fired(Some("shop")), &nudge::load_stages(&dir), &on(), Some(&outbox), t(0), &dir);
        assert_eq!(outbox.take().len(), 1, "it pauses the agent");
    }

    /// Past the 22 runs it learns from, a rule waits for fewer wrong pauses, not for more runs to be seen.
    #[test]
    fn a_rule_that_paused_working_agents_says_so() {
        let dir = scratch("too-often");
        for i in 0..30 {
            let id = format!("p{i}");
            super::super::shadow::append(&log_path(&dir), &json!({"id": id, "rule": "high_tokens"}));
            let outcome = if i < 6 { "working" } else { "stuck" };
            super::super::shadow::append(&log_path(&dir), &json!({"id": id, "outcome": outcome}));
        }
        let r = &status(&dir)["rules"]["high_tokens"];
        assert_eq!((&r["scored"], &r["wrong"], &r["ready"]), (&json!(30), &json!(6), &json!(false)));
        let e = turn_on(&dir, "high_tokens").unwrap_err();
        assert!(e.contains("6 of 30 earlier runs") && !e.contains("still learning"), "{e}");
    }

    #[test]
    fn ladder_status_reports_counts_only() {
        let dir = scratch("status");
        let mut p = Pauses::default();
        p.fire(&fired(Some("shop")), &stages("shadow"), &json!({}), None, t(0), &dir);
        let s = status(&dir);
        assert_eq!(
            (s["bound"].as_f64(), s["after_blocked"].as_u64(), s["target"].as_u64()),
            (Some(BOUND), Some(AFTER_BLOCKED as u64), Some(TARGET_N as u64))
        );
        for rule in RULES {
            let r = &s["rules"][rule];
            let mut keys: Vec<_> = r.as_object().unwrap().keys().collect();
            keys.sort();
            assert_eq!(keys, ["live", "ready", "scored", "wrong"], "{s}");
            assert_eq!((&r["scored"], &r["ready"]), (&json!(0), &json!(false)));
        }
        assert!(!s.to_string().contains("agent.jsonl"), "no paths or names: {s}");
    }
}
