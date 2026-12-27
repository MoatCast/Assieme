//! A3 quiet send: routine notes between agents wait for the receiver's next turn instead of waking it. Messages that
//! meet a person's unsent text (`why` "draft") wait here too, until the prompt is empty, and so do the Board's tasks
//! that meet a question (`why` "question"), until the person answers it, and the messages to an agent that is still
//! starting (`why` "brief"), until its brief is in. `cards`: the Board cards a message is about.
use crate::prelude::*;
use crate::util::{lock, text};
pub use assieme_core::brain::dir as state_dir;
use serde_json::json;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const MAX_HOLD: f64 = 20.0 * 60.0; // deliver anyway after this, even if the receiver stays idle
const GIVE_UP_AFTER: f64 = 24.0 * 3600.0; // notes for an agent that has gone wait this long, in case it comes back
const ALIVE_FOR: f64 = 60.0; // a loop that touched the heartbeat this recently is running
const BLOCKER: &str = "git-remote-assieme-push-blocked";

fn epoch(now: Option<Timestamp>) -> f64 {
    now.unwrap_or_else(Timestamp::now).as_millisecond() as f64 / 1000.0
}

/// The array in a state file; anything else reads as empty.
fn list(name: &str) -> Vec<Value> {
    match read_json(&path(&[name]), json!([])) {
        Value::Array(a) => a,
        _ => vec![],
    }
}

fn write_list(name: &str, items: Vec<Value>) {
    let _ = write_json(&path(&[name]), &Value::Array(items)); // a toggle that can't be saved is retried by the next press
}

/// Notes that went while held.json could not be written: never sent again, and out of the file once it can be.
static WENT: std::sync::Mutex<Vec<Value>> = std::sync::Mutex::new(vec![]);

/// Takes one `note` out: two messages with the same words are two messages.
fn take(all: &mut Vec<Value>, note: &Value) {
    if let Some(i) = all.iter().position(|n| n == note) {
        all.remove(i);
    }
}

/// The notes that wait, oldest first.
fn notes() -> Vec<Value> {
    let mut all = list("held.json");
    lock(&WENT).iter().for_each(|n| take(&mut all, n));
    all
}

/// Changes the notes that wait.
fn edit(change: impl FnOnce(&mut Vec<Value>)) -> std::io::Result<()> {
    let _lock = locked()?;
    let mut went = lock(&WENT);
    let before = list("held.json");
    let mut all = before.clone();
    went.iter().for_each(|n| take(&mut all, n));
    change(&mut all);
    if all != before {
        write_json(&path(&["held.json"]), &Value::Array(all))?;
    }
    went.clear();
    Ok(())
}

/// Remove exactly the notes that were sent; one that arrived meanwhile stays for the next round.
pub fn forget_delivered(delivered: &[Value]) -> std::io::Result<()> {
    edit(|all| delivered.iter().for_each(|n| take(all, n)))
        .inspect_err(|_| lock(&WENT).extend(delivered.iter().cloned()))
}

/// The agent returned at `new`, a terminal made at `created_ms`: the notes held for it go there, and wait as long again
/// as a new note.
pub fn moved(team: &str, role: &str, old: &str, new: &str, created_ms: Option<u64>, now: Option<Timestamp>) {
    let at = epoch(now);
    let _ = edit(|all| {
        for n in all {
            let mine = match (n["team"].as_str(), n["role"].as_str()) {
                (Some(t), Some(r)) => t == team && r == role,
                _ => n["to"] == old && !is_draft(n), // one without a team is for a program that is no agent
            };
            if mine {
                n["at"] = json!(at);
                if n["to"] == old {
                    n["to"] = json!(new);
                    if is_draft(n) {
                        n["created_ms"] = json!(created_ms);
                    }
                }
            }
        }
    });
}

fn hold(note: Value) -> std::io::Result<()> {
    edit(|all| all.push(note))
}

/// Whether the note waits for the person (their text, or their answer) or for the agent's brief, not for its next turn.
fn is_draft(n: &Value) -> bool {
    n["why"] == "draft" || is_question(n) || is_for_brief(n)
}

/// Whether the note waits for its agent's brief to go in first.
pub fn is_for_brief(n: &Value) -> bool {
    n["why"] == "brief"
}

/// Whether the note waits for the person's answer to a question.
pub fn is_question(n: &Value) -> bool {
    n["why"] == "question"
}

/// The Board cards a note is about.
pub(crate) fn cards_of(n: &Value) -> Vec<String> {
    n["cards"].as_array().into_iter().flatten().filter_map(|c| c.as_str().map(String::from)).collect()
}

/// `note`, about these cards.
pub(crate) fn about(mut note: Value, cards: &[String]) -> Value {
    if !cards.is_empty() {
        note["cards"] = json!(cards);
    }
    note
}

fn session(n: &Value) -> &str {
    n["session"].as_str().filter(|s| !s.is_empty()).unwrap_or("assieme")
}

/// The messages that wait for the person in this terminal, oldest first.
pub fn draft_notes(of: &str, address: &str) -> Vec<Value> {
    notes().into_iter().filter(|n| is_draft(n) && session(n) == of && n["to"] == address).collect()
}

/// Whether `info`, what is at the note's address now, is still the terminal it was held for: addresses are used again.
pub fn same_terminal(n: &Value, info: &Value) -> bool {
    !matches!((n["created_ms"].as_u64(), info["created_ms"].as_u64()), (Some(a), Some(b)) if a != b)
}

/// What became of a message.
pub enum Went {
    Now(Value),
    /// It waits for the person: the held note's id, which `take_back` takes it back by.
    Held(String),
}

/// Who a message is from. `caller`: the sending agent's address.
pub struct Sender<'a> {
    pub name: &'a str,
    pub caller: Option<&'a str>,
}

/// What the app says of a message that waits.
pub const HELD_APP: &str = "Held: goes in once the prompt is empty.";

/// What the sender of a message for an agent that is still starting is told.
pub fn starting_line(role: &str) -> String {
    format!("Held: `{role}` is still starting. It goes in after its brief. Don't send it again.")
}

/// What the sender of a message that waits for `role` is told: what the newest one waits for.
pub fn held_line(role: &str) -> String {
    let all = notes();
    let newest = all.iter().rfind(|n| is_draft(n) && (n["role"] == role || n["to"] == role));
    if newest.is_some_and(is_question) {
        return format!(
            "Held: `{role}` is showing a question. It goes in when the person answers it. Don't send it again."
        );
    }
    if newest.is_some_and(is_for_brief) {
        return starting_line(role);
    }
    format!("Held: a person is typing to `{role}`. It goes in when they send or clear their text. Don't send it again.")
}

/// The message as the terminal gets it: with the marker the logs read when an agent sent it, else as it is.
fn typed(text: &str, from: &Sender) -> String {
    match from.caller {
        Some(caller) => {
            format!("<asm from=\"{caller} {}\">{}</asm>", from.name, assieme_core::notes::untagged(text))
        }
        None => text.into(),
    }
}

/// Sends `text`, or holds it while a person's text is in the prompt, or the agent's brief or earlier messages wait for
/// the person.
pub fn send_or_hold(rt: &Runtime, address: &str, text: &str, from: &Sender) -> Result<Went, RuntimeError> {
    send_task(rt, address, text, from, "", &[])
}

/// [`send_or_hold`] for a message about these cards of `team`'s board: each is told once the message goes in.
pub fn send_task(
    rt: &Runtime,
    address: &str,
    text: &str,
    from: &Sender,
    team: &str,
    cards: &[String],
) -> Result<Went, RuntimeError> {
    let waiting = draft_notes(&rt.session, address);
    let brief = crate::team::brief_waits(rt, address);
    let queue = brief || (!waiting.is_empty() && joins(&waiting, &rt.get(address)?));
    if !queue {
        match rt.send(address, &typed(text, from), 30.0) {
            Ok(sent) => {
                crate::tasks::reached(team, cards, None);
                return Ok(Went::Now(sent));
            }
            Err(e) if e.kind == "draft" => {}
            Err(e) => return Err(e),
        }
    }
    let why = if queue && !brief { why(&waiting) } else { "draft" };
    keep(rt, address, text, from, why, cards).map(Went::Held)
}

/// What a message that joins those `waiting` waits for.
fn why(waiting: &[Value]) -> &'static str {
    if waiting.iter().all(is_question) {
        "question"
    } else if waiting.iter().any(is_for_brief) {
        "brief"
    } else {
        "draft"
    }
}

fn keep(
    rt: &Runtime,
    address: &str,
    text: &str,
    from: &Sender,
    why: &str,
    cards: &[String],
) -> Result<String, RuntimeError> {
    let info = rt.get(address)?;
    let held = hold_draft(address, &info, text, from, (Some(&rt.session), Some(&rt.sock)), why, cards);
    held.map_err(|e| RuntimeError { kind: "not_held".into(), message: format!("Not held: {e}"), hint: String::new() })
}

/// Holds a message, about `card` if any, until the person answers the question on this terminal's screen. Returns the
/// held note's id.
pub fn hold_for_question(
    rt: &Runtime,
    address: &str,
    text: &str,
    from: &Sender,
    card: Option<&str>,
) -> Result<String, RuntimeError> {
    let cards: Vec<String> = card.map(String::from).into_iter().collect();
    keep(rt, address, text, from, "question", &cards)
}

/// Holds a message for an agent whose brief is still to come (`team::brief_to_come`): typed first, a booting agent drops
/// it. `cards`: the Board cards it is about. Returns the held note's id.
pub fn hold_for_brief(
    rt: &Runtime,
    address: &str,
    text: &str,
    from: &Sender,
    cards: &[String],
) -> Result<String, RuntimeError> {
    let why = if crate::team::brief_waits(rt, address) { "draft" } else { "brief" };
    keep(rt, address, text, from, why, cards)
}

/// The message on its way into a terminal or a pause right now: too late to take back or change.
static TYPING: std::sync::Mutex<Option<Value>> = std::sync::Mutex::new(None);

/// Takes back the message that waits to tell an agent of this card of the team's board, or of any (None). False when
/// none waits. One that a resume joined with others still goes in, no longer as this card's.
pub fn take_card(team: &str, card: Option<&str>) -> bool {
    let typing = lock(&TYPING);
    let mut found = false;
    let _ = edit(|all| {
        let before = all.len();
        all.retain_mut(|n| {
            if n["team"] != team || typing.as_ref() == Some(n) {
                return true;
            }
            let mut cards = cards_of(n);
            let had = cards.len();
            cards.retain(|c| card.is_some_and(|card| card != c));
            if cards.len() == had {
                return true;
            }
            n["cards"] = json!(cards);
            n["from"] == JOINED
        });
        found = all.len() < before;
    });
    found
}

/// Who a resume's text is from, with the messages that waited joined into it.
pub(crate) const JOINED: &str = "Assieme";

/// Whether messages that a resume joined into one still wait for this agent.
pub fn joined_waits(team: &str, role: &str) -> bool {
    notes().iter().any(|n| n["from"] == JOINED && n["team"] == team && n["role"] == role)
}

/// The message that waits to tell an agent of this card.
pub fn of_card(team: &str, card: &str) -> Option<Value> {
    notes().into_iter().find(|n| n["team"] == team && cards_of(n).iter().any(|c| c == card))
}

/// Whether the held note `id` waits for the person's answer.
pub fn waits_for_answer(id: &str) -> bool {
    notes().iter().any(|n| n["id"] == id && is_question(n))
}

/// Whether the held note `id` still waits, here or in its agent's pause.
pub fn is_held(id: &str) -> bool {
    notes().iter().any(|n| n["id"] == id) || crate::budget::keeps_note(id) || crate::fixes::keeps_note(id)
}

/// Takes the held note `id` back before it is delivered (Undo of an answer). False once it goes in.
pub fn take_back(id: &str) -> bool {
    let typing = lock(&TYPING);
    let mut found = false;
    let _ = edit(|all| {
        if let Some(i) = all.iter().position(|n| n["id"] == id && typing.as_ref() != Some(n)) {
            all.remove(i);
            found = true;
        }
    });
    drop(typing);
    found || crate::budget::take_note(id) || crate::fixes::take_note(id)
}

/// Whether a message goes behind those `waiting` at its address: `info` is the live terminal they were held for.
fn joins(waiting: &[Value], info: &Value) -> bool {
    info["state"] == "live" && waiting.iter().any(|n| same_terminal(n, info))
}

/// Holds a message for the terminal at `address`, which is `info`. Returns the held note's id.
fn hold_draft(
    address: &str,
    info: &Value,
    text: &str,
    from: &Sender,
    (session, socket): (Option<&str>, Option<&Path>),
    why: &str,
    cards: &[String],
) -> std::io::Result<String> {
    let id = uuid::Uuid::new_v4().simple().to_string();
    // no `from_cwd`: that counts what quiet pairs save
    hold(about(
        json!({"id": id, "at": epoch(None), "why": why, "from_cwd": "", "from": from.name, "caller": from.caller,
                "to": address, "to_cwd": real(info["cwd"].as_str().unwrap_or("")), "created_ms": info["created_ms"],
                "team": info["labels"]["assieme.team"], "role": info["labels"]["assieme.role"], "text": text,
                "session": session, "socket": socket}),
        cards,
    ))?;
    Ok(id)
}

/// A file in the state folder.
pub fn path(parts: &[&str]) -> PathBuf {
    parts.iter().fold(state_dir(), |p, x| p.join(x))
}

/// The JSON in `path`, or `default` when it is missing or damaged.
pub fn read_json(path: &Path, default: Value) -> Value {
    let Ok(bytes) = std::fs::read(path) else { return default };
    let Ok(text) = String::from_utf8(bytes) else { return default };
    crate::util::parse_json(&text).unwrap_or(default)
}

/// Folders are compared resolved: /var and /private/var, or a symlinked checkout, are the same place.
pub fn real(path: &str) -> String {
    if path.is_empty() {
        return String::new();
    }
    let mut abs = std::path::absolute(path).unwrap_or_else(|_| path.into());
    let mut rest = vec![];
    // What exists is resolved; the rest is kept as written.
    loop {
        if let Ok(done) = abs.canonicalize() {
            return rest.iter().rev().fold(done, |p, x| p.join(x)).to_string_lossy().into_owned();
        }
        let Some(name) = abs.file_name().map(|n| n.to_owned()) else { return path.into() };
        rest.push(name);
        abs.pop();
    }
}

/// `%Y-%m-%dT%H:%M:%SZ`, the time as the logs write it.
pub fn stamp(t: Timestamp) -> String {
    t.strftime("%Y-%m-%dT%H:%M:%SZ").to_string()
}

/// A UTC time as the seen store keeps it: `2027-01-15T08:00:00.123456+00:00`, microseconds only when there are any.
pub fn isoformat(t: Timestamp) -> String {
    let fmt = if t.subsec_nanosecond() / 1000 != 0 { "%Y-%m-%dT%H:%M:%S%.6f+00:00" } else { "%Y-%m-%dT%H:%M:%S+00:00" };
    t.strftime(fmt).to_string()
}

/// A leading `~` becomes $HOME.
pub fn expanduser(p: &str) -> String {
    match p.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => {
            format!("{}{rest}", crate::rules::home())
        }
        _ => p.to_string(),
    }
}

/// `real` of a folder that may be missing or empty.
pub fn real_opt(path: Option<&str>) -> Option<String> {
    path.filter(|p| !p.is_empty()).map(real)
}

/// Written whole or not at all: a reader never sees half a file.
pub fn write_json(path: &Path, data: &Value) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    assieme_core::paths::write_atomic(path, &serde_json::to_vec(data)?)
}

/// Held while changing held.json: shims in several agents and the deliverer take turns.
pub fn locked() -> std::io::Result<Locked> {
    lock_file("held.lock")
}

/// Takes this lock file of the state folder, waiting for it.
pub(crate) fn lock_file(name: &str) -> std::io::Result<Locked> {
    let dir = state_dir();
    std::fs::create_dir_all(&dir)?;
    let file = std::fs::File::create(dir.join(name))?;
    // flock: every process that takes this lock takes the same one.
    if unsafe { libc::flock(std::os::fd::AsRawFd::as_raw_fd(&file), libc::LOCK_EX) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(Locked(file))
}

/// A lock file taken, released when dropped (closing the file releases it).
pub struct Locked(pub std::fs::File);

/// Called with a delivered batch of notes and why it went now.
pub type OnBatch = dyn Fn(&[Value], &str);
/// Called with notes that waited a day for an agent that stopped.
pub type OnGiveUp = dyn Fn(&[Value]);

fn at(n: &Value) -> f64 {
    n["at"].as_f64().unwrap_or(0.0)
}

/// The core a note must go back through. A plain `asm send` would reach the default session.
fn env(note: &Value) -> Vec<(&'static str, String)> {
    let Some(session) = note["session"].as_str().filter(|s| !s.is_empty()) else { return vec![] };
    let mut e = vec![("ASM_SESSION", session.to_string())];
    e.extend(note["socket"].as_str().map(|s| ("ASM_SOCKET", s.to_string())));
    e
}

/// What `asm` printed, when it exited 0 within `secs`.
fn capture(asm: &Path, args: &[&str], env: &[(&str, String)], secs: u64) -> Option<String> {
    use std::io::Read;
    let mut child = Command::new(asm)
        .args(args)
        .envs(env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut out = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut s = String::new();
        out.read_to_string(&mut s).ok().map(|_| s)
    });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(secs);
    let status = loop {
        if let Some(s) = child.try_wait().ok()? {
            break s;
        }
        if std::time::Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    reader.join().ok()?.filter(|_| status.success())
}

/// The first `asm` on PATH that is not our stand-in. Never an `hc`: that is the person's own herdr.
fn real_asm() -> Option<PathBuf> {
    let shim = real(&shim_dir().to_string_lossy());
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .filter(|d| !d.as_os_str().is_empty() && real(&d.to_string_lossy()) != shim)
        .map(|d| d.join("asm"))
        .find(|p| p.is_file() && crate::util::executable(p))
}

/// Terminal addresses get reused: the note goes only if this address is still the agent it was held for.
fn still_there(asm: &Path, note: &Value) -> bool {
    capture(asm, &["get", note["to"].as_str().unwrap_or(""), "--json"], &env(note), 10)
        .and_then(|s| crate::util::parse_json(&s).ok())
        .is_some_and(|v| real(v["cwd"].as_str().unwrap_or("")) == note["to_cwd"].as_str().unwrap_or("-"))
}

/// Where an agent restarted in the same folder now is: the one live terminal there that no other held note is for.
/// None when there is none, or several (never guess which agent a note was for).
fn moved_to(asm: &Path, note: &Value, others: &BTreeSet<String>) -> Option<String> {
    let got = crate::util::parse_json(&capture(asm, &["ls", "--json"], &env(note), 10)?).ok()?;
    let here: Vec<&str> = got["terminals"]
        .as_array()?
        .iter()
        .filter(|t| {
            t["state"].as_str().unwrap_or("live") == "live" && real(t["cwd"].as_str().unwrap_or("")) == note["to_cwd"]
        })
        .filter_map(|t| t["address"].as_str())
        .filter(|a| !others.contains(*a))
        .collect();
    (here.len() == 1).then(|| here[0].to_string())
}

/// A held message as one entry of a list: its other lines are indented, so none reads as an entry from another agent.
pub fn entry(text: &str) -> String {
    assieme_core::notes::untagged(text).replace("\r\n", "\n").replace(['\r', '\n'], "\n  ")
}

pub(crate) fn batch_text(notes: &[Value]) -> String {
    let local = jiff::tz::TimeZone::system();
    let mut text = format!(
        "assieme: {} quiet note{} held while you were busy:",
        notes.len(),
        if notes.len() > 1 { "s" } else { "" }
    );
    for n in notes {
        let time = Timestamp::from_millisecond((at(n) * 1000.0) as i64)
            .map_or_else(|_| String::new(), |t| t.to_zoned_datetime(local.clone()).strftime("%H:%M").to_string());
        text += &format!(
            "\n- from {} at {time}: {}",
            n["from"].as_str().unwrap_or(""),
            entry(n["text"].as_str().unwrap_or(""))
        );
    }
    text
}

/// Types a text to a terminal.
pub type SendTo<'a> = dyn FnMut(&Runtime, &str, &str) -> Result<(), RuntimeError> + 'a;

/// Sends nothing: refused as the core would, while the terminal shows a question the text could answer.
fn no_question(rt: &Runtime, to: &str) -> Result<(), RuntimeError> {
    if crate::prompts::prompt_on_screen(&rt.read(to, 0)?) {
        return Err(RuntimeError::new("blocked", "A question is on its screen.", ""));
    }
    Ok(())
}

/// The messages that wait for the person: to each terminal (or `only` this session's) one by one with `send`,
/// oldest first, until one can't go.
fn deliver_drafts(
    now: f64,
    seen_ms: i64,
    only: Option<(&str, &str)>,
    send: &mut SendTo,
    on_batch: Option<&OnBatch>,
    on_give_up: Option<&OnGiveUp>,
) -> Vec<Value> {
    let mut waiting: BTreeMap<(String, String), Vec<Value>> = BTreeMap::new();
    for n in notes().into_iter().filter(is_draft) {
        waiting.entry((session(&n).into(), n["to"].as_str().unwrap_or("").into())).or_default().push(n);
    }
    let mut sent = vec![];
    for ((session, to), notes) in waiting {
        if only.is_some_and(|only| only != (session.as_str(), to.as_str())) {
            continue;
        }
        if notes.iter().any(|n| crate::comeback::holds_note(n, seen_ms)) {
            continue; // its receiver may return
        }
        let rt = Runtime::new(&session, notes[0]["socket"].as_str().map(PathBuf::from));
        let info = match rt.get(&to) {
            Ok(info) => info,
            Err(e) if ["not_found", "machine_unknown"].contains(&e.kind.as_str()) => Value::Null,
            Err(_) => continue, // its core did not answer: look again
        };
        let (mine, gone): (Vec<Value>, Vec<Value>) =
            notes.into_iter().partition(|n| info["state"] == "live" && same_terminal(n, &info));
        // a message can have waited longer than a day for the text: what counts is how long its agent is gone
        let ended = |n: &Value| if same_terminal(n, &info) { info["finished_ms"].as_f64().unwrap_or(0.0) } else { 0.0 };
        let gone: Vec<Value> =
            gone.into_iter().filter(|n| now - at(n).max(ended(n) / 1000.0) >= GIVE_UP_AFTER).collect();
        if !gone.is_empty() {
            let _ = forget_delivered(&gone);
            on_give_up.iter().for_each(|f| f(&gone));
        }
        // Not ready: an agent that has not reported may show a trust question, and its first message goes first.
        let silent = info["status"].as_object().is_none_or(Map::is_empty);
        if mine.is_empty()
            || (silent && mine[0]["team"].is_string())
            || crate::team::pending_brief(&rt, &to) == Some(false)
            // a start under way records no brief: only the label says that it is in
            || (mine.iter().any(is_for_brief) && crate::team::brief_to_come(&rt, &info) != Some(false))
        {
            continue;
        }
        let mut went = vec![];
        for n in mine {
            {
                let mut typing = lock(&TYPING);
                if !self::notes().contains(&n) {
                    break; // taken back or changed since this round began: the next one looks again
                }
                *typing = Some(n.clone());
            }
            let from = Sender { name: text(&n, "from"), caller: n["caller"].as_str() };
            let got = match in_pause(&n) {
                Ok(true) => Ok(false), // its pause keeps it
                Ok(false) => send(&rt, &to, &typed(text(&n, "text"), &from)).map(|()| true),
                Err(e) => Err(RuntimeError::new("not_held", e.to_string(), "")),
            };
            if got.is_ok() {
                let _ = forget_delivered(std::slice::from_ref(&n));
            }
            *lock(&TYPING) = None;
            match got {
                Ok(true) => {
                    crate::tasks::reached(text(&n, "team"), &cards_of(&n), None);
                    went.push(n);
                }
                Ok(false) => {}
                Err(e) => {
                    if e.kind == "draft" {
                        answered(&session, &to);
                    }
                    break;
                }
            }
        }
        for went in went.chunk_by(|a, b| a["why"] == b["why"]) {
            let why = text(&went[0], "why");
            sent.push(json!([to, went.len(), why]));
            on_batch.iter().for_each(|f| f(went, why));
        }
    }
    sent
}

/// The question here is answered, or the brief is in, and the person's text is in the prompt: the messages wait for
/// that now.
fn answered(of: &str, address: &str) {
    let _ = edit(|all| {
        all.iter_mut()
            .filter(|n| is_draft(n) && session(n) == of && n["to"] == address)
            .for_each(|n| n["why"] = json!("draft"));
    });
}

/// Keeps the note with its agent's pause, if it is paused: the note would start work that the person stopped.
fn in_pause(n: &Value) -> std::io::Result<bool> {
    let (Some(team), Some(role)) = (n["team"].as_str(), n["role"].as_str()) else { return Ok(false) };
    let (from, text, cards) = (n["from"].as_str().unwrap_or(""), n["text"].as_str().unwrap_or(""), cards_of(n));
    let id = n["id"].as_str().unwrap_or("");
    Ok(crate::budget::hold_task(team, role, from, text, &cards, id)?
        || crate::fixes::hold_task(team, role, from, text, &cards, id)?)
}

/// Keeps quiet notes with the pause of the agent at the terminal `info`, if it is paused. True when none may be sent now.
fn keep_paused(notes: &[Value], info: &Value) -> bool {
    for (i, n) in notes.iter().enumerate() {
        let mut named = n.clone();
        for (key, label) in [("team", crate::team::TEAM), ("role", crate::team::ROLE)] {
            named[key] = info["labels"][label].clone();
        }
        match in_pause(&named) {
            Ok(true) => drop(forget_delivered(std::slice::from_ref(n))),
            Ok(false) => return i > 0, // the pause ended meanwhile: the rest go with the next round
            Err(_) => return true,
        }
    }
    true
}

/// Whether messages that came first wait for a person's text at this quiet note's receiver, which it may name.
fn behind(n: &Value, drafts: &[Value]) -> bool {
    drafts.iter().any(|d| {
        let named = n["team"].is_string() && (&n["team"], &n["role"]) == (&d["team"], &d["role"]);
        session(n) == session(d) && n["to_cwd"] == d["to_cwd"] && (n["to"] == d["to"] || named)
    })
}

/// The deliverer and Send now take turns, or one batch could go twice.
static DELIVERING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Where a batch goes: its receiver, or the terminal it moved to; None when it is gone.
fn target(asm: &Path, notes: &[Value], targets: &BTreeSet<String>, gone: bool) -> Option<String> {
    let last = &notes[notes.len() - 1];
    let mut to = Some(last["to"].as_str().unwrap_or("").to_string());
    if !gone && !still_there(asm, last) {
        let mut others = targets.clone();
        others.remove(last["to"].as_str().unwrap_or(""));
        to = moved_to(asm, last, &others);
    }
    to.filter(|_| !gone)
}

/// Send held notes: those that waited for a person's text, then quiet ones: into a busy receiver's current turn, or
/// after MAX_HOLD anyway. Returns what was sent, as `[to, how many notes, why]`.
pub fn deliver(
    agents: &[Agent],
    now: Option<Timestamp>,
    on_batch: Option<&OnBatch>,
    on_give_up: Option<&OnGiveUp>,
) -> Vec<Value> {
    let _one = lock(&DELIVERING);
    let now = epoch(now);
    let seen_ms = (now * 1000.0) as i64; // `agents` was read after this
    let _ = std::fs::create_dir_all(state_dir());
    let _ = std::fs::write(path(&["deliverer.alive"]), now.to_string());
    let _ = edit(|_| {}); // what went while the file could not be written
    let mut send = |rt: &Runtime, to: &str, text: &str| {
        no_question(rt, to)?;
        rt.send(to, text, 30.0).map(drop)
    };
    let mut sent = deliver_drafts(now, seen_ms, None, &mut send, on_batch, on_give_up);
    let drafts: Vec<Value> = notes().into_iter().filter(is_draft).collect();
    let by_cwd: BTreeMap<String, &Agent> = agents.iter().filter_map(|a| a.home().map(|c| (real(c), a))).collect();
    let asm = real_asm();
    for (to_cwd, all_notes) in held() {
        let a = by_cwd.get(&to_cwd);
        let busy =
            a.is_some_and(|a| a.state == crate::status::WORKING || a.state == crate::status::WAITING_ON_SUBAGENTS);
        let gone = a.is_some_and(|a| a.state == crate::status::EXITED);
        let mut batches: BTreeMap<(Option<String>, String), Vec<Value>> = BTreeMap::new(); // agents sharing a folder each get theirs
        for n in all_notes.into_iter().filter(|n| !is_draft(n)) {
            batches
                .entry((n["session"].as_str().map(String::from), n["to"].as_str().unwrap_or("").into()))
                .or_default()
                .push(n);
        }
        let targets: BTreeSet<String> = batches.keys().map(|k| k.1.clone()).collect();
        for notes in batches.values() {
            if notes.iter().any(|n| crate::comeback::holds_note(n, seen_ms) || behind(n, &drafts)) {
                continue; // its receiver may return, or earlier messages go first
            }
            let waited = now - notes.iter().map(at).fold(f64::INFINITY, f64::min);
            let Some(asm) = asm.as_deref().filter(|_| busy || waited >= MAX_HOLD) else { continue };
            let last = &notes[notes.len() - 1];
            let Some(to) = target(asm, notes, &targets, gone) else {
                if waited >= GIVE_UP_AFTER {
                    let _ = forget_delivered(notes);
                    on_give_up.iter().for_each(|f| f(notes));
                }
                continue;
            };
            let info = capture(asm, &["get", &to, "--json"], &env(last), 10);
            let Some(info) = info.and_then(|s| crate::util::parse_json(&s).ok()) else { continue };
            if keep_paused(notes, &info) {
                continue;
            }
            if capture(asm, &["send", &to, &batch_text(notes)], &env(last), 60).is_some() {
                let _ = forget_delivered(notes);
                let why = if busy { "busy" } else { "overdue" };
                sent.push(json!([to, notes.len(), why]));
                on_batch.iter().for_each(|f| f(notes, why));
            }
        }
    }
    sent
}

pub fn deliverer_alive(now: Option<Timestamp>) -> bool {
    let Ok(modified) = std::fs::metadata(path(&["deliverer.alive"])).and_then(|m| m.modified()) else { return false };
    let modified = modified.duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
    epoch(now) - modified <= ALIVE_FOR
}

/// {to_cwd: [note, ...]} of notes waiting for delivery.
pub fn held() -> BTreeMap<String, Vec<Value>> {
    let mut out: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for n in notes() {
        out.entry(n["to_cwd"].as_str().unwrap_or("").into()).or_default().push(n);
    }
    out
}

/// Whether a routine message for the agent in this folder waits now.
pub fn waits_for(notes: &BTreeMap<String, Vec<Value>>, to_cwd: &str) -> bool {
    notes.get(to_cwd).is_some_and(|all| all.iter().any(|n| !is_draft(n)))
}

/// The same note from Assieme itself for each of these (terminal, its folder), as `hold_note`. An error: none is held.
pub fn hold_for_all(to: &[(&str, &str, String)], rt: &Runtime) -> std::io::Result<()> {
    let (session, sock) = (Some(rt.session.as_str()), Some(rt.sock.as_path()));
    let notes = to.iter().map(|(to, cwd, text)| note(to, cwd, text, session, sock, None, "assieme", ""));
    if to.is_empty() { Ok(()) } else { edit(|all| all.extend(notes)) }
}

/// A note from Assieme itself or an agent's message tool, delivered with the agent's next turn. An error: it is not held.
#[allow(clippy::too_many_arguments)]
pub fn hold_note(
    to: &str,
    to_cwd: &str,
    text: &str,
    session: Option<&str>,
    socket: Option<&Path>,
    now: Option<Timestamp>,
    sender: &str,
    from_cwd: &str,
) -> std::io::Result<()> {
    hold(note(to, to_cwd, text, session, socket, now, sender, from_cwd))
}

#[allow(clippy::too_many_arguments)]
fn note(
    to: &str,
    to_cwd: &str,
    text: &str,
    session: Option<&str>,
    socket: Option<&Path>,
    now: Option<Timestamp>,
    sender: &str,
    from_cwd: &str,
) -> Value {
    json!({"at": epoch(now), "from_cwd": from_cwd, "from": sender, "to": to, "to_cwd": real(to_cwd),
           "text": text, "session": session, "socket": socket})
}

/// Write the asm stand-in. Returns its folder, which goes first on the agents' PATH.
pub fn install() -> std::io::Result<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let dir = shim_dir();
    std::fs::create_dir_all(&dir)?;
    let exe = std::env::current_exe()?;
    // git runs the blocker for assieme-push-blocked:// remotes (see launch.BLOCK_PUSH)
    // Only `asm send` can be held: everything else goes from the shell straight to the real asm, which is the faster start.
    let stand_in = format!(
        "#!/bin/sh\n# assieme quiet send: holds notes on quiet pairs, passes everything else to the real asm.\n\
         [ \"$1\" = send ] && exec \"{exe}\" shim \"$@\"\n\
         IFS=:\nfor d in $PATH; do\n  [ -n \"$d\" ] && ! [ \"$d/asm\" -ef \"$0\" ] && [ -x \"$d/asm\" ] && exec \"$d/asm\" \"$@\"\ndone\n\
         echo \"assieme: real asm not found on PATH\" >&2\nexit 127\n",
        exe = exe.display()
    );
    let files = [
        ("asm", stand_in),
        (BLOCKER, "#!/bin/sh\necho \"Assieme blocks pushes for this agent. Do not push another way. Finish the rest, then say what was not pushed.\" >&2\nexit 1\n".into()),
    ];
    for (name, body) in files {
        std::fs::write(dir.join(name), body)?;
        std::fs::set_permissions(dir.join(name), std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(dir)
}

pub fn is_quiet(from_cwd: &str, to_cwd: &str) -> bool {
    let (from, to) = (real(from_cwd), real(to_cwd)); // the sender may run from a subfolder of its agent's folder
    pairs().iter().any(|p| {
        let pf = p["from_cwd"].as_str().unwrap_or("");
        (from == pf || from.starts_with(&format!("{pf}/"))) && p["to_cwd"] == to
    })
}

/// [from, to] pairs the person un-held.
fn opted_list() -> Vec<Value> {
    list("no_auto_hold.json").into_iter().filter(|p| p.as_array().is_some_and(|a| a.len() == 2)).collect()
}

/// True once a person un-held this pair: Assieme never holds it again by itself.
pub fn opted_out(from_cwd: &str, to_cwd: &str) -> bool {
    opted_list().contains(&json!([real(from_cwd), real(to_cwd)]))
}

/// Quiet pairs as [{from_cwd, to_cwd, label}].
pub fn pairs() -> Vec<Value> {
    list("quiet.json")
}

/// Share of the team's tokens a quiet pair saved: wake-ups avoided (notes minus batches) x that edge's average.
pub fn savings(pair: &Value, entries: &[Value], edge: &Value, total_tokens: i64) -> f64 {
    let wakes = edge["wakes"].as_f64().unwrap_or(0.0);
    if wakes == 0.0 || total_tokens == 0 {
        return 0.0;
    }
    let counts: Vec<f64> = entries
        .iter()
        .filter(|e| e["action"] == "deliver" && e["to_cwd"] == pair["to_cwd"])
        .filter_map(|e| e["from"][pair["from_cwd"].as_str()?].as_f64())
        .collect();
    (counts.iter().sum::<f64>() - counts.len() as f64).max(0.0) * edge["tokens"].as_f64().unwrap_or(0.0)
        / wakes
        / total_tokens as f64
}

pub fn set_pair(from_cwd: &str, to_cwd: &str, label: &str, on: bool) {
    let pair = json!([real(from_cwd), real(to_cwd)]);
    let mut keep: Vec<Value> = pairs().into_iter().filter(|p| json!([p["from_cwd"], p["to_cwd"]]) != pair).collect();
    let mut out: Vec<Value> = opted_list().into_iter().filter(|p| *p != pair).collect();
    if on {
        keep.push(json!({"from_cwd": pair[0], "to_cwd": pair[1], "label": label}));
    } else {
        out.push(pair); // the person's last word on a pair is remembered
    }
    write_list("no_auto_hold.json", out);
    write_list("quiet.json", keep);
}

pub fn shim_dir() -> PathBuf {
    path(&["bin"])
}

/// The words of an `asm send`, read as asm reads them.
#[derive(clap::Parser)]
#[command(no_binary_name = true)]
struct SendWords {
    #[arg(long)]
    json: bool,
    #[command(flatten)]
    to: assieme_core::api::SendParams,
}

/// What `asm get` says of a terminal; null when it says nothing.
fn info(asm: &Path, target: &str) -> Value {
    capture(asm, &["get", target, "--json"], &[], 10)
        .and_then(|s| crate::util::parse_json(&s).ok())
        .unwrap_or(Value::Null)
}

/// The real `asm send`; a message that meets a person's text, or earlier ones that wait for it, is held.
fn go(asm: &Path, args: &[String], now: Option<Timestamp>) -> i32 {
    let mut send = Command::new(asm);
    send.arg("send").args(args);
    let code = |s: std::process::ExitStatus| s.code().unwrap_or(1);
    let words = <SendWords as clap::Parser>::try_parse_from(args).ok().map(|w| w.to);
    // the core holds a next_turn one itself; the sender of a conditional one, or one that waits, is told no
    let holds = |p: &assieme_core::api::SendParams| {
        p.only_if.is_none() && !p.wait && !matches!(p.deliver, Some(assieme_core::api::Deliver::NextTurn))
    };
    let Some(p) = words.filter(holds) else { return send.status().map_or(127, code) };
    let alive = deliverer_alive(now);
    let (session, socket) = (std::env::var("ASM_SESSION").ok(), std::env::var("ASM_SOCKET").ok());
    let mut to = Value::Null;
    let address = |to: &Value| to["address"].as_str().unwrap_or(&p.terminal).to_string();
    let (mut said, mut waits) = (vec![], "draft");
    let behind = alive && notes().iter().any(is_draft) && {
        to = info(asm, &p.terminal);
        let waiting = draft_notes(session.as_deref().unwrap_or("assieme"), &address(&to));
        waits = why(&waiting);
        joins(&waiting, &to) && !(p.force && to["status"]["state"] == "blocked") // its answer to a dialog can't wait
    };
    if !behind {
        waits = "draft";
        // stdout is the caller's own, so asm prints there as it would without us
        let Ok(got) = send.stderr(Stdio::piped()).spawn().and_then(|c| c.wait_with_output()) else { return 127 };
        if got.status.code() != Some(assieme_core::input::DRAFT_EXIT) {
            let _ = std::io::Write::write_all(&mut std::io::stderr(), &got.stderr);
            return code(got.status);
        }
        said = got.stderr;
        to = info(asm, &p.terminal);
    }
    let refused = |why: &str| {
        let _ = std::io::Write::write_all(&mut std::io::stderr(), &said);
        eprintln!("Not held: {why}");
        assieme_core::input::DRAFT_EXIT
    };
    if !alive {
        return refused("Assieme is not running.");
    }
    if to.is_null() {
        return refused("its terminal did not answer.");
    }
    let caller = assieme_core::client::terminal_id();
    let me = caller.as_deref().map_or(Value::Null, |id| info(asm, id));
    let role = me["labels"]["assieme.role"].as_str().filter(|r| !r.is_empty());
    let from = Sender { name: role.or(caller.as_deref()).unwrap_or("asm"), caller: role.and(caller.as_deref()) };
    let address = address(&to);
    let core = (session.as_deref(), socket.as_deref().map(Path::new));
    if let Err(e) = hold_draft(&address, &to, &p.text, &from, core, waits, &[]) {
        return refused(&e.to_string());
    }
    let who = to["labels"]["assieme.role"].as_str().filter(|r| !r.is_empty()).unwrap_or(&address);
    println!("{}", json!({"held": true, "for": address, "note": held_line(who)}));
    0
}

/// `asm ...` as the agents see it. Returns the exit code. Only `asm send` is ever held: on a quiet pair, or behind a
/// person's unsent text.
pub fn shim_main(argv: &[String], cwd: Option<&str>, now: Option<Timestamp>) -> i32 {
    let Some(asm) = real_asm() else {
        eprintln!("assieme: real asm not found on PATH");
        return 127;
    };
    let pass = |args: &[String]| Command::new(&asm).args(args).status().map_or(127, |s| s.code().unwrap_or(1));
    if argv.first().map(String::as_str) != Some("send") {
        return pass(argv);
    }
    let mut args = argv[1..].to_vec();
    let go = |args: &[String]| go(&asm, args, now);
    if let Some(i) = args.iter().position(|a| a == "--now") {
        args.remove(i);
        return go(&args);
    }
    let words: Vec<&String> = args.iter().filter(|a| !a.starts_with('-')).collect();
    let passed = |a: &String| a == "--if" || a.starts_with("--deliver");
    if args.iter().any(passed) || words.len() < 2 || !deliverer_alive(now) {
        return go(&args); // conditional sends, those the core holds, odd shapes, or nobody to deliver: go now
    }
    let (target, text) = (words[0], words[1..].iter().map(|w| w.as_str()).collect::<Vec<_>>().join(" "));
    if urgent(&text) {
        return go(&args);
    }
    let info = info(&asm, target);
    let here = std::env::current_dir().unwrap_or_default();
    let sender = real(cwd.unwrap_or(&here.to_string_lossy()));
    if !info["cwd"].as_str().is_some_and(|c| !c.is_empty() && is_quiet(&sender, c)) {
        return go(&args);
    }
    let note = json!({"at": epoch(now), "from_cwd": sender, "from": Path::new(&sender).file_name().and_then(|n| n.to_str()),
        "to": target, "to_cwd": real(info["cwd"].as_str().unwrap_or("")), "text": text,
        "session": std::env::var("ASM_SESSION").ok(), "socket": std::env::var("ASM_SOCKET").ok(),
        "role": info["labels"]["assieme.role"], "team": info["labels"]["assieme.team"]});
    if hold(note).is_err() {
        return go(&args); // a note that can't be kept goes now rather than being lost
    }
    println!(
        "{}",
        json!({"held": true, "for": target, "note": "quiet send: delivered with its next turn, not waking it now"})
    );
    0
}

pub fn uninstall() {
    for name in ["asm", BLOCKER] {
        let _ = std::fs::remove_file(shim_dir().join(name));
    }
}

pub fn urgent(text: &str) -> bool {
    let t = text.trim();
    t.ends_with('?') || t.to_uppercase().starts_with("URGENT") || t.starts_with('!')
}

/// How long after the click Send now may still start a message: the app waits 70 s for its answer.
pub const SEND_NOW_FOR: Duration = Duration::from_secs(40);

/// What Send now did: how many messages went in, where the person's text is then ("back", "history" or "away";
/// None: it was not moved), and what keeps the messages that still wait.
#[derive(Debug, Default)]
pub struct SentNow {
    pub sent: usize,
    pub text: Option<String>,
    pub detail: String,
}

/// Send now: sends all that is held for `role`, the agent at `address`, whether or not it is busy, and sets a
/// person's unsent text aside for each message. Its brief first, then what waits for the text, then its quiet notes.
/// Stops at the first that can't go, and while the person's text is away: it could join the next message.
pub fn send_now(rt: &Runtime, address: &str, to_cwd: &str, role: &str, limit: Duration) -> SentNow {
    let clicked = Instant::now();
    let _one = lock(&DELIVERING);
    let (mut done, mut stopped) = (SentNow::default(), false);
    let mut aside = |rt: &Runtime, to: &str, text: &str| {
        if stopped || clicked.elapsed() >= limit {
            return Err(RuntimeError::new("stopped", "", ""));
        }
        match no_question(rt, to).and_then(|()| rt.send_aside(to, text)) {
            Ok(got) => {
                done.sent += 1;
                done.text = got["text"].as_str().map(String::from).or(done.text.take());
                stopped = got["text"] == "away";
                Ok(())
            }
            Err(e) => {
                stopped = true;
                done.detail = why_not(role, &e);
                Err(e)
            }
        }
    };
    crate::team::deliver_brief(rt, address, &mut aside);
    let held = || draft_notes(&rt.session, address).len();
    let (now, before) = (epoch(None), held());
    let went = deliver_drafts(now, (now * 1000.0) as i64, Some((&rt.session, address)), &mut aside, None, None);
    let went: usize = went.iter().map(|w| w[1].as_u64().unwrap_or(0) as usize).sum();
    let paused = before > held() + went;
    let first = crate::team::pending_brief(rt, address) == Some(false); // its brief is still to come
    let (more, kept) = if paused || first { (0, false) } else { quiet_now(rt, address, to_cwd, &mut aside) };
    let paused = paused || kept;
    done.sent += more;
    if done.sent == 0 && done.detail.is_empty() {
        done.detail = if paused {
            format!("`{role}` is paused. It gets its messages when it carries on.")
        } else if clicked.elapsed() >= limit {
            "Assieme is still delivering other messages. Try again in a moment.".into()
        } else if held() > 0 || first {
            format!("`{role}` can't take messages yet. Try again in a moment.")
        } else {
            String::new()
        };
    }
    done
}

/// Why a message did not go in with Send now, in the person's words.
fn why_not(role: &str, e: &RuntimeError) -> String {
    match e.kind.as_str() {
        "draft" if e.message == assieme_core::prompt::ASIDE => {
            format!("You already set text aside with Ctrl+S in `{role}`. Send or clear your text.")
        }
        "draft" => format!("`{role}`'s prompt could not be cleared. Send or clear your text."),
        "invalid_params" => format!("`{role}`'s machine has an older Assieme. Send or clear your text."),
        "blocked" => format!("Answer `{role}`'s question first."),
        _ => e.message.clone(),
    }
}

/// Sends the quiet notes held for the agent at `address` as one batch. How many there were beyond the first, and
/// whether its pause kept any.
fn quiet_now(rt: &Runtime, address: &str, to_cwd: &str, send: &mut SendTo) -> (usize, bool) {
    let Some(asm) = real_asm() else { return (0, false) };
    let (drafts, notes): (Vec<Value>, Vec<Value>) =
        held().remove(to_cwd).unwrap_or_default().into_iter().partition(is_draft);
    let mut batches: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for n in notes.into_iter().filter(|n| session(n) == rt.session && !behind(n, &drafts)) {
        batches.entry(n["to"].as_str().unwrap_or("").into()).or_default().push(n);
    }
    let targets: BTreeSet<String> = batches.keys().cloned().collect();
    let (mut more, mut kept) = (0, false);
    for notes in batches.values() {
        let Some(to) = target(&asm, notes, &targets, false) else { continue }; // gone: the deliverer gives up on it
        // a note can name its receiver, and agents can share a folder: only this one's prompt may be cleared
        let Some(info) = rt.get(&to).ok().filter(|t| t["address"] == address) else { continue };
        if keep_paused(notes, &info) {
            kept = true;
        } else if send(rt, address, &batch_text(notes)).is_ok() {
            let _ = forget_delivered(notes);
            more += notes.len() - 1;
        }
    }
    (more, kept)
}
