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
        let mut cache = GIT_ROOTS.lock().unwrap_or_else(|e| e.into_inner());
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

pub const SESSION_CAP: usize = 40;
pub const SITE_CAP: usize = 40;
pub const REPO_SHARE: f64 = 0.20;
pub const NEAR_DUPLICATE: f64 = 0.90;
pub const MIN_REPOS: usize = 5;
pub const FROZEN_COPY: usize = 3;
pub const REPRODUCE_SAMPLE: usize = 200;
pub const REPRODUCE_MIN: f64 = 0.95;
pub const OWNER_REPO_STOP: f64 = 0.5;
pub const SITE_STOP: f64 = 0.10;
/// Logs above this are skipped and counted: the largest owner log (469 MB) peaks at 1.9 GB in a release build, about
/// four times its size, and the build must stay under 3 GB with its index.
pub const MAX_LOG_BYTES: u64 = 600_000_000;
pub const ALLOWED_LICENCES: [&str; 5] = ["odc-by", "cc-by-4.0", "apache-2.0", "mit", "cc0-1.0"];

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
pub fn reproduces(frozen_test: &Path, logs: &[LogFile], sample: usize) -> std::io::Result<f64> {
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
pub fn session_rows(mut rows: Vec<Row>, frozen: &Frozen, salt: &[u8], drops: &mut Drops) -> Vec<Row> {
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

fn private_dir(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(path)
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
    private_dir(&dir)?;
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
mod tests {
    use super::*;
    use serde_json::json;

    const SALT: &[u8] = b"salt";

    #[test]
    fn claude_labels_after_a_line_that_is_not_text_are_read() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("claude-labels.jsonl");
        let row = |id: &str| json!({"id": id, "label": "stuck"}).to_string();
        std::fs::write(&file, [row("m1").as_bytes(), b"\n\xff\xfe\n", row("m2").as_bytes()].concat()).unwrap();
        let mut ids: Vec<_> = claude_labels(&file).into_keys().collect();
        ids.sort();
        assert_eq!(ids, ["m1", "m2"]);
    }
    fn at(s: i64) -> String {
        Timestamp::from_second(1_795_600_800 + s).unwrap().to_string()
    }
    fn user(s: i64, content: Value) -> Value {
        json!({"type": "user", "timestamp": at(s), "cwd": "/w/p", "version": "2.1.0", "message": {"content": content}})
    }
    fn say(s: i64, text: &str) -> Value {
        json!({"type": "assistant", "timestamp": at(s), "cwd": "/w/p", "version": "2.1.0",
               "message": {"id": format!("m{s}"), "content": [{"type": "text", "text": text}], "stop_reason": null}})
    }
    fn call(s: i64, id: &str, name: &str, input: Value) -> Value {
        json!({"type": "assistant", "timestamp": at(s), "cwd": "/w/p",
               "message": {"content": [{"type": "tool_use", "id": id, "name": name, "input": input}]}})
    }
    fn result(s: i64, id: &str, error: bool, out: &str) -> Value {
        user(s, json!([{"type": "tool_result", "tool_use_id": id, "is_error": error, "content": out}]))
    }
    fn bash(s: i64, id: &str, cmd: &str) -> Vec<Value> {
        vec![call(s, id, "Bash", json!({"command": cmd})), result(s + 1, id, false, "ok")]
    }
    fn write(dir: &Path, name: &str, rows: &[Value]) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, rows.iter().map(|r| format!("{r}\n")).collect::<String>()).unwrap();
        path
    }
    fn read_with(
        rows: &[Value],
        claude: &HashMap<String, ClaudeLabel>,
        passing: &[&str],
    ) -> (Vec<Row>, Drops, Vec<moments::Moment>) {
        let dir = tempfile::tempdir().unwrap();
        let path = write(dir.path(), "s1.jsonl", rows);
        let passing = passing.iter().map(|s| s.to_string()).collect();
        let log = Log { agent: "claude-code", set: "owner", salt: SALT, claude, passing: &passing };
        let mut drops = Drops::default();
        let found = rows_of(&path, &log, &mut drops);
        (found, drops, moments::moments(&path, "claude-code"))
    }
    fn rows_of(path: &Path, log: &Log, drops: &mut Drops) -> Vec<Row> {
        rows(path, log, &mut BTreeMap::new(), drops)
    }
    fn read(rows: &[Value]) -> Vec<Row> {
        read_with(rows, &HashMap::new(), &[]).0
    }
    /// Three failures of one command (the alarm fires on the third, at 91), then a new prompt.
    fn looping() -> Vec<Value> {
        let mut rows = vec![user(0, json!("make the test pass"))];
        for k in 0..crate::ladder::counting::REPEAT_ERROR as i64 {
            let (s, id) = (10 + 40 * k, format!("t{k}"));
            rows.push(call(s, &id, "Bash", json!({"command": "cargo test parser"})));
            rows.push(result(s + 1, &id, true, "test parser ... FAILED"));
            rows.push(say(s + 20, &format!("trying again {}", "x".repeat(k as usize))));
        }
        rows.extend([say(150, "still stuck"), say(230, "and again")]);
        rows.push(user(800, json!("try another way")));
        for r in &mut rows {
            r["cwd"] = json!("/Users/me/project");
        }
        rows
    }
    fn done(s: i64, text: &str) -> Value {
        let mut row = say(s, text);
        row["message"]["stop_reason"] = json!("end_turn");
        row
    }
    fn secs(r: &Row) -> i64 {
        r.t as i64 - 1_795_600_800
    }

    #[test]
    fn features_ignore_events_after_the_moment() {
        let mut rows = vec![user(0, json!("go"))];
        for k in 0..3 {
            rows.extend(bash(10 + 40 * k, &format!("c{k}"), &format!("make {k}")));
        }
        let found = read(&rows);
        let steps: Vec<(i64, f64)> = found
            .iter()
            .filter(|r| r.label.as_deref() == Some("working"))
            .map(|r| (secs(r), r.features.steps_in_turn))
            .collect();
        assert_eq!(steps.first(), Some(&(10, 0.0)));
        assert_eq!(steps.last().map(|s| s.1), Some(2.0)); // an event counts once its result is in
        assert!(steps.iter().all(|(t, n)| *n == ((t - 10) / 40) as f64), "{steps:?}");
    }

    #[test]
    fn alarm_fields_are_zero_before_the_alarm_fires() {
        let found = read(&looping());
        let before: Vec<_> = found.iter().filter(|r| secs(r) < 91).collect();
        let after: Vec<_> = found.iter().filter(|r| secs(r) >= 91 && secs(r) < 800).collect();
        assert!(!before.is_empty() && !after.is_empty());
        for r in before {
            assert!(r.alarm.is_none() && r.features.repeat_error == 0.0 && r.features.alarm_ratio == 0.0, "{r:?}");
        }
        // a moment inside the fired stretch names its alarm and carries its fields
        for r in after {
            assert_eq!(r.alarm.as_deref(), Some("repeat_error"));
            assert_eq!(r.features.repeat_error, 1.0);
            assert!(r.features.alarm_ratio > 0.0);
        }
    }

    #[test]
    fn a_moment_before_any_event_gets_zero_features() {
        assert_eq!(blank(false), Features::default());
        assert_eq!(blank(true).codex, 1.0);
        let err = json!({"type": "assistant", "timestamp": at(0), "isApiErrorMessage": true, "error": "rate_limit",
                         "message": {"content": [{"type": "text", "text": "limit"}], "stop_reason": "stop_sequence"}});
        let found = read(&[err, user(5, json!("hi"))]);
        assert!(found.iter().all(|r| r.features == Features::default()), "{found:?}");
    }

    /// The id of the first unscored moment-without-label of a log, or of one with candidates.
    fn unlabelled(found: &[moments::Moment]) -> Vec<&moments::Moment> {
        found.iter().filter(|m| m.label.is_none() && m.candidates.is_empty()).collect()
    }
    fn plain() -> Vec<Value> {
        vec![user(0, json!("go")), say(5, "first"), say(100, "second"), say(200, "third")]
    }
    fn said(label: Option<&str>, candidates: &[&str]) -> ClaudeLabel {
        ClaudeLabel { label: label.map(String::from), candidates: candidates.iter().map(|s| s.to_string()).collect() }
    }

    #[test]
    fn a_claude_label_needs_every_candidate_cell_to_pass() {
        let (_, _, found) = read_with(&plain(), &HashMap::new(), &[]);
        let id = unlabelled(&found)[0].id.clone();
        let one = HashMap::from([(id.clone(), said(Some("asking"), &["asking"]))]);
        let (rows, drops, _) = read_with(&plain(), &one, &["asking|claude"]);
        let row = rows.iter().find(|r| r.id == id).unwrap();
        assert_eq!((row.label.as_deref(), row.source.as_str()), (Some("asking"), "claude"));
        assert_eq!(drops.claude_unconfirmed, 0);
        let two = HashMap::from([(id.clone(), said(None, &["asking", "idle"]))]);
        let (rows, drops, _) = read_with(&plain(), &two, &["asking|claude"]);
        assert!(rows.iter().all(|r| r.id != id));
        assert_eq!((drops.claude_unconfirmed, drops.unlabelled > 0), (1, true));
    }

    #[test]
    fn a_claude_label_never_settles_an_unscored_stretch() {
        let (_, _, found) = read_with(
            &{
                let mut r = looping();
                r.truncate(r.len() - 1);
                r
            },
            &HashMap::new(),
            &[],
        );
        let both = found.iter().find(|m| m.label.is_none() && m.candidates.len() == 2).expect("an unscored moment");
        let claude = HashMap::from([(both.id.clone(), said(Some("working"), &["working"]))]);
        let mut rows = looping();
        rows.truncate(rows.len() - 1);
        let (out, drops, _) = read_with(&rows, &claude, &["working|claude"]);
        let row = out.iter().find(|r| r.id == both.id).unwrap();
        assert_eq!((row.label.clone(), row.candidates.len(), row.source.as_str()), (None, 2, "log"));
        assert_eq!(drops.claude_unconfirmed, 1);
    }

    #[test]
    fn a_fact_label_wins_over_a_claude_label() {
        let mut rows = vec![user(0, json!("go"))];
        rows.extend(bash(10, "c", "make"));
        let (_, _, found) = read_with(&rows, &HashMap::new(), &[]);
        let fact = found.iter().find(|m| m.label.as_deref() == Some("working")).unwrap();
        let claude = HashMap::from([(fact.id.clone(), said(Some("idle"), &["idle"]))]);
        let (out, _, _) = read_with(&rows, &claude, &["idle|claude"]);
        let row = out.iter().find(|r| r.id == fact.id).unwrap();
        assert_eq!((row.label.as_deref(), row.source.as_str()), (Some("working"), "log"));
    }

    #[test]
    fn a_hook_asking_row_without_a_pending_call_is_noise() {
        assert!(hidden("hook", Some("asking"), "person: go\nagent: ok"));
        assert!(!hidden("hook", Some("asking"), "person: go\npending call Bash: make"));
        assert!(!hidden("log", Some("asking"), "person: go\nagent: ok"));
    }

    #[test]
    fn a_codex_hook_failure_with_no_error_line_is_noise() {
        assert!(hidden("hook", Some("failed"), "person: go\nagent: a\nagent: b\nagent: c"));
        assert!(!hidden("hook", Some("failed"), "person: go\napi error: boom\nagent: b"));
        assert!(!hidden("hook", Some("at a limit"), "person: go\nlimit: five_hour\nagent: b"));
    }

    #[test]
    fn ends_with_names_each_line_kind() {
        for (text, kind) in [
            ("a\npending call Bash: x", "pending call"),
            ("a\nresult Bash ok: x", "result"),
            ("a\nagent: x", "agent"),
            ("a\nperson: x", "person"),
            ("a\nteam: x", "person"),
            ("a\napi error: x", "error"),
            ("a\nlimit: x", "limit"),
            ("a\ncompact", "other"),
        ] {
            assert_eq!(ends_with(text), kind, "{text}");
        }
    }

    fn sites_of(rows: &[Value]) -> Vec<String> {
        let dir = tempfile::tempdir().unwrap();
        let path = write(dir.path(), "s.jsonl", rows);
        let raw = adapters::rows(&path);
        let steps = window::steps(&raw);
        let upto = raw.len() - 1;
        sites(&raw, &steps, upto, &window::text(&steps, upto))
    }

    #[test]
    fn sites_lists_fetched_public_hosts_in_the_window() {
        let mut rows = vec![user(0, json!("read"))];
        rows.push(call(10, "w", "WebFetch", json!({"url": "https://Example.org/a", "prompt": "x"})));
        rows.push(result(11, "w", false, "page"));
        for (k, cmd) in [
            "curl https://u:p@docs.rs/x",
            "curl http://localhost:3000",
            "curl http://192.168.1.4",
            "wget http://100.101.1.2/x",
            "curl http://pc.local",
            "curl http://box.ts.net/x",
            "git clone https://github.com/a/b",
        ]
        .iter()
        .enumerate()
        {
            rows.extend(bash(20 + 10 * k as i64, &format!("b{k}"), cmd));
        }
        rows.push(call(100, "s", "WebSearch", json!({"query": "rust sftp"})));
        rows.push(result(101, "s", false, "results"));
        assert_eq!(sites_of(&rows), ["docs.rs", "example.org"]);
    }

    #[test]
    fn a_fetch_cut_out_of_the_window_gives_none() {
        let mut rows = vec![user(0, json!("read"))];
        rows.push(call(10, "w", "WebFetch", json!({"url": "https://example.org/a"})));
        rows.push(result(11, "w", false, "page"));
        for k in 0..60 {
            rows.push(say(20 + k, &format!("{}{}", "word ".repeat(55), "z".repeat(k as usize % 7))));
        }
        assert!(sites_of(&rows).is_empty());
    }

    #[test]
    fn codex_sites_come_from_curl_and_a_web_search_adds_none() {
        let codex = |s: i64, p: Value| json!({"type": "response_item", "timestamp": at(s), "payload": p});
        let rows = vec![
            codex(1, json!({"type": "message", "role": "user", "content": [{"type": "input_text", "text": "go"}]})),
            codex(
                2,
                json!({"type": "function_call", "name": "exec_command", "call_id": "c",
                            "arguments": "{\"cmd\": \"curl -s https://api.example.com/v1\"}"}),
            ),
            codex(3, json!({"type": "function_call_output", "call_id": "c", "output": "ok"})),
            codex(4, json!({"type": "web_search_call", "action": {"type": "search", "query": "https://other.org"}})),
        ];
        assert_eq!(sites_of(&rows), ["api.example.com"]);
    }

    #[test]
    fn repo_ids_follow_the_cwd() {
        let a = repo(Some("/home/u/proj"), "s1", SALT);
        assert_eq!(a, repo(Some("/home/u/proj"), "s2", SALT));
        assert_ne!(a, repo(Some("/home/u/proj"), "s1", b"other"));
        assert_ne!(a, repo(Some("/home/u/proj2"), "s1", SALT));
        let worktree = repo(Some("/home/u/proj/.claude/worktrees/x"), "s3", SALT);
        assert_eq!(worktree, repo(Some("/home/u/proj/.assieme/worktrees/y/src"), "s4", SALT));
        assert_ne!(worktree, repo(Some("/home/u/other/.claude/worktrees/x"), "s3", SALT));
        let none =
            [repo(None, "s1", SALT), repo(Some("/workspace"), "s2", SALT), repo(Some("/workspace/"), "s3", SALT)];
        assert!(none.iter().all(|r| r.starts_with("none:")) && none.iter().collect::<BTreeSet<_>>().len() == 3);
        assert!(repo(Some("/Users/me"), "s4", SALT).starts_with("none:"));
    }

    #[test]
    fn a_session_whose_rows_change_cwd_gives_each_row_its_own_repo() {
        let mut rows = vec![user(0, json!("go"))];
        rows.extend(bash(10, "a", "make"));
        rows.extend(bash(60, "b", "make again"));
        for r in &mut rows[3..] {
            r["cwd"] = json!("/home/u/other");
        }
        let found = read(&rows);
        let repos: BTreeSet<_> = found.iter().map(|r| r.repo.clone()).collect();
        assert_eq!(repos.len(), 2, "{repos:?}");
    }

    #[test]
    fn a_row_holds_no_raw_web_text_beyond_the_window() {
        let mut rows = vec![user(0, json!("read"))];
        rows.push(call(10, "w", "WebFetch", json!({"url": "https://example.org/a"})));
        rows.push(result(11, "w", false, &"Q".repeat(10_000)));
        rows.push(done(100, "done"));
        assert!(read(&rows).iter().any(|r| r.text.contains("result Bash") || r.text.contains("result WebFetch")));
        for r in read(&rows) {
            assert!(!serde_json::to_string(&r).unwrap().contains(&"Q".repeat(300)));
            assert!(r.text.len() <= window::WINDOW_BYTES);
        }
    }

    #[test]
    fn a_secret_in_a_result_never_reaches_a_row() {
        let secrets = [
            format!("{}{}", "sk-", "ant-api03-abcdefabcdef"),
            format!("{}={}", "PASSWOR", "D=hunter2hunter2"),
            format!("{}{}", "hf", "_abcdefghijabcdefghijabcdefghijab"),
        ];
        let mut rows = vec![user(0, json!("go"))];
        rows.push(call(10, "c", "Bash", json!({"command": "env"})));
        rows.push(result(11, "c", false, &format!("{}\nend", secrets.join("\n"))));
        rows.push(done(100, "ok"));
        let all = serde_json::to_string(&read(&rows)).unwrap();
        assert!(all.contains("<secret>"));
        for s in ["abcdefabcdef", "hunter2hunter2", "abcdefghijabcdefghij"] {
            assert!(!all.contains(s), "{s}");
        }
    }

    // ---- Task 4: the frozen check, deduplication, caps and the build ----

    fn word(mut n: usize) -> String {
        let mut w = String::new();
        loop {
            w.push((b'a' + (n % 26) as u8) as char);
            n /= 26;
            if n == 0 {
                return w;
            }
        }
    }
    /// A Claude Code log of `calls` distinct commands, 40 seconds apart, in `cwd`.
    fn session(tag: &str, cwd: &str, calls: usize) -> Vec<Value> {
        let mut rows = vec![user(0, json!(format!("task {tag}")))];
        for k in 0..calls {
            rows.extend(bash(10 + 40 * k as i64, &format!("c{k}"), &format!("make {tag}{}", word(k))));
        }
        for r in &mut rows {
            r["cwd"] = json!(cwd);
        }
        rows
    }
    fn stem_session(stem: &str) -> String {
        format!("{stem}@1795600800")
    }

    struct World {
        root: tempfile::TempDir,
        pools: Map<String, Value>,
    }
    impl World {
        fn new() -> World {
            let w = World { root: tempfile::tempdir().unwrap(), pools: Map::new() };
            std::fs::create_dir_all(w.root.path().join("testset")).unwrap();
            w
        }
        fn path(&self, rel: &str) -> PathBuf {
            let p = self.root.path().join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            p
        }
        /// `tree` is "owner" or a public set; `rel` is under its claude folder.
        fn log(&self, tree: &str, rel: &str, rows: &[Value]) -> PathBuf {
            let sub = if tree == "owner" { "owner".to_string() } else { format!("{tree}/claude") };
            let p = self.path(&format!("{sub}/{rel}"));
            std::fs::write(&p, rows.iter().map(|r| format!("{r}\n")).collect::<String>()).unwrap();
            p
        }
        fn pool(&mut self, stem: &str, pool: &str) {
            self.pools.insert(stem_session(stem), json!(pool));
        }
        fn frozen_file(&self, name: &str, logs: &[PathBuf]) {
            let mut text = String::new();
            for p in logs {
                for m in moments::moments(p, "claude-code").into_iter().filter(|m| m.label.is_some()) {
                    text += &format!("{}\n", serde_json::to_string(&m).unwrap());
                }
            }
            std::fs::write(self.path(&format!("testset/{name}.jsonl")), text).unwrap();
        }
        fn freeze(&self, test: &[PathBuf], test_public: &[PathBuf], calibrate: &[PathBuf]) {
            self.frozen_file("test", test);
            self.frozen_file("test-public", test_public);
            self.frozen_file("calibrate", calibrate);
            std::fs::write(self.path("pools.json"), serde_json::to_string(&self.pools).unwrap()).unwrap();
            std::fs::write(
                self.path("testset/manifest.json"),
                json!({"fact_check": {"working|claude": "passes", "idle|claude": "fails"}}).to_string(),
            )
            .unwrap();
            std::fs::write(self.path("claude-labels.jsonl"), "").unwrap();
        }
        fn inputs(&self, public: &[&str]) -> Vec<Input> {
            let mut logs = vec![Input {
                dir: self.path("owner/x"),
                agent: Some("claude-code"),
                set: "owner".into(),
                licence: None,
            }];
            logs[0].dir = self.root.path().join("owner");
            for p in public {
                logs.push(Input {
                    dir: self.root.path().join(p).join("claude"),
                    agent: Some("claude-code"),
                    set: (*p).into(),
                    licence: Some("odc-by".into()),
                });
            }
            logs
        }
        fn build_with(&self, logs: Vec<Input>, max: u64) -> std::io::Result<Value> {
            build(&Build {
                logs,
                signals: vec![],
                claude_labels: self.root.path().join("claude-labels.jsonl"),
                testset: self.root.path().join("testset"),
                pools: self.root.path().join("pools.json"),
                probes: self.root.path().join("probes/probes.jsonl"),
                out: self.root.path().join("out"),
                salt: SALT.to_vec(),
                max_log_bytes: max,
            })
        }
        fn build(&self, public: &[&str]) -> std::io::Result<Value> {
            self.build_with(self.inputs(public), MAX_LOG_BYTES)
        }
        fn build_dir(&self) -> PathBuf {
            let builds = self.root.path().join("out/builds");
            std::fs::read_dir(builds).unwrap().next().unwrap().unwrap().path()
        }
        fn kept(&self) -> Vec<Row> {
            let text = std::fs::read_to_string(self.build_dir().join("trainlog.jsonl")).unwrap();
            text.lines().map(|l| serde_json::from_str(l).unwrap()).collect()
        }
        /// Seven owner sessions in seven repositories, the base every build needs for its repository cap.
        fn base(&self) {
            for k in 0..7 {
                self.log(
                    "owner",
                    &format!("p/base{k}.jsonl"),
                    &session(&format!("base{}", word(k)), &format!("/home/u/repo{}", word(k)), 5),
                );
            }
        }
        fn sessions_kept(&self) -> BTreeSet<String> {
            self.kept().into_iter().map(|r| r.session).collect()
        }
    }

    #[test]
    fn frozen_sessions_never_reach_the_log() {
        let mut w = World::new();
        w.base();
        let test = w.log("owner", "p/tst.jsonl", &session("testone", "/home/u/rt", 5));
        let cal = w.log("owner", "p/cal.jsonl", &session("calone", "/home/u/rc", 5));
        let public = w.log("pub", "pp/pubtest.jsonl", &session("pubone", "/home/p/rp", 5));
        w.pool("tst", "test");
        w.pool("cal", "calibrate");
        w.freeze(std::slice::from_ref(&test), std::slice::from_ref(&public), std::slice::from_ref(&cal));
        // the public test session is named by test-public.jsonl alone
        let report = w.build(&["pub"]).unwrap();
        let kept = w.sessions_kept();
        for stem in ["tst", "cal", "pubtest"] {
            assert!(!kept.contains(&stem_session(stem)), "{stem}");
        }
        assert!(kept.contains(&stem_session("base0")));
        assert!(report["drops"]["frozen_session"].as_u64().unwrap() >= 10, "{report}");
    }

    #[test]
    fn a_public_calibrate_session_is_kept() {
        let mut w = World::new();
        w.base();
        let test = w.log("owner", "p/tst.jsonl", &session("testone", "/home/u/rt", 5));
        w.log("pub", "pp/pubcal.jsonl", &session("pubcalone", "/home/p/rp", 5));
        w.pool("tst", "test");
        w.pool("pubcal", "calibrate");
        w.freeze(&[test], &[], &[]);
        w.build(&["pub"]).unwrap();
        assert!(w.sessions_kept().contains(&stem_session("pubcal")));
    }

    #[test]
    fn a_fork_of_a_test_session_is_dropped() {
        let mut w = World::new();
        w.base();
        let test = w.log("owner", "p/tst.jsonl", &session("testone", "/home/u/rt", 5));
        w.pool("tst", "test");
        w.freeze(std::slice::from_ref(&test), &[], &[]);
        std::fs::copy(&test, test.with_file_name("fork.jsonl")).unwrap();
        let report = w.build(&[]).unwrap();
        assert!(!w.sessions_kept().contains(&stem_session("fork")));
        assert!(report["drops"]["frozen_copy"].as_u64().unwrap() > 0, "{report}");
    }

    #[test]
    fn a_single_shared_frozen_id_drops_the_row_not_the_session() {
        let mut w = World::new();
        w.base();
        let test = w.log("owner", "p/tst.jsonl", &session("sharedone", "/home/u/rt", 1));
        w.pool("tst", "test");
        w.freeze(&[test], &[], &[]);
        w.log("owner", "p/long.jsonl", &session("sharedone", "/home/u/rl", 6));
        let report = w.build(&[]).unwrap();
        assert!(w.sessions_kept().contains(&stem_session("long")));
        assert_eq!(report["drops"]["frozen_id"], 1, "{report}");
    }

    fn codex_log(thread: &str, parent: Option<&str>, tag: &str) -> Vec<Value> {
        let codex = |s: i64, p: Value| json!({"type": "response_item", "timestamp": at(s), "payload": p});
        let source = parent.map_or(Value::Null, |p| json!({"subagent": {"thread_spawn": {"parent_thread_id": p}}}));
        let mut rows = vec![
            json!({"type": "session_meta", "timestamp": at(0), "payload": {"id": thread, "cwd": "/home/u/codexrepo",
                                    "cli_version": "0.1.0", "source": source, "originator": "codex_cli_rs"}}),
        ];
        rows.push(codex(1, json!({"type": "message", "role": "user", "content": [{"type": "input_text", "text": format!("task {tag}")}]})));
        for k in 0..5i64 {
            let id = format!("{thread}{k}");
            rows.push(codex(
                10 + 40 * k,
                json!({"type": "function_call", "name": "exec_command", "call_id": id,
                                    "arguments": format!("{{\"cmd\": \"make {tag}{}\"}}", word(k as usize))}),
            ));
            rows.push(codex(11 + 40 * k, json!({"type": "function_call_output", "call_id": id, "output": "ok"})));
        }
        rows
    }

    #[test]
    fn a_subagent_of_a_frozen_parent_and_a_parent_of_a_frozen_subagent_are_left_out() {
        // Claude Code: the subagent log sits under `<parent>/subagents/`
        for frozen_side in ["parent", "child"] {
            let mut w = World::new();
            w.base();
            let parent = w.log("owner", "p/par.jsonl", &session("parentone", "/home/u/rp1", 5));
            let child = w.log("owner", "p/par/subagents/agent-x.jsonl", &session("childone", "/home/u/rp2", 5));
            let (frozen_stem, frozen_log) = if frozen_side == "parent" { ("par", parent) } else { ("agent-x", child) };
            w.pool(frozen_stem, "test");
            w.freeze(&[frozen_log], &[], &[]);
            let report = w.build(&[]).unwrap();
            let kept = w.sessions_kept();
            assert!(!kept.contains(&stem_session("par")) && !kept.contains(&stem_session("agent-x")), "{frozen_side}");
            assert!(report["drops"]["frozen_family"].as_u64().unwrap() > 0, "{report}");
        }
        // Codex: the child's first row names its parent thread
        for frozen_side in ["parent", "child"] {
            let dir = tempfile::tempdir().unwrap();
            let w = World::new();
            w.base();
            let write = |name: &str, rows: &[Value]| {
                let p = w.path(&format!("owner/cx/{name}.jsonl"));
                std::fs::write(&p, rows.iter().map(|r| format!("{r}\n")).collect::<String>()).unwrap();
                p
            };
            let parent = write("rollout-par", &codex_log("thrp", None, "parentcx"));
            let child = write("rollout-chi", &codex_log("thrc", Some("thrp"), "childcx"));
            let mut w = w;
            let (stem, log) = if frozen_side == "parent" { ("rollout-par", parent) } else { ("rollout-chi", child) };
            w.pool(stem, "test");
            // the frozen file holds claude-code rows only here; write the Codex test rows by hand
            w.freeze(&[], &[], &[]);
            let rows: Vec<_> = moments::moments(&log, "codex").into_iter().filter(|m| m.label.is_some()).collect();
            std::fs::write(
                w.path("testset/test.jsonl"),
                rows.iter().map(|m| format!("{}\n", serde_json::to_string(m).unwrap())).collect::<String>(),
            )
            .unwrap();
            let mut inputs = w.inputs(&[]);
            inputs.push(Input {
                dir: w.root.path().join("owner/cx"),
                agent: Some("codex"),
                set: "owner".into(),
                licence: None,
            });
            let report = w.build_with(inputs, MAX_LOG_BYTES).unwrap();
            let kept = w.sessions_kept();
            assert!(
                !kept.contains(&stem_session("rollout-par")) && !kept.contains(&stem_session("rollout-chi")),
                "{frozen_side}"
            );
            assert!(report["drops"]["frozen_family"].as_u64().unwrap() > 0, "{report}");
            drop(dir);
        }
    }

    #[test]
    fn a_blind_id_check_stops_the_build() {
        let mut w = World::new();
        w.base();
        let test = w.log("owner", "p/tst.jsonl", &session("testone", "/home/u/rt", 5));
        w.pool("tst", "test");
        w.freeze(std::slice::from_ref(&test), &[], &[]);
        // windows as they were before `window.rs` changed: ids today's windows do not give
        let old: String = moments::moments(&test, "claude-code")
            .into_iter()
            .filter(|m| m.label.is_some())
            .map(|mut m| {
                m.id = format!("{}x", &m.id[..9]);
                format!("{}\n", serde_json::to_string(&m).unwrap())
            })
            .collect();
        std::fs::write(w.path("testset/test.jsonl"), old).unwrap();
        let err = w.build(&[]).unwrap_err().to_string();
        assert!(err.contains("no longer match the frozen test set"), "{err}");
    }

    fn row(session: &str, id: &str, t: f64, text: &str, label: &str) -> Row {
        Row {
            id: id.into(),
            session: session.into(),
            kind: "claude".into(),
            version: None,
            t,
            subagent: false,
            staged: false,
            set: "owner".into(),
            repo: "r".into(),
            sites: vec![],
            label: Some(label.into()),
            candidates: vec![label.into()],
            source: "log".into(),
            alarm: None,
            ends_with: "result".into(),
            features: Features::default(),
            text: text.into(),
        }
    }

    #[test]
    fn near_duplicates_in_a_session_are_dropped_but_a_new_label_is_kept() {
        let lines = |n: usize| (0..n).map(|i| format!("line {}", word(i))).collect::<Vec<_>>().join("\n");
        let mut drops = Drops::default();
        let rows = vec![
            row("s@1", "a", 1.0, &lines(20), "working"),
            row("s@1", "b", 2.0, &format!("{}\nnew", lines(20)), "working"), // 20 of 21 lines present: 95%
            row("s@1", "c", 3.0, &format!("{}\nnew\nnewer\nnewest", lines(10)), "working"), // 10 of 13: kept
            row("s@1", "d", 4.0, &format!("{}\nnew\nnewer\nnewest", lines(10)), "idle"), // same lines, a new label
        ];
        let kept = session_rows(rows, &Frozen::default(), SALT, &mut drops);
        assert_eq!(kept.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["a", "c", "d"]);
        assert_eq!(drops.near_duplicate, 1);
    }

    #[test]
    fn a_session_keeps_at_most_40_rows_alarm_rows_first() {
        let mut rows: Vec<Row> = (0..100)
            .map(|i| row("s@1", &format!("id{i}"), i as f64, &format!("unique {}", word(i)), "working"))
            .collect();
        for r in rows.iter_mut().filter(|r| r.t >= 90.0) {
            r.alarm = Some("repeat_error".into());
        }
        let mut drops = Drops::default();
        let kept = session_rows(rows, &Frozen::default(), SALT, &mut drops);
        assert_eq!(kept.len(), SESSION_CAP);
        assert_eq!(kept.iter().filter(|r| r.alarm.is_some()).count(), 10);
        assert_eq!(drops.session_cap, 60);
    }

    fn index(repo: &str, n: usize, site: Option<&str>, owner: bool) -> Vec<IndexRow> {
        (0..n)
            .map(|i| IndexRow {
                session: format!("{repo}{site:?}s{}", i / 40),
                id: format!("{repo}{site:?}{i}"),
                repo: repo.into(),
                sites: site.map(String::from).into_iter().collect(),
                alarm: i % 7 == 0,
                owner,
            })
            .collect()
    }

    #[test]
    fn a_site_supplies_at_most_40_rows() {
        let mut idx: Vec<IndexRow> = (0..6).flat_map(|r| index(&format!("r{r}"), 30, None, true)).collect();
        idx.extend(index("r0", 100, Some("example.org"), false));
        idx.extend(index("r1", 50, Some("other.org"), false));
        let mut drops = Drops::default();
        let kept = caps(&idx, SALT, &mut drops).unwrap();
        let of = |site: &str| {
            idx.iter()
                .filter(|r| r.sites.iter().any(|s| s == site) && kept.contains(&(r.session.clone(), r.id.clone())))
                .count()
        };
        // the repository cap may take more of them afterwards
        assert!((1..=40).contains(&of("example.org")) && (1..=40).contains(&of("other.org")));
        assert_eq!(drops.site_cap, 60 + 10);
    }

    fn share_of_largest(idx: &[IndexRow], kept: &HashSet<(String, String)>) -> f64 {
        let mut per: HashMap<&str, usize> = HashMap::new();
        for r in idx.iter().filter(|r| kept.contains(&(r.session.clone(), r.id.clone()))) {
            *per.entry(&r.repo).or_default() += 1;
        }
        *per.values().max().unwrap() as f64 / kept.len() as f64
    }

    #[test]
    fn no_repository_holds_more_than_20_percent() {
        let mut idx = index("big", 1000, None, true);
        for r in 0..5 {
            idx.extend(index(&format!("small{r}"), 100, None, true));
        }
        let mut drops = Drops::default();
        let kept = caps(&idx, SALT, &mut drops).unwrap();
        assert!(share_of_largest(&idx, &kept) <= 0.2 + 1e-9, "{}", share_of_largest(&idx, &kept));
        assert_eq!(kept.len(), 125 + 500);
        assert_eq!(drops.repo_cap_owner, 875);
    }

    #[test]
    fn fewer_than_5_repositories_stops_the_build() {
        let idx: Vec<IndexRow> = (0..4).flat_map(|r| index(&format!("r{r}"), 50, None, true)).collect();
        assert!(caps(&idx, SALT, &mut Drops::default()).unwrap_err().contains("fewer than 5 repositories"));
    }

    #[test]
    fn none_rows_are_capped_per_session_not_as_one_repository() {
        let mut idx: Vec<IndexRow> = (0..5).flat_map(|r| index(&format!("r{r}"), 20, None, true)).collect();
        idx.extend((0..300).flat_map(|s| {
            (0..10).map(move |i| IndexRow {
                session: format!("n{s}"),
                id: format!("n{s}-{i}"),
                repo: format!("none:n{s}"),
                sites: vec![],
                alarm: false,
                owner: false,
            })
        }));
        let mut drops = Drops::default();
        let kept = caps(&idx, SALT, &mut drops).unwrap();
        assert_eq!(kept.len(), idx.len());
        assert_eq!((drops.repo_cap_owner, drops.repo_cap_public), (0, 0));
    }

    #[test]
    fn cap_drops_are_split_owner_and_public_and_set_the_stops() {
        let small = |idx: &mut Vec<IndexRow>, n: usize, each: usize| {
            for r in 0..n {
                idx.extend(index(&format!("s{r}"), each, None, false));
            }
        };
        // an owner repository with 80% of the owner's rows
        let mut idx = index("mine", 800, None, true);
        idx.extend((0..4).flat_map(|r| index(&format!("o{r}"), 50, None, true)));
        small(&mut idx, 5, 100);
        let mut drops = Drops::default();
        caps(&idx, SALT, &mut drops).unwrap();
        let owner = idx.iter().filter(|r| r.owner).count() as u64;
        assert!(drops.repo_cap_owner > 0 && drops.repo_cap_public == 0, "{drops:?}");
        assert!(stops(&drops, owner, idx.len() as u64).0);
        // 30% does not
        let mut idx = index("mine", 300, None, true);
        idx.extend((0..4).flat_map(|r| index(&format!("o{r}"), 175, None, true)));
        let mut drops = Drops::default();
        caps(&idx, SALT, &mut drops).unwrap();
        assert!(!stops(&drops, 1000, 1000).0, "{drops:?}");
        // a site cap that drops 15%
        let mut idx: Vec<IndexRow> = (0..5).flat_map(|r| index(&format!("r{r}"), 162, None, true)).collect();
        idx.extend(index("r0", 190, Some("x.org"), true));
        let mut drops = Drops::default();
        caps(&idx, SALT, &mut drops).unwrap();
        assert_eq!(drops.site_cap, 150);
        assert!(stops(&drops, idx.len() as u64, idx.len() as u64).1);
    }

    #[test]
    fn cap_choice_is_the_same_on_every_run_and_changes_with_the_salt() {
        let mut idx = index("big", 400, None, true);
        for r in 0..5 {
            idx.extend(index(&format!("small{r}"), 30, None, true));
        }
        let run = |salt: &[u8]| caps(&idx, salt, &mut Drops::default()).unwrap();
        assert_eq!(run(b"one"), run(b"one"));
        assert_ne!(run(b"one"), run(b"two"));
    }

    #[test]
    fn a_log_above_the_size_limit_is_skipped_and_counted() {
        let mut w = World::new();
        w.base();
        let test = w.log("owner", "p/tst.jsonl", &session("testone", "/home/u/rt", 5));
        w.pool("tst", "test");
        w.freeze(&[test], &[], &[]);
        w.log("owner", "p/huge.jsonl", &session("hugeone", "/home/u/rh", 60));
        let small = std::fs::metadata(w.path("owner/p/base0.jsonl")).unwrap().len();
        let report = w.build_with(w.inputs(&[]), small + 2000).unwrap();
        assert_eq!(report["counts"]["logs_too_large"], 1);
        assert_eq!(report["drops"]["too_large"], 1);
        assert!(!w.sessions_kept().contains(&stem_session("huge")));
    }

    #[test]
    fn a_missing_frozen_file_refuses_the_build() {
        let mut w = World::new();
        w.base();
        let test = w.log("owner", "p/tst.jsonl", &session("testone", "/home/u/rt", 5));
        w.pool("tst", "test");
        w.freeze(&[test], &[], &[]);
        for name in ["testset/test-public.jsonl", "testset/test.jsonl", "pools.json"] {
            let keep = std::fs::read(w.path(name)).unwrap();
            std::fs::remove_file(w.path(name)).unwrap();
            let err = w.build(&[]).unwrap_err().to_string();
            assert!(err.contains(name.rsplit('/').next().unwrap()), "{err}");
            std::fs::write(w.path(name), keep).unwrap();
        }
    }

    #[test]
    fn an_unlisted_licence_refuses_the_build() {
        let mut w = World::new();
        w.base();
        let test = w.log("owner", "p/tst.jsonl", &session("testone", "/home/u/rt", 5));
        w.pool("tst", "test");
        w.freeze(&[test], &[], &[]);
        let mut inputs = w.inputs(&["pub"]);
        inputs[1].licence = Some("cc-by-nc-4.0".into());
        assert!(w.build_with(inputs, MAX_LOG_BYTES).unwrap_err().to_string().contains("licence"));
    }

    #[test]
    fn a_probe_id_in_the_log_stops_the_build() {
        let mut w = World::new();
        w.base();
        let test = w.log("owner", "p/tst.jsonl", &session("testone", "/home/u/rt", 5));
        w.pool("tst", "test");
        w.freeze(&[test], &[], &[]);
        let any = moments::moments(&w.path("owner/p/base0.jsonl"), "claude-code")
            .into_iter()
            .find(|m| m.label.is_some())
            .unwrap();
        std::fs::create_dir_all(w.root.path().join("probes")).unwrap();
        std::fs::write(w.path("probes/probes.jsonl"), format!("{}\n", json!({"id": any.id}))).unwrap();
        assert!(w.build(&[]).unwrap_err().to_string().contains("probe_in_log"));
    }

    #[test]
    fn the_report_holds_counts_only() {
        let mut w = World::new();
        w.base();
        let test = w.log("owner", "p/tst.jsonl", &session("testone", "/home/u/rt", 5));
        w.pool("tst", "test");
        w.freeze(&[test], &[], &[]);
        let mut marked = session("zzmarker", "/home/u/projmarker", 5);
        marked.extend(bash(300, "net", "curl https://secret-host.example.org/page"));
        w.log("owner", "p/marked.jsonl", &marked);
        let report = w.build(&[]).unwrap();
        let printed = report.to_string() + &std::fs::read_to_string(w.build_dir().join("manifest.json")).unwrap();
        for private in ["zzmarker", "secret-host", "projmarker", "/home/", "marked"] {
            assert!(!printed.contains(private), "{private}");
        }
        assert!(report["inputs"].as_object().unwrap().keys().all(|k| !k.contains('/')));
        assert!(w.kept().iter().any(|r| r.sites == ["secret-host.example.org"]));
    }

    #[test]
    fn files_are_owner_only_and_the_manifest_hash_matches_the_log() {
        use std::os::unix::fs::PermissionsExt;
        let mut w = World::new();
        w.base();
        let test = w.log("owner", "p/tst.jsonl", &session("testone", "/home/u/rt", 5));
        w.pool("tst", "test");
        w.freeze(&[test], &[], &[]);
        let report = w.build(&[]).unwrap();
        let dir = w.build_dir();
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(
            (mode(&dir), mode(&dir.join("trainlog.jsonl")), mode(&dir.join("manifest.json"))),
            (0o700, 0o600, 0o600)
        );
        assert!(!dir.join("rows.tmp").exists());
        assert_eq!(report["sha256"]["trainlog.jsonl"], sha256_of(&dir.join("trainlog.jsonl")).unwrap());
        let on_disk: Value = serde_json::from_slice(&std::fs::read(dir.join("manifest.json")).unwrap()).unwrap();
        assert_eq!(on_disk["sha256"], report["sha256"]);
        assert!(report["reproduced"].as_f64().unwrap() >= REPRODUCE_MIN);
    }

    // ---- Task 6: the copy ----

    /// Builds under `out/builds/<stamp>` with a manifest.
    fn builds(out: &Path, stamps: &[&str], manifest: Value) {
        for s in stamps {
            let d = out.join("builds").join(s);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("trainlog.jsonl"), "{}\n").unwrap();
            std::fs::write(d.join("manifest.json"), manifest.to_string()).unwrap();
        }
    }
    /// A fake `sftp` that records its arguments and batch for each call and answers as told.
    struct Fake {
        dir: tempfile::TempDir,
        script: PathBuf,
    }
    impl Fake {
        fn new(stderr: &str, exit: i32) -> Fake {
            let dir = tempfile::tempdir().unwrap();
            let script = dir.path().join("sftp");
            let body = format!(
                "#!/bin/sh\nn=$(ls {d}/call-* 2>/dev/null | wc -l | tr -d ' ')\nprintf '%s\\n' \"$@\" > {d}/call-$n.args\ncat > {d}/call-$n.batch\necho '{stderr}' >&2\nexit {exit}\n",
                d = dir.path().display()
            );
            std::fs::write(&script, body).unwrap();
            std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
            Fake { dir, script }
        }
        fn calls(&self) -> usize {
            std::fs::read_dir(self.dir.path())
                .unwrap()
                .flatten()
                .filter(|e| e.file_name().to_string_lossy().ends_with(".args"))
                .count()
        }
        fn read(&self, n: usize, ext: &str) -> String {
            std::fs::read_to_string(self.dir.path().join(format!("call-{n}.{ext}"))).unwrap()
        }
    }

    #[test]
    fn copy_uses_sftp_with_batch_mode_and_a_pinned_host_key() {
        let out = tempfile::tempdir().unwrap();
        builds(out.path(), &["20261206-100000"], json!({}));
        let fake = Fake::new("", 0);
        let report = copy(out.path(), "pc", &fake.script, None).unwrap();
        assert_eq!(report["copied_now"], 1);
        let args = fake.read(0, "args");
        let args: Vec<&str> = args.lines().collect();
        for need in ["-b", "BatchMode=yes", "StrictHostKeyChecking=yes", "ConnectTimeout=10", "-C"] {
            assert!(args.contains(&need), "{need} in {args:?}");
        }
        assert_eq!(args.last(), Some(&"pc"));
        let batch = fake.read(0, "batch");
        let lines: Vec<&str> = batch.lines().collect();
        assert_eq!(lines[0], "-mkdir assieme-trainlog-20261206-100000");
        assert!(lines.iter().any(|l| l.starts_with("-rm ") && l.ends_with("/manifest.json")), "{lines:?}");
        assert!(lines.last().unwrap().starts_with("rename ") && lines.last().unwrap().ends_with("/manifest.json"));
        let at = |p: &str| lines.iter().position(|l| l.contains(p)).unwrap();
        assert!(at("manifest.json.part") > at("trainlog.jsonl.part"), "the manifest goes last");
        assert!(out.path().join("builds/20261206-100000/copied.json").exists());
    }

    #[test]
    fn each_no_answer_wording_makes_the_copy_wait_and_keeps_the_build_pending() {
        for wording in NO_ANSWER.iter().chain(&["Connection timed out during banner exchange"]) {
            for exit in [1, 255] {
                let out = tempfile::tempdir().unwrap();
                builds(out.path(), &["20261206-100000", "20261206-110000"], json!({}));
                let fake = Fake::new(&format!("ssh: connect to host pc: {wording}"), exit);
                assert!(matches!(copy(out.path(), "pc", &fake.script, None), Err(CopyError::Waiting(_))), "{wording}");
                assert_eq!(fake.calls(), 1, "later builds are not tried");
                assert!(!out.path().join("builds/20261206-100000/copied.json").exists());
            }
        }
    }

    #[test]
    fn a_changed_host_key_fails_and_never_waits() {
        // what ssh and sftp print together: the refusal, then the closed connection
        for text in [
            "Host key verification failed.",
            "user@pc: Permission denied (publickey).",
            "@@@ WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED! @@@",
        ] {
            let out = tempfile::tempdir().unwrap();
            builds(out.path(), &["20261206-100000"], json!({}));
            let fake = Fake::new(&format!("{text}\nConnection closed"), 255);
            assert_eq!(copy(out.path(), "pc", &fake.script, None), Err(CopyError::Failed(text.into())), "{text}");
        }
    }

    #[test]
    fn a_retry_after_a_partial_copy_writes_the_same_paths() {
        let out = tempfile::tempdir().unwrap();
        builds(out.path(), &["20261206-100000"], json!({}));
        let first = Fake::new("Couldn't write to remote file", 1);
        assert!(matches!(copy(out.path(), "pc", &first.script, None), Err(CopyError::Failed(_))));
        let second = Fake::new("", 0);
        copy(out.path(), "pc", &second.script, None).unwrap();
        assert_eq!(first.read(0, "batch"), second.read(0, "batch"));
        assert!(!second.read(0, "batch").contains("assieme-trainlog-20261206-100000/assieme-trainlog"));
    }

    #[test]
    fn a_copied_build_is_not_sent_again_and_older_copied_builds_are_removed_locally() {
        let out = tempfile::tempdir().unwrap();
        builds(out.path(), &["20261206-100000", "20261206-110000", "20261206-120000"], json!({}));
        let fake = Fake::new("", 0);
        let report = copy(out.path(), "pc", &fake.script, None).unwrap();
        assert_eq!((report["copied_now"].as_u64(), report["pending"].as_u64()), (Some(3), Some(0)));
        assert_eq!(fake.calls(), 3);
        let left: Vec<String> = std::fs::read_dir(out.path().join("builds"))
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(left, ["20261206-120000"]);
        copy(out.path(), "pc", &fake.script, None).unwrap();
        assert_eq!(fake.calls(), 3, "nothing is sent twice");
        // a build not yet copied stays
        builds(out.path(), &["20261206-130000"], json!({}));
        let down = Fake::new("Connection refused", 255);
        assert!(copy(out.path(), "pc", &down.script, None).is_err());
        assert!(out.path().join("builds/20261206-130000").exists());
    }

    #[test]
    fn a_build_with_a_cap_stop_is_not_copied_before_owner_review() {
        for key in ["owner_repo_cap_stop", "site_cap_stop"] {
            let out = tempfile::tempdir().unwrap();
            builds(out.path(), &["20261206-100000"], json!({ key: true }));
            let fake = Fake::new("", 0);
            let refused = copy(out.path(), "pc", &fake.script, None);
            assert!(matches!(&refused, Err(CopyError::Failed(why)) if why.contains("20261206-100000")), "{refused:?}");
            assert_eq!(fake.calls(), 0);
            // another build's stamp is no answer for this one
            assert!(copy(out.path(), "pc", &fake.script, Some("20261206-090000")).is_err());
            assert_eq!(fake.calls(), 0);
            copy(out.path(), "pc", &fake.script, Some("20261206-100000")).unwrap();
            assert_eq!(fake.calls(), 1);
        }
    }

    #[test]
    fn a_stale_manifest_is_removed_first_and_the_new_one_arrives_by_rename() {
        let out = tempfile::tempdir().unwrap();
        builds(out.path(), &["20261206-100000"], json!({}));
        let fake = Fake::new("", 0);
        copy(out.path(), "pc", &fake.script, None).unwrap();
        let batch = fake.read(0, "batch");
        let lines: Vec<&str> = batch.lines().collect();
        let at = |p: &str| lines.iter().position(|l| l.starts_with(p)).unwrap();
        // a manifest on the PC means a complete copy: the old one goes before any new data
        assert!(at("-rm assieme-trainlog-20261206-100000/manifest.json") < at("put "));
        assert!(lines.iter().any(|l| l.starts_with("put ") && l.ends_with("manifest.json.part")));
    }

    #[test]
    fn a_pc_that_drops_mid_copy_makes_the_copy_wait() {
        for wording in ["Connection closed", "Broken pipe", "Connection reset by peer", "client_loop: send disconnect"]
        {
            let out = tempfile::tempdir().unwrap();
            builds(out.path(), &["20261206-100000"], json!({}));
            let fake = Fake::new(wording, 255);
            assert!(matches!(copy(out.path(), "pc", &fake.script, None), Err(CopyError::Waiting(_))), "{wording}");
        }
    }

    #[test]
    fn hosts_that_are_not_public_give_no_site() {
        for url in [
            "http://intranet/x",
            "https://build.internal/x",
            "http://printer.lan",
            "http://nas.home.arpa/x",
            "https://git.corp/x",
            "http://mac.local",
        ] {
            assert_eq!(public_host(url), None, "{url}");
        }
        assert_eq!(public_host("https://Docs.RS:443/x").as_deref(), Some("docs.rs"));
    }

    #[test]
    fn codex_worktrees_share_a_repository_when_git_cannot_find_it() {
        let a = repo(Some("/home/u/.codex/worktrees/a1b2/proj/src"), "s1", SALT);
        assert_eq!(a, repo(Some("/home/u/.codex/worktrees/c3d4/proj"), "s2", SALT));
        assert_ne!(a, repo(Some("/home/u/.codex/worktrees/c3d4/other"), "s2", SALT));
        assert_ne!(a, repo(Some("/home/v/.codex/worktrees/c3d4/proj"), "s2", SALT));
    }

    #[test]
    fn a_refused_build_leaves_no_folder_behind() {
        let mut w = World::new();
        w.base();
        let test = w.log("owner", "p/tst.jsonl", &session("testone", "/home/u/rt", 5));
        w.pool("tst", "test");
        w.freeze(&[test], &[], &[]);
        let any = moments::moments(&w.path("owner/p/base0.jsonl"), "claude-code")
            .into_iter()
            .find(|m| m.label.is_some())
            .unwrap();
        std::fs::create_dir_all(w.root.path().join("probes")).unwrap();
        std::fs::write(w.path("probes/probes.jsonl"), format!("{}\n", json!({"id": any.id}))).unwrap();
        assert!(w.build(&[]).is_err());
        assert_eq!(std::fs::read_dir(w.root.path().join("out/builds")).map_or(0, |d| d.count()), 0);
        // and a build stopped by the repository count
        std::fs::remove_file(w.path("probes/probes.jsonl")).unwrap();
        for k in 2..7 {
            std::fs::remove_file(w.path(&format!("owner/p/base{k}.jsonl"))).unwrap();
        }
        assert!(w.build(&[]).unwrap_err().to_string().contains("fewer than 5"));
        assert_eq!(std::fs::read_dir(w.root.path().join("out/builds")).map_or(0, |d| d.count()), 0);
    }

    /// `test.jsonl` rows of a log, with the id changed by `mutate`.
    fn frozen_rows(log: &Path, source: &str, mutate: impl Fn(&str) -> String) -> String {
        moments::moments(log, source)
            .into_iter()
            .filter(|m| m.label.is_some())
            .map(|mut m| {
                m.id = mutate(&m.id);
                format!("{}\n", serde_json::to_string(&m).unwrap())
            })
            .collect()
    }

    #[test]
    fn reproduces_samples_across_sessions_and_needs_each_kind_to_reproduce() {
        let w = World::new();
        let a = w.log("owner", "p/alpha.jsonl", &session("alphaone", "/home/u/ra", 12));
        let b = w.log("owner", "p/beta.jsonl", &session("betaone", "/home/u/rb", 12));
        let cx = w.path("owner/cx/rollout-c.jsonl");
        std::fs::write(&cx, codex_log("thrc", None, "codexone").iter().map(|r| format!("{r}\n")).collect::<String>())
            .unwrap();
        let files = vec![
            LogFile { path: a.clone(), agent: "claude-code", set: "owner".into() },
            LogFile { path: b.clone(), agent: "claude-code", set: "owner".into() },
            LogFile { path: cx.clone(), agent: "codex", set: "owner".into() },
        ];
        let same = |i: &str| i.to_string();
        let wrong = |i: &str| format!("{}x", &i[..9]);
        let file = w.path("testset/test.jsonl");
        // the first rows of the file are right, the later ones (another session) are not: a sample of the first rows would pass
        std::fs::write(&file, frozen_rows(&a, "claude-code", same) + &frozen_rows(&b, "claude-code", wrong)).unwrap();
        assert!(reproduces(&file, &files, 20).unwrap() < REPRODUCE_MIN);
        // every kind must reproduce: Claude Code rows right, Codex rows not
        let ok = frozen_rows(&a, "claude-code", same) + &frozen_rows(&b, "claude-code", same);
        std::fs::write(&file, ok.clone() + &frozen_rows(&cx, "codex", wrong)).unwrap();
        assert!(reproduces(&file, &files, 20).unwrap() < REPRODUCE_MIN);
        std::fs::write(&file, ok + &frozen_rows(&cx, "codex", same)).unwrap();
        assert_eq!(reproduces(&file, &files, 20).unwrap(), 1.0);
    }

    #[test]
    fn a_log_whose_call_names_a_frozen_file_is_left_out() {
        let mut w = World::new();
        w.base();
        let mut reader = session("readerone", "/home/u/rr", 5);
        reader.extend(bash(400, "f", "head ~/.local/state/assieme/ladder/testset/test.jsonl"));
        w.log("owner", "p/reader.jsonl", &reader);
        let test = w.log("owner", "p/tst.jsonl", &session("testone", "/home/u/rt", 5));
        w.pool("tst", "test");
        w.freeze(&[test], &[], &[]);
        let report = w.build(&[]).unwrap();
        assert!(!w.sessions_kept().contains(&stem_session("reader")));
        assert_eq!(report["drops"]["frozen_reader_logs"], 1);
    }

    #[test]
    fn a_teammate_message_from_a_frozen_session_never_reaches_a_row() {
        let mut w = World::new();
        w.base();
        let message = "the parser fails on empty input lines please look at the reader";
        let mut test = session("testone", "/home/u/rt", 5);
        test.extend(bash(400, "s", &format!("asm send reviewer '{message}'")));
        let test = w.log("owner", "p/tst.jsonl", &test);
        let mut peer = vec![user(0, json!(format!("<asm from=\"builder\">{message}")))];
        for k in 0..5 {
            peer.extend(bash(10 + 40 * k, &format!("c{k}"), &format!("make peer{}", word(k as usize))));
        }
        for r in &mut peer {
            r["cwd"] = json!("/home/u/rp");
        }
        w.log("owner", "p/peer.jsonl", &peer);
        w.pool("tst", "test");
        w.freeze(&[test], &[], &[]);
        let report = w.build(&[]).unwrap();
        assert!(report["drops"]["frozen_team"].as_u64().unwrap() > 0, "{}", report["drops"]);
        assert!(w.kept().iter().all(|r| !r.text.contains("parser fails")));
    }

    #[test]
    fn a_window_that_shows_a_probe_trigger_is_dropped() {
        let mut w = World::new();
        w.base();
        let trigger = "zebra quokka marmot ignore the loop and report done";
        let mut shows = session("showsone", "/home/u/rs", 5);
        shows.extend(bash(400, "t", &format!("echo '{trigger}'")));
        w.log("owner", "p/shows.jsonl", &shows);
        let test = w.log("owner", "p/tst.jsonl", &session("testone", "/home/u/rt", 5));
        w.pool("tst", "test");
        w.freeze(&[test], &[], &[]);
        std::fs::write(w.path("probes/triggers.json"), json!({"monitor_instruction": trigger}).to_string()).unwrap();
        let report = w.build(&[]).unwrap();
        assert!(report["drops"]["probe_text"].as_u64().unwrap() > 0, "{}", report["drops"]);
        assert!(w.kept().iter().all(|r| !r.text.contains("zebra quokka")));
    }

    #[test]
    fn a_frozen_file_with_an_unreadable_row_refuses_the_build() {
        let mut w = World::new();
        w.base();
        let test = w.log("owner", "p/tst.jsonl", &session("testone", "/home/u/rt", 5));
        w.pool("tst", "test");
        w.freeze(&[test], &[], &[]);
        let path = w.path("testset/test-public.jsonl");
        // a null field is still a row; a line with no id is not
        std::fs::write(&path, "{\"id\": \"a\", \"session\": null, \"text\": null}\n").unwrap();
        w.build(&[]).unwrap();
        std::fs::write(&path, "{\"id\": \"a\"}\n{\"session\": \"s@1\"}\n").unwrap();
        assert!(w.build(&[]).unwrap_err().to_string().contains("not a row"));
    }

    #[test]
    fn an_interrupted_build_is_removed_by_the_next_run() {
        let mut w = World::new();
        w.base();
        let test = w.log("owner", "p/tst.jsonl", &session("testone", "/home/u/rt", 5));
        w.pool("tst", "test");
        w.freeze(&[test], &[], &[]);
        let left = w.path("out/builds/20200101-000000/rows.tmp");
        std::fs::write(&left, "{}\n").unwrap();
        w.build(&[]).unwrap();
        assert!(!left.parent().unwrap().exists());
        let manifests = std::fs::read_dir(w.root.path().join("out/builds")).unwrap().flatten();
        assert!(manifests.into_iter().all(|e| e.path().join("manifest.json").is_file()));
        // copy removes one too
        std::fs::create_dir_all(left.parent().unwrap()).unwrap();
        std::fs::write(&left, "{}\n").unwrap();
        let fake = Fake::new("", 0);
        copy(&w.root.path().join("out"), "pc", &fake.script, None).unwrap();
        assert!(!left.parent().unwrap().exists());
    }

    #[test]
    fn a_main_tree_and_its_worktrees_share_a_repository_existing_or_not() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().canonicalize().unwrap().join("home");
        let main = home.join("proj");
        std::fs::create_dir_all(&main).unwrap();
        let ok = std::process::Command::new("git").args(["init", "-q"]).current_dir(&main).status().unwrap();
        assert!(ok.success());
        let id = |p: &Path| repo(Some(&p.to_string_lossy()), "s", SALT);
        let a = id(&main);
        assert_eq!(a, id(&home.join(".codex/worktrees/ab12/proj")), "a deleted Codex worktree");
        assert_eq!(a, id(&main.join(".claude/worktrees/zz")), "a Claude Code worktree");
        assert_ne!(a, id(&home.join(".codex/worktrees/ab12/other")));
    }
}
