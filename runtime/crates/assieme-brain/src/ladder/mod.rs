//! The intelligence ladder. While a rule's stage is shadow it only logs what it would have flagged; once live,
//! `teammap::auto` carries out what the rule decides.
//! Step 2, counting, reads the transcripts the brain already reads.

pub mod blockers;
pub mod certify;
pub mod counting;
pub mod difficulty;
pub mod drift;
pub mod events;
pub mod evidence;
#[cfg(test)]
pub(crate) mod fixtures;
pub mod moments;
pub mod nudge;
pub mod pauserules;
pub mod probes;
pub mod reader;
pub mod repos;
pub mod score;
pub mod shadow;
pub mod stretches;
pub mod stuck;
pub mod ticket;
pub mod trainlog;
pub mod turns;
pub mod window;

/// The folder the ladder's own staged runs work in. Their sessions are synthetic: training only, never scored.
pub(crate) fn staged_root() -> String {
    format!("{}/.local/share/assieme-dev/staged/", crate::rules::home())
}

pub(crate) fn staged(cwd: &str) -> bool {
    cwd.starts_with(&staged_root())
}

/// The agents that are not the ladder's own staged runs, which stay out of live logs and notifications.
pub(crate) fn not_staged(agents: Vec<crate::status::Agent>) -> Vec<crate::status::Agent> {
    agents.into_iter().filter(|a| !a.cwd.as_deref().is_some_and(staged)).collect()
}

/// A subagent's log, which the live runner never watches (`status::collect`): a Claude Code one,
/// `<session>/subagents/*.jsonl` (it reads only `<project>/<session>.jsonl`), or a Codex thread spawned by another,
/// whose `session_meta` names its parent (it is listed under that parent).
pub(crate) fn subagent_log(path: &std::path::Path, rows: &[crate::prelude::Map<String, serde_json::Value>]) -> bool {
    let parent = rows.first().and_then(|o| o.get("payload")?.pointer("/source/subagent/thread_spawn/parent_thread_id"));
    path.components().any(|c| c.as_os_str() == "subagents") || parent.is_some_and(|v| !v.is_null())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::status::Agent;

    #[test]
    fn not_staged_drops_staged_agents() {
        let at = |cwd: Option<String>| Agent { cwd, ..Agent::default() };
        let kept = not_staged(vec![at(Some(format!("{}run1", staged_root()))), at(Some("/tmp/p".into())), at(None)]);
        let cwds: Vec<Option<String>> = kept.into_iter().map(|a| a.cwd).collect();
        assert_eq!(cwds, vec![Some("/tmp/p".to_string()), None]);
    }
}
