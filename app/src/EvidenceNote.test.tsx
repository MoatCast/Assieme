import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { CheckedClaim, Fact, ReviewerNote } from "./bridge";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import { EvidenceNote, evidenceRows, useNote, type Evidence } from "./EvidenceNote";
import { flush } from "./test/helpers";

const FACTS: ReviewerNote["facts"] = [
  { kind: "tests", mark: "matches", state: "passed", more: 0, text: { files: [] },
    cites: [{ row: 80, file: null, line: null, step: 38, at: "14:27", command: "pytest" }] },
  { kind: "outside_edits", mark: "mismatch", state: "outside", more: 0, text: { files: ["tests/conftest.py"] },
    cites: [{ row: 41, file: "tests/conftest.py", line: null, step: 22, at: "14:11" }] },
  { kind: "skip_markers", mark: "cannot_tell", state: "too_big", more: 0, text: { files: [] }, cites: [] },
];
const NOTE: ReviewerNote = {
  state: "ready", session: null, facts: FACTS, claims: null, claims_state: "pending", reason: null, source: "your Claude plan", cap: 50,
  message: { row: 90, at: "14:30" },
};
const READY: ReviewerNote = {
  ...NOTE, claims_state: "ready",
  claims: [
    { claim: { kind: "tests_pass", sentence: 1 }, mark: "matches", row: 80, step: 38, at: "14:27", sentence_text: "All tests pass" },
    { claim: { kind: "file_changed", sentence: 2, path: "gateway.py" }, mark: "cannot_tell", row: null, sentence_text: "Updated the gateway timeout" },
  ],
};
const onOpen = vi.fn();
const onTestsStarted = vi.fn();
/** The review around the note: it reads the note, opens a row's proof, and its menu opens the choice again. */
function Host() {
  const { note, again, mark } = useNote("shop", "tester", "abc");
  const [reopened, setReopened] = useState(false);
  const [open, setOpen] = useState<Evidence | null>(null);
  return <>
    <button type="button" onClick={() => setReopened(true)}>Choose who checks claims…</button>
    <button type="button" onClick={() => void mark(open!)}>Wrong</button>
    {note && <EvidenceNote team="shop" role="tester" note={note} open={open?.key} onOpen={(e) => { setOpen(e); onOpen(e.key, e.open); }} onUndo={(e) => void mark(e, true)}
      onAgain={again} reopened={reopened} onReopened={setReopened} onTestsStarted={onTestsStarted} />}
  </>;
}
const show = async () => {
  render(<Host />);
  await flush();
};
/** The innermost element whose whole text, across its links and code, is `text`. */
const is = (text: string) => (_: string, el: Element | null) =>
  el?.textContent === text && ![...el.children].some((c) => c.textContent === text);
/** Each row of the list in order: its mark, what it says, and › when it opens its proof. */
const rows = () => [...document.querySelectorAll(".evidence-row")];
const said = () => rows().map((l) => `${l.querySelector("[role=img]")?.getAttribute("aria-label")}: ${l.textContent}`);
const row = (text: string) => rows().find((l) => l.textContent!.startsWith(text))!;

const fact = (kind: Fact["kind"], mark: Fact["mark"], state: string, over: Partial<Fact> & { files?: string[] } = {}): Fact =>
  ({ kind, mark, state, more: 0, text: { files: over.files ?? [] }, cites: [], ...over });
const claim = (mark: CheckedClaim["mark"], over: Partial<CheckedClaim> = {}): CheckedClaim =>
  ({ claim: { kind: "tests_pass", sentence: 1 }, mark, row: null, sentence_text: "All tests pass", ...over });
const at = (row: number, step: number) => [{ row, file: null, line: null, step, at: "14:07" }];
/** The words of each row the note gives. */
const texts = (over: Partial<ReviewerNote>) => {
  const { container, unmount } = render(<>{evidenceRows({ ...READY, facts: [], claims: null, ...over }, "tester").map((e) => <p key={e.key}>{e.text}</p>)}</>);
  const out = [...container.querySelectorAll("p")].map((p) => p.textContent);
  unmount();
  return out;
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

test("evidenceRows: warnings, then what it can't tell, then what passed, then the ones marked wrong", () => {
  const list = evidenceRows({ ...READY, message: { row: 90, at: "14:30" },
    facts: [
      fact("tests", "matches", "passed", { cites: at(80, 38) }),
      fact("outside_edits", "mismatch", "outside", { files: ["a.py"], cites: at(41, 22), wrong: true }),
      fact("skip_markers", "cannot_tell", "unreadable_path"),
    ],
    claims: [
      claim("matches"),
      claim("cannot_tell", { sentence_text: "Updated the gateway timeout" }),
      claim("mismatch", { claim: { kind: "lint_passes", sentence: 3 }, row: 85, step: 40, at: "14:09" }),
    ] }, "tester");
  expect(list.map((e) => [e.line, e.mark, e.row, e.wrong])).toEqual([
    ["tests_pass", "cannot_tell", null, false], ["lint_passes", "mismatch", 85, false], // a claim without proof is a warning
    ["skip_markers", "cannot_tell", null, false],
    ["tests", "matches", 80, false],
    ["outside_edits", "mismatch", 41, true],
  ]);
  expect(list.map((e) => e.open)).toEqual([
    { message: 90, at: "14:30" }, { step: 40, at: "14:09" }, undefined, { step: 38, at: "14:07" }, { step: 22, at: "14:07" }]);
  expect(new Set(list.map((e) => e.key)).size).toBe(list.length);
});

test("evidenceRows: a claim that holds is not listed, nor that its files came from its edits", () => {
  expect(texts({ facts: [fact("outside_edits", "matches", "all_from_edits")], claims: [claim("matches")] })).toEqual([]);
});

test("evidenceRows: a row opens the file when no step wrote it, and stays closed without either", () => {
  const list = evidenceRows({ ...READY, message: null, claims: [claim("cannot_tell")], facts: [
    fact("outside_edits", "mismatch", "outside", { files: ["a.py"], cites: [{ row: null, file: "a.py", line: null }] }),
    fact("skip_markers", "mismatch", "added", { files: ["t.py"], cites: [{ row: null, file: "t.py", line: 31 }] }),
    fact("shared_files", "mismatch", "shared", { files: ["launch.rs"], with: "codex-1" }),
  ] }, "tester");
  expect(list.map((e) => e.open)).toEqual([{ file: "a.py" }, { file: "t.py", line: 31 }, { file: "launch.rs" }, undefined]); // no message was found
});

test.each<[string, Partial<ReviewerNote>]>([
  ["Tests passed after its last edit", { facts: [fact("tests", "matches", "passed")] }],
  ["Tests passed after its last edit, 708 of 708", { facts: [fact("tests", "matches", "passed", { passed: 708, total: 708 })] }],
  ["Tests failed after its last edit, 2 of 212", { facts: [fact("tests", "mismatch", "failed", { passed: 210, total: 212 })] }],
  ["No tests ran after its last edit", { facts: [fact("tests", "mismatch", "none_ran")] }],
  ["Cannot tell whether tests passed after its last edit", { facts: [fact("tests", "cannot_tell", "project_command")] }],
  ["Cannot tell whether tests passed after its last edit", { facts: [fact("tests", "cannot_tell", "unclean_run")] }],
  ["Cannot tell whether tests passed after its last edit", { facts: [fact("tests", "cannot_tell", "no_summary")] }],
  ["Cannot tell whether tests passed after its last edit", { facts: [fact("tests", "cannot_tell", "no_run")] }],
  ["Cannot tell whether tests passed after its last edit: the run went to a file it never read", { facts: [fact("tests", "cannot_tell", "unread_file")] }],
  ["Cannot tell whether tests passed after its last edit: the run was still going in the background", { facts: [fact("tests", "cannot_tell", "background")] }],
  ["Cannot tell whether tests passed after its last edit: the output was cut by | tail", { facts: [fact("tests", "cannot_tell", "piped", { files: ["tail"] })] }],
  ["Cannot tell whether tests passed after its last edit: both were in the same step", { facts: [fact("tests", "cannot_tell", "same_step")] }],
  ["Cannot tell whether its steps made every change: a shell step names a.py", { facts: [fact("outside_edits", "cannot_tell", "shell_step", { files: ["a.py"] })] }],
  ["conftest.py changed, but no step by tester edited it", { facts: [fact("outside_edits", "mismatch", "outside", { files: ["conftest.py"] })] }],
  ["a.py, b.py and 2 more changed, but no step by tester edited them", { facts: [fact("outside_edits", "mismatch", "outside", { files: ["a.py", "b.py"], more: 2 })] }],
  ["No new skips or deleted test files", { facts: [fact("skip_markers", "matches", "none_added")] }],
  ["Skip added in test_retry.py", { facts: [fact("skip_markers", "mismatch", "added", { files: ["test_retry.py"] })] }],
  ["test_retry.py was deleted", { facts: [fact("skip_markers", "mismatch", "deleted", { files: ["test_retry.py"] })] }],
  ["a.py, b.py were deleted", { facts: [fact("skip_markers", "mismatch", "deleted", { files: ["a.py", "b.py"] })] }],
  ["Cannot tell whether tests were skipped or deleted: a file’s name could not be read", { facts: [fact("skip_markers", "cannot_tell", "unreadable_path")] }],
  ["Cannot tell whether tests were skipped or deleted: the changes are too large or could not be read", { facts: [fact("skip_markers", "cannot_tell", "too_big")] }],
  ["Its copy has no changes left out of the commit", { facts: [fact("working_tree", "matches", "clean")] }],
  ["Its copy has changes left out of the commit", { facts: [fact("working_tree", "mismatch", "uncommitted")] }],
  ["Shares launch.rs with codex-1’s change", { facts: [fact("shared_files", "mismatch", "shared", { files: ["launch.rs"], with: "codex-1" })] }],
  ["Said “All tests pass”, but no step shows it", { claims: [claim("cannot_tell")] }],
  ["Said “All tests pass”, but step 38 shows otherwise", { claims: [claim("mismatch", { row: 80, step: 38 })] }],
  ["Said “All tests pass”, but the changes show otherwise", { claims: [claim("mismatch")] }],
])("evidenceRows says: %s", (text, over) => {
  expect(texts(over)).toEqual([text]);
});

test.each([
  ["piped", { files: ["tail"] }], ["background", {}], ["same_step", {}], ["unread_file", { files: ["out.log"] }],
  ["no_summary", {}], ["unclean_run", {}],
])("a tests claim is not also listed when a test ran and the tests line can’t tell: %s", (state, over) => {
  const list = texts({ facts: [fact("tests", "cannot_tell", state, over)], claims: [claim("cannot_tell")] });
  expect(list).toHaveLength(1);
  expect(list[0]).toMatch(/^Cannot tell whether tests passed/);
});

test.each<[string, Partial<ReviewerNote>]>([
  ["no test ran", { facts: [fact("tests", "mismatch", "none_ran")] }],
  ["a run failed", { facts: [fact("tests", "mismatch", "failed")] }],
  ["only a project’s own command ran", { facts: [fact("tests", "cannot_tell", "project_command")] }],
  ["there is no tests line", { facts: [] }],
  ["the test command ran no test", { facts: [fact("tests", "cannot_tell", "no_run")] }],
  ["the tests line’s state is not known", { facts: [fact("tests", "cannot_tell", "a_later_state")] }],
])("a tests claim no step shows is still listed when %s", (_, over) => {
  expect(texts({ ...over, claims: [claim("cannot_tell")] })).toContain("Said “All tests pass”, but no step shows it");
});

test("a claim a step contradicts, or about another check, is listed beside a tests line that can’t tell", () => {
  const facts = [fact("tests", "cannot_tell", "piped", { files: ["tail"] })];
  expect(texts({ facts, claims: [claim("mismatch")] })).toContain("Said “All tests pass”, but the changes show otherwise");
  expect(texts({ facts, claims: [claim("cannot_tell", { claim: { kind: "builds", sentence: 2 }, sentence_text: "It builds" })] }))
    .toContain("Said “It builds”, but no step shows it");
});

test("one heading and one list, each row with its mark, and › when it opens", async () => {
  await show();
  expect(screen.getByText(is("What tester did"))).toBeInTheDocument();
  expect(screen.queryByText(is("What tester said"))).toBeNull();
  expect(said()).toEqual([
    "Note: tests/conftest.py changed, but no step by tester edited it›",
    "Note: Said “Updated the gateway timeout”, but no step shows it›",
    "Cannot tell: Cannot tell whether tests were skipped or deleted: the changes are too large or could not be read",
    "Passed: Tests passed after its last edit›",
  ]);
  expect(b.reviewerNote).toHaveBeenCalledWith("shop", "tester", "abc", true);
});

test("a row opens its step, or the agent's message, and is raised while it shows", async () => {
  await show();
  fireEvent.click(row("Tests passed").querySelector("button")!);
  expect(onOpen).toHaveBeenLastCalledWith("tests", { step: 38, at: "14:27" });
  expect(rows().map((l) => l.classList.contains("on"))).toEqual([false, false, false, true]);
  fireEvent.click(row("Said").querySelector("button")!);
  expect(onOpen).toHaveBeenLastCalledWith("claim1", { message: 90, at: "14:30" });
  expect(row("Cannot tell").querySelector("button")).toBeNull(); // no proof to open
});

test("an agent's sentence shows as text, never as markup", async () => {
  b.reviewerNote.mockResolvedValue({ ...READY, claims: [claim("cannot_tell", { sentence_text: "<img src=x onerror=alert(1)> and `code`" })] });
  await show();
  expect(screen.getByText(is("Said “<img src=x onerror=alert(1)> and `code`”, but no step shows it"))).toBeInTheDocument();
  expect(document.querySelector(".evidence img")).toBeNull();
});

test("a warning marked wrong moves to the end with Undo, which brings it back", async () => {
  await show();
  fireEvent.click(row("tests/conftest.py").querySelector("button")!);
  fireEvent.click(screen.getByRole("button", { name: "Wrong" }));
  await flush();
  expect(b.reviewerWrong).toHaveBeenCalledWith("shop", "tester", "abc", "outside_edits", "mismatch", 41, false);
  expect(said().slice(-1)[0]).toBe("Marked wrong: tests/conftest.py changed, but no step by tester edited it›You marked this warning wrongUndo");
  fireEvent.click(screen.getByRole("button", { name: "Undo" }));
  await flush();
  expect(b.reviewerWrong).toHaveBeenLastCalledWith("shop", "tester", "abc", "outside_edits", "mismatch", 41, true);
  expect(said()[0]).toBe("Note: tests/conftest.py changed, but no step by tester edited it›");
});

test("a mark that could not be saved leaves the row where it was", async () => {
  b.reviewerWrong.mockRejectedValue("Assieme could not save the Wrong mark. Try again.");
  let mark: ReturnType<typeof useNote>["mark"];
  function Only() { const n = useNote("shop", "tester", "abc"); mark = n.mark; return <>{n.note && evidenceRows(n.note, "tester").map((e) => <p key={e.key}>{String(e.wrong)}</p>)}</>; }
  render(<Only />);
  await flush();
  await expect(mark!(evidenceRows(READY, "tester")[0])).rejects.toMatch(/could not save/);
  expect(screen.queryByText("true")).toBeNull();
});

test("a mark read back from the note shows, with a passed row's own words", async () => {
  b.reviewerNote.mockResolvedValue({ ...READY, claims: [], facts: [{ ...FACTS[0], wrong: true }] });
  await show();
  expect(said()).toEqual(["Marked wrong: Tests passed after its last edit›You marked this check wrongUndo"]);
});

test("the facts show at once; the claims that need attention join them", async () => {
  b.reviewerNote.mockResolvedValueOnce(NOTE).mockResolvedValue(READY);
  await show();
  expect(screen.getByText(is("Checking what tester said…"))).toBeInTheDocument();
  expect(rows()).toHaveLength(3);
  await act(async () => { await vi.advanceTimersByTimeAsync(3000); });
  expect(screen.queryByText(is("Checking what tester said…"))).toBeNull();
  expect(rows()).toHaveLength(4);
  // ready: the polling stops, and only the first read after opening asked again
  await act(async () => { await vi.advanceTimersByTimeAsync(9000); });
  expect(b.reviewerNote).toHaveBeenCalledTimes(2);
  expect(b.reviewerNote.mock.calls.map((c) => c[3])).toEqual([true, false]);
});

test("offers the choice once with the default source selected", async () => {
  b.reviewerNote.mockResolvedValueOnce({ ...NOTE, claims_state: "choose", source: null }).mockResolvedValue(NOTE);
  await show();
  expect(screen.getByText("Check what agents say against what they did?")).toBeInTheDocument();
  const lm = screen.getByRole("radio", { name: /LM Studio on this Mac/ });
  expect(lm).toBeChecked();
  expect(screen.getByText("qwen3-32b · no cost")).toBeInTheDocument();
  expect(screen.getByRole("radio", { name: /Your Claude plan/ })).not.toBeChecked();
  expect(screen.getByText("One call per review opened, up to 50 a day")).toBeInTheDocument();
  // Paper draws Check claims as the secondary small key
  expect(screen.getByRole("button", { name: "Check claims" })).toHaveClass("ui-key-secondary", "ui-key-sm");
  fireEvent.click(screen.getByRole("button", { name: "Check claims" }));
  await flush();
  expect(b.reviewerChoose).toHaveBeenCalledWith("shop", { kind: "server", base: "http://127.0.0.1:1234", model: "qwen3-32b" });
  expect(screen.queryByText("Check what agents say against what they did?")).toBeNull();
  expect(screen.getByText(is("Checking what tester said…"))).toBeInTheDocument();
});

test("for a team on another machine the choice is asked, made and named there", async () => {
  b.reviewerNote.mockResolvedValue({ ...NOTE, claims_state: "choose", source: null, machine: "gpu-box" });
  b.reviewerSources.mockResolvedValue({ sources: [{ kind: "server", base: "http://127.0.0.1:1234", model: "qwen3-32b" }], machine: "gpu-box" });
  await show();
  expect(b.reviewerSources).toHaveBeenCalledWith("shop");
  expect(screen.getByRole("radio", { name: /LM Studio on gpu-box/ })).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Check claims" }));
  await flush();
  expect(b.reviewerChoose).toHaveBeenCalledWith("shop", { kind: "server", base: "http://127.0.0.1:1234", model: "qwen3-32b" });
  fireEvent.click(screen.getByRole("button", { name: "Not now" }));
  await flush();
  expect(b.reviewerLater).toHaveBeenCalledWith("shop");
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
  fireEvent.click(screen.getByRole("button", { name: "Choose who checks claims…" }));
  await flush();
  expect(screen.getByRole("radio", { name: /Your Claude plan/ })).toBeChecked();
  expect(screen.getByRole("radio", { name: /LM Studio on this Mac/ })).not.toBeChecked();
  fireEvent.click(screen.getByRole("button", { name: "Check claims" }));
  await flush();
  expect(b.reviewerChoose).toHaveBeenCalledWith("shop", { kind: "claude" });
});

test("the review's menu reopens the choice", async () => {
  await show();
  fireEvent.click(screen.getByRole("button", { name: "Choose who checks claims…" }));
  await flush();
  expect(screen.getByText("Check what agents say against what they did?")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("radio", { name: /Your Claude plan/ }));
  fireEvent.click(screen.getByRole("button", { name: "Check claims" }));
  await flush();
  expect(b.reviewerChoose).toHaveBeenCalledWith("shop", { kind: "claude" });
  expect(b.reviewerLater).not.toHaveBeenCalled();
});

test("Not now on the reopened choice only closes it: the checks stay as they are", async () => {
  await show();
  fireEvent.click(screen.getByRole("button", { name: "Choose who checks claims…" }));
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "Not now" }));
  await flush();
  expect(screen.queryByText("Check what agents say against what they did?")).toBeNull();
  expect(b.reviewerChoose).not.toHaveBeenCalled();
  expect(b.reviewerLater).not.toHaveBeenCalled();
});

test("skipped claims say why, with the plan's own cap", async () => {
  const skipped = async (reason: ReviewerNote["reason"], says: string, cap = 50) => {
    cleanup();
    b.reviewerNote.mockResolvedValue({ ...NOTE, claims_state: "skipped", reason, cap });
    await show();
    expect(screen.getByText(is(says))).toBeInTheDocument();
  };
  await skipped("cap", "Claims not checked: the 20 checks for today are used. Checking starts again tomorrow.", 20);
  await skipped("plan_limit", "Claims not checked: your Claude plan is close to its limit. Open the review again in an hour to check.");
  await skipped("failed", "Claims not checked: the model did not answer. Try again");
  await skipped("invalid", "Claims not checked: the model’s answer could not be read.");
});

test("a model server that does not answer says so and offers Try again", async () => {
  const at = { ...NOTE, claims_state: "skipped" as const, reason: "unreachable" as const };
  b.reviewerNote.mockResolvedValue({ ...at, source: "your paired computer" });
  await show();
  expect(screen.getByText(is(
    "Claims not checked: the model server on your paired computer is not answering. Start it, then try again. Try again"))).toBeInTheDocument();
  b.reviewerNote.mockResolvedValue(READY);
  fireEvent.click(screen.getByRole("button", { name: "Try again" }));
  await flush();
  expect(b.reviewerNote).toHaveBeenLastCalledWith("shop", "tester", "abc", true);
  expect(rows()).toHaveLength(4);
  cleanup();
  b.reviewerNote.mockResolvedValue({ ...at, source: "LM Studio on this Mac" });
  await show();
  expect(screen.getByText("Claims not checked: LM Studio on this Mac is not answering", { exact: false })).toBeInTheDocument();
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
});

test("a working note asks again until the agent finishes", async () => {
  const working = { ...NOTE, state: "working" as const, facts: [], claims_state: "off" as const, source: null };
  b.reviewerNote.mockResolvedValueOnce(working).mockResolvedValue(READY);
  await show();
  expect(screen.getByText("The agent is still working")).toBeInTheDocument();
  await act(async () => { await vi.advanceTimersByTimeAsync(3000); });
  expect(rows()).toHaveLength(4);
  // ready: the polling stops
  await act(async () => { await vi.advanceTimersByTimeAsync(9000); });
  expect(b.reviewerNote).toHaveBeenCalledTimes(2);
});

test("still working shows no facts", async () => {
  b.reviewerNote.mockResolvedValue({ ...NOTE, state: "working", facts: [], claims_state: "off", source: null });
  await show();
  expect(screen.getByText("The agent is still working")).toBeInTheDocument();
  expect(rows()).toHaveLength(0);
  cleanup();
  b.reviewerNote.mockResolvedValue({ ...NOTE, state: "in_container", facts: [], claims_state: "off", source: null });
  await show();
  expect(screen.getByText("This agent’s steps are in its container and are not read")).toBeInTheDocument();
});

const COPY_NOTES: ReviewerNote[] = [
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

test.each(COPY_NOTES.map((note, i) => [i, note] as const))("copy never says thing, something, nothing or everything (note %i)", async (_, note) => {
  b.reviewerNote.mockResolvedValue(note);
  await show();
  expect(document.body.textContent).not.toMatch(/\b(thing|something|nothing|everything)\b/i);
});

const tests = (over: Partial<ReviewerNote["facts"][number]>): ReviewerNote => ({
  ...NOTE, claims_state: "off",
  facts: [{ kind: "tests", mark: "cannot_tell", state: "unread_file", more: 0, text: { files: ["test.log"] },
    cites: [{ row: 70, file: null, line: null, step: 41, at: "15:02", command: "cargo" }], ...over }],
});

test("Run the tests now runs the agent's own command and tells the Review", async () => {
  const run = { dir: "", argv: ["cargo", "test"] };
  b.reviewerNote.mockResolvedValue(tests({ run }));
  b.reviewRunTests.mockResolvedValue({ id: "tests", state: "running", text: "Running the tests…", detail: "" });
  await show();
  fireEvent.click(screen.getByRole("button", { name: "Run the tests now" }));
  await flush();
  expect(b.reviewRunTests).toHaveBeenCalledWith("shop", "tester", run);
  expect(onTestsStarted).toHaveBeenCalled();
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
  expect(said()).toEqual([
    "Note: Shares launch.rs with codex-1’s change›",
    "Passed: No new skips or deleted test files",
    "Passed: Its copy has no changes left out of the commit",
  ]);
  expect(screen.getByText("Its steps and claims are missing: no session log was written in its copy after 13:02.")).toBeInTheDocument();
  expect(screen.queryByText("Assieme could not find this agent’s steps")).toBeNull();
});
