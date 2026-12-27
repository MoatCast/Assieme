//! Starting a saved team: the Starter, its progress record, and the setup scripts and fresh copies it runs first.
use super::*;

pub(super) type Shared = Arc<Mutex<Value>>;

/// Workers report to one agent: a second top agent got the whole task or none, and nobody sent it work. Every top
/// agent after the first reports to the first; the steward waits for stops, not work, and stays on its own. New team
/// only: an agent added later with Reports to "Nobody" has no parent, and Start again keeps it that way.
pub fn one_lead(roles: &[Value]) -> Vec<Value> {
    let top = |r: &Value| str_of(r, "parent").is_none_or(str::is_empty) && str_of(r, "name") != Some(preset::STEWARD);
    let lead = roles.iter().find(|r| top(r)).and_then(|r| str_of(r, "name")).map(String::from);
    roles
        .iter()
        .map(|r| match (&lead, top(r)) {
            (Some(l), true) if str_of(r, "name") != Some(l) => {
                let mut r = r.clone();
                r["parent"] = json!(l);
                r
            }
            _ => r.clone(),
        })
        .collect()
}

/// A finished start stays on First run for 10 minutes; one that failed until the person retries or removes it.
pub(super) const KEEP_DONE_S: f64 = 600.0;

/// A start's progress record, as the snapshot shows it.
pub(super) fn record(team: &str, project: &str, roles: &[&str]) -> Shared {
    let roles: Vec<Value> = roles.iter().map(|r| json!({"role": r, "state": "starting", "detail": ""})).collect();
    Arc::new(Mutex::new(
        json!({"team": team, "project": project, "done": false, "error": null, "done_at": null, "roles": roles}),
    ))
}

/// The end states of a start that didn't run: "failed" is a start error, the rest an agent that never got going.
pub(super) const FAILED: [&str; 3] = ["failed", "not-reporting", "exited"];

pub fn failed(r: &Value) -> bool {
    r["done"] == true
        && (!r["error"].is_null()
            || r["roles"].as_array().into_iter().flatten().any(|x| FAILED.iter().any(|s| x["state"] == *s)))
}

/// A message for an agent that is starting and has no terminal yet.
struct Early {
    team: String,
    to: String,
    from: String,
    caller: String,
    text: String,
}

/// Starts teams in the background and remembers the ones starting. Checks and saves at once, then runs
/// `team::start` in a thread. Records live in memory; the teams themselves outlive the brain.
pub struct Starter {
    pub(super) rt: Runtime,
    pub(super) teams: PathBuf,
    /// The teams of scheduled runs, which may share a project with another team.
    scheduled: Box<dyn Fn() -> BTreeSet<String> + Send + Sync>,
    /// The records, and project -> name while checks run.
    pub(super) recs: Mutex<(Vec<Shared>, BTreeMap<String, String>)>,
    /// Oldest first. shortcut: in memory, as is the start they wait for; keep them in a file once a start outlives the
    /// brain.
    early: Mutex<Vec<Early>>,
}

impl Starter {
    pub fn new(rt: Runtime, teams: PathBuf, scheduled: Box<dyn Fn() -> BTreeSet<String> + Send + Sync>) -> Starter {
        Starter { rt, teams, scheduled, recs: Mutex::default(), early: Mutex::default() }
    }

    /// Whether a start of this agent is under way and has not got it up yet.
    fn coming(&self, team: &str, role: &str) -> bool {
        let starts = |r: &Value| {
            r["roles"].as_array().is_some_and(|a| a.iter().any(|x| x["role"] == role && x["state"] == "starting"))
        };
        lock(&self.recs).0.iter().map(|r| lock(r)).any(|r| r["done"] == false && r["team"] == team && starts(&r))
    }

    /// Keeps a teammate's message for an agent that is starting and has no terminal yet. False when none is starting.
    pub(crate) fn hold_early(&self, team: &str, to: &str, from: &str, caller: &str, text: &str) -> bool {
        let mut early = lock(&self.early);
        let coming = self.coming(team, to);
        if coming {
            let [team, to, from, caller, text] = [team, to, from, caller, text].map(String::from);
            early.push(Early { team, to, from, caller, text });
        }
        coming
    }

    /// The brain's tick: a kept message waits at its agent's terminal, for the brief to go in first, once that is there.
    /// The sender is told when the agent did not come up.
    pub fn hand_over(&self) {
        // held to the end, so that two calls can't change the order
        let mut early = lock(&self.early);
        early.retain(|e| {
            // asked before the terminals: one that came up meanwhile is among them
            let coming = self.coming(&e.team, &e.to);
            let Ok(rows) = self.rt.list(&BTreeMap::from([(team::TEAM.to_string(), e.team.clone())]), true) else {
                return true; // its core did not answer: look again
            };
            let there = rows.iter().find(|r| {
                r["state"] == "live"
                    && r["labels"][team::TEAM] == e.team.as_str()
                    && r["labels"][team::ROLE] == e.to.as_str()
            });
            let from = crate::quiet::Sender { name: &e.from, caller: Some(&e.caller) };
            match there {
                Some(r) if team::brief_to_come(&self.rt, r).is_some() => {
                    let address = r["address"].as_str().unwrap_or("");
                    crate::quiet::hold_for_brief(&self.rt, address, &e.text, &from, &[]).is_err()
                }
                None if coming => true,
                _ => {
                    let note = format!("assieme: {} didn't start, so it didn't get your message: {}", e.to, e.text);
                    let us = crate::quiet::Sender { name: "Assieme", caller: None };
                    let _ = crate::quiet::send_or_hold(&self.rt, &e.caller, &note, &us); // the sender may be gone too
                    false
                }
            }
        });
    }

    /// A start of `role` that a test ends in a state.
    #[cfg(test)]
    pub(crate) fn begin(&self, team: &str, role: &str) -> impl Fn(&str) + use<> {
        let (rec, role) = (record(team, "/p", &[role]), role.to_string());
        lock(&self.recs).0.push(rec.clone());
        move |state| {
            fill(&rec, &[team::Started { role: role.clone(), address: None, state: state.into(), note: String::new() }])
        }
    }

    /// The teams of scheduled runs.
    pub(crate) fn scheduled(&self) -> BTreeSet<String> {
        (self.scheduled)()
    }

    pub fn project_of(&self, name: &str) -> Option<String> {
        // None: started from the command line, or the folder is gone
        read_toml(&team_folder(&self.teams, name).ok()?.join("team.toml"))?.get("project")?.as_str().map(String::from)
    }

    /// The running team in `project` that New team would refuse to start beside (a scheduled run's team aside), so the
    /// first screen can say so before the form is filled in. Start itself still checks, with the roles' names too.
    pub fn running_in(&self, project: &str) -> Option<String> {
        let project = preset::absolute(Path::new(&expanduser(project))).to_string_lossy().into_owned();
        // one still starting counts: Start refuses another beside it
        let starting = {
            let st = lock(&self.recs);
            let open =
                st.0.iter().map(|r| lock(r).clone()).find(|r| r["done"] == false && r["project"] == project.as_str());
            st.1.get(&project).cloned().or_else(|| open?["team"].as_str().map(String::from))
        };
        if starting.is_some() {
            return starting;
        }
        let sched = self.scheduled();
        let rows = team::status(&self.rt, None).unwrap_or_default();
        rows.iter()
            .filter(|r| r["state"] == "live")
            .filter_map(|r| r["team"].as_str())
            .find(|n| !sched.contains(*n) && self.project_of(n).as_deref() == Some(project.as_str()))
            .map(String::from)
    }

    /// Keeps `project` for one start, of agents named `mine`, and returns the team's name: the caller takes it out of
    /// `recs` again. `joining`: the team's own agents may be running, as more of them start beside those.
    pub(super) fn reserve(
        &self,
        project: &str,
        mine: &BTreeSet<&str>,
        name: Option<&str>,
        joining: bool,
    ) -> Result<String, NewTeamError> {
        // no live teams while the assieme core isn't running yet
        let live: BTreeSet<String> = team::status(&self.rt, None)
            .unwrap_or_default()
            .iter()
            .filter(|r| r["state"] == "live")
            .filter_map(|r| r["team"].as_str())
            .filter(|n| !joining || name != Some(*n))
            .map(String::from)
            .collect();
        let elsewhere = saved_elsewhere(&self.teams, project);
        // held only for bookkeeping: the caller's git work must not block records()
        let mut st = lock(&self.recs);
        let open: Vec<Value> = st.0.iter().map(|r| lock(r).clone()).filter(|r| r["done"] == false).collect();
        if st.1.contains_key(project) || open.iter().any(|r| r["project"] == project) {
            return Err(NewTeamError::new("start", "This team is still starting."));
        }
        let sched = self.scheduled();
        let blocks = |other: &str| {
            // worktrees are per role name: these would share one; else New team beside New team: one per project
            roster(other, Some(&self.teams)).keys().any(|k| mine.contains(k.as_str()))
                || (!sched.contains(other) && !name.is_some_and(|n| sched.contains(n)))
        };
        if let Some(first) = live.iter().find(|n| self.project_of(n).as_deref() == Some(project) && blocks(n)) {
            return Err(NewTeamError::new(
                "project",
                format!("This project already has a running team: {first}. Stop it first."),
            ));
        }
        let taken: BTreeSet<String> = live
            .iter()
            .cloned()
            .chain(st.1.values().cloned())
            .chain(open.iter().filter_map(|r| r["team"].as_str().map(String::from)))
            .collect();
        if let Some(n) = name.filter(|n| taken.contains(*n)) {
            return Err(NewTeamError::new("start", format!("{n} is still running.")));
        }
        // a schedule keeps its team when it moves to another project
        if let Some(n) = name.filter(|n| elsewhere.contains(*n) && !sched.contains(*n)) {
            let of = self.project_of(n).unwrap_or_default();
            return Err(NewTeamError::new("name", format!("{n} is the saved team of {of}. Choose another name.")));
        }
        let chosen = name.map_or_else(|| team_name(project, &(&taken | &elsewhere)), String::from);
        st.1.insert(project.into(), chosen.clone());
        Ok(chosen)
    }

    /// `allow_scripts`: the brought-over scripts the person said yes to in New team, for this team's name.
    /// `name` is a scheduled run's own team name; New team leaves it to the project's folder name.
    #[allow(clippy::too_many_arguments)]
    pub fn start(
        &self,
        project: &str,
        task: &str,
        roles: &[Value],
        practices: &Value,
        name: Option<&str>,
        scripts_: Option<&BTreeMap<String, String>>,
        allow_scripts: &[String],
    ) -> Result<Value, BrainError> {
        self.start_with_private(project, task, roles, practices, name, scripts_, allow_scripts, &[])
    }

    /// [`start`](Self::start) with the private files the person ticked. What a role itself says about them never
    /// counts: a draft, a schedule or a team from elsewhere can't take a private file along.
    #[allow(clippy::too_many_arguments)]
    pub fn start_with_private(
        &self,
        project: &str,
        task: &str,
        roles: &[Value],
        practices: &Value,
        name: Option<&str>,
        scripts_: Option<&BTreeMap<String, String>>,
        allow_scripts: &[String],
        private_files: &[String],
    ) -> Result<Value, BrainError> {
        validate(roles)?;
        let mut roles = roles.to_vec();
        roles.iter_mut().for_each(|r| r["private_files"] = json!(private_files));
        let roles = &roles[..];
        let project = expanduser(project);
        let check = project_check(&project);
        if check["ok"] != true {
            return Err(NewTeamError::new("project", check["reason"].as_str().unwrap_or("")).into());
        }
        let project = preset::absolute(Path::new(&project)).to_string_lossy().into_owned();
        let name = self.reserve(&project, &roles.iter().filter_map(|r| str_of(r, "name")).collect(), name, false)?;
        // agents waiting for a sign-in or Docker are saved with the team and started by the tick (waiting.rs)
        let waits: Vec<Value> = roles
            .iter()
            .filter(|r| r["wait_for"].is_object())
            .map(|r| json!({"role": r["name"], "for": r["wait_for"]}))
            .collect();
        let keeps: BTreeSet<String> = roles
            .iter()
            .filter(|r| r["keep_changes"] == true)
            .filter_map(|r| str_of(r, "name"))
            .map(String::from)
            .collect();
        let built = (|| -> Result<(Team, BTreeMap<String, String>, usize), NewTeamError> {
            let folder =
                save(&project, roles, practices.as_object().unwrap_or(&Map::new()), &name, &self.teams, scripts_)?;
            waiting::save_waiting(&folder, &waits)?;
            let mut tm = preset::load(&folder, true)?;
            tm.roles.retain(|r| !waits.iter().any(|w| w["role"] == r.name.as_str()));
            for r in &mut tm.roles {
                r.keep_changes = keeps.contains(&r.name);
            }
            for which in allow_scripts {
                if let Some(line) = tm.scripts.get(which) {
                    scripts::allow(&name, which, line)?;
                }
            }
            let missing = launch::missing_clis(&tm.roles);
            if !missing.is_empty() {
                return Err(NewTeamError::new(
                    "start",
                    format!("not installed: {}. Install it, then start again.", missing.join(", ")),
                ));
            }
            container_ready(&tm.roles)?;
            // Copies made by this start get the team's setup script; brought-over folders are already set up.
            let fresh = fresh_copies(&tm);
            let made = tm.roles.iter().filter(|r| no_copy_yet(&tm, r)).count();
            for r in &tm.roles {
                worktree::ensure(&tm, r)?; // every worktree now, so a dirty one is reported to the form, not the log
            }
            Ok((tm, fresh, made))
        })();
        lock(&self.recs).1.remove(&project);
        let (mut tm, fresh, made) = built?;
        crate::comeback::withdraw(&name, None); // it starts fresh: an earlier team of this name no longer returns
        if task.trim().is_empty() {
            // a new team without a task waits for one: an earlier team of this name must not hand it its old goal
            crate::brief::save(&name, Some(""), None)?;
        } else {
            // the lead moves its task's card on the Board; without one it had no card to move (L8). One that waits for
            // a sign-in is not in `tm`.
            let lead = roles.iter().find(|r| str_of(r, "parent").is_none_or(str::is_empty));
            let starts = lead.is_some_and(|r| !r["wait_for"].is_object());
            let _ = crate::tasks::add_once(&name, task.trim(), lead.and_then(|r| str_of(r, "name")), starts);
        }
        let rec = record(&name, &project, &tm.roles.iter().map(|r| r.name.as_str()).collect::<Vec<_>>());
        for w in &waits {
            let row = json!({"role": w["role"], "state": "waiting", "detail": waiting::waits_for(&w["for"]).0});
            if let Some(a) = lock(&rec)["roles"].as_array_mut() {
                a.push(row);
            }
        }
        let notes = gone_notes(&tm.roles);
        if !notes.is_empty() {
            lock(&rec)["notes"] = json!(notes);
        }
        crate::mcptools::forget_kept(&project); // an assistant's draft for this folder has started, or is replaced
        let mut st = lock(&self.recs);
        st.0.retain(|r| {
            let r = lock(r);
            !(r["team"] == name.as_str() && r["done"] == true) // an earlier failed start goes
        });
        st.0.push(rec.clone());
        drop(st);
        let (rt, teams, task) = (self.rt.clone(), self.teams.clone(), task.to_string());
        std::thread::spawn(move || {
            // anything here would otherwise vanish with the thread
            let run = || -> Result<(), BrainError> {
                if made > 0 {
                    started(&tm.name, "start_copies", copies_title(&tm.project, made), made); // Start again uses the old ones
                }
                setup_scripts(&rec, &tm, &fresh);
                // this start made these copies: a change in one is the setup script's, not work to save first
                tm.roles.iter_mut().for_each(|r| r.keep_changes |= fresh.contains_key(&r.name));
                // Clicking Start in the app is the person's agreement to trust the folder.
                let up = |s: &team::Started| fill(&rec, std::slice::from_ref(s));
                let results = team::start_telling(&tm, Some(&task), &rt, &|_| true, None, &up)?;
                if let Some(why) = none_came_up(&lock(&rec)) {
                    return Err(BrainError::new(why));
                }
                for r in tm.roles.iter().filter(|r| r.resume.is_some()) {
                    // a conversation brought over is picked up once; later starts begin fresh
                    if results.iter().any(|s| s.role == r.name && s.address.is_some()) {
                        clear_resume(&team_folder(&teams, &tm.name)?, &r.name)?;
                    }
                }
                if results.iter().any(|s| s.address.is_some()) {
                    let title = "Gave each agent the instructions for its role".into();
                    started(&tm.name, "start_rules", title, tm.roles.len());
                }
                Ok(())
            };
            finish(&rec, std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)));
        });
        Ok(json!({"team": name}))
    }

    /// Start a stopped team again, with its saved agents, scripts and label; an empty `task` keeps the one it had.
    pub fn start_again(&self, team_name: &str, task: &str) -> Result<Value, BrainError> {
        let Ok(tm) = team_folder(&self.teams, team_name)
            .map_err(|e| preset::PresetError(e.message))
            .and_then(|f| preset::load(&f, false))
        else {
            return Err(BrainError::new(format!("No saved team named {team_name}.")));
        };
        if !Path::new(&tm.project).is_dir() {
            // "Didn't start at 14:30": a record says why, and "Choose the folder…" (team.set_project) starts it
            return Ok(self.project_missing(&tm));
        }
        let mut roles: Vec<Value> = tm.roles.iter().map(role_dict).collect();
        if crate::comeback::offers().iter().any(|(t, _)| t == team_name) {
            // "Start fresh" after a cut-off: what the agents had not committed stays
            roles.iter_mut().for_each(|r| r["keep_changes"] = json!(true));
        }
        let goal = crate::brief::load(team_name)["goal"].as_str().unwrap_or("").to_string();
        let task = if task.trim().is_empty() { goal.as_str() } else { task };
        let practices = Value::Object(tm.practices.clone());
        self.start_with_private(
            &tm.project,
            task,
            &roles,
            &practices,
            Some(team_name),
            Some(&tm.scripts),
            &[],
            &tm.private_files(),
        )
    }

    /// A failed start of `tm` whose project folder isn't there, with the steps Assieme took.
    fn project_missing(&self, tm: &Team) -> Value {
        let home = std::env::var("HOME").unwrap_or_default();
        let shown = match tm.project.strip_prefix(&home).filter(|r| r.starts_with('/') && !home.is_empty()) {
            Some(rest) => format!("~{rest}"),
            None => tm.project.clone(),
        };
        let kinds: BTreeSet<String> = tm.roles.iter().map(|r| launch::name_of(&r.agent)).collect();
        let kinds: Vec<String> = kinds.into_iter().collect();
        let names = match kinds.split_last() {
            Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
            _ => kinds.join(""),
        };
        let mut steps = vec![];
        if launch::missing_clis(&tm.roles).is_empty() {
            steps.push(json!({"state": "done", "text": format!("Checked that {names} {} installed",
                if kinds.len() == 1 { "is" } else { "are" })}));
        }
        steps.push(json!({"state": "failed", "text": format!("Looked for {shown}: not found")}));
        steps.push(json!({"state": "pending",
            "text": "Did not make the agents' copies; the team starts when the folder is found"}));
        let rec = record(&tm.name, &tm.project, &tm.roles.iter().map(|r| r.name.as_str()).collect::<Vec<_>>());
        {
            let mut r = lock(&rec);
            for row in r["roles"].as_array_mut().into_iter().flatten() {
                (row["state"], row["detail"]) = (json!("failed"), json!("Waiting for the project folder"));
            }
            r["cause"] = json!({"kind": "project_missing", "at": crate::quiet::stamp(crate::status::now_utc()),
                                "steps": steps});
            (r["error"], r["done"], r["done_at"]) =
                (json!("The project folder isn't there."), json!(true), json!(now()));
        }
        let mut st = lock(&self.recs);
        st.0.retain(|r| lock(r)["team"] != tm.name.as_str()); // one record a team: Try again replaces it
        st.0.push(rec);
        json!({"team": tm.name, "started": false})
    }

    /// "Choose the folder…": the team's project is now `project` (moved or renamed); its copies are told where the
    /// repository went, and the team starts again.
    pub fn set_project(&self, team_name: &str, project: &str) -> Result<Value, BrainError> {
        let project = preset::absolute(Path::new(&expanduser(project))).to_string_lossy().into_owned();
        let check = project_check(&project);
        if check["ok"] != true {
            return Err(NewTeamError::new("project", check["reason"].as_str().unwrap_or("")).into());
        }
        let folder = team_folder(&self.teams, team_name)?;
        let file = folder.join("team.toml");
        {
            let _one = lock(&TEAM_FILES);
            let mut t = read_toml(&file).ok_or_else(|| BrainError::new(format!("No saved team named {team_name}.")))?;
            t.insert("project".into(), toml::Value::String(project.clone()));
            std::fs::write(&file, toml::to_string(&t).unwrap_or_default())
                .map_err(|e| BrainError::new(e.to_string()))?;
        }
        let tm = preset::load(&folder, false)?;
        let copies: Vec<String> =
            tm.roles.iter().map(|r| worktree::folder(&tm, r)).filter(|f| Path::new(f).join(".git").is_file()).collect();
        if !copies.is_empty() {
            // a moved repository: each copy's link to it is rewritten (git worktree repair)
            let _ = std::process::Command::new("git")
                .arg("-C")
                .arg(&project)
                .args(["worktree", "repair"])
                .args(&copies)
                .output();
        }
        self.start_again(team_name, "")
    }

    /// One more agent for a running team: added to its saved folder, then started like any other.
    pub fn add_agent(&self, team_name: &str, role: &Value) -> Result<Value, NewTeamError> {
        self.add_agent_with(team_name, role, &|_| Ok(()))
    }

    /// The next free builder name in a team, and the coding agent `like` runs on (the lead's once `like` has gone).
    pub(crate) fn next_builder(&self, team_name: &str, like: &str) -> Result<(String, String), BrainError> {
        let tm = preset::load(&team_folder(&self.teams, team_name)?, false)?;
        let taken = |n: &String| tm.roles.iter().any(|r| r.name == *n) || worktree::left_over(&tm, n);
        let name = (1..).map(|n| format!("builder-{n}")).find(|n| !taken(n)).unwrap_or_default();
        let agent = tm.roles.iter().find(|r| r.name == like).or(tm.roles.first()).map(|r| r.agent.clone());
        Ok((name, agent.unwrap_or_default()))
    }

    /// `add_agent`, with `prepare` run in the new copy before the agent starts. When it fails, the agent is not added.
    pub fn add_agent_with(
        &self,
        team_name: &str,
        role: &Value,
        prepare: &dyn Fn(&str) -> Result<(), BrainError>,
    ) -> Result<Value, NewTeamError> {
        let folder = team_folder(&self.teams, team_name)?;
        if !folder.join("team.toml").is_file() {
            return Err(NewTeamError::new(
                "start",
                "This team was started from the command line, so agents can't be added here.",
            ));
        }
        // no core running means nothing of this team is
        let rows =
            self.rt.list(&BTreeMap::from([(team::TEAM.to_string(), team_name.to_string())]), false).unwrap_or_default();
        if !rows.iter().any(|r| r["state"] == "live" && r["labels"][team::TEAM] == team_name) {
            return Err(NewTeamError::new("start", "This team has stopped. Start it again to add an agent."));
        }
        let mut role = role.clone();
        let (saved_team, mut all) = saved(&folder)?;
        role["private_files"] = json!(saved_team.private_files()); // the person's ticks at setup, never the caller's
        if let Some(n) = str_of(&role, "name").filter(|n| all.iter().any(|r| str_of(r, "name") == Some(n))) {
            return Err(NewTeamError::new("name", format!("{n} is already in this team. Choose another name.")));
        }
        all.push(role.clone());
        role["musician"] = json!(instruments(&all).pop()); // the next by the rule; nobody else's changes
        if let Some(checkout) = str_of(&role, "kind").and_then(kind_checkout) {
            // kept in team.toml: later instruments and colours count by it
            role["checkout"] = json!(str_of(&role, "checkout").unwrap_or(checkout));
            if str_of(&role, "brief").is_none_or(|b| b.trim().is_empty()) {
                role["brief"] = json!(kind_brief(str_of(&role, "kind").unwrap_or("")));
            }
        }
        if role.get("tools_off").is_none_or(Value::is_null) {
            // row 55: one added without a choice (an assistant's) gets its role's, so desktop control starts off
            let own = str_of(&role, "checkout").unwrap_or("branch") == "branch";
            let (kind, agent) = (str_of(&role, "kind").unwrap_or(""), str_of(&role, "agent").unwrap_or(""));
            role["tools_off"] = crate::agenttools::suggest(kind, agent, Some(&saved_team.project), own);
        }
        default_lines(&mut role);
        all.pop();
        all.push(role.clone()); // Reports to "Nobody" stays no parent (bug 12)
        validate(&all)?;
        let new = Role {
            container: role["container"] == true,
            ..Role::new(str_of(&role, "name").unwrap_or(""), str_of(&role, "agent").unwrap_or(""))
        };
        let missing = launch::missing_clis(std::slice::from_ref(&new));
        if !missing.is_empty() {
            return Err(NewTeamError::new(
                "start",
                format!("not installed: {}. Install it, then try again.", missing.join(", ")),
            ));
        }
        container_ready(std::slice::from_ref(&new))?;
        let name = new.name.clone();
        let io = |e: std::io::Error| NewTeamError::new("start", e.to_string());
        std::fs::write(
            folder.join(format!("{name}.md")),
            format!("{}\n", str_of(&role, "brief").unwrap_or("").trim_end_matches('\n')),
        )
        .map_err(io)?;
        let save = || {
            let _one = lock(&TEAM_FILES); // only here: telling the others takes it too
            let mut file = std::fs::read_to_string(folder.join("team.toml"))?;
            file.push_str(&format!(
                "\n{}",
                toml::to_string(&toml::Table::from_iter([(
                    "role".to_string(),
                    toml::Value::Array(vec![role_table(&role)])
                )]))
                .unwrap_or_default()
            ));
            std::fs::write(folder.join("team.toml"), file)
        };
        crate::agenttools::others_follow(&folder, &self.rt, &name, save).map_err(io)?;
        let mut tm = preset::load(&folder, true)?;
        let added = tm.roles.iter().find(|r| r.name == name).unwrap_or(&new);
        if let Err(e) = worktree::ensure_prepared(&tm, added, prepare) {
            let _ = crate::agenttools::others_follow(&folder, &self.rt, &name, || forget_role(&folder, &name));
            return Err(e.into());
        }
        // the start looks at the copy again: what was prepared in it is no one's unsaved work
        tm.roles.iter_mut().filter(|r| r.name == name).for_each(|r| r.keep_changes = true);
        let rec = record(team_name, &tm.project, &[&name]);
        lock(&self.recs).0.push(rec.clone());
        let rt = self.rt.clone();
        std::thread::spawn(move || {
            let run = || -> Result<(), BrainError> {
                let s = team::start(&tm, None, &rt, &|_| true, Some(&name))?
                    .into_iter()
                    .next()
                    .ok_or_else(|| BrainError::new("no agent was started"))?;
                fill(&rec, std::slice::from_ref(&s));
                // One that didn't start stays in team.toml, its terminal stopped: Try again (agent.restart) starts it,
                // Remove takes it out.
                if !matches!(s.state.as_str(), "exited" | "failed") {
                    crate::live::record(crate::live::Record {
                        action: "add_agent",
                        agent: &name,
                        reason: "You added it to this team.",
                        team: Some(&tm.name),
                        address: s.address.as_deref(),
                        ..Default::default()
                    });
                }
                Ok(())
            };
            finish(&rec, std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)));
        });
        Ok(json!({"team": team_name}))
    }

    /// The person retried or removed an agent whose start failed: its "Couldn't start" row goes.
    pub fn forget(&self, team_name: &str, role: &str) {
        let mut st = lock(&self.recs);
        for r in &st.0 {
            let mut r = lock(r);
            if r["team"] == team_name {
                r["roles"] =
                    r["roles"].as_array().into_iter().flatten().filter(|x| x["role"] != role).cloned().collect();
            }
        }
        st.0.retain(|r| lock(r)["roles"].as_array().is_some_and(|a| !a.is_empty()));
    }

    /// The person stopped the whole team: its finished starts say no more, even of an agent that asked first.
    pub fn stopped(&self, team_name: &str) {
        lock(&self.recs).0.retain(|r| {
            let r = lock(r);
            r["team"] != team_name || r["done"] == false
        });
    }

    pub fn records(&self) -> Vec<Value> {
        let mut st = lock(&self.recs);
        st.0.retain(|r| {
            let r = lock(r);
            let shown = r["roles"].as_array().is_some_and(|a| !a.is_empty()) || !r["error"].is_null();
            r["done"] == false || shown && (now() - r["done_at"].as_f64().unwrap_or(0.0) <= KEEP_DONE_S || failed(&r))
        });
        st.0.iter().map(|r| lock(r).clone()).collect()
    }
}

pub(super) fn container_ready(roles: &[Role]) -> Result<(), NewTeamError> {
    for r in roles.iter().filter(|r| r.container) {
        if let Some(p) = d2::container_problem(&r.agent).filter(|p| !p.is_empty()) {
            return Err(NewTeamError::new("start", format!("{} runs in a container. {p}", r.name)));
        }
    }
    Ok(())
}

pub(super) fn fill(rec: &Shared, results: &[team::Started]) {
    let mut r = lock(rec);
    for row in r["roles"].as_array_mut().into_iter().flatten() {
        if let Some(s) = results.iter().find(|s| row["role"] == s.role.as_str()) {
            (row["state"], row["detail"]) = (json!(s.state), json!(s.note));
        }
    }
}

/// Marks a start done, with the error a failure or panic left; `on_error` runs first.
pub(super) fn finish(rec: &Shared, outcome: std::thread::Result<Result<(), BrainError>>) {
    let error = match outcome {
        Ok(Ok(())) => None,
        Ok(Err(e)) => Some(team::plain_start_error(&e.message)),
        Err(p) => Some(
            p.downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| p.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "The start stopped because of an error in Assieme. Choose Try again.".into()),
        ),
    };
    let mut r = lock(rec);
    if error.is_some() {
        r["cause"] = json!({"kind": "other", "at": crate::quiet::stamp(crate::status::now_utc()), "steps": []});
    }
    (r["error"], r["done"], r["done_at"]) = (json!(error), json!(true), json!(now()));
}

/// Why no agent of a new team came up, in the first one's words; None when one did, or still waits for its turn.
fn none_came_up(r: &Value) -> Option<String> {
    let rows = r["roles"].as_array().filter(|a| !a.is_empty())?;
    if !rows.iter().all(|x| FAILED.iter().any(|s| x["state"] == *s)) {
        return None;
    }
    let why = rows.iter().filter_map(|x| x["detail"].as_str()).find(|d| !d.is_empty());
    Some(why.unwrap_or("No agent came up.").into())
}

/// What a new team's start did, for Assieme's notes in Team overview and Activity.
/// `count`: how many agents or rules it is about.
fn started(team: &str, action: &str, title: String, count: usize) {
    crate::live::record(crate::live::Record {
        action,
        team: Some(team),
        by: "auto",
        extra: crate::fixes::obj(json!({"title": title, "count": count})),
        ..Default::default()
    });
}

pub(super) fn copies_title(project: &str, made: usize) -> String {
    let who = match made {
        1 => "1 agent its".into(),
        n => format!("{n} agents their"),
    };
    format!("Gave {who} own copy of {}", crate::util::file_name(project))
}

pub(super) fn no_copy_yet(tm: &Team, r: &Role) -> bool {
    !r.worktree.as_deref().is_some_and(|d| Path::new(d).is_dir()) && !Path::new(&worktree::folder(tm, r)).is_dir()
}

/// Role name and folder of each copy this start will make. A container role's copy is left out: its commits come from
/// the container, so the team's setup script never runs in it.
pub(super) fn fresh_copies(tm: &Team) -> BTreeMap<String, String> {
    tm.roles
        .iter()
        .filter(|r| !r.container && r.checkout != "read-only" && no_copy_yet(tm, r))
        .map(|r| (r.name.clone(), worktree::folder(tm, r)))
        .collect()
}

/// The team's setup script in each copy this start made, when the person has said yes to it; otherwise the record
/// asks for that yes, and the agents start without it.
pub(super) fn setup_scripts(rec: &Shared, tm: &Team, fresh: &BTreeMap<String, String>) {
    let Some(line) = tm.scripts.get("setup").filter(|_| !fresh.is_empty()) else { return };
    if !scripts::allowed(&tm.name, "setup", line) {
        lock(rec)["ask_scripts"] = json!([{"which": "setup", "line": line}]);
        return;
    }
    for (name, path) in fresh {
        let got = scripts::run(line, path, &tm.project, None, 300.0);
        let ok = got["ok"] == true;
        let reason = if ok { "Ran the team setup in its copy" } else { "The team setup didn't finish" };
        let detail = got["output"].as_str().unwrap_or("");
        crate::live::record(crate::live::Record {
            action: "setup",
            agent: name,
            reason,
            failed: !ok,
            detail,
            team: Some(&tm.name),
            by: "assieme",
            ..Default::default()
        });
    }
}

#[cfg(test)]
mod start_tests {
    use super::*;

    #[test]
    fn a_new_team_with_no_agent_up_says_why() {
        let rec = |roles: Value| none_came_up(&json!({"roles": roles}));
        let row = |state: &str, detail: &str| json!({"role": "r", "state": state, "detail": detail});
        assert_eq!(rec(json!([row("failed", "bad name"), row("exited", "")])).as_deref(), Some("bad name"));
        assert_eq!(rec(json!([row("failed", "bad name"), row("running", "")])), None);
        assert_eq!(rec(json!([row("failed", "bad name"), row("waiting", "")])), None, "one starts after a sign-in");
    }

    #[test]
    fn a_failed_start_says_when_and_why_for_the_window() {
        let r = record("shop", "/p", &["builder"]);
        finish(&r, Ok(Err(BrainError::new("bad name"))));
        let r = lock(&r);
        assert_eq!((&r["error"], &r["cause"]["kind"]), (&json!("bad name"), &json!("other")), "{r}");
    }
}
