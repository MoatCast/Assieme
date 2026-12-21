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
        add("team.improve", Box::new(|b, p| improve::check(b, arg(p, "team")?, None, None, None)));
        add(
            "team.improve_apply",
            Box::new(|b, p| {
                let ids: Vec<String> =
                    p["ids"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect();
                improve::apply(b, arg(p, "team")?, &ids, None, None, None)
            }),
        );
        add("team.view", Box::new(|b, p| b.view(arg(p, "team")?)));
        add("team.map", Box::new(|b, p| b.map(arg(p, "team")?)));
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
                b.starter.forget(arg(p, "team")?, arg(p, "role")?);
                remove_agent(&b.rt, arg(p, "team")?, arg(p, "role")?)
            }),
        );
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
                let got = b.starter.add_agent(team_name, &role)?;
                if !task.is_empty() {
                    tasks::add_for(team_name, task, role["name"].as_str().unwrap_or(""))?;
                }
                Ok(got)
            }),
        );
        add("team.bring_back", Box::new(|b, p| b.starter.bring_back(arg(p, "team")?)));
        add("agent.start_fresh", Box::new(|b, p| b.starter.start_fresh(arg(p, "team")?, arg(p, "role")?)));
        add(
            "team.leave_stopped",
            Box::new(|_, p| {
                comeback::withdraw(arg(p, "team")?, p["role"].as_str());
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
                Ok(activity::without_stopped(rows, &b.rt))
            }),
        );
        add("activity.clear", Box::new(|_, _| Ok(activity::clear(None))));
        add("activity.undo", Box::new(|b, p| Ok(activity::undo(arg(p, "id")?, &b.rt, None, None))));
        add("settings.get", Box::new(|_, _| Ok(with_pending(settings::load(None)))));
        add("settings.set", Box::new(|b, p| b.change_setting(arg(p, "key")?, &p["value"]).map(with_pending)));
        add("quiet.pairs", Box::new(|b, p| Ok(b.pairs(p["team"].as_str()))));
        add("ladder.status", Box::new(|_, _| Ok(crate::ladder::pauserules::status(&crate::quiet::state_dir()))));
        add(
            "quiet.set",
            Box::new(|b, p| {
                b.set_pair(arg(p, "from_cwd")?, arg(p, "to_cwd")?, p["label"].as_str().unwrap_or(""), p["on"] != false)
            }),
        );
        add("team.run_found", Box::new(|b, p| b.run_found(arg(p, "team")?, p["on"] == true)));
        add("groups.set", Box::new(|_, p| settings::set_value("groups", &p["groups"], None)));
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
        add("agent.bring_in", Box::new(|b, p| b.bring_in(arg(p, "name")?)));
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
            "team.bring_in",
            Box::new(move |p: Value, _: &crate::server::Call| b.bring_team_in(arg(&p, "team")?, p["stop_old"] == true)),
        ));
        out
    }
}

/// Settings with `practices_pending`: the agents still to get a team rule change, held for their next task
/// ("Waiting: 4 agents get your latest change at their next task").
fn with_pending(mut s: Value) -> Value {
    if s.is_object() {
        s["practices_pending"] = json!(crate::activity::practices_pending());
    }
    s
}
