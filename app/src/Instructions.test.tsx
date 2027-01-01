import { fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { expect, test, vi } from "vitest";
import type { AgentLines, Lines, RoleDraft } from "./bridge";
import Instructions, { forLines, writtenFor, type AlsoUse } from "./Instructions";
import { button } from "./test/helpers";

const OF: AgentLines = { lines: [{ id: "tests", title: "Tests are never weakened", text: "Never weaken a test. If one looks wrong, ask `planner` with message_agent." }, { id: "report", title: "A report when done", text: "Tell `planner` when done." }],
  words: [["{ask}", "ask `planner` with message_agent"], ["`{lead}`", "`planner`"]] };

/** The panel as its screens use it: they hold the lines and the brief. */
function show(first: Lines | null = null, asked: Parameters<typeof Instructions>[0]["asked"] = { lines: { builder: OF } }) {
  const now = { lines: first, brief: "Add the limit.", closed: vi.fn() };
  function Holder() {
    const [lines, setLines] = useState(first);
    const [brief, setBrief] = useState(now.brief);
    now.lines = lines;
    now.brief = brief;
    return <Instructions title="Instructions for builder" subtitle="It reads this." who="a Safe builder on Claude Code" name="builder" asked={asked}
      brief={brief} onBrief={setBrief} lines={lines} onLines={setLines} onClose={now.closed} />;
  }
  render(<Holder />);
  return now;
}
const line = (text: RegExp) => fireEvent.click(screen.getByRole("button", { name: text }));
const type = (label: string, value: string) => fireEvent.change(screen.getByLabelText(label), { target: { value } });

test("a line opens to its words, is changed in place, says so, and Assieme's line can be put back", () => {
  const now = show();
  screen.getByText("How it works");
  expect(screen.queryByLabelText("Line")).toBeNull(); // closed lines are titles
  line(/^A report when done/);
  expect(screen.getByRole("button", { name: /^A report when done/ })).toHaveAttribute("aria-expanded", "true");
  expect(screen.getByLabelText("Line")).toHaveValue("Tell `planner` when done.");
  type("Line", "Tell `planner` twice.");
  expect(now.lines).toEqual({ changed: { report: "Tell `{lead}` twice." }, added: [] });
  screen.getByText("Changed");
  expect(screen.getByRole("button", { name: /^A report when done Changed/ })).toHaveAccessibleDescription("Stays as you wrote it at every permission level");
  fireEvent.click(button("Put back Assieme’s line"));
  expect(now.lines).toEqual({ changed: {}, added: [] });
  expect(screen.queryByText("Changed")).toBeNull();
  const row = screen.getByRole("button", { name: /^A report when done/ });
  expect(row).toHaveAttribute("aria-expanded", "false");
  expect(document.activeElement).toBe(row);
});

test("a deleted line stays on screen, opens to its old words, and can be put back", () => {
  const now = show();
  line(/^Tests are never weakened/);
  fireEvent.click(button("Delete"));
  expect(now.lines?.changed).toEqual({ tests: "" });
  screen.getByText("Deleted");
  line(/^Tests are never weakened/);
  expect(screen.queryByLabelText("Line")).toBeNull();
  screen.getByText(/^Never weaken a test\./);
  expect(screen.queryByRole("button", { name: "Delete" })).toBeNull();
  fireEvent.keyDown(screen.getByRole("button", { name: /^Tests are never weakened/ }), { key: "Escape" });
  expect(now.closed).not.toHaveBeenCalled();
  expect(screen.queryByRole("button", { name: "Put back Assieme’s line" })).toBeNull(); // Escape closed the line, not the panel
  line(/^Tests are never weakened/);
  fireEvent.click(button("Put back Assieme’s line"));
  expect(now.lines?.changed).toEqual({});
});

test("a line emptied in its field keeps the field; the bin deletes a line with a space typed after it", () => {
  const now = show();
  line(/^A report when done/);
  type("Line", "");
  screen.getByText("Deleted");
  screen.getByLabelText("Line");
  type("Line", "Tell `planner` when done. ");
  fireEvent.click(button("Delete"));
  expect(now.lines?.changed).toEqual({ report: "" });
});

test("an added line is kept, Return ends it with the focus on its row, and one left empty goes", () => {
  const now = show();
  fireEvent.click(button("Add a line"));
  type("Your line", "Write commit messages in English.");
  fireEvent.keyDown(screen.getByLabelText("Your line"), { key: "Enter" });
  expect(now.lines?.added).toEqual(["Write commit messages in English."]);
  screen.getByText("Added");
  const row = () => screen.getByRole("button", { name: /^Write commit messages in English\./ });
  expect(document.activeElement).toBe(row());
  fireEvent.click(button("Add a line"));
  line(/^A report when done/);
  expect(now.lines?.added).toEqual(["Write commit messages in English."]);
  fireEvent.click(row());
  fireEvent.click(button("Delete"));
  expect(now.lines?.added).toEqual([]);
});

test("editing the second added line leaves the first as it is", () => {
  const now = show({ added: ["One", "Two"] });
  line(/^Two/);
  type("Your line", "Three");
  expect(now.lines?.added).toEqual(["One", "Three"]);
});

test("choosing the line below an added line that was left empty edits that line", () => {
  const now = show({ added: ["One", "Two"] });
  line(/^One/);
  type("Your line", "");
  line(/^Two/);
  expect(now.lines?.added).toEqual(["Two"]);
  expect(screen.getByLabelText("Your line")).toHaveValue("Two");
});

test("Escape leaves the line and not the panel; closing keeps the changes, without an empty line or an empty task", () => {
  const now = show();
  line(/^A report when done/);
  type("Line", "Tell it.");
  fireEvent.keyDown(screen.getByLabelText("Line"), { key: "Escape" });
  expect(now.closed).not.toHaveBeenCalled();
  line(/^Add the limit/);
  type("Its part of the task", "");
  expect(screen.getByRole("alert")).toHaveTextContent("Every agent needs instructions.");
  fireEvent.click(button("Add a line"));
  fireEvent.click(button("Close"));
  expect(now.closed).toHaveBeenCalled();
  expect(now.lines).toEqual({ changed: { report: "Tell it." }, added: [] });
  expect(now.brief).toBe("Add the limit.");
});

test("lines that could not be read say why, and the task can still be changed", () => {
  show(null, { error: "Assieme’s service is off." });
  expect(screen.getByRole("alert")).toHaveTextContent("Assieme’s service is off.");
  line(/^Add the limit/);
  screen.getByLabelText("Its part of the task");
});

test("whom the lines are for: the role, its level and its coding agent", () => {
  const r = (x: Partial<RoleDraft>): RoleDraft => ({ name: "a", agent: "claude", job: "", checkout: "branch", parent: null, brief: "", kind: "builder", ...x });
  expect(writtenFor(r({}))).toBe("Safe builder on Claude Code");
  expect(writtenFor(r({ level: "full", agent: "codex" }))).toBe("Builder with Full control on Codex");
  expect(writtenFor(r({ name: "p", kind: "planner", checkout: "read-only", level: "full" }))).toBe("Planner with Full control on Claude Code");
  expect(writtenFor(r({ kind: "reviewer", checkout: "read-only", agent: "codex" }))).toBe("Read-only reviewer on Codex");
  expect(writtenFor(r({ kind: null, level: "trusted" }))).toBe("Trusted agent on Claude Code");
});

const panel = (more: Partial<Parameters<typeof Instructions>[0]> = {}) => <Instructions title="Instructions for builder" who="Safe builder on Claude Code" name="builder"
  asked={{ lines: { builder: OF } }} lines={null} onLines={() => {}} onClose={() => {}} {...more} />;

test("the menu gives the lines to others while they differ", () => {
  const onUse = vi.fn(), saved = vi.fn();
  const also = (same: boolean): AlsoUse[] => [{ label: "builder-2", mono: true, same, onUse },
    { label: "New builders", detail: "In every team you start from now on", same, onUse: saved }];
  const { rerender } = render(panel({ also: also(true) }));
  expect(screen.queryByRole("button", { name: "Also use for" })).toBeNull(); // Assieme's lines, which the others have
  rerender(panel({ also: also(false) }));
  fireEvent.click(button("Also use for"));
  const other = screen.getByRole("menuitemradio", { name: "builder-2" });
  expect(other).toHaveAttribute("aria-checked", "false");
  fireEvent.click(other);
  expect(onUse).toHaveBeenCalled();
  screen.getByRole("menu"); // it stays open for the next one
  screen.getByRole("menuitemradio", { name: /^New builders In every team you start from now on/ });
  onUse.mockClear();
  rerender(panel({ also: also(true), lines: { added: ["x"] } })); // own lines: shown, with a check at those who have them
  fireEvent.click(screen.getByRole("menuitemradio", { name: "builder-2" }));
  expect(onUse).not.toHaveBeenCalled();
  expect(saved).not.toHaveBeenCalled();
});

test("a line without a title shows its words; the header says whom the lines are for unless it has its own subtitle", () => {
  const { rerender } = render(panel({ asked: { lines: { builder: { lines: [{ id: "x", text: "Keep it short." }], words: [] } } } }));
  screen.getByRole("button", { name: "Keep it short." });
  screen.getByText("Safe builder on Claude Code");
  screen.getByText("How they work"); // no task of its own: a role in Settings
  rerender(panel({ subtitle: "Running builders get a change at their next task.", links: <button type="button">Put back Assieme’s text</button> }));
  screen.getByText("Running builders get a change at their next task.");
  expect(screen.queryByText("Safe builder on Claude Code")).toBeNull();
  button("Put back Assieme’s text");
});

test("the lines of the others follow whom a report goes to, not each letter of it", () => {
  const asked = (text: string) => forLines([{ name: "builder", agent: "claude", brief: "x", lines: { changed: { "report-line": text, tests: "y" }, added: ["z"] } } as never])[0].lines;
  expect(asked("Send it to {reviewer} now.")).toEqual({ changed: { "report-line": "{reviewer}" }, added: [] });
  expect(asked("Send it to `reviewer` now.")).toEqual({ changed: { "report-line": "`reviewer`" }, added: [] });
  expect(asked("Tell the person.")).toEqual({ changed: { "report-line": "" }, added: [] });
  expect(forLines([{ name: "builder", agent: "claude", brief: "x", lines: { changed: { tests: "y" }, added: ["z"] } } as never])[0].lines).toBeUndefined();
});
