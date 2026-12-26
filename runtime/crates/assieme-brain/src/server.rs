//! The brain's socket (newline JSON-RPC) and its 15-second loop.
use crate::runtime::Runtime;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, LazyLock, OnceLock};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixListener;

/// A handler's failure: the app shows `message`, and `detail` under Details.
#[derive(Debug, Clone, PartialEq)]
pub struct BrainError {
    pub message: String,
    pub detail: Option<String>,
}

impl BrainError {
    pub fn new(message: impl Into<String>) -> BrainError {
        BrainError { message: message.into(), detail: None }
    }

    /// The reply's message: `bridge.ts` `splitDetail` reads the detail back out.
    fn text(&self) -> String {
        match self.detail.as_deref().filter(|d| !d.is_empty()) {
            Some(d) => format!("{}\n\nDetails:\n{d}", self.message),
            None => self.message.clone(),
        }
    }
}

impl std::fmt::Display for BrainError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

/// Who asked: an assistant through the MCP server (step 18a), or the person.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum By {
    You,
    Assistant,
}

pub struct Call {
    pub by: By,
}

pub type Handler = Box<dyn Fn(Value, &Call) -> Result<Value, BrainError> + Send + Sync>;

/// Methods a module serves, for `Methods::insert`.
pub type Handlers = Vec<(&'static str, Handler)>;

/// A method of a module's shared object: the object and the call's parameters.
pub type Method<T> = fn(&T, &Value) -> Result<Value, BrainError>;

/// A handler that calls `f` on the shared `this`.
pub fn on<T: Send + Sync + 'static>(this: &Arc<T>, f: Method<T>) -> Handler {
    let this = this.clone();
    Box::new(move |p, _| f(&this, &p))
}

/// A handler for each `(name, method)` of the shared `this`.
pub fn on_all<T: Send + Sync + 'static>(
    this: &Arc<T>,
    table: impl IntoIterator<Item = (&'static str, Method<T>)>,
) -> Handlers {
    table.into_iter().map(|(name, f)| (name, on(this, f))).collect()
}

/// A handler that reads its parameters into `P`; parameters that don't fit are the error.
pub fn typed<P: DeserializeOwned>(f: impl Fn(P) -> Result<Value, BrainError> + Send + Sync + 'static) -> Handler {
    Box::new(move |p, _| f(serde_json::from_value(p).map_err(|e| BrainError::new(e.to_string()))?))
}

/// A text parameter the method needs: "Missing {k}." when it is absent or not text.
pub fn arg<'a>(p: &'a Value, k: &str) -> Result<&'a str, BrainError> {
    p[k].as_str().ok_or_else(|| BrainError::new(format!("Missing {k}.")))
}

/// The method table.
#[derive(Default)]
pub struct Methods(BTreeMap<&'static str, Handler>);

impl Methods {
    pub fn insert(&mut self, name: &'static str, h: Handler) {
        self.0.insert(name, h);
    }

    /// Sorted.
    pub fn names(&self) -> Vec<&'static str> {
        self.0.keys().copied().collect()
    }

    /// The reply to one request line from the socket: a method that isn't `open` needs the brain's key.
    pub fn reply(&self, line: &[u8]) -> Value {
        self.answer(line, false, &|| false)
    }

    /// [`reply`](Methods::reply) for a caller on the socket; `agent` says whether it runs in a team agent's terminal.
    pub fn reply_to(&self, line: &[u8], agent: &dyn Fn() -> bool) -> Value {
        self.answer(line, false, agent)
    }

    /// The reply to a request the brain makes itself, behind a method that already needed the key.
    pub fn reply_trusted(&self, line: &[u8]) -> Value {
        self.answer(line, true, &|| false)
    }

    fn answer(&self, line: &[u8], trusted: bool, agent: &dyn Fn() -> bool) -> Value {
        let request = match crate::util::parse_json_bytes(line) {
            Ok(Value::Object(o)) => o,
            _ => return json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "not JSON"}}),
        };
        let id = request.get("id").cloned().unwrap_or(Value::Null);
        let method = request.get("method").cloned().unwrap_or(Value::Null);
        let Some(handler) = method.as_str().and_then(|m| self.0.get(m)) else {
            let message = format!("no method {method}");
            return json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": message}});
        };
        let keyed = key().is_some_and(|k| request.get("key").and_then(Value::as_str) == Some(k));
        if !trusted && !method.as_str().is_some_and(open) {
            // an agent's shell can read the key too, so where the call comes from counts as well
            let refused = if !keyed { Some(NEEDS_KEY) } else { agent().then_some(NOT_FOR_AGENTS) };
            if let Some(message) = refused {
                return json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32003, "message": message}});
            }
        }
        let by = if request.get("by").and_then(Value::as_str) == Some("assistant") { By::Assistant } else { By::You };
        // Missing or empty params are `{}`.
        let params = match request.get("params") {
            Some(p) if crate::util::is_set(p) => p.clone(),
            _ => json!({}),
        };
        let result = catch_unwind(AssertUnwindSafe(|| handler(params, &Call { by })))
            .unwrap_or_else(|panic| Err(BrainError::new(panic_text(&*panic))));
        match result {
            Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
            Err(e) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32000, "message": e.text()}}),
        }
    }
}

const NEEDS_KEY: &str = "This needs the Assieme app, or asm call in your own terminal.";
const NOT_FOR_AGENTS: &str = "An agent can't control Assieme. Ask the person to do this in the app.";
static KEY: OnceLock<String> = OnceLock::new();

/// The key callers must send to change state; set once, when the brain starts.
pub fn set_key(key: String) {
    let _ = KEY.set(key);
}

pub fn key() -> Option<&'static str> {
    KEY.get().map(String::as_str)
}

/// The key a caller on this machine sends: `brain.key` as the running brain wrote it, read on every call.
pub fn stored_key() -> Option<String> {
    let key = std::fs::read_to_string(crate::quiet::state_dir().join("brain.key")).ok()?;
    Some(key.trim().to_string()).filter(|k| !k.is_empty())
}

/// Methods any caller may use without the key: an agent's own tools and its hooks.
pub fn open(method: &str) -> bool {
    crate::bridge::METHODS.contains(&method)
        || ["signals.add", "gate.ask", "gate.delivered", "queue.ask"].contains(&method)
}

/// Whether process `pid` runs in the terminal of a team's agent: it has that terminal, or its nearest parent with one
/// does. The app has none. A core that can't say counts as yes.
// shortcut: a process that left its terminal and its parents isn't recognised, upgrade by giving agents their own user
fn in_agent_terminal(pid: i32, rt: &Runtime) -> bool {
    let Some(tty) = crate::hook::find_tty(pid) else { return false };
    let Ok(rows) = rt.list(&BTreeMap::new(), false) else { return true };
    rows.iter()
        .filter(|r| r["labels"][crate::team::TEAM].is_string())
        .filter_map(|r| r["pid"].as_i64())
        .any(|p| crate::hook::find_tty(p as i32).as_ref() == Some(&tty))
}

fn panic_text(panic: &(dyn std::any::Any + Send)) -> String {
    let what = panic.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| panic.downcast_ref::<String>().cloned());
    what.unwrap_or_else(|| "the brain failed".into())
}

/// A method with no handler yet.
pub fn not_ported(name: &'static str) -> Handler {
    Box::new(move |_, _| Err(BrainError::new(format!("Not ported yet: {name}."))))
}

/// One task per connection; each request runs on a worker thread, replies in order.
pub async fn serve(listener: UnixListener, methods: Arc<Methods>, rt: Runtime) {
    loop {
        let Ok((stream, _)) = listener.accept().await else { continue };
        let methods = methods.clone();
        // asked once per connection, at its first call that needs the key
        let (caller, rt) = (stream.peer_cred().ok().and_then(|c| c.pid()), rt.clone());
        let agent = Arc::new(LazyLock::new(move || caller.is_none_or(|pid| in_agent_terminal(pid, &rt))));
        tokio::spawn(async move {
            let (read, mut write) = stream.into_split();
            let mut read = BufReader::new(read);
            let mut line = Vec::new();
            loop {
                line.clear();
                match read.read_until(b'\n', &mut line).await {
                    Ok(0) | Err(_) => return,
                    Ok(_) => {}
                }
                let (methods, agent) = (methods.clone(), agent.clone());
                let request = std::mem::take(&mut line);
                let answer = move || methods.reply_to(&request, &|| **agent);
                let Ok(reply) = tokio::task::spawn_blocking(answer).await else { return };
                let mut out = reply.to_string().into_bytes();
                out.push(b'\n');
                if write.write_all(&out).await.is_err() {
                    return; // the client hung up before its reply
                }
            }
        });
    }
}

type Step = (&'static str, Box<dyn Fn() + Send + Sync>);

/// The brain's loop: every step in order, then a pause.
#[derive(Default)]
pub struct Loop(Vec<Step>);

impl Loop {
    pub fn step(&mut self, name: &'static str, f: Box<dyn Fn() + Send + Sync>) {
        self.0.push((name, f));
    }

    /// One failing step must not stop notifications, delivery or the others.
    pub fn start(self, every: Duration) {
        std::thread::spawn(move || {
            loop {
                for (name, step) in &self.0 {
                    if let Err(panic) = catch_unwind(AssertUnwindSafe(step)) {
                        eprintln!("brain: step {name} failed: {}", panic_text(&*panic));
                    }
                }
                std::thread::sleep(every);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_KEY: &str = "test-key";

    fn methods() -> Methods {
        set_key(TEST_KEY.into());
        let mut m = Methods::default();
        m.insert("team.stop", Box::new(|_, _| Ok(json!("stopped"))));
        m.insert("mcp.message", Box::new(|_, _| Ok(json!("sent"))));
        m
    }

    #[test]
    fn change_without_key_is_refused() {
        let r = methods().reply(br#"{"jsonrpc":"2.0","id":1,"method":"team.stop","params":{}}"#);
        assert_eq!(r["error"]["code"], -32003, "{r}");
        assert_eq!(r["error"]["message"], "This needs the Assieme app, or asm call in your own terminal.");
        let r = methods().reply(br#"{"jsonrpc":"2.0","id":1,"method":"team.stop","params":{},"key":"wrong"}"#);
        assert_eq!(r["error"]["code"], -32003, "{r}");
    }

    #[test]
    fn change_with_key_runs() {
        let line = json!({"jsonrpc": "2.0", "id": 1, "method": "team.stop", "params": {}, "key": TEST_KEY});
        assert_eq!(methods().reply(line.to_string().as_bytes())["result"], "stopped");
    }

    /// F118: an agent's shell can read the key, so where a keyed call comes from counts too.
    #[test]
    fn a_keyed_call_from_an_agents_terminal_is_refused() {
        let call = |method: &str| json!({"id": 1, "method": method, "key": TEST_KEY}).to_string();
        let r = methods().reply_to(call("team.stop").as_bytes(), &|| true);
        assert_eq!(r["error"]["message"], NOT_FOR_AGENTS, "{r}");
        assert_eq!(methods().reply_to(call("team.stop").as_bytes(), &|| false)["result"], "stopped");
        assert_eq!(methods().reply_to(call("mcp.message").as_bytes(), &|| true)["result"], "sent", "its own tools");
    }

    /// The program an agent runs shares its terminal; the person's own shell in Assieme, or outside it, isn't an agent.
    #[cfg(target_os = "macos")]
    #[test]
    fn an_agents_terminal_is_told_from_the_persons() {
        use crate::testkit::{FakeCore, Temp};
        let tmp = Temp::new();
        // `script` gives what it runs a terminal of its own; the shell prints its id and its program's
        let mut script = std::process::Command::new("script")
            .args(["-q", "/dev/null", "sh", "-c", "sleep 30 & echo $$ $!; wait"])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        std::io::BufRead::read_line(&mut std::io::BufReader::new(script.stdout.as_mut().unwrap()), &mut line).unwrap();
        let line = line.trim_start_matches(|c: char| !c.is_ascii_digit()); // `script` echoes ^D first
        let ids: Vec<i32> = line.split_whitespace().map(|w| w.parse().unwrap()).collect();
        let asked = |labels: Value, pid: i32| {
            let sock = tmp.0.join(format!("{pid}-{}.sock", labels.as_object().unwrap().len()));
            let rows = json!({"terminals": [{"address": "t1", "pid": ids[0], "labels": labels}]});
            let _core = FakeCore::start(&sock, [("terminal.list", rows)].into());
            in_agent_terminal(pid, &Runtime::new("t", Some(sock)))
        };
        let team = json!({crate::team::TEAM: "shop"});
        let got = [asked(team.clone(), ids[1]), asked(json!({}), ids[1]), asked(team, 1)];
        // SAFETY: both are this test's own children, still running
        ids.iter().for_each(|p| unsafe { _ = libc::kill(*p, libc::SIGKILL) });
        let _ = script.kill().and_then(|()| script.wait());
        assert_eq!(got, [true, false, false]);
    }

    #[test]
    fn trusted_reply_skips_the_key() {
        let r = methods().reply_trusted(br#"{"jsonrpc":"2.0","id":1,"method":"team.stop","params":{}}"#);
        assert_eq!(r["result"], "stopped");
    }

    #[test]
    fn open_method_without_key_runs() {
        let r = methods().reply(br#"{"jsonrpc":"2.0","id":1,"method":"mcp.message","params":{}}"#);
        assert_eq!(r["result"], "sent", "{r}");
        assert!(open("signals.add") && open("gate.ask") && open("gate.delivered") && open("mcp.task_set"));
        assert!(open("queue.ask") && !open("queue.start_now"), "only the person lets a waiting job start");
        assert!(!open("team.stop") && !open("review.merge") && !open("assistant.do"));
    }

    #[test]
    fn unknown_method_still_says_no_method() {
        let r = methods().reply(br#"{"jsonrpc":"2.0","id":1,"method":"service.ping"}"#);
        assert_eq!(r["error"]["code"], -32601, "{r}");
    }
}
