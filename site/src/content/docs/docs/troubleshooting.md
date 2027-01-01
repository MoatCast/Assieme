---
title: Troubleshooting
description: Find the message you see in Assieme, and what to do about it.
---

Find what you see in one of the lists below. If your problem is not here, [report it](#report-a-problem).

## Assieme does not start or respond

### "Assieme couldn't start its background service"

Assieme cannot start a team without this service.

1. Click **Try again**.
2. If the screen says that macOS turned off Assieme, click **Open Login Items** and turn on Assieme there. Assieme then
   continues by itself.
3. If it still fails, click **Show details** to read the reason.

### "Assieme's background service isn't answering"

Your agents keep running, but Assieme does not send fixes or notifications. Click **Start the background service**. If
no team is open, the message says "Assieme's service isn't running".

When the service is stopped, **Settings › General** says so at the top. The button there is **Start it**.

### Assieme does not quit

When you choose **Quit Assieme…** and the service does not answer, Assieme cannot tell whether agents are running. Try
again in a moment, or click **Quit anyway** in the menu bar menu. This closes only the app, and any running agents keep
running.

### An update does not install

If the top bar says that a version "wasn't installed", click that notice to read the reason, then choose **Restart to
update** to try again. Your agents keep running.

Otherwise, open **Settings › General** and click **Check for updates**. If the message says "Couldn't reach GitHub",
make sure that your Mac can reach `github.com`. You can also download the [latest
release](https://github.com/MoatCast/assieme/releases/latest) and replace the app in Applications.

## A coding agent is missing or signed out

To check every coding agent again, open **Settings › General** and click **Check again** beside **Ready check**.

| What you see | What to do |
|---|---|
| The installer could not reach a website | Check your internet connection, then click **Try again** |
| The coding agent installs with npm | Install [Node.js](https://nodejs.org), then try again. Gemini CLI and OpenCode need it |
| No browser window opens for the sign-in | Click **Copy link**, if it is shown, and open the link in your browser. If not, click **Open page again**, or **Open the sign-in page again** on an agent's card |
| **No sign-in after 5 minutes** | Click **Open page again** or **Try again**, and finish in the browser within 5 minutes |
| This account's plan does not include the coding agent | Sign in with another account, or choose another coding agent |

If you installed a coding agent yourself, Assieme finds it without further setup.

## A team or an agent does not start

### The whole team did not start

If the card says **The project folder isn't there**, the folder was moved or renamed, or its disk is not connected.
Connect the disk and click **Try again**, or click **Choose the folder…** and pick its new location.

For any other reason, read the card, correct the cause, and click **Try again**.

### One agent did not start

Select the agent to see the reason. The rest of the team keeps working.

- **It is signed out.** Click **Sign in to Codex** (the button names your coding agent) on its card. The agent starts by
  itself afterwards.
- **It runs in a container.** If its row says "Starts once Docker is running and its container is built", the agent
  starts by itself when both are ready. For any other message, open Docker Desktop, then click **Try again**. Assieme
  does not build the container by itself. If it is not built yet, open Docker Desktop, then open **Add agent**, choose
  the same coding agent, turn on **Run in a container**, and click **Download and build**. When it is ready, cancel and
  go back to the agent. If it does not start by itself, click **Try again**.
- **Another reason.** Click **Try again**. To continue without the agent, click **Remove agent…**.

### Assieme cannot use the project folder

| What you see | What to do |
|---|---|
| The folder is very large | Choose the folder of one project, not your home folder |
| The folder has no saved version yet | Let Assieme save the first version. Agents work from a saved version of the project |
| A git merge is in progress | Finish or cancel the merge in your terminal, then choose the folder again in Assieme |
| Assieme needs Apple's developer tools | Click **Install**, or **Install developer tools** in a schedule, and finish in the window that macOS opens |
| The project has unsaved files | Click **Continue** to include them. Assieme saves them on a separate branch. To leave out some of them, click **Show files** and clear their boxes. To leave out all of them, clear the box **Include 5 unsaved files** (with your own number) |
| A file "looks private" | It is left out. If the agents need it, tick its box. For several files, click **Show files** and tick the ones they need. If the team then does not start because git does not ignore the file, add it to `.gitignore` or leave it out |
| The project already has a running team | Add an agent to that team, or stop it first |

## A team stopped

When you restart your Mac, or quit Assieme and stop its agents, Assieme offers to bring the team back the next time you
open it. It does the same when a team "stopped unexpectedly". The offer lists each agent and what it will do.

- **Bring the team back** returns each agent to its own conversation, with its changes.
- **Start fresh** gives each agent a new conversation on the same copy. Uncommitted changes stay.
- **Leave it stopped** starts no agent. Finished work stays under **To review**.

Only Claude Code and Codex can return to a conversation. Click **Bring the team back** first. An agent that cannot
return then shows the reason in its row, with **Start it fresh** or **Try again**.

If you stopped the team yourself, click **Bring back** beside it under **Recent teams**. If no agent can return to its
conversation, only **Start fresh** is offered. For one agent that you stopped, select it and click **Bring back**, or
**Start again** if it cannot return to its conversation.

If the rest of the team runs again, an agent that did not return is in **Needs you**. When its copy is on the wrong
branch, click **Switch it back**. Assieme switches the copy to the agent's own branch, keeps its unsaved edits and
starts it. If you see only **Try again**, switch that copy back to the branch named after "Switch it back to" in the
message, then click **Try again**.

## An agent does not move forward

| What you see | What to do |
|---|---|
| It is in **Needs you** | Select it, then answer it or [help it](./answer-agents.md) |
| It shows a permission request again and again | Click **Always allow for this agent**, if it is offered. If not, [add a rule](./permissions-and-privacy.md#allow-or-block-one-command) for the agent. It applies from its next task |
| It shows **Waiting for builder** | This is normal: it waits for that agent's work |
| "Stopped, `steward` is settling it" | Wait. The [steward](./answer-agents.md#let-a-steward-answer-routine-questions) answers the agent, or asks you |
| It shows "Waits to run the full tests" or "Waits to run a build" | This is normal: [full tests and builds take turns](./limits-and-schedules.md#full-tests-and-builds-take-turns). It starts by itself after 9 minutes at most. To start it at once, select the agent and click **Start it now** |
| "Stopped: Codex plan limit reached, back at 14:00" (with your coding agent and time) | Your plan is used up. The agent continues when the plan resets |
| It is paused at a daily limit | [Allow more tokens](./limits-and-schedules.md#when-a-team-reaches-its-limit), or wait until midnight |
| **Message held: your unsent text** | You have typed text in its terminal. Send or delete it, and the message goes through. For Claude Code and Codex, you can click **Deliver now, keep my text** instead |
| "Hasn't had its brief yet" | Wait. Assieme sends the brief when the agent is ready |
| "Hasn't had its brief. Restart it to start it with one" | Open its **•••** menu and choose **Restart builder** (the item shows the agent's name) |
| "An agent can't control Assieme" in its terminal | This is intended. Do that step yourself in Assieme |

**Assieme can only watch this agent** means that you started the agent in your own terminal. Click **Bring it into
Assieme** to answer it here.

Assieme starts the agent again in its own copy of the project, with the same task, conversation and unsaved edits. The
session in your terminal stops when the new agent runs. If the new agent asks you a question first, the old session
stops after you answer. If Assieme says that the old session could not be identified, close it yourself, so that two
agents do not work on the same task.

## Tests do not run

Assieme runs the tests in a temporary copy of the agent's last commit, combined with the newest version of your branch.
It links the installed packages (`node_modules`, `.venv` or `venv`) from the agent's copy. Other files that git ignores,
such as `.env`, are missing.

If you see "Waiting to run the tests…", another full test run or a build is going on this Mac. The tests start by
themselves.

| Cause | What to do |
|---|---|
| Assieme does not know your test command | Type it when Assieme asks in Review |
| `package.json` has no test script, or its packages are not installed | Ask the agent to add the script, or install the packages in the agent's copy, then open Review again |
| The tests need a file that git ignores, such as `.env` | Ask the agent to make the tests work without it, or merge after you test the change yourself |
| "No test ran", or every test was skipped | Check the test command and its settings. This does not count as a pass, but Assieme does not ask you to confirm before it merges |
| "No tests found" | pytest found no tests. Check the test command and its folder |
| The agent works in a container | Assieme does not run its tests on your Mac. Ask the agent to run them |

When Assieme could not run the tests, or pytest found none, it asks you to confirm before it merges.

## You cannot merge or undo

[Review and merge](./review-and-merge.md) lists every reason that a merge is refused. The most common are:

- **The change conflicts with your branch.** Click **Ask builder to resolve it**.
- **Your project folder has uncommitted edits.** Click **Commit my edits and merge**. If you and the agent changed the
  same lines, click **Ask builder to resolve it**. If a file has a staged version that differs from the file, commit or
  unstage it, then merge again.
- **The merge changes a file that git ignores in your project folder.** Move that file, then merge again.
- **Your project folder is in the middle of another merge.** Finish that merge first.
- **Your branch has changed since the tests ran.** Open the review again to test the change together with it, then merge.
- **The undo is refused.** Undo keeps your newer edits, unless they change the same lines as the merge. Then click
  **Show the lines**, change those lines back, and undo again. If a file is in the way, move it, then undo again.
- **Undo has ended**, because 24 hours have passed, the merge was pushed, the branch has newer commits, or the agent has
  started again. While the team runs, click **Remove it from main…** (with your branch's name) in **Activity**, then
  **Start an agent to remove it**. A new agent takes the change out in its own copy, and you review and merge the
  result. If the team does not run, use `git revert -m 1 <merge commit>`.
- **The agent committed a private file.** Assieme does not open a pull request with a file that git ignores in your
  project folder, because it can hold passwords. It also does not merge a private file that you included for the team.
  Ask the agent to take the file out of its commits, then try again.

## A preview does not start

The card shows the reason and the last output.

- If packages are missing, click **Install and try again**.
- If the command is wrong, click **Change the start command**.
- If the port was taken, click **Try again**. Assieme picks another one.

## A remote machine is not connected

- **"Reconnecting to gpu-box…"** (with your machine's name). Assieme cannot reach the machine and keeps trying. The
  agents there keep working if it is on. To try sooner, click **Try now**.
- **The machine wants you to log in again.** Click **Open Terminal**, log in, and Assieme reconnects.
- **Assieme could not be installed there.** Read the reason and click **Try again**.
- **"Assieme on gpu-box is older than this one"** (with your machine's name). Click **Update it**. The agents there keep
  running during the update.

[Run agents on another machine](./other-machines.md#if-assieme-cannot-connect) explains the other messages.

## No notifications arrive

1. In Assieme, open **Settings › Notifications** and check which ones are on.
2. In macOS, open **System Settings › Notifications › Assieme** and allow them.
3. Check that a Focus is not on, and that you did not click the bell (**Pause notifications for 1 hour**) in Assieme's
   menu bar menu.

Assieme does not notify you about routine progress or about fixes that worked.

## Report a problem

1. If the background service does not start, click **Copy diagnostics** on that screen. The text holds your Assieme and
   macOS versions and the end of the service's log. Assieme replaces your home folder and email addresses in it, but
   read it before you share it.
2. In **Settings › General**, open the **•••** menu beside the Assieme version and choose **Report a problem**, or open
   the [form on GitHub](https://github.com/MoatCast/assieme/issues/new/choose). Say what you did, what you expected and
   what happened.

The log is in `~/.local/state/assieme/service.log`.

For a security problem, use the [private form](https://github.com/MoatCast/assieme/security/advisories/new) instead. For
feedback or an idea, use the [forms on GitHub](https://github.com/MoatCast/assieme/issues/new/choose), and for a question,
use [Discussions](https://github.com/MoatCast/assieme/discussions). Without a GitHub account, use the [contact
page](https://assieme.dev/contact/).

## Next step

[How Assieme spots and fixes stuck agents](./stuck-agents.md): what Assieme does by itself, and how to change it.
