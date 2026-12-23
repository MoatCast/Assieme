// Changed by Assieme: renamed and adapted from herdr-core v0.1.19; see NOTICE.
use super::*;
use crate::events::{Filter, Sink};
use crate::paths::Paths;
use std::sync::atomic::AtomicBool;

#[tokio::test]
async fn removing_or_replacing_a_machine_drops_its_status_poll() {
    for replacement in [false, true] {
        let root = std::path::PathBuf::from(format!("/var/tmp/asm-poll-{}", crate::platform::random_hex()));
        let paths = Paths {
            socket: root.join("core.sock"),
            holder_socket: root.join("holder.sock"),
            state: root.clone(),
            config: root.join("config.toml"),
        };
        paths.create_dirs().unwrap();
        let core = Core::start(paths, crate::api::CoreInfo { id: "here".into(), name: "here".into() }).unwrap();
        let machine: Machine = serde_json::from_value(json!({
            "name": "away", "target": "away", "id": "away", "host": "away",
            "version": "test", "session": null
        }))
        .unwrap();
        core.lock().machines.push(machine.clone());
        let mut child = tokio::process::Command::new("cat")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let dialed = crate::machines::Dialed {
            stdin: child.stdin.take().unwrap(),
            stdout: tokio::io::BufReader::new(child.stdout.take().unwrap()),
            stderr: child.stderr.take().unwrap(),
            child,
            hello: json!({}),
        };
        let owner = core.clone();
        let task = tokio::spawn(async move { hold(&owner, &machine, dialed).await });
        core.lock().line_tasks.insert("away".into(), task.abort_handle());
        let line = tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                if let Some(LineState::Connected(line)) = core.lock().lines.get("away")
                    && !lock(&line.pending).is_empty()
                {
                    break line.clone();
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        let weak = Arc::downgrade(&line);
        drop(line);
        {
            let mut st = core.lock();
            forget(&core, &mut st, "away");
            if replacement {
                st.lines.insert("away".into(), LineState::Connecting);
            } else {
                st.machines.clear();
            }
        }
        assert!(task.await.unwrap_err().is_cancelled());
        tokio::time::timeout(Duration::from_secs(1), async {
            while weak.upgrade().is_some() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("removed line is still retained by a detached poll");
        drop(core);
        let _ = std::fs::remove_dir_all(root);
    }
}

#[tokio::test]
async fn a_send_on_an_already_closed_line_fails_without_waiting() {
    for writer_gone in [false, true] {
        let (frames, mut rx) = mpsc::unbounded_channel();
        let line = Line::new(frames, &json!({}));
        if writer_gone {
            rx.close();
        } else {
            line.close(); // The writer may not have finished shutting down yet.
        }
        let sent = tokio::time::timeout(
            Duration::from_millis(200),
            line.call("away", "terminal.send", json!({"terminal": "t1", "text": "hi"}), Duration::from_secs(30)),
        )
        .await
        .expect("a closed transport must not hold a send");
        assert!(sent.unwrap_err().message.contains("lost the line"));
        assert!(lock(&line.pending).is_empty());
    }
}

#[test]
fn automatic_input_requires_support_at_every_hop() {
    for features in [json!([]), json!(["automatic_input"])] {
        let (frames, _rx) = mpsc::unbounded_channel();
        let line = Line::new(frames, &json!({"features": features}));
        for reply in [json!({}), json!({"automatic_input": false}), json!({"automatic_input": true})] {
            assert_eq!(
                automatic_input(&line, &reply),
                !features.as_array().unwrap().is_empty() && reply["automatic_input"] == true
            );
        }
    }
}

#[tokio::test]
async fn automatic_input_survives_relays_but_not_a_capability_downgrade() {
    for (feature, confirmed) in [(false, true), (true, false), (true, true)] {
        let root = crate::test_tmp().join(format!(
            "asm-automatic-relay-{}-{}",
            std::process::id(),
            crate::platform::random_hex()
        ));
        let paths = Paths {
            socket: root.join("core.sock"),
            holder_socket: root.join("holder.sock"),
            state: root.clone(),
            config: root.join("config.toml"),
        };
        paths.create_dirs().unwrap();
        let core = Core::start(paths, crate::api::CoreInfo { id: "here".into(), name: "here".into() }).unwrap();
        let machine = Machine {
            name: "away".into(),
            target: "away".into(),
            via: false,
            temporary: false,
            session: None,
            id: "remote".into(),
            host: "away".into(),
            version: "test".into(),
            keeps_running_after_logout: None,
            logout_linger_user: None,
        };
        let conn = Arc::new(Conn::default());
        conn.with(|out| out.open(7));
        let (old_frames, mut old_rx) = mpsc::unbounded_channel();
        core.lock().relayed.insert(
            (conn_key(&conn), 7),
            Relayed {
                automatic_input: true,
                line: Line::new(old_frames, &json!({"features": ["automatic_input"]})),
                there: 9,
                conn: conn.clone(),
                machine: machine.id.clone(),
                params: json!({"terminal": "t1"}),
                active_at: std::time::Instant::now(),
            },
        );
        assert!(relay_in(&core, &conn, 7, wire::AUTOMATIC_INPUT, b"\x1b"));
        let frame = old_rx.recv().await.unwrap();
        assert_eq!(frame, wire::encode(9, wire::AUTOMATIC_INPUT, b"\x1b"));
        let (frames, mut rx) = mpsc::unbounded_channel();
        let line = Line::new(frames, &json!({"features": if feature { vec!["automatic_input"] } else { vec![] }}));
        let task = tokio::spawn(reattach(core.clone(), machine, line.clone()));
        let request = rx.recv().await.unwrap();
        let request: Value = serde_json::from_slice(&request[wire::HEADER..]).unwrap();
        line.take_reply(json!({"id": request["id"], "result": {"channel": 10, "automatic_input": confirmed}}));
        task.await.unwrap();
        if feature && confirmed {
            assert!(core.lock().relayed.contains_key(&(conn_key(&conn), 7)));
            assert!(relay_in(&core, &conn, 7, wire::AUTOMATIC_INPUT, b"[48;24;80t"));
            assert_eq!(rx.recv().await.unwrap(), wire::encode(10, wire::AUTOMATIC_INPUT, b"[48;24;80t"));
        } else {
            assert!(!core.lock().relayed.contains_key(&(conn_key(&conn), 7)));
            assert!(!lock(&line.streams).contains_key(&10));
            assert_eq!(rx.recv().await.unwrap(), wire::encode(10, wire::CLOSE, b""));
            let close = conn.outbox().next_frame().unwrap();
            assert_eq!(close[4], wire::CLOSE);
        }
        drop(core);
        let _ = std::fs::remove_dir_all(root);
    }
}

#[tokio::test]
async fn reconnect_rejects_downgrade_before_mapping_fallback_data() {
    for stalled in [false, true] {
        // The immediate relay is capable, but its deeper path has downgraded.
        let (frames, mut rx) = mpsc::unbounded_channel();
        let line = Line::new(frames, &json!({"features": ["resize_notifications"]}));
        let conn = Arc::new(Conn::default());
        conn.with(|out| {
            out.open(7);
            if stalled {
                out.data(7, &vec![120; wire::WINDOW]);
                while out.next_frame().is_some() {}
            }
        });
        let calling = line.clone();
        let sink = conn.clone();
        let task = tokio::spawn(async move {
            calling
                .call_into(
                    "relay",
                    "terminal.attach",
                    json!({"observe": true, "resumed": true, "resize_notifications": true}),
                    Some(((sink, 7), true)),
                    Duration::from_secs(1),
                )
                .await
        });
        let request = rx.recv().await.unwrap();
        let request: Value = serde_json::from_slice(&request[wire::HEADER..]).unwrap();
        line.take_reply(json!({"id": request["id"], "result": {"channel": 9, "resize_notifications": false}}));
        // Model buffered DATA consumed before the awakened caller can run.
        if let Some(Stream { sink: (sink, here), .. }) = lock(&line.streams).get(&9) {
            sink.with(|out| {
                out.data(*here, b"unsupported fallback paint");
            });
        }
        assert!(task.await.unwrap().is_err(), "downgraded reattach must be rejected");
        conn.with(|out| {
            assert_eq!(out.queued(7), 0, "rejected fallback DATA must not enter the downstream queue");
            out.close(7, b"");
            let frame = out.next_frame().expect("CLOSE must not wait for credit");
            assert_eq!(wire::decode_header(frame[..wire::HEADER].try_into().unwrap()).unwrap().1, wire::CLOSE);
            assert!(out.next_frame().is_none());
        });
        assert!(!lock(&line.streams).contains_key(&9), "rejected stream must never be mapped");
    }
}

#[tokio::test]
async fn failed_reattach_drains_pending_data_before_close() {
    let root =
        crate::test_tmp().join(format!("asm-reattach-drain-{}-{}", std::process::id(), crate::platform::random_hex()));
    let paths = Paths {
        socket: root.join("core.sock"),
        holder_socket: root.join("holder.sock"),
        state: root.clone(),
        config: root.join("config.toml"),
    };
    paths.create_dirs().unwrap();
    let core = Core::start(paths, crate::api::CoreInfo { id: "here".into(), name: "here".into() }).unwrap();
    let machine = Machine {
        name: "away".into(),
        target: "away".into(),
        via: false,
        temporary: false,
        session: None,
        id: "remote".into(),
        host: "away".into(),
        version: "test".into(),
        keeps_running_after_logout: None,
        logout_linger_user: None,
    };
    let conn = Arc::new(Conn::default());
    conn.with(|out| {
        out.open(7);
        assert!(out.data(7, &vec![b'x'; wire::WINDOW]));
        while out.next_frame().is_some() {}
        assert!(out.data(7, b"last output before the line dropped"));
        assert!(out.next_frame().is_none(), "pending output must wait for credit");
    });
    let (old_frames, old_rx) = mpsc::unbounded_channel();
    let old_line = Line::new(old_frames, &json!({}));
    core.lock().relayed.insert(
        (conn_key(&conn), 7),
        Relayed {
            automatic_input: true,
            line: old_line,
            there: 9,
            conn: conn.clone(),
            machine: machine.id.clone(),
            params: json!({"terminal": "t1"}),
            active_at: std::time::Instant::now(),
        },
    );
    drop(old_rx); // The viewer survives its old line.
    let (frames, mut rx) = mpsc::unbounded_channel();
    let line = Line::new(frames, &json!({}));
    let task = tokio::spawn(reattach(core.clone(), machine, line.clone()));
    let request = rx.recv().await.unwrap();
    let request: Value = serde_json::from_slice(&request[wire::HEADER..]).unwrap();
    assert_eq!(request["method"], "terminal.attach");
    line.take_reply(crate::rpc::response(
        request["id"].clone(),
        Err(RpcError::new("finished", "terminal finished", "")),
    ));
    task.await.unwrap();
    assert!(core.lock().relayed.is_empty());
    conn.with(|out| {
        out.credit(7, wire::WINDOW);
        let data = out.next_frame().expect("queued output before CLOSE");
        assert_eq!(wire::decode_header(data[..wire::HEADER].try_into().unwrap()).unwrap().1, wire::DATA);
        assert_eq!(&data[wire::HEADER..], b"last output before the line dropped");
        let close = out.next_frame().expect("CLOSE after queued output");
        assert_eq!(wire::decode_header(close[..wire::HEADER].try_into().unwrap()).unwrap().1, wire::CLOSE);
        assert!(out.next_frame().is_none());
    });
    drop(core);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn remote_misses_and_renames_keep_subscribers_on_the_current_machine() {
    let root =
        crate::test_tmp().join(format!("asm-doc-missed-{}-{}", std::process::id(), crate::platform::random_hex()));
    let paths = Paths {
        socket: root.join("core.sock"),
        holder_socket: root.join("holder.sock"),
        state: root.clone(),
        config: root.join("config.toml"),
    };
    paths.create_dirs().unwrap();
    let core = Core::start(paths, crate::api::CoreInfo { id: "here".into(), name: "here".into() }).unwrap();
    let machine = Machine {
        name: "rohan".into(),
        target: "rohan".into(),
        via: false,
        temporary: false,
        session: None,
        id: "remote".into(),
        host: "rohan".into(),
        version: "test".into(),
        keeps_running_after_logout: None,
        logout_linger_user: None,
    };
    let (tx, mut rx) = mpsc::channel(4);
    let (filtered_tx, mut filtered_rx) = mpsc::channel(4);
    {
        let mut st = core.lock();
        st.events.seq = 7;
        st.machines.push(machine.clone());
        core.subscribe(&mut st, Filter::default(), Sink::Plain { tx, behind: Arc::new(AtomicBool::new(false)) });
        core.subscribe(
            &mut st,
            Filter { terminal: Some("t1".into()), ..Default::default() },
            Sink::Plain { tx: filtered_tx, behind: Arc::new(AtomicBool::new(false)) },
        );
    }
    let (frames, _rx) = mpsc::unbounded_channel();
    let line = Line::new(frames, &json!({}));
    mirror_events(&core, &machine, &line, b"{\"method\":\"missed\",\"params\":{\"seq\":9999,\"terminals\":[]}}\n");
    let msg: Value = serde_json::from_str(&rx.try_recv().expect("local missed notification")).unwrap();
    assert_eq!(msg["method"], "missed");
    assert_eq!(msg["params"]["seq"], 7);
    assert!(filtered_rx.try_recv().is_err());
    mirror_replace(&core, &machine, vec![json!({"address":"t1", "state":"live", "status":{"state":"working"}})]);
    rx.try_recv().unwrap();
    let conn = Arc::new(Conn::default());
    conn.with(|out| {
        out.open(1);
        assert!(out.data_lines(1, &vec![b'\n'; wire::MAX_PENDING]));
    });
    {
        let mut st = core.lock();
        core.subscribe(
            &mut st,
            Filter { terminal: Some("renamed/t1".into()), ..Default::default() },
            Sink::Framed { conn: conn.clone(), channel: 1 },
        );
        st.machines[0].name = "renamed".into();
        rename_mirror(&core, &mut st, &machine.id, "rohan", "renamed");
    }
    let mut bytes = Vec::new();
    conn.with(|out| {
        while let Some(frame) = out.next_frame() {
            bytes.extend_from_slice(&frame[wire::HEADER..]);
        }
    });
    let missed = bytes
        .split(|b| *b == b'\n')
        .filter_map(|line| serde_json::from_slice::<Value>(line).ok())
        .find(|line| line["method"] == "missed")
        .expect("backpressure snapshot");
    assert_eq!(missed["params"]["terminals"][0]["address"], "renamed/t1");
    let removed: Value = serde_json::from_str(&rx.try_recv().unwrap()).unwrap();
    let created: Value = serde_json::from_str(&rx.try_recv().unwrap()).unwrap();
    assert_eq!(removed["params"]["terminal"], "rohan/t1");
    assert_eq!(removed["params"]["type"], "removed");
    assert_eq!(created["params"]["terminal"], "renamed/t1");
    assert_eq!(created["params"]["data"]["status"]["state"], "working");
    mirror_events(&core, &machine, &line, b"{\"method\":\"event\",\"params\":{\"type\":\"status\",\"terminal\":\"t1\",\"data\":{\"status\":{\"state\":\"blocked\"}}}}\n");
    let status: Value = serde_json::from_str(&rx.try_recv().unwrap()).unwrap();
    assert_eq!(status["params"]["terminal"], "renamed/t1");
    assert_eq!(core.lock().mirrors[&machine.id]["renamed/t1"]["status"]["state"], "blocked");
    core.lock().machines.clear();
    mirror_event(&core, &machine, json!({"type": "doc", "data": {"name": "app", "version": 1}}));
    assert!(rx.try_recv().is_err(), "removed machines must not emit doc events");
    drop(core);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn the_line_lost_notice_shows_even_if_the_line_dropped_mid_sequence() {
    let mut peer = ghostty_vt::Terminal::new(48, 3, 1 << 20);
    peer.write(b"top-row\r\nsecond-row\r\nbottom-row");
    let mut viewer = ghostty_vt::Terminal::new(48, 3, 1 << 20);
    viewer.write(&peer.paint(0));
    let before = viewer.plain_text();
    viewer.write(b"\x1b_Gm=1;AAAA");
    viewer.write(lost_notice("rohan", 48).as_bytes());
    assert!(viewer.plain_text().contains("[line to rohan lost; reconnecting...]"));
    viewer.write(&peer.paint(0));
    let after = viewer.plain_text();
    assert_eq!(after, before, "the notice must not add lines to scrollback");
}

#[test]
fn the_line_lost_notice_fits_narrow_grids_without_changing_autowrap() {
    for (cols, text) in [(11, "[line lost]"), (4, "lost"), (1, "!"), (0, "!")] {
        for wrap in [true, false] {
            let mut viewer = ghostty_vt::Terminal::new(cols.max(1), 2, 1 << 20);
            viewer.write(if wrap { b"\x1b[?7h" } else { b"\x1b[?7l" });
            assert_eq!(viewer.dec_mode(7), wrap);
            viewer.write(b"x\r\ny");
            viewer.write(lost_notice("rohan", u64::from(cols)).as_bytes());
            assert_eq!(viewer.dec_mode(7), wrap);
            assert_eq!(viewer.plain_text().trim_end(), format!("x\n{text}"), "width {cols}, autowrap {wrap}");
            assert_eq!(viewer.paint(1), viewer.paint(0), "no scrollback at width {cols}, autowrap {wrap}");
        }
    }
}

#[tokio::test]
async fn a_reattach_that_finishes_after_its_viewer_left_ends_the_new_stream_there() {
    let root =
        crate::test_tmp().join(format!("asm-late-reattach-{}-{}", std::process::id(), crate::platform::random_hex()));
    let paths = Paths {
        socket: root.join("core.sock"),
        holder_socket: root.join("holder.sock"),
        state: root.clone(),
        config: root.join("config.toml"),
    };
    paths.create_dirs().unwrap();
    let core = Core::start(paths, crate::api::CoreInfo { id: "here".into(), name: "here".into() }).unwrap();
    let machine: Machine = serde_json::from_value(json!({
        "name": "away", "target": "away", "id": "away", "host": "away", "version": "test", "session": null
    }))
    .unwrap();
    let conn = Arc::new(Conn::default());
    let (old_frames, _old_rx) = mpsc::unbounded_channel();
    let relayed = Relayed {
        automatic_input: false,
        line: Line::new(old_frames, &json!({})),
        there: 9,
        conn: conn.clone(),
        machine: machine.id.clone(),
        params: json!({"terminal": "t1"}),
        active_at: std::time::Instant::now(),
    };
    core.lock().relayed.insert((conn_key(&conn), 7), relayed);
    let (frames, mut rx) = mpsc::unbounded_channel();
    let line = Line::new(frames, &json!({}));
    let task = tokio::spawn(reattach(core.clone(), machine, line.clone()));
    let request = rx.recv().await.unwrap();
    let request: Value = serde_json::from_slice(&request[wire::HEADER..]).unwrap();
    conn_gone(&core, &conn); // the viewer left while the reattach crossed the network
    line.take_reply(json!({"id": request["id"], "result": {"channel": 11}}));
    task.await.unwrap();
    assert!(core.lock().relayed.is_empty());
    assert!(!lock(&line.streams).contains_key(&11));
    assert_eq!(rx.recv().await.unwrap(), wire::encode(11, wire::CLOSE, b""));
    drop(core);
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn an_attach_that_finishes_after_its_viewer_left_ends_the_stream_there() {
    let root =
        crate::test_tmp().join(format!("asm-late-attach-{}-{}", std::process::id(), crate::platform::random_hex()));
    let paths = Paths {
        socket: root.join("core.sock"),
        holder_socket: root.join("holder.sock"),
        state: root.clone(),
        config: root.join("config.toml"),
    };
    paths.create_dirs().unwrap();
    let core = Core::start(paths, crate::api::CoreInfo { id: "here".into(), name: "here".into() }).unwrap();
    let machine: Machine = serde_json::from_value(json!({
        "name": "away", "target": "away", "id": "away", "host": "away", "version": "test", "session": null
    }))
    .unwrap();
    let (frames, mut rx) = mpsc::unbounded_channel();
    let line = Line::new(frames, &json!({"features": []}));
    core.lock().lines.insert("away".into(), LineState::Connected(line.clone()));
    let conn = Arc::new(Conn::default());
    let task = tokio::spawn({
        let (core, conn) = (core.clone(), conn.clone());
        async move { attach(&core, &conn, &machine, json!({"terminal": "t1"})).await }
    });
    let request = rx.recv().await.unwrap();
    let request: Value = serde_json::from_slice(&request[wire::HEADER..]).unwrap();
    conn_gone(&core, &conn); // the viewer pressed Ctrl-C while the call crossed the network
    line.take_reply(json!({"id": request["id"], "result": {"channel": 10}}));
    assert!(task.await.unwrap().is_err());
    assert!(core.lock().relayed.is_empty());
    assert!(!lock(&line.streams).contains_key(&10));
    assert_eq!(rx.recv().await.unwrap(), wire::encode(10, wire::CLOSE, b""));
    drop(core);
    let _ = std::fs::remove_dir_all(root);
}

/// A core with no machine or peer yet, and its folder.
fn alone() -> (Arc<Core>, std::path::PathBuf) {
    let root = crate::test_tmp().join(format!("asm-remote-{}", crate::platform::random_hex()));
    let paths = Paths {
        socket: root.join("core.sock"),
        holder_socket: root.join("holder.sock"),
        state: root.clone(),
        config: root.join("config.toml"),
    };
    paths.create_dirs().unwrap();
    (Core::start(paths, crate::api::CoreInfo { id: "here".into(), name: "here".into() }).unwrap(), root)
}

fn away() -> Machine {
    Machine {
        name: "away".into(),
        target: "away".into(),
        via: false,
        temporary: false,
        session: None,
        id: "remote".into(),
        host: "away".into(),
        version: "test".into(),
        keeps_running_after_logout: None,
        logout_linger_user: None,
    }
}

#[tokio::test]
async fn a_note_is_sent_again_until_the_other_core_has_it() {
    let (core, root) = alone();
    let join = async |features: Value| {
        let conn = Arc::new(Conn::default());
        peer_joined(&core, &conn, &json!({"core": {"id": "remote", "name": "away"}, "features": features}));
        conn
    };
    let heard = async |conn: &Arc<Conn>| {
        tokio::time::sleep(Duration::from_millis(10)).await;
        let mut heard = Vec::new();
        while let Some(frame) = conn.outbox().next_frame() {
            heard.push(serde_json::from_slice::<Value>(&frame[wire::HEADER..]).unwrap());
        }
        heard
    };
    let tell = |note: &str| tell_peer(&core, &mut core.lock(), "away/t1", &[note.into()]);
    // Its side of this line is gone, which nobody here has noticed.
    let dead = join(json!(["notes_ack"])).await;
    tell("built");
    let lost = heard(&dead).await;
    assert_eq!((lost.len(), &lost[0]["params"]["text"]), (1, &json!("built")));
    let back = join(json!(["notes_ack"])).await;
    assert_eq!(heard(&back).await, lost, "the same note, by the same id");
    let saved = std::fs::read_to_string(root.join("peers.json")).unwrap();
    assert!(saved.contains("built"), "a restart of this core keeps it too");
    assert!(reply_in(&core, &back, crate::rpc::response(lost[0]["id"].clone(), Ok(json!({})))));
    assert_eq!(heard(&join(json!(["notes_ack"])).await).await, [json!(null); 0], "it said it has it");
    // An older core never says so: each note goes out once.
    let old = join(json!([])).await;
    tell("tested");
    assert_eq!(heard(&old).await.len(), 1);
    peer_left(&core, &old);
    tell("merged");
    let old = heard(&join(json!([])).await).await;
    assert_eq!((old.len(), &old[0]["params"]["text"]), (1, &json!("merged")));
    assert_eq!(heard(&join(json!([])).await).await.len(), 0);
    drop(core);
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn a_note_that_comes_again_is_answered_and_told_once() {
    let (core, root) = alone();
    let id = {
        let mut st = core.lock();
        let new = crate::terminals::NewTerminal { argv: vec!["sh".into()], ..Default::default() };
        let id = st.reg.create(new, 0).unwrap();
        st.reg.terminals.get_mut(&id).unwrap().afar.insert("remote".into());
        id
    };
    let (frames, mut rx) = mpsc::unbounded_channel();
    let line = Line::new(frames, &json!({}));
    let mut note =
        json!({"jsonrpc": "2.0", "id": "n1", "method": "notes", "params": {"parent": "t1", "text": "built"}});
    let mut say = async |note: &Value| {
        from_machine(core.clone(), away(), line.clone(), note.clone()).await;
        let answer = rx.try_recv().ok()?;
        Some(serde_json::from_slice::<Value>(&answer[wire::HEADER..]).unwrap()["id"].clone())
    };
    assert_eq!(say(&note).await, Some(json!("n1")));
    assert_eq!(say(&note).await, Some(json!("n1")), "the first answer was lost with its line");
    assert_eq!(core.lock().reg.afar_notes[&id], ["built"]);
    note["id"] = json!("n2");
    note["params"]["parent"] = json!("t9");
    assert_eq!(say(&note).await, Some(json!("n2")), "a parent that is gone: not to be sent again");
    note = json!({"jsonrpc": "2.0", "method": "notes", "params": {"parent": "t1", "text": "tested"}});
    assert_eq!(say(&note).await, None, "an older core asks for no answer");
    assert_eq!(core.lock().reg.afar_notes[&id], ["built", "tested"]);
    drop(core);
    std::fs::remove_dir_all(root).unwrap();
}

/// A viewer waits for its terminal through a line that drops again, and through an answer that comes too late.
#[tokio::test(start_paused = true)]
async fn a_reattach_without_an_answer_keeps_the_viewer_waiting() {
    let (core, root) = alone();
    let conn = Arc::new(Conn::default());
    conn.with(|out| out.open(7));
    let line = |features: Value| {
        let (frames, rx) = mpsc::unbounded_channel();
        (Line::new(frames, &json!({"features": features})), rx)
    };
    let viewer = Relayed {
        automatic_input: false,
        line: line(json!([])).0,
        there: 9,
        conn: conn.clone(),
        machine: away().id,
        params: json!({"terminal": "t1"}),
        active_at: std::time::Instant::now(),
    };
    core.lock().relayed.insert((conn_key(&conn), 7), viewer);
    let asked = |frame: Vec<u8>| serde_json::from_slice::<Value>(&frame[wire::HEADER..]).unwrap();
    let (dropped, mut rx) = line(json!([]));
    let task = tokio::spawn(reattach(core.clone(), away(), dropped.clone()));
    assert_eq!(asked(rx.recv().await.unwrap())["method"], "terminal.attach");
    dropped.close();
    task.await.unwrap();
    assert_eq!(core.lock().relayed.len(), 1, "the next line brings it back");
    let (slow, mut rx) = line(json!([]));
    let task = tokio::spawn(reattach(core.clone(), away(), slow.clone()));
    let late = asked(rx.recv().await.unwrap());
    assert_eq!(asked(rx.recv().await.unwrap())["method"], "$/cancelRequest");
    slow.take_reply(crate::rpc::response(late["id"].clone(), Ok(json!({"channel": 4}))));
    let ended = rx.recv().await.unwrap();
    let (channel, kind, _) = wire::decode_header(ended[..wire::HEADER].try_into().unwrap()).unwrap();
    assert_eq!((channel, kind), (4, wire::CLOSE), "the late stream has no viewer");
    let again = asked(rx.recv().await.unwrap());
    slow.take_reply(crate::rpc::response(again["id"].clone(), Ok(json!({"channel": 5}))));
    task.await.unwrap();
    assert_eq!(core.lock().relayed[&(conn_key(&conn), 7)].there, 5);
    assert!(conn.outbox().next_frame().is_none(), "the viewer heard of no end");
    drop(core);
    std::fs::remove_dir_all(root).unwrap();
}
