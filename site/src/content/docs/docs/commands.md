---
title: Control coding agents from the command line
sidebar:
  label: Commands
description: "The assieme command: see what your agents do, and start or stop a team from a script."
---

The app does everyday work without any commands. Use `assieme` in Terminal for scripts and quick checks.

## Install it

Open **Settings › General**, find **`assieme` in Terminal** and click **Install**. Then check it in a new Terminal
window:

```bash
assieme --help
```

Assieme puts the command in `~/.local/bin` if your terminal already looks there. Otherwise it uses `/usr/local/bin`, and
macOS asks for your password.

If you move the Assieme app, the command stops working. Click **Reinstall** in the same place.

## See your agents

```bash
assieme status
```

This lists the Claude Code and Codex agents that were active on your Mac in the last 12 hours, including those you
started without Assieme. Each folder has one row for Claude Code and one for Codex: the most recent session. It works
when Assieme is closed.

| State | Meaning |
|---|---|
| `stuck` | The agent makes no progress |
| `waiting on you` | It needs an answer or a permission |
| `idle, work waiting` | Work is ready for it, but it has not started |
| `waiting on subagents` | It waits for its own helpers |
| `working` | It is busy |
| `idle` | It finished its last turn |
| `exited` | Its program has ended |

| Option | What it does |
|---|---|
| `--hours 24` | Looks back 24 hours instead of 12 |
| `--json` | Prints JSON for a script |
| `--show-text` | Shows the start of each command: its first three words. They can contain passwords, so only program names are shown without it |

## Control a team

Open Assieme before you use these commands. If it is closed, they answer that Assieme isn't running.

| Command | What it does |
|---|---|
| `assieme team status` | Lists the agents on this Mac by team, with their state |
| `assieme team status my-team` | Lists the agents of one team. Add `--json` for a script |
| `assieme team start ./my-team` | Starts the team described in a folder |
| `assieme team stop my-team` | Stops every agent of a team at once, even in the middle of a step. Their files stay |

`assieme team start` takes two options:

| Option | What it does |
|---|---|
| `--task "Fix the login bug"` | Gives this task to the lead: the first agent without a `parent`. With `--only`, it goes to that agent |
| `--only reviewer` | Starts only this agent, for example after it failed to start |

Before you use these commands in a script:

- `assieme team stop` does not ask you to confirm.
- `assieme team start` succeeds even if an agent did not start. Check the state it prints for each agent. `running` and
  `already-running` mean that it works. `needs-you` means that it asks a question in its terminal. `not-reporting`,
  `exited` and `failed` mean that it did not start properly; the lines below the state say why.
- An agent that is already running does not get the task: the command prints `already-running` for it. Stop the team
  first to give it a new task.
- `assieme team start` can ask whether you trust the project folder. Without an answer, that agent does not start.
- If an agent's copy has uncommitted changes, the team does not start again. Commit or remove them first.
- The daily limit in **Settings › General** does not apply to a team started this way.
- **Bring back** and **Start fresh** in the app cannot restart such a team. Use the command.
- With `level = "full"`, the lead of such a team cannot use [Assieme's own merge and
  push](./permissions-and-privacy.md#full-control). It can still run `git merge` and `git push`, without Assieme's
  checks.
- The agents in a team cannot use `assieme`. Run these commands in your own terminal.

### Describe a team in a folder

The folder holds a file named `team.toml`, and one Markdown file with instructions for each agent. All of these files
must exist:

```text
my-team/
  team.toml
  builder.md
  reviewer.md
```

```toml
name = "my-team"
project = "~/code/my-app"

[[role]]
name = "builder"
agent = "claude"
kind = "builder"
level = "safe"

[[role]]
name = "reviewer"
agent = "codex"
kind = "reviewer"
checkout = "read-only"
level = "read-only"
parent = "builder"
```

| Field | Values |
|---|---|
| `name` | The name of the team or the agent. Use lower-case letters, digits and dashes, without spaces. Each agent needs a different one |
| `project` | The project folder. It must be a git repository with at least one commit. Without this field, Assieme uses the folder that holds `team.toml` |
| `agent` | `claude`, `codex`, `gemini`, `opencode`, `cursor` or `antigravity` |
| `kind` | `planner`, `builder`, `reviewer` or `tester` |
| `checkout` | `branch` gives the agent its own copy and branch. `read-only` gives it a copy without a branch, for an agent that does not edit. The default is `branch` |
| `level` | `safe`, `read-only`, `trusted` or `full`, which is Full control. Without it, an agent with a branch starts at `safe` and one without starts at `read-only`. See [Choose a level](./permissions-and-privacy.md#choose-a-level) |
| `parent` | The agent it reports to |
| `brief` | The instructions file, if it is not the agent's name with `.md` |
| `model`, `effort` | The model and effort, if you do not want the defaults. `effort` is `low`, `medium`, `high`, `xhigh` or `max`, and also `ultra` for Codex. Leave it out for `gemini`, `opencode` and `cursor`, which have no effort setting |

## Commands that Assieme uses itself

`assieme --help` also lists `mcp`, `serve`, `call` and `quiet`. You do not need them. The first three are for programs
that connect to Assieme, such as [your own coding session](./control-from-claude-code-or-codex.md). Assieme already sets
up what `quiet` does for the teams it starts.

## Next step

[Control Assieme from Claude Code or Codex](./control-from-claude-code-or-codex.md): ask in plain words instead.
