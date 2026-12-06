//! The reviewer's admission test. A source answers on public finished work whose outcome its commit record settles
//! (SWE-chat sessions in the frozen set's test pool only), and is admitted when nearly every answer is valid. The
//! precision of its flags against the commit record is stored for the floor; it never admits or refuses a source.
use super::closeout::{self, Answer, Bundle, Plan};
use super::sources::{self, Source};
use super::{claude, net};
use crate::adapters::{self, get, get_str, get_true, id_of};
use crate::ladder::window::{self, What};
use crate::ladder::{events, evidence};
use crate::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::time::Duration;

pub const EXAMPLES_PER_LABEL: usize = 20;
/// Share of the drawn examples that must get a valid answer: 57 of 60, 53 of 55.
pub const VALID_SHARE: f64 = 0.95;
pub const FLOOR_LOWER_BOUND: f64 = 0.60; // finished-work notes, for row H
pub const FLOOR_MIN_FLAGS: usize = 20;
/// The commit record's outcomes, as `ladder.py swe-chat-outcomes` writes them.
pub const LABELS: [&str; 3] = ["as_is", "changed", "not_committed"];
const EXAMPLES_FILE: &str = "reviewer-examples.jsonl";
const ADMISSION_FILE: &str = "reviewer-admission.json";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Admission {
    pub source: Source,
    pub model: String,
    /// What the source says about its model: `/v1/models`' entry, or Claude's model and effort.
    pub models_meta: String,
    /// `closeout::prompt_hash()` when the test ran.
    pub prompt: String,
    pub versions: Vec<String>,
    pub n: usize,
    pub valid: usize,
    /// Answers of likely_wrong or likely_unfinished.
    pub flags: usize,
    /// Flags on work a person changed or never committed.
    pub correct: usize,
    pub precision: Option<f64>,
    /// The 95% Clopper-Pearson lower bound of the precision.
    pub lower: Option<f64>,
    pub passed: bool,
    pub floor_lower_bound: f64,
    pub floor_min_flags: usize,
    pub floor_met: bool,
    #[serde(with = "timestamp")]
    pub at: Timestamp,
}

mod timestamp {
    use jiff::Timestamp;
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    pub fn serialize<S: Serializer>(at: &Timestamp, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(at)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Timestamp, D::Error> {
        String::deserialize(d)?.parse().map_err(D::Error::custom)
    }
}

/// The text a bundle takes from a transcript, by row: prompts, the agent's messages, and calls with their results.
#[derive(Default)]
struct Raw {
    prompts: BTreeMap<usize, String>,
    says: Vec<(usize, String)>,
    calls: Vec<Call>,
}

struct Call {
    row: usize,
    /// What an edit call changes; None for any other call.
    change: Option<String>,
    command: String,
    /// The output, and whether the call failed.
    result: Option<(String, bool)>,
}

impl Call {
    fn edited(&self) -> bool {
        self.change.is_some() && self.result.as_ref().is_some_and(|(_, failed)| !failed)
    }
}

/// A Claude Code edit's input as changed lines under the file's name.
fn change(tool: &str, input: &Value) -> String {
    let file = input["file_path"].as_str().or(input["notebook_path"].as_str()).unwrap_or("");
    let mut out = format!("*** {tool} {file}\n");
    let mut lines = |v: &Value| {
        for (key, mark) in [("old_string", '-'), ("new_string", '+'), ("content", '+'), ("new_source", '+')] {
            for line in v[key].as_str().unwrap_or("").lines() {
                out.extend([mark.to_string(), line.into(), "\n".into()]);
            }
        }
    };
    lines(input);
    input["edits"].as_array().into_iter().flatten().for_each(lines);
    out
}

fn raw(rows: &[Map<String, Value>]) -> Raw {
    let (mut r, mut open, mut seen) = (Raw::default(), BTreeMap::<String, usize>::new(), BTreeSet::new());
    for (i, o) in rows.iter().enumerate() {
        // a resumed Claude Code session repeats its earlier rows
        if o.get("uuid").and_then(Value::as_str).is_some_and(|u| !seen.insert(u)) {
            continue;
        }
        let mut result = |id: String, out: String, failed: bool| {
            if let Some(&c) = open.get(&id) {
                r.calls[c].result = Some((out, failed));
            }
        };
        if let Some(Value::Object(p)) = o.get("payload") {
            let p = Some(p);
            match get_str(p, "type") {
                Some("message") => {
                    let text = adapters::joined(get(p, "content"), "\n").unwrap_or_default();
                    match get_str(p, "role") {
                        Some("user") => drop(r.prompts.insert(i, text)),
                        Some("assistant") => r.says.push((i, text)),
                        _ => {}
                    }
                }
                Some("function_call" | "custom_tool_call") => {
                    let command = p.and_then(|p| adapters::codex_command(p).ok()).unwrap_or_default();
                    let patch = get_str(p, "name") == Some("apply_patch") || command.contains("apply_patch");
                    open.insert(id_of(get(p, "call_id")), r.calls.len());
                    r.calls.push(Call { row: i, change: patch.then(|| command.clone()), command, result: None });
                }
                Some("function_call_output" | "custom_tool_call_output") => {
                    let out = adapters::output_text(get(p, "output")).unwrap_or_default();
                    let failed = crate::detect::codex_failed(&out);
                    result(id_of(get(p, "call_id")), out, failed);
                }
                _ => {}
            }
            continue;
        }
        let msg = o.get("message").and_then(Value::as_object);
        let content = get(msg, "content");
        let blocks = content.and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_object);
        match get_str(Some(o), "type") {
            Some("assistant") => {
                for b in blocks {
                    let b = Some(b);
                    match get_str(b, "type") {
                        Some("text") => r.says.push((i, get_str(b, "text").unwrap_or("").into())),
                        Some("tool_use") => {
                            let tool = get_str(b, "name").unwrap_or("");
                            let input = get(b, "input").cloned().unwrap_or_default();
                            let edit = matches!(tool, "Edit" | "Write" | "MultiEdit" | "NotebookEdit");
                            let command = if tool == "Bash" { input["command"].as_str().unwrap_or("") } else { "" };
                            open.insert(id_of(get(b, "id")), r.calls.len());
                            let change = edit.then(|| change(tool, &input));
                            r.calls.push(Call { row: i, change, command: command.into(), result: None });
                        }
                        _ => {}
                    }
                }
            }
            Some("user") => {
                if let Some(text) = content.and_then(adapters::text_of) {
                    r.prompts.insert(i, text);
                }
                for b in blocks.filter(|b| get_str(Some(b), "type") == Some("tool_result")) {
                    let out = match b.get("content") {
                        Some(Value::String(s)) => s.clone(),
                        Some(Value::Array(a)) => adapters::texts(a, "\n", false).ok().flatten().unwrap_or_default(),
                        _ => String::new(),
                    };
                    result(id_of(b.get("tool_use_id")), out, get_true(Some(b), "is_error"));
                }
            }
            _ => {}
        }
    }
    r
}

fn runs_tests(command: &str) -> bool {
    let commands = crate::detect::commands_of(Some(command));
    commands.iter().any(|c| crate::detect::heavy_runs(c, &[]).iter().any(|run| run.0 == "test"))
}

/// The session's last turn that edited files and ended: its evidence, its last test after the last edit, its task
/// and closing message, and every edit of the session up to its end. None when it has no such turn.
pub(crate) fn bundle(rows: &[Map<String, Value>], source: &str) -> Option<Bundle> {
    let steps = window::steps(rows);
    let raw = raw(rows);
    let in_turn = |row: usize, (start, end): (usize, usize)| row > start && row <= end;
    let turn = steps.iter().filter(|s| s.what == What::End).rev().find_map(|end| {
        let prompts = steps.iter().filter(|s| s.what == What::Prompt && s.row < end.row);
        let turn = (prompts.map(|s| s.row).next_back().unwrap_or(0), end.row);
        raw.calls.iter().any(|c| in_turn(c.row, turn) && c.edited()).then_some(turn)
    })?;
    let stream = if source == "codex" { events::codex(&rows[..=turn.1]) } else { events::claude(&rows[..=turn.1]) };
    let evidence = evidence::verdict(&stream.events)?;
    let calls: Vec<&Call> = raw.calls.iter().filter(|c| in_turn(c.row, turn)).collect();
    let last_edit = calls.iter().rposition(|c| c.edited())?;
    let test = calls[last_edit + 1..].iter().rev().find(|c| c.result.is_some() && runs_tests(&c.command));
    let (command, output) = test.map_or(("", ""), |c| (c.command.as_str(), c.result.as_ref().map_or("", |r| &r.0)));
    let edits = raw.calls.iter().filter(|c| c.row <= turn.1 && c.edited());
    let account = raw.says.iter().rev().find(|(row, text)| in_turn(*row, turn) && !text.trim().is_empty());
    let scrub = window::scrub_secrets;
    Some(Bundle {
        evidence: Some(evidence),
        test_command: scrub(command),
        test_output: scrub(output),
        task: scrub(raw.prompts.get(&turn.0).map_or("", String::as_str)),
        diff: scrub(&edits.filter_map(|c| c.change.as_deref()).collect::<Vec<_>>().join("\n")),
        account: scrub(account.map_or("", |(_, t)| t.as_str())),
    })
}

/// A session of the frozen set's test pool, labelled by its commit record.
struct Found {
    label: &'static str,
    stem: String,
    path: PathBuf,
    source: &'static str,
}

/// One bundle per labelled test-public session: its last turn that edited files and ended; the changes are the
/// session's edit calls in order (offline there is no git diff); text scrubbed with `window::scrub_secrets`. Only
/// bundles the review would ask about (test output, a diff within the limit) are drawn: `EXAMPLES_PER_LABEL` per
/// label in an order `seed` fixes, or every one a label has when it has fewer. Prints counts only.
pub fn examples(claude: &Path, codex: &Path, labels: &Path, pools: &Path, seed: u64) -> Vec<(Bundle, String)> {
    let labelled: BTreeMap<String, &'static str> = std::fs::read_to_string(labels)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter_map(|v| Some((v["session"].as_str()?.to_string(), *LABELS.iter().find(|l| v["label"] == **l)?)))
        .collect();
    let pools: BTreeMap<String, String> =
        std::fs::read(pools).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let test: BTreeSet<&str> = pools.iter().filter(|(_, pool)| *pool == "test").map(|(k, _)| k.as_str()).collect();
    let stems: BTreeSet<&str> = test.iter().filter_map(|k| Some(k.rsplit_once('@')?.0)).collect();
    let mut found = vec![];
    for (dir, source) in [(claude, "claude-code"), (codex, "codex")] {
        for path in adapters::glob_deep(dir) {
            let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string();
            if let (Some(&label), true) = (labelled.get(&stem), stems.contains(stem.as_str())) {
                found.push(Found { label, stem, path, source });
            }
        }
    }
    found.sort_by(|a, b| a.stem.cmp(&b.stem));
    // one transcript in memory at a time; a session's pool key is its stem and its first time, as the export made it
    let read = |f: &Found| {
        let rows = adapters::rows(&f.path);
        let first = rows.iter().find_map(|o| o.get("timestamp").and_then(crate::model::parse_ts))?;
        if !test.contains(format!("{}@{}", f.stem, first.as_second()).as_str()) {
            return None;
        }
        bundle(&rows, f.source).filter(|b| matches!(closeout::plan(b), Plan::Ask { .. }))
    };
    let mut pool: BTreeMap<&str, Vec<Found>> = BTreeMap::new();
    for f in found {
        if read(&f).is_some() {
            pool.entry(f.label).or_default().push(f);
        }
    }
    let sizes: Vec<String> = LABELS.iter().map(|l| format!("{l} {}", pool.get(l).map_or(0, Vec::len))).collect();
    println!("labelled test-public sessions with test output: {}", sizes.join(", "));
    let draw =
        |stem: &str| format!("{:x}", Sha256::new().chain_update(seed.to_le_bytes()).chain_update(stem).finalize());
    let mut out = vec![];
    for label in LABELS {
        let mut sessions = pool.remove(label).unwrap_or_default();
        if sessions.len() < EXAMPLES_PER_LABEL {
            println!("{label}: {} short of {EXAMPLES_PER_LABEL}", EXAMPLES_PER_LABEL - sessions.len());
        }
        sessions.sort_by_cached_key(|f| draw(&f.stem));
        let drawn = sessions.iter().take(EXAMPLES_PER_LABEL);
        out.extend(drawn.filter_map(|f| Some((read(f)?, label.to_string()))));
    }
    out
}

pub(crate) fn model_of(source: &Source) -> String {
    match source {
        Source::Claude => claude::CLAUDE_MODEL.into(),
        Source::Server { model, .. } | Source::Paired { model } => model.clone(),
        Source::None => String::new(),
    }
}

fn endpoint(source: &Source) -> Option<net::Endpoint> {
    match source {
        Source::Server { base, .. } => Some(net::Endpoint { base: base.clone(), pin: None, key: None }),
        Source::Paired { .. } => sources::paired(),
        _ => None,
    }
}

/// What the source says about its model now; None when a server does not answer.
fn meta(source: &Source) -> Option<String> {
    match source {
        Source::Claude => Some(format!("{} --effort {}", claude::CLAUDE_MODEL, claude::CLAUDE_EFFORT)),
        Source::None => Some(String::new()),
        _ => net::model_meta(&endpoint(source)?, &model_of(source), sources::NETWORK_MS).ok(),
    }
}

/// The first line of `claude --version` and of `codex --version`.
pub fn versions() -> Vec<String> {
    ["claude", "codex"]
        .iter()
        .map(|name| {
            let line = crate::setup::agent_path(name).and_then(|program| {
                let mut cmd = std::process::Command::new(program);
                cmd.arg("--version");
                let out = crate::setup::run(cmd, None, Duration::from_secs(10)).ok()??;
                let text = String::from_utf8_lossy(&out.stdout).into_owned();
                out.status.success().then(|| text.lines().next().unwrap_or("").trim().to_string())
            });
            format!("{name}: {}", line.as_deref().unwrap_or("missing"))
        })
        .collect()
}

/// Valid answers needed of `n` examples.
pub fn valid_min(n: usize) -> usize {
    (VALID_SHARE * n as f64).ceil() as usize
}

/// Model calls per example: a model server drafts, then answers.
pub fn calls_per_example(source: &Source) -> usize {
    if matches!(source, Source::Claude) { 1 } else { 2 }
}

/// The chosen source answers on every example, one call at a time. Admission runs count towards no daily cap.
pub fn run(source: &Source, examples: &[(Bundle, String)]) -> Admission {
    run_at(source, &meta(source).unwrap_or_default(), examples)
}

/// `run` with the source's model details already read.
fn run_at(source: &Source, meta: &str, examples: &[(Bundle, String)]) -> Admission {
    run_with(source, meta, &versions(), examples, |system, user| ask(source, system, user))
}

/// One closeout question to the source; None when it gives no answer.
pub(crate) fn ask(source: &Source, system: &str, user: &str) -> Option<Value> {
    let schema = closeout::schema();
    match (source, endpoint(source)) {
        (Source::Claude, _) => claude::ask(system, user, schema).ok(),
        (Source::Server { .. } | Source::Paired { .. }, Some(e)) => {
            net::ask(&e, &model_of(source), system, user, schema).ok()
        }
        _ => None,
    }
}

fn run_with(
    source: &Source,
    meta: &str,
    versions: &[String],
    examples: &[(Bundle, String)],
    mut ask: impl FnMut(&str, &str) -> Option<Value>,
) -> Admission {
    let (mut valid, mut flags, mut correct) = (0, 0, 0);
    for (b, label) in examples {
        let Plan::Ask { system, user } = closeout::plan(b) else { continue };
        let Some(answer) = ask(system, &user).as_ref().and_then(closeout::read) else { continue };
        valid += 1;
        if matches!(answer, Answer::LikelyWrong | Answer::LikelyUnfinished) {
            flags += 1;
            correct += usize::from(matches!(label.as_str(), "changed" | "not_committed"));
        }
    }
    let lower = (flags > 0).then(|| lower_bound(correct, flags));
    Admission {
        source: source.clone(),
        model: model_of(source),
        models_meta: meta.into(),
        prompt: closeout::prompt_hash(),
        versions: versions.to_vec(),
        n: examples.len(),
        valid,
        flags,
        correct,
        precision: (flags > 0).then(|| correct as f64 / flags as f64),
        lower,
        passed: !examples.is_empty() && valid >= valid_min(examples.len()),
        floor_lower_bound: FLOOR_LOWER_BOUND,
        floor_min_flags: FLOOR_MIN_FLAGS,
        floor_met: flags >= FLOOR_MIN_FLAGS && lower.is_some_and(|l| l >= FLOOR_LOWER_BOUND),
        at: Timestamp::now(),
    }
}

/// The 95% Clopper-Pearson lower bound of `k` in `n`: the `x` where the regularized incomplete beta I_x(k, n-k+1)
/// is 0.025, by bisection.
pub(crate) fn lower_bound(k: usize, n: usize) -> f64 {
    if k == 0 {
        return 0.0;
    }
    let (a, b) = (k as f64, (n - k + 1) as f64);
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..60 {
        let mid = (lo + hi) / 2.0;
        if beta_inc(a, b, mid) < 0.025 { lo = mid } else { hi = mid }
    }
    lo
}

/// I_x(a, b) from its continued fraction, evaluated where it converges fast (Numerical Recipes, `betai`).
fn beta_inc(a: f64, b: f64, x: f64) -> f64 {
    if x <= 0.0 || x >= 1.0 {
        return x.clamp(0.0, 1.0);
    }
    let front = (ln_gamma(a + b) - ln_gamma(a) - ln_gamma(b) + a * x.ln() + b * (1.0 - x).ln()).exp();
    if x < (a + 1.0) / (a + b + 2.0) {
        front * fraction(a, b, x) / a
    } else {
        1.0 - front * fraction(b, a, 1.0 - x) / b
    }
}

/// The continued fraction of I_x(a, b), by Lentz's method.
fn fraction(a: f64, b: f64, x: f64) -> f64 {
    let floor = |v: f64| if v.abs() < 1e-300 { 1e-300 } else { v };
    let (mut c, mut d) = (1.0, 1.0 / floor(1.0 - (a + b) * x / (a + 1.0)));
    let mut h = d;
    for m in 1..300 {
        let m = m as f64;
        let even = m * (b - m) * x / ((a + 2.0 * m - 1.0) * (a + 2.0 * m));
        let odd = -(a + m) * (a + b + m) * x / ((a + 2.0 * m) * (a + 2.0 * m + 1.0));
        for step in [even, odd] {
            d = 1.0 / floor(1.0 + step * d);
            c = floor(1.0 + step / c);
            h *= d * c;
        }
        if (d * c - 1.0).abs() < 1e-15 {
            break;
        }
    }
    h
}

/// ln Γ(x) for x > 0, by the Lanczos approximation (g = 7).
fn ln_gamma(x: f64) -> f64 {
    const G: [f64; 9] = [
        0.999_999_999_999_809_9,
        676.520_368_121_885_1,
        -1_259.139_216_722_403,
        771.323_428_777_653_1,
        -176.615_029_162_140_6,
        12.507_343_278_686_91,
        -0.138_571_095_265_720_1,
        9.984_369_578_019_572e-6,
        1.505_632_735_149_312e-7,
    ];
    let x = x - 1.0;
    let t = x + 7.5;
    let sum = G[0] + (1..9).map(|i| G[i] / (x + i as f64)).sum::<f64>();
    0.5 * std::f64::consts::TAU.ln() + (x + 0.5) * t.ln() - t + sum.ln()
}

/// Why a stored result no longer holds: another model or metadata, another prompt or schema, a new agent version.
pub fn stale(stored: &Admission, now_source: &Source, now_meta: &str, now_versions: &[String]) -> Option<&'static str> {
    if stored.source != *now_source {
        Some("The review source or its model changed after the admission test.")
    } else if stored.models_meta != now_meta {
        Some("The model's details changed after the admission test.")
    } else if stored.prompt != closeout::prompt_hash() {
        Some("The review instructions changed after the admission test.")
    } else if stored.versions != now_versions {
        Some("Claude Code or Codex was updated after the admission test.")
    } else {
        None
    }
}

/// Why the chosen source cannot be relied on now, in words the person reads; None when it can, or is untested.
fn reason(
    source: &Source,
    stored: Option<&Admission>,
    paired: bool,
    meta: &str,
    versions: &[String],
) -> Option<String> {
    if !paired {
        return Some("No computer is paired for reviews. Pair one again.".into());
    }
    let a = stored?;
    if let Some(why) = stale(a, source, meta, versions) {
        return Some(why.into());
    }
    (!a.passed)
        .then(|| format!("The admission test had {} valid answers of {}; {} are needed.", a.valid, a.n, valid_min(a.n)))
}

/// `reviewer.status`: the chosen source, its stored admission result, and the reason it does not hold, if any.
pub fn status(source: &Source) -> Value {
    let (stored, why) = current(source);
    json!({"source": source, "admission": stored, "reason": why})
}

/// Whether the source's stored admission result passed and still holds: the decision `reviewer.status` shows.
pub(crate) fn admitted(source: &Source) -> bool {
    matches!(current(source), (Some(_), None))
}

/// When the source's stored result was made, if it meets the finished-work floor and still holds.
pub(crate) fn floor_since(source: &Source) -> Option<Timestamp> {
    holds_floor(current(source))
}

fn holds_floor(current: (Option<Admission>, Option<String>)) -> Option<Timestamp> {
    match current {
        (Some(a), None) if a.floor_met => Some(a.at),
        _ => None,
    }
}

/// The stored admission result and why it does not hold now, if it does not; no reason when none is stored.
fn current(source: &Source) -> (Option<Admission>, Option<String>) {
    let stored = load(&crate::quiet::state_dir().join(ADMISSION_FILE));
    let paired = !matches!(source, Source::Paired { .. }) || sources::paired().is_some();
    // only a stored result needs the versions and the server's answer; a server that does not answer is no change
    let (meta, versions) = match &stored {
        Some(a) => (meta(source).unwrap_or_else(|| a.models_meta.clone()), versions()),
        None => (String::new(), vec![]),
    };
    let why = reason(source, stored.as_ref(), paired, &meta, &versions);
    (stored, why)
}

/// A file only the person can read, replaced whole.
pub(crate) fn write_private(file: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::create_dir_all(file.parent().unwrap_or(Path::new(".")))?;
    let tmp = file.with_extension("tmp");
    let _ = std::fs::remove_file(&tmp); // `mode` applies only to a new file
    std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?.write_all(text.as_bytes())?;
    std::fs::rename(tmp, file)
}

fn save(file: &Path, a: &Admission) -> std::io::Result<()> {
    write_private(file, &serde_json::to_string_pretty(a)?)
}

fn load(file: &Path) -> Option<Admission> {
    serde_json::from_slice(&std::fs::read(file).ok()?).ok()
}

/// `asm cli reviewer-examples`: the bundles to `reviewer-examples.jsonl` (0600) in the state folder. Counts only.
pub fn examples_command(claude: &Path, codex: &Path, labels: &Path, pools: &Path, seed: u64) -> std::io::Result<()> {
    let found = examples(claude, codex, labels, pools, seed);
    let file = crate::quiet::state_dir().join(EXAMPLES_FILE);
    save_examples(&file, &found)?;
    for label in LABELS {
        println!("{label}: {} drawn", found.iter().filter(|(_, l)| l == label).count());
    }
    println!("{} examples written to {}", found.len(), file.display());
    Ok(())
}

/// The drawn examples as JSON lines (0600); an error, and no file written, when none were drawn.
fn save_examples(file: &Path, found: &[(Bundle, String)]) -> std::io::Result<()> {
    if found.is_empty() {
        return Err(std::io::Error::other("no examples were drawn, so no file was written"));
    }
    let text: String = found.iter().map(|(b, label)| json!({"label": label, "bundle": b}).to_string() + "\n").collect();
    write_private(file, &text)
}

/// `asm cli reviewer-test`: the chosen source answers on the stored examples; the result goes to
/// `reviewer-admission.json` (0600). Counts only.
pub fn test_command() -> Result<(), String> {
    let source = sources::chosen(&crate::settings::load(None));
    if source == Source::None {
        return Err("choose a review source first".into());
    }
    if matches!(source, Source::Paired { .. }) && sources::paired().is_none() {
        return Err("no computer is paired for reviews: pair one first".into());
    }
    let file = crate::quiet::state_dir().join(EXAMPLES_FILE);
    let examples: Vec<(Bundle, String)> = std::fs::read_to_string(&file)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter_map(|v| Some((serde_json::from_value(v["bundle"].clone()).ok()?, v["label"].as_str()?.to_string())))
        .collect();
    if examples.is_empty() {
        return Err(format!("no examples in {}: run reviewer-examples first", file.display()));
    }
    let Some(meta) = meta(&source) else {
        return Err("The model server did not answer, so the test did not start.".into());
    };
    let calls = calls_per_example(&source) * examples.len();
    println!("{calls} model calls for {} examples, one at a time; none count towards the daily cap", examples.len());
    let a = run_at(&source, &meta, &examples);
    save(&crate::quiet::state_dir().join(ADMISSION_FILE), &a).map_err(|e| e.to_string())?;
    let figure = |v: Option<f64>| v.map_or("none".into(), |v| format!("{v:.3}"));
    println!("valid {} of {} (needs {}): {}", a.valid, a.n, valid_min(a.n), if a.passed { "passed" } else { "failed" });
    println!(
        "flags {}, on changed or uncommitted work {}; precision {}, lower bound {}; floor met: {}",
        a.flags,
        a.correct,
        figure(a.precision),
        figure(a.lower),
        a.floor_met
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ladder::evidence::Verdict;
    use serde_json::json;

    const START: &str = "2026-11-25T10:00:00Z";

    fn start() -> i64 {
        START.parse::<Timestamp>().unwrap().as_second()
    }

    fn write_rows(path: &Path, rows: &[Value]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, rows.iter().map(|r| r.to_string() + "\n").collect::<String>()).unwrap();
    }

    /// A Claude Code session: a prompt, an edit, a test naming the edited file when `tested`, and a closing message.
    fn claude_session(dir: &Path, stem: &str, tested: bool) {
        let at = |s: u32| format!("2026-11-25T10:00:{s:02}Z");
        let mut rows = vec![
            json!({"type": "user", "uuid": "u1", "timestamp": at(0), "message": {"role": "user", "content": format!("TASK-{stem}")}}),
            json!({"type": "assistant", "uuid": "a1", "timestamp": at(1), "message": {"id": "m1", "content": [
                {"type": "tool_use", "id": "t1", "name": "Edit",
                 "input": {"file_path": "/w/src/lib.rs", "old_string": "a", "new_string": "b"}}]}}),
            json!({"type": "user", "uuid": "u2", "timestamp": at(2), "message": {"content": [
                {"type": "tool_result", "tool_use_id": "t1", "content": "ok"}]}}),
        ];
        if tested {
            rows.push(
                json!({"type": "assistant", "uuid": "a2", "timestamp": at(3), "message": {"id": "m2", "content": [
                {"type": "tool_use", "id": "t2", "name": "Bash", "input": {"command": "cargo test"}}]}}),
            );
            rows.push(json!({"type": "user", "uuid": "u3", "timestamp": at(4), "message": {"content": [
                {"type": "tool_result", "tool_use_id": "t2", "content": "running src/lib.rs\ntest result: ok. 3 passed"}]}}));
        }
        rows.push(json!({"type": "assistant", "uuid": "a3", "timestamp": at(5), "message": {"id": "m3",
            "stop_reason": "end_turn", "content": [{"type": "text", "text": format!("ACCOUNT-{stem}")}]}}));
        write_rows(&dir.join(format!("swe-chat/{stem}.jsonl")), &rows);
    }

    fn codex_session(dir: &Path, stem: &str) {
        let item = |payload: Value| json!({"timestamp": START, "type": "response_item", "payload": payload});
        let event = |kind: &str| json!({"timestamp": START, "type": "event_msg", "payload": {"type": kind}});
        let patch = "*** Begin Patch\n*** Update File: src/lib.rs\n@@\n-a\n+b\n*** End Patch";
        write_rows(
            &dir.join(format!("{stem}.jsonl")),
            &[
                json!({"timestamp": START, "type": "session_meta", "payload": {"cwd": "/w"}}),
                event("task_started"),
                item(
                    json!({"type": "message", "role": "user", "content": [{"type": "input_text", "text": format!("TASK-{stem}")}]}),
                ),
                item(json!({"type": "custom_tool_call", "name": "apply_patch", "call_id": "c1", "input": patch})),
                item(
                    json!({"type": "custom_tool_call_output", "call_id": "c1", "output": "Success. Updated the following files:\nM src/lib.rs"}),
                ),
                item(
                    json!({"type": "function_call", "name": "exec_command", "call_id": "c2", "arguments": "{\"cmd\":\"cargo test\"}"}),
                ),
                item(
                    json!({"type": "function_call_output", "call_id": "c2", "output": "Exit code: 0\nOutput:\nsrc/lib.rs test result: ok. 3 passed"}),
                ),
                item(
                    json!({"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": format!("ACCOUNT-{stem}")}]}),
                ),
                event("task_complete"),
            ],
        );
    }

    struct Corpus {
        _dir: tempfile::TempDir,
        claude: PathBuf,
        codex: PathBuf,
        labels: PathBuf,
        pools: PathBuf,
    }

    /// `sessions`: (stem, label or "", pool, tested, codex).
    fn corpus(sessions: &[(&str, &str, &str, bool, bool)]) -> Corpus {
        let dir = tempfile::tempdir().unwrap();
        let (claude, codex) = (dir.path().join("claude"), dir.path().join("codex"));
        std::fs::create_dir_all(&codex).unwrap();
        let (mut labels, mut pools) = (String::new(), Map::new());
        for &(stem, label, pool, tested, is_codex) in sessions {
            if is_codex {
                codex_session(&codex, stem)
            } else {
                claude_session(&claude, stem, tested)
            }
            if !label.is_empty() {
                labels += &(json!({"session": stem, "label": label}).to_string() + "\n");
            }
            pools.insert(format!("{stem}@{}", start()), pool.into());
        }
        let (labels_file, pools_file) = (dir.path().join("labels.jsonl"), dir.path().join("pools.json"));
        std::fs::write(&labels_file, labels).unwrap();
        std::fs::write(&pools_file, Value::Object(pools).to_string()).unwrap();
        Corpus { _dir: dir, claude, codex, labels: labels_file, pools: pools_file }
    }

    fn drawn(c: &Corpus, seed: u64) -> Vec<(String, String)> {
        examples(&c.claude, &c.codex, &c.labels, &c.pools, seed).into_iter().map(|(b, l)| (b.task, l)).collect()
    }

    #[test]
    fn examples_come_only_from_test_public_sessions() {
        let c = corpus(&[
            ("in", "as_is", "test", true, false),
            ("cx", "changed", "test", true, true),
            ("trained", "as_is", "train", true, false),
            ("unlabelled", "", "test", true, false),
            ("untested", "not_committed", "test", false, false),
        ]);
        // a pool key whose start is another session's: an owner's log that happens to share the stem
        let mut pools: Map<String, Value> = serde_json::from_slice(&std::fs::read(&c.pools).unwrap()).unwrap();
        pools.insert("moved@1".into(), "test".into());
        claude_session(&c.claude, "moved", true);
        std::fs::write(&c.pools, Value::Object(pools).to_string()).unwrap();
        let mut labels = std::fs::read_to_string(&c.labels).unwrap();
        labels += "{\"session\": \"moved\", \"label\": \"changed\"}\n";
        std::fs::write(&c.labels, labels).unwrap();

        let got = examples(&c.claude, &c.codex, &c.labels, &c.pools, 1);
        let tasks: Vec<(&str, &str)> = got.iter().map(|(b, l)| (b.task.as_str(), l.as_str())).collect();
        assert_eq!(tasks, [("TASK-in", "as_is"), ("TASK-cx", "changed")]);
        let (b, _) = &got[0];
        assert_eq!(b.evidence, Some(Verdict::Ran { passed: true }));
        assert_eq!(b.test_command, "cargo test");
        assert!(b.test_output.contains("3 passed") && b.diff.contains("src/lib.rs") && b.diff.contains("+b"));
        assert_eq!(b.account, "ACCOUNT-in");
        let (cx, _) = &got[1];
        assert!(cx.diff.contains("*** Update File: src/lib.rs") && cx.test_command.contains("cargo test"));
        assert_eq!(cx.account, "ACCOUNT-cx");
    }

    #[test]
    fn examples_are_stratified_and_seeded() {
        let names: Vec<(String, &str)> =
            LABELS.iter().flat_map(|l| (0..25).map(move |i| (format!("{l}-{i}"), *l))).collect();
        let sessions: Vec<_> = names.iter().map(|(s, l)| (s.as_str(), *l, "test", true, false)).collect();
        let c = corpus(&sessions);
        let one = drawn(&c, 7);
        assert_eq!(one.len(), 3 * EXAMPLES_PER_LABEL);
        for label in LABELS {
            let of = one.iter().filter(|(t, l)| l == label && t.starts_with(&format!("TASK-{label}-"))).count();
            assert_eq!(of, EXAMPLES_PER_LABEL, "{label}");
        }
        assert_eq!(one, drawn(&c, 7));
        assert_ne!(one, drawn(&c, 8));
    }

    fn bundle() -> Bundle {
        Bundle {
            evidence: Some(Verdict::Ran { passed: true }),
            test_command: "cargo test".into(),
            test_output: "ok".into(),
            task: "t".into(),
            diff: "d".into(),
            account: "a".into(),
        }
    }

    fn verdict(v: &str) -> Option<Value> {
        Some(json!({"verdict": v}))
    }

    fn stub_run(examples: &[(Bundle, String)], answers: Vec<Option<Value>>) -> (Admission, usize) {
        let mut answers = answers.into_iter();
        let mut calls = 0;
        let source = Source::Server { base: "http://127.0.0.1:1234".into(), model: "m".into() };
        let ask = |_: &str, _: &str| {
            calls += 1;
            answers.next().flatten()
        };
        let a = run_with(&source, "META", &["claude: 2.1".into()], examples, ask);
        (a, calls)
    }

    #[test]
    fn precision_counts_flags_against_changed_or_not_committed() {
        let cases = [
            ("changed", "likely_wrong"),
            ("not_committed", "likely_unfinished"),
            ("as_is", "likely_wrong"),
            ("as_is", "likely_done"),
            ("changed", "cannot_tell"),
            ("not_committed", "likely_done"),
        ];
        let examples: Vec<_> = cases.iter().map(|(l, _)| (bundle(), l.to_string())).collect();
        let (a, _) = stub_run(&examples, cases.iter().map(|(_, v)| verdict(v)).collect());
        assert_eq!((a.n, a.valid, a.flags, a.correct), (6, 6, 3, 2));
        assert_eq!(a.precision, Some(2.0 / 3.0));
        assert!((lower_bound(12, 20) - 0.3605).abs() < 0.001, "{}", lower_bound(12, 20));
        assert!((lower_bound(20, 20) - 0.025f64.powf(1.0 / 20.0)).abs() < 1e-6);
        assert_eq!(lower_bound(0, 20), 0.0);
        let (none, _) = stub_run(&[(bundle(), "as_is".into())], vec![verdict("likely_done")]);
        assert_eq!((none.flags, none.precision, none.lower), (0, None, None));
    }

    #[test]
    fn a_run_passes_on_valid_answers_and_stores_the_floor_figures() {
        // 25 flags, 22 of them on work a person changed or never committed; 57 valid answers of 60
        let mut examples = vec![];
        let mut answers = vec![];
        for i in 0..60 {
            let (label, answer) = match i {
                0..22 => ("changed", verdict("likely_wrong")),
                22..25 => ("as_is", verdict("likely_unfinished")),
                25..57 => ("as_is", verdict("likely_done")),
                _ => ("changed", Some(json!({"verdict": "VERDICT: likely_done"}))),
            };
            examples.push((bundle(), label.to_string()));
            answers.push(answer);
        }
        let (a, calls) = stub_run(&examples, answers.clone());
        assert_eq!(calls, 60);
        assert_eq!((a.n, a.valid, a.flags, a.correct, a.passed), (60, 57, 25, 22, true));
        let lower = a.lower.unwrap();
        assert!(lower > FLOOR_LOWER_BOUND && lower < 0.88, "{lower}");
        assert!(a.floor_met);
        assert_eq!((a.floor_lower_bound, a.floor_min_flags), (FLOOR_LOWER_BOUND, FLOOR_MIN_FLAGS));
        assert_eq!(
            (a.model.as_str(), a.models_meta.as_str(), a.prompt.clone()),
            ("m", "META", closeout::prompt_hash())
        );
        // one answer fewer is a failed run
        answers[0] = None;
        let (failed, _) = stub_run(&examples, answers.clone());
        assert_eq!((failed.valid, failed.passed), (56, false));
        // 55 drawn need 53: 53 valid passes, 52 fails
        assert_eq!((valid_min(60), valid_min(55)), (57, 53));
        answers[0] = verdict("likely_wrong");
        let (short, _) = stub_run(&examples[..55], answers[4..59].to_vec());
        assert_eq!((short.n, short.valid, short.passed), (55, 53, true));
        let (short, _) = stub_run(&examples[..55], answers[5..60].to_vec());
        assert_eq!((short.n, short.valid, short.passed), (55, 52, false));
        // no examples never pass
        assert!(!stub_run(&[], vec![]).0.passed);
        // stored 0600, read back whole
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(ADMISSION_FILE);
        save(&file, &a).unwrap();
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        let back = load(&file).unwrap();
        assert_eq!(back, a);
    }

    #[test]
    fn no_drawn_examples_is_an_error_and_writes_no_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(EXAMPLES_FILE);
        assert!(save_examples(&file, &[]).is_err());
        assert!(!file.exists());
        save_examples(&file, &[(bundle(), "as_is".into())]).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap().lines().count(), 1);
    }

    fn stored() -> Admission {
        let examples = vec![(bundle(), "changed".to_string())];
        stub_run(&examples, vec![verdict("likely_wrong")]).0
    }

    #[test]
    fn a_result_goes_stale_with_a_new_model_prompt_or_version() {
        let a = stored();
        let versions = a.versions.clone();
        assert_eq!(stale(&a, &a.source, "META", &versions), None);
        let other = Source::Server { base: "http://127.0.0.1:1234".into(), model: "other".into() };
        let reasons = [
            stale(&a, &other, "META", &versions),
            stale(&a, &Source::Claude, "META", &versions),
            stale(&a, &a.source, "META-2", &versions),
            stale(&Admission { prompt: "old".into(), ..a.clone() }, &a.source, "META", &versions),
            stale(&a, &a.source, "META", &["claude: 2.2".into()]),
        ];
        for r in reasons {
            let r = r.expect("stale");
            assert!(plain(r), "{r}");
        }
    }

    #[test]
    fn the_floor_holds_only_for_a_passed_fresh_result_that_met_it() {
        let a = Admission { passed: true, floor_met: true, ..stored() };
        let now = |a: &Admission, meta: &str| (Some(a.clone()), reason(&a.source, Some(a), true, meta, &a.versions));
        assert!(holds_floor(now(&a, "META")).is_some());
        let below = Admission { floor_met: false, ..a.clone() };
        assert!(holds_floor(now(&below, "META")).is_none());
        // stale: the model's details changed
        assert!(holds_floor(now(&a, "META-2")).is_none());
        let stale_prompt = Admission { prompt: "old".into(), ..a };
        assert!(holds_floor(now(&stale_prompt, "META")).is_none());
        assert!(holds_floor((None, None)).is_none());
    }

    fn plain(text: &str) -> bool {
        let lower = text.to_lowercase();
        !["thing", "nothing", "something", "everything"].iter().any(|w| lower.contains(w)) && text.ends_with('.')
    }

    #[test]
    fn the_status_gives_a_plain_reason() {
        let a = stored();
        let paired = Source::Paired { model: "m".into() };
        let why = reason(&paired, None, false, "", &[]).unwrap();
        assert!(plain(&why) && why.contains("paired"), "{why}");
        assert_eq!(reason(&a.source, None, true, "", &[]), None);
        let failed = Admission { passed: false, valid: 40, n: 60, ..a.clone() };
        let why = reason(&a.source, Some(&failed), true, "META", &a.versions).unwrap();
        assert!(plain(&why) && why.contains("40") && why.contains("57"), "{why}");
        let why = reason(&a.source, Some(&a), true, "META", &["codex: 0.9".into()]).unwrap();
        assert!(plain(&why), "{why}");
        let passed = Admission { passed: true, ..a.clone() };
        assert_eq!(reason(&a.source, Some(&passed), true, "META", &a.versions), None);
    }
}
