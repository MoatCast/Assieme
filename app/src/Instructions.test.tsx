import { fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { expect, test, vi } from "vitest";
import type { AgentLines, Lines, RoleDraft } from "./bridge";
import Instructions, { forLines, GiveLines, writtenFor } from "./Instructions";
import { button } from "./test/helpers";

const OF: AgentLines = { lines: [{ id: "tests", text: "Never weaken a test. If one looks wrong, ask `planner` with message_agent." }, { id: "report", text: "Tell `planner` when done." }],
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

test("a line is changed in place, says so, and Assieme's line can be put back", () => {
  const now = show();
  screen.getByText("How it works, written by Assieme for a Safe builder on Claude Code");
  line(/^Tell planner/);
  type("Line", "Tell `planner` twice.");
  expect(now.lines).toEqual({ changed: { report: "Tell `{lead}` twice." }, added: [] });
  screen.getByText("Changed by you.");
  fireEvent.click(button("Put back Assieme’s line"));
  expect(now.lines).toEqual({ changed: {}, added: [] });
  screen.getByRole("button", { name: /^Tell planner when done/ });
});

test("a deleted line stays on screen, so it can be put back", () => {
  const now = show();
  line(/^Never weaken/);
  fireEvent.click(button("Delete"));
  expect(now.lines?.changed).toEqual({ tests: "" });
  screen.getByText("Deleted by you.");
  fireEvent.click(button("Put back Assieme’s line"));
  expect(now.lines?.changed).toEqual({});
});

test("an added line is kept, Return ends it with the focus on its text, and one left empty goes", () => {
  const now = show();
  fireEvent.click(button("Add a line"));
  type("Your line", "Write commit messages in English.");
  fireEvent.keyDown(screen.getByLabelText("Your line"), { key: "Enter" });
  expect(now.lines?.added).toEqual(["Write commit messages in English."]);
  expect(document.activeElement).toBe(button("Write commit messages in English."));
  fireEvent.click(button("Add a line"));
  line(/^Tell planner/);
  expect(now.lines?.added).toEqual(["Write commit messages in English."]);
  fireEvent.click(screen.getByRole("button", { name: "Write commit messages in English." }));
  fireEvent.click(button("Delete"));
  expect(now.lines?.added).toEqual([]);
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
  line(/^Tell planner/);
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
  const team = [{ name: "p", parent: null }, { name: "a", parent: "p" }];
  expect(writtenFor(r({}), team)).toBe("a Safe builder on Claude Code");
  expect(writtenFor(r({ level: "full", agent: "codex" }), team)).toBe("a builder with Full control on Codex");
  expect(writtenFor(r({ name: "p", kind: "planner", checkout: "read-only", level: "full" }), team)).toBe("a lead with Full control on Claude Code");
  expect(writtenFor(r({ kind: "reviewer", checkout: "read-only" }), team)).toBe("a read-only reviewer on Claude Code");
});

test("a link to give the lines to others is there only while they differ, and then says it was done", () => {
  const give = (lines: Lines | null, theirs: Lines | null) => <GiveLines lines={lines} theirs={theirs} label="Use for b too" given="Also used for b" onGive={() => {}} />;
  const { container, rerender } = render(give(null, { added: [] }));
  expect(container).toBeEmptyDOMElement();
  rerender(give({ added: ["x"] }, null));
  button("Use for b too");
  rerender(give({ added: ["x"] }, { added: ["x"], changed: {} }));
  screen.getByText("Also used for b");
});

test("the lines of the others follow whom a report goes to, not each letter of it", () => {
  const asked = (text: string) => forLines([{ name: "builder", agent: "claude", brief: "x", lines: { changed: { "report-line": text, tests: "y" }, added: ["z"] } } as never])[0].lines;
  expect(asked("Send it to {reviewer} now.")).toEqual({ changed: { "report-line": "{reviewer}" }, added: [] });
  expect(asked("Send it to `reviewer` now.")).toEqual({ changed: { "report-line": "`reviewer`" }, added: [] });
  expect(asked("Tell the person.")).toEqual({ changed: { "report-line": "" }, added: [] });
  expect(forLines([{ name: "builder", agent: "claude", brief: "x", lines: { changed: { tests: "y" }, added: ["z"] } } as never])[0].lines).toBeUndefined();
});
