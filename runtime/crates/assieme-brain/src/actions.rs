//! Step 18a: the brain's actions, described for assistants (Claude Code, Codex, the Claude app), so a session can do
//! what the app does. `assistant.actions` lists them and `assistant.do` runs one; the MCP server asks first when one
//! changes something.
use crate::prelude::*;
use crate::server::{By, Call, Handler};
use serde_json::json;

/// One action an assistant may run (step 18a).
pub struct Action {
    pub description: &'static str,
    pub params: Vec<(&'static str, &'static str)>,
    /// Off unless given.
    pub changes: bool,
}

/// (name, description, params, whether it changes something). The brain serves actions that are neither here nor
/// among the app-only ones (`mcp.*`, `assistants.*` and a few more) only by mistake.
#[rustfmt::skip]
#[allow(clippy::type_complexity)]
const TABLE: &[(&str, &str, &[(&str, &str)], bool)] = &[
    ("teams.list", "Lists the teams running now and the saved ones that have stopped.", &[], false),
    ("team.view", "Shows a team: its agents, their states and what needs the person.", &[("team", "team name")], false),
    ("team.map", "Shows who wakes whom in a team, with the wake-ups between agents.", &[("team", "team name")], false),
    ("team.presets", "Lists the team presets New team offers.", &[], false),
    ("rules.lines", "Shows the lines on how it works that Assieme writes for each agent, before the person's own changes.", &[("team", "name of a saved team")], false),
    ("project.check", "Checks a project folder before starting a team in it.", &[("path", "full path of the folder")], false),
    ("team.suggest", "Suggests a team for a project, with sizes, a reviewer and a budget.", &[("project", "full path"), ("size", "small, feature or large"), ("review", "every for every change, or end for the end result"), ("budget", "lean or fast"), ("task", "optional: what the team works on; then size may be empty")], false),
    ("team.start", "Starts a team: its agents, each in its own terminal and branch.", &[("project", "full path"), ("task", "what the team works on"), ("roles", "list of roles as in New team"), ("practices", "{} for none; steward and research-pairs set to true add agents for bigger teams"), ("name", "optional team name")], true),
    ("team.start_again", "Starts a stopped team again with its saved agents and its task.", &[("team", "team name"), ("task", "optional new task")], true),
    ("team.bring_back", "Brings back a team that was stopped, or cut off by a Mac restart or a quit: each agent returns to its own conversation. With a role, only that agent.", &[("team", "team name"), ("role", "optional agent name in the team")], true),
    ("team.switch_back", "Puts the copy of an agent that could not return back on the agent's own branch, with its uncommitted edits, and returns the agent to its conversation. Commits on the other branch stay there.", &[("team", "team name"), ("role", "agent name in the team")], true),
    ("agent.start_fresh", "Starts an agent that could not return in a new conversation, in its own copy with its changes.", &[("team", "team name"), ("role", "agent name in the team")], true),
    ("team.leave_stopped", "Leaves a team that was cut off, or one of its agents, stopped. Its conversations, copies and changes stay, and it can still be brought back.", &[("team", "team name"), ("role", "optional agent name in the team")], true),
    ("teams.recent", "Lists saved teams that have stopped, last first, with their last run and whether they can be brought back.", &[], false),
    ("teams.clear_recent", "Clears the Recent teams list. The teams, their copies and their changes stay.", &[], true),
    ("team.timeline", "Shows when each agent of a team was busy today, and who is waiting now.", &[("team", "team name")], false),
    ("held.send_now", "Sends the notes held for an agent now instead of with its next turn.", &[("team", "team name"), ("role", "agent name in the team")], true),
    ("team.stop", "Stops every agent of a team. Their branches and files stay.", &[("team", "team name")], true),
    ("team.add_agent", "Adds an agent to a running team.", &[("team", "team name"), ("role", "the role, as in New team"), ("task", "optional first task")], true),
    ("team.allow_script", "Allows one setup, run or archive script a team brought over may run.", &[("team", "team name"), ("which", "setup, run or archive"), ("line", "the exact command line")], true),
    ("team.run_found", "Lets Assieme apply automatic fixes on a team found in herdr, or takes that back.", &[("team", "team name"), ("on", "true or false")], true),
    ("team.band", "Shows the instrument each agent plays.", &[("team", "team name")], false),
    ("team.improve", "Checks a running team and lists improvements to its setup.", &[("team", "team name")], false),
    ("team.edit_draft", "Changes a draft team as you describe it, or asks up to two questions back. Nothing is saved.", &[("project", "full path"), ("task", "the team's task"), ("roles", "the draft's roles"), ("words", "the change in plain words"), ("agent", "optional: claude or codex makes the change")], false),
    ("board.for_project", "Lists open cards earlier teams left in a project, to start a new team on.", &[("project", "full path")], false),
    ("team.improve_brief", "Drafts a better brief for one role.", &[("project", "full path"), ("role", "the role")], false),
    ("team.rule_draft", "Turns plain words into a permission rule for a team.", &[("project", "full path"), ("words", "the rule in plain words")], false),
    ("groups.set", "Saves how a large team groups its agents on the map.", &[("groups", "groups by team")], true),
    ("agent.detail", "Shows one agent: what is wrong, how full its memory is and who wakes it.", &[("team", "team name"), ("role", "agent name in the team")], false),
    ("agent.remove", "Removes an agent from the team and stops it. Its branch and files stay.", &[("team", "team name"), ("role", "agent name in the team")], true),
    ("team.move_kind", "Moves the remaining work of a team's agents of one kind to Claude Code: each carries on in its own copy.", &[("team", "team name"), ("from", "agent kind, such as codex")], true),
    ("agent.restart", "Restarts an agent with its saved choice. Whatever it is doing stops.", &[("team", "team name"), ("role", "agent name in the team")], true),
    ("queue.start_now", "Starts the full tests or build an agent waits to run, beside the ones that run now.", &[("team", "team name"), ("role", "agent name in the team")], true),
    ("agent.stop", "Stops one agent. Its conversation, copy and changes stay, ready to review; team.bring_back returns it.", &[("team", "team name"), ("role", "agent name in the team")], true),
    ("fix.stop", "Stops Assieme's fix on one agent; the agent is left as it is.", &[("team", "team name"), ("role", "agent name in the team")], true),
    ("agent.hint", "Gives a paused or stuck agent a hint in your words and lets it carry on.", &[("team", "team name"), ("role", "agent name in the team"), ("text", "the hint")], true),
    ("agent.bring_in", "Brings an agent started outside Assieme in: a new agent in its own copy with the same conversation and unsaved edits.", &[("name", "the agent's name as teams.list shows it"), ("stop_old", "true stops the old session once the new agent runs; otherwise it keeps running")], true),
    ("agent.work", "Shows what an agent works on and, once it finished, its summary.", &[("team", "team name"), ("role", "agent name in the team")], false),
    ("agent.log_screen", "Shows the last of what an agent started outside Assieme said and did, from its log.", &[("address", "the agent's address in team.map, log: and its name")], false),
    ("agent.tools", "Lists the skills and MCP servers an agent has on and off.", &[("team", "team name"), ("role", "agent name in the team")], false),
    ("agent.set_tools", "Turns an agent’s skills and MCP servers on or off.", &[("team", "team name"), ("role", "agent name in the team"), ("tools_off", "list of ids turned off"), ("tools_new", "true to add newly installed ones")], true),
    ("agent.set_role", "Changes the settings of one agent. A running agent gets them at its next task, never in the middle of one; another coding agent starts a new conversation in the same copy.", &[("team", "team name"), ("role", "agent name in the team"), ("brief", "optional, its instructions"), ("lines", "optional, the person's changes to the lines Assieme writes on how it works: {changed: {rule id: text, empty to leave it out}, added: [text]}"), ("level", "optional, safe, read-only, trusted or full"), ("rules", "optional, list of {decision, program, words}"), ("agent", "optional, agent kind, such as codex"), ("model", "optional model name"), ("effort", "optional thinking effort"), ("tools_off", "optional, list of ids turned off"), ("tools_new", "optional, true to add newly installed ones"), ("musician", "optional, the instrument's name, such as harp")], true),
    ("agent.set_musician", "Changes the instrument an agent plays. Only its look changes.", &[("team", "team name"), ("role", "agent name in the team"), ("musician", "the instrument's name, such as harp")], true),
    ("tools.find", "Lists the skills and MCP servers installed for a kind of agent.", &[("kind", "agent kind"), ("project", "optional full path"), ("own_copy", "optional, true or false")], false),
    ("tools.suggest", "Suggests which skills and MCP servers a role needs.", &[("role_kind", "planner, builder, reviewer or tester"), ("kind", "agent kind"), ("project", "optional full path"), ("own_copy", "optional, true or false")], false),
    ("review.waiting", "Lists the agents whose work is ready to review.", &[], false),
    ("review.get", "Shows an agent’s changes and its checks: tests, conflicts with the branch it started from, files touched.", &[("team", "team name"), ("role", "agent name in the team")], false),
    ("review.merge", "Merges an agent’s work into the branch it started from.", &[("team", "team name"), ("role", "agent name in the team"), ("tip", "the commit shown by review.get"), ("force", "optional, true to merge despite failing checks"), ("commit_edits", "optional, exactly the files review.folder_edits lists, to commit the person's own uncommitted edits in them first")], true),
    ("review.merge_step", "Shows where a merge that commits the person's own edits first is: checks (the project's own commit checks run), commit or merge, and for how many seconds. Null when none runs.", &[("team", "team name"), ("role", "agent name in the team")], false),
    ("review.merge_stop", "Stops a merge before it has committed the person's own edits: their edits stay uncommitted and the agent's work unmerged. Refused after the commit.", &[("team", "team name"), ("role", "agent name in the team")], true),
    ("review.folder_edits", "Lists the person's uncommitted edits in the project folder that a merge waits for, which of them git ignores (a merge is refused until those are moved), and the lines the agent changed too.", &[("team", "team name"), ("role", "agent name in the team")], false),
    ("review.ask", "Sends an agent a request for changes to its work.", &[("team", "team name"), ("role", "agent name in the team"), ("text", "what to change"), ("conflicts", "optional, true instead of text to have it resolve its conflicts with the branch it started from"), ("mine", "optional, true with conflicts to have it resolve the ones with the person's own uncommitted edits")], true),
    ("review.discard", "Throws away an agent’s work on its branch; Undo in Activity brings it back for a day.", &[("team", "team name"), ("role", "agent name in the team"), ("tip", "the commit shown by review.get")], true),
    ("review.note", "Acts on a reviewer’s note: asks the builder to fix it, or ignores it.", &[("team", "team name"), ("role", "agent name in the team"), ("note", "note id"), ("action", "fix or ignore")], true),
    ("review.pull_request", "Opens a pull request for an agent’s work.", &[("team", "team name"), ("role", "agent name in the team"), ("tip", "the commit shown by review.get"), ("include_saved", "optional, true once the person agreed to publish the uncommitted edits they saved for the team")], true),
    ("review.undo", "Undoes a merge made in the last day.", &[("id", "the merge id")], true),
    ("review.remove", "Starts an agent that removes a merge which can no longer be undone, in its own copy. Its work is reviewed and merged like any other.", &[("id", "the merge's id in activity.list")], true),
    ("board.get", "Shows a team’s task board: to do, doing, review and done.", &[("team", "team name")], false),
    ("board.add", "Adds a card to a team’s board.", &[("team", "team name"), ("title", "the task"), ("role", "optional agent to give it to"), ("note", "optional notes"), ("finding", "optional number of the finding this task fixes")], true),
    ("board.move", "Moves a card to another column.", &[("team", "team name"), ("id", "card id"), ("status", "todo, doing, review or done")], true),
    ("board.remove", "Removes a card from a team’s board.", &[("team", "team name"), ("id", "card id")], true),
    ("board.assign", "Gives a card to an agent, which is told; no role takes it back.", &[("team", "team name"), ("id", "card id"), ("role", "optional agent name")], true),
    ("board.edit", "Changes a card's title or notes.", &[("team", "team name"), ("id", "card id"), ("title", "optional new title"), ("note", "optional new notes")], true),
    ("board.undo", "Undoes your last change to a card, a removal included.", &[("team", "team name"), ("id", "card id")], true),
    ("findings.list", "Shows what a team’s agents found, each with its checks, its task and whether it is fixed.", &[("team", "team name")], false),
    ("findings.ignore", "Sets a finding aside, or takes that back.", &[("team", "team name"), ("id", "the finding’s number"), ("on", "false takes it back")], true),
    ("findings.step", "Shows the command an agent ran before it checked a finding.", &[("team", "team name"), ("id", "the finding’s number"), ("check", "the check’s place in the finding’s checks, from 0")], false),
    ("review.conflicts", "Shows what an agent's work conflicts with in main.", &[("team", "team name"), ("role", "agent name in the team")], false),
    ("review.compare", "Compares an agent's work with another agent's in the files both changed.", &[("team", "team name"), ("role", "agent name in the team"), ("other", "the other agent")], false),
    ("review.show_line", "Opens a file of the project folder at a line in the person's editor.", &[("team", "team name"), ("path", "file in the project"), ("line", "line number")], false),
    ("review.commit_unsaved", "Commits what a stopped agent left uncommitted in its copy.", &[("team", "team name"), ("role", "agent name in the team"), ("tip", "the commit shown by review.get")], true),
    ("review.unsaved", "Shows the changes an agent has not committed yet.", &[("team", "team name"), ("role", "agent name in the team")], false),
    ("app.open", "Shows Assieme's window, on an agent, its review, Settings or New team.", &[("team", "optional team name"), ("role", "optional agent name in the team"), ("view", "optional: terminals, review, settings or new_team")], true),
    ("app.quit", "Quits Assieme as Stop agents and quit does: its agents on this Mac and its background service stop, and their work stays in their copies.", &[("stops", "every agent it stops, as team/agent")], true),
    ("service.status", "Shows the state of Assieme's background service and the end of its log.", &[], false),
    ("service.restart", "Restarts Assieme's background service. Agents keep running.", &[], true),
    ("review.test_command", "Shows the team's test command, or the one its agents ran most today.", &[("team", "team name")], false),
    ("review.set_test_command", "Sets the command Assieme runs to test this team's work.", &[("team", "team name"), ("command", "one command, such as just check")], true),
    ("review.run_tests", "Runs this test command on the team's machine, on the agent's last commit, combined with the branch it merges into. review.get shows the result.", &[("team", "team name"), ("role", "agent name in the team"), ("command", "the test command, such as cd app && npm test")], true),
    ("reviewer.headline", "Shows in short what was tested on an agent's last commit, and in `unchecked` what Assieme could not check.", &[("team", "team name"), ("role", "agent name in the team")], false),
    ("reviewer.note", "Compares what an agent did and said with its recorded steps and git: tests after its last edit, files no step edited, tests switched off, and claims without a step. If the person chose a model for claim checks, it is asked once per commit, within its daily limit.", &[("team", "team name"), ("role", "agent name in the team"), ("tip", "the commit shown by review.get")], false),
    ("reviewer.step", "Shows one step that reviewer.note cites: the command and the end of its output, or the agent's message.", &[("team", "team name"), ("role", "agent name in the team"), ("tip", "the commit shown by review.get"), ("row", "the row reviewer.note gives")], false),
    ("reviewer.sources", "Lists the models that can check an agent's work before review.", &[], false),
    ("reviewer.status", "Shows which model checks reviews, and whether it answers.", &[], false),
    ("reviewer.choose", "Chooses the model that checks reviews. A computer on the network is paired in Settings first.", &[("source", "one from reviewer.sources, or {\"kind\": \"none\"}")], true),
    ("budget.warn_at", "Tells you when a team reaches a share of its daily limit or of a plan its agents use.", &[("team", "team name"), ("percent", "1 to 100, or null for off")], true),
    ("budget.allow_more", "Allows more tokens for today only; a pause at that limit carries on.", &[("team", "team name"), ("scope", "* for the team or an agent name"), ("tokens", "how many more")], true),
    ("brief.get", "Shows a team’s shared brief: goal, decisions and rules.", &[("team", "team name")], false),
    ("brief.save", "Changes a team’s shared brief.", &[("team", "team name"), ("goal", "optional new goal"), ("rules", "optional list of rules")], true),
    ("brief.remove", "Removes one decision from a team’s shared brief.", &[("team", "team name"), ("id", "decision id")], true),
    ("brief.answer", "Changes the answer of one decision in a team’s shared brief.", &[("team", "team name"), ("id", "decision id"), ("answer", "the new answer")], true),
    ("budget.set", "Sets a team’s daily spend limits.", &[("team", "team name"), ("limits", "tokens a day for each agent name, and for the team under *"), ("at_limit", "optional, pause or tell")], true),
    ("tip.apply", "Applies a suggested fix to a team.", &[("team", "team name"), ("tip", "tip id")], true),
    ("quiet.pairs", "Lists the pairs of agents whose routine notes wait until the receiver is free.", &[("team", "optional team name")], false),
    ("quiet.set", "Holds or stops holding routine notes between two agents.", &[("from_cwd", "sender folder"), ("to_cwd", "receiver folder"), ("label", "optional"), ("on", "optional, true or false")], true),
    ("activity.list", "Lists what Assieme did, with its reason, newest first.", &[("team", "optional team name")], false),
    ("activity.undo", "Undoes an action from Activity, where it can be undone.", &[("id", "activity id")], true),
    ("logs.clear", "Deletes what agents reported to Assieme as they worked. It can’t be undone.", &[], true),
    ("settings.get", "Shows Assieme’s settings.", &[], false),
    ("settings.set", "Changes one Assieme setting.", &[("key", "setting name, for example notify.needs_you, or lines.builder for the person's own lines of a role"), ("value", "its new value")], true),
    ("notifications.pause", "Pauses Assieme’s Mac notifications for one hour.", &[], true),
    ("notifications.resume", "Turns Assieme’s Mac notifications back on.", &[], true),
    ("schedule.list", "Lists scheduled runs.", &[("teams", "optional, true to include their teams")], false),
    ("schedule.save", "Creates or changes a scheduled run.", &[("name", "run name"), ("project", "full path"), ("preset", "preset name"), ("task", "what to do"), ("every", "when it runs"), ("id", "optional, to change an existing run")], true),
    ("schedule.pause", "Pauses or resumes a scheduled run.", &[("id", "run id"), ("paused", "optional, true or false")], true),
    ("schedule.seen", "Marks the scheduled runs that didn’t start as seen.", &[], true),
    ("schedule.run_now", "Starts a scheduled run now.", &[("id", "run id")], true),
    ("schedule.stop", "Stops a scheduled run that is going.", &[("id", "run id")], true),
    ("schedule.remove", "Deletes a scheduled run.", &[("id", "run id")], true),
    ("preview.list", "Lists the live previews running.", &[], false),
    ("preview.start", "Starts an agent’s dev server, to see its changes.", &[("team", "team name"), ("role", "agent name in the team"), ("command", "optional command"), ("install", "optional, true to install first"), ("confirm", "optional")], true),
    ("preview.stop", "Stops an agent’s live preview.", &[("team", "team name"), ("role", "agent name in the team")], true),
    ("bringover.find", "Finds teams from other agent tools in a folder.", &[("folder", "optional full path")], false),
    ("bringover.workspaces", "Lists the workspaces of a team found in another tool.", &[("id", "id from bringover.find")], false),
    ("bringover.import", "Turns a team from another tool into a New team draft.", &[("id", "id from bringover.find"), ("ticked", "optional list")], true),
    ("herdr.find", "Finds herdr teams and launch scripts on this Mac.", &[], false),
    ("herdr.import", "Turns a herdr team into a New team draft.", &[("source", "what herdr.find returned")], true),
    ("remote.machines", "Lists the machines Assieme is set up on.", &[], false),
    ("remote.hosts", "Lists the SSH hosts this Mac knows.", &[], false),
    ("remote.check", "Checks that a machine is reachable and ready.", &[("machine", "machine name")], false),
    ("remote.test", "Tests an SSH connection and adds the machine to Assieme. A machine whose SSH key is new to this Mac is trusted by the person, in the app under Connect a machine.", &[("target", "SSH host or user@address")], true),
    ("remote.connect", "Connects to a machine Assieme is set up on.", &[("machine", "machine name")], true),
    ("remote.setup", "Sets Assieme up on a machine over SSH.", &[("target", "SSH host or user@address")], true),
    ("remote.forget", "Removes a machine from Assieme. Its files stay.", &[("machine", "machine name")], true),
    ("remote.repos", "Lists the git projects in the home folder.", &[], false),
    ("setup.status", "Shows which agents are installed and signed in on this Mac.", &[], false),
    ("setup.commands", "Lists the install and sign-in commands for each kind of agent.", &[], false),
    ("setup.folder_preview", "Shows what turning a folder into a project would create.", &[("project", "full path")], false),
    ("setup.folder_save", "Saves a folder's unsaved files for a team, turning it into a git project first if it isn't one. The person's branch and files stay as they are.", &[("project", "full path"), ("without", "optional list of files to leave out"), ("leave_out", "true leaves every unsaved file out: agents start from the last saved version")], true),
    ("setup.folder_create", "Creates a new project folder.", &[("path", "full path")], true),
    ("container.status", "Shows whether an agent kind’s container is built.", &[("agent", "agent kind")], false),
    ("container.build", "Builds the container an agent kind runs in.", &[("agent", "agent kind")], true),
];

/// Every action an assistant may run, by name.
pub static CATALOGUE: LazyLock<BTreeMap<&'static str, Action>> = LazyLock::new(|| {
    TABLE
        .iter()
        .map(|&(name, description, params, changes)| (name, Action { description, params: params.to_vec(), changes }))
        .collect()
});

/// The changes an assistant makes without asking the person: a hint, cards on a team's board, and findings
/// set aside. A new change asks.
pub const FREE: &[&str] = &[
    "agent.hint",
    "board.add",
    "board.move",
    "board.remove",
    "board.assign",
    "board.edit",
    "board.undo",
    "findings.ignore",
    "app.open",
];

/// Whether this action needs the person's yes.
pub fn asks(name: &str) -> bool {
    CATALOGUE.get(name).is_some_and(|a| a.changes) && !FREE.contains(&name)
}

// Set in the server entry of the plugin, the Claude app extension and the Codex plugin: the client asks before each
// change tool, so its own prompt is the person's yes. Here so the brain needn't load the SDK.
pub const CLIENT_ASKS: &str = "ASSIEME_CLIENT_ASKS";

/// The actions an assistant may use, optionally only those whose name or description holds `filter`.
fn listing(filter: &str) -> Value {
    let f = filter.to_lowercase();
    CATALOGUE.iter().filter(|(n, a)| n.contains(&f) || a.description.to_lowercase().contains(&f)).map(|(n, a)| {
        json!({"name": n, "description": a.description, "params": a.params.iter().copied().collect::<BTreeMap<_, _>>(), "changes": a.changes, "asks": asks(n)})
    }).collect()
}

/// The reads that show text from a terminal. Only these are scrubbed: a brief or a draft the assistant reads and saves
/// back must stay exact.
const FROM_TERMINALS: [&str; 4] = ["team.view", "team.map", "agent.detail", "agent.log_screen"];

/// Carry out one catalogued action through the brain's own handler. Any failure comes back as its plain message.
fn run(table: &Methods, name: &str, params: &Value, call: &Call) -> Result<Value, BrainError> {
    let Some(action) = CATALOGUE.get(name).filter(|_| table.names().contains(&name)) else {
        return Err(BrainError::new(format!("No action named {name}. app_actions lists them.")));
    };
    if params.as_object().is_some_and(|p| p.keys().any(|k| !action.params.iter().any(|(n, _)| n == k))) {
        let names: Vec<&str> = action.params.iter().map(|p| p.0).collect();
        return Err(BrainError::new(format!(
            "{name} takes: {}.",
            if names.is_empty() { "nothing".into() } else { names.join(", ") }
        )));
    }
    let by = if call.by == By::Assistant { "assistant" } else { "you" };
    let request = json!({"jsonrpc": "2.0", "id": 0, "method": name, "params": params, "by": by});
    let reply = table.reply_trusted(request.to_string().as_bytes());
    match reply["error"]["message"].as_str() {
        Some(message) => Err(BrainError::new(message)),
        None if call.by == By::Assistant && FROM_TERMINALS.contains(&name) => {
            Ok(crate::ladder::window::scrubbed(&reply["result"]))
        }
        None => Ok(reply["result"].clone()),
    }
}

/// `assistant.actions` and `assistant.do`, routed through `table`.
pub fn handlers(table: Arc<Methods>) -> Handlers {
    vec![
        (
            "assistant.actions",
            Box::new(|p: Value, _: &Call| Ok(listing(p["filter"].as_str().unwrap_or("")))) as Handler,
        ),
        (
            "assistant.do",
            Box::new(move |p: Value, call: &Call| run(&table, p["name"].as_str().unwrap_or(""), &p["params"], call)),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Row 95: terminal text loses its secrets, a brief stays as it was written.
    #[test]
    fn only_terminal_text_is_scrubbed_for_the_assistant() {
        let mut table = Methods::default();
        for name in ["team.view", "brief.get"] {
            table.insert(name, Box::new(|_, _| Ok(json!({"text": "password: hunter2222"}))));
        }
        let call = Call { by: By::Assistant };
        let read = |name: &str| run(&table, name, &json!({"team": "t"}), &call).unwrap()["text"].clone();
        assert_eq!(
            (read("team.view"), read("brief.get")),
            (json!("password: <secret>"), json!("password: hunter2222"))
        );
    }

    #[test]
    fn every_free_action_is_a_known_change() {
        for name in FREE {
            assert!(CATALOGUE.get(name).is_some_and(|a| a.changes), "{name}");
            assert!(!asks(name), "{name}");
        }
        for name in ["review.merge", "review.ask", "preview.start", "held.send_now"] {
            assert!(asks(name), "{name}");
        }
        assert!(!asks("teams.list"));
        let row = &listing("board.move")[0];
        assert_eq!((&row["name"], &row["asks"]), (&json!("board.move"), &json!(false)));
    }

    #[test]
    fn the_new_actions_ask() {
        for name in ["review.set_test_command", "review.run_tests", "reviewer.choose", "logs.clear"] {
            assert!(asks(name), "{name}");
        }
        for name in ["review.test_command", "reviewer.sources", "reviewer.status", "reviewer.note", "reviewer.step"] {
            assert!(CATALOGUE.get(name).is_some_and(|a| !a.changes), "{name}");
        }
    }

    #[test]
    fn assistant_cannot_pass_run_tests() {
        let mut table = Methods::default();
        table.insert("review.get", Box::new(|_, _| Ok(json!(null))));
        let call = Call { by: By::Assistant };
        let e = run(&table, "review.get", &json!({"team": "t", "role": "r", "run_tests": true}), &call).unwrap_err();
        assert_eq!(e.message, "review.get takes: team, role.");
    }
}
