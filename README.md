<p align="center">
  <img src="assets/readme/icon.png" width="112" alt="">
</p>

<h1 align="center">Assieme</h1>

<p align="center">
  <strong>Run a team of Claude Code and Codex agents on your Mac.<br>
  Assieme fixes the ones that get stuck, and checks what they say they did.</strong>
</p>

<p align="center">
  <a href="https://github.com/MoatCast/assieme/releases/latest"><strong>Download for Mac</strong></a>
  &nbsp;·&nbsp; <a href="https://github.com/MoatCast/assieme/releases">Release notes</a>
  &nbsp;·&nbsp; <a href="#questions">Questions</a>
  &nbsp;·&nbsp; <a href="https://github.com/MoatCast/assieme/discussions">Discussions</a>
  &nbsp;·&nbsp; <a href="CONTRIBUTING.md">Contributing</a>
</p>

<p align="center">
  <img src="https://img.shields.io/github/v/release/MoatCast/assieme?style=flat-square&color=2747D9&label=release" alt="Latest release">
  <img src="https://img.shields.io/badge/macOS-Apple%20silicon-2747D9?style=flat-square" alt="macOS on Apple silicon">
  <img src="https://img.shields.io/badge/licence-Apache--2.0-2747D9?style=flat-square" alt="Apache-2.0 licence">
</p>

<p align="center">
  <img src="assets/readme/overview.gif" width="880" alt="The Assieme window. On the left, six agents grouped as needs you, working and done. On the right, the team overview: the agents play as a band on stage while Assieme conducts, above the problems Assieme fixed today and each agent's day on a timeline.">
</p>

Assieme ("together", in Italian) shows your whole team of coding agents in one window. Each agent has a live terminal,
and each one that edits works on its own branch, in its own git worktree. Free, open source and built in Rust.

## What it does

<table>
<tr>
<td width="50%" valign="top">
<a href="assets/readme/needs-you.webp"><img src="assets/readme/needs-you.webp" alt="The planner asks whether to ship the retry change behind a flag or straight to main, with answer buttons above its live terminal."></a>
<br><strong>Shows who needs you</strong><br>
Agents with a question go to the top, with how long they have waited. Answer with one click. When one cause stops
several agents, you answer once.
</td>
<td width="50%" valign="top">
<a href="assets/readme/fixing.webp"><img src="assets/readme/fixing.webp" alt="builder-3 made no progress for 9 minutes: the same test failed 4 times. Assieme asked it to try another way and is checking the result."></a>
<br><strong>Fixes stuck agents</strong><br>
A repeated failure, a command that hangs in the background, memory filling up: Assieme acts, then checks that the fix
worked. If it did not, Assieme pauses the agent and asks you.
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="assets/readme/review.webp"><img src="assets/readme/review.webp" alt="A review of the tester's change: test results and conflicts, what the tester did, and each claim it made, next to the diff with a reviewer's comment."></a>
<br><strong>Checks what agents say</strong><br>
An agent says the tests pass. Review shows whether they ran after its last edit, and links to the step. Then ask for
changes or merge, with Undo for 24 hours.
</td>
<td width="50%" valign="top">
<a href="assets/readme/new-team.webp"><img src="assets/readme/new-team.webp" alt="A new team of a builder and a reviewer, each with its coding agent, model, permissions and tools, ready to start."></a>
<br><strong>Sets up the team</strong><br>
Describe the task and Assieme suggests a team: one agent for a small fix, a builder and a reviewer for most changes.
Change it in your own words.
</td>
</tr>
</table>

**Also in the app:** live terminals that keep running when the window is closed, a task board, daily token limits,
warnings before a plan runs out, a suggested merge order, web previews, agents on other machines over SSH, scheduled
runs while the app is open, and teams brought over from other tools.

## Get started

1. **[Download Assieme](https://github.com/MoatCast/assieme/releases/latest)**, open the `.dmg` and drag it to
   Applications, or run `brew install --cask moatcast/assieme/assieme`. It is signed and notarised by Apple, and
   updates itself.
2. **Open it.** Assieme finds the coding agents you already use, with their own sign-ins and plans.
3. **Choose a project, describe the task and start the team.**

Or let your coding agent install it. Paste this into Claude Code or Codex:

```text
Install Assieme on this Mac. Follow https://raw.githubusercontent.com/MoatCast/assieme/main/install.md
```

You need a Mac with Apple silicon and at least one coding agent:
[Claude Code](https://github.com/anthropics/claude-code), [Codex](https://github.com/openai/codex),
[Antigravity](https://antigravity.google), [Gemini CLI](https://github.com/google-gemini/gemini-cli),
[OpenCode](https://opencode.ai) or [Cursor CLI](https://cursor.com/cli). Gemini CLI needs a paid API key or a company
licence. You can mix agents in one team: a reviewer from a different agent catches different mistakes.

<details>
<summary>Build from source</summary>

You need Node, Rust, [just](https://github.com/casey/just), [Zig](https://ziglang.org) 0.16 (for the terminal
library) and `cargo install --locked cargo-zigbuild` (for the Linux builds remote machines use).

```bash
git clone --recurse-submodules https://github.com/MoatCast/assieme.git
cd assieme/runtime && just check     # the runtime and the brain, with their tests
cd ../app && npm install
sh scripts/bundle.sh                 # builds the runtime into the app
npx tauri build --bundles app
open src-tauri/target/release/bundle/macos/Assieme.app
```

Set `ZIG` to your Zig binary if it is not on your `PATH`.

</details>

<details>
<summary>Command line</summary>

For scripts and power users: install it from Settings › General › Command line tools in the app.

```bash
assieme status                  # one line per agent: working, stuck, waiting on you
assieme team status             # the agents of every team
assieme team start <team-folder> --task "Add retries to the payment client"   # a folder with a team.toml
assieme team stop <team>
```

</details>

## Safe by default

- **Your branch changes only when you merge.** Each agent that edits works in its own copy. Assieme refuses a merge with
  conflicts or unsaved changes.
- **Pushing is blocked** at every permission level. The block is a guard rail, not a security boundary; for stronger
  isolation, run an agent in a container.
- **Agents run in their own automatic modes**, within the permission level you choose, so routine commands do not wait
  for you. Assieme may pause a stuck agent, but never ends one without your say.
- **No telemetry, no account and no Assieme server.** Your code goes only to the agents you run, your git remote, an
  assistant you connect and an AI model you choose to check reviews. Assieme looks for updates on GitHub.

## Questions

<details>
<summary><strong>What does it cost?</strong></summary>

Assieme is free. Agents run on your own plans or API keys, so a team of four uses four agents' worth of your limits. You
can set a daily token limit for a team or an agent.

</details>

<details>
<summary><strong>How does Assieme check an agent's claims?</strong></summary>

For Claude Code and Codex agents outside containers, Assieme reads the agent's own steps and git. It shows whether the
tests ran after the last edit, which files changed outside the agent's edits, and any tests skipped or deleted.

To check the closing message too, choose a model on your Mac (LM Studio, Ollama, llama.cpp or Jan) or your Claude plan.
Each claim is marked Matches, Does not match or No step shows this. This check is off until you choose.

</details>

<details>
<summary><strong>How is it different from tmux and git worktrees?</strong></summary>

Those give each agent a place to work. Assieme also watches the agents: it notices one that is stuck, looping or low on
memory, fixes it, checks the fix, and asks you when the fix does not work.

</details>

<details>
<summary><strong>Does it run on Windows, Linux or Intel Macs?</strong></summary>

No. The app needs a Mac with Apple silicon. Linux machines and other Macs can run agents for it over SSH.

</details>

## Help and contributing

Suggest a feature or ask a question in [Discussions](https://github.com/MoatCast/assieme/discussions), and open an
[issue](https://github.com/MoatCast/assieme/issues) for a bug. Report a security problem privately as
[SECURITY.md](SECURITY.md) describes, and see [CONTRIBUTING.md](CONTRIBUTING.md) for code, art and design.

## Licence

Apache-2.0. See [LICENSE](LICENSE). The runtime in `runtime/` is a fork of
[herdr-core](https://github.com/herdrdev/herdr-core), also Apache-2.0.
