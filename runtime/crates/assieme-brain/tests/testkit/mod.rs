//! Shared test helpers: `use crate::testkit;` in unit tests (mounted in lib.rs). A temporary HOME and
//! state folder, a temporary git repository with one commit, and a fake core that logs every request and answers from
//! a table.
#![allow(dead_code)]
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

/// Looks every 25 ms until `ready` holds; fails naming `what` once `limit` has passed.
pub fn wait_until(what: &str, limit: std::time::Duration, mut ready: impl FnMut() -> bool) {
    let deadline = std::time::Instant::now() + limit;
    while !ready() {
        assert!(std::time::Instant::now() < deadline, "{what} took over {limit:?}");
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
}

/// Held by every unit test that sets `XDG_STATE_HOME`, so two of them never change it under each other.
pub static ENV: Mutex<()> = Mutex::new(());

/// A scratch folder under /var/tmp (short paths keep sockets under the macOS limit), removed on drop.
pub struct Temp(pub PathBuf);

impl Temp {
    pub fn new() -> Temp {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir =
            PathBuf::from(format!("/var/tmp/brain-kit-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("home")).unwrap();
        Temp(dir)
    }

    pub fn home(&self) -> PathBuf {
        self.0.join("home")
    }

    /// `XDG_STATE_HOME`; the brain's own folder is `state/assieme`.
    pub fn state(&self) -> PathBuf {
        self.0.join("state")
    }

    /// Points this process's HOME and XDG_STATE_HOME here. Integration tests only: nextest runs each in a process of its
    /// own. Unit tests share a process, so they hold [`ENV`] while they set the environment.
    pub fn set_env(&self) {
        unsafe {
            std::env::set_var("HOME", self.home());
            std::env::set_var("XDG_STATE_HOME", self.state());
        }
    }

    /// A git repository with one commit (`README`), on branch `main`.
    pub fn git_repo(&self, name: &str) -> PathBuf {
        let repo = self.0.join(name);
        std::fs::create_dir_all(&repo).unwrap();
        std::fs::write(repo.join("README"), "hello\n").unwrap();
        for args in [
            &["init", "-q", "-b", "main"][..],
            &["-c", "user.name=t", "-c", "user.email=t@t", "add", "README"],
            &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "-m", "first"],
        ] {
            let ok =
                std::process::Command::new("git").arg("-C").arg(&repo).args(args).env("HOME", self.home()).status();
            assert!(ok.unwrap().success(), "git {args:?}");
        }
        repo
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A recorded file in `tests/data`, as JSON.
pub fn recorded(name: &str) -> Value {
    let path = format!("{}/tests/data/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// A scratch folder `dir` whose `state` is XDG_STATE_HOME (`state/assieme` made), holding [`ENV`] until dropped.
pub struct Scratch {
    pub dir: PathBuf,
    _env: std::sync::MutexGuard<'static, ()>,
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub fn scratch(name: &str) -> Scratch {
    let env = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = PathBuf::from(format!("/var/tmp/brain-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("state/assieme")).unwrap();
    // SAFETY: the test holds ENV until the Scratch is dropped
    unsafe { std::env::set_var("XDG_STATE_HOME", dir.join("state")) };
    Scratch { dir, _env: env }
}

/// A core that answers every call: `terminal.list` with `rows`, `terminal.read` with no text, the rest with `{}`;
/// keeps each method and its terminal.
pub fn listing_core(sock: &Path, rows: Value) -> Arc<Mutex<Vec<(String, String)>>> {
    let listener = UnixListener::bind(sock).unwrap();
    let seen = Arc::new(Mutex::new(vec![]));
    let kept = seen.clone();
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(conn) = conn else { return };
            let mut conn = BufReader::new(conn);
            let mut line = String::new();
            if conn.read_line(&mut line).unwrap_or(0) == 0 {
                continue;
            }
            let req: Value = serde_json::from_str(&line).unwrap();
            let method = req["method"].as_str().unwrap_or("").to_string();
            kept.lock().unwrap().push((method.clone(), req["params"]["terminal"].as_str().unwrap_or("").to_string()));
            let result = match method.as_str() {
                "terminal.list" => json!({"terminals": rows}),
                "terminal.read" => json!({"text": ""}),
                _ => json!({}),
            };
            let reply = json!({"jsonrpc": "2.0", "id": req["id"], "result": result});
            let _ = conn.get_mut().write_all(format!("{reply}\n").as_bytes());
        }
    });
    seen
}

/// A fake core on `sock`: each request line is logged, and answered with `answers[method]`, else "no method".
pub struct FakeCore {
    pub log: Arc<Mutex<Vec<Value>>>,
    answers: Arc<Mutex<HashMap<&'static str, Value>>>,
    each: Arc<Mutex<HashMap<&'static str, (usize, Each)>>>,
    refused: Refusals,
}

/// The kind and text of the error a method is answered with, and the one terminal it is for (None: any).
type Refusals = Arc<Mutex<HashMap<&'static str, (&'static str, &'static str, Option<&'static str>)>>>;

/// Answers the nth request (from 1) for a method, given its params.
type Each = Box<dyn Fn(usize, &Value) -> Value + Send>;

impl FakeCore {
    pub fn start(sock: &Path, answers: HashMap<&'static str, Value>) -> FakeCore {
        FakeCore::start_failing(sock, answers, "")
    }

    /// Like `start`, but a request whose params contain `bad` (when not empty) gets an error.
    pub fn start_failing(sock: &Path, answers: HashMap<&'static str, Value>, bad: &'static str) -> FakeCore {
        FakeCore::start_refusing(sock, answers, bad, "no method")
    }

    /// Like `start_failing`, with `message` as the error's text (as the core's own "t3 is blocked (permission)").
    pub fn start_refusing(
        sock: &Path,
        answers: HashMap<&'static str, Value>,
        bad: &'static str,
        message: &'static str,
    ) -> FakeCore {
        let listener = UnixListener::bind(sock).unwrap();
        let log = Arc::new(Mutex::new(vec![]));
        let answers = Arc::new(Mutex::new(answers));
        let each: Arc<Mutex<HashMap<&'static str, (usize, Each)>>> = Arc::default();
        let refused = Refusals::default();
        let (kept, shared, by_turn, refusing) = (log.clone(), answers.clone(), each.clone(), refused.clone());
        // the reply to one request, logged
        let reply = Arc::new(move |req: &Value| -> Value {
            kept.lock().unwrap().push(json!({"method": req["method"], "params": req["params"]}));
            let refused = !bad.is_empty() && req["params"].to_string().contains(bad);
            let method = req["method"].as_str().unwrap_or_default();
            let here = |t: &str| req["params"]["terminal"] == t;
            let kind = refusing.lock().unwrap().get(method).copied().filter(|r| r.2.is_none_or(here));
            let turn = by_turn.lock().unwrap().get_mut(method).map(|(n, f)| {
                *n += 1;
                f(*n, &req["params"])
            });
            let answer = turn.or_else(|| shared.lock().unwrap().get(method).cloned());
            match answer {
                _ if kind.is_some() => {
                    let (kind, message, _) = kind.unwrap();
                    json!({"jsonrpc": "2.0", "id": req["id"],
                           "error": {"code": -32000, "message": message, "data": {"kind": kind}}})
                }
                Some(result) if !refused => json!({"jsonrpc": "2.0", "id": req["id"], "result": result}),
                Some(_) => json!({"jsonrpc": "2.0", "id": req["id"], "error": {"code": -32000, "message": message}}),
                None => json!({"jsonrpc": "2.0", "id": req["id"], "error": {"code": -32601, "message": "no method"}}),
            }
        });
        let ended = log.clone();
        std::thread::spawn(move || {
            // each connection on its own thread: a viewer stays attached while other calls come and go
            for conn in listener.incoming().flatten() {
                let (reply, ended) = (reply.clone(), ended.clone());
                std::thread::spawn(move || {
                    let mut conn = BufReader::new(conn);
                    let mut line = String::new();
                    while conn.read_line(&mut line).unwrap_or(0) > 0 {
                        let req: Value = serde_json::from_str(&line).unwrap();
                        if req["method"] == "hello" && req["params"]["framed"] == true {
                            let hello = json!({"jsonrpc": "2.0", "id": req["id"], "result": {"framed": true}});
                            let _ = conn.get_mut().write_all(format!("{hello}\n").as_bytes());
                            framed(&mut conn, &*reply);
                            ended.lock().unwrap().push(json!({"method": "closed", "params": null}));
                            return;
                        }
                        let _ = conn.get_mut().write_all(format!("{}\n", reply(&req)).as_bytes());
                        line.clear();
                    }
                });
            }
        });
        FakeCore { log, answers, each, refused }
    }

    /// Answer `method` with an error of this kind, until it is answered with [`FakeCore::answer`] again.
    pub fn refuse(&self, method: &'static str, kind: &'static str, message: &'static str) {
        self.refused.lock().unwrap().insert(method, (kind, message, None));
    }

    /// Like `refuse`, for the requests about one terminal only.
    pub fn refuse_for(&self, terminal: &'static str, method: &'static str, kind: &'static str, message: &'static str) {
        self.refused.lock().unwrap().insert(method, (kind, message, Some(terminal)));
    }

    /// From now on, answer each request for `method` with `f` (its turn from 1, its params): each `terminal.run` gets
    /// its own address, say.
    pub fn answer_each(&self, method: &'static str, f: impl Fn(usize, &Value) -> Value + Send + 'static) {
        self.each.lock().unwrap().insert(method, (0, Box::new(f)));
    }

    /// From now on, answer `method` with `result` (a screen that changes, say).
    pub fn answer(&self, method: &'static str, result: Value) {
        self.refused.lock().unwrap().remove(method);
        self.answers.lock().unwrap().insert(method, result);
    }

    /// From now on, answer `method` with an error.
    pub fn forget(&self, method: &str) {
        self.answers.lock().unwrap().remove(method);
    }

    /// The params of every request for `method` (`terminal.send`, `terminal.kill`, `terminal.run`, ...).
    pub fn calls(&self, method: &str) -> Vec<Value> {
        self.log.lock().unwrap().iter().filter(|r| r["method"] == method).map(|r| r["params"].clone()).collect()
    }
}

/// The core's framed mode, as a viewer uses it: requests on channel 0 are answered there; other frames are dropped.
fn framed(conn: &mut BufReader<std::os::unix::net::UnixStream>, reply: &dyn Fn(&Value) -> Value) {
    use assieme_core::wire;
    use std::io::Read;
    loop {
        let mut header = [0u8; wire::HEADER];
        if conn.read_exact(&mut header).is_err() {
            return;
        }
        let Ok((channel, kind, len)) = wire::decode_header(&header) else { return };
        let mut payload = vec![0; len];
        if conn.read_exact(&mut payload).is_err() {
            return;
        }
        if (channel, kind) == (0, wire::DATA) {
            let req: Value = serde_json::from_slice(&payload).unwrap();
            let answer = reply(&req).to_string();
            if conn.get_mut().write_all(&wire::encode(0, wire::DATA, answer.as_bytes())).is_err() {
                return;
            }
        }
    }
}
