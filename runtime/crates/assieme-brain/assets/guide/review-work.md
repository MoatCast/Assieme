---
name: review-work
description: Use before looking at, testing, sending back or merging the work of an Assieme agent. For requests such as "show me what the builder changed", "is it ready?", "merge it" or "have it fix what the reviewer found".
---

If this session has no Assieme tools, follow the use-assieme skill first.

An agent's work reaches the person's branch only through a merge. `app_read` runs the actions below that read; `app_action` runs the ones that make a change, and asks the person first. Claude Code's auto mode shows no such question: there, use `app_action` only for what the person asked for, and ask in chat about the rest. Both take the action as `name` and its parameters as `params`. They take `team` and `role`, the agent's name, unless it says otherwise here.

## 1. Look

1. `review.waiting`, with no parameters, lists every agent with commits to merge, also one that is still working. If there is more than one, take work that shares no files with other work first. An agent that is not listed has committed no changes: look at `review.unsaved` before you say so. A reviewer or planner has no branch: `agent.work` shows its summary, and `findings.list`, with `team` only, what the team found.
2. `review.get` returns the diff, the checks, the reviewer's notes and `tip`, the commit you are looking at. If `too_big` is true, the diff was left out: say so, name the `files`, and offer to open the review in the app. If `unread` is true, Assieme could not read the changes: say that, never that there are none.
3. Check that the work is finished. It is not while `agent` shows `working` true, or a `reviewer` check says that a reviewer is still reading. If `checks` has an entry with the id `uncommitted`, part of the work is missing from the diff and a merge is refused: ask the agent to commit it with `review.ask`, or use `review.commit_unsaved` with `tip` if the agent has stopped. The separate `uncommitted` list next to `checks` holds the person's own files, not the agent's: leave those for step 4.
4. If the `tests` check says "Not tested yet", Assieme has not run them on this commit, and it refuses a merge until it has. When the person only wants to see the change, say that the tests have not run, and offer to run them. When they want a verdict or a merge, run them:
   - `review.test_command`, with `team` only, gives the team's command (`set`) or a suggestion (`suggest`).
   - `review.run_tests` with `command` starts it and returns at once. Read `review.get` until the check no longer says that the tests are running or waiting to run: another full test run or build on this Mac can hold them up. If the check has `with`, they ran on the agent's work combined with that branch and can still pass in its copy: when you send a failure back, tell the agent to run `git rebase` onto that branch first.
   - If there is no command, or the check still says "Not tested yet" after a run, find the project's full test command, agree on it with the person, save it with `review.set_test_command`, and run that one.
   - A `tests` check with `none_ran` true is no pass, although its state is "ok": no test ran. One with `unfinished` true did not finish. `skipped` counts the tests that were skipped.
   - If tests fail, look at `claim_check`: Assieme may have run them on the starting branch too. `covers` true means that every failing test also fails there, so the merge is not refused for them. `both` is how many fail there too, and `others` how many were not shown to fail there. While its `state` is "pending", that check still runs, and a merge waits for it.
   - If a merge is refused because the branch has changed since the tests ran, run them again.
   - A container agent's tests don't run on this Mac. Say so: its work merges only with `force`.
5. Compare the agent's own summary (`agent.work`) with the diff and the tests. Look for tests that were skipped, deleted or weakened.
6. Read what Assieme found in the agent's recorded steps:
   - `reviewer.headline` lists in `unchecked` what was not checked: `tests` (no result), `combined` (not together with the branch the work goes to), `skipped` (how many were skipped) and `changes` (they could not be read).
   - `reviewer.note` with `tip` gives `facts` and, if the person chose a model for it, `claims`. `mark` is `matches`, `mismatch` or `cannot_tell`. Report each `mismatch` that is not marked `wrong`, and never present `cannot_tell` as proof. While `claims_state` is "pending", read it again after a few seconds.
   - `reviewer.step` with `tip` and `row` shows the step behind a line.

## 2. Report

Tell the person, in this order, in plain words and without the names of actions or parameters:
- **Verdict:** ready to merge, or not, and the main reason.
- **What changed,** in a sentence or two.
- **Tests:** how many passed, failed and were skipped in Assieme's own run, and whether that was together with the branch the work goes to; or that no test ran.
- **Not checked:** what Assieme could not check, if anything.
- **Problems:** each with its file and line, the reviewer's open notes included.
- **The next step** you suggest.

## 3. Send it back

Do this when the person asked for it or agrees. These actions also start an agent that has stopped, and ask the person first; `send_message` does neither, so don't use it for this.
- A reviewer's note: `review.note` with the `note` id and `action` "fix", or "ignore" if the person disagrees with it.
- Any other change: `review.ask` with `text`: what is wrong, where, and what you expect.
- A conflict: `review.conflicts` shows it, and `review.ask` with `conflicts` true has the agent resolve it.

Send a request once. `restarted` false means that the agent was already running, and `waiting` true that it gets the request as soon as it is free. A note you sent with "fix" leaves the list at once, before it is fixed. Follow the agent with `wait`. When it has finished, start again at step 1, and check in the new diff that the problem is gone.

## 4. Merge

Merge only when the person asked for it. "Merge it if it's fine" means: the agent and its reviewer have finished, tests passed in Assieme's own run (or every failing one also fails on the starting branch, and you said so), no conflicts and no open problem. Otherwise report, and let them decide.

1. If `review.get` has a `saved-edits` check, the merge also brings in the edits it names, which the person saved for this team. `review.folder_edits` does not list them. Name them and ask before you merge.
2. `review.folder_edits` lists the person's own uncommitted edits in the project folder. They are the person's, not the agent's. A merge cannot leave them out: it commits them first, or it is refused.
   - `ignored`: the person has to move those files first.
   - No files: go on.
   - Files, and no `clashes`: name them and ask: "Shall I commit them to your branch and then merge? One undo reverses both." On a yes, pass exactly those files as `commit_edits`.
   - `clashes`: the agent changed the same lines. Offer `review.ask` with `conflicts` and `mine` true.
3. `review.merge` with the `tip` from your last `review.get`.
4. `force` merges although tests failed, have not finished or could not run, or the agent is still working. Use it only after you told the person which of these it is and they said to merge anyway.

Then tell the person which branch received the work, that it is not pushed, and any `problem` in the reply. You can undo the merge for them until the time in `undo_until`, but no longer once that branch has another commit or is pushed, or the agent is started again. Merging also stops the agent and removes its copy.

Before you merge another agent's work, read its `review.get` again, and tell the person that a second merge ends the undo of the first.
