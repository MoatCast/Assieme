//! What an agent with Full control does without the person: it merges its team's work after the full tests, and pushes
//! the branch the work went into.
use super::*;
use crate::ladder::window::scrub_secrets;
use crate::quiet::{self, Sender};
use std::sync::mpsc;

/// How long the merge tool waits for the tests: a coding agent gives up on a tool that takes longer than a minute.
pub(super) const ANSWER_WAIT: Duration = Duration::from_secs(40);
/// How often `base` may move while the tests of a merge run before the agent has to ask again.
const TRIES: usize = 3;

/// The merge an agent makes: who asks for it, and what its tests ran on.
pub(super) struct ByAgent<'a> {
    pub(super) name: &'a str,
    /// The merge's result (`merge_result`) that the tests ran on.
    pub(super) tested: &'a str,
    /// How they went, for its row in Activity.
    pub(super) tests: &'a str,
}

/// `base` moved while the tests ran: they have to run on the new result.
pub(super) const MOVED: &str = "The branch changed while the tests ran.";

/// The commit whose files a merge of `commit` into `base` gives: `commit` itself when it holds all of `base`, else a
/// merge that no branch has. The same two commits always give the same one.
pub(super) fn merge_result(project: &str, base: &str, commit: &str) -> Result<String, String> {
    if git(project, &["merge-base", "--is-ancestor", base, commit]).ok() {
        return Ok(commit.into());
    }
    let tree = git(project, &["merge-tree", "--write-tree", base, commit]);
    if !tree.ok() {
        return Err(tree.err.trim().into());
    }
    let day = std::ffi::OsStr::new("2000-01-01T00:00:00Z");
    let env = [("GIT_AUTHOR_DATE", day), ("GIT_COMMITTER_DATE", day)];
    let args = [identity(project), &["commit-tree", tree.out.trim(), "-p", base, "-p", commit, "-m", "To test"]];
    let made = run(project, &args.concat(), &env, vec![], REVIEW_GIT_TIMEOUT);
    if made.ok() { Ok(made.out.trim().into()) } else { Err(made.err.trim().into()) }
}

/// What the result of the full tests says for the merge's row, or why it stops the merge.
pub(super) fn passed(check: &Value, base: &str, alone: bool) -> Result<String, ReviewError> {
    let (text, detail) = (check["text"].as_str().unwrap_or(""), check["detail"].as_str().unwrap_or(""));
    match check["state"].as_str() {
        Some("ok") => Ok(text.into()),
        Some("none") if check["ask"] == true => Ok("No tests ran: this project has no test command".into()),
        Some("none") if text.starts_with("No tests found") => Ok("No tests ran: none were found".into()),
        _ => {
            let on = if alone { String::new() } else { format!(" (together with `{base}`)") };
            Err(ReviewError { message: format!("Not merged: {text}{on}."), detail: detail.into() })
        }
    }
}

/// Where a push to this address goes, in Activity's words.
pub(super) fn host(url: &str) -> &'static str {
    let github = Regex::new(r"^(?:\w+://)?(?:[^/@]+@)?github\.com[:/]").expect("a pattern");
    if github.is_match(url.trim()) { "GitHub" } else { "origin" }
}

/// Takes the merge of an agent's work off the list of those under way, also when it stops on a fault.
struct UnderWay<'a>(&'a Mutex<State>, (String, String));

impl Drop for UnderWay<'_> {
    fn drop(&mut self) {
        lock(self.0).agent_merges.remove(&self.1);
    }
}

impl Review {
    /// The team as saved, and the agent `by` in it, when it may merge and push without asking.
    fn full_control(&self, team: &str, by: &str) -> Result<(preset::Team, preset::Role), ReviewError> {
        let folder = newteam::team_folder(&self.teams, team).map_err(|e| err(e.message))?;
        let saved = preset::load(&folder, false).map_err(|e| err(e.0))?;
        let me = saved.roles.iter().find(|r| r.name == by).filter(|r| preset::merges(r, &saved.roles)).cloned();
        let me = me.ok_or_else(|| {
            err("Only the agent at the top of a team can do this, and only at Full control. The person merges and \
                 pushes this team's work in Review.")
        })?;
        Ok((saved, me))
    }

    /// Starts the merge of `base` in the copy of `role` and has it resolve the conflicts. Always the reason the merge
    /// that `by` asked for did not happen.
    fn have_resolved(&self, team: &str, by: &str, role: &str, files: &str, base: &str) -> ReviewError {
        let _op = lock(&self.lock);
        let mine = by == role;
        let agent = self.agent(team, role).unwrap_or_default();
        let whose = if mine { "Your work".into() } else { format!("The work of `{role}`") };
        let why = format!("{whose} conflicts with {base} in {files}.");
        let Some(address) = agent["address"].as_str() else {
            return err(format!(
                "{why} `{role}` has stopped, so it can't resolve them. Only the person can start it again."
            ));
        };
        let asked = match self.start_resolving_for(team, role, false, mine) {
            Ok(asked) => asked,
            Err(e) => return err(format!("{why} {}", e.message)),
        };
        if mine {
            let text = asked.text.trim_end_matches(NO_MERGE).trim_end();
            return err(format!("{text} Then call merge_work with the new commit."));
        }
        let from = Sender { name: quiet::JOINED, caller: None };
        match quiet::send_or_hold(&self.rt, address, &asked.text, &from) {
            Ok(_) => err(format!(
                "{why} Assieme has started the merge in its copy and asked `{role}` to resolve them. When it has, have \
                 the new commit reviewed if you have a reviewer, then call merge_work with it."
            )),
            Err(e) => {
                if asked.started {
                    git(&asked.path, &["merge", "--abort"]);
                }
                err(format!("{why} Assieme could not reach `{role}`: {}", e.message))
            }
        }
    }

    /// The lead that may merge hears that the person took a merge out: the next commit of `role` still has that work,
    /// so it would bring it back. One that has stopped isn't told.
    pub(super) fn tell_lead_undone(&self, team: &str, role: &str, tip: &str, base: &str) {
        let saved = newteam::team_folder(&self.teams, team).ok().and_then(|f| preset::load(&f, false).ok());
        let Some(saved) = saved else { return };
        let leads =
            |r: &&preset::Role| preset::merges(r, &saved.roles) && preset::work_of(r, role, &saved.roles).is_some();
        let Some(lead) = saved.roles.iter().find(leads) else { return };
        let agent = self.agent(team, &lead.name).unwrap_or_default();
        let Some(address) = agent["address"].as_str() else { return };
        let (whose, who) = if lead.name == role {
            ("your".into(), "take".into())
        } else {
            (format!("`{role}`'s"), format!("have `{role}` take"))
        };
        let text = format!(
            "The person undid the merge of {whose} work up to commit {} into `{base}`. Do nothing about it now, and do \
             not reply. Do not merge that work again unless the person asks for it. Later commits still contain it: \
             when you next have work to merge, first {who} it out in a new commit.",
            &tip[..tip.len().min(10)]
        );
        let _ = quiet::send_or_hold(&self.rt, address, &text, &Sender { name: quiet::JOINED, caller: None });
    }

    /// A row in Activity for a merge the agent `by` asked for and did not get, with what the person may want to act on. The
    /// agent's own mistakes, such as an old commit, get none.
    fn log_not_merged(&self, team: &str, by: &str, role: &str, base: &str, reason: &str) {
        let whose = if by == role { "its".into() } else { format!("{role}'s") };
        self.write_log(
            json!({"id": uuid::Uuid::new_v4().simple().to_string(), "team": team, "agent": role, "by": "agent",
                              "action": "not_merged", "undo": false,
                              "title": format!("{by} did not merge {whose} work into {base}"), "reason": reason.replace('`', "")}),
        );
    }

    /// Merges `commit`, the newest one of `role`, for the agent `by`: once the full tests pass on what the merge gives.
    pub(super) fn agent_merged(&self, team: &str, by: &str, role: &str, commit: &str) -> Result<Value, ReviewError> {
        let (saved, me) = self.full_control(team, by)?;
        if preset::work_of(&me, role, &saved.roles).is_none() {
            return Err(err(format!(
                "There is no work of `{role}` for you to merge. Name an agent of your team that edits."
            )));
        }
        for turn in 0..TRIES {
            let (project, _, branch, path) = self.worktree(team, role)?;
            let base = self.goes_to(&project, &branch)?;
            let tip = tip(&project, &branch);
            let named = git(&project, &["rev-parse", "--verify", "--quiet", &format!("{commit}^{{commit}}")]);
            if commit.starts_with('-') || named.out.trim() != tip {
                let short = &tip[..tip.len().min(10)];
                return Err(err(format!(
                    "{commit:?} is not the latest commit of `{role}`, which is {short}. Merge that one if it was reviewed."
                )));
            }
            if self.ahead(&project, &base, &own_from(&project, &base, &tip), &tip) == 0 {
                return Err(err(format!("{role} has no new work to merge.")));
            }
            if worktree::is_clone(&path) {
                return Err(err(format!("{CONTAINER_TESTS} The person merges this work in Review.")));
            }
            if dirty(&path) {
                return Err(err(match by == role {
                    true => "You have uncommitted changes. Commit them, then merge that commit.".into(),
                    false => format!("{role} has uncommitted changes. Ask it to commit them first."),
                }));
            }
            let plan = self.plan(&project, &base, &tip)?;
            let onto = plan.onto.as_deref().unwrap_or(&base);
            let clashing = conflicts(&project, onto, &tip).unwrap_or_default();
            let into = own_branch(&project, &base);
            if !clashing.is_empty() {
                let files = util::and_list(&clashing, 5);
                self.log_not_merged(team, by, role, &into, &format!("It conflicts with {into} in {files}."));
                return Err(self.have_resolved(team, by, role, &files, &into));
            }
            if !plan.edits.is_empty() {
                let files = util::and_list(&plan.edits, 3);
                let reason = format!("You have uncommitted edits in {files}, which it changes too. Commit them first.");
                self.log_not_merged(team, by, role, &into, &reason);
                return Err(err(format!(
                    "The person has uncommitted edits in {} in the project folder, which this merge changes too. Ask \
                     them with report to commit those edits first.",
                    files
                )));
            }
            let result = merge_result(&project, onto, &tip).map_err(|e| err(format!("Not merged: {e}")))?;
            let changed = committed(role, [&project, &base, &tip])?;
            // asked again after a failure, they run again: what was missing may be there now
            let mut check = self.tests_check(team, &project, &path, &result, Some(&result), &changed, turn == 0, true);
            while check["state"] == "running" {
                std::thread::sleep(Duration::from_millis(200));
                // a run that Review started can be of another combination: it does not count, and this one's starts
                check = self.tests_check(team, &project, &path, &result, Some(&result), &changed, false, true);
            }
            let tests = passed(&check, &base, result == tip).inspect_err(|e| {
                self.log_not_merged(team, by, role, &into, e.message.trim_start_matches("Not merged: "));
            })?;
            let by = ByAgent { name: by, tested: &result, tests: &tests };
            match self.merged_by(team, role, &tip, false, &[], Some(&by)) {
                Err(e) if e.message == MOVED => continue,
                Err(e) => return Err(e),
                Ok(mut out) => {
                    tasks::merged(team, role, &text_of(&out["base"]), &text_of(&out["undo"]), None);
                    out["tests"] = json!(tests);
                    return Ok(out);
                }
            }
        }
        Err(err("Not merged: the branch kept changing while the tests ran. Try again."))
    }

    /// Pushes the branch the team's work goes into to origin, for the agent `by`; never by force.
    pub(super) fn agent_push(&self, team: &str, by: &str) -> Result<Value, ReviewError> {
        let (saved, _) = self.full_control(team, by)?;
        let project = self.project(team)?;
        let of = |r: &preset::Role| self.worktree(team, &r.name).and_then(|(p, _, b, _)| self.goes_to(&p, &b)).ok();
        let base = saved.roles.iter().find_map(of).map_or_else(|| self.main_branch(&project), Ok)?;
        let base = own_branch(&project, &base);
        let origin = git(&project, &["remote", "get-url", "origin"]);
        if !origin.ok() {
            return Err(err("This project has no remote called origin, so the work stays on this Mac."));
        }
        let (tip, there) = (tip(&project, &base), format!("refs/remotes/origin/{base}"));
        if tip.is_empty() {
            return Err(err(format!("`{base}` has no commit to push yet.")));
        }
        let known = git(&project, &["rev-parse", "--verify", "--quiet", &there]).ok();
        if known && git(&project, &["merge-base", "--is-ancestor", &tip, &there]).ok() {
            return Ok(
                json!({"pushed": false, "base": base, "detail": format!("origin already has all of `{base}`.")}),
            );
        }
        // what it publishes: also commits of the person's own
        let new = [tip.as_str(), "--not", "--remotes=origin"];
        let unread = |e: String| err(format!("Couldn't read the commits of `{base}`: {e}"));
        let files = brought(&project, &new).map_err(unread)?;
        let (top, empty) = (
            git(&project, &["rev-parse", "--show-toplevel"]).out,
            git(&project, &["hash-object", "-t", "tree", "/dev/null"]).out, // origin has no branch to compare with yet
        );
        let before = if known { there.as_str() } else { empty.trim() };
        let private = [
            private(&project, &self.ticked(team), before, files.clone()),
            private(top.trim_end_matches('\n'), &[String::new()], before, files),
        ]
        .concat();
        if !private.is_empty() {
            let named: BTreeSet<String> = private.iter().map(|f| format!("`{f}`")).collect();
            return Err(err(format!(
                "Not pushed: the commits of `{base}` hold {}, which git ignores in the project folder and which can \
                 hold passwords. Tell the person with report.",
                util::and_list(&named.into_iter().collect::<Vec<_>>(), 3)
            )));
        }
        let count = git(&project, &[&["rev-list", "--count"][..], &new].concat()).out;
        let count = format!("{} commit{}.", count.trim(), if count.trim() == "1" { "" } else { "s" });
        let failed = format!("Couldn't push `{base}`");
        let out = remote_git(&project, &["push", "origin", &format!("{tip}:refs/heads/{base}")], &failed)?;
        if !out.status.success() {
            let said = scrub_secrets(String::from_utf8_lossy(&out.stderr).trim());
            return Err(err(format!("{failed}: {said}")));
        }
        self.write_log(
            json!({"id": uuid::Uuid::new_v4().simple().to_string(), "team": team, "agent": by, "by": "agent",
                              "action": "push", "undo": false, "title": format!("{by} pushed {base} to origin"),
                              "reason": count, "base": base, "host": host(&origin.out)}),
        );
        Ok(json!({"pushed": true, "base": base, "detail": format!("Pushed `{base}` to origin: {count}")}))
    }

    /// [`Self::agent_merged`] for the tool: past `wait` it says that the tests run, and the result goes to the agent as
    /// a message.
    // shortcut: a restart of Assieme's service meanwhile forgets the merge; keep it on disk if that happens to people
    pub(super) fn merge_work(
        self: &Arc<Self>,
        [team, by, address]: [&str; 3],
        role: &str,
        commit: &str,
        wait: Duration,
    ) -> Result<Value, ReviewError> {
        let role = if role.is_empty() { by } else { role };
        let later = |detail: String| Ok(json!({"merged": false, "running": true, "detail": detail}));
        let key = (team.to_string(), role.to_string());
        if !lock(&self.state).agent_merges.insert(key.clone()) {
            return later(format!(
                "Assieme is still testing the work of `{role}` for this merge. The result comes as a message."
            ));
        }
        let (tx, rx) = mpsc::sync_channel::<Result<Value, ReviewError>>(0); // no buffer: what isn't waited for comes back
        let this = self.clone();
        let [team, by, address, role_, commit] = [team, by, address, role, commit].map(String::from);
        std::thread::spawn(move || {
            let result = {
                let _under_way = UnderWay(&this.state, key);
                this.agent_merged(&team, &by, &role_, &commit)
            };
            let Err(mpsc::SendError(result)) = tx.send(result) else { return };
            let text = match result {
                Ok(out) => text_of(&said_of(&role_, &out)["detail"]),
                Err(e) => format!("The work of `{role_}` was not merged. {}", whole(e)),
            };
            // an agent that has ended reads no message: the merge still has its row in Activity
            let _ = quiet::send_or_hold(&this.rt, &address, &text, &Sender { name: quiet::JOINED, caller: None });
        });
        match rx.recv_timeout(wait) {
            Ok(result) => result.map(|out| said_of(role, &out)).map_err(|e| err(whole(e))),
            Err(mpsc::RecvTimeoutError::Timeout) => later(format!(
                "The full tests are running on the work of `{role}`. Assieme merges it if they pass, and sends you the \
                 result as a message. Do not call merge_work for it again before that."
            )),
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(err("The merge stopped unexpectedly. Try again.")),
        }
    }
}

/// A refusal with what git or the tests said, for an agent.
fn whole(e: ReviewError) -> String {
    if e.detail.is_empty() { e.message } else { scrub_secrets(&format!("{}\n{}", e.message, e.detail)) }
}

/// The agent's answer after a merge.
fn said_of(role: &str, out: &Value) -> Value {
    let [base, tests] = [text_of(&out["base"]), text_of(&out["tests"])];
    json!({"merged": true, "base": base, "detail": format!("Merged `{role}` into `{base}`. {tests}.")})
}

/// The tools an agent with Full control merges and pushes with. `me`: the team and the name of the agent at an address.
pub fn agent_handlers(
    reviews: Arc<Review>,
    me: impl Fn(&str) -> Result<(String, String), BrainError> + Clone + Send + Sync + 'static,
) -> Handlers {
    let (pushes, who) = (reviews.clone(), me.clone());
    let text = |p: &Value, k: &str| p[k].as_str().unwrap_or("").to_string();
    vec![
        (
            "mcp.merge_work",
            Box::new(move |p, _| {
                let address = text(&p, "address");
                let (team, by) = me(&address)?;
                Ok(reviews.merge_work([&team, &by, &address], &text(&p, "agent"), &text(&p, "commit"), ANSWER_WAIT)?)
            }),
        ),
        (
            "mcp.push_work",
            Box::new(move |p, _| {
                let (team, by) = who(&text(&p, "address"))?;
                Ok(pushes.agent_push(&team, &by)?)
            }),
        ),
    ]
}
