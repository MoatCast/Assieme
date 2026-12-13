//! The bridge between the page and the two local services: the brain, which the `assieme` core starts, and Assieme's
//! runtime (`asm`). Plain functions over Unix sockets, so they are tested without Tauri; `lib.rs` wraps them as commands.
//! Terminals in the person's own herdr-core sessions are only ever read, never attached.
use crate::frame::{self, CLOSE, CREDIT, DATA, FOCUS, RESIZE};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

fn connect(sock: &Path) -> Result<UnixStream, String> {
    UnixStream::connect(sock).map_err(|e| format!("cannot reach {}: {e}", sock.display()))
}

fn reply_result(v: Value) -> Result<Value, String> {
    if let Some(e) = v.get("error") {
        return Err(e
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("error")
            .to_string());
    }
    Ok(v.get("result").cloned().unwrap_or(Value::Null))
}

fn state_home() -> PathBuf {
    std::env::var_os("XDG_STATE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".local/state")
        })
}

pub fn brain_socket() -> PathBuf {
    state_home().join("assieme/brain.sock")
}

/// The `assieme` core's socket in Assieme's state folder (`Layout::state`, or `$XDG_STATE_HOME/assieme`).
pub fn assieme_core_socket(state: &Path) -> PathBuf {
    state.join("asm.sock")
}

/// Assieme's runtime socket for the `assieme` session, or the person's own herdr-core socket for another.
pub fn core_socket(session: &str) -> PathBuf {
    if session == "assieme" {
        assieme_core_socket(&state_home().join("assieme"))
    } else {
        state_home().join(format!("herdr-core/{session}/{session}.sock"))
    }
}

/// Like `call_at`, giving up when the service doesn't answer within `timeout`.
pub fn call_at_with(
    sock: &Path,
    method: &str,
    params: Value,
    timeout: std::time::Duration,
) -> Result<Value, String> {
    let mut s = connect(sock)?;
    s.set_read_timeout(Some(timeout))
        .map_err(|e| e.to_string())?;
    s.set_write_timeout(Some(timeout))
        .map_err(|e| e.to_string())?;
    let mut req = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    // The brain changes state only for callers holding the key it writes at each start.
    if sock == brain_socket() {
        let key =
            std::fs::read_to_string(state_home().join("assieme/brain.key")).unwrap_or_default();
        if !key.trim().is_empty() {
            req["key"] = key.trim().into();
        }
    }
    s.write_all(format!("{req}\n").as_bytes())
        .map_err(|e| e.to_string())?;
    let mut line = String::new();
    BufReader::new(&s)
        .read_line(&mut line)
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut => {
                format!("{method} timed out")
            }
            _ => e.to_string(),
        })?;
    reply_result(serde_json::from_str(&line).map_err(|e| format!("bad reply: {e}"))?)
}

/// One JSON-RPC call, one line each way. An error reply becomes `Err(message)`.
pub fn call_at(sock: &Path, method: &str, params: Value) -> Result<Value, String> {
    call_at_with(sock, method, params, std::time::Duration::from_secs(20))
}

/// A terminal's screen and history as `text`, and `how` it was read: the only access to sessions other than `assieme`.
pub fn read_text_at(sock: &Path, address: &str) -> Result<Value, String> {
    call_at_with(
        sock,
        "terminal.read",
        json!({"terminal": address, "lines": 2000}),
        READ_WAIT,
    )
}

/// The core scrolls a full-screen agent to read its history: up to 15 s, then up to 30 s to put a slow one back
/// (`limit` and `SLOW_RESTORE_MAX` in stitch.rs).
const READ_WAIT: std::time::Duration = std::time::Duration::from_secs(60);

/// History lines a terminal shows above its screen; `HISTORY` in Terminal.tsx keeps as many.
const HISTORY: usize = 10_000;

/// How long opening a terminal stream waits for each of the core's answers.
const OPEN_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

pub struct Stream {
    /// Frames to send, in order; None shuts the socket. A thread of its own writes them, so a core that stops reading
    /// blocks only this terminal, never the caller.
    out: std::sync::mpsc::Sender<Option<Vec<u8>>>,
    channel: u32,
}

impl Stream {
    /// Attach to a live terminal. Every DATA payload goes to `on_data` and is credited back at once;
    /// `on_close` gets the reason once when the stream ends.
    pub fn open(
        sock: &Path,
        address: &str,
        cols: u16,
        rows: u16,
        observe: bool,
        on_data: impl Fn(Vec<u8>) + Send + 'static,
        on_close: impl Fn(String) + Send + 'static,
    ) -> Result<Stream, String> {
        let s = connect(sock)?;
        // a core that accepts but never answers must not hold the open forever; the stream itself has no limit
        s.set_read_timeout(Some(OPEN_WAIT))
            .map_err(|e| e.to_string())?;
        let mut w = s.try_clone().map_err(|e| e.to_string())?;
        let mut r = BufReader::new(s);
        w.write_all(
            b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"hello\",\"params\":{\"framed\":true}}\n",
        )
        .map_err(|e| e.to_string())?;
        let mut line = String::new();
        r.read_line(&mut line).map_err(|e| e.to_string())?;
        reply_result(serde_json::from_str(&line).map_err(|e| format!("bad hello reply: {e}"))?)?;
        let attach = json!({"jsonrpc": "2.0", "id": 2, "method": "terminal.attach",
            "params": {"terminal": address, "cols": cols, "rows": rows, "observe": observe, "history": HISTORY}});
        w.write_all(&frame::encode(0, DATA, attach.to_string().as_bytes()))
            .map_err(|e| e.to_string())?;
        let channel = loop {
            match frame::read(&mut r).map_err(|e| e.to_string())? {
                Some((0, DATA, p)) => {
                    let v: Value =
                        serde_json::from_slice(&p).map_err(|e| format!("bad attach reply: {e}"))?;
                    if v.get("id") == Some(&json!(2)) {
                        let res = reply_result(v)?;
                        break res
                            .get("channel")
                            .and_then(Value::as_u64)
                            .ok_or("attach gave no channel")? as u32;
                    }
                }
                Some(_) => {}
                None => return Err("the core closed the connection during attach".into()),
            }
        };
        // fails (EINVAL) only once the core has gone; the reader below then reports "lost"
        let _ = r.get_ref().set_read_timeout(None);
        let writer = Arc::new(Mutex::new(w));
        let credit = writer.clone();
        std::thread::spawn(move || {
            let why = loop {
                match frame::read(&mut r) {
                    Ok(Some((ch, DATA, p))) if ch == channel => {
                        let n = p.len() as u32;
                        on_data(p);
                        // Return the credit at once, so the core keeps streaming past its 256 KiB window.
                        if credit
                            .lock()
                            .unwrap()
                            .write_all(&frame::encode(channel, CREDIT, &n.to_le_bytes()))
                            .is_err()
                        {
                            break "lost".to_string();
                        }
                    }
                    Ok(Some((ch, CLOSE, p))) if ch == channel => {
                        break if p.is_empty() {
                            "closed".into()
                        } else {
                            String::from_utf8_lossy(&p).into_owned()
                        };
                    }
                    Ok(Some(_)) => {}
                    Ok(None) | Err(_) => break "lost".to_string(),
                }
            };
            on_close(why);
        });
        let (out, queue) = std::sync::mpsc::channel::<Option<Vec<u8>>>();
        std::thread::spawn(move || {
            for frame in queue {
                let mut w = writer.lock().unwrap();
                match frame {
                    Some(b) if w.write_all(&b).is_ok() => {}
                    _ => {
                        let _ = w.shutdown(std::net::Shutdown::Both);
                        break;
                    }
                }
            }
        });
        Ok(Stream { out, channel })
    }

    fn send(&self, kind: u8, payload: &[u8]) -> Result<(), String> {
        self.out
            .send(Some(frame::encode(self.channel, kind, payload)))
            .map_err(|_| "the terminal stream has closed".to_string())
    }

    /// What the terminal sends: typing, or its own report that it gained or lost the keyboard, which no person typed.
    pub fn input(&self, data: &[u8]) -> Result<(), String> {
        match data {
            b"\x1b[I" => self.send(FOCUS, &[1]),
            b"\x1b[O" => self.send(FOCUS, &[0]),
            _ => self.send(DATA, data),
        }
    }

    pub fn resize(&self, cols: u16, rows: u16) -> Result<(), String> {
        let mut p = cols.to_le_bytes().to_vec();
        p.extend(rows.to_le_bytes());
        self.send(RESIZE, &p)
    }

    pub fn close(&self) {
        let _ = self.send(CLOSE, b"");
        let _ = self.out.send(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::{self, CLOSE, CREDIT, DATA, FOCUS, RESIZE};
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::Duration;

    fn temp_sock(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("assieme-bridge-{}-{name}", std::process::id()));
        let _ = std::fs::create_dir_all(&d);
        let p = d.join("s.sock");
        let _ = std::fs::remove_file(&p);
        p
    }

    /// Fake core: answers `hello` and `terminal.attach`, sends `total` bytes on channel 1 in 16 KiB frames,
    /// then reports every frame the client sent until it closes.
    fn fake_core(sock: &Path, total: usize) -> mpsc::Receiver<(u32, u8, Vec<u8>)> {
        let listener = UnixListener::bind(sock).unwrap();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let (s, _) = listener.accept().unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut w = s;
            let mut line = String::new();
            r.read_line(&mut line).unwrap();
            assert!(line.contains("\"framed\":true"), "hello first: {line}");
            w.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"framed\":true}}\n")
                .unwrap();
            let (ch, _, attach) = frame::read(&mut r).unwrap().unwrap();
            assert_eq!(ch, 0);
            tx.send((0, DATA, attach)).unwrap();
            w.write_all(&frame::encode(
                0,
                DATA,
                br#"{"jsonrpc":"2.0","id":2,"result":{"channel":1}}"#,
            ))
            .unwrap();
            let mut sent = 0;
            while sent < total {
                let n = (total - sent).min(16 * 1024);
                w.write_all(&frame::encode(1, DATA, &vec![b'x'; n]))
                    .unwrap();
                sent += n;
            }
            while let Ok(Some(f)) = frame::read(&mut r) {
                if tx.send(f).is_err() {
                    break;
                }
            }
        });
        rx
    }

    fn open(sock: &Path, observe: bool) -> (Stream, Arc<Mutex<usize>>, mpsc::Receiver<String>) {
        let got = Arc::new(Mutex::new(0));
        let g = got.clone();
        let (ctx, crx) = mpsc::channel();
        let s = Stream::open(
            sock,
            "t1",
            120,
            40,
            observe,
            move |b| *g.lock().unwrap() += b.len(),
            move |why| {
                let _ = ctx.send(why);
            },
        )
        .unwrap();
        (s, got, crx)
    }

    #[test]
    fn data_frames_return_credit() {
        let sock = temp_sock("credit");
        let rx = fake_core(&sock, 300 * 1024);
        let (s, got, _) = open(&sock, true);
        let (_, _, attach) = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let attach: Value = serde_json::from_slice(&attach).unwrap();
        assert_eq!(attach["method"], "terminal.attach");
        assert_eq!(
            (
                attach["params"]["terminal"].as_str(),
                attach["params"]["observe"].as_bool(),
                attach["params"]["history"].as_u64()
            ),
            (Some("t1"), Some(true), Some(10_000))
        );
        let mut credited = 0;
        while credited < 300 * 1024 {
            let (ch, kind, p) = rx.recv_timeout(Duration::from_secs(5)).unwrap();
            assert_eq!((ch, kind), (1, CREDIT));
            credited += u32::from_le_bytes(p[..4].try_into().unwrap()) as usize;
        }
        assert_eq!(credited, 300 * 1024);
        assert_eq!(*got.lock().unwrap(), 300 * 1024);
        s.close();
    }

    #[test]
    fn resize_typing_and_focus_frames() {
        let sock = temp_sock("resize");
        let rx = fake_core(&sock, 0);
        let (s, _, _) = open(&sock, false);
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        s.resize(120, 40).unwrap();
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(5)).unwrap(),
            (1, RESIZE, vec![120, 0, 40, 0])
        );
        s.input(b"hi").unwrap();
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(5)).unwrap(),
            (1, DATA, b"hi".to_vec())
        );
        // A focus report as typing would stop a history read and hold agents' messages back.
        for (report, focused) in [(b"\x1b[O", 0), (b"\x1b[I", 1)] {
            s.input(report).unwrap();
            assert_eq!(
                rx.recv_timeout(Duration::from_secs(5)).unwrap(),
                (1, FOCUS, vec![focused])
            );
        }
        s.close();
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap().1, CLOSE);
    }

    #[test]
    fn lost_stream_reports_close() {
        let sock = temp_sock("lost");
        let listener = UnixListener::bind(&sock).unwrap();
        std::thread::spawn(move || {
            let (s, _) = listener.accept().unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut w = s;
            let mut line = String::new();
            r.read_line(&mut line).unwrap();
            w.write_all(b"{\"id\":1,\"result\":{}}\n").unwrap();
            frame::read(&mut r).unwrap();
            w.write_all(&frame::encode(
                0,
                DATA,
                br#"{"id":2,"result":{"channel":1}}"#,
            ))
            .unwrap();
            // then the core goes away
        });
        let (_s, _, closed) = open(&sock, true);
        assert_eq!(closed.recv_timeout(Duration::from_secs(5)).unwrap(), "lost");
    }

    #[test]
    fn attach_error_is_returned() {
        let sock = temp_sock("attach-err");
        let listener = UnixListener::bind(&sock).unwrap();
        std::thread::spawn(move || {
            let (s, _) = listener.accept().unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut w = s;
            let mut line = String::new();
            r.read_line(&mut line).unwrap();
            w.write_all(b"{\"id\":1,\"result\":{}}\n").unwrap();
            frame::read(&mut r).unwrap();
            w.write_all(&frame::encode(
                0,
                DATA,
                br#"{"id":2,"error":{"message":"t1 has finished"}}"#,
            ))
            .unwrap();
        });
        let r = Stream::open(&sock, "t1", 80, 24, true, |_| {}, |_| {});
        assert_eq!(r.err().unwrap(), "t1 has finished");
    }

    fn fake_line_server(sock: &Path, reply: &'static str) -> mpsc::Receiver<String> {
        let listener = UnixListener::bind(sock).unwrap();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let (s, _) = listener.accept().unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut line = String::new();
            r.read_line(&mut line).unwrap();
            tx.send(line).unwrap();
            let mut w: UnixStream = s;
            w.write_all(reply.as_bytes()).unwrap();
        });
        rx
    }

    #[test]
    fn brain_call_error_is_string() {
        let sock = temp_sock("brain-err");
        let _rx = fake_line_server(&sock, "{\"id\":1,\"error\":{\"message\":\"nope\"}}\n");
        assert_eq!(
            call_at(&sock, "brain.snapshot", serde_json::json!({})).unwrap_err(),
            "nope"
        );
    }

    #[test]
    fn brain_call_times_out() {
        let sock = temp_sock("brain-slow");
        let listener = UnixListener::bind(&sock).unwrap();
        std::thread::spawn(move || {
            let (_s, _) = listener.accept().unwrap();
            std::thread::sleep(Duration::from_secs(5)); // never answers in time
        });
        let t = std::time::Instant::now();
        let err = call_at_with(
            &sock,
            "brain.snapshot",
            serde_json::json!({}),
            Duration::from_millis(300),
        )
        .unwrap_err();
        assert!(
            t.elapsed() < Duration::from_secs(2),
            "took {:?}",
            t.elapsed()
        );
        assert!(err.contains("timed out"), "{err}");
    }

    #[test]
    fn brain_call_result() {
        let sock = temp_sock("brain-ok");
        let rx = fake_line_server(&sock, "{\"id\":1,\"result\":{\"ok\":true}}\n");
        assert_eq!(
            call_at(&sock, "brain.snapshot", serde_json::json!({})).unwrap()["ok"],
            true
        );
        assert!(rx.recv().unwrap().contains("\"method\":\"brain.snapshot\""));
    }

    #[test]
    fn brain_calls_read_the_key_each_time() {
        let state = std::env::temp_dir().join(format!("assieme-bridge-{}-key", std::process::id()));
        let _ = std::fs::create_dir_all(state.join("assieme"));
        // shortcut: the only test that sets XDG_STATE_HOME; others build their paths from temp_sock
        unsafe { std::env::set_var("XDG_STATE_HOME", &state) };
        let sock = brain_socket();
        let _ = std::fs::remove_file(&sock);
        let listener = UnixListener::bind(&sock).unwrap();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for s in listener.incoming().flatten() {
                let mut line = String::new();
                BufReader::new(&s).read_line(&mut line).unwrap();
                tx.send(line).unwrap();
                (&s).write_all(b"{\"id\":1,\"result\":{}}\n").unwrap();
            }
        });
        for key in ["one", "two"] {
            std::fs::write(state.join("assieme/brain.key"), format!("{key}\n")).unwrap();
            call_at(&sock, "team.stop", serde_json::json!({})).unwrap();
            let req: Value = serde_json::from_str(&rx.recv().unwrap()).unwrap();
            assert_eq!(req["key"], key);
        }
    }

    #[test]
    fn core_calls_carry_no_key() {
        let sock = temp_sock("core-no-key");
        let rx = fake_line_server(&sock, "{\"id\":1,\"result\":{}}\n");
        call_at(&sock, "team.list", serde_json::json!({})).unwrap();
        let req: Value = serde_json::from_str(&rx.recv().unwrap()).unwrap();
        assert!(req.get("key").is_none(), "{req}");
    }

    #[test]
    fn read_only_for_other_sessions() {
        assert!(core_socket("default").ends_with("herdr-core/default/default.sock"));
        assert!(core_socket("assieme").ends_with("assieme/asm.sock"));
        let sock = temp_sock("read");
        let rx = fake_line_server(&sock, "{\"id\":1,\"result\":{\"text\":\"hello\"}}\n");
        assert_eq!(read_text_at(&sock, "t4").unwrap()["text"], "hello");
        let req: Value = serde_json::from_str(&rx.recv().unwrap()).unwrap();
        assert_eq!(
            (req["method"].as_str(), req["params"]["terminal"].as_str()),
            (Some("terminal.read"), Some("t4"))
        );
    }
}

/// Against a real core: `ASSIEME_REAL_TERMINAL=t5 cargo test --lib real_core -- --ignored`.
#[cfg(test)]
mod real {
    use super::*;
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::Duration;

    /// Point it at a slow full-screen agent with a long history: the app must still be waiting when the read ends.
    #[test]
    #[ignore]
    fn real_core_long_read() {
        let address = std::env::var("ASSIEME_REAL_TERMINAL").expect("set ASSIEME_REAL_TERMINAL");
        let started = std::time::Instant::now();
        let mut r = read_text_at(&core_socket("assieme"), &address).unwrap();
        let rows = r["text"].take().as_str().unwrap().lines().count();
        println!("{rows} rows in {:?}: {r}", started.elapsed());
    }

    #[test]
    #[ignore]
    fn real_core_stream() {
        let address = std::env::var("ASSIEME_REAL_TERMINAL").expect("set ASSIEME_REAL_TERMINAL");
        let got = Arc::new(Mutex::new(Vec::new()));
        let g = got.clone();
        let (tx, rx) = mpsc::channel();
        let s = Stream::open(
            &core_socket("assieme"),
            &address,
            100,
            30,
            true,
            move |b| g.lock().unwrap().extend(b),
            move |w| {
                let _ = tx.send(w);
            },
        )
        .unwrap();
        std::thread::sleep(Duration::from_secs(4));
        let text = String::from_utf8_lossy(&got.lock().unwrap()).to_string();
        assert!(text.contains("tick"), "no live output: {text:?}");
        s.close();
        assert!(
            rx.recv_timeout(Duration::from_secs(3)).is_ok(),
            "close not reported"
        );
    }
}
