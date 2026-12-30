---
title: Run several teams of coding agents at once
sidebar:
  label: Several teams
description: Run more than one team at a time, sort teams into folders, and open a team or an agent in its own window.
---

You can run several teams at the same time, for example one for each project. Each team has its own agents, task and
[daily limit](./limits-and-schedules.md).

To start another team, press **⌘N** or choose **New team…** in the team menu. The teams that are already running keep
working. All teams on this Mac [take turns to run full tests and
builds](./limits-and-schedules.md#full-tests-and-builds-take-turns).

## Switch between teams

Click the team's name in the top bar to open the team menu, then click a team. The menu shows how many agents each team
has, which teams need you and which have changes to review. Teams on [other machines](./other-machines.md) are listed
under the machine's name.

![The team menu, open over a team's window. The folder Work is open and holds the teams bookshop and payments-api. The folder Open source is closed and holds 3 teams.](../../../assets/pictures/window-bookshop.webp)

## Sort teams into folders

1. Open the team menu and right-click a team.
2. Choose **Move to folder**, then a folder from the list or **New folder…**.
3. For a new folder, type a name of up to 40 characters and press **Return**.

| To | Do this |
|---|---|
| Open or close a folder | Click it. A closed folder shows how many teams it holds, and whether one needs you |
| Move a team into another folder | Drag it onto the folder |
| Change the order | Drag a team or a folder up or down, or select it with the arrow keys and press **⌥↑** or **⌥↓** |
| Take a team out of its folder | Right-click the team and choose **Remove from folder** |
| Rename a folder | Right-click the folder and choose **Rename folder…** |
| Delete a folder | Right-click the folder and choose **Delete folder**. Its teams stay in the menu and keep running |

Folders only change the team menu. They do not move any files, and the agents do not see them. You cannot drag a team to
another machine.

A folder is hidden while none of its teams are in the menu, for example after you stop them. It returns when you start a
team with the same name again.

## Open a team in its own window

Open the team menu, point at a team and click **Open in new window**. You can then watch two teams side by side.

You can also press **⇧⌘N** for another window and choose its team in the team menu.

## Open an agent in its own window

Drag the agent from the list to a place outside the window. Or select the agent, open its **•••** menu and
choose **Open in its own window**. The new window shows only that agent, with its questions and its terminal.

An agent's terminal can be open in one window at a time. The other windows show **This terminal is open in another
window**, with two buttons: **Go to that window** and **Show it here**.

## Close a window

Press **⌘W**. The agents keep running. When you close the last team window, Assieme stays in the menu bar.

When you open Assieme again after quitting, your windows return to their places if their teams are running.

## Stop a team

Show the team, open the team menu and choose the last item, for example **Stop bookshop…**. You can also press **⌘.**
(Command and the full stop). The other teams keep running. To stop every team on this Mac, choose **File › Stop All
Teams…**.
