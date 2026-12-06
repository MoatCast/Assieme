//! A repository's difficulty, measured: how often the person interrupted its earlier turns, and whether that rate
//! (or the turns' output tokens) predicts that they interrupt the next one. Merged, discarded and undone work is
//! counted but not scored: only an interruption is recorded for every turn.
use super::events::{self, Stream};
use super::repos::{repo_id, root};
use super::window::{self, What};
use crate::adapters;
use crate::prelude::*;
use serde_json::json;
use std::collections::HashMap;

pub const DIFFICULTY_MIN_TURNS: usize = 5; // earlier turns before a repository is rated
pub const DIFFICULTY_MIN_OUTCOMES: usize = 30; // rated turns before the AUROC is reported

/// One of the person's turns: from a prompt of theirs to the next.
#[derive(Debug, Clone, PartialEq)]
pub struct Turn {
    pub repo: String,
    pub start: Timestamp,
    pub end: Timestamp,
    pub tokens: i64,
    pub interrupted: bool,
}

/// The person's turns (from one person prompt to the next) of one transcript.
pub fn turns(rows: &[Map<String, Value>], source: &str, repo: &str) -> Vec<Turn> {
    let steps = window::steps(rows);
    // a person's prompt reads "person: ..."; Codex's empty task-start step opens no turn of its own
    // a slash command's rows (`<command-name>`, `<command-message>`, `<local-command-stdout>`) are no request
    let asks = |line: &str| {
        line.strip_prefix("person: ").is_some_and(|said| {
            !["<command-name>", "<command-message>", "<local-command-"].iter().any(|tag| said.starts_with(tag))
        })
    };
    let starts: Vec<Timestamp> =
        steps.iter().filter(|s| s.what == What::Prompt && asks(&s.line)).filter_map(|s| s.at).collect();
    let stream = if source == "codex" { events::codex(rows) } else { events::claude(rows) };
    let last = steps.iter().filter_map(|s| s.at).max();
    let mut out = vec![];
    for (i, &start) in starts.iter().enumerate() {
        let next = starts.get(i + 1).copied();
        let before_next = |t: Timestamp| next.is_none_or(|n| t < n);
        let Some(end) = steps.iter().filter_map(|s| s.at).filter(|&t| t >= start && before_next(t)).max().or(last)
        else {
            continue;
        };
        let interrupted =
            steps.iter().any(|s| s.what == What::Aborted && s.at.is_some_and(|t| t >= start && before_next(t)));
        let tokens = stream.events.iter().filter(|e| e.at >= start && before_next(e.at)).map(|e| e.tokens).sum();
        out.push(Turn { repo: repo.into(), start, end, tokens, interrupted });
    }
    out
}

/// The repository's turns that ended before `before`: a turn is judged only by what came earlier.
fn earlier<'a>(turns: &'a [Turn], repo: &'a str, before: Timestamp) -> impl Iterator<Item = &'a Turn> {
    turns.iter().filter(move |t| t.repo == repo && t.end < before)
}

/// (interrupted + 1) / (turns + 2) over the repository's turns that ended before `before`; None under the minimum.
pub fn rating(turns: &[Turn], repo: &str, before: Timestamp) -> Option<f64> {
    let (n, hit) = earlier(turns, repo, before).fold((0, 0), |(n, hit), t| (n + 1, hit + usize::from(t.interrupted)));
    (n >= DIFFICULTY_MIN_TURNS).then(|| (hit + 1) as f64 / (n + 2) as f64)
}

/// The median output tokens of the repository's turns that ended before `before`; None under the minimum.
fn median_tokens(turns: &[Turn], repo: &str, before: Timestamp) -> Option<f64> {
    let mut tokens: Vec<i64> = earlier(turns, repo, before).map(|t| t.tokens).collect();
    if tokens.len() < DIFFICULTY_MIN_TURNS {
        return None;
    }
    tokens.sort_unstable();
    let n = tokens.len();
    Some(if n % 2 == 1 { tokens[n / 2] as f64 } else { (tokens[n / 2 - 1] + tokens[n / 2]) as f64 / 2.0 })
}

/// The area under the ROC curve, ties counted half; None without both outcomes.
pub fn auroc(scored: &[(f64, bool)]) -> Option<f64> {
    let positives = scored.iter().filter(|s| s.1).count();
    let negatives = scored.len() - positives;
    if positives == 0 || negatives == 0 {
        return None;
    }
    let mut sorted: Vec<&(f64, bool)> = scored.iter().collect();
    sorted.sort_by(|a, b| a.0.total_cmp(&b.0));
    // Mann-Whitney: a tied group takes the mean of its ranks
    let (mut rank_sum, mut i) = (0.0, 0);
    while i < sorted.len() {
        let j = sorted[i..].iter().position(|s| s.0 != sorted[i].0).map_or(sorted.len(), |p| i + p);
        let mean_rank = (i + 1 + j) as f64 / 2.0;
        rank_sum += mean_rank * sorted[i..j].iter().filter(|s| s.1).count() as f64;
        i = j;
    }
    let (p, n) = (positives as f64, negatives as f64);
    Some((rank_sum - p * (p + 1.0) / 2.0) / (p * n))
}

/// `asm cli ladder-difficulty`: counts and AUROCs only. Each turn is rated from its repository's turns that ended
/// before it started.
pub fn run(claude: &Path, codex: &Path, actions: &Path) -> std::io::Result<Value> {
    let mut ids: HashMap<String, String> = HashMap::new(); // each folder is resolved by git once
    let mut all: Vec<Turn> = vec![];
    for (dir, source) in [(claude, "claude-code"), (codex, "codex")] {
        for path in adapters::glob_deep(dir) {
            // one session at a time: only the small `Turn` records are kept
            let rows = events::tail_rows(&path, source, None);
            let Stream { cwd, .. } = if source == "codex" { events::codex(&rows) } else { events::claude(&rows) };
            let Some(cwd) = cwd.filter(|c| !super::staged(c)) else { continue }; // staged sessions train, never score
            let id = ids.entry(cwd.clone()).or_insert_with(|| repo_id(&root(&cwd), &[]));
            all.extend(turns(&rows, source, id));
        }
    }
    let mut by_repo: HashMap<&str, Vec<Turn>> = HashMap::new();
    for t in &all {
        by_repo.entry(&t.repo).or_default().push(t.clone());
    }
    let (mut by_rate, mut by_tokens) = (vec![], vec![]);
    for (repo, of) in &by_repo {
        for t in of {
            if let Some(rate) = rating(of, repo, t.start) {
                by_rate.push((rate, t.interrupted));
            }
            if let Some(median) = median_tokens(of, repo, t.start) {
                by_tokens.push((median, t.interrupted));
            }
        }
    }
    let reported = |scored: &[(f64, bool)]| if scored.len() >= DIFFICULTY_MIN_OUTCOMES { auroc(scored) } else { None };
    let logged = adapters::rows(actions);
    let count =
        |action: &str| logged.iter().filter(|r| r.get("action").and_then(Value::as_str) == Some(action)).count();
    Ok(json!({
        "repositories": by_repo.len(),
        "turns": all.len(),
        "interrupted": all.iter().filter(|t| t.interrupted).count(),
        "rated_turns": by_rate.len(),
        "auroc": {"interrupted_rate": reported(&by_rate), "turn_tokens": reported(&by_tokens)},
        "outcomes": {"merge": count("merge"), "discard": count("discard"), "undo-merge": count("undo-merge")},
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(t: i64) -> Timestamp {
        Timestamp::from_second(t).unwrap()
    }
    fn turn(t: i64, interrupted: bool) -> Turn {
        Turn { repo: "r".into(), start: at(t), end: at(t), tokens: 10, interrupted }
    }
    fn rows(values: &[Value]) -> Vec<Map<String, Value>> {
        values.iter().map(|v| v.as_object().unwrap().clone()).collect()
    }

    #[test]
    fn turns_run_from_one_person_prompt_to_the_next_and_know_their_interruption() {
        let user =
            |t: &str, text: &str| json!({"type": "user", "timestamp": t, "cwd": "/w", "message": {"content": text}});
        let said = |t: &str, id: &str, tokens: i64| {
            json!({"type": "assistant", "timestamp": t, "cwd": "/w",
                   "message": {"id": id, "usage": {"output_tokens": tokens}, "content": [{"type": "text", "text": "ok"}]}})
        };
        let log = rows(&[
            user("2026-12-01T10:00:00Z", "first"),
            said("2026-12-01T10:00:05Z", "m1", 40),
            user("2026-12-01T10:01:00Z", r#"<asm from="builder">done</asm>"#),
            // a slash command's rows are the person's but open no turn
            user("2026-12-01T10:01:10Z", "<command-name>/clear</command-name>"),
            user("2026-12-01T10:01:20Z", "<command-message>clear</command-message>"),
            user("2026-12-01T10:01:30Z", "<local-command-stdout>cleared</local-command-stdout>"),
            user("2026-12-01T10:02:00Z", "second"),
            said("2026-12-01T10:02:05Z", "m2", 70),
            user("2026-12-01T10:02:10Z", "[Request interrupted by user]"),
        ]);
        let got = turns(&log, "claude-code", "r");
        assert_eq!(got.len(), 2);
        assert_eq!((got[0].tokens, got[0].interrupted), (40, false));
        assert_eq!((got[1].tokens, got[1].interrupted), (70, true));
        assert!(got[0].start < got[1].start && got[0].end < got[1].start);
    }

    #[test]
    fn a_turn_is_rated_only_from_earlier_turns() {
        let all: Vec<Turn> = (1..=6).map(|t| turn(t, t <= 5)).collect();
        assert_eq!(rating(&all, "r", at(6)), Some(6.0 / 7.0));
        assert_eq!(rating(&all, "r", at(3)), None);
        assert_eq!(rating(&all, "other", at(6)), None);
        // a turn still running at 6 is not yet earlier
        let mut all = all;
        all.push(Turn { start: at(2), end: at(10), interrupted: true, ..turn(2, true) });
        assert_eq!(rating(&all, "r", at(6)), Some(6.0 / 7.0));
    }

    #[test]
    fn a_staged_session_gives_no_turns() {
        let tmp = tempfile::tempdir().unwrap();
        let (claude, codex) = (tmp.path().join("claude"), tmp.path().join("codex"));
        let log = |folder: &str, cwd: &str| {
            std::fs::create_dir_all(claude.join(folder)).unwrap();
            let user =
                |t: &str, text: &str| json!({"type": "user", "timestamp": t, "cwd": cwd, "message": {"content": text}});
            let lines = [user("2026-12-01T10:00:00Z", "first"), user("2026-12-01T10:01:00Z", "second")];
            std::fs::write(claude.join(folder).join("s.jsonl"), lines.map(|l| l.to_string()).join("\n")).unwrap();
        };
        log("staged", &format!("{}/.local/share/assieme-dev/staged/loop/repo", crate::rules::home()));
        let report = run(&claude, &codex, &tmp.path().join("actions.jsonl")).unwrap();
        assert_eq!(report["turns"], 0);
        log("real", &tmp.path().to_string_lossy());
        let report = run(&claude, &codex, &tmp.path().join("actions.jsonl")).unwrap();
        assert_eq!(report["turns"], 2);
    }

    #[test]
    fn auroc_of_a_perfect_and_a_useless_score() {
        assert_eq!(auroc(&[(0.9, true), (0.1, false)]), Some(1.0));
        assert_eq!(auroc(&[(0.5, true), (0.5, false)]), Some(0.5));
        assert_eq!(auroc(&[(0.5, true), (0.7, true)]), None);
    }
}
