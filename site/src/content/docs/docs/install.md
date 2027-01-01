---
title: Install Assieme
description: Install Assieme on a Mac with Apple silicon, keep it up to date, and remove it.
---

Assieme is a free Mac app. It has no account of its own and sends no usage data. Your coding agents run with your own
plans or API keys.

**You need:**

- A Mac with Apple silicon. Assieme does not run on Intel Macs, Windows or Linux.
- At least one coding agent. If you have none, Assieme can install one when you first open it.

| Coding agent | What it needs |
|---|---|
| Claude Code | A paid Claude plan (Pro or above) or an API key |
| Codex | A ChatGPT plan or an API key |
| Antigravity | A Google account |
| Gemini CLI | A paid API key or a company licence, and [Node.js](https://nodejs.org) |
| OpenCode | An account or key with a model provider, and [Node.js](https://nodejs.org) |
| Grok Build (formerly Cursor) | A SpaceXSI or Cursor account. Assieme works with Grok Build 2 (`grok`) and the older Cursor CLI (`cursor-agent`), and uses Grok Build if you have both |

Claude Code and Codex have the most complete support: [automatic fixes](./stuck-agents.md) work only for those two. See
[Coding agents compared](./choose-a-team.md#coding-agents-compared).

## Install the app

Choose one of these ways.

### Download it

1. Download the `.dmg` file from the [latest release](https://github.com/MoatCast/assieme/releases/latest).
2. Open the file and drag Assieme to your Applications folder.
3. Open Assieme from Applications.

Apple has notarised the app. If you open it from the disk image, or macOS runs it from a temporary copy of your
download, it offers to move itself to Applications.

### Use Homebrew

```bash
brew install --cask moatcast/assieme/assieme
```

### Ask your coding agent

Paste this into Claude Code or Codex:

```text
Install Assieme and its plugin on this Mac. Follow https://assieme.dev/install.md
```

The agent checks your Mac, installs the app, verifies its signature and opens it. Then it adds the
[plugin](./control-from-claude-code-or-codex.md), so you can control Assieme from a session. You can [read the
instructions](https://assieme.dev/install.md) first.

## Open it for the first time

Click **Continue** on the Welcome page. Assieme then checks for Apple's developer tools and a coding agent, and shows a
button beside each one that needs attention. On the next page you choose your project and describe the task. [Your first
team](./your-first-team.md) continues from there.

Assieme also adds a background service. It watches your agents, applies fixes and sends notifications. Quitting Assieme,
or logging out of your Mac, removes it until you open the app again.

If a step fails, see [Troubleshooting](./troubleshooting.md).

## Update

Assieme downloads updates by itself. When one is ready, click **Restart to update** in **Settings › General**. To look
for an update now, click **Check for updates** in the same place.

Your agents keep running while Assieme restarts. If you do not restart, the update installs the next time you quit
Assieme.

## Close or quit

Closing the window, or pressing **⌘W**, leaves your agents running. Assieme stays in the menu bar.

To stop Assieme completely, choose **Quit Assieme…** from its menu bar icon, or press **⌘Q**. If agents are running on
this Mac, Assieme asks first. **Stop agents and quit** stops them and the background service. Their work stays in their
copies of the project. Scheduled runs do not start until you open Assieme again. Teams on [other
machines](./other-machines.md) keep running.

## Add the command line tools

The app does not need them. To use Assieme in scripts, open **Settings › General**, find **`assieme` in Terminal**
and click **Install**. This adds the `assieme` command to your terminal. If `~/.local/bin` is not on your PATH, Assieme
installs the command in `/usr/local/bin`, and macOS asks for your Mac password. [Commands](./commands.md) lists what it
can do.

## Uninstall

1. Review or merge any work you want to keep.
2. In **Settings › General**, open the **•••** menu beside **`assieme` in Terminal** and choose **Remove**. Do the same
   for each app under **Use Assieme from other apps**, if you installed them. For the Claude app, remove it in that app
   instead: **Settings › Extensions › Assieme**.
3. If you connected other machines, [remove each one](./other-machines.md#remove-a-machine). Otherwise, its agents and
   Assieme's background service keep running there.
4. Choose **Quit Assieme…** from the menu bar icon. This also stops the background service.
5. Drag Assieme from Applications to the Bin.

If you installed it with Homebrew, replace step 5 with this command:

```bash
brew uninstall --cask assieme
```

Your projects, the agents' branches and their copies (in each project's `.assieme` folder) are not removed. These
files and folders also stay on your Mac:

- `~/.local/state/assieme`: Assieme's activity, logs and settings
- `~/.local/share/assieme-core`, `~/.local/state/assieme-core`, `~/.config/assieme-core` and
  `~/.local/bin/assieme-core`: its background program
- `dev.assieme.app` in the folders `Application Support`, `Caches`, `WebKit` and `Preferences` of `~/Library`: the app's
  own data

To remove these too, delete them after you quit Assieme. If you installed Assieme with Homebrew, you can
use this command in place of the one above. It also removes most of them:

```bash
brew uninstall --zap --cask assieme
```

## Next step

[Start your first team](./your-first-team.md).
