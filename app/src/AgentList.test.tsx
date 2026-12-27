import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import AgentList, { type Selection } from "./AgentList";
import type { TeamMap } from "./bridge";
import { listModel } from "./listModel";
import { FOUR } from "./test/fixtures/findings";
import { MAP, Q, fixRow, pane, waitingFor } from "./test/fixtures/window";


const VIEWS = { overview: "2 fixed today", terminals: "6 running", board: "5 open tasks", activity: "Last at 14:22", findings: "3 open" };
const MODEL = listModel(MAP({
  panes: [pane("planner", { state: "asking", since_s: 720, fix: Q("Flag or main?") }), pane("builder-3", { state: "stuck" }),
    pane("builder-1", { detail: "Editing retry.py" }), pane("tester", { state: "waiting" })],
  done: [fixRow("builder-3", "checking", "14:22")], fixes_today: { fixed: 2, checking: 1 },
}), [waitingFor("tester", 3)], [], {}, new Date(2026, 10, 20, 14, 26));

const show = (selected: Selection = { kind: "agent", role: "planner" }, model = MODEL) => {
  const onSelect = vi.fn();
  render(<AgentList model={model} selected={selected} views={VIEWS} onSelect={onSelect} />);
  return onSelect;
};

test("starts with its agents: the three sections, no heading and no line above them", () => {
  show();
  expect(screen.getByRole("navigation", { name: "Agents" }).firstElementChild).toBe(screen.getByTestId("agent-sections"));
  for (const s of ["Needs you", "Working", "To review"]) expect(screen.getByText(s)).toBeTruthy();
  expect(screen.getByText("Asking: flag or main?")).toBeInTheDocument();
  expect(screen.getByText("Assieme is helping it")).toBeInTheDocument();
  expect(screen.getByText("3 changes to review ›")).toBeInTheDocument();
});

test("clicking a row selects its agent", () => {
  const onSelect = show();
  fireEvent.click(screen.getByRole("button", { name: /builder-1, working/ }));
  expect(onSelect).toHaveBeenCalledWith({ kind: "agent", role: "builder-1" });
});

test("the selected row says so", () => {
  show();
  expect(screen.getByRole("button", { name: "planner, needs you, asking: flag or main?, 12 minutes" }).getAttribute("aria-current")).toBe("true");
  expect(screen.getByRole("button", { name: /builder-1/ }).getAttribute("aria-current")).toBeNull();
});

test("the views stay outside the scrolling sections, with their counts", () => {
  const panes = Array.from({ length: 14 }, (_, i) => pane(`builder-${i}`));
  show({ kind: "view", view: "board" }, listModel(MAP({ panes }), [], [], {}));
  const sections = screen.getByTestId("agent-sections");
  const overview = screen.getByRole("button", { name: /Team overview/ });
  expect(sections.contains(overview)).toBe(false);
  expect(within(overview).getByText("2 fixed today")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: /Board/ }).getAttribute("aria-current")).toBe("true");
});

test("a group opens to its agents", () => {
  const groups = [{ name: "frontend", roles: ["f1", "f2"], states: {}, need_you: 0, edges: [] }];
  show({ kind: "view", view: "overview" }, listModel(MAP({ groups, panes: [pane("f1"), pane("f2")] }), [], [], {}));
  expect(screen.queryByRole("button", { name: /f1, working/ })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: /frontend/ }));
  expect(screen.getByRole("button", { name: /f1, working/ })).toBeInTheDocument();
});

test("only the chevron folds a group, not its name", () => { // suggestion §23
  const groups = [{ name: "frontend", roles: ["f1", "f2"], states: {}, need_you: 0, edges: [] }];
  show({ kind: "view", view: "overview" }, listModel(MAP({ groups, panes: [pane("f1"), pane("f2")] }), [], [], {}));
  fireEvent.click(screen.getByText("frontend"));
  fireEvent.click(screen.getByText("2 working", { selector: ".group-summary" }));
  expect(screen.queryByRole("button", { name: /f1, working/ })).toBeNull();
  const chevron = screen.getByRole("button", { name: "frontend, 2 working" });
  fireEvent.click(chevron);
  expect(chevron.getAttribute("aria-expanded")).toBe("true");
  expect(screen.getByRole("button", { name: /f1, working/ })).toBeInTheDocument();
});

test("rows keep their places and show what is new while the pointer is over the list", () => { // bug 20
  vi.useFakeTimers();
  const at = (asks: boolean, more: string[] = []) => listModel(MAP({ panes: [...["builder-1", ...more].map((r) => pane(r)), pane("builder-4", { state: asks ? "asking" : "working", fix: asks ? Q("Which file?") : null })] }),
    [], [], {}, new Date(2026, 10, 20, 14, 26));
  const list = (model: ReturnType<typeof at>) => <AgentList model={model} selected={{ kind: "view", view: "overview" }} onSelect={vi.fn()} />;
  const { rerender } = render(list(at(false)));
  const order = () => screen.getAllByRole("button", { name: /^builder/ }).map((b) => b.getAttribute("data-entry"));
  const was = order();
  fireEvent.pointerMove(screen.getByTestId("agent-sections"));
  rerender(list(at(true))); // builder-4 now asks
  expect(order()).toEqual(was);
  expect(screen.getByText("Asking: which file?")).toBeInTheDocument(); // in its old place, with its new line
  act(() => { vi.advanceTimersByTime(9_000); });
  expect(order()).toEqual(was); // also under a resting pointer
  rerender(list(at(true, ["builder-2"]))); // an agent that joins goes last
  expect(order()).toEqual([...was, "agent:builder-2"]);
  fireEvent.pointerLeave(screen.getByTestId("agent-sections"));
  expect(order()).toEqual(["agent:builder-4", "agent:builder-1", "agent:builder-2"]);
  fireEvent.pointerMove(screen.getByTestId("agent-sections"));
  rerender(list(at(false)));
  fireEvent.blur(window); // another app in front: no pointer event may tell that it left
  expect(order()).toEqual(was);
  fireEvent.pointerMove(screen.getByTestId("agent-sections"));
  rerender(list(at(true)));
  expect(order()).toEqual(was);
  act(() => { vi.advanceTimersByTime(10_000); }); // left lying there: no heading may go on saying what is over
  expect(order()).toEqual(["agent:builder-4", "agent:builder-1"]);
  vi.useRealTimers();
});

test("another team's list shows at once, even while the pointer holds the rows", () => { // review of bug 20
  const team = (roles: string[]) => listModel(MAP({ panes: roles.map((r) => pane(r)) }), [], [], {}, new Date(2026, 10, 20, 14, 26));
  const { rerender } = render(<AgentList team="shop" model={team(["builder-1"])} selected={{ kind: "view", view: "overview" }} onSelect={vi.fn()} />);
  fireEvent.pointerMove(screen.getByTestId("agent-sections"));
  rerender(<AgentList team="docs" model={team(["writer"])} selected={{ kind: "view", view: "overview" }} onSelect={vi.fn()} />);
  expect(screen.getByRole("button", { name: /^writer/ })).toBeInTheDocument();
});

test("Done with several changes: what each shares in the note colour, and Review in order opens the first in merge order", () => {
  const w = (role: string, at: number, files: string[]) => ({ ...waitingFor(role, 1), at, files, tests: null });
  const model = listModel(MAP({ panes: [pane("b2", { state: "idle" }), pane("b4", { state: "idle" }), pane("t", { state: "idle" })] }),
    [w("b4", 3, ["launch.rs"]), w("b2", 2, ["launch.rs", "x"]), w("t", 1, ["y"])], [], {});
  const onSelect = show({ kind: "agent", role: "t" }, model);
  expect(screen.getByText("To review · 3")).toBeInTheDocument();
  expect(screen.getAllByText("launch.rs", { selector: "code" })[0].parentElement!.className).toBe("row-share");
  fireEvent.click(screen.getByRole("button", { name: "Review in order ›" }));
  expect(onSelect).toHaveBeenCalledWith({ kind: "agent", role: "t" });
});

test("Review in order shows when the only two changes share a file", () => {
  const w = (role: string, at: number) => ({ ...waitingFor(role, 1), at, files: ["launch.rs"], tests: null });
  const onSelect = show({ kind: "agent", role: "b4" }, listModel(
    MAP({ panes: [pane("b2", { state: "idle" }), pane("b4", { state: "idle" })] }), [w("b4", 3), w("b2", 2)], [], {}));
  fireEvent.click(screen.getByRole("button", { name: "Review in order ›" }));
  expect(onSelect).toHaveBeenCalledWith({ kind: "agent", role: "b2" });
});

test("a view the brain hasn't renewed says how old it is, from 10 seconds, counting up", () => { // suggestion §6
  vi.useFakeTimers();
  render(<AgentList model={MODEL} selected={{ kind: "view", view: "overview" }} onSelect={vi.fn()} answeredAt={Date.now()}><p>Claude 84%</p></AgentList>);
  expect(screen.getByText("Claude 84%")).toBeInTheDocument();
  act(() => { vi.advanceTimersByTime(9000); });
  expect(screen.queryByText(/^Updated/)).toBeNull();
  act(() => { vi.advanceTimersByTime(1000); });
  expect(screen.getByText("Updated 10 s ago")).toBeInTheDocument();
  expect(screen.queryByText("Claude 84%")).toBeNull(); // one line at most, and the plan's use is as old
  act(() => { vi.advanceTimersByTime(30000); });
  expect(screen.getByText("Updated 40 s ago")).toBeInTheDocument();
  vi.useRealTimers();
});

test("a marked row says so and keeps what it already shows: the wait, or Assieme's spinner", () => {
  render(<AgentList model={MODEL} selected={{ kind: "view", view: "overview" }} onSelect={vi.fn()}
    marks={{ on: ["planner", "builder-3"], toggle: vi.fn(), next: vi.fn() }} />);
  const planner = screen.getByRole("button", { name: "planner, needs you, asking: flag or main?, 12 minutes, marked for follow-up" });
  expect(within(planner).getByText("12 min")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Mark planner for follow-up" }).getAttribute("aria-pressed")).toBe("true");
  expect(planner.parentElement!.style.getPropertyValue("--name")).toBe("7"); // the flag's place: after the name's 7 letters
  expect(screen.getByRole("button", { name: /^builder-3,.*marked for follow-up$/ }).querySelector(".ui-spinner")).not.toBeNull();
  expect(screen.getByRole("button", { name: /^builder-1,/ }).getAttribute("aria-label")).not.toContain("marked");
});

test("a closed group shows that an agent in it is marked; open, the agent's own row does", () => {
  const groups = [{ name: "frontend", roles: ["f1", "f2"] }] as TeamMap["groups"];
  const model = listModel(MAP({ groups, panes: [pane("f1"), pane("f2")] }), [], [], {});
  render(<AgentList model={model} selected={{ kind: "view", view: "overview" }} onSelect={vi.fn()} marks={{ on: ["f2"], toggle: vi.fn(), next: vi.fn() }} />);
  fireEvent.click(screen.getByRole("button", { name: "frontend, 2 working, 1 marked" }));
  expect(screen.getByRole("button", { name: "frontend, 2 working" })).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Mark f2 for follow-up" }).getAttribute("aria-pressed")).toBe("true");
});

test.each([[false, "Confirmed 3 findings ›"], [true, "Confirmed 3 ›"]])("a findings line opens Findings, the rest of its row the agent (narrow: %s)", (narrow, confirmed) => {
  const map = MAP({ panes: [pane("builder", { state: "idle" }), pane("reviewer", { state: "idle" })] });
  const onSelect = show({ kind: "view", view: "overview" }, listModel(map, [], [], {}, new Date(2026, 10, 20, 14, 26), FOUR, narrow));
  for (const [role, said, text] of [["builder", "4 findings", "4 findings ›"], ["reviewer", "Confirmed 3 findings", confirmed]]) {
    const line = screen.getByRole("button", { name: `${role}, ${said}. Open Findings` });
    expect(line.textContent).toBe(text);
    expect(line.parentElement!.closest("button")).toBeNull();
    fireEvent.click(line);
    expect(onSelect).toHaveBeenLastCalledWith({ kind: "findings", finding: null });
    const row = screen.getByRole("button", { name: new RegExp(`^${role}, done`) });
    expect(row.textContent).not.toContain("›");
    fireEvent.click(row);
    expect(onSelect).toHaveBeenLastCalledWith({ kind: "agent", role });
  }
});

test("changes to review stay part of the row", () => {
  const onSelect = show();
  fireEvent.click(screen.getByText("3 changes to review ›"));
  expect(onSelect).toHaveBeenCalledWith({ kind: "agent", role: "tester" });
});

test("“2 marked ›” stands beside the first group's label, whichever that is, and beside Review in order", () => {
  const w = (role: string, at: number) => ({ ...waitingFor(role, 1), at, files: ["launch.rs"], tests: null });
  const next = vi.fn();
  const draw = (model: ReturnType<typeof listModel>, on: string[]) => {
    const { unmount } = render(<AgentList model={model} selected={{ kind: "view", view: "overview" }} onSelect={vi.fn()} marks={{ on, toggle: vi.fn(), next }} />);
    const key = screen.getByRole("button", { name: `${on.length} marked ›` });
    const label = key.parentElement!.textContent;
    fireEvent.click(key);
    unmount();
    return label;
  };
  expect(draw(MODEL, ["planner", "builder-3"])).toBe("Needs you2 marked ›");
  expect(draw(listModel(MAP({ panes: [pane("a"), pane("b")] }), [], [], {}), ["b"])).toBe("Working1 marked ›");
  expect(draw(listModel(MAP({ panes: [pane("a", { state: "idle" }), pane("b", { state: "idle" })] }), [w("a", 1), w("b", 2)], [], {}), ["b"]))
    .toBe("To review · 21 marked ›Review in order ›");
  expect(next).toHaveBeenCalledTimes(3);
});

test("a name in a row's line is in the code font, and a plan's limit has its mark", () => {
  show({ kind: "view", view: "overview" }, listModel(MAP({ panes: [pane("reviewer", { reading: "tester" }), pane("b", { state: "at-limit", detail: "Codex limit" })] }), [], [], {}));
  expect(screen.getByText("tester", { selector: ".row-line code" }).parentElement!.textContent).toBe("Reading tester’s changes");
  expect(screen.getByText("Codex limit").querySelector(".ui-mark")).not.toBeNull();
});

test("paused agents stand between Working and Done, and Needs you stays in view", () => {
  const paused = pane("p", { state: "idle", fix: { id: "b", text: "Paused", buttons: [], budget: "p", kept: true, limit: 3_000_000 } });
  show({ kind: "view", view: "overview" }, listModel(MAP({ panes: [pane("d", { state: "idle" }), paused, pane("w"), pane("n", { state: "asking", fix: Q("Go?") })] }), [], [], {}));
  expect([...document.querySelectorAll(".list-label")].map((x) => x.textContent)).toEqual(["Needs you", "Working", "Paused", "Done"]);
  const scroller = document.querySelector<HTMLElement>(".agent-scroll")!;
  expect(scroller.textContent).toContain("Working");
  expect(scroller.textContent).not.toContain("Needs you");
});
