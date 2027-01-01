---
title: Review and merge a coding agent's changes
sidebar:
  label: Review and merge
description: What Assieme checks in a finished change, how to send it back, and how to merge, undo or discard it.
---

Every agent that edits files works on its own branch. Its change reaches your branch only when you merge it, unless you
gave the team Full control: see [When an agent merges for you](#when-an-agent-merges-for-you). This page explains what
Assieme checks first, and what each choice does.

## Open a review

Select an agent that has finished and click **Review changes**, or press **⌥⌘R** (press **⌘L** first if you are typing
in a terminal). Changes from a team you have stopped stay ready to review. When no team is running, the main window
lists them under **To review**. Click one to open its review.

While another team is running, open the team menu in the top bar: it shows which teams have changes to review, and lists
stopped teams under **Stopped**. Click a stopped team to open its review.

If several agents have changes, Assieme suggests an order. Select an agent that has finished: its card shows **Merge
order** and the place of this change, such as **Review 1 of 3 in merge order**. Use the arrows to go to the previous or
the next change. Changes that share no files come first. When two changes edit the same file, the card says
which to take first. The order looks only at shared files, so two changes to different files can still affect each
other.

![A review of builder-2's change: 42 tests pass together with main, and it lists the three changed files. After a click on Merge into main, Assieme asks to commit your own edits first, shows each step, then offers Undo for both.](../../assets/readme/merge.gif)

## Read the checks

A check that needs your attention comes first, on its own line. The checks that passed share one line, such as **42 tests
pass together with `main`**. Click a line with **›** to open its details: the output of the tests, a step in the agent's
session, a file in the change, or the agent's own message. The line for the passed checks opens the full list, which
also names what Assieme did not check.

| Check | What it tells you |
|---|---|
| Tests | Whether the project's tests pass on the agent's last commit, together with your branch |
| Conflicts | Whether git can merge the change into your branch |
| Shared files | Whether another agent changed the same files. Click the line to see both changes |
| Uncommitted changes | Appears when the agent left edits out of its commit |
| Your saved edits | Appears when the merge also brings edits of yours that Assieme saved for the team. It names the files |
| Reviewer | Appears while a reviewer is still reading this change. You can merge without waiting |

### How the tests run

Assieme runs the tests when you open the review, in a temporary copy of the project. The copy combines the agent's last
commit with the newest version of the branch that receives the change, so a problem that appears only when the two meet
shows before you merge. If the two conflict, Assieme tests the agent's commit without your branch. If those tests
pass, the agent's card says **Conflicts with `main`, so tested without it**.

The tests run on your Mac with your permissions, and stop after 15 minutes. If another full test run or a build is going
on, the tests line says **Waiting to run the tests…**, because [full tests and builds take
turns](./limits-and-schedules.md#full-tests-and-builds-take-turns). They start by themselves.

Assieme looks for a test command near the changed files, such as a `test` script in `package.json`, `cargo test` or
`pytest`. If it finds none, it asks **Which command runs this team's tests?** once for each team. Enter one command,
without pipes or variables. If Assieme finds a command but cannot run it, for example because packages are not installed
in the agent's copy, the tests line says so.

If no test ran, if every test was skipped, or if the run stopped before the end, the tests line says so. Assieme does not
count such a run as a pass.

The tests of an agent that works in a container do not run on your Mac. Run them in its container.

### When the tests also fail on main

When tests fail, Assieme checks whether the same tests also fail on your branch without the agent's work. It does this
by itself if your tests run with pytest or cargo-nextest and the output names every failing test. It also checks when an
agent names a test and says that it already fails on your main branch. It does neither for an agent in a container.

The result follows the number of failures in the review. The agent's card shows the same result, with "failed" instead of
"fail":

| Result | What it means |
|---|---|
| **3 of 212 tests fail, on `main` too** | Every failing test also fails without the agent's work. You can merge without an extra question |
| **3 of 212 tests fail, 2 of them on `main` too** | One failure is new. **Ask builder to fix it** asks only for that one |
| **3 of 212 tests fail, but not on `main`** | None of these tests fails without the agent's work. A test that the agent added may not exist there |
| **3 of 212 tests fail, and one that `builder` named passes on `main`** | The agent said that this test already failed on your branch, but it passes there |

If Assieme cannot tell, the line shows only the failures.

## Compare what the agent said with what it did

For Claude Code and Codex agents, the review also compares the change with the agent's recorded steps. It shows whether
tests passed after the agent's last edit and whether it skipped or deleted tests.

A note about one file is on that file's row:

- **Existing test changed**: the agent removed or changed lines in a test file that already existed.
- **No step by `builder` edited it**: the file changed, but not through the agent's edit steps.
- **Cannot tell whether `builder` edited it**: a command that the agent ran may have changed the file.

### Check the closing message

An agent's last message makes claims, such as "I added tests for the retry". Assieme can check each one against the
agent's steps and changes, but this is off until you choose a model to read the message. A claim that they do not
support then appears among the checks as a warning, such as **Said "All tests pass", but no step shows it**. Claims that
match are not listed.

To choose or change the model, click **•••**, then **Choose who checks claims…**.
[How Assieme checks claims](./how-it-checks-claims.md) explains each warning, the models you can choose, and where the
text of the message goes.

## Read the changed lines

Choose a file to see its changes. A reviewer agent's comments appear beside the lines they refer to. Click **×** on
a comment you disagree with. Comments come from Claude Code and Codex reviewers that do not run in a container. For any
other reviewer, read its terminal.

The editor icon above the changed lines opens the file in Cursor, VS Code, Zed or Sublime Text, in that order. Assieme
first looks for an editor whose terminal command is installed (`cursor`, `code`, `zed` or `subl`), then for one in your
Applications folder. If it finds none, the file opens in your Mac's default text editor.

For a web project, click **Start preview** to run the agent's version before you merge it. The preview runs with your
permissions. If the agent changed the scripts that start it, Assieme asks you to read those changes first. The preview
of an agent that works in a container cannot run on your Mac.

## Send the change back

| Situation | What to click |
|---|---|
| The reviewer left comments | **Ask builder to fix 3 comments** sends every open comment |
| The tests fail | **Ask builder to fix it**. The request already holds the end of the test output. Add to it if you like, then click **Send to builder** |
| The change conflicts with your branch | **Ask builder to resolve it** |
| The agent left edits out of its commit | **Ask builder to commit them**. If the agent has stopped, click **Commit its edits** and Assieme commits them for you to review |
| The agent stopped in the middle of a merge in its copy | **Ask builder to finish it** |
| You want a different change | **Ask for changes…**, beside **Merge** or in the **•••** menu. Type the request and click **Send to builder** |

If the agent has stopped, it starts again with your request.

## Merge

Click **Merge into main**. The button names the branch that receives the change: the one you were on when the team
started. If that branch is gone, a check names the branch that is used instead. Assieme makes a merge commit on your Mac
and does not push it.

Merging also stops the agent and removes its copy of the project.

### Why a merge is refused

When **Merge** has to wait, the line above it gives the reason and, where there is one, the next step. Some reasons
appear only after you click **Merge**. Assieme does not merge while:

- the change conflicts with your branch
- the agent has uncommitted edits in its copy, is in the middle of a merge there, or has not committed a change yet
- the agent's copy is on another branch and has uncommitted edits. Switch it back to its own branch
- your project folder is in the middle of another merge or a rebase
- one of your uncommitted files has a staged version that differs from the file. Commit or unstage it first
- the merge would change a file in your project folder that git ignores. Move the file first
- the agent's commits contain a private file, such as `.env`, that you included for the team. Ask the agent to take it
  out of its commits
- the branch that the work started from was deleted or renamed, and Assieme cannot tell where the change belongs. Create
  the branch again, then merge
- the agent added a commit that the review does not show yet; wait a few seconds for it to appear
- your branch has changed since the tests ran. Open the review again to test the change together with it, then merge
- Assieme is still checking whether the tests that failed, or that the agent named, [also fail on your
  branch](#when-the-tests-also-fail-on-main)

Your own uncommitted edits do not stop a merge, unless they change the same lines as the agent. See
[Merge with your own uncommitted edits](#merge-with-your-own-uncommitted-edits).

If the tests failed, did not run or are still running, or the agent is still working, Assieme asks you to confirm. Click
**Merge anyway** to continue, or **Not yet** to go back. When Assieme can count the failures, the button gives the
number, such as **Merge with 2 failing tests**.

Assieme does not ask because of the tests if [every failing test also fails on your
branch](#when-the-tests-also-fail-on-main), or if the tests line says **No test ran** or that all tests were skipped.
Read that line before you merge. If pytest reports that it found no tests, Assieme does ask.

### Merge with your own uncommitted edits

If your project folder has uncommitted edits, Assieme lists the files and asks before it merges. Click **Commit my edits
and merge**. Assieme commits your edits to your branch, then merges the agent's work. Your files stay as they are, and
one **Undo** reverses both steps. A new file that git does not track is included only if the merge would write the same
file.

If your project has commit checks (git hooks), they run first, and you see each step while it runs. Until your edits are
committed, you can click **Stop, don't merge**. If a check refuses the commit, Assieme does not merge. Click **Show the
problems ›** to read what the check reported.

If you and the agent changed the same lines, Assieme does not merge yet. Click **Ask builder to resolve it** to send the
agent your version, so that it can fit its work around yours. Your edits stay as they are. When the agent has finished,
read the change again and merge it. Assieme cannot send your version to an agent in a container.

### Resolve a conflict

Click the line **Conflicts with `main`** (it names your own branch) to see the files and lines, then click **Ask builder
to resolve it**. Assieme starts merging your branch into the agent's copy, and the agent edits the conflicting files and
commits the result. Your own branch does not change. When the agent has finished, read the change again before you merge
it.

Assieme starts this only when the agent has stopped working and has no uncommitted changes. For an agent in a container,
resolve the conflict yourself with git.

### Undo a merge

Click **Undo** on the merge's row in **Activity** within 24 hours. The agent's branch and copy come back, without files
that git ignores, such as installed packages. The agent stays stopped until you start it again. The copy of an agent in
a container comes back when you start that agent.

If the merge also committed your own edits, the same **Undo** makes them uncommitted again. Edits you have made since
the merge are kept. If they change the same lines as the merge, Assieme does not undo it. Click **Show the lines** to
see them, change them back, then undo again.

The undo is also refused if:

- you pushed the merge
- you added another commit to the branch, which includes merging another agent's change: undo the latest merge first
- you started the agent again
- your project folder is in the middle of a merge or a rebase: finish it, then undo again
- a file that git does not track is in the way: move it, then undo again
- one of your uncommitted files has a staged version that differs from the file: commit or unstage it, then undo again

### Remove a merge when Undo has ended

When you can no longer undo a merge, yours or an agent's, its row in **Activity** says why, such as **Undo has ended: 24
hours have passed.** While the team is running, you can click **Remove it from main…** on that row, then **Start an
agent to remove it**. The button names your own branch.

Assieme adds a builder to the team. It takes the change out in its own copy, keeps the later work, and uses tokens from
the team's daily limit. Your branch does not change until you review and merge the result.

## When an agent merges for you

In a team with [Full control](./permissions-and-privacy.md#full-control), the agent at the top of the team, or one that
works alone, merges the work into your branch and pushes it. It does not ask you first. Assieme runs the tests on the
result of each merge, and refuses the merge if they fail.

**Activity** lists what the agent did. To see only these rows, choose the filter **All agents**.

| Row | What it tells you |
|---|---|
| **planner merged builder's work into main** | The work is in your branch. While you can undo it, the second line gives the test result, or says that no tests ran |
| **planner did not merge builder's work into main** | The merge was refused. The second line says why: a conflict, tests that fail, or your own uncommitted edits in the same files |
| **planner pushed main to origin** | The branch is on your git remote. The second line gives the number of commits |
| **planner decided without asking you** | An agent with Full control answered an open question itself. This can be any agent at that level, not only the one that merges. Click **Read why** to read its reason in the **Team brief** |

If your uncommitted edits are in the way, commit them. Assieme does not commit them for an agent.

A merge by an agent does not stop the agent that did the work or remove its copy. Work that the agent has not merged,
and all work of an agent in a container, stays ready for you to review and merge.

Click **Undo** on the row of a merge within 24 hours, as for [your own merge](#undo-a-merge). It ends earlier when the
merge has been pushed or the branch has another commit. If the agent that merged is still running, Assieme tells it not
to merge that work again unless you ask. If it has stopped, it is not told.

The agent is told to push when the task is finished, so **Undo** can end soon after a merge. A push has no **Undo**. To
take pushed work out, use **Remove it from main…** as in [Remove a merge when Undo has
ended](#remove-a-merge-when-undo-has-ended), then push the result.

## Open a pull request instead

Choose **•••**, then **Open pull request**. Assieme pushes the agent's branch to `origin` and opens a pull request into
the branch the work started from. If that branch is not on `origin`, Assieme pushes it too. Your project needs a remote
named `origin`.

The pull request publishes only the commits that the review shows. Assieme refuses to open it if one of those commits
contains a file that git ignores in your project folder, or a private file that you included for the team, because such
a file can hold passwords. This also applies if a later commit deletes the file. Ask the agent to take it out of its
commits, then open the pull request again.

If your unsaved files were included when you started the team, or you sent the agent your own edits to resolve a
conflict, the agent's branch contains them, and the pull request publishes them too. The review's changed lines do not
show them. Assieme names these files and asks you first: click **Open pull request** to publish them, or **Not now**.
Without such files, the push happens as soon as you choose the menu item.

For a GitHub project, Assieme uses GitHub's `gh` command. Without `gh`, it opens the page on GitHub where you create the
pull request. If `gh` is installed, it must be signed in. If it fails, the branch is already pushed, so open the pull
request on GitHub yourself. For another git host, Assieme pushes the branch and you open the pull request there.

A pull request does not stop the agent or remove its copy.

## Discard a change

To reject a change, click **Discard…** below the review, then confirm with **Discard 3 changes** (the button shows your
own number). In a narrow window, the command is in the **•••** menu. This stops the agent and removes its branch and its
copy. You can undo it from **Activity** for 24 hours, unless you have started the agent again. The agent's uncommitted
edits come back too. Files that git ignores do not come back. For an agent in a container, uncommitted edits are lost.

If the work fixes [findings](./findings.md), they open again when you discard it, and their tasks go back to **To do**.

## Next steps

- [Answer agents](./answer-agents.md): questions, permission requests and messages.
- [Findings](./findings.md): the problems your agents report, and how to turn them into tasks.
- [How Assieme spots and fixes stuck agents](./stuck-agents.md): what happens when an agent stops making progress.
