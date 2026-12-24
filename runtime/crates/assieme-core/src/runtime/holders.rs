// Changed by Assieme: renamed and adapted from herdr-core v0.1.19; see NOTICE.
//! The holders that keep terminals alive: starting one, adopting and taking over the terminals of an earlier one,
//! re-linking after a drop, and reading what a holder sends.

use super::*;

/// A holder's welcome, and the last output of each terminal it runs.
type Greeting = (proto::Welcome, HashMap<u32, Vec<u8>>);

fn greet(stream: &mut UnixStream) -> io::Result<Greeting> {
    io::Write::write_all(stream, &proto::json_frame(proto::HELLO, 0, &proto::Hello { version: proto::VERSION }))?;
    let welcome: proto::Welcome = match proto::read(stream)? {
        Some((proto::WELCOME, _, payload)) => proto::parse(&payload)?,
        _ => return Err(io::Error::other("holder sent no welcome")),
    };
    proto::same_version(welcome.version)?;
    let mut tails = HashMap::new();
    for _ in &welcome.terminals {
        match proto::read(stream)? {
            Some((proto::TAIL, id, bytes)) => tails.insert(id, bytes),
            _ => return Err(io::Error::other("holder sent no tail")),
        };
    }
    Ok((welcome, tails))
}

impl Core {
    /// A holder of our build for new terminals, started if there is none.
    pub async fn ensure_holder(self: &Arc<Self>) -> io::Result<()> {
        let core = self.clone();
        tokio::task::spawn_blocking(move || core.start_holder()).await.map_err(io::Error::other)?
    }

    fn start_holder(self: &Arc<Self>) -> io::Result<()> {
        let _starting = self.holder_start.lock().unwrap_or_else(|p| p.into_inner());
        if self.lock().stopping || self.restart.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(io::Error::other("the core is stopping or restarting"));
        }
        if self.lock().current().is_some() {
            return Ok(());
        }
        if crate::client::outdated() {
            return Err(io::Error::other("an update replaced this core's binary; restart it with asm server restart"));
        }
        // 8 hex: unique enough among one session's holders, and socket paths are short (macOS: 104 bytes).
        let socket =
            format!("{}{}.sock", self.holder_prefix(), &crate::platform::random_hex()[..crate::paths::HOLDER_ID]);
        crate::client::spawn_detached(&self.paths, &["hold", "--socket", &socket], "holder.log")?;
        let stream = crate::client::wait_for_socket(socket.as_ref(), "holder").map_err(io::Error::other)?;
        self.take_over(stream, true, socket.as_ref(), None).map(drop)
    }

    /// Holder sockets are `<session>.holder.<id>.sock`, next to `<session>.holder.sock`
    /// (older holders: a 32-hex id).
    fn holder_prefix(&self) -> String {
        let base = self.paths.holder_socket.display().to_string();
        format!("{}.", base.strip_suffix(".sock").unwrap_or(&base))
    }

    /// At startup: adopt from every holder still running. Live records no holder
    /// runs any more ended with it (a reboot, a killed holder).
    pub(super) fn attach_all(self: &Arc<Self>) -> io::Result<()> {
        let prefix = self.holder_prefix();
        let dir = self.paths.holder_socket.parent().expect("socket has a dir");
        let mut sockets: Vec<PathBuf> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                let p = p.display().to_string();
                p == self.paths.holder_socket.display().to_string() || (p.starts_with(&prefix) && p.ends_with(".sock"))
            })
            .collect();
        sockets.sort();
        let mut adopted = HashSet::new();
        let mut skipped = false;
        for socket in sockets {
            match platform::connect(&socket) {
                Ok(stream) => {
                    let answered = handshake_deadline(&stream);
                    match self.take_over(stream, false, &socket, Some(answered)) {
                        Ok(ids) => adopted.extend(ids),
                        // One bad holder must not stop the core: its terminals wait until it answers.
                        Err(e) => {
                            logln!("core: skipped holder {}: {e}", socket.display());
                            skipped = true;
                            self.lock().disconnected.insert(socket.display().to_string(), socket);
                        }
                    }
                }
                Err(e) if matches!(e.kind(), io::ErrorKind::ConnectionRefused | io::ErrorKind::NotFound) => {
                    platform::remove_endpoint(&socket); // its holder is gone
                }
                Err(e) => {
                    logln!("core: cannot reach holder {}: {e}", socket.display());
                    skipped = true;
                    self.lock().disconnected.insert(socket.display().to_string(), socket);
                }
            }
        }
        let mut st = self.lock();
        let reached: HashSet<String> = st.holders.iter().map(|l| l.instance.clone()).collect();
        // Kept records already waiting for a shell retain why they stopped.
        // A normal stop must not turn into crash cleanup on the next start.
        // A replacement still claimed by a holder (holder set, no pid yet) is
        // not waiting: if that holder is gone, it was lost like any other.
        // With a holder skipped, only records of a holder that answered are known to be lost.
        let lost: Vec<u32> = st
            .reg
            .terminals
            .values()
            .filter(|t| t.is_live() && !(t.program_lost() && t.holder.is_none()) && !adopted.contains(&t.id()))
            .filter(|t| !skipped || t.holder.as_ref().is_some_and(|h| reached.contains(h)))
            .map(|t| t.id())
            .collect();
        for id in lost {
            self.record_finish(&mut st, id, Exit { code: None, signal: None }, "stopped_by_restart");
        }
        // Whatever lost holders left running, even if a crash cut an earlier
        // cleanup short: sweeping again is harmless.
        let leftovers = st
            .reg
            .terminals
            .values()
            .filter(|t| matches!(t.reason.as_deref(), Some("holder_lost" | "stopped_by_restart")));
        self.sweep_in_background(leftovers.filter_map(|t| t.scope.clone()).collect());
        crate::exec::sweep_leftovers(&self.paths.state);
        crate::put::sweep(&self.paths.state);
        // Waits don't survive a core restart, so nothing can still hold these results.
        let removed: Vec<_> = st.reg.terminals.values().filter(|t| t.rm && !t.is_live()).map(|t| t.id()).collect();
        for id in removed {
            self.remove(&mut st, id);
        }
        self.prune(&mut st);
        self.save(&st);
        Ok(())
    }

    /// A holder that gave no usable answer still runs its programs: each is asked again until it is linked or gone.
    pub(crate) async fn retry_holders(self: Arc<Self>) {
        let mut asking: HashMap<PathBuf, std::thread::JoinHandle<()>> = HashMap::new();
        loop {
            asking.retain(|_, thread| !thread.is_finished());
            let sockets: Vec<PathBuf> = self.lock().disconnected.values().cloned().collect();
            for socket in sockets {
                let core = self.clone();
                asking.entry(socket).or_insert_with_key(|socket| {
                    let socket = socket.clone();
                    std::thread::spawn(move || core.ask_again(&socket))
                });
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    }

    /// One more try, without a deadline: a holder that is stuck answers this connection once it runs again, and
    /// opening more of them would fill its queue.
    fn ask_again(self: &Arc<Self>, socket: &std::path::Path) {
        let mut stream = match platform::connect(socket) {
            Ok(stream) => stream,
            Err(e) if matches!(e.kind(), io::ErrorKind::ConnectionRefused | io::ErrorKind::NotFound) => {
                let _starting = self.holder_start.lock().unwrap_or_else(|p| p.into_inner());
                if !self.leaving() {
                    let mut st = self.lock();
                    st.disconnected.retain(|_, path| path != socket);
                    platform::remove_endpoint(socket);
                    self.lose_unclaimed(&mut st);
                }
                return;
            }
            Err(_) => return std::thread::sleep(RELINK_GAP),
        };
        let ours = stream.try_clone();
        let mut instance = None;
        let taken = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let greeting = greet(&mut stream)?;
            let _starting = self.holder_start.lock().unwrap_or_else(|p| p.into_inner());
            if self.lock().stopping {
                // The stop's own goodbye can have crossed this hello, which made the holder ignore it.
                io::Write::write_all(&mut stream, &proto::json_frame(proto::GOODBYE, 0, &Goodbye::Shutdown))?;
            }
            if self.leaving() {
                return Err(io::Error::other("the core is stopping or restarting"));
            }
            instance = Some(greeting.0.instance.clone());
            self.link_up(stream, false, socket, greeting)?;
            self.lose_unclaimed(&mut self.lock());
            Ok(())
        }));
        if matches!(taken, Ok(Ok(()))) {
            logln!("core: holder {} answered, its terminals are back", socket.display());
            return;
        }
        if let Ok(ours) = ours {
            let _ = ours.shutdown(std::net::Shutdown::Both);
        }
        if let Some(instance) = instance {
            self.lock().holders.retain(|l| l.instance != instance);
        }
        std::thread::sleep(RELINK_GAP);
    }

    fn leaving(&self) -> bool {
        self.lock().stopping || self.restart.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Ends the live records whose holder is neither linked nor still being asked. With `holder_start` held: a holder
    /// being linked again is in neither list for a moment.
    fn lose_unclaimed(&self, st: &mut State) {
        // A holder that never answered is known by its socket only, so any record can be its.
        if st.disconnected.iter().any(|(name, socket)| *name == socket.display().to_string()) {
            return;
        }
        let claimed = |h: &String| st.disconnected.contains_key(h) || st.holders.iter().any(|l| l.instance == *h);
        let lost = st.reg.terminals.values().filter(|t| t.is_live() && t.holder.as_ref().is_some_and(|h| !claimed(h)));
        let lost = lost.map(|t| t.id()).collect();
        self.lose(st, lost);
    }

    /// The holder of `ids` is gone (drained, or died), and with it every program it ran.
    fn lose(&self, st: &mut State, ids: Vec<u32>) {
        // Its programs may have outlived it (closing the PTY is only a hangup).
        self.sweep_in_background(ids.iter().filter_map(|id| st.reg.terminals[id].scope.clone()).collect());
        for id in ids {
            self.record_finish(st, id, Exit { code: None, signal: None }, "holder_lost");
        }
        self.save(st);
        self.changed.notify_waiters();
    }

    /// Takes over one holder and adopts what it runs; returns the adopted ids.
    /// `answered` is dropped once the holder's welcome and tails are in.
    pub(super) fn take_over(
        self: &Arc<Self>,
        mut stream: UnixStream,
        require_current: bool,
        path: &std::path::Path,
        answered: Option<mpsc::Sender<()>>,
    ) -> io::Result<Vec<u32>> {
        let greeting = greet(&mut stream)?;
        drop(answered);
        self.link_up(stream, require_current, path, greeting)
    }

    /// The rest of a takeover, once the holder answered. `holder_start` is held, except at startup.
    fn link_up(
        self: &Arc<Self>,
        mut stream: UnixStream,
        require_current: bool,
        path: &std::path::Path,
        (welcome, tails): Greeting,
    ) -> io::Result<Vec<u32>> {
        let (bye, bye_rx) = mpsc::channel();
        let build = crate::client::build_id();
        let current = platform::holder_current(
            &welcome.build,
            &build,
            welcome.draining,
            self.login_session,
            welcome.login_session,
        );
        if welcome.build == build && self.login_session.is_some() && welcome.login_session.is_none() {
            logln!("core: holder {} login identity unavailable; retaining build eligibility", welcome.pid);
        }
        if require_current && !current {
            io::Write::write_all(&mut stream, &proto::frame(proto::DRAIN, 0, &[]))?;
            return Err(io::Error::other(format!(
                "holder build {} / login {:?} is not current for core build {build} / login {:?} (draining={})",
                welcome.build, welcome.login_session, self.login_session, welcome.draining
            )));
        }
        let (writer, frames) = mpsc::channel::<Vec<u8>>();
        let mut socket = stream.try_clone()?;
        std::thread::spawn(move || {
            for frame in frames {
                if io::Write::write_all(&mut socket, &frame).is_err() {
                    break;
                }
            }
        });
        let link =
            Link { writer, pid: welcome.pid, instance: welcome.instance.clone(), current, bye, bye_rx: Some(bye_rx) };
        if !current {
            // Another build/login or already draining: retain its programs, take no new work.
            link.send(&proto::frame(proto::DRAIN, 0, &[]));
        }
        let (adopted, nudge) = {
            let mut st = self.lock();
            st.holders.push(link);
            let adopted = self.adopt(&mut st, &welcome, tails);
            st.disconnected.retain(|_, socket| socket != path);
            self.save(&st);
            adopted
        };
        self.changed.notify_waiters();
        let core = self.clone();
        let (instance, path) = (welcome.instance, path.to_path_buf());
        std::thread::spawn(move || core.read_holder(stream, instance, path));
        if !nudge.is_empty() {
            let core = self.clone();
            std::thread::spawn(move || core.nudge(nudge));
        }
        Ok(adopted)
    }

    /// Matches saved records with what one holder runs. Returns the adopted ids,
    /// and the terminals whose screens were rebuilt from the tail and need
    /// their program to redraw.
    pub(super) fn adopt(
        &self,
        st: &mut State,
        welcome: &proto::Welcome,
        mut tails: HashMap<u32, Vec<u8>>,
    ) -> (Vec<u32>, Vec<(u32, u16, u16)>) {
        let instance = welcome.instance.as_str();
        let handover = welcome.previous == "handover";
        // Records from before holders were tracked per terminal name one holder for all.
        let ours = |t: &crate::terminals::Terminal| t.is_live() && t.holder.as_deref() == Some(instance);
        let mut nudge = Vec::new();
        let mut exited = Vec::new();
        let mut adopted = Vec::new();
        for h in &welcome.terminals {
            let id = h.id;
            if !st.reg.terminals.get(&id).is_some_and(ours) {
                // Spawned for a core that never recorded it: nobody can address it.
                let link = st.holders.iter().find(|l| l.instance == instance).expect("attached");
                link.send(&proto::json_frame(proto::SIGNAL, id, &proto::Signal { signal: signal::KILL }));
                link.send(&proto::frame(proto::RELEASE, id, &[]));
                continue;
            }
            adopted.push(id);
            if let Some(saved) = st.reg.drafts.remove(&id)
                && handover
            {
                st.gates.insert(id, crate::input::Gate::restore(saved));
            }
            st.reg.terminals.get_mut(&id).expect("ours").holder = Some(instance.to_string());
            let replies = st.reg.replies.remove(&id).unwrap_or_default();
            if handover {
                let mut held = st.gates.entry(id).or_default().set_busy(false);
                held.extend(replies);
                if let Some(link) = st.link(id) {
                    link.input(id, &held);
                }
            }
            let tail = tails.remove(&id).unwrap_or_default();
            let saved = if handover {
                self.take_saved_screen(id)
            } else {
                let _ = std::fs::remove_file(self.snapshot_path(id));
                None
            };
            let exact = saved.is_some();
            let mut screen = saved.unwrap_or_else(|| Screen::new(h.cols, h.rows, self.history_bytes()));
            // A saved screen already holds the start of the tail (none of it from a holder of an older build).
            let replay_from =
                if exact { h.saved_offset.saturating_sub(h.raw_offset).min(tail.len() as u64) as usize } else { 0 };
            // Through a relay, like live output, so requests the screen doesn't keep are seen.
            let mut relay = Relay::default();
            relay.feed(&mut screen, &tail[replay_from..]);
            relay.flush(&mut screen);
            // After a handover the tail is new output nobody answered yet; after a
            // crash it was answered long ago and replies would be typed as garbage.
            let replies = Relay::take_responses(&mut screen);
            if exact && let Some(link) = st.link(id) {
                link.input(id, &replies);
            }
            let reports = screen.take_status_reports();
            let rec = st.reg.terminals.get_mut(&id).expect("live id");
            screen.set_xtversion(&rec.identity);
            rec.title = screen.title();
            if let Some(on) = relay.win32_input {
                rec.win32_input = on;
            }
            st.screens.insert(id, screen);
            crate::input::record_typing(st, id);
            let rec = st.reg.terminals.get_mut(&id).expect("live id");
            st.relays.remove(&id); // half a sequence from the old link must not prefix the new
            rec.pid = Some(h.pid);
            rec.cols = h.cols;
            rec.rows = h.rows;
            rec.screen = if exact { "exact" } else { "inexact" }.into();
            let spawning = rec.reason.is_some() || st.pending.contains_key(&id);
            if exact {
                // Every handover report is fresh, including endpoints followed by idle.
                for r in &reports {
                    let rec = st.reg.terminals.get_mut(&id).expect("live id");
                    let change = crate::status::apply(rec, r);
                    self.status_changed(st, id, change);
                }
            } else {
                // A crash tail repeats reports we already counted: take its final word,
                // but count at most the one turn that may have ended while we were down.
                let (turn, was, since, said) =
                    (rec.turn, rec.status.as_ref().map(|s| s.state.clone()), rec.status_ms, rec.report_ms);
                let facts = |t: &crate::terminals::Terminal| (t.status.clone(), t.records.clone(), t.reported);
                let heard = facts(rec);
                for r in &reports {
                    crate::status::apply(rec, r);
                }
                let now = rec.status.as_ref().map(|s| s.state.clone());
                rec.turn = turn + (was.as_deref() == Some("working") && now.as_deref() != Some("working")) as u64;
                if now == was {
                    (rec.status_ms, rec.report_ms) = (since, said);
                }
                // Only a changed final word/turn proves new activity in a crash replay.
                // A repeated done, or done -> idle, entirely during downtime can remain unobservable.
                let root_report = rec.turn != turn || now != was;
                // Subscribers hear the final facts once, and only if the replay changed them.
                let status = facts(rec) != heard;
                self.status_changed(st, id, crate::status::Change { status, root_report, ..Default::default() });
            }
            if spawning {
                self.spawn_result(st, instance, id, Ok(h.pid));
            }
            match h.exit {
                Some(exit) => exited.push((id, exit)),
                None if !exact => nudge.push((id, h.cols, h.rows)),
                None => {}
            }
        }
        for (id, exit) in exited {
            self.finish(st, id, exit);
        }
        (adopted, nudge)
    }

    /// Resize down and back so full-screen programs repaint.
    fn nudge(&self, terminals: Vec<(u32, u16, u16)>) {
        let send = |id, cols, rows| {
            if let Some(link) = self.lock().link(id) {
                link.send(&proto::json_frame(proto::RESIZE, id, &proto::Size { cols, rows }));
            }
        };
        for &(id, cols, rows) in &terminals {
            send(id, cols, rows.saturating_sub(1).max(1));
        }
        std::thread::sleep(Duration::from_millis(50));
        for &(id, cols, rows) in &terminals {
            send(id, cols, rows);
        }
    }

    fn read_holder(self: Arc<Self>, mut stream: UnixStream, instance: String, socket: PathBuf) {
        let ended =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.holder_frames(&mut stream, &instance)));
        if matches!(ended, Ok(Ok(true))) {
            return;
        }
        // Never leave the link open with nobody reading: the holder would wait on us.
        let _ = stream.shutdown(std::net::Shutdown::Both);
        // Our reading failed (a panic, a bad frame), or the holder cut the link, which it also does when it serves an
        // older hello late: a holder still there takes us back. Not while stopping: the goodbye holds `holder_start`
        // until this link ends.
        let mut relink = !self.leaving();
        let _starting = relink.then(|| self.holder_start.lock().unwrap_or_else(|p| p.into_inner()));
        relink &= !self.leaving(); // a stop that began meanwhile
        let mut st = self.lock();
        let Some(at) = st.holders.iter().position(|l| l.instance == instance) else { return };
        // Kept to the end: dropping it wakes a goodbye, which must find the sweep below counted.
        let link = st.holders.remove(at);
        let current = link.current;
        if relink {
            drop(st);
            // Fully closed first (its writer holds a copy): an older holder stuck
            // writing to us only lets go when our end is gone, not just shut down.
            drop(link);
            drop(stream);
            if let Ok(stream) = platform::connect(&socket) {
                return self.relink(stream, &instance, &socket);
            }
            st = self.lock();
        }
        let theirs: Vec<u32> = st
            .reg
            .terminals
            .values()
            .filter(|t| t.is_live() && t.holder.as_deref() == Some(instance.as_str()))
            .map(|t| t.id())
            .collect();
        self.lose(&mut st, theirs);
        if current {
            for (_, tx) in st.pending.drain() {
                let _ = tx.send(Err("the holder exited".into()));
            }
        }
    }

    /// Takes over a holder that still answers after our reading of it failed. If
    /// that fails too (a panic replaying its tails), or keeps happening, its programs run on
    /// and `retry_holders` asks it again.
    fn relink(self: &Arc<Self>, stream: UnixStream, instance: &str, socket: &std::path::Path) {
        let last = self.lock().relinked.insert(instance.into(), Instant::now());
        let ours = stream.try_clone();
        // A holder that doesn't answer must not keep `holder_start` (runs, stops) waiting.
        let answered = handshake_deadline(&stream);
        let taken = last.is_none_or(|at| at.elapsed() >= RELINK_GAP)
            && matches!(
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.take_over(
                    stream,
                    false,
                    socket,
                    Some(answered)
                ))),
                Ok(Ok(_))
            );
        if taken {
            logln!("core: lost the link to holder {instance}, reconnected");
            return;
        }
        logln!("core: lost the link to holder {instance}; its terminals wait until it answers again");
        // Closed, so the holder sees us leave instead of waiting on a link nobody reads.
        if let Ok(ours) = ours {
            let _ = ours.shutdown(std::net::Shutdown::Both);
        }
        let mut st = self.lock();
        st.holders.retain(|l| l.instance != instance);
        st.disconnected.insert(instance.into(), socket.to_path_buf());
    }

    /// Handles the holder's frames until it says goodbye (true) or the link ends (false).
    fn holder_frames(self: &Arc<Self>, stream: &mut UnixStream, instance: &str) -> io::Result<bool> {
        while let Some((kind, id, payload)) = proto::read(stream)? {
            let mut st = self.lock();
            match kind {
                proto::OUTPUT => self.output(&mut st, id, &payload),
                proto::SPAWNED | proto::SPAWN_FAILED => {
                    let result = if kind == proto::SPAWNED {
                        proto::parse::<proto::Spawned>(&payload).map(|s| s.pid).map_err(|e| e.to_string())
                    } else {
                        Err(proto::parse::<proto::SpawnFailed>(&payload).map_or_else(|e| e.to_string(), |f| f.error))
                    };
                    self.spawn_result(&mut st, instance, id, result);
                }
                proto::EXITED => {
                    if let Ok(exit) = proto::parse::<Exit>(&payload) {
                        self.finish(&mut st, id, exit);
                    }
                }
                proto::FOREGROUND_IS => {
                    let pgid = proto::parse::<proto::Foreground>(&payload).map_or(-1, |f| f.pgid);
                    for tx in st.foreground.remove(&id).unwrap_or_default() {
                        let _ = tx.send(pgid);
                    }
                }
                proto::BYE => {
                    // It said goodbye: it takes no more work from us.
                    if let Some(at) = st.holders.iter().position(|l| l.instance == instance) {
                        let _ = st.holders.remove(at).bye.send(());
                    }
                    return Ok(true);
                }
                _ => {}
            }
        }
        Ok(false)
    }

    fn spawn_result(&self, st: &mut State, instance: &str, id: u32, result: Result<u32, String>) {
        // Recorded here, on the thread that also handles exits, so `created`
        // always comes before `finished`.
        let waiting = st.pending.get(&id).is_some_and(|tx| !tx.is_closed());
        let result = match (result, st.reg.terminals.get_mut(&id)) {
            (Ok(pid), Some(t)) if t.is_live() => {
                let restarted = t.reason.is_some();
                t.pid = Some(pid);
                t.program_started_ms = Some(now_ms());
                t.reason = None;
                t.exit_code = None;
                t.signal = None;
                let created = t.clone();
                let public = serde_json::to_value(crate::terminals::Public(created.clone())).unwrap_or_default();
                self.emit(st, if restarted { "restarted" } else { "created" }, id, public);
                self.save(st);
                Ok(created)
            }
            (Ok(_), _) => {
                // Its run gave up waiting: nobody can address it, so it must not live.
                if let Some(link) = st.holders.iter().find(|l| l.instance == instance) {
                    link.send(&proto::json_frame(proto::SIGNAL, id, &proto::Signal { signal: signal::KILL }));
                    link.send(&proto::frame(proto::RELEASE, id, &[]));
                }
                Err("removed while starting".into())
            }
            (Err(e), Some(t)) if t.is_live() && (t.reason.is_some() || !waiting) => {
                self.spawn_failed(st, id);
                Err(e)
            }
            (Err(e), _) => Err(e),
        };
        if let Some(tx) = st.pending.remove(&id) {
            let _ = tx.send(result);
        }
    }
}
