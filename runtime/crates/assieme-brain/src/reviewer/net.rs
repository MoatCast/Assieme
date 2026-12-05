//! Calls to an OpenAI-compatible model server, and the rules for which addresses it may reach.
//! Plain HTTP goes only to a private address and only with a key; every request connects to the address checked
//! just before it, follows no redirects, sends no tools, and is never retried.

use serde_json::{Value, json};
use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::time::Duration;
use ureq::http::Uri;
use ureq::unversioned::resolver::{ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};

pub const CALL_TIMEOUT_S: u64 = 180;
pub const REASONING_BUDGET: u32 = 4096;

#[derive(Debug, Clone, PartialEq)]
pub struct Endpoint {
    pub base: String,
    pub pin: Option<IpAddr>,
    pub key: Option<String>,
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
        IpAddr::V6(_) => false,
    }
}

fn private_or_loopback(ip: IpAddr) -> bool {
    ip.to_canonical().is_loopback() || private(ip)
}

/// Plain HTTP only with a key and a private address (10/8, 172.16/12, 192.168/16, 100.64/10, a `.local` name);
/// loopback always; anything else needs HTTPS.
pub fn allowed(base: &str, has_key: bool) -> Result<(), NetError> {
    let (scheme, host, _) = parts(base)?;
    let ip = host.parse::<IpAddr>().ok();
    match scheme.as_str() {
        "https" => Ok(()),
        "http" if host == "localhost" || ip.is_some_and(|ip| ip.to_canonical().is_loopback()) => Ok(()),
        "http" if !has_key => Err(NetError::NotAllowed("plain HTTP needs a key")),
        "http" if ip.map_or(host.ends_with(".local"), private) => Ok(()),
        "http" => Err(NetError::NotAllowed("plain HTTP needs a private address; use HTTPS")),
        _ => Err(NetError::NotAllowed("the address must start with http or https")),
    }
}

/// Resolve the host; a numeric pin must equal it; every address must be private (or loopback). Returns the IP to use.
/// HTTPS without a pin may reach any address: the certificate check covers it.
pub fn resolve_checked(e: &Endpoint) -> Result<IpAddr, NetError> {
    allowed(&e.base, e.key.is_some())?;
    let (scheme, host, port) = parts(&e.base)?;
    let ips: Vec<IpAddr> = match host.parse::<IpAddr>() {
        Ok(ip) => {
            if e.pin.is_some_and(|pin| pin != ip) {
                return Err(NetError::PinMismatch);
            }
            vec![ip]
        }
        Err(_) => (host.as_str(), port)
            .to_socket_addrs()
            .map_err(|_| NetError::Bad("the server's name could not be resolved".into()))?
            .map(|a| a.ip())
            .collect(),
    };
    let first = *ips.first().ok_or(NetError::Bad("the server's name could not be resolved".into()))?;
    if (scheme == "http" || e.pin.is_some()) && !ips.into_iter().all(private_or_loopback) {
        return Err(NetError::NotAllowed("the server's name resolves to an address that is not private"));
    }
    Ok(first)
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

/// One request: resolved and checked again, no redirects, no proxy, one deadline for the whole call.
fn call(e: &Endpoint, path: &str, body: Option<&Value>, timeout: Duration) -> Result<Value, NetError> {
    let ip = resolve_checked(e)?;
    let config = ureq::Agent::config_builder()
        .max_redirects(0)
        .http_status_as_error(false)
        .proxy(None)
        .timeout_global(Some(timeout))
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
    let text = res.body_mut().read_to_string().map_err(net_error)?;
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

pub fn models(e: &Endpoint, timeout_ms: u64) -> Result<Vec<String>, NetError> {
    let list = call(e, "/v1/models", None, Duration::from_millis(timeout_ms))?;
    let data = list["data"].as_array().ok_or(NetError::Bad("the model list has no data".into()))?;
    Ok(data.iter().filter_map(|m| m["id"].as_str().map(str::to_string)).collect())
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
    let mut messages = vec![json!({"role": "system", "content": system}), json!({"role": "user", "content": user})];
    let draft = call(
        e,
        "/v1/chat/completions",
        Some(&json!({"model": model, "messages": messages, "temperature": 0, "max_tokens": REASONING_BUDGET})),
        timeout,
    )?;
    messages.push(json!({"role": "assistant", "content": content(&draft)?}));
    // A trailing assistant turn reads as a prefix to continue on some servers; ask for the answer in its own turn.
    messages.push(json!({"role": "user", "content": "Now give only your final answer, as JSON matching the schema."}));
    let answer = call(
        e,
        "/v1/chat/completions",
        Some(&json!({
            "model": model,
            "messages": messages,
            "temperature": 0,
            "response_format": {"type": "json_schema", "json_schema": {"name": "answer", "strict": true, "schema": schema}},
        })),
        timeout,
    )?;
    serde_json::from_str(content(&answer)?).map_err(|_| NetError::Bad("the answer is not JSON".into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::{TcpListener, TcpStream};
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
    fn serve(replies: Vec<String>) -> (u16, Arc<Mutex<Vec<String>>>) {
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

    fn ok(body: &Value) -> String {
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
        assert_eq!(allowed("https://example.com", false), Ok(()));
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
    fn redirects_are_not_followed() {
        let (port, bodies) = serve(vec![
            "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:9/v1/models\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into(),
        ]);
        assert_eq!(models(&local(port), 5_000), Err(NetError::Http(302)));
        assert_eq!(bodies.lock().unwrap().len(), 1);
    }
}
