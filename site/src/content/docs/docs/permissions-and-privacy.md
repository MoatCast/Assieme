---
title: Permissions, privacy and security
description: What an agent may do on your Mac, how firmly each limit holds, and where your code and data go.
---

Agents run as you: their programs start with your user account and its access to files. Assieme limits them with
permission levels, separate copies of the project and, if you choose it, a container. This page explains what each one
stops, and what it does not.

## Choose a level

Each agent has a permission level. On the team page, **What this team may do** sets it for the whole team: **Safe**,
**Trusted** or **Full control**. To set it for one agent, click the level in its row, for example **Safe**. To start
every new team at another level, open **Settings › Team rules** and choose it under **What new teams may do**.

To change it after the team has started, open the agent's **•••** menu, choose **Agent details**, pick another level
beside **Permissions**, and click **Save**. The change reaches the agent at its next task, not in the middle of its
work. An agent that has no branch of its own, such as a reviewer or planner, stays at Read only. If other agents report
to it, you can also give it Full control.

| | **Safe** | **Read only** | **Trusted** | **Full control** |
|---|---|---|---|---|
| Read the project and run tests | Yes | Yes | Yes | Yes |
| Edit files and commit on its own branch | Yes | No | Yes | Yes, if it has a branch |
| Run common install commands, such as `npm install` | No | No | Yes | Yes |
| Run common download and network commands, such as `curl` | No | No | Yes | Yes |
| Read passwords and keys | Blocked, except in Codex | Blocked, except in Codex | Blocked, except in Codex | Blocked until you allow it, except in Codex |
| Push, tag or merge | No | No | No | Yes |
| Merge a pull request or publish a release, with `gh` | No | No | No | Yes |
| Close programs by name, with `pkill` or `killall` | No | No | No | Yes |

Safe is the default for agents that edit. Read only is the default for reviewers and planners. Use Trusted only when the
task needs new packages or the network. Read [Full control](#full-control) before you choose that level.

"Passwords and keys" means `~/.ssh`, `~/.aws`, `~/.config/gcloud`, `~/.azure`, `~/.gnupg`, `~/.netrc` and the macOS
keychain. Other places are not protected, such as a `.env` file in the project, `~/.npmrc` or your GitHub command line
sign-in.

When you choose the project folder, Assieme leaves unsaved files that look private out of the agents' copies, such as
`.env`, `*.pem` and `*.key` files. If the agents need one, tick its box, or click **Show files** and tick it when there
are several. Each agent then gets a copy, and Assieme does not save the file in git. Leaving a file out does not
lock it: an agent can still read the original in your project folder. A file that is already in git is in every copy.

### Full control

A team with Full control finishes the whole job without asking you. Choose it only where you accept that work reaches
your branch and your git remote before you have read it.

**Who merges and pushes.** The lead: the agent that reports to no other agent, or one that works alone. It must have
Full control itself. Assieme merges and pushes for no other agent. The lead also decides open questions and answers the
other agents. It is told to ask you only for what you alone can give, such as a sign-in.

**What the other agents may do.** At Full control they can also install packages, go online, push, publish releases and
close programs. They are told to decide questions about their own part themselves, to ask the lead about the rest, and to
leave merging and pushing to it. That is an instruction: their level does not block `git push` or `git merge`. If the
lead does not have Full control but a builder does, the builder can push its own branch, and you merge its work in
Review.

Each agent with Full control is also told not to force-push, spend money, close programs that it did
not start, or delete work that it did not create, unless the task asks for it. This is an instruction too, not a block.

**What must be true before a merge.** Assieme merges for the lead only if:

- the lead names the agent's newest commit, and the agent's copy has no uncommitted changes
- the work does not conflict with your branch, or change a file in which you have uncommitted edits
- the full tests pass on the result of the merge: the work together with your branch. These are
  [the tests that a review runs](./review-and-merge.md#how-the-tests-run)

If the project has no tests that Assieme can find, it merges without them and says so in **Activity**. The lead is told
to wait for the reviewer's approval, but Assieme does not check that it did. These checks apply to merges that Assieme
makes. An agent that runs `git merge` or `git push` itself skips them, and Assieme cannot undo the result.

**What a push publishes.** Assieme pushes the branch that received the work to `origin`, never by force. Commits of
your own on that branch go with it. Assieme refuses if the new commits contain a file that git ignores in your project
folder, or a private file that you included for the team.

**Undo.** You can undo a merge from **Activity** for 24 hours, or until it is pushed or the branch gets another
commit. A push has no **Undo**. After a push, you can still have the change taken out in a new commit.
[When an agent merges for you](./review-and-merge.md#when-an-agent-merges-for-you) explains both.

**What stays blocked.** Two limits hold at this level too:

- **Passwords and keys.** To open these folders to one agent, click its level and choose **Allow folders with passwords
  and keys…**, then **Allow**. The agent could then sign in as you. Choosing another level closes them again.
- **Assieme's own commands.** See [Controlling Assieme](#controlling-assieme).

Assieme neither blocks nor allows the commands that delete a release, or edit, rename, archive or delete a repository,
and `gh api` with a method that writes. Claude Code and Codex decide about them in their automatic mode. The other
coding agents ask you.

**Which coding agents can have it.** All of them. Claude Code and Codex suit it best, because the others still ask you
about each command that no rule names. Antigravity can merge through Assieme only after you
[connect it](./choose-a-team.md#notes-on-each-one).

### Allow or block one command

To block one more command, or to allow one that the agent would otherwise ask about, add a rule. A rule cannot allow a
command that the level blocks, such as `npm install` or `curl` at Safe. For those, choose Trusted. At Full control, a
rule can block a command that the level allows, such as `pkill`. A rule does not stop the merges and pushes that Assieme
makes for the lead.

To add a rule:

1. On the team page, click the agent's permission level, for example **Safe**, and choose **Block a program…**. You can
   also allow a program there. For an agent that has already started, open its **•••** menu, choose **Agent details**,
   click the level beside **Permissions**, and choose **Your own rules…**. Click **Save** in the panel at the end.
2. Under **Add a rule**, describe the rule in your own words, for example "Don't run the cloud launcher", and click
   **Add**.
3. Assieme asks your own Claude Code or Codex which command you mean, and shows the rule it becomes.
4. If the rule is right, click **Add** again, then **Save**.

A rule matches the program that runs, not text that mentions it. You cannot add a rule that allows `git push`, `pkill`
or `killall`, a GitHub command that merges or publishes, or a program such as `bash` that can run any other command.

## How firmly a limit holds

Assieme writes each level into the coding agent's own permission settings, and the coding agent applies it. The limits
prevent mistakes. They are not a security boundary: an agent that sets out to avoid them can find another way, for
example by calling the network from a script.

The coding agents differ in these ways:

- **Files outside the agent's copy.** Safe, Trusted and Full control do not lock an agent into its copy. Codex can write
  to any file that you can. In Claude Code, the automatic mode decides. The other coding agents ask you.
- **Commands that no rule names.** In Claude Code and Codex, the agent's automatic mode allows or refuses them. The
  other coding agents ask you.
- **Passwords and keys.** Claude Code blocks its file tools and the commands that name these folders. Gemini CLI,
  OpenCode, Grok Build and Antigravity block their file tools and the `security` command. Codex blocks only the `security`
  command, which reads the keychain.
- **The network.** At Safe and Read only, Assieme blocks a list of common commands, not every connection. At these
  levels it also blocks the tool that Gemini CLI, OpenCode, Grok Build and Antigravity use to open web pages. It does not
  block the web tools of Claude Code or Codex, or any agent's web search.
- **Read only.** In Claude Code and Codex, a macOS sandbox also refuses changes that a command tries to make to the
  project's files. Codex can ask to run a command outside its sandbox, and its automatic reviewer decides. MCP servers
  run outside the sandbox. Grok Build 2 runs entirely inside a macOS sandbox at this level, which refuses changes to the
  project and to your home folder, except Grok Build's own folder. In the other coding agents, only their own settings
  protect the files. Tests that must write files inside the project can fail at this level. An agent without a branch
  has the same sandbox at Full control.

If Assieme does not recognise the installed version of Grok Build, it does not start the agent and says why.

At Safe, Trusted and Full control, a Codex agent with its own branch runs outside its own sandbox, because the sandbox
stops many builds. Its rules still apply.

### Pushing

This part describes every level except [Full control](#full-control).

Every agent gets a git setting that makes `git push` fail. It does not stop a deployment tool, or a remote that has
its own push address in your git settings.

Assieme also blocks the GitHub commands that merge a pull request, publish or change a release, or edit, rename, archive
or delete a repository, and `gh api` with a method that writes, such as `-X PUT`. Other GitHub commands still work, such
as `gh pr view`, and so does a `gh api` call that writes without naming a method.

A Claude Code or Codex agent also cannot use git to change commits or files in your project folder or in another agent's
copy, for example with `git commit`, `git reset` or `git checkout`. A command that reaches the folder through a variable
or from inside a script is not recognised. The other coding agents do not have this block.

### Controlling Assieme

An agent in a team cannot control Assieme. Assieme refuses commands from an agent's terminal that would start or stop
agents, answer a permission request, merge work or change settings, and you cannot add a rule that allows them. The
exception is the lead of a team with [Full control](#full-control), which can have Assieme merge and push its team's
work. This prevents mistakes. A program that detaches from the agent's terminal is not recognised.

## Run an agent in a container

A container is the strongest limit Assieme offers. The agent sees its own copy of the project and none of your other
files. Use one when an agent works with code or web pages you do not trust.

1. Install [Docker Desktop](https://docs.docker.com/desktop/setup/install/mac-install/) and open it.
2. On the team page, click **•••** in the agent's row and turn on **Run in a container**.
3. The first time you use a coding agent in a container, click **Download and build** in the agent's row. This
   downloads about 1.5 GB. Each coding agent has its own container.

The agent signs in once for each project, inside the container. For Codex, Gemini CLI and OpenCode, you can turn on
**Let it use my Codex sign-in** instead (the name matches the coding agent). The container then gets your sign-in file,
read only.

A container has costs:

- It can still use the network. The agent's level is the only limit on that.
- Assieme cannot read what the agent did, so it does not spot when it is stuck or check its claims.
- Assieme does not run its tests or start a preview on your Mac, and you resolve merge conflicts yourself.
- You merge its work yourself in Review, also when the lead has Full control.
- Antigravity cannot run in a container.

## Where your code goes

Assieme has no account, no telemetry and no server. Your code goes only to:

- **The coding agents you run**, under the terms of your plan with each one.
- **Your git remote**, when you push or open a pull request, or when an agent with Full control pushes.
- **A machine you connect over SSH**, when agents run there.
- **An assistant you connect**, such as a Claude Code session. It can read your agents' terminals,
  changes and recorded steps when you ask it to.
- **A computer you pair** to check what agents say. It gets the closing message of an agent. Without Tailscale, the
  connection is not encrypted.

Assieme also uses your own Claude Code or Codex for small jobs, such as suggesting answers to a question, turning your
words into a rule, changing a team or improving an agent's instructions. That text goes to Anthropic or OpenAI, as in
any session you start yourself.

The [closing message check](./how-it-checks-claims.md#choose-who-reads-the-message) is off until you choose a model.
Choose it, or turn it off, in **Settings › Privacy** under **Check what agents say**. The model can run on your Mac, on
another computer of yours, or be your Claude plan. For another computer, click **Pair a computer…** first. Assieme keeps
that computer's address and key on your Mac.

Assieme contacts GitHub to look for updates. The [privacy policy](./privacy-policy.md) has the full list.

## What Assieme keeps on your Mac

Assieme reads the logs that the coding agents already save on your Mac. **Settings › Privacy** lists the main items that
Assieme itself keeps:

- **Activity**, for 30 days: which agent did what, why, and the answers you gave. To delete it now, click **Clear…**
  beside **Activity**, then **Clear activity**.
- **Messages that wait** for an agent, until they are delivered.
- **The latest report** of an agent that is blocked, until it continues.

The page also lists **Agent logs**. Assieme keeps them in `~/.local/state/assieme` and uses them to spot stuck agents.
They can hold commands, parts of their output, error messages and the closing messages of Claude Code and Codex agents.
They stay on your Mac, up to 100 MB, and the oldest are removed first. Clearing the activity does not delete them. To
delete them, click **Delete…** beside **Agent logs**, then **Delete logs**. You cannot undo this. The logs that
Claude Code and Codex save themselves stay.

Commands can contain passwords, so in most places Assieme's window shows only the names of programs and files. Two
places show the whole command: a permission request, so that you can judge it, and a step you open in Review. To see
whole commands everywhere, turn on **Show commands in full** in **Settings › Privacy**. The agent's terminal always
shows them.

Assieme checks whether a coding agent is signed in, but does not read or store its password or token.

## Reduce the risk

- Keep Safe or Read only unless the task needs more.
- Give Full control only in a project with good tests, where work may be pushed before you have read it.
- Read a command before you allow it.
- Read a change before you merge it, above all one that edits build scripts or dependencies.
- Treat what an agent says as you would treat a web page. It may repeat instructions from a file or page it read.
- For code you do not trust, use a container.

To report a security problem, use [GitHub's private form](https://github.com/MoatCast/assieme/security/advisories/new),
not a public issue.

## Next step

[Choose a team and coding agents](./choose-a-team.md): what Assieme can do with each coding agent.
