# Security

Assieme starts coding agents on your computer and can send them input, so security reports matter even at this early
stage.

**Please don't report a vulnerability in a public issue.** Use
[GitHub's private reporting](https://github.com/MoatCast/assieme/security/advisories/new) instead, and include the steps
to reproduce it and what an attacker could do.

Fixes go into the next release, which the app installs through its own update. Older releases are not patched.

## What to keep in mind

- Agents run as your user, with your user's access. Assieme's rules are instructions to the agents, permission settings
  of each coding agent and sandbox settings for read-only roles, not a security boundary.
- Every agent without Full control gets a git setting that makes `git push` fail. This is a guard rail, not a security
  boundary: it doesn't stop deploy tools, some GitHub API calls (`gh api` with fields and no method, for instance), or an
  agent that deliberately clears the setting. It also doesn't apply when the repository or your git settings give a
  remote its own push address.
- An agent with Full control can install packages, go online, push, publish releases and close programs. The agent at
  the top of such a team, or one that works alone, is told to decide, merge and push without asking you. Assieme's own
  merge runs the full tests first and refuses if they fail, but it goes ahead when the project has no tests, and a plain
  `git merge` or `git push` skips that check. Undo doesn't reverse a push. Text that an agent reads can influence what
  it does, so use Full control only where you accept that work reaches your remote before you have read it. See
  [Permissions and privacy](https://assieme.dev/docs/permissions-and-privacy/).
- Assieme checks sign-in by running each agent's status command with its output discarded. It never reads or stores
  agent tokens.
- When you use Assieme from another app, asking you first happens in the MCP server, and not while Claude Code is in
  auto mode. Assieme's local service needs a key for calls that change its state, and refuses them from the terminal of
  a team's agent. This is a guard rail, not a security boundary: a program already running as your user can read the
  key, and an agent's process that detaches from its terminal isn't recognised.
- A scheduled run starts its team at the set time without asking again, with the agents, models and permissions
  you chose when you set it up. With Full control, it can also merge and push its work. A live preview runs the
  project's own dev script, after asking you, so it runs that project's code on your Mac.
- Agents' output, and anything they read, can be untrusted. Treat what they say with the same care as any input from the
  web.
