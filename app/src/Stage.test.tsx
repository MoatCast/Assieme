import { act, cleanup, fireEvent, render, renderHook, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { MapEdge, MapNode } from "./bridge";
import Stage, { arc, partners, seat, STAGE_KEY, useStageShown } from "./Stage";

afterEach(() => {
  cleanup();
  localStorage.clear();
});

const node = (role: string, state: MapNode["state"] = "working", group: string | null = null): MapNode =>
  ({ role, state, since_s: 1, agent: "claude", parent: null, group });
const edge = (from: string, to: string, wakes: number, empty = 0): MapEdge => ({ from, to, wakes, empty, noisy: null });
const SIX = [node("reviewer"), node("builder-1"), node("planner", "asking"), node("builder-2"), node("tester", "idle"), node("builder-3")];

test("shown by default; Hide the stage is remembered and followed by other windows", () => {
  const { result } = renderHook(() => useStageShown());
  expect(result.current[0]).toBe(true);
  act(() => result.current[1](false));
  expect(result.current[0]).toBe(false);
  expect(localStorage.getItem(STAGE_KEY)).toBe("hidden");
  act(() => {
    localStorage.removeItem(STAGE_KEY);
    window.dispatchEvent(new StorageEvent("storage", { key: STAGE_KEY }));
  });
  expect(result.current[0]).toBe(true);
});

test("a name tag above each musician selects its agent; the selected one is pressed", () => {
  const onSelect = vi.fn();
  render(<Stage nodes={SIX} selected="builder-2" onSelect={onSelect} />);
  expect(screen.getByRole("group", { name: "The band: 6 agents, 1 needs you" })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "planner" }));
  expect(onSelect).toHaveBeenCalledWith("planner");
  expect(screen.getByRole("button", { name: "builder-2" }).getAttribute("aria-pressed")).toBe("true");
});

test("hovering a tag dims the agents it has no exchange with and shows its partners' counts, worded from their side", () => {
  const edges = [edge("reviewer", "planner", 41, 3), edge("planner", "builder-1", 5)];
  const { container } = render(<Stage nodes={SIX} edges={edges} />);
  fireEvent.mouseEnter(screen.getByRole("button", { name: "planner" }));
  expect(screen.getByText("sent 41")).toBeTruthy(); // the reviewer sent the planner 41
  expect(screen.getByText("received 5")).toBeTruthy(); // builder-1 received 5 from the planner
  expect(screen.getByText("3 messages with no new work")).toBeTruthy();
  const dimmed = [...container.querySelectorAll(".stage-tag-slot.dim .stage-tag")].map((t) => t.textContent);
  expect(dimmed).toEqual(expect.arrayContaining(["builder-2", "tester", "builder-3"]));
  expect(dimmed).not.toContain("reviewer");
});

test("partners counts both directions", () => {
  const p = partners("planner", [edge("planner", "a", 2, 1), edge("a", "planner", 3)]);
  expect(p.get("a")).toEqual({ sent: 3, received: 2, empty: 1 });
});

test("seats spread across the band, the piano and the bass a row back, a crowd alternating rows", () => {
  const inst = (r: string) => (r === "planner" ? "piano" : r === "bass" ? "bass" : "violin") as never;
  const s = seat([{ role: "a", group: null }, { role: "planner", group: null }, { role: "b", group: null }], inst, false);
  expect(s.map((x) => x.floor)).toEqual([95, 72, 95]);
  expect(s[1].x - s[0].x).toBe(52);
  const crowd = seat(Array.from({ length: 12 }, (_, i) => ({ role: `r${i}`, group: i < 6 ? "x" : "y" })), inst, true);
  expect(new Set(crowd.map((x) => x.floor)).size).toBe(2);
  expect(Math.max(...crowd.map((x) => x.x)) + 40).toBeLessThanOrEqual(312);
});

test("a note's arc starts and ends on the heads and rises between", () => {
  const a = { x: 10, y: 40 }, b = { x: 110, y: 40 };
  expect(arc(a, b, 0)).toEqual(a);
  expect(arc(a, b, 1)).toEqual(b);
  expect(arc(a, b, 0.5).y).toBeLessThan(40);
});

test("a big team sits in sections with a sign each", () => {
  const nodes = Array.from({ length: 10 }, (_, i) => node(`a${i}`, "working", i < 5 ? "backend" : "frontend"));
  const groups = [{ name: "backend", roles: nodes.slice(0, 5).map((n) => n.role), states: {}, need_you: 0, edges: [] },
    { name: "frontend", roles: nodes.slice(5).map((n) => n.role), states: {}, need_you: 0, edges: [] }];
  render(<Stage nodes={nodes} groups={groups} />);
  expect(screen.getByRole("button", { name: "backend · 5" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: "a0" })).toBeNull();
  fireEvent.mouseEnter(screen.getByRole("button", { name: "backend · 5" }));
  expect(screen.getByRole("button", { name: "a0" })).toBeTruthy();
});
