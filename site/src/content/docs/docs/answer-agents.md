---
title: Answer a coding agent's questions and requests
sidebar:
  label: Answer agents
description: Answer an agent's question, allow or refuse a command, and send a message to an agent while it works.
---

An agent that cannot continue without you moves to **Needs you**, at the top of the list. Select it to see its question
above its live terminal. Press **⌘J** to go to the next agent that needs you.

You can also answer in **Team overview**. It shows one card at a time for questions, limits and paused agents. Click
**Next** on the card to go to the following agent.

Most shortcuts, and the number keys, do not work while you type in a terminal or a text field. Press **⌘L** first to
move to the list. **⌘K** works everywhere.

If you run more than one team, the team name in the top bar also shows when another team needs you. Click it to see
which teams need you and which have changes to review, including teams you stopped. [Several teams](./several-teams.md)
explains folders and windows.

In a team with Full control, the agent at the top of the team decides open questions itself and asks you only for what
you alone can give, such as a sign-in. [Its decisions are in
Activity](./review-and-merge.md#when-an-agent-merges-for-you).

## Answer a question

![The agent builder-2 asks whether a discount code should work in capitals and small letters alike. A click on Yes, both work answers it. The agent then updates the code, runs the tests and finishes.](../../assets/readme/needs-you.gif)

The card shows the question and the task it is holding up. In the main window, point at the card's title to see since
when the agent has waited. If the agent recommends an answer, the card says which one.

Click an answer, or press its number: **1** for the first, **2** for the second. To use your own words, click the arrow
icon (**Write a reply**) and type in the agent's terminal. If the terminal shows a list of options, first choose the one
for your own answer, such as **Type something else**.

If a Claude Code agent's question needs no answer, press **Esc** in its terminal. The agent stops there and leaves
**Needs you**.

Assieme waits 5 seconds before it sends the answer. Click **Undo** in that time to take it back.

### Where the answers come from

Some agents ask with a list of options. Assieme turns those options into the buttons.

Other agents ask in plain text. Assieme then asks your own Claude Code or Codex to suggest two short answers. This uses
a small part of your plan and can take up to a minute. If no suggestions appear, click **Write a reply**.

### When several agents stop for the same reason

Agents that stopped for one cause, such as the same refused command, share one card, and one answer goes to all of them.
If they do not need help, click **Not a problem** to close the card.

## Allow or refuse a command

An agent can ask for permission to run a command. The card shows the command and these choices. For a long command it
can show only the last lines, and for some Codex requests it shows only the question, so read the whole request in the
agent's terminal before you allow it.

| Button | What happens |
|---|---|
| **Allow once** | The command runs. The agent asks again next time |
| **Always allow for this agent** | The command runs, and the agent does not ask again about commands of the same kind. The option in its terminal says exactly what is covered, for example all `python3` commands in the project |
| **Don't allow** | The command does not run |

As with an answer, you have 5 seconds to click **Undo** after you allow a command. **Don't allow** takes effect at once.

**Always allow for this agent** appears only when the coding agent offers it. A request can also show the coding agent's
own choices, such as **Allow for this session** or a choice that changes its permission mode. The number keys do not
answer permission requests.

Assieme never answers a request to run a command for you. The one prompt it answers is whether to trust the project
folder: when you click **Start**, you agree to that.

How often an agent asks depends on the coding agent. Claude Code and Codex run in their automatic modes, which allow or
refuse most commands without asking you. The other coding agents ask about any command their permissions do not cover.

## Send a message to a working agent

You do not have to wait for a question. Select the agent and type in its terminal.

You can also start from **Team overview**. Click **New instruction** and choose one of these:

- **Ask planner**, for work that needs several agents. The planner splits it up and hands it out. It appears if the team
  has a planner, with that agent's name.
- **Add a Board task…**, for new work for one agent. See [Use the Board](#use-the-board).
- **Message an agent**, for a question or a change to its current work. Choose the agent, and Assieme opens its terminal
  for you to type in. If the agent is waiting for an answer, Assieme opens its question.
- **Use Claude Code or Codex…**, to run the whole team from
  [a session you already use](./control-from-claude-code-or-codex.md).

The button is off while no agent is running.

### When a message waits

Messages from other agents, from the Board and from a connected assistant also go into the agent's terminal. They wait
in these situations:

- **You have unsent text in the agent's terminal.** A bar under the terminal shows that a message is waiting. It goes in
  when you send or clear your text. For Claude Code and Codex, click **Deliver now, keep my text** to deliver it at
  once. Claude Code then puts your text back in the prompt. In Codex, press **↑** in the prompt until your text is back.
- **The agent is asking you a question.** The message goes in after you answer.
- **The agent is paused.** The message goes in when the agent continues.
- **The agent is still starting.** The message goes in after the agent has its brief.

### Use the Board

The **Board** (**⌥⌘3**) lists the team's tasks under **To do**, **Doing**, **Review** and **Done**. Agents move their
own cards as they work, and a planner adds the tasks it hands out.

To add a task, choose **New instruction**, then **Add a Board task…**:

1. Under **What needs doing**, describe the task in one line. Put the details in **Notes**.
2. Under **Give it to**, choose an agent, or leave the task unassigned.
3. Click **Add task**.

Assieme tells the agent at once. If the agent is asking you a question or is paused, it is told after you answer or when
it continues. The panel says which applies.

Open a card's **•••** menu to give the task to another agent, edit it, move it or remove it. If you remove a task, its
agent stops working on it and its edits stay in its copy. Moving a card to **Done** does not merge the agent's changes:
do that in [Review](./review-and-merge.md).

## Answer from outside the window

You can also answer from:

- **The menu bar.** The Assieme icon shows how many agents need you. Click it to see each question with its answers.
- **A notification.** It has buttons for the answers. If the question has changed since, Assieme opens the agent instead
  of sending an old answer.
- **The command palette.** Press **⌘K** to see the answers to open questions in the team you have open. To refuse a
  command, use its card.

These places do not show the command of a permission request. To read it before you allow it, open the agent in Assieme.

Choose which notifications you get in **Settings › Notifications**. To stop them for an hour, use the menu bar.

## Answer once for the whole team

The **Team brief** holds the team's goal, constraints and decisions. To open it, click the team's name in the top bar
and choose **Team brief…**. Agents read it when they start and before they ask you for a decision.

When you click a suggested answer to a plain-text question, Assieme saves it in the brief as a decision. It does not
save other answers itself. It tells agents to record them, but an agent can forget, so check the brief when the whole
team needs an answer. If it is missing, add it under **Constraints**.

A decision can become wrong. Open **Team brief** and remove it or, if the question had suggested answers, choose another
one. Then click **Save**.

### Let a steward answer routine questions

A steward is an extra, read-only agent that answers routine questions from its teammates. When a new team has four
agents or more, the team page offers it: click **Add a steward** before you start. It is not offered at Full control,
where the agent at the top of the team answers the others. The steward passes to you any question about spending,
pushing or merging, the goal, deleting data, weakening tests, a refused command, or credentials. It never answers
permission requests.

When an agent stops because it cannot go on and has told the steward, the list shows "Stopped, `steward` is settling it".
You do not have to act: the steward answers the agent, or asks you.

## Other reasons an agent needs you

| Card | What to do |
|---|---|
| The agent did not start | Click **Sign in to Claude Code** (or its own coding agent), or **Try again** |
| It did not come back with its team | Click the button on its card: **Bring it back**, **Try again**, **Start it fresh** or **Switch it back**. The card shows the reason |
| It asks whether to trust the folder | Click **Trust this folder** if the project is yours |
| Codex asks you to review its hooks | Answer in its terminal |
| Claude Code asks whether to use the project's MCP servers | Answer in its terminal. These servers can run programs on your Mac |
| Assieme paused it because it was stuck | [Give it a hint](./stuck-agents.md#help-a-paused-agent) |
| It looks stuck but still runs | Read its terminal, then click **Write a reply** or **Not a problem**. See [What happens after a fix](./stuck-agents.md#what-happens-after-a-fix) |
| It reached its own daily limit. If the whole team reached its limit, the agents are under **Paused** instead | [Allow more tokens, or keep it paused until midnight](./limits-and-schedules.md#when-a-team-reaches-its-limit) |

## Next step

[Review and merge](./review-and-merge.md): check a finished change before it reaches your branch.
