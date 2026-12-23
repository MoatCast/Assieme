<p align="center">
  <img src="assets/readme/icon.png" width="112" alt="">
</p>

<h1 align="center">Assieme</h1>

<p align="center">
  <strong>Coding agents you don't have to watch.</strong>
</p>

<p align="center">
  Assieme runs a team of Claude Code and Codex agents on your Mac. It gets stuck agents moving again,<br>
  brings you their questions, and shows you what they made and found before you merge it.
</p>

<p align="center">
  <a href="https://github.com/MoatCast/assieme/releases/latest"><strong>Download for Mac</strong></a>
  &nbsp;·&nbsp; <a href="https://github.com/MoatCast/assieme/releases">Release notes</a>
  &nbsp;·&nbsp; <a href="https://github.com/MoatCast/assieme/discussions">Discussions</a>
  &nbsp;·&nbsp; <a href="CONTRIBUTING.md">Contributing</a>
</p>

<p align="center">
  <img src="https://img.shields.io/github/v/release/MoatCast/assieme?style=flat-square&color=2747D9&label=release" alt="Latest release">
  <img src="https://img.shields.io/badge/macOS-Apple%20silicon-2747D9?style=flat-square" alt="macOS on Apple silicon">
  <img src="https://img.shields.io/badge/licence-Apache--2.0-2747D9?style=flat-square" alt="Apache-2.0 licence">
</p>

<p align="center">
  <img src="assets/readme/overview.webp" width="880" alt="The team overview in Assieme. The task is to add discount codes to the checkout. The result reads: 2 changes to review, 3 findings open, with the two most important findings confirmed by the tester. Below it, a timeline shows when each of the five agents worked, waited for an answer and received work, and the two times Assieme helped.">
</p>

Assieme ("together", in Italian) is a free, open-source app. You do not need to know how to set up a team of agents:
describe the task, and Assieme sets up the team, gives each agent its instructions and follows the work. Each agent has
a live terminal, and each one that edits works on its own branch, in its own copy of your project.

## How it works

<table>
<tr>
<td width="50%" valign="top">
<a href="assets/readme/new-team.webp"><img src="assets/readme/new-team.webp" alt="A new team of a builder and a reviewer, each with its coding agent, permissions and tools."></a>
<br><strong>1. Start a team</strong><br>
Describe the task and start with a builder and a reviewer. Change the team in your own words, or let Assieme suggest
one for the task.
</td>
<td width="50%" valign="top">
<a href="assets/readme/needs-you.webp"><img src="assets/readme/needs-you.webp" alt="builder-2 asks whether a discount code should work in capitals and small letters alike, with two answer buttons above its live terminal."></a>
<br><strong>2. Answer when an agent asks</strong><br>
An agent with a question goes to the top of the list. Answer with one click, or write a reply.
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="assets/readme/findings.webp"><img src="assets/readme/findings.webp" alt="The Findings page lists three problems by priority. The first, an order saved even when the payment fails, shows the code, who found it, and how the tester confirmed it."></a>
<br><strong>3. Read what the agents found</strong><br>
Each problem has its file, its priority and whether another agent confirmed it. Turn it into a task for an agent.
</td>
<td width="50%" valign="top">
<a href="assets/readme/review.webp"><img src="assets/readme/review.webp" alt="A review of builder-2's change. The tests pass, one claim matches a recorded step, and no step shows that the production build works. Beside it, the changed code with a comment from the reviewer."></a>
<br><strong>4. Check the work and merge it</strong><br>
See whether the tests really ran and passed. After you merge, you can undo it for 24 hours.
</td>
</tr>
</table>

## What Assieme does without being asked

<p align="center">
  <a href="assets/readme/fixing.webp"><img src="assets/readme/fixing.webp" width="640" alt="builder-1 made no progress for 10 minutes: no saved edit or passing test. Assieme asked it to try another way and is checking the result."></a>
</p>

- **Helps a stuck agent.** Assieme asks it to try another way, then checks for up to 10 minutes whether that worked. If
  it did not, Assieme asks you, and pauses an agent that is silent or repeats the same command.
- **Frees up memory.** When an idle agent's memory is over 75% full, Assieme has the agent summarise it to make room.
- **Stops repeated refusals.** An agent that keeps trying a blocked command is told why it is blocked.
- **Prevents needless wake-ups.** Each message makes an agent read its whole memory again. When one agent keeps waking
  another that has no new work, Assieme holds its routine messages for up to 20 minutes. Questions always go
  straight through.
- **Starts every agent with good habits.** Built-in team rules tell each agent to keep messages short, to stop and
  report after two failed repairs, and to run only the tests that matter until the work is done.

The fixes work for Claude Code and Codex agents. Each one is listed with its result. In Settings, you can switch each fix
to "Ask first" or "Off", and change the team rules.

## Also in Assieme

- **Teams come back.** After a restart or a crash, Assieme offers to bring your team back. Claude Code and Codex
  agents return to their own conversations.
- **Use it from Claude Code or Codex.** Add Assieme to them in Settings › General, then ask a session to start a
  team, follow it and merge its work. Starting agents and merging ask you first, unless Claude Code is in auto mode.
- **Run agents elsewhere.** Use a Linux server or a second Mac over SSH, in the same window.
- **Limit what a team uses.** Set a daily number of tokens for a team or an agent.

## Get started

You need a Mac with Apple silicon and at least one coding agent: Claude Code, Codex, Gemini CLI, OpenCode, Cursor CLI or
Antigravity. Claude Code and Codex have the most complete support.

1. **[Download Assieme](https://github.com/MoatCast/assieme/releases/latest)** and drag it to Applications, or run
   `brew install --cask moatcast/assieme/assieme`.
2. **Open it.** Assieme finds your coding agents and uses your own sign-ins and plans. Several
   agents use a plan faster than one, so start small or set a daily limit.
3. **Choose a project, describe the task and start the team.**

Or paste this into Claude Code or Codex:

```text
Install Assieme on this Mac. Follow https://raw.githubusercontent.com/MoatCast/assieme/main/install.md
```

<details>
<summary>What works with each coding agent</summary>

| | [Claude Code](https://github.com/anthropics/claude-code) and [Codex](https://github.com/openai/codex) | [Gemini CLI](https://github.com/google-gemini/gemini-cli), [OpenCode](https://opencode.ai), [Cursor CLI](https://cursor.com/cli) and [Antigravity](https://antigravity.google) |
|---|---|---|
| Live terminal, questions and messages | Yes | Yes |
| Own copy, review, tests and merge | Yes | Yes |
| Runs most commands without asking you | Yes | No |
| Spots and helps a stuck agent | Yes | No |
| Checks what the agent says it did | Yes | No |
| Returns to its conversation after a restart | Yes | No |

Checking what an agent says is off until you choose what does it: your Claude plan or a model you run yourself.

For an agent in a container, Assieme does not spot when it is stuck, check what it says or run its tests. Gemini CLI
needs a paid API key or a company licence.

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

- **Your branch changes only when you merge,** and agents cannot use `git push`. This prevents mistakes; it is not a
  security boundary. For stronger isolation, run an agent in a container.
- **No telemetry, no account and no Assieme server.** Your code goes only to the agents and AI models you use, your git
  remote, and the machines and assistants you connect.

## Contributing

Ideas and questions go in [Discussions](https://github.com/MoatCast/assieme/discussions), and bugs in
[issues](https://github.com/MoatCast/assieme/issues). See [CONTRIBUTING.md](CONTRIBUTING.md) for code, and
[SECURITY.md](SECURITY.md) to report a security problem.

## Licence

[Apache-2.0](LICENSE). The runtime in `runtime/` is a fork of [herdr-core](https://github.com/herdrdev/herdr-core), also
Apache-2.0.
