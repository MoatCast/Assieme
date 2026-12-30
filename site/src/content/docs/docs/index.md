---
title: What Assieme is
description: A Mac app that runs a team of coding agents in one window, and what it does that a terminal does not.
---

Assieme is a free, open-source Mac app to run and manage several coding agents at once. It shows every agent in one
window, tells you which ones need you, helps the ones that get stuck, and checks finished work before you merge it. The
name means "together" in Italian.

![The Assieme window: the agents in a list on the left, and Team overview on the right with a timeline of when each agent worked. An agent's question is answered with one click, and at the end the team has 2 changes to review.](../../assets/readme/overview.gif)

It works with the coding agents you already use: Claude Code, Codex, Antigravity, Gemini CLI, OpenCode and Grok Build
(formerly Cursor). You can mix them in one team. Assieme starts each one with your own sign-in and plan.

## Is it for you?

Assieme helps when you have more than one agent working and lose time finding out which one is waiting, stuck or
finished. If you run one agent and watch it work, its own terminal is enough.

You need a Mac with Apple silicon. A Linux machine or another Mac with Apple silicon can run agents for you over SSH,
but the app itself runs only on your Mac.

## How it works

1. **You describe a task.** Assieme suggests a team, such as a builder and a reviewer. You can change it before it
   starts.
2. **Each agent gets its own terminal.** An agent that edits files also gets its own copy of the project (a git
   worktree) on its own branch, so agents do not overwrite each other's files or yours.
3. **Assieme watches the team.** An agent with a question moves to the top of the list. An agent that stops making
   progress gets a message to try another way, and Assieme checks whether it helped.
4. **You review and merge.** Assieme runs the tests, looks for conflicts, and shows what the agent did. Your branch
   changes only when you merge, unless you give the team [Full
   control](./choose-a-team.md#choose-what-the-team-may-do).

## What it adds to tmux and git worktrees

You can give each agent a terminal and a worktree yourself. Assieme does that too, and then does the part you would do
by checking each terminal in turn:

| You want to know | What Assieme shows |
|---|---|
| Who is waiting for me? | Agents that need you, first in the list, with the question and its answers |
| Is that agent stuck? | The problem it found, the message it sent, and whether that worked |
| Did the tests really pass? | Its own test run on the change together with your branch, and whether the agent ran them after its last edit |
| What do I merge first? | A suggested order, based on which changes share files |
| What problems did the agents find? | Each finding with its file and priority, and whether another agent confirmed it |

Two of these depend on the coding agent. Assieme detects stuck agents, and reads what an agent did, only for Claude Code
and Codex, and not when they run in a container. It does not run the tests of an agent in a container either.

## What it does not do

- **It does not judge the code.** Assieme checks facts, such as whether the tests ran. You, or a reviewer agent, decide
  whether the change is right.
- **It does not lower the cost.** Several agents use your plan faster than one. You can set a [daily token
  limit](./limits-and-schedules.md).
- **It does not push your code, unless you choose Full control.** Teams start at the Safe level, where `git push` is
  blocked. Your work then leaves your Mac through git only when you open a pull request or push it yourself. This block
  prevents mistakes; it is not a security boundary. For stronger isolation, [run an agent in a
  container](./permissions-and-privacy.md#run-an-agent-in-a-container). A team with [Full
  control](./permissions-and-privacy.md#full-control) merges and pushes without asking you.
- **It does not end an agent without your say,** except at the end of a [scheduled run](./limits-and-schedules.md). It
  can pause an agent that is stuck or has reached a limit you set. The agent's work stays. A stuck agent waits for you.
  An agent paused at a daily limit continues after midnight, or sooner if you allow it.

## Your code and your data

Assieme has no account, no telemetry and no server of its own. Your code goes only to:

- the coding agents you run, under their own terms
- [another machine you connect over SSH](./other-machines.md), when you run agents there
- your git remote, when you push or open a pull request, or when an agent with Full control pushes
- [an assistant you connect to Assieme](./control-from-claude-code-or-codex.md), such as a Claude Code session

Assieme also uses your own Claude Code or Codex for small jobs, such as suggesting answers to an agent's question. That
text goes to Anthropic or OpenAI, even if the agent that asked is a different one.

If you turn on the [closing message check](./how-it-checks-claims.md#choose-who-reads-the-message), the text of that
message goes to the AI model you choose.

Assieme also contacts GitHub to look for updates. The source is on [GitHub](https://github.com/MoatCast/assieme) under
the Apache-2.0 licence.

[Permissions, privacy and security](./permissions-and-privacy.md) has the details, and lists what Assieme keeps on your
Mac.

## Next steps

- [How to run multiple Claude Code agents on a Mac](./run-multiple-claude-code-agents.md): the git commands, and how Assieme
  does it.
- [Install Assieme](./install.md).
- [Your first team](./your-first-team.md): two agents, one small task, and a merge.
- [Bring a team over from another tool](./bring-a-team-over.md), if you use Conductor, Vibe Kanban, Claude Squad or
  herdr.
