---
title: How Assieme spots and fixes stuck agents
description: The problems Assieme looks for, what it does about each one, and how to change or turn off a fix.
---

A coding agent can look busy for an hour without getting closer to the result. Assieme reads each agent's log while it
works, looks for a few specific problems, and tries one fix for each. If an agent is still stuck after that, you decide
what happens next.

Fixes work for Claude Code and Codex agents in teams you started in Assieme. For other coding agents, Assieme shows
whether they are working, finished or asking a question, but it does not detect the problems on this page. The same is
true of any agent in a container.

## What Assieme looks for

| Problem | How Assieme recognises it | What it does |
|---|---|---|
| **No progress** | An agent that can edit has worked for 10 minutes without a saved edit or a passing test. Any agent has been silent for 10 minutes in the middle of its work | Tells it to try a different approach, or to say what is blocking it |
| **Memory that keeps filling up** | An agent without progress has filled its memory three times in 15 minutes | Tells it to read less at a time |
| **Hung command** | Claude Code only: a command in the background has had no output and used no processor time for 20 minutes | Tells the agent to stop the command and run it again |
| **Memory full** | An idle agent that exchanges messages with others has used more than 75% of its memory, and at least 150,000 tokens | This fix is off by default, as small details can be lost. If you turn it on, Assieme sends `/compact`, which shortens the conversation |
| **Messages with no new work** | One agent's messages keep waking another that then has no work to do | Holds routine messages so that they do not wake the other agent. They arrive when it is next working, or after 20 minutes. Questions always go through |

"Memory" here means the agent's context: the part of the conversation it can still use.

A background command that is silent for 10 minutes puts its agent in **Needs you**. Assieme tells the agent to rerun it
only after 20 minutes, and only if the command uses no processor time.

An agent that repeats a command is not stuck for that reason alone. Running the same test after each edit is normal
work.

An agent that waits for [its turn to run the full tests or a
build](./limits-and-schedules.md#full-tests-and-builds-take-turns) is not stuck either. The time it waits does not
count.

Assieme also sends one message to an agent that runs a full test or build at the same time as another agent, unless the
queue let it start. The message asks it to wait for the other agent before it starts another one. This message has no
setting.

## What happens after a fix

Each problem gets one attempt. For the first three problems in the table, the agent's card shows what Assieme noticed
and what it did while it waits for the result. Click **Show the message Assieme sent** to read the exact words, or
**Stop the fix** to handle the problem yourself.

When the agent makes progress, the fix is marked **Fixed**. After about 10 minutes without progress, it is marked
**Still stuck**, and the next step depends on the agent:

- **It is silent.** Assieme pauses it and moves it to **Needs you**. The card shows what the agent was doing and how many
  tokens it used.
- **It is still working.** Assieme leaves it running and keeps it in **Needs you**. Many agents in this state finish by
  themselves, so open the terminal before you interrupt.

If an agent's memory still fills up 15 minutes after Assieme's message, Assieme pauses it, also when it is working.

The other fixes are listed in **Activity**. If a **Memory full** fix does not work, Assieme marks it **Still stuck**
there and does not pause the agent.

If a command hangs again within three hours of a rerun, Assieme does not repeat the fix. It asks you.

## Help a paused agent

A pause ends the agent's current turn. Its terminal, its conversation and its changes stay, and messages from other
agents wait until it continues. On its card, click one of these:

- **Give it a hint** when you know what is wrong. A specific hint works best, for example "The test needs the database
  running. Start it with `make db` first."
- **Resume without a hint** when you have no advice to give. Assieme tells the agent to carry on and to try a different
  approach. To let it continue as it was, say so in a hint.

If its memory kept filling up and another agent gives it its work, the buttons are different. Click **Ask planner to
split its task** (the button names that agent) to get the work in smaller parts, or **Resume as it is**.

You can also type in its terminal. The pause ends when the agent starts working again.

Each paused agent has its own card. If several agents that are not paused stop for the same reason, they share one card,
and one answer goes to all of them.

### If Assieme is wrong

Some work is slow without being stuck, such as a long build. While Assieme is checking its fix, click **Stop the fix**,
then **Not a problem** on the card that follows. If Assieme has already paused the agent, click **Give it a hint** and
tell it to continue as it was. If this happens often in your project, raise the number of minutes in **Settings ›
Fixes**.

## See what Assieme did

**Activity** lists every fix with the problem, the action and the result. The team's overview shows the latest ones.

Assieme sends a Mac notification when an agent needs you, or when Assieme pauses it because a fix did not work. While
Assieme is fixing an agent that makes no progress, you get no notification. You get one if that fix does not work, or if
**No progress** is not set to **Automatic**. Assieme does not notify you about fixes that worked. Change this in
**Settings › Notifications**.

## Change or turn off a fix

Open **Settings › Fixes**. Each fix has three settings:

| Setting | What Assieme does |
|---|---|
| **Automatic** | Applies the fix and lists it in Activity. This is the default, except for **Memory full** |
| **Ask first** | Shows the problem in **Needs you**, with a button that applies the fix |
| **Off** | Does not apply or offer the fix. It lists the problem in Activity. This is the default for **Memory full** |

If you installed Assieme before version 0.9.0, **Memory full** keeps the setting you had. That is **Automatic**, unless you
changed it.

**No progress** also covers **Memory that keeps filling up** and **Hung command** in the table above. Its time can be 5
to 120 minutes; the default is 10. The limit for **Memory full** can be 50% to 95%; the default is 75%. The fix never
runs below 150,000 tokens, so a limit under 75% has no effect on an agent with a 200,000-token context.

Under **Messages with no new work**, you can add or remove a pair of agents whose routine messages should wait.

## What Assieme does not do

- It does not judge whether the code is right. Your tests, the reviewer and you do that.
- It does not merge, push or approve a permission request as part of a fix.
- It does not send a fix while you have unsent text in the agent's terminal. It waits until you send or clear it.
- It does not remove an agent or its changes.

## Next step

[Limits and schedules](./limits-and-schedules.md): stop a team at a set number of tokens.
