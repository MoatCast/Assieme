import { act, renderHook } from "@testing-library/react";
import { expect, test, vi } from "vitest";

const b = vi.hoisted(() => ({ teamMap: vi.fn(), reviewWaiting: vi.fn() }));
vi.mock("./bridge", () => b);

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
