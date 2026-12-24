//! Drift: a kind of nudge whose recent ones did harm moves back to shadow mode (`nudge::harm_stop` decides). The log
//! holds rule names, numbers and times.
use super::nudge::{self, Stage};
use crate::prelude::*;
use serde_json::json;

/// `ladder-drift.jsonl` in the state folder `dir`.
pub fn log_path(dir: &Path) -> PathBuf {
    dir.join("ladder-drift.jsonl")
}

/// Moves a kind's nudges back to shadow mode, logs it and tells Activity.
pub fn back_to_shadow(dir: &Path, kind: &str, n: usize, wrong: usize, bound: f64, now: Timestamp) {
    let rule = format!("nudges.{kind}");
    let mut stages = nudge::load_stages(dir);
    stages["nudges"][kind] = json!(Stage::Shadow);
    nudge::save_stages(dir, &stages);
    super::shadow::append(
        &log_path(dir),
        &json!({"at": now.to_string(), "rule": rule, "n": n, "wrong": wrong,
                "bound": (bound * 1000.0).round() / 1000.0}),
    );
    let agents = if kind == "codex" { "Codex" } else { "Claude Code" };
    let title = format!("Moved the nudges for {agents} back to shadow mode: {wrong} of {n} recent actions were wrong.");
    crate::live::record(crate::live::Record {
        action: "ladder_drift",
        by: "auto",
        reason: "Its recent actions were wrong too often.",
        now: Some(now),
        log: (dir != crate::quiet::state_dir().as_path()).then(|| dir.join("actions.jsonl")).as_deref(),
        extra: Map::from_iter([("title".into(), json!(title)), ("rule".into(), json!(rule))]),
        ..Default::default()
    });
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

/// `ladder-drift report`: each kind's moves back to shadow; notifications per agent-hour; the unsure rate per kind.
/// `hours` are the agent-hours the logs cover.
pub fn report(dir: &Path, hours: Option<f64>) -> Value {
    let drifts = crate::adapters::rows(&log_path(dir));
    let mut rules = Map::new();
    for kind in nudge::KINDS {
        let rule = format!("nudges.{kind}");
        let moved = drifts.iter().filter(|r| r.get("rule").and_then(Value::as_str) == Some(rule.as_str())).count();
        rules.insert(rule, json!({"moved_back": moved, "note": "the harm stop on the live stage's 10% hold"}));
    }
    let notified = crate::adapters::rows(&crate::attention::log_path(dir))
        .iter()
        .filter(|r| matches!(r.get("choice").and_then(Value::as_str), Some("notify" | "explore")))
        .count();
    let per_hour = |n: usize| hours.filter(|h| *h > 0.0).map(|h| n as f64 / h);
    json!({"rules": rules, "agent_hours": hours,
           "escalations": {"notifications": notified, "per_agent_hour": per_hour(notified),
                           "target_per_agent_hour": 0.5},
           "unsure": unsure(dir)})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("assieme-drift-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_report_prints_escalations_per_agent_hour_and_the_unsure_rate() {
        let dir = scratch("report");
        let at = |choice: &str| json!({"at": "2026-12-06T12:00:00Z", "kind": "stuck", "choice": choice});
        for c in ["notify", "explore", "quiet", "hold"] {
            super::super::shadow::append(&crate::attention::log_path(&dir), &at(c));
        }
        let stuck = super::super::stuck::log_beside(Some(&dir.join("shadow.jsonl")));
        super::super::shadow::append(
            &stuck,
            &json!({"agent": "/u/.claude/projects/a.jsonl", "evidence": {"lambda": null}}),
        );
        super::super::shadow::append(
            &stuck,
            &json!({"agent": "/u/.claude/projects/b.jsonl", "evidence": {"lambda": 0.9}}),
        );
        let r = report(&dir, Some(2.0));
        assert_eq!(r["escalations"]["per_agent_hour"], 1.0, "{r}"); // 2 notifications in 2 hours
        assert_eq!(r["unsure"]["claude"]["unsure_rate"], 0.5);
        assert_eq!(r["unsure"]["codex"]["unsure_rate"], Value::Null);
    }
}
