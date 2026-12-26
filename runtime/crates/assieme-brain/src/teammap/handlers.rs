//! The window's socket methods.
use super::*;

impl Brain {
    pub fn handlers(this: Arc<Brain>) -> Handlers {
        let mut out: Handlers = vec![];
        let mut add = |name: &'static str, f: Call| {
            let brain = this.clone();
            out.push((name, Box::new(move |p, _| f(&brain, &p))));
        };
        let teams_dir = newteam::teams_dir;
        add("usage.today", Box::new(|b, _| Ok(b.usage_today())));
        add("team.improve", Box::new(|b, p| Ok(improve::check(b, arg(p, "team")?))));
        add("team.view", Box::new(|b, p| b.view(arg(p, "team")?)));
        add("team.map", Box::new(|b, p| b.map(arg(p, "team")?)));
        add("agent.log_screen", Box::new(|b, p| b.log_screen(arg(p, "address")?)));
        add("agent.detail", Box::new(|b, p| b.detail(arg(p, "team")?, arg(p, "role")?)));
        add(
            "tools.find",
            Box::new(|_, p| Ok(agenttools::find(arg(p, "kind")?, p["project"].as_str(), p["own_copy"] != false))),
        );
        add(
            "tools.suggest",
            Box::new(|_, p| {
                Ok(agenttools::suggest(
                    arg(p, "role_kind")?,
                    arg(p, "kind")?,
                    p["project"].as_str(),
                    p["own_copy"] != false,
                ))
            }),
        );
        add(
            "agent.set_tools",
            Box::new(move |_, p| {
                let off: Vec<String> = p["tools_off"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(String::from)
                    .collect();
                let saved = agenttools::set_tools(
                    &teams_dir(),
                    arg(p, "team")?,
                    arg(p, "role")?,
                    &off,
                    p["tools_new"] == true,
                )?;
                Ok(json!({"ok": true, "id": saved["id"]}))
            }),
        );
        add(
            "agent.set_role",
            Box::new(move |b, p| {
                let (team, role) = (arg(p, "team")?, arg(p, "role")?);
                let runs = |r: &Value| r["state"] == "live" && r["labels"][team::ROLE] == role;
                if b.starter.starting(team) && !b.assieme_rows(Some(team)).iter().any(runs) {
                    return Err(BrainError::new(format!("{role} is starting. Try again once it runs.")));
                }
                let mut change = p.as_object().cloned().unwrap_or_default();
                change.retain(|k, _| k != "team" && k != "role");
                agenttools::set_role(&teams_dir(), &b.rt, team, role, &change)
            }),
        );
        add(
            "agent.restart",
            Box::new(move |b, p| {
                b.starter.forget(arg(p, "team")?, arg(p, "role")?); // Try again on a failed start
                agenttools::restart(&teams_dir(), &b.rt, arg(p, "team")?, arg(p, "role")?)
            }),
        );
        add(
            "team.move_kind",
            Box::new(move |b, p| agenttools::move_kind(&teams_dir(), &b.rt, arg(p, "team")?, arg(p, "from")?)),
        );
        add(
            "agent.remove",
            Box::new(|b, p| {
                let removed = remove_agent(&b.rt, arg(p, "team")?, arg(p, "role")?)?;
                b.starter.forget(arg(p, "team")?, arg(p, "role")?);
                Ok(removed)
            }),
        );
        add("rules.lines", Box::new(move |_, p| newteam::lines(p, &teams_dir())));
        add("agent.tools", Box::new(move |_, p| agenttools::for_agent(&teams_dir(), arg(p, "team")?, arg(p, "role")?)));
        add("team.band", Box::new(|_, p| Ok(newteam::band(arg(p, "team")?, None))));
        add(
            "agent.set_musician",
            Box::new(|_, p| Ok(newteam::set_musician(arg(p, "team")?, arg(p, "role")?, arg(p, "musician")?, None)?)),
        );
        add("tip.apply", Box::new(|b, p| b.tip(arg(p, "team")?, arg(p, "tip")?)));
        add(
            "team.add_agent",
            Box::new(|b, p| {
                // Add agent's First task: in its brief, so it starts on it, and on the board, given to it
                let (team_name, task) = (arg(p, "team")?, p["task"].as_str().unwrap_or("").trim());
                let mut role = p["role"].clone();
                if !task.is_empty() {
                    let brief = role["brief"]
                        .as_str()
                        .filter(|b| !b.trim().is_empty())
                        .map_or_else(|| newteam::kind_brief(role["kind"].as_str().unwrap_or("")), String::from);
                    role["brief"] = json!(format!("{}\n\n{}{task}", brief.trim_end(), team::FIRST_TASK));
                }
                let mut got = b.starter.add_agent(team_name, &role)?;
                let name = role["name"].as_str().unwrap_or("");
                // the agent is starting with the task in its brief: an error here would have the person add it again
                if !task.is_empty()
                    && let Err(e) = tasks::add_for(team_name, task, name)
                {
                    got["note"] =
                        json!(format!("{name} has been added, but its task isn't on the board: {}", e.message));
                }
                Ok(got)
            }),
        );
        add("team.bring_back", Box::new(|b, p| b.starter.return_to(arg(p, "team")?, p["role"].as_str(), false)));
        add("team.switch_back", Box::new(|b, p| b.starter.switch_back(arg(p, "team")?, arg(p, "role")?)));
        add("agent.start_fresh", Box::new(|b, p| b.starter.start_fresh(arg(p, "team")?, arg(p, "role")?)));
        add(
            "team.leave_stopped",
            Box::new(|_, p| {
                comeback::leave(arg(p, "team")?, p["role"].as_str());
                Ok(json!({"ok": true}))
            }),
        );
        add("team.stop", Box::new(|b, p| b.stop(arg(p, "team")?, p["force"] == true)));
        add(
            "budget.set",
            Box::new(|b, p| b.set_budget(arg(p, "team")?, &p["limits"], p["at_limit"].as_str().unwrap_or("pause"))),
        );
        add("teams.list", Box::new(|b, _| Ok(b.teams())));
        add(
            "activity.list",
            Box::new(|b, p| {
                let filter = p["filter"].as_str().unwrap_or("all");
                let rows = activity::list_rows_of(p["team"].as_str(), filter, p["agent"].as_str(), None, None);
                let rows = activity::without_ended(activity::without_stopped(rows, &b.rt), None);
                Ok(activity::with_removals(rows, &b.rt, None))
            }),
        );
        add("activity.clear", Box::new(|_, _| Ok(activity::clear(None))));
        add("activity.undo", Box::new(|b, p| Ok(activity::undo(arg(p, "id")?, &b.rt, None, None))));
        add("settings.get", Box::new(|_, _| Ok(with_pending(settings::load(None)))));
        add("settings.set", Box::new(|b, p| b.change_setting(arg(p, "key")?, &p["value"]).map(with_pending)));
        add("quiet.pairs", Box::new(|b, p| Ok(b.pairs(p["team"].as_str()))));
        add(
            "quiet.set",
            Box::new(|b, p| {
                b.set_pair(arg(p, "from_cwd")?, arg(p, "to_cwd")?, p["label"].as_str().unwrap_or(""), p["on"] != false)
            }),
        );
        add("team.run_found", Box::new(|b, p| b.run_found(arg(p, "team")?, p["on"] == true)));
        add("groups.set", Box::new(|_, p| settings::set_value("groups", &p["groups"], None)));
        add(
            "queue.start_now",
            Box::new(|b, p| {
                let row = b.live_row(arg(p, "team")?, arg(p, "role")?);
                let ok = row.is_some_and(|r| crate::queue::start_now(text(&r, "address")));
                Ok(json!({"ok": ok, "detail": if ok { "" } else { "It no longer waits." }}))
            }),
        );
        add("agent.stop", Box::new(|b, p| b.stop_agent(arg(p, "team")?, arg(p, "role")?)));
        add(
            "fix.stop",
            Box::new(|_, p| {
                let (team_name, role) = (arg(p, "team")?, arg(p, "role")?);
                let n = fixes::stop_checking(team_name, role, None, None);
                let detail = if n == 0 { format!("Assieme isn't fixing {role} now.") } else { String::new() };
                Ok(json!({"ok": n > 0, "detail": detail}))
            }),
        );
        add(
            "answer.undo",
            Box::new(|_, p| {
                let ok = panes::unhold(arg(p, "id")?);
                Ok(json!({"ok": ok, "detail": if ok { "" } else { "It can no longer be undone." }}))
            }),
        );
        add("agent.hint", Box::new(|b, p| b.hint(arg(p, "team")?, arg(p, "role")?, arg(p, "text")?)));
        add("team.timeline", Box::new(|b, p| b.timeline(arg(p, "team")?)));
        add("held.send_now", Box::new(|b, p| b.send_held(arg(p, "team")?, arg(p, "role")?)));
        add(
            "budget.warn_at",
            Box::new(|b, p| {
                budget::set_warn_at(arg(p, "team")?, p["percent"].as_i64())?;
                b.map(arg(p, "team")?)
            }),
        );
        add(
            "budget.allow_more",
            Box::new(|b, p| {
                let add = p["tokens"].as_i64().unwrap_or(0);
                budget::allow_more(arg(p, "team")?, arg(p, "scope")?, add, &b.rt, None, None)?;
                b.map(arg(p, "team")?)
            }),
        );
        add("teams.recent", Box::new(|b, _| Ok(b.recent())));
        add("teams.clear_recent", Box::new(|b, _| b.clear_recent()));
        add("agent.work", Box::new(|b, p| Ok(b.work(arg(p, "team")?, arg(p, "role")?))));
        let b = this.clone();
        out.push((
            "pane.act",
            Box::new(move |p: Value, _: &crate::server::Call| {
                b.act_held(arg(&p, "team")?, arg(&p, "role")?, arg(&p, "fix")?, arg(&p, "button")?)
            }),
        ));
        let b = this.clone();
        out.push((
            "agent.signin",
            Box::new(move |p: Value, _: &crate::server::Call| b.signin(arg(&p, "team")?, arg(&p, "role")?)),
        ));
        let b = this.clone();
        out.push((
            "agent.bring_in",
            Box::new(move |p: Value, _: &crate::server::Call| b.bring_in(arg(&p, "name")?, p["stop_old"] == true)),
        ));
        let b = this.clone();
        out.push((
            "team.bring_in",
            Box::new(move |p: Value, _: &crate::server::Call| b.bring_team_in(arg(&p, "team")?, p["stop_old"] == true)),
        ));
        out
    }
}

/// Settings with `practices_pending`: the agents still to get their changed instructions, held for their next task
/// ("Waiting: 4 agents get your latest change at their next task").
fn with_pending(mut s: Value) -> Value {
    if s.is_object() {
        s["practices_pending"] = json!(agenttools::waiting());
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::{By, Call};
    use crate::testkit::{ENV, FakeCore, Temp};

    /// Team `crew` with its idle agent `b`, saved where the handlers and the starter look, and `claude` on PATH.
    fn crew() -> (crate::mcptools::Tools, FakeCore, Temp) {
        let row = json!({"address": "t2", "state": "live", "status": {"state": "idle"},
            "labels": {"assieme.team": "crew", "assieme.role": "b"}});
        let (tools, core, tmp) = crate::mcptools::tests::crew(row, "", &[]);
        let roles = [json!({"name": "b", "agent": "claude", "job": "builds", "brief": "Build."})];
        let project = tmp.0.join("proj");
        for teams in [&tools.teams, &newteam::teams_dir()] {
            newteam::save(project.to_str().unwrap(), &roles, &Map::new(), "crew", teams, None).unwrap();
        }
        let claude = tmp.0.join("bin/claude");
        std::fs::create_dir_all(claude.parent().unwrap()).unwrap();
        std::fs::write(&claude, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&claude, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        // SAFETY: every caller holds testkit::ENV
        unsafe { std::env::set_var("PATH", format!("{}:/usr/bin:/bin", tmp.0.join("bin").display())) };
        (tools, core, tmp)
    }

    fn call(tools: &crate::mcptools::Tools, method: &str, params: Value) -> Result<Value, BrainError> {
        let table = Brain::handlers(tools.brain.clone());
        let (_, run) = table.iter().find(|(name, _)| *name == method).unwrap();
        run(params, &Call { by: By::You })
    }

    #[test]
    fn old_agents_that_share_a_folder_are_counted_not_stopped() {
        let tmp = Temp::new();
        let dir = |name: &str| {
            std::fs::create_dir(tmp.0.join(name)).unwrap();
            tmp.0.join(name).canonicalize().unwrap().to_string_lossy().into_owned()
        };
        let (own, shared) = (dir("own"), dir("shared"));
        let proc = |cwd: &str, pid| crate::bringover::Proc { kind: "claude".into(), cwd: cwd.into(), pid };
        let procs = [proc(&own, 1), proc(&shared, 2), proc(&shared, 3)];
        let olds = [&own, &shared, &shared].map(|cwd| ("claude".to_string(), cwd.clone()));
        assert_eq!(old_agents(&procs, &olds), (vec![1], 2));
    }

    #[test]
    fn an_agent_is_not_removed_while_its_terminal_cannot_be_found() {
        let _env = lock(&ENV);
        let (tools, core, _tmp) = crew();
        core.refuse("terminal.list", "internal", "no answer");
        let e = call(&tools, "agent.remove", json!({"team": "crew", "role": "b"})).unwrap_err();
        assert!(e.message.contains("b wasn't removed"), "{}", e.message);
        assert!(newteam::roster("crew", None).contains_key("b"), "it stays in the team");
        assert!(live::recent_actions(None, 0).is_empty(), "Activity doesn't say it was removed");
    }

    /// The agent has started by then: an error would have the person add it again.
    #[test]
    fn a_full_board_does_not_fail_an_added_agent() {
        let _env = lock(&ENV);
        let (tools, _core, _tmp) = crew();
        while tasks::add("crew", "a card", None, "you", None).is_ok() {}
        let role = json!({"name": "c", "agent": "claude", "kind": "builder"});
        let got = call(&tools, "team.add_agent", json!({"team": "crew", "role": role, "task": "Fix it"})).unwrap();
        assert_eq!(got["team"], "crew");
        let note = got["note"].as_str().unwrap();
        assert!(note.contains("c has been added") && note.contains("This board is full"), "{note}");
    }

    #[test]
    fn stopping_a_team_names_an_agent_that_keeps_running() {
        let _env = lock(&ENV);
        let (tools, core, _tmp) = crew();
        let row = |a: &str, role: &str, state: &str| {
            json!({"address": a, "state": "live", "status": {"state": state},
                   "labels": {"assieme.team": "crew", "assieme.role": role}})
        };
        core.answer("terminal.list", json!({"terminals": [row("t1", "a", "idle"), row("t2", "b", "working")]}));
        core.answer("terminal.wait", json!({"ended": false}));
        core.answer("terminal.kill", Value::Null);
        assert_eq!(tools.brain.stop("crew", false).unwrap(), json!({"stopped": 1, "running": ["b"]}));
        let logged = live::recent_actions(None, 1).remove(0);
        assert_eq!(logged["title"], "Stopped 1 of 2 agents in crew");
        assert!(logged["reason"].as_str().unwrap().contains("b was still working and keeps running"), "{logged}");
    }
}
