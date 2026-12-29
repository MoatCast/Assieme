<p align="center">
  <img src="assets/readme/icon.png" width="112" alt="">
</p>

<h1 align="center">Assieme</h1>

<p align="center">
  <strong>Coding agents you don't have to watch.</strong>
</p>

<p align="center">
  Assieme is a free, open-source desktop app for Mac that runs multiple Claude Code and Codex agents in parallel, as one team.
  The optimisations are built in: it helps stuck agents, holds back needless messages and tests the work before you merge it.
</p>

<p align="center">
  <a href="https://github.com/MoatCast/assieme/releases/latest"><strong>Download for Mac</strong></a>
  &nbsp;·&nbsp; <a href="https://assieme.dev">Website</a>
  &nbsp;·&nbsp; <a href="https://github.com/MoatCast/assieme/releases">Release notes</a>
  &nbsp;·&nbsp; <a href="https://github.com/MoatCast/assieme/discussions">Discussions</a>
  &nbsp;·&nbsp; <a href="CONTRIBUTING.md">Contributing</a>
</p>

<p align="center">
  <img src="https://img.shields.io/github/v/release/MoatCast/assieme?style=flat-square&color=2747D9&label=release" alt="Latest release">
  <img src="https://img.shields.io/badge/macOS-Apple%20silicon-2747D9?style=flat-square" alt="macOS on Apple silicon">
  <img src="https://img.shields.io/badge/licence-Apache--2.0-2747D9?style=flat-square" alt="Apache-2.0 licence">
  <a href="https://assieme.dev/docs/"><img src="https://img.shields.io/badge/docs-assieme.dev-2747D9?style=flat-square" alt="Documentation on assieme.dev"></a>
</p>

<p align="center">
  <img src="assets/readme/overview.gif" width="880" alt="A team of five agents adds discount codes to a checkout. A timeline shows when each agent works. builder-1 makes no progress for 10 minutes, so Assieme asks it to try another way, and marks it as fixed. builder-2 asks a question, and one click answers it. At the end, the team has 2 changes to review, both with passing tests, and 3 open findings.">
</p>

Assieme means "together" in Italian. You do not need to know how to set up or tune a team of agents: describe the task,
and Assieme sets up the team and gives each agent its instructions. Each agent has a live terminal, and each one that
edits works on its own branch in its own git worktree, a separate copy of your project.

Your agents are also a band. Each one is a small pixel-art musician that plays while it works, rests when it is idle and
raises a hand when it needs you.

## How it works

<table>
<tr>
<td width="50%" valign="top">
<a href="assets/readme/new-team.webp"><img src="assets/readme/new-team.webp" alt="A new team for the task: a planner, two builders, a reviewer and a tester, each with its coding agent and permissions. Above them, a choice of what the team may do: Safe, Trusted or Full control. Below them, a field to change the team in your own words, and what Assieme does for the team."></a>
<br><strong>1. Start a team</strong><br>
Describe the task and start with a builder and a reviewer, or let Assieme suggest a team for the task. Change it in
your own words before it starts.
</td>
<td width="50%" valign="top">
<a href="assets/readme/needs-you.gif"><img src="assets/readme/needs-you.gif" alt="builder-2 asks whether a discount code should work in capitals and small letters alike. A click on Yes, both work answers it. The agent then updates the code and finishes, with 1 change to review and 42 tests that pass together with main."></a>
<br><strong>2. Answer when an agent asks</strong><br>
An agent with a question goes to the top of the list. Answer with one click, or write a reply.
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="assets/readme/findings.webp"><img src="assets/readme/findings.webp" alt="The Findings page lists three problems by priority. The first, an order saved even when the payment fails, shows the code, who found it, and how the tester confirmed it."></a>
<br><strong>3. Read what the agents found</strong><br>
Each problem has its file, its priority and whether another agent confirmed it. An agent cannot confirm its own
finding. Turn a problem into a task for an agent.
</td>
<td width="50%" valign="top">
<a href="assets/readme/merge.gif"><img src="assets/readme/merge.gif" alt="A review of builder-2's change: 42 tests pass together with main, and it lists the three changed files. After a click on Merge into main, Assieme asks to commit the person's own edits first, shows each step, and then offers Undo, which reverses both."></a>
<br><strong>4. Check the work and merge it</strong><br>
Assieme runs your tests on the change together with your branch, and shows whether the agent's own run passed after
its last edit. Your uncommitted edits do not block a merge: Assieme commits them once you agree. One Undo reverses both,
for up to 24 hours.
</td>
</tr>
</table>

## Optimisations built in

A team of agents can lose time and tokens when one gets stuck or keeps interrupting another. Assieme handles this for
you, with no setup.

<p align="center">
  <a href="assets/readme/fixing.gif"><img src="assets/readme/fixing.gif" width="760" alt="builder-1 runs the same failing test again and again. After 10 minutes without progress, Assieme asks it to try another way and checks the result. The agent finds the real cause, all 42 tests pass, and the agent list shows: Fixed by Assieme."></a>
</p>

- **Helps a stuck agent.** When an agent makes no progress for 10 minutes, Assieme asks it to try another way, then
  checks for up to 10 minutes whether that worked. If it did not, Assieme asks you, and pauses the agent unless it is
  working again.
- **Prevents needless wake-ups.** Each message makes an agent read its whole memory again. When one agent keeps waking
  another that has no new work, Assieme holds its routine messages for up to 20 minutes and delivers them together.
  Questions go straight through.
- **Can free up memory.** When an idle agent's memory is over 75% full, Assieme can have the agent summarise it to make
  room. This is off until you turn it on, as small details can be lost.
- **Runs full tests in turn.** Full test runs and builds of all teams on this Mac wait in one queue.
- **Starts every agent with good habits.** Each agent gets instructions for its role and permissions: a builder
  runs only the tests that matter until the work is done, never weakens a test, and asks after five failed fixes.

The fixes work for Claude Code and Codex agents. Each one is listed with its result. In Settings, you can switch each fix
to "Ask first" or "Off", and read and change each line of the instructions for a role.

## Also in Assieme

- **Teams come back.** Bring a team back after a restart or a crash, or after you stopped it yourself. Claude Code and
  Codex agents return to their own conversations.
- **Use it from Claude Code or Codex.** Add the plugin in Settings › General, or [from
  GitHub](https://assieme.dev/docs/control-from-claude-code-or-codex/#add-the-plugin-from-github), then ask a session to
  start a team, follow it and merge its work. Starting agents and merging ask you first, unless Claude Code is in auto mode.
- **Run agents elsewhere.** Use a Linux server or a second Mac over SSH, in the same window.
- **Limit what a team uses.** Set a daily number of tokens for a team or an agent. At the limit, the agents pause and
  you decide whether they carry on.

## Get started

You need a Mac with Apple silicon and at least one coding agent: Claude Code, Codex, Gemini CLI, OpenCode, Grok
Build (formerly Cursor) or Antigravity. Claude Code and Codex have the most complete support.

1. **[Download Assieme](https://github.com/MoatCast/assieme/releases/latest)** and drag it to Applications, or run
   `brew install --cask moatcast/assieme/assieme`.
2. **Open it.** Assieme finds your coding agents and uses your own sign-ins and plans. Several
   agents use a plan faster than one, so start small or set a daily limit.
3. **Choose a project, describe the task and start the team.**

Or paste this into Claude Code or Codex:

```text
Install Assieme and its plugin on this Mac. Follow https://assieme.dev/install.md
```

<details>
<summary>What works with each coding agent</summary>

| | [Claude Code](https://github.com/anthropics/claude-code) and [Codex](https://github.com/openai/codex) | [Gemini CLI](https://github.com/google-gemini/gemini-cli), [OpenCode](https://opencode.ai), [Grok Build](https://docs.grok.com/build/overview) (formerly Cursor) and [Antigravity](https://antigravity.google) |
|---|---|---|
| Live terminal, questions and messages | Yes | Yes |
| Own copy, review, tests and merge | Yes | Yes |
| Runs most commands without asking you | Yes | No |
| Spots and helps a stuck agent | Yes | No |
| Shows evidence of what the agent did | Yes | No |
| Returns to its conversation when you bring it back | Yes | Grok Build only |

Assieme can also check each claim in an agent's closing message against that evidence. This is off until you choose what
does it: your Claude plan or a model you run yourself.

For an agent in a container, Assieme does not spot when it is stuck, check what it says or run its tests. Gemini CLI
needs a paid API key or a company licence. Assieme works with Grok Build 2 and with the older Cursor CLI, and uses Grok
Build when both are installed. In a container it uses the Cursor CLI.

</details>

<details>
<summary>Command line</summary>

For scripts and power users: install it from Settings › General › Command line tools in the app.

```bash
assieme status                  # your recent Claude Code and Codex sessions: working, stuck, waiting on you
assieme team status             # the agents of every team on this Mac
assieme team start <team-folder> --task "Add retries to the payment client"   # a folder with a team.toml
assieme team stop <team>
```

</details>

<details>
<summary>Build from source</summary>

You need Node, Rust, [just](https://github.com/casey/just), [Zig](https://ziglang.org) 0.16 (for the terminal library)
and `cargo install --locked cargo-zigbuild` (for the Linux builds remote machines use).

```bash
export ZIG="$(command -v zig)"       # the full path of Zig 0.16
git clone --recurse-submodules https://github.com/MoatCast/assieme.git
cd assieme/runtime && just check     # optional: the tests, which also need cargo-nextest and cargo-deny
cd ../app && npm install
sh scripts/bundle.sh                 # builds the runtime into the app
npx tauri build --bundles app
open src-tauri/target/release/bundle/macos/Assieme.app
```

</details>

## Safe by default

- **Your branch changes only when you merge,** and agents cannot use `git push`, unless you give a team Full control.
  Then the agent at the top of the team, or one that works alone, merges and pushes without asking you. Assieme runs the
  full tests before such a merge, if the project has any. These limits prevent mistakes; they are not a security
  boundary. For stronger isolation, run an agent in a container. [Read about
  permissions](https://assieme.dev/docs/permissions-and-privacy/).
- **No telemetry, no account and no Assieme server.** Your code goes only to the agents and AI models you use, your git
  remote, and the machines and assistants you connect.

## Contributing

Feedback, feature requests and bugs go in [issues](https://github.com/MoatCast/assieme/issues/new/choose), and questions in
[Discussions](https://github.com/MoatCast/assieme/discussions). See [CONTRIBUTING.md](CONTRIBUTING.md) for code, and
[SECURITY.md](SECURITY.md) to report a security problem.

## Licence

[Apache-2.0](LICENSE). The runtime in `runtime/` is a fork of [herdr-core](https://github.com/herdrdev/herdr-core), also
Apache-2.0.
