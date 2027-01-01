import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import type { Headline } from "./bridge";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import FinishedCard, { cut, proof } from "./FinishedCard";
import { flush } from "./test/helpers";

const WORDS = "Moved the retry cap into config and added two tests for it. The one failing test was already failing on main. "
  + "It also renamed the helper so the call sites read better, and updated the docs.";
const onReview = vi.fn();
const show = async (over: Partial<Parameters<typeof FinishedCard>[0]> = {}) => {
  render(<FinishedCard team="shop" role="builder-2" at="14:05" ahead={2} tip="7a43a7a9ff" summary={WORDS} preview="" keys={null}
    onReview={onReview} {...over} />);
  await flush();
};

const question = () => document.querySelector(".ui-card-question")!.textContent;
const label = () => document.querySelector(".ui-card-label")!.textContent;
/** The proof line without its hidden mark word. */
const line = () => document.querySelector(".finished-proof .ui-check .text")!.textContent;

beforeEach(() => {
  vi.resetAllMocks();
  b.reviewerHeadline.mockResolvedValue({ tip: "7a43a7a9ff", committed: "7a43a7a9", uncommitted: false, lint: true,
    tests: { by: "assieme", state: "failed", passed: 650, total: 651 } });
  b.reviewFolderEdits.mockResolvedValue({ files: [], ignored: [], clashes: [] });
});

test("the agent's words are cut at a sentence end within two lines", () => {
  expect(cut(WORDS)).toBe("Moved the retry cap into config and added two tests for it. The one failing test was already failing on main.");
  expect(cut("Short.")).toBe("Short.");
  expect(cut("word ".repeat(60).trim(), 20)).toBe("word word word word…");
});

test("the card counts the changes, shows the failed tests, then the words at two lines with More", async () => {
  await show();
  expect(label()).toBe("builder-2 finished at 14:05");
  expect(question()).toBe("2 changes to review");
  expect(line()).toBe("1 of 651 tests failed");
  expect(b.reviewerHeadline).toHaveBeenCalledWith("shop", "builder-2");
  const words = document.querySelector(".finished-words")!;
  expect(words.textContent).toBe("“Moved the retry cap into config and added two tests for it. The one failing test was already failing on main.” More");
  fireEvent.click(screen.getByRole("button", { name: "More" }));
  expect(words.textContent).toContain("updated the docs.");
  fireEvent.click(screen.getByRole("button", { name: "Review changes" }));
  expect(onReview).toHaveBeenCalled();
});

test("while the headline is read the card says so, where the line will be", async () => {
  b.reviewerHeadline.mockReturnValue(new Promise(() => {}));
  await show();
  expect(question()).toBe("2 changes to review");
  const reading = document.querySelector(".ui-card .ui-check.running")!;
  expect(reading.querySelector(".text")!.textContent).toBe("Reading builder-2’s message…");
  expect(reading.closest("button")).toBeNull();
  expect(document.querySelector(".finished-words")).toBeTruthy();
});

test("without a headline the card counts the changes and quotes the agent", async () => {
  b.reviewerHeadline.mockRejectedValue(new Error("no method reviewer.headline"));
  await show({ summary: "Added backoff." });
  expect(question()).toBe("2 changes to review");
  expect(document.querySelector(".finished-words")!.textContent).toBe("“Added backoff.”");
  cleanup();
  await show({ summary: null });
  expect(question()).toBe("2 changes to review");
  expect(document.querySelector(".finished-words")).toBeNull();
});

test("a preview that did not start is in the label, on a note card", async () => {
  await show({ preview: "The preview didn’t start", tone: "note" });
  expect(label()).toBe("builder-2 finished at 14:05 · The preview didn’t start");
  expect(screen.getByTestId("card")).toHaveClass("note");
});

test("without a headline, long words are cut at a sentence too, with More", async () => {
  const long = `I read the sign-in code. ${"It checks every password it gets and never slows down. ".repeat(4)}`.trim();
  render(<FinishedCard team="shop" role="reviewer" at="14:31" ahead={0} summary={long} preview="" keys={null} onReview={vi.fn()} />);
  expect(screen.queryByText(long)).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "More" }));
  expect(screen.getByTestId("card").textContent).toContain(long);
});

test("the queue walks the changes in merge order, the overlapping pair together with which to take first", async () => {
  const onSelect = vi.fn();
  const order = [
    { roles: ["tester"], files: [], why: null }, { roles: ["codex-1"], files: [], why: null },
    { roles: ["builder-2", "builder-4"], files: ["launch.rs"], why: "it finished first and is smaller" },
  ];
  await show({ queue: { order, onSelect } });
  expect(screen.getByText("Review 3 of 4 in merge order")).toBeInTheDocument();
  expect(document.querySelector(".queue-set p")!.textContent).toBe("Both change launch.rs: take builder-2 first, it finished first and is smaller");
  expect(screen.getByRole("button", { name: "3 builder-2 now reviewing" }).getAttribute("aria-current")).toBe("step");
  fireEvent.click(screen.getByRole("button", { name: "Previous" }));
  expect(onSelect).toHaveBeenLastCalledWith("codex-1");
  fireEvent.click(screen.getByRole("button", { name: "Next" }));
  expect(onSelect).toHaveBeenLastCalledWith("builder-4");
});

test("the queue keeps what is merged and what was left for later, and the numbers go on from them", async () => {
  const onSelect = vi.fn();
  const order = [{ roles: ["codex-1"], files: [], why: null }, { roles: ["builder-2", "builder-4"], files: ["launch.rs"], why: null }];
  const past = [{ role: "tester-2", text: "Merged at 14:31" }, { role: "codex-1", text: "Left for later: 2 tests failed" }];
  await show({ queue: { order, past, onSelect } });
  expect(screen.getByText("Review 3 of 4 in merge order")).toBeInTheDocument();
  expect([...document.querySelectorAll(".queue-one")].map((e) => e.textContent)).toEqual(["1 tester-2Merged at 14:31", "2 codex-1Left for later: 2 tests failed"]);
  expect([...document.querySelectorAll(".queue-set .queue-role")].map((e) => e.textContent)).toEqual(["3 builder-2 now reviewing", "4 builder-4"]);
  expect(screen.queryByRole("button", { name: /tester-2/ })).toBeNull(); // merged: no review to open
  fireEvent.click(screen.getByRole("button", { name: "Previous" }));
  expect(onSelect).toHaveBeenLastCalledWith("codex-1");
  cleanup();
  await show({ role: "codex-1", queue: { order, past, onSelect } }); // back at the one left: it stands in its place again
  expect(screen.getByText("Review 2 of 4 in merge order")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "2 codex-1 now reviewing" })).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Previous" })).toHaveAttribute("aria-disabled", "true"); // only a merged one before it
  onSelect.mockClear();
  fireEvent.click(screen.getByRole("button", { name: "Previous" }));
  expect(onSelect).not.toHaveBeenCalled();
  const onPass = vi.fn();
  fireEvent.click(screen.getByRole("button", { name: "Next" }));
  cleanup();
  await show({ role: "codex-1", queue: { order, past, onSelect, onPass } });
  fireEvent.click(screen.getByRole("button", { name: "Next" }));
  expect(onPass).toHaveBeenCalledExactlyOnceWith("codex-1");
  cleanup();
  await show({ role: "tester-2", queue: { order, past, onSelect, onPass } }); // merged: Next doesn't leave it for later
  fireEvent.click(screen.getByRole("button", { name: "Next" }));
  expect(onPass).toHaveBeenCalledTimes(1);
  cleanup();
  await show({ queue: { order: [{ roles: ["builder-2"], files: [], why: null }], past: past.slice(0, 1), onSelect } });
  expect(screen.getByText("Review 2 of 2 in merge order")).toBeInTheDocument(); // the last one keeps its place
});

const head = (over: Partial<Headline> = {}, tests: Partial<NonNullable<Headline["tests"]>> | null = {}): Headline => ({
  tip: "t", committed: "7a43a7a9", uncommitted: false, lint: true, base: "main", unchecked: [],
  tests: tests && { by: "assieme", state: "passed", passed: 648, total: 648, skipped: 0, tested: "together", ...tests }, ...over });
const failed = (claim?: Partial<NonNullable<Headline["claim_check"]>>, over: Partial<Headline> = {}) =>
  head({ claim_check: claim ? { state: "pending", tests: ["t"], failing: 1, ...claim } : null, ...over }, { state: "failed", passed: 650, total: 651 });
const counts = { passed: null, total: null };
const HEX = "c0ffee7a43a7a9c0ffee7a43a7a9c0ffee7a43a7";

test.each<[string, Headline, string | null, string?, string?, boolean?]>([
  ["claim pending", failed({}), "running", "1 of 651 tests failed, checking on main"],
  ["claim matches and covers", failed({ state: "matches", covers: true }), "note", "1 of 651 tests failed, on main too"],
  ["claim matches some", head({ claim_check: { state: "matches", tests: ["t"], failing: 3, covers: false, others: 2, both: 1 } }, { state: "failed", passed: 648, total: 651 }),
    "failed", "3 of 651 tests failed, 1 of them on main too"],
  ["claim matches some, not known which", head({ claim_check: { state: "matches", tests: ["t"], failing: 3, covers: false, others: 2 } }, { state: "failed", passed: 648, total: 651 }),
    "failed", "3 of 651 tests failed"],
  ["claim does not match", failed({ state: "mismatch", same: true }), "failed", "1 of 651 tests failed, but not on main"],
  ["claim does not match, another failed", failed({ state: "mismatch" }), "failed", "1 of 651 tests failed, and one that builder-2 named passes on main"],
  ["claim cannot tell", failed({ state: "cannot_tell" }), "failed", "1 of 651 tests failed"],
  ["claim not proven", failed({ state: "matches", others: null }), "failed", "1 of 651 tests failed"],
  ["failed", failed(), "failed", "1 of 651 tests failed"],
  ["failed, the agent's own run", head({}, { by: "agent", state: "failed", passed: 650, total: 651 }), "failed", "1 of 651 tests failed"],
  ["passed with fewer than all", head({}, { passed: 650, total: 651 }), "failed", "1 of 651 tests failed"],
  ["failed, no counts", head({}, { state: "failed", ...counts }), "failed", "Tests fail"],
  ["failed outside its tests", head({}, { state: "failed", passed: 14, total: 14 }), "failed", "Tests fail"],
  ["older brain, failed", failed(undefined, { unchecked: undefined, base: undefined }), "failed", "1 of 651 tests failed"],
  ["claim, no result, pending", failed({}, { tests: null }), "pending", "No test result yet"],
  ["claim, no result, covers", failed({ state: "matches", covers: true }, { tests: null }), "pending", "No test result yet"],
  ["claim, no result, others", failed({ state: "matches", others: 2 }, { tests: null }), "pending", "No test result yet"],
  ["claim, no result, mismatch", failed({ state: "mismatch" }, { tests: null }), "pending", "No test result yet"],
  ["claim, no result, cannot tell", failed({ state: "cannot_tell" }, { tests: null }), "pending", "No test result yet"],
  ["claim, no counts, pending", head({ claim_check: { state: "pending", tests: ["t"], failing: 1 } }, { state: "failed", ...counts }), "running", "Tests fail, checking on main"],
  ["claim, no counts, covers", head({ claim_check: { state: "matches", tests: ["t"], failing: 1, covers: true } }, { state: "failed", ...counts }), "note", "Tests fail, on main too"],
  ["claim, no counts, others", head({ claim_check: { state: "matches", tests: ["t"], failing: 1, others: 2, both: 1 } }, { state: "failed", ...counts }), "failed", "Tests fail"],
  ["claim, no counts, mismatch", head({ claim_check: { state: "mismatch", tests: ["t"], failing: 1 } }, { state: "failed", ...counts }), "failed", "Tests fail, and one that builder-2 named passes on main"],
  ["claim, no counts, cannot tell", head({ claim_check: { state: "cannot_tell", tests: ["t"], failing: 1 } }, { state: "failed", ...counts }), "failed", "Tests fail"],
  ["claim, no result, older brain", failed({}, { unchecked: undefined, tests: null }), null],
  ["claim, base gone", failed({ state: "matches", covers: true }, { base: HEX }), "note", "1 of 651 tests failed, on the starting branch too"],
  ["older brain, passed", head({ unchecked: undefined, base: undefined }, { tested: undefined, skipped: undefined }), null],
  ["older brain, no result", head({ unchecked: undefined }, null), null],
  ["no run", head({}, null), "pending", "No test result yet"],
  ["the tests cannot run", head({ not_run: true, unchecked: ["tests"] }, null), "pending", "The tests did not run"],
  ["still running", head({}, { state: "running" as "passed" }), "pending", "No test result yet"],
  ["the agent's own run", head({}, { by: "agent" }), "pending", "Tested by builder-2, not yet by Assieme"],
  ["did not finish", head({ unchecked: ["tests"] }, { state: "failed", ...counts, none_failed: true }), "pending", "Some tests did not finish"],
  ["did not finish, claim matches", head({ unchecked: ["tests"], claim_check: { state: "matches", tests: ["t"], failing: 1 } }, { state: "failed", ...counts, none_failed: true }), "pending", "Some tests did not finish"],
  ["failed without a count, and others did not finish", head({ unchecked: ["tests"] }, { state: "failed", ...counts }), "failed", "Tests fail"],
  ["a file did not load, and others did not finish", head({ unchecked: ["tests"] }, { state: "failed", passed: 9, total: 9 }), "failed", "Tests fail"],
  ["did not finish, one failed", head({ unchecked: ["tests"] }, { state: "failed", passed: 9, total: 10 }), "failed", "1 of 10 tests failed"],
  ["the agent's own failed run, no counts", head({ unchecked: ["tests"] }, { by: "agent", state: "failed", ...counts }), "failed", "Tests fail"],
  ["conflict", head({ unchecked: ["combined"] }, { tested: "conflict" }), "note", "Conflicts with main, so tested without it", undefined, true],
  ["main changed", head({ unchecked: ["combined"] }, { tested: "earlier" }), "note", "main changed after the tests ran", undefined, true],
  ["base gone and changed", head({ base: HEX }, { tested: "earlier" }), "note", "The starting branch changed after the tests ran", undefined, true],
  ["changes too large", head({ unchecked: ["changes"] }), "pending", "The changes are too large or could not be read"],
  ["not run together", head({}, { tested: undefined }), "pending", "Tested on its own branch only"],
  ["combined unchecked", head({ unchecked: ["combined"] }), "pending", "Tested on its own branch only"],
  ["base of 40 hex digits", head({ base: HEX }), "pending", "Tested on its own branch only"],
  ["base of 64 hex digits", head({ base: "ab".repeat(32) }), "pending", "Tested on its own branch only"],
  ["no base", head({ base: undefined }), "pending", "Tested on its own branch only"],
  ["no test ran", head({ unchecked: ["skipped"] }, { ...counts, skipped: undefined, none_ran: true }), "pending", "No test ran"],
  ["every test skipped", head({}, { ...counts, skipped: 5, none_ran: true }), "pending", "All 5 tests were skipped"],
  ["the only test skipped", head({}, { ...counts, skipped: 1, none_ran: true }), "pending", "The only test was skipped"],
  ["no test ran, main changed", head({ unchecked: ["combined"] }, { ...counts, skipped: 0, none_ran: true, tested: "earlier" }), "pending", "No test ran"],
  ["passed", head(), "done", "648 tests pass together with main"],
  ["skipped", head({}, { skipped: 3 }), "done", "648 tests pass together with main", "· 3 skipped"],
  ["skipped not counted", head({ unchecked: ["skipped"] }, { skipped: undefined }), "done", "648 tests pass together with main", "· skipped tests not counted"],
  ["one test", head({}, { passed: 1, total: 1 }), "done", "1 test passes together with main"],
  ["passed, no counts", head({}, counts), "done", "Tests pass together with main"],
])("the proof line: %s", (_, h, state, text, detail, warn) => {
  const p = proof(h, "builder-2");
  if (state === null) return expect(p).toBeNull();
  const { container } = render(<div>{p!.text}</div>);
  expect([p!.state, container.textContent, p!.detail, !!p!.warn]).toEqual([state, text, detail, !!warn]);
  expect(container.textContent).not.toMatch(/[0-9a-f]{40}/);
});

test("the card counts the changes, says in one line what was tested, then quotes the agent", async () => {
  b.reviewerHeadline.mockResolvedValue({ tip: "7a43a7a9ff", committed: "7a43a7a9", uncommitted: false, lint: true, base: "main", unchecked: [],
    tests: { by: "assieme", state: "passed", passed: 648, total: 648, skipped: 3, tested: "together" } });
  await show();
  expect(question()).toBe("2 changes to review");
  const row = screen.getByRole("button", { name: /648 tests pass together with main · 3 skipped/ });
  expect(row.compareDocumentPosition(document.querySelector(".finished-words")!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  fireEvent.click(row);
  expect(onReview).toHaveBeenCalled();
  expect(screen.getByTestId("card")).toHaveClass("neutral");
});

test("a conflict or a changed main makes it a note card", async () => {
  for (const tested of ["conflict", "earlier"] as const) {
    b.reviewerHeadline.mockResolvedValue({ tip: "7a43a7a9ff", committed: "7a43a7a9", uncommitted: false, lint: true, base: "main", unchecked: ["combined"],
      tests: { by: "assieme", state: "passed", passed: 5, total: 5, skipped: 0, tested } });
    await show();
    expect(screen.getByTestId("card")).toHaveClass("note");
    cleanup();
  }
});

test("an old line does not stand for a new commit: the reading row is there until the new read answers", async () => {
  const passed = (tip: string, tested: "together" | "earlier") => ({ tip, committed: tip.slice(0, 8), uncommitted: false, lint: true, base: "main", unchecked: [],
    tests: { by: "assieme" as const, state: "passed" as const, passed: 5, total: 5, skipped: 0, tested } });
  b.reviewerHeadline.mockResolvedValue(passed("aaa", "earlier"));
  const props = { team: "shop", role: "builder-2", at: "14:05", ahead: 2, summary: WORDS, preview: "", keys: null, onReview };
  const { rerender } = render(<FinishedCard {...props} tip="aaa" />);
  await flush();
  expect(line()).toBe("main changed after the tests ran");
  let answer!: (h: Headline) => void;
  b.reviewerHeadline.mockReturnValue(new Promise<Headline>((r) => { answer = r; }));
  rerender(<FinishedCard {...props} tip="bbb" />);
  await flush();
  expect(document.querySelector(".finished-proof")).toBeNull();
  expect(document.querySelector(".ui-card .ui-check.running .text")!.textContent).toBe("Reading builder-2’s message…");
  expect(screen.getByTestId("card")).toHaveClass("neutral");
  await act(async () => answer(passed("bbb", "together")));
  expect(line()).toBe("5 tests pass together with main");
  expect(document.querySelector(".ui-check.running")).toBeNull();
});

test("a pending line is said as not checked, not as not started", async () => {
  b.reviewerHeadline.mockResolvedValue({ tip: "7a43a7a9ff", committed: "7a43a7a9", uncommitted: false, lint: true, base: "main", unchecked: ["combined"],
    tests: { by: "assieme", state: "passed", passed: 5, total: 5, skipped: 0 } });
  await show();
  expect(screen.getByRole("button", { name: /^Not checked: ?Tested on its own branch only/ })).toBeInTheDocument();
});

test("one change is counted in the singular", async () => {
  await show({ ahead: 1 });
  expect(question()).toBe("1 change to review");
});

test("the facts are read again when a test run ends", async () => {
  const props = { team: "shop", role: "builder-2", at: "14:05", ahead: 2, tip: "7a43a7a9ff", summary: WORDS, preview: "", keys: null, onReview };
  const { rerender } = render(<FinishedCard {...props} />);
  await flush();
  rerender(<FinishedCard {...props} tested="c0ffee" />);
  await flush();
  expect(b.reviewerHeadline).toHaveBeenCalledTimes(2);
});

test("a check on main that ends while the card is open shows its result, without choosing the agent again", async () => {
  vi.useFakeTimers();
  try {
    const head = { tip: "7a43a7a9ff", committed: "7a43a7a9", uncommitted: false, lint: true, tests: null };
    b.reviewerHeadline.mockResolvedValue({ ...head, claim_check: { state: "pending", tests: ["t"], failing: 1 } });
    render(<FinishedCard team="shop" role="builder-2" at="14:20" ahead={1} tip="7a43a7a9ff" summary={null} preview="" onReview={vi.fn()} onMerged={vi.fn()} keys={null} />);
    await act(() => vi.advanceTimersByTimeAsync(0));
    expect(screen.getByRole("button", { name: "Checking on main…" })).toBeDisabled();
    b.reviewerHeadline.mockResolvedValue({ ...head, claim_check: { state: "matches", covers: true, tests: ["t"], failing: 1 } });
    await act(() => vi.advanceTimersByTimeAsync(5000));
    expect(screen.getByRole("button", { name: "Merge into main" })).toBeEnabled();
    const asked = b.reviewerHeadline.mock.calls.length;
    await act(() => vi.advanceTimersByTimeAsync(20000));
    expect(b.reviewerHeadline.mock.calls.length).toBe(asked); // the check has ended
  } finally {
    vi.useRealTimers();
  }
});

test("the claim check: Checking on main… while the tests run there, then Merge into main, or the agent is asked to fix it", async () => {
  const head = { tip: "7a43a7a9ff", committed: "7a43a7a9", uncommitted: false, lint: true, base: "main",
    tests: { by: "assieme" as const, state: "failed" as const, passed: 650, total: 651 } };
  b.reviewerHeadline.mockResolvedValue({ ...head, claim_check: { state: "pending", tests: ["test_retry_jitter"], failing: 1 } });
  const onMerged = vi.fn();
  await show({ onMerged });
  expect(line()).toBe("1 of 651 tests failed, checking on main");
  expect(screen.getByRole("button", { name: "Review changes" }).className).toContain("primary");
  expect(screen.getByRole("button", { name: "Checking on main…" })).toBeDisabled();
  expect(screen.queryByRole("button", { name: /^Merge/ })).toBeNull();
  document.body.innerHTML = "";

  b.reviewerHeadline.mockResolvedValue({ ...head, claim_check: { state: "matches", covers: true, tests: ["test_retry_jitter"], failing: 1 } });
  b.reviewMerge.mockResolvedValue({ role: "builder-2", base: "main", problem: null, undo: "u1" });
  await show({ onMerged });
  expect(line()).toBe("1 of 651 tests failed, on main too");
  fireEvent.click(screen.getByRole("button", { name: "Merge into main" }));
  await flush();
  expect(b.reviewMerge).toHaveBeenCalledWith("shop", "builder-2", "7a43a7a9ff", false);
  expect(onMerged).toHaveBeenCalledWith({ role: "builder-2", base: "main", problem: null, undo: "u1" });
  document.body.innerHTML = "";

  b.reviewerHeadline.mockResolvedValue({ ...head, claim_check: { state: "mismatch", same: true, tests: ["test_retry_jitter"], failing: 1 } });
  b.reviewAsk.mockResolvedValue({ restarted: false });
  b.reviewMerge.mockClear();
  await show({ onMerged });
  expect(line()).toBe("1 of 651 tests failed, but not on main");
  expect(screen.queryByRole("button", { name: /^Merge/ })).toBeNull(); // merging with failing tests stays in the review
  fireEvent.click(screen.getByRole("button", { name: "Ask builder-2 to fix it" }));
  await flush();
  expect(b.reviewAsk).toHaveBeenCalledWith("shop", "builder-2", "1 of 651 tests fail. Please fix this and commit.");
  expect(screen.getByRole("status").textContent).toBe("Sent to builder-2.");
  expect(b.reviewMerge).not.toHaveBeenCalled();
  expect(screen.getByRole("button", { name: "Ask builder-2 to fix it" })).toBeDisabled(); // once for a commit
  cleanup();
  b.reviewAsk.mockClear();
  b.reviewerHeadline.mockResolvedValue({ ...head, tests: { by: "assieme", state: "failed", passed: 650, total: 651, with: "main" },
    claim_check: { state: "mismatch", tests: ["test_retry_jitter"], failing: 1 } });
  await show({ onMerged });
  fireEvent.click(screen.getByRole("button", { name: "Ask builder-2 to fix it" }));
  await flush();
  expect(b.reviewAsk.mock.calls[0][2]).toContain("combined with the latest `main`"); // as the review says it
  cleanup();
  b.reviewAsk.mockRejectedValue("builder-2 could not start.");
  await show({ onMerged });
  fireEvent.click(screen.getByRole("button", { name: "Ask builder-2 to fix it" }));
  await flush();
  expect(screen.getByRole("alert").textContent).toBe("builder-2 could not start.");
});

test("a change with uncommitted edits has no Merge on the card, also when its claim matches", async () => {
  b.reviewerHeadline.mockResolvedValue({ tip: "7a43a7a9ff", committed: "7a43a7a9", uncommitted: true, lint: true, tests: null,
    claim_check: { state: "matches", covers: true, tests: ["test_retry_jitter"], failing: 1 } });
  await show({ onMerged: vi.fn() });
  expect(question()).toBe("2 changes to review · uncommitted edits");
  expect(screen.queryByRole("button", { name: /^Merge/ })).toBeNull();
});

test("a refusal on the card shows names in the code face, and git's own words under Details", async () => {
  b.reviewerHeadline.mockResolvedValue({ tip: "7a43a7a9ff", committed: "7a43a7a9", uncommitted: false, lint: true, tests: null,
    claim_check: { state: "matches", covers: true, tests: ["test_retry_jitter"], failing: 1 } });
  b.reviewMerge.mockRejectedValue("This merge changes `.env`.\n\nDetails:\nfatal: x");
  await show({ onMerged: vi.fn() });
  fireEvent.click(screen.getByRole("button", { name: "Merge into main" }));
  await flush();
  expect(screen.getByRole("alert").textContent).toBe("This merge changes .env. Details");
  expect(screen.getByRole("alert").querySelector("code")!.textContent).toBe(".env");
});

test("its Merge asks for the person's uncommitted edits first, and says so when their commit fails", async () => {
  b.reviewerHeadline.mockResolvedValue({ tip: "7a43a7a9ff", committed: "7a43a7a9", uncommitted: false, lint: true, tests: null,
    claim_check: { state: "matches", covers: true, tests: ["test_retry_jitter"], failing: 1 } });
  b.reviewFolderEdits.mockResolvedValue({ files: ["retry.py"], ignored: [], clashes: [] });
  b.reviewMerge.mockRejectedValue("Your edits could not be committed.\n\nDetails:\nruff: E501");
  const onMerged = vi.fn();
  await show({ onMerged });
  fireEvent.click(screen.getByRole("button", { name: "Merge into main" }));
  await flush();
  expect(screen.getByRole("dialog", { name: "Commit your edits before merging?" })).toBeInTheDocument();
  expect(screen.getByRole("dialog").textContent).toContain("Assieme can commit them for you, then merge"); // the card doesn't know the branch
  expect(b.reviewMerge).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Commit my edits and merge" }));
  await flush();
  expect(b.reviewMerge).toHaveBeenCalledWith("shop", "builder-2", "7a43a7a9ff", false, ["retry.py"]);
  expect(screen.getByRole("alert").textContent).toContain("Not merged: your edits could not be committed");
  expect(onMerged).not.toHaveBeenCalled();
});

const claimed = (claim: object, passed = 648) => ({ tip: "7a43a7a9ff", committed: "7a43a7a9", uncommitted: false, lint: true, base: "main",
  tests: { by: "assieme" as const, state: "failed" as const, passed, total: 651 }, claim_check: { state: "matches" as const, tests: ["test_x"], failing: 651 - passed, covers: false, ...claim } });

test("a claim that names only some of the failing tests partly matches: no Merge, and the agent is asked to fix the others", async () => {
  b.reviewerHeadline.mockResolvedValue(claimed({ others: 2, both: 1 }));
  b.reviewAsk.mockResolvedValue({ restarted: false });
  await show({ onMerged: vi.fn() });
  expect(line()).toBe("3 of 651 tests failed, 1 of them on main too");
  expect(document.querySelector(".finished-proof .ui-check")).toHaveClass("failed");
  expect(screen.queryByRole("button", { name: /^Merge/ })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Ask builder-2 to fix them" }));
  await flush();
  expect(b.reviewAsk).toHaveBeenCalledWith("shop", "builder-2", "3 of 651 tests fail. `test_x` also fails on main. Please fix the other 2 and commit.");
  expect(screen.getByRole("button", { name: "Ask builder-2 to fix them" })).toBeDisabled(); // once for a commit
});

test("one other failing test, beside two the agent named", async () => {
  b.reviewerHeadline.mockResolvedValue(claimed({ others: 1, both: 2, tests: ["test_x", "test_y"] }));
  b.reviewAsk.mockResolvedValue({ restarted: false });
  await show({ onMerged: vi.fn() });
  expect(line()).toBe("3 of 651 tests failed, 2 of them on main too");
  fireEvent.click(screen.getByRole("button", { name: "Ask builder-2 to fix it" }));
  await flush();
  expect(b.reviewAsk).toHaveBeenCalledWith("shop", "builder-2", "3 of 651 tests fail. `test_x` and `test_y` also fail on main. Please fix the other one and commit.");
});

test.each([["not proven", { others: null }], ["an older service", { covers: undefined }]])("a match that is %s has no Merge and no other count", async (_, claim) => {
  b.reviewerHeadline.mockResolvedValue(claimed(claim));
  await show({ onMerged: vi.fn() });
  expect(line()).toBe("3 of 651 tests failed");
  expect(screen.queryByRole("button", { name: /^(Merge|Ask)/ })).toBeNull();
  expect(screen.getByRole("button", { name: "Review changes" })).toBeEnabled();
});

test("the open commit sheet closes its key when the failing tests are no longer all main's", async () => {
  b.reviewerHeadline.mockResolvedValue(claimed({ covers: true, others: null }, 650));
  b.reviewFolderEdits.mockResolvedValue({ files: ["retry.py"], ignored: [], clashes: [] });
  const card = (tip: string) => <FinishedCard team="shop" role="builder-2" at="14:20" ahead={2} tip={tip} summary={null} preview="" onReview={vi.fn()} onMerged={vi.fn()} keys={null} />;
  const { rerender } = render(card("7a43a7a9ff"));
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "Merge into main" }));
  await flush();
  expect(screen.getByRole("button", { name: "Commit my edits and merge" })).toBeEnabled();
  b.reviewerHeadline.mockResolvedValue(claimed({ others: 2 }));
  rerender(card("8b"));
  await flush();
  expect(screen.getByRole("button", { name: "Commit my edits and merge" })).toBeDisabled();
});
