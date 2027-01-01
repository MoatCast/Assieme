---
title: Start your first team of coding agents
sidebar:
  label: Your first team
description: Start a builder and a reviewer on a small task, answer their questions, and merge the result.
---

In this guide, two agents work on one small task in your project. The builder writes the change and the reviewer checks
it. You read the result and decide whether to merge it.

**Before you start:**

- [Install Assieme](./install.md).
- Choose a project you know well, and a small task. Both agents use your own Claude or ChatGPT plan, or your API key.
- You can keep uncommitted changes in that project. Step 2 explains how Assieme includes them.

## 1. Check your Mac

Open Assieme and click **Continue** on the Welcome page. The next page lists what Assieme found on your Mac. Each row
that needs attention has a button:

- **Install** adds Apple's developer tools.
- **Choose…**, beside **Coding agent**, installs one, such as Claude Code or Codex, if you have none.
- **Sign in** appears when a coding agent is installed but signed out. You need one that is signed in.

Then click **Continue**.

## 2. Describe the task

1. Click **Choose a project…** and pick a project from the list, or click **Choose a folder…** in the same menu.
   If a project is already filled in, check that it is the right one.
2. Type the task in one line, or click a suggestion such as **Add missing tests**.
3. Click **Continue**.

To start a team before you have a task, leave the field empty and click **Continue without a task**. The agents then
start and wait until you give them one.

If the project has unsaved files, Assieme includes them, so that the agents see your latest work. Your branch and files
stay as they are. To start from your last saved version instead, clear the box **Include 5 unsaved files** (the box
shows your own number). To leave out single files, click **Show files** and clear their boxes.

Files that look private, such as `.env` or `*.key` files, are left out. If the agents need one, tick it under **Show
files**. If only private files are unsaved, tick the box that names the file, such as **Include `.env` (looks
private)**, or the number of files. Each agent gets a copy, which is never saved in git. Include only what the task
needs, because an agent can read the file.

If the project has no saved version yet, click **Save and continue**.

## 3. Start the team

Assieme suggests two agents:

| Agent | What it does | Permissions |
|---|---|---|
| `builder` | Writes the change in its own copy of the project, on its own branch | Safe: edits, tests and commits in its own copy |
| `reviewer` | Reads the change and reports problems | Read only: cannot edit files |

![The team page for five agents: a planner, two builders, a reviewer and a tester, each with its coding agent and permissions. Above them is a choice of what the team may do: Safe, Trusted or Full control. Below them is a field to change the team in your own words.](../../assets/readme/new-team.webp)

*This example shows a larger team.*

Above the agents, **What this team may do** is set to **Safe**: the agents ask you when a decision is needed, and you
merge the work. Keep it for your first team. [Choose what the team
may do](./choose-a-team.md#choose-what-the-team-may-do) explains **Trusted** and **Full control**.

You can keep the other settings too. If you have both Claude Code and Codex, click **Use Codex for the reviewer**: a
different coding agent catches different mistakes.

Click **Start 2 agents**.

## 4. Follow the work

The list on the left groups the agents by what they need from you:

| Group | Meaning |
|---|---|
| **Needs you** | The agent cannot continue without you: it has a question, did not start, was paused after a fix that did not work, or reached its own daily limit |
| **Working** | The agent is busy or waiting for another agent. The reviewer shows "Waiting for builder" until there is a change to read |
| **Paused** | The team has reached its [daily limit](./limits-and-schedules.md), or you chose to keep the agent paused. It continues after midnight |
| **Done** or **To review** | The agent has finished. **To review** means it has changes for you to read |

Click an agent to see its live terminal. If a Claude Code or Codex agent started subagents, the list shows how many are
running. Click the clock icon (**Show history**) above the terminal to see the task of each one and how long it has run.

You can close the window: the agents keep running, and Assieme stays in the menu bar.

An agent that shows "Waits to run the full tests" is waiting for its turn, because [full tests and builds run one at a
time](./limits-and-schedules.md#full-tests-and-builds-take-turns). It starts by itself.

### See the whole team

Click **Team overview** below the list of agents, or press **⌥⌘1**. It shows the task and how many tasks are
done. If an agent needs you, its card is here too. When several agents need you, click **Next** on the card to go to the
following one. The tokens used today are in the team menu, beside **Daily limits…**.

Below the card, choose a view:

- **Score** shows each agent over time: when it worked, waited for you, made no progress or received work, and when
  Assieme helped. If the team has run for longer, choose **4 hours** or **Whole day**.
- **Flow** shows which agent handed work to which, and when.

When the team has finished, a card shows the result, with **Review changes** and **View all findings** if there are
changes or [findings](./findings.md) for you to read.

**All terminals** (**⌥⌘2**) shows the terminal of every agent side by side.

### When an agent asks a question

The agent moves to **Needs you**, and its question appears above its terminal. Click one of the answers, or click
the arrow icon (**Write a reply**) to use your own words. If the question has no answer buttons, reply in the terminal.

![An agent's question above its terminal, with a button for each answer and Write a reply. After a click on an answer, the agent continues and finishes its work.](../../assets/readme/needs-you.gif)

*This example comes from a larger team, where one of two builders asks the question.*

### When an agent stops making progress

This works for Claude Code and Codex agents that do not run in a container. For any other agent, check its terminal
yourself.

Assieme steps in when an agent that can edit has not saved an edit or passed a test for 10 minutes. It sends the agent a
message: try a different approach, or say what is blocking you. Reviewers and planners do not edit, so Assieme steps in
when one of them is silent for 10 minutes.

Assieme checks again about 10 minutes later. What happens next depends on the agent:

- **It has gone silent.** Assieme pauses it and moves it to **Needs you**. Click **Give it a hint** to tell it what to
  change, or **Resume without a hint**.
- **It is still working, without an edit or a passing test.** Assieme leaves it running and keeps it in **Needs you**.
  Open its terminal and decide whether it needs help.

Every fix is listed in **Activity**, with its result.

## 5. Review the change

When the builder finishes, it sends its change to the reviewer. Wait until the reviewer has finished too, so that you
see its comments. Then select the builder and click **Review changes**.

Assieme now runs your project's tests on the change together with the newest version of your branch. If another full test
run or a build is going on, it shows "Waiting to run the tests…" first. If it cannot find the test command, it asks you
for it once.

Check three places before you merge:

1. **The checks:** whether the tests pass, whether the change conflicts with your branch, and whether the builder skipped
   or deleted tests. What needs your attention comes first. Click a line with **›** to see its details.
2. **The files:** a note on a file's row, such as **Existing test changed**.
3. **The diff:** the changed lines, with the reviewer's comments beside them.

Assieme can show what the builder did, and the reviewer's comments, only for Claude Code and Codex agents that do not
run in a container. For another agent, read its terminal.

If the change needs more work, send it back:

- **The reviewer left comments:** click **Ask builder to fix 3 comments** (the button shows your own number).
- **The tests fail:** click **Ask builder to fix it**, then **Send to builder**. The request already holds the end of
  the test output. If you choose to merge anyway, Assieme asks you to confirm.
- **The change conflicts with your branch:** click **Ask builder to resolve it**.
- **You want a different change:** open the **•••** menu and choose **Ask for changes**.

## 6. Merge

Click **Merge into main**. The button names the branch that receives the change, so check it first. The change is then
on that branch on your Mac. Assieme does not push it, so push when you are ready.

To open a pull request instead, choose **Open pull request** in the **•••** menu. This pushes the builder's branch. The
pull request goes into the branch you started from; if that branch is not on your git host yet, Assieme pushes it too.
The project needs a remote named `origin`. Assieme creates the pull request with the GitHub tool `gh`. Without `gh`, you
finish it on GitHub's page. On another git host, Assieme pushes the branch and you open the pull request there.

If the team started with unsaved files of yours that you have not committed, the pull request contains them too. Assieme
lists them and asks first. Click **Open pull request** to publish them, or **Not now** to stop.

**If you cannot click Merge,** the reason is above the button, usually with a button for the next step. For a conflict,
click **Ask builder to resolve it**. If the builder has uncommitted edits, click **Ask builder to commit them**.

**If you have uncommitted edits of your own,** you can still merge. Assieme lists the files and asks first. Click
**Commit my edits and merge**, and it commits them to your branch, then merges. It does not ask again about unsaved
files that the team started with and that you have not changed since: it commits those too, and the checks name them. If
you and the builder changed the same lines, click **Ask builder to resolve it**.

### Undo a merge

Merging stops the builder and removes its copy of the project. To reverse the merge, click **Undo** on its row in
**Activity** within 24 hours. The builder's branch and copy come back, and the builder stays stopped until you start it
again.

If Assieme committed your own edits before the merge, **Undo** reverses that commit too, and your edits are uncommitted
again. Edits you made after the merge stay.

Assieme refuses to undo a merge if, since then, you have:

- pushed it
- added a commit or another merge to the same branch
- edited the same lines without committing them (Assieme shows you where)
- started the builder again, or started another team with a `builder` in the same project

If **Undo** has ended and the team is still running, click **Remove it from main…** on the same row. An agent takes the
change out in its own copy, and you review and merge the result.

## 7. Stop the team

The reviewer keeps running after the merge. Choose **File › Stop Team…** or press **⌘.**, then click **Stop team**. Work
you have not merged stays in each agent's copy, ready to review.

The team's page then shows when it stopped and what it did. Click **Review ›** beside an agent to read its changes. To
continue, click one of these:

- **New team** starts another team.
- **Bring back** returns Claude Code and Codex agents to their own conversations.
- **Start fresh** gives the same task to new conversations.

### Bring a team back

When no team is running, the list shows your **Recent teams**. Click **Bring back** beside one. Claude Code and Codex
agents return to their own conversations and changes, and an agent that was waiting for your answer asks its question
again. To give every agent a new conversation instead, open the team's **•••** menu and choose **Start fresh**. If only
**Start fresh** is offered, Assieme cannot return that team to its conversations. Work you have not merged is under
**To review**, above the recent teams.

To bring back one agent that you stopped, select it and click **Bring back**.

## Next steps

- [Answer agents](./answer-agents.md): permission requests, messages, and answers the whole team can use.
- [Review and merge](./review-and-merge.md): every check, and why a merge can be refused.
- [Choose a team and coding agents](./choose-a-team.md): when to add an agent, and which coding agent to use.
- [How Assieme spots and fixes stuck agents](./stuck-agents.md): what Assieme does by itself, and how to change it.
- [Limits and schedules](./limits-and-schedules.md): set a daily token limit before you start a larger team.
- [Troubleshooting](./troubleshooting.md): what each message means, and what to do about it.
