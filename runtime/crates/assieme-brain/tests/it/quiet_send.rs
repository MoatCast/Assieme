//! Quiet send end to end with a fake `asm`: a note on a quiet pair is held, an urgent one and a `--now` one go through,
//! and the deliverer sends the held notes as one batch once the receiver is busy. Then the stand-in and a person's unsent
//! text: the real `asm send` is refused with `DRAFT_EXIT`. Each test sets the environment.
use crate::testkit;
use assieme_brain::{quiet, status::Agent};
use assieme_core::input::{DRAFT, DRAFT_EXIT};
use serde_json::{Value, json};
use std::path::PathBuf;

#[test]
fn quiet_notes_are_held_then_delivered_as_one_batch() {
    let t = testkit::Temp::new();
    let dir = std::fs::canonicalize(&t.0).unwrap();
    let (bin, from, to, calls) = (dir.join("bin"), dir.join("from"), dir.join("to"), dir.join("calls"));
    [&bin, &from, &to].iter().for_each(|d| std::fs::create_dir_all(d).unwrap());
    let asm = bin.join("asm");
    std::fs::write(
        &asm,
        format!(
            "#!/bin/sh\necho \"$@\" >> {}\n[ \"$1\" = get ] && echo '{{\"cwd\": \"{}\"}}'\nexit 0\n",
            calls.display(),
            to.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&asm, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    unsafe {
        std::env::set_var("PATH", format!("{}:/usr/bin:/bin", bin.display()));
        std::env::set_var("XDG_STATE_HOME", dir.join("state"));
    }
    let shim = |words: &[&str]| {
        quiet::shim_main(&words.iter().map(|w| w.to_string()).collect::<Vec<_>>(), from.to_str(), None)
    };
    let log = || std::fs::read_to_string(&calls).unwrap_or_default();
    let agent = |state: &str| Agent { cwd: to.to_str().map(String::from), state: state.into(), ..Agent::default() };
    quiet::set_pair(from.to_str().unwrap(), to.to_str().unwrap(), "pair", true);

    assert_eq!(shim(&["send", "peer", "no loop running"]), 0);
    assert!(log().contains("send peer no loop running"), "with nobody to deliver, a note goes now");
    assert!(quiet::deliver(&[agent("idle")], None, None, None).is_empty()); // starts the heartbeat

    for note in ["first note", "second note"] {
        assert_eq!(shim(&["send", "peer", note]), 0);
    }
    assert_eq!(quiet::held().values().map(Vec::len).sum::<usize>(), 2);
    assert!(!log().contains("first note"), "held, not sent");
    shim(&["send", "peer", "is it done?"]);
    shim(&["send", "--now", "peer", "right away"]);
    assert!(log().contains("send peer is it done?") && log().contains("send peer right away"));

    assert!(quiet::deliver(&[agent("idle")], None, None, None).is_empty(), "an idle receiver waits");
    let sent = quiet::deliver(&[agent("working")], None, None, None);
    assert_eq!(sent, [serde_json::json!(["peer", 2, "busy"])]);
    assert!(log().contains("2 quiet notes held") && log().contains("second note") && quiet::held().is_empty());
}

/// An agent's `asm`: a stand-in in front of a fake `asm` whose `get` prints `<target>.json` and whose `send` prints and
/// exits as told.
struct StandIn {
    _t: testkit::Temp,
    dir: PathBuf,
}

/// The exit code of the stand-in, and what it printed.
type Said = (i32, String, String);

impl StandIn {
    /// Run by `builder-1` in t3. `planner` in t7 has a person's text in its prompt, and Assieme runs.
    fn new() -> StandIn {
        let t = testkit::Temp::new();
        t.set_env();
        let dir = std::fs::canonicalize(&t.0).unwrap();
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        let asm = format!(
            "#!/bin/sh\ncd {}\necho \"$@\" >> calls\ncase $1 in\nget) cat \"$2.json\" ;;\n\
             send) cat out; cat err >&2; exit $(cat code) ;;\nesac\n",
            dir.display()
        );
        std::fs::write(dir.join("bin/asm"), asm).unwrap();
        std::fs::set_permissions(dir.join("bin/asm"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let w = StandIn { _t: t, dir };
        w.terminal("t3", "builder-1", "working");
        w.terminal("t7", "planner", "idle");
        w.answer("", &refusal(), DRAFT_EXIT);
        quiet::deliver(&[], None, None, None); // starts the heartbeat
        w
    }

    fn terminal(&self, address: &str, role: &str, state: &str) {
        let info = json!({"address": address, "state": "live", "status": {"state": state}, "cwd": "/w/shop",
                          "created_ms": 1000, "labels": {"assieme.team": "shop", "assieme.role": role}});
        std::fs::write(self.dir.join(format!("{address}.json")), info.to_string()).unwrap();
    }

    fn answer(&self, out: &str, err: &str, code: i32) {
        for (name, text) in [("out", out), ("err", err), ("code", &code.to_string())] {
            std::fs::write(self.dir.join(name), text).unwrap();
        }
    }

    /// `asm send <words>`, in a process of its own: what it prints is what the agent reads.
    fn send(&self, words: &[&str]) -> Said {
        let got = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "quiet_send::the_stand_in_itself", "--nocapture"])
            .env("STAND_IN", json!([&["send"], words].concat()).to_string())
            .env("PATH", format!("{}:/usr/bin:/bin", self.dir.join("bin").display()))
            .env("ASM_SESSION", "assieme")
            .env("ASM_SOCKET", "/s/asm.sock")
            .env("ASM_TERMINAL_ID", "t3")
            .env_remove("ASM_TERMINAL_SOCKET")
            .output()
            .unwrap();
        let text = |b: Vec<u8>| String::from_utf8(b).unwrap();
        (got.status.code().unwrap(), text(got.stdout), text(got.stderr))
    }

    /// Each `asm send` the stand-in ran since the last look.
    fn sends(&self) -> Vec<String> {
        let calls = std::fs::read_to_string(self.dir.join("calls")).unwrap_or_default();
        let _ = std::fs::remove_file(self.dir.join("calls"));
        calls.lines().filter(|l| l.starts_with("send ")).map(String::from).collect()
    }
}

/// How the real `asm send` says it.
fn refusal() -> String {
    format!("{}\n", json!({"error": {"kind": "draft", "message": DRAFT, "hint": ""}}))
}

fn held() -> Vec<Value> {
    quiet::draft_notes("assieme", "t7")
}

/// What the sender of a held message reads.
fn is_held((code, out, err): &Said) {
    let said: Value = serde_json::from_str(&out[out.find('{').expect("says it is held")..]).unwrap();
    let line =
        "Held: a person is typing to `planner`. It goes in when they send or clear their text. Don't send it again.";
    assert_eq!((*code, said, err.as_str()), (0, json!({"held": true, "for": "t7", "note": line}), ""));
}

/// Not a test: the process that [`StandIn::send`] starts.
#[test]
fn the_stand_in_itself() {
    if let Ok(words) = std::env::var("STAND_IN") {
        std::process::exit(quiet::shim_main(&serde_json::from_str::<Vec<String>>(&words).unwrap(), None, None));
    }
}

#[test]
fn the_stand_in_holds_a_refused_send() {
    for option in [None, Some("--now"), Some("--force")] {
        let w = StandIn::new();
        let words: Vec<&str> = option.into_iter().chain(["t7", "Tests pass"]).collect();
        is_held(&w.send(&words));
        assert_eq!(w.sends().len(), 1);
        let held = held();
        assert_eq!(held.len(), 1);
        let want = json!({"from": "builder-1", "caller": "t3", "to": "t7", "to_cwd": "/w/shop", "created_ms": 1000,
                          "team": "shop", "role": "planner", "text": "Tests pass", "socket": "/s/asm.sock"});
        for (k, v) in want.as_object().unwrap() {
            assert_eq!(&held[0][k], v, "{k}");
        }
    }
}

#[test]
fn a_terminal_without_a_role_sends_no_tag() {
    let w = StandIn::new();
    w.terminal("t3", "", "idle");
    is_held(&w.send(&["t7", "Tests pass"]));
    assert_eq!((&held()[0]["caller"], &held()[0]["text"]), (&Value::Null, &json!("Tests pass")));
}

#[test]
fn the_stand_in_refuses_if_and_wait() {
    for option in [&["--if", "idle"][..], &["--if=idle"], &["--wait"]] {
        let w = StandIn::new();
        let (code, _, err) = w.send(&[option, &["t7", "Tests pass"]].concat());
        assert_eq!((code, err), (DRAFT_EXIT, refusal()), "{option:?}");
        assert!(held().is_empty(), "{option:?}");
    }
}

#[test]
fn the_stand_in_reads_options_as_asm_does() {
    for option in [&["--timeout", "5"][..], &["--timeout=5"], &["--json"]] {
        let w = StandIn::new();
        is_held(&w.send(&[option, &["t7", "Tests pass"]].concat()));
        assert_eq!((held().len(), &held()[0]["text"]), (1, &json!("Tests pass")), "{option:?}");
    }
    let w = StandIn::new();
    w.answer("", "usage", 2);
    assert_eq!(w.send(&["t7"]).0, 2, "asm says what is wrong");
    assert_eq!(w.sends(), ["send t7"]);
}

#[test]
fn a_next_turn_send_goes_to_the_core() {
    let w = StandIn::new();
    quiet::set_pair(std::env::current_dir().unwrap().to_str().unwrap(), "/w/shop", "pair", true);
    is_held(&w.send(&["--now", "t7", "first"]));
    w.answer("{\"queued\": 4}\n", "", 0);
    w.sends();
    for option in [&["--deliver", "next_turn"][..], &["--deliver=next_turn"]] {
        let (code, out, _) = w.send(&[option, &["t7", "later"]].concat());
        assert!(code == 0 && out.contains("queued"), "{out}");
        assert_eq!(w.sends().len(), 1, "{option:?}");
    }
    assert_eq!(quiet::held().values().map(Vec::len).sum::<usize>(), 1, "only the first");
}

#[test]
fn the_stand_in_refuses_without_a_brain() {
    let w = StandIn::new();
    std::fs::remove_file(quiet::path(&["deliverer.alive"])).unwrap();
    let (code, _, err) = w.send(&["t7", "Tests pass"]);
    assert_eq!((code, err), (DRAFT_EXIT, format!("{}Not held: Assieme is not running.\n", refusal())));
    assert!(held().is_empty());
}

#[test]
fn a_message_the_stand_in_cannot_keep_is_an_error() {
    let w = StandIn::new();
    std::fs::create_dir_all(quiet::path(&["held.json"]).with_extension("tmp")).unwrap(); // in the way of the write
    let (code, _, err) = w.send(&["t7", "Tests pass"]);
    assert_eq!(code, DRAFT_EXIT);
    assert!(err.starts_with(&refusal()) && err.contains("Not held: "), "{err}");
}

#[test]
fn the_stand_in_passes_other_errors_through() {
    let w = StandIn::new();
    w.answer("", "t7 is blocked (permission)\n", 9);
    let (code, _, err) = w.send(&["t7", "Tests pass"]);
    assert_eq!((code, err.as_str()), (9, "t7 is blocked (permission)\n"));
    assert!(held().is_empty());
}

#[test]
fn the_stand_in_queues_behind_a_held_message() {
    let w = StandIn::new();
    is_held(&w.send(&["t7", "first"]));
    w.answer("", "", 0);
    w.sends();
    is_held(&w.send(&["t7", "second"]));
    assert_eq!(w.sends(), Vec::<String>::new(), "went before the first");
    assert_eq!(held().iter().map(|n| n["text"].as_str().unwrap()).collect::<Vec<_>>(), ["first", "second"]);
}

#[test]
fn a_forced_answer_to_a_dialog_does_not_queue() {
    let w = StandIn::new();
    is_held(&w.send(&["t7", "first"]));
    w.terminal("t7", "planner", "blocked");
    w.answer("", "", 0);
    w.sends();
    assert_eq!(w.send(&["--force", "t7", "1"]).0, 0);
    assert_eq!(w.sends(), ["send --force t7 1"]);
    assert_eq!(held().len(), 1);
}
