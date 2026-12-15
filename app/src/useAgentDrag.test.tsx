import { act, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import { useAgentDrag } from "./useAgentDrag";
import { flush } from "./test/helpers";

/** Two agents in two sections, as in the list: `moved` puts builder in the other section. */
function List({ onSelect, moved = false }: { onSelect: (role: string) => void; moved?: boolean }) {
  const { dragging, props } = useAgentDrag("shop");
  const row = (role: string) => (
    <button key={role} type="button" data-entry={`agent:${role}`} className={dragging === role ? "dragging" : ""} onClick={() => onSelect(role)}>{role}</button>
  );
  return (
    <div className="agent-sections" data-testid="sections" {...props}>
      <div>{row("planner")}{!moved && row("builder")}</div>
      <div>{moved && row("builder")}</div>
    </div>
  );
}

const IN = { clientX: 100, clientY: 100 };
const OUT = { clientX: -40, clientY: 100 };
const sections = () => screen.getByTestId("sections");
const down = (role = "builder") => fireEvent.pointerDown(screen.getByRole("button", { name: role }), { ...IN, button: 0, pointerId: 1 });
const move = (at: { clientX: number; clientY: number }) => fireEvent.pointerMove(sections(), { ...at, pointerId: 1 });
const up = (at: { clientX: number; clientY: number }) => fireEvent.pointerUp(sections(), { ...at, pointerId: 1 });
/** A drag under way that answers when the test says. */
const later = () => {
  let answer = () => {};
  b.agentDrag.mockReturnValueOnce(new Promise<void>((r) => { answer = r; }));
  return () => act(async () => answer());
};

let onSelect = vi.fn();
const show = () => render(<List onSelect={onSelect} />);

beforeEach(() => {
  vi.resetAllMocks();
  onSelect = vi.fn();
  b.agentDrag.mockResolvedValue(undefined);
  b.agentDrop.mockResolvedValue(undefined);
});

test("a click still selects the agent", async () => {
  show();
  down();
  move({ clientX: 105, clientY: 100 });
  const click = fireEvent.click(screen.getByRole("button", { name: "builder" }));
  await flush();
  expect(click).toBe(true);
  expect(onSelect).toHaveBeenCalledWith("builder");
  expect(b.agentDrag).not.toHaveBeenCalled();
});

test("leaving the window opens the agent's window", async () => {
  show();
  down();
  move({ clientX: 300, clientY: 100 });
  expect(screen.getByRole("button", { name: "builder" })).toHaveClass("dragging");
  expect(b.agentDrag).not.toHaveBeenCalled();
  const answer = later();
  move(OUT);
  move({ clientX: -60, clientY: 100 });
  move({ clientX: -80, clientY: 100 });
  await flush();
  expect(b.agentDrag).toHaveBeenCalledTimes(1);
  expect(b.agentDrag).toHaveBeenCalledWith("shop", "builder");
  await answer();
  await flush();
  expect(b.agentDrag).toHaveBeenCalledTimes(2); // the last position, once
  await flush();
  expect(b.agentDrag).toHaveBeenCalledTimes(2);
});

test("letting go outside keeps the window", async () => {
  show();
  down();
  const answer = later();
  move(OUT);
  up(OUT);
  fireEvent.click(screen.getByRole("button", { name: "builder" }));
  await flush();
  expect(b.agentDrop).not.toHaveBeenCalled();
  await answer();
  await flush();
  expect(b.agentDrop).toHaveBeenCalledWith(true);
  expect(onSelect).not.toHaveBeenCalled();
  expect(screen.getByRole("button", { name: "builder" })).not.toHaveClass("dragging");
});

test("letting go inside opens no window", async () => {
  show();
  down();
  move(OUT);
  await flush();
  move(IN);
  await flush();
  expect(b.agentDrop).toHaveBeenCalledTimes(1);
  expect(b.agentDrop).toHaveBeenCalledWith(false);
  up(IN);
  await flush();
  expect(b.agentDrop).toHaveBeenCalledTimes(1);
  // a drag that never left calls neither
  vi.resetAllMocks();
  down();
  move({ clientX: 400, clientY: 100 });
  up({ clientX: 400, clientY: 100 });
  await flush();
  expect(b.agentDrag).not.toHaveBeenCalled();
  expect(b.agentDrop).not.toHaveBeenCalled();
});

test("Esc opens no window", async () => {
  show();
  down();
  move(OUT);
  await flush();
  const esc = new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true });
  const heard = vi.fn();
  document.body.addEventListener("keydown", heard);
  document.body.dispatchEvent(esc);
  document.body.removeEventListener("keydown", heard);
  await flush();
  expect(heard).not.toHaveBeenCalled(); // stopped before it reaches the agent's terminal
  expect(b.agentDrop).toHaveBeenCalledWith(false);
  move({ clientX: -90, clientY: 100 });
  up({ clientX: -90, clientY: 100 });
  await flush();
  expect(b.agentDrag).toHaveBeenCalledTimes(1);
  expect(b.agentDrop).toHaveBeenCalledTimes(1);
});

test("a drop waits for the window being made", async () => {
  const ends: [string, () => void][] = [
    ["coming back inside", () => move(IN)],
    ["Esc", () => { document.body.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true })); }],
  ];
  for (const [, end] of ends) {
    vi.resetAllMocks();
    b.agentDrag.mockResolvedValue(undefined);
    b.agentDrop.mockResolvedValue(undefined);
    const { unmount } = show();
    down();
    const answer = later();
    move(OUT);
    move({ clientX: -70, clientY: 100 }); // a position waiting to be sent
    end();
    await flush();
    expect(b.agentDrop).not.toHaveBeenCalled();
    await answer();
    await flush();
    expect(b.agentDrop.mock.calls).toEqual([[false]]);
    expect(b.agentDrag).toHaveBeenCalledTimes(1);
    unmount();
  }
  vi.resetAllMocks();
  b.agentDrag.mockResolvedValue(undefined);
  b.agentDrop.mockResolvedValue(undefined);
  const { unmount } = show();
  down();
  const answer = later();
  move(OUT);
  unmount();
  await flush();
  expect(b.agentDrop).not.toHaveBeenCalled();
  await answer();
  await flush();
  expect(b.agentDrop).toHaveBeenCalledWith(false);
  expect(b.agentDrag).toHaveBeenCalledTimes(1);
});

test("the next click still works", async () => {
  show();
  down();
  move(OUT);
  up(OUT); // no click follows this one
  await flush();
  down();
  fireEvent.pointerUp(screen.getByRole("button", { name: "builder" }), { ...IN, pointerId: 1 });
  fireEvent.click(screen.getByRole("button", { name: "builder" }));
  expect(onSelect).toHaveBeenCalledWith("builder");
});

test("a cancelled drag leaves no window", async () => {
  const ends: [string, () => void][] = [
    ["pointercancel", () => fireEvent.pointerCancel(sections(), { pointerId: 1 })],
    ["lost capture", () => fireEvent(sections(), new Event("lostpointercapture", { bubbles: true }))],
  ];
  for (const [, end] of ends) {
    vi.resetAllMocks();
    b.agentDrag.mockResolvedValue(undefined);
    b.agentDrop.mockResolvedValue(undefined);
    const { unmount } = show();
    down();
    move(OUT);
    await flush();
    end();
    await flush();
    expect(b.agentDrop).toHaveBeenCalledWith(false);
    unmount();
  }
  vi.resetAllMocks();
  b.agentDrag.mockResolvedValue(undefined);
  b.agentDrop.mockResolvedValue(undefined);
  const { unmount } = show();
  down();
  move(OUT);
  await flush();
  unmount();
  await flush();
  expect(b.agentDrop).toHaveBeenCalledWith(false);
});

test("the row moving to another section does not end the drag", async () => {
  const { rerender } = show();
  down();
  move(OUT);
  await flush();
  rerender(<List onSelect={onSelect} moved />);
  move({ clientX: -50, clientY: 100 });
  up({ clientX: -50, clientY: 100 });
  await flush();
  expect(b.agentDrop).toHaveBeenCalledTimes(1);
  expect(b.agentDrop).toHaveBeenCalledWith(true);
});

test("only the main button without modifiers drags, and never from the flag", async () => {
  const Flagged = () => {
    const { props } = useAgentDrag("shop");
    return (
      <div data-testid="flagged" {...props}>
        <div data-entry="agent:builder"><button type="button" className="row-flag">flag</button><button type="button">builder-row</button></div>
      </div>
    );
  };
  render(<Flagged />);
  const at = (name: string, extra: object) => {
    fireEvent.pointerDown(screen.getByRole("button", { name }), { ...IN, pointerId: 1, ...extra });
    fireEvent.pointerMove(screen.getByTestId("flagged"), { ...OUT, pointerId: 1 });
    fireEvent.pointerUp(screen.getByTestId("flagged"), { ...OUT, pointerId: 1 });
  };
  at("flag", { button: 0 });
  at("builder-row", { button: 2 });
  at("builder-row", { button: 0, metaKey: true });
  await flush();
  expect(b.agentDrag).not.toHaveBeenCalled();
});

test("leaving again after coming back opens the window again, after the drop", async () => {
  show();
  down();
  const answer = later();
  move(OUT);
  move(IN);
  move(OUT);
  await answer();
  await flush();
  const order = [...b.agentDrag.mock.invocationCallOrder.map((n) => [n, "drag"]), ...b.agentDrop.mock.invocationCallOrder.map((n) => [n, "drop"])]
    .sort((x, y) => (x[0] as number) - (y[0] as number)).map((x) => x[1]);
  expect(order).toEqual(["drag", "drop", "drag"]);
});
