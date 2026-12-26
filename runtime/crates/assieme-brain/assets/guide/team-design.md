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
