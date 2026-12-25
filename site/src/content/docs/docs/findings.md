---
title: Findings
description: Read the problems your agents report, see which ones another agent confirmed, and turn them into tasks.
---

A finding is a problem that an agent found in your project, such as an order that is saved even when the payment fails.
Agents report findings to Assieme, so you do not have to look for them in a terminal. A team that only reads your code
reports its results this way too.

![The Findings page lists three problems by priority. The first, an order saved even when the payment fails, shows the code, who found it, and how the tester confirmed it.](../../assets/readme/findings.webp)

## Who reports and confirms a finding

Any agent in the team can report a finding. It gives a title, a priority (**High**, **Medium** or **Low**), the file and
line, and what goes wrong.

Another agent can then try the problem itself and record whether it confirmed it, with what it ran and saw. An agent
cannot confirm its own finding, or check its own fix. A finding that no other agent has confirmed can still be right, so
read it yourself.

A reviewer's comments on another agent's change are not findings. They appear in the
[review of that change](./review-and-merge.md#read-the-changed-lines).

## Open the Findings page

In **Team overview**, click **View all findings**. You can also click an agent's line in the list, such as
**3 findings ›**, or **View findings** on the card of an agent that has finished.

Open findings come first, with the highest priority at the top. Fixed and ignored findings follow. A new team starts
with an empty list.

## Read a finding

Select a finding to see the explanation, the lines of code as they were when it was reported, and **Who checked it**. If
a check has a recorded step, click it, such as **Step 21**, to see the command and its output. **Open in editor** opens
the file.

The line under each title gives its state:

| Line | Meaning |
|---|---|
| **Not confirmed by another agent** | Only the agent that reported it has seen the problem |
| **Confirmed by tester** | Another agent tried it and saw the problem |
| **tester could not reproduce it** | Another agent tried it and did not see the problem |
| **Fix not checked** | The task for the fix is in **Review** or **Done**, but no other agent has checked it |
| **Fix checked by tester** | Another agent tried the fix, and the problem is gone |
| **Not fixed, checked by tester** | Another agent tried the fix, and the problem is still there |
| **Closed by you** | You moved its task to **Done** |

## Turn findings into tasks

1. Select a finding and click **Add task…**. For several findings, tick them and click **Add 2 tasks…** (the button
   shows your own number). Each finding becomes its own task on the **Board**.
2. Check the title and notes. Assieme fills them in from the finding. If another agent confirmed it, the notes also ask
   that agent to check the fix.
3. Choose the agent that gets the task, or leave it for later. An agent that only reads cannot be chosen. If no agent in
   the team can edit files, click **+ Add agent**.
4. Click **Add task**.

The finding then shows where its task is, such as **Task: Doing, builder**. To take the task back, click **Remove
task**. An agent that was already told stops working on it, and its edits stay in its copy.

## When a finding is fixed

A finding counts as fixed when its task reaches **Review** or **Done**, or when another agent has checked the fix. If
that agent says that the problem is still there, the finding stays open until a later check passes or you move the task
to **Done**.

Fixed does not mean merged. Click **Review changes** to read the fix and merge it. If you discard the fix, the finding
opens again and its task goes back to **To do**.

## Ignore a finding

Click **Ignore this finding**, or tick several and click **Ignore 2 findings**. They stay at the end of the list, marked
**Ignored by you**. Click **Undo** beside one to open it again. A finding that has a task cannot be ignored until you
remove the task.

## Next steps

- [Review and merge](./review-and-merge.md): check a fix before it reaches your branch.
- [Choose a team and coding agents](./choose-a-team.md): add a reviewer or a tester that can confirm findings.
