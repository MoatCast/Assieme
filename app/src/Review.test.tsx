import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { ReviewData, ReviewerNote } from "./bridge";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import Review, { footer, undoWhen } from "./Review";
import { flush } from "./test/helpers";

const DIFF = `diff --git a/retry.py b/retry.py
index 1111111..2222222 100644
--- a/retry.py
+++ b/retry.py
@@ -12,3 +12,4 @@
 import random
 import time
+def backoff():
 x = 1
@@ -30,2 +31,2 @@ def call():
 y = 2
-time.sleep(1)
+time.sleep(backoff())
diff --git a/config.py b/config.py
index 3333333..4444444 100644
--- a/config.py
+++ b/config.py
@@ -1,1 +1,1 @@
-a = 1
+a = 2
`;
const OK = [
  { id: "tests", state: "ok", text: "Tests pass, 212 of 212", detail: "" },
  { id: "conflicts", state: "ok", text: "No conflicts with main", detail: "" },
  { id: "own-files", state: "ok", text: "Changes test files only", detail: "" },
];
const DATA: ReviewData = {
  team: "shop", role: "builder-1", project: "checkout-service", base: "main", branch: "assieme/shop/builder-1", tip: "abc", ahead: 3,
  files: [{ path: "retry.py", add: 2, del: 1, binary: false, missing: false }, { path: "config.py", add: 1, del: 1, binary: false, missing: false }],
  diff: DIFF, too_big: false, checks: OK as ReviewData["checks"],
  notes: [
    { id: "n1", author: "reviewer", file: "retry.py", line: 14, text: "cap at 6s?" },
    { id: "n2", author: "reviewer", file: "retry.py", line: 88, text: "logs nothing" },
  ],
  agent: { live: true, working: false, address: "t1" },
};
const READY = { state: "ready", facts: [], claims: null, claims_state: "off", reason: null, source: null, cap: 50 };
const withChecks = (over: Partial<ReviewData>) => ({ ...DATA, ...over });
const onBack = vi.fn();
const onMerged = vi.fn();
const onDiscarded = vi.fn();
const open = async () => {
  render(<Review team="shop" role="builder-1" onBack={onBack} onMerged={onMerged} onDiscarded={onDiscarded} />);
  await flush();
};
/** An item of the "···" menu. */
const menu = async (name: string) => {
  fireEvent.click(screen.getByRole("button", { name: "More" }));
  fireEvent.click(screen.getByRole("menuitem", { name }));
  await flush();
};
const click = async (name: string | RegExp) => {
  fireEvent.click(screen.getByRole("button", { name }));
  await flush();
};

beforeEach(() => {
  vi.useFakeTimers();
  vi.clearAllMocks();
  b.previewList.mockResolvedValue([]);
  b.agentWork.mockResolvedValue({ task: null, part: null, summary: null, finished_at: null });
  b.reviewGet.mockResolvedValue(DATA);
  b.reviewMerge.mockResolvedValue({ role: "builder-1", base: "main", problem: null, undo: "u1" });
  b.reviewFolderEdits.mockResolvedValue({ files: [], ignored: [], clashes: [] });
  b.findingsList.mockResolvedValue({ findings: [], files_changed: false });
  b.reviewDiscard.mockResolvedValue({ role: "builder-1", problem: null });
  b.reviewAsk.mockResolvedValue({ restarted: false });
  b.reviewNote.mockResolvedValue({ ok: true });
  b.reviewEditor.mockResolvedValue({ ok: true });
  b.reviewPullRequest.mockResolvedValue({ url: "https://example.test/pull/7" });
  b.openLink.mockResolvedValue(undefined);
  b.reviewerNote.mockRejectedValue(new Error("no method reviewer.note")); // the note's own tests are in EvidenceNote.test.tsx
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

test("shows the task, the agent, the check time, checks and files", async () => {
  b.agentWork.mockResolvedValue({ task: "Tests for retry", part: null, summary: null, finished_at: null });
  await open();
  expect(screen.getByRole("heading", { name: "Tests for retry" })).toBeInTheDocument();
  expect(screen.getByText(/on its own copy/).textContent).toBe("By builder-1, on its own copy3 changes · 2 files");
  expect(screen.getByText(/^Checked by Assieme at \d\d:\d\d$/)).toBeInTheDocument();
  expect(screen.getByText("Tests for retry", { selector: "strong" })).toBeInTheDocument();
  expect(screen.getByText("Tests pass, 212 of 212")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: /config\.py/ })).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Merge into main" })).toBeEnabled();
});

test("draws the first file's diff with the unchanged lines between hunks", async () => {
  await open();
  expect(screen.getByText("def backoff():")).toBeInTheDocument();
  expect(screen.getByText("15 unchanged lines")).toBeInTheDocument();
  expect(screen.queryByText("a = 2")).toBeNull();
});

test("choosing a file shows its diff", async () => {
  await open();
  await click(/config\.py/);
  expect(screen.getByText("a = 2")).toBeInTheDocument();
  expect(screen.queryByText("def backoff():")).toBeNull();
});

test("a note sits under its line; one whose line has gone sits at the top", async () => {
  await open();
  const row = screen.getByText("def backoff():").closest("tr")!;
  expect(within(row.nextElementSibling as HTMLElement).getByText("cap at 6s?")).toBeInTheDocument();
  expect(screen.getByText(/which this change no longer includes/)).toBeInTheDocument();
  expect(screen.getByText("logs nothing").closest(".line-note")!.parentElement).toHaveClass("diff-area");
});

test("Ignore on a note under its line, and Hide on one whose line has gone, call the brain", async () => {
  await open();
  fireEvent.click(screen.getByRole("button", { name: "Ignore" }));
  await flush();
  expect(b.reviewNote).toHaveBeenCalledWith("shop", "builder-1", "n1", "ignore");
  fireEvent.click(screen.getByRole("button", { name: "Hide" }));
  await flush();
  expect(b.reviewNote).toHaveBeenLastCalledWith("shop", "builder-1", "n2", "ignore");
});

test("Ask to fix on a note whose line has gone sends and confirms", async () => {
  await open();
  fireEvent.click(screen.getByRole("button", { name: "Ask builder-1 to fix it" }));
  await flush();
  expect(b.reviewNote).toHaveBeenCalledWith("shop", "builder-1", "n2", "fix");
  expect(screen.getByText("Sent the note to builder-1.")).toBeInTheDocument();
});

test("merging with good checks needs no confirmation", async () => {
  await open();
  await click("Merge into main");
  expect(b.reviewMerge).toHaveBeenCalledWith("shop", "builder-1", "abc", false);
  expect(onMerged).toHaveBeenCalledWith({ role: "builder-1", base: "main", problem: null, undo: "u1" });
});

test("failing tests and a working agent ask first", async () => {
  b.reviewGet.mockResolvedValue(withChecks({
    agent: { live: true, working: true, address: "t1" },
    checks: [{ id: "tests", state: "bad", text: "3 of 212 tests fail", detail: "E boom" }, OK[1], OK[2]] as ReviewData["checks"],
  }));
  await open();
  expect(screen.getByText("E boom")).toBeInTheDocument();
  await click("Merge into main");
  expect(b.reviewMerge).not.toHaveBeenCalled();
  expect(screen.getByRole("dialog", { name: "The tests fail in this copy" })).toBeInTheDocument();
  expect(within(screen.getByRole("dialog")).getByText(/Merging also stops/).textContent).toMatch(
    /^Merging also stops builder-1 and cleans up its copy\. You can undo this until tomorrow, \d\d:\d\d, from its row in Activity\.$/);
  await click("Merge anyway");
  expect(b.reviewMerge).toHaveBeenCalledWith("shop", "builder-1", "abc", true);
});

test("Not yet closes the question without merging", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ agent: { live: true, working: true, address: "t1" } }));
  await open();
  await click("Merge into main");
  await click("Not yet");
  expect(b.reviewMerge).not.toHaveBeenCalled();
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("a starting branch that is gone turns Merge off", async () => {
  const text = "This work started from feature, which is no longer a branch in this project. Make feature again, then merge.";
  b.reviewGet.mockResolvedValue(withChecks({ checks: [OK[0], { id: "base", state: "bad", text, detail: "" }, OK[2]] as ReviewData["checks"] }));
  await open();
  expect(screen.getAllByText(text)).toHaveLength(2); // the check, and the line above Merge
  expect(screen.getByRole("button", { name: /^Merge into/ })).toBeDisabled();
});

test("conflicts and uncommitted changes turn Merge off", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ checks: [OK[0], { id: "conflicts", state: "bad", text: "Conflicts with main in a.py", detail: "" }, OK[2]] as ReviewData["checks"] }));
  await open();
  expect(screen.getByRole("button", { name: "Merge into main" })).toBeDisabled();
  cleanup();
  b.reviewGet.mockResolvedValue(withChecks({ checks: [...OK, { id: "uncommitted", state: "bad", text: "builder-1 has uncommitted edits in its copy", detail: "" }] as ReviewData["checks"] }));
  await open();
  expect(screen.getByRole("button", { name: "Merge into main" })).toBeDisabled();
  cleanup();
  b.reviewGet.mockResolvedValue(withChecks({ copy_on: "side", checks: [...OK, { id: "uncommitted", state: "bad", text: "builder-1 has uncommitted edits in its copy", detail: "" }] as ReviewData["checks"] }));
  await open();
  expect(screen.getByRole("button", { name: "Merge into main" })).toBeDisabled();
  expect(document.body.textContent).toContain("builder-1’s copy is on the branch side, with uncommitted edits. Switch it back to its own branch to merge.");
});

test("a refused merge shows the brain's words and keeps the screen", async () => {
  b.reviewMerge.mockRejectedValue("builder-1 added commits since you looked. Look again first.");
  await open();
  await click("Merge into main");
  expect(screen.getByText(/Look again first/)).toBeInTheDocument();
  expect(onMerged).not.toHaveBeenCalled();
});

test("shows git's text under Details", async () => {
  b.reviewAsk.mockRejectedValue("builder-1 has stopped and couldn't start again: Assieme couldn't make builder-1's copy.\n\nDetails:\ngit worktree add\nfatal: no");
  await open();
  await menu("Ask for changes…");
  fireEvent.change(screen.getByLabelText("Your request"), { target: { value: "cap at 6s" } });
  await click("Send to builder-1");
  screen.getByText(/couldn't make builder-1's copy\.$/);
  await click("Details");
  screen.getByText(/fatal: no/);
});

test("no Details without a detail", async () => {
  b.reviewMerge.mockRejectedValue("builder-1 added commits since you looked. Look again first.");
  await open();
  await click("Merge into main");
  expect(screen.queryByRole("button", { name: "Details" })).toBeNull();
});

test("Discard asks first and says what goes", async () => {
  await open();
  await click("Discard builder-1’s work…");
  expect(screen.getByRole("dialog", { name: "Discard builder-1’s work?" })).toBeInTheDocument();
  expect(within(screen.getByRole("dialog")).getByText(/This stops/).textContent).toMatch(
    /^This stops builder-1 and removes its copy\. Undo brings back its 3 changes and its uncommitted edits until tomorrow, \d\d:\d\d, from its row in Activity\.$/);
  await click("Keep it");
  expect(b.reviewDiscard).not.toHaveBeenCalled();
  await click("Discard builder-1’s work…");
  fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Discard 3 changes" }));
  await flush();
  expect(b.reviewDiscard).toHaveBeenCalledWith("shop", "builder-1", "abc");
  expect(onDiscarded).toHaveBeenCalledWith("Discarded builder-1’s work.", { role: "builder-1", problem: null });
});

test("Discard first says which fixed findings open again, and opens without that line when they can't be read", async () => {
  const fix = (id: number, priority: string, over = {}) => ({ id, priority, state: "fixed", checks: [], title: "t", task: { role: "builder-1", merged: false, ...over } });
  b.findingsList.mockResolvedValue({ files_changed: false, findings: [
    fix(1, "high"), fix(2, "high"), fix(3, "high", { merged: true }), fix(4, "low", { role: "builder-2" }), { ...fix(5, "low"), state: "open" }] });
  await open();
  await click("Discard builder-1’s work…");
  expect(b.findingsList).toHaveBeenCalledWith("shop");
  expect([...screen.getByRole("dialog").querySelectorAll("p")].map((p) => p.textContent!.split(". ")[0])).toEqual([
    "2 high priority findings are fixed in this work", "This stops builder-1 and removes its copy"]);
  await click("Keep it");
  b.findingsList.mockRejectedValue("timed out");
  await click("Discard builder-1’s work…");
  expect(screen.getByRole("dialog").querySelectorAll("p")).toHaveLength(1);
  expect(screen.queryByText("timed out")).toBeNull();
});

test("Discard says that a container agent's uncommitted edits don't come back", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ container: true }));
  await open();
  await click("Discard builder-1’s work…");
  const sheet = screen.getByRole("dialog");
  expect(sheet).toHaveTextContent("Undo brings back its 3 changes until");
  expect(sheet).toHaveTextContent("Its uncommitted edits are deleted for good, because it works in a container.");
});

test("Ask for changes sends the words and needs some", async () => {
  await open();
  await menu("Ask for changes…");
  expect(screen.getByRole("button", { name: "Send to builder-1" })).toBeDisabled();
  fireEvent.change(screen.getByLabelText("Your request"), { target: { value: "cap at 6s" } });
  await click("Send to builder-1");
  expect(b.reviewAsk).toHaveBeenCalledWith("shop", "builder-1", "cap at 6s");
  expect(screen.getByText("Sent to builder-1.")).toBeInTheDocument();
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("asking for a failing test's fix starts from what failed, and never replaces the person's own words", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ notes: [], checks: [
    { id: "tests", state: "bad", text: "3 of 212 tests fail", detail: "E boom", command: "npm test" }, OK[1], OK[2]] as ReviewData["checks"] }));
  await open();
  const words = () => (screen.getByLabelText("Your request") as HTMLTextAreaElement).value;
  const ask = () => fireEvent.click(screen.getAllByRole("button", { name: "Ask builder-1 to fix it" })[0]);
  ask();
  expect(words()).toBe("3 of 212 tests fail. Assieme ran `npm test`, and its output ends with:\n\nE boom\n\nPlease fix this and commit.");
  await click("Cancel");
  await menu("Ask for changes…"); // another request starts empty
  expect(words()).toBe("");
  fireEvent.change(screen.getByLabelText("Your request"), { target: { value: "cap at 6s" } });
  await click("Cancel");
  ask();
  expect(words()).toBe("cap at 6s");
});

test("a conflict is sent to the agent to resolve", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ checks: [OK[0], { id: "conflicts", state: "bad", text: "Conflicts with main in a.py", detail: "" }, OK[2]] as ReviewData["checks"] }));
  b.reviewResolve.mockResolvedValue({ restarted: true });
  await open();
  fireEvent.click(screen.getAllByRole("button", { name: "Ask builder-1 to resolve it" })[1]); // the footer's key
  await flush();
  expect(b.reviewResolve).toHaveBeenCalledWith("shop", "builder-1");
  expect(screen.getByText("builder-1 started again with your request.")).toBeInTheDocument();
});

test("tests that did not run ask first", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ checks: [{ id: "tests", state: "none", text: "Couldn't run the tests", detail: "" }, OK[1], OK[2]] as ReviewData["checks"] }));
  await open();
  await click("Merge into main");
  expect(b.reviewMerge).not.toHaveBeenCalled();
  expect(screen.getByRole("dialog", { name: "The tests did not run" })).toBeInTheDocument();
  await click("Merge anyway");
  expect(b.reviewMerge).toHaveBeenCalledWith("shop", "builder-1", "abc", true);
});

test("Escape closes a question", async () => {
  await open();
  await menu("Ask for changes…");
  fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
  await flush();
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("Open pull request opens its address", async () => {
  await open();
  await menu("Open pull request");
  expect(b.openLink).toHaveBeenCalledWith("https://example.test/pull/7");
});

test("a pull request that would publish the person's saved edits names them and asks first", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ saved: ["README", "notes.md"] }));
  await open();
  await menu("Open pull request");
  expect(b.reviewPullRequest).not.toHaveBeenCalled();
  const sheet = screen.getByRole("dialog", { name: "Publish your saved edits too?" });
  expect(sheet).toHaveTextContent("README and notes.md");
  fireEvent.click(within(sheet).getByRole("button", { name: "Not now" }));
  expect(b.reviewPullRequest).not.toHaveBeenCalled();
  await menu("Open pull request");
  await click("Open pull request");
  expect(b.reviewPullRequest).toHaveBeenCalledWith("shop", "builder-1", "abc", true);
  expect(b.openLink).toHaveBeenCalledWith("https://example.test/pull/7");
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("a pull request says when the branch it goes into was pushed too", async () => {
  b.reviewPullRequest.mockResolvedValue({ url: "https://example.test/pull/7", base: "feature", base_pushed: "feature" });
  await open();
  await menu("Open pull request");
  expect(screen.getByText(/feature was not on origin, so it was pushed too\./)).toBeInTheDocument();
});

test("a pushed branch with nowhere to open it says so", async () => {
  b.reviewPullRequest.mockResolvedValue({ url: null, detail: "The branch is pushed. Open the pull request on your git host." });
  await open();
  await menu("Open pull request");
  expect(b.openLink).not.toHaveBeenCalled();
  expect(screen.getByText(/on your git host/)).toBeInTheDocument();
});

test("Open in editor goes to the first changed line, and a deleted file can't open", async () => {
  await open();
  await click("Open in editor");
  expect(b.reviewEditor).toHaveBeenCalledWith("shop", "builder-1", "retry.py", 14);
  cleanup();
  b.reviewGet.mockResolvedValue(withChecks({ files: [{ path: "retry.py", add: 0, del: 2, binary: false, missing: true }] }));
  await open();
  expect(screen.getByRole("button", { name: "Open in editor" })).toBeDisabled();
});

test("a binary file and a diff too big say so", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ files: [{ path: "x.bin", add: 0, del: 0, binary: true, missing: false }], diff: "", notes: [] }));
  await open();
  expect(screen.getByText(/binary file/)).toBeInTheDocument();
  cleanup();
  b.reviewGet.mockResolvedValue(withChecks({ too_big: true, diff: "", notes: [] }));
  await open();
  expect(screen.getByText(/too big to show/)).toBeInTheDocument();
});

test("a branch that has gone says so, with the way back", async () => {
  b.reviewGet.mockRejectedValue("builder-1 has no branch to review.");
  await open();
  expect(screen.getByText("builder-1 has no branch to review.")).toBeInTheDocument();
  await click("builder-1");
  expect(onBack).toHaveBeenCalled();
});

test("a failed first load clears when the brain answers; a later blip keeps the view", async () => {
  b.reviewGet.mockRejectedValueOnce("offline");
  await open();
  expect(screen.getByText("offline")).toBeInTheDocument();
  await act(async () => { await vi.advanceTimersByTimeAsync(5000); });
  expect(screen.queryByText("offline")).toBeNull();
  b.reviewGet.mockRejectedValueOnce("blip");
  await act(async () => { await vi.advanceTimersByTimeAsync(5000); });
  expect(screen.queryByText("blip")).toBeNull();
  expect(screen.getByRole("heading", { name: "builder-1" })).toBeInTheDocument();
});

test("keeps polling for test results while open", async () => {
  await open();
  expect(b.reviewGet).toHaveBeenCalledTimes(1);
  await act(async () => { await vi.advanceTimersByTimeAsync(5000); });
  expect(b.reviewGet).toHaveBeenCalledTimes(2);
});

test("a file whose name has a space shows its diff", async () => {
  const diff = `diff --git a/my file.py b/my file.py
index 1111111..2222222 100644
--- a/my file.py\t
+++ b/my file.py\t
@@ -1,1 +1,1 @@
-a = 1
+a = 2
`;
  b.reviewGet.mockResolvedValue(withChecks({ diff, notes: [], files: [{ path: "my file.py", add: 1, del: 1, binary: false, missing: false }] }));
  await open();
  expect(screen.getByText("a = 2")).toBeInTheDocument();
});

test("note buttons wait while an action runs", async () => {
  let finish = () => {};
  b.reviewNote.mockReturnValue(new Promise((r) => { finish = () => r({ ok: true }); }));
  await open();
  fireEvent.click(screen.getAllByRole("button", { name: "Ask builder-1 to fix it" })[0]);
  await flush();
  for (const button of screen.getAllByRole("button", { name: "Ask builder-1 to fix it" })) expect(button).toBeDisabled();
  finish();
  await flush();
});

test("the first look asks for a fresh test run, later polls don't", async () => {
  await open();
  await act(async () => { await vi.advanceTimersByTimeAsync(5000); });
  expect(b.reviewGet.mock.calls.map((c) => c[2])).toEqual([true, false]);
});

test("the back link names where you came from", async () => {
  render(<Review team="shop" role="builder-1" from="Team" onBack={onBack} onMerged={onMerged} onDiscarded={onDiscarded} />);
  await act(async () => {});
  await click("Team");
  expect(onBack).toHaveBeenCalled();
});

test("an open reviewer comment is a fourth check, and makes Ask the filled key", async () => {
  await open();
  expect(screen.getByText("2 reviewer comments open")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Ask builder-1 to fix 2 comments" })).toHaveClass("ui-key-primary");
  expect(screen.getByRole("button", { name: "Merge into main" })).toHaveClass("ui-key-secondary");
  fireEvent.click(screen.getByRole("button", { name: /^config\.py/ }));
  await click("Show ›");
  expect(screen.getByRole("button", { name: /retry\.py/ }).getAttribute("aria-current")).toBe("true");
  await click("Ask builder-1 to fix 2 comments");
  expect(b.reviewNote.mock.calls.map((c) => [c[2], c[3]])).toEqual([["n1", "fix"], ["n2", "fix"]]);
});

test("a comment on a file outside the change still shows, over the first file", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ notes: [{ id: "n3", author: "reviewer", file: "sum.test.js", line: 3, text: "only one case is tested" }] }));
  await open();
  fireEvent.click(screen.getByRole("button", { name: /^config\.py/ }));
  expect(screen.queryByText("only one case is tested")).toBeNull();
  await click("Show ›");
  expect(screen.getByText("only one case is tested")).toBeInTheDocument();
  expect(screen.getByText(/which this change doesn’t touch/)).toBeInTheDocument();
});

test("with no comment open, Merge is the filled key, with what follows under it", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ notes: [] }));
  await open();
  expect(screen.queryByText(/reviewer comment/)).toBeNull();
  expect(screen.getByRole("button", { name: "Merge into main" })).toHaveClass("ui-key-primary");
  expect(screen.getByText(/You can undo it until/).textContent).toMatch(/^Merging adds builder-1’s 2 files to main and stops builder-1\. You can undo it until tomorrow, \d\d:\d\d\.$/);
});

const FAILING = [
  { id: "tests", state: "bad", text: "3 of 212 tests fail", detail: "" },
  { id: "conflicts", state: "bad", text: "Conflicts with main in retry.py", detail: "" },
  { id: "own-files", state: "warn", text: "builder-2 also changed config.py", detail: "" },
  { id: "uncommitted", state: "bad", text: "builder-1 has uncommitted edits in its copy", detail: "" },
] as ReviewData["checks"];
const VIEW = { title: "Conflicts with main", files: ["retry.py"], diff: DIFF };

test("an open page of conflicts follows the copy, and closes once they are resolved", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ checks: FAILING, notes: [] }));
  b.reviewConflicts.mockResolvedValue(VIEW);
  await open();
  await click("Show conflicts ›");
  b.reviewConflicts.mockResolvedValue({ ...VIEW, title: "Conflicts with main, read again" });
  b.reviewGet.mockResolvedValue(withChecks({ checks: FAILING, notes: [] }));
  await later();
  expect(screen.getByText("Conflicts with main, read again")).toBeInTheDocument();
  b.reviewConflicts.mockResolvedValue({ ...VIEW, files: [], diff: "" });
  b.reviewGet.mockResolvedValue(withChecks({ notes: [] }));
  await later();
  expect(screen.queryByText(/Conflicts with main, read/)).toBeNull();
});

test("each check that needs a follow-up links to it", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ checks: FAILING, notes: [] }));
  b.reviewConflicts.mockResolvedValue(VIEW);
  b.reviewCompare.mockResolvedValue({ ...VIEW, title: "Compared with builder-2" });
  b.reviewUnsaved.mockResolvedValue({ ...VIEW, title: "Uncommitted edits" });
  await open();
  await click("Show conflicts ›");
  expect(b.reviewConflicts).toHaveBeenCalledWith("shop", "builder-1");
  expect(screen.getByText("Conflicts with main")).toBeInTheDocument();
  await click("Changes");
  await click("Compare with builder-2 ›");
  expect(b.reviewCompare).toHaveBeenCalledWith("shop", "builder-1", "builder-2");
  expect(screen.getByText("Compared with builder-2")).toBeInTheDocument();
  await click("Changes");
  await click("Show uncommitted edits ›");
  expect(b.reviewUnsaved).toHaveBeenCalledWith("shop", "builder-1");
  await click("Changes");
  const [, resolve] = screen.getAllByRole("button", { name: "Ask builder-1 to resolve it" });
  expect(resolve).toHaveClass("ui-key-primary"); // the conflict comes before the failing tests
  fireEvent.click(screen.getByRole("button", { name: "Ask builder-1 to fix it" }));
  await flush();
  expect(screen.getByRole("dialog", { name: "What should builder-1 change?" })).toBeInTheDocument();
});

test("merge anyway after a failing test run forces the merge", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ checks: [FAILING[0], ...(OK.slice(1) as ReviewData["checks"])] }));
  await open();
  await click("Merge into main");
  expect(screen.getByRole("button", { name: "Not yet" })).toHaveClass("ui-key-primary"); // the safe key is the filled one
  await click("Merge anyway");
  expect(b.reviewMerge).toHaveBeenCalledWith("shop", "builder-1", "abc", true);
});

/** What the footer shows for a review: its line as text, the second key, Merge's kind and whether it is off. */
const foot = (over: Partial<ReviewData> = {}, s: Partial<Parameters<typeof footer>[1]> = {}) => {
  const d = withChecks({ role: "tester", files: [...DATA.files, { ...DATA.files[0], path: "c.py" }], notes: [], ...over });
  const f = footer(d, { comments: 0, edits: [], until: "tomorrow, 14:32", asked: false, ...s });
  const { container, unmount } = render(<>{f.line}</>);
  const text = container.textContent;
  unmount();
  return [text, f.next, f.mergeKind, f.mergeOff ? "off" : "on", ...(f.spin ? ["spinner"] : [])];
};
const bad = (id: string, text: string, over = {}) => ({ id, state: "bad" as const, text, detail: "", ...over });
const CONFLICT = { conflicts: ["retry.py"], checks: [bad("conflicts", "Conflicts with main in retry.py")] };
const FAILS = { checks: [bad("tests", "3 of 212 tests fail", { passed: 209, failed: 3 })] };
const GONE = "This work started from feature, which is no longer a branch in this project. Make feature again, then merge.";
const LEFT = bad("uncommitted", "tester has uncommitted edits in its copy");
const MERGE = "Merging adds tester’s 3 files to main and stops tester. You can undo it until tomorrow, 14:32.";

test.each([
  ["the claim check runs", { claim_check: { state: "pending", tests: [], failing: 1 } }, {}, ["Checking on main…", null, "primary", "off", "spinner"]],
  ["the target branch is missing", { checks: [bad("base", GONE)] }, {}, [GONE, null, "primary", "off"]],
  ["the conflict is being resolved", { unsaved: "resolving", checks: [LEFT] }, {}, ["tester is resolving the conflict…", null, "primary", "off", "spinner"]],
  ["a merge was left unfinished", { unsaved: "finish", checks: [LEFT] }, {}, ["tester has stopped in the middle of a merge in its copy.", "finish", "secondary", "off"]],
  ["asked to finish it", { unsaved: "finish", checks: [LEFT] }, { asked: true }, ["tester is resolving the conflict…", null, "primary", "off", "spinner"]],
  ["it has uncommitted edits", { unsaved: "ask", checks: [LEFT] }, {}, ["tester has uncommitted edits, which this merge would leave out.", "commit", "secondary", "off"]],
  ["asked to commit them", { unsaved: "ask", checks: [LEFT] }, { asked: true }, ["tester is committing its edits…", null, "primary", "off", "spinner"]],
  ["it stopped with uncommitted edits", { unsaved: "commit", checks: [LEFT] }, {},
    ["tester has stopped and left uncommitted edits. Assieme can commit them for you to review.", "commit", "secondary", "off"]],
  ["a conflict in a container", { ...CONFLICT, container: true }, {},
    ["tester works in a container. Merge main into its branch with git, then merge here.", null, "primary", "off"]],
  ["a conflict", CONFLICT, {}, ["tester and main both changed retry.py.", "resolve", "secondary", "off"]],
  ["asked to resolve it", CONFLICT, { asked: true }, ["tester is resolving the conflict…", null, "primary", "off", "spinner"]],
  ["no changes", { ahead: 0, files: [], checks: [] }, {}, ["tester has no changes to merge.", null, "primary", "off"]],
  ["edits that can't be committed here", { checks: [LEFT] }, {}, ["tester has uncommitted edits in its copy.", null, "primary", "off"]],
  ["open comments", {}, { comments: 1 }, [MERGE, "comments", "secondary", "on"]],
  ["failing tests", FAILS, {}, ["3 of 212 tests fail. You can still merge, after a confirmation.", "tests", "secondary", "on"]],
  ["the person's edits", {}, { edits: ["retry.py", "config.py"] },
    ["You have uncommitted edits in retry.py and config.py. Merge asks to commit them first.", null, "primary", "on"]],
  ["a reviewer reads", { reading: "reviewer" }, {}, ["reviewer is still reading. You can merge now, and undo it until tomorrow, 14:32.", null, "secondary", "on"]],
  ["every check passes", {}, {}, [MERGE, "changes", "primary", "on"]],
] as [string, Partial<ReviewData>, Partial<Parameters<typeof footer>[1]>, unknown[]][])("the footer when %s", (_, over, s, shows) => {
  expect(foot(over, s)).toEqual(shows);
});

test("the footer names the first reason: each state wins over every one after it", () => {
  const all = { claim_check: { state: "pending" as const, tests: [], failing: 1 }, reading: "reviewer" };
  const busy = { comments: 1, edits: ["a.py"] };
  const checks = [bad("base", GONE), ...CONFLICT.checks, LEFT, ...FAILS.checks];
  const line = (over: Partial<ReviewData>, s = busy as Partial<Parameters<typeof footer>[1]>) => foot({ reading: "reviewer", conflicts: ["retry.py"], ...over }, s)[0];
  expect(line({ ...all, unsaved: "ask", checks })).toBe("Checking on main…");
  expect(line({ unsaved: "ask", checks })).toBe(GONE);
  expect(line({ unsaved: "ask", checks: checks.slice(1) })).toBe("tester has uncommitted edits, which this merge would leave out.");
  expect(line({ checks: checks.slice(1) })).toBe("tester and main both changed retry.py.");
  expect(line({ checks: checks.slice(2), ahead: 0 })).toBe("tester has no changes to merge.");
  expect(line({ checks: checks.slice(2) })).toBe("tester has uncommitted edits in its copy.");
  expect(foot({ checks: checks.slice(3), reading: "reviewer" }, busy).slice(0, 2)).toEqual([MERGE, "comments"]);
  expect(line({ checks: checks.slice(3) }, { edits: ["a.py"] })).toBe("3 of 212 tests fail. You can still merge, after a confirmation.");
  expect(line({ checks: [] }, { edits: ["a.py"] })).toBe("You have uncommitted edits in a.py. Merge asks to commit them first.");
});

test("Merge is on in the footer only for the states that say so, also when a service sends less", () => {
  expect(foot({ checks: [bad("conflicts", "Conflicts with main in retry.py")] })).toEqual(["Conflicts with main in retry.py.", "resolve", "secondary", "off"]);
  expect(foot({ checks: [bad("tests", "Tests fail")] }).slice(0, 2)).toEqual(["The tests fail. You can still merge, after a confirmation.", "tests"]);
  expect(foot({ files: DATA.files.slice(0, 1) })[0]).toMatch(/^Merging adds tester’s 1 file to main/);
});

test("a conflict in a container offers no key that can't work", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ ...CONFLICT, notes: [], container: true }));
  await open();
  expect(screen.getByRole("button", { name: "Show conflicts ›" })).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: /to resolve it/ })).toBeNull();
  expect(mergeKey()).toBeDisabled();
});

test("Files stand right under the checks: five of 14, the open one among them, then all", async () => {
  const files = Array.from({ length: 14 }, (_, i) => ({ path: `f${i + 1}.py`, add: 1, del: 0, binary: false, missing: false }));
  b.reviewGet.mockResolvedValue(withChecks({ files, notes: [{ id: "n", author: "reviewer", file: "f9.py", line: 1, text: "why?" }] }));
  b.reviewerNote.mockResolvedValue(READY);
  await open();
  const side = document.querySelector(".review-side")!;
  const rows = () => [...side.querySelectorAll(".file-path")].map((f) => f.textContent);
  expect([...side.children].map((c) => c.querySelector("h2, .evidence-heading")?.textContent ?? "").slice(0, 4)).toEqual(["", "", "Files", "What builder-1 did"]);
  expect(rows()).toEqual(["f1.py", "f2.py", "f3.py", "f4.py", "f5.py"]);
  await click("Show ›"); // the comment's file is the ninth
  expect(rows()).toEqual(["f1.py", "f2.py", "f3.py", "f4.py", "f9.py"]);
  await click("Show all 14 files");
  expect(rows()).toHaveLength(14);
  expect(screen.queryByRole("button", { name: /^Show all/ })).toBeNull();
});

test("the menu offers to choose who checks claims once the note is ready; Not now only closes the choice", async () => {
  b.reviewerSources.mockResolvedValue({ sources: [{ kind: "claude" }] });
  await open();
  fireEvent.click(screen.getByRole("button", { name: "More" }));
  expect(screen.getAllByRole("menuitem").map((i) => i.textContent)).toEqual(["Ask for changes…", "Open pull request"]);
  cleanup();
  b.reviewerNote.mockResolvedValue(READY);
  await open();
  await menu("Choose who checks claims…");
  expect(screen.getByText("Check what agents say against what they did?")).toBeInTheDocument();
  await click("Not now");
  expect(screen.queryByText("Check what agents say against what they did?")).toBeNull();
  expect(b.reviewerChoose).not.toHaveBeenCalled();
  expect(b.reviewerLater).not.toHaveBeenCalled();
});

test("the question about failing tests names the first one, when the service knows it", async () => {
  const checks = (named?: string) => [bad("tests", "3 of 212 tests fail", { passed: 209, failed: 3, named }), OK[1]] as ReviewData["checks"];
  b.reviewGet.mockResolvedValue(withChecks({ checks: checks("test_backoff_timing") }));
  await open();
  await click("Merge into main");
  const said = () => screen.getByRole("dialog", { name: "3 tests fail in this copy" }).querySelector("p")!.textContent;
  expect(said()).toMatch(/^3 of 212 tests fail, including test_backoff_timing\. Merging also stops builder-1 and cleans up its copy\. You can undo this until tomorrow, \d\d:\d\d, from its row in Activity\.$/);
  expect(screen.getByText("test_backoff_timing").tagName).toBe("CODE");
  expect(screen.getByRole("button", { name: "Merge with 3 failing tests" })).toBeInTheDocument();
  cleanup();
  b.reviewGet.mockResolvedValue(withChecks({ checks: checks() }));
  await open();
  await click("Merge into main");
  expect(said()).toMatch(/^3 of 212 tests fail\. Merging also stops/);
});

const footLine = () => document.querySelector(".review-foot-line")!.textContent;
const mergeKey = () => screen.getByRole("button", { name: "Merge into main" });
const later = () => act(async () => { await vi.advanceTimersByTimeAsync(5000); });

test("the person's uncommitted edits: Merge asks to commit them, and merges with that list", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ notes: [] }));
  b.reviewFolderEdits.mockResolvedValue({ files: ["retry.py", "config.py"], ignored: [], clashes: [] });
  await open();
  await click("Merge into main");
  const sheet = screen.getByRole("dialog", { name: "Commit your edits before merging?" });
  expect([...sheet.querySelectorAll("code")].map((c) => c.textContent)).toEqual(["retry.py", "config.py", "main", "builder-1"]);
  expect(b.reviewMerge).not.toHaveBeenCalled();
  await click("Commit my edits and merge");
  expect(b.reviewMerge).toHaveBeenCalledWith("shop", "builder-1", "abc", false, ["retry.py", "config.py"]);
  expect(onMerged).toHaveBeenCalledWith({ role: "builder-1", base: "main", problem: null, undo: "u1" });
});

test("a failing test is asked about first, then the edits; both answers reach the merge", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ checks: [{ ...OK[0], state: "bad", text: "3 of 212 tests fail" }, OK[1], OK[2]] as ReviewData["checks"] }));
  b.reviewFolderEdits.mockResolvedValue({ files: ["README"], ignored: [], clashes: [] });
  await open();
  await click("Merge into main");
  expect(b.reviewFolderEdits).not.toHaveBeenCalled();
  await click("Merge anyway");
  expect(screen.getAllByRole("dialog")).toHaveLength(1);
  await click("Commit my edits and merge");
  expect(b.reviewMerge).toHaveBeenCalledWith("shop", "builder-1", "abc", true, ["README"]);
});

test("the open question about failing tests turns its merge key off when the agent's copy gets uncommitted edits", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ checks: [FAILING[0], OK[1], OK[2]] as ReviewData["checks"] }));
  await open();
  await click("Merge into main");
  expect(screen.getByRole("button", { name: "Merge anyway" })).toBeEnabled();
  b.reviewGet.mockResolvedValue(withChecks({ checks: [FAILING[0], OK[1], OK[2], FAILING[3]] as ReviewData["checks"] }));
  await later();
  expect(screen.getByRole("button", { name: "Merge anyway" })).toBeDisabled();
  await click("Merge anyway");
  expect(b.reviewMerge).not.toHaveBeenCalled();
});

test("a question about failing tests merges the commit it was asked about", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ checks: [{ ...OK[0], state: "bad", text: "3 of 212 tests fail" }, OK[1], OK[2]] as ReviewData["checks"] }));
  await open();
  await click("Merge into main");
  b.reviewGet.mockResolvedValue(withChecks({ tip: "newer", checks: [{ ...OK[0], state: "bad", text: "Tests fail, 9 of 212" }, OK[1], OK[2]] as ReviewData["checks"] }));
  await later();
  await click("Merge anyway");
  expect(b.reviewMerge).toHaveBeenCalledWith("shop", "builder-1", "abc", true); // the brain refuses a tip that moved
});

test("a commit that failed shows its card in the review", async () => {
  b.reviewFolderEdits.mockResolvedValue({ files: ["retry.py"], ignored: [], clashes: [] });
  b.reviewMerge.mockRejectedValue("Your edits could not be committed.\n\nDetails:\nruff: E501");
  await open();
  await click("Merge into main");
  await click("Commit my edits and merge");
  expect(screen.getByRole("alert").textContent).toContain("Not merged: your edits could not be committed");
  expect(onMerged).not.toHaveBeenCalled();
});

test("the same lines: after asking, the review says it was sent", async () => {
  b.reviewFolderEdits.mockResolvedValue({ files: ["retry.py"], ignored: [], clashes: [{ file: "retry.py", lines: [[41, 48]] }] });
  b.reviewResolve.mockResolvedValue({ restarted: false });
  await open();
  await click("Merge into main");
  await click("Ask builder-1 to resolve it");
  expect(b.reviewResolve).toHaveBeenCalledWith("shop", "builder-1", true);
  expect(screen.getByText("Sent to builder-1.")).toBeInTheDocument();
});

test.each([["at once", false], ["when its prompt is empty", true]])("the same lines: the merge has begun in its copy, so the agent told %s is not called stopped", async (_, waiting) => {
  b.reviewFolderEdits.mockResolvedValue({ files: ["retry.py"], ignored: [], clashes: [{ file: "retry.py", lines: [[41, 48]] }] });
  b.reviewResolve.mockResolvedValue({ restarted: false, waiting });
  await open();
  await click("Merge into main");
  b.reviewGet.mockResolvedValue(withChecks({ checks: DIRTY, unsaved: "finish" }));
  await click("Ask builder-1 to resolve it");
  expect(footLine()).toBe("builder-1 is resolving the conflict…");
  expect(mergeKey()).toBeDisabled();
});

test("a commit question that is open waits for a claim check that starts", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ checks: [FAILING[0], OK[1], OK[2]] as ReviewData["checks"] }));
  b.reviewFolderEdits.mockResolvedValue({ files: ["README"], ignored: [], clashes: [] });
  await open();
  await click("Merge into main");
  await click("Merge anyway");
  expect(screen.getByRole("button", { name: "Commit my edits and merge" })).toBeEnabled();
  b.reviewGet.mockResolvedValue(withChecks({ claim_check: { state: "pending", tests: ["t"], failing: 1 }, checks: [FAILING[0], OK[1], OK[2]] as ReviewData["checks"] }));
  await later();
  expect(screen.getByRole("button", { name: "Commit my edits and merge" })).toBeDisabled();
});

test("the card of a failed commit goes once the folder has no edits left", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ uncommitted: ["retry.py"] }));
  b.reviewFolderEdits.mockResolvedValue({ files: ["retry.py"], ignored: [], clashes: [] });
  b.reviewMerge.mockRejectedValue("Your edits could not be committed.\n\nDetails:\nruff: E501");
  await open();
  await click("Merge into main");
  await click("Commit my edits and merge");
  await later();
  expect(screen.getByText("Not merged: your edits could not be committed")).toBeInTheDocument();
  b.reviewGet.mockResolvedValue(withChecks({ uncommitted: [] }));
  await later();
  expect(screen.queryByText("Not merged: your edits could not be committed")).toBeNull();
});

test("a refusal shows its names in the code face, not between backticks", async () => {
  b.reviewMerge.mockRejectedValue("This merge changes `.env`, which git ignores in your project folder. Move it, then merge again.");
  await open();
  await click("Merge into main");
  expect(document.querySelector(".refused")!.textContent).toBe("This merge changes .env, which git ignores in your project folder. Move it, then merge again.");
  expect(document.querySelector(".refused code")!.textContent).toBe(".env");
});

test("a refusal for the edits the team started from is shown as the service words it", async () => {
  const words = "README still has the uncommitted edits this team started from. Commit them in your folder, then merge again.";
  b.reviewMerge.mockRejectedValue(words);
  await open();
  await click("Merge into main");
  expect(screen.getByText(words)).toBeInTheDocument();
  expect(screen.queryByText(/^Not merged/)).toBeNull();
});

test("uncommitted edits the review read keep Merge on and say what it asks", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ notes: [], uncommitted: ["retry.py", "config.py"] }));
  await open();
  expect(footLine()).toBe("You have uncommitted edits in retry.py and config.py. Merge asks to commit them first.");
  expect(mergeKey()).toBeEnabled();
  expect(mergeKey()).toHaveClass("ui-key-primary");
  b.reviewGet.mockResolvedValue(withChecks({ notes: [], uncommitted: ["a", "b", "c", "d", "e"] }));
  await later();
  expect(footLine()).toBe("You have uncommitted edits in 5 files. Merge asks to commit them first.");
});

const DIRTY = [...OK, { id: "uncommitted", state: "bad", text: "builder-1 has uncommitted edits in its copy", detail: "" }] as ReviewData["checks"];
const ASK = "Commit the uncommitted edits in your copy, new files too, so your work can be merged. Make no other changes.";

test("the footer says that Merge can't take a file git ignores, and that a stopped agent isn't stopped again", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ notes: [], uncommitted: [".env"], ignored: [".env"] }));
  await open();
  expect(footLine()).toBe("This merge changes .env in your project folder, which git ignores. Move it first: Merge can’t take it.");
  b.reviewGet.mockResolvedValue(withChecks({ notes: [], agent: { live: false, working: false, address: null } }));
  await later();
  expect(footLine()).toMatch(/^Merging adds builder-1’s 2 files to main\. You can undo it/);
});

test("the agent's uncommitted edits: Merge waits, and one key asks the agent to commit them", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ checks: DIRTY, unsaved: "ask" }));
  await open();
  expect(footLine()).toBe("builder-1 has uncommitted edits, which this merge would leave out.");
  expect(mergeKey()).toBeDisabled();
  expect(document.querySelectorAll(".review-keys .ui-key-primary")).toHaveLength(1);
  const foot = document.querySelector(".review-foot") as HTMLElement;
  fireEvent.click(within(foot).getByRole("button", { name: "Ask builder-1 to commit them" }));
  await flush();
  expect(b.reviewAsk).toHaveBeenCalledWith("shop", "builder-1", ASK);
  expect(footLine()).toBe("builder-1 is committing its edits…");
  expect(within(foot).queryByRole("button", { name: /^Ask/ })).toBeNull();
  expect(mergeKey()).toBeDisabled();
  b.reviewGet.mockResolvedValue(withChecks({ checks: DIRTY, unsaved: "ask", agent: { live: true, working: true, address: "t1" } }));
  await later();
  expect(footLine()).toBe("builder-1 is committing its edits…");
  b.reviewGet.mockResolvedValue(withChecks({ checks: DIRTY, unsaved: "ask" })); // it stopped, and its edits are still there
  await later();
  expect(footLine()).toBe("builder-1 has uncommitted edits, which this merge would leave out.");
  expect(within(foot).getByRole("button", { name: "Ask builder-1 to commit them" })).toBeEnabled();
});

test("an agent never seen at work on the request gives the key back after a minute", async () => {
  b.reviewGet.mockImplementation(async () => withChecks({ checks: DIRTY, unsaved: "ask" })); // each look is a new answer
  await open();
  fireEvent.click(within(document.querySelector(".review-foot") as HTMLElement).getByRole("button", { name: "Ask builder-1 to commit them" }));
  await flush();
  for (let i = 0; i < 10; i++) await later();
  expect(footLine()).toBe("builder-1 is committing its edits…");
  for (let i = 0; i < 3; i++) await later();
  expect(footLine()).toBe("builder-1 has uncommitted edits, which this merge would leave out.");
  expect(mergeKey()).toBeDisabled();
});

test("a look that began before the request, or before a newer look, changes nothing", async () => {
  const before = withChecks({ checks: [...OK.slice(0, 1), FAILING[1], OK[2]] as ReviewData["checks"] });
  b.reviewGet.mockResolvedValue(before);
  await open();
  let old = (_: ReviewData) => {};
  b.reviewGet.mockReturnValueOnce(new Promise((ok) => { old = ok; }));
  await later(); // this look is still out
  await act(async () => { await vi.advanceTimersByTimeAsync(10); });
  b.reviewGet.mockResolvedValue(withChecks({ checks: DIRTY, unsaved: "finish" }));
  const foot = document.querySelector(".review-foot") as HTMLElement;
  fireEvent.click(within(foot).getByRole("button", { name: "Ask builder-1 to resolve it" }));
  await flush();
  expect(footLine()).toBe("builder-1 is resolving the conflict…");
  old(withChecks({ notes: [] })); // it read the copy when it was clean
  await flush();
  expect(footLine()).toBe("builder-1 is resolving the conflict…");
  expect(mergeKey()).toBeDisabled();
});

test("a request to commit that is held says so, and the key stays", async () => {
  b.reviewAsk.mockResolvedValue({ restarted: false, waiting: true });
  b.reviewGet.mockResolvedValue(withChecks({ checks: DIRTY, unsaved: "ask" }));
  await open();
  const foot = document.querySelector(".review-foot") as HTMLElement;
  fireEvent.click(within(foot).getByRole("button", { name: "Ask builder-1 to commit them" }));
  await flush();
  expect(screen.getByRole("status").textContent).toBe("Held: goes in once the prompt is empty.");
  expect(footLine()).toBe("builder-1 has uncommitted edits, which this merge would leave out.");
});

test("a stopped agent's edits: Assieme commits them on the person's key, and Merge stays off until the review has read them", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ checks: DIRTY, unsaved: "commit", agent: { live: false, working: false, address: null } }));
  b.reviewCommitUnsaved.mockResolvedValue({ tip: "def" });
  await open();
  expect(footLine()).toBe("builder-1 has stopped and left uncommitted edits. Assieme can commit them for you to review.");
  expect(mergeKey()).toBeDisabled();
  await click("Commit its edits");
  expect(b.reviewCommitUnsaved).toHaveBeenCalledWith("shop", "builder-1", "abc");
  expect(mergeKey()).toBeDisabled();
  b.reviewGet.mockResolvedValue(withChecks({ tip: "def", notes: [] }));
  await later();
  expect(mergeKey()).toBeEnabled();
  expect(b.reviewMerge).not.toHaveBeenCalled();
});

test("an unfinished merge in its copy: ask it to finish while it is stopped, wait while it works", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ checks: DIRTY, unsaved: "finish" }));
  await open();
  expect(footLine()).toBe("builder-1 has stopped in the middle of a merge in its copy.");
  expect(mergeKey()).toBeDisabled();
  await click("Ask builder-1 to finish it");
  expect(b.reviewAsk).toHaveBeenCalledWith("shop", "builder-1", "Finish the merge in your copy, so your work can be merged. Make no other changes.");
  b.reviewGet.mockResolvedValue(withChecks({ checks: DIRTY, unsaved: "resolving", agent: { live: true, working: true, address: "t1" } }));
  await later();
  expect(footLine()).toBe("builder-1 is resolving the conflict…");
  expect(mergeKey()).toBeDisabled();
  expect(document.querySelectorAll(".review-keys .ui-key")).toHaveLength(1);
});

test("uncommitted edits Assieme can't have committed still keep Merge off", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ checks: DIRTY, unsaved: null, notes: [] }));
  await open();
  expect(footLine()).toBe("builder-1 has uncommitted edits in its copy.");
  expect(mergeKey()).toBeDisabled();
  expect(document.querySelectorAll(".review-keys .ui-key")).toHaveLength(1);
});

test("a reviewer that is still reading: Merge is on, in brown", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ notes: [], reading: "reviewer" }));
  await open();
  expect(footLine()).toMatch(/^reviewer is still reading\. You can merge now, and undo it until tomorrow, \d\d:\d\d\.$/);
  expect(mergeKey()).toBeEnabled();
  expect(mergeKey()).toHaveClass("ui-key-secondary");
});

test("while the claim is checked on main, Merge waits", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ notes: [], claim_check: { state: "pending", tests: ["test_retry_jitter"], failing: 1 } }));
  await open();
  expect(footLine()).toBe("Checking on main…");
  expect(screen.getByRole("button", { name: "Merge into main" })).toBeDisabled();
  expect(screen.getByRole("button", { name: "Merge into main" })).toHaveClass("ui-key-primary");
  b.reviewGet.mockResolvedValue(withChecks({ notes: [], claim_check: { state: "matches", tests: ["test_retry_jitter"], failing: 1 } }));
  await act(async () => { await vi.advanceTimersByTimeAsync(5000); });
  expect(footLine()).not.toBe("Checking on main…");
  expect(screen.getByRole("button", { name: "Merge into main" })).toBeEnabled();
});

test("Discard hands out its Undo and says until when, in the time of day", async () => {
  const until = new Date();
  until.setDate(until.getDate() + 1);
  until.setHours(14, 32, 0, 0);
  const result = { role: "builder-1", problem: null, undo: "a7", undo_until: until.toISOString() };
  b.reviewDiscard.mockResolvedValue(result);
  await open();
  await click("Discard builder-1’s work…");
  fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Discard 3 changes" }));
  await flush();
  expect(onDiscarded).toHaveBeenCalledWith("Discarded builder-1’s work. Undo stays in Activity until tomorrow, 14:32.", result);
  expect(undoWhen(new Date(2026, 11, 21, 9, 5), new Date(2026, 11, 21, 8))).toBe("today, 09:05");
  expect(undoWhen(new Date(2026, 11, 25, 14, 32), new Date(2026, 11, 21, 8))).toBe("Friday, 14:32");
});

test("at 750 px the panel stacks, and the footer stays pinned under the diff with its keys", async () => {
  vi.stubGlobal("ResizeObserver", class {
    constructor(private seen: (e: { contentRect: { width: number } }[]) => void) {}
    observe() { this.seen([{ contentRect: { width: 474 } }]); } // the review panel of a 750 px window
    disconnect() {}
  });
  try {
    b.reviewGet.mockResolvedValue(withChecks({ notes: [] }));
    await open();
    const review = document.querySelector(".review")!;
    expect(review).toHaveClass("narrow");
    const foot = review.querySelector(".review-foot")!;
    expect(foot.parentElement).toBe(review); // outside the body that scrolls
    expect(review.querySelector(".review-body")!.contains(foot)).toBe(false);
    expect(within(foot as HTMLElement).getByRole("button", { name: "Merge into main" })).toHaveClass("ui-key-primary");
    expect(foot.textContent).toMatch(/^Merging adds builder-1’s 2 files to main and stops builder-1\. You can undo it until tomorrow, \d\d:\d\d\.Ask for changes…Merge into main$/);
    expect(screen.getByText(/^Checked by Assieme at \d\d:\d\d · 3 changes · 2 files$/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /^config\.py/ })).toHaveClass("file-chip");
    await menu("Discard builder-1’s work…"); // Discard moves into •••
    expect(screen.getByRole("dialog", { name: "Discard builder-1’s work?" })).toBeInTheDocument();
  } finally {
    vi.unstubAllGlobals();
  }
});

/** The review panel of a 750 px window. */
const narrowly = async (fn: () => Promise<void>) => {
  vi.stubGlobal("ResizeObserver", class {
    constructor(private seen: (e: { contentRect: { width: number } }[]) => void) {}
    observe() { this.seen([{ contentRect: { width: 474 } }]); }
    disconnect() {}
  });
  try { await fn(); } finally { vi.unstubAllGlobals(); }
};
const strip = () => [...document.querySelectorAll(".strip-checks .check")].map((c) => c.textContent);

test("the narrow review says in short what passed, and in full what did not", () => narrowly(async () => {
  b.reviewerNote.mockResolvedValue(evidenceNote());
  b.reviewGet.mockResolvedValue(withChecks({ checks: [{ ...OK[0], command: "just check", passed: 212, failed: 0 }, OK[1], OK[2]] as ReviewData["checks"] }));
  await open();
  expect(strip()).toEqual(["212 of 212 tests passed", "No conflicts", "Test files only", "2 reviewer comments openShow ›"]);
  cleanup();
  b.reviewGet.mockResolvedValue(withChecks({ notes: [], checks: [OK[0], FAILING[1]] as ReviewData["checks"] }));
  await open();
  expect(strip()[0]).toBe("Tests passed"); // no counts were read
  expect(strip()[1]).toContain(FAILING[1].text);
}));

test("a run that disagrees with Assieme's keeps its full words in a narrow review", () => narrowly(async () => {
  b.reviewerNote.mockResolvedValue(testsNote("failed", "mismatch"));
  b.reviewGet.mockResolvedValue(withChecks({ checks: [{ ...OK[0], command: "just check", passed: 212, failed: 0 }] as ReviewData["checks"] }));
  await open();
  expect(strip()[0]).toBe("Tests pass, 212 of 212Assieme’s run passed 212 of 212; builder-1’s last run failed");
}));

test("changes that could not be read are said so, never as no changes, and the checks and Discard stay", async () => {
  const LINE = "Assieme couldn’t read the changes. Open Review again to try again.";
  for (const files of [[], DATA.files]) {
    b.reviewGet.mockResolvedValue(withChecks({ unread: true, diff: "", files, notes: [] }));
    await open();
    expect(document.querySelector(".review-main .diff-message")!.textContent).toBe(LINE);
    expect(document.querySelectorAll(".review-main .diff-message, .review-main .nothing")).toHaveLength(1);
    expect(screen.queryByText("No changes yet.")).toBeNull();
    expect(document.querySelector(".by")!.textContent).toMatch(files.length ? /3 changes · 2 files$/ : /3 changes$/);
    expect(screen.getByText("Tests pass, 212 of 212")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Discard builder-1’s work…" })).toBeEnabled();
    cleanup();
  }
});

test("a run without a test is not shown as passed, also in a narrow review, and its work can merge", async () => {
  const none = (id: string, text: string) => ({ id, state: "ok", text, detail: "", command: "cargo test", none_ran: true });
  b.reviewGet.mockResolvedValue(withChecks({ notes: [], checks: [none("tests", "All 5 tests were skipped"), none("extra-tests", "cargo test: No test ran"), OK[1]] as ReviewData["checks"] }));
  b.reviewerNote.mockResolvedValue(testsNote("failed"));
  const shown = () => {
    const row = screen.getByText("All 5 tests were skipped").closest(".check")!;
    expect([row, screen.getByText("cargo test: No test ran").closest(".check")!].map((r) => r.className)).toEqual(["check check-none", "check check-none"]);
    expect(within(row as HTMLElement).getByLabelText("Not checked")).toBeInTheDocument();
    expect(row.textContent).not.toMatch(/pass/);
    expect(mergeKey()).toBeEnabled();
  };
  await open();
  shown();
  expect(document.querySelector(".check-sub")!.textContent).toBe("Assieme ran cargo test · builder-1’s last run failed, step 38");
  fireEvent.click(mergeKey());
  await flush();
  expect(screen.queryByRole("dialog")).toBeNull();
  cleanup();
  await narrowly(async () => { await open(); shown(); });
});

test("a stopped run is not said to have failed tests; a failure beside it is", async () => {
  const STOPPED = bad("tests", "Tests took over 15 minutes, so they were stopped", { command: "just check", unfinished: true, none_failed: true });
  b.reviewGet.mockResolvedValue(withChecks({ notes: [], checks: [STOPPED, OK[1]] as ReviewData["checks"] }));
  b.reviewerNote.mockResolvedValue(testsNote("passed"));
  await open();
  expect(document.querySelector(".review-foot")!.textContent).toContain("Some tests did not finish. You can still merge, after a confirmation.");
  expect(document.querySelector(".check-sub")!.textContent).toBe("Assieme ran just check · builder-1’s last run passed, step 38");
  expect(document.querySelector(".check-sub")!.closest(".check")).toHaveClass("check-none");
  await click("Merge into main");
  expect(screen.getByRole("dialog", { name: "Some tests did not finish" })).toBeInTheDocument();
  cleanup();
  b.reviewGet.mockResolvedValue(withChecks({ notes: [], checks: [{ ...STOPPED, passed: 9, failed: 1, none_failed: undefined }, OK[1]] as ReviewData["checks"] }));
  await open();
  expect(document.querySelector(".review-foot")!.textContent).toContain("1 of 10 tests fail. ");
  expect(document.querySelector(".check-sub")!.textContent).toMatch(/^Assieme’s run failed 1 of 10/);
  expect(document.querySelector(".check-sub")!.closest(".check")).toHaveClass("check-bad");
  cleanup();
  // a test file that did not load has no failed test to count
  b.reviewGet.mockResolvedValue(withChecks({ notes: [], checks: [bad("tests", "Tests fail", { command: "just check", passed: 5, failed: 0 }), OK[1]] as ReviewData["checks"] }));
  await open();
  expect(document.querySelector(".check-sub")!.textContent).toBe("Assieme’s run failed; builder-1’s last run passed");
  cleanup();
  b.reviewGet.mockResolvedValue(withChecks({ notes: [], checks: [bad("tests", "api: Tests fail", { command: "just check", unfinished: true }), OK[1]] as ReviewData["checks"] }));
  await open();
  expect(document.querySelector(".review-foot")!.textContent).toContain("The tests fail. ");
  expect(document.querySelector(".check-sub")!.closest(".check")).toHaveClass("check-bad");
});

test("the narrow review folds the evidence and the preview", () => narrowly(async () => {
  b.reviewerNote.mockResolvedValue(evidenceNote());
  await open();
  const [did, preview] = [...document.querySelectorAll("details")];
  expect([did, preview].map((d) => d.querySelector("summary")!.textContent)).toEqual(["What builder-1 did ›", "Preview ›"]);
  expect([did.open, preview.open]).toEqual([false, false]);
  expect(screen.getByText("Tests passed after its last edit")).not.toBeVisible();
  await menu("Choose who checks claims…"); // the choice is in there
  expect(did.open).toBe(true);
  expect(screen.getByText("Check what agents say against what they did?")).toBeVisible();
  expect(preview.open).toBe(false);
  expect(document.querySelector(".review-foot")!.textContent).not.toContain("Discard");
}));

test("the narrow review opens the preview's section when it did not start", () => narrowly(async () => {
  b.previewList.mockResolvedValue([{ team: "shop", role: "builder-1", project: "/p", state: "failed", url: null, reason: "npm run dev stopped." }] as never);
  await open();
  const fold = [...document.querySelectorAll("details")].slice(-1)[0];
  expect(fold.querySelector("summary")!.textContent).toBe("Preview ›");
  expect(fold.open).toBe(true);
}));

test("an older service says so plainly, not \"no method\"", async () => {
  b.reviewConflicts.mockRejectedValue(new Error("no method review.conflicts"));
  b.reviewGet.mockResolvedValue(withChecks({ checks: FAILING, notes: [] }));
  await open();
  await click("Show conflicts ›");
  expect(screen.getByText("This action isn’t available yet. Update Assieme to use it.")).toBeInTheDocument();
});

test("without a task the heading and the breadcrumb name the agent and the project", async () => {
  b.agentWork.mockResolvedValue({ task: null, part: null, summary: null, finished_at: null });
  await open();
  expect(screen.getByRole("heading", { name: "builder-1" })).toBeInTheDocument();
  expect(screen.getByText("checkout-service", { selector: "strong" })).toBeInTheDocument();
});

const cite = (row: number | null, step?: number, file: string | null = null, line: number | null = null) => ({ row, file, line, step, at: step ? "14:27" : null });
const evidenceNote = (over: Partial<ReviewerNote> = {}): ReviewerNote => ({
  state: "ready", session: null, claims: null, claims_state: "off", reason: null, source: null, cap: 50, message: { row: 90, at: "14:30" }, facts: [
    { kind: "tests", mark: "matches", state: "passed", more: 0, text: { files: [] }, cites: [cite(9, 4)] },
    { kind: "outside_edits", mark: "mismatch", state: "outside", more: 0, text: { files: ["auth.py"] }, cites: [cite(5, 2)] },
    { kind: "skip_markers", mark: "mismatch", state: "added", more: 0, text: { files: ["config.py"] }, cites: [cite(null, undefined, "config.py", 1)] },
  ], ...over });
const said = (mark: "matches" | "mismatch" | "cannot_tell", sentence_text: string, over = {}) =>
  ({ claim: { kind: "builds" as const, sentence: 1 }, mark, row: null, sentence_text, ...over });
const evidenceRow = (text: string | RegExp) => screen.getByText(text, { selector: ".evidence-row .text" }).closest(".evidence-row")!;

test("a row of the evidence opens its step, or the diff at its line", async () => {
  b.reviewerNote.mockResolvedValue(evidenceNote());
  b.reviewerStep.mockResolvedValue({ title: "Bash", command: "pytest -q", at: "14:27", output: "212 passed" });
  await open();
  await click(/Tests passed after its last edit/);
  expect(b.reviewerStep).toHaveBeenCalledWith("shop", "builder-1", "abc", 9);
  // Paper "a step opened from the evidence note": ‹ Changes / Step N  HH:MM, the title, the command, the output
  expect(document.querySelector(".step-head")!.textContent).toBe("‹Changes/Step 414:27This check is wrong");
  expect(screen.getByRole("heading", { name: "Ran a command" })).toBeInTheDocument();
  expect(screen.getByText("pytest -q")).toBeInTheDocument();
  expect(screen.getByText("212 passed")).toBeInTheDocument();
  expect(screen.getByText(/^The step as the agent’s session recorded it/)).toBeInTheDocument();
  expect(evidenceRow("Tests passed after its last edit")).toHaveClass("on");
  fireEvent.keyDown(window, { key: "Escape" });
  await flush();
  expect(screen.queryByText("pytest -q")).toBeNull();
  expect(document.querySelectorAll(".evidence-row.on")).toHaveLength(0);
  b.reviewerStep.mockResolvedValue({ title: "apply_patch", command: "", at: "14:20", output: "" });
  await click(/no step by builder-1 edited it/);
  expect(screen.getByRole("heading", { name: "Edited a file" })).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "This warning is wrong" })).toBeInTheDocument();
  await click("Changes");
  b.reviewerStep.mockResolvedValue({ title: "WebFetch", command: "", at: "14:20", output: "page" });
  await click(/no step by builder-1 edited it/);
  expect(screen.getByRole("heading", { name: "WebFetch" })).toBeInTheDocument();
  await click("Changes");
  b.reviewerStep.mockResolvedValue({});
  await click(/Tests passed after its last edit/);
  expect(screen.getByText("Assieme could not find this step")).toBeInTheDocument();
  b.reviewerStep.mockRejectedValue(new Error("This agent's branch changed after the review opened. Open the review again to see its steps."));
  await click("Changes");
  await click(/Tests passed after its last edit/);
  expect(screen.getByText(/branch changed after the review opened/)).toBeInTheDocument();
  await click(/Skip added in config.py/);
  expect(screen.getByText("a = 2").closest("td")).toHaveClass("diff-code-selected");
  expect(screen.getByRole("button", { name: "This warning is wrong" })).toBeInTheDocument();
  fireEvent.click(document.querySelector(".review-side .file")!); // another file: no longer that row's proof
  expect(screen.queryByRole("button", { name: "This warning is wrong" })).toBeNull();
});

test("a claim without a step opens the agent's message, as plain text", async () => {
  b.reviewerNote.mockResolvedValue(evidenceNote({ claims_state: "ready", claims: [said("cannot_tell", "It builds")] }));
  b.reviewerStep.mockResolvedValue({ title: "message", at: "14:30", output: "Done. <b>It builds</b>." });
  await open();
  await click(/Said “It builds”, but no step shows it/);
  expect(b.reviewerStep).toHaveBeenCalledWith("shop", "builder-1", "abc", 90);
  expect(document.querySelector(".step-head")!.textContent).toBe("‹Changes/builder-1’s message14:30This warning is wrong");
  expect(screen.getByText("Done. <b>It builds</b>.")).toBeInTheDocument();
});

test("This warning is wrong moves the row to the end, and it is still there when the review opens again", async () => {
  const facts = evidenceNote().facts;
  b.reviewerNote.mockResolvedValue(evidenceNote());
  b.reviewerStep.mockResolvedValue({ title: "Bash", command: "sed", at: "14:20", output: "" });
  await open();
  await click(/no step by builder-1 edited it/);
  await click("This warning is wrong");
  expect(b.reviewerWrong).toHaveBeenCalledWith("shop", "builder-1", "abc", "outside_edits", "mismatch", 5, false);
  expect([...document.querySelectorAll(".evidence-row")].slice(-1)[0].textContent).toBe("auth.py changed, but no step by builder-1 edited it›You marked this warning wrongUndo");
  expect(screen.queryByRole("button", { name: "This warning is wrong" })).toBeNull();
  cleanup();
  b.reviewerNote.mockResolvedValue(evidenceNote({ facts: [facts[0], { ...facts[1], wrong: true }, facts[2]] }));
  await open();
  expect(screen.getByText("You marked this warning wrong")).toBeInTheDocument();
  b.reviewerWrong.mockRejectedValue("Assieme could not save the Wrong mark. Try again.");
  await click("Undo");
  expect(screen.getByText("You marked this warning wrong")).toBeInTheDocument(); // not taken back, and the review says so
  expect(screen.getByText(/could not save the Wrong mark/)).toBeInTheDocument();
});

test("claims without evidence are the first check, without the ones marked wrong", async () => {
  const claims = [said("matches", "Tests pass"), said("cannot_tell", "It builds"), said("mismatch", "Lint passes", { row: 7, step: 3 })];
  b.reviewerNote.mockResolvedValue(evidenceNote({ claims_state: "ready", claims }));
  b.reviewerStep.mockResolvedValue({ title: "message", at: "14:30", output: "Done." });
  b.reviewGet.mockResolvedValue(withChecks({ notes: [] }));
  await open();
  expect(document.querySelector(".check")!.textContent).toBe("2 claims have no evidenceShow ›");
  expect(screen.getByRole("button", { name: "Merge into main" })).toHaveClass("ui-key-primary"); // it does not hold Merge back
  fireEvent.click(document.querySelector(".check button")!);
  await flush();
  expect(evidenceRow(/It builds/)).toHaveClass("on");
  cleanup();
  b.reviewerNote.mockResolvedValue(evidenceNote({ claims_state: "ready", claims: [claims[0], claims[1], { ...claims[2], wrong: true }] }));
  await open();
  expect(document.querySelector(".check")!.textContent).toBe("1 claim has no evidenceShow ›");
  for (const over of [{ claims_state: "off" as const }, { claims_state: "pending" as const }, { claims_state: "ready" as const, claims: [claims[0]] }]) {
    cleanup();
    b.reviewerNote.mockResolvedValue(evidenceNote(over));
    await open();
    expect(screen.queryByText(/no evidence$/)).toBeNull();
  }
});

const testsNote = (state: string, mark = "matches") => ({
  state: "ready", session: null, claims: null, claims_state: "off", reason: null, source: null, cap: 50, facts: [
    { kind: "tests", mark, state, more: 0, text: { files: [] }, cites: [{ row: 9, file: null, line: null, step: 38, at: "14:27" }] },
  ],
});

test("one Tests line: what Assieme ran, then the agent's last run with its step", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ checks: [{ ...OK[0], command: "just check", passed: 212, failed: 0 }, OK[1], OK[2]] as ReviewData["checks"] }));
  b.reviewerNote.mockResolvedValue(testsNote("passed"));
  b.reviewerStep.mockResolvedValue({ title: "Bash", command: "just check", at: "14:27", output: "ok" });
  await open();
  const sub = document.querySelector(".check-sub")!;
  expect(sub.textContent).toBe("Assieme ran just check · builder-1’s last run passed too, step 38");
  expect(sub).not.toHaveClass("differ");
  await click("step 38");
  expect(b.reviewerStep).toHaveBeenCalledWith("shop", "builder-1", "abc", 9);
});

test("when the two runs disagree the line says so in the note colour", async () => {
  b.reviewGet.mockResolvedValue(withChecks({
    checks: [{ id: "tests", state: "bad", text: "Tests fail, 2 of 212", detail: "", command: "just check", passed: 210, failed: 2 }, OK[1], OK[2]] as ReviewData["checks"],
  }));
  b.reviewerNote.mockResolvedValue(testsNote("passed"));
  await open();
  const sub = document.querySelector(".check-sub")!;
  expect(sub.textContent).toBe("Assieme’s run failed 2 of 212; builder-1’s last run passed");
  expect(sub).toHaveClass("differ");
});

test("with no test command found, the Review asks once which command runs the team's tests", async () => {
  b.reviewGet.mockResolvedValue(withChecks({
    checks: [{ id: "tests", state: "none", text: "Couldn't run the tests", detail: "No command", ask: true }, OK[1], OK[2]] as ReviewData["checks"],
  }));
  b.reviewTestCommand.mockResolvedValue({ set: null, suggest: { command: "just check", dir: "", argv: ["just", "check"], runs: 14 } });
  b.reviewSetTestCommand.mockResolvedValue({ set: { dir: "", argv: ["just", "check"] } });
  await open();
  expect(screen.getByText("Which command runs this team’s tests?")).toBeInTheDocument();
  expect(screen.getByText("The agents ran it 14 times today.")).toBeInTheDocument();
  expect(screen.queryByText("Couldn't run the tests")).toBeNull();
  b.reviewGet.mockClear();
  await click("Use just check");
  expect(b.reviewSetTestCommand).toHaveBeenCalledWith("shop", "just check");
  expect(b.reviewGet).toHaveBeenCalled();
});

test("another command is typed; a refusal shows under the field", async () => {
  b.reviewGet.mockResolvedValue(withChecks({
    checks: [{ id: "tests", state: "none", text: "Couldn't run the tests", detail: "", ask: true }, OK[1], OK[2]] as ReviewData["checks"],
  }));
  b.reviewTestCommand.mockResolvedValue({ set: null, suggest: { command: "just check", dir: "", argv: ["just", "check"], runs: 1 } });
  b.reviewSetTestCommand.mockRejectedValue(new Error("Enter one command, without pipes, redirects or variables, such as just check."));
  await open();
  expect(screen.getByText("The agents ran it once today.")).toBeInTheDocument();
  await click("Another command");
  fireEvent.change(screen.getByRole("textbox", { name: "Test command" }), { target: { value: "npm test | tail" } });
  await click("Use it");
  expect(b.reviewSetTestCommand).toHaveBeenCalledWith("shop", "npm test | tail");
  expect(screen.getByRole("alert").textContent).toMatch(/^Enter one command/);
});

test("a request or a note behind unsent text says it is held, not sent", async () => {
  const HELD = "Held: goes in once the prompt is empty.";
  b.reviewAsk.mockResolvedValue({ restarted: false, waiting: true });
  b.reviewNote.mockResolvedValueOnce({ ok: true, waiting: true }).mockResolvedValue({ ok: true });
  await open();
  await menu("Ask for changes…");
  fireEvent.change(screen.getByLabelText("Your request"), { target: { value: "cap at 6s" } });
  await click("Send to builder-1");
  expect(screen.getByRole("status").textContent).toBe(HELD);
  cleanup();
  await open();
  fireEvent.click(screen.getAllByRole("button", { name: "Ask builder-1 to fix it" })[0]);
  await flush();
  expect(screen.getByRole("status").textContent).toBe(HELD);
  cleanup();
  b.reviewNote.mockReset().mockResolvedValueOnce({ ok: true }).mockResolvedValueOnce({ ok: true, waiting: true });
  await open();
  await click("Ask builder-1 to fix 2 comments");
  expect(screen.getByRole("status").textContent).toBe(HELD);
  expect(screen.queryByText(/^Sent/)).toBeNull();
});

test("a long error is one line until its details are shown", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ checks: [{ id: "tests", state: "bad", text: "3 of 212 tests fail", detail: "E boom\n  at retry.py:12" }, OK[1], OK[2]] as ReviewData["checks"] }));
  await open();
  const shown = () => document.querySelector(".check-detail")!.textContent;
  expect(shown()).toBe("E boom");
  await click("Show details");
  expect(shown()).toBe("E boom\n  at retry.py:12");
  await click("Hide details");
  expect(shown()).toBe("E boom");
});

test("tests that ran together with a newer main say so, also to the agent", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ checks: [
    bad("tests", "1 of 40 tests fail", { passed: 39, failed: 1, command: "npm test", with: "main" }), OK[1]] as ReviewData["checks"] }));
  await open();
  expect(screen.getByText(/^Assieme ran/).textContent).toBe("Assieme ran npm test together with main");
  await click("Merge into main");
  expect(screen.getByRole("dialog", { name: "1 test fails together with main" })).toBeInTheDocument();
  await click("Not yet");
  fireEvent.click(screen.getAllByRole("button", { name: "Ask builder-1 to fix it" })[0]);
  await flush();
  expect((document.getElementById("review-request") as HTMLTextAreaElement).value)
    .toContain("The tests ran on your work combined with the latest `main`, so they may still pass in your copy: run `git rebase main` there first.");
});
