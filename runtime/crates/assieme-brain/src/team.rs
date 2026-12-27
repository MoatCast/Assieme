//! Start, list and stop a team of agents from a preset, through the runtime (Assieme's own core, `asm`).
//!
//! Starting one agent: its worktree, the agent with our status hook, the folder-trust prompt (asked once per
//! project, answered with explicit keys), then its first status report, and only then its brief and task.
use crate::prelude::*;
use crate::util::lock;
use crate::{brief, launch, preset, worktree};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::os::fd::AsRawFd;
use std::time::{Duration, Instant};

pub const TEAM: &str = "assieme.team";
pub const ROLE: &str = "assieme.role";
pub const BRIEFED: &str = "assieme.briefed";
pub const KIND: &str = assieme_core::prompt::KIND_LABEL;
/// When the team's run began, in epoch ms: set by a start with no agent live, copied by restarts and added agents.
pub const RUN: &str = "assieme.run";
/// The conversation an agent was started in, when Assieme chose it.
pub const SESSION: &str = "assieme.session";

/// How Add agent's First task begins in the agent's brief: an agent with one starts on it, it doesn't wait for work.
pub const FIRST_TASK: &str = "Your first task: ";

fn has_own_task(role: &Role) -> bool {
    role.brief.contains(FIRST_TASK)
}

/// The first task is given once: after the brief that carries it, the saved brief drops it, so Start again and
/// Restart don't hand it out again (its card on the Board keeps it).
fn forget_first_task(role: &Role) {
    let Ok(text) = std::fs::read_to_string(&role.brief_path) else { return };
    if let Some(at) = text.find(FIRST_TASK) {
        let _ = std::fs::write(&role.brief_path, format!("{}\n", text[..at].trim_end()));
    }
}

/// After start, and again after answering a trust prompt; and for a screen still settling when the first status arrives.
const WAIT: Duration = Duration::from_secs(60);
const TAIL_LINES: usize = 8;
/// How long a program that is being replaced (Claude Code and Codex update themselves) may be away.
const UPDATE_WAIT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, PartialEq)]
pub struct TeamError(pub String);

impl From<TeamError> for BrainError {
    fn from(e: TeamError) -> BrainError {
        BrainError::new(e.0)
    }
}

/// One role's start.
#[derive(Debug, Clone, PartialEq)]
pub struct Started {
    pub role: String,
    pub address: Option<String>,
    /// running, needs-you, not-reporting, exited, already-running
    pub state: String,
    pub note: String,
}

fn started(role: &str, address: Option<&str>, state: &str, note: &str) -> Started {
    Started { role: role.into(), address: address.map(String::from), state: state.into(), note: note.into() }
}

fn tail(rt: &Runtime, t: &str) -> String {
    let screen = rt.read(t, 0).unwrap_or_default();
    let lines: Vec<&str> = screen.trim_end().lines().collect();
    lines[lines.len().saturating_sub(TAIL_LINES)..].join("\n")
}

/// Whether a start ended because its program wasn't there: `env: claude: No such file or directory`, which a narrow
/// terminal may wrap.
fn program_gone(s: &Started) -> bool {
    let note = s.note.replace('\n', "");
    s.state == "exited" && note.contains("env: ") && note.contains("No such file or directory")
}

/// The team row of a terminal, or None when it is in no team.
pub fn row(x: &Value) -> Option<Value> {
    let (labels, team) = (&x["labels"], x["labels"][TEAM].as_str()?);
    Some(json!({"team": team, "role": labels[ROLE], "address": x["address"], "state": x["state"],
                "status": x["status"]["state"], "briefed": labels[BRIEFED] == "1", "cwd": x["cwd"], "run": labels[RUN],
                "finished_ms": x["finished_ms"]}))
}

/// The terminals of a team (all teams when None).
pub fn status(rt: &Runtime, name: Option<&str>) -> Result<Vec<Value>, RuntimeError> {
    let labels = name.map(|n| BTreeMap::from([(TEAM.to_string(), n.to_string())])).unwrap_or_default();
    let terminals = rt.list(&labels, true)?;
    Ok(terminals.iter().filter_map(row).filter(|r| name.is_none_or(|n| r["team"] == n)).collect())
}

/// Stop a team's live terminals. Returns how many.
pub fn stop(rt: &Runtime, name: &str) -> Result<usize, RuntimeError> {
    crate::comeback::stop_asked(name); // before the list: an agent that starts after it isn't in there
    let live: Vec<String> = status(rt, Some(name))?
        .iter()
        .filter(|r| r["state"] == "live")
        .filter_map(|r| r["address"].as_str().map(String::from))
        .collect();
    let ended = stop_all(rt, live)?;
    crate::comeback::leave(name, None);
    Ok(ended)
}

/// Stops each of these terminals, also after one that fails, whose error is the answer.
fn stop_all(rt: &Runtime, addresses: Vec<String>) -> Result<usize, RuntimeError> {
    let (mut ended, mut failed) = (vec![], None);
    for a in addresses {
        match rt.stop(&a) {
            Ok(()) => ended.push(a),
            Err(e) => failed = failed.or(Some(e)),
        }
    }
    crate::bridge::revoke(&ended);
    failed.map_or(Ok(ended.len()), Err)
}

/// How long Stop waits for a working agent to finish its step (21 Dec: "didn't exit within 10 seconds").
pub const STOP_WAIT_S: f64 = 10.0;

/// Stop a team, letting each working agent finish its current step for up to `wait_s`. An agent between steps stops
/// at once; one still working after that keeps running and is named in the answer, for Force stop. Returns (how many
/// stopped, the roles still running).
pub fn stop_gently(rt: &Runtime, name: &str, wait_s: f64) -> Result<(usize, Vec<String>), RuntimeError> {
    crate::comeback::stop_asked(name); // as in `stop`
    let working = |r: &Value| r["status"] == crate::status::WORKING;
    let live: Vec<Value> = status(rt, Some(name))?.into_iter().filter(|r| r["state"] == "live").collect();
    let busy: Vec<&str> = live.iter().filter(|r| working(r)).filter_map(|r| r["address"].as_str()).collect();
    std::thread::scope(|s| {
        for a in &busy {
            s.spawn(move || rt.wait(a, wait_s)); // all at once: the team waits 10 s, not 10 s an agent
        }
    });
    let now: Vec<Value> = if busy.is_empty() { live } else { status(rt, Some(name))? };
    let (mut ending, mut running) = (vec![], vec![]);
    for r in now.iter().filter(|r| r["state"] == "live") {
        let address = r["address"].as_str().unwrap_or_default().to_string();
        if working(r) {
            running.push(r["role"].as_str().unwrap_or(&address).to_string());
        } else {
            ending.push(address);
        }
    }
    let ended = stop_all(rt, ending)?;
    if running.is_empty() {
        crate::comeback::leave(name, None);
    }
    Ok((ended, running))
}

/// All the core accepts in a name (`check_name`): a longer one keeps its start and ends in a mark of its own, so that
/// two agents whose names begin alike still differ.
pub fn terminal_name(team_name: &str, role_name: &str) -> String {
    let full = format!("{team_name}-{role_name}");
    let name: String = full
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || "_.-".contains(c) { c } else { '-' })
        .collect();
    let name = name.trim_start_matches(|c: char| !c.is_ascii_alphanumeric());
    if name.len() <= 32 && !name.is_empty() {
        return name.to_string();
    }
    let mark = crate::util::hex(&Sha256::digest(full.as_bytes())[..3]);
    format!("{}-{mark}", if name.is_empty() { "agent" } else { &name[..25] })
}

/// How a first message without work ends.
const NOTHING_YET: &str = "Until then, do nothing: end your turn now, and do not sleep or check for messages.";

/// An agent with a parent gets its work from that parent: the whole task would have it do the same work again.
/// A parent is told who reports to it here, in its first message: a note sent mid-turn can go missing.
fn brief_text(role: &Role, task: Option<&str>, tm: &Team) -> String {
    let stuck = match preset::asks(role, &tm.roles) {
        _ if preset::decides(role) => {
            "If you need what only the person can give, such as a sign-in, finish what you can, then call report and end \
             your turn."
                .into()
        }
        Some(a) => format!("If you are stuck or need a decision, ask `{a}` with message_agent."),
        None => {
            "If you are stuck, or only the person can decide, finish what you can, then call report and end your turn."
                .into()
        }
    };
    let mut parts = vec![
        role.brief.trim().to_string(),
        format!(
            "Your assieme tools: message_agent reaches a teammate by name, list_teammates shows who is here. {stuck} \
             Don't use `asm send`.\n{} When the \
             person answers a question of yours, call record_decision so no teammate asks again.\n\
             The person follows the work on a board of cards. add_task makes a card for a piece of work; set_task moves \
             one: doing when you start it, review when it is committed, done when there is nothing to review. \
             list_tasks shows the cards.",
            brief::READ_FIRST
        ),
        // tried with real agents on 23 December 2026: with other words, some reported the same problem twice
        "The person reads problems in Findings, not in your terminal. Report every problem you find, high and low, with \
         report_finding: one call for each problem, before you finish. First look at list_findings: a problem that is \
         already there is not reported again, use check_finding on it. If you find none, say in your last message what \
         you checked and what you did not."
            .into(),
        "To check a teammate's finding, read it with list_findings, try it yourself, then call check_finding with its \
         number. When a teammate asks you to check a fix, do the same and record fixed or not_fixed."
            .into(),
    ];
    if !role.job.trim().is_empty() {
        parts.insert(1, format!("Your job in this team: {}", role.job.trim()));
    }
    if !role.owns.is_empty() {
        parts.insert(
            1,
            format!(
                "You own these files: {}. Edit only these; ask {}before changing any other file.",
                role.owns.join(", "),
                role.parent.as_ref().map_or_else(String::new, |p| format!("`{p}` "))
            ),
        );
    }
    // Without the goal: the top agent has it as its task, and one with a parent would start on the whole of it
    // instead of waiting for its share. It is in `team_brief` for any agent that looks.
    parts.extend(Some(brief::text(&tm.name, false)).filter(|s| !s.is_empty()));
    // it waits for stops, not work
    let (busy, kids): (Vec<&Role>, Vec<&Role>) = tm
        .roles
        .iter()
        .filter(|r| r.parent.as_deref() == Some(&role.name) && r.name != preset::STEWARD)
        .filter(|r| !preset::gets_commits(r, &tm.roles))
        .partition(|r| has_own_task(r));
    let kids: Vec<String> = kids.iter().map(|r| format!("- {}", r.name)).collect();
    let busy: Vec<String> = busy.iter().map(|r| format!("- {}", r.name)).collect();
    if !busy.is_empty() {
        parts.push(format!("These agents report to you and work on a task of their own:\n{}", busy.join("\n")));
    }
    if let Some(r) =
        tm.roles.iter().find(|r| r.parent.as_deref() == Some(&role.name) && preset::gets_commits(r, &tm.roles))
    {
        parts.push(format!("{} reports to you too, and gets its work from the others.", r.name));
    }
    if !kids.is_empty() {
        parts.push(format!(
            "These agents report to you and wait for you to send them work (with message_agent):\n{}\n\
             They do nothing until you do this. As soon as there is work for one of them{}, send it. When you have \
             reported problems with report_finding yourself, send their numbers to one of them to check. You are not \
             finished until you have.",
            kids.join("\n"),
            if preset::skips_lead(role, &tm.roles) { "" } else { ", such as a commit to review" }
        ));
    }
    match (task.filter(|t| !t.is_empty()), &role.parent) {
        (Some(t), _) => parts.push(t.into()),
        // one resuming its conversation picks up its own work; one added with a first task starts on it
        (None, Some(p)) if !role.cont && !has_own_task(role) => {
            // "wait" had Codex call its own sleep tool, for 12 hours: it looked busy and was nudged (26 December 2026)
            let from = if preset::gets_commits(role, &tm.roles) { format!("The builders and {p}") } else { p.clone() };
            parts.push(format!(
                "{from} will send you your work as a message, which starts your next turn. {NOTHING_YET}"
            ))
        }
        (None, None) if !role.cont && !has_own_task(role) => parts.push(format!(
            "The person has given you no task yet, and their first message starts your next turn. Unless your \
                 instructions above name work to do now, don't ask for a task. {NOTHING_YET}"
        )),
        (None, _) => {}
    }
    parts.join("\n\n")
}

/// Sends the brief, once: under the agent's lock, and not when it already went (labelled, or typed with its label
/// still to set). A second start, a watcher and Start again all come through here; one that finds the lock taken
/// leaves the brief to its holder, rather than wait out its send and hold up the team's other agents.
fn send_brief(rt: &Runtime, t: &str, role: &Role, task: Option<&str>, tm: &Team) -> Result<(), BrainError> {
    let (dir, k) = (briefs_dir(), key(rt, t));
    let Some(_claim) = claim_or_log(&dir, &k, t) else {
        arm(rt, t, role, task, tm, false); // should the holder's send fail, a watcher follows up
        return Ok(());
    };
    send_claimed(rt, t, role, task, tm, &dir, &k, &mut plain)
}

/// Types as any message does.
fn plain(rt: &Runtime, t: &str, text: &str) -> Result<(), RuntimeError> {
    rt.send(t, text, 30.0).map(drop)
}

/// Taken: Some. Held by another: None. No lock file: logged, and Some(None), as the brief still goes without it.
fn claim_or_log(dir: &Path, k: &str, t: &str) -> Option<Option<Claim>> {
    match claim(dir, k, false) {
        Ok(Some(c)) => Some(Some(c)),
        Ok(None) => None,
        Err(e) => {
            eprintln!("brain: no brief lock for {t} in {} ({e}): sending without it", dir.display());
            Some(None)
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn send_claimed(
    rt: &Runtime,
    t: &str,
    role: &Role,
    task: Option<&str>,
    tm: &Team,
    dir: &Path,
    k: &str,
    send: &mut crate::quiet::SendTo,
) -> Result<(), BrainError> {
    let (p, info) = (pending(dir, |_| {}).remove(k), rt.get(t).unwrap_or_default());
    if p.as_ref().is_some_and(|p| p.sent) || info["labels"][BRIEFED] == "1" {
        return Ok(());
    }
    // back in its conversation, it has its brief already
    let say = p.filter(|p| !other_terminal(p.created_ms, info["created_ms"].as_u64())).and_then(|p| p.text);
    let (text, deadline) = (say.unwrap_or_else(|| brief_text(role, task, tm)), Instant::now() + WAIT);
    loop {
        match send(rt, t, &text) {
            Ok(()) => break,
            // Codex's start-up logo can keep animating past the 5 s the core waits for a screen to settle.
            Err(e) if e.kind == "unavailable" && e.message.contains("still starting") && Instant::now() < deadline => {
                std::thread::sleep(Duration::from_secs(1));
            }
            Err(e) => return Err(e.into()),
        }
    }
    if has_own_task(role) {
        forget_first_task(role);
    }
    mark_briefed(rt, t, dir, k);
    Ok(())
}

/// Its message is typed, or it needs none: from here it never reads as unsent, or the next start would type its brief.
fn mark_briefed(rt: &Runtime, t: &str, dir: &Path, k: &str) {
    if label_briefed(rt, t) {
        pending(dir, |all| drop(all.remove(k)));
    } else {
        let now = Pending { sent: true, ..Pending::of(rt, t) };
        pending(dir, |all| match all.get_mut(k) {
            Some(p) if !other_terminal(p.created_ms, now.created_ms) => p.sent = true,
            _ => drop(all.insert(k.into(), now)),
        });
        watch(dir.to_path_buf(), k.into()); // it sets the label later
    }
}

fn label_briefed(rt: &Runtime, t: &str) -> bool {
    (0..3).any(|i| {
        if i > 0 {
            std::thread::sleep(Duration::from_secs(1));
        }
        rt.label(t, &BTreeMap::from([(BRIEFED.to_string(), json!("1"))])).is_ok()
    })
}

fn review_hint(role: &Role) -> String {
    // Assieme's own hooks are trusted at launch; this is someone else's new hook. The CLI adds the attach command.
    format!(
        "{} wants you to review new hooks from your own settings or plugins. Open {} in Terminals and choose: it gets \
         its brief after that.",
        launch::name_of(&role.agent),
        role.name
    )
}

/// A start error in the person's words. The runtime's own messages name terminal ids, builds and holders; the
/// unknown rest is kept, or its first sentence when long.
pub fn plain_start_error(message: &str) -> String {
    let m = message.trim();
    if m.contains("not current for core build") || m.contains("replaced this core's binary") || m.contains("no holder")
    {
        return "Assieme's background service is out of date. Quit Assieme and open it again, then choose Try again."
            .into();
    }
    if m.contains(" is blocked (") {
        return "It was asking a question before it got its task. Open its terminal, answer it, then choose Try again."
            .into();
    }
    if m.chars().count() <= 160 {
        return m.into();
    }
    let first = m.split_inclusive(". ").next().unwrap_or(m).trim_end();
    let mut out: String = first.chars().take(160).collect();
    if out.len() < first.len() {
        out.push('…');
    }
    out
}

fn blocked_hint(role: &Role) -> String {
    format!(
        "{} is asking something before it starts (its own setup or terms). Open {} in Terminals and answer it: it \
         gets its brief after that.",
        launch::name_of(&role.agent),
        role.name
    )
}

fn draft_hint(role: &Role) -> String {
    format!("You have unsent text in {}'s prompt. It gets its brief once you send or clear it.", role.name)
}

/// A live agent that never got its brief, e.g. after the person answered Codex's hook review: its screen decides,
/// as at start. Whatever is still on screen stays the person's; Assieme only types the brief into a clear prompt.
fn brief_live(rt: &Runtime, t: &str, role: &Role, task: Option<&str>, tm: &Team) -> Started {
    // its status as the core has it: a team row's `status` is only its state's name
    let step = rt.get(t).and_then(|info| Ok(next_step(&rt.read(t, 0)?, &info["status"])));
    let done = match step {
        Ok(Step::Brief) => send_brief(rt, t, role, task, tm).map(|()| started(&role.name, Some(t), "running", "")),
        Ok(Step::Review | Step::Wait) => {
            arm(rt, t, role, task, tm, false);
            Ok(started(&role.name, Some(t), "needs-you", &review_hint(role)))
        }
        Ok(_) => {
            arm(rt, t, role, task, tm, false);
            Ok(started(&role.name, Some(t), "needs-you", &blocked_hint(role)))
        }
        Err(e) => Err(e.into()),
    };
    if done.as_ref().is_err_and(is_draft) {
        arm(rt, t, role, task, tm, false);
        set_draft(&briefs_dir(), &key(rt, t), true);
        return started(&role.name, Some(t), "needs-you", &draft_hint(role));
    }
    done.unwrap_or_else(|e: BrainError| started(&role.name, Some(t), "failed", &plain_start_error(&e.message)))
}

/// Where briefs still to send are kept (`pending.json`), with each agent's lock file: a folder no team's brief file
/// can be (a team name begins with a letter or digit).
fn briefs_dir() -> PathBuf {
    crate::quiet::state_dir().join("briefs").join(".pending")
}

/// One terminal of one core: ids such as t8 repeat across cores and machines.
fn key(rt: &Runtime, t: &str) -> String {
    format!("{}|{}|{t}", rt.session, rt.sock.display())
}

/// One agent's lock, the same in every process (flock), released when dropped: what is pressed, typed and labelled
/// for its brief happens under it.
struct Claim(#[allow(dead_code)] std::fs::File);

/// Ok(None): another holds it (only when not `wait`ing).
fn claim(dir: &Path, key: &str, wait: bool) -> std::io::Result<Option<Claim>> {
    let name = crate::util::hex(&Sha256::digest(key.as_bytes())[..12]);
    std::fs::create_dir_all(dir)?;
    let file = std::fs::File::create(dir.join(format!("{name}.lock")))?;
    let how = if wait { libc::LOCK_EX } else { libc::LOCK_EX | libc::LOCK_NB };
    // SAFETY: flock on a descriptor this File owns
    if unsafe { libc::flock(file.as_raw_fd(), how) } == 0 {
        return Ok(Some(Claim(file)));
    }
    let e = std::io::Error::last_os_error();
    if e.kind() == std::io::ErrorKind::WouldBlock { Ok(None) } else { Err(e) }
}

/// A brief still to send: the start ended before it (a prompt that is the person's, such as Codex's hook review,
/// or an agent not reporting at WAIT), or it was typed and its label is still to set (`sent`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Pending {
    session: String,
    sock: PathBuf,
    address: String,
    folder: PathBuf,
    role: String,
    task: Option<String>,
    /// The task is the team's goal: the goal as it is when the brief goes.
    goal: bool,
    cont: bool,
    trusted: bool,
    since_ms: i64,
    sent: bool,
    /// Which terminal of that id: a core that lost its state gives ids again.
    #[serde(default)]
    created_ms: Option<u64>,
    /// What an agent back in its conversation is told, in place of its brief.
    #[serde(default)]
    text: Option<String>,
    /// A person's unsent text was in the prompt at the last try.
    #[serde(default)]
    draft: bool,
}

impl Pending {
    fn of(rt: &Runtime, t: &str) -> Pending {
        Pending {
            session: rt.session.clone(),
            sock: rt.sock.clone(),
            address: t.into(),
            since_ms: Timestamp::now().as_millisecond(),
            created_ms: rt.get(t).ok().and_then(|i| i["created_ms"].as_u64()),
            ..Pending::default()
        }
    }
}

/// Reads `pending.json`, lets `edit` change it and writes it back, under its own lock.
fn pending(dir: &Path, edit: impl FnOnce(&mut BTreeMap<String, Pending>)) -> BTreeMap<String, Pending> {
    let _lock = claim(dir, "pending.json", true).inspect_err(|e| eprintln!("brain: no lock for pending.json ({e})"));
    let path = dir.join("pending.json");
    let mut all: BTreeMap<String, Pending> =
        std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let before = all.clone();
    edit(&mut all);
    if all != before {
        let _ = crate::quiet::write_json(&path, &serde_json::to_value(&all).unwrap_or_default());
    }
    all
}

/// A brief Assieme still has for this terminal: Some(false) while it is to send, Some(true) when it was typed and
/// its label is still to set. The window says a brief is coming only while one is.
pub fn pending_brief(rt: &Runtime, t: &str) -> Option<bool> {
    pending(&briefs_dir(), |_| {}).get(&key(rt, t)).map(|p| p.sent)
}

/// Whether a terminal is so new that its start can still be under way: the start keeps no other record of a brief it is
/// about to send.
pub fn starting(created_ms: Option<i64>, now_ms: i64) -> bool {
    // it waits up to WAIT for the agent, then up to WAIT for its prompt
    created_ms.is_some_and(|at| now_ms - at < 2 * WAIT.as_millis() as i64)
}

/// Whether the brief of the agent in this terminal row is still to go in; None when no start is about to send it one.
pub fn brief_to_come(rt: &Runtime, row: &Value) -> Option<bool> {
    if row["labels"][BRIEFED] == "1" {
        return Some(false);
    }
    match pending_brief(rt, row["address"].as_str().unwrap_or("")) {
        Some(sent) => Some(!sent),
        None => starting(row["created_ms"].as_i64(), Timestamp::now().as_millisecond()).then_some(true),
    }
}

/// Whether its brief waits for a person's unsent text.
pub fn brief_waits(rt: &Runtime, t: &str) -> bool {
    pending(&briefs_dir(), |_| {}).get(&key(rt, t)).is_some_and(|p| !p.sent && p.draft)
}

/// Send now: types with `send` the brief that waits for a person's unsent text, if one does.
pub fn deliver_brief(rt: &Runtime, t: &str, send: &mut crate::quiet::SendTo) {
    let (dir, k) = (briefs_dir(), key(rt, t));
    let _claim = claim(&dir, &k, true).inspect_err(|e| eprintln!("brain: no brief lock for {t} ({e})"));
    let waits = pending(&dir, |_| {}).remove(&k).filter(|p| !p.sent && p.draft);
    if let Some((tm, role, task)) = waits.as_ref().and_then(current) {
        // refused: it stays marked as waiting for the text, and its watcher looks again
        let _ = send_claimed(rt, t, &role, task.as_deref(), &tm, &dir, &k, send);
    }
}

/// Whether an agent back in its conversation still has to be told to carry on.
pub fn owes_message(rt: &Runtime, t: &str) -> bool {
    pending(&briefs_dir(), |_| {}).get(&key(rt, t)).is_some_and(|p| !p.sent && p.text.is_some())
}

/// A start that ended before the brief keeps watching the agent until it is ready, then sends it: answered, Codex's
/// hook review left it at an empty prompt (row 44). Kept in `pending.json`, so a brain started again carries on.
fn arm(rt: &Runtime, t: &str, role: &Role, task: Option<&str>, tm: &Team, trusted: bool) {
    let (dir, k) = (briefs_dir(), key(rt, t));
    let goal = task.is_some_and(|x| !x.is_empty() && brief::load(&tm.name)["goal"] == x);
    let p = Pending {
        folder: tm.folder.clone(),
        role: role.name.clone(),
        task: task.map(String::from),
        goal,
        cont: role.cont,
        trusted,
        ..Pending::of(rt, t)
    };
    pending(&dir, |all| {
        // one left for an earlier terminal of this id is replaced
        if all.get(&k).is_none_or(|old| other_terminal(old.created_ms, p.created_ms)) {
            all.insert(k.clone(), p);
        }
    });
    watch(dir, k);
}

/// Whether the last try met a person's unsent text. Once it has not, the brief has a day again: a question can be next.
fn set_draft(dir: &Path, k: &str, draft: bool) {
    pending(dir, |all| {
        if let Some(p) = all.get_mut(k).filter(|p| p.draft != draft) {
            p.draft = draft;
            if !draft {
                p.since_ms = Timestamp::now().as_millisecond();
            }
        }
    });
}

/// The core refused to type: a person's unsent text is in the prompt. (A `BrainError` keeps no kind.)
fn is_draft(e: &BrainError) -> bool {
    e.message.contains(assieme_core::input::DRAFT)
}

/// Terminals this process watches: one watcher each.
static WATCHED: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// A watcher for every brief still to send: the brain's loop runs it, so one started again carries on.
pub fn rearm() {
    let dir = briefs_dir();
    for k in pending(&dir, |_| {}).into_keys() {
        watch(dir.clone(), k);
    }
}

fn watch(dir: PathBuf, k: String) {
    if !lock(&WATCHED).insert(k.clone()) {
        return;
    }
    std::thread::spawn(move || {
        follow(&dir, &k);
        lock(&WATCHED).remove(&k);
    });
}

/// Every 2 s at first; an agent not ready after 10 minutes is looked at every 30 s, and given up after a day, but
/// never while a person's unsent text is what it waits for (`draft`). A typed brief stays recorded until its label is
/// set or its terminal ends: after a day, every 5 minutes.
pub(crate) fn poll_every(waited_ms: i64, sent: bool, draft: bool) -> Option<Duration> {
    if waited_ms < 600_000 {
        Some(Duration::from_secs(2))
    } else if waited_ms < 86_400_000 || draft {
        Some(Duration::from_secs(30))
    } else {
        sent.then_some(Duration::from_secs(300))
    }
}

/// Another terminal of the same id: only when both are known, as a core that didn't answer leaves one unknown.
fn other_terminal(a: Option<u64>, b: Option<u64>) -> bool {
    matches!((a, b), (Some(a), Some(b)) if a != b)
}

/// How long a core's socket may be missing (a core starting again, for an update) before its agents count as gone.
const NO_SOCKET: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 60 });

/// Drops `read`, unless a newer start replaced it meanwhile.
fn drop_if_same(dir: &Path, k: &str, read: &Pending) {
    pending(dir, |all| {
        if all.get(k) == Some(read) {
            all.remove(k);
        }
    });
}

/// The team, role and task as they are now: an edit while the prompt was up is in the brief.
fn current(p: &Pending) -> Option<(Team, Role, Option<String>)> {
    let tm = preset::load(&p.folder, true).ok()?;
    let mut role = tm.roles.iter().find(|r| r.name == p.role)?.clone();
    role.cont = p.cont;
    let goal = || brief::load(&tm.name)["goal"].as_str().filter(|g| !g.is_empty()).map(String::from);
    let task = if p.goal { goal() } else { p.task.clone() };
    Some((tm, role, task))
}

fn follow(dir: &Path, k: &str) {
    let (mut no_socket, mut told) = (None::<Instant>, false);
    loop {
        let Some(p) = pending(dir, |_| {}).remove(k) else { return }; // briefed, or dropped, elsewhere
        let done = || drop_if_same(dir, k, &p);
        let Some(every) = poll_every(Timestamp::now().as_millisecond() - p.since_ms, p.sent, p.draft) else {
            return done();
        };
        std::thread::sleep(every);
        let rt = Runtime::new(&p.session, Some(p.sock.clone()));
        let info = match rt.get(&p.address) {
            Ok(info) => info,
            Err(e) if ["not_found", "machine_unknown"].contains(&e.kind.as_str()) => return done(),
            Err(_) if !p.sock.exists() => {
                // its core is gone, and its terminals with it, once its socket stays away
                if no_socket.get_or_insert_with(Instant::now).elapsed() >= NO_SOCKET {
                    return done();
                }
                continue;
            }
            Err(_) => continue, // a timeout, or its core starting again: look again
        };
        no_socket = None;
        if other_terminal(info["created_ms"].as_u64(), p.created_ms)
            || info["state"] == "finished"
            || info["labels"][BRIEFED] == "1"
        {
            return done();
        }
        let Some(_claim) = claim_or_log(dir, k, &p.address) else { continue }; // a start of this agent is at it
        if p.sent {
            if label_briefed(&rt, &p.address) {
                return done();
            }
            if !std::mem::replace(&mut told, true) {
                eprintln!("brain: {} had its brief, and its label can't be set: trying again", p.address);
            }
            continue;
        }
        let Ok(screen) = rt.read(&p.address, 0) else { continue };
        let tried = |got: Result<(), BrainError>| set_draft(dir, k, got.is_err_and(|e| is_draft(&e)));
        match next_step(&screen, &info["status"]) {
            Step::Keys(keys) => tried(rt.keys(&p.address, &keys).map_err(BrainError::from)),
            Step::Trust(keys) if p.trusted => tried(rt.keys(&p.address, &keys).map_err(BrainError::from)),
            Step::Brief => {
                let Some((tm, role, task)) = current(&p) else { return done() }; // removed from its team
                let sent = send_claimed(&rt, &p.address, &role, task.as_deref(), &tm, dir, k, &mut plain);
                if sent.is_ok() {
                    return;
                }
                tried(sent); // asking again, the person's text, or the core busy: the next look tries again
            }
            _ => {} // the person's prompt is still up, or it is still starting
        }
    }
}

/// What a starting agent's screen and status call for next.
#[derive(Debug, PartialEq)]
enum Step {
    /// A first-run look or safety note: keep the default.
    Keys(Vec<&'static str>),
    /// The folder-trust prompt: answer yes once the person has agreed for this project.
    Trust(Vec<&'static str>),
    /// Codex's hook review: the person's.
    Review,
    /// Some other question before it starts: the person's.
    Blocked,
    /// It reports and nothing is on screen in the way: send the brief and the task.
    Brief,
    Wait,
}

/// The prompts come before the status: an agent can already report "blocked" while its trust prompt is up, and the
/// brief typed then would land in that prompt and be refused.
fn next_step(screen: &str, status: &Value) -> Step {
    if let Some(keys) = crate::prompts::first_run_keys(screen) {
        return Step::Keys(keys); // Antigravity reports "blocked" on its color scheme screen
    }
    if let Some(keys) = crate::prompts::trust_keys(screen) {
        return Step::Trust(keys);
    }
    if crate::prompts::hook_review(screen) {
        return Step::Review;
    }
    use crate::prompts::{resume_question, server_question, sign_in};
    if resume_question(screen) || server_question(screen) || sign_in(screen) {
        return Step::Blocked;
    }
    // Claude Code's offer to install an LSP plugin is not the person's: declined for now, pressed as its digit like any
    // menu answer; without that choice on screen it is waited out (it closes itself after 30 s), never given the brief
    if screen.contains("Install this LSP plugin?") {
        const DIGITS: [&str; 10] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];
        let no = crate::prompts::menu(screen).into_iter().find(|(_, l)| l == "No" || l.starts_with("Not now"));
        return no.and_then(|(n, _)| DIGITS.get(n as usize)).map_or(Step::Wait, |d| Step::Keys(vec![d]));
    }
    if status["state"] == "blocked" {
        return Step::Blocked;
    }
    if status.as_object().is_some_and(|s| !s.is_empty()) { Step::Brief } else { Step::Wait }
}

#[allow(clippy::too_many_arguments)]
fn start_role(
    tm: &Team,
    rt: &Runtime,
    ask: &dyn Fn(&str) -> bool,
    role: &Role,
    task: Option<&str>,
    trusted: &mut BTreeSet<String>,
    parent: Option<&str>,
    cwd: &str,
    run: &str,
) -> Result<Started, BrainError> {
    let question = format!("Trust {} so {} agents can read, edit and run files there?", tm.project, role.agent);
    // they never ask on screen: Assieme asks first
    if launch::ASKS_TRUST.contains(&role.agent.as_str()) && !trusted.contains(&tm.project) {
        if !ask(&question) {
            return Ok(started(&role.name, None, "exited", "folder not trusted"));
        }
        trusted.insert(tm.project.clone());
    }
    let t = launch_role(tm, rt, role, trusted.contains(&tm.project), parent, cwd, run)?;
    bring_up(tm, rt, ask, role, task, trusted, &t, &question, false)
}

/// Starts the agent's program in its terminal, whose address it returns.
fn launch_role(
    tm: &Team,
    rt: &Runtime,
    role: &Role,
    trusted: bool,
    parent: Option<&str>,
    cwd: &str,
    run: &str,
) -> Result<String, BrainError> {
    if role.agent == "codex" {
        // Codex reads every rules file in its folder: one file for all the team's Codex agents working there.
        let there: Vec<&Role> = tm
            .roles
            .iter()
            .filter(|r| r.agent == "codex" && (r.name == role.name || worktree::folder(tm, r) == cwd))
            .collect();
        if there.iter().any(|r| r.level.is_some()) {
            worktree::exclude(&tm.project, crate::permissions::RULES_FILE);
        }
        launch::d2::write_codex_rules(cwd, &there);
    }
    let name = terminal_name(&tm.name, &role.name);
    let (ticket, port) =
        if role.container { (Some(crate::bridge::issue()), crate::bridge::port()) } else { (None, None) };
    let bridge = port.map(|p| format!("{p}/{}", ticket.as_deref().unwrap_or("")));
    let argv = launch::argv(role, Some(cwd), Some(&name), bridge.as_deref(), trusted)?;
    let mut labels = BTreeMap::from([
        (TEAM.into(), tm.name.clone()),
        (ROLE.into(), role.name.clone()),
        (KIND.into(), role.agent.clone()),
        (RUN.into(), run.to_string()),
    ]);
    if let Some(id) = launch::resume(role) {
        labels.insert(SESSION.into(), id);
    }
    let t = rt.start(&argv, cwd, &labels, Some(&name), parent)?;
    if let Some(ticket) = &ticket {
        crate::bridge::bind(ticket, &t);
    }
    Ok(t)
}

/// `later`: its message goes once the whole team has started (`start_back`), so none is sent or queued here.
#[allow(clippy::too_many_arguments)]
fn bring_up(
    tm: &Team,
    rt: &Runtime,
    ask: &dyn Fn(&str) -> bool,
    role: &Role,
    task: Option<&str>,
    trusted: &mut BTreeSet<String>,
    t: &str,
    question: &str,
    later: bool,
) -> Result<Started, BrainError> {
    // A start that fails once the terminal exists stops it: left running, it looked healthy and never got its work.
    wait_ready(tm, rt, ask, role, task, trusted, t, question, later).inspect_err(|_| {
        let _ = rt.kill(t);
    })
}

#[allow(clippy::too_many_arguments)]
fn wait_ready(
    tm: &Team,
    rt: &Runtime,
    ask: &dyn Fn(&str) -> bool,
    role: &Role,
    task: Option<&str>,
    trusted: &mut BTreeSet<String>,
    t: &str,
    question: &str,
    later: bool,
) -> Result<Started, BrainError> {
    let t = t.to_string();
    let mut deadline = Instant::now() + WAIT;
    let follow_up = |trusted: &BTreeSet<String>| {
        if !later {
            arm(rt, &t, role, task, tm, trusted.contains(&tm.project));
        }
    };
    // it keeps running: the watcher tries again until the text is gone
    let behind_text = |trusted: &BTreeSet<String>| {
        follow_up(trusted);
        set_draft(&briefs_dir(), &key(rt, &t), true);
        Ok(started(&role.name, Some(&t), "needs-you", &draft_hint(role)))
    };
    let press = |keys: &[&str]| rt.keys(&t, keys).map_err(BrainError::from);
    loop {
        let info = rt.get(&t)?;
        if info["state"] == "finished" {
            return Ok(started(&role.name, Some(&t), "exited", &tail(rt, &t)));
        }
        let screen = rt.read(&t, 0)?;
        match next_step(&screen, &info["status"]) {
            Step::Keys(keys) => {
                match press(&keys) {
                    Err(e) if is_draft(&e) => return behind_text(trusted),
                    pressed => pressed?,
                }
                deadline = Instant::now() + WAIT;
                std::thread::sleep(Duration::from_secs(1));
                continue;
            }
            Step::Trust(keys) => {
                if !trusted.contains(&tm.project) {
                    if !ask(question) {
                        rt.kill(&t)?;
                        return Ok(started(&role.name, Some(&t), "exited", "folder not trusted"));
                    }
                    trusted.insert(tm.project.clone());
                }
                match press(&keys) {
                    Err(e) if is_draft(&e) => return behind_text(trusted),
                    pressed => pressed?,
                }
                deadline = Instant::now() + WAIT;
                std::thread::sleep(Duration::from_secs(1));
                continue;
            }
            Step::Review => {
                follow_up(trusted);
                return Ok(started(&role.name, Some(&t), "needs-you", &review_hint(role)));
            }
            // its own setup or terms: the person's to answer, not ours
            Step::Blocked => {
                follow_up(trusted);
                return Ok(started(&role.name, Some(&t), "needs-you", &blocked_hint(role)));
            }
            Step::Brief if later => return Ok(started(&role.name, Some(&t), "running", "")),
            Step::Brief => {
                return match send_brief(rt, &t, role, task, tm) {
                    Ok(()) => Ok(started(&role.name, Some(&t), "running", "")),
                    // it began asking before its brief arrived: the question is the person's, so it keeps running
                    Err(e) if e.message.contains(" is blocked (") => {
                        follow_up(trusted);
                        Ok(started(&role.name, Some(&t), "needs-you", &blocked_hint(role)))
                    }
                    Err(e) if is_draft(&e) => behind_text(trusted),
                    Err(e) => Err(e),
                };
            }
            Step::Wait => {}
        }
        if Instant::now() >= deadline {
            // a prompt can still come up, or the agent report, after WAIT
            follow_up(trusted);
            return Ok(started(&role.name, Some(&t), "not-reporting", &tail(rt, &t)));
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

/// Its program was there when the team started: it is replacing itself, so there is one more try once it is back.
fn wait_for_program(role: &Role) {
    let until = Instant::now() + UPDATE_WAIT;
    while !launch::missing_clis(std::slice::from_ref(role)).is_empty() && Instant::now() < until {
        std::thread::sleep(Duration::from_secs(1));
    }
}

/// What an agent that returns is told, once the whole team has started.
pub enum First {
    /// Its brief, with this task.
    Brief(Option<String>),
    /// This: its brief is already in the conversation.
    Say(String),
    Quiet,
}

/// One agent to start again: `role` says in which conversation, `cwd` is its copy.
pub struct Back {
    pub role: Role,
    pub cwd: String,
    pub first: First,
}

/// Messages to send once all agents have started: while their keys are in `WATCHED`, no watcher starts for them.
/// Dropped, also by a panic, it lets them go.
struct Later(PathBuf, Vec<String>);

impl Drop for Later {
    fn drop(&mut self) {
        for k in self.1.drain(..) {
            lock(&WATCHED).remove(&k);
            watch(self.0.clone(), k);
        }
    }
}

impl Later {
    /// In `pending.json`, so a brain started again in between still sends it.
    fn add(&mut self, rt: &Runtime, t: &str, tm: &Team, role: &Role, task: Option<&str>, text: Option<&str>) {
        let k = key(rt, t);
        lock(&WATCHED).insert(k.clone()); // before it is written: the loop's `rearm` sends whatever it finds
        let p = Pending {
            folder: tm.folder.clone(),
            role: role.name.clone(),
            task: task.map(String::from),
            cont: role.cont,
            trusted: true,
            text: text.map(String::from),
            ..Pending::of(rt, t)
        };
        pending(&self.0, |all| drop(all.insert(k.clone(), p)));
        self.1.push(k);
    }
}

/// Starts each agent in order in the team's `run`, calls `on` after each, and lets their messages go once all have
/// started, so none writes to a teammate that isn't back yet. One that fails is its own row and does not stop the rest.
/// Once the person has stopped the team after `since` (ms), no agent starts any more: its state is "stopped".
pub fn start_back(
    tm: &Team,
    rt: &Runtime,
    run: &str,
    since: i64,
    back: &[Back],
    on: &dyn Fn(&Started),
) -> Vec<Started> {
    let stopped = || crate::comeback::stopped_since(&tm.name, since);
    let rows = status(rt, Some(&tm.name)).unwrap_or_default();
    let mut addresses: BTreeMap<String, String> = rows
        .iter()
        .filter(|r| r["state"] == "live")
        .filter_map(|r| Some((r["role"].as_str()?.to_string(), r["address"].as_str()?.to_string())))
        .collect();
    // the person's click is their agreement to trust the folder, as in Start
    let mut trusted = BTreeSet::from([tm.project.clone()]);
    let (mut later, mut out) = (Later(briefs_dir(), vec![]), vec![]);
    for Back { role, cwd, first } in back {
        let parent = role.parent.as_ref().and_then(|p| addresses.get(p)).cloned();
        let mut go = || -> Result<Started, BrainError> {
            if stopped() {
                return Ok(started(&role.name, None, "stopped", ""));
            }
            let t = launch_role(tm, rt, role, true, parent.as_deref(), cwd, run)?;
            if stopped() {
                rt.stop(&t)?; // the stop may have listed the terminals before this one
                return Ok(started(&role.name, None, "stopped", ""));
            }
            match first {
                First::Quiet => mark_briefed(rt, &t, &later.0, &key(rt, &t)),
                First::Brief(task) => later.add(rt, &t, tm, role, task.as_deref(), None),
                First::Say(text) => later.add(rt, &t, tm, role, None, Some(text)),
            }
            bring_up(tm, rt, &|_| true, role, None, &mut trusted, &t, "", true)
        };
        let mut s = go();
        if s.as_ref().is_ok_and(program_gone) {
            wait_for_program(role);
            s = go();
        }
        let mut s = s.unwrap_or_else(|e| started(&role.name, None, "failed", &plain_start_error(&e.message)));
        if ["failed", "exited"].contains(&s.state.as_str()) && stopped() {
            s = started(&role.name, None, "stopped", "");
        }
        if let Some(a) = &s.address {
            addresses.insert(role.name.clone(), a.clone());
        }
        on(&s);
        out.push(s);
    }
    out
}

/// Whether the team's task is this agent's: its lead's, and the steward has no parent and is told it too. An agent
/// added later with Reports to "Nobody" is a top agent as well, but the task isn't its own.
pub(crate) fn takes_task(tm: &Team, role: &Role) -> bool {
    let lead = tm.roles.iter().find(|r| r.parent.is_none() && r.name != preset::STEWARD).map(|r| r.name.as_str());
    role.parent.is_none() && (lead == Some(role.name.as_str()) || role.name == preset::STEWARD)
}

/// Start a team's roles (only `only` when given); `ask` answers a yes-or-no question.
pub fn start(
    tm: &Team,
    task: Option<&str>,
    rt: &Runtime,
    ask: &dyn Fn(&str) -> bool,
    only: Option<&str>,
) -> Result<Vec<Started>, BrainError> {
    start_telling(tm, task, rt, ask, only, &|_| {})
}

/// `start` that tells `on` of each agent as it is up, or has failed, while the others still start.
pub fn start_telling(
    tm: &Team,
    task: Option<&str>,
    rt: &Runtime,
    ask: &dyn Fn(&str) -> bool,
    only: Option<&str>,
    on: &dyn Fn(&Started),
) -> Result<Vec<Started>, BrainError> {
    let mut roles: Vec<&Role> = tm.roles.iter().collect();
    if let Some(o) = only.filter(|o| !o.is_empty()) {
        roles.retain(|r| r.name == o);
        if roles.is_empty() {
            return Err(TeamError(format!("no role named '{o}' in team '{}'", tm.name)).into());
        }
    }
    let missing = launch::missing_clis(&roles.iter().map(|r| (*r).clone()).collect::<Vec<_>>());
    if !missing.is_empty() {
        return Err(TeamError(format!(
            "not installed: {}. Install it, then start the team again.",
            missing.join(", ")
        ))
        .into());
    }
    for r in roles.iter().filter(|r| r.container) {
        if let Some(p) = launch::d2::container_problem(&r.agent).filter(|p| !p.is_empty()) {
            return Err(TeamError(format!("{} runs in a container. {p}", r.name)).into());
        }
    }
    worktree::check_repo(&tm.project)?;
    let task = task.filter(|t| !t.is_empty());
    if let (Some(t), None) = (task, only) {
        brief::save(&tm.name, Some(t), None)?; // what the whole team is for; rules and decisions stay
    }
    let live: BTreeMap<String, Value> = status(rt, Some(&tm.name))?
        .into_iter()
        .filter(|r| r["state"] == "live")
        .filter_map(|r| Some((r["role"].as_str()?.to_string(), r)))
        .collect();
    // Every worktree before the first agent, so a branch or worktree problem refuses before anything runs.
    let mut cwds = BTreeMap::new();
    for r in roles.iter().filter(|r| !live.contains_key(&r.name)) {
        cwds.insert(r.name.clone(), worktree::ensure(tm, r)?);
    }
    let run = live
        .values()
        .find_map(|r| r["run"].as_str().map(String::from))
        // one agent started alone joins the run whose others are still offered: a new run would withdraw them
        .or_else(|| only.and_then(|_| crate::comeback::run_of(&tm.name)).map(|r| r.run).filter(|r| !r.is_empty()))
        .unwrap_or_else(|| jiff::Timestamp::now().as_millisecond().to_string());
    let mut trusted = BTreeSet::new();
    let mut addresses: BTreeMap<String, Option<String>> =
        live.iter().map(|(n, r)| (n.clone(), r["address"].as_str().map(String::from))).collect();
    let mut out = vec![];
    for role in roles {
        // asked of this one agent, or of those the team's task is for
        let mine = if only.is_some() || takes_task(tm, role) { task } else { None };
        let s = match live.get(&role.name) {
            None => {
                let parent = role.parent.as_deref().and_then(|p| addresses.get(p)).and_then(Option::as_deref);
                // one agent that can't start doesn't stop the rest: its row says why
                let mut go = || {
                    start_role(tm, rt, ask, role, mine, &mut trusted, parent, &cwds[&role.name], &run)
                        .unwrap_or_else(|e| started(&role.name, None, "failed", &plain_start_error(&e.message)))
                };
                let mut s = go();
                if program_gone(&s) {
                    wait_for_program(role);
                    s = go();
                }
                let waits = task.is_none() && !has_own_task(role) && !role.cont;
                if let (Some(p), true) = (parent, only.is_some() && waits && s.state == "running") {
                    // an agent added to a running team: its parent's first message is long gone. The parent may
                    // have gone: the new agent still started.
                    let note = format!(
                        "assieme: {0} now reports to you and waits for work. Reach it with message_agent, as \"{0}\".",
                        role.name
                    );
                    let from = crate::quiet::Sender { name: "Assieme", caller: None };
                    if let Err(e) = crate::quiet::send_or_hold(rt, p, &note, &from) {
                        eprintln!(
                            "assieme: {} was not told about {}: {e}",
                            role.parent.as_deref().unwrap_or(p),
                            role.name
                        );
                    }
                }
                s
            }
            Some(row) if row["briefed"] == true => started(&role.name, row["address"].as_str(), "already-running", ""),
            // one that can't take its brief doesn't stop the rest either
            Some(row) => brief_live(rt, row["address"].as_str().unwrap_or(""), role, mine, tm),
        };
        addresses.insert(role.name.clone(), s.address.clone());
        on(&s);
        out.push(s);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRUST: &str = "Do you trust the files in this folder?\n ❯ 1. Yes, I trust this folder\n 2. No, exit";

    #[test]
    fn the_trust_prompt_is_answered_before_the_brief_even_when_the_agent_already_reports() {
        // Claude Code 2.1 reports "blocked" while its trust prompt is up: typing the brief then was refused.
        assert_eq!(
            next_step(TRUST, &json!({"state": "blocked", "kind": "permission"})),
            Step::Trust(vec!["down", "enter"])
        );
        assert_eq!(next_step(TRUST, &json!({"state": "idle"})), Step::Trust(vec!["down", "enter"]));
        assert_eq!(next_step(TRUST, &Value::Null), Step::Trust(vec!["down", "enter"]));
    }

    #[test]
    fn a_terminals_name_is_one_the_core_accepts() {
        for (team, role) in [
            ("Shop App", "Builder"),
            ("café", "ünit"),
            ("_x", "y"),
            ("a-team-with-a-long-name", "documentation-writer"),
        ] {
            let name = terminal_name(team, role);
            assert!(assieme_core::addr::check_name(&name).is_ok(), "{name}");
        }
        assert_eq!(terminal_name("shop-app", "builder"), "shop-app-builder", "a good name stays");
        let long = |role: &str| terminal_name("a-team-with-a-long-name", role);
        assert_ne!(long("documentation-writer"), long("documentation-reader"));
    }

    /// Claude Code 2.1.353's wording, as read on 19 Dec 2026: "No, exit" is first and holds the cursor.
    #[test]
    fn the_repository_trust_prompt_is_answered_too() {
        let screen = " Trust this repository?\n /tmp/hand\n Files here can run code without asking. Learn more\n\n ❯ No, \
                      exit\n   Yes, I trust this repository\n\n enter to confirm · esc to cancel";
        assert_eq!(next_step(screen, &json!({"state": "blocked"})), Step::Trust(vec!["down", "enter"]));
    }

    /// Row 50: the job New team shows is what the agent is told, so a rewritten job is never left to an old brief.
    #[test]
    fn the_brief_names_the_job_shown_in_new_team() {
        let role = Role {
            brief: "You are a builder.".into(),
            job: "implements src/slugify.js".into(),
            parent: Some("lead".into()),
            ..Role::new("builder", "claude")
        };
        let tm = Team { name: "no-such-team-brief-job".into(), roles: vec![role.clone()], ..Team::default() };
        let text = brief_text(&role, None, &tm);
        assert!(text.contains("Your job in this team: implements src/slugify.js"), "{text}");
        let none = Role { job: String::new(), ..role };
        assert!(!brief_text(&none, None, &tm).contains("Your job"));
    }

    #[test]
    fn a_stuck_agent_finishes_its_other_work_and_asks_the_steward_when_there_is_one() {
        let owner =
            Role { parent: Some("planner".into()), owns: vec!["src/cart".into()], ..Role::new("builder", "claude") };
        let mut tm = Team {
            name: "no-such-team-stuck".into(),
            roles: vec![Role::new("planner", "claude"), owner.clone()],
            ..Team::default()
        };
        let text = brief_text(&owner, None, &tm);
        let alone =
            "If you are stuck, or only the person can decide, finish what you can, then call report and end your turn.";
        assert!(text.contains(alone), "{text}");
        assert!(text.contains("Edit only these; ask `planner` before changing any other file."), "{text}");
        tm.roles.push(Role::new(preset::STEWARD, "claude"));
        let text = brief_text(&owner, None, &tm);
        assert!(text.contains("If you are stuck or need a decision, ask `steward` with message_agent."), "{text}");
        assert!(!text.contains(alone), "{text}");
        assert!(brief_text(&tm.roles[2], None, &tm).contains(alone), "the steward itself asks the person");
        tm.roles[0].level = Some(crate::permissions::FULL.into());
        let text = brief_text(&owner, None, &tm);
        assert!(text.contains("If you are stuck or need a decision, ask `planner` with message_agent."), "{text}");
        let text = brief_text(&tm.roles[0], None, &tm);
        assert!(text.contains("If you need what only the person can give, such as a sign-in,"), "{text}");
    }

    #[test]
    fn a_parent_is_told_to_have_findings_checked() {
        let kid = Role { parent: Some("builder".into()), ..Role::new("reviewer", "claude") };
        let lead = Role::new("builder", "claude");
        let tm = Team { name: "no-such-team-checks".into(), roles: vec![lead.clone(), kid], ..Team::default() };
        let text = brief_text(&lead, None, &tm);
        // tried with real agents on 23 December 2026: without "you reported yourself", a reviewer sent its checker nothing
        assert!(
            text.contains(
                "such as a commit to review, send it. When you have reported problems with report_finding yourself, send \
                 their numbers to one of them to check. You are not finished until you have."
            ),
            "{text}"
        );
        // builders send their commits to the reviewer beside them, so the lead is not told to
        let under = |n: &str| Role { parent: Some("planner".into()), ..Role::new(n, "claude") };
        let review = Role { kind: Some("reviewer".into()), checkout: "read-only".into(), ..under("reviewer") };
        let tm = Team { roles: vec![Role::new("planner", "claude"), under("builder"), review], ..tm };
        let text = brief_text(&tm.roles[0], None, &tm);
        assert!(text.contains("As soon as there is work for one of them, send it. When you have"), "{text}");
        assert!(text.contains("- builder\nThey do nothing"), "{text}");
        assert!(text.contains("reviewer reports to you too, and gets its work from the others."), "{text}");
        assert!(brief_text(&tm.roles[2], None, &tm).contains("The builders and planner will send you your work"));
        assert!(brief_text(&tm.roles[1], None, &tm).contains("\n\nplanner will send you your work"));
    }

    #[test]
    fn the_brief_explains_findings() {
        let report = "The person reads problems in Findings, not in your terminal. Report every problem you find, high and low, with report_finding: one call for each problem, before you finish. First look at list_findings: a problem that is already there is not reported again, use check_finding on it. If you find none, say in your last message what you checked and what you did not.";
        let check = "To check a teammate's finding, read it with list_findings, try it yourself, then call check_finding with its number. When a teammate asks you to check a fix, do the same and record fixed or not_fixed.";
        let lead = Role::new("planner", "claude");
        let roles = [
            Role { parent: Some("planner".into()), ..Role::new("builder", "codex") },
            Role { brief: crate::newteam::kind_brief("reviewer"), ..Role::new("reviewer", "claude") },
            lead,
        ];
        let tm = Team { name: "no-such-team-findings".into(), roles: roles.to_vec(), ..Team::default() };
        for role in &roles {
            let text = brief_text(role, Some("Look for bugs."), &tm);
            assert!(text.contains(&format!("\n\n{report}\n\n{check}\n\n")), "{}: {text}", role.name);
        }
        assert!(crate::newteam::kind_brief("reviewer").contains("not in report_finding"));
    }

    #[test]
    fn start_errors_read_plainly() {
        let holder =
            "no holder: holder build 16777234:1 / login Some(LoginSession { id: 1 }) is not current for core build 2";
        assert!(plain_start_error(holder).starts_with("Assieme's background service is out of date."));
        assert!(plain_start_error("t8 is blocked (permission)").starts_with("It was asking a question"));
        assert_eq!(
            plain_start_error("not installed: codex. Install it, then start again."),
            "not installed: codex. Install it, then start again."
        );
        let long = format!("First sentence. {}", "y".repeat(200));
        assert_eq!(plain_start_error(&long), "First sentence.");
        assert_eq!(plain_start_error(&"x".repeat(200)).chars().count(), 161);
    }

    #[test]
    fn a_watcher_looks_less_often_after_ten_minutes_and_gives_up_after_a_day() {
        assert_eq!(poll_every(0, false, false), Some(Duration::from_secs(2)));
        assert_eq!(poll_every(600_000, false, false), Some(Duration::from_secs(30)));
        assert_eq!(poll_every(86_400_000, false, false), None);
        // a typed brief's label is tried for as long as its terminal lives, every 5 minutes after a day
        assert_eq!(poll_every(600_000, true, false), Some(Duration::from_secs(30)));
        assert_eq!(poll_every(86_400_000, true, false), Some(Duration::from_secs(300)));
    }

    #[test]
    fn a_brief_behind_text_outlives_a_day() {
        assert_eq!(poll_every(86_400_001, false, true), Some(Duration::from_secs(30)));
        assert_eq!(poll_every(86_400_001, false, false), None);
        assert_eq!(poll_every(0, false, true), Some(Duration::from_secs(2)));
        // once the prompt is free it has a day again: what comes next can be a question
        use crate::testkit::{ENV, Temp};
        let _env = lock(&ENV);
        let tmp = Temp::new();
        let dir = tmp.0.join("briefs");
        pending(&dir, |all| drop(all.insert("k".into(), Pending { draft: true, since_ms: 1, ..Pending::default() })));
        let read = || pending(&dir, |_| {}).remove("k").unwrap();
        set_draft(&dir, "k", true);
        assert_eq!(read().since_ms, 1);
        set_draft(&dir, "k", false);
        assert!(!read().draft && read().since_ms > 1);
    }

    /// Review of row 44, 1: a start doesn't wait for a brief under way (up to 90 s, holding up the team's other
    /// agents): it leaves the brief to the one sending it.
    #[test]
    fn a_start_leaves_a_brief_under_way_to_its_sender() {
        use crate::testkit::{ENV, FakeCore, Temp};
        let _env = lock(&ENV);
        let tmp = Temp::new();
        tmp.set_env();
        let sock = tmp.0.join("core.sock");
        let get = json!({"state": "live", "status": {"state": "idle"}, "labels": {}});
        let core = FakeCore::start(
            &sock,
            [("terminal.get", get), ("terminal.send", json!({})), ("terminal.label", json!({}))].into(),
        );
        let rt = Runtime::new("t", Some(sock));
        let (dir, k) = (briefs_dir(), key(&rt, "t1"));
        let _held = claim(&dir, &k, true).unwrap().unwrap(); // a watcher typing the brief
        let second = {
            let rt = rt.clone();
            std::thread::spawn(move || send_brief(&rt, "t1", &Role::new("b", "claude"), None, &Team::default()))
        };
        std::thread::sleep(Duration::from_secs(1));
        assert!(second.is_finished(), "it waited for the brief under way");
        second.join().unwrap().unwrap();
        assert!(core.calls("terminal.send").is_empty(), "sent twice");
        // third review, 3: should that send fail, a watcher follows up
        assert_eq!(pending_brief(&rt, "t1"), Some(false), "left to nobody");
    }

    /// Second review of row 44, 2: an entry for a core that is gone (its socket missing for `NO_SOCKET`) ends, not
    /// after a day.
    #[test]
    fn a_brief_for_a_core_that_is_gone_is_dropped() {
        use crate::testkit::{ENV, Temp, wait_until};
        let _env = lock(&ENV);
        let tmp = Temp::new();
        tmp.set_env();
        let rt = Runtime::new("t", Some(tmp.0.join("gone.sock")));
        pending(&briefs_dir(), |all| drop(all.insert(key(&rt, "t-new"), Pending::of(&rt, "t-new"))));
        let began = Instant::now();
        rearm();
        wait_until("dropping the entry", Duration::from_secs(20), || pending_brief(&rt, "t-new").is_none());
        assert!(began.elapsed() >= NO_SOCKET, "dropped at its first look");
    }

    /// Third review of row 44, 3: a watcher drops only the entry it read, never a newer start's.
    #[test]
    fn a_watcher_drops_only_the_entry_it_read() {
        use crate::testkit::{ENV, Temp};
        let _env = lock(&ENV);
        let tmp = Temp::new();
        let dir = tmp.0.join("briefs");
        let read = Pending { address: "t1".into(), since_ms: 1, ..Pending::default() };
        let newer = Pending { since_ms: 2, ..read.clone() };
        pending(&dir, |all| drop(all.insert("k".into(), newer.clone())));
        drop_if_same(&dir, "k", &read);
        assert_eq!(pending(&dir, |_| {}).get("k"), Some(&newer));
        drop_if_same(&dir, "k", &newer);
        assert!(pending(&dir, |_| {}).is_empty());
    }

    #[test]
    fn hook_review_and_other_questions_go_to_the_person_and_a_clear_screen_gets_the_brief() {
        assert_eq!(next_step("Hooks need review before they run", &json!({"state": "idle"})), Step::Review);
        assert_eq!(next_step("Accept the terms?", &json!({"state": "blocked"})), Step::Blocked);
        assert_eq!(next_step("Choose your color scheme:", &json!({"state": "blocked"})), Step::Keys(vec!["enter"]));
        assert_eq!(next_step("> ", &json!({"state": "idle"})), Step::Brief);
        let lsp = "Install this LSP plugin?\n❯ 1. Yes, install\n  2. Not now\n  3. Never\n  4. Disable all LSP recommendations";
        assert_eq!(next_step(lsp, &json!({"state": "idle"})), Step::Keys(vec!["2"]));
        assert_eq!(next_step(lsp, &json!({"state": "blocked"})), Step::Keys(vec!["2"]));
        let unknown = "Install this LSP plugin?\n❯ 1. Yes, install\n  2. Never for this plugin";
        assert_eq!(next_step(unknown, &json!({"state": "idle"})), Step::Wait, "no decline on screen: wait it out");
        let resume = "Resuming the full session uses a lot of your usage limits.\n ❯ 1. Resume from summary (instant, recommended)\n   2. Resume full session as-is\n Enter to confirm";
        assert_eq!(next_step(resume, &json!({"state": "idle"})), Step::Blocked, "no message is typed into it");
        assert_eq!(next_step(resume, &Value::Null), Step::Blocked);
        assert_eq!(next_step(crate::prompts::SERVERS, &json!({})), Step::Blocked, "the person chooses");
        assert_eq!(next_step("", &json!({})), Step::Wait);
        assert_eq!(next_step("", &Value::Null), Step::Wait);
    }

    /// Claude Code 2.1.353's sign-in screens, as read on 19 Dec 2026: its SessionStart hook has already reported, and a
    /// brief typed there picks a login method and its Enter finishes the sign-in, so the brief and the next message
    /// were lost.
    #[test]
    fn a_sign_in_screen_keeps_the_brief_back() {
        let idle = json!({"state": "idle"});
        let method = " Claude Code can be used with your Claude subscription or billed based on API usage through your \
                      Console account.\n\n Select login method:\n\n ❯ 1. Claude account with subscription · Individual, \
                      Team, or Enterprise\n   2. Anthropic Console account · API usage billing";
        assert_eq!(next_step(method, &idle), Step::Blocked);
        assert_eq!(next_step(" ✢ Opening browser to sign in…\n\n esc to go back", &idle), Step::Blocked);
        let code = " Browser didn't open? Use the URL below to sign in (c to copy)\n\n Paste code here if prompted\n > \n\n \
                    esc to go back";
        assert_eq!(next_step(code, &idle), Step::Blocked);
        assert_eq!(next_step(" Login successful. Press Enter to continue…", &idle), Step::Blocked);
        // after it, the conversation keeps the line: the prompt is clear
        assert_eq!(next_step("❯ /login\n  ⎿  Login successful\n\n❯ ", &idle), Step::Brief);
    }

    /// 21 Dec, B2: Stop ends the agents between steps at once and leaves one still working after the wait running,
    /// named, for Force stop.
    #[test]
    fn stop_leaves_an_agent_still_working_after_the_wait_running() {
        use crate::testkit::{ENV, FakeCore, Temp};
        let _env = lock(&ENV);
        let tmp = Temp::new();
        tmp.set_env();
        let sock = tmp.0.join("core.sock");
        let row = |a: &str, role: &str, state: &str| {
            json!({"address": a, "state": "live", "status": {"state": state},
                   "labels": {TEAM: "shop", ROLE: role}})
        };
        let list = json!({"terminals": [row("t1", "planner", "idle"), row("t2", "builder-3", "working")]});
        let core = FakeCore::start(
            &sock,
            [("terminal.list", list), ("terminal.wait", json!({"ended": false})), ("terminal.kill", json!(null))]
                .into(),
        );
        let rt = Runtime::new("t", Some(sock));
        let (stopped, running) = stop_gently(&rt, "shop", 0.1).unwrap();
        assert_eq!((stopped, running), (1, vec!["builder-3".to_string()]));
        let killed: Vec<Value> = core.calls("terminal.kill").iter().map(|c| c["terminal"].clone()).collect();
        assert_eq!(killed, [json!("t1")], "the working agent is not ended");
        assert_eq!(core.calls("terminal.wait").len(), 1, "only the working agent is waited for");
        // Force stop: the old stop, every live agent at once
        assert_eq!(stop(&rt, "shop").unwrap(), 2);
    }
}
