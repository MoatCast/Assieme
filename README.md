<p align="center">
  <img src="assets/readme/icon.png" width="128" alt="Assieme">
</p>

<h1 align="center">Assieme</h1>

<p align="center">
  <strong>A Mac app that runs a team of Claude Code and Codex agents, each on its own branch, and fixes them when they get stuck.</strong><br>
  <em>Your agents play. Assieme conducts. You watch the work get done.</em>
</p>

<p align="center">
  <a href="https://github.com/MoatCast/assieme/releases/latest"><strong>Download for Mac</strong></a>
  &nbsp;·&nbsp; <a href="#how-it-works">How it works</a>
  &nbsp;·&nbsp; <a href="#questions">Questions</a>
  &nbsp;·&nbsp; <a href="https://github.com/MoatCast/assieme/releases">Release notes</a>
</p>

<p align="center">
  <img src="https://img.shields.io/github/v/release/MoatCast/assieme?style=flat-square&color=2747D9&label=release" alt="Release">
  <img src="https://img.shields.io/badge/macOS-Apple%20silicon-2747D9?style=flat-square" alt="macOS on Apple silicon">
  <img src="https://img.shields.io/badge/built%20in-Rust-2747D9?style=flat-square" alt="Built in Rust">
  <img src="https://img.shields.io/badge/agents-Claude%20Code%20%C2%B7%20Codex%20%C2%B7%20more-2747D9?style=flat-square" alt="Claude Code, Codex and more">
  <img src="https://img.shields.io/badge/licence-Apache--2.0-2747D9?style=flat-square" alt="Apache-2.0">
</p>

<p align="center">
  <img src="assets/readme/welcome.gif" width="880" alt="Assieme's welcome screen: the band plays on a theatre stage while the planner, at the piano, raises a hand to ask whether to ship the retry change behind a flag or straight to main, and Assieme notes that it asked builder-3 to try another way.">
</p>

Assieme ("together", in Italian) runs a team of coding agents on your Mac: Claude Code, Codex, Antigravity, Gemini
CLI, OpenCode and Cursor. Each agent works on its own branch and git worktree, in its own live terminal. One window shows who is
working, who has stopped and who needs you. When an agent gets stuck, loops or runs low on memory, Assieme fixes it on
its own and lists what it did. Questions, merges and money stay yours.

Assieme is built in Rust: one small native program, with no Python or Node runtime to install. Its
background service idles at about 35 MB of memory, its agent hooks take a few milliseconds, and the whole app is a
download of about 30 MB.

**[Download for Mac](https://github.com/MoatCast/assieme/releases/latest)**: needs an Apple silicon Mac and at least
one coding agent, such as Claude Code or Codex. See [Install](#install) for details.

<p align="center">
  <img src="assets/readme/needs-you.png" width="880" alt="The Assieme window: on the left, the team's six agents grouped as needs you, working and done, each drawn as its musician; on the right, the planner asking whether to ship the retry change behind a flag or straight to main, with answer buttons above its live terminal.">
</p>

---

## How it works

1. **Install and open Assieme.** First run finds the coding agents you already use, with their own logins and plans.
2. **Start a team.** Choose a project folder, describe the task and pick a team: one agent for a small fix, a builder
   and a reviewer for most changes. Each agent gets its own branch and worktree.
3. **Answer when asked.** Agents with a question go to the top of the window. Stuck agents get fixed on their own.
4. **Review, then merge.** Read the diff and the test results, ask for changes, or merge into main, with Undo.

## Why Assieme

- **One window for the whole team.** The agents on the left, grouped by what they need from you. An agent with a
  question goes to the top, with how long it has waited and who it is holding up; answer with one click.
- **It fixes problems on its own.** A stuck agent, a repeated refused command, memory filling up: Assieme acts, checks
  that the fix worked, and pauses the agent and asks you if it did not.
- **You decide what matters.** Pushing is blocked by default. You review each branch, then merge, with Undo.
- **Fast and light.** One Rust program runs the terminals, watches the agents and answers the app. Its background
  service idles at about 35 MB of memory, its agent hooks take a few milliseconds, and the app is a download of about
  30 MB.

## Assieme fixes it, then tells you

<p align="center">
  <img src="assets/readme/fixing.png" width="880" alt="builder-3 is stuck: the same test failed 4 times. Assieme asked it to try another way at 14:22 and is checking until 14:32.">
</p>

Each fix shows what Assieme noticed, what it did and when it will check the result. A fix that does not work pauses
the agent and asks you. Every action is in Activity, with Undo where it applies.

## The team at a glance

<p align="center">
  <img src="assets/readme/overview.gif" width="880" alt="Team overview: the six agents play as a band on stage, each under its name, with Assieme conducting; 4.2M of 10M tokens used today; what Assieme did today; and each agent's day on a timeline.">
</p>

The team plays as a band: each agent is a musician on stage, and Assieme conducts. Below the stage, what Assieme did
today, the tokens used against the daily limit, and each agent's day on one timeline.

## Every terminal, live

<p align="center">
  <img src="assets/readme/terminals.png" width="880" alt="Six live terminals in a grid. The planner's pane has its answer buttons; builder-3's pane shows Assieme checking its fix; the tester's pane has Review changes.">
</p>

Real terminals that keep running when the window is closed. Answer from the pane, or open one full size to type.

## Review, then merge

<p align="center">
  <img src="assets/readme/review.png" width="880" alt="A review of tester's Tests for retry: tests pass 212 of 212, no conflicts with main, changes test files only, a reviewer's comment on line 18, and the keys Ask tester to fix 1 comment and Merge into main.">
</p>

The diff, the test results, the conflict check and the reviewer's notes, on one screen. Ask for changes, open a pull
request, or merge. Assieme refuses a merge that would lose work, and Undo puts the branch back.

## A new team, ready to work

<p align="center">
  <img src="assets/readme/new-team.png" width="880" alt="Team and start: Assieme suggests a builder and a reviewer for the task, each with its coding agent, model, permissions and tools; on the right, what Assieme does before they start, while they work and always; and Start 2 agents.">
</p>

Choose a project, a task and a team, from one agent to a planner with builders, a reviewer and a tester. Before you
start, Assieme shows what it does for the team: rules for every agent, fixes while they work, a branch per agent and no
pushes.

## Also in the app

- **Daily limits** per team or per agent: at the limit, Assieme pauses and asks you, or just tells you.
- **Bring your team over** from another tool, with its agents, folders and branches.
- **Remote machines:** run agents on a Linux box or another Mac over SSH, shown in the same window.
- **Previews** of a web app an agent is building, stopped when its work is merged.
- **Your assistant helps, you stay in charge.** Connect Assieme to Claude Code, Codex or the Claude app, then ask
  "What needs me?" from your phone. Every change asks you first.

## Supported agents

[Claude Code](https://github.com/anthropics/claude-code), [Codex](https://github.com/openai/codex),
[Antigravity](https://antigravity.google), [Gemini CLI](https://github.com/google-gemini/gemini-cli),
[OpenCode](https://opencode.ai) and [Cursor CLI](https://cursor.com/cli). Mix them in one team: a reviewer from a
different agent catches different mistakes.

## Install

**Download** the latest `.dmg` from [Releases](https://github.com/MoatCast/assieme/releases/latest), open it and drag
Assieme to Applications. It is signed and notarised by Apple, and updates itself.

You need an Apple silicon Mac and at least one coding agent, such as Claude Code or Codex. First run finds the agents
you already use and sets up the rest.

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
assieme team start <preset> --task "Add retries to the payment client"
assieme team stop <team>
```

</details>

## Safe by default

Assieme never ends an agent without your say. It may pause one that stays stuck, and then asks you how to go on.
Claude Code and Codex agents run in their own automatic modes, within the permission level you choose, so they don't
stop at every command. Pushing is blocked at every permission level, and an agent's work stays on its own branch until
you merge it.

Assieme runs on your Mac with no telemetry and no server of its own. It talks to your agents, your git remote, any
assistant you connect and any AI model you choose to check reviews, and it looks for updates on GitHub.

## Questions

**Is it free?** Yes. Assieme is open source under Apache-2.0, with no account and no subscription. Your agents run on
your own plans or API keys, so a team of four uses four agents' worth of your limits. Daily limits in the app keep
that in check.

**Which Macs?** macOS on Apple silicon. Intel Macs, Windows and Linux desktops are not supported; Linux machines can
run agents for Assieme over SSH.

**Do agents edit the same files?** No. Each agent works in its own git worktree on its own branch. Changes can still
conflict at merge time; the review screen checks for conflicts before you merge.

**Can agents push or open pull requests?** Not by default. Pushing is blocked, and a pull request is
opened only when you choose it in the review screen.

**Does my code leave my Mac?** Only through the agents you run, the git remote you push to, an assistant you connect
and an AI model you choose to check reviews. Assieme has no server of its own and no telemetry.

**How is it different from tmux and worktrees by hand?** Assieme also watches the agents. It notices a stuck or
looping agent, a repeated refused command or memory running low, fixes it, checks the fix, and asks you when the fix
does not work.

## Help and contributing

- **A bug or a question:** open an [issue](https://github.com/MoatCast/assieme/issues). If the background service
  fails to start, Copy diagnostics on that screen gives a report to paste in, with your home folder and email
  addresses left out.
- **A security problem:** report it privately, as [SECURITY.md](SECURITY.md) describes.
- **Code, art or design:** see [CONTRIBUTING.md](CONTRIBUTING.md).

## Licence

Apache-2.0. See [LICENSE](LICENSE). The runtime in `runtime/` is a fork of
[herdr-core](https://github.com/herdrdev/herdr-core), also Apache-2.0.
