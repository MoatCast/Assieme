import { act, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { ActivityRow, Span, TeamMap } from "./bridge";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import TodayTimeline, { legendItems, marksFor, place } from "./TeamMap";

const t = (h: number, m = 0) => new Date(2026, 10, 28, h, m).getTime();
const iso = (h: number, m = 0) => new Date(t(h, m)).toISOString();
// as the service sends it: the row's day, and "12:00" for its times
const row = (agent: string, outcome: ActivityRow["outcome"], at: string, outcome_at: string | null = at, day = "2026-11-28"): ActivityRow =>
  ({ agent, outcome, outcome_at, at, day } as ActivityRow);

beforeEach(() => { vi.resetAllMocks(); });
afterEach(() => { vi.useRealTimers(); });

test("place maps spans onto the axis, runs open spans to now and clamps", () => {
  expect(place(t(11), t(12), t(10), t(14))).toEqual({ left: 25, width: 25 });
  expect(place(t(13), null, t(10), t(14))).toEqual({ left: 75, width: 25 });
  expect(place(t(9), t(11), t(10), t(14))).toEqual({ left: 0, width: 25 });
  expect(place(t(10), t(10), t(10), t(10)).width).toBe(0);
});

test("marksFor keeps one agent's fixed and checking rows only", () => {
  const done = [row("a", "fixed", "11:50", "12:00"), row("a", "still_stuck", "13:00"), row("b", "checking", "13:00", null), row("a", "checking", "14:00", null)];
  expect(marksFor(done, "a", t(0))).toEqual([{ at: t(12), kind: "fixed" }, { at: t(14), kind: "checking" }]);
});

test("marksFor leaves out earlier days, and a fix found working after midnight counts for the new day", () => {
  const done = [row("a", "fixed", "12:00", "12:10", "2026-11-27"), row("a", "fixed", "23:55", "00:05", "2026-11-27")];
  expect(marksFor(done, "a", t(0))).toEqual([{ at: t(0, 5), kind: "fixed" }]);
});

test("legend lists only the marks that are on the timeline", () => {
  const busy: Span = { from: iso(11), to: null, state: "busy" };
  expect(legendItems([{ spans: [busy], marks: [] }])).toEqual(["Working"]);
  expect(legendItems([{ spans: [busy, { ...busy, state: "waiting" }], marks: [{ at: 1, kind: "fixed" }, { at: 2, kind: "checking" }] }]))
    .toEqual(["Working", "Waiting for you", "Fixed by Assieme", "Checking"]);
  expect(legendItems([{ spans: [], marks: [] }])).toEqual([]);
});

const map = { nodes: [{ role: "planner" }, { role: "builder" }], panes: [], done: [row("builder", "fixed", "11:50", "12:00")] } as unknown as TeamMap;

test("renders strips with a text summary, the axis and per-agent lines", async () => {
  vi.useFakeTimers({ now: t(15), toFake: ["Date"] });
  b.teamTimeline.mockResolvedValue({ roles: [{ role: "planner", spans: [{ from: iso(11, 30), to: iso(12, 40), state: "busy" }, { from: iso(14, 19), to: null, state: "waiting" }] }] });
  render(<TodayTimeline team="t" map={map} lines={{ planner: "Adding the limit", builder: "Waiting for planner" }} />);
  expect(await screen.findByRole("img", { name: /^planner: working 11:30 to 12:40; waiting for you since 14:19/ })).toBeTruthy();
  expect(screen.getByRole("img", { name: /^builder: fixed by Assieme at 12:00/ })).toBeInTheDocument();
  expect(screen.getByText("Adding the limit")).toBeInTheDocument();
  expect(screen.getByText("Now")).toBeInTheDocument();
  expect(screen.getByText("Fixed by Assieme")).toBeInTheDocument();
});

test("an error shows empty strips and its message", async () => {
  b.teamTimeline.mockRejectedValue(new Error("no method team.timeline"));
  render(<TodayTimeline team="t" map={map} />);
  expect(await screen.findByText("no method team.timeline")).toBeTruthy();
  expect(screen.getAllByRole("img")).toHaveLength(2);
});

test("an error that arrives as plain text, as the app's bridge sends it, is shown as it is", async () => {
  b.teamTimeline.mockRejectedValue("no method team.timeline");
  render(<TodayTimeline team="t" map={map} />);
  expect(await screen.findByText("no method team.timeline")).toBeTruthy();
});

test("an agent that stops working reloads the strips at once, not on the next 15 s tick", async () => {
  b.teamTimeline.mockResolvedValue({ roles: [] });
  const at = (state: string) => ({ ...map, panes: [{ role: "planner", state }] }) as unknown as TeamMap;
  const { rerender } = render(<TodayTimeline team="t" map={at("working")} />);
  await screen.findAllByRole("img");
  rerender(<TodayTimeline team="t" map={at("working")} />); // the same states: no reload
  expect(b.teamTimeline).toHaveBeenCalledTimes(1);
  rerender(<TodayTimeline team="t" map={at("idle")} />);
  expect(b.teamTimeline).toHaveBeenCalledTimes(2);
});

test("a reload that fails keeps the bars already drawn (bug 62)", async () => {
  b.teamTimeline.mockResolvedValueOnce({ roles: [{ role: "planner", spans: [{ from: iso(11, 30), to: iso(12, 40), state: "busy" }] }] });
  const at = (state: string) => ({ ...map, nodes: [{ role: "planner" }], panes: [{ role: "planner", state }] }) as unknown as TeamMap;
  const { rerender } = render(<TodayTimeline team="t" map={at("working")} />);
  expect(await screen.findByRole("img", { name: /^planner: working 11:30 to 12:40/ })).toBeTruthy();
  b.teamTimeline.mockRejectedValueOnce("the service did not answer");
  rerender(<TodayTimeline team="t" map={at("idle")} />);
  expect(await screen.findByText("the service did not answer")).toBeTruthy();
  expect(screen.getByRole("img", { name: /^planner: working 11:30 to 12:40/ })).toBeTruthy();
});

test("while the service still reads today's logs the strips say so, and reload after 2 s (row 82)", async () => {
  vi.useFakeTimers();
  try {
    b.teamTimeline.mockReset();
    b.teamTimeline.mockResolvedValueOnce({ roles: [], ready: false }).mockResolvedValue({ roles: [], ready: true });
    render(<TodayTimeline team="t" map={map} />);
    await act(() => vi.advanceTimersByTimeAsync(0));
    screen.getByText("Reading today’s logs…");
    await act(() => vi.advanceTimersByTimeAsync(2000));
    expect(b.teamTimeline).toHaveBeenCalledTimes(2);
    expect(screen.queryByText("Reading today’s logs…")).toBeNull();
  } finally {
    vi.useRealTimers();
  }
});

test("a team that has run since yesterday starts its day at midnight", async () => {
  vi.useFakeTimers({ now: t(9), toFake: ["Date"] });
  try {
    b.teamTimeline.mockResolvedValue({ roles: [] });
    render(<TodayTimeline team="t" map={{ ...map, done: [], started_ms: new Date(2026, 10, 27, 22, 59).getTime() } as TeamMap} />);
    expect(await screen.findByText("00:00")).toBeInTheDocument();
    expect(screen.queryByText("22:59")).toBeNull();
  } finally {
    vi.useRealTimers();
  }
});
