import { act, render } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { Notice } from "./Status";

beforeEach(() => { vi.useFakeTimers(); });

test("re-rendering doesn't restart a notice's wait", async () => {
  const done = vi.fn();
  const view = render(<Notice ms={1000} onDone={done}><b>Hello</b></Notice>);
  await act(async () => { await vi.advanceTimersByTimeAsync(600); });
  view.rerender(<Notice ms={1000} onDone={done}><b>Hello</b></Notice>);
  await act(async () => { await vi.advanceTimersByTimeAsync(600); });
  expect(done).toHaveBeenCalled();
});

test("a notice goes by itself", async () => {
  const done = vi.fn();
  render(<Notice ms={1000} onDone={done}>Hello</Notice>);
  await act(async () => { await vi.advanceTimersByTimeAsync(1000); });
  expect(done).toHaveBeenCalled();
});
