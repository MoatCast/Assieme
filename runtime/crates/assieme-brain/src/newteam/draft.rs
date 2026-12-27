//! AI drafting: a suggested team, edits to a draft, a better brief and a drafted rule.
use super::*;

pub(super) fn ask(prompt: &str, project: &str, label: &str) -> Result<String, crate::ask::AskError> {
    crate::ask::ask_agent(prompt, project, SUGGEST_S, Some(label), false)
}

pub(super) fn ask_error(e: crate::ask::AskError, pre: &str) -> NewTeamError {
    NewTeamError::new("suggest", if e.missing { e.message } else { format!("{pre}{}", e.message) })
}

pub(super) fn models_text(agents: &[String], models: &Value) -> String {
    let list = |v: &Value| v.as_array().into_iter().flatten().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(", ");
    let mut out = vec![];
    for a in agents {
        let ms = models[a]["models"].as_array().cloned().unwrap_or_default();
        if a == "claude" {
            let ids: Vec<&str> = ms.iter().filter_map(|m| m["id"].as_str()).collect();
            out.push(format!(
                "- claude models, strongest and most expensive first: {}. Efforts: {}",
                ids.join(", "),
                list(&models[a]["efforts"])
            ));
        } else if ms.is_empty() {
            out.push(format!("- {a}: its own default only; leave model and effort out"));
        }
        for m in ms.iter().filter(|_| a != "claude") {
            let about = m["about"].as_str().filter(|s| !s.is_empty()).unwrap_or("no description");
            out.push(format!(
                "- {a} model {} ({about}). Efforts: {}",
                m["id"].as_str().unwrap_or(""),
                list(&m["efforts"])
            ));
        }
    }
    out.join("\n")
}

/// An answer with more agents than New team starts, and the way to still get them.
pub(super) fn too_many() -> String {
    format!(
        "more than {MAX_ROLES} agents. New team starts up to {MAX_ROLES}. Ask for {MAX_ROLES} or fewer, then add the \
         rest with Add agent once the team has started."
    )
}

/// Help me choose: the person's own Claude Code (else Codex), read-only in the project, suggests a team with each
/// agent's model and thinking effort, among what New team offers on this machine. `size`, `review` and `budget`
/// are New team's choices as the app sends them.
pub fn suggest(
    project: &str,
    size: &Value,
    review: &Value,
    budget: &Value,
    task: &str,
    models: Option<&Value>,
) -> Result<Value, NewTeamError> {
    let (have, models) = (crate::ask::installed(), models.cloned().unwrap_or_else(model_options));
    let word = |kind: &str, v: &Value| {
        let s = v.as_str().map_or_else(|| v.to_string(), String::from);
        let known = [
            ("size", "small", "a small fix"),
            ("size", "feature", "a feature"),
            ("size", "large", "a large change"),
            ("review", "every", "every change"),
            ("review", "end", "just the end result"),
            ("budget", "lean", "keep it lean (fewer agents, cheaper)"),
            ("budget", "fast", "speed matters more than cost"),
        ];
        known.iter().find(|(k, w, _)| *k == kind && *w == s).map_or(s.clone(), |(_, _, t)| t.to_string())
    };
    let kinds: Vec<String> = KIND_JOBS.iter().map(|(k, v)| format!("- {k}: {v}")).collect();
    let task = task.trim();
    let what =
        if task.is_empty() { format!("The change is {}.", word("size", size)) } else { format!("The task: {task}.") };
    let prompt = format!(
        "Suggest an agent team for the code in this folder. Read enough of the project to judge it.\n\n\
         {what} The person wants to review {}. Budget: {}.\n\n\
         Role kinds you can use:\n{}\n\n\
         Use 1 to {MAX_ROLES} agents, and start small: one agent when that is enough, as for a small fix, and a builder \
         and a reviewer for most larger changes. Add an agent only for work that can truly run at the same time. Give \
         each agent one job and its own files: if two builders would edit the same files, make them one builder. Add a \
         planner only when the work really splits into pieces.\n\n\
         Each agent is one of these, the ones installed: {}. Names use lower-case letters, \
         digits and dashes, and differ.\n\n\
         Also choose each agent's model and thinking effort. Think harder where mistakes cost most (a reviewer usually \
         thinks harder than a builder); on a lean budget prefer cheaper models and lower effort. Leave either out to \
         keep that agent's own default. Only these exist on this machine:\n{}\n\n\
         Reply with only one JSON object: {{\"roles\": [{{\"name\": \"...\", \"kind\": \"...\", \"agent\": \"...\", \
         \"job\": \"one short line\", \"model\": \"...\", \"effort\": \"...\"}}], \"why\": \"one sentence\"}}",
        word("review", review),
        word("budget", budget),
        kinds.join("\n"),
        have.join(", "),
        models_text(&have, &models)
    );
    let pre = "Couldn't get a suggestion: ";
    let wrong = |m: String| NewTeamError::new("suggest", format!("{pre}{m}"));
    let text = ask(&prompt, project, "3 minutes").map_err(|e| ask_error(e, pre))?;
    let data = crate::ask::first_json(&text)
        .filter(|d| d.get("roles").is_some_and(Value::is_array))
        .ok_or_else(|| wrong("the answer wasn't a team.".into()))?;
    let raw = data["roles"].as_array().cloned().unwrap_or_default();
    if raw.is_empty() || raw.len() > MAX_ROLES {
        return Err(wrong(if raw.is_empty() { "no agents in the answer.".into() } else { too_many() }));
    }
    let roles = answer_roles(&raw, &have, &models, &[], &wrong)?;
    Ok(json!({"roles": roles, "why": data.get("why").and_then(Value::as_str).unwrap_or("")}))
}

/// The agents an answer names, checked against what is installed. One named like an agent in `keep` keeps that
/// agent's own settings (level, rules, folder…) under its new kind, agent, job, model and effort, and its brief while
/// its job stays the same.
pub(super) fn answer_roles(
    raw: &[Value],
    have: &[String],
    models: &Value,
    keep: &[Value],
    wrong: &dyn Fn(String) -> NewTeamError,
) -> Result<Vec<Value>, NewTeamError> {
    let planner = raw.iter().find(|r| r["kind"] == "planner").and_then(|r| r["name"].as_str());
    let mut roles = vec![];
    for r in raw {
        let kind = r["kind"].as_str().unwrap_or("");
        let checkout = kind_checkout(kind).ok_or_else(|| wrong(format!("unknown role kind '{kind}'.")))?;
        let agent = r["agent"].as_str().unwrap_or("");
        if !have.iter().any(|i| i == agent) {
            return Err(wrong(format!("it chose {agent}, which is not installed.")));
        }
        // the suggested model and effort if this machine can run them; anything else is Default, which always runs
        let cli = &models[agent];
        let chosen = cli["models"].as_array().into_iter().flatten().find(|m| m["id"] == r["model"]);
        let allowed = chosen.map_or(&cli["efforts"], |c| &c["efforts"]);
        let effort = r["effort"].as_str().filter(|e| allowed.as_array().is_some_and(|a| a.iter().any(|x| x == e)));
        let name = r["name"].as_str().unwrap_or("");
        let job = r["job"].as_str().unwrap_or("");
        let mut role = keep
            .iter()
            .find(|k| k["name"] == name)
            .cloned()
            .unwrap_or_else(|| json!({"name": name, "brief": kind_brief(kind)}));
        if role["job"].as_str().is_some_and(|was| was != job) {
            // row 50: the old brief can hold the old job's first task; the new job starts from its kind's brief
            role["brief"] = json!(kind_brief(kind));
        }
        for (k, v) in [
            ("agent", json!(agent)),
            ("kind", json!(kind)),
            ("job", json!(job)),
            ("checkout", json!(checkout)),
            ("parent", if kind == "planner" { Value::Null } else { json!(planner) }),
            ("model", json!(chosen.map(|c| c["id"].clone()))),
            ("effort", json!(effort)),
        ] {
            role[k] = v;
        }
        roles.push(role);
    }
    Ok(roles)
}

/// Change the team in your own words (5c): the person's own agent, read-only in the project, rewrites the draft's
/// agents, or asks up to two questions back when the words leave it unclear. Nothing is saved.
/// `agent`: "claude" or "codex", the agent that makes the change; `None` asks the first one installed.
pub fn edit_draft(
    project: &str,
    task: &str,
    roles: &[Value],
    words: &str,
    agent: Option<&str>,
) -> Result<Value, NewTeamError> {
    let words = words.trim();
    if words.is_empty() {
        return Err(NewTeamError::new("suggest", "Say how the team should change first."));
    }
    let (have, models) = (crate::ask::installed(), model_options());
    let now: Vec<Value> = roles
        .iter()
        .map(|r| json!({"name": r["name"], "kind": r["kind"], "agent": r["agent"], "job": r["job"], "model": r["model"], "effort": r["effort"]}))
        .collect();
    let kinds: Vec<String> = KIND_JOBS.iter().map(|(k, v)| format!("- {k}: {v}")).collect();
    let prompt = format!(
        "An agent team for the code in this folder is being set up. Change it as the person asks; keep everything \
         they didn't ask to change, names included.\n\nThe task: {}\n\nThe team now:\n{}\n\nRole kinds you can use:\n{}\n\n\
         Use 1 to {MAX_ROLES} agents, or the exact number the person asks for when it is more. Each agent is one of \
         these, the ones installed: {}. Models on this machine:\n{}\n\n\
         What the person asks, between triple quotes:\n\"\"\"\n{}\n\"\"\"\n\n\
         If it is too unclear to act on, ask at most two short questions instead. Reply with only one JSON object: \
         {{\"roles\": [{{\"name\": \"...\", \"kind\": \"...\", \"agent\": \"...\", \"job\": \"one short line\", \
         \"model\": \"...\", \"effort\": \"...\"}}], \"why\": \"one sentence\", \"questions\": []}}",
        if task.trim().is_empty() { "(none yet)" } else { task.trim() },
        Value::Array(now),
        kinds.join("\n"),
        have.join(", "),
        models_text(&have, &models),
        words.chars().take(1000).collect::<String>()
    );
    let pre = "Couldn't change the team: ";
    let wrong = |m: String| NewTeamError::new("suggest", format!("{pre}{m}"));
    let text = crate::ask::ask_agent_as(agent, &prompt, project, SUGGEST_S, Some("3 minutes"), false)
        .map_err(|e| ask_error(e, pre))?;
    let data = crate::ask::first_json(&text).ok_or_else(|| wrong("the answer wasn't a team.".into()))?;
    let questions: Vec<Value> = data["questions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|q| q.as_str().is_some_and(|q| !q.trim().is_empty()))
        .take(2)
        .cloned()
        .collect();
    let raw = data["roles"].as_array().cloned().unwrap_or_default();
    let roles = match (raw.len(), questions.is_empty()) {
        (0, false) => roles.to_vec(), // only questions: the team stays as it is
        (0, true) => return Err(wrong("no agents in the answer.".into())),
        (n, _) if n > MAX_ROLES => return Err(wrong(too_many())),
        _ => answer_roles(&raw, &have, &models, roles, &wrong)?,
    };
    Ok(json!({"roles": roles, "why": data["why"].as_str().unwrap_or(""), "questions": questions}))
}

/// Improve this brief: the person's own Claude Code (else Codex), read-only in the project, rewrites it. Nothing is
/// saved: the editor shows the result and the person keeps or undoes it.
pub fn improve_brief(project: &str, role: &Value) -> Result<Value, NewTeamError> {
    let kind = str_of(role, "kind").filter(|k| kind_checkout(k).is_some());
    let mut lines = vec![
        kind.map_or_else(|| "Role: custom.".to_string(), |k| format!("Role: {k} ({}).", kind_job(k))),
        format!(
            "Its job in one line: {}",
            str_of(role, "job").filter(|j| !j.is_empty()).unwrap_or("(not written yet)")
        ),
    ];
    let owns: Vec<&str> = role["owns"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    if !owns.is_empty() {
        lines.push(format!("Files only it edits: {}", owns.join(", ")));
    }
    if let Some(p) = str_of(role, "parent").filter(|p| !p.is_empty()) {
        lines.push(format!("It reports to the agent named {p}."));
    }
    let prompt = format!(
        "Improve the brief below for one AI coding agent in a team working on the code in this folder. Read enough of \
         the project to make it concrete: name the real files, commands and checks. Keep it short: one line on what it \
         does, then a few bullet points. Keep every instruction the person wrote unless it is wrong for this project. \
         Leave out reporting format, stop rules and handoff format: they are added automatically.\n\n{}\n\n\
         The current brief, between triple quotes:\n\"\"\"\n{}\n\"\"\"\n\nReply with only one JSON object: {{\"brief\": \"...\"}}",
        lines.join("\n"),
        str_of(role, "brief").unwrap_or("").trim()
    );
    let pre = "Couldn't improve the brief: ";
    let text = ask(&prompt, project, "3 minutes").map_err(|e| ask_error(e, pre))?;
    let got = crate::ask::first_json(&text)
        .and_then(|d| d.get("brief")?.as_str().map(String::from))
        .filter(|b| !b.trim().is_empty() && b.chars().count() <= 6000);
    got.map(|b| json!({"brief": format!("{}\n", b.trim())}))
        .ok_or_else(|| NewTeamError::new("suggest", format!("{pre}the answer wasn't a brief.")))
}

/// Add a rule: plain words to a rule on the program run, for the person to see before Add. Nothing is saved.
pub fn rule_draft(project: &str, words: &str) -> Result<Value, NewTeamError> {
    let words = words.trim();
    if words.is_empty() {
        return Err(NewTeamError::new("suggest", "Write the rule in a few words first."));
    }
    let clipped: String = words.chars().take(300).collect();
    let prompt = format!(
        "A person is setting what one AI coding agent may run in the project in this folder. They wrote a rule in\n\
         plain words, quoted below between triple quotes. Turn it into one rule on the program the agent runs.\n\n\
         \"\"\"\n{clipped}\n\"\"\"\n\n\
         A rule is the program and, if needed, its first few arguments, matched as a prefix of the command run: [\"npm\",\n\
         \"publish\"] matches \"npm publish --tag next\". If the words name something in this project (a script, a launcher, a\n\
         tool), read the project to find the exact path or command, such as [\"build/cloud/run.sh\"]. Words only: no spaces\n\
         inside a word, no wildcards, no shell symbols.\n\n\
         Reply with only one JSON object: {{\"decision\": \"block\" or \"allow\", \"program\": [\"...\", \"...\"]}}\n\
         If the words don't describe running a program, reply {{\"unclear\": \"one short sentence saying why\"}}"
    );
    let pre = "Couldn't turn that into a rule: ";
    let text =
        crate::ask::ask_agent(&prompt, project, 120.0, Some("2 minutes"), false).map_err(|e| ask_error(e, pre))?;
    let data = crate::ask::first_json(&text).unwrap_or_default();
    if let Some(u) = data.get("unclear").and_then(Value::as_str) {
        return Err(NewTeamError::new("suggest", format!("{pre}{u}")));
    }
    let program = d2::check_rule(data.get("decision"), data.get("program"))
        .map_err(|e| NewTeamError::new("suggest", format!("{pre}{e}")))?;
    Ok(json!({"decision": data["decision"], "program": program, "words": words}))
}
