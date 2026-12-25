# Assieme for Claude Code and Codex

Run a team of Claude Code and Codex agents on your Mac from the session you already use. Ask in plain words, and the
session designs the team, tells you which agent needs you, sends your answers, and shows you the work before you merge it.

The plugin controls [Assieme](https://assieme.dev), a free, open-source Mac app. If the app is not on your Mac, the
plugin installs it the first time you ask for it.

**You need** a Mac with Apple silicon, and a plan or API key for Claude Code or Codex.

## Install it

In a Claude Code session:

```text
/plugin install assieme --marketplace MoatCast/assieme
```

For Codex, in Terminal:

```bash
codex plugin marketplace add MoatCast/assieme
codex plugin add assieme@assieme
```

## What you can ask

- "Design an Assieme team for this project."
- "Start a builder and a reviewer on the login bug."
- "What needs me?"
- "Show me what the builder changed, run its tests, then merge it."
- "Limit the team to 3 million tokens a day."

Two skills guide the longest jobs: `design-team` asks what you need and drafts a team, and `review-work` checks an
agent's work before you merge it. To start one yourself, type
`/assieme:design-team` in Claude Code, or type `$` in Codex and choose it from the list.

## What it runs on your Mac

- **The app's own program,** `/Applications/Assieme.app/Contents/Resources/asm-bin/asm`. It connects your session to
  Assieme. In Claude Code, it also decides which of Assieme's actions ask you first. It opens Assieme if it is closed.
- **`skills/use-assieme/scripts/install.sh`,** only when the app is missing and you ask for Assieme. It downloads the
  latest release from [GitHub](https://github.com/MoatCast/assieme/releases), checks that Assieme's developer signed it
  and that Apple notarised it, moves it to Applications and opens it. The app then adds a background service and keeps
  itself up to date. The script uses no `sudo` and changes no security setting. It cannot run in a sandbox, so Codex asks
  for your permission first.

After the first installation, start a new session, so that it can connect to the app.

## What asks you first

Reading, messages and drafts run without a question. Starting or stopping agents, approving a command, running tests,
merging and changing settings ask you first. In Claude Code's auto mode, Claude Code decides whether each of these runs.

## Privacy

Assieme has no account, no telemetry and no server. When you ask about your agents, your session reads their terminals
and changes, and that text goes to Anthropic or OpenAI like the rest of the session. See the
[privacy policy](https://assieme.dev/docs/privacy-policy/).

## Remove it

Remove the plugin in Claude Code or Codex. To remove the app too, see
[Install Assieme](https://assieme.dev/docs/install/#uninstall).

## Help

[Documentation](https://assieme.dev/docs/control-from-claude-code-or-codex/) ·
[Troubleshooting](https://assieme.dev/docs/troubleshooting/) ·
[Issues](https://github.com/MoatCast/assieme/issues) ·
[Report a security problem](https://github.com/MoatCast/assieme/security/advisories/new)

Apache-2.0.
