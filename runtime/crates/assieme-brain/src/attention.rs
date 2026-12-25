//! Attention (ladder row C, step 4): which notification reaches the person now. Every item today's rule would show
//! gets a score, a fixed cost per kind times how sure the state is. Items the person must always see (an agent asking,
//! a pause, a refused command) always notify. The others notify at a score of at least 0.5, at most 4 an hour and 20 a
//! day across all teams, at the named agent's break; the rest are listed quietly, and 1 in 10 of those notify anyway
//! so the rule keeps seeing whether quiet items mattered. In shadow mode the ladder only logs what it would do beside
//! today's rule. The log holds hashes, kinds, numbers and times, never text.
use crate::prelude::*;
use crate::quiet;
use serde_json::json;
use sha2::{Digest, Sha256};

/// A capped kind notifies at this score or above.
pub const BAR: f64 = 0.5;
/// Capped notifications allowed in an hour and in a day, across all teams: the fifth in an hour is listed quietly.
pub const PER_HOUR: usize = 4;
pub const PER_DAY: usize = 20;
/// A capped item waits for its agent's break this long at most.
pub const BREAK_WAIT_S: i64 = 300;
/// Never-suppressed items from one agent within this long merge into one notification (`menubar::FORGET_S`).
pub const MERGE_S: i64 = 600;
/// One in this many quietly listed items notifies anyway.
pub const EXPLORE_EVERY: u64 = 10;
/// The harm target: at most this share of the shown-anyway sample may have mattered (owner, 6 December 2026).
pub const HARM_TARGET: f64 = 0.2;
/// Shadow decisions per capped kind, and shown-anyway items, before the rule can go live.
pub const MIN_DECISIONS: usize = 30;
/// An action by the person on the agent within this long after a shown-anyway item means it mattered.
pub const MATTERED_S: i64 = 600;

/// What an item costs the person to miss, per kind (plan, "Attention costs").
pub fn cost(kind: &str) -> f64 {
    match kind {
        "asking" | "paused" => 1.0,
        "blocked" => 0.9,
        "stuck" | "progress" => 0.6,
        "waiting" => 0.5,
        "finished" | "stall" => 0.4,
        "limit" => 0.3,
        _ => 0.4,
    }
}

/// The score: the kind's cost times how sure its state is (1.0 for what a hook reports, the stuck model's p when it
/// logged one, else 0.5).
pub fn score(kind: &str, p: f64) -> f64 {
    cost(kind) * p.clamp(0.0, 1.0)
}

/// The attention kind of a notification, from its `menubar::events` key.
pub fn kind_of(key: &str) -> &'static str {
    let mut parts = key.split('|');
    match (parts.next(), parts.nth(2)) {
        (Some("need"), Some("paused")) => "paused",
        (Some("need"), Some("asking")) => "asking",
        (Some("need"), Some("stuck")) => "stuck",
        (Some("need"), _) => "waiting",
        (Some("budget"), _) => "paused", // "Paused at today's limit": a pause
        (Some("budget-told" | "limit"), _) => "limit",
        (Some("stop" | "sched"), _) => "waiting", // an agent that stopped, a scheduled run that didn't start
        (Some("ready"), _) => "finished",
        (Some("stall"), _) => "stall",
        (Some("tail"), _) => "progress",
        _ => "finished",
    }
}

/// How sure the item's state is: hook truth (a rule that fired included), or the stuck model's p for a stuck agent
/// when it logged one.
pub fn sureness(kind: &str, stuck_p: Option<f64>) -> f64 {
    match kind {
        "stuck" => stuck_p.unwrap_or(0.5),
        "waiting" => 0.5,
        _ => 1.0,
    }
}

/// Items that always notify and are never held: an agent asking (a permission prompt or a question), a pause (after a
/// failed fix, or at today's limit), and a refused command (the `tell` fix is how a destructive command reaches the
/// person today).
pub fn never_suppressed(kind: &str, pane: Option<&Value>) -> bool {
    matches!(kind, "asking" | "paused")
        || pane.is_some_and(|p| {
            p["paused_by_fix"] == true
                || p["fix"]["buttons"].as_array().into_iter().flatten().any(|b| b["action"] == "tell")
        })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Choice {
    Notify,
    /// Waits for the agent's break, at most [`BREAK_WAIT_S`].
    Hold,
    /// Listed in Needs you and the panel, without a notification.
    Quiet,
    /// Listed quietly by the rule, notified anyway: the shown-anyway sample.
    Explore,
    /// A never-suppressed repeat from one agent within [`MERGE_S`]: part of the notification already shown.
    Merged,
}

/// The rule's memory, `attention.json`: when capped notifications went out, held items, the last never-suppressed
/// notification per agent.
pub struct Policy {
    file: PathBuf,
    salt: Vec<u8>,
    st: Value,
}

fn hash(salt: &[u8], text: &str) -> String {
    let mut h = Sha256::new();
    h.update(salt);
    h.update(text.as_bytes());
    crate::util::hex(&h.finalize()[..8])
}

impl Policy {
    pub fn load(file: &Path, salt: &[u8]) -> Policy {
        let mut st = quiet::read_json(file, json!({}));
        for (k, empty) in [("sent", json!([])), ("held", json!({})), ("never", json!({})), ("never_key", json!({}))] {
            if st.get(k).is_none_or(|v| std::mem::discriminant(v) != std::mem::discriminant(&empty)) {
                st[k] = empty;
            }
        }
        Policy { file: file.to_path_buf(), salt: salt.to_vec(), st }
    }

    pub fn save(&self) {
        let _ = quiet::write_json(&self.file, &self.st);
    }

    /// Whether `key` waits for its agent's break.
    pub fn held(&self, key: &str) -> bool {
        self.st["held"][key].is_i64()
    }

    pub fn hash(&self, text: &str) -> String {
        hash(&self.salt, text)
    }

    /// Whether a quietly listed item notifies anyway: by a salted hash of its key, so one key always gets one answer.
    pub fn explore(&self, key: &str) -> bool {
        let d = Sha256::digest([self.salt.as_slice(), b"explore", key.as_bytes()].concat());
        u64::from_be_bytes(d[..8].try_into().unwrap_or_default()).is_multiple_of(EXPLORE_EVERY)
    }

    fn sent_within(&self, secs: i64, now: i64) -> usize {
        self.st["sent"].as_array().into_iter().flatten().filter_map(Value::as_i64).filter(|t| now - t < secs).count()
    }

    fn send(&mut self, now: i64) {
        if let Some(a) = self.st["sent"].as_array_mut() {
            a.retain(|t| t.as_i64().is_some_and(|t| now - t < 86_400));
            a.push(json!(now));
        }
    }

    /// Ends the merge window of each agent whose notified never-suppressed item is no longer listed (`open` keys): a
    /// new prompt after the person answered the last one notifies again.
    pub fn forget_closed(&mut self, open: &std::collections::BTreeSet<&str>) {
        let agents: Vec<String> = self.st["never"].as_object().map(|n| n.keys().cloned().collect()).unwrap_or_default();
        for agent in agents {
            if !self.st["never_key"][&agent].as_str().is_some_and(|k| open.contains(k)) {
                self.st["never"].as_object_mut().map(|n| n.remove(&agent));
                self.st["never_key"].as_object_mut().map(|n| n.remove(&agent));
            }
        }
    }

    /// The rule's choice for a new item. `agent` names its agent ("team/role"), or the item for one with none.
    pub fn decide(
        &mut self,
        key: &str,
        agent: &str,
        score: f64,
        never: bool,
        at_break: bool,
        now: Timestamp,
    ) -> Choice {
        let t = now.as_second();
        // a held key today's rule already showed never comes back: forget it once well past its wait
        if let Some(h) = self.st["held"].as_object_mut() {
            h.retain(|_, first| first.as_i64().is_some_and(|f| t - f <= 2 * BREAK_WAIT_S));
        }
        if never {
            let last = self.st["never"][agent].as_i64();
            self.st["never"][agent] = json!(t);
            if last.is_some_and(|l| t - l < MERGE_S) {
                return Choice::Merged;
            }
            self.st["never_key"][agent] = json!(key);
            self.send(t); // counts toward the caps, though never held by them
            return Choice::Notify;
        }
        let over = self.sent_within(3600, t) >= PER_HOUR || self.sent_within(86_400, t) >= PER_DAY;
        if score < BAR || over {
            self.st["held"].as_object_mut().map(|h| h.remove(key));
            if self.explore(key) {
                self.send(t);
                return Choice::Explore;
            }
            return Choice::Quiet;
        }
        let first = self.st["held"][key].as_i64().unwrap_or(t);
        if !at_break && t - first < BREAK_WAIT_S {
            self.st["held"][key] = json!(first);
            return Choice::Hold;
        }
        self.st["held"].as_object_mut().map(|h| h.remove(key));
        self.send(t);
        Choice::Notify
    }
}

/// `shadow-attention.jsonl` in the state folder `dir`.
pub fn log_path(dir: &Path) -> PathBuf {
    dir.join("shadow-attention.jsonl")
}

/// One decision's row: hashes, the kind, numbers and times; no text.
#[allow(clippy::too_many_arguments)]
pub fn row(
    policy: &Policy,
    key: &str,
    agent: &str,
    kind: &str,
    score: f64,
    choice: Choice,
    today: bool,
    stage: crate::ladder::nudge::Stage,
    now: Timestamp,
) -> Value {
    json!({"at": now.to_string(), "key_hash": policy.hash(key), "agent_hash": policy.hash(agent), "kind": kind,
           "score": (score * 1000.0).round() / 1000.0, "choice": choice, "today": if today { "notify" } else { "none" },
           "never": never_kind(kind), "stage": stage})
}

fn never_kind(kind: &str) -> bool {
    matches!(kind, "asking" | "paused")
}

/// (shown-anyway items, those that mattered): an item mattered when the person acted on its agent within
/// [`MATTERED_S`] after it. `actions` are Activity rows; the agent is matched by the same salted hash.
// shortcut: "the agent's stretch settled stuck" is not joined yet, only the person's actions; join the stuck log's
// settled stretches if the share is close to the target
pub fn harm_share(rows: &[Map<String, Value>], actions: &[Value], salt: &[u8]) -> (usize, usize) {
    let acted: Vec<(String, i64)> = actions
        .iter()
        .filter(|a| matches!(a["by"].as_str(), Some("you" | "assistant")))
        .filter_map(|a| {
            let at = a["at"].as_str()?.parse::<Timestamp>().ok()?.as_second();
            Some((hash(salt, &format!("{}/{}", a["team"].as_str()?, a["agent"].as_str()?)), at))
        })
        .collect();
    let shown: Vec<_> = rows.iter().filter(|r| r.get("choice").and_then(Value::as_str) == Some("explore")).collect();
    let mattered = shown
        .iter()
        .filter(|r| {
            let at =
                r.get("at").and_then(Value::as_str).and_then(|t| t.parse::<Timestamp>().ok()).map(|t| t.as_second());
            let agent = r.get("agent_hash").and_then(Value::as_str);
            acted
                .iter()
                .any(|(a, t)| Some(a.as_str()) == agent && at.is_some_and(|at| (0..=MATTERED_S).contains(&(t - at))))
        })
        .count();
    (shown.len(), mattered)
}

/// The hours agents were active since `since`, over the transcripts under `dirs`.
pub fn agent_hours_since(dirs: &[(PathBuf, &str)], since: Timestamp) -> f64 {
    let mut hours = 0.0;
    for (dir, source) in dirs {
        for path in crate::adapters::glob_deep(dir) {
            let fresh = std::fs::metadata(&path)
                .and_then(|m| m.modified())
                .is_ok_and(|m| jiff::Timestamp::try_from(m).is_ok_and(|m| m >= since));
            if !fresh {
                continue;
            }
            let rows = crate::ladder::events::tail_rows(&path, source, None);
            let stream = if *source == "codex" {
                crate::ladder::events::codex(&rows)
            } else {
                crate::ladder::events::claude(&rows)
            };
            let events: Vec<_> = stream.events.into_iter().filter(|e| e.at >= since).collect();
            hours += crate::ladder::score::agent_hours(&events);
        }
    }
    hours
}

/// Whether the rule may go live, and why not: at least [`MIN_DECISIONS`] shadow decisions for each capped kind that
/// notified today, at least as many shown-anyway items, a harm share at most [`HARM_TARGET`], and no never-suppressed
/// item ever quieted or held.
pub fn pass_target(rows: &[Map<String, Value>], actions: &[Value], salt: &[u8]) -> Result<(), String> {
    let text = |r: &Map<String, Value>, k: &str| r.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let bad = rows
        .iter()
        .filter(|r| r.get("never") == Some(&json!(true)))
        .filter(|r| !matches!(text(r, "choice").as_str(), "notify" | "merged"));
    if bad.count() > 0 {
        return Err("A never-suppressed item was quieted or held.".into());
    }
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    for r in rows.iter().filter(|r| r.get("never") != Some(&json!(true)) && text(r, "today") == "notify") {
        *kinds.entry(text(r, "kind")).or_default() += 1;
    }
    if let Some((k, n)) = kinds.iter().find(|(_, n)| **n < MIN_DECISIONS) {
        return Err(format!("{k}: {n} of {MIN_DECISIONS} shadow decisions."));
    }
    let (n, mattered) = harm_share(rows, actions, salt);
    if n < MIN_DECISIONS {
        return Err(format!("{n} of {MIN_DECISIONS} shown-anyway items."));
    }
    let share = mattered as f64 / n as f64;
    if share > HARM_TARGET {
        return Err(format!("{mattered} of {n} shown-anyway items mattered ({share:.2}), above {HARM_TARGET}."));
    }
    Ok(())
}

/// `ladder-attention report`: per kind, today's and the ladder's notifications (per agent-hour when `hours` is known),
/// held, quiet, shown anyway, the never-suppressed check, the harm share, and the pass target.
pub fn report(dir: &Path, actions: &[Value], hours: Option<f64>) -> Value {
    let rows = crate::adapters::rows(&log_path(dir));
    let salt = crate::ladder::repos::salt(dir);
    let text = |r: &Map<String, Value>, k: &str| r.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let mut kinds = Map::new();
    let mut names: Vec<String> = rows.iter().map(|r| text(r, "kind")).collect();
    names.sort();
    names.dedup();
    let per_hour = |n: usize| hours.filter(|h| *h > 0.0).map(|h| n as f64 / h);
    for k in names {
        let of: Vec<_> = rows.iter().filter(|r| text(r, "kind") == k).collect();
        let n = |c: &str| of.iter().filter(|r| text(r, "choice") == c).count();
        let today = of.iter().filter(|r| text(r, "today") == "notify").count();
        let ladder = n("notify") + n("explore");
        let never = of.iter().filter(|r| r.get("never") == Some(&json!(true))).count();
        kinds.insert(
            k,
            json!({"decisions": of.len(), "today_notifications": today, "ladder_notifications": ladder,
                   "today_per_agent_hour": per_hour(today), "ladder_per_agent_hour": per_hour(ladder),
                   "held": n("hold"), "quiet": n("quiet"), "explore": n("explore"), "merged": n("merged"),
                   "never_suppressed": never,
                   "never_suppressed_notified": of.iter().filter(|r| r.get("never") == Some(&json!(true)) && matches!(text(r, "choice").as_str(), "notify" | "merged")).count()}),
        );
    }
    let (shown, mattered) = harm_share(&rows, actions, &salt);
    let stages = crate::ladder::nudge::load_stages(dir);
    json!({"stage": stages["attention"], "agent_hours": hours, "kinds": kinds,
           "shown_anyway": shown, "mattered": mattered,
           "harm_share": (shown > 0).then(|| mattered as f64 / shown as f64), "harm_target": HARM_TARGET,
           "pass_target": match pass_target(&rows, actions, &salt) { Ok(()) => json!(true), Err(e) => json!(e) }})
}

/// `ladder-attention stage live|shadow`: live only once the pass target is met.
pub fn set_stage(dir: &Path, to: crate::ladder::nudge::Stage, actions: &[Value]) -> Result<String, String> {
    use crate::ladder::nudge::Stage;
    if !matches!(to, Stage::Live | Stage::Shadow) {
        return Err("Notifications move between shadow and live only.".into());
    }
    if to == Stage::Live {
        let rows = crate::adapters::rows(&log_path(dir));
        pass_target(&rows, actions, &crate::ladder::repos::salt(dir))?;
    }
    let mut stages = crate::ladder::nudge::load_stages(dir);
    stages["attention"] = json!(to);
    if !crate::ladder::nudge::save_stages(dir, &stages) {
        return Err("The stage file could not be written.".into());
    }
    Ok(format!("Notifications moved to {}.", if to == Stage::Live { "live" } else { "shadow" }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn t(s: i64) -> Timestamp {
        Timestamp::from_second(1_795_600_800 + s).unwrap()
    }

    fn policy(name: &str) -> Policy {
        let dir = std::env::temp_dir().join(format!("assieme-attention-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Policy::load(&dir.join("attention.json"), b"salt")
    }

    #[test]
    fn never_suppressed_items_always_notify_even_over_the_caps() {
        let mut p = policy("never");
        for i in 0..30 {
            p.decide(&format!("stop|t|r{i}|x"), &format!("t/r{i}"), 0.4, false, true, t(i));
        }
        let tell = json!({"fix": {"buttons": [{"action": "tell"}]}});
        let items = [
            ("need|shop|a|asking|Which database?", None),
            ("need|shop|b|asking|Allow rm -rf build?", None),
            ("need|shop|c|paused|", None),
            ("need|shop|d|stuck|", Some(&json!({"paused_by_fix": true}))), // a failed fix
            ("budget|shop|team|resume", None),                             // "Paused at today's limit"
            ("need|shop|e|stuck|", Some(&tell)),                           // a refused command
        ];
        for (i, (key, pane)) in items.iter().enumerate() {
            let kind = kind_of(key);
            assert!(never_suppressed(kind, *pane), "{key}");
            let choice = p.decide(key, &format!("shop/{i}"), score(kind, 1.0), true, false, t(100));
            assert_eq!(choice, Choice::Notify, "{key}");
        }
        assert!(!never_suppressed("stuck", None) && !never_suppressed("finished", None));
    }

    #[test]
    fn a_second_prompt_merges_only_while_the_first_is_still_open() {
        let mut p = policy("merge-open");
        let (a, b) = ("need|shop|dev|asking|1", "need|shop|dev|asking|2");
        assert_eq!(p.decide(a, "shop/dev", 1.0, true, false, t(0)), Choice::Notify);
        p.forget_closed(&BTreeSet::from([a]));
        assert_eq!(p.decide(b, "shop/dev", 1.0, true, false, t(60)), Choice::Merged, "the first is still open");
        p.forget_closed(&BTreeSet::new());
        let c = "need|shop|dev|asking|3";
        assert_eq!(p.decide(c, "shop/dev", 1.0, true, false, t(180)), Choice::Notify, "the first was answered");
    }

    #[test]
    fn a_held_key_that_never_comes_back_is_pruned() {
        let mut p = policy("held-prune");
        assert_eq!(p.decide("need|shop|dev|stuck|1", "shop/dev", 0.6, false, false, t(0)), Choice::Hold);
        assert!(p.held("need|shop|dev|stuck|1"));
        // today's rule notified it at once and marked it seen: the key is never asked about again
        p.decide("need|shop|qa|stuck|2", "shop/qa", 0.6, false, false, t(2 * BREAK_WAIT_S + 1));
        assert!(!p.held("need|shop|dev|stuck|1"), "gone once older than twice the break wait");
        assert!(p.held("need|shop|qa|stuck|2"));
    }

    #[test]
    fn the_fifth_capped_item_in_an_hour_is_listed_quietly() {
        let mut p = policy("hour");
        let explore_free: Vec<String> =
            (0..).map(|i| format!("stop|t|r{i}|x")).filter(|k| !p.explore(k)).take(6).collect();
        let choices: Vec<Choice> =
            explore_free.iter().enumerate().map(|(i, k)| p.decide(k, k, 0.6, false, true, t(i as i64 * 60))).collect();
        assert_eq!(choices[..4], [Choice::Notify; 4]);
        assert_eq!(choices[4], Choice::Quiet);
        assert_eq!(p.decide(&explore_free[5], "x", 0.6, false, true, t(3600 + 1)), Choice::Notify, "an hour later");
    }

    #[test]
    fn the_twenty_first_in_a_day_is_listed_quietly() {
        let mut p = policy("day");
        let keys: Vec<String> = (0..).map(|i| format!("ready|t|r{i}|x")).filter(|k| !p.explore(k)).take(21).collect();
        let choices: Vec<Choice> =
            keys.iter().enumerate().map(|(i, k)| p.decide(k, k, 0.6, false, true, t(i as i64 * 1000))).collect();
        assert!(choices[..20].iter().all(|c| *c == Choice::Notify), "{choices:?}");
        assert_eq!(choices[20], Choice::Quiet);
    }

    #[test]
    fn a_capped_item_waits_for_the_agents_break_at_most_five_minutes() {
        let mut p = policy("break");
        let key = "need|shop|dev|stuck|";
        assert_eq!(p.decide(key, "shop/dev", 0.6, false, false, t(0)), Choice::Hold);
        assert_eq!(p.decide(key, "shop/dev", 0.6, false, false, t(200)), Choice::Hold);
        assert_eq!(p.decide(key, "shop/dev", 0.6, false, false, t(BREAK_WAIT_S)), Choice::Notify, "five minutes");
        let other = "need|shop/qa|stuck|";
        assert_eq!(p.decide(other, "shop/qa", 0.6, false, false, t(400)), Choice::Hold);
        assert_eq!(p.decide(other, "shop/qa", 0.6, false, true, t(410)), Choice::Notify, "at its break");
    }

    #[test]
    fn below_the_bar_is_quiet_and_one_in_ten_quiet_items_notifies_as_explore() {
        let mut p = policy("explore");
        let mut explored = 0;
        for i in 0..1000 {
            let key = format!("need|t|r{i}|waiting|");
            let c = p.decide(&key, &key, score("waiting", 0.5), false, true, t(i));
            assert!(matches!(c, Choice::Quiet | Choice::Explore), "{c:?}");
            explored += usize::from(c == Choice::Explore);
            assert_eq!(c == Choice::Explore, p.explore(&key), "same key, same choice");
        }
        assert!((70..=130).contains(&explored), "{explored}");
    }

    #[test]
    fn repeats_from_one_agent_within_ten_minutes_merge_and_count_toward_the_caps() {
        let mut p = policy("merge");
        assert_eq!(p.decide("need|s|dev|asking|A?", "s/dev", 1.0, true, false, t(0)), Choice::Notify);
        assert_eq!(p.decide("need|s|dev|asking|B?", "s/dev", 1.0, true, false, t(300)), Choice::Merged);
        assert_eq!(p.decide("need|s|dev|asking|C?", "s/dev", 1.0, true, false, t(1000)), Choice::Notify);
        assert_eq!(p.decide("need|s|qa|asking|D?", "s/qa", 1.0, true, false, t(1001)), Choice::Notify);
        // three notifications went out: one more capped item fits the hour, the next does not
        let keys: Vec<String> = (0..).map(|i| format!("stop|t|r{i}|x")).filter(|k| !p.explore(k)).take(2).collect();
        assert_eq!(p.decide(&keys[0], "t/a", 0.6, false, true, t(1002)), Choice::Notify);
        assert_eq!(p.decide(&keys[1], "t/b", 0.6, false, true, t(1003)), Choice::Quiet);
    }

    #[test]
    fn the_harm_share_counts_a_shown_anyway_item_the_person_acted_on_within_ten_minutes() {
        let p = policy("harm");
        let rows: Vec<Map<String, Value>> = [("shop/dev", 0), ("shop/qa", 0), ("shop/ops", 0)]
            .iter()
            .map(|(agent, s)| {
                row(&p, "k", agent, "stuck", 0.3, Choice::Explore, true, crate::ladder::nudge::Stage::Shadow, t(*s))
                    .as_object()
                    .unwrap()
                    .clone()
            })
            .collect();
        let act =
            |agent: &str, s: i64, by: &str| json!({"team": "shop", "agent": agent, "by": by, "at": t(s).to_string()});
        let actions = [act("dev", 300, "you"), act("qa", 900, "you"), act("ops", 60, "auto")];
        // dev: acted on within ten minutes; qa: too late; ops: by Assieme, not the person
        assert_eq!(harm_share(&rows, &actions, b"salt"), (3, 1));
    }

    #[test]
    fn rows_hold_no_text() {
        let p = policy("text");
        let r = row(
            &p,
            "need|shop|dev|asking|Which database?",
            "shop/dev",
            "asking",
            1.0,
            Choice::Notify,
            true,
            crate::ladder::nudge::Stage::Shadow,
            t(0),
        );
        let s = r.to_string();
        assert!(!s.contains("database") && !s.contains("shop") && !s.contains("dev"), "{s}");
    }

    #[test]
    fn the_pass_target_needs_shadow_decisions_shown_anyway_items_and_the_harm_share() {
        let p = policy("target");
        let mk = |kind: &str, choice: Choice, agent: &str| {
            row(&p, "k", agent, kind, 0.6, choice, true, crate::ladder::nudge::Stage::Shadow, t(0))
                .as_object()
                .unwrap()
                .clone()
        };
        let mut rows: Vec<_> = (0..29).map(|_| mk("stuck", Choice::Notify, "a/b")).collect();
        assert!(pass_target(&rows, &[], b"salt").unwrap_err().contains("29 of 30"));
        rows.push(mk("stuck", Choice::Notify, "a/b"));
        assert!(pass_target(&rows, &[], b"salt").unwrap_err().contains("shown-anyway"));
        rows.extend((0..30).map(|_| mk("finished", Choice::Explore, "a/b")));
        assert_eq!(pass_target(&rows, &[], b"salt"), Ok(()));
        let acted = json!({"team": "a", "agent": "b", "by": "you", "at": t(10).to_string()});
        assert!(pass_target(&rows, &[acted], b"salt").unwrap_err().contains("mattered"));
        rows.push(mk("asking", Choice::Quiet, "a/c"));
        assert!(pass_target(&rows, &[], b"salt").unwrap_err().contains("never-suppressed"));
    }

    #[test]
    fn tail_keys_are_progress_and_notify() {
        assert_eq!(kind_of("tail|a|2026-12-08T10:00"), "progress");
        assert!(score("progress", sureness("progress", None)) >= BAR);
        assert_eq!(cost("progress"), cost("stuck"));
    }
}
