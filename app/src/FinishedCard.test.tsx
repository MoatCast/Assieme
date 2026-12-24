import { act, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import FinishedCard, { cut, headlineText } from "./FinishedCard";
import { flush } from "./test/helpers";

const WORDS = "Moved the retry cap into config and added two tests for it. The one failing test was already failing on main. "
  + "It also renamed the helper so the call sites read better, and updated the docs.";
const onReview = vi.fn();
const show = async (over: Partial<Parameters<typeof FinishedCard>[0]> = {}) => {
  render(<FinishedCard team="shop" role="builder-2" at="14:05" ahead={2} tip="7a43a7a9ff" summary={WORDS} preview="" keys={null}
    onReview={onReview} {...over} />);
  await flush();
};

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

test("the card leads with the note's headline, then the words at two lines with More", async () => {
  await show();
  expect(screen.getByText("builder-2 finished at 14:05")).toBeInTheDocument();
  expect(document.querySelector(".finished-headline")!.textContent).toBe("Committed 7a43a7a9 · lint passed · 650 of 651 tests passed");
  expect(b.reviewerHeadline).toHaveBeenCalledWith("shop", "builder-2");
  const words = document.querySelector(".finished-words")!;
  expect(words.textContent).toBe("“Moved the retry cap into config and added two tests for it. The one failing test was already failing on main.” More");
  fireEvent.click(screen.getByRole("button", { name: "More" }));
  expect(words.textContent).toContain("updated the docs.");
  fireEvent.click(screen.getByRole("button", { name: "Review changes" }));
  expect(onReview).toHaveBeenCalled();
});

test("while the headline is read the card says so, in the same place", async () => {
  b.reviewerHeadline.mockReturnValue(new Promise(() => {}));
  await show();
  expect(document.querySelector(".finished-headline")!.textContent).toBe("Reading builder-2’s message…");
  expect(document.querySelector(".finished-words")).toBeTruthy();
});

test("an older brain without headlines keeps the agent's words alone", async () => {
  b.reviewerHeadline.mockRejectedValue(new Error("no method reviewer.headline"));
  await show({ summary: "Added backoff." });
  expect(document.querySelector(".card-big")!.textContent).toBe("Added backoff.");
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
  expect(screen.getByRole("button", { name: "3 builder-2 ‹ now" }).getAttribute("aria-current")).toBe("step");
  fireEvent.click(screen.getByRole("button", { name: "‹ Previous" }));
  expect(onSelect).toHaveBeenLastCalledWith("codex-1");
  fireEvent.click(screen.getByRole("button", { name: "Next ›" }));
  expect(onSelect).toHaveBeenLastCalledWith("builder-4");
  expect(screen.getByText(/^A suggestion from shared files only/)).toBeInTheDocument();
});

test("a run without counts reads tests pass or tests fail, and any other state is left out", () => {
  const text = (state: string) => {
    const { container, unmount } = render(<div>{headlineText({ tip: "t", committed: "7a43a7a9", uncommitted: false, lint: false,
      tests: { by: "agent", state: state as "passed", passed: null, total: null } })}</div>);
    const out = container.textContent;
    unmount();
    return out;
  };
  expect(text("passed")).toBe("Committed 7a43a7a9 · tests pass");
  expect(text("failed")).toBe("Committed 7a43a7a9 · tests fail");
  expect(text("running")).toBe("Committed 7a43a7a9");
});

test("a check on main that ends while the card is open shows its result, without choosing the agent again", async () => {
  vi.useFakeTimers();
  try {
    const head = { tip: "7a43a7a9ff", committed: "7a43a7a9", uncommitted: false, lint: true, tests: null };
    b.reviewerHeadline.mockResolvedValue({ ...head, claim_check: { state: "pending", tests: ["t"], failing: 1 } });
    render(<FinishedCard team="shop" role="builder-2" at="14:20" ahead={1} tip="7a43a7a9ff" summary={null} preview="" onReview={vi.fn()} onMerged={vi.fn()} keys={null} />);
    await act(() => vi.advanceTimersByTimeAsync(0));
    expect(screen.getByRole("button", { name: "Checking on main…" })).toBeDisabled();
    b.reviewerHeadline.mockResolvedValue({ ...head, claim_check: { state: "matches", tests: ["t"], failing: 1 } });
    await act(() => vi.advanceTimersByTimeAsync(5000));
    expect(screen.getByRole("button", { name: "Merge into main" })).toBeEnabled();
    const asked = b.reviewerHeadline.mock.calls.length;
    await act(() => vi.advanceTimersByTimeAsync(20000));
    expect(b.reviewerHeadline.mock.calls.length).toBe(asked); // the check has ended
  } finally {
    vi.useRealTimers();
  }
});

test("the claim check: Checking on main… while the tests run there, then Merge into main or Merge with the failing test", async () => {
  const head = { tip: "7a43a7a9ff", committed: "7a43a7a9", uncommitted: false, lint: true, tests: null };
  b.reviewerHeadline.mockResolvedValue({ ...head, claim_check: { state: "pending", tests: ["test_retry_jitter"], failing: 1 } });
  const onMerged = vi.fn();
  await show({ onMerged });
  expect(document.querySelector(".finished-claim")!.textContent).toBe("Not checked yet: “already failing on main”. Assieme is running test_retry_jitter on main.");
  expect(screen.getByRole("button", { name: "Review changes" }).className).toContain("primary");
  expect(screen.getByRole("button", { name: "Checking on main…" })).toBeDisabled();
  expect(screen.queryByRole("button", { name: /^Merge/ })).toBeNull();
  document.body.innerHTML = "";

  b.reviewerHeadline.mockResolvedValue({ ...head, claim_check: { state: "matches", tests: ["test_retry_jitter"], failing: 1 } });
  b.reviewMerge.mockResolvedValue({ role: "builder-2", base: "main", problem: null, undo: "u1" });
  await show({ onMerged });
  expect(document.querySelector(".finished-claim")!.textContent).toBe("Matches: the test fails on main too.");
  fireEvent.click(screen.getByRole("button", { name: "Merge into main" }));
  await flush();
  expect(b.reviewMerge).toHaveBeenCalledWith("shop", "builder-2", "7a43a7a9ff", false);
  expect(onMerged).toHaveBeenCalledWith({ role: "builder-2", base: "main", problem: null, undo: "u1" });
  document.body.innerHTML = "";

  b.reviewerHeadline.mockResolvedValue({ ...head, claim_check: { state: "mismatch", tests: ["test_retry_jitter"], failing: 1 } });
  await show({ onMerged });
  expect(document.querySelector(".finished-claim")!.textContent).toBe("Does not match: the test passes on main.");
  fireEvent.click(screen.getByRole("button", { name: "Merge with 1 failing test" }));
  await flush();
  expect(b.reviewMerge).toHaveBeenLastCalledWith("shop", "builder-2", "7a43a7a9ff", true);
});

test("its Merge asks for the person's uncommitted edits first, and says so when their commit fails", async () => {
  b.reviewerHeadline.mockResolvedValue({ tip: "7a43a7a9ff", committed: "7a43a7a9", uncommitted: false, lint: true, tests: null,
    claim_check: { state: "matches", tests: ["test_retry_jitter"], failing: 1 } });
  b.reviewFolderEdits.mockResolvedValue({ files: ["retry.py"], ignored: [], clashes: [] });
  b.reviewMerge.mockRejectedValue("Your edits could not be committed.\n\nDetails:\nruff: E501");
  const onMerged = vi.fn();
  await show({ onMerged });
  fireEvent.click(screen.getByRole("button", { name: "Merge into main" }));
  await flush();
  expect(screen.getByRole("dialog", { name: "Commit your edits before merging?" })).toBeInTheDocument();
  expect(b.reviewMerge).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Commit my edits and merge" }));
  await flush();
  expect(b.reviewMerge).toHaveBeenCalledWith("shop", "builder-2", "7a43a7a9ff", false, ["retry.py"]);
  expect(screen.getByRole("alert").textContent).toContain("Not merged: your edits could not be committed");
  expect(onMerged).not.toHaveBeenCalled();
});
