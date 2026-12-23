<p align="center">
  <img src="assets/readme/icon.png" width="112" alt="">
</p>

<h1 align="center">Assieme</h1>

<p align="center">
  <strong>Run a team of Claude Code and Codex agents in one Mac window.<br>
  See who needs you, get stuck agents moving again, and check their work before you merge it.</strong>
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
  <img src="assets/readme/overview.gif" width="880" alt="The Assieme window. On the left, five agents grouped as needs you, working and done. On the right, the team overview: the agents play as a band on stage while Assieme conducts, above the problems Assieme fixed today and each agent's day on a timeline.">
</p>

Assieme ("together", in Italian) is a free, open-source Mac app. Each agent gets a live terminal, and each one that
edits works on its own branch, in its own copy of your project.

<table>
<tr>
<td width="50%" valign="top">
<a href="assets/readme/needs-you.webp"><img src="assets/readme/needs-you.webp" alt="builder-2 asks whether a discount code should work in capitals and small letters alike, with answer buttons above its live terminal."></a>
<br><strong>See who needs you</strong><br>
Agents with a question go to the top of the list. Answer with one click.
</td>
<td width="50%" valign="top">
<a href="assets/readme/fixing.webp"><img src="assets/readme/fixing.webp" alt="builder-1 made no progress for 2 minutes: the same command failed 4 times. Assieme asked it to try another way and is checking the result."></a>
<br><strong>Get stuck agents moving</strong><br>
Assieme tells a stuck agent to try another way, then checks whether that worked.
</td>
</tr>
<tr>
<td width="50%" valign="top">
<a href="assets/readme/review.webp"><img src="assets/readme/review.webp" alt="A review of builder-2's change: what builder-2 did, and whether a step proves each claim it made, next to the diff with a reviewer's comment."></a>
<br><strong>Check what agents say</strong><br>
See whether the tests really ran and passed. Then merge, with Undo for 24 hours.
</td>
<td width="50%" valign="top">
<a href="assets/readme/new-team.webp"><img src="assets/readme/new-team.webp" alt="A new team of a builder and a reviewer, each with its coding agent, permissions and tools."></a>
<br><strong>Start with a team</strong><br>
Describe the task and start with a builder and a reviewer. Change the team in your own words.
</td>
</tr>
</table>

- **Teams come back.** After a restart or a crash, Assieme offers to bring your team back. Claude Code and Codex
  agents return to their own conversations.
- **Use it from Claude Code or Codex.** Ask a session to start a team, follow it and merge its work. Starting
  agents and merging ask you first, unless Claude Code is in auto mode.
- **Run agents elsewhere.** Use a Linux server or a second Mac over SSH, in the same window.
- **Limit what a team uses.** Set a daily number of tokens for a team or an agent.

## Get started

1. **[Download Assieme](https://github.com/MoatCast/assieme/releases/latest)** and drag it to Applications, or run
   `brew install --cask moatcast/assieme/assieme`.
2. **Open it.** Assieme finds your coding agents and uses your own sign-ins and plans.
3. **Choose a project, describe the task and start the team.**

Or paste this into Claude Code or Codex:

```text
Install Assieme on this Mac. Follow https://raw.githubusercontent.com/MoatCast/assieme/main/install.md
```

You need a Mac with Apple silicon and at least one coding agent: Claude Code, Codex, Gemini CLI, OpenCode, Cursor CLI or
Antigravity. Claude Code and Codex have the most complete support.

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
git clone --recurse-submodules https://github.com/MoatCast/assieme.git
cd assieme/runtime && just check     # optional: the tests, which also need cargo-nextest and cargo-deny
cd ../app && npm install
sh scripts/bundle.sh                 # builds the runtime into the app
npx tauri build --bundles app
open src-tauri/target/release/bundle/macos/Assieme.app
```

Set `ZIG` to your Zig binary if it is not on your `PATH`.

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
