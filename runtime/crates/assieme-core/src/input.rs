// Changed by Assieme: renamed and adapted from herdr-core v0.1.19; see NOTICE.
//! Input from agents: one queue per terminal, so send, keys and interrupt
//! never interleave with each other, and never with a person typing.

use crate::api::TextAfter;
use crate::holder_proto as proto;
use crate::prompt::{self, Prompt};
use crate::rpc::RpcError;
use crate::runtime::{Core, State};
use crate::terminals::Terminal;
use crate::wire::Conn;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

/// Pause between the paste and Enter, so the program sees them apart.
pub const PASTE_GAP: Duration = Duration::from_millis(200);
/// Pause between keys, so ESC then x isn't read as alt+x.
const KEY_GAP: Duration = Duration::from_millis(30);
/// A program whose output stopped this long ago has finished drawing (`ready: quiet`).
pub const OUTPUT_SETTLE: Duration = Duration::from_millis(800);
/// How long after start an agent may still be setting itself up.
const STARTUP_MS: u64 = 10_000;
/// How often a wait looks again.
const TURN: Duration = Duration::from_millis(25);
/// The longest a send waits for a starting agent to settle.
const SETTLE_MAX: Duration = Duration::from_secs(5);

/// How long after an Enter the prompt is read again: text can return to it, or be on its way.
/// Measured: the last change came 0.17 s after Enter at most.
pub(crate) const AFTER_SEND: Duration = Duration::from_secs(2);
/// What a send that meets a person's text is refused with, in words and as `asm send`'s exit code.
pub const DRAFT: &str = "Not typed: a person's unsent text is in the prompt.";
pub const DRAFT_EXIT: i32 = 12;

/// Send now (`Core::send_aside`): how long ago the person's last key must be, how long it waits for that, how long
/// the prompt has to become empty after the agent's key, and how often it is read.
const LAST_KEY: Duration = Duration::from_secs(1);
const STILL_MAX: Duration = Duration::from_secs(5);
const ASIDE_MAX: Duration = Duration::from_secs(1);
const READ_EVERY: Duration = Duration::from_millis(50);

/// Whether a message can go in.
#[derive(Debug, PartialEq)]
pub(crate) enum Way {
    Clear,
    /// Ask again after this.
    Quiet(Duration),
    /// A person's unsent text is in the prompt.
    Draft,
}

/// Which string a viewer's terminal may be answering with: an OSC reply starts with a number and can end with BEL.
#[derive(Clone, Copy)]
enum ReplyKind {
    StOnly,
    OscStart,
    OscCode,
    OscBody,
}

/// What was typed before a possible reply: its bytes count as typing until its end proves them a reply.
struct ReplyStart {
    kind: ReplyKind,
    draft: usize,
    draft_ended: bool,
    added: Option<Instant>,
}

/// A person's typing, as it affects agent input to one terminal.
#[derive(Default)]
pub struct Gate {
    last_human: Option<Instant>,
    /// They pressed a key or pasted here; a focus or mouse report is neither.
    typed: bool,
    /// When a key last added text.
    added: Option<Instant>,
    /// When Enter was last pressed, by anyone, or keys held meanwhile were last passed on.
    late: Option<Instant>,
    /// An agent's input is going in right now: viewer input waits.
    busy: bool,
    held: Vec<u8>,
    held_human: bool,
    draft: usize,
    pasting: bool,
    sequence: Vec<u8>,
    draft_ended: bool,
    /// Only the viewer that began a reply can end it. Both are forgotten when the core restarts.
    reply: Option<ReplyStart>,
    viewer: Option<(Weak<Conn>, u32)>,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct SavedGate {
    last_human_ms: u64,
    /// Absent: saved by a core that did not know it.
    #[serde(default)]
    typed: Option<bool>,
    #[serde(default)]
    held: Vec<u8>,
    #[serde(default)]
    held_human: bool,
    draft: usize,
    pasting: bool,
    sequence: Vec<u8>,
    draft_ended: bool,
}

impl Gate {
    pub fn snapshot(&self) -> Option<SavedGate> {
        if self.last_human.is_none() && self.held.is_empty() {
            return None;
        }
        Some(SavedGate {
            last_human_ms: self.last_human.map_or(0, |at| {
                let elapsed = at.elapsed().as_millis().min(u64::MAX as u128) as u64;
                crate::runtime::now_ms().saturating_sub(elapsed)
            }),
            typed: Some(self.typed),
            held: self.held.clone(),
            held_human: self.held_human,
            draft: self.draft,
            pasting: self.pasting,
            sequence: self.sequence.clone(),
            draft_ended: self.draft_ended,
        })
    }

    pub fn restore(saved: SavedGate) -> Self {
        let elapsed = Duration::from_millis(crate::runtime::now_ms().saturating_sub(saved.last_human_ms));
        let last_human = Instant::now().checked_sub(elapsed);
        Self {
            last_human,
            typed: saved.typed.unwrap_or(saved.last_human_ms > 0),
            late: last_human.filter(|_| saved.draft_ended),
            held: saved.held,
            held_human: saved.held_human,
            draft: saved.draft,
            pasting: saved.pasting,
            sequence: saved.sequence,
            draft_ended: saved.draft_ended,
            ..Self::default()
        }
    }

    /// How long the person must still pause; a message can follow their Enter or clear at once.
    fn wait(&self, quiet: Duration, submits: bool) -> Duration {
        let Some(at) = self.last_human else { return Duration::ZERO };
        let quiet = if submits && self.draft_ended { PASTE_GAP } else { quiet };
        quiet.saturating_sub(at.elapsed())
    }

    fn add(&mut self, characters: usize) {
        self.draft = self.draft.saturating_add(characters);
        self.added = Some(Instant::now());
    }

    fn key(&mut self, code: u32, modifiers: u32) {
        self.typed = true;
        self.draft_ended = false;
        let modifiers = modifiers.saturating_sub(1) & !0xc0;
        match (code, modifiers + 1) {
            (13 | 3 | 21, 1) | (99 | 117, 5) => {
                self.draft = 0;
                self.draft_ended = true;
                if code == 13 {
                    self.late = Some(Instant::now());
                }
            }
            (8 | 127, 1) => self.draft = self.draft.saturating_sub(1),
            (32..=0x10ffff, 1 | 2)
                if char::from_u32(code).is_some_and(|c| !c.is_control()) && !(57344..=63743).contains(&code) =>
            {
                self.add(1);
            }
            _ => {}
        }
    }

    /// Common CSI-u and Win32 press forms; other terminal sequences type no text.
    fn escape(&mut self) {
        let seq = &self.sequence;
        // Focus and mouse reports: the person only looked.
        self.typed |= !(matches!(seq.as_slice(), b"\x1b[I" | b"\x1b[O")
            || seq.starts_with(b"\x1b[M")
            || seq.starts_with(b"\x1b[<"));
        if seq == b"\x1b[200~" {
            self.pasting = true;
        } else if seq.starts_with(b"\x1b[") && seq.ends_with(b"_") {
            let Ok(body) = std::str::from_utf8(&seq[2..seq.len() - 1]) else { return };
            // Omitted fields default to zero, the repeat count to one.
            let mut params = [0, 0, 0, 0, 0, 1];
            let mut fields = body.split(';');
            for (param, field) in params.iter_mut().zip(&mut fields) {
                if !field.is_empty() {
                    let Ok(value) = field.parse::<u32>() else { return };
                    *param = value;
                }
            }
            if fields.next().is_some() {
                return;
            }
            let [_, _, code, down, control, repeat] = &params;
            if *down == 0 || *repeat == 0 || (0xdc00..=0xdfff).contains(code) {
                return;
            }
            // UnicodeChar can be a UTF-16 pair: count its leading event once.
            let code = if (0xd800..=0xdbff).contains(code) { 0xfffd } else { *code };
            // AltGr arrives as Ctrl+Alt with the character it typed.
            let altgr = control & 3 != 0 && control & 12 != 0 && code >= 32;
            let modifiers = if altgr {
                1
            } else {
                1 + u32::from(control & 16 != 0)
                    + 2 * u32::from(control & 3 != 0)
                    + 4 * u32::from(control & 12 != 0 && !matches!(code, 3 | 21))
            };
            let before = self.draft;
            self.key(code, modifiers);
            let repeats = (*repeat - 1) as usize;
            if self.draft > before {
                self.add(repeats);
            } else if self.draft < before && !self.draft_ended {
                self.draft = self.draft.saturating_sub(repeats);
            }
            return;
        } else if seq.starts_with(b"\x1b[") && seq.ends_with(b"u") {
            let Ok(body) = std::str::from_utf8(&seq[2..seq.len() - 1]) else { return };
            let mut params = body.split(';');
            let code = params.next().and_then(|p| p.split(':').next()?.parse::<u32>().ok());
            let mut mods = params.next().unwrap_or("").split(':');
            let modifiers = mods.next().filter(|s| !s.is_empty()).unwrap_or("1").parse::<u32>().ok();
            let event = mods.next().unwrap_or("1");
            // Releases do not type another character.
            if event == "3" {
                return;
            }
            if let (Some(code), Some(modifiers)) = (code, modifiers) {
                self.key(code, modifiers);
            }
            return;
        }
        self.draft_ended = false;
    }

    fn track(&mut self, bytes: &[u8], viewer: Option<(&Arc<Conn>, u32)>) {
        let same_viewer = match (&self.viewer, viewer) {
            (None, None) => true,
            (Some((last, old)), Some((conn, channel))) => *old == channel && last.as_ptr() == Arc::as_ptr(conn),
            _ => false,
        };
        if !same_viewer {
            self.reply = None;
            self.viewer = viewer.map(|(conn, channel)| (Arc::downgrade(conn), channel));
        }
        for (index, &b) in bytes.iter().enumerate() {
            if let Some(reply) = &mut self.reply {
                let after_esc = self.sequence == b"\x1b";
                match (reply.kind, after_esc, b) {
                    (ReplyKind::OscStart | ReplyKind::OscCode, _, b'0'..=b'9') => reply.kind = ReplyKind::OscCode,
                    (ReplyKind::OscCode, _, b';') => reply.kind = ReplyKind::OscBody,
                    (ReplyKind::OscStart | ReplyKind::OscCode, _, _) => self.reply = None,
                    (_, true, b'\\') | (ReplyKind::OscBody, false, 0x07) => {
                        // `typed` stays: where the prompt can be read, that decides.
                        (self.draft, self.draft_ended, self.added) = (reply.draft, reply.draft_ended, reply.added);
                        self.sequence.clear();
                        self.reply = None;
                        continue;
                    }
                    (_, true, _) => self.reply = None,
                    (_, false, 0x1b) => {}
                    (_, false, b) if b.is_ascii_control() => self.reply = None,
                    _ => {}
                }
            }
            if self.pasting {
                if b == 0x1b || !self.sequence.is_empty() {
                    self.sequence.push(b);
                    if self.sequence == b"\x1b[201~" {
                        self.pasting = false;
                        self.sequence.clear();
                    } else if !b"\x1b[201~".starts_with(&self.sequence) {
                        let restart = b == 0x1b;
                        self.add(self.sequence.iter().filter(|b| **b & 0xc0 != 0x80).count() - usize::from(restart));
                        self.sequence.clear();
                        if restart {
                            self.sequence.push(b);
                        }
                    }
                } else if b & 0xc0 != 0x80 {
                    self.add(1);
                }
                self.draft_ended = false;
            } else if self.sequence == b"\x1b" && (b == 0x1b || (index == 0 && (b < 0x20 || b == 0x7f))) {
                self.sequence.clear();
                if b == 0x1b {
                    self.sequence.push(b);
                    self.draft_ended = false;
                } else {
                    self.key(b.into(), 1);
                }
            } else if b == 0x1b || !self.sequence.is_empty() {
                self.sequence.push(b);
                let seq = &self.sequence;
                let complete = match seq.as_slice() {
                    [0x1b] | [0x1b, b'[' | b'O'] => false,
                    [0x1b, opener @ (b'P' | b'X' | b']' | b'^' | b'_')] if index != 0 || same_viewer => {
                        // An Alt key sends the same two bytes: later keys count until an end completes the reply.
                        self.reply = Some(ReplyStart {
                            kind: if *opener == b']' { ReplyKind::OscStart } else { ReplyKind::StOnly },
                            draft: self.draft,
                            draft_ended: self.draft_ended,
                            added: self.added,
                        });
                        true
                    }
                    [0x1b, b'[', b'M', ..] => seq.len() >= 6, // X10 mouse coordinates
                    [0x1b, b'[', ..] => (0x40..=0x7e).contains(&b),
                    _ => true,
                };
                if complete || self.sequence.len() >= 128 {
                    self.escape();
                    self.sequence.clear();
                }
            } else if b < 0x80 {
                self.key(b.into(), 1);
            } else if b & 0xc0 != 0x80 {
                self.typed = true;
                self.draft_ended = false;
                self.add(1);
            }
        }
        // Esc alone stays unfinished here, and can bring a sent message back.
        self.typed |= self.sequence == b"\x1b";
    }
    /// A person pressed keys while an agent's input was going in.
    pub fn has_held(&self) -> bool {
        self.held_human
    }

    /// Starts or ends an agent's input; ending returns the viewer bytes held meanwhile.
    pub fn set_busy(&mut self, busy: bool) -> Vec<u8> {
        self.busy = busy;
        if busy {
            Vec::new()
        } else {
            // The program gets these keys only now: until it has drawn them, they count as just pressed.
            if std::mem::take(&mut self.held_human) {
                let now = Some(Instant::now());
                (self.last_human, self.late) = (now, now);
                self.added = now.filter(|_| self.draft > 0);
            }
            std::mem::take(&mut self.held)
        }
    }

    /// Viewer bytes: straight through, or held while an agent types.
    /// Only human input resets the quiet period.
    pub fn viewer(&mut self, bytes: &[u8], human: bool) -> Vec<u8> {
        self.viewer_from(bytes, human, None)
    }

    pub(crate) fn viewer_from(&mut self, bytes: &[u8], human: bool, viewer: Option<(&Arc<Conn>, u32)>) -> Vec<u8> {
        if human {
            self.last_human = Some(Instant::now());
            self.track(bytes, viewer);
        }
        if self.busy {
            self.held_human |= human && !bytes.is_empty();
            self.held.extend_from_slice(bytes);
            Vec::new()
        } else {
            bytes.to_vec()
        }
    }
}

pub enum Step {
    FirstTask(Vec<u8>),
    Write(Vec<u8>),
    Pause(Duration),
    EndDraft(Vec<u8>),
}

pub(crate) fn env_ms(var: &str, default: u64) -> Duration {
    Duration::from_millis(std::env::var(var).ok().and_then(|v| v.parse().ok()).unwrap_or(default))
}

/// How long a person must have stopped typing before an agent's send goes in.
pub fn quiet() -> Duration {
    env_ms("ASM_QUIET_MS", 3000)
}

/// What the prompt of the agent in `t` holds; None: a program whose prompt is not read.
fn prompt(st: &State, t: &Terminal) -> Option<Prompt> {
    let agent = prompt::agent(t)?;
    Some(st.screens.get(&t.id()).map_or(Prompt::Unreadable, |s| prompt::read(agent, &s.cells())))
}

/// Keeps in the record what a killed core would forget with its gates: a person typed here, and the prompt was
/// readable. Returns whether the record changed.
pub(crate) fn record_typing(st: &mut State, id: u32) -> bool {
    if !st.gates.get(&id).is_some_and(|g| g.typed) {
        return false;
    }
    let Some(t) = st.reg.terminals.get(&id) else { return false };
    let before = (t.typed, t.prompt_read);
    let now = (true, t.prompt_read || prompt(st, t).is_some_and(|p| p != Prompt::Unreadable));
    let t = st.reg.terminals.get_mut(&id).expect("just read");
    (t.typed, t.prompt_read) = now;
    now != before
}

/// How long a message must still wait before the prompt decides.
fn pause(st: &State, t: &Terminal, quiet: Duration) -> Duration {
    let Some(gate) = st.gates.get(&t.id()) else { return Duration::ZERO };
    if gate.busy {
        return TURN; // what is on the screen may be another sender's paste
    }
    let late = gate.late.filter(|_| t.typed && prompt::agent(t).is_some());
    gate.wait(quiet, true).max(late.map_or(Duration::ZERO, |at| AFTER_SEND.saturating_sub(at.elapsed())))
}

/// A key that added text is not on the screen yet. Without any output since the core started, all was drawn before.
fn undrawn(st: &State, id: u32, gate: &Gate) -> bool {
    gate.draft > 0 && st.last_output.get(&id).is_some_and(|drawn| gate.added.is_some_and(|added| added > *drawn))
}

fn blocked(t: &Terminal) -> bool {
    t.status.as_ref().is_some_and(|s| s.state == "blocked")
}

/// Whether Enter would send a person's text.
fn enter_sends(st: &State, t: &Terminal) -> bool {
    let Some(gate) = st.gates.get(&t.id()) else { return t.typed && matches!(prompt(st, t), Some(Prompt::Text(_))) };
    let counted = gate.draft > 0 && !blocked(t);
    match prompt(st, t) {
        None => counted,
        Some(_) if !t.typed => false,
        Some(Prompt::Text(_)) => true,
        Some(_) if undrawn(st, t.id(), gate) => true,
        Some(Prompt::Unreadable) => counted,
        Some(Prompt::Empty) => false,
    }
}

/// Whether a message can go into `t` now. It reads the screen, under the core's one lock: not for each turn of a wait.
pub(crate) fn way(st: &State, t: &Terminal, quiet: Duration) -> Way {
    let none = Gate::default();
    let gate = st.gates.get(&t.id()).unwrap_or(&none);
    let left = pause(st, t, quiet);
    let wait = if left.is_zero() { Way::Clear } else { Way::Quiet(left) };
    if gate.busy {
        return wait;
    }
    let held = match prompt::agent(t) {
        None => gate.draft > 0,
        Some(_) if !t.typed => false,
        Some(_) if gate.late.is_some_and(|at| at.elapsed() < AFTER_SEND) => return wait,
        Some(_) if undrawn(st, t.id(), gate) => true,
        Some(_) => match prompt(st, t) {
            Some(Prompt::Text(_)) => true,
            // An editor or a history view over a prompt that was readable before: what it holds is unknown.
            Some(Prompt::Unreadable) if !blocked(t) => t.prompt_read || gate.draft > 0,
            _ => false,
        },
    };
    if held { Way::Draft } else { wait }
}

fn draft() -> RpcError {
    not_typed(DRAFT)
}

fn not_typed(why: &str) -> RpcError {
    RpcError::new("draft", why, "It can go in once they send or clear it.")
}

fn finished(id: u32) -> RpcError {
    let t = crate::terminals::address(id);
    RpcError::new("finished", format!("{t} has finished"), format!("asm read {t}"))
}

fn is_blocked(t: &Terminal) -> RpcError {
    let (id, kind) = (crate::terminals::address(t.id()), t.status.as_ref().and_then(|s| s.kind.as_deref()));
    RpcError::new(
        "blocked",
        format!("{id} is blocked ({})", kind.unwrap_or("waiting")),
        format!("typing would answer its dialog; read its screen first (asm read {id}), or --force"),
    )
}

/// Whether the screen shows all that went into `t`, and the person has stopped typing.
fn still(st: &State, t: &Terminal) -> bool {
    st.gates.get(&t.id()).is_none_or(|gate| {
        !gate.busy
            && gate.late.is_none_or(|at| at.elapsed() >= AFTER_SEND)
            && gate.last_human.is_none_or(|at| at.elapsed() >= LAST_KEY)
            && !undrawn(st, t.id(), gate)
    })
}

/// A message as it is typed: the paste, the pause after it, and the key that submits it.
fn message(st: &State, t: &Terminal, text: &str) -> Result<(Vec<u8>, Duration, Vec<u8>), RpcError> {
    let screen = st.screens.get(&t.id()).expect("live terminal has a screen");
    // A template may say how its agent submits (default: Enter after 200 ms).
    let submit = match &t.submit {
        Some(key) => crate::keys::encode(screen, key)?,
        None => b"\r".to_vec(),
    };
    let gap = t.paste_gap_ms.map_or(PASTE_GAP, Duration::from_millis);
    Ok((paste(screen.dec_mode(2004), text), gap, submit))
}

/// How long `send` watches for the program to start working.
fn started_window() -> Duration {
    env_ms("ASM_STARTED_MS", 5000)
}

fn working(t: &Terminal) -> bool {
    t.status.as_ref().is_some_and(|s| s.state == "working")
}

fn state_word(t: &Terminal) -> Option<String> {
    t.status.as_ref().map(|s| s.state.clone())
}

/// A paste the way a terminal sends one: bracketed when the program asked.
pub fn paste(bracketed: bool, text: &str) -> Vec<u8> {
    let text = text.replace("\x1b[201~", "");
    if bracketed { format!("\x1b[200~{text}\x1b[201~").into_bytes() } else { text.into_bytes() }
}

pub struct Sent {
    pub status: Option<String>,
    pub turn: u64,
    /// Whether it went `working` soon after; None when it never reports status.
    pub started: Option<bool>,
}

pub enum Interrupted {
    Stopped,
    Exited,
    StillWorking,
    Unknown,
}

type Queue = std::sync::Arc<tokio::sync::Mutex<()>>;

impl Core {
    /// Where the keys and the messages for `id` wait their turn; none is kept for a terminal that has gone.
    fn turns(&self, id: u32) -> Result<(Queue, Queue), RpcError> {
        let mut st = self.lock();
        st.reg.terminals.get(&id).filter(|t| t.is_live()).ok_or_else(|| finished(id))?;
        Ok((st.queues.entry(id).or_default().clone(), st.sends.entry(id).or_default().clone()))
    }

    /// Types `steps` (built by `prepare` from the live state) into terminal `id`.
    /// `quiet`: how long a person must have stopped typing first.
    /// `submits`: refused with `draft` while their unsent text is in the prompt; goes in at once after they clear it.
    pub async fn type_in<T>(
        &self,
        id: u32,
        quiet: Duration,
        submits: bool,
        prepare: impl FnOnce(&State, &Terminal) -> Result<(T, Vec<Step>), RpcError>,
    ) -> Result<T, RpcError> {
        // Refused before it waits behind other senders.
        if submits && self.judge(id, quiet) == Some(Way::Draft) {
            return Err(draft());
        }
        let (queue, sends) = self.turns(id)?;
        let _send_turn = if submits { Some(sends.lock().await) } else { None };
        let (out, steps, enters, _turn) = 'waiting: loop {
            if submits {
                let mut pressed = None;
                loop {
                    crate::server::check_cancelled()?;
                    let (key, left) = {
                        let st = self.lock();
                        let Some(t) = st.reg.terminals.get(&id).filter(|t| t.is_live()) else { break };
                        (st.gates.get(&id).and_then(|g| g.last_human), pause(&st, t, quiet))
                    };
                    if left.is_zero() {
                        break;
                    }
                    if pressed.replace(key) != Some(key) && self.judge(id, quiet) == Some(Way::Draft) {
                        return Err(draft());
                    }
                    tokio::time::sleep(left.min(TURN)).await;
                }
            }
            let turn = queue.lock().await;
            loop {
                if submits {
                    crate::server::check_cancelled()?;
                }
                let left = {
                    let mut st = self.lock();
                    let t = st.reg.terminals.get(&id).filter(|t| t.is_live()).ok_or_else(|| finished(id))?;
                    st.check_reach(t)?;
                    let left = if submits {
                        match way(&st, t, quiet) {
                            Way::Clear => Duration::ZERO,
                            Way::Quiet(left) => left,
                            Way::Draft => return Err(draft()),
                        }
                    } else {
                        st.gates.get(&id).map_or(Duration::ZERO, |g| g.wait(quiet, false))
                    };
                    if left.is_zero() {
                        let prepared = prepare(&st, t)?;
                        let gate = st.gates.entry(id).or_default();
                        gate.busy = true;
                        let ends_draft = prepared.1.iter().any(|step| matches!(step, Step::EndDraft(_)));
                        if submits || ends_draft {
                            gate.draft = 0;
                            gate.reply = None;
                        }
                        if ends_draft {
                            gate.draft_ended = true;
                        }
                        break 'waiting (prepared.0, prepared.1, submits || ends_draft, turn);
                    }
                    left
                };
                if submits {
                    drop(turn);
                    continue 'waiting;
                }
                tokio::time::sleep(left.min(TURN)).await;
            }
        };
        for step in steps {
            match step {
                Step::FirstTask(bytes) => {
                    let mut st = self.lock();
                    if st.link(id).is_some() {
                        if let Some(t) = st.reg.terminals.get_mut(&id) {
                            t.first_task_turn = Some(t.turn);
                        }
                        st.link(id).expect("delivery link").input(id, &bytes);
                        self.save(&st);
                        self.changed.notify_waiters();
                    }
                }
                Step::Write(bytes) | Step::EndDraft(bytes) => {
                    if let Some(link) = self.lock().link(id) {
                        link.input(id, &bytes);
                    }
                }
                Step::Pause(d) => tokio::time::sleep(d).await,
            }
        }
        let mut st = self.lock();
        let gate = st.gates.entry(id).or_default();
        let held = gate.set_busy(false);
        if enters {
            gate.late = Some(Instant::now());
        }
        if let Some(link) = st.link(id) {
            link.input(id, &held);
        }
        Ok(out)
    }

    fn check_reach(&self, id: u32) -> Result<(), RpcError> {
        let st = self.lock();
        st.reg.terminals.get(&id).map_or(Ok(()), |t| st.check_reach(t))
    }

    /// `way` for terminal `id`; None when it isn't live.
    fn judge(&self, id: u32, quiet: Duration) -> Option<Way> {
        let st = self.lock();
        st.reg.terminals.get(&id).filter(|t| t.is_live()).map(|t| way(&st, t, quiet))
    }

    /// Paste + Enter, after a person has paused typing. Refuses while their unsent text is in the prompt, and a
    /// blocked program (typing would answer its dialog) unless `force`.
    pub async fn send(&self, id: u32, text: &str, force: bool, only_if: Option<&str>) -> Result<Sent, RpcError> {
        self.send_message(id, text, force, only_if, false).await
    }

    pub(crate) async fn send_first_task(&self, id: u32, text: &str) -> Result<Sent, RpcError> {
        self.send_message(id, text, false, None, true).await
    }

    async fn send_message(
        &self,
        id: u32,
        text: &str,
        force: bool,
        only_if: Option<&str>,
        first_task: bool,
    ) -> Result<Sent, RpcError> {
        self.check_reach(id)?;
        self.settle(id).await?;
        let (status, turn, reported) = self
            .type_in(id, quiet(), true, |st, t| {
                let word = state_word(t);
                if word.as_deref() == Some("blocked") && !force {
                    return Err(is_blocked(t));
                }
                if let Some(want) = only_if
                    && word.as_deref() != Some(want)
                {
                    return Err(RpcError::new(
                        "status_mismatch",
                        format!(
                            "{} is {}, not {want}",
                            crate::terminals::address(id),
                            word.as_deref().unwrap_or("silent")
                        ),
                        "nothing was typed",
                    ));
                }
                let (bytes, gap, submit) = message(st, t, text)?;
                let paste = if first_task { Step::FirstTask(bytes) } else { Step::Write(bytes) };
                let steps = vec![paste, Step::Pause(gap), Step::Write(submit)];
                Ok(((word, t.turn, t.reported), steps))
            })
            .await?;
        Ok(Sent { status, turn, started: self.started(id, turn, reported).await })
    }

    /// Whether `id` went to work on what was sent in `turn`; None when it never reports status.
    async fn started(&self, id: u32, turn: u64, reported: bool) -> Option<bool> {
        if reported {
            let went =
                |st: &State| st.reg.terminals.get(&id).is_none_or(|t| t.turn > turn || working(t) || !t.is_live());
            self.wait_for(started_window(), went).await;
            let st = self.lock();
            Some(st.reg.terminals.get(&id).is_some_and(|t| t.turn > turn || working(t)))
        } else {
            None
        }
    }

    /// Send now: sets the person's unsent text aside with the agent's own key, then types. It types only into an
    /// empty prompt, and holds the keys they press until it is done.
    pub async fn send_aside(&self, id: u32, text: &str) -> Result<(Sent, Option<TextAfter>), RpcError> {
        self.check_reach(id)?;
        self.settle(id).await?;
        let until = tokio::time::Instant::now() + STILL_MAX;
        let (queue, sends) = self.turns(id)?;
        let _send_turn = tokio::time::timeout_at(until, sends.lock()).await.map_err(|_| draft())?;
        let (status, turn, reported, agent, mine, counted, _turn) = loop {
            crate::server::check_cancelled()?;
            let keys_turn = tokio::time::timeout_at(until, queue.lock()).await.map_err(|_| draft())?;
            {
                let mut st = self.lock();
                let t = st.reg.terminals.get(&id).filter(|t| t.is_live()).ok_or_else(|| finished(id))?;
                st.check_reach(t)?;
                if still(&st, t) {
                    if blocked(t) {
                        return Err(is_blocked(t));
                    }
                    let (agent, sent) = (prompt::agent(t), (state_word(t), t.turn, t.reported));
                    let screen = st.screens.get(&id).expect("live terminal has a screen");
                    let key = match prompt(&st, t) {
                        None if st.gates.get(&id).is_some_and(|g| g.draft > 0) => return Err(draft()),
                        None | Some(Prompt::Empty) => None,
                        Some(Prompt::Unreadable) => return Err(not_typed(prompt::STAYS)),
                        // Claude Code puts the text back by itself. Ctrl+C would stop its work.
                        Some(Prompt::Text(text)) if agent == Some(prompt::Agent::Claude) => {
                            prompt::can_set_aside(&screen.cells()).map_err(not_typed)?;
                            Some((text, crate::keys::encode(screen, "ctrl+s")?))
                        }
                        // With text in Codex's prompt it clears that, also during a turn.
                        Some(Prompt::Text(text)) => Some((text, crate::keys::encode(screen, "ctrl+c")?)),
                    };
                    let gate = st.gates.entry(id).or_default();
                    gate.busy = true;
                    // In Claude Code the text returns, so what was counted stays counted.
                    let returns = key.is_some() && agent == Some(prompt::Agent::Claude);
                    let counted = if returns {
                        0
                    } else {
                        gate.reply = None;
                        std::mem::take(&mut gate.draft)
                    };
                    let mine = key.map(|(text, bytes)| {
                        if let Some(link) = st.link(id) {
                            link.input(id, &bytes);
                        }
                        text
                    });
                    break (sent.0, sent.1, sent.2, agent, mine, counted, keys_turn);
                }
            }
            drop(keys_turn);
            if tokio::time::Instant::now() >= until {
                return Err(draft());
            }
            tokio::time::sleep(TURN).await;
        };
        let typed = self.type_cleared(id, text).await;
        let after = match (&mine, agent) {
            (Some(mine), Some(prompt::Agent::Claude)) if typed.is_ok() => Some(self.returns(id, mine).await),
            (Some(_), _) => Some(TextAfter::History),
            _ => None,
        };
        {
            let mut st = self.lock();
            let gate = st.gates.entry(id).or_default();
            if typed.is_err() {
                gate.draft = gate.draft.saturating_add(counted);
            }
            let held = gate.set_busy(false);
            if let Some(link) = st.link(id) {
                link.input(id, &held);
            }
        }
        typed?;
        Ok((Sent { status, turn, started: self.started(id, turn, reported).await }, after))
    }

    /// Types once the prompt is empty; refused when it doesn't become so.
    async fn type_cleared(&self, id: u32, text: &str) -> Result<(), RpcError> {
        let until = Instant::now() + ASIDE_MAX;
        let (gap, submit) = loop {
            {
                let st = self.lock();
                let t = st.reg.terminals.get(&id).filter(|t| t.is_live()).ok_or_else(|| finished(id))?;
                if !blocked(t) && matches!(prompt(&st, t), None | Some(Prompt::Empty)) {
                    let (bytes, gap, submit) = message(&st, t, text)?;
                    if let Some(link) = st.link(id) {
                        link.input(id, &bytes);
                    }
                    break (gap, submit);
                }
            }
            if Instant::now() >= until {
                return Err(not_typed(prompt::STAYS));
            }
            tokio::time::sleep(READ_EVERY).await;
        };
        tokio::time::sleep(gap).await;
        let mut st = self.lock();
        if let Some(link) = st.link(id) {
            link.input(id, &submit);
        }
        st.gates.entry(id).or_default().late = Some(Instant::now());
        Ok(())
    }

    /// Reads Claude Code's prompt after an Enter until it holds the person's text again: the message, drawn until it
    /// is sent, is not it.
    async fn returns(&self, id: u32, mine: &str) -> TextAfter {
        let until = Instant::now() + AFTER_SEND;
        loop {
            let now = {
                let st = self.lock();
                st.reg.terminals.get(&id).and_then(|t| prompt(&st, t))
            };
            if now.is_some_and(|p| matches!(p, Prompt::Text(text) if text == mine)) {
                return TextAfter::Back;
            }
            if Instant::now() >= until {
                return TextAfter::Away;
            }
            tokio::time::sleep(READ_EVERY).await;
        }
    }

    /// A starting agent can report before it is ready for a paste (Pi swaps its
    /// input box right after its first report and drops a paste in flight):
    /// in its first seconds, wait until its screen has been still a moment.
    async fn settle(&self, id: u32) -> Result<(), RpcError> {
        let deadline = Instant::now() + SETTLE_MAX;
        loop {
            let ready = {
                let st = self.lock();
                let age = st
                    .reg
                    .terminals
                    .get(&id)
                    .map(|t| Duration::from_millis(crate::runtime::now_ms().saturating_sub(t.created_ms)));
                age.is_none_or(|age| {
                    age >= Duration::from_millis(STARTUP_MS)
                        || st.last_output.get(&id).map_or(age, Instant::elapsed) >= env_ms("ASM_SETTLE_MS", 800)
                })
            };
            if ready {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err(RpcError::new(
                    "unavailable",
                    format!("{} is still starting: its output has not settled", crate::terminals::address(id)),
                    format!("nothing was typed; check asm read {}, then retry", crate::terminals::address(id)),
                ));
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// Named keys, after a person has paused typing. Enter is refused while it would send their text.
    pub async fn keys(&self, id: u32, names: &[String]) -> Result<(Option<String>, u64), RpcError> {
        self.type_in(id, quiet(), false, |st, t| {
            let screen = st.screens.get(&id).expect("live terminal has a screen");
            let enter = crate::keys::encode(screen, "enter")?;
            let mut steps = Vec::new();
            for name in names {
                let bytes = crate::keys::encode(screen, name)?;
                if bytes == enter && enter_sends(st, t) {
                    return Err(draft());
                }
                let mut key = Gate::default();
                key.track(&bytes, None);
                steps.push(if key.draft_ended { Step::EndDraft(bytes) } else { Step::Write(bytes) });
                steps.push(Step::Pause(KEY_GAP));
            }
            Ok(((state_word(t), t.turn), steps))
        })
        .await
    }

    /// Esc for programs that report status, else ctrl+c; then watch what happens.
    pub async fn interrupt(&self, id: u32, timeout: Duration) -> Result<(Interrupted, String), RpcError> {
        let (reported, pid) = {
            let st = self.lock();
            let t = st.reg.terminals.get(&id).ok_or_else(|| RpcError::new("not_found", "terminal removed", ""))?;
            st.check_reach(t)?;
            (t.reported, t.pid.unwrap_or(0) as i32)
        };
        let before = if reported { -1 } else { self.foreground(id).await };
        let key = self
            .type_in(id, Duration::ZERO, false, |st, t| {
                let default = if reported { "esc" } else { "ctrl+c" };
                let key = t.stop.clone().unwrap_or_else(|| default.into());
                let screen = st.screens.get(&id).expect("live terminal has a screen");
                let bytes = crate::keys::encode(screen, &key)?;
                Ok((key, vec![Step::Write(bytes)]))
            })
            .await?;
        let live = |st: &State| st.reg.terminals.get(&id).is_some_and(|t| t.is_live());
        if reported {
            let settled = |st: &State| st.reg.terminals.get(&id).is_none_or(|t| !t.is_live() || !working(t));
            self.wait_for(timeout, settled).await;
            let st = self.lock();
            let outcome = match st.reg.terminals.get(&id) {
                Some(t) if !t.is_live() => Interrupted::Exited,
                Some(t) if working(t) => Interrupted::StillWorking,
                _ => Interrupted::Stopped,
            };
            return Ok((outcome, key));
        }
        // No status reports: a shell that gets the terminal back has stopped its job.
        let deadline = Instant::now() + timeout;
        loop {
            if !live(&self.lock()) {
                return Ok((Interrupted::Exited, key));
            }
            if before != pid && self.foreground(id).await == pid {
                return Ok((Interrupted::Stopped, key));
            }
            if Instant::now() >= deadline {
                return Ok((Interrupted::Unknown, key));
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// The process group in the foreground of terminal `id`, or -1.
    pub(crate) async fn foreground(&self, id: u32) -> i32 {
        let (tx, rx) = tokio::sync::oneshot::channel();
        {
            let mut st = self.lock();
            st.foreground.entry(id).or_default().push(tx);
            let Some(link) = st.link(id) else { return -1 };
            link.send(&proto::frame(proto::FOREGROUND, id, &[]));
        }
        tokio::time::timeout(Duration::from_secs(1), rx).await.ok().and_then(Result::ok).unwrap_or(-1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_replies_preserve_the_human_quiet_gate() {
        let mut gate = Gate::default();
        assert_eq!(gate.viewer(b"reply", false), b"reply");
        assert!(gate.last_human.is_none());
        gate.viewer(b"x", true);
        let human = gate.last_human;
        gate.set_busy(true);
        assert!(gate.viewer(b"automatic", false).is_empty());
        assert!(!gate.has_held(), "automatic replies are not a person interrupting a scroll");
        assert_eq!(gate.last_human, human);
        gate.viewer(b"typed", true);
        assert!(gate.has_held());
        assert_eq!(gate.set_busy(false), b"automatictyped");
        assert!(!gate.has_held());
    }

    /// A core's state with one plain program, where a person typed as `gate` says.
    fn with_gate(gate: Gate) -> (State, Terminal) {
        let mut st = State::default();
        let new = crate::terminals::NewTerminal { argv: vec!["sh".into()], ..Default::default() };
        let id = st.reg.create(new, 0).unwrap();
        st.gates.insert(id, gate);
        let t = st.reg.terminals[&id].clone();
        (st, t)
    }

    #[test]
    fn a_draft_lasts_until_sent_or_cleared_in_legacy_and_kitty_modes() {
        let draft = |chunks: &[&[u8]]| {
            let mut g = Gate::default();
            for chunk in chunks {
                g.viewer(chunk, true);
            }
            g.draft
        };
        assert_eq!(draft(&[b"hey", "é".as_bytes()]), 4);
        for clear in [b"\r".as_slice(), b"\x03", b"\x15", b"\x1b[13u", b"\x1b[99;5u", b"\x1b[117;5:1u"] {
            assert_eq!(draft(&[b"hey", clear]), 0, "{clear:?}");
        }
        assert_eq!(draft(&[b"hi\x7f\x08\x7f"]), 0);
        assert_eq!(draft(&[b"\x1b[97u\x1b[98;;98u\x1b[127u"]), 1);
        assert_eq!(draft(&[b"\x1b[97;1:1u\x1b[97;1:2u\x1b[97;1:3u"]), 2);
        assert_eq!(draft(&[b"\x1b[97;129u\x1b[97;129:2u\x7f"]), 1);
        assert_eq!(draft(&[b"hey\x1b[99;133u"]), 0);
        assert_eq!(draft(&[b"hey\x1b", b"\r"]), 0);
        assert_eq!(draft(&[b"hey\x1b\r"]), 3, "legacy shift+enter does not submit");
        assert_eq!(draft(&[b"\x1b", b"\x1b[200~a\r\x1b[201~"]), 2);
        assert_eq!(draft(&[b"hey\x1b[13;1:3u\x1b[99;5:3u"]), 3);
        assert_eq!(draft(&[b"\x1b[A\x1bOB\x1bb\x1b[120;3u\x1b[13;2u\x1b[I\x1b[<0;1;1M"]), 0);
        assert_eq!(draft(&[b"\x1b[M !!"]), 0, "legacy mouse report");
        assert_eq!(draft(&[b"\x1b[200~a\rb\x1b[201~"]), 3, "pasted Enter does not submit");
        assert_eq!(draft(&[b"\x1b[200~a\x1b\x1b[201~\r"]), 0, "pasted Esc before end");
        assert_eq!(draft(&[b"\x1b[20", b"0~ab\x1b[20", b"1~\x1b[13", b"u"]), 0, "fragmented sequences");
        let mut g = Gate::default();
        g.viewer(b"automatic", false);
        assert_eq!(g.draft, 0);
        g.viewer(b"x", true);
        g.viewer(b"\r", false);
        assert_eq!(g.draft, 1);
        g.viewer(b"\x1b[99;5u", true);
        assert!(!g.wait(Duration::from_secs(3), true).is_zero());
        g.last_human = Some(Instant::now() - PASTE_GAP);
        assert!(g.wait(Duration::from_secs(3), true).is_zero());
        assert!(!g.wait(Duration::from_secs(3), false).is_zero(), "keys keep their quiet wait");
        g.viewer(b"\x1b[A", true);
        assert!(!g.wait(Duration::from_secs(3), true).is_zero(), "other keys keep the quiet wait");
        g.viewer(b"x", true);
        g.last_human = Some(Instant::now() - Duration::from_secs(61));
        let (st, t) = with_gate(g);
        assert_eq!(way(&st, &t, Duration::from_secs(3)), Way::Draft, "a draft never expires");
    }

    #[test]
    fn terminal_reply_strings_sent_as_typing_leave_no_draft() {
        let draft = |chunks: &[&[u8]]| {
            let mut g = Gate::default();
            for chunk in chunks {
                g.viewer(chunk, true);
            }
            g.draft
        };
        let mut g = Gate::default();
        g.viewer(b"\x1b_Gi=31;OK\x1b\\", true);
        g.last_human = Some(Instant::now() - Duration::from_secs(3));
        let (st, t) = with_gate(g);
        assert_eq!(way(&st, &t, Duration::from_secs(3)), Way::Clear, "a reply holds no send");
        for reply in [
            b"\x1b]11;rgb:1e1e/1e1e/2e2e\x07".as_slice(),
            b"\x1b]11;rgb:1e1e/1e1e/2e2e\x1b\\",
            b"\x1bP1+r544e=78\x1b\\",
        ] {
            assert_eq!(draft(&[reply]), 0, "{reply:?}");
        }
        assert_eq!(draft(&[b"\x1b_Gi=3", b"1;OK\x1b", b"\\hi"]), 2, "a fragmented reply, then typing");
        assert_eq!(draft(&[&[b"\x1b]52;c;".as_slice(), &[b'A'; 300], b"\x07"].concat()]), 0, "a long reply");
        assert_eq!(draft(&[b"\x1b]0;x\x1b[97u"]), 4, "another escape leaves ordinary typing counted");
        assert_eq!(draft(&[b"\x1b]", b"hi"]), 2, "alone it is Alt+]: what follows is typing");
    }

    #[test]
    fn incomplete_reply_strings_keep_draft_protection() {
        let mut g = Gate::default();
        g.viewer(b"\x1b]hi", true);
        g.viewer(b"there", true);
        g.viewer(b"\x07", true);
        assert_eq!(g.draft, 7);
        g.viewer(b"\x15", true);
        assert_eq!(g.draft, 0);
        assert!(g.draft_ended);
    }

    #[test]
    fn a_reply_can_be_split_after_the_opener_and_keeps_the_draft_before_it() {
        let mut g = Gate::default();
        g.viewer(b"hi", true);
        let added = g.added;
        for byte in b"\x1b_Gi=31;OK\x1b\\" {
            g.viewer(std::slice::from_ref(byte), true);
        }
        assert_eq!(g.draft, 2);
        assert_eq!(g.added, added, "the program has not drawn less of the person's text");
        assert!(g.typed, "a person typed here");
    }

    #[test]
    fn a_different_viewer_cannot_finish_a_reply_string() {
        let first = Arc::new(Conn::default());
        let second = Arc::new(Conn::default());
        let mut g = Gate::default();
        g.viewer_from(b"\x1b]11;hi", true, Some((&first, 1)));
        g.viewer_from(b"there\x1b\\", true, Some((&second, 1)));
        assert_eq!(g.draft, 10);

        let mut g = Gate::default();
        g.viewer_from(b"\x1b", true, Some((&first, 1)));
        g.viewer_from(b"]11;hi\x07", true, Some((&second, 1)));
        assert_eq!(g.draft, 5);
    }

    #[test]
    fn handover_restores_partial_input_and_elapsed_quiet() {
        let mut g = Gate::default();
        g.viewer(b"\x1b[200~draft\x1b[20", true);
        g.last_human = Some(Instant::now() - Duration::from_secs(20));
        let saved = serde_json::to_vec(&g.snapshot().unwrap()).unwrap();
        let mut restored = Gate::restore(serde_json::from_slice(&saved).unwrap());
        let left = restored.wait(Duration::from_secs(60), true);
        assert!(left > Duration::from_secs(39) && left <= Duration::from_secs(40));
        assert_eq!(restored.draft, 5, "a planned restart keeps the count");
        restored.viewer(b"1~\r", true);
        assert_eq!(restored.draft, 0);
        assert!(!restored.pasting);
        assert!(restored.draft_ended);
    }

    #[test]
    fn a_gate_saved_by_an_older_core_counts_as_typed() {
        let saved = |last_human_ms: u64| {
            let json = serde_json::json!({"last_human_ms": last_human_ms, "draft": 0, "pasting": false, "sequence": [],
                "draft_ended": false});
            Gate::restore(serde_json::from_value(json).unwrap())
        };
        assert!(saved(crate::runtime::now_ms() - 5000).typed);
        assert!(!saved(0).typed, "only an automatic reply was held");
    }

    #[test]
    fn win32_key_events_track_text_repeats_and_clear_controls() {
        let mut g = Gate::default();
        for chunk in [b"\x1b[65;30;97;1;0;1_\x1b[0;0;".as_slice(), b"233;1;0;3_\x1b[65;30;97;0;0;1_"] {
            g.viewer(chunk, true);
        }
        assert_eq!(g.draft, 4);
        g.viewer(b"\x1b[0;0;55357;1;0;1_\x1b[0;0;56832;1;0;1_", true);
        assert_eq!(g.draft, 5, "a UTF-16 surrogate pair types one character");
        g.viewer(b"\x1b[8;14;8;1;0;3_", true);
        assert_eq!(g.draft, 2);
        for clear in [b"\x1b[13;28;13;1;0;1_".as_slice(), b"\x1b[67;46;3;1;8;1_", b"\x1b[85;22;21;1;4;1_"] {
            g.viewer(b"x", true);
            g.viewer(clear, true);
            assert_eq!(g.draft, 0);
            assert!(g.draft_ended);
        }
        g.viewer(b"\x1b[13;28;13;0;0;1_", true);
        assert!(g.draft_ended, "key-up preserves the submit");
        g.viewer(b"\x1b[81;16;64;1;9;1_x\x7f", true);
        assert_eq!(g.draft, 1, "AltGr types its character");
        g.viewer(b"\x1b[;;100;1_", true);
        assert_eq!(g.draft, 2, "omitted fields take their defaults");
        g.viewer(b"\x1b[;;13;1_", true);
        assert!(g.draft_ended);
    }

    #[test]
    fn pastes_are_bracketed_only_when_asked_and_cannot_end_early() {
        assert_eq!(paste(true, "hi"), b"\x1b[200~hi\x1b[201~");
        assert_eq!(paste(false, "hi"), b"hi");
        assert_eq!(paste(true, "a\x1b[201~b"), b"\x1b[200~ab\x1b[201~");
    }
}
