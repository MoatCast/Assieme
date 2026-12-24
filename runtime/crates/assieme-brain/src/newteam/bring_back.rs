//! Bringing back a team that was cut off or stopped: each agent in its own conversation, or fresh in its own copy.
use super::start::{Shared, container_ready, fill, finish, record};
use super::*;
use crate::comeback::{self, Cause, Dirs, Entry, Problem, Run};
use crate::team::{Back, First};
use crate::{brief, budget, fixes, panes};

const FRESH: &str = "This copy may hold work from an earlier conversation that can't be opened any more. Read `git status` \
                     and `git log` to see where it got to, then finish the task in your brief.";

/// What an agent that was working is told once it is back. `stopped`: by the person.
fn carry_on(stopped: bool, cause: Option<Cause>) -> String {
    let first = match cause {
        _ if stopped => "You were stopped by the person while you were working.",
        Some(Cause::MacRestart) => "Your Mac restarted while you were working.",
        Some(Cause::Quit) => "Assieme was closed while you were working.",
        _ => "Your terminal stopped unexpectedly while you were working.",
    };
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

fn kept(text: String) -> Problem {
    Problem { text, fresh: false }
}

/// The agent's copy, ready to start in with its changes. `again`: one that is gone is made again.
fn copy_of(tm: &Team, role: &Role, folder: &str, again: bool) -> Result<String, Problem> {
    let one = std::slice::from_ref(role);
    if !launch::missing_clis(one).is_empty() {
        return Err(kept(format!("{} isn't installed.", launch::name_of(&role.agent))));
    }
    container_ready(one).map_err(|e| kept(e.message))?;
    let fresh = |text| Problem { text, fresh: true };
    if !Path::new(folder).is_dir() {
        if !again {
            return Err(fresh(format!("{}'s copy of the project is gone.", role.name)));
        }
        return worktree::check_out_again(tm, role).map_err(|e| fresh(e.message));
    }
    // a folder brought over without a branch may be on any
    let any =
        role.worktree.as_deref().is_some_and(|w| !w.is_empty()) && role.branch.as_deref().unwrap_or("").is_empty();
    if role.checkout != "read-only" && !role.container && !any {
        let (now, own) = (worktree::run(folder, &["branch", "--show-current"]).out, worktree::branch_of(tm, role));
        if now != own {
            let there = if now.is_empty() { "no branch".into() } else { format!("the branch {now}") };
            let name = &role.name;
            return Err(kept(format!("{name}'s copy is on {there}. Switch it back to {own}, then try again.")));
        }
    }
    worktree::ensure(tm, role).map_err(|e| kept(e.message))
}

/// The agent as it returns, or why it can't.
fn ready(tm: &Team, role: &Role, e: &Entry, cause: Option<Cause>, dirs: &Dirs) -> Result<Back, Problem> {
    let mut role = Role { keep_changes: true, ..role.clone() };
    let cwd = copy_of(tm, &role, &e.folder, false)?;
    let known = e.session.clone().filter(|id| comeback::has_log(dirs, &role.agent, &e.folder, id));
    if e.briefed {
        let why = if !launch::resumes(&role.agent) {
            Some(format!("{} doesn't support it.", launch::name_of(&role.agent)))
        } else if role.container || known.is_some() {
            None
        } else if e.session.is_none() {
            Some("Assieme doesn't know which one it was.".into())
        } else {
            Some("it was not found.".into())
        };
        if let Some(why) = why {
            return Err(Problem {
                text: format!("{} can't go back to its conversation: {why}", role.name),
                fresh: true,
            });
        }
    }
    // a container sends no signals, so its agent takes the latest conversation in its copy
    (role.cont, role.resume) = (role.container && e.briefed, known.filter(|_| !role.container));
    // brought over from a folder that is gone since: its conversation was found in the copy it ran in
    role.worktree = role.worktree.filter(|w| Path::new(w).is_dir());
    let first = match plan(&tm.name, &role.name, e).1 {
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

    /// `only`: this agent; `fresh`: in a new conversation.
    pub fn return_to(&self, team: &str, only: Option<&str>, fresh: bool) -> Result<Value, BrainError> {
        let started = Ok(json!({"team": team}));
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
        let tm = preset::load(&team_folder(&self.teams, team)?, true)?;
        let reserved = match self.reserve(&tm.project, &roles.iter().map(String::as_str).collect(), Some(team), true) {
            Ok(_) => Reserved(self, tm.project.clone()),
            Err(_) if self.starting(team) => return started,
            Err(e) => return Err(e.into()),
        };
        let guard = comeback::bringing(team, &roles);
        // read again now that no other start of it can run: a click that came first may have brought them back
        let Some(run) = comeback::run_of(team) else { return started };
        let home = PathBuf::from(crate::rules::home());
        let (claude, codex) = (home.join(".claude/projects"), home.join(".codex/sessions"));
        let dirs = Dirs { claude: &claude, codex: &codex };
        let (mut backs, mut absent) = (vec![], vec![]);
        for name in cut(&run) {
            let Some(role) = tm.roles.iter().find(|r| r.name == name) else {
                comeback::withdraw(team, Some(&name));
                continue;
            };
            let e = &run.roles[&name];
            let got = if fresh {
                let role = Role { keep_changes: true, resume: None, ..role.clone() };
                let task =
                    [Some(FRESH.to_string()), goal(&tm, &role)].into_iter().flatten().collect::<Vec<_>>().join("\n\n");
                copy_of(&tm, &role, &e.folder, true).map(|cwd| Back { role, cwd, first: First::Brief(Some(task)) })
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
            return started;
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
                return_all(&rt, &tm, &run.run, &backs, &rec, absent, title);
                Ok(())
            };
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work));
            drop(guard); // moved here, so no look changes these agents until now
            finish(&rec, outcome);
        });
        started
    }
}

/// Starts them, keeps the record and the offer's rows up to date, and writes the Activity row.
fn return_all(rt: &Runtime, tm: &Team, run: &str, backs: &[Back], rec: &Shared, absent: Vec<String>, title: String) {
    let lists = std::cell::RefCell::new((vec![], absent));
    team::start_back(tm, rt, run, backs, &|s| {
        let problem = match s.state.as_str() {
            "failed" => Some(kept(s.note.clone())),
            "exited" => {
                let last = s.note.lines().rev().map(str::trim).find(|l| !l.is_empty());
                let said = last.map_or(".".into(), |l| format!(": {l}"));
                Some(Problem { text: format!("{} ended right after it returned{said}", s.role), fresh: true })
            }
            _ => None, // its terminal is there, also when it asks the person first
        };
        if problem.is_some() {
            // the offer shows it
            let mut r = lock(rec);
            r["roles"].as_array_mut().into_iter().for_each(|all| all.retain(|x| x["role"] != s.role.as_str()));
            drop(r);
            comeback::set_problem(&tm.name, &s.role, problem);
            lists.borrow_mut().1.push(s.role.clone());
            return;
        }
        let address = s.address.as_deref().unwrap_or("");
        let created = rt.get(address).unwrap_or_default()["created_ms"].as_u64().unwrap_or(0);
        let id = backs.iter().find(|b| b.role.name == s.role).and_then(|b| launch::resume(&b.role));
        comeback::returned(&tm.name, &s.role, address, created, id);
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
