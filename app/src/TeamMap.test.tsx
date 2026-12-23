import { act, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { Timeline } from "./bridge";
import { MAP, pane } from "./test/fixtures/window";
import { b } from "./test/bridgeMock";
import { flush } from "./test/helpers";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import { useTimeline } from "./TeamMap";

const DAY: Timeline = { roles: [{ role: "planner", step: 1, spans: [] }], handovers: [] };
const at = (state: "working" | "idle", team = "shop") => ({ team, map: MAP({ team, panes: [pane("planner", { state })] }) });
const read = async () => {
  const r = renderHook(({ team, map }) => useTimeline(team, map), { initialProps: at("working") });
  await flush();
  return r;
};

beforeEach(() => { vi.resetAllMocks(); });
afterEach(() => { vi.useRealTimers(); });

test("an error that arrives as plain text, as the app's bridge sends it, is given as it is", async () => {
  b.teamTimeline.mockRejectedValue("no method team.timeline");
  const { result } = await read();
  expect(result.current).toMatchObject({ timeline: null, problem: "no method team.timeline" });
});

test("an agent that stops working reads the day again at once, not on the next 15 s tick", async () => {
  b.teamTimeline.mockResolvedValue(DAY);
  const { rerender } = await read();
  rerender(at("working")); // the same states: no reload
  expect(b.teamTimeline).toHaveBeenCalledTimes(1);
  rerender(at("idle"));
  expect(b.teamTimeline).toHaveBeenCalledTimes(2);
  await flush();
});

test("a reload that fails keeps the day already read, for this team only (bug 62)", async () => {
  b.teamTimeline.mockResolvedValueOnce(DAY);
  const { result, rerender } = await read();
  b.teamTimeline.mockRejectedValue("the service did not answer");
  rerender(at("idle"));
  await flush();
  expect(result.current).toMatchObject({ timeline: DAY, problem: "the service did not answer" });
  rerender(at("idle", "other"));
  expect(result.current.timeline).toBeNull();
  await flush();
  expect(result.current.timeline).toBeNull();
});

test("while the service still reads today's logs it is asked again after 2 s (row 82)", async () => {
  vi.useFakeTimers();
  b.teamTimeline.mockResolvedValueOnce({ ...DAY, ready: false }).mockResolvedValue({ ...DAY, ready: true });
  const { result } = renderHook(() => useTimeline("shop", MAP()));
  await act(() => vi.advanceTimersByTimeAsync(0));
  expect(result.current.timeline?.ready).toBe(false);
  await act(() => vi.advanceTimersByTimeAsync(2000));
  expect(b.teamTimeline).toHaveBeenCalledTimes(2);
  expect(result.current.timeline?.ready).toBe(true);
});
