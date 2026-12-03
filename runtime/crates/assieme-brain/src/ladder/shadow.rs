//! The shadow log: one line per decision the ladder would have made. It holds names, numbers and times, no text.
use super::counting::Alarm;
use super::evidence::Verdict;
use crate::model::parse_ts;
use crate::prelude::*;
use crate::quiet;
use serde_json::json;
use std::io::Write as _;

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
    let file = file.map_or_else(log_path, Path::to_path_buf);
    let write = || -> Option<()> {
        let line = format!("{}\n", d.to_json());
        std::fs::create_dir_all(file.parent()?).ok()?;
        if std::fs::metadata(&file).is_ok_and(|m| m.len() + line.len() as u64 > SHADOW_MAX_BYTES) {
            // Keep the newest half, from the next whole line.
            let bytes = std::fs::read(&file).ok()?;
            let half = &bytes[bytes.len().saturating_sub((SHADOW_MAX_BYTES / 2) as usize)..];
            let keep = half.iter().position(|&b| b == b'\n').map_or(&half[half.len()..], |i| &half[i + 1..]);
            assieme_core::paths::write_atomic(&file, keep).ok()?;
        }
        let mut f = std::fs::OpenOptions::new().append(true).create(true).open(&file).ok()?;
        f.write_all(line.as_bytes()).ok()
    };
    write().is_some()
}

/// The log's decisions; a line that doesn't parse is skipped.
pub fn read(file: Option<&Path>) -> Vec<Decision> {
    let file = file.map_or_else(log_path, Path::to_path_buf);
    crate::adapters::rows(&file).into_iter().filter_map(|row| Decision::from_json(&Value::Object(row))).collect()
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

    #[test]
    fn verdict_decision_names_test_evidence() {
        let d = Decision::from_verdict("/a.jsonl", at(20), at(10), &Verdict::CannotTell, at(30));
        assert_eq!(d.detector, "test_evidence");
        assert_eq!(d.evidence["verdict"], "cannot tell");
        assert_eq!(d.step, 2);
    }
}
