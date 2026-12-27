//! Bringing back a team that was cut off or stopped: each agent in its own conversation, or fresh in its own copy.
use super::start::{Shared, container_ready, fill, finish, record};
use super::*;
use crate::comeback::{self, Cause, Dirs, Entry, Problem, Run, Switch, Why};
use crate::team::{Back, First};
use crate::{agenttools, brief, budget, fixes, panes, preset, review, util};

const FRESH: &str = "This copy may hold work from an earlier conversation that can't be opened any more. Read `git status` \
                     and `git log` to see where it got to, then finish the task in your brief.";

/// The task of an agent that starts a new conversation as its settings changed.
const TAKE_OVER: &str = "You are taking over from an earlier conversation. Read `git status` and `git log` to see its \
                         work in this copy. Wait for your next task before you change files.";

/// What an agent that was working is told once it is back. `stopped`: by the person.
fn carry_on(stopped: bool, cause: Option<Cause>) -> String {
    let first = match cause {
        _ if stopped => "You were stopped by the person while you were working.",
        Some(Cause::MacRestart) => "Your Mac restarted while you were working.",
        Some(Cause::Quit) => "Assieme was closed while you were working.",
        _ => "Your terminal stopped unexpectedly while you were working.",
    };
    if stopped {
        return format!("{first} Carry on from where you were. If you were waiting for an answer, ask again.");
    }
    format!(
        "{first} Commands that were running have ended. Check what was finished, then carry on. If you were waiting \
         for an answer, ask again."
    )
}

/// What the agent was doing, and what it does once it is back, as the offer shows them.
fn plan(team: &str, role: &str, e: &Entry) -> (&'static str, &'static str) {
    let was = if fixes::is_paused(team, role) || budget::is_paused(team, role) {
        "paused"
    } else {
        match e.state.as_str() {
            panes::ASKING => "asking",
            panes::WORKING | panes::STUCK => "working",
            _ => "waiting",
        }
    };
    let then = match was {
        _ if !e.briefed => "brief",
        "working" | "asking" => "carry_on",
        _ => "wait",
    };
    (was, then)
}

fn kept(why: Why, text: String) -> Problem {
    Problem { text, why, ..Problem::default() }
}

fn fresh(why: Why, text: String) -> Problem {
    Problem { text, why, fresh: true, switch: None }
}

/// The branch the copy is on (empty for none) and the agent's own, when they differ and its own matters.
fn elsewhere(tm: &Team, role: &Role, folder: &str) -> Option<(String, String)> {
    // a folder brought over without a branch may be on any
    let any =
        role.worktree.as_deref().is_some_and(|w| !w.is_empty()) && role.branch.as_deref().unwrap_or("").is_empty();
    if role.checkout == "read-only" || role.container || any {
        return None;
    }
    let (now, own) = (worktree::run(folder, &["branch", "--show-current"]).out, worktree::branch_of(tm, role));
    (now != own).then_some((now, own))
}

/// The offer to switch the copy back, while the agent's own branch is there.
fn switch(tm: &Team, folder: &str, now: String, own: String) -> Option<Switch> {
    let branch = format!("refs/heads/{own}");
    if !worktree::run(folder, &["rev-parse", "--verify", "--quiet", &branch]).ok {
        return None;
    }
    // the project's own commits are not the agent's: a copy left on `develop`, say
    let base = worktree::run(&tm.project, &["rev-parse", "--verify", "--quiet", worktree::base(&tm.project)]).out;
    let commits = worktree::run(folder, &["rev-list", "--count", "HEAD", "--not", &branch, &base]).out;
    Some(Switch { now, own, commits: commits.parse().unwrap_or(0) })
}

/// Lets one switch run at a time: a second click finds the copy on its branch.
static SWITCHING: Mutex<()> = Mutex::new(());

/// Where a clash is: "`retry.py`, lines 4 to 6".
fn place(c: &review::Clash) -> String {
    let lines: Vec<String> =
        c.lines.iter().map(|(a, b)| if a == b { a.to_string() } else { format!("{a} to {b}") }).collect();
    let word = if matches!(c.lines[..], [(a, b)] if a == b) { "line" } else { "lines" };
    let at = if lines.is_empty() { String::new() } else { format!(", {word} {}", util::and_list(&lines, 5)) };
    format!("`{}`{at}", c.file)
}

/// Puts the agent's copy back on its own branch, with its uncommitted edits. Refused, it has changed no file.
fn switch_copy(team: &str, role: &str, folder: &str, now: &str, own: &str) -> Result<(), BrainError> {
    let copy = format!("`{role}`'s copy");
    let failed = |detail: String| BrainError {
        message: format!("Assieme couldn't switch {copy} back to `{own}`."),
        detail: Some(detail),
    };
    let unread = || failed("git could not list the files.".into());
    if review::unfinished(folder) {
        let text = format!("{copy} is in the middle of a merge or rebase. Ask it to finish that first.");
        return Err(BrainError::new(text));
    }
    let edits = review::folder_edits(folder, &[]).ok_or_else(unread)?;
    let staged = review::two_versions(folder, &edits).map_err(failed)?;
    if !staged.is_empty() {
        return Err(BrainError::new(review::staged_refusal(&staged, "try")));
    }
    // files git doesn't track, also those it ignores and would write over without a word
    let branch = format!("refs/heads/{own}");
    let new = ["diff", "--name-only", "--no-renames", "--diff-filter=A", "-z", "HEAD", &branch];
    let new = worktree::git(folder, &new).ok().filter(|o| o.status.success()).ok_or_else(unread)?;
    let new = String::from_utf8_lossy(&new.stdout).into_owned();
    let new: Vec<String> = new.split('\0').filter(|f| !f.is_empty()).map(String::from).collect();
    let in_way = review::untracked(folder, &new).ok_or_else(unread)?;
    if !in_way.is_empty() {
        let (is, it) = if in_way.len() == 1 { ("is", "it") } else { ("are", "them") };
        let named: Vec<String> = in_way.iter().map(|f| format!("`{f}`")).collect();
        let named = util::and_list(&named, 3);
        return Err(BrainError::new(format!("{named} in {copy} {is} in the way. Move {it}, then try again.")));
    }
    let keep = || format!("refs/assieme/unsaved/{team}/{role}/{}", uuid::Uuid::new_v4().simple());
    let head = worktree::run(folder, &["rev-parse", "HEAD"]).out;
    if now.is_empty() {
        let r = worktree::run(folder, &["update-ref", &keep(), &head]); // no branch has its commits
        if !r.ok {
            return Err(failed(r.err));
        }
    }
    let args = ["switch", "--quiet", "--no-guess", own];
    let english = [("LC_ALL", std::ffi::OsStr::new("C"))];
    let said = match worktree::within(folder, &args, &english, std::time::Duration::from_secs(60)) {
        Ok(o) => String::from_utf8_lossy(&o.stderr).trim().to_string(),
        Err(e) => e.to_string(),
    };
    // asked, as a hook of the person's can fail after the switch was made
    let back = || worktree::run(folder, &["branch", "--show-current"]).out == own;
    if back() {
        return Ok(());
    }
    if !said.contains("Your local changes") {
        return Err(failed(said)); // its branch is checked out in another folder, say
    }
    let point = || {
        let r = worktree::run(folder, &["symbolic-ref", "-m", "switched back by Assieme", "HEAD", &branch]);
        if r.ok { Ok(()) } else { Err(r.err) }
    };
    let clashes = review::carry(folder, &head, &branch, &keep(), &point).map_err(failed)?;
    if !clashes.is_empty() {
        let places: Vec<String> = clashes.iter().take(3).map(place).collect();
        let on = if now.is_empty() { "on no branch".into() } else { format!("on `{now}`") };
        return Err(BrainError::new(format!(
            "`{role}`'s uncommitted edits change the same lines on both branches ({}), so its copy stays {on}.",
            places.join("; ")
        )));
    }
    if back() { Ok(()) } else { Err(failed(said)) }
}

/// The agent's copy, ready to start in with its changes. `again`: one that is gone is made again.
fn copy_of(tm: &Team, role: &Role, folder: &str, again: bool) -> Result<String, Problem> {
    let one = std::slice::from_ref(role);
    if !launch::missing_clis(one).is_empty() {
        return Err(kept(Why::Start, format!("{} isn't installed.", launch::name_of(&role.agent))));
    }
    container_ready(one).map_err(|e| kept(Why::Start, e.message))?;
    if !Path::new(folder).is_dir() {
        if !again {
            return Err(fresh(Why::Copy, format!("{}'s copy of the project is gone.", role.name)));
        }
        return worktree::check_out_again(tm, role).map_err(|e| fresh(Why::Copy, e.message));
    }
    if let Some((now, own)) = elsewhere(tm, role, folder) {
        let there = if now.is_empty() { "no branch".into() } else { format!("the branch {now}") };
        let text = format!("{}'s copy is on {there}. Switch it back to {own}, then try again.", role.name);
        return Err(Problem { switch: switch(tm, folder, now, own), ..kept(Why::Branch, text) });
    }
    worktree::ensure(tm, role).map_err(|e| kept(Why::Copy, e.message))
}

/// The agent in a new conversation, in its copy as it is.
fn anew(tm: &Team, role: &Role, folder: &str, again: bool, task: String) -> Result<Back, Problem> {
    let role = Role { keep_changes: true, resume: None, ..role.clone() };
    copy_of(tm, &role, folder, again).map(|cwd| Back { role, cwd, first: First::Brief(Some(task)) })
}

/// What an agent does that starts anew in the middle of its work.
fn finish_work(tm: &Team, role: &Role) -> String {
    [Some(FRESH.to_string()), goal(tm, role)].into_iter().flatten().collect::<Vec<_>>().join("\n\n")
}

/// The agent as it returns, or why it can't.
fn ready(tm: &Team, role: &Role, e: &Entry, cause: Option<Cause>, dirs: &Dirs) -> Result<Back, Problem> {
    let then = plan(&tm.name, &role.name, e).1;
    if e.briefed && !e.kind.is_empty() && e.kind != role.agent {
        // the person chose another coding agent since: it can't open this conversation
        let task = if then == "carry_on" { finish_work(tm, role) } else { TAKE_OVER.into() };
        return anew(tm, role, &e.folder, false, task);
    }
    let mut role = Role { keep_changes: true, ..role.clone() };
    let cwd = copy_of(tm, &role, &e.folder, false)?;
    let known = e.session.clone().filter(|id| comeback::has_log(dirs, &role.agent, &e.folder, id));
    if e.briefed {
        let why = if !launch::resumes(&role.agent, role.container) {
            Some(format!("{} doesn't support it.", launch::name_of(&role.agent)))
        } else if role.container || known.is_some() {
            None
        } else if e.session.is_none() {
            Some("Assieme doesn't know which one it was.".into())
        } else {
            Some("it was not found.".into())
        };
        if let Some(why) = why {
            let text = format!("{} can't go back to its conversation: {why}", role.name);
            return Err(fresh(Why::Conversation, text));
        }
    }
    // a container sends no signals, so its agent takes the latest conversation in its copy
    (role.cont, role.resume) = (role.container && e.briefed, known.filter(|_| !role.container));
    // brought over from a folder that is gone since: its conversation was found in the copy it ran in
    role.worktree = role.worktree.filter(|w| Path::new(w).is_dir());
    let first = match then {
        "brief" => First::Brief(goal(tm, &role)),
        "carry_on" => First::Say(carry_on(e.stopped(), cause)),
        _ => First::Quiet,
    };
    Ok(Back { role, cwd, first })
}

/// The team's task, for the agents a start gives it to.
pub(super) fn goal(tm: &Team, role: &Role) -> Option<String> {
    let goal = brief::load(&tm.name)["goal"].as_str().unwrap_or("").to_string();
    (team::takes_task(tm, role) && !goal.is_empty()).then_some(goal)
}

/// Parents first.
fn depth(tm: &Team, role: &str) -> usize {
    let parent = |r: &str| tm.roles.iter().find(|x| x.name == r).and_then(|x| x.parent.clone());
    std::iter::successors(parent(role), |p| parent(p)).take(tm.roles.len()).count()
}

/// The team with its practices, as it starts, and each agent's settings as they are saved.
fn as_saved(folder: &Path) -> Result<(Team, Settings), BrainError> {
    let plain = preset::load(folder, false)?;
    let settings = plain.roles.iter().map(|r| (r.name.clone(), agenttools::settings(r))).collect();
    Ok((preset::load(folder, true)?, settings))
}

type Settings = BTreeMap<String, Map<String, Value>>;

/// Where Claude Code and Codex keep their logs.
fn logs() -> (PathBuf, PathBuf) {
    let home = PathBuf::from(crate::rules::home());
    (home.join(".claude/projects"), home.join(".codex/sessions"))
}

/// The team's project, kept for one start; given up when dropped, unless its progress record took over.
struct Reserved<'a>(&'a Starter, String);

impl Drop for Reserved<'_> {
    fn drop(&mut self) {
        lock(&self.0.recs).1.remove(&self.1);
    }
}

impl Starter {
    /// The teams offered back, last active first: not one that is starting, nor one no longer saved. An agent the
    /// person stopped is listed only when it couldn't return.
    pub fn cut_off(&self) -> Vec<Value> {
        let listed = |r: &Run, e: &Entry| if e.stopped() { e.problem.is_some() } else { r.returns(e) };
        let mut runs = comeback::offers();
        runs.retain(|(_, r)| r.roles.values().any(|e| listed(r, e)));
        runs.retain(|(team, _)| !self.starting(team) && self.project_of(team).is_some());
        runs.sort_by_key(|(_, r)| std::cmp::Reverse(r.roles.values().map(|e| e.state_ms).max()));
        let row = |team: &str, role: &str, e: &Entry| {
            let (was, then) = plan(team, role, e);
            json!({"role": role, "was": was, "then": then, "unsaved": e.unsaved, "problem": e.problem})
        };
        runs.iter()
            .map(|(team, r)| {
                let live = r.roles.values().filter(|e| e.cut.is_none()).count();
                let cut: Vec<(&String, &Entry)> = r.roles.iter().filter(|(_, e)| listed(r, e)).collect();
                let lost = cut.iter().any(|(_, e)| e.cut_off());
                let agents: Vec<Value> = cut.into_iter().map(|(role, e)| row(team, role, e)).collect();
                let cause = if lost { json!(r.cause) } else { json!("stopped") };
                json!({"team": team, "cause": cause, "live": live, "agents": agents})
            })
            .collect()
    }

    pub(crate) fn starting(&self, team: &str) -> bool {
        let st = lock(&self.recs);
        st.1.values().any(|t| t == team)
            || st.0.iter().map(|r| lock(r)).any(|r| r["done"] == false && r["team"] == team)
    }

    /// Every agent of the team that was cut off returns to its own conversation; without one, every agent the person
    /// stopped. Also Try again.
    pub fn bring_back(&self, team: &str) -> Result<Value, BrainError> {
        self.return_to(team, None, false)
    }

    /// One agent that can't return starts in a new conversation, in its copy as it is.
    pub fn start_fresh(&self, team: &str, role: &str) -> Result<Value, BrainError> {
        self.return_to(team, Some(role), true)
    }

    /// Puts the copy of an agent that couldn't return back on the agent's own branch, then returns the agent.
    pub fn switch_back(&self, team: &str, role: &str) -> Result<Value, BrainError> {
        let _one = lock(&SWITCHING);
        let run = comeback::run_of(team).filter(|_| !self.starting(team)).unwrap_or_default();
        if let Some(e) = run.roles.get(role).filter(|e| run.returns(e) && Path::new(&e.folder).is_dir()) {
            let tm = preset::load(&team_folder(&self.teams, team)?, true)?;
            let own = tm.roles.iter().find(|r| r.name == role);
            if let Some((now, own)) = own.and_then(|r| elsewhere(&tm, r, &e.folder)) {
                // the folder's name has no team in it: another team's agent of this name may be at work there
                let here = worktree::real(&e.folder);
                let inside = |r: &Value| r["cwd"].as_str().is_some_and(|c| worktree::real(c).starts_with(&here));
                if self.rt.list(&BTreeMap::new(), false)?.iter().any(|r| r["state"] == "live" && inside(r)) {
                    let text = format!("An agent is running in `{role}`'s copy. Stop it first, then try again.");
                    return Err(BrainError::new(text));
                }
                switch_copy(team, role, &e.folder, &now, &own)?;
            }
        }
        self.return_to(team, Some(role), false)
    }

    /// `only`: this agent; `fresh`: in a new conversation.
    pub fn return_to(&self, team: &str, only: Option<&str>, fresh: bool) -> Result<Value, BrainError> {
        let (started, since) = (Ok(json!({"team": team})), Timestamp::now().as_millisecond());
        if self.starting(team) {
            return started; // the second click
        }
        let none = || BrainError::new(format!("{team} has no agents to bring back."));
        let cut = |r: &Run| -> Vec<String> {
            // one the person stopped earlier stays stopped when a restart cut off the others
            let lost = only.is_none() && r.roles.values().any(Entry::cut_off);
            let mine = |n: &str, e: &Entry| only.is_none_or(|o| o == n) && r.returns(e) && !(lost && e.stopped());
            r.roles.iter().filter(|(n, e)| mine(n, e)).map(|(n, _)| n.clone()).collect()
        };
        let roles = comeback::run_of(team).map(|r| cut(&r)).filter(|r| !r.is_empty()).ok_or_else(none)?;
        let folder = team_folder(&self.teams, team)?;
        let tm = preset::load(&folder, true)?;
        let reserved = match self.reserve(&tm.project, &roles.iter().map(String::as_str).collect(), Some(team), true) {
            Ok(_) => Reserved(self, tm.project.clone()),
            Err(_) if self.starting(team) => return started,
            Err(e) => return Err(e.into()),
        };
        let Some(guard) = comeback::bringing(team, &roles) else {
            return Err(BrainError::new(format!("{} is starting. Try again once it runs.", only.unwrap_or(team))));
        };
        // read again now that no other start of it can run: a click that came first may have brought them back
        let Some(run) = comeback::run_of(team) else { return started };
        let (tm, with) = as_saved(&folder)?; // no change of an agent that doesn't run is saved from here on
        let (claude, codex) = logs();
        let dirs = Dirs { claude: &claude, codex: &codex };
        let (mut backs, mut absent) = (vec![], vec![]);
        for name in cut(&run) {
            let Some(role) = tm.roles.iter().find(|r| r.name == name) else {
                comeback::withdraw(team, Some(&name));
                continue;
            };
            let e = &run.roles[&name];
            let got = if fresh {
                anew(&tm, role, &e.folder, true, finish_work(&tm, role))
            } else {
                ready(&tm, role, e, run.cause, &dirs)
            };
            match got {
                Ok(b) => backs.push(b),
                Err(p) => {
                    comeback::set_problem(team, &name, Some(p));
                    absent.push(name);
                }
            }
        }
        if backs.is_empty() {
            // no one returns, so no start will say it: the press gets the reason
            let why = comeback::run_of(team).map(|r| r.roles).unwrap_or_default();
            let why = absent.iter().find_map(|n| Some(json!({"role": n, "problem": why.get(n)?.problem.clone()?})));
            return Ok(json!({"team": team, "stays": why}));
        }
        backs.sort_by_key(|b| depth(&tm, &b.role.name));
        let names: Vec<&str> = backs.iter().map(|b| b.role.name.as_str()).collect();
        let rec = record(team, &tm.project, &names);
        lock(&self.recs).0.push(rec.clone()); // before the reservation goes: a click in between would start them twice
        drop(reserved);
        let who = only.unwrap_or(team);
        let title = match run.cause {
            _ if fresh => format!("Started {who} fresh"),
            _ if names.iter().all(|n| run.roles[*n].stopped()) => format!("Brought {who} back"),
            Some(Cause::MacRestart) => format!("Brought {who} back after your Mac restarted"),
            Some(Cause::Quit) => format!("Brought {who} back after you quit Assieme"),
            _ => format!("Brought {who} back after it stopped unexpectedly"),
        };
        let rt = self.rt.clone();
        std::thread::spawn(move || {
            let work = || {
                return_all(&rt, &tm, (&run.run, since), &backs, &with, &rec, absent, title);
                Ok(())
            };
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work));
            drop(guard); // moved here, so no look changes these agents until now
            finish(&rec, outcome);
        });
        started
    }

    /// The teams with an agent that does not have its changed settings yet.
    pub(crate) fn with_changes(&self) -> Vec<String> {
        with_changes(&self.teams).into_iter().filter(|t| !self.starting(t)).collect()
    }

    pub(crate) fn folder(&self, team: &str) -> Result<PathBuf, BrainError> {
        team_folder(&self.teams, team)
    }

    /// Starts one agent again with its changed settings: in its own conversation, or in a new one when these settings
    /// need that. What can keep it from starting is found before its terminal ends, and `free` says right before that
    /// whether it is still between two tasks. With `x.ending`, the brain before this one ended it already.
    pub(crate) fn restart_changed(&self, team: &str, x: &Changed, free: &dyn Fn() -> bool) {
        let role = x.role.as_str();
        let known =
            || comeback::known(team, role).filter(|(_, e)| e.address == x.address && e.created_ms == x.created_ms);
        let Ok(folder) = self.folder(team) else { return };
        let Ok(tm) = preset::load(&folder, true) else { return };
        if self.reserve(&tm.project, &BTreeSet::from([role]), Some(team), true).is_err() {
            return;
        }
        let _reserved = Reserved(self, tm.project);
        let Some(_guard) = comeback::bringing(team, &[role.to_string()]) else { return };
        let since = Timestamp::now().as_millisecond();
        let Some((run, e)) = known().filter(|(_, e)| e.briefed) else { return }; // not looked at yet
        let Ok((tm, with)) = as_saved(&folder) else { return };
        let (Some(r), Some(now)) = (tm.roles.iter().find(|r| r.name == role), with.get(role)) else { return };

        let ended = x.ending > 0;
        let row = |failed: bool, reason: &str| {
            crate::live::record(crate::live::Record {
                action: "restart",
                agent: role,
                reason,
                failed,
                team: Some(team),
                by: "assieme",
                extra: Map::from_iter([("title".into(), json!(format!("Restarted {role}")))]),
                ..Default::default()
            });
        };
        let stays_stopped = |p: Problem| {
            row(true, &format!("It didn't start with its changed settings: {}", p.text));
            comeback::set_problem(team, role, Some(p));
            let _ = set_changed(&folder, role, Some(Changed { ending: 0, ..x.clone() }));
        };
        let (_, new) = agenttools::restarts(&x.was, now);
        let (claude, codex) = logs();
        let back = if new {
            anew(&tm, r, &e.folder, false, TAKE_OVER.into())
        } else {
            let dirs = Dirs { claude: &claude, codex: &codex };
            ready(&tm, r, &e, None, &dirs).map(|b| Back { first: First::Quiet, ..b })
        };
        let back = match back {
            Ok(b) => b,
            Err(p) if ended => return stays_stopped(p),
            Err(p) => {
                // it runs on with its old settings; said once
                if x.said != p.text {
                    row(true, &format!("It keeps its old settings: {}", p.text));
                    let _ = set_changed(&folder, role, Some(Changed { said: p.text, ..x.clone() }));
                }
                return;
            }
        };
        if !ended {
            let _one = lock(&agenttools::CHANGING);
            let same = preset::load(&folder, false)
                .is_ok_and(|t| t.roles.iter().any(|r| r.name == role && agenttools::settings(r) == *now));
            let ending = Changed { ending: Timestamp::now().as_millisecond(), ..x.clone() };
            if !same || !free() || set_changed(&folder, role, Some(ending)).is_err() {
                return; // the next step looks again
            }
        }
        if !ended && self.rt.stop(&x.address).is_err() {
            return drop(set_changed(&folder, role, Some(x.clone())));
        }
        team::start_back(&tm, &self.rt, &run, since, std::slice::from_ref(&back), &|s| match came_back(
            &self.rt, &tm, &back, &with, s,
        ) {
            Err(p) => stays_stopped(p),
            // the person stopped the team: it has these settings once it is brought back
            Ok(false) => drop(set_changed(&folder, role, Some(Changed { ending: 0, ..x.clone() }))),
            Ok(true) if new => {
                row(false, "It has its changed settings, in a new conversation. Its copy and changes stay.")
            }
            Ok(true) => row(false, "It has its changed settings, in the same conversation."),
        });
    }
}

/// Records that the agent runs again, or says why it doesn't. Ok(false): the person stopped the team meanwhile.
fn came_back(rt: &Runtime, tm: &Team, b: &Back, with: &Settings, s: &team::Started) -> Result<bool, Problem> {
    match s.state.as_str() {
        "stopped" => return Ok(false),
        "failed" => return Err(kept(Why::Start, s.note.clone())),
        "exited" => {
            let last = s.note.lines().rev().map(str::trim).find(|l| !l.is_empty());
            let said = last.map_or(".".into(), |l| format!(": {l}"));
            return Err(fresh(Why::Start, format!("{} ended right after it returned{said}", s.role)));
        }
        _ => {} // its terminal is there, also when it asks the person first
    }
    let address = s.address.as_deref().unwrap_or("");
    let created = rt.get(address).unwrap_or_default()["created_ms"].as_u64().unwrap_or(0);
    // what it had in the conversation that goes on: read before the record names its new terminal
    let old = comeback::known(&tm.name, &s.role).map(|(_, e)| e);
    let goes_on = !matches!(b.first, First::Brief(_));
    let before = changed(&tm.folder).into_iter().find(|x| {
        goes_on
            && x.role == s.role
            && old.as_ref().is_some_and(|e| x.address == e.address && x.created_ms == e.created_ms)
    });
    let had = goes_on.then(|| old.as_ref().map_or(*preset::PRACTICES_VERSION, |e| e.practices));
    comeback::returned(&tm.name, &s.role, address, created, launch::resume(&b.role));
    if let Some(with) = with.get(&s.role) {
        agenttools::started(&tm.folder, rt, &s.role, (address, created, &b.cwd), with, had, before.as_ref());
    }
    Ok(true)
}

/// Starts them, keeps the record and the offer's rows up to date, and writes the Activity row.
#[allow(clippy::too_many_arguments)]
fn return_all(
    rt: &Runtime,
    tm: &Team,
    (run, since): (&str, i64),
    backs: &[Back],
    with: &Settings,
    rec: &Shared,
    absent: Vec<String>,
    title: String,
) {
    let lists = std::cell::RefCell::new((vec![], absent));
    team::start_back(tm, rt, run, since, backs, &|s| {
        let Some(b) = backs.iter().find(|b| b.role.name == s.role) else { return };
        let back = came_back(rt, tm, b, with, s);
        if back != Ok(true) {
            let mut r = lock(rec);
            r["roles"].as_array_mut().into_iter().for_each(|all| all.retain(|x| x["role"] != s.role.as_str()));
            drop(r);
            if let Err(problem) = back {
                // the offer shows it
                comeback::set_problem(&tm.name, &s.role, Some(problem));
                lists.borrow_mut().1.push(s.role.clone());
            }
            return;
        }
        fill(rec, std::slice::from_ref(s));
        lists.borrow_mut().0.push(s.role.clone());
    });
    let (back, absent) = lists.into_inner();
    if back.is_empty() {
        return;
    }
    let mut reason = format!("Back: {}.", back.join(", "));
    if !absent.is_empty() {
        reason += &format!(" Not back: {}.", absent.join(", "));
    }
    crate::live::record(crate::live::Record {
        action: "bring_back",
        agent: &tm.name,
        reason: &reason,
        team: Some(&tm.name),
        extra: Map::from_iter([("title".into(), json!(title))]),
        ..Default::default()
    });
}
