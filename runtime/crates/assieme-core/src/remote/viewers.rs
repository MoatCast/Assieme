// Changed by Assieme: renamed and adapted from herdr-core v0.1.19; see NOTICE.
//! Viewer streams relayed to other cores, including reattachment.

use super::*;
use std::time::Instant;

/// A viewer here on a terminal there. It outlives a dropped line: when the
/// line is back, it is attached again on the same channel here.
#[derive(Clone)]
pub struct Relayed {
    pub automatic_input: bool,
    pub line: Arc<Line>,
    pub there: u32,
    pub conn: Arc<Conn>,
    pub machine: String,
    pub params: Value,
    /// When its person last typed, resized or looked here.
    pub active_at: Instant,
}

/// Why an opted-in stream was refused: a hop on the way lost resize support.
pub(super) const RESIZE_LOST: &str = "resize notifications lost";

/// Viewers left waiting by a dropped line to `m` get their terminal back. While the line holds, one whose attach got
/// no answer is attached again; once it drops, the next line does that.
pub(super) async fn reattach(core: Arc<Core>, m: Machine, line: Arc<Line>) {
    while !reattach_waiting(&core, &m, &line).await && !line.closed.load(Ordering::Relaxed) {
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

/// Whether every viewer that waited got an answer.
async fn reattach_waiting(core: &Arc<Core>, m: &Machine, line: &Arc<Line>) -> bool {
    let mut answered = true;
    let mut waiting: Vec<((usize, u32), Relayed)> = core
        .lock()
        .relayed
        .iter()
        .filter(|(_, r)| r.machine == m.id && !Arc::ptr_eq(&r.line, line))
        .map(|(k, r)| (*k, r.clone()))
        .collect();
    // Resumed viewers tie there; the last attached wins unless another viewer stayed active.
    waiting.sort_by_key(|(_, r)| r.active_at);
    for ((key, here), r) in waiting {
        // The screen is painted again; the viewer already has its history.
        let mut params = r.params.clone();
        params["history"] = 0.into();
        params["resumed"] = true.into();
        negotiate_resize(line, &mut params);
        let deadline = deadline_for(core, "terminal.attach", &params);
        let sink = ((r.conn.clone(), here), r.params["resize_notifications"] == true);
        let reply = line.call_into(&m.name, "terminal.attach", params, Some(sink), deadline).await;
        let lost_resize = matches!(&reply, Err(e) if e.message == RESIZE_LOST);
        if matches!(&reply, Err(e) if route::line_lost(e) || e.message.contains("didn't answer")) {
            answered = false;
            continue;
        }
        let mut st = core.lock();
        let reply = reply.ok();
        let opened = reply.as_ref().and_then(|reply| reply["channel"].as_u64()).map(|there| there as u32);
        // Gone meanwhile (the viewer detached): nothing to resume, and the stream just opened there ends.
        if !st.relayed.contains_key(&(key, here)) {
            if let Some(there) = opened {
                end_there(line, there);
            }
            continue;
        }
        if r.automatic_input && reply.as_ref().is_some_and(|reply| !automatic_input(line, reply)) {
            st.relayed.remove(&(key, here));
            if let Some(there) = opened {
                end_there(line, there);
            }
            r.conn.with(|out| out.close(here, b""));
            continue;
        }
        match opened {
            Some(there) => {
                st.relayed.insert((key, here), Relayed { line: line.clone(), there, ..r });
            }
            None => {
                st.relayed.remove(&(key, here));
                // A downgraded path must not deliver paints sized for the old
                // contract; any other failure still hands over what arrived.
                if lost_resize {
                    r.conn.with(|out| out.close(here, b""));
                } else {
                    r.conn.with(|out| out.finish(here, b""));
                }
            }
        }
    }
    answered
}

pub(super) fn automatic_input(line: &Line, reply: &Value) -> bool {
    line.features.iter().any(|f| f == "automatic_input") && reply["automatic_input"] == true
}

pub(super) fn negotiate_resize(line: &Line, params: &mut Value) {
    if params["resize_notifications"] == true && !line.features.iter().any(|f| f == "resize_notifications") {
        params["resize_notifications"] = false.into();
    }
}

/// Opens a viewer here on a terminal there: the stream channel there is
/// relayed to a new channel on this connection, both ways.
pub async fn attach(core: &Core, conn: &Arc<Conn>, m: &Machine, mut params: Value) -> Result<Value, RpcError> {
    let line = line(core, m).await?;
    negotiate_resize(&line, &mut params);
    let here = conn.new_channel();
    conn.with(|out| out.open_paused(here));
    let deadline = deadline_for(core, "terminal.attach", &params);
    match line
        .call_into(&m.name, "terminal.attach", params.clone(), Some(((conn.clone(), here), false)), deadline)
        .await
    {
        Ok(mut r) => {
            let there = r["channel"].as_u64().unwrap_or_default() as u32;
            let enabled = params["observe"] == true
                && params["resize_notifications"] == true
                && r["resize_notifications"] == true;
            r["resize_notifications"] = enabled.into();
            params["resize_notifications"] = enabled.into();
            let automatic_input = automatic_input(&line, &r);
            r["automatic_input"] = automatic_input.into();
            let mut st = core.lock();
            // the viewer left while the call crossed the network: conn_gone has run, so end the stream there now
            if conn.gone.load(std::sync::atomic::Ordering::Relaxed) {
                end_there(&line, there);
                return Err(RpcError::new("unavailable", "the viewer disconnected", ""));
            }
            let viewer = Relayed {
                automatic_input,
                line,
                there,
                conn: conn.clone(),
                machine: m.id.clone(),
                params,
                active_at: Instant::now(),
            };
            st.relayed.insert((conn_key(conn), here), viewer);
            drop(st);
            r["channel"] = here.into();
            Ok(localize(core, &m.name, &[], r))
        }
        Err(e) => {
            conn.with(|out| out.close(here, b""));
            Err(e)
        }
    }
}

/// A viewer's frame for a relayed stream goes there. False: not relayed.
pub fn relay_in(core: &Core, conn: &Arc<Conn>, here: u32, kind: u8, payload: &[u8]) -> bool {
    // A local viewer's credit must not wait while output is parsed: its output would pile up and be dropped.
    if conn.outbox().is_local(here) {
        return false;
    }
    let r = {
        let mut st = core.lock();
        let Some(r) = st.relayed.get_mut(&(conn_key(conn), here)) else { return false };
        if r.params["observe"] != true
            && (kind == wire::DATA
                || (kind == wire::RESIZE && payload.len() == 4)
                || (kind == wire::FOCUS && payload.first() == Some(&1)))
        {
            r.active_at = Instant::now();
        }
        // What a reattach after a dropped line brings back.
        if kind == wire::RESIZE && payload.len() == 4 {
            r.params["cols"] = u16::from_le_bytes([payload[0], payload[1]]).into();
            r.params["rows"] = u16::from_le_bytes([payload[2], payload[3]]).into();
        } else if kind == wire::FACTS
            && let Ok(display) = serde_json::from_slice::<Value>(payload)
        {
            r.params["display"] = display;
        }
        r.clone()
    };
    // Read here: our stream to the viewer may send more, and so may the one there to us.
    if kind == wire::CREDIT && payload.len() == 4 {
        conn.with(|out| out.credit(here, u32::from_le_bytes(payload.try_into().unwrap()) as usize));
    }
    // While the line is down this goes nowhere: typing into a gap is lost, not queued.
    let _ = r.line.frames.send(wire::encode(r.there, kind, payload));
    true
}

/// A viewer's connection closed: its relayed streams there end.
pub fn conn_gone(core: &Core, conn: &Arc<Conn>) {
    let key = conn_key(conn);
    let mut st = core.lock();
    conn.gone.store(true, std::sync::atomic::Ordering::Relaxed); // under the core lock, as attach reads it
    let gone: Vec<(u32, Arc<Line>, u32)> = st
        .relayed
        .iter()
        .filter(|((k, _), _)| *k == key)
        .map(|((_, here), r)| (*here, r.line.clone(), r.there))
        .collect();
    for (here, line, there) in gone {
        st.relayed.remove(&(key, here));
        end_there(&line, there);
    }
}

/// Ends stream `there` on the line: nothing is relayed from it any more.
fn end_there(line: &Line, there: u32) {
    lock(&line.streams).remove(&there);
    let _ = line.frames.send(wire::encode(there, wire::CLOSE, b""));
}
