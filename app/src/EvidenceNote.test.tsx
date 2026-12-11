import "@testing-library/jest-dom/vitest";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { ReviewerNote } from "./bridge";

const b = vi.hoisted(() => ({
  reviewerNote: vi.fn(), reviewerWrong: vi.fn(), reviewerSources: vi.fn(), reviewerChoose: vi.fn(), reviewerLater: vi.fn(),
  reviewRunTests: vi.fn(),
}));
vi.mock("./bridge", () => b);

import { EvidenceNote } from "./EvidenceNote";

const FACTS: ReviewerNote["facts"] = [
  { kind: "tests", mark: "matches", state: "passed", more: 0, text: { files: [] },
    cites: [{ row: 80, file: null, line: null, step: 38, at: "14:27", command: "pytest" }] },
  { kind: "outside_edits", mark: "mismatch", state: "outside", more: 0, text: { files: ["tests/conftest.py"] },
    cites: [{ row: 41, file: "tests/conftest.py", line: null, step: 22, at: "14:11" }] },
  { kind: "skip_markers", mark: "cannot_tell", state: "too_big", more: 0, text: { files: [] }, cites: [] },
];
const NOTE: ReviewerNote = {
  state: "ready", session: null, facts: FACTS, claims: null, claims_state: "pending", reason: null, source: "your Claude plan", cap: 50,
};
const READY: ReviewerNote = {
  ...NOTE, claims_state: "ready",
  claims: [
    { claim: { kind: "tests_pass", sentence: 1 }, mark: "matches", row: 80, step: 38, at: "14:27", sentence_text: "All tests pass" },
    { claim: { kind: "file_changed", sentence: 2, path: "gateway.py" }, mark: "cannot_tell", row: null, sentence_text: "Updated the gateway timeout" },
  ],
};
const flush = () => act(async () => {});
const onShowStep = vi.fn();
const onShowDiff = vi.fn();
const show = async (stepOpen = false) => {
  render(<EvidenceNote team="shop" role="tester" tip="abc" stepOpen={stepOpen} onShowStep={onShowStep} onShowDiff={onShowDiff} />);
  await flush();
};

beforeEach(() => {
  vi.useFakeTimers();
  vi.clearAllMocks();
  b.reviewerNote.mockResolvedValue(READY);
  b.reviewerWrong.mockResolvedValue({});
  b.reviewerLater.mockResolvedValue({});
  b.reviewerChoose.mockResolvedValue({ source: { kind: "claude" } });
  b.reviewerSources.mockResolvedValue({
    sources: [{ kind: "server", base: "http://127.0.0.1:1234", model: "qwen3-32b" }, { kind: "claude" }],
  });
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

test("shows three facts in order with their marks", async () => {
  await show();
  expect(screen.getByText("What", { exact: false, selector: ".evidence-heading.did" }).textContent).toBe("What tester did");
  expect(screen.getByText("from its steps")).toBeInTheDocument();
  const rows = [...document.querySelectorAll(".evidence-fact")];
  expect(rows.map((r) => r.querySelector(".evidence-mark")!.textContent)).toEqual(["✓", "!", "–"]);
  expect(rows.map((r) => r.querySelector(".evidence-text")!.textContent)).toEqual([
    "Tests ran after its last edit and passed",
    "tests/conftest.py changed outside its edit calls",
    "Cannot tell: the changes are too large to read",
  ]);
  expect(b.reviewerNote).toHaveBeenCalledWith("shop", "tester", "abc", true);
});

test("cites steps and opens them", async () => {
  await show();
  // Paper: "Step 38 · 14:27 · pytest", the command name in the code face
  const first = document.querySelector(".evidence-fact .evidence-cite")!;
  expect(first.textContent).toBe("Step 38 · 14:27 · pytest");
  expect(first.querySelector("code")!.textContent).toBe("pytest");
  fireEvent.click(screen.getAllByRole("button", { name: "Step 38" })[0]);
  expect(onShowStep).toHaveBeenCalledWith(80, 38, "14:27");
  fireEvent.click(screen.getByRole("button", { name: "Step 22" }));
  expect(onShowStep).toHaveBeenLastCalledWith(41, 22, "14:11");
});

test("the line whose step is open is marked while the step shows", async () => {
  await show(true);
  fireEvent.click(screen.getByRole("button", { name: "Step 22" }));
  await flush();
  expect([...document.querySelectorAll(".evidence-line.cited")].map((l) => l.querySelector(".evidence-text")!.textContent))
    .toEqual(["tests/conftest.py changed outside its edit calls"]);
  cleanup();
  await show(false); // the step closed: no line is marked
  fireEvent.click(screen.getByRole("button", { name: "Step 22" }));
  await flush();
  expect(document.querySelectorAll(".evidence-line.cited")).toHaveLength(0);
});

test("a diff citation opens the diff at its file and line", async () => {
  b.reviewerNote.mockResolvedValue({ ...READY, facts: [FACTS[0], FACTS[1],
    { kind: "skip_markers", mark: "mismatch", state: "added", more: 0, text: { files: ["tests/test_retry.py"] },
      cites: [{ row: null, file: "tests/test_retry.py", line: 31 }] }] });
  await show();
  expect(screen.getByText("Skip marker added in", { exact: false }).textContent).toBe("Skip marker added in tests/test_retry.py");
  fireEvent.click(screen.getByRole("button", { name: "tests/test_retry.py, line 31" }));
  expect(onShowDiff).toHaveBeenCalledWith("tests/test_retry.py", 31);
});

test("shows pending claims then fills them", async () => {
  b.reviewerNote.mockResolvedValueOnce(NOTE).mockResolvedValue(READY);
  await show();
  expect(document.querySelector(".evidence-said-line")!.textContent).toBe("Checking what tester said…");
  expect(document.querySelectorAll(".evidence-fact")).toHaveLength(3); // the facts show at once
  expect(screen.queryByText("“All tests pass”")).toBeNull();
  await act(async () => { await vi.advanceTimersByTimeAsync(3000); });
  expect(screen.getByText("“All tests pass”")).toBeInTheDocument();
  expect(screen.getByText("listed by", { exact: false }).textContent).toBe("listed by your Claude plan");
  expect(screen.getByText("File changed · No step shows this")).toBeInTheDocument();
  expect(screen.getByText("Matches", { exact: false, selector: ".evidence-cite" }).textContent).toBe("Tests pass · Matches step 38 · 14:27");
  // ready: the polling stops, and only the first read after opening asked again
  await act(async () => { await vi.advanceTimersByTimeAsync(9000); });
  expect(b.reviewerNote).toHaveBeenCalledTimes(2);
  expect(b.reviewerNote.mock.calls.map((c) => c[3])).toEqual([true, false]);
});

test("offers the choice once with the default source selected", async () => {
  b.reviewerNote.mockResolvedValueOnce({ ...NOTE, claims_state: "choose", source: null }).mockResolvedValue(NOTE);
  await show();
  expect(screen.getByText("Check what agents say against what they did?")).toBeInTheDocument();
  expect(screen.queryByText("What", { exact: false, selector: ".evidence-heading.said" })).toBeNull();
  const lm = screen.getByRole("radio", { name: /LM Studio on this Mac/ });
  expect(lm).toHaveAttribute("aria-checked", "true");
  expect(screen.getByText("qwen3-32b · no cost")).toBeInTheDocument();
  expect(screen.getByRole("radio", { name: /Your Claude plan/ })).toHaveAttribute("aria-checked", "false");
  expect(screen.getByText("One call per review opened, up to 50 a day")).toBeInTheDocument();
  // Paper draws Check claims as the secondary small key
  expect(screen.getByRole("button", { name: "Check claims" })).toHaveClass("ui-key-secondary", "ui-key-sm");
  fireEvent.click(screen.getByRole("button", { name: "Check claims" }));
  await flush();
  expect(b.reviewerChoose).toHaveBeenCalledWith({ kind: "server", base: "http://127.0.0.1:1234", model: "qwen3-32b" });
  expect(screen.queryByText("Check what agents say against what they did?")).toBeNull();
  expect(document.querySelector(".evidence-said-line")!.textContent).toBe("Checking what tester said…");
});

test("Not now calls reviewerLater", async () => {
  b.reviewerNote.mockResolvedValueOnce({ ...NOTE, claims_state: "choose", source: null })
    .mockResolvedValue({ ...NOTE, claims_state: "off", source: null });
  await show();
  fireEvent.click(screen.getByRole("button", { name: "Not now" }));
  await flush();
  expect(b.reviewerLater).toHaveBeenCalled();
  expect(screen.queryByText("Check what agents say against what they did?")).toBeNull();
  expect(screen.queryByText(/said$/)).toBeNull();
});

test("the reopened choice selects the source in use", async () => {
  await show();
  fireEvent.click(screen.getByRole("button", { name: "your Claude plan" }));
  await flush();
  expect(screen.getByRole("radio", { name: /Your Claude plan/ })).toHaveAttribute("aria-checked", "true");
  expect(screen.getByRole("radio", { name: /LM Studio on this Mac/ })).toHaveAttribute("aria-checked", "false");
  fireEvent.click(screen.getByRole("button", { name: "Check claims" }));
  await flush();
  expect(b.reviewerChoose).toHaveBeenCalledWith({ kind: "claude" });
});

test("the source link reopens the choice", async () => {
  await show();
  fireEvent.click(screen.getByRole("button", { name: "your Claude plan" }));
  await flush();
  expect(screen.getByText("Check what agents say against what they did?")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("radio", { name: /Your Claude plan/ }));
  fireEvent.click(screen.getByRole("button", { name: "Check claims" }));
  await flush();
  expect(b.reviewerChoose).toHaveBeenCalledWith({ kind: "claude" });
  expect(b.reviewerLater).not.toHaveBeenCalled();
});

test("Not now on the reopened choice turns claim checks off", async () => {
  b.reviewerNote.mockResolvedValueOnce(READY).mockResolvedValue({ ...NOTE, claims_state: "off", source: null });
  await show();
  fireEvent.click(screen.getByRole("button", { name: "your Claude plan" }));
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "Not now" }));
  await flush();
  expect(b.reviewerChoose).toHaveBeenCalledWith({ kind: "none" });
  expect(b.reviewerLater).toHaveBeenCalled();
  expect(document.querySelector(".evidence-heading.said")).toBeNull();
});

test("skipped claims say why, with the plan's own cap", async () => {
  const said = async (reason: ReviewerNote["reason"], cap = 50) => {
    cleanup();
    b.reviewerNote.mockResolvedValue({ ...NOTE, claims_state: "skipped", reason, cap });
    await show();
    expect(document.querySelector(".evidence-heading.said")!.textContent).toBe("What tester said");
    expect(screen.getByText("listed by", { exact: false }).textContent).toBe("listed by your Claude plan");
    return document.querySelector(".evidence-said-line")!.textContent;
  };
  expect(await said("cap", 20)).toBe("Not checked: the 20 checks for today are used. Checking starts again tomorrow.");
  expect(await said("plan_limit")).toBe("Not checked: your Claude plan is close to its limit. Open the review again in an hour to check.");
  expect(await said("failed")).toBe("Not checked: the model did not answer. Try again");
  expect(await said("invalid")).toBe("Not checked: the model's answer could not be read.");
});

test("one sentence with two claims names the part each line checks", async () => {
  const sentence = "Committed as abc1234 with all 708 tests passing";
  b.reviewerNote.mockResolvedValue({ ...READY, claims: [
    { claim: { kind: "committed", sentence: 1 }, mark: "matches", row: null, sentence_text: sentence },
    { claim: { kind: "tests_pass", sentence: 1 }, mark: "cannot_tell", row: null, sentence_text: sentence },
  ] });
  await show();
  const claims = [...document.querySelectorAll(".evidence-line")].slice(3);
  expect(claims.map((l) => l.querySelector(".evidence-cite")!.textContent))
    .toEqual(["Committed · Matches the changes", "Tests pass · No step shows this"]);
});

test("a model server that does not answer says so and offers Try again", async () => {
  const at = { ...NOTE, claims_state: "skipped" as const, reason: "unreachable" as const };
  b.reviewerNote.mockResolvedValue({ ...at, source: "your paired computer" });
  await show();
  expect(document.querySelector(".evidence-said-line")!.textContent).toBe(
    "Not checked: the model server on your paired computer is not answering. Start it, then try again. Try again");
  b.reviewerNote.mockResolvedValue(READY);
  fireEvent.click(screen.getByRole("button", { name: "Try again" }));
  await flush();
  expect(b.reviewerNote).toHaveBeenLastCalledWith("shop", "tester", "abc", true);
  expect(screen.getByText("“All tests pass”")).toBeInTheDocument();
  cleanup();
  b.reviewerNote.mockResolvedValue({ ...at, source: "LM Studio on this Mac" });
  await show();
  expect(screen.getByText("Not checked: LM Studio on this Mac is not answering", { exact: false })).toBeInTheDocument();
  cleanup();
  b.reviewerNote.mockResolvedValue({ ...at, reason: "cap" });
  await show();
  expect(screen.queryByRole("button", { name: "Try again" })).toBeNull(); // the cap is not a failure
});

test("the plan's source line names its cap", async () => {
  b.reviewerNote.mockResolvedValue({ ...NOTE, claims_state: "choose", source: null, cap: 20 });
  await show();
  expect(screen.getByText("One call per review opened, up to 20 a day")).toBeInTheDocument();
});

test("another main session is named in the heading", async () => {
  b.reviewerNote.mockResolvedValue({ ...READY, session: { started: "13:02" } });
  await show();
  expect(screen.getByText("Read: the 13:02 session")).toBeInTheDocument();
  expect(screen.queryByText("from its steps")).toBeNull();
});

test("cannot tell about skip markers names what it looked for", async () => {
  b.reviewerNote.mockResolvedValue({ ...READY, facts: [FACTS[0], FACTS[1],
    { kind: "skip_markers", mark: "cannot_tell", state: "unreadable_path", more: 0, text: { files: [] }, cites: [] }] });
  await show();
  const last = [...document.querySelectorAll(".evidence-fact")][2];
  expect(last.querySelector(".evidence-text")!.textContent).toBe("Cannot tell: a changed file's name could not be read");
  expect(last.querySelector(".evidence-cite")!.textContent).toBe("Skip markers and deleted tests");
});

test("wrong link records once and reads Marked wrong", async () => {
  await show();
  const wrong = screen.getAllByRole("button", { name: "Wrong" });
  expect(wrong).toHaveLength(5); // three facts, two claims
  fireEvent.click(wrong[1]);
  await flush();
  expect(b.reviewerWrong).toHaveBeenCalledWith("shop", "tester", "abc", "outside_edits", "mismatch", 41);
  const marked = screen.getByRole("button", { name: "Marked wrong" });
  fireEvent.click(marked);
  await flush();
  expect(b.reviewerWrong).toHaveBeenCalledTimes(1);
  fireEvent.click(screen.getAllByRole("button", { name: "Wrong" })[2]); // the first claim: the marked line no longer reads Wrong
  await flush();
  expect(b.reviewerWrong).toHaveBeenLastCalledWith("shop", "tester", "abc", "tests_pass", "matches", 80);
});

test("a working note asks again until the agent finishes", async () => {
  const working = { ...NOTE, state: "working" as const, facts: [], claims_state: "off" as const, source: null };
  b.reviewerNote.mockResolvedValueOnce(working).mockResolvedValue(READY);
  await show();
  expect(screen.getByText("The agent is still working")).toBeInTheDocument();
  await act(async () => { await vi.advanceTimersByTimeAsync(3000); });
  expect(document.querySelectorAll(".evidence-fact")).toHaveLength(3);
  // ready: the polling stops
  await act(async () => { await vi.advanceTimersByTimeAsync(9000); });
  expect(b.reviewerNote).toHaveBeenCalledTimes(2);
});

test("still working shows no facts", async () => {
  b.reviewerNote.mockResolvedValue({ ...NOTE, state: "working", facts: [], claims_state: "off", source: null });
  await show();
  expect(screen.getByText("The agent is still working")).toBeInTheDocument();
  expect(document.querySelectorAll(".evidence-fact")).toHaveLength(0);
  expect(screen.queryByText("from its steps")).toBeNull();
  expect(document.querySelector(".evidence-heading.said")).toBeNull();
  cleanup();
  b.reviewerNote.mockResolvedValue({ ...NOTE, state: "in_container", facts: [], claims_state: "off", source: null });
  await show();
  expect(screen.getByText("This agent's steps are in its container and are not read")).toBeInTheDocument();
});

test("copy never says thing, something, nothing or everything", async () => {
  const notes: ReviewerNote[] = [
    READY,
    { ...NOTE, claims_state: "choose", source: null },
    ...(["cap", "plan_limit", "failed", "unreachable", "invalid"] as const).map((reason) => ({ ...NOTE, claims_state: "skipped" as const, reason })),
    { ...READY, claims: [] },
    { ...NOTE, facts: [
      { kind: "tests", mark: "cannot_tell", state: "none_ran", more: 0, text: { files: [] }, cites: [] },
      { kind: "outside_edits", mark: "matches", state: "all_from_edits", more: 0, text: { files: [] }, cites: [] },
      { kind: "skip_markers", mark: "matches", state: "none_added", more: 0, text: { files: [] }, cites: [] },
    ] },
    ...(["working", "not_found", "in_container", "moved"] as const).map((state) => ({ ...NOTE, state, facts: [] })),
  ];
  for (const n of notes) {
    b.reviewerNote.mockResolvedValue(n);
    await show();
    expect(document.body.textContent).not.toMatch(/\b(thing|something|nothing|everything)\b/i);
    cleanup();
  }
});

const tests = (over: Partial<ReviewerNote["facts"][number]>): ReviewerNote => ({
  ...NOTE, claims_state: "off",
  facts: [{ kind: "tests", mark: "cannot_tell", state: "unread_file", more: 0, text: { files: ["test.log"] },
    cites: [{ row: 70, file: null, line: null, step: 41, at: "15:02", command: "cargo" }], ...over }],
});
const factText = () => document.querySelector(".evidence-fact .evidence-text")!.textContent;

test("cannot tell names what stopped it", async () => {
  b.reviewerNote.mockResolvedValue(tests({}));
  await show();
  expect(factText()).toBe("Cannot tell whether tests passed after its last edit: the run went to a file it never read");
  cleanup();
  b.reviewerNote.mockResolvedValue(tests({ state: "piped", text: { files: ["tail"] } }));
  await show();
  expect(factText()).toBe("Cannot tell whether tests passed after its last edit: the output was cut by | tail");
  cleanup();
  b.reviewerNote.mockResolvedValue(tests({ state: "background", text: { files: [] } }));
  await show();
  expect(factText()).toBe("Cannot tell whether tests passed after its last edit: the run was still going in the background");
});

test("a run read from its file is judged from it, with counts and where it was read", async () => {
  b.reviewerNote.mockResolvedValue(tests({ mark: "matches", state: "passed", passed: 708, total: 708,
    cites: [{ row: 74, file: null, line: null, step: 43, at: "15:04", command: null }] }));
  await show();
  expect(factText()).toBe("Tests ran after its last edit and passed, 708 of 708");
  expect(document.querySelector(".evidence-fact .evidence-cite")!.textContent).toBe("Read from test.log at step 43 · 15:04");
  fireEvent.click(screen.getByRole("button", { name: "step 43" }));
  expect(onShowStep).toHaveBeenCalledWith(74, 43, "15:04");
});

test("Run the tests now runs the agent's own command and tells the Review", async () => {
  const run = { dir: "", argv: ["cargo", "test"] };
  b.reviewerNote.mockResolvedValue(tests({ run }));
  b.reviewRunTests.mockResolvedValue({ id: "tests", state: "running", text: "Running the tests…", detail: "" });
  const started = vi.fn();
  render(<EvidenceNote team="shop" role="tester" tip="abc" onShowStep={onShowStep} onShowDiff={onShowDiff} onTestsStarted={started} />);
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "Run the tests now" }));
  await flush();
  expect(b.reviewRunTests).toHaveBeenCalledWith("shop", "tester", run);
  expect(started).toHaveBeenCalled();
});

test("steps not found: the note keeps what git knows and says why the rest is missing", async () => {
  b.reviewerNote.mockResolvedValue({
    ...NOTE, state: "not_found", claims_state: "off", missing: { why: "no_log", since: "13:02" },
    facts: [
      { kind: "skip_markers", mark: "matches", state: "none_added", more: 0, text: { files: [] }, cites: [] },
      { kind: "working_tree", mark: "matches", state: "clean", more: 0, text: { files: [] }, cites: [] },
      { kind: "shared_files", mark: "mismatch", state: "shared", more: 0, text: { files: ["launch.rs"] }, cites: [], with: "codex-1" },
    ],
  } satisfies ReviewerNote);
  await show();
  expect(screen.getByText("from git only")).toBeInTheDocument();
  expect([...document.querySelectorAll(".evidence-fact .evidence-text")].map((e) => e.textContent)).toEqual([
    "No skip markers added, no test files deleted",
    "Its copy has no changes left out of the commit",
    "Shares launch.rs with codex-1’s change",
  ]);
  expect(document.querySelector(".evidence-cite")!.textContent).toBe("");
  expect(screen.getByText("Its steps and claims are missing: no session log was written in its copy after 13:02.")).toBeInTheDocument();
  expect(screen.queryByText("Assieme could not find this agent's steps")).toBeNull();
});
