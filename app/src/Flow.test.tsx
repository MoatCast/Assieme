import { fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import type { Handover, Timeline } from "./bridge";
import { MAP, fixRow, pane } from "./test/fixtures/window";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import Flow from "./Flow";
import { flush } from "./test/helpers";

const DAY = "2026-12-23";
const t = (hm: string) => new Date(`${DAY}T${hm}:00`).getTime();
const iso = (hm: string) => new Date(t(hm)).toISOString();
const gave = (from: string, to: string, at: string): Handover => ({ from, to, at: iso(at) });
const roles = (n: number) => Array.from({ length: n }, (_, i) => `a${i}`);
/** a0 hands work to every other agent. */
const line = (n: number): Timeline => ({ roles: roles(n).map((role, i) => ({ role, step: i ? 2 : 1, spans: [{ from: iso("09:00"), to: null, state: "busy" }] })),
  handovers: roles(n).slice(1).map((r) => gave("a0", r, "09:30")) });
const show = async (over: Partial<Parameters<typeof Flow>[0]> = {}) => {
  const props = { team: "shop", map: MAP({ panes: roles(8).map((r) => pane(r)) }), timeline: line(8), finished: false, now: t("14:32"), onSelect: vi.fn(), helpOpen: false, onHelpOpen: vi.fn(), onActivity: vi.fn(), onOpenFixes: vi.fn(), ...over };
  const view = render(<Flow {...props} />);
  await flush();
  return { ...props, view };
};
const isMap = () => !!document.querySelector(".flow-map");

let width = 892;
beforeEach(() => {
  vi.resetAllMocks();
  b.teamBand.mockResolvedValue({});
  width = 892;
  vi.stubGlobal("ResizeObserver", class {
    constructor(private run: (e: { contentRect: { width: number } }[]) => void) {}
    observe() { this.run([{ contentRect: { width } }]); }
    disconnect() {}
  });
});

test("eight agents at full width show the map", async () => {
  await show();
  expect(isMap()).toBe(true);
  expect(document.querySelectorAll("[data-line]")).toHaveLength(7);
  expect(screen.getByText("Work handed over, and when")).toBeInTheDocument();
  expect(screen.getByRole("region", { name: "How work moves through the team" }).style.maxHeight).toBe(""); // the page scrolls, not the view
});

test("nine agents, or a width under the map's, show the list in numbered steps", async () => {
  const { view } = await show({ map: MAP({ panes: roles(9).map((r) => pane(r)) }), timeline: line(9) });
  expect(isMap()).toBe(false);
  expect(screen.getByText("Step 1")).toBeInTheDocument();
  expect(screen.getByText("Gave work to 8 agents, 09:30")).toBeInTheDocument();
  expect(screen.queryByText("Work handed over, and when")).toBeNull();
  view.unmount();
  width = 418;
  await show();
  expect(isMap()).toBe(false);
  expect(screen.getByText("Step 1")).toBeInTheDocument();
});

test("both are an ordered list of steps with one button for each agent", async () => {
  for (const n of [8, 9]) {
    const { view, onSelect } = await show({ map: MAP({ panes: roles(n).map((r) => pane(r)) }), timeline: line(n) });
    const list = document.querySelector("ol")!;
    expect([...list.children].map((li) => within(li as HTMLElement).getAllByRole("button").length)).toEqual([1, n - 1]);
    expect([...list.children].map((li) => li.firstElementChild?.textContent)).toEqual(["Step 1", "Step 2"]);
    const a2 = screen.getByRole("button", { name: "a2, working since 09:00" });
    expect(a2).toHaveAccessibleDescription(/Has work from a0/);
    fireEvent.click(a2);
    expect(onSelect).toHaveBeenCalledWith("a2");
    view.unmount();
  }
});

test("before work is handed over the cards stand without lines, and not while today's logs are still read", async () => {
  const none = { ...line(6), roles: line(6).roles.map((r) => ({ ...r, step: 1 })), handovers: [] };
  const { view, ...props } = await show({ map: MAP({ panes: roles(6).map((r) => pane(r)) }), timeline: none });
  expect(document.querySelectorAll(".flow-card")).toHaveLength(6);
  expect(document.querySelectorAll("[data-line]")).toHaveLength(0);
  expect(new Set([...document.querySelectorAll<HTMLElement>(".flow-card")].map((x) => x.style.top)).size).toBe(2); // not six cards on each other
  expect(screen.queryByText("Work handed over, and when")).toBeNull();
  view.rerender(<Flow {...props} timeline={{ ...none, ready: false }} />);
  expect(document.querySelector("ol")).toBeNull();
  expect(screen.getByText("Reading today’s logs…")).toBeInTheDocument();
  view.rerender(<Flow {...props} timeline={null} problem="No answer" />);
  expect(screen.getByText("No answer")).toBeInTheDocument();
});

test("Assieme's row and its notes stand under the map, without lines, at the Score's height", async () => {
  await show({ map: MAP({ panes: roles(6).map((r) => pane(r)), fixes_today: { fixed: 1, checking: 0 }, done: [fixRow("a1", "fixed", "13:02", { day: DAY })] }), timeline: line(6) });
  expect(document.querySelector(".flow-assieme")!.textContent).toContain("Assieme helped once today");
  expect(document.querySelector(".fix-note-item .who")!.textContent).toBe("a1 13:02");
  expect(document.querySelector(".fix-note-lines")).toBeNull();
  // Paper: the Score of six agents is 280 high, and Flow's notes stand 12 px nearer to it
  expect(screen.getByRole("region", { name: "How work moves through the team" }).style.minHeight).toBe("292px");
});

test("the map says what a line can't: held messages, the cause of no progress, and how often work went back and forth", async () => {
  await show({
    map: MAP({ panes: [pane("builder", { state: "stuck", since_s: 900 }), pane("tester"), pane("reviewer")], done: [fixRow("builder", "checking", "14:20", { day: DAY })],
      edges: [{ from: "reviewer", to: "builder", wakes: 9, empty: 8, noisy: { per_hour: 9 } }] }),
    timeline: { roles: ["builder", "tester", "reviewer"].map((role, i) => ({ role, step: i + 1, spans: [] })),
      handovers: [gave("builder", "tester", "10:00"), gave("tester", "reviewer", "11:00"), gave("reviewer", "tester", "12:00")] },
  });
  expect(isMap()).toBe(true);
  expect(screen.getByText("Routine messages held")).toBeInTheDocument();
  expect(screen.getByText("Same test failed 4 times")).toBeInTheDocument();
  expect(screen.getByText("Assieme is helping it")).toBeInTheDocument();
  expect(screen.getByText("2 times")).toBeInTheDocument();
  expect(document.querySelectorAll("[data-line='tester reviewer'][marker-start]")).toHaveLength(1);
});

test("a map with lines in every direction is still drawn", async () => {
  await show({
    map: MAP({ panes: ["a", "b", "c", "d"].map((r) => pane(r)) }),
    timeline: { roles: [["a", 1], ["b", 1], ["c", 2], ["d", 3]].map(([role, step]) => ({ role: role as string, step: step as number, spans: [] })),
      handovers: [gave("a", "b", "09:00"), gave("a", "d", "09:10"), gave("d", "b", "09:20"), gave("a", "c", "09:30"), gave("c", "d", "09:40")] },
  });
  const paths = [...document.querySelectorAll("[data-line]")].map((p) => p.getAttribute("d") ?? "");
  expect(paths).toHaveLength(5);
  for (const d of paths) expect(d).toMatch(/^M[\d.]+ [\d.]+/);
  expect(paths.join("")).not.toMatch(/NaN|undefined/);
});

test("until the first answer it says that it reads the logs", async () => {
  await show({ timeline: null });
  expect(screen.getByText("Reading today’s logs…")).toBeInTheDocument();
});
