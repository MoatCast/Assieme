//! Calls to an OpenAI-compatible model server, and the rules for which addresses it may reach.
//! Plain HTTP goes only to a private address and only with a key; every request connects to the address checked
//! just before it, follows no redirects, sends no tools, and is never retried.

use serde_json::{Value, json};
use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};
use ureq::http::Uri;
use ureq::unversioned::resolver::{ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};

pub const CALL_TIMEOUT_S: u64 = 180;
pub const REASONING_BUDGET: u32 = 4096;
/// The answer is one small JSON object.
const ANSWER_TOKENS: u32 = 256;
/// Bounds `resolve_checked` when no call deadline is given.
const LOOKUP_TIMEOUT: Duration = Duration::from_secs(5);
const BODY_LIMIT: u64 = 1 << 20;

#[derive(Clone, PartialEq)]
pub struct Endpoint {
    pub base: String,
    pub pin: Option<IpAddr>,
    pub key: Option<String>,
}

/// Written by hand so the key never reaches a log.
impl std::fmt::Debug for Endpoint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Endpoint")
            .field("base", &self.base)
            .field("pin", &self.pin)
            .field("key", &self.key.as_ref().map(|_| "…"))
            .finish()
    }
}

#[derive(Debug, PartialEq)]
pub enum NetError {
    NotAllowed(&'static str),
    PinMismatch,
    Timeout,
    Http(u16),
    Bad(String),
}

/// The scheme, host (without IPv6 brackets) and port of a base address.
fn parts(base: &str) -> Result<(String, String, u16), NetError> {
    let uri: Uri = base.parse().map_err(|_| NetError::NotAllowed("the address is not a valid URL"))?;
    let scheme = uri.scheme_str().unwrap_or_default().to_ascii_lowercase();
    let host = uri.host().ok_or(NetError::NotAllowed("the address has no host"))?;
    let host = host.trim_start_matches('[').trim_end_matches(']').to_ascii_lowercase();
    let port = uri.port_u16().unwrap_or(if scheme == "https" { 443 } else { 80 });
    Ok((scheme, host, port))
}

fn private(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            a == 10
                || (a == 172 && (16..32).contains(&b))
                || (a == 192 && b == 168)
                || (a == 100 && (64..128).contains(&b))
        }
        // fc00::/7, unique local addresses.
        IpAddr::V6(v6) => v6.segments()[0] & 0xfe00 == 0xfc00,
    }
}

/// Plain HTTP that leaves this Mac outside Tailscale (100.64/10, fd7a:115c:a1e0::/48), so anyone on the same network
/// can read the key and the review bundle.
pub fn readable_on_network(base: &str) -> bool {
    let Ok((scheme, host, _)) = parts(base) else { return true };
    let ip = host.parse::<IpAddr>().ok().map(|ip| ip.to_canonical());
    let tailscale = |ip: IpAddr| match ip {
        IpAddr::V4(v4) => v4.octets()[0] == 100 && (64..128).contains(&v4.octets()[1]),
        IpAddr::V6(v6) => v6.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0],
    };
    scheme == "http" && host != "localhost" && !ip.is_some_and(|ip| ip.is_loopback() || tailscale(ip))
}

fn private_or_loopback(ip: IpAddr) -> bool {
    ip.to_canonical().is_loopback() || private(ip)
}

/// Plain HTTP only with a key and a private address (10/8, 172.16/12, 192.168/16, 100.64/10, a `.local` name);
/// loopback always; HTTPS is refused until the reviewer has a TLS stack.
pub fn allowed(base: &str, has_key: bool) -> Result<(), NetError> {
    let (scheme, host, _) = parts(base)?;
    let ip = host.parse::<IpAddr>().ok();
    match scheme.as_str() {
        "https" => Err(NetError::NotAllowed(
            "HTTPS model servers are not supported yet; use the computer's private address with a key.",
        )),
        "http" if host == "localhost" || ip.is_some_and(|ip| ip.to_canonical().is_loopback()) => Ok(()),
        "http" if !has_key => Err(NetError::NotAllowed("plain HTTP needs a key")),
        "http" if ip.map_or(host.ends_with(".local"), private) => Ok(()),
        "http" => Err(NetError::NotAllowed("plain HTTP needs a private address")),
        _ => Err(NetError::NotAllowed("the address must start with http or https")),
    }
}

/// The address to connect to among a host's addresses. Link-local IPv6 is dropped (a socket address loses its
/// scope); with `need_private` every other address must be private or loopback; a pin must be among them and is the
/// one used; otherwise IPv4 comes first.
fn pick(ips: Vec<IpAddr>, need_private: bool, pin: Option<IpAddr>) -> Result<IpAddr, NetError> {
    let ips: Vec<IpAddr> = ips
        .into_iter()
        .map(|ip| ip.to_canonical())
        .filter(|ip| !matches!(ip, IpAddr::V6(v6) if v6.is_unicast_link_local()))
        .collect();
    let first = *ips.iter().find(|ip| ip.is_ipv4()).or(ips.first()).ok_or(NetError::Bad(UNRESOLVED.into()))?;
    if need_private && !ips.iter().all(|ip| private_or_loopback(*ip)) {
        return Err(NetError::NotAllowed("the server's name resolves to an address that is not private"));
    }
    match pin {
        Some(pin) if ips.contains(&pin.to_canonical()) => Ok(pin.to_canonical()),
        Some(_) => Err(NetError::PinMismatch),
        None => Ok(first),
    }
}

const UNRESOLVED: &str = "the server's name could not be resolved";

/// A name lookup on its own thread, so a slow resolver cannot outlast the call's deadline.
fn lookup(host: &str, port: u16, timeout: Duration) -> Result<Vec<IpAddr>, NetError> {
    let (tx, rx) = std::sync::mpsc::channel();
    let host = host.to_string();
    // shortcut: a timed-out lookup's thread runs on until the system resolver gives up; lookups are one at a time,
    // so at most a few linger. Use a resolver with its own timeout if lookups ever run often.
    std::thread::spawn(move || {
        let _ = tx.send((host.as_str(), port).to_socket_addrs().map(|a| a.map(|a| a.ip()).collect::<Vec<_>>()));
    });
    match rx.recv_timeout(timeout) {
        Ok(Ok(ips)) => Ok(ips),
        Err(RecvTimeoutError::Timeout) => Err(NetError::Timeout),
        _ => Err(NetError::Bad(UNRESOLVED.into())),
    }
}

/// Resolve the host; a pin must be among its addresses and is the one used; every address must be private (or
/// loopback). Returns the IP to use.
pub fn resolve_checked(e: &Endpoint) -> Result<IpAddr, NetError> {
    resolve_within(e, LOOKUP_TIMEOUT)
}

fn resolve_within(e: &Endpoint, timeout: Duration) -> Result<IpAddr, NetError> {
    allowed(&e.base, e.key.is_some())?;
    let (scheme, host, port) = parts(&e.base)?;
    let ips = match host.parse::<IpAddr>() {
        Ok(ip) => vec![ip],
        Err(_) => lookup(&host, port, timeout)?,
    };
    pick(ips, scheme == "http" || e.pin.is_some(), e.pin)
}

/// Hands ureq the one address that was checked, whatever the URL's host says.
#[derive(Debug)]
struct Fixed(IpAddr);

impl Resolver for Fixed {
    fn resolve(&self, uri: &Uri, _: &ureq::config::Config, _: NextTimeout) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let port = uri.port_u16().unwrap_or(if uri.scheme_str() == Some("https") { 443 } else { 80 });
        let mut out = self.empty();
        out.push(SocketAddr::new(self.0, port));
        Ok(out)
    }
}

fn time_left(deadline: Instant) -> Result<Duration, NetError> {
    Some(deadline.saturating_duration_since(Instant::now())).filter(|d| !d.is_zero()).ok_or(NetError::Timeout)
}

/// One request: resolved and checked again, then sent to that address.
fn call(e: &Endpoint, path: &str, body: Option<&Value>, deadline: Instant) -> Result<Value, NetError> {
    send(resolve_within(e, time_left(deadline)?)?, e, path, body, deadline)
}

/// Sends to `ip`, already checked, whatever the URL's host resolves to; no redirects, no proxy, done by `deadline`.
fn send(ip: IpAddr, e: &Endpoint, path: &str, body: Option<&Value>, deadline: Instant) -> Result<Value, NetError> {
    let config = ureq::Agent::config_builder()
        .max_redirects(0)
        .http_status_as_error(false)
        .proxy(None)
        .timeout_global(Some(time_left(deadline)?))
        .build();
    let agent = ureq::Agent::with_parts(config, DefaultConnector::default(), Fixed(ip));
    // A base copied as ".../v1" still works.
    let url = format!("{}{path}", e.base.trim_end_matches('/').trim_end_matches("/v1"));
    let auth = e.key.as_ref().map(|k| format!("Bearer {k}"));
    let sent = match body {
        Some(b) => {
            let mut r = agent.post(&url).header("Content-Type", "application/json");
            if let Some(a) = &auth {
                r = r.header("Authorization", a);
            }
            r.send(b.to_string())
        }
        None => {
            let mut r = agent.get(&url);
            if let Some(a) = &auth {
                r = r.header("Authorization", a);
            }
            r.call()
        }
    };
    let mut res = sent.map_err(net_error)?;
    let status = res.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(NetError::Http(status));
    }
    let text = res.body_mut().with_config().limit(BODY_LIMIT).read_to_string().map_err(net_error)?;
    serde_json::from_str(&text).map_err(|_| NetError::Bad("the server's reply is not JSON".into()))
}

fn net_error(e: ureq::Error) -> NetError {
    match e {
        ureq::Error::Timeout(_) => NetError::Timeout,
        ureq::Error::Io(io) if matches!(io.kind(), std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock) => {
            NetError::Timeout
        }
        e => NetError::Bad(e.to_string()),
    }
}

fn listing(e: &Endpoint, timeout_ms: u64) -> Result<Vec<Value>, NetError> {
    let mut list = call(e, "/v1/models", None, Instant::now() + Duration::from_millis(timeout_ms))?;
    match list["data"].take() {
        Value::Array(data) => Ok(data),
        _ => Err(NetError::Bad("the model list has no data".into())),
    }
}

pub fn models(e: &Endpoint, timeout_ms: u64) -> Result<Vec<String>, NetError> {
    Ok(listing(e, timeout_ms)?.iter().filter_map(|m| m["id"].as_str().map(str::to_string)).collect())
}

/// What `/v1/models` says about `model`, as JSON text; "" when it is not listed.
pub fn model_meta(e: &Endpoint, model: &str, timeout_ms: u64) -> Result<String, NetError> {
    Ok(listing(e, timeout_ms)?.iter().find(|m| m["id"] == model).map(Value::to_string).unwrap_or_default())
}

/// A draft (no schema, `max_tokens` REASONING_BUDGET, discarded), then the answer with the draft as an assistant
/// turn and `response_format: {type: json_schema, ...}`; temperature 0; no tools field.
pub fn ask(e: &Endpoint, model: &str, system: &str, user: &str, schema: &Value) -> Result<Value, NetError> {
    ask_within(e, model, system, user, schema, Duration::from_secs(CALL_TIMEOUT_S))
}

fn content(reply: &Value) -> Result<&str, NetError> {
    reply["choices"][0]["message"]["content"].as_str().ok_or(NetError::Bad("the reply has no message".into()))
}

fn ask_within(
    e: &Endpoint,
    model: &str,
    system: &str,
    user: &str,
    schema: &Value,
    timeout: Duration,
) -> Result<Value, NetError> {
    // One deadline for both calls.
    let deadline = Instant::now() + timeout;
    let mut messages = vec![json!({"role": "system", "content": system}), json!({"role": "user", "content": user})];
    let draft = call(
        e,
        "/v1/chat/completions",
        Some(&json!({"model": model, "messages": messages, "temperature": 0, "max_tokens": REASONING_BUDGET})),
        deadline,
    )?;
    // A thinking model may leave `content` null or empty (reasoning elsewhere, or the budget ran out): an empty draft.
    let draft = draft["choices"][0]["message"]["content"].as_str().unwrap_or_default();
    messages.push(json!({"role": "assistant", "content": draft}));
    // A trailing assistant turn reads as a prefix to continue on some servers; ask for the answer in its own turn.
    messages.push(json!({"role": "user", "content": "Now give only your final answer, as JSON matching the schema."}));
    let answer = call(
        e,
        "/v1/chat/completions",
        Some(&json!({
            "model": model,
            "messages": messages,
            "temperature": 0,
            "max_tokens": ANSWER_TOKENS,
            "response_format": {"type": "json_schema", "json_schema": {"name": "answer", "strict": true, "schema": schema}},
        })),
        deadline,
    )?;
    serde_json::from_str(content(&answer)?).map_err(|_| NetError::Bad("the answer is not JSON".into()))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::{TcpListener, TcpStream};

    #[test]
    fn only_tailscale_and_this_mac_are_not_readable_on_the_network() {
        for base in ["http://192.168.1.20:1234", "http://10.44.0.154:1234", "http://studio.local:1234"] {
            assert!(readable_on_network(base), "{base}");
        }
        for base in [
            "http://100.101.2.3:1234",
            "http://[fd7a:115c:a1e0::1]:1234",
            "http://127.0.0.1:1234",
            "http://localhost:1234",
        ] {
            assert!(!readable_on_network(base), "{base}");
        }
    }
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    fn local(port: u16) -> Endpoint {
        Endpoint { base: format!("http://127.0.0.1:{port}"), pin: None, key: None }
    }

    /// Reads one HTTP request and returns its body.
    fn read_request(s: &TcpStream) -> String {
        let mut r = BufReader::new(s);
        let mut len = 0;
        loop {
            let mut line = String::new();
            r.read_line(&mut line).unwrap();
            if line == "\r\n" || line.is_empty() {
                break;
            }
            if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                len = v.trim().parse().unwrap();
            }
        }
        let mut body = vec![0; len];
        r.read_exact(&mut body).unwrap();
        String::from_utf8(body).unwrap()
    }

    /// A server answering each connection with the next canned reply; returns its port and the request bodies.
    pub(crate) fn serve(replies: Vec<String>) -> (u16, Arc<Mutex<Vec<String>>>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let bodies = Arc::new(Mutex::new(vec![]));
        let seen = bodies.clone();
        std::thread::spawn(move || {
            for reply in replies {
                let (mut s, _) = l.accept().unwrap();
                seen.lock().unwrap().push(read_request(&s));
                s.write_all(reply.as_bytes()).unwrap();
            }
        });
        (port, bodies)
    }

    pub(crate) fn ok(body: &Value) -> String {
        let b = body.to_string();
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{b}",
            b.len()
        )
    }

    fn chat(content: &str) -> String {
        ok(&json!({"choices": [{"message": {"role": "assistant", "content": content}}]}))
    }

    #[test]
    fn plain_http_needs_a_key_and_a_private_address() {
        assert!(matches!(allowed("http://192.168.1.5:1234", false), Err(NetError::NotAllowed(_))));
        assert_eq!(allowed("http://192.168.1.5:1234", true), Ok(()));
        assert_eq!(allowed("http://10.44.0.154:1234", true), Ok(()));
        assert_eq!(allowed("http://172.20.0.1", true), Ok(()));
        assert_eq!(allowed("http://100.100.1.1", true), Ok(()));
        assert_eq!(allowed("http://studio.local:1234", true), Ok(()));
        assert!(matches!(allowed("http://8.8.8.8", true), Err(NetError::NotAllowed(_))));
        assert!(matches!(allowed("http://172.32.0.1", true), Err(NetError::NotAllowed(_))));
        assert!(matches!(allowed("http://example.com", true), Err(NetError::NotAllowed(_))));
        assert!(matches!(allowed("ftp://192.168.1.5", true), Err(NetError::NotAllowed(_))));
        assert!(matches!(allowed("https://example.com", false), Err(NetError::NotAllowed(_))));
        assert_eq!(allowed("http://127.0.0.1:1234", false), Ok(()));
        assert_eq!(allowed("http://[::1]:1234", false), Ok(()));
        assert_eq!(allowed("http://localhost:1234", false), Ok(()));
    }

    #[test]
    fn a_numeric_address_must_match_its_pin() {
        let ip = |s: &str| s.parse::<IpAddr>().unwrap();
        let mut e =
            Endpoint { base: "http://192.168.1.5:1234".into(), pin: Some(ip("192.168.1.6")), key: Some("k".into()) };
        assert_eq!(resolve_checked(&e), Err(NetError::PinMismatch));
        e.pin = Some(ip("192.168.1.5"));
        assert_eq!(resolve_checked(&e), Ok(ip("192.168.1.5")));
        e.pin = None;
        assert_eq!(resolve_checked(&e), Ok(ip("192.168.1.5")));
        // A name with a pin must still resolve to a private or loopback address.
        let e = Endpoint { base: "http://localhost:1234".into(), pin: Some(ip("127.0.0.1")), key: None };
        assert!(resolve_checked(&e).unwrap().is_loopback());
        // The address rules come first.
        let e = Endpoint { base: "http://8.8.8.8".into(), pin: Some(ip("8.8.8.8")), key: Some("k".into()) };
        assert!(matches!(resolve_checked(&e), Err(NetError::NotAllowed(_))));
    }

    #[test]
    fn models_lists_the_ids_from_v1_models() {
        let (port, bodies) = serve(vec![ok(&json!({"object": "list", "data": [{"id": "a"}, {"id": "b"}]}))]);
        assert_eq!(models(&local(port), 5_000), Ok(vec!["a".to_string(), "b".to_string()]));
        assert_eq!(bodies.lock().unwrap().len(), 1);
    }

    #[test]
    fn ask_sends_no_tools_and_the_schema_and_returns_the_answer() {
        let (port, bodies) = serve(vec![chat("thinking it over"), chat(r#"{"verdict":"fine"}"#)]);
        let schema = json!({"type": "object", "properties": {"verdict": {"enum": ["fine", "broken"]}}});
        let answer = ask_within(&local(port), "m", "sys", "usr", &schema, std::time::Duration::from_secs(5));
        assert_eq!(answer, Ok(json!({"verdict": "fine"})));
        let bodies: Vec<Value> = bodies.lock().unwrap().iter().map(|b| serde_json::from_str(b).unwrap()).collect();
        assert_eq!(bodies.len(), 2);
        for b in &bodies {
            assert!(b.get("tools").is_none(), "{b}");
            assert_eq!(b["temperature"], json!(0));
            assert_eq!(b["model"], "m");
        }
        assert!(bodies[0].get("response_format").is_none());
        assert_eq!(bodies[0]["max_tokens"], json!(REASONING_BUDGET));
        assert_eq!(bodies[1]["max_tokens"], json!(ANSWER_TOKENS));
        assert_eq!(bodies[1]["response_format"]["type"], "json_schema");
        assert_eq!(bodies[1]["response_format"]["json_schema"]["schema"], schema);
        assert!(
            bodies[1]["messages"]
                .as_array()
                .unwrap()
                .iter()
                .any(|m| m["role"] == "assistant" && m["content"] == "thinking it over")
        );
    }

    #[test]
    fn a_server_that_does_not_answer_times_out_once() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let count = Arc::new(AtomicUsize::new(0));
        let c = count.clone();
        std::thread::spawn(move || {
            let mut held = vec![];
            for s in l.incoming() {
                c.fetch_add(1, Ordering::SeqCst);
                held.push(s);
            }
        });
        assert_eq!(models(&local(port), 300), Err(NetError::Timeout));
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert_eq!(count.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn the_key_never_shows_in_debug_output() {
        let e = Endpoint { base: "http://10.0.0.2".into(), pin: None, key: Some("sk-secret-123".into()) };
        assert!(!format!("{e:?}").contains("sk-secret-123"));
    }

    #[test]
    fn a_draft_with_no_content_still_gets_an_answer() {
        for content in [json!(null), json!("")] {
            let draft = ok(
                &json!({"choices": [{"message": {"role": "assistant", "content": content, "reasoning_content": "hmm"}, "finish_reason": "length"}]}),
            );
            let (port, bodies) = serve(vec![draft, chat(r#"{"verdict":"fine"}"#)]);
            let answer = ask_within(&local(port), "m", "sys", "usr", &json!({}), std::time::Duration::from_secs(5));
            assert_eq!(answer, Ok(json!({"verdict": "fine"})), "{content}");
            assert_eq!(bodies.lock().unwrap().len(), 2);
        }
    }

    #[test]
    fn a_named_host_with_a_pin_connects_to_the_pin() {
        let (port, bodies) = serve(vec![ok(&json!({"data": [{"id": "a"}]}))]);
        let pinned = |pin: &str| Endpoint {
            base: format!("http://localhost:{port}"),
            pin: Some(pin.parse().unwrap()),
            key: Some("k".into()),
        };
        // 127.0.0.2 is loopback but not an address of `localhost`.
        assert_eq!(models(&pinned("127.0.0.2"), 5_000), Err(NetError::PinMismatch));
        // The server listens on 127.0.0.1 only; `localhost` may resolve to ::1 first, so this goes through Fixed.
        assert_eq!(models(&pinned("127.0.0.1"), 5_000), Ok(vec!["a".to_string()]));
        assert_eq!(bodies.lock().unwrap().len(), 1);
    }

    #[test]
    fn link_local_addresses_are_dropped_and_the_rest_checked() {
        let ips = |v: &[&str]| v.iter().map(|s| s.parse::<IpAddr>().unwrap()).collect::<Vec<_>>();
        let ip = |s: &str| s.parse::<IpAddr>().unwrap();
        // What macOS gives for a `.local` name: a link-local IPv6 beside the IPv4 address.
        let local = ips(&["fe80::1", "192.168.1.5", "fd12::5"]);
        assert_eq!(pick(local.clone(), true, None), Ok(ip("192.168.1.5")));
        assert_eq!(pick(local.clone(), true, Some(ip("fd12::5"))), Ok(ip("fd12::5")));
        assert_eq!(pick(local, true, Some(ip("192.168.1.6"))), Err(NetError::PinMismatch));
        assert!(matches!(pick(ips(&["192.168.1.5", "8.8.8.8"]), true, None), Err(NetError::NotAllowed(_))));
        assert_eq!(pick(ips(&["8.8.8.8"]), false, None), Ok(ip("8.8.8.8")));
        assert!(matches!(pick(ips(&["fe80::1"]), true, None), Err(NetError::Bad(_))));
    }

    #[test]
    fn a_reply_over_a_megabyte_is_refused() {
        let (port, _) = serve(vec![ok(&json!({"data": "x".repeat(2 << 20)}))]);
        assert!(matches!(models(&local(port), 5_000), Err(NetError::Bad(_))));
    }

    #[test]
    fn a_named_host_is_sent_to_the_checked_address() {
        let (port, _) = serve(vec![ok(&json!({"data": [{"id": "a"}]}))]);
        // `.invalid` never resolves, so the reply can only come through the checked address.
        let e = Endpoint { base: format!("http://pinned.invalid:{port}"), pin: None, key: Some("k".into()) };
        let deadline = Instant::now() + std::time::Duration::from_secs(5);
        let sent = send("127.0.0.1".parse().unwrap(), &e, "/v1/models", None, deadline);
        assert_eq!(sent, Ok(json!({"data": [{"id": "a"}]})));
    }

    #[test]
    fn redirects_are_not_followed() {
        let (port, bodies) = serve(vec![
            "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:9/v1/models\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into(),
        ]);
        assert_eq!(models(&local(port), 5_000), Err(NetError::Http(302)));
        assert_eq!(bodies.lock().unwrap().len(), 1);
    }
}
