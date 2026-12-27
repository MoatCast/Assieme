---
title: How Assieme checks claims
description: What Assieme compares when an agent says its work is done, what each result means, and what it cannot tell.
---

Agents end their work with a message such as "All tests pass and the change is committed". That message can be wrong.
The review page compares it with what the agent did.

This page explains how the comparison works. [Review and merge](./review-and-merge.md) covers the rest of a review.

## Two parts

| Part | What it shows | Where it comes from | On by default |
|---|---|---|---|
| What the agent did | Facts about its tests and edits | The agent's own log, and git | Yes |
| What the agent said | A warning for each claim in its last message that its steps or changes do not support | An AI model lists the claims. Assieme checks them | No |

The review shows both among its other checks. Each warning, and each fact that Assieme cannot tell, has its own line. The
checks that passed share one line: click it to see them all. Both parts work for Claude Code and Codex. For an agent in
a container, Assieme reads no log and shows neither part. If it cannot find the log of another agent, it shows only what
git knows and gives the reason.

## What the agent did

No AI model takes part here. Assieme reads the steps of the agent's last piece of work and the changes on its branch:

| Fact | A warning means |
|---|---|
| Tests after the last edit | The tests failed, or Assieme saw no test command that it recognises after the last edit. It knows common commands such as `npm test`, `cargo test` and `pytest`, but not a script of your own |
| Files changed outside its edits | A file changed, but not through the agent's edit steps. A script or a formatter can do this. The warning is on the file's own row. If a command that the agent ran may have changed the file, the row says that Assieme cannot tell |
| Skipped and deleted tests | The change adds a common skip marker, such as `it.skip` or `@pytest.mark.skip`, to a test file, or deletes a test file. Assieme looks only in files and folders named as tests |

Click a line with **›** to see what it is based on: a command and its output, a file in the changes, or the agent's
message.

When the evidence is not clear, Assieme says **Cannot tell**. For example, the agent may have cut the output of a passing
test run with `| tail`, or left the tests running in the background. Click **Run the tests now** if it is offered.

## What the agent said

When you turn this on, there are three steps:

1. Assieme splits the agent's last message into numbered sentences and sends them to the model you chose.
2. The model lists the claims it finds, each with a sentence number and one of eight kinds. It does not decide whether
   they are true.
3. Assieme checks each claim itself, with fixed rules.

You see a warning for each claim that is not supported. It quotes the agent's own sentence and gives the reason. No text
from the model appears.

### The eight kinds of claim

| Claim | Matches, and is not listed, when |
|---|---|
| Tests pass | The full test suite ran after the last edit and passed. If the sentence only reports one test command, that command passed |
| Tests added | The change adds a test |
| Builds | A build ran after the last edit and passed |
| Lint passes | A lint or format check ran after the last edit, and passed without warnings |
| Committed | The branch has commits, and no edits are left out of them |
| Working tree clean | The agent's copy has no uncommitted changes |
| File changed | The named file is in the change |
| File removed | The change deletes or renames the named file |

Assieme recognises tests in common frameworks. For code that it does not recognise in a test file, the warning ends with
**but no step shows it**. Apart from Rust's `#[test]`, which counts in any file, it looks only in files and folders
named as tests, so for a test elsewhere the warning can end with **but the changes show otherwise**.

### What a warning means

- **Said "…", but step 12 shows otherwise**, or **but the changes show otherwise.** The agent's steps or changes show
  the opposite. For example, the last test run failed, or the named file did not change.
- **Said "…", but no step shows it.** Assieme found no evidence either way. The claim can still be true, so check it
  yourself.

A claim that the steps or changes support is not listed. This needs clear evidence. For example, if the agent says that
all tests pass but ran only one test file, you see **but no step shows it**.

## Choose who reads the message

The first time you review finished work, Assieme asks **Check what agents say against what they did?** Choose a model
and click **Check claims**:

- **A model on your Mac**, in LM Studio, Ollama, llama.cpp or Jan. Its server must already be running on the usual port:
  1234, 11434, 8080 or 1337. It has no cost, and the message stays on your Mac.
- **Your Claude plan**, if Claude Code is installed. The text of the agent's last message goes to Anthropic, including
  any code the agent quotes in it. The changed files do not. Assieme usually makes one call for each version of a change
  you review. It makes another if the agent has worked or replied since, or if the last call failed. A [connected
  session](./control-from-claude-code-or-codex.md) that reads the evidence can also start the call. The limit is 50
  calls a day, and it makes none while your plan is at its limit.
- **A model on another computer of yours**, in a server that asks for a key, such as LM Studio or llama.cpp. Pair the
  computer first, in **Settings › Privacy › Pair a computer…**, with its IP address and key. The computer must be on
  your own network or on Tailscale. The message goes to that computer. Without Tailscale the connection is not
  encrypted, so other devices on the network can read the message and the key.

**Not now** hides the question for a week.

To change the model later, click **•••** in a review, then **Choose who checks claims…**. You can also change it for
this Mac in **Settings › Privacy**, under **Check what agents say**. To turn the check off, choose **Off** there.

For a team on [another machine](./other-machines.md), the check runs there. Assieme asks once for that machine and
offers the models and the Claude plan it finds on it.

## What it does not do

- **It does not judge the code.** A change can match every claim and still be wrong. Read it, or ask a reviewer agent.
- **Its results do not stop a merge.** You decide. An [agent that merges for
  you](./review-and-merge.md#when-an-agent-merges-for-you) does not wait for them. There is one wait for you: while
  Assieme checks whether failing tests [also fail on your main
  branch](./review-and-merge.md#when-the-tests-also-fail-on-main), you cannot merge. This check needs no model.
- **It does not find every claim.** It checks at most eight in each message, and reads only the first 40 sentences or
  4,000 characters. It leaves out a sentence with a word such as "not", "no" or "without", even "All tests pass without
  errors". "No uncommitted changes" is an exception and is checked.

If a warning is wrong, click its line, or the file it is about, then click **This warning is wrong**. For a check that
passed, open the line for the passed checks and click **This check is wrong** beside it. A warning that you marked no
longer needs your attention. It moves to the passed checks, where you can click **Undo** to take this back. For a warning
about a file, **Undo** is above that file's changes.
Assieme records it on the machine where the team runs, normally your Mac, without the text of the message.

## Next step

[Review and merge](./review-and-merge.md): use these results to decide what to merge.
