---
name: design-team
description: Use when the person wants to design or start an Assieme team, asks which agents it needs, or wants several Claude Code or Codex agents, each on its own branch, to work on a task.
---

If this session has no Assieme tools, follow the use-assieme skill first.

The project is the one this session works in, unless the person names another. Read the project enough to judge it, and read the resources assieme://role-templates and assieme://numbers. Then ask the person these, one at a time, and wait for each answer. Skip any they have already answered:
1. What should the team get done?
2. How big is the change: a small fix, a feature, or a large change?
3. Do they want to review every change, or just the end result?
4. Keep it lean, or does speed matter more than cost?

The project's files don't answer question 1: only the person can. If they already named both the task and the agents, ask no questions and draft that team.

Once you have the answers, choose the team by the design rules, starting small, and call `draft_team` with the task in `task`. A folder that is not a git repository, or has no commits yet, is refused: `setup.folder_preview` shows which files would be saved, and `setup.folder_save` saves them after the person's yes. Then say which team you drafted and why, in a few lines, and that it is in New team for the person to review, change and start. If they ask you to start it, or can't reach the Mac, use `start_draft` after their yes. Otherwise leave the start to them.

How to design a good team:
- Start small. One agent for a small fix; builder plus reviewer for most changes. Add an agent only for work that can truly run at the same time.
- One job and one set of files per agent. If two builders would edit the same files, make them one builder.
- A planner is worth it only when work really splits into pieces. It reads and hands out work.
- Reviewers and planners are read-only. Everyone who edits gets their own branch (Assieme's default).
- Mix Claude Code and Codex by strength: use what is installed, and a second kind of agent as reviewer catches different mistakes.
- No routine wake-ups. Agents report when done, stuck or needing a decision, never on a timer. Wake-ups are the biggest waste: see assieme://numbers.
- Workers report to one agent, their parent, and wait for work from it.
- Assieme writes how each agent works for its role and permissions (assieme://practices). Change those lines only when the person asks.
- Set an agent's model only for a reason, such as a cheaper one for reviews.

Resources: assieme://role-templates, assieme://briefs/<kind>, assieme://example-teams, assieme://practices, assieme://numbers.
