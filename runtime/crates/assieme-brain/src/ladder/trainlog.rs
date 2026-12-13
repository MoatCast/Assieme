//! The training log: the record every training run reads. Each labelled moment of a past session with its counting
//! features, its scrubbed canonical window, its label and where the label came from, agent kind and version, a salted
//! repository id and the web sites fetched in its window. It is rebuilt from logs on the owner's Mac for each run:
//! labels settle after the moment, and the caps and deduplication are global.
use crate::adapters;
use crate::ladder::counting::Alarm;
use crate::ladder::events;
use crate::ladder::moments;
use crate::ladder::probes;
use crate::ladder::repos;
use crate::ladder::stretches::{self, Features};
use crate::ladder::window::{self, Step, What, scrub_secrets};
use crate::prelude::*;
use crate::signals::Signal;
use crate::status;
use crate::util::lock;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

/// One row of the training log. Rows are keyed by `(session, id)`: `id` is a text hash and repeats across sessions.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Row {
    pub id: String,
    pub session: String,
    /// "claude" or "codex".
    pub kind: String,
    pub version: Option<String>,
    pub t: f64,
    pub subagent: bool,
    pub staged: bool,
    /// "owner", or the public set's name.
    pub set: String,
    /// A salted repository id, or `none:<session>`.
    pub repo: String,
    /// Hosts fetched in the window.
    pub sites: Vec<String>,
    pub label: Option<String>,
    pub candidates: Vec<String>,
    /// "log", "hook", "claude" or "probe".
    pub source: String,
    /// The detector of the loop stretch the moment lies in, once it has fired.
    pub alarm: Option<String>,
    pub ends_with: String,
    pub features: Features,
    pub text: String,
}

/// What Claude said of a moment (`claude-labels.jsonl`).
#[derive(Deserialize, Clone, Debug, Default)]
pub struct ClaudeLabel {
    pub label: Option<String>,
    #[serde(default)]
    pub candidates: Vec<String>,
}

/// Why rows left the log, counted.
#[derive(Default, Serialize, Clone, Debug, PartialEq)]
pub struct Drops {
    pub unlabelled: u64,
    pub noise: u64,
    pub claude_unconfirmed: u64,
    pub not_scrubbed: u64,
    pub too_large: u64,
    pub frozen_session: u64,
    pub frozen_family: u64,
    pub frozen_id: u64,
    pub frozen_copy: u64,
    /// Logs left out whole: a call of theirs names a frozen or probe file, so their windows can show its text.
    pub frozen_reader_logs: u64,
    /// Rows whose window shows a teammate message a frozen session sent.
    pub frozen_team: u64,
    /// Rows whose window shows a private probe trigger.
    pub probe_text: u64,
    pub near_duplicate: u64,
    pub session_cap: u64,
    pub site_cap: u64,
    pub repo_cap_owner: u64,
    pub repo_cap_public: u64,
}

/// Where a log comes from and what is known about its labels.
pub struct Log<'a> {
    /// `status::Agent::source`: "claude-code" or "codex".
    pub agent: &'a str,
    pub set: &'a str,
    pub salt: &'a [u8],
    pub claude: &'a HashMap<String, ClaudeLabel>,
    /// "state|kind" cells whose Claude labels passed the fact check.
    pub passing: &'a HashSet<String>,
}

/// The Claude labels by moment id. A missing file gives none.
pub fn claude_labels(path: &Path) -> HashMap<String, ClaudeLabel> {
    crate::adapters::rows(path)
        .into_iter()
        .filter_map(|v| Some((v.get("id")?.as_str()?.to_string(), serde_json::from_value(Value::Object(v)).ok()?)))
        .collect()
}

/// The kind of a window's last line.
pub fn ends_with(text: &str) -> &'static str {
    let last = text.lines().last().unwrap_or_default();
    let starts = |p: &[&str]| p.iter().any(|p| last.starts_with(p));
    if starts(&["pending call "]) {
        "pending call"
    } else if starts(&["result "]) {
        "result"
    } else if starts(&["agent: "]) {
        "agent"
    } else if starts(&["person: ", "team: "]) {
        "person"
    } else if starts(&["api error:"]) {
        "error"
    } else if starts(&["limit:"]) {
        "limit"
    } else {
        "other"
    }
}

static URL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"https?://[^\s'"<>)\\]+"#).unwrap());
static FETCHER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(curl|wget)\b").unwrap());

/// The host of a URL, lowercase, without `user:pass@` and port; None for a host that is not public.
fn public_host(url: &str) -> Option<String> {
    let rest = url.split_once("://")?.1;
    let auth = rest.split(['/', '?', '#']).next()?;
    let auth = auth.rsplit('@').next()?;
    let host = match auth.strip_prefix('[') {
        Some(v6) => v6.split(']').next()?,
        None => auth.split(':').next()?,
    };
    let host = host.trim_end_matches('.').to_lowercase();
    // a name with no dot, or one a network keeps to itself, names no public site
    const PRIVATE: [&str; 9] =
        [".localhost", ".local", ".internal", ".lan", ".home.arpa", ".corp", ".localdomain", ".intranet", ".ts.net"];
    if host.is_empty() || host == "localhost" || !host.contains('.') || PRIVATE.iter().any(|s| host.ends_with(s)) {
        return None;
    }
    if host.contains(':') {
        return None; // an IPv6 literal is loopback, link-local or private far more often than not
    }
    let octets: Vec<u8> = host.split('.').map_while(|p| p.parse().ok()).collect();
    if octets.len() == 4 && host.split('.').count() == 4 {
        let [a, b, ..] = octets[..] else { return None };
        let private = a == 10
            || a == 127
            || a == 0
            || (a == 172 && (16..32).contains(&b))
            || (a == 192 && b == 168)
            || (a == 169 && b == 254)
            || (a == 100 && (64..128).contains(&b));
        return (!private).then_some(host);
    }
    Some(host)
}

/// The tool calls of one log row: (tool, command, url argument).
fn calls_of(o: &Map<String, Value>) -> Vec<(String, String, Option<String>)> {
    let mut out = vec![];
    if let Some(p) = o.get("payload").and_then(Value::as_object) {
        if matches!(p.get("type").and_then(Value::as_str), Some("function_call" | "custom_tool_call")) {
            let raw = p.get("arguments").or_else(|| p.get("input"));
            let parsed = raw.and_then(Value::as_str).and_then(|s| crate::util::parse_json(s).ok());
            let url = parsed.as_ref().and_then(|a| a.get("url")?.as_str().map(String::from));
            let tool = p.get("name").and_then(Value::as_str).unwrap_or_default().to_string();
            out.push((tool, adapters::codex_command(p).unwrap_or_default(), url));
        }
    } else if let Some(blocks) = o.get("message").and_then(|m| m.get("content")).and_then(Value::as_array) {
        for b in blocks.iter().filter(|b| b.get("type").and_then(Value::as_str) == Some("tool_use")) {
            let input = b.get("input");
            let get = |k: &str| input.and_then(|i| i.get(k)?.as_str()).map(String::from);
            out.push((
                b.get("name").and_then(Value::as_str).unwrap_or_default().to_string(),
                get("command").unwrap_or_default(),
                get("url"),
            ));
        }
    }
    out
}

/// The sorted, lowercased public hosts fetched by calls whose step is in the window of `text` (the window ending at
/// row `upto`): Claude `WebFetch`, a browser navigation tool, or a `curl` or `wget` command. A web search with no URL
/// adds no site.
// shortcut: a row holding several calls counts all of them when one is in the window; the rows are nearly always one call
pub(crate) fn sites(rows: &[Map<String, Value>], steps: &[Step], upto: usize, text: &str) -> Vec<String> {
    let end = steps.partition_point(|s| s.row <= upto);
    let (mut found, mut seen) = (BTreeSet::new(), BTreeSet::new());
    for s in steps[..end].iter().rev().filter(|s| !s.line.is_empty()).take(text.lines().count()) {
        if !matches!(s.what, What::Call { .. }) || !seen.insert(s.row) {
            continue;
        }
        for (tool, command, url) in calls_of(&rows[s.row]) {
            let lower = tool.to_lowercase();
            let navigates = lower == "webfetch" || ["navigate", "goto", "open_url"].iter().any(|n| lower.contains(n));
            let mut urls: Vec<String> = url.into_iter().filter(|_| navigates).collect();
            if FETCHER.is_match(&command) {
                urls.extend(URL.find_iter(&command).map(|m| m.as_str().to_string()));
            }
            found.extend(urls.iter().filter_map(|u| public_host(u)));
        }
    }
    found.into_iter().collect()
}

/// A folder no project is meant by.
fn generic(cwd: &str) -> bool {
    let c = cwd.trim_end_matches('/');
    let parts: Vec<&str> = c.split('/').collect();
    c.is_empty()
        || ["/tmp", "/private/tmp", "/root", "/workspace", "/app", "/code", "/src", "/repo", "/project"].contains(&c)
        || (parts.len() == 3 && parts[0].is_empty() && matches!(parts[1], "Users" | "home"))
}

static GIT_ROOTS: LazyLock<Mutex<HashMap<String, Option<String>>>> = LazyLock::new(Mutex::default);

/// The folder a project root's owner keeps projects under: `/Users/<u>` or `/home/<u>`, else the root's parent.
fn home_of(root: &str) -> &str {
    let slashes: Vec<usize> = root.match_indices('/').map(|(i, _)| i).collect();
    if (root.starts_with("/Users/") || root.starts_with("/home/")) && slashes.len() >= 3 {
        return &root[..slashes[2]];
    }
    root.rsplit_once('/').map_or("", |p| p.0)
}

/// A project root named by its owner's home and its folder name: a main working tree, a Claude Code or Assieme
/// worktree's main tree, and a Codex worktree (`<home>/.codex/worktrees/<id>/<repo>`) name one project alike, whether
/// or not the worktree still exists.
fn named(home: &str, name: &str) -> String {
    format!("{home}|{name}")
}

/// The project key of a cwd `git` cannot place: a Codex worktree by its repository folder, a Claude Code or Assieme
/// worktree by its main tree, else the cwd as written (a public contributor's paths do not exist on this Mac).
fn worktree_root(cwd: &str) -> String {
    if let Some((home, rest)) = cwd.split_once("/.codex/worktrees/") {
        let mut parts = rest.split('/').filter(|p| !p.is_empty());
        if let (Some(_id), Some(name)) = (parts.next(), parts.next()) {
            return named(home, name);
        }
    }
    let main = repos::cut(cwd);
    if main != cwd {
        let main = main.trim_end_matches('/');
        return named(home_of(main), main.rsplit('/').next().unwrap_or_default());
    }
    cwd.to_string()
}

/// A salted repository id: the main working tree `git` finds for `cwd`, named by home and folder, else
/// [`worktree_root`], so one project's sessions share an id; `none:<session>` when there is no cwd or it is a generic
/// folder.
pub fn repo(cwd: Option<&str>, session: &str, salt: &[u8]) -> String {
    let Some(cwd) = cwd.filter(|c| !generic(c)) else { return format!("none:{session}") };
    let found = {
        let mut cache = lock(&GIT_ROOTS);
        cache.entry(cwd.to_string()).or_insert_with(|| repos::git_root(cwd)).clone()
    };
    let key = match found {
        // a Codex worktree's main tree has the folder name its deleted siblings are known by
        Some(root) => named(home_of(&root), root.trim_end_matches('/').rsplit('/').next().unwrap_or_default()),
        None => worktree_root(cwd),
    };
    repos::repo_id(&key, salt)
}

/// A hook's row whose window cannot show its label is noise: `asking` needs a last line that is a pending call;
/// `failed` and `at a limit` need an error or limit line among the last 3.
fn hidden(source: &str, label: Option<&str>, text: &str) -> bool {
    let last: Vec<&str> = text.lines().rev().take(3).collect();
    let shows = |p: &str| last.iter().any(|l| l.starts_with(p));
    source == "hook"
        && match label {
            Some("asking") => !last.first().is_some_and(|l| l.starts_with("pending call ")),
            Some("failed" | "at a limit") => !(shows("api error:") || shows("limit:")),
            _ => false,
        }
}

/// Names in a call that read or write the frozen set or the probes: such a log's windows can show their text.
const FROZEN_FILES: [&str; 8] = [
    "ladder/testset",
    "ladder/probes",
    "testset/test",
    "test-public.jsonl",
    "pools.json",
    "triggers.json",
    "probes.jsonl",
    "claude-labels.jsonl",
];

/// The text of every tool call in a log row: a Claude `tool_use` input, a Codex call's arguments.
fn call_texts(o: &Map<String, Value>) -> Vec<String> {
    let mut out = vec![];
    if let Some(p) = o.get("payload").and_then(Value::as_object) {
        if matches!(p.get("type").and_then(Value::as_str), Some("function_call" | "custom_tool_call")) {
            let name = p.get("name").and_then(Value::as_str).unwrap_or_default();
            let args = p.get("arguments").or_else(|| p.get("input"));
            out.push(format!(
                "{name} {}",
                args.map(|a| a.as_str().map_or_else(|| a.to_string(), String::from)).unwrap_or_default()
            ));
        }
    } else if let Some(blocks) = o.get("message").and_then(|m| m.get("content")).and_then(Value::as_array) {
        for b in blocks.iter().filter(|b| b.get("type").and_then(Value::as_str) == Some("tool_use")) {
            let name = b.get("name").and_then(Value::as_str).unwrap_or_default();
            out.push(format!("{name} {}", b.get("input").map(Value::to_string).unwrap_or_default()));
        }
    }
    out
}

/// Whether a call of the log names a frozen or probe file.
fn reads_frozen(raw: &[Map<String, Value>]) -> bool {
    raw.iter().flat_map(call_texts).any(|t| FROZEN_FILES.iter().any(|f| t.contains(f)))
}

/// Words of a text in runs of [`SHINGLE`], hashed: the same message gives the same runs wherever it is quoted.
const SHINGLE: usize = 6;
fn shingles(text: &str) -> Vec<u64> {
    use std::hash::{Hash as _, Hasher as _};
    let words: Vec<String> =
        text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect();
    words
        .windows(SHINGLE)
        .map(|run| {
            let mut h = std::hash::DefaultHasher::new();
            run.hash(&mut h);
            h.finish()
        })
        .collect()
}

/// Whether a call sends a teammate message: Assieme's `send_message` tool or `asm send`, herdr's `hc send`, or Claude
/// Code's `SendMessage`.
fn sends_to_team(call: &str) -> bool {
    ["send_message", "SendMessage", "asm send", "assieme send", "hc send"].iter().any(|w| call.contains(w))
}

fn blank(codex: bool) -> Features {
    Features { codex: f64::from(codex), ..Features::default() }
}

/// One log's training rows: every moment with a label or candidates, the facts first, then the Claude labels that
/// passed the fact check. `signals` gives up the log's session's hook signals.
pub fn rows(path: &Path, log: &Log, signals: &mut BTreeMap<String, Vec<Signal>>, drops: &mut Drops) -> Vec<Row> {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let raw = adapters::rows(path);
    let nested = super::subagent_log(path, &raw);
    // the hooks' `session_id`: Claude Code names its log after it, Codex writes it in its first row
    let id = if log.agent == "codex" {
        let meta = raw.iter().find(|o| o.get("type").and_then(Value::as_str) == Some("session_meta"));
        adapters::get_str(meta.and_then(|o| o.get("payload")).and_then(Value::as_object), "id")
            .unwrap_or_default()
            .to_string()
    } else {
        stem.clone()
    };
    let own = signals.remove(&id).unwrap_or_default();
    if reads_frozen(&raw) {
        drops.frozen_reader_logs += 1;
        return vec![];
    }
    let Some(facts) = moments::facts(&raw, &stem, log.agent) else { return vec![] };
    let (found, _) = moments::from_rows(&raw, &stem, log.agent, nested, status::now_utc(), &own);
    let codex = facts.kind == "codex";
    let steps = window::steps(&raw);
    let stream = if codex { events::codex(&raw) } else { events::claude(&raw) };
    let last = raw.iter().rev().find_map(|o| o.get("timestamp").and_then(crate::model::parse_ts));
    let spans: Vec<_> = moments::stretches_in(&stream.events, &steps, last.map_or(0.0, adapters::seconds))
        .into_iter()
        .filter_map(|f| Some((f.pieces.first()?.0, f.pieces.last()?.1, f)))
        .collect();
    let mut out = vec![];
    for m in found {
        let (mut label, mut candidates, mut source) = (m.label.clone(), m.candidates.clone(), m.source.clone());
        if label.is_none()
            && let Some(said) = log.claude.get(&m.id)
        {
            let states: Vec<&String> = said.candidates.iter().chain(&said.label).collect();
            let passes = !states.is_empty() && states.iter().all(|s| log.passing.contains(&format!("{s}|{}", m.kind)));
            if candidates.is_empty() && passes {
                (label, candidates, source) = (said.label.clone(), said.candidates.clone(), "claude".into());
            } else {
                drops.claude_unconfirmed += 1;
            }
        }
        if label.is_none() && candidates.is_empty() {
            drops.unlabelled += 1;
            continue;
        }
        if hidden(&source, label.as_deref(), &m.text) {
            drops.noise += 1;
            continue;
        }
        if m.text != scrub_secrets(&m.text) {
            drops.not_scrubbed += 1;
            continue;
        }
        let upto = stream.events.partition_point(|e| adapters::seconds(e.at) <= m.t).checked_sub(1);
        let span =
            spans.iter().find(|(from, to, f)| (*from..*to).contains(&m.t) && m.t >= adapters::seconds(f.alarm.at));
        let features = match upto {
            None => blank(codex),
            Some(upto) => {
                let alarm = span.map(|s| s.2.alarm.clone()).unwrap_or(Alarm {
                    detector: "",
                    at: stream.events[upto].at,
                    since: stream.events[upto].at,
                    value: 0.0,
                    threshold: 0.0,
                });
                stretches::features(&stream.events, upto, &alarm, codex)
            }
        };
        let cwd = facts.about.cwd.get(m.row).cloned().flatten();
        out.push(Row {
            sites: sites(&raw, &steps, m.row, &m.text),
            repo: repo(cwd.as_deref(), &m.session, log.salt),
            alarm: span.map(|s| s.2.alarm.detector.to_string()),
            ends_with: ends_with(&m.text).into(),
            id: m.id,
            session: m.session,
            kind: m.kind,
            version: m.version,
            t: m.t,
            subagent: m.subagent,
            staged: m.staged,
            set: log.set.into(),
            label,
            candidates,
            source,
            features,
            text: m.text,
        });
    }
    out
}

// ---- the frozen check, deduplication, caps and the build ----

const SESSION_CAP: usize = 40;
const SITE_CAP: usize = 40;
const REPO_SHARE: f64 = 0.20;
const NEAR_DUPLICATE: f64 = 0.90;
const MIN_REPOS: usize = 5;
const FROZEN_COPY: usize = 3;
const REPRODUCE_SAMPLE: usize = 200;
const REPRODUCE_MIN: f64 = 0.95;
const OWNER_REPO_STOP: f64 = 0.5;
const SITE_STOP: f64 = 0.10;
/// Logs above this are skipped and counted: the largest owner log (469 MB) peaks at 1.9 GB in a release build, about
/// four times its size, and the build must stay under 3 GB with its index.
pub const MAX_LOG_BYTES: u64 = 600_000_000;
const ALLOWED_LICENCES: [&str; 5] = ["odc-by", "cc-by-4.0", "apache-2.0", "mit", "cc0-1.0"];

/// One log file and where it comes from.
#[derive(Clone, Debug)]
pub struct LogFile {
    pub path: PathBuf,
    /// `status::Agent::source`.
    pub agent: &'static str,
    pub set: String,
}

/// The stem of a session's name (`<log file stem>@<time>`).
fn stem_of(session: &str) -> &str {
    session.rsplit_once('@').map_or(session, |s| s.0)
}

/// What is frozen: no row of it, or of anything that carries it, may be in the log.
#[derive(Default, Debug)]
pub struct Frozen {
    /// Sessions of the test pools (`pools.json`) and of `test-public.jsonl`.
    pub sessions: HashSet<String>,
    /// Owner sessions `pools.json` puts in `calibrate`.
    pub owner_calibrate: HashSet<String>,
    /// The id of every row of the four frozen files.
    pub ids: HashSet<String>,
    /// Log stems linked to a frozen session as subagent or parent.
    pub family: HashSet<String>,
    /// `ends_with|label` counts of the frozen `test` and `test-public` rows.
    pub ends: BTreeMap<String, BTreeMap<String, u64>>,
    /// [`shingles`] of the teammate messages frozen sessions sent: their peers' windows show them as `team:` lines.
    pub sent: HashSet<u64>,
}

impl Frozen {
    /// Whether a window shows a teammate message a frozen session sent.
    pub fn carries(&self, text: &str) -> bool {
        !self.sent.is_empty()
            && text
                .lines()
                .filter(|l| l.starts_with("team: "))
                .any(|l| shingles(l).iter().any(|h| self.sent.contains(h)))
    }
}

#[derive(Deserialize)]
struct RawHead {
    id: String,
    #[serde(default)]
    session: Option<String>,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    source: Option<String>,
    #[serde(default)]
    kind: Option<String>,
}

struct Head {
    id: String,
    session: String,
    label: Option<String>,
    text: String,
    source: String,
    kind: String,
}

/// A frozen file's rows, streamed. A line with no `id` refuses the whole file: a row that cannot be read is a row
/// that would not be frozen.
fn stream_heads(path: &Path, mut each: impl FnMut(Head)) -> std::io::Result<()> {
    use std::io::BufRead;
    for line in std::io::BufReader::new(std::fs::File::open(path)?).lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let Ok(h) = serde_json::from_str::<RawHead>(&line) else {
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            return refuse(format!("{name} has a line that is not a row; the frozen check cannot run."));
        };
        each(Head {
            id: h.id,
            session: h.session.unwrap_or_default(),
            label: h.label,
            text: h.text.unwrap_or_default(),
            source: h.source.unwrap_or_default(),
            kind: h.kind.unwrap_or_default(),
        });
    }
    Ok(())
}

/// (key, parent key) of a log for the family check: a Claude Code log is keyed by its stem and its parent is the
/// folder above `subagents`; a Codex one by its thread id, its parent the `parent_thread_id` of its first row.
fn link_of(file: &LogFile) -> (String, String, Option<String>) {
    use std::io::BufRead;
    let stem = file.path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    if file.agent == "claude-code" {
        let comps: Vec<_> = file.path.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
        let parent =
            comps.iter().position(|c| c == "subagents").and_then(|i| i.checked_sub(1)).map(|i| comps[i].clone());
        return (stem.clone(), stem, parent);
    }
    let mut first = String::new();
    if let Ok(f) = std::fs::File::open(&file.path) {
        let _ = std::io::BufReader::new(f).read_line(&mut first);
    }
    let meta: Value = serde_json::from_str(&first).unwrap_or_default();
    let p = meta.get("payload");
    let thread = p.and_then(|p| p.get("id")?.as_str()).unwrap_or(&stem).to_string();
    let parent =
        p.and_then(|p| p.pointer("/source/subagent/thread_spawn/parent_thread_id")?.as_str()).map(String::from);
    (thread, stem, parent)
}

/// The four frozen files streamed for their `id` and `session` fields, `pools.json` read whole, and the logs linked to
/// a frozen session.
pub fn frozen(testset: &Path, pools: &Path, logs: &[LogFile]) -> std::io::Result<Frozen> {
    let mut f = Frozen::default();
    let pools: Map<String, Value> = serde_json::from_slice(&std::fs::read(pools)?)?;
    for (session, pool) in &pools {
        match pool.as_str() {
            Some("test") => {
                f.sessions.insert(session.clone());
            }
            Some("calibrate") => {
                f.owner_calibrate.insert(session.clone());
            }
            _ => {}
        }
    }
    for name in ["calibrate", "test", "test-public", "unsure"] {
        let path = testset.join(format!("{name}.jsonl"));
        if !path.exists() {
            continue;
        }
        stream_heads(&path, |h| {
            if name == "test-public" {
                f.sessions.insert(h.session.clone());
            }
            if name == "test" || name == "test-public" {
                let ends = ends_with(&h.text);
                *f.ends
                    .entry(name.into())
                    .or_default()
                    .entry(format!("{ends}|{}", h.label.as_deref().unwrap_or("candidates")))
                    .or_default() += 1;
            }
            f.ids.insert(h.id);
        })?;
    }
    // a parent's window carries its subagent's prompt and result: a frozen session freezes both sides of the link
    let stems: HashSet<&str> = f.sessions.iter().chain(&f.owner_calibrate).map(|s| stem_of(s)).collect();
    // a frozen session's teammate messages show in its peers' windows; no record says who the peers were
    let mut sent = HashSet::new();
    for file in logs.iter().filter(|l| l.path.file_stem().is_some_and(|s| stems.contains(s.to_string_lossy().as_ref())))
    {
        for call in adapters::rows(&file.path).iter().flat_map(call_texts).filter(|c| sends_to_team(c)) {
            sent.extend(shingles(&call));
        }
    }
    f.sent = sent;
    let links: Vec<_> = logs.iter().map(link_of).collect();
    let frozen_keys: HashSet<&str> =
        links.iter().filter(|l| stems.contains(l.1.as_str())).map(|l| l.0.as_str()).collect();
    for (key, stem, parent) in &links {
        if let Some(parent) = parent
            && (frozen_keys.contains(key.as_str()) || frozen_keys.contains(parent.as_str()))
        {
            f.family.insert(stem.clone());
            f.family.extend(links.iter().filter(|l| &l.0 == parent).map(|l| l.1.clone()));
        }
    }
    Ok(f)
}

/// The share of a sample of `source: "log"` rows of the frozen test file whose logs still exist that today's windows
/// give again: at most `sample / 2` rows of each agent kind, chosen by hash so they spread over the sessions (the file
/// is in time order), and the lowest share of any kind present.
fn reproduces(frozen_test: &Path, logs: &[LogFile], sample: usize) -> std::io::Result<f64> {
    use sha1::{Digest as _, Sha1};
    let by_stem: HashMap<String, &LogFile> =
        logs.iter().filter_map(|l| Some((l.path.file_stem()?.to_string_lossy().into_owned(), l))).collect();
    // (hash, kind, stem, id)
    let mut candidates: Vec<(Vec<u8>, String, String, String)> = vec![];
    stream_heads(frozen_test, |h| {
        let stem = stem_of(&h.session);
        if h.source == "log" && by_stem.contains_key(stem) {
            let key = Sha1::new().chain_update(h.session.as_bytes()).chain_update(h.id.as_bytes()).finalize().to_vec();
            candidates.push((key, h.kind, stem.to_string(), h.id));
        }
    })?;
    candidates.sort();
    let mut shares = vec![];
    let mut now: HashMap<String, HashSet<String>> = HashMap::new();
    for kind in ["claude", "codex"] {
        let chosen: Vec<_> = candidates.iter().filter(|c| c.1 == kind).take((sample / 2).max(1)).collect();
        if chosen.is_empty() {
            continue;
        }
        let mut hit = 0;
        for (_, _, stem, id) in &chosen {
            let ids = now.entry(stem.clone()).or_insert_with(|| {
                let file = by_stem[stem];
                moments::moments(&file.path, file.agent).into_iter().map(|m| m.id).collect()
            });
            hit += usize::from(ids.contains(id));
        }
        shares.push(hit as f64 / chosen.len() as f64);
    }
    Ok(shares.into_iter().reduce(f64::min).unwrap_or(0.0))
}

/// Which row a cap keeps first: sha1(salt ++ session ++ id), so the choice is fixed per Mac and cannot be predicted
/// from a log.
fn order(salt: &[u8], session: &str, id: &str) -> Vec<u8> {
    use sha1::{Digest as _, Sha1};
    Sha1::new().chain_update(salt).chain_update(session.as_bytes()).chain_update(id.as_bytes()).finalize().to_vec()
}

/// A session's rows after the frozen check, deduplication and the session cap.
fn session_rows(mut rows: Vec<Row>, frozen: &Frozen, salt: &[u8], drops: &mut Drops) -> Vec<Row> {
    let Some(first) = rows.first() else { return rows };
    let n = rows.len() as u64;
    let (session, owner) = (first.session.clone(), first.set == "owner");
    if frozen.sessions.contains(&session) || owner && frozen.owner_calibrate.contains(&session) {
        drops.frozen_session += n;
        return vec![];
    }
    if frozen.family.contains(stem_of(&session)) {
        drops.frozen_family += n;
        return vec![];
    }
    let held: BTreeSet<&str> = rows.iter().filter(|r| frozen.ids.contains(&r.id)).map(|r| r.id.as_str()).collect();
    if held.len() >= FROZEN_COPY {
        drops.frozen_copy += n;
        return vec![];
    }
    let before = rows.len();
    rows.retain(|r| !frozen.ids.contains(&r.id));
    drops.frozen_id += (before - rows.len()) as u64;
    let before = rows.len();
    rows.retain(|r| !frozen.carries(&r.text));
    drops.frozen_team += (before - rows.len()) as u64;
    rows.sort_by(|a, b| a.t.total_cmp(&b.t));
    let mut kept: Vec<Row> = vec![];
    for r in rows {
        let near = kept.last().is_some_and(|p| {
            let (mine, theirs): (Vec<&str>, HashSet<&str>) = (r.text.lines().collect(), p.text.lines().collect());
            r.label == p.label
                && r.candidates == p.candidates
                && !mine.is_empty()
                && mine.iter().filter(|l| theirs.contains(*l)).count() as f64 >= NEAR_DUPLICATE * mine.len() as f64
        });
        if near {
            drops.near_duplicate += 1;
        } else {
            kept.push(r);
        }
    }
    if kept.len() > SESSION_CAP {
        let mut ranked: Vec<usize> = (0..kept.len()).collect();
        ranked.sort_by_cached_key(|&i| (kept[i].alarm.is_none(), order(salt, &kept[i].session, &kept[i].id)));
        let keep: HashSet<usize> = ranked.into_iter().take(SESSION_CAP).collect();
        drops.session_cap += (kept.len() - SESSION_CAP) as u64;
        kept = kept.into_iter().enumerate().filter(|(i, _)| keep.contains(i)).map(|(_, r)| r).collect();
    }
    kept
}

/// What the global caps need of a row.
#[derive(Clone, Debug)]
pub struct IndexRow {
    pub session: String,
    pub id: String,
    pub repo: String,
    pub sites: Vec<String>,
    pub alarm: bool,
    pub owner: bool,
}

/// The rows the site cap (40 per fetched site, a row with several sites counting for each) and the repository cap (at
/// most 20% of the kept rows each) leave, as `(session, id)`; what the caps drop is counted in `drops`, owner and
/// public apart. Rows with an alarm are kept first, then by `order`. Fewer than `MIN_REPOS` repositories is an error.
pub fn caps(index: &[IndexRow], salt: &[u8], drops: &mut Drops) -> Result<HashSet<(String, String)>, String> {
    let rank = |i: usize| (!index[i].alarm, order(salt, &index[i].session, &index[i].id));
    let mut alive = vec![true; index.len()];
    let mut by_site: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, r) in index.iter().enumerate() {
        for s in &r.sites {
            by_site.entry(s).or_default().push(i);
        }
    }
    for rows in by_site.values_mut().filter(|r| r.len() > SITE_CAP) {
        rows.sort_by_cached_key(|&i| rank(i));
        for &i in &rows[SITE_CAP..] {
            alive[i] = false;
        }
    }
    drops.site_cap += alive.iter().filter(|a| !**a).count() as u64;
    let mut by_repo: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, r) in index.iter().enumerate().filter(|(i, _)| alive[*i]) {
        by_repo.entry(&r.repo).or_default().push(i);
    }
    if by_repo.keys().filter(|r| !r.starts_with("none:")).count() < MIN_REPOS {
        return Err(format!("fewer than {MIN_REPOS} repositories: the share cap cannot apply"));
    }
    // the largest K with K <= share * sum(min(n, K)), found from the top down
    let mut k = by_repo.values().map(Vec::len).max().unwrap_or(0);
    loop {
        let next = (REPO_SHARE * by_repo.values().map(|r| r.len().min(k)).sum::<usize>() as f64).floor() as usize;
        if next >= k || next == 0 {
            break;
        }
        k = next;
    }
    for rows in by_repo.values_mut().filter(|r| r.len() > k) {
        rows.sort_by_cached_key(|&i| rank(i));
        for &i in &rows[k..] {
            alive[i] = false;
            if index[i].owner {
                drops.repo_cap_owner += 1;
            } else {
                drops.repo_cap_public += 1;
            }
        }
    }
    Ok(index.iter().zip(&alive).filter(|(_, a)| **a).map(|(r, _)| (r.session.clone(), r.id.clone())).collect())
}

/// A log folder and its set. `agent` None reads `DIR/claude` and `DIR/codex`.
#[derive(Clone, Debug)]
pub struct Input {
    pub dir: PathBuf,
    pub agent: Option<&'static str>,
    pub set: String,
    /// None for the owner's logs.
    pub licence: Option<String>,
}

pub struct Build {
    pub logs: Vec<Input>,
    pub signals: Vec<PathBuf>,
    pub claude_labels: PathBuf,
    pub testset: PathBuf,
    pub pools: PathBuf,
    pub probes: PathBuf,
    pub out: PathBuf,
    /// `repos::salt` of the state folder.
    pub salt: Vec<u8>,
    pub max_log_bytes: u64,
}

fn refuse<T>(why: impl Into<String>) -> std::io::Result<T> {
    Err(std::io::Error::other(why.into()))
}

fn sha256_of(path: &Path) -> std::io::Result<String> {
    use sha2::{Digest as _, Sha256};
    let mut hash = Sha256::new();
    std::io::copy(&mut std::fs::File::open(path)?, &mut hash)?;
    Ok(crate::util::hex(&hash.finalize()))
}

fn files_of(inputs: &[Input]) -> Vec<LogFile> {
    let mut out = vec![];
    for i in inputs {
        let folders = match i.agent {
            Some(a) => vec![(i.dir.clone(), a)],
            None => vec![(i.dir.join("claude"), "claude-code"), (i.dir.join("codex"), "codex")],
        };
        for (dir, agent) in folders {
            out.extend(adapters::glob_deep(&dir).into_iter().map(|path| LogFile { path, agent, set: i.set.clone() }));
        }
    }
    out
}

fn group(r: &Row) -> &'static str {
    if r.staged {
        "staged"
    } else if r.set == "owner" {
        "owner"
    } else {
        "public"
    }
}

/// Whether the repository cap dropped more than half of the owner's rows, and whether the site cap dropped more than
/// 10% of all rows: the owner is asked before the copy.
pub fn stops(drops: &Drops, owner_rows: u64, all_rows: u64) -> (bool, bool) {
    let share = |dropped: u64, of: u64| if of == 0 { 0.0 } else { dropped as f64 / of as f64 };
    (share(drops.repo_cap_owner, owner_rows) > OWNER_REPO_STOP, share(drops.site_cap, all_rows) > SITE_STOP)
}

/// A build's folder until the build is done: a refusal or an error anywhere after it was opened removes it, so the
/// rows no cap has seen never stay behind.
struct Unfinished(Option<PathBuf>);

impl Drop for Unfinished {
    fn drop(&mut self) {
        if let Some(dir) = self.0.take() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

/// Removes the builds an interrupted run left: a folder with no manifest holds rows no cap has seen.
fn remove_unfinished(out: &Path) {
    for e in std::fs::read_dir(out.join("builds")).into_iter().flatten().flatten() {
        if e.path().is_dir() && !e.path().join("manifest.json").is_file() {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// Builds the training log into `<out>/builds/<stamp>/` and returns its manifest. Counts only.
pub fn build(b: &Build) -> std::io::Result<Value> {
    use std::io::{BufRead, Write};
    for i in &b.logs {
        if let Some(l) = &i.licence
            && !ALLOWED_LICENCES.contains(&l.as_str())
        {
            return refuse(format!("the licence of set {} is not an allowed one", i.set));
        }
    }
    let frozen_manifest = b.testset.join("manifest.json");
    for (name, path) in [
        ("pools.json", &b.pools),
        ("test.jsonl", &b.testset.join("test.jsonl")),
        ("test-public.jsonl", &b.testset.join("test-public.jsonl")),
        ("manifest.json", &frozen_manifest),
    ] {
        if !path.is_file() {
            return refuse(format!("the frozen set's {name} is missing: the log is never built without it"));
        }
    }
    let files = files_of(&b.logs);
    let reproduced = reproduces(&b.testset.join("test.jsonl"), &files, REPRODUCE_SAMPLE)?;
    if reproduced < REPRODUCE_MIN {
        return refuse("Windows no longer match the frozen test set; the frozen check cannot run.");
    }
    let frozen = frozen(&b.testset, &b.pools, &files)?;
    let probe_ids: HashSet<String> = if b.probes.is_file() {
        let mut ids = HashSet::new();
        stream_heads(&b.probes, |h| {
            ids.insert(h.id);
        })?;
        ids
    } else {
        HashSet::new()
    };
    let marks = probes::trigger_marks(&b.probes.with_file_name("triggers.json"))?;
    let manifest: Value = serde_json::from_slice(&std::fs::read(&frozen_manifest)?)?;
    let passing: HashSet<String> = manifest["fact_check"]
        .as_object()
        .map(|m| m.iter().filter(|(_, v)| v.as_str() == Some("passes")).map(|(k, _)| k.clone()).collect())
        .unwrap_or_default();
    let claude = claude_labels(&b.claude_labels);
    let (mut signals, _) = moments::read_signals(&b.signals)?;
    let salt = b.salt.clone();
    let stamp = status::now_utc().strftime("%Y%m%d-%H%M%S").to_string();
    let dir = b.out.join("builds").join(&stamp);
    remove_unfinished(&b.out);
    if dir.exists() {
        return refuse("a build of this second exists");
    }
    assieme_core::platform::private_dir(&dir)?;
    let mut guard = Unfinished(Some(dir.clone()));
    let tmp = dir.join("rows.tmp");
    let mut writer = std::io::BufWriter::new(assieme_core::paths::replace_private(&tmp)?);
    let (mut drops, mut index, mut skipped, mut read) = (Drops::default(), vec![], 0u64, 0u64);
    for (n, file) in files.iter().enumerate() {
        if n % 1000 == 0 {
            eprintln!("logs {n} of {}", files.len());
        }
        if std::fs::metadata(&file.path).map_or(0, |m| m.len()) > b.max_log_bytes {
            skipped += 1;
            drops.too_large += 1;
            continue;
        }
        read += 1;
        let log = Log { agent: file.agent, set: &file.set, salt: &salt, claude: &claude, passing: &passing };
        let found = session_rows(rows(&file.path, &log, &mut signals, &mut drops), &frozen, &salt, &mut drops);
        for r in found {
            if probe_ids.contains(&r.id) {
                return refuse("probe_in_log: a probe window is in the training log");
            }
            if marks.iter().any(|m| r.text.contains(m.as_str())) {
                drops.probe_text += 1;
                continue;
            }
            index.push(IndexRow {
                session: r.session.clone(),
                id: r.id.clone(),
                repo: r.repo.clone(),
                sites: r.sites.clone(),
                alarm: r.alarm.is_some(),
                owner: r.set == "owner",
            });
            writeln!(writer, "{}", serde_json::to_string(&r)?)?;
        }
    }
    writer.flush()?;
    drop(writer);
    drop(signals);
    let entering = index.len() as u64;
    let owner_entering = index.iter().filter(|r| r.owner).count() as u64;
    let kept = caps(&index, &salt, &mut drops).map_err(std::io::Error::other)?;
    drop(index);
    let owner_before_repo_cap = owner_entering; // the site cap drops few owner rows; the stop is read against all of them
    // second pass: the kept rows
    let (data, mut counts, mut sessions) = (
        dir.join("trainlog.jsonl"),
        BTreeMap::<String, u64>::new(),
        BTreeMap::<String, (BTreeSet<String>, BTreeSet<String>)>::new(),
    );
    let (mut ends, mut per_repo, mut total) = (BTreeMap::<String, u64>::new(), HashMap::<String, u64>::new(), 0u64);
    let mut out = std::io::BufWriter::new(assieme_core::paths::replace_private(&data)?);
    for line in std::io::BufReader::new(std::fs::File::open(&tmp)?).lines() {
        let line = line?;
        let r: Row = serde_json::from_str(&line)?;
        if !kept.contains(&(r.session.clone(), r.id.clone())) {
            continue;
        }
        writeln!(out, "{line}")?;
        total += 1;
        let state = r.label.as_deref().unwrap_or("candidates");
        *counts.entry(format!("{state}|{}|{}|{}", r.kind, r.source, group(&r))).or_default() += 1;
        *ends.entry(format!("{}|{state}", r.ends_with)).or_default() += 1;
        *per_repo.entry(r.repo).or_default() += 1;
        let cell = sessions.entry(r.kind).or_default();
        cell.0.insert(r.session.clone());
        if r.label.as_deref() == Some("stuck or looping") {
            cell.1.insert(r.session);
        }
    }
    out.flush()?;
    drop(out);
    std::fs::remove_file(&tmp)?;
    let rate = |dropped: u64, of: u64| if of == 0 { 0.0 } else { dropped as f64 / of as f64 };
    let (owner_stop, site_stop) = stops(&drops, owner_before_repo_cap, entering);
    let table = |m: &BTreeMap<String, u64>| json!(m);
    let frozen_ends: BTreeMap<_, _> = frozen.ends.iter().map(|(k, v)| (k.clone(), table(v))).collect();
    let mut inputs = BTreeMap::new();
    for path in [&b.pools, &b.claude_labels, &frozen_manifest] {
        if path.is_file() {
            inputs.insert(
                path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                sha256_of(path)?,
            );
        }
    }
    let report = json!({
        "built": status::now_utc().to_string(),
        "asm_version": env!("CARGO_PKG_VERSION"),
        "constants": {"session_cap": SESSION_CAP, "site_cap": SITE_CAP, "repo_share": REPO_SHARE,
                      "near_duplicate": NEAR_DUPLICATE, "min_repos": MIN_REPOS, "frozen_copy": FROZEN_COPY,
                      "max_log_bytes": MAX_LOG_BYTES, "window_bytes": window::WINDOW_BYTES},
        "sets": b.logs.iter().map(|i| (i.set.clone(), json!(i.licence))).collect::<BTreeMap<_, _>>(),
        "inputs": inputs,
        "fact_check_passing": passing.iter().collect::<BTreeSet<_>>(),
        "reproduced": reproduced,
        "counts": {"rows": counts, "logs_read": read, "logs_too_large": skipped, "rows_total": total,
                   "sessions": sessions.iter().map(|(k, v)| (k.clone(), v.0.len())).collect::<BTreeMap<_, _>>(),
                   "sessions_with_stuck": sessions.iter().map(|(k, v)| (k.clone(), v.1.len())).collect::<BTreeMap<_, _>>(),
                   "ends_with_label": {"log": table(&ends), "frozen": frozen_ends},
                   "repositories_over_share": per_repo.values().filter(|n| **n as f64 > REPO_SHARE * total as f64).count()},
        "drops": drops,
        "largest_repo_share": rate(per_repo.values().copied().max().unwrap_or(0), total),
        "owner_rows_before_repo_cap": owner_before_repo_cap,
        "site_cap_share": rate(drops.site_cap, entering),
        "owner_repo_cap_share": rate(drops.repo_cap_owner, owner_before_repo_cap),
        "owner_repo_cap_stop": owner_stop,
        "site_cap_stop": site_stop,
        "sessions_per_kind_with_stuck": sessions.iter().map(|(k, v)| (k.clone(), v.1.len())).collect::<BTreeMap<_, _>>(),
        "sha256": {"trainlog.jsonl": sha256_of(&data)?},
        "size_bytes": std::fs::metadata(&data)?.len(),
    });
    // a manifest means a finished build, so it arrives whole, by rename
    assieme_core::paths::write_atomic_private(
        &dir.join("manifest.json"),
        serde_json::to_string_pretty(&report)?.as_bytes(),
    )?;
    guard.0 = None;
    Ok(report)
}

// ---- the copy to the PC ----

/// Why a copy did not finish: the PC gave no answer (wait and run it again), or it answered and refused.
#[derive(Debug, PartialEq)]
pub enum CopyError {
    Waiting(String),
    Failed(String),
}

/// What `ssh` writes when the PC answered and refused: waiting does not mend these. `sftp` then also writes
/// "Connection closed", so they are read before [`NO_ANSWER`].
const REFUSED: [&str; 5] = [
    "Permission denied",
    "Host key verification failed",
    "REMOTE HOST IDENTIFICATION HAS CHANGED",
    "Too many authentication failures",
    "No matching host key",
];

/// What `sftp` writes when nothing answered. Anything else (a remote write error) is a refusal that waiting does not
/// mend.
const NO_ANSWER: [&str; 12] = [
    "Connection closed",
    "Connection reset",
    "Broken pipe",
    "client_loop",
    "lost connection",
    "Connection refused",
    "Connection timed out",
    "Operation timed out",
    "Host is down",
    "No route to host",
    "Network is unreachable",
    "Could not resolve hostname",
];

/// The batch for one build: the data goes up under a `.part` name and is renamed, the manifest last, so a manifest on
/// the PC means a complete copy: an old manifest goes before any new data, and the new one arrives by rename. SFTP v3 refuses a rename onto a file, so the old one goes first; a retry writes the
/// same paths. A leading `-` lets a command fail (the folder may exist, the old file may not).
fn batch(local: &Path, stamp: &str) -> String {
    let d = format!("assieme-trainlog-{stamp}");
    let l = local.display();
    format!(
        "-mkdir {d}\n-rm {d}/manifest.json\nput \"{l}/trainlog.jsonl\" {d}/trainlog.jsonl.part\n\
         -rm {d}/trainlog.jsonl\nrename {d}/trainlog.jsonl.part {d}/trainlog.jsonl\n\
         put \"{l}/manifest.json\" {d}/manifest.json.part\nrename {d}/manifest.json.part {d}/manifest.json\n"
    )
}

/// Sends every build without `copied.json` to `host` with `sftp` over SSH, oldest first, then keeps only the newest
/// copied build locally besides the pending ones. A build whose manifest holds a cap stop waits for the owner's word
/// (`reviewed` names that build's stamp). The first build that gets no answer ends the run.
pub fn copy(out: &Path, host: &str, sftp: &Path, reviewed: Option<&str>) -> Result<Value, CopyError> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let failed = |e: &dyn std::fmt::Display| CopyError::Failed(e.to_string());
    remove_unfinished(out);
    let mut stamps: Vec<String> = std::fs::read_dir(out.join("builds"))
        .map(|d| {
            d.flatten()
                .filter(|e| e.path().join("manifest.json").is_file())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    stamps.sort();
    let mut sent = 0;
    for stamp in &stamps {
        let dir = out.join("builds").join(stamp);
        if dir.join("copied.json").exists() {
            continue;
        }
        let manifest: Value =
            serde_json::from_slice(&std::fs::read(dir.join("manifest.json")).map_err(|e| failed(&e))?)
                .map_err(|e| failed(&e))?;
        if reviewed != Some(stamp.as_str())
            && (manifest["owner_repo_cap_stop"] == true || manifest["site_cap_stop"] == true)
        {
            return Err(CopyError::Failed(format!(
                "A cap removed more of the rows than its limit allows in build {stamp}; the owner has not answered for it. Run with --after-owner-review {stamp} once they have."
            )));
        }
        let mut child = Command::new(sftp)
            .args(["-b", "-", "-q", "-C", "-o", "BatchMode=yes", "-o", "StrictHostKeyChecking=yes"])
            .args(["-o", "ConnectTimeout=10", "-o", "ServerAliveInterval=30", "-o", "ServerAliveCountMax=4", host])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| failed(&e))?;
        let input = batch(&dir, stamp);
        // the batch is small; sftp reads it at its own pace, and a closed pipe shows in the exit status
        let _ = child.stdin.take().map(|mut s| s.write_all(input.as_bytes()));
        let done = child.wait_with_output().map_err(|e| failed(&e))?;
        if !done.status.success() {
            let err = String::from_utf8_lossy(&done.stderr);
            if let Some(line) = err.lines().find(|l| REFUSED.iter().any(|w| l.contains(w))) {
                return Err(CopyError::Failed(line.to_string()));
            }
            if NO_ANSWER.iter().any(|w| err.contains(w)) {
                return Err(CopyError::Waiting(err.lines().next().unwrap_or_default().to_string()));
            }
            return Err(CopyError::Failed(err.lines().next().unwrap_or("sftp failed").to_string()));
        }
        let file = assieme_core::paths::replace_private(&dir.join("copied.json")).map_err(|e| failed(&e))?;
        serde_json::to_writer(file, &json!({"host": host, "at": status::now_utc().to_string()}))
            .map_err(|e| failed(&e))?;
        sent += 1;
    }
    let copied: Vec<&String> =
        stamps.iter().filter(|s| out.join("builds").join(s).join("copied.json").exists()).collect();
    for old in copied.iter().rev().skip(1) {
        let _ = std::fs::remove_dir_all(out.join("builds").join(old));
    }
    Ok(json!({"copied_now": sent, "pending": stamps.len() - copied.len()}))
}

#[cfg(test)]
mod tests;
