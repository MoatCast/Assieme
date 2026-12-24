//! Another machine, through a fake core: how it is named, checked, updated, removed, and what its team shows here.
use crate::testkit::{FakeCore, Temp, wait_until};
use assieme_brain::remote::Remotes;
use assieme_brain::runtime::Runtime;
use assieme_brain::server::{By, Call, Handlers};
use assieme_core::put;
use serde_json::{Value, json};
use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;
use std::time::Duration;

struct Mac {
    core: FakeCore,
    remotes: Arc<Remotes>,
    tmp: Temp,
}

/// A Mac whose core knows `box` (reached at `target`), where the team `shop` runs. `there` answers a brain call there.
fn mac(target: &str, there: fn(&str) -> Value) -> Mac {
    let tmp = Temp::new();
    tmp.set_env();
    let sock = tmp.0.join("core.sock");
    let machine = json!({"name": "box", "target": target, "session": "assieme", "state": "connected"});
    let labels = json!({"assieme.team": "shop", "assieme.role": "builder"});
    let core = FakeCore::start(
        &sock,
        [
            ("machine.list", json!({"machines": [machine]})),
            ("machine.add", machine.clone()),
            ("machine.connect", machine),
            ("terminal.kill", json!({})),
            ("terminal.run", json!({"address": "box/t9"})),
            ("terminal.list", json!({"terminals": [{"address": "box/t1", "state": "live", "labels": labels}]})),
        ]
        .into(),
    );
    core.answer_each("machine.exec", move |_, p| {
        let line = p["line"].as_str().unwrap_or_default();
        let method = line.split(" call ").nth(1).unwrap_or_default();
        let out = json!({"result": there(method)}).to_string();
        json!({"code": 0, "stdout": put::encode(out.as_bytes()), "stderr": "", "timed_out": false})
    });
    let remotes = Arc::new(Remotes::new(Runtime::new("assieme", Some(sock))));
    Mac { core, remotes, tmp }
}

impl Mac {
    fn ask(&self, handlers: &Handlers, method: &str, params: Value) -> Result<Value, String> {
        let h = handlers.iter().find(|h| h.0 == method).unwrap_or_else(|| panic!("{method}"));
        (h.1)(params, &Call { by: By::You }).map_err(|e| e.message)
    }

    fn machine(&self, method: &str, params: Value) -> Result<Value, String> {
        self.ask(&Remotes::handlers(self.remotes.clone()), method, params)
    }

    /// A program on this process's PATH, first.
    fn program(&self, name: &str, script: &str) {
        let bin = self.tmp.0.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join(name), format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(bin.join(name), std::fs::Permissions::from_mode(0o755)).unwrap();
        // SAFETY: nextest runs each integration test in its own process
        unsafe { std::env::set_var("PATH", format!("{}:{}", bin.display(), std::env::var("PATH").unwrap())) };
    }
}

/// The sheet's port field gives `user@host:2222`, which ssh reads as a host name: every step uses the form ssh takes,
/// so a machine added once is found again.
#[test]
fn a_port_typed_by_hand_reaches_ssh() {
    let m = mac("ssh://dev@127.0.0.1:2222", |_| json!("x"));
    let got = m.machine("remote.test", json!({"target": "dev@127.0.0.1:2222"})).unwrap();
    assert_eq!(got["name"], "box");
    assert!(m.core.calls("machine.add").is_empty(), "it is known already");
}

/// The command that removes an old key names the host as known_hosts does, with a port that is not 22.
#[test]
fn a_changed_key_is_named_as_known_hosts_names_it() {
    let m = mac("elsewhere", |_| Value::Null);
    m.core.refuse("machine.add", "unreachable", "cannot reach it: REMOTE HOST IDENTIFICATION HAS CHANGED!");
    let known = |target: &str| m.machine("remote.test", json!({"target": target})).unwrap()["known_as"].clone();
    assert_eq!(known("dev@127.0.0.1:1"), "[127.0.0.1]:1");
}

/// Update it: a connected machine with another version of Assieme gets this one; a current one is left alone.
#[test]
fn setting_up_a_connected_machine_updates_an_older_assieme() {
    for (there, updates) in
        [((|_: &str| json!("0.0.1")) as fn(&str) -> Value, 1), (|_: &str| json!(assieme_brain::remote::VERSION), 0)]
    {
        let m = mac("box", there);
        let log = m.tmp.0.join("asm.log");
        m.program("asm", &format!("echo \"$@\" >> {}\necho '{{}}'", log.display()));
        m.machine("remote.setup", json!({"target": "box"})).unwrap();
        let job = || m.machine("remote.job", json!({"target": "box"})).unwrap()["job"].clone();
        wait_until("the setup", Duration::from_secs(10), || job()["done"] == true);
        assert_eq!(job()["error"], Value::Null);
        let ran = std::fs::read_to_string(&log).unwrap_or_default();
        assert_eq!(ran.matches("machine update box").count(), updates, "{ran}");
    }
}

/// "Stop and remove the install" on a machine this Mac doesn't know: what the install copied goes, but an Assieme that
/// was there before stays, and so does an install that has finished.
#[test]
fn stopping_an_install_never_removes_an_assieme_that_was_there() {
    for (before, stopped, stays) in [(false, true, false), (true, true, true), (false, false, true)] {
        let m = mac("elsewhere", |_| Value::Null);
        let (bin, root) = (m.tmp.0.join("there/.local/bin"), m.tmp.0.display().to_string());
        let bundle = m.tmp.0.join("there/.local/share/assieme-core/active");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(&bundle).unwrap();
        if before {
            std::fs::write(bin.join("assieme-core"), "older").unwrap();
        }
        // that machine: ssh's last argument, run by a shell whose home is there
        m.program(
            "ssh",
            &format!("for a in \"$@\"; do line=$a; done\nHOME={root}/there PATH=/usr/bin:/bin exec sh -c \"$line\""),
        );
        let copy = format!("while [ ! -e {root}/go ]; do sleep 0.05; done; echo new > {}/assieme-core", bin.display());
        m.program("asm", &format!("touch {root}/copying; {copy}; echo '{{\"name\": \"new-box\"}}'"));
        m.machine("remote.setup", json!({"target": "new-box"})).unwrap();
        wait_until("the copy", Duration::from_secs(10), || m.tmp.0.join("copying").exists());
        let stop = || m.machine("remote.install_stop", json!({"target": "new-box"}));
        if stopped {
            stop().unwrap();
        }
        std::fs::write(m.tmp.0.join("go"), "").unwrap();
        let job = || m.machine("remote.job", json!({"target": "new-box"})).unwrap()["job"].clone();
        wait_until("the setup", Duration::from_secs(10), || job()["done"] == true);
        if !stopped {
            assert!(stop().is_err(), "it has finished: {}", job());
        }
        if stays {
            std::thread::sleep(Duration::from_secs(3)); // the removal looks once a second
        } else {
            wait_until("the removal", Duration::from_secs(10), || !bin.join("assieme-core").exists());
        }
        assert_eq!(bin.join("assieme-core").exists(), stays, "before: {before}, stopped: {stopped}");
        wait_until("the app bundle", Duration::from_secs(10), || bundle.exists() == stays);
    }
}

/// Remove says so when the core kept the machine, instead of answering ok.
#[test]
fn a_machine_that_was_not_removed_is_an_error() {
    let m = mac("box", |_| Value::Null);
    m.core.refuse("machine.rm", "machine_unknown", "unknown machine \"bax\"");
    assert!(m.machine("remote.forget", json!({"machine": "bax"})).unwrap_err().contains("bax"));
    m.core.answer("machine.rm", json!({"removed": "box"}));
    assert_eq!(m.machine("remote.forget", json!({"machine": "box"})).unwrap()["ok"], true);
}

fn wrapped(m: &Mac, name: &'static str) -> Handlers {
    Remotes::wrap(m.remotes.clone(), vec![(name, Box::new(|_, _| Ok(json!([]))))])
}

/// A preview on another machine is listed here, at an address on this Mac that reaches it, once that address answers.
#[test]
fn a_preview_there_opens_at_an_address_here() {
    let m = mac(
        "box",
        |_| json!([{"team": "shop", "role": "builder", "state": "running", "url": "http://localhost:5173", "port": 5173}]),
    );
    let log = m.tmp.0.join("ssh.log");
    // stands in for ssh: listens on the -L port until it is stopped
    let script = format!(
        "echo \"$@\" >> {}\nfor a in \"$@\"; do case $a in 127.0.0.1:*) p=${{a#*:}}; p=${{p%%:*}};; esac; done\nexec nc -lk 127.0.0.1 $p",
        log.display()
    );
    m.program("fake-ssh", &script);
    // SAFETY: as in `program`
    unsafe { std::env::set_var("ASM_SSH", m.tmp.0.join("bin/fake-ssh")) };
    let list = wrapped(&m, "preview.list");
    let row = || m.ask(&list, "preview.list", json!({})).unwrap()[0].clone();
    let first = row();
    assert_eq!((&first["machine"], &first["role"]), (&json!("box"), &json!("builder")));
    wait_until("the forwarded port", Duration::from_secs(10), || row()["state"] == "running");
    let r = row();
    let port = r["port"].as_u64().unwrap();
    assert_eq!(r["url"], format!("http://localhost:{port}"));
    assert!(std::net::TcpStream::connect(("127.0.0.1", port as u16)).is_ok());
    let ran = std::fs::read_to_string(&log).unwrap();
    assert_eq!(ran.lines().count(), 1, "one connection, kept: {ran}");
    assert!(ran.contains(&format!("127.0.0.1:{port}:localhost:5173 box")), "{ran}");
}

/// A connection that can't be made says why, once, instead of starting for ever.
#[test]
fn a_preview_there_that_cannot_be_reached_says_why() {
    let m = mac("box", |_| json!([{"team": "shop", "role": "builder", "state": "running", "port": 5173}]));
    m.program("fake-ssh", "echo 'Permission denied (publickey).' >&2; exit 255");
    // SAFETY: as in `program`
    unsafe { std::env::set_var("ASM_SSH", m.tmp.0.join("bin/fake-ssh")) };
    let list = wrapped(&m, "preview.list");
    let row = || m.ask(&list, "preview.list", json!({})).unwrap()[0].clone();
    wait_until("the refusal", Duration::from_secs(10), || row()["state"] == "failed");
    assert!(row()["output"].as_str().unwrap().contains("Permission denied"));
}

/// The claim check of a team there is chosen and answered there, and says which machine it is about.
#[test]
fn a_claim_check_there_names_its_machine() {
    let m = mac("box", |_| json!({"sources": []}));
    let sources = wrapped(&m, "reviewer.sources");
    assert_eq!(m.ask(&sources, "reviewer.sources", json!({"team": "shop"})).unwrap()["machine"], "box");
}

/// The service itself sends them there, as the test above does; without a team there they are about this Mac.
#[test]
fn a_team_there_has_its_claims_checked_there() {
    let m = mac("box", |method| json!({"there": method}));
    // SAFETY: as in `program`
    unsafe { std::env::set_var("ASSIEME_ASM_SOCKET", m.tmp.0.join("core.sock")) };
    let (methods, _, _) = assieme_brain::wiring::brain();
    let ask = |method: &str, params: Value| {
        let request = json!({"id": 1, "method": method, "params": params});
        methods.reply_trusted(request.to_string().as_bytes())["result"].clone()
    };
    let claude = json!({"kind": "claude"});
    for (method, params) in [
        ("reviewer.sources", json!({"team": "shop"})),
        ("reviewer.status", json!({"team": "shop"})),
        ("reviewer.choose", json!({"team": "shop", "source": claude})),
        ("reviewer.pair", json!({"machine": "box", "address": "192.0.2.1:1234", "key": "k"})),
        ("reviewer.note", json!({"team": "shop", "role": "builder", "tip": "abc"})),
    ] {
        assert_eq!(ask(method, params), json!({"there": method, "machine": "box"}));
    }
    let here = ask("reviewer.status", json!({}));
    assert!(here["source"] != claude && here["machine"].is_null(), "{here}");
}

/// A machine that can't be reached: its team's findings show as they were last read.
#[test]
fn a_teams_findings_there_stay_while_its_machine_is_away() {
    let m = mac("box", |_| json!({"findings": [{"id": 1, "address": "t1"}], "files_changed": null}));
    let list = wrapped(&m, "findings.list");
    let ask = || m.ask(&list, "findings.list", json!({"team": "shop"})).unwrap();
    assert_eq!(ask()["findings"], json!([{"id": 1, "address": "box/t1"}]));
    m.core.refuse("machine.exec", "unreachable", "cannot reach it");
    let last = ask();
    assert_eq!((&last["findings"][0]["id"], last["unreachable"].is_object()), (&json!(1), true), "{last}");
}

/// Its machine answers with an error: that error shows, not findings read before as if the machine were away.
#[test]
fn an_error_from_there_is_not_a_lost_connection() {
    let m = mac("box", |_| json!({"findings": []}));
    let list = wrapped(&m, "findings.list");
    let ask = || m.ask(&list, "findings.list", json!({"team": "shop"}));
    ask().unwrap();
    let says = |error: Value| {
        let out = json!({"jsonrpc": "2.0", "id": 1, "error": error}).to_string();
        let reply = json!({"code": 0, "stdout": put::encode(out.as_bytes()), "stderr": "", "timed_out": false});
        m.core.answer_each("machine.exec", move |_, _| reply.clone());
    };
    says(json!({"code": -32000, "message": "No team named shop."}));
    assert_eq!(ask().unwrap_err(), "No team named shop.");
    says(json!({"message": "Assieme isn't running on this machine."}));
    assert!(ask().unwrap()["unreachable"].is_object(), "no service there answered");
}

/// The same for a list over every machine: rows read before show only while their machine is away.
#[test]
fn a_list_leaves_out_a_machine_that_answers_with_an_error() {
    let m = mac("box", |_| json!([{"team": "shop", "role": "builder"}]));
    let list = wrapped(&m, "review.waiting");
    let rows = || m.ask(&list, "review.waiting", json!({})).unwrap().as_array().unwrap().len();
    assert_eq!(rows(), 1);
    let says = |error: Value| {
        let out = json!({"jsonrpc": "2.0", "id": 1, "error": error}).to_string();
        let reply = json!({"code": 0, "stdout": put::encode(out.as_bytes()), "stderr": "", "timed_out": false});
        m.core.answer_each("machine.exec", move |_, _| reply.clone());
    };
    says(json!({"message": "Assieme isn't running on this machine."}));
    assert_eq!(rows(), 1, "no service there answered");
    says(json!({"code": -32000, "message": "Couldn't read the branches."}));
    assert_eq!(rows(), 0);
}

/// Only an address, a terminal or an undo id names a machine: a path or a sentence that begins like one stays here,
/// and goes to a machine as it was written.
#[test]
fn text_is_never_read_as_a_machine() {
    let m = mac("box", |_| json!("there"));
    let ask = |method: &'static str, params: Value| {
        let table = Remotes::wrap(m.remotes.clone(), vec![(method, Box::new(|_, _| Ok(json!("here"))))]);
        m.ask(&table, method, params).unwrap()
    };
    for (method, params) in [
        ("project.check", json!({"path": "box/site"})),
        ("team.message", json!({"text": "box/web is broken"})),
        ("draft.take", json!({"id": "box/1"})),
    ] {
        assert_eq!(ask(method, params), "here", "{method}");
    }
    assert!(m.core.calls("machine.exec").is_empty());
    for (method, params) in [
        ("terminal.has_files", json!({"terminal": "box/t1"})),
        ("review.undo", json!({"id": "box/ab12"})),
        ("board.add", json!({"team": "shop", "title": "box/web is broken"})),
    ] {
        assert_eq!(ask(method, params), "there", "{method}");
    }
    let sent: Vec<Value> = m
        .core
        .calls("machine.exec")
        .iter()
        .map(|p| serde_json::from_slice(&put::decode(p["input"].as_str().unwrap()).unwrap()).unwrap())
        .collect();
    let want =
        [json!({"terminal": "t1"}), json!({"id": "ab12"}), json!({"team": "shop", "title": "box/web is broken"})];
    assert_eq!(sent, want);
}

/// The tools an agent calls act for that agent, on this Mac: no parameter it sends takes them to another machine.
#[test]
fn an_agents_own_calls_stay_here() {
    let m = mac("box", |_| json!("there"));
    for method in assieme_brain::bridge::METHODS {
        let table = Remotes::wrap(m.remotes.clone(), vec![(method, Box::new(|_, _| Ok(json!("here"))))]);
        let params = json!({"address": "t1", "machine": "box", "team": "shop", "to": "box/t1", "text": "box/web"});
        assert_eq!(m.ask(&table, method, params).unwrap(), "here", "{method}");
    }
    assert!(m.core.calls("machine.exec").is_empty());
}

/// New team on another machine lists the repositories of that machine.
#[test]
fn the_repositories_are_those_of_the_chosen_machine() {
    let m = mac("box", |method| json!([method]));
    // SAFETY: as in `program`
    unsafe { std::env::set_var("ASSIEME_ASM_SOCKET", m.tmp.0.join("core.sock")) };
    let (methods, _, _) = assieme_brain::wiring::brain();
    let ask = |params: Value| {
        let request = json!({"id": 1, "method": "remote.repos", "params": params});
        methods.reply_trusted(request.to_string().as_bytes())["result"].clone()
    };
    assert_eq!(ask(json!({"machine": "box"})), json!(["remote.repos"]));
    assert_eq!(ask(json!({})), json!([]), "this Mac's own");
}

/// The fixes and the daily limit chosen here also hold for a team there; what is the same already is not sent.
#[test]
fn a_machine_gets_the_settings_that_act_on_its_teams() {
    let m = mac("box", |method| match method {
        "settings.get" => json!({"fixes": {"nudge": "auto", "compact": "auto", "tell": "auto", "quiet": "auto"},
            "thresholds": {"quiet_minutes": 10, "memory_full": 0.75}, "defaults": {"model": "opus"}}),
        _ => json!({}),
    });
    let labels = json!({"assieme.service": "brain"});
    m.core.answer("terminal.list", json!({"terminals": [{"address": "box/t2", "state": "live", "labels": labels}]}));
    let state = std::path::PathBuf::from(std::env::var("XDG_STATE_HOME").unwrap()).join("assieme");
    std::fs::create_dir_all(&state).unwrap();
    std::fs::write(state.join("remote.json"), json!({"set_up": ["box"]}).to_string()).unwrap();
    let remotes = Remotes::new(Runtime::new("assieme", Some(m.tmp.0.join("core.sock"))));
    assieme_brain::settings::set_value("fixes.nudge", &json!("off"), None).unwrap();
    assieme_brain::settings::set_value("defaults", &json!({"daily_limit": 2_000_000}), None).unwrap();
    let sent = || -> Vec<Value> {
        let calls = m.core.calls("machine.exec");
        let set = calls.iter().filter(|c| c["line"].as_str().is_some_and(|l| l.contains("settings.set")));
        set.map(|c| serde_json::from_slice(&put::decode(c["input"].as_str().unwrap()).unwrap()).unwrap()).collect()
    };
    remotes.tick(true);
    wait_until("the settings", Duration::from_secs(5), || sent().len() == 2);
    assert_eq!(
        sent(),
        [
            json!({"key": "fixes.nudge", "value": "off"}),
            json!({"key": "defaults", "value": {"model": "opus", "daily_limit": 2_000_000}})
        ]
    );
    std::thread::sleep(Duration::from_millis(200));
    remotes.tick(true);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(sent().len(), 2, "sent once");
}
