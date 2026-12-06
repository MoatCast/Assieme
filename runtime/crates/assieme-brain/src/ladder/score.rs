//! The offline scorer: replays recorded logs through the counters, marks the false alarms the logs can show, and
//! compares step 2 with today's loop rule.
use super::counting::{CUMULATIVE_MAX, CUMULATIVE_MIN, CUSUM_H_MAX, CUSUM_H_MIN, Counting, DETECTORS, Thresholds};
use super::events::{self, Event, Kind, Outcome, Stream};
use super::evidence;
use super::repos::{Normals, repo_id, root};
use super::shadow::{self, Decision, SHADOW_MIN_DECISIONS};
use crate::adapters::{self, secs};
use crate::detect;
use crate::model::parse_ts;
use crate::prelude::*;
use serde_json::json;
use std::collections::{HashMap, HashSet};

pub const FALSE_ALARM_WINDOW: f64 = 600.0; // seconds: progress within this, with no prompt, makes an alarm false
pub const CUSUM_NEXT_EVENTS: usize = 10; // a failure-CUSUM alarm is false if the next 10 calls hold no failure
pub const CUSUM_ALPHA: f64 = 0.1; // at most 1 false alarm per 10 agent-hours per detector
pub const UNSCORED_SAMPLE: usize = 20; // unscored alarms per detector sent for the owner to label
pub const TEST_SHARE: f64 = 0.2; // newest sessions scored; older ones set the thresholds

/// The counting detectors and CUSUMs held against today's rule.
const STEP2: [&str; 7] =
    ["repeat_same", "repeat_error", "monologue", "alternating", "novelty", "cusum_failures", "cusum_tokens"];

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Score {
    False,
    Unscored,
    LabelledTrue,
    LabelledFalse,
}

/// What the agent's own log says about an alarm.
pub fn judge(d: &Decision, events: &[Event]) -> Score {
    let after = events.iter().filter(|e| e.at > d.at);
    match d.detector.as_str() {
        "test_evidence" => Score::Unscored, // a check, not an alarm
        "cusum_failures" => {
            let next: Vec<_> = after.filter(|e| e.kind == Kind::Call).take(CUSUM_NEXT_EVENTS).collect();
            // a log that ends sooner shows neither
            let clean = next.len() == CUSUM_NEXT_EVENTS && next.iter().all(|e| e.outcome == Outcome::Ok);
            if clean { Score::False } else { Score::Unscored }
        }
        _ => {
            let stretch: HashSet<&String> =
                events.iter().filter(|e| e.at >= d.since && e.at <= d.at).flat_map(|e| &e.edits).collect();
            let window: Vec<_> = after
                .take_while(|e| !matches!(e.kind, Kind::Prompt { .. }) && secs(e.at, d.at) <= FALSE_ALARM_WINDOW)
                .collect();
            let progress = window.iter().enumerate().any(|(i, e)| {
                let new_file = e.edits.iter().any(|f| !stretch.contains(f));
                let passed = e.test.as_ref().is_some_and(|t| t.passed)
                    && window[i + 1..].iter().all(|later| later.edits.is_empty());
                new_file || passed
            });
            if progress { Score::False } else { Score::Unscored }
        }
    }
}

/// The hours the agent was active: the gaps between its events, each capped at `detect::ACTIVE_GAP`.
pub fn agent_hours(events: &[Event]) -> f64 {
    events.windows(2).map(|w| secs(w[1].at, w[0].at).clamp(0.0, detect::ACTIVE_GAP)).sum::<f64>() / 3600.0
}

/// Each session's repository normal at its first event, from the steps every session of that repository closed
/// before it. Thresholds do not change it, so it is worked out once per log set. Offline ids use no salt, and each
/// folder is resolved by git once.
pub fn repo_means(streams: &[(String, Stream)]) -> HashMap<&str, f64> {
    let mut ids: HashMap<&str, String> = HashMap::new();
    let mut steps = vec![]; // (closed at, repository, tokens)
    let mut starts = vec![]; // (first event, agent, repository)
    for (agent, stream) in streams.iter().filter(|s| !s.1.events.is_empty()) {
        let Some(cwd) = stream.cwd.as_deref() else { continue };
        let id = ids.entry(cwd).or_insert_with(|| repo_id(&root(cwd), &[])).clone();
        let mut counting = Counting::default();
        for e in &stream.events {
            counting.push(e);
            steps.extend(counting.take_steps().into_iter().map(|t| (e.at, id.clone(), t)));
        }
        starts.push((stream.events[0].at, agent.as_str(), id));
    }
    steps.sort_by_key(|s| s.0);
    starts.sort_by_key(|s| s.0);
    let (mut normals, mut next, mut out) = (Normals::default(), 0, HashMap::new());
    for (start, agent, id) in starts {
        while let Some((_, repo, tokens)) = steps.get(next).filter(|s| s.0 < start) {
            normals.0.entry(repo.clone()).or_default().fold(*tokens);
            next += 1;
        }
        if let Some(mean) = normals.0.get(&id).and_then(|n| n.usable()) {
            out.insert(agent, mean);
        }
    }
    out
}

/// Every decision step 2 would have made on these logs, each session judged against the steps of its repository
/// closed before it started. Offline there is no working tree to hash.
pub fn replay(streams: &[(String, Stream)], th: &Thresholds) -> Vec<Decision> {
    replay_with(streams, th, &repo_means(streams))
}

/// `replay` with each session's repository normal given, from `repo_means` over these sessions or a larger set.
pub fn replay_with(streams: &[(String, Stream)], th: &Thresholds, means: &HashMap<&str, f64>) -> Vec<Decision> {
    let mut out = vec![];
    for (agent, stream) in streams {
        let mut counting = Counting::new(*th);
        counting.set_repo_mean(means.get(agent.as_str()).copied());
        let mut turn = 0; // where the current turn starts
        for (i, e) in stream.events.iter().enumerate() {
            if matches!(e.kind, Kind::Prompt { .. }) {
                turn = i;
            }
            out.extend(counting.push(e).iter().map(|a| Decision::from_alarm(agent, a, a.at)));
            if e.kind == Kind::Stop
                && let Some(verdict) = evidence::verdict(&stream.events[turn..=i])
            {
                out.push(Decision::from_verdict(agent, e.at, stream.events[turn].at, &verdict, e.at));
            }
        }
    }
    out
}

type Sessions<'a> = Vec<&'a (String, Stream)>;

/// The sessions with events, by their first one: the older ones, and the newest `TEST_SHARE`.
fn split(streams: &[(String, Stream)]) -> (Sessions<'_>, Sessions<'_>) {
    let mut sorted: Sessions = streams.iter().filter(|s| !s.1.events.is_empty()).collect();
    sorted.sort_by_key(|s| s.1.events[0].at);
    let newest = (sorted.len() as f64 * TEST_SHARE).ceil() as usize;
    let test = sorted.split_off(sorted.len() - newest);
    (sorted, test)
}

/// The smallest thresholds, within their bounds, that keep false alarms on the older sessions inside `CUSUM_ALPHA`.
pub fn calibrate(streams: &[(String, Stream)]) -> Thresholds {
    let old: Vec<(String, Stream)> = split(streams).0.into_iter().cloned().collect();
    let hours: f64 = old.iter().map(|s| agent_hours(&s.1.events)).sum();
    let mut th = Thresholds::default();
    if hours == 0.0 {
        return th;
    }
    let events: BTreeMap<&str, &[Event]> = old.iter().map(|s| (s.0.as_str(), s.1.events.as_slice())).collect();
    let means = repo_means(&old); // the older sessions only, once for every height tried
    let within = |th: &Thresholds, detector: &str| {
        let false_alarms = replay_with(&old, th, &means)
            .iter()
            .filter(|d| d.detector == detector && judge(d, events[d.agent.as_str()]) == Score::False)
            .count();
        false_alarms as f64 / hours <= CUSUM_ALPHA
    };
    // halves from CUSUM_H_MIN to CUSUM_H_MAX
    let mut heights = (0..).map(|i| CUSUM_H_MIN + f64::from(i) * 0.5).take_while(|h| *h <= CUSUM_H_MAX);
    th.cusum_failures = heights
        .clone()
        .find(|&h| within(&Thresholds { cusum_failures: h, ..th }, "cusum_failures"))
        .unwrap_or(CUSUM_H_MAX);
    th.cusum_tokens =
        heights.clone().find(|&h| within(&Thresholds { cusum_tokens: h, ..th }, "cusum_tokens")).unwrap_or(CUSUM_H_MAX);
    th.cusum_tokens_repo = heights
        .find(|&h| within(&Thresholds { cusum_tokens_repo: h, ..th }, "cusum_tokens_repo"))
        .unwrap_or(CUSUM_H_MAX);
    th.cumulative = (CUMULATIVE_MIN..=CUMULATIVE_MAX)
        .step_by(10_000)
        .find(|&c| within(&Thresholds { cumulative: c, ..th }, "cumulative_tokens"))
        .unwrap_or(CUMULATIVE_MAX);
    th
}

fn thresholds_json(th: &Thresholds) -> Value {
    json!({"cusum_failures": th.cusum_failures, "cusum_tokens": th.cusum_tokens,
           "cusum_tokens_repo": th.cusum_tokens_repo, "cumulative": th.cumulative})
}

/// The owner's label for a decision, if one matches it.
fn labelled(d: &Decision, labels: &[Value]) -> Option<Score> {
    let row = labels.iter().find(|l| {
        l["agent"] == d.agent.as_str() && l["detector"] == d.detector.as_str() && parse_ts(&l["at"]) == Some(d.at)
    })?;
    match row["label"].as_str()? {
        "true" => Some(Score::LabelledTrue),
        "false" => Some(Score::LabelledFalse),
        _ => None,
    }
}

/// (false alarms, true alarms, labelled ones) of a group of detectors, one alarm per agent and moment.
fn group(scored: &[(&Decision, Score)], detectors: &[&str]) -> (usize, usize, usize) {
    let mut moments: BTreeMap<(&str, Timestamp), Vec<Score>> = BTreeMap::new();
    for (d, score) in scored.iter().filter(|s| detectors.contains(&s.0.detector.as_str())) {
        moments.entry((&d.agent, d.at)).or_default().push(*score);
    }
    let (mut false_alarms, mut true_alarms, mut labels) = (0, 0, 0);
    for scores in moments.values() {
        let has = |s| scores.contains(&s);
        labels += usize::from(has(Score::LabelledTrue) || has(Score::LabelledFalse));
        if has(Score::LabelledTrue) {
            true_alarms += 1;
        } else if has(Score::False) || has(Score::LabelledFalse) {
            false_alarms += 1;
        }
    }
    (false_alarms, true_alarms, labels)
}

/// "pass" when the new detectors give no more false alarms than the baseline and at least as many true ones. Both
/// ran over the same hours, so the counts compare as the rates do.
fn compare(scored: &[(&Decision, Score)], new: &[&str], baseline: &str) -> &'static str {
    let (new, old) = (group(scored, new), group(scored, &[baseline]));
    if new.2 + old.2 == 0 {
        "cannot tell"
    } else if new.0 <= old.0 && new.1 >= old.1 {
        "pass"
    } else {
        "fail"
    }
}

/// The blocked alarms of all four classes, with the median of the calls the agent made after each, until the
/// person's next prompt or the end of its log (the mean of the two middle counts when there is an even number).
fn blocked(scored: &[(&Decision, Score)], events: &BTreeMap<&str, &[Event]>) -> Value {
    let of: Vec<_> = scored.iter().filter(|s| s.0.detector.starts_with("blocked_")).collect();
    let mut after: Vec<usize> = of
        .iter()
        .map(|s| {
            let log = events.get(s.0.agent.as_str()).copied().unwrap_or_default();
            let later = log.iter().filter(|e| e.at > s.0.at).take_while(|e| e.kind != Kind::Prompt { person: true });
            later.filter(|e| e.kind == Kind::Call).count()
        })
        .collect();
    after.sort_unstable();
    let median = match after.len() {
        0 => None,
        n if n % 2 == 1 => Some(after[n / 2] as f64),
        n => Some((after[n / 2 - 1] + after[n / 2]) as f64 / 2.0),
    };
    let count = |want: &[Score]| of.iter().filter(|s| want.contains(&s.1)).count();
    json!({"alarms": of.len(), "false": count(&[Score::False, Score::LabelledFalse]),
           "unscored": count(&[Score::Unscored]), "calls_after_alarm_median": median})
}

pub fn report(decisions: &[Decision], streams: &[(String, Stream)], labels: &[Value]) -> Value {
    let events: BTreeMap<&str, &[Event]> = streams.iter().map(|s| (s.0.as_str(), s.1.events.as_slice())).collect();
    let hours: f64 = streams.iter().map(|s| agent_hours(&s.1.events)).sum();
    let mut scored: Vec<(&Decision, Score)> = decisions
        .iter()
        .map(|d| {
            let seen = judge(d, events.get(d.agent.as_str()).copied().unwrap_or_default());
            let score = if seen == Score::Unscored { labelled(d, labels).unwrap_or(seen) } else { seen };
            (d, score)
        })
        .collect();
    scored.sort_by_key(|s| s.0.at);
    let (mut detectors, mut ready, mut sample) = (Map::new(), Map::new(), vec![]);
    for name in DETECTORS {
        let of: Vec<_> = scored.iter().filter(|s| s.0.detector == name).collect();
        let count = |want: &[Score]| of.iter().filter(|s| want.contains(&s.1)).count();
        let false_alarms = count(&[Score::False, Score::LabelledFalse]);
        detectors.insert(
            name.into(),
            json!({"alarms": of.len(), "false": false_alarms, "unscored": count(&[Score::Unscored]),
                   "true": count(&[Score::LabelledTrue]),
                   "false_per_agent_hour": (hours > 0.0).then(|| false_alarms as f64 / hours)}),
        );
        ready.insert(name.into(), json!(of.len() >= SHADOW_MIN_DECISIONS));
        let unscored: Vec<_> = of.iter().filter(|s| s.1 == Score::Unscored).collect();
        let every = unscored.len().div_ceil(UNSCORED_SAMPLE).max(1);
        sample.extend(
            unscored
                .iter()
                .step_by(every)
                .map(|s| json!({"agent": s.0.agent, "at": s.0.at.to_string(), "detector": name})),
        );
    }
    let verdicts: Vec<&str> = scored.iter().filter_map(|s| s.0.evidence["verdict"].as_str()).collect();
    let evidence: Map<String, Value> = ["ran: passed", "ran: failed", "not run", "cannot tell"]
        .map(|v| (v.to_string(), json!(verdicts.iter().filter(|x| **x == v).count())))
        .into_iter()
        .collect();
    ready.insert("test_evidence".into(), json!(verdicts.len() >= SHADOW_MIN_DECISIONS));
    json!({
        "agent_hours": hours,
        "detectors": detectors,
        "blocked": blocked(&scored, &events),
        "test_evidence": evidence,
        "shadow_ready": ready,
        "unscored_sample": sample,
        "pass": {
            "step2_vs_today": compare(&scored, &STEP2, "today_loop"),
            "cusum_tokens_vs_cumulative": compare(&scored, &["cusum_tokens"], "cumulative_tokens"),
            "cusum_tokens_repo_vs_cumulative": compare(&scored, &["cusum_tokens_repo"], "cumulative_tokens"),
        },
    })
}

/// `asm cli ladder-score`: the report on the newest sessions under these folders, or on a live shadow log.
pub fn run(claude: &Path, codex: &Path, log: Option<&Path>, labels: Option<&Path>) -> std::io::Result<Value> {
    let labels: Vec<Value> = match labels {
        Some(file) => adapters::try_rows(file)?.into_iter().map(Value::Object).collect(),
        None => vec![],
    };
    let mut streams = vec![];
    for (dir, source) in [(claude, "claude-code"), (codex, "codex")] {
        // replay sees what the live runner sees: no subagent logs, and no sessions the ladder staged itself
        for path in adapters::glob_deep(dir) {
            let rows = events::tail_rows(&path, source, None);
            if super::subagent_log(&path, &rows) {
                continue;
            }
            let stream = if source == "codex" { events::codex(&rows) } else { events::claude(&rows) };
            if log.is_none() && stream.cwd.as_deref().is_some_and(super::staged) {
                continue;
            }
            streams.push((path.to_string_lossy().into_owned(), stream));
        }
    }
    let (th, decisions, scored, without_normal) = match log {
        None => {
            let th = calibrate(&streams);
            let test: Vec<(String, Stream)> = split(&streams).1.into_iter().cloned().collect();
            // older sessions started first, so their steps count toward the scored sessions' normals
            let means = repo_means(&streams);
            let decisions = replay_with(&test, &th, &means);
            let without = test.iter().filter(|s| !s.1.events.is_empty() && !means.contains_key(s.0.as_str())).count();
            (th, decisions, test, Some(without))
        }
        Some(file) => {
            std::fs::metadata(file)?;
            let decisions = shadow::read(Some(file));
            // shortcut: the hours run from the log's oldest stretch; record the watched hours in the log if these
            // rates have to be exact
            let start = decisions.iter().map(|d| d.since).min();
            for (_, stream) in &mut streams {
                stream.events.retain(|e| start.is_some_and(|t| e.at >= t));
            }
            (Thresholds::default(), decisions, streams, None) // what the brain runs with
        }
    };
    let mut out = report(&decisions, &scored, &labels);
    out["thresholds"] = thresholds_json(&th);
    out["sessions"] = json!(scored.iter().filter(|s| !s.1.events.is_empty()).count());
    out["sessions_without_repo_normal"] = json!(without_normal);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ladder::events::{Outcome, TestRun};

    fn at(t: i64) -> Timestamp {
        Timestamp::from_second(t).unwrap()
    }
    fn call(t: i64, ok: bool) -> Event {
        let outcome = if ok { Outcome::Ok } else { Outcome::Error };
        Event { tool: "Bash".into(), input: t as u64, outcome, result: t as u64, ..Event::new(at(t), Kind::Call) }
    }
    fn edit(t: i64, file: &str) -> Event {
        Event { edits: vec![file.into()], ..call(t, true) }
    }
    fn prompt(t: i64) -> Event {
        Event::new(at(t), Kind::Prompt { person: true })
    }
    /// An alarm at 100 s on a stretch that began at 0 s.
    fn decision(detector: &str, t: i64) -> Decision {
        Decision {
            at: at(t),
            logged: at(t),
            agent: "a".into(),
            step: 2,
            detector: detector.into(),
            since: at(0),
            evidence: json!({}),
        }
    }
    fn stream(events: Vec<Event>) -> Stream {
        Stream { cwd: None, events }
    }

    #[test]
    fn loop_alarm_followed_by_a_new_edit_is_false() {
        let events = [edit(10, "a.rs"), call(100, false), edit(200, "b.rs")];
        assert_eq!(judge(&decision("repeat_error", 100), &events), Score::False);
    }

    #[test]
    fn loop_alarm_followed_by_a_prompt_is_unscored() {
        let events = [call(100, false), prompt(150), edit(200, "b.rs")];
        assert_eq!(judge(&decision("repeat_error", 100), &events), Score::Unscored);
    }

    #[test]
    fn editing_the_same_file_again_is_not_progress() {
        let events = [edit(10, "a.rs"), call(100, false), edit(200, "a.rs")];
        assert_eq!(judge(&decision("repeat_error", 100), &events), Score::Unscored);
    }

    #[test]
    fn a_passing_test_with_no_edit_after_it_is_progress() {
        let test = Event { test: Some(TestRun { passed: true, touches_edited: false }), ..call(200, true) };
        let d = decision("today_loop", 100);
        assert_eq!(judge(&d, &[call(100, false), test.clone()]), Score::False);
        assert_eq!(judge(&d, &[edit(10, "a.rs"), call(100, false), test, edit(300, "a.rs")]), Score::Unscored);
    }

    #[test]
    fn progress_after_ten_minutes_does_not_count() {
        let events = [call(100, false), edit(701, "b.rs")];
        assert_eq!(judge(&decision("novelty", 100), &events), Score::Unscored);
    }

    #[test]
    fn failure_cusum_with_ten_clean_calls_after_is_false() {
        let d = decision("cusum_failures", 100);
        let mut events: Vec<_> = (100..111).map(|t| call(t, t != 100)).collect();
        assert_eq!(judge(&d, &events), Score::False);
        events[10] = call(110, false);
        assert_eq!(judge(&d, &events), Score::Unscored);
        assert_eq!(judge(&d, &events[..5]), Score::Unscored); // the log ends before ten calls
    }

    #[test]
    fn agent_hours_caps_long_gaps() {
        let events = [call(0, true), call(600, true), call(600 + 3 * 3600, true)];
        assert!((agent_hours(&events) - (600.0 + detect::ACTIVE_GAP) / 3600.0).abs() < 1e-9);
    }

    /// An hour of bursts of three, four and five failures, each followed by clean calls.
    fn bursts(start: i64) -> Stream {
        stream((0..250).map(|i| call(start + i * 15, i % 25 >= 3 + i / 25 % 3)).collect())
    }

    #[test]
    fn calibrate_raises_h_until_the_budget_holds() {
        let streams: Vec<_> = (0..5).map(|i| (format!("s{i}"), bursts(i * 10_000))).collect();
        let th = calibrate(&streams);
        // a burst's last failure reaches 2.1, 2.8 or 3.5: each height below those has a false alarm on one of them
        assert!(th.cusum_failures >= 4.0 && th.cusum_failures <= CUSUM_H_MAX);
        assert_eq!(calibrate(&[]), Thresholds::default());
    }

    #[test]
    fn newest_sessions_are_the_test_set() {
        let streams: Vec<_> = [3, 1, 4, 0, 2].map(|i| (format!("s{i}"), stream(vec![call(i * 100, true)]))).into();
        let (old, new) = split(&streams);
        assert_eq!(old.len(), 4);
        assert_eq!(new.iter().map(|s| s.0.as_str()).collect::<Vec<_>>(), ["s4"]);
    }

    #[test]
    fn replay_gives_alarms_and_verdicts() {
        let mut events = vec![prompt(0)];
        events.extend((1..4).map(|t| call(t, false)));
        events.extend([edit(4, "a.rs"), Event::new(at(5), Kind::Stop)]);
        let found = replay(&[("a".into(), stream(events))], &Thresholds::default());
        assert!(found.iter().any(|d| d.detector == "test_evidence" && d.evidence["verdict"] == "not run"));
        assert!(found.iter().all(|d| d.agent == "a" && d.step == 2));
    }

    /// One session in one folder: a usage and a call per step, from `start` seconds.
    fn session(start: i64, tokens: i64, steps: i64) -> Stream {
        let usage = |t| Event { tokens, ..Event::new(at(t), Kind::Usage) };
        let events = (0..steps).flat_map(|i| [usage(start + 2 * i), call(start + 2 * i + 1, true)]).collect();
        Stream { cwd: Some("/no/such/folder".into()), events }
    }

    #[test]
    fn replay_uses_only_earlier_sessions_for_the_repository_normal() {
        let third = ("c".to_string(), session(20_000, 600, 20));
        // given out of order: replay goes by first event
        let streams = [third.clone(), ("b".into(), session(10_000, 100, 60)), ("a".into(), session(0, 100, 60))];
        let repo = |d: &&Decision| d.detector == "cusum_tokens_repo";
        let found = replay(&streams, &Thresholds::default());
        assert!(!found.is_empty() && found.iter().filter(repo).all(|d| d.agent == "c"), "{found:?}");
        assert!(found.iter().any(|d| repo(&d)));
        assert!(!replay(&[third], &Thresholds::default()).iter().any(|d| repo(&d)));
    }

    #[test]
    fn an_overlapping_session_is_judged_only_by_steps_closed_before_it_starts() {
        // a's 60 steps run to 120 s; b starts at 60 s, when a has closed 30 steps, too few for a normal
        let a = ("a".to_string(), session(0, 100, 60));
        let b = ("b".to_string(), session(60, 600, 20));
        let c = ("c".to_string(), session(1_000, 600, 20));
        let streams = [a.clone(), b.clone(), c];
        let means = repo_means(&streams);
        // c follows both: 60 steps at 100 and 20 at 600
        assert_eq!((means.get("b"), means.get("c")), (None, Some(&225.0)));
        let found = replay(&streams, &Thresholds::default());
        let repo: Vec<_> = found.iter().filter(|d| d.detector == "cusum_tokens_repo").map(|d| &d.agent).collect();
        assert!(!repo.is_empty() && repo.iter().all(|a| *a == "c"), "{repo:?}");
        // the same holds with b given first and a alone after b's start
        assert!(replay_with(&[b, a], &Thresholds::default(), &means).iter().all(|d| d.detector != "cusum_tokens_repo"));
    }

    #[test]
    fn the_scored_sessions_take_their_normal_from_older_ones() {
        let mut all: Vec<_> = (0..4).map(|i| (format!("s{i}"), session(i * 1_000, 100, 60))).collect();
        all.push(("new".into(), session(10_000, 600, 20)));
        let (_, test) = split(&all);
        let means = repo_means(&all);
        let scored: Vec<_> = test.into_iter().cloned().collect();
        assert!(replay_with(&scored, &Thresholds::default(), &means).iter().any(|d| d.detector == "cusum_tokens_repo"));
    }

    /// Two alarms of step 2 and two of today's rule, an hour apart, with no events that would score them.
    fn compared() -> (Vec<Decision>, Vec<(String, Stream)>) {
        let decisions = vec![
            decision("repeat_same", 100),
            decision("monologue", 200),
            decision("today_loop", 300),
            decision("today_loop", 400),
        ];
        (decisions, vec![("a".into(), stream(vec![call(0, true), call(1000, true)]))])
    }
    fn label(t: i64, detector: &str, label: &str) -> Value {
        json!({"agent": "a", "at": at(t).to_string(), "detector": detector, "label": label})
    }

    #[test]
    fn report_without_labels_cannot_tell() {
        let (decisions, streams) = compared();
        let r = report(&decisions, &streams, &[]);
        assert_eq!(r["pass"]["step2_vs_today"], "cannot tell");
        assert_eq!(r["pass"]["cusum_tokens_vs_cumulative"], "cannot tell");
        assert_eq!(r["pass"]["cusum_tokens_repo_vs_cumulative"], "cannot tell");
        assert_eq!(r["detectors"]["repeat_same"]["unscored"], 1);
        assert_eq!(r["shadow_ready"]["repeat_same"], false);
        assert_eq!(r["test_evidence"]["not run"], 0);
        assert!(DETECTORS.iter().all(|d| r["detectors"][*d].is_object()));
    }

    #[test]
    fn report_with_labels_compares_with_today() {
        let (decisions, streams) = compared();
        let labels = [
            label(100, "repeat_same", "true"),
            label(200, "monologue", "true"),
            label(300, "today_loop", "true"),
            label(400, "today_loop", "false"),
        ];
        let r = report(&decisions, &streams, &labels);
        assert_eq!(r["pass"]["step2_vs_today"], "pass");
        assert_eq!(r["detectors"]["today_loop"]["true"], 1);
        assert_eq!(r["detectors"]["today_loop"]["false"], 1);
        let worse = [label(100, "repeat_same", "false"), label(300, "today_loop", "true")];
        assert_eq!(report(&decisions, &streams, &worse)["pass"]["step2_vs_today"], "fail");
    }

    #[test]
    fn the_report_counts_blocked_alarms_and_the_calls_after_them() {
        let mut events = vec![call(100, false)];
        events.extend((101..106).map(|t| call(t, true)));
        events.extend([prompt(106), call(107, true)]);
        let streams = [("a".to_string(), stream(events))];
        let r = report(&[decision("blocked_permission", 100)], &streams, &[]);
        assert_eq!(r["blocked"]["alarms"], 1);
        assert_eq!(r["blocked"]["unscored"], 1);
        assert_eq!(r["blocked"]["calls_after_alarm_median"], 5.0);
        assert_eq!(r["detectors"]["blocked_permission"]["alarms"], 1);
        // progress within the window, with no prompt, makes it false
        let progressed = [("a".to_string(), stream(vec![call(100, false), edit(200, "b.rs")]))];
        let r = report(&[decision("blocked_network", 100)], &progressed, &[]);
        assert_eq!(
            (r["blocked"]["false"].as_u64(), r["blocked"]["calls_after_alarm_median"].as_f64()),
            (Some(1), Some(1.0))
        );
        assert!(report(&[], &streams, &[])["blocked"]["calls_after_alarm_median"].is_null());
    }

    #[test]
    fn run_scores_the_newest_sessions_or_a_shadow_log() {
        let tmp = tempfile::tempdir().unwrap();
        let (claude, none) = (tmp.path().join("claude"), tmp.path().join("codex"));
        std::fs::create_dir_all(claude.join("p")).unwrap();
        let transcript = claude.join("p/a.jsonl");
        let row = json!({"type": "user", "timestamp": at(100).to_string(), "message": {"content": "go"}});
        std::fs::write(&transcript, format!("{row}\n")).unwrap();
        let replayed = run(&claude, &none, None, None).unwrap();
        assert_eq!((&replayed["sessions"], &replayed["sessions_without_repo_normal"]), (&json!(1), &json!(1)));
        let log = tmp.path().join("shadow.jsonl");
        let mut d = decision("monologue", 100);
        d.agent = transcript.to_string_lossy().into_owned();
        assert!(shadow::record(&d, Some(&log)));
        let scored = run(&claude, &none, Some(&log), None).unwrap();
        assert_eq!(scored["detectors"]["monologue"]["alarms"], 1);
        assert!(scored["sessions_without_repo_normal"].is_null()); // the brain's own normals are not replayed
        assert!(run(&claude, &none, Some(&tmp.path().join("missing")), None).is_err());
        assert!(run(&claude, &none, None, Some(&tmp.path().join("missing"))).is_err());
    }

    #[test]
    fn replay_leaves_out_staged_sessions_and_subagent_logs() {
        let tmp = tempfile::tempdir().unwrap();
        let (claude, none) = (tmp.path().join("claude"), tmp.path().join("codex"));
        let write = |name: &str, cwd: &str| {
            let path = claude.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let row =
                json!({"type": "user", "timestamp": at(100).to_string(), "cwd": cwd, "message": {"content": "go"}});
            std::fs::write(&path, format!("{row}\n")).unwrap();
        };
        write("p/a/subagents/agent-x.jsonl", "/w");
        write("q/b.jsonl", &format!("{}/.local/share/assieme-dev/staged/stuck-tool/repo", crate::rules::home()));
        std::fs::create_dir_all(&none).unwrap();
        let spawned = [
            json!({"type": "session_meta", "timestamp": at(100).to_string(), "payload": {"cwd": "/w",
                   "source": {"subagent": {"thread_spawn": {"parent_thread_id": "t1"}}}}}),
            json!({"type": "response_item", "timestamp": at(100).to_string(),
                   "payload": {"type": "message", "role": "user", "content": [{"type": "input_text", "text": "go"}]}}),
        ];
        std::fs::write(none.join("rollout-x.jsonl"), spawned.map(|r| r.to_string()).join("\n")).unwrap();
        assert_eq!(run(&claude, &none, None, None).unwrap()["sessions"], 0);
        write("p/a.jsonl", "/w");
        assert_eq!(run(&claude, &none, None, None).unwrap()["sessions"], 1);
    }

    #[test]
    fn unscored_sample_is_capped_per_detector() {
        let decisions: Vec<_> = (0..50).map(|t| decision("novelty", t)).collect();
        let r = report(&decisions, &[], &[]);
        let sample = r["unscored_sample"].as_array().unwrap();
        assert!(sample.len() <= UNSCORED_SAMPLE && sample.len() > UNSCORED_SAMPLE / 2);
        assert_eq!(r["shadow_ready"]["novelty"], true);
    }
}
