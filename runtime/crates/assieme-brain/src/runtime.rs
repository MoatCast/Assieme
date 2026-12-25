//! The runtime layer: talks to Assieme's own core (`asm`, the fork in runtime/) over its socket. One JSON-RPC request
//! and reply per line, one connection per call.
use crate::server::BrainError;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Variables that mark "running inside another agent session". An inherited one turns off agents' transcripts
/// (CLAUDE_CODE_CHILD_SESSION) or confuses them; configuration and logins (CODEX_HOME, tokens) are kept.
const MARKERS: [&str; 13] = [
    "CLAUDECODE",
    "CLAUDE_CODE_CHILD_SESSION",
    "CLAUDE_CODE_ENTRYPOINT",
    "CLAUDE_CODE_SESSION_ID",
    "CLAUDE_CODE_HOST_SESSION_ID",
    "CLAUDE_CODE_SSE_PORT",
    "CLAUDE_CODE_MESSAGING_SOCKET",
    "CLAUDE_CODE_MESSAGING_TOKEN",
    "CLAUDE_CODE_SESSION_ATTENDED",
    "CLAUDE_PID",
    "CODEX_SANDBOX",
    "CODEX_SANDBOX_NETWORK_DISABLED",
    "CODEX_THREAD_ID",
];

/// An error from the core (or from starting it), with its error kind and a hint.
#[derive(Debug, Clone, PartialEq)]
pub struct RuntimeError {
    pub kind: String,
    pub message: String,
    pub hint: String,
}

impl RuntimeError {
    pub(crate) fn new(kind: &str, message: impl Into<String>, hint: &str) -> RuntimeError {
        RuntimeError { kind: kind.into(), message: message.into(), hint: hint.into() }
    }
}

impl From<RuntimeError> for BrainError {
    fn from(e: RuntimeError) -> BrainError {
        BrainError::new(e.message)
    }
}

impl std::fmt::Display for RuntimeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

/// The environment without agent markers: an inherited Claude Code marker turns off agents' transcripts.
pub fn clean_env(env: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    env.iter().filter(|(k, _)| !MARKERS.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect()
}

/// The core's socket: `ASSIEME_ASM_SOCKET` for a brain on a remote machine, else the state folder's.
pub fn socket_path() -> PathBuf {
    match std::env::var_os("ASSIEME_ASM_SOCKET").filter(|s| !s.is_empty()) {
        Some(sock) => sock.into(),
        None => crate::quiet::state_dir().join("asm.sock"),
    }
}

/// A whole number as an integer.
fn number(x: f64) -> Value {
    if x.fract() == 0.0 && x.abs() < 9e15 { json!(x as i64) } else { json!(x) }
}

/// How long a call may take: its own wait (at most a day) plus 30 s here, plus 300 s when it reaches another machine
/// (`machine.*`, an `on` machine, or a `terminal`/`parent` address `machine/terminal`; the core allows its machine timeout and readiness).
fn limit(method: &str, params: &Value) -> Duration {
    let wait = params["timeout"].as_f64().filter(|t| t.is_finite() && *t >= 0.0).map(|t| t.min(86_400.0));
    let remote = method.starts_with("machine.")
        || params["on"].as_str().is_some_and(|m| !m.is_empty())
        || ["terminal", "parent"]
            .iter()
            .any(|k| params[*k].as_str().is_some_and(|v| v.contains('/') && !v.starts_with('/')));
    let base = if remote { 300.0 } else { 30.0 };
    Duration::from_secs_f64(base + wait.unwrap_or(0.0))
}

/// A client of Assieme's own core, one connection per call.
#[derive(Debug, Clone, PartialEq)]
pub struct Runtime {
    pub session: String,
    pub sock: PathBuf,
    limit: Option<Duration>,
}

impl Runtime {
    /// `session` is "assieme" for the app's core; `sock` None: the session's own socket.
    pub fn new(session: &str, sock: Option<PathBuf>) -> Runtime {
        Runtime { session: session.into(), sock: sock.unwrap_or_else(socket_path), limit: None }
    }

    /// Test-only: one limit for every call.
    pub fn with_limit(mut self, d: Duration) -> Runtime {
        self.limit = Some(d);
        self
    }

    /// Start this session's core (clean environment) unless it is listening; a stale socket file is removed.
    pub fn ensure_core(&self) -> Result<(), RuntimeError> {
        if UnixStream::connect(&self.sock).is_ok() {
            return Ok(());
        }
        if crate::util::which("asm").is_none() {
            return Err(no_runtime(std::env::current_exe().ok().as_deref()));
        }
        let failed =
            |e: std::io::Error| RuntimeError::new("start_failed", format!("Assieme's runtime did not start: {e}"), "");
        if self.sock.exists() {
            std::fs::remove_file(&self.sock).map_err(failed)?;
        }
        if let Some(dir) = self.sock.parent() {
            std::fs::create_dir_all(dir).map_err(failed)?;
        }
        // Agents inherit the core's PATH, so their `asm send` goes through quiet send.
        let shim = crate::quiet::install().map_err(failed)?;
        let path = format!("{}:{}", shim.display(), std::env::var("PATH").unwrap_or_default());
        let mut cmd = std::process::Command::new("asm");
        cmd.args(["server", "start"]).env_clear();
        for key in assieme_core::brain::KEPT_ENV {
            if let Some(v) = std::env::var_os(key) {
                cmd.env(key, v);
            }
        }
        let out = cmd
            .env("ASM_SESSION", &self.session)
            .env("ASM_SOCKET", &self.sock)
            .env("PATH", path)
            .output()
            .map_err(failed)?;
        if !out.status.success() {
            let said = if out.stderr.is_empty() { &out.stdout } else { &out.stderr };
            let said = String::from_utf8_lossy(said);
            let said = said.trim_matches(char::is_whitespace);
            return Err(RuntimeError::new("start_failed", format!("Assieme's runtime did not start: {said}"), ""));
        }
        Ok(())
    }

    /// One request; `params` is a JSON object.
    pub fn call(&self, method: &str, params: Value) -> Result<Value, RuntimeError> {
        let stream = match UnixStream::connect(&self.sock) {
            Ok(s) => s,
            Err(_) => {
                self.ensure_core()?;
                UnixStream::connect(&self.sock).map_err(|_| {
                    let at = self.sock.display();
                    RuntimeError::new("unavailable", format!("cannot reach Assieme's runtime at {at}"), "")
                })?
            }
        };
        let closed =
            || RuntimeError::new("unavailable", format!("Assieme's runtime closed the connection during {method}"), "");
        let limit = self.limit.unwrap_or_else(|| limit(method, &params));
        let slow =
            |e: &std::io::Error| matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut);
        let timed_out = || {
            let n = limit.as_secs_f64().ceil();
            RuntimeError::new("timeout", format!("Assieme's runtime did not answer {method} within {n} s"), "")
        };
        let unavailable = |_| {
            RuntimeError::new("unavailable", format!("cannot reach Assieme's runtime at {}", self.sock.display()), "")
        };
        stream.set_read_timeout(Some(limit)).map_err(unavailable)?;
        stream.set_write_timeout(Some(limit)).map_err(unavailable)?;
        let request = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
        let mut line = request.to_string().into_bytes();
        line.push(b'\n');
        let mut reader = BufReader::new(stream);
        reader.get_mut().write_all(&line).map_err(|e| if slow(&e) { timed_out() } else { closed() })?;
        let mut reply = vec![];
        match reader.read_until(b'\n', &mut reply) {
            Err(e) if slow(&e) => return Err(timed_out()),
            Ok(n) if n > 0 => {}
            _ => return Err(closed()),
        }
        // A bad reply from the core.
        let bad = || {
            RuntimeError::new(
                "bad_reply",
                format!("Assieme's runtime gave a reply that can't be read, to {method}"),
                "",
            )
        };
        let msg = crate::util::parse_json_bytes(&reply).map_err(|_| bad())?;
        if let Some(e) = msg.get("error") {
            let data = e.get("data").filter(|d| crate::util::is_set(d)).cloned().unwrap_or(json!({}));
            let text = |v: Option<&Value>, default: &str| v.and_then(Value::as_str).unwrap_or(default).to_string();
            return Err(RuntimeError {
                kind: text(data.get("kind"), "error"),
                message: text(e.get("message"), ""),
                hint: text(data.get("hint"), ""),
            });
        }
        msg.get("result").cloned().ok_or_else(bad)
    }

    /// A new terminal's address.
    pub fn start(
        &self,
        argv: &[String],
        cwd: &str,
        labels: &BTreeMap<String, String>,
        name: Option<&str>,
        parent: Option<&str>,
    ) -> Result<String, RuntimeError> {
        let mut p = Map::new();
        p.insert("argv".into(), json!(argv));
        p.insert("cwd".into(), json!(cwd));
        p.insert("labels".into(), json!(labels));
        p.insert("wait".into(), json!(false));
        if let Some(name) = name.filter(|n| !n.is_empty()) {
            p.insert("name".into(), json!(name));
        }
        if let Some(parent) = parent.filter(|n| !n.is_empty()) {
            p.insert("parent".into(), json!(parent));
            // The parent only hears its news: merging or stopping it must not end its reports.
            p.insert("outlive_parent".into(), json!(true));
        }
        let got = self.call("terminal.run", Value::Object(p))?;
        got["address"].as_str().map(String::from).ok_or_else(|| {
            RuntimeError::new("bad_reply", "Assieme's runtime gave a reply that can't be read, to terminal.run", "")
        })
    }

    pub fn send(&self, t: &str, text: &str, timeout_s: f64) -> Result<Value, RuntimeError> {
        self.call("terminal.send", json!({"terminal": t, "text": text, "timeout": number(timeout_s)}))
    }

    /// Send now: the core sets a person's unsent text aside with the agent's own key, then types. `text` in the
    /// reply says where theirs is then.
    pub fn send_aside(&self, t: &str, text: &str) -> Result<Value, RuntimeError> {
        self.call("terminal.send", json!({"terminal": t, "text": text, "deliver": "set_aside"}))
    }

    pub fn keys(&self, t: &str, keys: &[&str]) -> Result<(), RuntimeError> {
        self.call("terminal.keys", json!({"terminal": t, "keys": keys})).map(drop)
    }

    /// Press the program's own stop key (Esc for an agent). It ends the turn, never the program.
    pub fn interrupt(&self, t: &str, timeout_s: f64) -> Result<Value, RuntimeError> {
        self.call("terminal.interrupt", json!({"terminal": t, "timeout": number(timeout_s)}))
    }

    pub fn label(&self, t: &str, labels: &BTreeMap<String, Value>) -> Result<(), RuntimeError> {
        self.call("terminal.label", json!({"terminal": t, "labels": labels})).map(drop)
    }

    /// The screen's text; `lines` 0 for the whole screen.
    pub fn read(&self, t: &str, lines: i64) -> Result<String, RuntimeError> {
        let got = self.call("terminal.read", json!({"terminal": t, "lines": lines}))?;
        got["text"].as_str().map(String::from).ok_or_else(|| {
            RuntimeError::new("bad_reply", "Assieme's runtime gave a reply that can't be read, to terminal.read", "")
        })
    }

    pub fn get(&self, t: &str) -> Result<Value, RuntimeError> {
        self.call("terminal.get", json!({"terminal": t}))
    }

    pub fn wait(&self, t: &str, timeout_s: f64) -> Result<Value, RuntimeError> {
        self.call("terminal.wait", json!({"terminal": t, "timeout": number(timeout_s)}))
    }

    pub fn kill(&self, t: &str) -> Result<(), RuntimeError> {
        let _stopping = crate::comeback::stopping(t);
        self.call("terminal.kill", json!({"terminal": t}))?;
        crate::comeback::ended(t); // stopped, not cut off: it is never offered back
        Ok(())
    }

    /// [`Runtime::kill`] for an agent (its row) whose end is no news to its lead, which gets no note: it starts again at
    /// once, or its work was merged or discarded.
    pub fn replace(&self, row: &Value) -> Result<(), RuntimeError> {
        let t = row["address"].as_str().unwrap_or("");
        let _stopping = crate::comeback::stopping(t);
        // with the commands it left running: no agent would list or stop those any more
        let mut p = json!({"terminal": t, "detached": true});
        if row["parent"].is_string() {
            p["caller"] = row["parent"].clone(); // as if its lead stopped it: that is no news to the lead
        }
        self.call("terminal.kill", p)?;
        crate::comeback::ended(t);
        Ok(())
    }

    /// Like [`Runtime::kill`], for an agent the person stops: it can still return to its conversation.
    pub fn stop(&self, t: &str) -> Result<(), RuntimeError> {
        let _stopping = crate::comeback::stopping(t);
        crate::comeback::stop_begins(t);
        if let Err(e) = self.call("terminal.kill", json!({"terminal": t})) {
            // no clear answer: its terminal may have ended all the same
            if !self.get(t).is_ok_and(|r| r["state"] == "finished") {
                return Err(e);
            }
        }
        crate::comeback::stopped(t);
        Ok(())
    }

    /// This machine's terminals. Another machine's (`gpu-box/t7`) belong to the brain there.
    pub fn list(&self, labels: &BTreeMap<String, String>, all: bool) -> Result<Vec<Value>, RuntimeError> {
        let got = self.call("terminal.list", json!({"labels": labels, "all": all}))?;
        let terminals = got["terminals"].as_array().cloned().unwrap_or_default();
        Ok(terminals.into_iter().filter(|t| !t["address"].as_str().unwrap_or_default().contains('/')).collect())
    }
}

/// No `asm` on PATH, asked by the program `exe`. Only the app and an agent's terminal have it there: a command run from
/// the runtime itself (`assieme …` in Terminal) means the app is closed, not that the runtime is missing.
fn no_runtime(exe: Option<&Path>) -> RuntimeError {
    if exe.and_then(Path::file_name).is_some_and(|n| n == "assieme-core") {
        return RuntimeError::new("not_running", "Assieme isn't running", "open Assieme, then run the command again");
    }
    RuntimeError::new("asm_missing", "Assieme's runtime is not installed", "reinstall Assieme, which carries it")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With the app closed, `assieme team status` finds no runtime on PATH, though it runs from the one the app carries.
    #[test]
    fn a_runtime_that_only_is_not_on_path_is_not_called_missing() {
        let e =
            no_runtime(Some(Path::new("/A/Assieme.app/Contents/Resources/asm/Core.app/Contents/MacOS/assieme-core")));
        assert_eq!((e.kind.as_str(), e.message.as_str()), ("not_running", "Assieme isn't running"));
        assert_eq!(no_runtime(Some(Path::new("/x/deps/it-12ab"))).kind, "asm_missing");
        assert_eq!(no_runtime(None).kind, "asm_missing");
    }

    #[test]
    fn limit_follows_the_methods_timeout() {
        assert_eq!(limit("terminal.wait", &json!({"timeout": 120})), Duration::from_secs(150));
        assert_eq!(limit("machine.exec", &json!({})), Duration::from_secs(300));
        assert_eq!(limit("machine.exec", &json!({"timeout": 60})), Duration::from_secs(360));
        assert_eq!(limit("terminal.run", &json!({"on": "box"})), Duration::from_secs(300));
        assert_eq!(limit("terminal.send", &json!({"terminal": "box/1", "timeout": 10})), Duration::from_secs(310));
        let text = json!({"terminal": "t1", "text": "see src/a.rs", "timeout": 10});
        assert_eq!(limit("terminal.send", &text), Duration::from_secs(40));
        assert_eq!(limit("terminal.wait", &json!({"timeout": -5})), Duration::from_secs(30));
        assert_eq!(limit("terminal.wait", &json!({"timeout": 1e30})), Duration::from_secs(86_430));
        assert_eq!(limit("terminal.list", &json!({})), Duration::from_secs(30));
    }
}
