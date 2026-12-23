// Changed by Assieme: renamed and adapted from herdr-core v0.1.19; see NOTICE.
//! Lines to other machines: the core keeps one framed connection open to each
//! machine it added, and calls naming `machine/…` go over it. The other way,
//! a core that dialed in (a peer) may have parents of terminals here: they
//! hear from them over the same line, or later from an outbox kept here.

use crate::machines::Machine;
use crate::rpc::RpcError;
use crate::runtime::{Core, State, now_ms};
use crate::wire::{self, Conn};
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::sync::{mpsc, oneshot};

/// A viewer here that a stream there goes to: its connection and channel.
type Sink = (Arc<Conn>, u32);

struct Stream {
    sink: Sink,
    /// The last grid forwarded to a resize-following observer.
    remote_cols: Option<u16>,
}

/// A pending reply, its stream sink and whether resize support is required.
type Waiting = (oneshot::Sender<Value>, Option<(Sink, bool)>);

mod mirror;
mod peers;
mod put;
mod route;
mod run;
mod viewers;
pub use mirror::*;
pub use peers::*;
pub use route::*;
use run::forward_once;
#[cfg(test)]
use viewers::automatic_input;
use viewers::{RESIZE_LOST, negotiate_resize, reattach};
pub use viewers::{Relayed, attach, conn_gone, relay_in};

#[cfg(test)]
mod tests;

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// One open line: calls go out on channel 0, replies come back by id;
/// attach streams there are relayed to viewers here.
pub struct Line {
    frames: mpsc::UnboundedSender<Vec<u8>>,
    pending: Mutex<HashMap<u64, Waiting>>,
    /// Stream channel there -> the viewer here.
    streams: Mutex<HashMap<u32, Stream>>,
    next: AtomicU64,
    /// The events subscription that keeps this machine's mirror: its call id,
    /// then its channel, and a line of events not yet whole.
    mirror: Mutex<(u64, Option<u32>, Vec<u8>)>,
    /// What the core there said it can do (its `hello`).
    features: Vec<String>,
    closed: AtomicBool,
    /// Puts in pieces take turns on it.
    bulk: put::Lane,
    /// Given up though it still hears from there (`remote/put.rs`): dialed again.
    pub(super) retired: tokio::sync::Notify,
}

impl Line {
    fn new(frames: mpsc::UnboundedSender<Vec<u8>>, hello: &Value) -> Arc<Line> {
        let features = hello["features"].as_array().into_iter().flatten();
        Arc::new(Line {
            features: features.filter_map(|f| f.as_str().map(String::from)).collect(),
            frames,
            closed: AtomicBool::new(false),
            pending: Mutex::default(),
            streams: Mutex::default(),
            next: AtomicU64::new(2),
            mirror: Mutex::default(),
            bulk: Default::default(),
            retired: Default::default(),
        })
    }

    fn close(&self) {
        let mut pending = lock(&self.pending);
        self.closed.store(true, Ordering::Relaxed);
        pending.clear();
    }

    /// A reply to one of our calls: to whoever waits for it.
    fn take_reply(&self, mut reply: Value) {
        let Some((waiter, sink)) = reply["id"].as_u64().and_then(|id| lock(&self.pending).remove(&id)) else {
            // Its caller gave up: nobody will read the stream this answer opened there.
            if let Some(there) = reply["result"]["channel"].as_u64() {
                let _ = self.frames.send(wire::encode(there as u32, wire::CLOSE, b""));
            }
            return;
        };
        if let (Some((sink, require_resize)), Some(there)) = (sink, reply["result"]["channel"].as_u64()) {
            if require_resize && reply["result"]["resize_notifications"] != true {
                let _ = self.frames.send(wire::encode(there as u32, wire::CLOSE, b""));
                reply = crate::rpc::response(
                    reply["id"].clone(),
                    Err(RpcError::new("unavailable", RESIZE_LOST, "attach again")),
                );
            } else {
                lock(&self.streams).insert(there as u32, Stream { sink, remote_cols: None });
            }
        }
        let _ = waiter.send(reply);
    }

    fn message(&self, message: &Value) {
        let _ = self.frames.send(wire::encode(0, wire::DATA, message.to_string().as_bytes()));
    }

    /// A call bounded by its deadline and the line's health.
    pub async fn call(
        &self,
        machine: &str,
        method: &str,
        params: Value,
        deadline: Duration,
    ) -> Result<Value, RpcError> {
        self.call_into(machine, method, params, None, deadline).await
    }

    /// A call whose reply may open a stream (`channel`): it goes to `sink`
    /// from its first byte.
    async fn call_into(
        &self,
        machine: &str,
        method: &str,
        params: Value,
        sink: Option<(Sink, bool)>,
        deadline: Duration,
    ) -> Result<Value, RpcError> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let req = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string();
        // Too big for one frame would end the whole line: refuse just this call.
        if req.len() > wire::MAX_PAYLOAD {
            return Err(RpcError::invalid_params(format!(
                "too big to send to {machine} ({} MB at most)",
                wire::MAX_PAYLOAD >> 20
            )));
        }
        let lost = || {
            RpcError::new(
                "unavailable",
                format!("lost the line to {machine} during the call"),
                "it may have happened there; check, then retry",
            )
        };
        let (tx, rx) = oneshot::channel();
        {
            let mut pending = lock(&self.pending);
            if self.closed.load(Ordering::Relaxed) {
                return Err(lost());
            }
            pending.insert(id, (tx, sink));
        }
        let _asked = Asked { line: self, id };
        self.frames.send(wire::encode(0, wire::DATA, req.as_bytes())).map_err(|_| lost())?;
        let reply = tokio::select! {
            biased;
            () = crate::server::request_cancelled() => return Err(crate::server::cancelled()),
            reply = tokio::time::timeout(deadline, rx) => reply.map_err(|_| {
                RpcError::new(
                    "unavailable",
                    format!("{machine} didn't answer within {} s", deadline.as_secs()),
                    if method == "terminal.send" {
                        "it may still have been typed; check with asm read before retrying"
                    } else {
                        "it may be busy or stuck; asm machine ls shows its line"
                    },
                )
            })?,
        };
        let reply = reply.map_err(|_| lost())?;
        match reply.get("error") {
            Some(e) => Err(RpcError::from_json(e)),
            None => Ok(reply["result"].clone()),
        }
    }
}

/// A call on its way: given up on (its deadline passed, or its caller went
/// away) before the reply came, the other side hears so and can stop it. A
/// call no longer pending was answered, or its line is gone.
struct Asked<'a> {
    line: &'a Line,
    id: u64,
}

impl Drop for Asked<'_> {
    fn drop(&mut self) {
        if lock(&self.line.pending).remove(&self.id).is_some() {
            self.line.message(&json!({"jsonrpc": "2.0", "method": "$/cancelRequest", "params": {"id": self.id}}));
        }
    }
}

pub enum LineState {
    Connecting,
    Connected(Arc<Line>),
    NeedsLogin {
        since_ms: u64,
    },
    /// Its asm speaks another protocol generation.
    NeedsUpdate {
        since_ms: u64,
    },
    Unreachable {
        since_ms: u64,
        why: String,
    },
}

/// A machine as `machine ls` and `ls` show it: its profile and its line now.
#[derive(Serialize, JsonSchema, Clone)]
pub struct MachineView {
    #[serde(flatten)]
    pub machine: Machine,
    /// connecting, connected, needs_login or unreachable.
    pub state: String,
    /// Since when it is not connected (ms since the epoch).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub since_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

pub fn view(st: &State, m: &Machine) -> MachineView {
    let (state, since_ms, why) = match st.lines.get(&m.id) {
        None | Some(LineState::Connecting) => ("connecting", None, None),
        Some(LineState::Connected(_)) => ("connected", None, None),
        Some(LineState::NeedsLogin { since_ms }) => ("needs_login", Some(*since_ms), None),
        Some(LineState::NeedsUpdate { since_ms }) => ("needs_update", Some(*since_ms), None),
        Some(LineState::Unreachable { since_ms, why }) => ("unreachable", Some(*since_ms), Some(why.clone())),
    };
    MachineView { machine: m.clone(), state: state.into(), since_ms, why }
}

fn reconnect_max() -> Duration {
    Duration::from_millis(std::env::var("ASM_RECONNECT_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(30_000))
}

/// Keeps the line to every added machine up.
pub fn start_all(core: &Arc<Core>) {
    let ids: Vec<String> = core.lock().machines.iter().map(|m| m.id.clone()).collect();
    for id in ids {
        keep_up(core, id);
    }
}

/// Dials the machine, holds the line, and dials again after a drop (backing
/// off to 30 s, or more slowly when a login is needed) until it is removed.
pub fn keep_up(core: &Arc<Core>, id: String) {
    let mut st = core.lock();
    st.lines.insert(id.clone(), LineState::Connecting);
    let task = tokio::spawn(supervise(core.clone(), id.clone()));
    if let Some(old) = st.line_tasks.insert(id, task.abort_handle()) {
        old.abort();
    }
}

pub fn forget(core: &Core, st: &mut State, id: &str) {
    for (address, record) in st.mirrors.remove(id).unwrap_or_default() {
        core.deliver(st, "removed", &address, json!({}), &record, Some(&record));
    }
    if let Some(LineState::Connected(line)) = st.lines.remove(id) {
        line.close();
    }
    if let Some(task) = st.line_tasks.remove(id) {
        task.abort();
    }
    // Viewers waiting for it won't get it back.
    let waiting: Vec<(usize, u32)> = st.relayed.iter().filter(|(_, r)| r.machine == id).map(|(k, _)| *k).collect();
    for key in waiting {
        if let Some(r) = st.relayed.remove(&key) {
            r.conn.with(|out| out.finish(key.1, b""));
        }
    }
}

async fn supervise(core: Arc<Core>, id: String) {
    let mut backoff = Duration::from_millis(250);
    let mut login_backoff = Duration::ZERO;
    loop {
        let Some(m) = core.lock().machines.iter().find(|m| m.id == id).cloned() else { return };
        let down = |st: &mut State, why: String| {
            let since_ms = match st.lines.get(&id) {
                Some(
                    LineState::Unreachable { since_ms, .. }
                    | LineState::NeedsLogin { since_ms }
                    | LineState::NeedsUpdate { since_ms },
                ) => *since_ms,
                _ => now_ms(),
            };
            let state = match why.as_str() {
                "needs_login" => LineState::NeedsLogin { since_ms },
                "needs_update" => LineState::NeedsUpdate { since_ms },
                _ => LineState::Unreachable { since_ms, why },
            };
            st.lines.insert(id.clone(), state);
            core.changed.notify_waiters();
        };
        let hello = json!({"framed": true, "core": core.info, "calls_you": m.name, "features": crate::api::FEATURES});
        match crate::machines::dial(&core.paths, m.reach(), m.session.as_deref(), hello).await {
            Ok(d) if d.hello["core"]["id"] != m.id.as_str() => {
                down(&mut core.lock(), format!("a different core answers there ({})", d.hello["core"]["id"]));
            }
            Ok(d) => {
                backoff = Duration::from_millis(250);
                login_backoff = Duration::ZERO;
                // It may have been updated since it was added.
                if let Some(v) = d.hello["version"].as_str().filter(|v| *v != m.version) {
                    let mut st = core.lock();
                    if let Some(saved) = st.machines.iter_mut().find(|x| x.id == id) {
                        saved.version = v.into();
                    }
                    crate::machines::save(&core.paths.state, &st.machines);
                }
                hold(&core, &m, d).await;
                // Dial again at once: most drops are a restart there. Calls meanwhile
                // wait for that dial instead of failing; only a failed one is "down".
                core.lock().lines.insert(id.clone(), LineState::Connecting);
                core.changed.notify_waiters();
                continue;
            }
            Err(e) if e.kind == "needs_login" => {
                down(&mut core.lock(), "needs_login".into());
                // Slow enough that a failing key doesn't get the person banned (fail2ban, CrowdSec),
                // but an ssh-agent unlocked later still reconnects on its own.
                login_backoff = Duration::from_secs(match login_backoff.as_secs() {
                    0 => 120,
                    120 => 300,
                    _ => 600,
                });
                tokio::time::sleep(login_backoff).await;
                continue;
            }
            Err(e) if e.kind == "incompatible" => down(&mut core.lock(), "needs_update".into()),
            Err(e) => down(&mut core.lock(), e.message),
        }
        tokio::time::sleep(backoff).await;
        backoff = (backoff * 2).min(reconnect_max());
    }
}

async fn refresh_status(core: &Arc<Core>, m: &Machine, line: &Arc<Line>) {
    loop {
        if let Ok(status) = line.call(&m.name, "server.status", json!({}), Duration::from_secs(2)).await {
            let mut st = core.lock();
            let Some(saved) = st.machines.iter_mut().find(|saved| saved.id == m.id) else { return };
            saved.keeps_running_after_logout = status["keeps_running_after_logout"].as_bool();
            saved.logout_linger_user = status["logout_linger_user"].as_str().map(String::from);
        }
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
}

/// Serves one open line until it closes.
async fn hold(core: &Arc<Core>, m: &Machine, mut d: crate::machines::Dialed) {
    let (frames, mut out) = mpsc::unbounded_channel::<Vec<u8>>();
    let line = Line::new(frames, &d.hello);
    {
        let mut st = core.lock();
        st.lines.insert(m.id.clone(), LineState::Connected(line.clone()));
        for message in st.machine_outbox.remove(&m.id).unwrap_or_default() {
            line.message(&message);
        }
    }
    core.changed.notify_waiters();
    tokio::spawn(reattach(core.clone(), m.clone(), line.clone()));
    let refresh = refresh_status(core, m, &line);
    tokio::pin!(refresh);
    // Everything that happens there, to keep its mirror here and tell subscribers.
    let id = line.next.fetch_add(1, Ordering::Relaxed);
    lock(&line.mirror).0 = id;
    line.message(&json!({"jsonrpc": "2.0", "id": id, "method": "events.subscribe", "params": {}}));
    let mut stdin = d.stdin;
    let writer = tokio::spawn(async move {
        while let Some(frame) = out.recv().await {
            if stdin.write_all(&frame).await.is_err() {
                return;
            }
        }
    });
    // ssh's own messages must not fill its pipe.
    let mut stderr = d.stderr;
    let drain = tokio::spawn(async move { tokio::io::copy(&mut stderr, &mut tokio::io::sink()).await });
    // It sends heartbeats: a machine silent this long is stuck, not quiet.
    let silence = crate::config::load(&core.paths.config).unwrap_or_default().machine_timeout()
        + crate::server::heartbeat_every();
    // Silence is no bytes at all: a big frame on a slow link keeps flowing.
    let heard = wire::Heard::default();
    let mut stdout = heard.watch(&mut d.stdout);
    let mut inflight = crate::server::Inflight::default();
    loop {
        let (channel, kind, payload) = tokio::select! {
            () = &mut refresh => break,
            frame = wire::read_frame(&mut stdout) => match frame {
                Ok(Some(frame)) => frame,
                _ => break,
            },
            () = line.retired.notified() => break,
            () = heard.silent_for(silence) => {
                logln!("core: {} sent nothing for {} s: line given up", m.name, silence.as_secs());
                break;
            }
        };
        match (channel, kind) {
            (0, wire::DATA) => {
                let Ok(message) = serde_json::from_slice::<Value>(&payload) else { continue };
                let mirror_call = lock(&line.mirror).0;
                match message["method"].as_str() {
                    None if message["id"] == mirror_call => {
                        lock(&line.mirror).1 = message["result"]["channel"].as_u64().map(|c| c as u32);
                        mirror_replace(core, m, message["result"]["terminals"].as_array().cloned().unwrap_or_default());
                        if message["result"]["channel"].is_u64() {
                            // Docs are not in terminal snapshots: readers must refetch after a gap.
                            core.documents_missed(&mut core.lock());
                        }
                    }
                    None => line.take_reply(message),
                    Some("$/cancelRequest") => {
                        let id = message["params"]["id"].to_string();
                        inflight.cancel(Some(&id));
                    }
                    Some(_) => {
                        inflight.spawn(message, |message| from_machine(core.clone(), m.clone(), line.clone(), message));
                    }
                }
            }
            (0, _) => {}
            (there, wire::DATA) if lock(&line.mirror).1 == Some(there) => {
                mirror_events(core, m, &line, &payload);
                let _ = line.frames.send(wire::encode(there, wire::CREDIT, &(payload.len() as u32).to_le_bytes()));
            }
            (there, wire::DATA) => {
                if let Some(Stream { sink: (conn, here), .. }) = lock(&line.streams).get(&there) {
                    conn.with(|out| {
                        out.data(*here, &payload);
                    });
                }
            }
            (there, wire::RESIZE) if payload.len() == 4 => {
                if let Some(Stream { sink: (conn, here), remote_cols }) = lock(&line.streams).get_mut(&there) {
                    *remote_cols = Some(u16::from_le_bytes([payload[0], payload[1]]));
                    conn.with(|out| out.ordered_resize(*here, &payload));
                }
            }
            (there, wire::CLOSE) => {
                if let Some(Stream { sink: (conn, here), .. }) = lock(&line.streams).remove(&there) {
                    core.lock().relayed.remove(&(conn_key(&conn), here));
                    conn.with(|out| out.finish(here, &payload));
                }
            }
            _ => {}
        }
    }
    writer.abort();
    drain.abort();
    // No longer the line to use, before anyone waiting hears it is lost (a
    // retry must not pick this dead line up again).
    {
        let mut st = core.lock();
        if matches!(st.lines.get(&m.id), Some(LineState::Connected(l)) if Arc::ptr_eq(l, &line)) {
            st.lines.insert(m.id.clone(), LineState::Connecting);
        }
    }
    // Calls still waiting on it fail now ("lost the line"), not at their deadline.
    line.close();
    // Viewers here hear that the line is gone and stay open; the programs keep
    // running there, and the viewers get them back with the line.
    let streams = std::mem::take(&mut *lock(&line.streams));
    for Stream { sink: (conn, here), remote_cols } in streams.into_values() {
        let cols = remote_cols
            .map(u64::from)
            .or_else(|| {
                core.lock()
                    .relayed
                    .get(&(conn_key(&conn), here))
                    .filter(|viewer| viewer.params["resize_notifications"] != true)
                    .and_then(|viewer| viewer.params["cols"].as_u64())
            })
            .unwrap_or(1);
        let notice = lost_notice(&m.name, cols);
        conn.with(|out| {
            out.data(here, notice.as_bytes());
        });
    }
    // Killed, not waited for: a Mac core once never heard the old ssh had
    // died and stayed "connecting" for good. It is reaped in the background.
    let _ = d.child.start_kill();
}

/// What a machine may ask of terminals here that are parents of its own.
const CALLS_BACK: &[&str] = &["terminal.send", "terminal.get", "terminal.read", "terminal.wait"];

/// A call or a note from a machine we dialed. It reaches only terminals here
/// that started work there: adding a machine gives it no say over the rest.
async fn from_machine(core: Arc<Core>, m: Machine, line: Arc<Line>, message: Value) {
    let method = message["method"].as_str().unwrap_or_default();
    let mut params = message["params"].clone();
    let key = if method == "notes" { "parent" } else { "terminal" };
    let parent = params[key].as_str().and_then(|t| {
        let st = core.lock();
        let id = st.reg.resolve(crate::addr::local(t, &core.info.id, &core.info.name).ok()?).ok()?;
        st.reg.terminals.get(&id).filter(|t| t.afar.contains(&m.id)).map(|_| id)
    });
    if method == "notes" {
        if let (Some(id), Some(text)) = (parent, params["text"].as_str()) {
            let mut st = core.lock();
            if message["id"].as_str().is_none_or(|note| st.reg.first_heard(note)) {
                st.reg.afar_notes.entry(id).or_default().push(text.into());
                core.save(&st);
            }
            drop(st);
            let _ = core.jobs.send(crate::notes::Job::Notes(id));
        }
        // Without this answer it comes again with the next line: only once it is on disk, or its parent is gone.
        if let Some(id) = message.get("id")
            && core.flush_saved().await.is_ok()
        {
            line.message(&crate::rpc::response(id.clone(), Ok(json!({}))));
        }
        return;
    }
    let result = match parent.filter(|_| CALLS_BACK.contains(&method)) {
        None => Err(RpcError::new(
            "denied",
            format!("{} may only reach the terminals here that started its own", m.name),
            "",
        )),
        Some(id) => {
            params["terminal"] = crate::terminals::address(id).into();
            if let Some(caller) = params["caller"].as_str() {
                params["caller"] = format!("{}/{caller}", m.name).into();
            }
            let call = crate::api::Call { core: &core, conn: None, plain: None };
            crate::api::dispatch(&call, method, params).await
        }
    };
    if let Some(id) = message.get("id") {
        line.message(&crate::rpc::response(id.clone(), result));
    }
}
