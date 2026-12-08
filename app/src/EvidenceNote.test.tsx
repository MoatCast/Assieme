import "@testing-library/jest-dom/vitest";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { ReviewerNote } from "./bridge";

const b = vi.hoisted(() => ({
  reviewerNote: vi.fn(), reviewerWrong: vi.fn(), reviewerSources: vi.fn(), reviewerChoose: vi.fn(), reviewerLater: vi.fn(),
}));
vi.mock("./bridge", () => b);

import { EvidenceNote } from "./EvidenceNote";

const FACTS: ReviewerNote["facts"] = [
  { kind: "tests", mark: "matches", state: "passed", more: 0, text: { files: [] }, cites: [{ row: 80, file: null, line: null, step: 38, at: "14:27" }] },
  { kind: "outside_edits", mark: "mismatch", state: "outside", more: 0, text: { files: ["tests/conftest.py"] },
    cites: [{ row: 41, file: "tests/conftest.py", line: null, step: 22, at: "14:11" }] },
  { kind: "skip_markers", mark: "cannot_tell", state: "too_big", more: 0, text: { files: [] }, cites: [] },
];
const NOTE: ReviewerNote = {
  state: "ready", session: null, facts: FACTS, claims: null, claims_state: "pending", reason: null, source: "your Claude plan",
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
const show = async () => {
  render(<EvidenceNote team="shop" role="tester" tip="abc" onShowStep={onShowStep} onShowDiff={onShowDiff} />);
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
  expect(b.reviewerNote).toHaveBeenCalledWith("shop", "tester", "abc");
});

test("cites steps and opens them", async () => {
  await show();
  fireEvent.click(screen.getAllByRole("button", { name: "Step 38" })[0]);
  expect(onShowStep).toHaveBeenCalledWith(80);
  fireEvent.click(screen.getByRole("button", { name: "Step 22" }));
  expect(onShowStep).toHaveBeenLastCalledWith(41);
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
  expect(screen.getByText("Listing the claims in its last message")).toBeInTheDocument();
  expect(screen.queryByText("“All tests pass”")).toBeNull();
  await act(async () => { await vi.advanceTimersByTimeAsync(3000); });
  expect(screen.getByText("“All tests pass”")).toBeInTheDocument();
  expect(screen.getByText("listed by", { exact: false }).textContent).toBe("listed by your Claude plan");
  expect(screen.getByText("No step shows this")).toBeInTheDocument();
  expect(screen.getByText("Matches", { exact: false, selector: ".evidence-cite" }).textContent).toBe("Matches step 38 · 14:27");
  // ready: the polling stops
  await act(async () => { await vi.advanceTimersByTimeAsync(9000); });
  expect(b.reviewerNote).toHaveBeenCalledTimes(2);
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
  fireEvent.click(screen.getByRole("button", { name: "Check claims" }));
  await flush();
  expect(b.reviewerChoose).toHaveBeenCalledWith({ kind: "server", base: "http://127.0.0.1:1234", model: "qwen3-32b" });
  expect(screen.queryByText("Check what agents say against what they did?")).toBeNull();
  expect(screen.getByText("Listing the claims in its last message")).toBeInTheDocument();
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

test("skipped claims say why", async () => {
  b.reviewerNote.mockResolvedValue({ ...NOTE, claims_state: "skipped", reason: "cap" });
  await show();
  expect(screen.getByText("Claims were not checked: the daily limit of 50 was reached")).toBeInTheDocument();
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

test("still working shows no facts", async () => {
  b.reviewerNote.mockResolvedValue({ ...NOTE, state: "working", facts: [], claims_state: "off", source: null });
  await show();
  expect(screen.getByText("The agent is still working")).toBeInTheDocument();
  expect(document.querySelectorAll(".evidence-fact")).toHaveLength(0);
  cleanup();
  b.reviewerNote.mockResolvedValue({ ...NOTE, state: "in_container", facts: [], claims_state: "off", source: null });
  await show();
  expect(screen.getByText("This agent's steps are in its container and are not read")).toBeInTheDocument();
});

test("copy never says thing, something, nothing or everything", async () => {
  const notes: ReviewerNote[] = [
    READY,
    { ...NOTE, claims_state: "choose", source: null },
    ...(["cap", "plan_limit", "failed", "invalid"] as const).map((reason) => ({ ...NOTE, claims_state: "skipped" as const, reason })),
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
