---
title: Set token limits and schedules for coding agents
sidebar:
  label: Limits and schedules
description: Pause a team at a daily number of tokens, let full tests and builds take turns, and start teams at set times.
---

A daily limit stops a team from using more tokens than you planned. A shared queue stops several full test runs from
slowing your Mac at the same time. A schedule starts a team at a set time, for example every night.

## Set a daily limit

1. Click the team's name in the top bar and choose **Daily limits…**. The **Daily limits** panel opens.
2. Beside **Limit**, choose a limit for the whole team. `10M` means 10 million tokens a day. For another number, choose
   **Other…** and type it in millions.
3. To limit one agent, choose a limit in its row. It cannot be higher than the team's limit.
4. Choose what happens **At a limit**:
   - **Pause and ask me** is the default.
   - **Keep going and tell me** only sends you a notification. **When you are needed** must be on in **Settings ›
     Notifications**.
5. Click **Save**.

Choose **None** for no limit. A limit below today's use takes effect as soon as you save it.

For an earlier warning, choose a percentage beside **Warn me at**, or **Other…** to type one from 1 to 100. Assieme
sends you a notification once a day when the team, or an agent with its own limit, reaches that share. It does the same
for a Claude or Codex plan that the team's agents use, even if you set no daily limit.

To give each team you start in the app a limit, open **Settings › General** and choose a **Daily limit for each new
team**. A new schedule for one agent also starts with this limit, and you can change it there. It does not apply to
teams started with `assieme team start`.

### What is counted

Assieme reads the tokens from each agent's own log, so the count can be up to two minutes behind and a team can go
slightly over its limit. The count starts again at midnight.

Tokens are counted for Claude Code, Codex, Gemini CLI, OpenCode, Antigravity and Grok Build 2. Agents in a container are
counted too. The older Cursor CLI does not record its tokens, so its agents are not counted. That includes every Grok Build
agent in a container. A limit does not stop a team that uses only the Cursor CLI.

### When a team reaches its limit

Assieme pauses the agents, lists them under **Paused** and shows a card in the team's overview. If only one agent
reaches its own limit, that agent moves to **Needs you**. The terminals stay open and the work is kept. Messages from
other agents wait until the paused agents continue. On the card, click one of these:

- **Allow 1M more** lets them continue today. The amount is about a fifth of the limit, and at least 1 million unless
  the limit is smaller.
- **Wait until midnight** leaves them paused until the count starts again. An agent that reached its own limit then
  moves to **Paused**.

After midnight, Assieme tells the agents with unfinished work to continue and delivers the messages that waited. An
agent that had no work left and no waiting messages gets no message, so it uses no tokens. An agent that is asking you a
question stays paused until you answer it.

You can also raise the limit. If today's use is below the new limit, the agents continue as soon as you save.

## Watch your plan

A daily limit is yours. Your Claude or ChatGPT plan has limits of its own, and Assieme cannot raise them.

When you have used 80% of the Claude or Codex plan that your agents use, a bar appears above the agents in the list with
the percentage and the time it resets. The agents on that plan also show a card. Click **Keep going on Claude Code** or
**Keep going on Codex** to close it.

For Codex agents, the card also has **Move remaining work to Claude Code**. It replaces every running Codex agent in the
team with a Claude Code agent, which continues in the same copy and branch but without the earlier conversation. Claude
Code must be installed.

The **Daily limits** panel shows how much of each plan is used and when it resets. **Claude plan** appears there after a
Claude Code agent in Assieme has given its first answer. It disappears if no agent has reported it for an hour. Agents
in a container do not report it. If a Claude Code agent was already running when you updated Assieme, restart it.

When a plan is used up, its agents stop until it resets, whatever daily limit you set. The exception is a Codex account
with credits: its agents continue and spend the credits.

## Full tests and builds take turns

Several full test runs or builds at the same time can slow your Mac. All teams on this Mac therefore share one queue for
them. Assieme's own test runs in Review wait in it too.

An agent waits before the command starts, without a message and without using tokens. Its line in the list says "Waits to
run the full tests" or "Waits to run a build". Select the agent to see what it waits for and the latest time at which
it starts. To run it at once, beside the other job, click **Start it now**.

A command that has waited 9 minutes starts anyway. Short commands do not wait, such as a test of one file, a type check
or a watcher.

To change the number of jobs that run at once, open **Settings › Team rules** and set **Full tests and builds**
to **One at a time**, **Two** or **No limit**. **One at a time** is the default.

The queue has these limits:

- **Only Claude Code and Codex agents wait in it,** and not when they run in a container. Other agents are asked to run
  one full test or build at a time, but Assieme does not hold them back.
- **It knows common test and build commands.** Assieme may not recognise a script of your own, which then starts at once.
- **It does not hold back your own commands,** such as a build in your terminal.
- **Each machine has its own queue.** Teams on [another machine](./other-machines.md) do not wait for this Mac.
- **It needs the background service.** If the service does not answer, commands start at once.

## Schedule a run

A scheduled run starts a team on a task by itself, such as updating dependencies every Monday.

1. Open **Settings › Scheduled runs** and click **New schedule**.
2. Give it a name, choose the project folder, and describe the task.
3. Choose the team:
   - For **One agent**, set **Uses** (the coding agent and model), **Permissions** and **Daily limit**. The limit starts
     at the one in **Settings › General**. If you have not set one there, the agent has no limit. The permissions start
     at the level in **Settings › Team rules**, under **What new teams may do**.
   - For a team, choose **Saved team**, then pick it from the list. It keeps its own agents, permissions and daily
     limits. The list also has Assieme's built-in teams. You can choose **Saved team** only after you have saved a team.
4. Choose when it runs: **Daily**, **Weekly** or **Every few hours**.
5. Save the schedule.

Describe the task completely, because you may not be there to answer a question. Say what the result should be and how
to check it.

With **Full control**, a run can merge and push its work while you are away. Read [the limits of that
level](./permissions-and-privacy.md#full-control) first.

### Before the first run

- **Leave Assieme open.** The window can be closed, but Assieme must be in the menu bar. If you quit it, runs do not
  start.
- **Expect a delay if the Mac sleeps.** A run missed during sleep, or while Assieme was closed, starts once when the Mac
  wakes or Assieme opens. If several were missed, only one starts.
- **Runs do not overlap.** If a run is still going at the next start time, that start is skipped.

### After a run

When the team reports that it is done, its agents stop and their work waits in **Review**, where you merge it. If the
agent at the top of the team has Full control, it merges the work itself during the run: **Activity** lists what it
merged, and the rest waits in **Review**.

You get a notification if **When work finishes** is on in **Settings › Notifications**.

If a run could not start, you get a notification if **When you are needed** is on, and the schedule's row shows the
reason. Click **Try again now**, or leave it until the next start time.

To stop future runs, open the schedule's **•••** menu and choose **Pause schedule**. Click **Resume** to start them
again. To delete a schedule, choose **Edit…** in the same menu, then **Delete schedule…**, and confirm with **Delete
schedule**. The work from earlier runs stays in Review. Neither stops a run in progress: choose **Stop run…** in the
menu for that.

## Next step

[How Assieme spots and fixes stuck agents](./stuck-agents.md): save tokens when an agent stops making progress.
