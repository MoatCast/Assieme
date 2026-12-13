//! Plan limits, read from each agent kind's own logs: how much of the plan's window is used, and when it comes back.
//! Limits are per account, not per agent: every agent of one kind shares one entry, and the latest log line wins.
//! Only the limit fields are read, never message text.
//! - Codex writes `rate_limits` (primary and secondary windows, `used_percent`, `resets_at`) on `token_count` events.
//! - Claude Code writes no running percentage to its transcript, so a Claude entry exists only while a limit is
//!   reached: `quotaLimits` on the API error row (Claude Code 2.1), or the older `rate_limit_info`, with the same
//!   fields (`status`, `resetsAt`, `rateLimitType`).
use crate::adapters::{mtime_or_zero, seconds};
use crate::prelude::*;
use crate::status::tail_rows;
use serde_json::json;

const NEWEST: usize = 5; // logs per kind read: the account's latest state is in the newest ones
const TAIL: u64 = 128 * 1024;

fn newest(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut timed: Vec<(f64, PathBuf)> = paths.into_iter().map(|p| (mtime_or_zero(&p), p)).collect();
    timed.sort_by(|a, b| b.0.total_cmp(&a.0)); // stable: equal times keep their order
    timed.into_iter().take(NEWEST).map(|(_, p)| p).collect()
}

/// (seconds since 1970, row) for every timed row in the tails of these logs, oldest first.
fn timed_rows(paths: &[PathBuf]) -> Vec<(f64, Map<String, Value>)> {
    let mut out = vec![];
    for p in paths {
        let Ok(rows) = tail_rows(p, TAIL) else { continue }; // a folder, or removed since it was listed
        for o in rows {
            if let Some(ts) = o.get("timestamp").and_then(crate::model::parse_ts) {
                out.push((seconds(ts), o));
            }
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

/// Whether the account keeps working past a used-up plan window: Codex then spends its credits.
pub(crate) fn codex_credits(rl: &Map<String, Value>) -> bool {
    let credits = rl.get("credits").and_then(Value::as_object);
    ["has_credits", "unlimited"].iter().any(|k| credits.and_then(|c| c.get(*k)) == Some(&Value::Bool(true)))
}

/// The windows of a Codex `rate_limits` object, written at `t`, still running at `now`: (name, used, resets_at).
pub(crate) fn codex_windows(rl: &Map<String, Value>, t: f64, now: f64) -> Vec<(&'static str, f64, Option<Value>)> {
    let mut windows = vec![];
    for name in ["primary", "secondary"] {
        let Some(Value::Object(w)) = rl.get(name) else { continue };
        let Some(used) = w.get("used_percent").and_then(Value::as_f64) else { continue };
        // missing or malformed: an unknown reset time, not a crash; older Codex gives resets_in_seconds
        let mut resets = w.get("resets_at").filter(|v| v.is_number()).cloned();
        if resets.is_none()
            && let Some(r) = w.get("resets_in_seconds").and_then(Value::as_f64)
        {
            resets = Some(json!(t + r));
        }
        if resets.as_ref().and_then(Value::as_f64).is_some_and(|r| r <= now) {
            continue; // that window has started over: its old use no longer counts
        }
        windows.push((name, used, resets));
    }
    windows
}

/// The most used window of a `rate_limits` object: (used, resets_at).
fn worst(rl: &Map<String, Value>, t: f64, now: f64) -> Option<(f64, Option<Value>)> {
    let windows = codex_windows(rl, t, now);
    // max(..., key=used): the first of equal ones, and NaN never replaces what came before
    let (_, mut used, mut resets) = windows.first().cloned()?;
    for (_, u, r) in windows.into_iter().skip(1) {
        if u > used {
            (used, resets) = (u, r);
        }
    }
    Some((used, resets))
}

/// Percent per hour over the last hour of this window, from its earliest reading then; None with under 5 minutes
/// between readings or no rise.
fn per_hour(rows: &[(f64, Map<String, Value>)], t: f64, used: f64, resets: &Option<Value>, now: f64) -> Option<f64> {
    let (t0, u0) = rows
        .iter()
        .filter(|(at, _)| *at >= t - 3600.0)
        .find_map(|(at, rl)| worst(rl, *at, now).filter(|w| &w.1 == resets).map(|w| (*at, w.0)))?;
    (t - t0 >= 300.0 && used > u0).then(|| (used - u0) * 3600.0 / (t - t0))
}

fn codex(paths: &[PathBuf], now: f64) -> Option<Value> {
    let rows: Vec<(f64, Map<String, Value>)> = timed_rows(paths)
        .into_iter()
        .filter_map(|(t, o)| match o.get("payload") {
            Some(Value::Object(p)) if p.get("type").and_then(Value::as_str) == Some("token_count") => {
                match p.get("rate_limits") {
                    Some(Value::Object(rl)) => Some((t, rl.clone())),
                    _ => None,
                }
            }
            _ => None,
        })
        .collect();
    let (t, rl) = rows.last()?;
    let (used, resets) = worst(rl, *t, now)?;
    let rate = per_hour(&rows, *t, used, &resets, now);
    let shown = if 100.0 < used { 100.0 } else { used }; // min(used, 100.0): NaN stays
    Some(
        json!({"used": if shown.is_nan() { Value::Null } else { json!(shown) }, "reached": used >= 100.0 && !codex_credits(rl),
                "resets_at": resets, "per_hour": rate}),
    )
}

fn claude(paths: &[PathBuf], now: f64) -> Option<Value> {
    let mut latest = None;
    for (_, o) in timed_rows(paths) {
        for key in ["rate_limit_info", "quotaLimits"] {
            if let Some(Value::Object(info)) = o.get(key) {
                latest = Some(info.clone());
            }
        }
    }
    let latest = latest?;
    if latest.get("status").and_then(Value::as_str) != Some("rejected") {
        return None;
    }
    let resets = latest.get("resetsAt").and_then(Value::as_f64)?;
    if resets <= now {
        return None; // past its reset: back to work, even before a new line arrives
    }
    Some(json!({"used": null, "reached": true, "resets_at": resets, "per_hour": null}))
}

/// `{kind: {used, reached, resets_at, per_hour}}`; a kind with no data is left out. `used` is a percentage (None when
/// the log doesn't say), `resets_at` seconds since 1970 or None, `per_hour` how fast `used` rose over the last hour.
pub fn read(claude_dir: &Path, codex_dir: &Path, now: Timestamp) -> Result<Value, BrainError> {
    let now = seconds(now);
    let mut out = Map::new();
    if let Some(c) = claude(&newest(crate::adapters::claude_logs(claude_dir)), now) {
        out.insert("claude".into(), c);
    }
    if let Some(c) = codex(&newest(crate::adapters::glob_deep(codex_dir)), now) {
        out.insert("codex".into(), c);
    }
    Ok(Value::Object(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_codex_window_with_credits_left_is_not_reached() {
        // past a plan window Codex spends the account's credits and keeps working
        let dir = tempfile::tempdir().unwrap();
        let reached = |credits: Value| {
            let row = json!({"timestamp": "2027-01-15T07:59:00.000Z", "type": "event_msg",
                             "payload": {"type": "token_count", "rate_limits": {
                                 "primary": {"used_percent": 100.0, "resets_at": 1_800_003_600.0}, "credits": credits}}});
            std::fs::write(dir.path().join("a.jsonl"), format!("{row}\n")).unwrap();
            let now = Timestamp::from_second(1_800_000_000).unwrap();
            read(&dir.path().join("none"), dir.path(), now).unwrap()["codex"]["reached"].clone()
        };
        assert_eq!(reached(json!({"has_credits": true, "unlimited": false})), json!(false));
        assert_eq!(reached(json!({"has_credits": false, "unlimited": true})), json!(false));
        assert_eq!(reached(json!({"has_credits": false, "unlimited": false})), json!(true));
        assert_eq!(reached(Value::Null), json!(true));
    }

    #[test]
    fn codex_usage_has_a_rate_per_hour() {
        let dir = tempfile::tempdir().unwrap();
        let row = |at: &str, used: f64| {
            json!({"timestamp": at, "type": "event_msg", "payload": {"type": "token_count",
            "rate_limits": {"primary": {"used_percent": used, "resets_at": 1_800_010_000.0}}}})
        };
        let rows = [
            row("2027-01-15T06:40:00.000Z", 10.0),
            row("2027-01-15T07:20:00.000Z", 70.0),
            row("2027-01-15T07:50:00.000Z", 82.0),
        ];
        std::fs::write(dir.path().join("a.jsonl"), rows.iter().map(|r| format!("{r}\n")).collect::<String>()).unwrap();
        let now = Timestamp::from_second(1_800_000_000).unwrap(); // 08:00 UTC
        let c = read(&dir.path().join("none"), dir.path(), now).unwrap()["codex"].clone();
        assert_eq!((c["used"].as_f64(), c["reached"].as_bool()), (Some(82.0), Some(false)));
        // 06:40 is over an hour before 07:50: from 07:20, 12 points in 30 min
        assert_eq!(c["per_hour"].as_f64(), Some(24.0), "{c}");
    }
}
