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
  b.reviewerHeadline.mockRejectedValue(new Error("no method reviewer.headline"));
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

/** Each line of the left side in order: its mark, and what it says. */
const lines = () => [...document.querySelectorAll(".check-line")].map((l) => `${l.querySelector("[role=img]")?.getAttribute("aria-label")}: ${l.textContent}`);
/** Each file of the list: its path, and the note under it. */
const fileRows = () => [...document.querySelectorAll(".file")].map((f) => [f.querySelector(".file-path")!.textContent, f.querySelector(".file-note")?.textContent ?? ""]);
const COUNTED = [{ ...OK[0], command: "just check", passed: 212, failed: 0 }, OK[1], OK[2]] as ReviewData["checks"];

test("the left side: one line for what passed, then the files; the breadcrumb names the task", async () => {
  b.agentWork.mockResolvedValue({ task: "Tests for retry", part: null, summary: null, finished_at: null });
  b.reviewGet.mockResolvedValue(withChecks({ checks: COUNTED }));
  await open();
  expect(screen.queryByRole("heading", { level: 1 })).toBeNull();
  expect(screen.getByText("Tests for retry", { selector: "strong" })).toBeInTheDocument();
  expect(lines()).toEqual(["Passed: 212 tests pass, no conflicts›"]);
  expect(fileRows()).toEqual([["retry.py", "2 comments"], ["config.py", ""]]);
  expect(screen.getByRole("button", { name: "Open retry.py in the editor" })).toBeInTheDocument();
  await click(/212 tests pass/); // no file shows now
  expect(screen.queryByRole("button", { name: /in the editor$/ })).toBeNull();
  for (const gone of [/^Checked by/, /^Files$/, /on its own copy/]) expect(screen.queryByText(gone)).toBeNull();
  expect(screen.getByRole("button", { name: "Merge into main" })).toBeEnabled();
});

test("an agent whose copy is gone: one line for what could not be checked", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ checks: [OK[1]] as ReviewData["checks"], notes: [], ahead: 1 }));
  b.reviewerNote.mockResolvedValue(evidenceNote({ state: "not_found", claims_state: "off", missing: { why: "copy_gone", since: null },
    facts: [{ kind: "working_tree", mark: "cannot_tell", state: "unknown", more: 0, text: { files: [] }, cites: [] }] }));
  await open();
  expect(lines()).toEqual(["Not checked: 2 checks did not run: its copy is gone›", "Passed: No conflicts›"]);
  await click(/2 checks did not run/);
  expect([...document.querySelectorAll(".pane-check .text")].map((x) => x.textContent)).toEqual([
    "Cannot tell whether its copy has changes left out of the commit", "Its steps and claims are missing: its copy moved or was removed."]);
});

test("the passed line says only what passed", async () => {
  const says = async (checks: unknown[], line: string[]) => {
    cleanup();
    b.reviewGet.mockResolvedValue(withChecks({ checks: checks as ReviewData["checks"], notes: [] }));
    await open();
    expect(lines()).toEqual(line);
  };
  await says([OK[0], OK[1]], ["Passed: Tests pass, no conflicts›"]); // no counts were read
  await says([{ ...OK[0], passed: 1, failed: 0 }], ["Passed: 1 test passes›"]);
  await says([bad("tests", "2 of 212 tests fail", { passed: 210, failed: 2 }), OK[1]], ["Problem: 2 of 212 tests fail›", "Passed: No conflicts›"]);
  await says([{ ...OK[0], passed: 212, failed: 0, with: "main" }, OK[1]], ["Passed: 212 tests pass together with main›"]);
  await says([bad("tests", "2 of 212 tests fail", { passed: 210, failed: 2, with: "main" }), OK[1]],
    ["Problem: 2 of 212 tests fail together with main›", "Passed: No conflicts›"]);
});

test("the passed line opens the checks: Assieme's run, the rest, the agent's own run and its step", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ checks: COUNTED, notes: [] }));
  b.reviewerNote.mockResolvedValue({ ...testsNote("passed"), session: { started: "13:02" }, facts: [...testsNote("passed").facts,
    { kind: "skip_markers", mark: "matches", state: "none_added", more: 0, text: { files: [] }, cites: [] }] });
  b.reviewerStep.mockResolvedValue({ title: "Bash", command: "pytest -q", at: "14:07", output: "212 passed" });
  await open();
  await click(/212 tests pass, no conflicts/);
  expect(b.reviewerStep).toHaveBeenCalledWith("shop", "builder-1", "abc", 9);
  expect(document.querySelector(".check-line")).toHaveClass("on");
  expect(document.querySelector(".step-head")).toBeNull();
  expect(document.querySelector(".pane-checks")!.lastElementChild!.textContent).toBe("Read: the 13:02 session");
  const pane = [...document.querySelectorAll(".pane-check")].map((l) => l.textContent);
  expect(pane).toEqual([
    "212 tests pass, run by Assieme with just check on commit abc", "No conflicts with main", "Changes test files only", "No test was removed or switched off",
    "Tests passed after builder-1’s last edit, in step 38This check is wrong",
  ]);
  expect(screen.queryByRole("heading", { name: "Ran a command" })).toBeNull();
  expect(screen.getByText("212 passed")).toBeInTheDocument();
  expect(stepRow()).toEqual(["pytest -q", "builder-1’s step 38, 14:07"]);
  expect(document.querySelector(".step-where")).toHaveAccessibleDescription("The last 4,000 characters of the output, with keys hidden");
  await click("This check is wrong");
  expect(b.reviewerWrong).toHaveBeenCalledWith("shop", "builder-1", "abc", "tests", "matches", 9, false);
  expect([...document.querySelectorAll(".pane-check")].slice(-1)[0].textContent).toBe("Tests passed after builder-1’s last edit, in step 38You marked this check wrongUndo");
  fireEvent.keyDown(window, { key: "Escape" });
  await flush();
  expect(document.querySelector(".pane-check")).toBeNull();
  expect(document.querySelector(".check-line")).not.toHaveClass("on");
});

test("the tests row says when they ran; a second click on the open line goes back to the changes", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ checks: [{ ...COUNTED[0], at: "14:31" }, OK[1]] as ReviewData["checks"], notes: [] }));
  await open();
  const passed = screen.getByRole("button", { name: /212 tests pass, no conflicts/ });
  expect(passed).not.toHaveAccessibleDescription();
  await click(/212 tests pass, no conflicts/);
  expect(paneChecks()[0]).toBe("212 tests pass, run by Assieme with just check at 14:31 on commit abc");
  expect(passed).toHaveAccessibleDescription("Back to the changes");
  expect(passed).toBeInTheDocument(); // the same button, so the keyboard stays on it
  await click(/212 tests pass, no conflicts/);
  expect(paneChecks()).toEqual([]);
  expect(document.querySelector(".review-diff")).not.toBeNull();
});

/** What the opened step did, and whose step it is; then its action. */
const stepRow = () => [...document.querySelectorAll(".step-row > :not([role=tooltip])")].map((l) => l.textContent);
const paneChecks = () => [...document.querySelectorAll(".pane-check")].map((l) => l.textContent);
test("the opened checks name the skipped tests, the commit, a lint that passed and what was not checked", async () => {
  const tip = "4f2a91c0d1e2f3";
  const pane = async (tests: object, headline: object | null, over: Partial<ReviewData> = {}) => {
    cleanup();
    b.reviewGet.mockResolvedValue(withChecks({ notes: [], tip, checks: [{ ...COUNTED[0], ...tests }, OK[1]] as ReviewData["checks"], ...over }));
    if (headline) b.reviewerHeadline.mockResolvedValue({ tip, base: "main", lint: false, ...headline });
    else b.reviewerHeadline.mockRejectedValue(new Error("no method reviewer.headline"));
    await open();
    await click(/^Passed/);
    return paneChecks();
  };
  const run = "212 tests pass, 3 skipped, run by Assieme with just check on commit 4f2a91c0";
  const NEWER = "Not checked: the tests together with main’s newest commits";
  expect(await pane({ skipped: 3, with: "main" }, { lint: true, unchecked: [] }))
    .toEqual([`${run}, together with main`, "No conflicts with main", "Lint passed in builder-1’s session"]);
  expect(b.reviewerHeadline).toHaveBeenLastCalledWith("shop", "builder-1");
  expect(await pane({ skipped: 3 }, { unchecked: ["combined"] })).toEqual([run, "No conflicts with main", NEWER]);
  // no count is unknown, never 0
  expect(await pane({}, { unchecked: ["combined", "skipped", "changes"] })).toEqual([
    "212 tests pass, run by Assieme with just check on commit 4f2a91c0", "No conflicts with main", `${NEWER}, how many tests were skipped and the changes`]);
  // a starting branch that is gone is a commit id: never shown as a branch
  expect((await pane({}, { unchecked: ["combined"], base: "a".repeat(40) }, { base: "release" })).pop())
    .toBe("Not checked: the tests together with the starting branch’s newest commits");
  // tests that still run are not "not checked"; without them the line is about them
  expect(await pane({ state: "running", text: "Running the tests…" }, { unchecked: ["tests"] })).toEqual(["No conflicts with main"]);
  expect(await pane({ state: "none", text: "Couldn't run the tests" }, { unchecked: ["tests"] })).toEqual(["No conflicts with main", "Not checked: the tests"]);
  // the agent's own command passed when Assieme ran it, but the project's tests did not run
  const extra = { id: "extra-tests", state: "ok", text: "pytest: Tests pass", detail: "" };
  expect(await pane({}, { unchecked: ["tests"] }, { checks: [{ ...OK[0], state: "none", text: "Couldn't run the tests" }, extra] as ReviewData["checks"] }))
    .toEqual(["pytest: Tests pass", "Not checked: the project’s other tests"]);
  expect(await pane({ state: "bad", text: "api: 1 of 10 tests fail", passed: 9, failed: 1 }, { unchecked: ["tests"] }))
    .toEqual(["No conflicts with main", "Not checked: the project’s other tests"]);
  // a test file that did not load has no failed test to count
  expect(await pane({ state: "bad", text: "api: Tests fail", unfinished: true }, { unchecked: ["tests"] }))
    .toEqual(["No conflicts with main", "Not checked: the project’s other tests"]);
  expect(await pane({ none_ran: true, text: "No test ran" }, { unchecked: ["skipped"] })).toEqual(["No conflicts with main"]);
  // with no work left to merge, or tests that ran on the two together, newer commits are not missing
  expect(await pane({ skipped: 3 }, { unchecked: ["combined"] }, { ahead: 0 })).toEqual([run, "No conflicts with main"]);
  expect(await pane({ skipped: 3, with: "main" }, { unchecked: ["combined"] })).toEqual([`${run}, together with main`, "No conflicts with main"]);
  // a headline of another commit says nothing about this one; an older service has none
  expect(await pane({ skipped: 0 }, { tip: "ffff", lint: true, unchecked: ["tests"] })).toHaveLength(2);
  expect(await pane({ skipped: 0 }, {})).toEqual([run.replace(", 3 skipped", ""), "No conflicts with main"]);
  expect(await pane({ skipped: 0 }, null)).toHaveLength(2);
});

test("the opened checks ask again when the tests or the agent's turn end, and drop the old answer at once", async () => {
  const answer = (over: object) => ({ tip: "abc", base: "main", lint: false, unchecked: [], ...over });
  const running = { ...COUNTED[0], state: "running", text: "Running the tests…" };
  b.reviewGet.mockResolvedValue(withChecks({ checks: [running, OK[1]] as ReviewData["checks"], agent: { ...DATA.agent, working: true } }));
  b.reviewerHeadline.mockResolvedValue(answer({ unchecked: ["tests"] }));
  await open();
  await click(/^Passed/);
  let say = (_: object) => {};
  b.reviewerHeadline.mockReturnValue(new Promise((done) => { say = done; }));
  b.reviewGet.mockResolvedValue(withChecks({ checks: COUNTED.slice(0, 2), agent: { ...DATA.agent, working: true } }));
  await later();
  expect(paneChecks()).toHaveLength(2); // the tests passed: the answer from before says that they did not run
  say(answer({ unchecked: ["skipped"] }));
  await flush();
  expect(paneChecks().pop()).toBe("Not checked: how many tests were skipped");
  b.reviewerHeadline.mockResolvedValue(answer({ lint: true }));
  b.reviewGet.mockResolvedValue(withChecks({ checks: COUNTED.slice(0, 2) }));
  await later();
  expect(paneChecks().pop()).toBe("Lint passed in builder-1’s session");
});

test("the opened checks ask again when main starts to conflict", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ checks: COUNTED.slice(0, 2) }));
  b.reviewerHeadline.mockResolvedValue({ tip: "abc", base: "main", lint: false, unchecked: [] });
  await open();
  await click(/^Passed/);
  expect(paneChecks()).toHaveLength(2);
  b.reviewerHeadline.mockResolvedValue({ tip: "abc", base: "main", lint: false, unchecked: ["combined"] });
  b.reviewGet.mockResolvedValue(withChecks({ checks: [COUNTED[0], bad("conflicts", "Conflicts with main in a.py")] as ReviewData["checks"] }));
  await later();
  expect(paneChecks().pop()).toBe("Not checked: the tests together with main’s newest commits");
});

test("a read that failed is tried again", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ checks: COUNTED }));
  await open();
  await click(/^Passed/);
  expect(paneChecks()).toHaveLength(3);
  b.reviewerHeadline.mockResolvedValue({ tip: "abc", base: "main", lint: true, unchecked: [] });
  await later();
  expect(paneChecks()).toHaveLength(4);
});

test("a file that a shell step names is a quiet note on its row, and above its changes", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ notes: [] }));
  b.reviewerNote.mockResolvedValue(evidenceNote({ facts: [{ kind: "outside_edits", mark: "cannot_tell", state: "shell_step", more: 0, text: { files: ["config.py"] }, cites: [cite(5, 2)] }] }));
  await open();
  expect(fileRows()[0]).toEqual(["config.py", "Cannot tell whether builder-1 edited it"]);
  expect(document.querySelector(".file-note .unsure")).toBeTruthy(); // not in a warning's colour
  expect(lines()).toHaveLength(1);
  await click(/^config\.py/);
  const above = () => document.querySelector(".file-warning")!.textContent;
  expect(above()).toBe("Cannot tell whether builder-1 edited this file: a shell step names itThis warning is wrong");
  await click("This warning is wrong");
  expect(b.reviewerWrong).toHaveBeenCalledWith("shop", "builder-1", "abc", "outside_edits", "cannot_tell", 5, false);
  expect(above()).toBe("You marked this warning wrongUndo");
});

test("failing tests open their output and the agent's last run; without the other branch, the line says that the two disagree", async () => {
  const failing = (over: object) => withChecks({ notes: [], checks: [bad("tests", "2 of 212 tests fail", { passed: 210, failed: 2, command: "just check", detail: "E boom\n  at retry.py:12", ...over }), OK[1]] as ReviewData["checks"] });
  b.reviewGet.mockResolvedValue(failing({}));
  b.reviewerNote.mockResolvedValue(testsNote("passed"));
  b.reviewerStep.mockResolvedValue({ title: "Bash", command: "pytest -q", at: "14:07", output: "212 passed" });
  await open();
  expect(lines()[0]).toBe("Problem: 2 of 212 tests fail, but builder-1’s last run passed›");
  expect(screen.queryByText(/E boom/)).toBeNull();
  cleanup();
  b.reviewGet.mockResolvedValue(failing({ with: "main" }));
  await open();
  await click(/2 of 212 tests fail together with main/);
  expect([...document.querySelectorAll(".pane-check")].map((l) => l.textContent)).toEqual([
    "2 of 212 tests fail, run by Assieme with just check on commit abc, together with main", "Tests passed after builder-1’s last edit, in step 38This check is wrong"]);
  expect(document.querySelector(".step-output")!.textContent).toBe("E boom\n  at retry.py:12");
  expect(screen.getByText("212 passed")).toBeInTheDocument();
});

test("a file with a note comes first, and opens first; Assieme's warning repeats above its changes", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ notes: [], files: [DATA.files[0], { ...DATA.files[1], test_changed: true }] }));
  b.reviewerNote.mockResolvedValue(evidenceNote({ facts: [{ kind: "outside_edits", mark: "mismatch", state: "outside", more: 0, text: { files: ["config.py"] }, cites: [cite(5, 2)] }] }));
  await open();
  expect(fileRows()).toEqual([["config.py", "Existing test changed · No step by builder-1 edited it"], ["retry.py", ""]]);
  expect(lines()).toHaveLength(1); // the warning is said once
  expect(screen.getByText("a = 2")).toBeInTheDocument();
  const above = () => document.querySelector(".file-warning")?.textContent;
  expect(above()).toBe("No step by builder-1 edited this fileThis warning is wrong");
  await click("This warning is wrong");
  expect(b.reviewerWrong).toHaveBeenCalledWith("shop", "builder-1", "abc", "outside_edits", "mismatch", 5, false);
  expect(above()).toBe("You marked this warning wrongUndo");
  expect(fileRows()[0]).toEqual(["config.py", "Existing test changed"]);
  await click("Undo");
  expect(above()).toBe("No step by builder-1 edited this fileThis warning is wrong");
  await click(/^retry\.py/);
  expect(above()).toBeUndefined();
});

test("a file does not jump away from the reader when another one gets a note", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ notes: [] }));
  await open();
  b.reviewGet.mockResolvedValue(withChecks({ notes: [{ id: "n", author: "reviewer", file: "config.py", line: 1, text: "why?" }] }));
  await later();
  expect(fileRows()[0]).toEqual(["config.py", "1 comment"]);
  expect(screen.getByText("def backoff():")).toBeInTheDocument();
});

test("a reviewer at work has a line, until the footer says it", async () => {
  const reading = { reading: "reviewer", checks: [...COUNTED, { id: "reviewer", state: "running", text: "reviewer is still reading", detail: "" }] as ReviewData["checks"] };
  b.reviewGet.mockResolvedValue(withChecks(reading)); // two comments: the footer asks about those
  await open();
  expect(lines()).toContain("Running: reviewer is still reading");
  cleanup();
  b.reviewGet.mockResolvedValue(withChecks({ ...reading, notes: [] }));
  await open();
  expect(screen.getAllByText(/is still reading/)).toHaveLength(1);
});

test("tests of several folders keep the folder's name", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ notes: [], checks: [bad("tests", "runtime: 2 of 5 tests fail", { passed: 3, failed: 2, skipped: 7, detail: "E boom" }), OK[1]] as ReviewData["checks"] }));
  await open();
  await click(/runtime: 2 of 5 tests fail/);
  expect(document.querySelector(".pane-check")!.textContent).toBe("runtime: 2 of 5 tests fail on commit abc, 7 skipped in total");
  cleanup();
  b.reviewGet.mockResolvedValue(withChecks({ notes: [], checks: [{ ...OK[0], text: "Tests pass in app, runtime" }] as ReviewData["checks"] }));
  await open();
  await click(/Tests pass/);
  expect(document.querySelector(".pane-check")!.textContent).toBe("Tests pass in app, runtime on commit abc");
});

test("a pass keeps the folder where no test ran, and a failed test its command hid", async () => {
  const pass = async (over: object) => {
    cleanup();
    b.reviewGet.mockResolvedValue(withChecks({ notes: [], checks: [{ ...OK[0], ...over }, OK[1]] as ReviewData["checks"] }));
    await open();
    const said = lines();
    await click(/^Passed/);
    return [...said, paneChecks()[0]];
  };
  expect(await pass({ text: "Tests pass in a", detail: "No test ran in b.", skipped: 2 }))
    .toEqual(["Passed: Tests pass, no conflicts›", "Tests pass in a on commit abc, 2 skipped in total. No test ran in b."]);
  expect(await pass({ text: "api: Tests pass, 9 of 10", passed: 9, failed: 1 }))
    .toEqual(["Passed: api: Tests pass, 9 of 10, no conflicts›", "api: Tests pass, 9 of 10 on commit abc"]);
});

test("a run of several folders without a result says that it was together with main", async () => {
  for (const over of [{ state: "ok", none_ran: true }, { state: "bad", unfinished: true, none_failed: true }]) {
    b.reviewGet.mockResolvedValue(withChecks({ notes: [], checks: [{ ...OK[0], text: "No result in a, b", with: "main", ...over }, OK[1]] as ReviewData["checks"] }));
    await open();
    await click(/No result in a, b/);
    expect(paneChecks()).toEqual(["No result in a, b. Assieme ran the tests together with main on commit abc"]);
    cleanup();
  }
});

test("a warning about two files names the other one, for one mark covers both", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ notes: [] }));
  b.reviewerNote.mockResolvedValue(evidenceNote({ facts: [{ kind: "outside_edits", mark: "mismatch", state: "outside", more: 0, text: { files: ["retry.py", "config.py"] }, cites: [cite(5, 2)] }] }));
  await open();
  await click(/^config\.py/);
  expect(document.querySelector(".file-warning")!.textContent).toBe("No step by builder-1 edited this file or retry.pyThis warning is wrong");
});

test("the agent's own run shows once its note arrives, and only under its own checks", async () => {
  const extra = { id: "extra-tests", state: "bad", text: "The extra tests fail", detail: "E extra" };
  b.reviewGet.mockResolvedValue(withChecks({ notes: [], checks: [...COUNTED, extra] as ReviewData["checks"] }));
  let arrive = (_: unknown) => {}, step = (_: unknown) => {};
  b.reviewerNote.mockReturnValue(new Promise((r) => { arrive = r; }));
  b.reviewerStep.mockReturnValue(new Promise((r) => { step = r; }));
  await open();
  await click(/212 tests pass/);
  await act(async () => arrive(testsNote("passed")));
  await flush();
  expect(b.reviewerStep).toHaveBeenCalledTimes(1);
  await click(/The extra tests fail/);
  await act(async () => step({ title: "Bash", command: "pytest -q", at: "14:07", output: "212 passed" }));
  await flush();
  expect(screen.getByText("E extra")).toBeInTheDocument();
  expect(screen.queryByText("212 passed")).toBeNull();
});

test("the agent's run marked wrong under failing tests keeps its Undo there", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ notes: [], checks: [bad("tests", "2 of 212 tests fail", { passed: 210, failed: 2, detail: "E boom" }), OK[1]] as ReviewData["checks"] }));
  b.reviewerNote.mockResolvedValue(testsNote("passed"));
  b.reviewerStep.mockResolvedValue({ title: "Bash", command: "pytest -q", at: "14:07", output: "212 passed" });
  await open();
  await click(/2 of 212 tests fail/);
  await click("This check is wrong");
  expect(lines()[0]).toMatch(/^Problem: 2 of 212 tests fail›/); // the two no longer disagree
  expect([...document.querySelectorAll(".pane-check")].slice(-1)[0].textContent).toMatch(/You marked this check wrongUndo$/);
});

test("with only a warning marked wrong, the last line does not say that checks passed; after Undo the changes are back", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ notes: [], checks: [bad("conflicts", "Conflicts with main in retry.py")] as ReviewData["checks"] }));
  b.reviewerNote.mockResolvedValue(evidenceNote({ facts: [{ kind: "skip_markers", mark: "mismatch", state: "added", more: 0, wrong: true, text: { files: ["retry.py"] }, cites: [cite(5, 2)] }] }));
  await open();
  expect(lines().slice(-1)).toEqual(["Marked wrong: 1 check marked wrong›"]);
  await click(/1 check marked wrong/);
  await click("Undo");
  expect(document.querySelector(".pane-checks")).toBeNull();
  expect(document.querySelector(".review-diff")).not.toBeNull();
});

test("uncommitted edits are said once", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ notes: [], checks: [bad("uncommitted", "builder-1 has uncommitted edits in its copy")] as ReviewData["checks"] }));
  b.reviewerNote.mockResolvedValue(evidenceNote({ facts: [{ kind: "working_tree", mark: "mismatch", state: "uncommitted", more: 0, text: { files: [] }, cites: [] }] }));
  await open();
  expect(lines()).toHaveLength(1);
});

test("while a check is open, no file is marked as the open one", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ checks: COUNTED, notes: [] }));
  await open();
  expect(document.querySelectorAll(".file.on")).toHaveLength(1);
  await click(/212 tests pass/);
  expect(document.querySelectorAll(".file.on, .file[aria-current=true]")).toHaveLength(0);
});

test("changed tests and comments stand before a file no step edited", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ notes: [], files: [DATA.files[0], { ...DATA.files[1], test_changed: true }] }));
  b.reviewerNote.mockResolvedValue(evidenceNote({ facts: [{ kind: "outside_edits", mark: "mismatch", state: "outside", more: 0, text: { files: ["retry.py"] }, cites: [cite(5, 2)] }] }));
  await open();
  expect(fileRows().map((f) => f[0])).toEqual(["config.py", "retry.py"]);
});

test("a warning about more files than it names keeps its own line", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ notes: [] }));
  b.reviewerNote.mockResolvedValue(evidenceNote({ facts: [{ kind: "outside_edits", mark: "mismatch", state: "outside", more: 2, text: { files: ["config.py"] }, cites: [cite(null, undefined, "config.py")] }] }));
  await open();
  expect(lines()[0]).toBe("Note: config.py and 2 more changed, but no step by builder-1 edited them›");
  expect(fileRows().map((f) => f[1])).toEqual(["", ""]);
});

test("a file two agents changed is said once, with its comparison", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ notes: [], checks: [{ id: "own-files", state: "warn", text: "builder-2 also changed config.py; qa also changed retry.py", detail: "" }] as ReviewData["checks"] }));
  b.reviewerNote.mockResolvedValue(evidenceNote({ facts: ["builder-2", "codex-1"].map((w) => ({ kind: "shared_files" as const, mark: "mismatch" as const, state: "shared", more: 0, text: { files: ["config.py"] }, cites: [], with: w })) }));
  await open();
  expect(lines()).toEqual(["Note: builder-2 also changed config.py›", "Note: qa also changed retry.py›", "Note: Shares config.py with codex-1’s change›"]);
});

test("draws the first file's diff with the unchanged lines between hunks", async () => {
  await open();
  expect(screen.getByText("def backoff():")).toBeInTheDocument();
  expect(screen.getByText("⋯")).toHaveAccessibleDescription("15 unchanged lines");
  expect(screen.getByText("⋯")).toHaveAttribute("tabindex", "0");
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
  const under = within(row.nextElementSibling as HTMLElement);
  expect(under.getByText("cap at 6s?")).toBeInTheDocument();
  expect(under.getByText("reviewer").closest(".title")!.textContent).toBe("reviewer");
  expect(screen.getByText(/which this change no longer includes/)).toBeInTheDocument();
  expect(screen.getByText("logs nothing").closest(".line-note")!.parentElement).toHaveClass("diff-area");
});

test("the × on a note under its line, and the one named Hide where its line has gone, call the brain", async () => {
  await open();
  fireEvent.click(screen.getByRole("button", { name: "Ignore this comment" }));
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
  await click(/3 of 212 tests fail/);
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
  await click("Discard builder-1’s work");
  expect(screen.getByRole("dialog", { name: "Discard builder-1’s work?" })).toBeInTheDocument();
  expect(within(screen.getByRole("dialog")).getByText(/This stops/).textContent).toMatch(
    /^This stops builder-1 and removes its copy\. Undo brings back its 3 changes and its uncommitted edits until tomorrow, \d\d:\d\d, from its row in Activity\.$/);
  await click("Keep it");
  expect(b.reviewDiscard).not.toHaveBeenCalled();
  await click("Discard builder-1’s work");
  fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Discard 3 changes" }));
  await flush();
  expect(b.reviewDiscard).toHaveBeenCalledWith("shop", "builder-1", "abc");
  expect(onDiscarded).toHaveBeenCalledWith("Discarded `builder-1`’s work.", { role: "builder-1", problem: null });
});

test("Discard first says which fixed findings open again, and opens without that line when they can't be read", async () => {
  const fix = (id: number, priority: string, over = {}) => ({ id, priority, state: "fixed", checks: [], title: "t", task: { role: "builder-1", merged: false, ...over } });
  b.findingsList.mockResolvedValue({ files_changed: false, findings: [
    fix(1, "high"), fix(2, "high"), fix(3, "high", { merged: true }), fix(4, "low", { role: "builder-2" }), { ...fix(5, "low"), state: "open" }] });
  await open();
  await click("Discard builder-1’s work");
  expect(b.findingsList).toHaveBeenCalledWith("shop");
  expect([...screen.getByRole("dialog").querySelectorAll("p")].map((p) => p.textContent!.split(". ")[0])).toEqual([
    "2 high priority findings are fixed in this work", "This stops builder-1 and removes its copy"]);
  await click("Keep it");
  b.findingsList.mockRejectedValue("timed out");
  await click("Discard builder-1’s work");
  expect(screen.getByRole("dialog").querySelectorAll("p")).toHaveLength(1);
  expect(screen.queryByText("timed out")).toBeNull();
});

test("Discard says that a container agent's uncommitted edits don't come back", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ container: true }));
  await open();
  await click("Discard builder-1’s work");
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
  fireEvent.click(screen.getByRole("button", { name: "Ask builder-1 to resolve it" })); // once, in the footer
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

test("the editor icon goes to the first changed line, and a deleted file can't open", async () => {
  await open();
  await click("Open retry.py in the editor");
  expect(b.reviewEditor).toHaveBeenCalledWith("shop", "builder-1", "retry.py", 14);
  cleanup();
  b.reviewGet.mockResolvedValue(withChecks({ files: [{ path: "retry.py", add: 0, del: 2, binary: false, missing: true }] }));
  await open();
  const off = screen.getByRole("button", { name: "Open retry.py in the editor" });
  expect(off).toHaveAttribute("aria-disabled", "true");
  expect(off).toHaveAccessibleDescription("The file no longer exists");
  fireEvent.click(off);
  await flush();
  expect(b.reviewEditor).toHaveBeenCalledTimes(1);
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
  expect(screen.getByText("checkout-service", { selector: "strong" })).toBeInTheDocument();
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

test("an open reviewer comment is a note on its file, and makes Ask the filled key", async () => {
  await open();
  expect(fileRows()[0]).toEqual(["retry.py", "2 comments"]);
  expect(screen.getByRole("button", { name: "Ask builder-1 to fix 2 comments" })).toHaveClass("ui-key-primary");
  expect(screen.getByRole("button", { name: "Merge into main" })).toHaveClass("ui-key-secondary");
  await click("Ask builder-1 to fix 2 comments");
  expect(b.reviewNote.mock.calls.map((c) => [c[2], c[3]])).toEqual([["n1", "fix"], ["n2", "fix"]]);
});

test("a comment on a file outside the change still shows, over the first file", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ notes: [{ id: "n3", author: "reviewer", file: "sum.test.js", line: 3, text: "only one case is tested" }] }));
  await open();
  expect(fileRows()[0]).toEqual(["retry.py", "1 comment"]);
  expect(screen.getByText("only one case is tested")).toBeInTheDocument();
  expect(screen.getByText(/which this change doesn’t touch/)).toBeInTheDocument();
  await click(/^config\.py/);
  expect(screen.queryByText("only one case is tested")).toBeNull();
});

test("with no comment open, Merge is the filled key, with what follows under it", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ notes: [] }));
  await open();
  expect(screen.queryByText(/reviewer comment/)).toBeNull();
  expect(screen.getByRole("button", { name: "Merge into main" })).toHaveClass("ui-key-primary");
  expect(screen.getByText(/You can undo it until/).textContent).toMatch(/^Merging stops builder-1\. You can undo it until tomorrow, \d\d:\d\d\.$/);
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
  await click(/Conflicts with main in retry.py$/);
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
  await click(/Conflicts with main in retry.py$/);
  expect(b.reviewConflicts).toHaveBeenCalledWith("shop", "builder-1");
  expect(screen.getByText("Conflicts with main")).toBeInTheDocument();
  await click(/Conflicts with main in retry.py$/); // the open line goes back
  await click(/builder-2 also changed config.py$/);
  expect(b.reviewCompare).toHaveBeenCalledWith("shop", "builder-1", "builder-2");
  expect(screen.getByText("Compared with builder-2")).toBeInTheDocument();
  await click(/builder-2 also changed config.py$/); // the open line goes back
  await click(/has uncommitted edits in its copy$/);
  expect(b.reviewUnsaved).toHaveBeenCalledWith("shop", "builder-1");
  fireEvent.keyDown(window, { key: "Escape" });
  await flush();
  expect(document.querySelectorAll(".check-line.on")).toHaveLength(0);
  expect(screen.getByRole("button", { name: "Ask builder-1 to resolve it" })).toHaveClass("ui-key-primary"); // the conflict comes before the failing tests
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
const ON_MAIN = { state: "matches" as const, tests: ["test_a", "test_b", "test_c"], failing: 3, covers: true, others: null, both: 3 };
const SOME_ON_MAIN = { state: "matches" as const, tests: ["test_a"], failing: 3, covers: false, others: 2, both: 1 };
const GONE = "This work started from feature, which is no longer a branch in this project. Make feature again, then merge.";
const LEFT = bad("uncommitted", "tester has uncommitted edits in its copy");
const MERGE = "Merging stops tester. You can undo it until tomorrow, 14:32.";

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
  ["failing tests that all fail on main too", { ...FAILS, claim_check: ON_MAIN }, {}, [MERGE, "changes", "primary", "on"]],
  ["one of the failing tests fails on main too", { ...FAILS, claim_check: SOME_ON_MAIN }, {},
    ["3 of 212 tests fail. You can still merge, after a confirmation.", "tests", "secondary", "on"]],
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
  expect(foot({ files: DATA.files.slice(0, 1) })[0]).toMatch(/^Merging stops tester/);
});

test("a conflict in a container offers no key that can't work", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ ...CONFLICT, notes: [], container: true }));
  await open();
  expect(screen.getByRole("button", { name: /Conflicts with main in/ })).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: /to resolve it/ })).toBeNull();
  expect(mergeKey()).toBeDisabled();
});

test("a long list shows five of 14 files, those with a note first, then all", async () => {
  const files = Array.from({ length: 14 }, (_, i) => ({ path: `f${i + 1}.py`, add: 1, del: 0, binary: false, missing: false }));
  b.reviewGet.mockResolvedValue(withChecks({ files, notes: [{ id: "n", author: "reviewer", file: "f9.py", line: 1, text: "why?" }] }));
  b.reviewerNote.mockResolvedValue(READY);
  await open();
  const rows = () => [...document.querySelectorAll(".file-path")].map((f) => f.textContent);
  expect(rows()).toEqual(["f9.py", "f1.py", "f2.py", "f3.py", "f4.py"]); // the one with a comment first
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
  expect(footLine()).toMatch(/^You can undo it until tomorrow, \d\d:\d\d\.$/);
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

test("failing tests say whether they fail on main too, and only the ones that don't are for the agent", async () => {
  const says = async (claim_check: ReviewData["claim_check"], over = {}) => {
    cleanup();
    b.reviewGet.mockResolvedValue(withChecks({ notes: [], checks: [bad("tests", "3 of 212 tests fail", { passed: 209, failed: 3, ...over }), OK[1]] as ReviewData["checks"], claim_check }));
    await open();
    return lines()[0];
  };
  const ASK = "›";
  expect(await says(ON_MAIN)).toBe("Note: 3 of 212 tests fail, on main too›");
  expect(await says(ON_MAIN, { with: "main" })).toBe("Note: 3 of 212 tests fail, on main too›");
  expect(await says({ state: "mismatch", tests: ["test_a"], failing: 3, same: true })).toBe(`Problem: 3 of 212 tests fail, but not on main${ASK}`);
  expect(await says({ state: "mismatch", tests: ["test_a"], failing: 3, same: false })).toBe(`Problem: 3 of 212 tests fail, and one that builder-1 named passes on main${ASK}`);
  expect(await says({ state: "cannot_tell", tests: ["test_a"], failing: 3 })).toBe(`Problem: 3 of 212 tests fail${ASK}`);
  expect(await says(SOME_ON_MAIN)).toBe(`Problem: 3 of 212 tests fail, 1 of them on main too${ASK}`);
  fireEvent.click(screen.getByRole("button", { name: "Ask builder-1 to fix it" }));
  await flush();
  expect(screen.getByRole<HTMLTextAreaElement>("textbox", { name: "Your request" }).value)
    .toBe("3 of 212 tests fail. `test_a` also fails on main. Please fix the other 2 and commit.");
});

test("failing tests that all fail on main too merge without a question, unless the agent still works", async () => {
  const data = withChecks({ notes: [], checks: [bad("tests", "3 of 212 tests fail", { passed: 209, failed: 3 }), OK[1]] as ReviewData["checks"], claim_check: ON_MAIN });
  b.reviewGet.mockResolvedValue(data);
  await open();
  await click("Merge into main");
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(b.reviewMerge).toHaveBeenCalledWith("shop", "builder-1", "abc", false);
  cleanup();
  b.reviewMerge.mockClear();
  b.reviewGet.mockResolvedValue({ ...data, agent: { ...data.agent, working: true } });
  await open();
  await click("Merge into main");
  expect(screen.getByRole("dialog", { name: "builder-1 is still working" }).textContent).not.toMatch(/tests fail/);
  expect(b.reviewMerge).not.toHaveBeenCalled();
});

test("Discard hands out its Undo and says until when, in the time of day", async () => {
  const until = new Date();
  until.setDate(until.getDate() + 1);
  until.setHours(14, 32, 0, 0);
  const result = { role: "builder-1", problem: null, undo: "a7", undo_until: until.toISOString() };
  b.reviewDiscard.mockResolvedValue(result);
  await open();
  await click("Discard builder-1’s work");
  fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Discard 3 changes" }));
  await flush();
  expect(onDiscarded).toHaveBeenCalledWith("Discarded `builder-1`’s work. Undo stays in Activity until tomorrow, 14:32.", result);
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
    expect(foot.textContent).toMatch(/^Merging stops builder-1\. You can undo it until tomorrow, \d\d:\d\d\.Ask for changes…Merge into main$/);
    expect(fileRows()).toEqual([["retry.py", ""], ["config.py", ""]]);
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

test("the narrow review has the same lines and files, and folds the preview", () => narrowly(async () => {
  b.reviewerNote.mockResolvedValue(testsNote("passed"));
  b.reviewGet.mockResolvedValue(withChecks({ checks: COUNTED }));
  await open();
  expect(lines()).toEqual(["Passed: 212 tests pass, no conflicts›"]);
  expect(fileRows()[0]).toEqual(["retry.py", "2 comments"]);
  const folds = [...document.querySelectorAll("details")];
  expect(folds.map((d) => [d.querySelector("summary")!.textContent, d.open])).toEqual([["Preview ›", false]]);
  await menu("Choose who checks claims…");
  expect(screen.getByText("Check what agents say against what they did?")).toBeVisible();
  expect(document.querySelector(".review-foot")!.textContent).not.toContain("Discard");
}));

test("changes that could not be read are said so, never as no changes, and the checks and Discard stay", async () => {
  for (const files of [[], DATA.files]) {
    b.reviewGet.mockResolvedValue(withChecks({ unread: true, diff: "", files, notes: [], checks: COUNTED }));
    await open();
    expect([...document.querySelectorAll(".diff-message, .nothing")].map((m) => m.textContent)).toEqual(["Assieme couldn’t read the changes. Open Review again to try again."]);
    expect(lines()).toEqual(["Passed: 212 tests pass, no conflicts›"]);
    expect(screen.getByRole("button", { name: "Discard builder-1’s work" })).toBeEnabled();
    cleanup();
  }
});

test("a run without a test is not shown as passed, also in a narrow review, and its work can merge", async () => {
  const none = (id: string, text: string) => ({ id, state: "ok", text, detail: "", command: "cargo test", none_ran: true });
  b.reviewGet.mockResolvedValue(withChecks({ notes: [], checks: [none("tests", "All 5 tests were skipped"), none("extra-tests", "cargo test: No test ran"), OK[1]] as ReviewData["checks"] }));
  b.reviewerNote.mockResolvedValue(testsNote("failed", "mismatch"));
  const shown = () => {
    expect(lines().slice(0, 2)).toEqual(["Not checked: All 5 tests were skipped›", "Not checked: cargo test: No test ran"]);
    expect(lines().slice(2, -1).join()).toMatch(/fail/); // the agent's own run
    expect(lines().slice(-1)).toEqual(["Passed: No conflicts›"]);
    expect(mergeKey()).toBeEnabled();
  };
  await open();
  shown();
  await click(/All 5 tests were skipped/);
  expect(paneChecks()).toEqual(["All 5 tests were skipped. Assieme ran cargo test on commit abc"]);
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
  expect(footLine()).toContain("Some tests did not finish. You can still merge, after a confirmation.");
  expect(lines()).toEqual(["Not checked: Tests took over 15 minutes, so they were stopped›", "Passed: No conflicts›"]);
  await click("Merge into main");
  expect(screen.getByRole("dialog", { name: "Some tests did not finish" })).toBeInTheDocument();
  cleanup();
  const fails: [string, object, string][] = [
    ["1 of 10 tests fail", { passed: 9, failed: 1, unfinished: true }, "1 of 10 tests fail. "],
    ["Tests fail", { passed: 5, failed: 0 }, "The tests fail. "], // a test file that did not load has no failed test to count
    ["api: Tests fail", { unfinished: true }, "The tests fail. "],
  ];
  for (const [text, over, said] of fails) {
    b.reviewGet.mockResolvedValue(withChecks({ notes: [], checks: [bad("tests", text, { command: "just check", ...over }), OK[1]] as ReviewData["checks"] }));
    await open();
    expect(footLine()).toContain(said);
    expect(lines()[0]).toContain(`Problem: ${text}, but builder-1’s last run passed›`);
    cleanup();
  }
});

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
  await click(/Conflicts with main in retry.py$/);
  expect(screen.getByText("This action isn’t available yet. Update Assieme to use it.")).toBeInTheDocument();
});

test("without a task the breadcrumb names the agent and the project", async () => {
  b.agentWork.mockResolvedValue({ task: null, part: null, summary: null, finished_at: null });
  await open();
  expect(screen.getByRole("button", { name: "builder-1" })).toBeInTheDocument();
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
const line = (text: RegExp) => [...document.querySelectorAll(".check-line")].find((l) => text.test(l.textContent!))!;

test("a line opens its step, or the diff at its line", async () => {
  b.reviewerNote.mockResolvedValue(evidenceNote({ claims_state: "ready", claims: [said("mismatch", "Lint passes", { row: 7, step: 3, at: "14:27" })] }));
  b.reviewerStep.mockResolvedValue({ title: "Bash", command: "ruff check", at: "14:27", output: "2 errors" });
  await open();
  await click(/step 3 shows otherwise/);
  expect(b.reviewerStep).toHaveBeenCalledWith("shop", "builder-1", "abc", 7);
  expect(document.querySelector(".step-head")).toBeNull();
  expect(stepRow()).toEqual(["ruff check", "builder-1’s step 3, 14:27", "This warning is wrong"]);
  expect(screen.getByText("2 errors")).toBeInTheDocument();
  expect(line(/shows otherwise/)).toHaveClass("on");
  fireEvent.keyDown(window, { key: "Escape" });
  await flush();
  expect(screen.queryByText("2 errors")).toBeNull();
  expect(document.querySelectorAll(".check-line.on")).toHaveLength(0);
  for (const [title, command, says] of [["apply_patch", "retry.py", "retry.py"], ["WebFetch", "", "WebFetch"]]) {
    b.reviewerStep.mockResolvedValue({ title, command, at: "14:20", output: "" });
    await click(/step 3 shows otherwise/);
    expect(stepRow()[0]).toBe(says);
    await click(/step 3 shows otherwise/); // the open line goes back
    expect(stepRow()).toEqual([]);
  }
  b.reviewerStep.mockResolvedValue({});
  await click(/step 3 shows otherwise/);
  expect(screen.getByText("Assieme could not find this step")).toBeInTheDocument();
  b.reviewerStep.mockRejectedValue(new Error("This agent's branch changed after the review opened. Open the review again to see its steps."));
  await click(/step 3 shows otherwise/);
  await click(/step 3 shows otherwise/);
  expect(screen.getByText(/branch changed after the review opened/)).toBeInTheDocument();
  await click(/Skip added in config.py/);
  expect(screen.getByText("a = 2").closest("td")).toHaveClass("diff-code-selected");
  expect(screen.getByRole("button", { name: "This warning is wrong" })).toBeInTheDocument();
  await click(/^retry\.py/); // another file: no longer that line's proof
  expect(screen.queryByRole("button", { name: "This warning is wrong" })).toBeNull();
});

test("a claim without a step opens the agent's message, as plain text", async () => {
  b.reviewerNote.mockResolvedValue(evidenceNote({ claims_state: "ready", claims: [said("cannot_tell", "It builds")] }));
  b.reviewerStep.mockResolvedValue({ title: "message", at: "14:30", output: "Done. <b>It builds</b>." });
  await open();
  await click(/Said “It builds”, but no step shows it/);
  expect(b.reviewerStep).toHaveBeenCalledWith("shop", "builder-1", "abc", 90);
  expect(stepRow()).toEqual(["builder-1’s message, 14:30", "This warning is wrong"]);
  expect(screen.getByText("Done. <b>It builds</b>.")).toBeInTheDocument();
});

test("a warning marked wrong leaves the list; the opened checks keep it, with Undo", async () => {
  const claims = [said("cannot_tell", "It builds")];
  b.reviewerNote.mockResolvedValue(evidenceNote({ facts: [], claims_state: "ready", claims }));
  b.reviewerStep.mockResolvedValue({ title: "message", at: "14:30", output: "Done." });
  await open();
  await click(/It builds/);
  await click("This warning is wrong");
  expect(b.reviewerWrong).toHaveBeenCalledWith("shop", "builder-1", "abc", "builds", "cannot_tell", null, false);
  expect(stepRow().pop()).toBe("You marked this warning wrongUndo");
  expect(line(/It builds/)).toBeUndefined();
  cleanup();
  b.reviewerNote.mockResolvedValue(evidenceNote({ facts: [], claims_state: "ready", claims: [{ ...claims[0], wrong: true }] }));
  await open();
  await click(/Tests pass, no conflicts/);
  expect([...document.querySelectorAll(".pane-check")].slice(-1)[0].textContent).toBe("Said “It builds”, but no step shows itYou marked this warning wrongUndo");
  b.reviewerWrong.mockRejectedValue("Assieme could not save the Wrong mark. Try again.");
  await click("Undo");
  expect(screen.getByText("You marked this warning wrong")).toBeInTheDocument(); // not taken back, and the review says so
  expect(screen.getByText(/could not save the Wrong mark/)).toBeInTheDocument();
});

test("a claim no step shows does not hold Merge back", async () => {
  b.reviewerNote.mockResolvedValue(evidenceNote({ facts: [], claims_state: "ready", claims: [said("matches", "Tests pass"), said("cannot_tell", "It builds")] }));
  b.reviewGet.mockResolvedValue(withChecks({ notes: [] }));
  await open();
  expect(lines()[0]).toBe("Note: Said “It builds”, but no step shows it›");
  expect(lines()).toHaveLength(2); // the claim that holds is not listed
  expect(screen.getByRole("button", { name: "Merge into main" })).toHaveClass("ui-key-primary");
});

const testsNote = (state: string, mark = "matches") => ({
  state: "ready", session: null as { started: string } | null, claims: null, claims_state: "off", reason: null, source: null, cap: 50, facts: [
    { kind: "tests", mark, state, more: 0, text: { files: [] as string[] }, cites: [{ row: 9, file: null, line: null, step: 38, at: "14:27" }] as object[] },
  ],
});

test("the agent's failing run is its own line when Assieme's passed, and not when both failed", async () => {
  b.reviewerNote.mockResolvedValue(testsNote("failed", "mismatch"));
  b.reviewGet.mockResolvedValue(withChecks({ checks: COUNTED, notes: [] }));
  await open();
  expect(lines()).toEqual(["Note: Tests failed after its last edit›", "Passed: 212 tests pass, no conflicts›"]);
  cleanup();
  b.reviewGet.mockResolvedValue(withChecks({ notes: [], checks: [bad("tests", "2 of 212 tests fail", { passed: 210, failed: 2 }), OK[1]] as ReviewData["checks"] }));
  await open();
  expect(lines()).toEqual(["Problem: 2 of 212 tests fail›", "Passed: No conflicts›"]);
});

test("with no test command found, the Review asks once which command runs the team's tests", async () => {
  b.reviewGet.mockResolvedValue(withChecks({
    checks: [{ id: "tests", state: "none", text: "Couldn't run the tests", detail: "No command", ask: true }, OK[1], OK[2]] as ReviewData["checks"],
  }));
  b.reviewTestCommand.mockResolvedValue({ set: null, suggest: { command: "just check", dir: "", argv: ["just", "check"], runs: 14 } });
  b.reviewSetTestCommand.mockResolvedValue({ set: { dir: "", argv: ["just", "check"] } });
  await open();
  expect(lines()[0]).toBe("Not checked: Tests have no commandSet it");
  await click("Set the test command");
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
  await click("Set the test command");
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

test("tests that could not run say why when their line opens", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ checks: [{ id: "tests", state: "none", text: "Couldn't run the tests", detail: "`npm test` didn't start: sh: vitest: command not found" }, OK[1], OK[2]] as ReviewData["checks"] }));
  await open();
  expect(lines()[0]).toBe("Not checked: Couldn't run the tests›");
  await click(/Couldn't run the tests/);
  expect(screen.getByText(/vitest: command not found/)).toBeInTheDocument();
});

test("tests that ran together with a newer main say so, also to the agent", async () => {
  b.reviewGet.mockResolvedValue(withChecks({ checks: [
    bad("tests", "1 of 40 tests fail", { passed: 39, failed: 1, command: "npm test", with: "main" }), OK[1]] as ReviewData["checks"] }));
  await open();
  expect(lines()[0]).toMatch(/1 of 40 tests fail together with main/);
  await click("Merge into main");
  expect(screen.getByRole("dialog", { name: "1 test fails together with main" })).toBeInTheDocument();
  await click("Not yet");
  fireEvent.click(screen.getAllByRole("button", { name: "Ask builder-1 to fix it" })[0]);
  await flush();
  expect((document.getElementById("review-request") as HTMLTextAreaElement).value)
    .toContain("The tests ran on your work combined with the latest `main`, so they may still pass in your copy: run `git rebase main` there first.");
});
