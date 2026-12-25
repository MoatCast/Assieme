---
title: Choose a team and coding agents
description: Pick how many agents suit the task, which coding agent each one uses, and what each may do.
---

Start with the smallest team that suits the task. Every agent uses your plan, so a team of four can use your limits
about four times as fast as one agent.

| Your task | Team |
|---|---|
| A small fix, or a question about the code | **One agent** |
| Most changes: a feature, a bug fix, new tests | **Builder and reviewer** |
| Work that splits into separate parts | **Full team** |

Assieme suggests **Builder and reviewer** for the first team in a project. If your last team was in the same project,
the page starts with that team instead. To choose another, click **Choose a different team** on the team page.

## The ready-made teams

- **One agent.** A builder does the whole task.
- **Builder and reviewer.** The builder writes the change. The reviewer reads it and reports problems, but cannot edit.
- **Full team.** A planner splits the work and hands it to three builders. A reviewer reads their changes, and a tester
  writes tests and runs the full suite. That is six agents.

In the project of your most recent team, the page also offers **Same as last time**.

**Help me choose** asks your own Claude Code or Codex to read the task and suggest a team. This uses a small part of
your plan.

## When to add an agent

Add an agent when it has work it can do at the same time as the others. Two checks help:

- **Will two builders edit the same files?** Use one builder. Their changes would conflict when you merge.
- **Does the work split into parts that do not depend on each other?** If not, a planner adds cost without saving time.

With four agents or more, Assieme offers **Add a steward**. A steward [answers the other agents' routine
questions](./answer-agents.md#let-a-steward-answer-routine-questions), so fewer of them reach you.

## Choose the coding agents

Assieme runs six coding agents. **If you are not sure, use Claude Code or Codex.** Assieme can spot when they are stuck
and check what they say they did. It cannot do that for the others.

If you have both, use one to build and the other to review: a coding agent from another company catches different
mistakes, and the work is spread over two plans. Assieme offers this as **Use Codex for the reviewer**.

### Coding agents compared

All six get their own terminal, their own copy of the project and the same three permission levels. The rest depends on
how much each one tells Assieme about its work.

| | Claude Code | Codex | Gemini CLI | OpenCode | Grok Build | Antigravity |
|---|---|---|---|---|---|---|
| Live terminal, questions and messages | Yes | Yes | Yes | Yes | Yes | Yes |
| Review, tests and merge | Yes | Yes | Yes | Yes | Yes | Yes |
| Runs most commands without asking you | Yes | Yes | No | No | No | No |
| [Spots and fixes a stuck agent](./stuck-agents.md) | Yes | Yes | No | No | No | No |
| [Checks what the agent says it did](./how-it-checks-claims.md) | Yes | Yes | No | No | No | No |
| Returns to its conversation after a restart | Yes | Yes | No | No | Yes | No |
| Warns you when your plan is nearly used up | Yes | Yes | No | No | No | No |
| Counts tokens for a [daily limit](./limits-and-schedules.md) | Yes | Yes | Yes | Yes | Yes | Yes |
| Choose the model and effort | Yes | Yes | No | No | No | No |
| Choose its tools | Yes | Yes | Yes | No | Some | No |
| Runs in a [container](./permissions-and-privacy.md#run-an-agent-in-a-container) | Yes | Yes | Yes | Yes | Yes | No |

For Grok Build, returning to its conversation and counting tokens need Grok Build 2. The older Cursor CLI does neither, and
an agent in a container uses the Cursor CLI.

An agent in a container is not checked for being stuck, whichever coding agent it uses. Its tokens are counted, except
for the Cursor CLI.

[Install Assieme](./install.md) lists the plan, key or account that each one needs. Assieme can install any of them:
open an agent's coding agent menu and click **Install…** beside the one you want. In your first team, this menu is under
**More**. Assieme shows the command before it
runs it. Gemini CLI and OpenCode also need [Node.js](https://nodejs.org).

### Notes on each one

- **Claude Code** runs in its auto mode, which allows routine commands and refuses risky ones. You can turn its MCP
  servers and plugins on or off one at a time, but its skills only all together.
- **Codex** uses its own reviewer to decide on commands that its rules do not cover. If it shows **Hooks need review**
  when it starts, answer in its terminal: those are hooks from your own Codex settings, not from Assieme.
- **Gemini CLI, OpenCode and Grok Build** ask you about any command their permissions do not name. Expect more questions,
  above all in the first minutes. To have fewer, click **Always allow for this agent** when the request offers it, or
  [add a rule](./permissions-and-privacy.md#allow-or-block-one-command) before you start the team.
- **Grok Build** (formerly Cursor) lets you choose only the MCP servers in the project's own `.cursor/mcp.json`, and only for an agent that
  can edit. For a reviewer or planner, all servers stay on. Gemini CLI's skills have the same limit.
- **Antigravity** needs a small Assieme plugin before its agents can message their team. On the team page, click
  **Connect** in the agent's row, then **Connect Antigravity**. The plugin also appears in your own Antigravity
  sessions. To remove it, run `agy plugin uninstall assieme` in Terminal. Assieme cannot tell whether Antigravity is
  signed in: if an agent waits when it starts, open its terminal and sign in there.

Assieme writes its settings for Gemini CLI, Grok Build and Antigravity, and its command rules for Codex, into the agent's
own copy of the project, and keeps them out of its commits.

## Change the team

On the team page, describe the change in your own words, for example "add a tester", and press Return. Your own Claude
Code or Codex makes the change, which uses a small part of your plan. Assieme lists the differences below, under a
heading such as **Claude Code made 2 changes**, with **Undo**.

You can also click a setting of an agent. In your first team, the coding agent and the tools are under **More**:

| Setting | What it controls |
|---|---|
| Coding agent | Claude Code, Codex or another one on your Mac |
| **Model** and **Thinking effort** | In the coding agent's menu, for Claude Code and Codex: which model it uses, and how long it thinks. A smaller model costs less. The other coding agents use their own default |
| **Permissions** | What it may edit, install and reach on the network |
| **Tools** | Which extra tools it can use |

In a team of five agents or more, each agent is shown on one line with its role, coding agent and permissions. To choose
its tools, click **More**.

Open **More** to change its job, its instructions, the files it owns and the agent it reports to. You can also run it in
a container there, which needs Docker Desktop.

To take an agent out of the team, click **More**, then **Remove from team**. **Undo** brings it back. A team keeps at
least one agent. To add one, click **Add an agent** below the list.

Changes to a ready-made team apply to this team only.

### Permissions

- **Safe** lets an agent edit its own copy of the project. Builders start here.
- **Read only** does not let it edit. Reviewers and planners always have this level, because they have no branch for
  changes.
- **Trusted** also lets it install packages and go online. Choose it only when the task needs that.

All three levels can run tests. No level lets an agent push or merge, because you do that in Review. [Permissions,
privacy and security](./permissions-and-privacy.md) explains how firmly each level holds, and how to allow or block one
command.

## Add an agent later

You can add agents while the team is running:

1. Press **⌘K** and choose **Add a builder to this team**.
2. Choose the role, the coding agent and its permissions. The role does not have to be builder.
3. Set **How many** you want, up to 10 at once, and click **Add agent** (or **Add 3 agents**, with your own number).

Each new agent gets its own copy of the project. One that can edit also gets its own branch.

A reviewer or planner reads its own copy of the project. The copy moves to the project's current version when the agent
starts again, unless it holds unsaved changes or the agent works in a container. To have a running reviewer read work
you have merged since it started, open its **•••** menu and choose **Restart reviewer** (the item shows the agent's
name).

To take an agent out, open its **•••** menu and choose **Remove … from the team…**. Its copy and changes stay.

## Change an agent while the team runs

1. Select the agent, open its **•••** menu and choose **Agent details**.
2. Change its **Instructions**, **Permissions**, **Coding agent** or **Tools**. **Model** and **Effort** are in the
   coding agent's menu.
3. Click **Save**.

The agent gets the change at its next task, not in the middle of its work. A stopped agent gets it when it next starts.

If you choose another coding agent, the agent starts a new conversation. Its copy and changes stay. An agent without a
branch of its own, such as a reviewer, can only be **Read only**. To have more edits made, add a builder.

## Next steps

- [Limits and schedules](./limits-and-schedules.md): set a daily token limit before you start a larger team.
- [How Assieme spots and fixes stuck agents](./stuck-agents.md): what happens when an agent stops making progress.
