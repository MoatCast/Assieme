---
title: Run agents on another machine
description: Connect a server or a second Mac over SSH, start a team there, and keep it working while your Mac sleeps.
---

Assieme can run a team on another machine and show it in the same window as your local teams. The agents, their copies
of the project and Assieme's background service all run there. The team continues when your Mac sleeps or loses its
connection.

Assieme connects over SSH. It opens no port to the internet.

## What the machine needs

- **A supported system:** Linux on a 64-bit Intel, AMD or ARM processor, or macOS on Apple silicon. Windows is not
  supported.
- **SSH access with a key.** Assieme uses your own SSH keys and settings. It never types a password.
- **Your project, as a git repository.** Clone it there first. Assieme does not copy it from your Mac.
- **A coding agent.** Assieme can help you install Claude Code or Codex after it connects.

## Connect a machine

1. Click the team name in the top bar (**No team running** if you have no team) and choose **Connect a machine…**.
   During the first setup, click **Cancel** to reach the top bar.
2. Choose the machine:
   - **From your SSH config** lists the hosts in `~/.ssh/config`.
   - **Tailscale** lists the machines on your private network.
   - **Enter a host by hand** takes an address such as `user@192.168.1.20`, and a port if it is not 22.
3. Click **Install and connect**.
4. If this is the first connection, compare the fingerprint on the sheet with the one on the machine. The sheet shows
   the command to run there. If they match, click **Trust and connect**.

Assieme then installs its background service in `~/.local/bin` on that machine. It does not need an administrator
password. You can close the sheet while it installs. To see the result, choose **Connect a machine…** again, open
**Connected machines** and click **Check** beside the machine.

At the end, Assieme checks for a coding agent that is installed and signed in. If it finds none, click **Set up a coding
agent**. To sign in, click **Copy link** and open the link in the browser on your Mac. If the agent then asks for a
code, click **Show details** and paste the code in the terminal.

To cancel, click **Stop and remove the install**. A step that is already running finishes first.

## Start a team there

1. Click **Start a team there** when the machine is connected. Later, open a new team, click **on This Mac** in the task
   field and choose the machine.
2. Type the path of the project on that machine, or choose one of the git repositories that Assieme suggests.
3. Continue as you do for [a team on your Mac](./your-first-team.md).

The team appears in the team menu under the machine's name. A machine without a team is not listed there.

## What is different

You answer questions, review changes and merge in the same way. The work happens on the other machine, which changes a
few details:

| On your Mac | On another machine |
|---|---|
| A merge changes the project on your Mac | A merge changes the project on that machine. Push or pull to bring it to your Mac |
| Tests run on your Mac | Tests run on that machine, with the tools installed there |
| A preview runs on your Mac and opens in your browser | The preview runs there and opens in your browser. Assieme carries it over SSH to a `localhost` address on your Mac |
| A pull request, or a push by an agent with [Full control](./permissions-and-privacy.md#full-control), uses your git and GitHub sign-in | It uses the git and GitHub sign-in on that machine |
| Full tests and builds of all teams [take turns](./limits-and-schedules.md#full-tests-and-builds-take-turns) | That machine has its own queue, which runs one at a time. The setting on your Mac does not change it |
| A model on your Mac or your Claude plan lists [an agent's claims](./how-it-checks-claims.md) | A model on that machine or the Claude plan signed in there lists them. You choose once for each machine |
| You can [schedule a run](./limits-and-schedules.md#schedule-a-run) | Schedules start teams only on your Mac |
| **Settings › Fixes**, **Notifications** and the daily limit for new teams apply | **Settings › Fixes** and the daily limit for new teams apply there too. Your choices in **Notifications** do not: you get all notifications from that machine |
| **Open in editor**, file links in a terminal and dropping files into a terminal work | They do not work from your Mac, because the files are on that machine |

## When the connection is lost

The agents continue. Assieme shows what they were doing when it last saw them, and reconnects by itself. Until then you
cannot answer them or change the team. Assieme does not keep an answer you try to send, so send it again later.

- To try sooner, click **Try now**.
- If the machine wants you to log in again, click **Open Terminal** and log in there.
- If Assieme on the machine is too old to connect, click **Update it**. The agents keep working, and Assieme reconnects
  after the update.

You can close the Assieme window: news from the other machine still reaches you while Assieme is in the menu bar. If you
quit Assieme, the agents there continue, but you get no news from them until you open it again.

### After you log out of a Linux server

Some servers stop a user's programs when the last session ends. Assieme asks the server to keep them running, but the
server can refuse. If your agents stop when the connection ends, run this command once on the server:

```bash
sudo loginctl enable-linger -- "$USER"
```

## If Assieme cannot connect

| Message | What to do |
|---|---|
| It asks for a password | The machine has no key of yours, or refused it. Run `ssh-copy-id user@192.168.1.20` in Terminal with your own address, then click **Try again** |
| Its host key changed | Assieme did not connect and sent no data. If you reinstalled the machine, click **Copy command**, run the command in Terminal to remove the old key, then connect again. If you did not, find out why before you continue |
| It could not be reached | Check that the machine is on, and check the address |

## Update Assieme there

After you update Assieme on your Mac, update it on each machine:

1. Click the team name in the top bar and choose **Connect a machine…**.
2. Open **Connected machines** and click **Check** beside the machine.
3. If Assieme there is older, click **Update it**.

The agents keep running during the update.

## Remove a machine

1. Stop the machine's teams first, if you do not want them to continue.
2. Click the team name in the top bar and choose **Connect a machine…**.
3. Open **Connected machines** and click **Remove** beside the machine, then confirm.

Your Mac stops showing the machine and its teams. The projects, the agents' branches and Assieme's own files stay on the
machine, and agents that are running there continue.

## Next step

[Permissions, privacy and security](./permissions-and-privacy.md): what agents can do on any machine.
