//! The counting detectors, fed one event at a time. Every statistic advances per event, never per second, and every
//! alarm fires on a rising edge with hysteresis.
use super::blockers::Blocker;
use super::events::{Event, Kind, Outcome, Token};
use crate::adapters::secs;
use crate::detect;
use crate::prelude::*;
use std::collections::{BTreeSet, HashSet, VecDeque};

pub const REPEAT_SAME: usize = 4; // same action, same result
pub const REPEAT_ERROR: usize = 3; // same action ending in an error
pub const MONOLOGUE: usize = 3; // agent messages in a row, no call or prompt between
pub const ALTERNATE_LEN: usize = 6; // A,B,A,B,A,B action-result pairs, as OpenHands checks the last 6
pub const NOVELTY_WINDOW: usize = 20; // calls
pub const NOVELTY_LOW: f64 = 0.1; // fire at or below this share of new tokens
pub const NOVELTY_CLEAR: f64 = 0.25;
pub const CUSUM_FAIL_K: f64 = 0.3; // allowance per call on the failure indicator (0 or 1)
pub const CUSUM_TOKENS_K: f64 = 0.5; // allowance on (step tokens / running mean - 1)
pub const TOKENS_WARMUP: usize = 10; // steps before the token CUSUM runs
pub const CUSUM_H_MIN: f64 = 2.0; // bounds for a calibrated threshold
pub const CUSUM_H_MAX: f64 = 20.0;
pub const CUMULATIVE_MIN: i64 = 20_000; // bounds for the cumulative-token baseline, output tokens since the prompt
pub const CUMULATIVE_MAX: i64 = 400_000;
pub const BLOCKED_REPEAT: usize = 2; // calls ending in the same blocker class within a turn
pub const DETECTORS: [&str; 14] = [
    "repeat_same",
    "repeat_error",
    "monologue",
    "alternating",
    "novelty",
    "cusum_failures",
    "cusum_tokens",
    "cusum_tokens_repo",
    "cumulative_tokens",
    "today_loop",
    "blocked_permission",
    "blocked_credential",
    "blocked_network",
    "blocked_missing_tool",
];

/// A rising edge with hysteresis.
#[derive(Default)]
pub struct Edge {
    pub on: bool,
}

impl Edge {
    /// True only when the value reaches `fire` while off; off again once it is at or below `clear`.
    pub fn update(&mut self, value: f64, fire: f64, clear: f64) -> bool {
        if !self.on {
            self.on = value >= fire;
            return self.on;
        }
        self.on = value > clear;
        false
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Alarm {
    pub detector: &'static str,
    pub at: Timestamp,
    /// The first event of the stretch that fired.
    pub since: Timestamp,
    pub value: f64,
    pub threshold: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Thresholds {
    pub cusum_failures: f64,
    pub cusum_tokens: f64,
    pub cusum_tokens_repo: f64,
    pub cumulative: i64,
}

impl Default for Thresholds {
    fn default() -> Self {
        Thresholds { cusum_failures: 5.0, cusum_tokens: 5.0, cusum_tokens_repo: 5.0, cumulative: 100_000 }
    }
}

/// Trailing events that share a key.
struct Streak<K> {
    key: Option<K>,
    count: usize,
    since: Timestamp,
    edge: Edge,
}

impl<K> Default for Streak<K> {
    fn default() -> Self {
        Streak { key: None, count: 0, since: Timestamp::UNIX_EPOCH, edge: Edge::default() }
    }
}

impl<K: PartialEq> Streak<K> {
    /// One more event: `None` ends the streak. Gives the alarm when the count reaches `fire`.
    fn push(&mut self, detector: &'static str, key: Option<K>, at: Timestamp, fire: usize) -> Option<Alarm> {
        if key.is_none() || key != self.key {
            (self.count, self.since) = (0, at);
        }
        self.count += usize::from(key.is_some());
        self.key = key;
        let (value, threshold) = (self.count as f64, fire as f64);
        self.edge.update(value, threshold, 1.0).then_some(Alarm { detector, at, since: self.since, value, threshold })
    }
}

#[derive(Default)]
struct Cusum {
    sum: f64,
    /// The first event since the sum was last zero.
    since: Option<Timestamp>,
    edge: Edge,
}

impl Cusum {
    fn push(&mut self, detector: &'static str, step: f64, at: Timestamp, h: f64) -> Option<Alarm> {
        self.sum = (self.sum + step).max(0.0);
        self.since = (self.sum > 0.0).then(|| self.since.unwrap_or(at));
        let (since, value) = (self.since.unwrap_or(at), self.sum);
        self.edge.update(value, h, h / 2.0).then_some(Alarm { detector, at, since, value, threshold: h })
    }
}

/// One agent's counting state.
#[derive(Default)]
pub struct Counting {
    th: Thresholds,
    same: Streak<(Token, u64)>,
    error: Streak<(String, u64)>,
    monologue: Streak<()>,
    /// The last calls as (token, result), for the alternating pattern.
    pairs: VecDeque<(Timestamp, Token, u64)>,
    alternating: Edge,
    seen: HashSet<Token>,
    /// The last calls: (time, was its token new).
    fresh: VecDeque<(Timestamp, bool)>,
    novelty: Edge,
    failures: Cusum,
    step: i64,
    steps: usize,
    step_sum: i64,
    tokens: Cusum,
    /// The repository's normal tokens per step, when it has one.
    repo_mean: Option<f64>,
    repo_tokens: Cusum,
    /// Steps closed since `take_steps`.
    closed: Vec<i64>,
    cumulative: i64,
    cumulative_since: Option<Timestamp>,
    cumulative_edge: Edge,
    turn: Option<Timestamp>,
    /// Failed shell commands in the last `LOOP_WINDOW`, as `detect::loops` reads them.
    sigs: Vec<(Timestamp, String, Option<Timestamp>, String)>,
    looping: BTreeMap<String, Edge>,
    /// This turn's calls per blocker class: (count, the first one).
    blocked: BTreeMap<Blocker, (usize, Timestamp)>,
    /// Classes that fired this turn, and those among them that fired on a repeat.
    blocked_fired: BTreeSet<Blocker>,
    blocked_repeated: BTreeSet<Blocker>,
    /// Classes that fired on a repeat in the previous turn; they fire on their first call here.
    blocked_before: BTreeSet<Blocker>,
    /// Calls (tool, input hash) that met a network blocker this turn.
    network_calls: HashSet<(String, u64)>,
}

impl Counting {
    pub fn new(th: Thresholds) -> Counting {
        Counting { th, ..Counting::default() }
    }

    pub fn set_repo_mean(&mut self, mean: Option<f64>) {
        self.repo_mean = mean;
    }

    #[cfg(test)]
    pub(crate) fn repo_mean(&self) -> Option<f64> {
        self.repo_mean
    }

    /// The tokens of each step closed since the last call.
    pub fn take_steps(&mut self) -> Vec<i64> {
        std::mem::take(&mut self.closed)
    }

    pub fn push(&mut self, e: &Event) -> Vec<Alarm> {
        let mut out = vec![];
        match e.kind {
            Kind::Call => self.call(e, &mut out),
            Kind::Message => out.extend(self.monologue.push("monologue", Some(()), e.at, MONOLOGUE)),
            Kind::Prompt { .. } => {
                // a new turn: the streaks and the tokens since the prompt start over
                (self.same, self.error, self.monologue) = Default::default();
                self.pairs.clear();
                self.alternating = Edge::default();
                self.cumulative = 0;
                self.cumulative_since = Some(e.at);
                self.cumulative_edge = Edge::default();
                self.turn = Some(e.at);
                self.blocked.clear();
                self.blocked_fired.clear();
                self.network_calls.clear();
                self.blocked_before = std::mem::take(&mut self.blocked_repeated);
            }
            Kind::Usage => {
                self.step += e.tokens;
                self.cumulative += e.tokens;
                let since = *self.cumulative_since.get_or_insert(e.at);
                let (value, threshold) = (self.cumulative as f64, self.th.cumulative as f64);
                if self.cumulative_edge.update(value, threshold, 0.0) {
                    out.push(Alarm { detector: "cumulative_tokens", at: e.at, since, value, threshold });
                }
            }
            Kind::Stop | Kind::Compact => {}
        }
        out
    }

    fn call(&mut self, e: &Event, out: &mut Vec<Alarm>) {
        let at = e.at;
        let token = e.token();
        let failed = e.outcome == Outcome::Error;
        self.monologue.push("monologue", None, at, MONOLOGUE);
        out.extend(self.same.push("repeat_same", Some((token.clone(), e.result)), at, REPEAT_SAME));
        let error = failed.then(|| (e.tool.clone(), e.input));
        out.extend(self.error.push("repeat_error", error, at, REPEAT_ERROR));

        self.pairs.push_back((at, token.clone(), e.result));
        if self.pairs.len() > ALTERNATE_LEN {
            self.pairs.pop_front();
        }
        let pair = |i: usize| (&self.pairs[i].1, self.pairs[i].2);
        let alternates = self.pairs.len() == ALTERNATE_LEN
            && pair(0) != pair(1)
            && (2..ALTERNATE_LEN).all(|i| pair(i) == pair(i % 2));
        let value = f64::from(u8::from(alternates));
        if self.alternating.update(value, 1.0, 0.0) {
            out.push(Alarm { detector: "alternating", at, since: self.pairs[0].0, value, threshold: 1.0 });
        }

        let new = self.seen.insert(token);
        self.fresh.push_back((at, new));
        if self.fresh.len() > NOVELTY_WINDOW {
            self.fresh.pop_front();
        }
        if self.fresh.len() == NOVELTY_WINDOW {
            let share = self.fresh.iter().filter(|f| f.1).count() as f64 / NOVELTY_WINDOW as f64;
            let (value, threshold) = (1.0 - share, 1.0 - NOVELTY_LOW);
            if self.novelty.update(value, threshold, 1.0 - NOVELTY_CLEAR) {
                out.push(Alarm { detector: "novelty", at, since: self.fresh[0].0, value, threshold });
            }
        }

        let x = f64::from(u8::from(failed));
        out.extend(self.failures.push("cusum_failures", x - CUSUM_FAIL_K, at, self.th.cusum_failures));

        // each call closes a step
        if self.steps >= TOKENS_WARMUP && self.step_sum > 0 {
            let mean = self.step_sum as f64 / self.steps as f64;
            let x = self.step as f64 / mean - 1.0;
            out.extend(self.tokens.push("cusum_tokens", x - CUSUM_TOKENS_K, at, self.th.cusum_tokens));
        }
        // no warm-up: a known repository judges a new session from its first step
        if let Some(mean) = self.repo_mean.filter(|m| *m > 0.0) {
            let x = self.step as f64 / mean - 1.0;
            out.extend(self.repo_tokens.push("cusum_tokens_repo", x - CUSUM_TOKENS_K, at, self.th.cusum_tokens_repo));
        }
        self.steps += 1;
        self.step_sum += self.step;
        self.closed.push(self.step);
        self.step = 0;

        if let Some(b) = e.blocker {
            if b == Blocker::Network {
                self.network_calls.insert((e.tool.clone(), e.input));
            }
            self.blocked(b, at, out);
        } else if !failed && self.network_calls.contains(&(e.tool.clone(), e.input)) {
            // a network fault is often transient: the same call working again clears its count and its memory; another
            // command succeeding says nothing about the service, and a denial the agent routes around still needs the
            // person
            self.blocked.remove(&Blocker::Network);
            self.blocked_repeated.remove(&Blocker::Network);
        }
        if let Some(sig) = &e.sig {
            self.today(at, sig, out);
        }
    }

    /// The second call of a class in a turn fires, or the first when the class fired on a repeat in the turn before;
    /// once per class per turn.
    fn blocked(&mut self, b: Blocker, at: Timestamp, out: &mut Vec<Alarm>) {
        let entry = self.blocked.entry(b).or_insert((0, at));
        entry.0 += 1;
        let (count, since) = *entry;
        let again = count == 1 && self.blocked_before.contains(&b);
        if count >= BLOCKED_REPEAT {
            self.blocked_repeated.insert(b); // remembered even when the class already fired this turn
        }
        if (count >= BLOCKED_REPEAT || again) && self.blocked_fired.insert(b) {
            out.push(Alarm {
                detector: b.detector(),
                at,
                since,
                value: count as f64,
                threshold: BLOCKED_REPEAT as f64,
            });
        }
    }

    /// Today's rule, `detect::loops`, over the failures still inside its window.
    fn today(&mut self, at: Timestamp, sig: &str, out: &mut Vec<Alarm>) {
        self.sigs.push((at, sig.into(), self.turn, sig.into()));
        self.sigs.retain(|f| secs(at, f.0) <= detect::LOOP_WINDOW);
        let found = detect::loops(&self.sigs);
        for (name, edge) in &mut self.looping {
            if !found.iter().any(|f| f.0 == *name) {
                edge.on = false;
            }
        }
        for (name, times) in found {
            if self.looping.entry(name).or_default().update(1.0, 1.0, 0.0) {
                let (value, threshold) = (times.len() as f64, detect::LOOP_TOTAL as f64);
                out.push(Alarm { detector: "today_loop", at, since: times[0], value, threshold });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(t: i64) -> Timestamp {
        Timestamp::from_second(t).unwrap()
    }
    fn call(t: i64, tool: &str, input: u64, ok: bool, result: u64) -> Event {
        let outcome = if ok { Outcome::Ok } else { Outcome::Error };
        Event { tool: tool.into(), input, outcome, result, ..Event::new(at(t), Kind::Call) }
    }
    fn message(t: i64) -> Event {
        Event::new(at(t), Kind::Message)
    }
    fn prompt(t: i64) -> Event {
        Event::new(at(t), Kind::Prompt { person: true })
    }
    fn usage(t: i64, tokens: i64) -> Event {
        Event { tokens, ..Event::new(at(t), Kind::Usage) }
    }
    fn failed(t: i64, input: u64, sig: &str) -> Event {
        Event { sig: Some(sig.into()), ..call(t, "Bash", input, false, input) }
    }
    fn blocked_call(t: i64, b: Blocker) -> Event {
        Event { blocker: Some(b), ..call(t, "Bash", t as u64, false, 0) }
    }
    /// Every alarm of one detector, as (the event's index, since).
    fn fired(events: &[Event], detector: &str) -> Vec<(usize, Timestamp)> {
        let mut c = Counting::new(Thresholds::default());
        events
            .iter()
            .enumerate()
            .flat_map(|(i, e)| c.push(e).into_iter().map(move |a| (i, a)))
            .filter(|(_, a)| a.detector == detector)
            .map(|(i, a)| (i, a.since))
            .collect()
    }

    #[test]
    fn edge_fires_once_and_rearms_after_clearing() {
        let mut e = Edge::default();
        assert!(!e.update(3.0, 4.0, 1.0));
        assert!(e.update(4.0, 4.0, 1.0));
        assert!(!e.update(5.0, 4.0, 1.0));
        assert!(!e.update(1.0, 4.0, 1.0));
        assert!(e.update(4.0, 4.0, 1.0));
    }

    #[test]
    fn four_identical_calls_fire_repeat_same_once() {
        let events: Vec<_> = (0..6).map(|t| call(t, "Bash", 1, true, 2)).collect();
        assert_eq!(fired(&events, "repeat_same"), vec![(3, at(0))]);
        assert!(fired(&events, "repeat_error").is_empty());
    }

    #[test]
    fn three_same_errors_fire_repeat_error() {
        let events: Vec<_> = (0..4).map(|t| call(t, "Bash", 1, false, t as u64)).collect();
        assert_eq!(fired(&events, "repeat_error"), vec![(2, at(0))]);
        assert!(fired(&events, "repeat_same").is_empty());
    }

    #[test]
    fn a_prompt_breaks_the_streak() {
        let mut events: Vec<_> = (0..3).map(|t| call(t, "Bash", 1, true, 2)).collect();
        events.push(prompt(3));
        events.push(call(4, "Bash", 1, true, 2));
        assert!(fired(&events, "repeat_same").is_empty());
    }

    #[test]
    fn three_messages_fire_monologue() {
        let events: Vec<_> = (0..4).map(message).collect();
        assert_eq!(fired(&events, "monologue"), vec![(2, at(0))]);
        let broken = [message(0), message(1), call(2, "Read", 1, true, 1), message(3)];
        assert!(fired(&broken, "monologue").is_empty());
    }

    #[test]
    fn abab_ab_fires_alternating() {
        let run = |inputs: &[u64]| {
            let events: Vec<_> = inputs.iter().enumerate().map(|(t, &i)| call(t as i64, "Bash", i, true, i)).collect();
            fired(&events, "alternating")
        };
        assert_eq!(run(&[1, 2, 1, 2, 1, 2, 1]), vec![(5, at(0))]);
        assert!(run(&[1, 2, 1, 2, 1, 3]).is_empty());
        assert!(run(&[1, 1, 1, 1, 1, 1]).is_empty());
    }

    #[test]
    fn low_novelty_fires_after_a_full_window() {
        let cycling: Vec<_> = (0..25).map(|t| call(t, "Bash", t as u64 % 2, true, 0)).collect();
        assert_eq!(fired(&cycling, "novelty"), vec![(19, at(0))]);
        let distinct: Vec<_> = (0..25).map(|t| call(t, "Bash", t as u64, true, 0)).collect();
        assert!(fired(&distinct, "novelty").is_empty());
    }

    #[test]
    fn failure_cusum_fires_on_a_burst_not_on_a_steady_low_rate() {
        let mut events: Vec<_> = (0..100).map(|t| call(t, "Bash", t as u64, t % 10 != 0, 0)).collect();
        assert!(fired(&events, "cusum_failures").is_empty());
        events.extend((100..110).map(|t| call(t, "Bash", t as u64, false, 0)));
        // 0.7 a failure: the eighth in a row passes 5.0
        assert_eq!(fired(&events, "cusum_failures"), vec![(107, at(100))]);
    }

    #[test]
    fn token_cusum_waits_for_warmup_and_fires_on_a_jump() {
        let steps = |tokens: &[i64]| {
            let events: Vec<_> = tokens
                .iter()
                .enumerate()
                .flat_map(|(t, &n)| [usage(t as i64, n), call(t as i64, "Bash", t as u64, true, 0)])
                .collect();
            fired(&events, "cusum_tokens")
        };
        let early = [100, 100, 10_000, 100, 100];
        assert!(steps(&early).is_empty());
        let mut late = vec![100; TOKENS_WARMUP];
        late.push(1_000); // nine times the mean, less the allowance: 8.5
        assert_eq!(steps(&late), vec![(2 * TOKENS_WARMUP + 1, at(TOKENS_WARMUP as i64))]);
    }

    /// Usage then a call, one step each.
    fn steps_of(tokens: &[i64]) -> Vec<Event> {
        tokens
            .iter()
            .enumerate()
            .flat_map(|(t, &n)| [usage(t as i64, n), call(t as i64, "Bash", t as u64, true, 0)])
            .collect()
    }
    fn fired_with(c: &mut Counting, events: &[Event], detector: &str) -> Vec<usize> {
        let fires = |(i, e): (usize, &Event)| c.push(e).into_iter().any(|a| a.detector == detector).then_some(i);
        events.iter().enumerate().filter_map(fires).collect()
    }

    #[test]
    fn the_repository_cusum_runs_from_the_first_step_when_the_normal_is_known() {
        let events = steps_of(&[600; 4]);
        let mut c = Counting::new(Thresholds::default());
        c.set_repo_mean(Some(100.0));
        // 4.5 a step: the second passes 5.0
        assert_eq!(fired_with(&mut c, &events, "cusum_tokens_repo"), vec![3]);
        assert!(fired(&events, "cusum_tokens").is_empty());
    }

    #[test]
    fn no_repository_normal_no_repository_alarm() {
        let mut tokens = vec![100; TOKENS_WARMUP];
        tokens.extend([10_000; 5]);
        let events = steps_of(&tokens);
        assert!(fired(&events, "cusum_tokens_repo").is_empty());
        assert!(!fired(&events, "cusum_tokens").is_empty());
    }

    #[test]
    fn take_steps_returns_each_closed_step_once() {
        let mut c = Counting::new(Thresholds::default());
        for e in steps_of(&[5, 7]) {
            c.push(&e);
        }
        c.push(&usage(9, 11)); // still open
        assert_eq!(c.take_steps(), vec![5, 7]);
        assert!(c.take_steps().is_empty());
        c.push(&call(10, "Bash", 1, true, 0));
        assert_eq!(c.take_steps(), vec![11]);
    }

    #[test]
    fn cumulative_fires_and_resets_on_prompt() {
        let events = [prompt(0), usage(1, 60_000), usage(2, 60_000), usage(3, 1), prompt(4), usage(5, 120_000)];
        assert_eq!(fired(&events, "cumulative_tokens"), vec![(2, at(0)), (5, at(4))]);
    }

    #[test]
    fn today_loop_matches_detect_loops() {
        let close = [failed(0, 1, "a"), failed(60, 2, "a"), failed(120, 3, "a"), failed(180, 4, "a")];
        assert_eq!(fired(&close, "today_loop"), vec![(2, at(0))]);
        let apart = [failed(0, 1, "a"), failed(3 * 3600, 2, "a"), failed(6 * 3600, 3, "a")];
        assert!(fired(&apart, "today_loop").is_empty());
        // once the window empties, the same failure can fire again
        let again: Vec<_> = [0, 1, 2, 36_000, 36_001, 36_002].map(|t| failed(t, t as u64, "a")).into();
        assert_eq!(fired(&again, "today_loop"), vec![(2, at(0)), (5, at(36_000))]);
    }

    #[test]
    fn one_blocker_does_not_fire_and_a_second_of_its_class_does() {
        let events = [Blocker::Permission, Blocker::Network, Blocker::Permission]
            .iter()
            .enumerate()
            .map(|(t, b)| blocked_call(t as i64, *b))
            .collect::<Vec<_>>();
        assert_eq!(fired(&events, "blocked_permission"), vec![(2, at(0))]);
        assert!(fired(&events, "blocked_network").is_empty());
    }

    #[test]
    fn a_class_fires_once_per_turn() {
        let events: Vec<_> = (0..4).map(|t| blocked_call(t, Blocker::Credential)).collect();
        assert_eq!(fired(&events, "blocked_credential").len(), 1);
    }

    #[test]
    fn the_same_blocker_met_again_in_the_next_turn_fires_at_once() {
        let n = Blocker::Network;
        let events =
            [blocked_call(0, n), blocked_call(1, n), prompt(2), blocked_call(3, n), prompt(4), blocked_call(5, n)];
        assert_eq!(fired(&events, "blocked_network"), vec![(1, at(0)), (3, at(3))]);
    }

    #[test]
    fn a_class_that_repeats_after_firing_from_memory_is_remembered_again() {
        let n = Blocker::Network;
        let events = [
            blocked_call(0, n),
            blocked_call(1, n), // fires
            prompt(2),
            blocked_call(3, n), // fires from memory
            blocked_call(4, n), // repeats
            prompt(5),
            blocked_call(6, n), // fires from memory again
            prompt(7),
            call(8, "Bash", 8, true, 0),
            prompt(9),
            blocked_call(10, n),
        ];
        assert_eq!(fired(&events, "blocked_network"), vec![(1, at(0)), (3, at(3)), (6, at(6))]);
    }

    #[test]
    fn the_same_call_working_again_clears_a_network_blocker_only() {
        // the same command each time: input 7
        let same = |t: i64, b: Blocker| Event { input: 7, ..blocked_call(t, b) };
        let ok = call(1, "Bash", 7, true, 0);
        let network = [same(0, Blocker::Network), ok.clone(), same(2, Blocker::Network)];
        assert!(fired(&network, "blocked_network").is_empty());
        let permission = [same(0, Blocker::Permission), ok, same(2, Blocker::Permission)];
        assert_eq!(fired(&permission, "blocked_permission"), vec![(2, at(0))]);
        // its one-turn memory goes too
        let n = Blocker::Network;
        let remembered = [same(0, n), same(1, n), call(2, "Bash", 7, true, 0), prompt(3), same(4, n)];
        assert_eq!(fired(&remembered, "blocked_network"), vec![(1, at(0))]);
    }

    #[test]
    fn another_command_working_does_not_clear_a_network_blocker() {
        let same = |t: i64| Event { input: 7, ..blocked_call(t, Blocker::Network) };
        let events = [same(0), call(1, "Bash", 8, true, 0), same(2)];
        assert_eq!(fired(&events, "blocked_network"), vec![(2, at(0))]);
    }

    #[test]
    fn every_alarm_names_a_known_detector() {
        let mut c = Counting::new(Thresholds {
            cusum_failures: 2.0,
            cusum_tokens: 2.0,
            cusum_tokens_repo: 2.0,
            cumulative: 10,
        });
        let mut names = BTreeSet::new();
        let mut events: Vec<Event> = (0..30).map(|t| failed(t, t as u64 % 2, "a")).collect();
        events.extend((30..40).map(|t| failed(t, 9, "b")));
        events.extend((40..43).map(message));
        events.extend((43..60).flat_map(|t| [usage(t, if t < 55 { 10 } else { 900 }), call(t, "Bash", 7, true, 7)]));
        for e in &events {
            names.extend(c.push(e).into_iter().map(|a| a.detector));
        }
        assert!(names.iter().all(|n| DETECTORS.contains(n)));
        assert!(names.len() >= 7, "{names:?}");
    }
}
