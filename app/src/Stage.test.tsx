import { act, cleanup, fireEvent, render, renderHook, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { MapEdge, MapNode } from "./bridge";
import Stage, { arc, focusFlights, partners, seat, STAGE_KEY, stageFit, tagBottom, tagRoom, useStageShown, W } from "./Stage";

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
  expect(screen.getByRole("group", { name: "The band: 6 agents, 1 needs you" })).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "planner" }));
  expect(onSelect).toHaveBeenCalledWith("planner");
  expect(screen.getByRole("button", { name: "builder-2" }).getAttribute("aria-pressed")).toBe("true");
});

test("hovering a tag dims the agents it has no exchange with and shows its partners' counts, worded from their side", () => {
  const edges = [edge("reviewer", "planner", 41, 3), edge("planner", "builder-1", 5)];
  const { container } = render(<Stage nodes={SIX} edges={edges} />);
  fireEvent.mouseEnter(screen.getByRole("button", { name: "planner" }));
  expect(screen.getByText("sent 41")).toBeInTheDocument(); // the reviewer sent the planner 41
  expect(screen.getByText("received 5")).toBeInTheDocument(); // builder-1 received 5 from the planner
  expect(screen.getByText("3 messages with no new work")).toBeInTheDocument();
  const dimmed = [...container.querySelectorAll(".stage-player.dim [aria-label]")].map((m) => m.getAttribute("aria-label")!.split(",")[0]);
  expect(dimmed).toEqual(expect.arrayContaining(["builder-2", "tester", "builder-3"]));
  expect(dimmed).not.toContain("reviewer");
  expect(container.querySelector(".stage-tag-slot.dim")).toBeNull(); // Paper: tags stay readable, only the players dim
});

test("with an agent in focus, one that needs you stays lit; the focused tag shows its whole name; notes fly over the tags", () => {
  const { container } = render(<Stage nodes={SIX} edges={[edge("reviewer", "builder-1", 4)]} selected="reviewer" />);
  const dimmed = [...container.querySelectorAll(".stage-player.dim [aria-label]")].map((m) => m.getAttribute("aria-label")!.split(",")[0]);
  expect(dimmed).toContain("tester");
  expect(dimmed).not.toContain("planner"); // asking
  expect(container.querySelector<HTMLElement>(".stage-tag-slot.focus .stage-tag")!.style.maxWidth).toBe("");
  const tags = [...container.querySelectorAll(".stage-tag-slot")];
  const after = tags[tags.length - 1].compareDocumentPosition(container.querySelector(".stage-notes")!);
  expect(after & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
});

test("partners counts both directions", () => {
  const p = partners("planner", [edge("planner", "a", 2, 1), edge("a", "planner", 3)]);
  expect(p.get("a")).toEqual({ sent: 3, received: 2, empty: 1 });
});

test("seats spread across the band, the piano and the bass a row back, a crowd alternating rows", () => {
  const inst = (r: string) => (r === "planner" ? "piano" : r === "bass" ? "bass" : "violin") as never;
  const s = seat([{ role: "a", group: null }, { role: "planner", group: null }, { role: "b", group: null }], inst, false);
  expect(s.map((x) => x.floor)).toEqual([95, 72, 95]);
  expect(s[1].x - s[0].x).toBe(96); // a small band spreads out, centred on the band's width rather than bunched on the left
  expect(s[0].x - 28).toBe(312 - (s[2].x + 40));
  const crowd = seat(Array.from({ length: 12 }, (_, i) => ({ role: `r${i}`, group: i < 6 ? "x" : "y" })), inst, true);
  expect(new Set(crowd.map((x) => x.floor)).size).toBe(2);
  expect(Math.max(...crowd.map((x) => x.x)) + 40).toBeLessThanOrEqual(312);
  expect(Math.min(...crowd.map((x) => x.x))).toBeGreaterThanOrEqual(24); // in front of no curtain: it is 24 px wide
});

test("a note's arc starts and ends on the heads and rises between", () => {
  const a = { x: 10, y: 40 }, b = { x: 110, y: 40 };
  expect(arc(a, b, 0)).toEqual(a);
  expect(arc(a, b, 1)).toEqual(b);
  expect(arc(a, b, 0.5).y).toBeLessThan(40);
});

test("with an agent in focus each of its links sends on its own clock: 14 s / √messages, 2.5 s at least, staggered 0.5 s, 2 s flights", () => {
  const links = [edge("a", "b", 4), edge("c", "a", 100)];  // every 7 s; every 2.5 s (14 / 10 = 1.4 s is too often)
  const at = (ms: number) => focusFlights(links, ms).map((f) => `${f.from}${f.to}:${f.t.toFixed(2)}`);
  expect(at(0)).toEqual(["ab:0.00"]);
  expect(at(600)).toEqual(["ab:0.30", "ca:0.05"]);   // the second link starts 0.5 s later
  expect(at(2100)).toEqual(["ca:0.80"]);             // a flight takes 2 s
  expect(at(3100)).toEqual(["ca:0.05"]);             // the busy link again after 2.5 s
  expect(at(7000)).toEqual(["ab:0.00", "ca:0.75"]);  // the quiet one again after 7 s
});

test("a big team sits in sections with a sign each", () => {
  const nodes = Array.from({ length: 10 }, (_, i) => node(`a${i}`, "working", i < 5 ? "backend" : "frontend"));
  const groups = [{ name: "backend", roles: nodes.slice(0, 5).map((n) => n.role), states: {}, need_you: 0, edges: [] },
    { name: "frontend", roles: nodes.slice(5).map((n) => n.role), states: {}, need_you: 0, edges: [] }];
  render(<Stage nodes={nodes} groups={groups} />);
  expect(screen.getByRole("button", { name: "backend · 5" })).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "a0" })).toBeNull();
  fireEvent.mouseEnter(screen.getByRole("button", { name: "backend · 5" }));
  expect(screen.getByRole("button", { name: "a0" })).toBeInTheDocument();
});

test("the conductor conducts only while someone plays; idle, asking or stopped bands leave it resting", () => {
  vi.useFakeTimers();
  const src = (c: HTMLElement) => c.querySelector<HTMLImageElement>(".stage-conductor")!.getAttribute("src")!;
  const { container, rerender } = render(<Stage nodes={[node("a", "exited"), node("b", "idle"), node("c", "asking")]} edges={[edge("a", "b", 3)]} />);
  act(() => { vi.advanceTimersByTime(3000); });
  expect(src(container)).toMatch(/conductor-hold/);
  expect(container.querySelector(".stage-note")).toBeNull();
  rerender(<Stage nodes={[node("a", "working"), node("b", "idle")]} edges={[edge("a", "b", 3)]} />);
  const seen = new Set<string>();
  for (let i = 0; i < 8; i++) { act(() => { vi.advanceTimersByTime(150); }); seen.add(src(container)); }
  expect(seen.size).toBeGreaterThan(1);
  vi.useRealTimers();
});

test("a stopped musician is grey only, without the idle fade on top", () => {
  const { container } = render(<Stage nodes={[node("a", "exited"), node("b", "idle")]} />);
  const players = [...container.querySelectorAll(".stage-player")];
  expect(players.filter((p) => p.classList.contains("done"))).toHaveLength(1);
  expect(container.querySelectorAll(".musician.stopped")).toHaveLength(1);
});

test("name tags never overlap: each is at most as wide as the room to its nearest neighbour on a touching line", () => {
  for (const n of [2, 3, 5, 8]) for (const k of [1, 2]) {
    const s = seat(Array.from({ length: n }, (_, i) => ({ role: `r${i}`, group: null })), () => "violin", false);
    const room = tagRoom(s, k);
    for (let i = 0; i < n; i++) for (let j = i + 1; j < n; j++) {
      if (Math.abs(s[i].floor - s[j].floor) * k >= 26) continue;
      expect((room[i] + room[j]) / 2).toBeLessThanOrEqual(Math.abs(s[i].x - s[j].x) * k);
    }
  }
});

test("the stage keeps 2x in a narrower box by cutting its sides, and drops to 1x only when the band and podium don't fit", () => {
  const two = seat([{ role: "a", group: null }, { role: "b", group: null }], () => "violin", false);
  expect(stageFit(2 * W, two)).toEqual({ k: 2, x0: 0 }); // the whole stage fits
  expect(stageFit(2 * W + 40, two)).toEqual({ k: 2, x0: 20 }); // spare width shared on both sides
  const narrow = stageFit(640, two);
  expect(narrow.k).toBe(2);
  expect(narrow.x0).toBeLessThan(0); // the left curtain is cut
  expect(narrow.x0).toBeGreaterThanOrEqual(640 - 2 * W); // the art still fills the box
  const left = Math.min(...two.map((s) => s.x + 20 - 64 / 2)) * 2 + narrow.x0;
  const right = (351 + 48 / 2) * 2 + narrow.x0;
  expect(left).toBeGreaterThanOrEqual(0); // no musician or tag cut
  expect(right).toBeLessThanOrEqual(640);
  const six = seat(["a", "b", "c", "d", "e", "f"].map((role) => ({ role, group: null })), () => "violin", false);
  expect(stageFit(640, six)).toEqual({ k: 1, x0: Math.round((640 - W) / 2) }); // a wide band can't be cropped: 1x
  expect(stageFit(3 * W, six).k).toBe(3);
});

test("a raised hand's tag sits above its \"!\" bubble, never off the stage, and no tag opens a title tooltip", () => {
  const front = { role: "a", instrument: "cello" as const, x: 100, floor: 95, group: null };
  expect(tagBottom({ ...front, instrument: "violin" }, 2, false)).toBe((95 - 52 + 4) * 2);
  expect(tagBottom(front, 2, false)).toBe((95 - 52 + 1) * 2); // clear of the cello's scroll
  expect(tagBottom(front, 2, true)).toBe((95 - 52 - 12) * 2); // the cello's bubble rises 11 px above its sprite
  expect(tagBottom({ ...front, floor: 72 }, 1, false)).toBe(26);
  expect(tagBottom({ ...front, floor: 72 }, 1, true)).toBe(26); // a back-row tag stops at the stage's top edge
  // a lifted front-row tag can now meet a back-row neighbour: the room shrinks for it
  const seats = [front, { ...front, role: "b", x: 130, floor: 72 }];
  expect(tagRoom(seats, 2, new Set(["a"]))[0]).toBeLessThan(tagRoom(seats, 2)[0]);
  render(<Stage nodes={SIX} />);
  expect(screen.getByRole("button", { name: "planner" }).getAttribute("title")).toBeNull();
});
