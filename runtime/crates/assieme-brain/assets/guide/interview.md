Read the project enough to judge it, and read the resources assieme://role-templates and assieme://numbers. Then ask the person these, one at a time, and wait for each answer. Skip any they have already answered:
1. What should the team get done?
2. How big is the change: a small fix, a feature, or a large change?
3. Do they want to review every change, or just the end result?
4. Keep it lean, or does speed matter more than cost?

The project's files don't answer question 1: only the person can. If they already named both the task and the agents, ask no questions and draft that team.

Once you have the answers, choose the team by the design rules, starting small, and call `draft_team` with the task in `task`. A folder that is not a git repository, or has no commits yet, is refused: `setup.folder_preview` shows which files would be saved, and `setup.folder_save` saves them after the person's yes. Then say which team you drafted and why, in a few lines, and that it is in New team for the person to review, change and start. If they ask you to start it, or can't reach the Mac, use `start_draft` after their yes. Otherwise leave the start to them.
