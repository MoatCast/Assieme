import { act, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { TextAction } from "./Key";
import { Notice } from "./Status";

beforeEach(() => { vi.useFakeTimers(); });
const wait = (ms: number) => act(async () => { await vi.advanceTimersByTimeAsync(ms); });

test("a notice goes by itself after 8 s, or 10 s with an action", async () => {
  const done = vi.fn(), undone = vi.fn();
  render(<><Notice onDone={done}>Sent</Notice><Notice onDone={undone} action={<TextAction size="sm">Undo</TextAction>}>Merged</Notice></>);
  await wait(7999);
  expect(done).not.toHaveBeenCalled();
  await wait(1);
  expect(done).toHaveBeenCalledOnce();
  await wait(1999);
  expect(undone).not.toHaveBeenCalled();
  await wait(1);
  expect(undone).toHaveBeenCalledOnce();
});

test("re-rendering doesn't restart a notice's wait; ms overrides it", async () => {
  const done = vi.fn();
  const view = render(<Notice ms={1000} onDone={done}><b>Hello</b></Notice>);
  await wait(600);
  view.rerender(<Notice ms={1000} onDone={() => done()}><b>Hello</b></Notice>);
  await wait(400);
  expect(done).toHaveBeenCalledOnce();
});

test("the wait pauses while pointed at or focused, and starts again in full when they leave", async () => {
  const done = vi.fn();
  render(<Notice onDone={done} action={<TextAction size="sm">Undo</TextAction>}>Merged</Notice>);
  const notice = screen.getByRole("status");
  await wait(9000);
  fireEvent.mouseEnter(notice);
  await wait(60_000);
  fireEvent.mouseLeave(notice);
  fireEvent.focus(screen.getByRole("button", { name: "Undo" }));
  await wait(60_000);
  expect(done).not.toHaveBeenCalled();
  fireEvent.blur(screen.getByRole("button", { name: "Undo" }));
  await wait(9999);
  expect(done).not.toHaveBeenCalled();
  await wait(1);
  expect(done).toHaveBeenCalledOnce();
});

test("× and Escape close it at once; its mark says what happened", () => {
  const done = vi.fn();
  const { container } = render(<Notice state="failed" onDone={done}>Couldn't merge</Notice>);
  expect(container.querySelector(".notice circle")).not.toBeNull(); // the failed ring, not the done tick
  fireEvent.click(screen.getByRole("button", { name: "Close" }));
  fireEvent.keyDown(screen.getByRole("button", { name: "Close" }), { key: "Escape" });
  expect(done).toHaveBeenCalledTimes(2);
});

test("two actions stand under the message, and the notice waits 10 s", async () => {
  const done = vi.fn();
  const { container } = render(<Notice onDone={done} actionBelow={<button>Move back</button>}>Moved `Add retry` to Done.</Notice>);
  expect(screen.getByRole("button", { name: "Move back" }).closest(".below")).toBeTruthy();
  expect(container.querySelector(".notice-text")!.nextElementSibling).toHaveClass("below");
  expect(container.querySelector(".notice-text code")!.textContent).toBe("Add retry");
  await wait(9999);
  expect(done).not.toHaveBeenCalled();
  await wait(1);
  expect(done).toHaveBeenCalledOnce();
});
