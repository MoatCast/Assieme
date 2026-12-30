---
title: How to run multiple Claude Code agents on a Mac
description: Run several Claude Code or Codex agents in parallel without them overwriting each other. The git commands to do it by hand, and how Assieme does it.
sidebar:
  label: Run multiple agents
---

You can run several Claude Code agents on one project at the same time. Give each agent its own copy of the project and
its own job, then merge the results one at a time. This guide shows how to do that in Terminal, and then with Assieme,
our free Mac app. The same method works for Codex, with a different command to start.

## Why agents need separate copies

If two agents work in the same folder, both edit the same files. One can overwrite the other's work, or run the tests
while the other is halfway through a change.

A **git worktree** solves this. It is a second folder of the same project, on its own branch. The agents share the git
history, but each one edits its own files.

## Run several agents in Terminal

You need a project that uses git, and [Claude Code](https://code.claude.com/docs/en/quickstart) or
[Codex](https://developers.openai.com/codex/cli). Replace `main` in the commands if your main branch has another name.

### 1. Give each agent one job

Write down which files each job is likely to change. If two jobs need the same file, give both to one agent, or do them
one after the other.

### 2. Prepare the project

A new worktree holds only the files that are committed in git. Do this before you start the agents:

- **Commit your latest work, then push it.** Claude Code starts from the main branch on your git server, not from the
  one on your Mac. To start from the commit you have open instead, set
  [`worktree.baseRef`](https://code.claude.com/docs/en/worktrees#choose-the-base-branch) to `head`.
- **List your private files.** A file such as `.env` is not copied. For Claude Code, name it in a file called
  [`.worktreeinclude`](https://code.claude.com/docs/en/worktrees#copy-gitignored-files-into-worktrees). For a worktree
  you create with git, copy the file yourself.
- **Add `.claude/worktrees/` to your `.gitignore`.** Git then does not list the agents' folders as new files.

### 3. Start each agent in its own worktree

**Claude Code.** Run `claude` once in the project and accept the question about trusting the folder. Then open a
Terminal tab for each agent, go to the project and start it with a name for its job:

```sh
claude --worktree discount-codes
```

```sh
claude --worktree faster-search
```

The first command creates the folder `.claude/worktrees/discount-codes` and the branch `worktree-discount-codes`.

**Codex, or another coding agent.** Create the worktree with git, then start the agent in it:

```sh
git worktree add ../my-project-search -b faster-search
cd ../my-project-search
codex
```

In steps 5 and 6, use this folder and this branch name instead. Codex also has its own option, `codex --worktree`, but
it creates a copy without a branch. If you use it, ask Codex to create a branch before it commits.

Before an agent starts its job, install the project's packages in its copy, for example with `npm install`. If the agents
run development servers, give each one its own port.

### 4. Check who needs you

An agent that asks a question waits until you answer, so look at each tab regularly. An agent can also repeat the same
failing fix. If one makes no progress, stop it and suggest another way.

Your Mac must stay awake. This command stops it from going to sleep on its own for as long as the command runs:

```sh
caffeinate -i
```

Run it in its own tab and press Control-C to stop it. It does not keep a MacBook awake when you close the lid.

### 5. Test each change together with main, then merge it

Two changes can each pass their tests and still fail together. For that reason, merge one agent's work at a time, and
test it with your newest main branch first.

Ask the agent to commit its work. If other people work on the project too, update your main branch first. Then open a new
Terminal tab in the project, and bring main into the agent's branch:

```sh
cd .claude/worktrees/discount-codes
git merge --no-edit main
```

If git reports a conflict, ask the agent in that worktree to resolve it and commit the result. Then run your project's
tests in the same folder, for example:

```sh
npm test
```

If a test fails, ask the agent to fix it and commit, then run the tests again. When they pass, go back to the project's
own folder and merge the branch into main:

```sh
cd ../../..
git switch main
git merge worktree-discount-codes
```

Repeat this for the next agent. Its test then includes the change you have just merged.

### 6. Remove the worktree

When you end a session, Claude Code asks whether to keep or remove its worktree. **Keep it until you have merged the
work.** Removing it deletes the folder, the branch and all the work in them.

After the merge, you can let Claude Code remove it. If you kept it, or created it with git, remove it yourself:

```sh
git worktree remove .claude/worktrees/discount-codes
git branch -d worktree-discount-codes
```

Git refuses if the folder has changes that are not committed, or if the branch is not merged. If it says that a branch
you have merged is "not fully merged", push main first. Files that git ignores, such as `.env`, are deleted with the
folder.

## Run several agents with Assieme

The steps above work well for two agents. With more, you spend more time checking tabs, running tests and remembering
which branch is next. [Assieme](./what-assieme-is.md) does that part for you. It is free and open source, and runs on
Macs with Apple silicon.

1. [Install Assieme](./install.md), or run this command:

   ```sh
   brew install --cask moatcast/assieme/assieme
   ```

2. Choose your project and describe the task in one line.
3. Assieme suggests a team, such as a builder and a reviewer. Change it if you like, then start it with one click.

![The agent builder-2 asks whether a discount code should work in capitals and small letters alike. A click on Yes, both work answers it. The agent then updates the code, runs the tests and finishes.](../../assets/readme/needs-you.gif)

| By hand | With Assieme |
|---|---|
| Create a worktree for each agent | Each agent that edits files gets its own copy and branch when the team starts |
| Look through the tabs for questions | An agent with a question moves to the top of the list, and you can answer it there |
| Notice that an agent is stuck | After 10 minutes without a saved edit or a passing test, Assieme asks the agent to [try another way](./stuck-agents.md) |
| Bring main into each branch and run the tests | The tests run on the agent's work [together with your branch](./review-and-merge.md#how-the-tests-run) when you open its review |
| Remember what to merge next | Assieme suggests an order when several agents have changes |
| Undo a bad merge with git | [**Undo**](./review-and-merge.md#undo-a-merge) reverses the latest merge within 24 hours, if you have not pushed it or added another commit |
| Keep the Mac awake with a command | Turn on **Keep this Mac awake while agents run** in **Settings › General**, and keep the lid open |

Your branch changes only when you merge, unless you give the team [Full
control](./choose-a-team.md#choose-what-the-team-may-do).

You can mix Claude Code and Codex in one team, for example with Codex as the reviewer. Assieme also runs Gemini CLI,
OpenCode, Grok Build and Antigravity. It notices stuck agents only for Claude Code and Codex, and not in a container.

[Your first team](./your-first-team.md) shows each step with a small task.

## What Claude Code offers

Claude Code has [its own ways to run agents in parallel](https://code.claude.com/docs/en/agents). These are the
closest to this guide:

- **Agent view.** Type `claude agents` to start sessions in the background and see which ones need you. Each session
  moves to its own worktree before it edits files. This is a research preview.
- **Agent teams.** One Claude session leads others that send each other messages. This is experimental and off by
  default. The agents share one folder, so each one needs its own files.
- **The Claude desktop app.** It can also [run several
  sessions](https://code.claude.com/docs/en/desktop#work-in-parallel-with-sessions), each in its own worktree.

All three run only Claude. Choose Assieme if you want Claude Code and Codex in one team, or want the tests run with your
branch before each merge.

## Common questions

### How many agents should I run?

Start with two. They can do two separate jobs, or one can write a change and the other review it. Add another when there
is a separate job for it. More
agents also means more work for you to review.

### Do several agents use my plan faster?

Yes. Each agent uses your plan separately, so four busy agents can reach your limit about four times as fast as one. In
Assieme, you can [pause a team at a daily number of tokens](./limits-and-schedules.md).

### Can two agents work in the same folder?

Yes, if only one of them edits. A reviewer that only reads can share the folder, but it may read a file that is halfway
through a change. Give every agent that edits its own worktree.

### Will several agents slow down my Mac?

Tests and builds are the heavy part, because the model itself runs on a server. Each agent also uses some memory. Run
the full tests of one agent at a time. Assieme makes Claude Code and Codex agents [take
turns](./limits-and-schedules.md#full-tests-and-builds-take-turns).
