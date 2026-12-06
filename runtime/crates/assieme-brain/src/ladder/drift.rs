//! Drift: each acting rule's realised wrong-action rate, on fixed, non-overlapping blocks of [`BLOCK`] outcomes in the
//! order they settle. When the newest complete block's lower bound clears [`EPSILON`], the rule moves back to shadow
//! mode, once per block. Testing every new outcome would move rules back more often than delta says (review,
//! 6 December 2026), so an incomplete block never tests. The log holds rule names, numbers and times.
use super::certify;
use super::nudge::{self, Stage};
use crate::prelude::*;
use serde_json::json;

/// Outcomes per block: the fewest at which a block with no wrong action certifies at epsilon and delta 0.1.
pub const BLOCK: usize = 22;
pub const EPSILON: f64 = 0.1;
pub const DELTA: f64 = 0.1;

/// `ladder-drift.jsonl` in the state folder `dir`.
pub fn log_path(dir: &Path) -> PathBuf {
    dir.join("ladder-drift.jsonl")
}

/// The newest complete block of `wrong` outcomes: (its index, wrong in it, its lower bound).
pub fn newest_block(wrong: &[bool]) -> Option<(usize, usize, f64)> {
    let blocks = wrong.len() / BLOCK;
    let block = blocks.checked_sub(1)?;
    let n = wrong[block * BLOCK..blocks * BLOCK].iter().filter(|w| **w).count();
    Some((block, n, certify::lower_bound(n, BLOCK, DELTA)))
}

/// Whether `rule` drifted: the newest complete block's lower bound of its wrong-action rate is above [`EPSILON`].
pub fn drift(rule: &str, wrong: &[bool]) -> bool {
    let _ = rule; // one test for every rule; the name is for the log
    newest_block(wrong).is_some_and(|(_, _, bound)| bound > EPSILON)
}

/// The rule's place in `ladder-stage.json`: a pause rule, or a kind's nudges ("nudges.claude").
fn slot(rule: &str) -> (&'static str, String) {
    match rule.split_once('.') {
        Some(("nudges", kind)) => ("nudges", kind.to_string()),
        _ => ("pause_rules", rule.to_string()),
    }
}

/// What Activity calls a rule.
fn name(rule: &str) -> &'static str {
    match rule {
        "high_tokens" => "High token use rule",
        "keeps_acting" => "Keeps acting when blocked rule",
        "nudges.codex" => "nudges for Codex",
        _ => "nudges for Claude Code",
    }
}

/// Moves `rule` back to shadow mode, logs the block and tells Activity. `block` keys the move: a block that already
/// moved the rule is never acted on again.
pub fn back_to_shadow(
    dir: &Path,
    rule: &str,
    block: usize,
    n: usize,
    wrong: usize,
    bound: f64,
    now: Timestamp,
) -> bool {
    let done = crate::adapters::rows(&log_path(dir))
        .iter()
        .any(|r| r.get("rule").and_then(Value::as_str) == Some(rule) && r.get("block") == Some(&json!(block)));
    if done {
        return false;
    }
    let mut stages = nudge::load_stages(dir);
    let (top, sub) = slot(rule);
    stages[top][&sub] = json!(Stage::Shadow);
    nudge::save_stages(dir, &stages);
    super::shadow::append(
        &log_path(dir),
        &json!({"at": now.to_string(), "rule": rule, "block": block, "n": n, "wrong": wrong,
                "bound": (bound * 1000.0).round() / 1000.0}),
    );
    let title = format!("Moved the {} back to shadow mode: {wrong} of {n} recent actions were wrong.", name(rule));
    crate::live::record(crate::live::Record {
        action: "ladder_drift",
        by: "auto",
        reason: "Its recent actions were wrong too often.",
        now: Some(now),
        log: (dir != crate::quiet::state_dir().as_path()).then(|| dir.join("actions.jsonl")).as_deref(),
        extra: Map::from_iter([("title".into(), json!(title)), ("rule".into(), json!(rule))]),
        ..Default::default()
    });
    true
}

/// Tests `rule`'s outcomes in settle order (true: wrong) and moves it back to shadow on drift. True when it did.
pub fn check(dir: &Path, rule: &str, wrong: &[bool], now: Timestamp) -> bool {
    let Some((block, n, bound)) = newest_block(wrong) else { return false };
    drift(rule, wrong) && back_to_shadow(dir, rule, block, BLOCK, n, bound, now)
}

/// The share of loop alarms with no certified stuck decision, per agent kind, from `shadow-stuck.jsonl`: 1.0 until a
/// stuck threshold certifies.
pub fn unsure(dir: &Path) -> Value {
    let rows = crate::adapters::rows(&super::stuck::log_beside(Some(&dir.join("shadow.jsonl"))));
    let mut out = Map::new();
    for kind in nudge::KINDS {
        let of: Vec<_> = rows
            .iter()
            .filter(|r| {
                let codex = r.get("agent").and_then(Value::as_str).is_some_and(|a| a.contains("/.codex/"));
                (kind == "codex") == codex
            })
            .collect();
        let sure = of.iter().filter(|r| r.get("evidence").is_some_and(|e| !e["lambda"].is_null())).count();
        out.insert(
            kind.into(),
            json!({"loop_alarms": of.len(), "unsure_rate": (!of.is_empty()).then(|| 1.0 - sure as f64 / of.len() as f64)}),
        );
    }
    Value::Object(out)
}

/// The pause rules' settled outcomes from `shadow-pause.jsonl`, in settle order: (rule, wrong). A pause is wrong when
/// the false-alarm rule says the agent was working (outcome "working").
pub fn pause_outcomes(dir: &Path) -> Vec<(String, bool)> {
    let rows = crate::adapters::rows(&dir.join("shadow-pause.jsonl"));
    let rule_of: BTreeMap<&str, &str> =
        rows.iter().filter_map(|r| Some((r.get("id")?.as_str()?, r.get("rule")?.as_str()?))).collect();
    rows.iter()
        .filter_map(|r| {
            let outcome = r.get("outcome")?.as_str()?;
            let rule = rule_of.get(r.get("id")?.as_str()?)?;
            (outcome != "unscored").then(|| (rule.to_string(), outcome == "working"))
        })
        .collect()
}

/// `ladder-drift report`: per acting rule its settled outcomes, the newest block and moves back to shadow; escalations
/// (notifications plus pauses) per agent-hour; the unsure rate per kind. `pauses` are the pause rules' settled
/// outcomes in order (rule, wrong); `hours` the agent-hours the logs cover.
pub fn report(dir: &Path, pauses: &[(String, bool)], hours: Option<f64>) -> Value {
    let drifts = crate::adapters::rows(&log_path(dir));
    let mut rules = Map::new();
    for rule in ["high_tokens", "keeps_acting"] {
        let wrong: Vec<bool> = pauses.iter().filter(|p| p.0 == rule).map(|p| p.1).collect();
        let newest = newest_block(&wrong);
        rules.insert(
            rule.into(),
            json!({"outcomes": wrong.len(), "wrong": wrong.iter().filter(|w| **w).count(),
                   "newest_block": newest.map(|(b, n, bound)| json!({"block": b, "wrong": n, "lower_bound": bound})),
                   "moved_back": drifts.iter().filter(|r| r.get("rule").and_then(Value::as_str) == Some(rule)).count()}),
        );
    }
    for kind in nudge::KINDS {
        let rule = format!("nudges.{kind}");
        let moved = drifts.iter().filter(|r| r.get("rule").and_then(Value::as_str) == Some(rule.as_str())).count();
        rules.insert(rule, json!({"moved_back": moved, "note": "the harm stop on the live stage's 10% hold"}));
    }
    let notified = crate::adapters::rows(&crate::attention::log_path(dir))
        .iter()
        .filter(|r| matches!(r.get("choice").and_then(Value::as_str), Some("notify" | "explore")))
        .count();
    let paused = crate::adapters::rows(&dir.join("shadow-pause.jsonl"))
        .iter()
        .filter(|r| r.get("acted") == Some(&json!(true)))
        .count();
    let per_hour = |n: usize| hours.filter(|h| *h > 0.0).map(|h| n as f64 / h);
    json!({"rules": rules, "agent_hours": hours,
           "escalations": {"notifications": notified, "pauses": paused, "per_agent_hour": per_hour(notified + paused),
                           "target_per_agent_hour": 0.5},
           "unsure": unsure(dir)})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outcomes(wrong: usize, n: usize) -> Vec<bool> {
        (0..n).map(|i| i < wrong).collect()
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("assieme-drift-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn drift_needs_22_outcomes() {
        assert!(!drift("high_tokens", &outcomes(21, 21)), "every one wrong, but no complete block");
        assert!(drift("high_tokens", &outcomes(22, 22)));
        assert!(!drift("high_tokens", &outcomes(3, 22)), "3 of 22: the bound stays under 0.1");
        assert!(drift("high_tokens", &outcomes(8, 22)));
    }

    #[test]
    fn drift_tests_fixed_blocks_not_every_outcome() {
        let mut wrong = outcomes(4, 22); // 4 of 22: bound about 0.08
        assert!(!drift("keeps_acting", &wrong));
        for _ in 0..21 {
            wrong.push(true); // single wrong outcomes after it: the newest complete block is still the first
            assert!(!drift("keeps_acting", &wrong));
        }
        wrong.push(true);
        assert!(drift("keeps_acting", &wrong), "the second block is full");
    }

    #[test]
    fn drift_moves_the_rule_back_to_shadow_and_logs_it() {
        let dir = scratch("back");
        let mut stages = nudge::load_stages(&dir);
        stages["pause_rules"]["high_tokens"] = json!("live");
        stages["nudges"]["claude"] = json!("live");
        nudge::save_stages(&dir, &stages);
        let now = Timestamp::from_second(1_795_600_800).unwrap();
        assert!(check(&dir, "high_tokens", &outcomes(9, 22), now));
        let stages = nudge::load_stages(&dir);
        assert_eq!(nudge::stage_of(&stages, "pause_rules", Some("high_tokens")), Stage::Shadow);
        assert_eq!(nudge::stage_of(&stages, "nudges", Some("claude")), Stage::Live, "other rules stay");
        let rows = crate::adapters::rows(&log_path(&dir));
        assert_eq!(
            (&rows[0]["rule"], &rows[0]["n"], &rows[0]["wrong"]),
            (&json!("high_tokens"), &json!(22), &json!(9))
        );
        assert!(!check(&dir, "high_tokens", &outcomes(9, 22), now), "once per block");
        let activity = crate::adapters::rows(&dir.join("actions.jsonl"));
        assert_eq!(
            activity[0]["title"],
            "Moved the High token use rule back to shadow mode: 9 of 22 recent actions were wrong."
        );
    }

    #[test]
    fn the_report_prints_escalations_per_agent_hour_and_the_unsure_rate() {
        let dir = scratch("report");
        let at = |choice: &str| json!({"at": "2026-12-06T12:00:00Z", "kind": "stuck", "choice": choice});
        for c in ["notify", "explore", "quiet", "hold"] {
            super::super::shadow::append(&crate::attention::log_path(&dir), &at(c));
        }
        super::super::shadow::append(&dir.join("shadow-pause.jsonl"), &json!({"rule": "high_tokens", "acted": true}));
        super::super::shadow::append(&dir.join("shadow-pause.jsonl"), &json!({"rule": "high_tokens", "acted": false}));
        let stuck = super::super::stuck::log_beside(Some(&dir.join("shadow.jsonl")));
        super::super::shadow::append(
            &stuck,
            &json!({"agent": "/u/.claude/projects/a.jsonl", "evidence": {"lambda": null}}),
        );
        super::super::shadow::append(
            &stuck,
            &json!({"agent": "/u/.claude/projects/b.jsonl", "evidence": {"lambda": 0.9}}),
        );
        let r = report(&dir, &[("high_tokens".into(), false)], Some(2.0));
        assert_eq!(r["escalations"]["per_agent_hour"], 1.5, "{r}"); // 2 notifications and 1 pause in 2 hours
        assert_eq!(r["unsure"]["claude"]["unsure_rate"], 0.5);
        assert_eq!(r["unsure"]["codex"]["unsure_rate"], Value::Null);
        assert_eq!(r["rules"]["high_tokens"]["outcomes"], 1);
    }
}
