//! Remote machines (step 15): another machine's agents and brain, reached only through the core's machine line.
//!
//! Each machine runs its own brain beside its agents, in a terminal of its own `assieme` core, so a remote team keeps
//! being coordinated while this Mac sleeps. In the Mac's brain this module lists hosts, tests and sets up machines,
//! forwards the app's calls to the brain where the team lives (`machine.exec` running `assieme call` there), and adds
//! remote teams to the calls that list every team. Assieme never runs ssh itself: its core does, with the person's own
//! ssh, SSH config and agent, and nothing here reads a key or a password.
//!
//! Machines there run `asm`: `machine add` copies it, and the setup's `assieme` step writes the launcher for it.
use crate::prelude::*;
use crate::server::{Handler, Method, on_all};
use crate::util::{is_set, lock, text};
use assieme_core::put;
use regex::Regex;
use serde_json::json;
use std::collections::btree_map::Entry;
use std::io::{BufRead, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::process::Stdio;
use std::time::{Duration, Instant};

const SESSION: &str = "assieme"; // the core Assieme uses there, as here
const SERVICE: &str = "assieme.service";
const BRAIN: &str = "brain";
const BRAIN_NAME: &str = "assieme-brain";
const ASSIEME: &str = "\"$HOME/.local/bin/assieme\""; // the launcher `install_launcher` writes
const CALL_S: f64 = 18.0; // under the app's own 20 s, so its error is ours, not a timeout
// shown from their last answer while away
const KEPT: [&str; 6] = ["team.map", "team.view", "agent.detail", "board.get", "brief.get", "findings.list"];
const LIST_S: f64 = 8.0; // a remote that lists slower than this is shown from its last answer
const BRAIN_WAIT: Duration = Duration::from_secs(30);
const REVIVE: Duration = Duration::from_secs(120); // after a brain there wouldn't start, wait this long before the next try
const POLL: Duration = Duration::from_secs(300); // with the app closed, a remote's news is asked for at least this often
const WOKE: Duration = Duration::from_secs(60); // a longer gap between ticks: the Mac slept
const TAILSCALE_APP: &str = "/Applications/Tailscale.app/Contents/MacOS/Tailscale";
/// The app's version, which `bundle.sh` passes in: the runtime's own number does not change with a release.
pub const VERSION: &str = match option_env!("ASSIEME_VERSION") {
    Some(v) => v,
    None => env!("CARGO_PKG_VERSION"),
};
const HOST_HELP: &str = "Type a host from your SSH config, or user@address.";

/// Under the app's own 20 s, except what is slow by nature.
fn call_seconds(method: &str) -> f64 {
    match method {
        "team.start" | "team.add_agent" | "team.bring_back" | "team.switch_back" | "agent.start_fresh"
        | "review.remove" => 115.0,
        "team.suggest" | "agent.bring_in" | "team.bring_in" => 175.0,
        "review.get" | "review.undo" | "review.discard" | "review.commit_unsaved" | "activity.undo" => 55.0,
        // the person's own hooks may take 15 minutes for the commit of their edits and again for the merge, after another
        // agent's merge that takes as long
        "review.merge" => 5500.0,
        "review.merge_stop" => 25.0,
        "review.pull_request" => 255.0,
        "review.ask" | "review.note" => 85.0,
        _ => CALL_S,
    }
}

/// One ssh argument: never an option, never two words.
fn target_ok(t: &str) -> bool {
    static TARGET: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_.@:\[\]%-]+$").expect("a fixed pattern"));
    TARGET.is_match(t.strip_prefix("ssh://").unwrap_or(t)) && !t.starts_with('-')
}

/// The machine a call names, as ssh takes it: `dev@box:2222` is `ssh://dev@box:2222`.
fn target_of(p: &Value) -> String {
    assieme_core::machines::ssh_target(text(p, "target").trim().into())
}

/// A program run to its end, or None when it can't start or takes longer than `seconds`.
fn run(program: &str, args: &[&str], seconds: u64) -> Option<std::process::Output> {
    let mut cmd = std::process::Command::new(program);
    cmd.args(args);
    crate::setup::run(cmd, None, Duration::from_secs(seconds)).ok().flatten()
}

/// A shell line on a machine the core may not know yet, whatever the login shell there. `line` has no single quote.
fn ssh_line(target: &str, line: &str) -> Option<std::process::Output> {
    run("ssh", &["-o", "BatchMode=yes", "-o", "ConnectTimeout=10", target, &format!("sh -c '{line}'")], 30)
}

/// The machine answered that it has no Assieme, not even a broken link to one. No clear answer is a no.
fn no_assieme_there(target: &str) -> bool {
    let look = concat!(
        r#"d="$HOME/.local/bin"; command -v assieme-core >/dev/null && exit; "#,
        r#"for f in "$d/assieme-core" "$d/assieme"; do [ -e "$f" ] || [ -L "$f" ] && exit; done; echo no-assieme"#
    );
    ssh_line(target, look).is_some_and(|o| {
        o.status.success() && String::from_utf8_lossy(&o.stdout).lines().any(|l| l.trim() == "no-assieme")
    })
}

/// `ssh-keyscan` lines' fingerprints: (type, fingerprint) from `ssh-keygen -lf -` lines such as
/// "256 SHA256:abc… host (ED25519)", ED25519 first.
fn fingerprints(listed: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = listed
        .lines()
        .filter_map(|l| {
            let words: Vec<&str> = l.split_whitespace().collect();
            let kind = words.last()?.trim_matches(|c| c == '(' || c == ')');
            Some((kind.to_string(), words.get(1).filter(|f| f.starts_with("SHA256:"))?.to_string()))
        })
        .collect();
    out.sort_by_key(|(k, _)| match k.as_str() {
        "ED25519" => 0,
        "ECDSA" => 1,
        _ => 2,
    });
    out
}

/// The host a target reaches and its port, as ssh resolves them (its config included).
fn host_and_port(target: &str) -> Option<(String, String)> {
    let out = run("ssh", &["-G", target], 5)?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let value = |k: &str| text.lines().find_map(|l| l.strip_prefix(&format!("{k} ")).map(String::from));
    Some((value("hostname")?, value("port").unwrap_or_else(|| "22".into())))
}

/// The machine's host keys, as it offers them now: (keyscan lines, [(type, fingerprint)]).
fn scan_keys(host: &str, port: &str) -> Option<(String, Vec<(String, String)>)> {
    let scanned = run("ssh-keyscan", &["-T", "5", "-p", port, host], 10)?;
    let lines = String::from_utf8_lossy(&scanned.stdout).into_owned();
    let mut cmd = std::process::Command::new("ssh-keygen");
    cmd.args(["-lf", "-"]);
    let listed = crate::setup::run(cmd, Some(lines.clone().into_bytes()), Duration::from_secs(5)).ok().flatten()?;
    Some((lines, fingerprints(&String::from_utf8_lossy(&listed.stdout))))
}

/// "Trust build-server?": the key the machine offers, `{type, fingerprint, address}`, for the person to compare.
fn host_key(target: &str) -> Option<Value> {
    let (host, port) = host_and_port(target)?;
    let (_, keys) = scan_keys(&host, &port)?;
    let (kind, fingerprint) = keys.into_iter().next()?;
    Some(json!({"type": kind, "fingerprint": fingerprint, "address": host}))
}

/// The host's name in known_hosts: `[host]:port` off port 22.
fn known_as(host: &str, port: &str) -> String {
    if port == "22" { host.into() } else { format!("[{host}]:{port}") }
}

/// Whether `file` (a known_hosts) has any key for `host` already.
fn known_already(host: &str, port: &str, file: &Path) -> bool {
    let name = known_as(host, port);
    let file = file.to_string_lossy();
    run("ssh-keygen", &["-F", &name, "-f", &file], 5).is_some_and(|o| o.status.success() && !o.stdout.is_empty())
}

/// Adds `keys`, whole lines, to the end of `file` (a known_hosts).
fn add_keys(file: &Path, keys: &str) -> std::io::Result<()> {
    use std::io::{Seek, SeekFrom, Write};
    let mut f = std::fs::OpenOptions::new().create(true).read(true).append(true).open(file)?;
    let mut last = *b"\n";
    if f.metadata()?.len() > 0 {
        f.seek(SeekFrom::End(-1))?;
        f.read_exact(&mut last)?;
    }
    let gap = if &last == b"\n" { "" } else { "\n" }; // else the first key would join the line before it
    f.write_all(format!("{gap}{keys}").as_bytes())
}

/// "Trust and connect": saves the machine's keys in ~/.ssh/known_hosts, only while it still offers `fingerprint`, and
/// never beside a key ssh has for it already: a second key would let ssh accept a machine whose key changed.
fn trust_host(target: &str, fingerprint: &str) -> Result<Value, RemoteError> {
    if !target_ok(target) {
        return Err(err(HOST_HELP));
    }
    let Some((host, port)) = host_and_port(target) else { return Err(err("ssh couldn't read this machine's name.")) };
    let dir = crate::adapters::home().join(".ssh");
    let file = dir.join("known_hosts");
    if known_already(&host, &port, &file) {
        return Err(err(format!(
            "Assieme already has a key for {host}, and it doesn't match. Remove the old key in Terminal first."
        )));
    }
    let Some((lines, keys)) = scan_keys(&host, &port) else {
        return Err(err(format!("{host} didn't answer. Check that it is on and try again.")));
    };
    if !keys.iter().any(|(_, f)| f == fingerprint) {
        return Err(err(format!("{host} now offers a different key, so Assieme saved none. Check it again.")));
    }
    let keep: String =
        lines.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()).map(|l| format!("{l}\n")).collect();
    let saved = std::fs::create_dir_all(&dir).and_then(|_| add_keys(&file, &keep));
    saved.map_err(|e| err(format!("Couldn't save the key in ~/.ssh/known_hosts: {e}")))?;
    Ok(json!({"ok": true}))
}

fn quote(s: &str) -> String {
    shlex::try_quote(s).map_or_else(|_| s.to_string(), |q| q.into_owned())
}

#[derive(Debug, Clone, PartialEq)]
pub struct RemoteError {
    pub message: String,
    pub detail: String,
    /// The service there answered with this error: the machine is not away.
    answered: bool,
}

impl From<RemoteError> for BrainError {
    fn from(e: RemoteError) -> BrainError {
        BrainError { message: e.message, detail: Some(e.detail).filter(|d| !d.is_empty()) }
    }
}

fn err(message: impl Into<String>) -> RemoteError {
    RemoteError { message: message.into(), detail: String::new(), answered: false }
}

// --- hosts the person already has ---

/// Hosts named in ~/.ssh/config, with where each goes. Only Host, HostName, User and Port are read.
fn ssh_hosts() -> Vec<Value> {
    parse_ssh(&std::fs::read_to_string(format!("{}/.ssh/config", crate::rules::home())).unwrap_or_default())
}

fn parse_ssh(text: &str) -> Vec<Value> {
    let split = Regex::new(r"\s*=\s*|\s+").expect("a fixed pattern");
    let mut hosts: Vec<(String, Map<String, Value>)> = vec![];
    let mut current: Vec<usize> = vec![];
    for line in text.lines() {
        let mut words = split.splitn(line.trim(), 2);
        let key = words.next().unwrap_or_default().to_lowercase();
        let value = words.next().unwrap_or_default().trim();
        match key.as_str() {
            "host" => {
                current = value
                    .split_whitespace()
                    .filter(|n| !n.contains(['*', '?', '!']))
                    .map(|n| match hosts.iter().position(|h| h.0 == n) {
                        Some(i) => i,
                        None => {
                            hosts.push((n.into(), Map::new()));
                            hosts.len() - 1
                        }
                    })
                    .collect();
            }
            "match" => current.clear(),
            "hostname" | "user" | "port" => {
                for &i in &current {
                    hosts[i].1.entry(key.clone()).or_insert(json!(value)); // as ssh does: the first value wins
                }
            }
            _ => {}
        }
    }
    let get =
        |h: &Map<String, Value>, k: &str| h.get(k).and_then(Value::as_str).filter(|v| !v.is_empty()).map(String::from);
    hosts
        .into_iter()
        .map(|(target, h)| {
            let user = get(&h, "user").map_or(String::new(), |u| format!("{u}@"));
            let port = get(&h, "port").map_or(String::new(), |p| format!(":{p}"));
            let name = get(&h, "hostname").unwrap_or_else(|| target.clone());
            json!({"target": target, "address": format!("{user}{name}{port}"), "from": "ssh"})
        })
        .collect()
}

/// Machines on the person's tailnet, online first, by their MagicDNS name. Nothing when Tailscale isn't here.
fn tailscale_hosts() -> Vec<Value> {
    // The Mac app's binary can start Tailscale when it isn't running: ask it only when it is.
    let app_running = || {
        Path::new(TAILSCALE_APP).exists()
            && run("pgrep", &["-x", "IPNExtension"], 2).is_some_and(|o| o.status.success())
    };
    let Some(exe) = crate::util::which("tailscale")
        .map(|p| p.to_string_lossy().into_owned())
        .or_else(|| app_running().then(|| TAILSCALE_APP.into()))
    else {
        return vec![];
    };
    let Some(out) = run(&exe, &["status", "--json"], 3) else { return vec![] };
    let Ok(data) = crate::util::parse_json(&String::from_utf8_lossy(&out.stdout)) else { return vec![] };
    let mut hosts: Vec<(bool, String, Value)> = data["Peer"]
        .as_object()
        .into_iter()
        .flat_map(|peers| peers.values())
        .filter_map(|p| {
            let dns = p["DNSName"].as_str().unwrap_or_default().trim_end_matches('.');
            let first = dns.split('.').next().unwrap_or_default();
            let name = if first.is_empty() { p["HostName"].as_str().unwrap_or_default() } else { first };
            let target = if dns.is_empty() { name } else { dns };
            let online = p["Online"].as_bool().unwrap_or(false);
            (!name.is_empty() && target_ok(target)).then(|| {
                (
                    !online,
                    name.to_string(),
                    json!({"target": target, "name": name, "address": target, "online": online, "from": "tailscale"}),
                )
            })
        })
        .collect();
    hosts.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    hosts.into_iter().map(|h| h.2).collect()
}

// --- addresses and ids in replies from there ---

/// A reply from there, as seen from here: `t7` is `gpu-box/t7`, and so is a merge's undo id.
fn prefix(v: &Value, m: &str) -> Value {
    match v {
        Value::Object(o) => Value::Object(
            o.iter()
                .map(|(k, x)| {
                    let plain = x.as_str().filter(|s| !s.is_empty() && !s.contains('/') && !s.starts_with("log:"));
                    match plain {
                        Some(s) if k == "address" || k == "undo" => (k.clone(), json!(format!("{m}/{s}"))),
                        _ => (k.clone(), prefix(x, m)),
                    }
                })
                .collect(),
        ),
        Value::Array(a) => Value::Array(a.iter().map(|x| prefix(x, m)).collect()),
        _ => v.clone(),
    }
}

/// The parameters of `method` that can name a machine (`gpu-box/t7`): an address, and the id an Undo or a removal sends
/// back. Any other is text or a path, which may only begin like one.
fn addresses(method: &str) -> &'static [&'static str] {
    if method.ends_with(".undo") || method == "review.remove" {
        &["address", "terminal", "id"]
    } else {
        &["address", "terminal"]
    }
}

/// The parameters as `m` knows them: its addresses and ids without its name.
fn strip(method: &str, params: &Value, m: &str) -> Value {
    let mut out = params.clone();
    for key in addresses(method) {
        if let Some(there) = params[key].as_str().and_then(|s| s.strip_prefix(m)?.strip_prefix('/')) {
            out[key] = json!(there);
        }
    }
    out
}

/// What Test connection says when the machine can't be added. `result` is what the app shows.
fn failure(target: &str, e: &RuntimeError) -> Value {
    // core puts what ssh said after the first ": "
    let why = e.message.split_once(": ").map(|x| x.1);
    let result = match e.kind.as_str() {
        "asm_missing" | "incompatible" | "needs_update" => "not_set_up",
        "needs_login" => "needs_login",
        _ if e.message.contains("IDENTIFICATION HAS CHANGED") => "host_key_changed",
        _ if e.message.contains("Host key verification failed") => "new_host_key",
        _ => {
            return json!({"result": "unreachable", "target": target, "why": why.unwrap_or(&e.message)});
        }
    };
    let mut out = json!({"result": result, "target": target});
    if let (Some(why), "needs_login") = (why, result) {
        out["why"] = json!(why);
    }
    out
}

fn merged(a: &Value, b: Value) -> Value {
    let mut out = a.clone();
    if let (Some(o), Value::Object(b)) = (out.as_object_mut(), b) {
        o.extend(b);
    }
    out
}

#[derive(Default)]
struct Inner {
    jobs: BTreeMap<String, Value>,
    last_tick: Option<Instant>,
    raw_at: Option<(Instant, Value)>,
    ms_at: Option<(Instant, Vec<Value>)>, // read at most once a second
    reviving: BTreeSet<String>,           // brains being started there
    revive_after: BTreeMap<String, Instant>,
    polled: BTreeMap<String, (Instant, String)>, // machine -> the last menu.poll with the app closed
    last: BTreeMap<String, Value>,               // machine, method and params -> its last answer
    starts: BTreeSet<String>,
    rows: BTreeMap<String, Vec<Value>>, // machine -> its team rows
    set_up: BTreeSet<String>,
    settings_sent: BTreeMap<String, Value>, // machine -> the settings its brain has from here
}

/// Other machines: their brains, their teams, and calls routed to them.
#[derive(Clone)]
pub struct Remotes {
    rt: Runtime,
    store: PathBuf,
    inner: Arc<Mutex<Inner>>,
    tunnels: Arc<Mutex<BTreeMap<PreviewKey, Tunnel>>>,
}

/// The settings that also act on a team on another machine, where that machine's own brain runs it: the fixes, what they
/// act on, and a new team's daily limit.
fn team_settings(st: &Value) -> Value {
    let mut out = Map::new();
    for top in ["fixes", "thresholds"] {
        for (sub, value) in st[top].as_object().into_iter().flatten() {
            out.insert(format!("{top}.{sub}"), value.clone());
        }
    }
    out.insert("defaults.daily_limit".into(), st["defaults"]["daily_limit"].clone());
    Value::Object(out)
}

/// Machine, team and agent.
type PreviewKey = (String, String, String);

/// A preview's port on another machine, reached at a port here: ssh carries it until this is dropped. ssh there ends
/// with its stdin too, so a brain that stops leaves none.
struct Tunnel {
    child: std::process::Child,
    sock: PathBuf,
    target: String,
    here: u16,
    there: u16,
    up: bool,
    failed: Option<String>,
}

impl Tunnel {
    fn open(sock: &Path, target: &str, there: u16) -> std::io::Result<Tunnel> {
        let here = std::net::TcpListener::bind("127.0.0.1:0")?.local_addr()?.port();
        let child = assieme_core::machines::forward(sock, target, here, there)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?;
        Ok(Tunnel { child, sock: sock.into(), target: target.into(), here, there, up: false, failed: None })
    }

    fn ended(&mut self) -> bool {
        !matches!(self.child.try_wait(), Ok(None))
    }

    /// The port here once it answers, or what ssh said when it gave up.
    fn port(&mut self) -> Result<Option<u16>, String> {
        if self.failed.is_none() && self.ended() {
            let mut said = String::new();
            let _ = self.child.stderr.take().map(|mut e| e.read_to_string(&mut said));
            self.failed = Some(said.trim().into());
        }
        if let Some(why) = &self.failed {
            return Err(why.clone());
        }
        self.up = self.up || std::net::TcpStream::connect(("127.0.0.1", self.here)).is_ok();
        Ok(self.up.then_some(self.here))
    }
}

impl Drop for Tunnel {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        assieme_core::machines::end_forward(&self.sock, &self.target, self.here, self.there);
    }
}

type Rows = Vec<(String, Vec<Value>, bool)>;

impl Remotes {
    pub fn new(rt: Runtime) -> Remotes {
        let store = crate::quiet::state_dir().join("remote.json");
        let saved = crate::quiet::read_json(&store, Value::Null);
        let rows = saved["rows"].as_object().into_iter().flatten();
        let rows = rows.map(|(m, r)| (m.clone(), r.as_array().cloned().unwrap_or_default())).collect();
        let set_up =
            saved["set_up"].as_array().into_iter().flatten().filter_map(|m| m.as_str().map(String::from)).collect();
        Remotes {
            rt,
            store,
            inner: Arc::new(Mutex::new(Inner { rows, set_up, ..Inner::default() })),
            tunnels: Arc::default(),
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, Inner> {
        lock(&self.inner)
    }

    fn save(&self, st: &Inner) {
        let _ = crate::quiet::write_json(&self.store, &json!({"rows": st.rows, "set_up": st.set_up}));
    }

    fn spawn(&self, f: impl FnOnce(Remotes) + Send + 'static) {
        let me = self.clone();
        std::thread::spawn(move || f(me));
    }

    // --- what the core knows ---

    /// The core's list with every machine's terminals, read at most once a second.
    fn terminal_list(&self) -> Value {
        if let Some((at, raw)) = &self.state().raw_at
            && at.elapsed() < Duration::from_secs(1)
        {
            return raw.clone();
        }
        let raw = self
            .rt
            .call("terminal.list", json!({"labels": {}, "all": true}))
            .unwrap_or_else(|_| json!({"terminals": [], "machines": []}));
        self.state().raw_at = Some((Instant::now(), raw.clone()));
        raw
    }

    /// Forget the cached lists: the next read asks the core.
    fn forget_cached(&self) {
        let mut st = self.state();
        (st.raw_at, st.ms_at) = (None, None);
    }

    /// The machines Assieme added, with their line: connecting, connected, needs_login or unreachable. Read at most
    /// once a second: every brain call asks, to route it.
    pub fn machines(&self) -> Vec<Value> {
        if let Some((at, ms)) = &self.state().ms_at
            && at.elapsed() < Duration::from_secs(1)
        {
            return ms.clone();
        }
        let listed = self.rt.call("machine.list", json!({})).ok();
        let out: Vec<Value> = listed
            .iter()
            .flat_map(|l| l["machines"].as_array().into_iter().flatten())
            .filter(|m| m["session"] == SESSION)
            .map(|m| {
                let state = m["state"].as_str().unwrap_or("connecting");
                json!({"name": m["name"], "target": m["target"], "state": state, "since_ms": m["since_ms"], "why": m["why"]})
            })
            .collect();
        self.state().ms_at = Some((Instant::now(), out.clone()));
        out
    }

    /// (machine, its team rows, reachable): live rows from the core, the last seen ones while a line is down.
    pub fn remote_rows(&self) -> Rows {
        let ms = self.machines();
        if ms.is_empty() {
            return vec![];
        }
        let raw = self.terminal_list();
        let terminals: Vec<&Value> = raw["terminals"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|t| t["address"].as_str().is_some_and(|a| a.contains('/')))
            .collect();
        let mut st = self.state(); // the server's threads and the tick both get here
        let mut out = vec![];
        let mut changed = false;
        for m in &ms {
            let name = m["name"].as_str().unwrap_or_default().to_string();
            if m["state"] != "connected" {
                out.push((name.clone(), st.rows.get(&name).cloned().unwrap_or_default(), false));
                continue;
            }
            let mine: Vec<&Value> = terminals
                .iter()
                .copied()
                .filter(|t| t["address"].as_str().is_some_and(|a| a.split('/').next() == Some(&name)))
                .collect();
            let rows: Vec<Value> =
                mine.iter().filter_map(|t| crate::team::row(t)).map(|r| merged(&r, json!({"machine": name}))).collect();
            if st.rows.get(&name) != Some(&rows) {
                st.rows.insert(name.clone(), rows.clone());
                changed = true;
            }
            out.push((name, rows, true));
        }
        if changed {
            self.save(&st);
        }
        out
    }

    /// Remote teams with agents, as `teams.list` lists them, each with its machine.
    fn running(&self) -> Vec<Value> {
        let mut out = vec![];
        for (m, rows, ok) in self.remote_rows() {
            let mut names: Vec<&str> = vec![];
            for n in rows.iter().filter_map(|r| r["team"].as_str()) {
                if !names.contains(&n) {
                    names.push(n);
                }
            }
            for name in names {
                let n = rows.iter().filter(|r| r["team"] == name && r["state"] == "live").count();
                if n > 0 {
                    out.push(
                        json!({"name": name, "kind": "assieme", "agents": n, "machine": m, "host": m, "reachable": ok}),
                    );
                }
            }
        }
        out
    }

    /// Team name -> the machine it runs on.
    pub fn teams(&self) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        for (m, rows, _) in self.remote_rows() {
            out.extend(rows.iter().filter_map(|r| Some((r["team"].as_str()?.to_string(), m.clone()))));
        }
        out
    }

    // --- calls there ---

    /// (exit code, stdout, stderr) of a shell line there.
    pub fn exec(
        &self,
        machine: &str,
        line: &str,
        timeout_s: f64,
        stdin: &[u8],
    ) -> Result<(i32, String, String), RemoteError> {
        let mut p = json!({"on": machine, "line": line, "timeout": timeout_s});
        if !stdin.is_empty() {
            p["input"] = json!(put::encode(stdin));
        }
        let r = self.rt.call("machine.exec", p).map_err(|e| err(format!("Can't reach {machine}: {e}")))?;
        let text = |k: &str| {
            String::from_utf8_lossy(&put::decode(r[k].as_str().unwrap_or_default()).unwrap_or_default()).into_owned()
        };
        if is_set(&r["timed_out"]) {
            return Err(err(format!("{machine} took too long to answer.")));
        }
        Ok((r["code"].as_i64().unwrap_or(-1) as i32, text("stdout"), text("stderr")))
    }

    /// A brain method there, its reply as seen from here.
    pub fn call(
        &self,
        machine: &str,
        method: &str,
        params: Option<&Value>,
        timeout_s: Option<f64>,
    ) -> Result<Value, RemoteError> {
        let timeout = timeout_s.filter(|t| *t != 0.0).unwrap_or_else(|| call_seconds(method));
        let params = strip(method, params.unwrap_or(&json!({})), machine).to_string();
        let line = format!("exec {ASSIEME} call {}", quote(method));
        let (_, out, stderr) = self.exec(machine, &line, timeout, params.as_bytes())?;
        let Ok(reply) = out.trim().lines().next_back().map_or(Err(String::new()), crate::util::parse_json) else {
            let last = stderr.trim().lines().next_back().unwrap_or_default();
            return Err(err(format!(
                "Assieme on {machine} didn't answer{}",
                if last.is_empty() { ".".into() } else { format!(": {last}") }
            )));
        };
        if let Some(e) = reply.get("error") {
            let message = e["message"].as_str().filter(|m| !m.is_empty()).unwrap_or("failed");
            // `call_main` there writes an error without a code when its service doesn't run
            return Err(RemoteError { answered: e["code"].is_i64(), ..err(message) });
        }
        Ok(prefix(&reply["result"], machine))
    }

    /// (machine, answer, reachable) from every machine with a team, side by side. One that is away gives its last; one
    /// that answers with an error gives none.
    fn ask_every_machine(&self, method: &str, params: Option<&Value>) -> Vec<(String, Value, bool)> {
        let names: Vec<String> = self.remote_rows().into_iter().filter(|r| !r.1.is_empty()).map(|r| r.0).collect();
        let one = |m: &String| match self.call(m, method, params, Some(LIST_S)) {
            Ok(got) => {
                self.state().last.insert(format!("{m}|{method}"), got.clone());
                Some((m.clone(), got, true))
            }
            Err(e) if e.answered => {
                // only the first in a row: the lists are read every few seconds
                if self.state().last.remove(&format!("{m}|{method}")).is_some() {
                    eprintln!("brain: {method} on {m}: {}", e.message);
                }
                None
            }
            Err(_) => self.state().last.get(&format!("{m}|{method}")).map(|got| (m.clone(), got.clone(), false)),
        };
        std::thread::scope(|s| {
            let jobs: Vec<_> = names.iter().map(|m| s.spawn(move || one(m))).collect();
            jobs.into_iter().filter_map(|j| j.join().ok().flatten()).filter(|r| !r.1.is_null()).collect()
        })
    }

    // --- routing the app's calls ---

    /// The machine a call is for, or None for this Mac. `machine` says so; a team or an address shows it.
    fn machine_for(&self, method: &str, params: &mut Map<String, Value>) -> Option<String> {
        if let Some(m) = params.remove("machine").as_ref().and_then(Value::as_str).filter(|m| !m.is_empty()) {
            return Some(m.into());
        }
        let known: Vec<Value> = self.machines();
        if known.is_empty() {
            return None; // no machine added: everything is here
        }
        if let Some(t) = params.get("team").and_then(Value::as_str).filter(|t| !t.is_empty())
            && let Some(w) = self.teams().get(t)
            && !self.here(t)
        {
            return Some(w.clone());
        }
        let known: BTreeSet<&str> = known.iter().filter_map(|m| m["name"].as_str()).collect();
        let sent = addresses(method).iter().filter_map(|k| params.get(*k)?.as_str()?.split_once('/'));
        sent.map(|(head, _)| head).find(|h| known.contains(h)).map(String::from)
    }

    /// A team of that name runs on this Mac: it wins over one elsewhere.
    fn here(&self, name: &str) -> bool {
        crate::team::status(&self.rt, Some(name)).is_ok_and(|rows| rows.iter().any(|r| r["team"] == name))
    }

    /// One name across every machine: a team is found by its name. `here`: it starts on this Mac.
    fn team_name(&self, params: &Map<String, Value>, here: bool) -> String {
        let live = crate::team::status(&self.rt, None).unwrap_or_default();
        let project = params.get("project").and_then(Value::as_str).filter(|p| !p.is_empty()).unwrap_or("team");
        let mut taken: BTreeSet<String> = self.teams().into_keys().collect();
        taken.extend(live.iter().filter(|r| r["state"] == "live").filter_map(|r| r["team"].as_str().map(String::from)));
        if here {
            // another machine checks its own saved teams when it starts the team
            taken.extend(crate::newteam::saved_elsewhere(
                &crate::newteam::teams_dir(),
                &crate::quiet::expanduser(project),
            ));
        }
        crate::newteam::team_name(project, &taken)
    }

    fn routed(&self, name: &'static str, inner: Handler) -> Handler {
        let me = self.clone();
        Box::new(move |params, call| {
            let mut p = params.as_object().cloned().unwrap_or_default();
            let machine = me.machine_for(name, &mut p);
            let unnamed = name == "team.start" && !p.get("name").is_some_and(is_set);
            let Some(m) = machine else {
                if unnamed && !me.teams().is_empty() {
                    p.insert("name".into(), json!(me.team_name(&p, true)));
                }
                return inner(Value::Object(p), call);
            };
            if name == "team.start" {
                if unnamed {
                    p.insert("name".into(), json!(me.team_name(&p, false)));
                }
                me.state().starts.insert(m.clone()); // its progress shows from that brain's records
            }
            let params = Value::Object(p);
            let key = format!("{m}|{name}|{params}");
            if name == "preview.start" {
                // Try again dials again
                lock(&me.tunnels).remove(&(m.clone(), text(&params, "team").into(), text(&params, "role").into()));
            }
            match me.call(&m, name, Some(&params), None) {
                Ok(mut got) => {
                    if name.starts_with("reviewer.") && got.is_object() {
                        got["machine"] = json!(m); // its "this Mac" is that machine
                    }
                    if KEPT.contains(&name) && got.is_object() {
                        me.state().last.insert(key, got.clone());
                    }
                    Ok(got)
                }
                Err(e) if e.answered => Err(e.into()),
                Err(e) => {
                    let Some(last) = me.state().last.get(&key).cloned() else { return Err(e.into()) };
                    let line = me.machines().into_iter().find(|x| x["name"] == m.as_str());
                    // What the team was doing when it was last seen.
                    Ok(merged(
                        &last,
                        json!({"unreachable": line.unwrap_or(json!({"name": m, "state": "unreachable"}))}),
                    ))
                }
            }
        })
    }

    /// Adds every machine's panel to this one's: its teams (most needing the person first), count and spend.
    fn panel(&self, r: &mut Value, got: &[(String, Value, bool)]) {
        for (m, x, ok) in got {
            let x = if x["panel"].is_null() { x } else { &x["panel"] };
            let teams =
                x["teams"].as_array().into_iter().flatten().map(|t| merged(t, json!({"where": m, "reachable": ok})));
            if let Some(all) = r["teams"].as_array_mut() {
                all.extend(teams);
            }
            r["count"] =
                json!(r["count"].as_i64().unwrap_or(0) + if *ok { x["count"].as_i64().unwrap_or(0) } else { 0 });
            if let (Some(a), Some(b)) = (r["spend_tokens"].as_i64(), x["spend_tokens"].as_i64()) {
                r["spend_tokens"] = json!(a + b);
            }
        }
        let need = |t: &Value| t["need"].as_f64().unwrap_or(0.0);
        if let Some(all) = r["teams"].as_array_mut() {
            all.sort_by(|a, b| need(b).total_cmp(&need(a)));
        }
    }

    /// A list across teams: each remote's rows added, marked with their machine. An id gets the machine in front, so
    /// the button that sends it back (Undo) goes there.
    fn listed(&self, method: &str, key: Option<&str>, p: &Value, r: &mut Value, sort: Option<fn(&Value) -> String>) {
        if is_set(&p["team"]) {
            return;
        }
        let mut more = vec![];
        for (m, x, _) in self.ask_every_machine(method, Some(p)) {
            let rows = key.map_or(&x, |k| &x[k]);
            for y in rows.as_array().into_iter().flatten() {
                let mut y = merged(y, json!({"machine": m}));
                if let Some(id) = y["id"].as_str().filter(|i| !i.is_empty()) {
                    y["id"] = json!(format!("{m}/{id}"));
                }
                more.push(y);
            }
        }
        let rows = match key {
            Some(k) => r[k].as_array_mut(),
            None => r.as_array_mut(),
        };
        if let Some(rows) = rows {
            rows.extend(more);
            match (sort, method) {
                (Some(f), "activity.list") => rows.sort_by_key(|y| std::cmp::Reverse(f(y))),
                (Some(f), _) => rows.sort_by_key(f),
                _ => {}
            }
        }
    }

    /// What a remote adds to the answers that list every team.
    fn merge(&self, name: &str, mut r: Value, p: &Value) -> Value {
        let text = |y: &Value, k: &str| y[k].as_str().unwrap_or_default().to_string();
        match name {
            "brain.snapshot" => {
                let mut teams = r["teams"].as_array().cloned().unwrap_or_default();
                for (_, rows, ok) in self.remote_rows() {
                    teams.extend(rows.iter().map(|x| merged(x, json!({"reachable": ok}))));
                }
                let mut starting = r["starting"].as_array().cloned().unwrap_or_default();
                starting.extend(self.starting());
                (r["teams"], r["machines"], r["starting"]) = (json!(teams), json!(self.machines()), json!(starting));
            }
            "teams.list" => {
                let mut teams = r["teams"].as_array().cloned().unwrap_or_default();
                teams.extend(self.running());
                r["teams"] = json!(teams);
            }
            "mcp.list_teams" => {
                let mut running = r["running"].as_array().cloned().unwrap_or_default();
                running.extend(self.running());
                r["running"] = json!(running);
            }
            "menu.state" => self.panel(&mut r, &self.ask_every_machine("menu.state", None)),
            "menu.poll" => {
                let got = self.ask_every_machine("menu.poll", None);
                self.panel(&mut r["panel"], &got);
                r["count"] = r["panel"]["count"].clone();
                for (m, x, _) in got.iter().filter(|g| g.2) {
                    let events = x["events"].as_array().into_iter().flatten();
                    let events =
                        events.map(|e| merged(e, json!({"key": format!("{m}|{}", text(e, "key")), "machine": m})));
                    if let Some(all) = r["events"].as_array_mut() {
                        all.extend(events);
                    }
                }
            }
            "review.waiting" => self.listed(
                "review.waiting",
                None,
                p,
                &mut r,
                Some(|w| {
                    format!("{}\0{}", w["team"].as_str().unwrap_or_default(), w["role"].as_str().unwrap_or_default())
                }),
            ),
            "activity.list" => self.listed(
                "activity.list",
                Some("rows"),
                p,
                &mut r,
                Some(|y| {
                    format!("{}\0{}", y["day"].as_str().unwrap_or_default(), y["at"].as_str().unwrap_or_default())
                }),
            ),
            "mcp.needs_you" => self.listed("mcp.needs_you", Some("needs_you"), p, &mut r, None),
            "preview.list" => {
                self.listed("preview.list", None, p, &mut r, None);
                self.carry_previews(&mut r);
            }
            _ => {}
        }
        r
    }

    /// A preview on another machine answers at that machine's own address: its port is carried here, and the row names
    /// the address here once it answers. Previews that stopped there lose theirs.
    fn carry_previews(&self, rows: &mut Value) {
        let lines: BTreeMap<String, Value> =
            self.machines().into_iter().map(|m| (text(&m, "name").to_string(), m)).collect();
        let mut tunnels = lock(&self.tunnels);
        let mut kept = BTreeSet::new();
        for row in rows.as_array_mut().into_iter().flatten() {
            let Some(line) = row["machine"].as_str().and_then(|m| lines.get(m)) else { continue };
            let Some(there) = row["port"].as_u64().filter(|_| row["state"] == "running") else { continue };
            let there = there as u16;
            (row["url"], row["port"], row["state"]) = (Value::Null, Value::Null, json!("starting"));
            if line["state"] != "connected" {
                continue; // dialled again once the machine is back
            }
            let key = (text(line, "name").to_string(), text(row, "team").to_string(), text(row, "role").to_string());
            if tunnels.get_mut(&key).is_some_and(|t| t.there != there || (t.up && t.ended())) {
                tunnels.remove(&key);
            }
            let port = match tunnels.entry(key.clone()) {
                Entry::Occupied(t) => t.into_mut().port(),
                Entry::Vacant(at) => match Tunnel::open(&self.rt.sock, text(line, "target"), there) {
                    Ok(t) => at.insert(t).port(),
                    Err(e) => Err(e.to_string()),
                },
            };
            match port {
                Ok(None) => {}
                Ok(Some(p)) => {
                    (row["url"], row["port"], row["state"]) =
                        (json!(format!("http://localhost:{p}")), json!(p), json!("running"));
                }
                Err(said) => {
                    let reason = format!("The preview runs on {}, but this Mac couldn't connect to it.", key.0);
                    (row["state"], row["reason"], row["output"], row["fix"]) =
                        (json!("failed"), json!(reason), json!(said), json!("retry"));
                }
            }
            kept.insert(key);
        }
        tunnels.retain(|k, _| kept.contains(k));
    }

    /// The brain's handlers, each going where its team lives, plus the machine handlers. Lists add remote rows. An
    /// agent's own calls stay here: it is on this machine, and must not reach another.
    pub fn wrap(this: Arc<Remotes>, mut handlers: Handlers) -> Handlers {
        let mut out: Handlers = vec![];
        handlers.push(("remote.repos", Box::new(|_, _| Ok(json!(repos())))));
        for (name, h) in handlers {
            if crate::bridge::METHODS.contains(&name) {
                out.push((name, h));
                continue;
            }
            let (routed, me) = (this.routed(name, h), (*this).clone());
            let merges = [
                "brain.snapshot",
                "teams.list",
                "menu.state",
                "menu.poll",
                "mcp.list_teams",
                "review.waiting",
                "activity.list",
                "mcp.needs_you",
                "preview.list",
            ];
            out.push((
                name,
                if merges.contains(&name) {
                    Box::new(move |p, call| routed(p.clone(), call).map(|r| me.merge(name, r, &p)))
                } else {
                    routed
                },
            ));
        }
        out.extend(Remotes::handlers(this));
        out
    }

    // --- starting a team there: its progress comes from that brain ---

    /// Teams starting on a machine, from that brain, until they have all finished starting.
    fn starting(&self) -> Vec<Value> {
        let pending: Vec<String> = self.state().starts.iter().cloned().collect();
        let mut out = vec![];
        for m in pending {
            let Ok(got) = self.call(&m, "brain.snapshot", None, Some(LIST_S)) else { continue };
            let rows = got["starting"].as_array().cloned().unwrap_or_default();
            if rows.iter().all(|r| is_set(&r["done"])) {
                self.state().starts.remove(&m);
            }
            out.extend(rows.iter().map(|r| merged(r, json!({"machine": m}))));
        }
        out
    }

    // --- the machine handlers (here only) ---

    /// A machine's line, and when it answers: whether Assieme there is current, and its Claude Code and Codex.
    pub fn check(&self, machine: &str) -> Result<Value, RemoteError> {
        let m = self
            .machines()
            .into_iter()
            .find(|x| x["name"] == machine)
            .ok_or_else(|| err(format!("No machine named {machine}.")))?;
        let out = merged(&m, json!({"job": self.job(m["target"].as_str().unwrap_or_default())}));
        if m["state"] != "connected" {
            return Ok(merged(&out, json!({"ready": false})));
        }
        let asked = self
            .call(machine, "remote.version", None, Some(15.0))
            .and_then(|v| Ok((v, self.call(machine, "setup.status", None, Some(CALL_S))?)));
        Ok(match asked {
            Err(e) => merged(&out, json!({"ready": false, "problem": e.message})),
            Ok((version, st)) => merged(
                &out,
                json!({"ready": true, "outdated": version != VERSION, "git": st["git"], "agents": st["agents"]}),
            ),
        })
    }

    /// Test connection: add the machine (the core dials it) and say what is there, in one of the `result`s.
    pub fn test(&self, target: &str) -> Result<Value, RemoteError> {
        let target = target.trim();
        if !target_ok(target) {
            return Err(err(HOST_HELP));
        }
        let name = match self.machines().into_iter().find(|m| m["target"] == target) {
            Some(known) => {
                let name = known["name"].as_str().unwrap_or_default().to_string();
                if known["state"] != "connected"
                    && let Err(e) = self.rt.call("machine.connect", json!({"machine": name}))
                {
                    return Ok(merged(&failure(target, &e), json!({"name": name})));
                }
                name
            }
            None => match self.rt.call("machine.add", json!({"target": target, "session": SESSION})) {
                Ok(added) => {
                    self.forget_cached();
                    added["name"].as_str().unwrap_or_default().to_string()
                }
                Err(e) => return Ok(failure(target, &e)),
            },
        };
        let c = self.check(&name)?;
        if c["ready"] == true {
            let mut st = self.state(); // found ready (set up from another Mac): its brain is looked after too
            if st.set_up.insert(name) {
                self.save(&st);
            }
        }
        let result = if c["ready"] == true {
            "ready"
        } else if c["state"] == "connected" {
            "not_set_up"
        } else {
            c["state"].as_str().unwrap_or("unreachable")
        };
        Ok(merged(&c, json!({"result": result})))
    }

    /// `remote.test` with the key the machine offers when ssh doesn't know it or it changed ("Trust build-server?").
    pub fn test_with_key(&self, target: &str) -> Result<Value, RemoteError> {
        let mut got = self.test(target)?;
        if matches!(got["result"].as_str(), Some("new_host_key" | "host_key_changed")) {
            got["key"] = host_key(target.trim()).unwrap_or(Value::Null);
            got["known_as"] = json!(host_and_port(target.trim()).map(|(host, port)| known_as(&host, &port)));
        }
        Ok(got)
    }

    /// "Installing Assieme's background service · 40%": the share of the install's steps done.
    /// shortcut: counts whole steps, not bytes; read the copy's progress if a step takes long.
    fn install_progress(&self, target: &str) -> Value {
        let job = self.job(target.trim());
        let steps = job["steps"].as_array().cloned().unwrap_or_default();
        if steps.is_empty() {
            return json!({"done": null, "total": null, "eta_s": null});
        }
        let done = steps.iter().filter(|s| s["state"] == "done").count();
        json!({"done": done, "total": steps.len(), "eta_s": null})
    }

    /// "Stop and remove the install": the install stops before its next step, then what it copied to a machine that
    /// had no Assieme goes (assieme-core, its asm link and the assieme launcher in ~/.local/bin) and the machine is
    /// forgotten here. A machine that had Assieme before keeps it, and so does one whose install has finished.
    fn install_stop(&self, target: &str) -> Result<Value, RemoteError> {
        let target = target.trim().to_string();
        match self.state().jobs.get_mut(&target).filter(|j| j["done"] == false) {
            None => return Err(err(format!("Assieme isn't installing on {target}."))),
            Some(j) if j["stop"] == true => return Ok(json!({"ok": true})),
            Some(j) => j["stop"] = json!(true),
        }
        self.spawn(move |me| {
            // shortcut: a step already running finishes first (a copy can take minutes); kill it if that matters
            for _ in 0..600 {
                if me.job(&target)["done"] == true {
                    break;
                }
                std::thread::sleep(Duration::from_secs(1));
            }
            let job = me.job(&target);
            if [&job["done"], &job["stop"], &job["fresh"]].iter().any(|v| **v != true) {
                return; // still installing, started again since, or Assieme was there before
            }
            let remove = concat!(
                r#"d="$HOME/.local/bin"; s="$HOME/.local/share/assieme-core"; "#,
                r#"[ "$(readlink "$d/asm")" = assieme-core ] && rm -f "$d/asm"; rm -f "$d/assieme" "$d/assieme-core"; "#,
                r#"rm -rf "$s"; pkill -f "$d/assieme-core" 2>/dev/null; pkill -f "$s/" 2>/dev/null; :"#
            );
            let machine = job["machine"].as_str().filter(|m| !m.is_empty());
            // over the core's own line first: ssh from here can't answer a machine that asks for a password
            if let Some(m) = machine {
                let _ = me.exec(m, remove, CALL_S, b"");
            }
            let _ = ssh_line(&target, remove);
            if let Some(machine) = machine {
                let _ = me.forget(machine); // it may be gone already
            }
        });
        Ok(json!({"ok": true}))
    }

    fn job(&self, target: &str) -> Value {
        self.state().jobs.get(target).cloned().unwrap_or(Value::Null)
    }

    fn job_edit(&self, target: &str, f: impl FnOnce(&mut Value)) {
        self.state().jobs.get_mut(target).map(f);
    }

    /// Set up Assieme there in the background: the runtime, Assieme itself, then its brain. Progress in `job`.
    pub fn setup(&self, target: &str) -> Result<Value, RemoteError> {
        let target = target.trim().to_string();
        if !target_ok(&target) {
            return Err(err(HOST_HELP));
        }
        let steps: Vec<Value> =
            ["runtime", "assieme", "brain"].iter().map(|id| json!({"id": id, "state": "waiting"})).collect();
        {
            let mut st = self.state();
            if st.jobs.get(&target).is_some_and(|j| j["done"] == false) {
                return Ok(json!({"job": st.jobs[&target]}));
            }
            let job = json!({"target": target, "machine": null, "done": false, "error": null, "steps": steps});
            st.jobs.insert(target.clone(), job);
        }
        let t = target.clone();
        self.spawn(move |me| me.run_setup(&t));
        Ok(json!({"job": self.job(&target)}))
    }

    fn run_setup(&self, target: &str) {
        let result = (|| -> Result<(), RemoteError> {
            for i in 0..3 {
                if self.job(target)["stop"] == true {
                    return Err(err("Stopped."));
                }
                self.job_edit(target, |j| j["steps"][i]["state"] = json!("doing"));
                let machine = self.job(target)["machine"].as_str().unwrap_or_default().to_string();
                match i {
                    0 => self.add_installing(target)?,
                    1 => self.install_launcher(&machine)?,
                    _ => self.start_brain(&machine, true)?,
                }
                self.job_edit(target, |j| j["steps"][i]["state"] = json!("done"));
            }
            let machine = self.job(target)["machine"].as_str().unwrap_or_default().to_string();
            let mut st = self.state();
            st.set_up.insert(machine);
            self.save(&st);
            Ok(())
        })();
        self.job_edit(target, |j| {
            if let Err(e) = result {
                // shown on the sheet, with Try again
                for s in j["steps"].as_array_mut().into_iter().flatten().filter(|s| s["state"] == "doing") {
                    s["state"] = json!("failed");
                }
                j["error"] = json!(e.message);
            }
            j["done"] = json!(true);
        });
    }

    /// `assieme` there: a launcher for the `asm` that `machine add` copied, so `call` and `serve` reach `asm cli`.
    pub fn install_launcher(&self, machine: &str) -> Result<(), RemoteError> {
        let line = concat!(
            r#"printf '%s\n' '#!/bin/sh' 'exec "$HOME/.local/bin/assieme-core" cli "$@"' > "$HOME/.local/bin/assieme" "#,
            r#"&& chmod +x "$HOME/.local/bin/assieme""#
        );
        if self.exec(machine, line, CALL_S, b"")?.0 != 0 {
            return Err(err(format!("Assieme isn't installed on {machine}.")));
        }
        Ok(())
    }

    fn asm_cli(&self, args: &[&str]) -> Result<Value, RemoteError> {
        let mut cmd = std::process::Command::new(crate::util::which("asm").unwrap_or_else(|| "asm".into()));
        cmd.args(args).arg("--json").env_clear().envs(crate::runtime::clean_env(&std::env::vars().collect()));
        cmd.env("ASM_SOCKET", &self.rt.sock).env("ASM_SESSION", &self.rt.session);
        let Some(out) = crate::setup::run(cmd, None, Duration::from_secs(600)).ok().flatten() else {
            return Err(err("the core failed"));
        };
        let (stdout, stderr) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        let said = if stdout.trim().is_empty() { stderr.trim() } else { stdout.trim() };
        let Ok(reply) = said.lines().next_back().map_or(Err(String::new()), crate::util::parse_json) else {
            let said = if stderr.trim().is_empty() { stdout.trim() } else { stderr.trim() };
            return Err(err(if said.is_empty() { "the core failed" } else { said }));
        };
        if !out.status.success() || reply.get("error").is_some() {
            return Err(err(reply["error"]["message"].as_str().filter(|m| !m.is_empty()).unwrap_or("the core failed")));
        }
        Ok(reply)
    }

    /// A connected machine whose Assieme is another version than this Mac's. One that doesn't answer isn't judged.
    fn is_older(&self, m: &Value) -> bool {
        m["state"] == "connected"
            && self
                .call(m["name"].as_str().unwrap_or_default(), "remote.version", None, Some(15.0))
                .is_ok_and(|v| v != VERSION)
    }

    /// The machine, added with asm on it: the core copies itself there, or the Linux build the app carries.
    fn add_installing(&self, target: &str) -> Result<(), RemoteError> {
        let mut known = self.machines().into_iter().find(|m| m["target"] == target);
        match &known {
            Some(m) if m["state"] == "needs_update" || self.is_older(m) => {
                let name = m["name"].as_str().unwrap_or_default();
                self.asm_cli(&["machine", "update", name])?;
                self.connect(name)?; // the update restarted asm there: the next steps need its line back
            }
            None => {
                let fresh = no_assieme_there(target); // before the copy: after it, an older install can't be told apart
                self.job_edit(target, |j| j["fresh"] = json!(fresh)); // Stop may remove it
                known = Some(self.asm_cli(&["machine", "add", target, "--session", SESSION, "--install"])?);
            }
            _ => {}
        }
        self.forget_cached();
        let name = known.map(|m| m["name"].clone());
        self.job_edit(target, |j| j["machine"] = name.unwrap_or(Value::Null));
        Ok(())
    }

    fn brains(&self, machine: &str) -> Vec<Value> {
        self.forget_cached();
        let raw = self.terminal_list();
        let at = format!("{machine}/");
        let brain = |t: &&Value| {
            t["address"].as_str().is_some_and(|a| a.starts_with(&at))
                && t["labels"][SERVICE] == BRAIN
                && t["state"] == "live"
        };
        raw["terminals"].as_array().into_iter().flatten().filter(brain).cloned().collect()
    }

    /// Assieme's brain there, in a terminal of that machine's core, answering before this returns.
    pub fn start_brain(&self, machine: &str, restart: bool) -> Result<(), RemoteError> {
        let running = self.brains(machine);
        if !running.is_empty() && !restart {
            return Ok(());
        }
        for t in &running {
            self.rt.kill(t["address"].as_str().unwrap_or_default()).map_err(|e| err(e.message))?;
        }
        // It finds its core through the variable the core gives every program in its terminals.
        let line = format!("ASSIEME_ASM_SOCKET=\"$ASM_TERMINAL_SOCKET\" exec {ASSIEME} serve");
        let run = json!({"on": machine, "name": BRAIN_NAME, "labels": {SERVICE: BRAIN}, "wait": false, "no_parent": true, "line": line});
        self.rt.call("terminal.run", run).map_err(|e| err(e.message))?;
        let deadline = Instant::now() + BRAIN_WAIT;
        loop {
            match self.call(machine, "settings.get", None, Some(5.0)) {
                Ok(_) => return Ok(()),
                Err(e) if Instant::now() >= deadline => {
                    return Err(err(format!("Assieme started on {machine} but doesn't answer: {}", e.message)));
                }
                Err(_) => std::thread::sleep(Duration::from_secs(1)),
            }
        }
    }

    pub fn connect(&self, machine: &str) -> Result<Value, RemoteError> {
        let got = self.rt.call("machine.connect", json!({"machine": machine})).map_err(|e| err(e.message));
        self.forget_cached(); // its line just changed
        got
    }

    /// This Mac stops showing it. Its agents keep running there.
    pub fn forget(&self, machine: &str) -> Result<Value, RemoteError> {
        self.rt.call("machine.rm", json!({"machine": machine})).map_err(|e| err(e.message))?;
        lock(&self.tunnels).retain(|k, _| k.0 != machine);
        self.forget_cached();
        let mut st = self.state();
        st.rows.remove(machine);
        st.set_up.remove(machine);
        self.save(&st);
        Ok(json!({"ok": true}))
    }

    /// Terminal, on `ssh <target>` (a password, a new host key) or on the core's login for a machine already added.
    /// The person answers ssh there; Assieme sees none of it.
    pub fn open_terminal(&self, target: Option<&str>, machine: Option<&str>) -> Result<Value, RemoteError> {
        let line = if let Some(machine) = machine.filter(|m| !m.is_empty()) {
            if !self.machines().iter().any(|x| x["name"] == machine) {
                return Err(err(format!("No machine named {machine}.")));
            }
            let asm = crate::util::which("asm").map_or("asm".into(), |p| p.to_string_lossy().into_owned());
            let (sock, session) = (self.rt.sock.to_string_lossy().into_owned(), &self.rt.session);
            format!(
                "ASM_SOCKET={} ASM_SESSION={} exec {} machine login {}",
                quote(&sock),
                quote(session),
                quote(&asm),
                quote(machine)
            )
        } else {
            let target = target.unwrap_or_default().trim();
            if !target_ok(target) {
                return Err(err(HOST_HELP));
            }
            format!(
                "ssh -- {} exit && echo \"Logged in. You can close this window and go back to Assieme.\"",
                quote(target)
            )
        };
        let path = crate::quiet::state_dir().join("ssh-login.command");
        let fail = |e: std::io::Error| err(e.to_string());
        std::fs::create_dir_all(path.parent().unwrap_or(Path::new("."))).map_err(fail)?;
        std::fs::write(&path, format!("#!/bin/sh\n{line}\n")).map_err(fail)?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).map_err(fail)?;
        let _ = std::process::Command::new("open").args(["-a", "Terminal"]).arg(&path).output();
        Ok(json!({"ok": true}))
    }

    pub fn machines_view(&self) -> Vec<Value> {
        let set_up = self.state().set_up.clone();
        let view = |m: Value| {
            let job = self.job(m["target"].as_str().unwrap_or_default());
            let set = set_up.contains(m["name"].as_str().unwrap_or_default());
            merged(&m, json!({"job": job, "set_up": set}))
        };
        self.machines().into_iter().map(view).collect()
    }

    pub fn handlers(this: Arc<Remotes>) -> Handlers {
        let table: [(&'static str, Method<Remotes>); 12] = [
            ("remote.hosts", |me, _| {
                Ok(json!({"ssh": ssh_hosts(), "tailscale": tailscale_hosts(), "machines": me.machines_view()}))
            }),
            ("remote.machines", |me, _| Ok(json!(me.machines_view()))),
            ("remote.check", |me, p| Ok(me.check(text(p, "machine"))?)),
            ("remote.test", |me, p| Ok(me.test_with_key(&target_of(p))?)),
            ("remote.trust_host", |_, p| Ok(trust_host(&target_of(p), text(p, "fingerprint"))?)),
            ("remote.install_progress", |me, p| Ok(me.install_progress(&target_of(p)))),
            ("remote.install_stop", |me, p| Ok(me.install_stop(&target_of(p))?)),
            ("remote.setup", |me, p| Ok(me.setup(&target_of(p))?)),
            ("remote.job", |me, p| Ok(json!({"job": me.job(&target_of(p))}))),
            ("remote.connect", |me, p| Ok(me.connect(text(p, "machine"))?)),
            ("remote.forget", |me, p| Ok(me.forget(text(p, "machine"))?)),
            ("remote.terminal", |me, p| Ok(me.open_terminal(Some(&target_of(p)), p["machine"].as_str())?)),
        ];
        on_all(&this, table)
    }

    // --- the brain's tick ---

    /// After the Mac slept, dial every machine at once instead of at the core's next retry. A machine Assieme set up
    /// whose brain is gone (the machine restarted) gets it back. With the app closed, remote news notifies here.
    pub fn tick(&self, watching: bool) {
        let now = Instant::now();
        let slept = self.state().last_tick.is_some_and(|t| now - t > WOKE);
        self.state().last_tick = Some(now);
        self.forget_unknown();
        let settings = team_settings(&crate::settings::load(None));
        for m in self.machines() {
            let name = m["name"].as_str().unwrap_or_default().to_string();
            if m["state"] != "connected" {
                if slept {
                    self.spawn(move |me| drop(me.connect(&name))); // the next tick tries again
                }
                continue;
            }
            let busy = self.job(m["target"].as_str().unwrap_or_default())["done"] == false;
            let due = {
                let st = self.state();
                !st.reviving.contains(&name)
                    && st.revive_after.get(&name).is_none_or(|t| now >= *t)
                    && st.set_up.contains(&name)
            };
            if !due || busy {
                continue;
            }
            if self.brains(&name).is_empty() {
                self.state().reviving.insert(name.clone());
                self.spawn(move |me| me.revive(&name));
            } else if self.state().settings_sent.get(&name) != Some(&settings) {
                self.state().reviving.insert(name.clone());
                let settings = settings.clone();
                self.spawn(move |me| me.send_settings(&name, settings));
            }
        }
        if !watching {
            self.notify_news(now);
        }
    }

    /// Machines set up on a core that no longer knows them (added before the switch to asm) are dropped from set_up:
    /// the person adds them again. Only on a list the core gave: an unreachable core proves nothing.
    fn forget_unknown(&self) {
        let Ok(listed) = self.rt.call("machine.list", json!({})) else { return };
        let known: BTreeSet<&str> = listed["machines"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|m| m["session"] == SESSION)
            .filter_map(|m| m["name"].as_str())
            .collect();
        let mut st = self.state();
        let before = st.set_up.len();
        st.set_up.retain(|m| known.contains(m.as_str()));
        if st.set_up.len() != before {
            self.save(&st);
        }
    }

    /// Start the brain there; after a failure the next try waits. Never on the tick's own thread.
    fn revive(&self, name: &str) {
        let failed = self.start_brain(name, false).is_err();
        let mut st = self.state();
        if failed {
            st.revive_after.insert(name.into(), Instant::now() + REVIVE);
        }
        st.reviving.remove(name);
    }

    /// Gives the brain there this Mac's settings for teams. After a failure the next try waits. Never on the tick's own
    /// thread.
    fn send_settings(&self, name: &str, settings: Value) {
        let send = || -> Result<(), RemoteError> {
            let there = self.call(name, "settings.get", None, None)?;
            for (key, value) in settings.as_object().into_iter().flatten() {
                let (top, sub) = key.split_once('.').unwrap_or((key, ""));
                if there[top][sub] == *value {
                    continue;
                }
                let change = if top == "defaults" {
                    let mut all = there[top].as_object().cloned().unwrap_or_default();
                    all.insert(sub.into(), value.clone());
                    json!({"key": top, "value": all})
                } else {
                    json!({"key": key, "value": value})
                };
                self.call(name, "settings.set", Some(&change), None)?;
            }
            Ok(())
        };
        let sent = send().is_ok();
        let mut st = self.state();
        if sent {
            st.settings_sent.insert(name.into(), settings);
        } else {
            st.revive_after.insert(name.into(), Instant::now() + REVIVE);
        }
        st.reviving.remove(name);
    }

    /// With the app closed, ask a machine for its news only when its teams changed, or every POLL: each ask starts a
    /// process there.
    fn notify_news(&self, now: Instant) {
        for (m, rows, ok) in self.remote_rows() {
            let sig =
                json!(rows.iter().map(|r| [&r["address"], &r["state"], &r["status"]]).collect::<Vec<_>>()).to_string();
            let seen = self.state().polled.get(&m).cloned();
            if !ok || rows.is_empty() || seen.is_some_and(|(at, s)| s == sig && now - at < POLL) {
                continue;
            }
            self.state().polled.insert(m.clone(), (now, sig));
            let Ok(got) = self.call(&m, "menu.poll", None, Some(LIST_S)) else { continue };
            for e in got["events"].as_array().into_iter().flatten() {
                crate::live::notify(e["title"].as_str().unwrap_or_default(), e["body"].as_str().unwrap_or_default());
            }
        }
    }
}

// --- there: what the Mac's brain asks for ---

/// Git repositories in the home folder here, for New team's project field when this is the remote.
fn repos() -> Vec<String> {
    const DEPTH: usize = 3;
    fn walk(dir: &Path, level: usize, out: &mut Vec<PathBuf>) {
        if dir.join(".git").is_dir() {
            return out.push(dir.into());
        }
        if level + 1 >= DEPTH {
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for e in entries.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())) {
            let name = e.file_name().to_string_lossy().into_owned();
            if !name.starts_with('.') && name != "node_modules" && name != "Library" {
                walk(&e.path(), level + 1, out);
            }
        }
    }
    let home = crate::rules::home();
    let mut found = vec![];
    walk(Path::new(&home), 0, &mut found);
    let mut out: Vec<String> = found
        .iter()
        .map(|r| r.to_string_lossy().into_owned())
        .map(|r| r.strip_prefix(&home).map_or(r.clone(), |rest| format!("~{rest}")))
        .collect();
    out.sort();
    out
}

/// `remote.version`.
pub fn remote_handlers() -> Handlers {
    vec![("remote.version", Box::new(|_, _| Ok(json!(VERSION))))]
}

/// `assieme call <method>`: one request to this machine's brain, the parameters as JSON on stdin, the reply on
/// stdout. The Mac's brain reaches a remote brain this way, over the core's line. Returns the exit code.
pub fn call_main(method: &str, sock: Option<&Path>) -> i32 {
    let ask = || -> Result<String, &'static str> {
        let mut raw = String::new();
        std::io::stdin().read_to_string(&mut raw).map_err(|_| "Assieme isn't running on this machine.")?;
        let params = if raw.trim().is_empty() { Ok(json!({})) } else { crate::util::parse_json(&raw) };
        let params = params.map_err(|_| "The parameters were not JSON.")?;
        let down = |_| "Assieme isn't running on this machine.";
        let mut stream = std::os::unix::net::UnixStream::connect(
            sock.map_or_else(|| crate::quiet::state_dir().join("brain.sock"), Path::to_path_buf),
        )
        .map_err(down)?;
        let mut request = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
        if let Some(key) = crate::server::stored_key() {
            request["key"] = key.into();
        }
        writeln!(stream, "{request}").map_err(down)?;
        let mut line = String::new();
        std::io::BufReader::new(stream).read_line(&mut line).map_err(down)?;
        Ok(line)
    };
    let line = ask().unwrap_or_else(|message| json!({"error": {"message": message}}).to_string());
    println!("{}", line.trim_end_matches('\n'));
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The machine keeps its own ids: what its Activity row is called here has the machine's name in front.
    #[test]
    fn an_id_goes_to_its_machine_without_the_name() {
        for method in ["review.remove", "activity.undo"] {
            assert_eq!(strip(method, &json!({"id": "mini/a1", "team": "mini/x"}), "mini")["id"], "a1", "{method}");
        }
        assert_eq!(strip("review.get", &json!({"id": "mini/a1"}), "mini")["id"], "mini/a1");
    }

    /// Core refuses a command that asks for more time than it gives, and then the call never reaches the machine.
    #[test]
    fn no_call_asks_for_more_time_than_the_runtime_gives() {
        for method in crate::method_names::METHOD_NAMES {
            assert!(assieme_core::exec::timeout(Some(call_seconds(method))).is_ok(), "{method}");
        }
        // it may wait for another agent's merge, then runs the person's hooks twice
        assert!(call_seconds("review.merge") > 4.0 * 900.0);
        assert!(call_seconds("review.merge_stop") > CALL_S);
    }

    /// Core puts what ssh said after the first ": "; Test connection passes it on.
    #[test]
    fn a_refused_login_says_why() {
        let said = "dev@box wants a login typed by a person (a password or a code): Permission denied (publickey).";
        let e = RuntimeError::new("needs_login", said, "");
        let want = json!({"result": "needs_login", "target": "dev@box", "why": "Permission denied (publickey)."});
        assert_eq!(failure("dev@box", &e), want);
        let bare = RuntimeError::new("needs_login", "logging in to dev@box failed", "");
        assert_eq!(failure("dev@box", &bare), json!({"result": "needs_login", "target": "dev@box"}));
    }

    /// `parse_ssh` on the recorded cases in `tests/data/ssh_hosts.json`.
    #[test]
    fn ssh_hosts_as_recorded() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/ssh_hosts.json");
        let cases: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        for c in cases {
            assert_eq!(json!(parse_ssh(c["config"].as_str().unwrap())), c["hosts"], "{}", c["config"]);
        }
    }

    /// "ED25519 key fingerprint SHA256:…": the fingerprints ssh-keygen lists for a machine's keys, ED25519 first.
    #[test]
    fn host_key_fingerprints_put_ed25519_first() {
        let listed = "3072 SHA256:rsaRSA build-server (RSA)\n256 SHA256:edEDed build-server (ED25519)\n\
                      256 SHA256:ecEC build-server (ECDSA)\nnot a key line\n";
        let got = fingerprints(listed);
        let want = [("ED25519", "SHA256:edEDed"), ("ECDSA", "SHA256:ecEC"), ("RSA", "SHA256:rsaRSA")];
        assert_eq!(got, want.map(|(k, f)| (k.to_string(), f.to_string())));
    }

    /// Trust and connect never adds a key beside one ssh has for the host already, on port 22 or another.
    #[test]
    fn a_host_with_a_known_key_is_found() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("known_hosts");
        assert!(!known_already("build-server", "22", &file), "no file yet");
        let key = "AAAAC3NzaC1lZDI1NTE5AAAAIHdx0RS8JN4G4TQwz3hSPXo6lBKq8dIVw6vfYxwq4dQb";
        std::fs::write(&file, format!("build-server ssh-ed25519 {key}\n[box]:2222 ssh-ed25519 {key}\n")).unwrap();
        assert!(known_already("build-server", "22", &file));
        assert!(known_already("box", "2222", &file));
        assert!(!known_already("box", "22", &file), "another port is another entry");
        assert!(!known_already("other", "22", &file));
    }

    /// A known_hosts whose last line has no line break keeps that line, and the new key gets a line of its own.
    #[test]
    fn a_key_is_added_on_a_line_of_its_own() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("known_hosts");
        let after = |before: &str| {
            std::fs::write(&file, before).unwrap();
            add_keys(&file, "new ssh-ed25519 B\n").unwrap();
            std::fs::read_to_string(&file).unwrap()
        };
        assert_eq!(after("old ssh-ed25519 A"), "old ssh-ed25519 A\nnew ssh-ed25519 B\n");
        assert_eq!(after("old ssh-ed25519 A\n"), "old ssh-ed25519 A\nnew ssh-ed25519 B\n");
        std::fs::remove_file(&file).unwrap();
        add_keys(&file, "new ssh-ed25519 B\n").unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "new ssh-ed25519 B\n", "a new file");
    }
}
