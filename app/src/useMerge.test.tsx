import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import { button, flush } from "./test/helpers";
import { clashText, MergeFailed, onLateRefusal, UndoClashSheet, undoneText, useMerge } from "./useMerge";

const onMerged = vi.fn();
const onAsked = vi.fn();
const onProblem = vi.fn();
const DONE = { role: "tester", base: "main", problem: null, undo: "u1" };

function Host({ role, base, force, off }: { role: string; base?: string; force?: boolean; off?: boolean }) {
  const m = useMerge({ team: "shop", role, base, off, onMerged, onAsked, onProblem });
  return <>
    <button type="button" disabled={m.busy} onClick={() => void m.merge("tip1", !!force)}>Start</button>
    {m.failed && <MergeFailed failed={m.failed} />}
    {m.sheet}
  </>;
}
const click = async (name: string) => {
  fireEvent.click(button(name));
  await flush();
};
const mergeWith = async (p: { role: string; base?: string; force?: boolean; off?: boolean }) => {
  render(<Host {...p} />);
  await click("Start");
};
const text = (node: React.ReactNode) => {
  const { container, unmount } = render(<div>{node}</div>);
  const out = container.textContent;
  unmount();
  return out;
};

beforeEach(() => {
  vi.resetAllMocks();
  b.reviewFolderEdits.mockResolvedValue({ files: [], ignored: [], clashes: [] });
  b.reviewMerge.mockResolvedValue(DONE);
  b.reviewMergeStep.mockResolvedValue(null);
});
afterEach(() => vi.useRealTimers());

test("the person's edits: the sheet lists the files, then one key commits and merges", async () => {
  b.reviewFolderEdits.mockResolvedValue({ files: ["retry.py", "config.py"], ignored: [], clashes: [] });
  await mergeWith({ role: "tester", base: "main" });
  const sheet = await screen.findByRole("dialog", { name: "Commit your edits before merging?" });
  expect(sheet.textContent).toContain("Your edits in retry.py and config.py aren’t saved to git yet. Assieme can commit them to main for you, then merge tester’s work. Your files stay as they are. You can undo both steps until");
  expect(b.reviewMerge).not.toHaveBeenCalled();
  await click("Commit my edits and merge");
  expect(b.reviewMerge).toHaveBeenCalledWith("shop", "tester", "tip1", false, ["retry.py", "config.py"]);
  expect(onMerged).toHaveBeenCalledWith(DONE);
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("while the edits are committed the sheet stays: Escape and Not now cannot hide a merge that is running", async () => {
  b.reviewFolderEdits.mockResolvedValue({ files: ["retry.py"], ignored: [], clashes: [] });
  let done = (_: typeof DONE) => {};
  b.reviewMerge.mockReturnValue(new Promise((ok) => { done = ok; }));
  await mergeWith({ role: "tester", base: "main" });
  await click("Commit my edits and merge");
  const sheet = screen.getByRole("dialog", { name: "Commit your edits before merging?" });
  fireEvent.keyDown(sheet, { key: "Escape" });
  expect(screen.getByRole("dialog")).toBeInTheDocument();
  expect(button("Not now")).toBeDisabled();
  expect(button("Commit my edits and merge")).toBeDisabled();
  done(DONE);
  await flush();
  expect(onMerged).toHaveBeenCalledWith(DONE);
  expect(screen.queryByRole("dialog")).toBeNull();
});

/** A merge that commits the person's edits and has not ended; `say` answers the next look at its step. */
async function committing(base: string | undefined, step: object | null) {
  b.reviewFolderEdits.mockResolvedValue({ files: ["retry.py", "config.py"], ignored: [], clashes: [] });
  let end = { ok: (_: typeof DONE) => {}, no: (_: string) => {} };
  b.reviewMerge.mockReturnValue(new Promise((ok, no) => { end = { ok, no }; }));
  b.reviewMergeStep.mockResolvedValue(step);
  await mergeWith({ role: "tester", base });
  await click("Commit my edits and merge");
  const say = async (next: object | null) => {
    b.reviewMergeStep.mockResolvedValue(next);
    await act(() => vi.advanceTimersByTimeAsync(1000));
  };
  return { say, ok: async () => { end.ok(DONE); await flush(); }, no: async (e: string) => { end.no(e); await flush(); } };
}
const rows = () => [...screen.getByRole("dialog").querySelectorAll(".ui-check")].map((r) => r.textContent);

test("a merge shows the project's checks, the commit and the merge while they run", async () => {
  vi.useFakeTimers();
  const m = await committing("main", { step: "checks", seconds: 59 });
  expect(b.reviewMergeStep).toHaveBeenCalledWith("shop", "tester");
  expect(screen.getByRole("dialog", { name: "Committing your edits" })).toBeInTheDocument();
  const later = ["Not started: Commit retry.py and config.py to main", "Not started: Merge tester’s work"];
  expect(rows()).toEqual(["In progress: Running your project’s own checks", ...later]);
  const said = screen.getByRole("status");
  expect(said.textContent).toBe("Running your project’s own checks");
  expect(button("Stop, don’t merge")).toHaveFocus();
  await m.say({ step: "checks", seconds: 125 });
  expect(rows()[0]).toBe("In progress: Running your project’s own checks · 2 min");
  expect(screen.getByRole("status")).toBe(said);
  expect(said.textContent).toBe("Running your project’s own checks"); // the minutes are not spoken
  await m.say({ step: "merge", seconds: 0 });
  expect(rows()).toEqual(["Done: Running your project’s own checks", "Done: Commit retry.py and config.py to main", "In progress: Merge tester’s work"]);
  expect(said.textContent).toBe("Merge tester’s work");
  expect(button("Stop, don’t merge")).toBeDisabled();
  expect(screen.getByRole("dialog")).toHaveFocus(); // the keyboard stays in the sheet
  await m.ok();
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(onMerged).toHaveBeenCalledWith(DONE);
  b.reviewMergeStep.mockClear();
  await act(() => vi.advanceTimersByTimeAsync(5000));
  expect(b.reviewMergeStep).not.toHaveBeenCalled();
});

test("a project without checks has no line for them, and a place that does not know the branch names none", async () => {
  vi.useFakeTimers();
  const m = await committing(undefined, { step: null, seconds: 0 }); // it waits for another merge
  expect(rows()).toEqual(["Not started: Commit retry.py and config.py", "Not started: Merge tester’s work"]);
  expect(button("Stop, don’t merge")).toBeEnabled();
  await m.say({ step: "commit", seconds: 0 });
  expect(rows()).toEqual(["In progress: Commit retry.py and config.py", "Not started: Merge tester’s work"]);
  expect(button("Stop, don’t merge")).toBeEnabled();
});

test("stopping the checks closes the sheet, with no card of a failure", async () => {
  vi.useFakeTimers();
  const m = await committing("main", { step: "checks", seconds: 5 });
  const stop = button("Stop, don’t merge");
  expect(fireEvent.keyDown(stop, { key: "Enter", repeat: true })).toBe(false); // a Return still held from the question
  expect(fireEvent.keyDown(stop, { key: "Enter" })).toBe(true);
  fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
  expect(b.reviewMergeStop).not.toHaveBeenCalled();
  b.reviewMergeStop.mockResolvedValue({ changed: [] });
  await click("Stop, don’t merge");
  expect(b.reviewMergeStop).toHaveBeenCalledWith("shop", "tester");
  expect(stop).toBeDisabled();
  await m.no("The merge was stopped before your edits were committed.");
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.queryByRole("alert")).toBeNull();
  expect(onProblem).not.toHaveBeenCalled();
  expect(onMerged).not.toHaveBeenCalled();
  expect(button("Start")).toBeEnabled();
});

test("a stop after a check changed files names them", async () => {
  vi.useFakeTimers();
  const m = await committing("main", { step: "checks", seconds: 5 });
  b.reviewMergeStop.mockResolvedValue({ changed: ["retry.py"] });
  await click("Stop, don’t merge");
  await m.no("The merge was stopped before your edits were committed. Changed: retry.py.");
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.getByRole("alert").textContent).toContain("Stopped: not merged");
  expect(screen.getByRole("alert").textContent).toContain("A check in your project changed retry.py. tester’s work is unchanged.");
  expect(onProblem).not.toHaveBeenCalled();
});

test("a stop that comes too late lets the merge go on, and one that failed can be tried again", async () => {
  vi.useFakeTimers();
  const m = await committing("main", { step: "checks", seconds: 5 });
  b.reviewMergeStop.mockRejectedValueOnce("Your project's checks have not ended yet. Try again in a moment.");
  await click("Stop, don’t merge");
  expect(screen.getByRole("alert").textContent).toBe("Your project's checks have not ended yet. Try again in a moment.");
  expect(button("Stop, don’t merge")).toBeEnabled();
  b.reviewMergeStop.mockRejectedValueOnce("Your edits are committed, so the merge goes on.");
  await click("Stop, don’t merge");
  expect(screen.queryByRole("alert")).toBeNull();
  expect(button("Stop, don’t merge")).toBeDisabled();
  expect(rows()[2]).toBe("In progress: Merge tester’s work");
  await m.ok();
  expect(onMerged).toHaveBeenCalledWith(DONE);
});

test("a merge stopped from elsewhere, and a commit that failed by itself, still say so", async () => {
  vi.useFakeTimers();
  const m = await committing("main", { step: "checks", seconds: 5 });
  await m.no("The merge was stopped before your edits were committed.");
  expect(onProblem).toHaveBeenCalledWith("The merge was stopped before your edits were committed.");
  document.body.innerHTML = "";
  const n = await committing("main", { step: "checks", seconds: 5 });
  await n.no("Your edits could not be committed.");
  expect(screen.getByRole("alert").textContent).toContain("A check in your project stopped the commit.");
});

test("a service without the new calls keeps the question's sheet, and is not asked again", async () => {
  vi.useFakeTimers();
  b.reviewFolderEdits.mockResolvedValue({ files: ["retry.py"], ignored: [], clashes: [] });
  b.reviewMerge.mockReturnValue(new Promise(() => {}));
  b.reviewMergeStep.mockRejectedValue("no method review.merge_step");
  await mergeWith({ role: "tester", base: "main" });
  await click("Commit my edits and merge");
  await act(() => vi.advanceTimersByTimeAsync(5000));
  expect(b.reviewMergeStep).toHaveBeenCalledTimes(1);
  expect(screen.getByRole("dialog", { name: "Commit your edits before merging?" })).toBeInTheDocument();
  expect(button("Commit my edits and merge")).toBeDisabled();
});

test("Escape closes the sheet, and no edit is committed", async () => {
  b.reviewFolderEdits.mockResolvedValue({ files: ["retry.py"], ignored: [], clashes: [] });
  await mergeWith({ role: "tester", base: "main" });
  fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(b.reviewMerge).not.toHaveBeenCalled();
});

test("the question starts on Not now, so an Enter that is held or pressed twice never commits the person's edits", async () => {
  b.reviewFolderEdits.mockResolvedValue({ files: ["retry.py"], ignored: [], clashes: [] });
  await mergeWith({ role: "tester", base: "main" });
  expect(button("Not now")).toHaveFocus();
  expect(fireEvent.keyDown(button("Not now"), { key: "Enter", repeat: true })).toBe(false); // the key still held from Merge does not answer it
  expect(fireEvent.keyDown(button("Not now"), { key: "Enter" })).toBe(true);
  b.reviewMerge.mockRejectedValueOnce("Your edits changed since. Look at the list again.");
  b.reviewFolderEdits.mockResolvedValue({ files: ["retry.py", "new.py"], ignored: [], clashes: [] });
  button("Commit my edits and merge").focus();
  await click("Commit my edits and merge");
  expect(screen.getByRole("dialog").textContent).toContain("Your edits changed, so the list is new.");
  expect(button("Not now")).toHaveFocus(); // a new list is a new question
});

test("the same lines: that question starts on Not now too", async () => {
  b.reviewFolderEdits.mockResolvedValue({ files: ["retry.py"], ignored: [], clashes: [{ file: "retry.py", lines: [[41, 48]] }] });
  await mergeWith({ role: "tester", base: "main" });
  expect(button("Not now")).toHaveFocus();
});

test("a merge that must wait while the question is open turns its key off", async () => {
  b.reviewFolderEdits.mockResolvedValue({ files: ["retry.py"], ignored: [], clashes: [] });
  await mergeWith({ role: "tester", base: "main", force: true, off: true });
  expect(button("Commit my edits and merge")).toBeDisabled();
  expect(button("Not now")).toBeEnabled();
});

test("a place that does not know the branch does not name one", async () => {
  b.reviewFolderEdits.mockResolvedValue({ files: ["retry.py"], ignored: [], clashes: [] });
  await mergeWith({ role: "tester" });
  expect(screen.getByRole("dialog").textContent).toContain("Assieme can commit them for you, then merge tester’s work.");
});

test("the same lines: neither step, and the agent can be asked", async () => {
  b.reviewFolderEdits.mockResolvedValue({ files: ["retry.py"], ignored: [], clashes: [{ file: "retry.py", lines: [[41, 48]] }] });
  b.reviewResolve.mockResolvedValue({ restarted: false });
  await mergeWith({ role: "tester", base: "main" });
  const sheet = await screen.findByRole("dialog", { name: "You and tester changed the same lines" });
  expect(sheet.textContent).toContain("Lines 41 to 48 in retry.py differ. Assieme can send tester your version, so it can fit its work around yours. Your edits stay as they are, and you merge when it is done.");
  await click("Ask tester to resolve it");
  expect(b.reviewResolve).toHaveBeenCalledWith("shop", "tester", true);
  expect(onAsked).toHaveBeenCalledWith({ restarted: false });
  expect(b.reviewMerge).not.toHaveBeenCalled();
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("no edits merges at once, and a service that can't list them is left to refuse", async () => {
  await mergeWith({ role: "tester", base: "main", force: true });
  expect(b.reviewMerge).toHaveBeenCalledWith("shop", "tester", "tip1", true);
  expect(screen.queryByRole("dialog")).toBeNull();
  b.reviewMerge.mockClear();
  b.reviewFolderEdits.mockRejectedValue(new Error("no method review.folder_edits"));
  await click("Start");
  expect(b.reviewMerge).toHaveBeenCalledWith("shop", "tester", "tip1", true);
});

test("edits that could not be read merge no work", async () => {
  b.reviewFolderEdits.mockRejectedValue("timed out");
  await mergeWith({ role: "tester", base: "main" });
  expect(b.reviewMerge).not.toHaveBeenCalled();
  expect(onProblem).toHaveBeenCalledWith("timed out");
  expect(button("Start")).toBeEnabled();
});

test("a file git ignores opens no sheet: the service's refusal shows, and no edit is listed to commit", async () => {
  b.reviewFolderEdits.mockResolvedValue({ files: [".env", "retry.py"], ignored: [".env"], clashes: [{ file: "retry.py", lines: [[1, 2]] }] });
  b.reviewMerge.mockRejectedValue(".env is in the way.");
  await mergeWith({ role: "tester", base: "main" });
  expect(b.reviewMerge).toHaveBeenCalledWith("shop", "tester", "tip1", false, []);
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(onProblem).toHaveBeenCalledWith(".env is in the way.");
});

test("edits that changed since open the sheet again with the new list", async () => {
  b.reviewFolderEdits.mockResolvedValueOnce({ files: ["retry.py"], ignored: [], clashes: [] })
    .mockResolvedValue({ files: ["retry.py", "config.py"], ignored: [], clashes: [] });
  b.reviewMerge.mockRejectedValueOnce("Your edits changed since.");
  await mergeWith({ role: "tester", base: "main" });
  expect(screen.queryByText("Your edits changed, so the list is new.")).toBeNull();
  await click("Commit my edits and merge");
  const sheet = screen.getByRole("dialog", { name: "Commit your edits before merging?" });
  expect(sheet.textContent).toContain("Your edits changed, so the list is new.Your edits in retry.py and config.py aren’t saved");
  expect(onProblem).not.toHaveBeenCalled();
  await click("Commit my edits and merge");
  expect(b.reviewMerge).toHaveBeenLastCalledWith("shop", "tester", "tip1", false, ["retry.py", "config.py"]);
});

test("a failed commit says why, with the check's own words behind a key", async () => {
  b.reviewFolderEdits.mockResolvedValue({ files: ["retry.py"], ignored: [], clashes: [] });
  const cases: [string, string][] = [
    ["Your edits could not be committed.\n\nDetails:\nruff: <b>2 problems</b>", "A check in your project stopped the commit. Your edits and tester’s work are unchanged."],
    ["Your edits could not be committed. Changed: retry.py.\n\nDetails:\nruff: <b>2 problems</b>", "A check in your project stopped the commit and changed retry.py. tester’s work is unchanged."],
    ["Your edits could not be committed. Changed: a.py, b.py.\n\nDetails:\nruff: <b>2 problems</b>", "A check in your project stopped the commit and changed a.py and b.py. tester’s work is unchanged."],
    ["Git could not commit your edits.\n\nDetails:\nruff: <b>2 problems</b>", "Git could not commit your edits. Your edits and tester’s work are unchanged."],
  ];
  for (const [refusal, said] of cases) {
    b.reviewMerge.mockRejectedValue(refusal);
    await mergeWith({ role: "tester", base: "main" });
    await click("Commit my edits and merge");
    const card = screen.getByRole("alert");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(card.textContent).toContain("Not merged: your edits could not be committed");
    expect(card.textContent).toContain(said);
    expect(card.textContent).not.toContain("2 problems");
    await click("Show the problems ›");
    expect(screen.getByText("ruff: <b>2 problems</b>")).toBeInTheDocument(); // text, never HTML
    document.body.innerHTML = "";
  }
  expect(onProblem).not.toHaveBeenCalled();
});

test("a failed commit the card has no true sentence for shows the service's own words", async () => {
  b.reviewFolderEdits.mockResolvedValue({ files: ["retry.py"], ignored: [], clashes: [] });
  for (const words of ["Git could not commit your edits. Still uncommitted: retry.py.", "Git could not commit your edits. Changed: retry.py."]) {
    b.reviewMerge.mockRejectedValue(words);
    await mergeWith({ role: "tester", base: "main" });
    await click("Commit my edits and merge");
    expect(screen.queryByRole("alert")).toBeNull();
    expect(onProblem).toHaveBeenLastCalledWith(words);
    document.body.innerHTML = "";
  }
});

test("Not now and Escape close either sheet without a call", async () => {
  for (const clashes of [[], [{ file: "retry.py", lines: [[41, 48]] }]]) {
    b.reviewFolderEdits.mockResolvedValue({ files: ["retry.py"], ignored: [], clashes });
    await mergeWith({ role: "tester", base: "main" });
    await click("Not now");
    expect(screen.queryByRole("dialog")).toBeNull();
    await click("Start");
    fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
    await flush();
    expect(screen.queryByRole("dialog")).toBeNull();
    document.body.innerHTML = "";
  }
  expect(b.reviewMerge).not.toHaveBeenCalled();
  expect(b.reviewResolve).not.toHaveBeenCalled();
});

test("clashText names lines and files", () => {
  expect(text(clashText([{ file: "retry.py", lines: [[41, 48]] }], "tester"))).toBe("Lines 41 to 48 in retry.py differ.");
  expect(text(clashText([{ file: "retry.py", lines: [[41, 48]] }, { file: "config.py", lines: [[7, 7]] }], "tester")))
    .toBe("Lines 41 to 48 in retry.py and line 7 in config.py differ.");
  expect(text(clashText([{ file: "config.py", lines: [[7, 7]] }], "tester"))).toBe("Line 7 in config.py differs.");
  expect(text(clashText([{ file: "logo.png", lines: [] }], "tester"))).toBe("Your version of logo.png differs from tester’s.");
});

test("an undo that meets newer edits: the lines, and the key that opens them", async () => {
  const onClose = vi.fn();
  b.reviewShowLine.mockResolvedValue({});
  render(<UndoClashSheet team="shop" role="tester" clashes={[{ file: "retry.py", lines: [[41, 48]] }]} onClose={onClose} />);
  const sheet = screen.getByRole("dialog", { name: "Not undone: your edits change the same lines" });
  expect(sheet.textContent).toContain("You edited lines 41 to 48 in retry.py after the merge, and they build on tester’s work. The merge and your edits are unchanged. Change those lines back, then undo again.");
  await click("Close");
  expect(onClose).toHaveBeenCalledTimes(1);
  await click("Show the lines");
  expect(b.reviewShowLine).toHaveBeenCalledWith("shop", "retry.py", 41);
});

test("undoneText names the edits an undo kept", () => {
  expect(undoneText("tester")).toBe("Undone. `tester`’s work is back, ready to review.");
  expect(undoneText("tester", ["retry.py"])).toBe("Undone. `tester`’s work is back, ready to review. Your edits in `retry.py` are kept.");
  expect(undoneText("tester", ["a", "b", "c", "d"])).toBe("Undone. `tester`’s work is back, ready to review. Your edits in 4 files are kept.");
});

test("a merge refused after its screen has gone is told to the window, without git's output", async () => {
  const told = vi.fn();
  const off = onLateRefusal(told);
  let no = (_: string) => {};
  b.reviewMerge.mockReturnValue(new Promise((_, bad) => { no = bad; }));
  const { unmount } = render(<Host role="tester" base="main" />);
  await click("Start");
  unmount();
  no("main has moved on since you opened this review.");
  await flush();
  expect(told).toHaveBeenCalledExactlyOnceWith("`tester` was not merged. main has moved on since you opened this review.");
  expect(onProblem).not.toHaveBeenCalledWith(expect.stringContaining("moved on"));
  off();
});

test("a merge the person stopped before leaving its screen isn't told to the window, unless a check changed files", async () => {
  const told = vi.fn();
  const off = onLateRefusal(told);
  for (const [end, times] of [["", 0], [" Changed: retry.py.", 1]] as const) {
    vi.useFakeTimers();
    const m = await committing("main", { step: "checks", seconds: 5 });
    b.reviewMergeStop.mockResolvedValue({ changed: [] });
    await click("Stop, don’t merge");
    cleanup();
    await m.no(`The merge was stopped before your edits were committed.${end}`);
    expect(told).toHaveBeenCalledTimes(times);
  }
  off();
});

test("edits or clashes found after the screen has gone: the window hears why there was no merge", async () => {
  const told = vi.fn();
  const off = onLateRefusal(told);
  for (const [found, why] of [
    [{ files: ["retry.py", "config.py"], ignored: [], clashes: [] }, "`tester` was not merged. Your edits in `retry.py` and `config.py` aren’t saved to git yet."],
    [{ files: ["retry.py"], ignored: [], clashes: [{ file: "retry.py", lines: [[41, 48]] }] }, "`tester` was not merged. You and `tester` changed the same lines."],
  ] as const) {
    let answer = (_: object) => {};
    b.reviewFolderEdits.mockReturnValue(new Promise((ok) => { answer = ok; }));
    const { unmount } = render(<Host role="tester" base="main" />);
    await click("Start");
    unmount();
    answer(found);
    await flush();
    expect(told).toHaveBeenLastCalledWith(why);
  }
  expect(b.reviewMerge).not.toHaveBeenCalled();
  off();
});
