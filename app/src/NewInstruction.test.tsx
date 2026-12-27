import { fireEvent, render, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import type { TeamMap } from "./bridge";
import { listModel } from "./listModel";
import NewInstruction from "./NewInstruction";
import { MAP, pane, Q, starting, waitingFor } from "./test/fixtures/window";

const show = (over: Partial<TeamMap>, starts: ReturnType<typeof starting>[] = []) => {
  const map = MAP(over);
  const calls = { onMessage: vi.fn(), onNewTask: vi.fn(), onOtherApps: vi.fn() };
  render(<NewInstruction map={map} model={listModel(map, [], starts, {})} {...calls} />);
  return calls;
};
const open = () => fireEvent.click(screen.getByRole("button", { name: "+ New instruction" }));
const item = (name: RegExp) => screen.getByRole("menuitem", { name }) as HTMLButtonElement;
const rows = () => screen.getAllByRole("menuitem").map((x) => x.textContent!.replace(/\s+/g, " "));
const planner = (over = {}) => pane("planner", { kind: "planner", ...over });

test("without a planner the board task comes first, and each item says when to use it", () => {
  show({ panes: [pane("builder")] });
  open();
  expect(rows()).toEqual([
    "Add a Board task… For new work for one agent. In the notes, you can ask another agent to check it.",
    "Message an agent For a question, or a change to its current work. It goes straight to the agent’s terminal.",
    "Use Claude Code or Codex… For running the whole team from a Claude Code or Codex session you already use.",
  ]);
});

test("with a planner, asking it comes first and opens it", () => {
  const calls = show({ panes: [pane("builder"), planner()] });
  open();
  expect(rows()[0]).toBe("Ask planner For work that needs several agents. planner splits it up and hands it out.");
  fireEvent.click(item(/^Ask planner/));
  expect(calls.onMessage).toHaveBeenCalledWith("planner");
});

test("a planner that asks says so", () => {
  show({ panes: [planner({ state: "asking", fix: Q("Flag or main?") })] });
  open();
  expect(rows()[0]).toBe("Ask planner planner is waiting for your answer. This opens its question.Needs you");
});

test("a stopped planner is disabled and says why", () => {
  show({ panes: [planner({ state: "exited", live: false }), pane("builder")] });
  open();
  expect(item(/^Ask planner/).disabled).toBe(true);
  expect(rows()[0]).toBe("Ask planner Can’t get messages.");
});

test("a Board task and the other apps each open their own place", () => {
  const calls = show({ panes: [pane("builder")] });
  open();
  fireEvent.click(item(/^Add a Board task/));
  expect(calls.onNewTask).toHaveBeenCalledOnce();
  open();
  fireEvent.click(item(/^Use Claude Code or Codex/));
  expect(calls.onOtherApps).toHaveBeenCalledOnce();
});

test("Message an agent lists each agent with its state; a stopped one can't be chosen", () => {
  const calls = show({ panes: [planner({ state: "asking", fix: Q("Flag or main?") }), pane("builder-1"),
    pane("builder-2", { state: "idle" }), pane("tester", { state: "exited", live: false })] });
  open();
  fireEvent.click(item(/^Message an agent/));
  expect(rows().slice(3, 7)).toEqual([
    "planner Opens its question.Needs you", "builder-1Working", "builder-2Finished", "tester Can’t get messages.Stopped",
  ]);
  expect(item(/^tester/).disabled).toBe(true);
  fireEvent.click(item(/^builder-1/));
  expect(calls.onMessage).toHaveBeenCalledWith("builder-1");
  expect(screen.queryByRole("menu")).toBeNull();
});

test("an agent that isn't working in the Working list keeps that list's words", () => {
  show({ panes: [pane("lead"), pane("reviewer", { state: "idle" }), pane("builder", { state: "at-limit" })],
    nodes: [{ role: "reviewer", parent: "lead" }] as TeamMap["nodes"] });
  open();
  fireEvent.click(item(/^Message an agent/));
  expect(rows().slice(2, 5)).toEqual(["leadWorking", "reviewerWaiting for lead", "builderWaiting for a limit"]);
});

test.each([
  ["stopped", { stopped: true, panes: [pane("builder", { state: "exited", live: false })] }],
  ["unreachable", { unreachable: "The other Mac is asleep", panes: [pane("builder")] }],
  ["still starting", { panes: [] }],
] as [string, Partial<TeamMap>][])("the key can't be used while a team is %s", (_, over) => {
  show(over);
  expect(screen.getByRole("button", { name: "+ New instruction" })).toBeDisabled();
});

test("a found team has the key once Assieme runs it", () => {
  show({ found: true, run_by_assieme: true, panes: [pane("builder")] });
  expect(screen.getByRole("button", { name: "+ New instruction" })).toBeEnabled();
  document.body.innerHTML = "";
  show({ found: true, panes: [pane("builder")] });
  expect(screen.queryByRole("button", { name: "+ New instruction" })).toBeNull();
});

test("an agent with changes to review says so", () => {
  const map = MAP({ panes: [pane("builder-1"), pane("builder-2", { state: "idle" })] });
  render(<NewInstruction map={map} model={listModel(map, [waitingFor("builder-2", 2)], [], {})} onMessage={vi.fn()} onNewTask={vi.fn()} onOtherApps={vi.fn()} />);
  open();
  fireEvent.click(item(/^Message an agent/));
  expect(rows()).toContain("builder-2To review");
});
