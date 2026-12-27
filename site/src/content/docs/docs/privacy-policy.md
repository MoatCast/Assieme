---
title: Privacy policy
description: What Assieme and its plugin for Claude Code and Codex do with your data.
---

This policy covers the Assieme app, its plugin for Claude Code and Codex, and the website assieme.dev. It was last changed
on 27 December 2026.

**Assieme's developers do not receive your code, your conversations or information about how you use the app.** Assieme has
no account, no telemetry and no server of its own.

## What stays on your Mac

Assieme keeps an activity history, messages that wait for an agent, and logs about your agents on your Mac. [What Assieme
keeps on your Mac](./permissions-and-privacy.md#what-assieme-keeps-on-your-mac) lists them, says how long each one stays
and shows how to delete it.

## What leaves your Mac, and who receives it

| What | Who receives it | When |
|---|---|---|
| Your code, tasks and messages | The company behind each coding agent you run, such as Anthropic or OpenAI | While that agent works, and when Assieme uses your own Claude Code or Codex for a small job, such as suggesting an answer |
| Your agents' terminals, changes and recorded steps | Anthropic or OpenAI | When you ask a session that has the plugin about your agents |
| Your commits | Your git remote | When you push or open a pull request, or when an agent to which you gave Full control pushes |
| Your project | A machine that you connect over SSH | When agents run there |
| The closing message of an agent | The computer or Claude plan you choose for that check | Only if you turn the check on |
| Your IP address, as with any download | GitHub | When Assieme looks for an update, or the plugin downloads the app |
| Your IP address, as with any download | The maker of a coding agent | When you ask Assieme to install that agent |

These companies handle what they receive under their own terms and privacy policies. Assieme does not sell data or use it for
advertising.

## The plugin

The plugin has no server. It connects a Claude Code or Codex session to the Assieme app on the same Mac. It reads your
agents' terminals, changes, recorded steps and activity only when the session asks for them. A recorded step is a command
with the end of its output, or an agent's message.

If the app is missing, the plugin downloads it from GitHub when you ask for Assieme. It sends no information about you.

## The website

The website assieme.dev has no analytics and sets no cookies. Cloudflare hosts it, and handles technical data such as your IP
address to deliver the pages and to report network errors.

## Questions

Ask in [Discussions](https://github.com/MoatCast/assieme/discussions). To send a private message, use [GitHub's private
form](https://github.com/MoatCast/assieme/security/advisories/new).

When this policy changes, the date at the top changes too. Earlier versions are in the [public
history](https://github.com/MoatCast/assieme/commits/main/site/src/content/docs/docs/privacy-policy.md).
