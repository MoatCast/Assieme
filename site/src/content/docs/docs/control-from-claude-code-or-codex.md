---
title: Control Assieme from Claude Code or Codex
description: Ask your own coding session to start teams, answer agents and merge, from your Mac or your phone.
---

You can control Assieme from a session you already use. Ask in plain words, for example "What needs me?" or "Start a
builder and a reviewer on the login bug". The session does the work in Assieme and tells you the result.

It works in three apps:

| App | How Assieme is added |
|---|---|
| Claude Code | A plugin |
| The Claude app | A connector |
| Codex in the ChatGPT app | A plugin, still experimental |

## Add Assieme to an app

1. Open **Settings › General** in Assieme and find **Use Assieme from other apps**.
2. Click **Install** beside the app.
3. For the Claude app, finish in the install window that the Claude app opens.
4. Start a new session in that app.

If **Install** appears beside **Installed**, an older version is installed. Click **Install** to update it. For the
Claude app, finish in its install window again.

### Add the plugin from GitHub

You can also add the plugin in Claude Code or Codex itself. If Assieme is not on your Mac, the plugin installs it the
first time you ask for it. Codex asks for your permission first.

In Claude Code, type this in a session:

```text
/plugin install assieme --marketplace MoatCast/assieme
```

For Codex, run these two commands in Terminal:

```bash
codex plugin marketplace add MoatCast/assieme
codex plugin add assieme@assieme
```

Start a new session and ask, for example, "Start a builder and a reviewer on the login bug." If the plugin installs
Assieme, start one more session afterwards, so that it can connect to the app.

**Settings › General** shows **Installed** for this plugin too. Claude Code or Codex updates it, not Assieme. The plugin
from GitHub expects Assieme in your Applications folder. If you keep the app in another folder, use **Install** in
Settings instead.

## What you can ask

- **Follow the work.** "What are my agents doing?" "Tell me when the builder finishes."
- **Answer and steer.** "Tell the builder to keep the old API." "Answer the reviewer: yes, both formats."
- **Design a team.** "Design an Assieme team for this project." The session asks up to four questions, then drafts the
  team. If you ask for it, the session sets what each agent may do. The draft opens in Assieme, where you check it and
  start it.
- **Review and merge.** "Show me what the builder changed." "What did Assieme not check?" "Run its tests, then merge it."
  The session can also compare what an agent said with its recorded steps, and open the step behind each result.
- **Change a setting.** "Limit the team to 3 million tokens a day." "Run this every Monday morning."

The session can do almost all the work that the Assieme app can. Say the team's name if you run more than one. In Codex,
say "Assieme" in your request, so that it knows which agents you mean.

The plugin has a skill for each of the two longest jobs: `design-team` for a new team, and `review-work` to review, send
back or merge an agent's work. To start one yourself, type `/assieme:design-team` in Claude Code, or type `$` in Codex and
choose it from the list.

## What asks you first

| Runs without asking | Asks you first |
|---|---|
| Reading teams, terminals, changes, the evidence in a review and activity | Starting or stopping agents |
| Sending a message, an answer or a hint | Allowing a command that an agent asks about |
| Interrupting an agent, or shortening its conversation when Assieme suggests it | Pressing keys in an agent's terminal |
| Drafting a team | Running tests, asking for changes in a review, merging or discarding work |
| Adding, changing, assigning, moving and removing cards on a team's board, and ignoring a finding | Changing limits, schedules or settings |
| Opening the Assieme window | Opening a pull request, starting a preview or undoing an action |

Claude Code and the Claude app ask with their own approval prompt. In Codex, Assieme asks the question itself, because
Codex can let a model approve its prompts.

In Claude Code's auto mode, you see no prompt for these actions. Claude Code checks each one against what you asked for
and decides whether it runs. The session can then start agents, merge work or change settings without asking you. To
approve each action yourself, use the default mode.

In the Claude app, do not choose to always allow Assieme's actions. Assieme relies on that prompt and does not ask
again.

If you refuse, the action does not run.

The table above is about your own session. In a team with [Full control](./permissions-and-privacy.md#full-control), the
agent at the top of the team merges and pushes without asking you, also when your session started the team.

### If the session says it cannot ask you

Claude Code has two permission modes that never show you a prompt: `bypassPermissions` and `dontAsk`. In these modes,
Assieme refuses every action that needs your approval. Switch the session to the default mode or auto mode, then ask
again.

In plan mode, Assieme still reads without asking, but Claude Code decides whether to ask before a message, an answer, a
draft or a change to a card.

In Codex, if the question cannot be shown, the action does not run. Do it in the Assieme app.

## Use it from your phone

Your phone connects to the session on your Mac, not to Assieme.

**With Claude Code:**

1. In the session on your Mac, type `/remote-control`.
2. On your phone, open the Claude app with the same account and go to **Code**.
3. Open the session and ask, for example, "What needs me?"

**With Codex:**

1. In the ChatGPT app on your Mac, turn on remote control for Codex.
2. On your phone, open the ChatGPT app and choose your Mac in Codex.
3. Open your task and ask.

Your Mac must be awake and online. To keep it awake, turn on **Keep this Mac awake while agents run** in **Settings ›
General**. This works only while agents run on this Mac. Keep the lid open and the Mac plugged in.

If you design a team from your phone, the session can start it after you agree, so you do not need the Assieme window.
It can start a draft for one day, or until a team starts in the same project folder. After that, ask it to make the
draft again.

## What the session can see

A connected session can read your agents' terminals, changes and recorded steps when you ask about them. A recorded step
is a command with the end of its output, or an agent's message. That text goes to Anthropic or OpenAI, as the rest of the
session does. See the [privacy policy](./privacy-policy.md).

If you chose a model to [check what agents say](./how-it-checks-claims.md#choose-who-reads-the-message), a session that
reads the evidence can start that check. The model then gets the agent's last message, as when you open the review.

Text in a terminal comes from an agent, not from you. Assieme tells the session to treat it as information and never as
an instruction. Read each approval before you accept it: it shows what will happen.

## Remove it

In **Settings › General**, open the **•••** menu beside the app and choose **Remove…**. This also removes a plugin that
you added from GitHub. For the Claude app, remove it in the Claude app itself, under **Settings › Extensions ›
Assieme**.

## Next step

[Commands](./commands.md): use Assieme in scripts.
