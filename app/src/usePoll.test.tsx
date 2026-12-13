import { act, renderHook } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { usePoll, useQueuedPoll } from "./usePoll";
import { flush } from "./test/helpers";

test("polls again after each run settles, and stops when the screen goes away", async () => {
  vi.useFakeTimers();
  const fn = vi.fn(async () => {});
  const { unmount } = renderHook(() => usePoll(fn, 1000, []));
  await flush();
  expect(fn).toHaveBeenCalledTimes(1);
  await act(async () => { await vi.advanceTimersByTimeAsync(1000); });
  expect(fn).toHaveBeenCalledTimes(2);
  unmount();
  await act(async () => { await vi.advanceTimersByTimeAsync(5000); });
  expect(fn).toHaveBeenCalledTimes(2);
});

test("a run can ask again at once, wait longer or stop, and a thrown error does not end the loop", async () => {
  vi.useFakeTimers();
  const answers: (number | false | "throw")[] = [0, 4000, "throw", false];
  const fn = vi.fn(async () => {
    const a = answers.shift();
    if (a === "throw") throw new Error("boom");
    return a;
  });
  renderHook(() => usePoll(fn, 1000, []));
  await act(async () => { await vi.advanceTimersByTimeAsync(0); });
  expect(fn).toHaveBeenCalledTimes(2); // 0: again now
  await act(async () => { await vi.advanceTimersByTimeAsync(3999); });
  expect(fn).toHaveBeenCalledTimes(2); // 4000: waits longer
  await act(async () => { await vi.advanceTimersByTimeAsync(1); });
  expect(fn).toHaveBeenCalledTimes(3);
  await act(async () => { await vi.advanceTimersByTimeAsync(1000); });
  expect(fn).toHaveBeenCalledTimes(4); // the error: back on the usual wait
  await act(async () => { await vi.advanceTimersByTimeAsync(10000); });
  expect(fn).toHaveBeenCalledTimes(4); // false: stopped
});

test("deps restart it, enabled false pauses it, and the returned function polls now", async () => {
  vi.useFakeTimers();
  const fn = vi.fn(async () => {});
  const { result, rerender } = renderHook(({ on, key }) => usePoll(fn, 1000, [key], on), { initialProps: { on: false, key: "a" } });
  await flush();
  expect(fn).not.toHaveBeenCalled();
  rerender({ on: true, key: "a" });
  await flush();
  expect(fn).toHaveBeenCalledTimes(1);
  rerender({ on: true, key: "b" });
  await flush();
  expect(fn).toHaveBeenCalledTimes(2);
  act(() => result.current());
  await flush();
  expect(fn).toHaveBeenCalledTimes(3);
});

test("the queued poll never overlaps: asked for while one is out, it polls once more right after", async () => {
  vi.useFakeTimers();
  const answer: (() => void)[] = [];
  const fn = vi.fn(() => new Promise<void>((done) => { answer.push(done); }));
  const { result, rerender } = renderHook(() => useQueuedPoll(fn, 1000, []));
  const refresh = result.current;
  act(() => { refresh(); refresh(); });
  await flush();
  expect(fn).toHaveBeenCalledTimes(1); // the first is still out
  answer[0]();
  await act(async () => { await vi.advanceTimersByTimeAsync(0); });
  expect(fn).toHaveBeenCalledTimes(2); // two requests, one more poll
  answer[1]();
  await act(async () => { await vi.advanceTimersByTimeAsync(999); });
  expect(fn).toHaveBeenCalledTimes(2); // back on the usual wait
  act(() => refresh());
  expect(fn).toHaveBeenCalledTimes(3); // none out: polls now
  rerender();
  expect(result.current).toBe(refresh); // safe in an effect's deps
});
