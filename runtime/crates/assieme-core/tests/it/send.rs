// Changed by Assieme: renamed and adapted from herdr-core v0.1.19; see NOTICE.
//! Sending to a terminal: waiting for a starting agent, refusals, and heavy traffic.

use crate::common;

use common::agent::agent;
use common::framed::Viewer;
use common::*;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

fn session() -> Session {
    let mut s = Session::new();
    s.env.push(("ASM_QUIET_MS".into(), "600".into()));
    s.env.push(("ASM_STARTED_MS".into(), "1500".into()));
    s
}

fn run(s: &Session, script: &str) -> String {
    let body = format!("r(){{ printf '\\033]7501;%s\\033\\\\' \"$1\"; }}; {script}");
    s.json(&["run", "--bg", "sh", "-c", &body])["address"].as_str().unwrap().to_string()
}

fn shows(s: &Session, t: &str, needle: &str) {
    wait_until(&format!("{needle:?} in {t}"), || text(s, t).contains(needle));
}

fn status(s: &Session, t: &str) -> Value {
    s.json(&["get", t])["status"]["state"].clone()
}

/// Returns once the person's quiet period is over and a send that was free to go by then has gone in: agent keys
/// wait for the quiet but not for a draft, and the second waits its turn behind such a send.
fn past_the_quiet(s: &Session, t: &str) {
    s.json(&["keys", t, "m"]);
    s.json(&["keys", t, "n"]);
}

/// The person presses `keys`; returns once the program (BYTES) has them.
fn press(s: &Session, t: &str, person: &mut Viewer, keys: &[u8]) {
    let bytes = || text(s, t).split_whitespace().count();
    let before = bytes();
    person.typed(keys);
    wait_until("the keys received", || bytes() >= before + keys.len());
}

#[test]
fn a_send_into_a_starting_agent_waits_for_its_screen_to_settle() {
    let mut s = session();
    s.env.push(("ASM_SETTLE_MS".into(), "800".into()));
    // Like Pi: it reports at once, then keeps setting up and loses what is typed meanwhile.
    let t = s.json(&[
        "run",
        "--bg",
        "bash",
        "-c",
        "stty -echo; printf '\\033]7501;state=idle\\033\\\\'; \
        for i in 1 2 3 4 5 6; do echo booting; sleep 0.1; while read -r -t 0.01 l; do :; done; done; \
        while read -r l; do echo \"got:$l\"; done",
    ]);
    let t = t["address"].as_str().unwrap().to_string();
    wait_until("reported", || s.json(&["get", &t])["reported"] == true);
    s.json(&["send", &t, "hello"]);
    shows(&s, &t, "got:hello");
}

#[test]
fn an_immediate_send_waits_even_before_the_first_output() {
    let mut s = session();
    s.env.push(("ASM_SETTLE_MS".into(), "800".into()));
    let t = run(
        &s,
        "sleep 0.4; stty -echo; while read -r -t 0.01 l; do :; done; \
         r state=idle; while read -r l; do echo got:$l; r state=working; r state=done; done",
    );
    let sent = s.json(&["send", &t, "hello"]);
    assert_eq!(sent["started"], true);
    shows(&s, &t, "got:hello");
}

#[test]
fn a_send_refuses_a_starting_program_that_never_settles() {
    let mut s = session();
    s.env.push(("ASM_SETTLE_MS".into(), "800".into()));
    let t = run(&s, "stty -echo; while :; do echo booting; sleep 0.1; done");
    shows(&s, &t, "booting");
    let (_, err) = s.err(&["send", &t, "hello"]);
    assert_eq!(err["error"]["kind"], "unavailable");
    assert!(err["error"]["hint"].as_str().unwrap().contains("nothing was typed"));
}

#[test]
fn send_pastes_submits_and_reports_whether_work_started() {
    let s = session();
    let agent = run(
        &s,
        "printf '\\033[?2004h'; stty -echo; r state=idle; \
         while read -r l; do r state=working; printf '%s' \"$l\" | od -An -c | tr -d ' \\n'; echo; r state=done; done",
    );
    wait_until("idle", || status(&s, &agent) == "idle");
    let r = s.json(&["send", &agent, "hello-world"]);
    assert_eq!((r["status"].as_str(), r["turn"].as_u64(), r["started"].as_bool()), (Some("idle"), Some(0), Some(true)));
    shows(&s, &agent, "033[200~hello-world033[201~");
    wait_until("turn 1", || s.json(&["get", &agent])["turn"] == 1);

    // Reports status but never starts working: false. Never reports: unknown (null).
    let lazy = run(&s, "stty -echo; r state=idle; while read -r l; do echo got; done");
    wait_until("idle", || status(&s, &lazy) == "idle");
    assert_eq!(s.json(&["send", &lazy, "x"])["started"], false);
    let silent = s.json(&["run", "--bg", "cat"])["address"].as_str().unwrap().to_string();
    assert!(s.json(&["send", &silent, "x"])["started"].is_null());
}

#[test]
fn heavy_traffic_both_ways_freezes_nothing() {
    let s = session();
    // Floods cursor-position queries (the core answers each one into its input,
    // which it never reads), while a 2 MB message goes in too.
    let flood =
        s.json(&["run", "--bg", "sh", "-c", "yes \"$(printf '\\033[6n')\""])["address"].as_str().unwrap().to_string();
    let mut conn = s.connect();
    let big = "x".repeat(2 << 20);
    let sending = std::thread::spawn(move || conn.call(1, "terminal.send", json!({"terminal": flood, "text": big})));
    std::thread::sleep(Duration::from_millis(1500)); // the load under test: 1.5 s of flood with the big send going in
    let (tx, rx) = std::sync::mpsc::channel();
    let mut status = s.cmd();
    status.args(["server", "status"]);
    std::thread::spawn(move || tx.send(status.output().unwrap()));
    let answered = rx.recv_timeout(Duration::from_secs(5)).expect("the core stopped answering: frozen");
    assert!(answered.status.success());
    let _ = sending.join();
}

#[test]
fn a_bad_timeout_is_refused_before_anything_is_typed() {
    let s = session();
    let t = run(&s, "stty -echo; r state=idle; while read -r l; do echo \"got:$l\"; done");
    wait_until("idle", || status(&s, &t) == "idle");
    for bad in ["--timeout=-1", "--timeout=inf", "--timeout=nan"] {
        let (code, err) = s.err(&["send", &t, "hello", "--wait", bad]);
        assert_eq!((code, err["error"]["kind"].as_str()), (2, Some("usage")), "{bad}: {err}");
        assert_eq!(s.err(&["interrupt", &t, bad]).0, 2);
    }
    // Through the API too, where nothing stops a negative number earlier.
    let mut conn = s.connect();
    let r = conn.call(1, "terminal.send", json!({"terminal": t, "text": "hello", "wait": true, "timeout": -1}));
    assert_eq!(r["error"]["data"]["kind"], "invalid_params", "{r}");
    let r = conn.call(2, "terminal.interrupt", json!({"terminal": t, "timeout": -1}));
    assert_eq!(r["error"]["data"]["kind"], "invalid_params", "{r}");
    s.json(&["send", &t, "after"]);
    shows(&s, &t, "got:after");
    assert!(!text(&s, &t).contains("got:hello"), "nothing typed for a refused send");
}

/// Grok Build's usage limit opens a menu whose first choice opens the browser: Return would pick it.
#[test]
fn send_leaves_grok_builds_usage_limit_menu_alone() {
    let s = session();
    let agent = |msg: &str| {
        let t = run(&s, &format!("r state=error:app=grok:msg={msg}; stty -echo; read -r l; echo got:$l; sleep 100"));
        wait_until("the error", || status(&s, &t) == "error");
        t
    };
    let limit = agent("WW91J3ZlIGhpdCB5b3VyIHVzYWdlIGxpbWl0OiBQcmVtaXVtIGdpdmVzIHlvdSBtb3Jl");
    let (code, err) = s.err(&["send", &limit, "hello"]);
    assert_eq!((code, err["error"]["kind"].as_str()), (9, Some("blocked")));
    assert!(!text(&s, &limit).contains("got:"));
    let other = agent("VGhlIGNvbm5lY3Rpb24gd2FzIGxvc3Q=");
    s.json(&["send", &other, "hello"]);
    shows(&s, &other, "got:hello");
}

#[test]
fn send_refuses_a_blocked_program_and_checks_status_atomically() {
    let s = session();
    let agent =
        run(&s, "r state=blocked:kind=permission; stty -echo; read -r l; echo answered:$l; r state=idle; sleep 100");
    wait_until("blocked", || status(&s, &agent) == "blocked");
    let (code, err) = s.err(&["send", &agent, "y"]);
    assert_eq!((code, err["error"]["kind"].as_str()), (9, Some("blocked")));
    assert!(err["error"]["message"].as_str().unwrap().contains("permission"));
    s.json(&["send", "--force", &agent, "y"]);
    shows(&s, &agent, "answered:y");

    wait_until("idle", || status(&s, &agent) == "idle");
    let (code, err) = s.err(&["send", "--if", "working", &agent, "nope"]);
    assert_eq!((code, err["error"]["kind"].as_str()), (10, Some("status_mismatch")));
    assert!(!text(&s, &agent).contains("nope"));
}

#[test]
fn agents_wait_for_a_person_to_pause() {
    let s = session();
    let t = s.json(&["run", "--bg", "sh", "-c", BYTES])["address"].as_str().unwrap().to_string();
    let mut person = Viewer::attach(&s, &t, 80, 24, json!({}));

    // Arrow keys still wait for quiet, without creating a draft.
    person.typed(b"\x1b[A");
    let started = Instant::now();
    s.json(&["send", &t, "x"]);
    assert!(started.elapsed() >= Duration::from_millis(500), "sent after {:?}", started.elapsed());
}

#[test]
fn a_send_waits_for_the_person_to_send_or_clear_their_draft() {
    let s = session();
    let t = s.json(&["run", "--bg", "sh", "-c", BYTES])["address"].as_str().unwrap().to_string();
    let mut person = Viewer::attach(&s, &t, 80, 24, json!({}));
    for (sent, clear) in [b"\r".as_slice(), b"\x7f\x7f\x7f"].into_iter().enumerate() {
        press(&s, &t, &mut person, b"hey");
        refused(&s, &[&t, "x"]);
        past_the_quiet(&s, &t);
        refused(&s, &[&t, "x"]);
        // BYTES prints one byte per line: `x` is 78.
        assert_eq!(text(&s, &t).matches("78").count(), sent, "submitted the unfinished draft");
        let cleared = Instant::now();
        press(&s, &t, &mut person, clear);
        s.json(&["send", &t, "x"]);
        if clear == b"\x7f\x7f\x7f" {
            assert!(cleared.elapsed() >= Duration::from_millis(500), "backspace keeps the quiet wait");
        } else {
            assert!(cleared.elapsed() < Duration::from_millis(750), "sent after {:?}", cleared.elapsed());
        }
    }
}

/// Whether the list says a person's unsent text is in the prompt of `t`; None when it doesn't say.
fn listed_draft(s: &Session, t: &str) -> Option<bool> {
    let list = s.connect().call(1, "terminal.list", json!({}));
    list["result"]["terminals"].as_array().unwrap().iter().find(|r| r["address"] == t).unwrap()["draft"].as_bool()
}

#[test]
fn the_list_says_when_a_prompt_holds_unsent_text() {
    let s = session();
    let t = s.json(&["run", "--bg", "sh", "-c", BYTES])["address"].as_str().unwrap().to_string();
    let mut person = Viewer::attach(&s, &t, 80, 24, json!({}));
    assert_eq!(listed_draft(&s, &t), Some(false), "before a key is pressed");
    for end in [b"\r".as_slice(), b"\x7f\x7f\x7f"] {
        press(&s, &t, &mut person, b"hey");
        assert_eq!(listed_draft(&s, &t), Some(true));
        press(&s, &t, &mut person, end);
        wait_until(&format!("the prompt free after {end:?}"), || listed_draft(&s, &t) == Some(false));
    }
}

/// A message that has just gone in: the agent's hooks have not said yet that it works.
#[test]
fn the_list_calls_no_prompt_free_while_a_message_goes_in() {
    let s = agents();
    let mut a = agent(&s, "claude", "hint");
    let mut person = a.person(&s);
    a.typed(&s, &mut person, b"x", "one_letter");
    a.typed(&s, &mut person, b"\r", "sent");
    assert_eq!(listed_draft(&s, &a.t), Some(true), "the person's Enter");
    wait_until("the prompt free again", || listed_draft(&s, &a.t) == Some(false));
    let sender = sending(&s, &[&a.t, "ZZ"]);
    wait_until("a message seen going in", || listed_draft(&s, &a.t) == Some(true));
    sender.join().unwrap();
}

#[test]
fn planned_restart_keeps_the_draft() {
    let s = session();
    let t = s.json(&["run", "--bg", "sh", "-c", BYTES])["address"].as_str().unwrap().to_string();
    let mut person = Viewer::attach(&s, &t, 80, 24, json!({}));
    press(&s, &t, &mut person, b"draft");
    s.json(&["server", "restart"]);
    refused(&s, &[&t, "x"]);
    let mut person = Viewer::attach(&s, &t, 80, 24, json!({}));
    press(&s, &t, &mut person, b"next");
    s.json(&["server", "restart"]);
    refused(&s, &[&t, "x"]);
    let mut person = Viewer::attach(&s, &t, 80, 24, json!({}));
    press(&s, &t, &mut person, b"\r");
    let start = Instant::now();
    s.json(&["send", &t, "y"]);
    assert!(start.elapsed() < Duration::from_millis(1200), "could not submit the restored draft");
}

#[test]
fn invalid_delivery_durations_use_defaults_without_losing_the_terminal() {
    let s = session();
    let t = s.json(&["run", "--bg", "cat"])["address"].as_str().unwrap().to_string();
    let config = s.root.join("config/assieme-core/config.toml");
    std::fs::create_dir_all(config.parent().unwrap()).unwrap();
    for value in ["inf", "-inf", "nan", "1e100"] {
        std::fs::write(&config, format!("notes_quiet = {value}\n")).unwrap();
        s.json(&["send", &t, "delivered"]);
    }
    // A `draft_wait` line from before is ignored.
    std::fs::write(config, "draft_wait = 0\nnotes_quiet = 0\n").unwrap();
    s.json(&["send", &t, "recovered"]);
    wait_until("delivery after fixing config", || text(&s, &t).contains("recovered"));
}

#[test]
fn an_abandoned_draft_send_never_types_and_does_not_hold_up_interrupt() {
    let mut s = session();
    s.env.push(("ASM_QUIET_MS".into(), "2000".into()));
    let t = run(&s, &format!("r state=idle; {BYTES}"));
    wait_until("reported", || get(&s, &t)["reported"] == true);
    let mut person = Viewer::attach(&s, &t, 80, 24, json!({}));
    press(&s, &t, &mut person, b"\x1b[A");
    let mut sender = s.cmd().args(["send", &t, "^abandoned"]).spawn().unwrap();
    std::thread::sleep(Duration::from_millis(200)); // lets the send reach the quiet wait: nothing shows when it has
    assert!(sender.try_wait().unwrap().is_none());
    let start = Instant::now();
    s.json(&["interrupt", &t]);
    assert!(start.elapsed() < Duration::from_millis(500), "interrupt queued behind the waiting send");
    sender.kill().unwrap();
    sender.wait().unwrap();
    let mut caller = common::framed::Framed::open(&s);
    caller.send(
        0,
        assieme_core::wire::DATA,
        json!({"jsonrpc": "2.0", "id": 42, "method": "terminal.send",
            "params": {"terminal": t, "text": "^cancelled"}})
        .to_string()
        .as_bytes(),
    );
    std::thread::sleep(Duration::from_millis(100)); // lets it start waiting: nothing shows when it has
    caller.send(
        0,
        assieme_core::wire::DATA,
        json!({"jsonrpc": "2.0", "method": "$/cancelRequest", "params": {"id": 42}}).to_string().as_bytes(),
    );
    // Its reply comes only once the killed send has let go of the terminal too, so both are cancelled by then.
    let reply = loop {
        let (channel, kind, payload) = caller.read(Duration::from_secs(10)).expect("the cancelled send's reply");
        if channel == 0 && kind == assieme_core::wire::DATA {
            let reply: Value = serde_json::from_slice(&payload).unwrap();
            if reply["id"] == 42 {
                break reply;
            }
        }
    };
    assert_eq!(reply["error"]["data"]["kind"], "cancelled", "{reply}");
    person.typed(b"\r");
    // A later send goes in behind anything an abandoned one typed.
    s.json(&["send", &t, "z"]);
    shows(&s, &t, "7a");
    assert!(!text(&s, &t).contains("5e"), "abandoned send typed its first byte");
}

#[test]
fn half_closed_callers_keep_their_sends() {
    use std::io::{BufRead, BufReader, Write};
    use std::net::Shutdown;
    use std::os::unix::net::UnixStream;

    let mut s = session();
    s.env.push(("ASM_QUIET_MS".into(), "2000".into()));
    let t = run(&s, BYTES);
    let mut person = Viewer::attach(&s, &t, 80, 24, json!({}));
    for waits in [false, true] {
        if waits {
            press(&s, &t, &mut person, b"\x1b[A");
        }
        let mut caller = UnixStream::connect(s.socket()).unwrap();
        writeln!(
            caller,
            "{}",
            json!({"jsonrpc": "2.0", "id": 1, "method": "terminal.send",
            "params": {"terminal": t, "text": "z"}})
        )
        .unwrap();
        caller.shutdown(Shutdown::Write).unwrap();
        if waits {
            // lets the core see the half-close while the send still waits for quiet: nothing shows when it has
            std::thread::sleep(Duration::from_millis(300));
            person.typed(b"\r");
        }
        caller.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut reply = String::new();
        BufReader::new(caller).read_line(&mut reply).unwrap();
        let reply: Value = serde_json::from_str(&reply).unwrap();
        assert!(reply.get("error").is_none(), "{reply}");
    }
    shows(&s, &t, "7a");
}

#[test]
fn held_sends_keep_order_and_leave_interrupt_free_during_the_next_draft() {
    let s = session();
    let t = run(&s, &format!("r state=idle; {BYTES}"));
    wait_until("reported", || get(&s, &t)["reported"] == true);
    let mut person = Viewer::attach(&s, &t, 80, 24, json!({}));
    press(&s, &t, &mut person, b"draft");
    refused(&s, &[&t, "X"]);
    press(&s, &t, &mut person, b"\r\x1b[A");
    let mut first = s.cmd().args(["send", &t, "X"]).spawn().unwrap();
    std::thread::sleep(Duration::from_millis(150)); // lets the first send queue ahead: nothing shows when it has
    let mut second = s.cmd().args(["send", &t, "Y"]).spawn().unwrap();
    assert!(first.wait().unwrap().success());
    assert!(second.wait().unwrap().success());
    let output = text(&s, &t);
    assert!(output.find("58").unwrap() < output.find("59").unwrap(), "{output}");
    press(&s, &t, &mut person, b"next draft");
    refused(&s, &[&t, "Z"]);
    let start = Instant::now();
    s.json(&["interrupt", &t]);
    assert!(start.elapsed() < Duration::from_millis(500), "interrupt queued behind the refused send");
    assert!(!text(&s, &t).contains("5a"), "the refused send submitted the next draft");
}

#[test]
fn agent_clear_keys_end_the_tracked_draft() {
    let s = session();
    let t = run(&s, BYTES);
    let mut person = Viewer::attach(&s, &t, 80, 24, json!({}));
    for clear in ["ctrl+c", "ctrl+u"] {
        person.typed(b"draft");
        s.json(&["keys", &t, clear]);
        person.typed(b"\x1b[A");
        let start = Instant::now();
        s.json(&["send", &t, "x"]);
        assert!(start.elapsed() < Duration::from_secs(2), "{clear}: stale draft held send");
    }
}

#[test]
fn a_program_that_never_reads_its_input_stalls_nobody() {
    let s = session();
    // Raw mode: the terminal driver blocks writers instead of dropping input.
    let deaf = s.json(&["run", "--bg", "sh", "-c", "stty raw -echo; echo deaf; sleep 100"])["address"]
        .as_str()
        .unwrap()
        .to_string();
    shows(&s, &deaf, "deaf");
    // Far more than a terminal's input buffer holds.
    let flood = "x".repeat(256 * 1024);
    let mut conn = s.connect();
    let target = deaf.clone();
    let sender = std::thread::spawn(move || conn.call(1, "terminal.send", json!({"terminal": target, "text": flood})));
    std::thread::sleep(Duration::from_millis(300)); // lets the flood block on the full input: nothing shows when it has
    let started = Instant::now();
    let other =
        s.json(&["run", "--bg", "sh", "-c", "echo still-fine; sleep 100"])["address"].as_str().unwrap().to_string();
    shows(&s, &other, "still-fine");
    assert!(started.elapsed() < Duration::from_secs(2), "took {:?}", started.elapsed());
    s.json(&["kill", &deaf]);
    sender.join().unwrap();
}

#[test]
fn keys_follow_the_programs_keyboard_modes() {
    let s = session();
    // One byte at a time: uutils od (Ubuntu 26.04) holds its output until EOF.
    // Unquoted $c drops the padding BSD od (macOS) puts before each byte.
    let probe = "stty raw -echo; printf '\\033[?1hready\\n'; \
                 while c=$(dd bs=1 count=1 2>/dev/null | od -An -tx1) && [ -n \"$c\" ]; do printf ' %s' $c; done";
    let t = s.json(&["run", "--bg", "sh", "-c", probe])["address"].as_str().unwrap().to_string();
    shows(&s, &t, "ready");
    s.json(&["keys", &t, "up", "ctrl+c", "a", "a", "a", "a", "a", "a", "a", "a", "a", "a", "a", "a"]);
    shows(&s, &t, "1b 4f 41 03 61");
    let (code, err) = s.err(&["keys", &t, "hyper+q"]);
    assert_eq!((code, err["error"]["kind"].as_str()), (6, Some("invalid_params")));
}

#[test]
fn interrupt_reports_what_it_observed() {
    let s = session();
    let interrupt = |t: &str| s.json(&["interrupt", t, "--timeout", "1"]);
    let stops = run(&s, "stty raw -echo; r state=working; dd bs=1 count=1 >/dev/null 2>&1; r state=idle; sleep 100");
    let stubborn = run(&s, "stty raw -echo; r state=working; sleep 100");
    let quits = run(&s, "stty raw -echo; r state=working; dd bs=1 count=1 >/dev/null 2>&1; exit 0");
    for t in [&stops, &stubborn, &quits] {
        wait_until("working", || status(&s, t) == "working");
    }
    let r = interrupt(&stops);
    assert_eq!((r["outcome"].as_str(), r["key"].as_str()), (Some("stopped"), Some("esc")));
    assert_eq!(interrupt(&stubborn)["outcome"], "still_working");
    assert_eq!(interrupt(&quits)["outcome"], "exited");

    // Grok Build: Esc leaves both its turn and its question running, Ctrl+C ends them. At rest Ctrl+C would quit it.
    let grok = |state: &str| {
        let ends = "dd bs=1 count=1 2>/dev/null | od -An -tx1; r 'state=idle:app=grok'; sleep 100";
        let t = run(&s, &format!("stty raw -echo; r 'state={state}:app=grok'; {ends}"));
        wait_until(state, || status(&s, &t) == state);
        t
    };
    for (state, key, byte) in [("working", "ctrl+c", "03"), ("blocked", "ctrl+c", "03"), ("idle", "esc", "1b")] {
        let t = grok(state);
        let r = interrupt(&t);
        assert_eq!((r["outcome"].as_str(), r["key"].as_str()), (Some("stopped"), Some(key)), "{state}");
        shows(&s, &t, byte);
    }
    let asks = run(&s, "stty raw -echo; r 'state=blocked:app=grok'; sleep 100");
    wait_until("the question", || status(&s, &asks) == "blocked");
    assert_eq!(interrupt(&asks)["outcome"], "still_working", "its question is still open");

    // No status reports: a shell that gets its prompt back has stopped its job.
    let shell = s.json(&["run", "--bg", "sh", "-i"])["address"].as_str().unwrap().to_string();
    s.json(&["send", &shell, "sleep 100"]);
    wait_until("the job in front", || get(&s, &shell)["foreground"]["argv"][0] == "sleep");
    let r = interrupt(&shell);
    assert_eq!((r["outcome"].as_str(), r["key"].as_str()), (Some("stopped"), Some("ctrl+c")));
    let deaf = s.json(&["run", "--bg", "sh", "-c", "trap '' INT; echo deaf; while :; do sleep 0.1; done"])["address"]
        .as_str()
        .unwrap()
        .to_string();
    shows(&s, &deaf, "deaf"); // the trap is in place
    assert_eq!(interrupt(&deaf)["outcome"], "unknown");

    let (code, err) = s.err(&["send", &quits, "x"]);
    assert_eq!((code, err["error"]["kind"].as_str()), (11, Some("finished")));
}

/// Assieme's `deliver: next_turn` with upstream's draft protection: a batch
/// that falls due while a person types goes in only after the draft is sent,
/// and as one batch.
#[test]
fn next_turn_batch_waits_for_draft() {
    let s = session();
    let t = run(&s, &format!("r state=idle; {BYTES}"));
    wait_until("idle", || status(&s, &t) == "idle");
    let mut person = Viewer::attach(&s, &t, 80, 24, json!({}));
    person.typed(b"hey");
    let mut events = s.connect();
    events.call(1, "events.subscribe", json!({"terminal": t}));
    let mut c = s.connect();
    for (id, note) in [(2, "zz"), (3, "zy")] {
        let r = c.call(id, "terminal.send", json!({"terminal": t, "text": note, "deliver": "next_turn"}));
        assert!(r["result"]["queued"].is_u64(), "{r}");
    }
    // Due now: the batch tries to go in, and the draft holds it.
    c.call(4, "terminal.status.set", json!({"terminal": t, "state": "working", "source": "test"}));
    past_the_quiet(&s, &t);
    std::thread::sleep(Duration::from_millis(1500)); // more than one try
    // BYTES prints one byte per line: `z` is 7a.
    assert!(!text(&s, &t).contains("7a"), "typed into the unfinished draft");
    let held = get(&s, &t)["held"].clone();
    assert_eq!(held.as_array().map(Vec::len), Some(2));
    assert!(held.as_array().unwrap().iter().all(|h| h["attempts"] == 0), "text in the prompt is no failed try: {held}");
    person.typed(b"\r");
    let event = next_event(&mut events, |m| m["params"]["type"] == "delivery");
    assert_eq!(event["params"]["data"]["notes"], json!([1, 2]), "{event}");
    wait_until("both notes typed", || text(&s, &t).matches("7a").count() == 3);
}

#[test]
fn next_turn_batch_waits_across_a_core_restart() {
    let s = session();
    let t = run(&s, &format!("r state=working; {BYTES}"));
    wait_until("working", || status(&s, &t) == "working");
    let mut person = Viewer::attach(&s, &t, 80, 24, json!({}));
    press(&s, &t, &mut person, b"hey");
    let mut c = s.connect();
    let r = c.call(1, "terminal.send", json!({"terminal": t, "text": "zz", "deliver": "next_turn"}));
    assert!(r["result"]["queued"].is_u64(), "{r}");
    s.json(&["server", "restart"]);
    past_the_quiet(&s, &t);
    std::thread::sleep(Duration::from_millis(1500)); // more than one try
    assert!(!text(&s, &t).contains("7a"), "typed into the unfinished draft");
    let mut person = Viewer::attach(&s, &t, 80, 24, json!({}));
    press(&s, &t, &mut person, b"\r");
    wait_until("the note typed", || text(&s, &t).contains("7a"));
    std::thread::sleep(Duration::from_millis(1500)); // a second batch would be in by now
    assert_eq!(text(&s, &t).matches("7a").count(), 2, "one note, once");
}

#[test]
fn agent_enter_is_refused_on_a_persons_text() {
    let s = agents();
    let draft = |args: &[&str]| {
        let (code, err) = s.err(&[&["keys"], args].concat());
        assert_eq!((code, err["error"]["kind"].as_str()), (12, Some("draft")), "{args:?}: {err}");
    };
    // An agent whose prompt is read, and a program whose keys are counted.
    let mut a = agent(&s, "claude", "hint");
    let mut person = a.person(&s);
    a.typed(&s, &mut person, b"x", "one_letter");
    draft(&[&a.t, "enter"]);
    draft(&[&a.t, "down", "enter"]);
    assert_eq!(a.got(), "78");
    s.json(&["keys", &a.t, "down"]);
    a.gets("1b 5b 42");

    let t = run(&s, BYTES);
    let mut person = Viewer::attach(&s, &t, 80, 24, json!({}));
    for (clear, byte) in [("ctrl+c", "03"), ("ctrl+u", "15")] {
        press(&s, &t, &mut person, b"hey");
        draft(&[&t, "enter"]);
        assert!(!text(&s, &t).contains("0d"), "Enter submitted the person's text");
        s.json(&["keys", &t, clear]);
        shows(&s, &t, byte);
    }
    s.json(&["keys", &t, "enter"]);
    shows(&s, &t, "0d");
}

/// A Claude Code draft taller than its prompt area has no lower line, so the prompt can't be read: the keys count.
#[test]
fn agent_enter_is_refused_on_a_tall_draft() {
    let s = agents();
    let mut a = agent(&s, "claude", "hint");
    let mut person = Viewer::attach(&s, &a.t, 100, 10, json!({}));
    person.typed(b"abc");
    a.gets("61 62 63");
    let tall = format!("{}\r\n❯ a\r\n  b\r\n  c", "─".repeat(100));
    a.draw(&s, tall.as_bytes(), "idle");
    let (code, err) = s.err(&["keys", &a.t, "enter"]);
    assert_eq!((code, err["error"]["kind"].as_str()), (12, Some("draft")), "{err}");
    assert_eq!(a.got(), "61 62 63");
    a.draw(&s, tall.as_bytes(), "blocked"); // a dialog over it
    s.json(&["keys", &a.t, "enter"]);
    a.gets("61 62 63 0d");
}

#[test]
fn agent_enter_answers_a_dialog() {
    let s = agents();
    for (kind, state, keys) in [("claude", "blocked", b"x".as_slice()), ("codex", "idle", b"x\r")] {
        let mut a = agent(&s, kind, "hint");
        let mut person = a.person(&s);
        a.typed(&s, &mut person, keys, "sent");
        a.show_as(&s, "permission_dialog", state);
        let before = a.got();
        s.json(&["keys", &a.t, "enter"]);
        wait_until("Enter in the dialog", || a.got().len() > before.len());
    }
}

/// Starts `asm send` and returns what it printed once it is done.
fn sending(s: &Session, args: &[&str]) -> std::thread::JoinHandle<std::process::Output> {
    let mut cmd = s.cmd();
    cmd.args([&["send"], args].concat());
    std::thread::spawn(move || cmd.output().unwrap())
}

/// The kind of error a refused `asm send` printed; empty when it went in.
fn refusal(out: &std::process::Output) -> String {
    if out.status.success() {
        return String::new();
    }
    let error: Value = serde_json::from_slice(&out.stderr).expect("a JSON error");
    error["error"]["kind"].as_str().unwrap().into()
}

/// For fake agents: they never start to work, so a send must not watch for it.
fn agents() -> Session {
    let mut s = session();
    s.env.push(("ASM_STARTED_MS".into(), "0".into()));
    s
}

/// A send that a person's text refuses, with nothing typed.
#[track_caller]
fn refused(s: &Session, args: &[&str]) {
    let (code, err) = s.err(&[&["send"], args].concat());
    assert_eq!((code, err["error"]["kind"].as_str()), (12, Some("draft")), "{err}");
}

#[test]
fn a_send_that_meets_text_is_refused_at_once() {
    let s = agents();
    for (kind, screen) in [("claude", "one_letter"), ("codex", "blank_line_inside")] {
        let mut a = agent(&s, kind, "hint");
        let mut person = a.person(&s);
        a.typed(&s, &mut person, b"x", screen);
        let start = Instant::now();
        let (code, err) = s.err(&["--json", "send", &a.t, "hello"]);
        assert!(start.elapsed() < Duration::from_millis(500), "{kind}: refused after {:?}", start.elapsed());
        assert_eq!((code, err["error"]["kind"].as_str()), (12, Some("draft")), "{err}");
        assert_eq!(err["error"]["message"], "Not typed: a person's unsent text is in the prompt.");
        assert_eq!(err["error"]["hint"], "It can go in once they send or clear it.");
        std::thread::sleep(Duration::from_millis(700)); // past the quiet: nothing may follow
        assert_eq!(a.got(), "78", "{kind} got bytes of the message");
    }
}

#[test]
fn text_stays_held_past_the_old_limit() {
    let mut s = agents();
    s.env.push(("ASM_DRAFT_MS".into(), "300".into()));
    let mut a = agent(&s, "claude", "hint");
    let mut person = a.person(&s);
    a.typed(&s, &mut person, b"x", "one_letter");
    std::thread::sleep(Duration::from_secs(1)); // longer than the limit there was
    refused(&s, &[&a.t, "hello"]);
    assert_eq!(a.got(), "78");
}

#[test]
fn a_refused_send_blocks_no_other_sender() {
    let s = agents();
    let mut a = agent(&s, "claude", "hint");
    let mut person = a.person(&s);
    a.typed(&s, &mut person, b"x", "one_letter");
    refused(&s, &[&a.t, "ZZ"]);
    let start = Instant::now();
    s.json(&["interrupt", &a.t]);
    assert!(start.elapsed() < Duration::from_millis(500), "interrupt waited {:?}", start.elapsed());
    a.typed(&s, &mut person, b"\x15", "cleared_ctrl_u");
    let start = Instant::now();
    s.json(&["send", &a.t, "YY"]);
    assert!(start.elapsed() < Duration::from_secs(1), "the next send waited {:?}", start.elapsed());
    // `1b 5b 32 37 75` is Esc in the keyboard mode the agent asked for.
    assert_eq!(a.got(), "78 1b 5b 32 37 75 15 59 59 0d");
}

/// Two sends at once to an agent the person typed to, whose prompt is empty. It draws each paste 300 ms later and
/// clears it after Enter; after the first Enter it can put the person's own text back.
fn two_sends(text_returns: bool) -> (Vec<String>, String) {
    let s = agents();
    let mut a = agent(&s, "claude", "hint");
    let mut person = a.person(&s);
    a.typed(&s, &mut person, b"x", "one_letter");
    a.typed(&s, &mut person, b"\x7f", "cleared_ctrl_w");
    let senders = [sending(&s, &[&a.t, "ZZ"]), sending(&s, &[&a.t, "ZZ"])];
    for nth in 1..=if text_returns { 1 } else { 2 } {
        wait_until("a paste", || a.got().matches("5a 5a").count() == nth);
        std::thread::sleep(Duration::from_millis(300));
        a.show(&s, "one_letter");
        a.show_after_enter(&s, nth, Duration::from_millis(200), "sent");
    }
    if text_returns {
        std::thread::sleep(Duration::from_millis(700)); // 1 s after Enter
        a.show(&s, "one_letter");
    }
    let mut ends = senders.map(|s| refusal(&s.join().unwrap())).to_vec();
    ends.sort();
    (ends, a.got())
}

#[test]
fn two_senders_at_once_both_go_in() {
    assert_eq!(two_sends(false), (vec![String::new(), String::new()], "78 7f 5a 5a 0d 5a 5a 0d".into()));
}

#[test]
fn another_agents_paste_is_not_a_persons_text() {
    let s = agents();
    let mut a = agent(&s, "claude", "hint");
    let mut person = a.person(&s);
    a.typed(&s, &mut person, b"x\x7f", "cleared_ctrl_w");
    let first = sending(&s, &[&a.t, "YY"]);
    a.gets("59 59");
    a.show(&s, "one_letter"); // the paste, before its Enter
    let second = sending(&s, &[&a.t, "ZZ"]);
    a.show_after_enter(&s, 1, Duration::from_millis(200), "sent");
    assert_eq!([first, second].map(|s| refusal(&s.join().unwrap())), ["", ""]);
    assert_eq!(a.got(), "78 7f 59 59 0d 5a 5a 0d");
}

#[test]
fn the_next_send_waits_for_text_that_returns() {
    assert_eq!(two_sends(true), (vec![String::new(), "draft".into()], "78 7f 5a 5a 0d".into()));
}

#[test]
fn text_that_returns_after_the_persons_own_enter() {
    let s = agents();
    let mut a = agent(&s, "claude", "hint");
    let mut person = a.person(&s);
    a.typed(&s, &mut person, b"x", "one_letter");
    a.typed(&s, &mut person, b"\r", "sent");
    std::thread::sleep(Duration::from_millis(300));
    let sender = sending(&s, &[&a.t, "ZZ"]);
    std::thread::sleep(Duration::from_millis(700));
    a.show(&s, "one_letter");
    assert_eq!(refusal(&sender.join().unwrap()), "draft");
    assert_eq!(a.got(), "78 0d");
}

#[test]
fn two_lines_then_ctrl_u_is_still_text() {
    let s = agents();
    let mut a = agent(&s, "claude", "hint");
    let mut person = a.person(&s);
    a.typed(&s, &mut person, b"x", "one_letter");
    a.typed(&s, &mut person, b"\x15", "two_lines_ctrl_u");
    refused(&s, &[&a.t, "ZZ"]);
}

#[test]
fn an_editor_holds_after_the_prompt_was_read() {
    let s = agents();
    let mut a = agent(&s, "claude", "hint");
    let mut person = a.person(&s);
    a.typed(&s, &mut person, b"x", "external_editor");
    a.typed(&s, &mut person, b"\r", "external_editor");
    refused(&s, &[&a.t, "ZZ"]);
    assert_eq!(a.got(), "78 0d");
}

#[test]
fn text_put_back_without_a_key_is_text() {
    let s = agents();
    let mut a = agent(&s, "claude", "hint");
    let mut person = a.person(&s);
    a.typed(&s, &mut person, b"x", "hint");
    s.json(&["send", &a.t, "ZZ"]);
    a.show(&s, "one_letter");
    refused(&s, &[&a.t, "YY"]);
    assert_eq!(a.got(), "78 5a 5a 0d");
}

#[test]
fn an_emptied_prompt_takes_the_message() {
    let s = agents();
    for kind in ["claude", "codex"] {
        let mut a = agent(&s, kind, "hint");
        let mut person = a.person(&s);
        a.typed(&s, &mut person, b"xyz", "one_letter");
        a.typed(&s, &mut person, b"\x17", "cleared_ctrl_w");
        let start = Instant::now();
        s.json(&["send", &a.t, "ZZ"]);
        assert!(start.elapsed() < Duration::from_secs(1), "{kind}: sent after {:?}", start.elapsed());
        a.gets("17 5a 5a 0d");
    }
}

#[test]
fn nobody_typed_so_text_on_screen_does_not_hold() {
    let s = agents();
    let a = agent(&s, "claude", "one_letter");
    let _person = a.person(&s);
    s.json(&["send", &a.t, "ZZ"]);
    a.gets("5a 5a 0d");
}

#[test]
fn looking_at_a_terminal_is_not_typing() {
    let s = agents();
    let a = agent(&s, "claude", "one_letter");
    let mut person = a.person(&s);
    person.typed(b"\x1b[I\x1b[O\x1b[<0;1;1M");
    a.gets("3b 31 4d");
    s.json(&["send", &a.t, "ZZ"]);
    a.gets("5a 5a 0d");
}

#[test]
fn a_key_not_drawn_yet_counts_as_text() {
    let s = agents();
    let a = agent(&s, "claude", "hint");
    let mut person = a.person(&s);
    std::thread::sleep(Duration::from_millis(100)); // the redraw for the window's size is over
    person.typed(b"x");
    a.gets("78");
    std::thread::sleep(Duration::from_millis(700)); // past the quiet, so only the missing redraw holds it
    refused(&s, &[&a.t, "ZZ"]);
}

#[test]
fn having_typed_survives_a_killed_core() {
    let s = agents();
    let mut a = agent(&s, "claude", "hint");
    let mut person = a.person(&s);
    a.typed(&s, &mut person, b"x", "one_letter");
    let saved = s.root.join("state/assieme-core/test/terminals.json");
    wait_until("the record saved", || std::fs::read_to_string(&saved).unwrap().contains("\"typed\":true"));
    let pid = s.json(&["server", "status"])["pid"].as_i64().unwrap();
    unsafe { libc::kill(pid as i32, libc::SIGKILL) };
    wait_until("the core gone", || !pid_alive(pid));
    s.json(&["server", "start"]);
    a.show(&s, "one_letter");
    let mut person = a.person(&s);
    person.typed(b"\x1b[<0;1;1M");
    a.gets("3b 31 4d");
    refused(&s, &[&a.t, "ZZ"]);
}

#[test]
fn a_dialog_is_refused_as_blocked_not_draft() {
    let s = agents();
    for kind in ["claude", "codex"] {
        let mut a = agent(&s, kind, "hint");
        let mut person = a.person(&s);
        a.typed(&s, &mut person, b"x", "hint");
        a.show_as(&s, "permission_dialog", "blocked");
        let (code, err) = s.err(&["send", &a.t, "ZZ"]);
        assert_eq!((code, err["error"]["kind"].as_str()), (9, Some("blocked")), "{kind}: {err}");
    }
}

#[test]
fn an_old_blocked_report_does_not_open_the_prompt() {
    let s = agents();
    let mut a = agent(&s, "claude", "hint");
    let mut person = a.person(&s);
    a.typed(&s, &mut person, b"x", "hint");
    a.show_as(&s, "one_letter", "blocked");
    refused(&s, &["--force", &a.t, "ZZ"]);
    assert_eq!(a.got(), "78");
}

#[test]
fn force_at_a_dialog_still_waits_for_quiet() {
    let s = agents();
    let mut a = agent(&s, "claude", "hint");
    let mut person = a.person(&s);
    a.show_as(&s, "permission_dialog", "blocked");
    person.typed(b"\x1b[B");
    a.gets("1b 5b 42");
    let start = Instant::now();
    s.json(&["send", "--force", &a.t, "ZZ"]);
    assert!(start.elapsed() >= Duration::from_millis(400), "sent after {:?}", start.elapsed());
    a.gets("5a 5a 0d");
}

// Send now (`deliver: "set_aside"`). The recordings ask for a keyboard mode where these are Ctrl+S and Ctrl+C.
const CTRL_S: &str = "1b 5b 31 31 35 3b 35 75";
const CTRL_C: &str = "1b 5b 39 39 3b 35 75";
/// Each agent's key, its screen once the text is set aside, its screen after the message, and where the text went.
const ASIDE: [(&str, &str, &str, &str, &str); 2] =
    [("claude", CTRL_S, "ctrl_s", "one_letter", "back"), ("codex", CTRL_C, "cleared_ctrl_c", "sent", "history")];

/// Asks for `texts` to go in one after another, the person's text set aside for each, and returns the replies.
fn aside(s: &Session, t: &str, texts: &'static [&str]) -> std::thread::JoinHandle<Vec<Value>> {
    let (mut conn, t) = (s.connect(), t.to_string());
    std::thread::spawn(move || {
        let ask =
            |text: &&str| conn.call(1, "terminal.send", json!({"terminal": t, "text": text, "deliver": "set_aside"}));
        texts.iter().map(ask).collect()
    })
}

/// The reply to a refused one: its kind and its message.
fn why(replies: std::thread::JoinHandle<Vec<Value>>) -> (String, String) {
    let error = replies.join().unwrap().remove(0)["error"].take();
    let word = |v: &Value| v.as_str().unwrap_or_default().to_string();
    (word(&error["data"]["kind"]), word(&error["message"]))
}

fn cannot_clear() -> (String, String) {
    ("draft".into(), "The prompt could not be cleared.".into())
}

/// Claude Code's prompt between its ruled lines, `mark` first, with `above` in the row over them.
fn claude_prompt(above: &str, mark: char, text: &str) -> Vec<u8> {
    let rule = "─".repeat(100);
    format!("{above:>100}\r\n{rule}\r\n{mark} {text}\r\n{rule}\r\n").into_bytes()
}

#[test]
fn set_aside_clears_claude_with_ctrl_s_and_types() {
    set_aside_clears(0);
}

#[test]
fn set_aside_clears_codex_with_ctrl_c_and_types() {
    set_aside_clears(1);
}

fn set_aside_clears(which: usize) {
    let (kind, key, cleared, after, text) = ASIDE[which];
    let s = agents();
    let mut a = agent(&s, kind, "hint");
    let mut person = a.person(&s);
    a.typed(&s, &mut person, b"x", "one_letter");
    let sent = aside(&s, &a.t, &["ZZ"]);
    a.gets(key);
    a.show(&s, cleared);
    a.gets("5a 5a");
    a.show(&s, "esc_once"); // the paste
    a.show_after_enter(&s, 1, Duration::from_millis(300), after);
    let reply = sent.join().unwrap().remove(0);
    assert_eq!(reply["result"]["text"], text, "{reply}");
    assert_eq!(a.got(), format!("78 {key} 5a 5a 0d"));
}

#[test]
fn set_aside_presses_no_key_on_an_empty_prompt() {
    let s = agents();
    for (kind, ..) in ASIDE {
        let mut a = agent(&s, kind, "hint");
        let mut person = a.person(&s);
        a.typed(&s, &mut person, b"x\x7f", "cleared_ctrl_w");
        let reply = aside(&s, &a.t, &["ZZ"]).join().unwrap().remove(0);
        assert!(reply["result"].is_object() && reply["result"].get("text").is_none(), "{reply}");
        a.gets("0d");
        assert_eq!(a.got(), "78 7f 5a 5a 0d", "{kind}");
    }
}

#[test]
fn set_aside_types_no_message_if_text_stays() {
    let s = agents();
    for (kind, key, ..) in ASIDE {
        let mut a = agent(&s, kind, "hint");
        let mut person = a.person(&s);
        a.typed(&s, &mut person, b"x", "one_letter");
        assert_eq!(why(aside(&s, &a.t, &["ZZ"])), cannot_clear());
        std::thread::sleep(Duration::from_millis(500)); // nothing may follow
        assert_eq!(a.got(), format!("78 {key}"), "{kind}");
        refused(&s, &[&a.t, "ZZ"]); // and the text still counts
    }
}

#[test]
fn set_aside_holds_the_persons_keys_until_it_is_done() {
    for (kind, key, cleared, after, _) in ASIDE {
        for clears in [true, false] {
            let s = agents();
            let mut a = agent(&s, kind, "hint");
            let mut person = a.person(&s);
            a.typed(&s, &mut person, b"x", "one_letter");
            let sent = aside(&s, &a.t, &["ZZ"]);
            a.gets(key);
            person.typed(b"y");
            if clears {
                a.show(&s, cleared);
                a.show_after_enter(&s, 1, Duration::from_millis(300), after);
            }
            assert_eq!(sent.join().unwrap()[0]["result"].is_object(), clears, "{kind}");
            let want = format!("78 {key} {}79", if clears { "5a 5a 0d " } else { "" });
            a.gets(&want);
            assert_eq!(a.got(), want, "{kind}");
        }
    }
}

#[test]
fn the_second_message_waits_for_the_text_to_return() {
    let s = agents();
    let mut a = agent(&s, "claude", "hint");
    let mut person = a.person(&s);
    a.typed(&s, &mut person, b"x", "one_letter");
    let sent = aside(&s, &a.t, &["ZZ"]);
    a.gets(CTRL_S);
    a.show(&s, "ctrl_s");
    a.gets("5a 5a");
    a.show(&s, "esc_once"); // the paste: text, but not the person's
    a.show_after_enter(&s, 1, Duration::from_millis(200), "ctrl_s");
    std::thread::sleep(Duration::from_millis(600));
    assert!(!sent.is_finished(), "done before the text was back");
    a.show(&s, "one_letter");
    assert_eq!(sent.join().unwrap()[0]["result"]["text"], "back");
}

#[test]
fn set_aside_says_when_the_text_stays_away() {
    let s = agents();
    let mut a = agent(&s, "claude", "hint");
    let mut person = a.person(&s);
    a.typed(&s, &mut person, b"x", "one_letter");
    let sent = aside(&s, &a.t, &["ZZ"]);
    a.gets(CTRL_S);
    a.show(&s, "ctrl_s");
    a.show_after_enter(&s, 1, Duration::ZERO, "sent");
    assert_eq!(sent.join().unwrap()[0]["result"]["text"], "away");
}

#[test]
fn a_key_typed_during_the_first_message_is_not_joined() {
    let s = agents();
    for (kind, key, cleared, after, text) in ASIDE {
        let mut a = agent(&s, kind, "hint");
        let mut person = a.person(&s);
        a.typed(&s, &mut person, b"x", "one_letter");
        let sent = aside(&s, &a.t, &["ZZ", "YY"]);
        a.gets(key);
        a.show(&s, cleared);
        a.gets("5a 5a");
        person.typed(b"x");
        a.show_after_enter(&s, 1, Duration::from_millis(300), after);
        a.gets("0d 78");
        std::thread::sleep(Duration::from_secs(1));
        a.show(&s, "esc_once"); // only now it is drawn
        a.gets(&format!("0d 78 {key}"));
        a.show(&s, cleared);
        a.show_after_enter(&s, 2, Duration::from_millis(300), if kind == "claude" { "esc_once" } else { after });
        let replies = sent.join().unwrap();
        assert!(replies.iter().all(|r| r["result"]["text"] == text), "{kind}: {replies:?}");
        assert_eq!(a.got(), format!("78 {key} 5a 5a 0d 78 {key} 59 59 0d"), "{kind}");
    }
}

#[test]
fn the_persons_own_ctrl_s_text_is_not_joined() {
    let s = agents();
    let mut a = agent(&s, "claude", "hint");
    let mut person = a.person(&s);
    a.typed(&s, &mut person, b"x", "one_letter");
    a.typed(&s, &mut person, b"\x13", "ctrl_s");
    let sent = aside(&s, &a.t, &["ZZ", "YY"]);
    a.show_after_enter(&s, 1, Duration::from_millis(300), "sent");
    std::thread::sleep(Duration::from_millis(700));
    a.show(&s, "one_letter"); // 1 s after Enter
    a.gets(&format!("0d {CTRL_S}"));
    a.show(&s, "ctrl_s");
    a.show_after_enter(&s, 2, Duration::from_millis(300), "one_letter");
    let replies = sent.join().unwrap();
    assert!(replies[0]["result"].get("text").is_none() && replies[1]["result"]["text"] == "back", "{replies:?}");
    assert_eq!(a.got(), format!("78 13 5a 5a 0d {CTRL_S} 59 59 0d"));
}

#[test]
fn set_aside_never_replaces_text_the_person_set_aside() {
    let s = agents();
    let mut a = agent(&s, "claude", "hint");
    let mut person = a.person(&s);
    a.typed(&s, &mut person, b"a", "one_letter");
    a.typed(&s, &mut person, b"\x13", "ctrl_s");
    person.typed(b"b");
    a.gets("61 13 62");
    for above in ["draft stashed", "ctrl+y to paste deleted text · draft stashed"] {
        a.draw(&s, &claude_prompt(above, '❯', "b"), "idle");
        let refused = why(aside(&s, &a.t, &["ZZ"]));
        assert_eq!(refused, ("draft".into(), "Text is already set aside there.".into()));
        assert_eq!(a.got(), "61 13 62");
    }
    a.typed(&s, &mut person, b"\r", "one_letter"); // "b" is sent, and "a" is back
    let sent = aside(&s, &a.t, &["ZZ"]);
    a.gets(CTRL_S);
    a.show(&s, "ctrl_s");
    a.show_after_enter(&s, 2, Duration::from_millis(300), "one_letter");
    assert_eq!(sent.join().unwrap()[0]["result"]["text"], "back");
}

#[test]
fn set_aside_presses_no_key_when_a_menu_may_hide_the_sign() {
    let s = agents();
    let mut a = agent(&s, "claude", "hint");
    let mut person = a.person(&s);
    a.typed(&s, &mut person, b"x", "slash_menu_open");
    assert_eq!(why(aside(&s, &a.t, &["ZZ"])), cannot_clear());
    for (mark, text) in [('❯', "/co"), ('❯', "look at /co"), ('❯', "see @"), ('❯', "! ls"), ('!', "ls")] {
        a.draw(&s, &claude_prompt("", mark, text), "idle");
        assert_eq!(why(aside(&s, &a.t, &["ZZ"])), cannot_clear(), "{mark} {text}");
    }
    assert_eq!(a.got(), "78");
}

#[test]
fn set_aside_presses_no_key_in_shell_mode_without_text() {
    let s = agents();
    for (kind, ..) in ASIDE {
        let mut a = agent(&s, kind, "hint");
        let mut person = a.person(&s);
        a.typed(&s, &mut person, b"!", "shell_mode_empty");
        assert_eq!(why(aside(&s, &a.t, &["ZZ"])), cannot_clear());
        assert_eq!(a.got(), "21", "{kind}");
    }
}

#[test]
fn set_aside_is_refused_for_other_programs_and_dialogs() {
    let s = agents();
    let other = s.json(&["run", "--bg", "--label", "assieme.kind=zsh", "sh", "-c", BYTES]);
    let other = other["address"].as_str().unwrap();
    let mut person = Viewer::attach(&s, other, 80, 24, json!({}));
    press(&s, other, &mut person, b"x");
    assert_eq!(
        why(aside(&s, other, &["ZZ"])),
        ("draft".into(), "Not typed: a person's unsent text is in the prompt.".into())
    );
    assert_eq!(text(&s, other).split_whitespace().last(), Some("78"));
    for (kind, ..) in ASIDE {
        let mut a = agent(&s, kind, "hint");
        let mut person = a.person(&s);
        a.typed(&s, &mut person, b"x", "one_letter");
        a.show_as(&s, "permission_dialog", "blocked");
        assert_eq!(why(aside(&s, &a.t, &["ZZ"])).0, "blocked");
        assert_eq!(a.got(), "78", "{kind}");
    }
}

#[test]
fn set_aside_is_refused_while_the_person_types() {
    let s = agents();
    let mut a = agent(&s, "claude", "hint");
    let mut person = a.person(&s);
    a.typed(&s, &mut person, b"x", "one_letter");
    let sent = aside(&s, &a.t, &["ZZ"]);
    while !sent.is_finished() {
        a.typed(&s, &mut person, b"y", "one_letter"); // each key drawn: only its age keeps the prompt as it is
        std::thread::sleep(Duration::from_millis(300));
    }
    assert_eq!(why(sent).0, "draft");
    assert!(!a.got().contains(CTRL_S) && !a.got().contains("5a"), "{}", a.got());
}

#[test]
fn set_aside_goes_with_no_condition() {
    let s = agents();
    let a = agent(&s, "claude", "hint");
    for (more, value) in [("wait", json!(true)), ("force", json!(true)), ("if", json!("idle"))] {
        let mut ask = json!({"terminal": a.t, "text": "ZZ", "deliver": "set_aside"});
        ask[more] = value;
        let reply = s.connect().call(1, "terminal.send", ask);
        assert_eq!(reply["error"]["data"]["kind"], "invalid_params", "{more}: {reply}");
        assert_eq!(reply["error"]["message"], "deliver set_aside can't be combined with wait, force or if");
    }
    assert!(!s.asm(&["send", "--deliver", "set_aside", &a.t, "ZZ"]).status.success(), "offered on the command line");
    assert_eq!(a.got(), "");
}
