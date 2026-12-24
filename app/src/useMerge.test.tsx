import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import { button, flush } from "./test/helpers";
import { clashText, MergeFailed, UndoClashSheet, undoneText, useMerge } from "./useMerge";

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
});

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
