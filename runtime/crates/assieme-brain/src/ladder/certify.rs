//! Step 3's decision rule: the stuck model's weights applied in Rust, and a threshold per agent kind certified with
//! Learn then Test on cross-fitted scores. Rows and reports hold counts, rates and intervals only.
use crate::ladder::stretches::Features;
use crate::prelude::*;
use serde_json::json;
use std::collections::BTreeMap as Map2;
use std::collections::HashMap;

pub const EPS: f64 = 0.1;
pub const DELTA: f64 = 0.1;
pub const APPROX: &str = "approximate: certified on cross-fitted scores";
const KINDS: [&str; 2] = ["claude", "codex"];

pub fn default_dir() -> PathBuf {
    crate::quiet::state_dir().join("ladder/stuck")
}

/// The logistic regression `weights.json` holds: p = sigmoid(((t(x) - mean) / scale) . coef + intercept),
/// with t(x) = ln(1 + max(x, 0)) and a non-finite x taken as 0.
#[derive(Debug)]
pub struct Weights {
    mean: Vec<f64>,
    scale: Vec<f64>,
    coef: Vec<f64>,
    intercept: f64,
}

fn floats(v: &Value, key: &str) -> Result<Vec<f64>, String> {
    let a = v.get(key).and_then(Value::as_array).ok_or(format!("{key} missing"))?;
    a.iter().map(|x| x.as_f64().ok_or(format!("{key} holds a non-number"))).collect()
}

impl Weights {
    pub fn load(path: &Path) -> Result<Weights, String> {
        let v: Value = read_json(path)?;
        let names: Vec<&str> =
            v["names"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
        if names != Features::NAMES {
            return Err(format!("{}: feature names differ from this build's", path.display()));
        }
        if v["transform"].as_str() != Some("log1p") {
            return Err(format!(
                "{}: these weights were trained without the log transform; retrain them",
                path.display()
            ));
        }
        let w = Weights {
            mean: floats(&v, "mean")?,
            scale: floats(&v, "scale")?,
            coef: floats(&v, "coef")?,
            intercept: v["intercept"].as_f64().ok_or("intercept missing")?,
        };
        let n = Features::NAMES.len();
        let all = [&w.mean, &w.scale, &w.coef];
        if all.iter().any(|v| v.iter().any(|x| !x.is_finite())) || !w.intercept.is_finite() {
            return Err(format!("{}: a weight is not a finite number", path.display()));
        }
        if w.scale.contains(&0.0) {
            return Err(format!("{}: a scale is zero", path.display()));
        }
        if [w.mean.len(), w.scale.len(), w.coef.len()].iter().any(|&l| l != n) {
            return Err(format!("{}: mean, scale and coef need {n} numbers each", path.display()));
        }
        Ok(w)
    }

    fn p_of(&self, x: &[f64]) -> f64 {
        let t = |v: f64| if v.is_finite() { v.max(0.0).ln_1p() } else { 0.0 };
        let z =
            self.intercept + (0..x.len()).map(|i| (t(x[i]) - self.mean[i]) / self.scale[i] * self.coef[i]).sum::<f64>();
        1.0 / (1.0 + (-z).exp())
    }

    pub fn p(&self, f: &Features) -> f64 {
        self.p_of(&f.values())
    }
}

pub(crate) fn read_json(path: &Path) -> Result<Value, String> {
    let s = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&s).map_err(|e| format!("{}: {e}", path.display()))
}

/// sha1 of a file's bytes, hex: names the weights a threshold was certified for.
pub fn file_hash(path: &Path) -> Result<String, String> {
    use sha1::{Digest, Sha1};
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(Sha1::digest(bytes).iter().map(|b| format!("{b:02x}")).collect())
}

pub(crate) fn write_private(path: &Path, text: &str) -> Result<(), String> {
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    let dir = path.parent().unwrap_or(Path::new("."));
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(path);
    let mut f =
        std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path).map_err(|e| e.to_string())?;
    std::io::Write::write_all(&mut f, text.as_bytes()).map_err(|e| e.to_string())
}

/// ln(i!) for i in 0..=n.
fn ln_fact(n: usize) -> Vec<f64> {
    std::iter::once(0.0)
        .chain((1..=n).scan(0.0, |s, i| {
            *s += (i as f64).ln();
            Some(*s)
        }))
        .collect()
}

/// P(X <= k) for X ~ Binomial(n, p), summed in log space.
fn binom_cdf(k: usize, n: usize, p: f64) -> f64 {
    let ln_fact = ln_fact(n);
    (0..=k.min(n))
        .map(|i| (ln_fact[n] - ln_fact[i] - ln_fact[n - i] + i as f64 * p.ln() + (n - i) as f64 * (1.0 - p).ln()).exp())
        .sum()
}

/// The one-sided Clopper-Pearson lower bound for a rate with `errors` in `n` at confidence 1 - `delta`: the p at which
/// seeing this many errors or more has probability `delta`.
pub fn lower_bound(errors: usize, n: usize, delta: f64) -> f64 {
    if n == 0 || errors == 0 {
        return 0.0;
    }
    let (mut lo, mut hi) = (0.0_f64, 1.0_f64);
    for _ in 0..100 {
        let mid = (lo + hi) / 2.0;
        // P(X >= errors) = 1 - P(X <= errors - 1), rising in p
        if 1.0 - binom_cdf(errors - 1, n, mid) < delta { lo = mid } else { hi = mid }
    }
    lo
}

/// One-sided exact (Fisher) p that arm 1's rate (`a` of `n1`) is below arm 2's (`b` of `n2`): the hypergeometric lower
/// tail P(X <= a) with the margins fixed.
pub fn fisher_less(a: usize, n1: usize, b: usize, n2: usize) -> f64 {
    let (n, k) = (n1 + n2, a + b);
    let ln_fact = ln_fact(n);
    let ln_choose = |n: usize, r: usize| ln_fact[n] - ln_fact[r] - ln_fact[n - r];
    let lo = k.saturating_sub(n2);
    (lo..=a.min(k)).map(|x| (ln_choose(n1, x) + ln_choose(n2, k - x) - ln_choose(n, k)).exp()).sum::<f64>().min(1.0)
}

/// The Wilson score interval of `k` in `n` at normal quantile `z`; (0, 1) when n is 0.
pub fn wilson(k: f64, n: f64, z: f64) -> (f64, f64) {
    if n <= 0.0 {
        return (0.0, 1.0);
    }
    let p = k / n;
    let d = 1.0 + z * z / n;
    let mid = (p + z * z / (2.0 * n)) / d;
    let half = z * (p * (1.0 - p) / n + z * z / (4.0 * n * n)).sqrt() / d;
    ((mid - half).max(0.0), (mid + half).min(1.0))
}

/// Newcombe's (hybrid Wilson score) lower bound for p1 - p2 at normal quantile `z`.
pub fn newcombe_lower(k1: f64, n1: f64, k2: f64, n2: f64, z: f64) -> f64 {
    let (p1, p2) = (k1 / n1.max(1.0), k2 / n2.max(1.0));
    let ((l1, _), (_, u2)) = (wilson(k1, n1, z), wilson(k2, n2, z));
    p1 - p2 - ((p1 - l1).powi(2) + (u2 - p2).powi(2)).sqrt()
}

/// The one-sided Clopper-Pearson upper bound for a rate with `errors` in `n` at confidence 1 - `delta`: the p at which
/// seeing this few errors has probability `delta`.
pub fn upper_bound(errors: usize, n: usize, delta: f64) -> f64 {
    if n == 0 || errors >= n {
        return 1.0;
    }
    let (mut lo, mut hi) = (0.0_f64, 1.0_f64);
    for _ in 0..100 {
        let mid = (lo + hi) / 2.0;
        if binom_cdf(errors, n, mid) > delta { lo = mid } else { hi = mid }
    }
    hi
}

/// Learn then Test over a fixed sequence, strict to loose (0.99 down to 0.50). A threshold with fewer acted cases than
/// `n_min` = ceil(ln delta / ln(1 - eps)) (22 at 0.1 and 0.1) cannot certify even with no error, so it is skipped, not
/// stopped at: the skip depends on the scores alone, so the sequence stays fixed. From the first threshold with enough
/// acted cases, the last one before the first whose wrong-action bound exceeds `eps`. `None` when none passes.
pub fn certify(cases: &[(f64, bool)], eps: f64, delta: f64) -> Option<f64> {
    let n_min = (delta.ln() / (1.0 - eps).ln()).ceil() as usize;
    let mut last = None;
    for pct in (50..=99).rev() {
        let lambda = pct as f64 / 100.0;
        let acted: Vec<_> = cases.iter().filter(|c| c.0 >= lambda).collect();
        if acted.len() < n_min {
            continue;
        }
        if upper_bound(acted.iter().filter(|c| c.1).count(), acted.len(), delta) > eps {
            break;
        }
        last = Some(lambda);
    }
    last
}

/// One settled, labelled stretch from `oof.jsonl`.
struct Row {
    session: String,
    kind: String,
    hours: f64,
    stuck: bool,
    final_group: bool,
    p: f64,
}

fn rows(dir: &Path) -> Result<Vec<Row>, String> {
    let path = dir.join("oof.jsonl");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut out = vec![];
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let v: Value = serde_json::from_str(line).map_err(|e| format!("{}: {e}", path.display()))?;
        let s = |k: &str| v[k].as_str().map(str::to_string);
        let (Some(session), Some(kind), Some(label), Some(group)) = (s("session"), s("kind"), s("label"), s("group"))
        else {
            continue;
        };
        out.push(Row {
            session,
            kind,
            hours: v["hours"].as_f64().unwrap_or(0.0),
            stuck: label == "stuck",
            final_group: group == "final",
            p: v["p"].as_f64().ok_or("p missing")?,
        });
    }
    Ok(out)
}

pub(crate) fn gate_passes(groups: &Value, kind: &str) -> bool {
    groups["gate"][kind]["passes"].as_bool().unwrap_or(false)
}

/// Replays `parity.json` through the weights and refuses a difference above 1e-6 (Python and Rust must agree).
fn check_parity(dir: &Path) -> Result<f64, String> {
    let w = Weights::load(&dir.join("weights.json"))?;
    let parity = read_json(&dir.join("parity.json"))?;
    let xs = parity["features"].as_array().ok_or("parity.json: features missing")?;
    let ps = floats(&parity, "p")?;
    if xs.len() != ps.len() {
        return Err("parity.json: features and p differ in length".into());
    }
    if xs.is_empty() {
        return Err("parity.json has no rows: not certifying".into());
    }
    let mut worst = 0.0_f64;
    for (x, p) in xs.iter().zip(&ps) {
        let x: Vec<f64> =
            x.as_array().ok_or("parity.json: bad row")?.iter().map(|v| v.as_f64().unwrap_or(f64::NAN)).collect();
        if x.len() != Features::NAMES.len() {
            return Err("parity.json: a row has the wrong length".into());
        }
        if x.iter().any(|v| !v.is_finite()) {
            return Err("parity.json: a feature is not a finite number: not certifying".into());
        }
        let d = (w.p_of(&x) - p).abs();
        if !d.is_finite() {
            return Err("parity.json: a probability is not a finite number: not certifying".into());
        }
        worst = worst.max(d);
    }
    if worst > 1e-6 {
        return Err(format!("Rust and Python probabilities differ by {worst:e}, more than 1e-6: not certifying"));
    }
    Ok(worst)
}

/// `ladder-stuck calibrate`: parity first, then a threshold per kind that passed the volume gate, certified on the
/// cross-fitted rows (never the `final` group); written to `threshold.json`.
pub fn calibrate(dir: &Path) -> Result<Value, String> {
    let parity = check_parity(dir)?;
    let groups = read_json(&dir.join("groups.json"))?;
    let all = rows(dir)?;
    let (mut lambdas, mut acted, mut sessions) = (Map::new(), Map::new(), Map::new());
    for kind in KINDS {
        let mine: Vec<&Row> = all.iter().filter(|r| r.kind == kind && !r.final_group).collect();
        let cases: Vec<(f64, bool)> = mine.iter().map(|r| (r.p, !r.stuck)).collect();
        let lambda = if gate_passes(&groups, kind) { certify(&cases, EPS, DELTA) } else { None };
        let n = lambda.map_or(0, |l| cases.iter().filter(|c| c.0 >= l).count());
        lambdas.insert(kind.to_string(), json!(lambda));
        acted.insert(kind.to_string(), json!(n));
        sessions.insert(
            kind.to_string(),
            json!(mine.iter().map(|r| &r.session).collect::<std::collections::HashSet<_>>().len()),
        );
    }
    let mut out = lambdas;
    let weights = dir.join("weights.json");
    out.extend([
        ("weights_trained".into(), read_json(&weights)?["trained"].clone()),
        ("weights".into(), json!(file_hash(&weights)?)),
        ("eps".into(), json!(EPS)),
        ("delta".into(), json!(DELTA)),
        ("acted".into(), acted.into()),
        ("sessions".into(), sessions.into()),
    ]);
    let out = Value::Object(out);
    write_private(&dir.join("threshold.json"), &serde_json::to_string_pretty(&out).unwrap_or_default())?;
    Ok(json!({"parity_max_difference": parity, "threshold": out, "note": APPROX}))
}

/// splitmix64: a fixed-seed generator, enough for resampling sessions.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

fn rate(a: usize, b: usize) -> Value {
    if b == 0 { Value::Null } else { json!(a as f64 / b as f64) }
}

/// Counts, rates and a by-session 95% bootstrap interval of the wrong-action rate, at `lambda`.
fn metrics(rows: &[&Row], lambda: Option<f64>) -> Value {
    let mut by_session: Map2<&str, Vec<&Row>> = Map2::new();
    rows.iter().for_each(|r| by_session.entry(&r.session).or_default().push(r));
    let hours: f64 = by_session.values().map(|v| v[0].hours).sum();
    let is_acted = |r: &Row| lambda.is_some_and(|l| r.p >= l);
    let count = |f: &dyn Fn(&Row) -> bool| rows.iter().filter(|r| f(r)).count();
    let (acted, wrong) = (count(&|r| is_acted(r)), count(&|r| is_acted(r) && !r.stuck));
    let (stuck, false_alarms) = (count(&|r| r.stuck), count(&|r| !r.stuck));
    let (stuck_sessions, false_sessions) = (
        rows.iter().filter(|r| r.stuck).map(|r| &r.session).collect::<std::collections::HashSet<_>>().len(),
        rows.iter().filter(|r| !r.stuck).map(|r| &r.session).collect::<std::collections::HashSet<_>>().len(),
    );
    // Per session: (acted, wrong), so a draw adds sessions up.
    let tally: Vec<(usize, usize)> = by_session
        .values()
        .map(|v| (v.iter().filter(|r| is_acted(r)).count(), v.iter().filter(|r| is_acted(r) && !r.stuck).count()))
        .collect();
    let mut rng = Rng(0x5EED);
    let mut draws: Vec<f64> = (0..1000)
        .filter_map(|_| {
            let (a, w) = (0..tally.len()).fold((0, 0), |s, _| {
                let t = tally[(rng.next() % tally.len() as u64) as usize];
                (s.0 + t.0, s.1 + t.1)
            });
            (a > 0).then(|| w as f64 / a as f64)
        })
        .collect();
    draws.sort_by(f64::total_cmp);
    let ci = if draws.is_empty() || tally.is_empty() {
        Value::Null
    } else {
        json!([
            draws[(draws.len() as f64 * 0.025) as usize],
            draws[((draws.len() as f64 * 0.975) as usize).min(draws.len() - 1)]
        ])
    };
    let per_hour = |n: usize| if hours > 0.0 { json!(n as f64 / hours) } else { Value::Null };
    json!({
        "stretches": rows.len(),
        "sessions": by_session.len(),
        "stuck_sessions": stuck_sessions,
        "false_alarm_sessions": false_sessions,
        "acted": acted,
        "wrong_action_rate": rate(wrong, acted),
        "wrong_action_interval_95_by_session": ci,
        "stuck_recall": rate(count(&|r| is_acted(r) && r.stuck), stuck),
        "acted_per_alarmed_agent_hour": per_hour(acted),
        "per_hour_note": "agent-hours of the sessions that hold a settled alarm, not of all sessions",
        "step2_alone": {
            "acted": rows.len(),
            "wrong_action_rate": rate(false_alarms, rows.len()),
            "acted_per_alarmed_agent_hour": per_hour(rows.len()),
        },
    })
}

/// `ladder-stuck report`: per kind, on the cross-fitted rows at the certified threshold, and again without the
/// largest session; then the frozen public `final` rows at the same threshold.
pub fn report(dir: &Path) -> Result<Value, String> {
    let threshold = read_json(&dir.join("threshold.json"))?;
    let all = rows(dir)?;
    let mut out = Map::new();
    for kind in KINDS {
        let lambda = threshold[kind].as_f64();
        let oof: Vec<&Row> = all.iter().filter(|r| r.kind == kind && !r.final_group).collect();
        let fin: Vec<&Row> = all.iter().filter(|r| r.kind == kind && r.final_group).collect();
        let mut sizes: HashMap<&str, usize> = HashMap::new();
        oof.iter().for_each(|r| *sizes.entry(&r.session).or_default() += 1);
        let largest = sizes.iter().max_by_key(|(s, n)| (**n, std::cmp::Reverse(**s))).map(|(s, _)| *s);
        let rest: Vec<&Row> = oof.iter().copied().filter(|r| Some(r.session.as_str()) != largest).collect();
        let mut finals = metrics(&fin, lambda);
        if finals["stuck_sessions"].as_u64() < Some(30) || finals["false_alarm_sessions"].as_u64() < Some(30) {
            finals["note"] = json!("frozen public check, too few sessions to certify");
        }
        out.insert(
            kind.to_string(),
            json!({
                "lambda": lambda,
                "lambda_note": if lambda.is_some() { APPROX } else { "none certified" },
                "cross_fitted": metrics(&oof, lambda),
                "without_largest_session": metrics(&rest, lambda),
                "final": finals,
            }),
        );
    }
    // the owner's Useful / Not useful answers, kept beside the stuck folder
    out.insert("marks".into(), crate::menubar::mark_counts(&dir.with_file_name("marks.jsonl")));
    Ok(Value::Object(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upper_bound_matches_known_values() {
        assert!(upper_bound(0, 22, 0.1) < 0.1);
        assert!(upper_bound(0, 21, 0.1) > 0.1);
        assert!((upper_bound(0, 22, 0.1) - (1.0 - 0.1_f64.powf(1.0 / 22.0))).abs() < 1e-9);
        assert_eq!(upper_bound(5, 5, 0.1), 1.0);
    }

    #[test]
    fn lower_bound_matches_known_values() {
        // one-sided Clopper-Pearson at delta 0.1: 3 of 22 stays below 0.1, 8 of 22 clears it
        assert!((lower_bound(3, 22, 0.1) - 0.051).abs() < 0.001, "{}", lower_bound(3, 22, 0.1));
        assert!((lower_bound(8, 22, 0.1) - 0.225).abs() < 0.001, "{}", lower_bound(8, 22, 0.1));
        assert_eq!(lower_bound(0, 22, 0.1), 0.0);
    }

    #[test]
    fn fisher_less_matches_a_known_value() {
        assert!((fisher_less(1, 10, 8, 10) - 0.0027).abs() < 0.0001, "{}", fisher_less(1, 10, 8, 10));
        assert!(fisher_less(8, 10, 1, 10) > 0.99);
    }

    #[test]
    fn certify_stops_at_the_first_failing_threshold() {
        // 22 right at 0.995 pass 0.99 to 0.96; 5 wrong at 0.955 fail 0.95; 0.50 would pass again but is not taken.
        let mut cases: Vec<(f64, bool)> = (0..22).map(|_| (0.995, false)).collect();
        cases.extend((0..5).map(|_| (0.955, true)));
        cases.extend((0..400).map(|_| (0.7, false)));
        assert_eq!(certify(&cases, 0.1, 0.1), Some(0.96));
    }

    #[test]
    fn no_certified_threshold_gives_none() {
        assert_eq!(certify(&[], 0.1, 0.1), None);
        assert_eq!(certify(&[(0.995, true); 3], 0.1, 0.1), None);
        assert_eq!(certify(&[(0.995, false); 21], 0.1, 0.1), None, "21 right is below the 22 needed");
    }

    #[test]
    fn leading_thresholds_with_too_few_acted_are_skipped_not_stopped_at() {
        // Nothing acts at 0.99, 100 right cases act from 0.9 down: the first testable lambda is 0.9, and all pass.
        assert_eq!(certify(&vec![(0.9, false); 100], 0.1, 0.1), Some(0.5));
        // 21 at 0.97 are skipped for 0.97 down to 0.91, then 100 at 0.9 make 0.9 testable: 15 wrong of 121 fail.
        let mut cases = vec![(0.97, false); 21];
        cases.extend(vec![(0.9, true); 15]);
        cases.extend(vec![(0.9, false); 85]);
        assert_eq!(certify(&cases, 0.1, 0.1), None);
        cases.truncate(21);
        cases.extend(vec![(0.9, false); 100]);
        assert_eq!(certify(&cases, 0.1, 0.1), Some(0.5));
    }

    #[test]
    fn parity_refuses_nan_empty_and_bad_weights() {
        let d = dir_with(SIGMOID_1);
        let n = Features::NAMES.len();
        let mut x: Vec<Value> = vec![json!(0.0); n];
        x[1] = Value::Null; // a NaN feature
        std::fs::write(d.path().join("parity.json"), json!({"features": [x], "p": [0.5]}).to_string()).unwrap();
        assert!(check_parity(d.path()).unwrap_err().contains("not a finite number"));
        // an infinite feature, written as the text a Python dump would produce
        let row =
            vec!["0.0"; n].into_iter().enumerate().map(|(i, v)| if i == 1 { "1e400" } else { v }).collect::<Vec<_>>();
        std::fs::write(d.path().join("parity.json"), format!(r#"{{"features": [[{}]], "p": [0.5]}}"#, row.join(",")))
            .unwrap();
        let err = check_parity(d.path()).unwrap_err();
        assert!(err.contains("number out of range"), "{err}"); // refused at parse, before any check of finiteness
        std::fs::write(d.path().join("parity.json"), json!({"features": [], "p": []}).to_string()).unwrap();
        assert!(check_parity(d.path()).unwrap_err().contains("no rows"));
        let mut scale = vec![1.0; n];
        scale[3] = 0.0;
        let w = json!({"names": Features::NAMES, "transform": "log1p", "mean": vec![0.0; n], "scale": scale, "coef": vec![0.0; n], "intercept": 0.0});
        std::fs::write(d.path().join("weights.json"), w.to_string()).unwrap();
        assert!(Weights::load(&d.path().join("weights.json")).unwrap_err().contains("zero"));
    }

    #[test]
    fn every_feature_name_maps_to_its_own_field() {
        let f = Features {
            repeat_same: 1.0,
            repeat_error: 2.0,
            alternating: 3.0,
            cusum_failures: 4.0,
            alarm_ratio: 5.0,
            steps_in_turn: 6.0,
            secs_in_turn: 7.0,
            steps_since_new_edit: 8.0,
            secs_since_new_edit: 9.0,
            secs_since_pass: 10.0,
            fails_last10: 11.0,
            distinct_inputs_last10: 12.0,
            same_input_run: 13.0,
            tokens_per_step_last10: 14.0,
            codex: 15.0,
            unproductive_tail: 16.0,
            edits_last10: 17.0,
            failing_repeats_last10: 18.0,
        };
        let v = serde_json::to_value(&f).unwrap();
        for (i, name) in Features::NAMES.iter().enumerate() {
            assert_eq!(v[name].as_f64(), Some(f.values()[i]), "{name}");
        }
    }

    fn dir_with(weights_p: f64) -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        let n = Features::NAMES.len();
        let mut coef = vec![0.0; n];
        coef[0] = 1.0;
        let mut scale = vec![1.0; n];
        scale[0] = 2.0;
        let w = json!({"names": Features::NAMES, "transform": "log1p", "mean": vec![0.0; n], "scale": scale, "coef": coef, "intercept": 0.0});
        std::fs::write(d.path().join("weights.json"), w.to_string()).unwrap();
        let mut x = vec![0.0; n];
        x[0] = std::f64::consts::E.powi(2) - 1.0; // ln(1 + x) = 2, z = 1
        std::fs::write(d.path().join("parity.json"), json!({"features": [x], "p": [weights_p]}).to_string()).unwrap();
        d
    }

    const SIGMOID_1: f64 = 0.7310585786300049;

    #[test]
    fn rust_probabilities_match_parity_json() {
        let d = dir_with(SIGMOID_1);
        assert!(check_parity(d.path()).unwrap() < 1e-12);
        let w = Weights::load(&d.path().join("weights.json")).unwrap();
        let f = Features { repeat_same: std::f64::consts::E.powi(2) - 1.0, ..Default::default() };
        assert!((w.p(&f) - SIGMOID_1).abs() < 1e-12);
    }

    #[test]
    fn weights_without_the_transform_are_refused() {
        let d = dir_with(SIGMOID_1);
        let path = d.path().join("weights.json");
        let mut w: Value = read_json(&path).unwrap();
        w.as_object_mut().unwrap().remove("transform");
        std::fs::write(&path, w.to_string()).unwrap();
        let e = Weights::load(&path).unwrap_err();
        assert!(e.ends_with("these weights were trained without the log transform; retrain them"), "{e}");
        w["transform"] = json!("none");
        std::fs::write(&path, w.to_string()).unwrap();
        assert!(Weights::load(&path).is_err());
    }

    #[test]
    fn negative_and_large_features_stay_finite() {
        let d = dir_with(SIGMOID_1);
        let w = Weights::load(&d.path().join("weights.json")).unwrap();
        // only feature 0 has weight (coef 1, scale 2): -3 -> 0, 1e12 -> ln(1e12 + 1), NaN -> 0
        let p = |v: f64| w.p(&Features { repeat_same: v, ..Default::default() });
        assert_eq!(p(-3.0), 0.5);
        assert_eq!(p(f64::NAN), 0.5);
        let want = 1.0 / (1.0 + (-(1e12_f64.ln_1p() / 2.0)).exp());
        assert!(p(1e12).is_finite() && (p(1e12) - want).abs() < 1e-12);
    }

    #[test]
    fn calibrate_refuses_above_1e6() {
        let d = dir_with(SIGMOID_1 + 1e-3);
        let e = calibrate(d.path()).unwrap_err();
        assert!(e.contains("1e-6"), "{e}");
        assert!(!d.path().join("threshold.json").exists());
        let names =
            json!({"names": ["x"], "transform": "log1p", "mean": [0], "scale": [1], "coef": [0], "intercept": 0});
        std::fs::write(d.path().join("weights.json"), names.to_string()).unwrap();
        assert!(Weights::load(&d.path().join("weights.json")).is_err());
    }

    fn row(session: &str, kind: &str, label: &str, group: &str, p: f64, hours: f64) -> String {
        json!({"session": session, "kind": kind, "at": 0, "hours": hours, "label": label, "group": group, "p": p})
            .to_string()
    }

    fn write_state(d: &tempfile::TempDir, oof: &[String], gate: Value) {
        std::fs::write(d.path().join("oof.jsonl"), oof.join("\n")).unwrap();
        std::fs::write(d.path().join("groups.json"), json!({"groups": {}, "gate": gate}).to_string()).unwrap();
    }

    #[test]
    fn calibrate_ignores_final_rows_and_gives_null_to_a_kind_that_failed_the_gate() {
        let d = dir_with(SIGMOID_1);
        let mut oof = vec![];
        for kind in KINDS {
            (0..30).for_each(|i| oof.push(row(&format!("{kind}{i}"), kind, "stuck", "0", 0.995, 1.0)));
            (0..5).for_each(|i| oof.push(row(&format!("{kind}f{i}"), kind, "false alarm", "1", 0.1, 1.0)));
            // Wrong actions in the frozen group must not count against the certified threshold.
            (0..10).for_each(|i| oof.push(row(&format!("{kind}z{i}"), kind, "false alarm", "final", 0.999, 1.0)));
        }
        write_state(&d, &oof, json!({"claude": {"passes": true}, "codex": {"passes": false}}));
        let out = calibrate(d.path()).unwrap();
        let t: Value =
            serde_json::from_str(&std::fs::read_to_string(d.path().join("threshold.json")).unwrap()).unwrap();
        assert_eq!(out["threshold"], t);
        assert_eq!(t["claude"], json!(0.5));
        assert_eq!(t["codex"], Value::Null);
        assert_eq!((t["eps"].as_f64(), t["delta"].as_f64()), (Some(0.1), Some(0.1)));
        assert_eq!(t["weights"], json!(file_hash(&d.path().join("weights.json")).unwrap()));
        assert!(t.get("weights_trained").is_some());
        assert_eq!(t["acted"], json!({"claude": 30, "codex": 0}));
        assert_eq!(t["sessions"], json!({"claude": 35, "codex": 35}));
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(d.path().join("threshold.json")).unwrap().permissions().mode() & 0o777, 0o600);
        // A kind missing from the gate counts as failing.
        write_state(&d, &oof, json!({"claude": {"passes": true}}));
        assert_eq!(calibrate(d.path()).unwrap()["threshold"]["codex"], Value::Null);
    }

    #[test]
    fn report_counts_sessions_beside_rows_and_leaves_the_largest_session_out() {
        let d = tempfile::tempdir().unwrap();
        let mut oof = vec![];
        (0..6).for_each(|_| oof.push(row("big", "claude", "false alarm", "0", 0.9, 4.0)));
        oof.push(row("b", "claude", "stuck", "1", 0.9, 1.0));
        oof.push(row("b", "claude", "false alarm", "1", 0.1, 1.0));
        oof.push(row("c", "claude", "stuck", "2", 0.2, 1.0));
        oof.push(row("c", "claude", "stuck", "2", 0.95, 1.0));
        oof.push(row("f", "claude", "stuck", "final", 0.95, 1.0));
        write_state(&d, &oof, json!({}));
        std::fs::write(d.path().join("threshold.json"), json!({"claude": 0.8, "codex": null}).to_string()).unwrap();
        let r = report(d.path()).unwrap();
        let c = &r["claude"]["cross_fitted"];
        assert_eq!((c["stretches"].as_u64(), c["sessions"].as_u64()), (Some(10), Some(3)));
        assert_eq!((c["acted"].as_u64(), c["wrong_action_rate"].as_f64()), (Some(8), Some(0.75)));
        assert_eq!(c["stuck_recall"].as_f64(), Some(2.0 / 3.0));
        assert!((c["acted_per_alarmed_agent_hour"].as_f64().unwrap() - 8.0 / 6.0).abs() < 1e-12);
        assert_eq!(c["step2_alone"]["wrong_action_rate"].as_f64(), Some(0.7));
        let l = &r["claude"]["without_largest_session"];
        assert_eq!((l["stretches"].as_u64(), l["sessions"].as_u64()), (Some(4), Some(2)));
        assert_eq!(l["wrong_action_rate"].as_f64(), Some(0.0));
        let f = &r["claude"]["final"];
        assert_eq!((f["stretches"].as_u64(), f["acted"].as_u64()), (Some(1), Some(1)));
        assert_eq!(f["note"], "frozen public check, too few sessions to certify");
        assert_eq!(r["claude"]["lambda_note"], APPROX);
        assert_eq!(r["codex"]["lambda_note"], "none certified");
        assert_eq!(r["codex"]["cross_fitted"]["acted"], 0);
    }

    #[test]
    fn report_counts_marks() {
        let d = tempfile::tempdir().unwrap();
        let (stuck, now) = (d.path().join("ladder/stuck"), jiff::Timestamp::now());
        std::fs::create_dir_all(&stuck).unwrap();
        std::fs::write(stuck.join("threshold.json"), json!({"claude": null, "codex": null}).to_string()).unwrap();
        std::fs::write(stuck.join("oof.jsonl"), "").unwrap();
        let file = d.path().join("ladder/marks.jsonl");
        for (key, useful) in [("a", true), ("b", true), ("c", false)] {
            let p = json!({"key": key, "kind": "progress", "useful": useful});
            crate::menubar::log_mark(&file, &p, now);
        }
        let r = report(&stuck).unwrap();
        assert_eq!(r["marks"], json!({"progress": {"useful": 2, "not_useful": 1}}));
    }
}
