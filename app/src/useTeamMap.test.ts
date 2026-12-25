import { act, renderHook } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import { useTeamMap } from "./useTeamMap";

test("a refresh asked for while a poll is out polls again as soon as it answers, not a whole interval later", async () => {
  let answer = (_: unknown) => {};
  b.teamMap.mockImplementationOnce(() => new Promise((r) => { answer = r; })).mockResolvedValue({ team: "shop", panes: [] });
  b.reviewWaiting.mockResolvedValue([]);
  const { result } = renderHook(() => useTeamMap("shop", 100000));
  expect(b.teamMap).toHaveBeenCalledTimes(1);
  act(() => result.current.refresh()); // the first poll is still out
  await act(async () => { answer({ team: "shop", panes: [] }); });
  await act(() => vi.waitFor(() => expect(b.teamMap).toHaveBeenCalledTimes(2), { timeout: 1000 })); // the interval is 100 s
});

test("work waiting for review stays listed when only that call fails", async () => {
  const item = { team: "shop", project: "checkout", role: "tester", branch: "b", ahead: 3 };
  b.teamMap.mockResolvedValue({ team: "shop", panes: [] });
  b.reviewWaiting.mockResolvedValueOnce([item]).mockRejectedValue("review.waiting timed out");
  const { result } = renderHook(() => useTeamMap("shop", 100000));
  await act(async () => {});
  await act(async () => result.current.refresh());
  expect(result.current.waiting).toEqual([item]);
});

test("why a team can't be read is kept until a map arrives, and never shown for another team", async () => {
  b.reviewWaiting.mockResolvedValue([]);
  b.teamMap.mockRejectedValueOnce(new Error("The team file is damaged.")).mockResolvedValue({ team: "shop", panes: [] });
  const { result, rerender } = renderHook(({ team }) => useTeamMap(team, 100000), { initialProps: { team: "shop" } });
  await act(async () => {});
  expect(result.current.error).toBe("The team file is damaged.");
  await act(async () => result.current.refresh());
  expect(result.current.error).toBe("");
  b.teamMap.mockRejectedValueOnce(new Error("The team file is damaged."));
  await act(async () => result.current.refresh());
  expect(result.current.map).not.toBeNull(); // the last map stays, and with it the screen
  b.teamMap.mockReturnValue(new Promise(() => {}));
  rerender({ team: "website" });
  expect(result.current.error).toBe("");
});
