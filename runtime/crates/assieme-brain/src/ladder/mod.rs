//! The intelligence ladder, in shadow mode: it logs what it would have flagged and acts on no agent.
//! Step 2, counting, reads the transcripts the brain already reads.

pub mod blockers;
pub mod counting;
pub mod difficulty;
pub mod events;
pub mod evidence;
pub mod moments;
pub mod repos;
pub mod score;
pub mod shadow;
pub mod ticket;
pub mod window;

/// The folder the ladder's own staged runs work in. Their sessions are synthetic: training only, never scored.
pub(crate) fn staged_root() -> String {
    format!("{}/.local/share/assieme-dev/staged/", crate::rules::home())
}

pub(crate) fn staged(cwd: &str) -> bool {
    cwd.starts_with(&staged_root())
}

/// A Claude Code subagent's log, `<session>/subagents/*.jsonl`, which the live runner never watches: it reads only
/// `<project>/<session>.jsonl` (`status::collect`).
pub(crate) fn subagent_log(path: &std::path::Path) -> bool {
    path.components().any(|c| c.as_os_str() == "subagents")
}
