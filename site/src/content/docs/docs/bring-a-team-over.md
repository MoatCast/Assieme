---
title: Bring a team over from another tool
description: Continue work you started in Conductor, Vibe Kanban, Claude Squad or herdr, without moving any files.
---

If you already run agents in another tool, Assieme can continue their work. It looks for:

- **Conductor**, **Vibe Kanban** and **Claude Squad** workspaces
- **herdr** workspaces that herdr saved. You can also choose a herdr launch script yourself
- other git worktrees with new work, where Claude Code or Codex ran in the last 30 days

Assieme only reads the other tool's files. It does not change or delete them.

## Before you start

Stop the agents in the other tool. Two agents in one folder would overwrite each other's work. If an agent you bring
over is still running there, Assieme says so and **Start** stays off. Stop it in the other tool, then click **Check
again**. If an agent starts running in a workspace after that, Assieme leaves that workspace out when you click
**Start**. Assieme cannot check this for a herdr launch script.

In Claude Squad, pause each session. Assieme treats a session as running until it is paused. Pausing removes the
session's folder and keeps its branch, so the agent continues from that branch in a new copy and starts a new
conversation.

## Bring the work over

1. Open **Bring your team over**:
   - The first time you open Assieme, click **Moving from another tool?**.
   - Later, open a new team, click the project, and choose **Bring your team over from another tool**.
2. Find your project in the list and click **Bring over**. If it is not there, click
   **Choose a folder or launch script…**, then **Choose a folder…**.
3. Choose which workspaces to keep. Assieme leaves out those with no new work.
4. Click **Continue**.
5. Check each agent, then start the team.

Agents do not start before the last step.

If your project folder has uncommitted files, Assieme shows the task page after step 4. Agents that get a new copy start
with these files, except files that look private. To choose the files, click **Show files**. To start without them,
clear the box **Include 5 unsaved files** (the box shows your own number). Then click **Continue**, or **Continue
without a task**. These files are separate from the changes in your workspaces, which stay where they are.

## What each workspace becomes

Each workspace becomes one builder that continues in the same folder, on the same branch. Assieme does not copy or move
files. If the folder no longer exists, the agent gets a new copy and a new branch that starts from its old one, and
starts a new conversation. The old branch stays as it is.

| | What happens |
|---|---|
| Commits and uncommitted changes | They stay in the folder |
| The conversation | Claude Code and Codex agents continue it, if Assieme finds it. Other agents start a new one |
| The model | Kept, if Assieme can use it |
| Tasks in Vibe Kanban | They become cards on the team's board, except cancelled ones. An agent's task becomes its instructions |
| Permissions | Every agent starts at **Safe**. Wider permissions do not carry over |
| Environment variables | They do not carry over |

If Assieme does not know which coding agent worked in a folder, it chooses Claude Code. You can change it before you
start.

### Scripts from Conductor and Vibe Kanban

| Script | What it does in Assieme |
|---|---|
| Setup | Runs in each new copy that Assieme makes. It does not run in the folders you bring over, which are already set up |
| Run | Becomes the command for a preview |
| Cleanup | Runs before Assieme removes one of its own copies, after you merge or discard the work. It does not run in the folders you bring over. It is off until you turn it on |

The setup script is on when the page opens. Read it with **Show script**, if that is offered, and clear its box if you
do not want it to run.

## Bring over a herdr team

A herdr team works differently, because it can be read only from a saved workspace or a launch script. To use a script,
click **Choose a folder or launch script…** below the list, then **Choose a launch script…**.

- **Each agent gets a new copy and a new branch,** made from the branch that is open in your project folder. Merge the
  work you need into that branch first. Work that is only on an agent's old branch stays there.
- **Each agent starts a new conversation.** From a launch script, its instructions and model come over if Assieme can
  read them. A saved workspace does not contain them, so each agent gets Assieme's standard instructions and the default
  model. Check them before you start.
- **Only Claude Code and Codex agents come over.** The page lists the others as left out. You can add them again as new
  agents.
- **The page says what does not carry over,** such as environment variables and settings for one agent.

To leave some agents out, clear their boxes. If the page shows them as one group, click **Choose agents** first.

## Undo it

Open **Activity** and click **Undo** within 24 hours. Assieme stops the team, forgets it and removes the files it added
to the other tool's folders. The branches, commits and folders stay, including the new copies made for a herdr team.

## Next step

[Choose a team and coding agents](./choose-a-team.md): add a reviewer to the agents you brought over.
