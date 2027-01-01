---
title: Privacy policy
description: What Assieme and its plugin for Claude Code and Codex do with your data.
---

This policy covers the Assieme app, its plugin for Claude Code and Codex, and the website assieme.dev. It was last changed
on 1 January 2027.

**Assieme's developers do not receive your code, your conversations or information about how you use the app.** Assieme has
no account, no telemetry and no server of its own. The developers receive only what you send them yourself, such as a
message from the contact page.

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

The website assieme.dev sets no cookies. Cloudflare hosts it, and handles technical data such as your IP address to deliver
the pages and to report network errors.

The website uses Cloudflare Web Analytics, which shows the developers how many visits each page gets. It counts the page
you open, the site you came from, your country, your kind of device, browser and system, and how fast the page loads. It
runs as a script in your browser and sets no cookies. Cloudflare receives your IP address with the count and [does not store
it](https://developers.cloudflare.com/speed/observatory/rum-beacon/#data-processing).

The website also measures how its pages are read: how long a page is open in front of you, how far you scroll, how long
each part of the start page is on your screen and where you leave, whether you use a phone or a computer, and whether you
click Download, copy the Homebrew command, send the link to your Mac, start the demo or open a recording. Your browser sends
this when you leave or hide the page. It holds no name and no IP address. A random number, new for each page you open and
not kept in your browser, makes sure that a page is counted once. Cloudflare stores these counts for the developers for
three months.

In the European Economic Area, the United Kingdom and Switzerland, all of this runs only if you allow it. Elsewhere, it runs
unless you decline. To know which applies, the page asks Cloudflare for the country you visit from. Your browser keeps your
answer, and the website does not receive it. You can [change your choice](#analytics) at any time. It applies from the next
page you open.

When you send a message on the [contact page](https://assieme.dev/contact/), Cloudflare delivers it as an email to
Assieme's mailbox at Microsoft Outlook. The email holds the topic, your message and your email address, if you give one. The
developers use it to answer you and to improve Assieme. The website itself keeps no copy. Cloudflare uses your IP address to
limit how many messages one visitor can send, and the email does not include it. To have a message deleted, write to
hello@assieme.dev.

## Questions

Ask in [Discussions](https://github.com/MoatCast/assieme/discussions). To ask in private, use the [contact
page](https://assieme.dev/contact/) or write to hello@assieme.dev. Report a security problem with [GitHub's private
form](https://github.com/MoatCast/assieme/security/advisories/new).

When this policy changes, the date at the top changes too. Earlier versions are in the [public
history](https://github.com/MoatCast/assieme/commits/main/site/src/content/docs/docs/privacy-policy.md).
