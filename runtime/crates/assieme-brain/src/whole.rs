//! A permission request taller than the agent's terminal, read whole. A viewer 400 rows tall attaches for a moment,
//! as the app's terminal view does (`app/src-tauri/src/bridge.rs`); the agent redraws its prompt at that height, and
//! the screen is read until two readings agree. When the viewer leaves, the core gives the terminal its earlier size.
use crate::prelude::*;
use assieme_core::wire;
use serde_json::json;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

const ROWS: u16 = 400;
const EVERY: Duration = Duration::from_millis(200);
const AT_MOST: Duration = Duration::from_secs(3);
/// How long to wait, after the viewer left, for the prompt to be drawn again at the terminal's own size.
const REDRAWN: Duration = Duration::from_secs(1);

/// The screen at 400 rows once `whole` accepts two equal readings in a row, or None after 3 seconds.
pub fn read(rt: &Runtime, address: &str, whole: impl Fn(&str) -> bool) -> Option<String> {
    let cols = rt.get(address).ok()?["cols"].as_u64().filter(|c| *c > 0)?;
    let conn = attach(&rt.sock, address, u16::try_from(cols).ok()?)?;
    if let (Ok(r), Ok(w)) = (conn.try_clone(), conn.try_clone()) {
        std::thread::spawn(move || drain(r, w));
    }
    let start = Instant::now();
    let (mut last, mut got) = (None::<String>, None);
    while start.elapsed() < AT_MOST {
        std::thread::sleep(EVERY);
        let Ok(screen) = rt.read(address, 0) else { break };
        if last.as_deref() == Some(screen.as_str()) && whole(&screen) {
            got = Some(screen);
            break;
        }
        last = Some(screen);
    }
    let _ = conn.shutdown(std::net::Shutdown::Both);
    // a key pressed now must meet the prompt drawn whole again, never half of it
    let back = Instant::now();
    while back.elapsed() < REDRAWN
        && rt.read(address, 0).is_ok_and(|s| crate::prompts::menu(&s).is_empty() && !crate::prompts::menu_cut(&s))
    {
        std::thread::sleep(Duration::from_millis(100));
    }
    got
}

/// A framed connection with this terminal attached as a typing viewer of `cols` x 400, or None.
fn attach(sock: &Path, address: &str, cols: u16) -> Option<UnixStream> {
    let s = UnixStream::connect(sock).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let mut w = s.try_clone().ok()?;
    let mut r = BufReader::new(s.try_clone().ok()?);
    writeln!(w, "{}", json!({"jsonrpc": "2.0", "id": 1, "method": "hello", "params": {"framed": true}})).ok()?;
    let mut line = String::new();
    r.read_line(&mut line).ok()?;
    serde_json::from_str::<Value>(&line).ok()?.get("result")?;
    let req = json!({"jsonrpc": "2.0", "id": 2, "method": "terminal.attach",
        "params": {"terminal": address, "cols": cols, "rows": ROWS, "observe": false, "history": 0}});
    w.write_all(&wire::encode(0, wire::DATA, req.to_string().as_bytes())).ok()?;
    loop {
        let (channel, kind, payload) = frame(&mut r)?;
        if (channel, kind) != (0, wire::DATA) {
            continue;
        }
        let reply: Value = serde_json::from_slice(&payload).ok()?;
        if reply["id"] == 2 {
            reply["result"]["channel"].as_u64()?;
            let _ = s.set_read_timeout(None);
            return Some(s);
        }
    }
}

fn frame(r: &mut impl Read) -> Option<(u32, u8, Vec<u8>)> {
    let mut header = [0u8; wire::HEADER];
    r.read_exact(&mut header).ok()?;
    let (channel, kind, len) = wire::decode_header(&header).ok()?;
    let mut payload = vec![0; len];
    r.read_exact(&mut payload).ok()?;
    Some((channel, kind, payload))
}

/// Takes what the core draws for this viewer and gives the credit back, so the core never waits on it.
fn drain(mut r: UnixStream, mut w: UnixStream) {
    while let Some((channel, kind, payload)) = frame(&mut r) {
        if channel != 0 && kind == wire::DATA {
            let n = u32::try_from(payload.len()).unwrap_or(u32::MAX);
            if w.write_all(&wire::encode(channel, wire::CREDIT, &n.to_le_bytes())).is_err() {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::{FakeCore, Temp, wait_until};

    fn core() -> (Runtime, FakeCore, Temp) {
        let tmp = Temp::new();
        let sock = tmp.0.join("core.sock");
        let core = FakeCore::start(
            &sock,
            [
                ("terminal.get", json!({"address": "t2", "cols": 120, "rows": 30})),
                ("terminal.attach", json!({"channel": 1})),
                ("terminal.read", json!({"text": "Bash command\n\n Do you want to proceed?\n ❯ 1. Yes\n   2. No"})),
            ]
            .into(),
        );
        (Runtime::new("t", Some(sock)), core, tmp)
    }

    #[test]
    fn the_tall_viewer_leaves() {
        let (rt, core, _tmp) = core();
        assert!(read(&rt, "t2", |_| true).is_some());
        let attached = core.calls("terminal.attach");
        assert_eq!(attached.len(), 1);
        assert_eq!(attached[0], json!({"terminal": "t2", "cols": 120, "rows": 400, "observe": false, "history": 0}));
        wait_until("the viewer leaves", Duration::from_secs(2), || core.calls("closed").len() == 1);
        let started = Instant::now();
        assert_eq!(read(&rt, "t2", |_| false), None);
        assert!(started.elapsed() >= AT_MOST);
        wait_until("the viewer leaves again", Duration::from_secs(2), || core.calls("closed").len() == 2);
    }

    #[test]
    fn half_a_drawing_is_not_accepted() {
        let (rt, core, _tmp) = core();
        let drawn = ["Bash", "Bash command", "Bash command\n\n Do you", "Bash command\n\n Do you want?"];
        core.answer_each("terminal.read", move |n, _| json!({"text": drawn[(n - 1).min(3)]}));
        assert_eq!(read(&rt, "t2", |_| true).as_deref(), Some("Bash command\n\n Do you want?"));
    }
}
