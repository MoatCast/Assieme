import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { Tooltip } from ".";

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

const wait = (ms: number) => act(() => void vi.advanceTimersByTime(ms));
const tip = () => screen.queryByRole("tooltip");

test("stays open with the new text when the page draws again, and goes with its control", () => {
  const ui = (text: string, there = true) => <div>{there && <Tooltip text={text}><button>Follow up</button></Tooltip>}</div>;
  const { rerender } = render(ui("Waiting for 1 min"));
  act(() => screen.getByRole("button").focus());
  expect(tip()).toHaveTextContent("Waiting for 1 min");
  rerender(ui("Waiting for 2 min"));
  expect(tip()).toBeVisible();
  expect(tip()).toHaveTextContent("Waiting for 2 min");
  rerender(ui("Waiting for 2 min", false));
  expect(screen.queryByRole("tooltip", { hidden: true })).toBeNull();
});

test("pointing: opens after 300 ms, closes 100 ms after the pointer leaves, and stays while the pointer is on it", () => {
  render(<Tooltip text="Send this answer"><button>To main</button></Tooltip>);
  const button = screen.getByRole("button");
  fireEvent.pointerEnter(button);
  wait(299);
  expect(tip()).toBeNull();
  wait(1);
  expect(tip()).toBeVisible();
  fireEvent.pointerLeave(button);
  wait(99);
  fireEvent.pointerEnter(tip()!);
  wait(500);
  expect(tip()).toBeVisible();
  fireEvent.pointerLeave(tip()!);
  wait(100);
  expect(tip()).toBeNull();
});

test("keyboard focus shows it at once, blur hides it", () => {
  render(<Tooltip text="Send this answer"><button>To main</button></Tooltip>);
  act(() => screen.getByRole("button").focus());
  expect(tip()).toBeVisible();
  act(() => screen.getByRole("button").blur());
  expect(tip()).toBeNull();
});

test("a press hides it, and one before it opened keeps it away; with `click` a press opens it", () => {
  const { unmount } = render(<Tooltip text="Send this answer"><button>To main</button></Tooltip>);
  const press = () => { fireEvent.pointerDown(screen.getByRole("button")); fireEvent.click(screen.getByRole("button")); };
  fireEvent.pointerEnter(screen.getByRole("button"));
  press();
  wait(1000);
  expect(tip()).toBeNull();
  unmount();
  render(<Tooltip text={["Messages that other agents sent."]} click><button>About messages</button></Tooltip>);
  press();
  expect(tip()).toBeVisible();
});

test("scrolling its control away hides it; another part that scrolls, or the scroll that focus itself causes, doesn't", () => {
  render(<><div data-testid="list"><Tooltip text="Send this answer"><button>To main</button></Tooltip></div><div data-testid="terminal" /></>);
  act(() => screen.getByRole("button").focus());
  fireEvent.scroll(screen.getByTestId("list")); // the browser brings the focused control into view
  expect(tip()).toBeVisible();
  wait(200);
  fireEvent.scroll(screen.getByTestId("terminal"));
  expect(tip()).toBeVisible();
  fireEvent.scroll(screen.getByTestId("list"));
  expect(tip()).toBeNull();
});

test("Escape closes only the hover text; the next one reaches the page", () => {
  const onKeyDown = vi.fn();
  render(<div onKeyDown={onKeyDown}><Tooltip text="Send this answer"><button>To main</button></Tooltip></div>);
  const button = screen.getByRole("button");
  act(() => button.focus());
  expect(fireEvent.keyDown(button, { key: "Escape" })).toBe(false);
  expect(tip()).toBeNull();
  expect(onKeyDown).not.toHaveBeenCalled();
  expect(button).toHaveFocus();
  fireEvent.keyDown(button, { key: "Escape" });
  expect(onKeyDown).toHaveBeenCalledOnce();
});

test("Escape typed in an agent's terminal still reaches the agent, and closes the hover text", () => {
  const onKeyDown = vi.fn();
  render(<><Tooltip text="Mark for follow-up"><button>Flag</button></Tooltip><div className="ui-terminal"><input onKeyDown={onKeyDown} /></div></>);
  fireEvent.pointerEnter(screen.getByRole("button"));
  wait(300);
  expect(tip()).toBeVisible();
  expect(fireEvent.keyDown(screen.getByRole("textbox"), { key: "Escape" })).toBe(true);
  expect(onKeyDown).toHaveBeenCalledOnce();
  expect(tip()).toBeNull();
});

test("describes its control also while closed, beside a description it has; with `said` it doesn't", () => {
  const { rerender } = render(<Tooltip text="Send this answer"><button>To main</button></Tooltip>);
  expect(screen.getByRole("button")).toHaveAccessibleDescription("Send this answer");
  rerender(<><p id="why">Needs a number</p><Tooltip text="Send this answer" keys="1"><button aria-describedby="why">To main</button></Tooltip></>);
  expect(screen.getByRole("button")).toHaveAccessibleDescription("Needs a number Send this answer 1");
  rerender(<Tooltip text="Send this answer" said><button>To main</button></Tooltip>);
  act(() => screen.getByRole("button").focus());
  expect(tip()).toBeVisible();
  expect(screen.getByRole("button")).not.toHaveAccessibleDescription();
});

test("a control that can't be used still takes focus and says why; a click does nothing", () => {
  const press = vi.fn(), around = vi.fn();
  render(<div onClick={around}><Tooltip text="Choose a coding agent first"><button disabled onClick={press}>Add agent</button></Tooltip></div>);
  const button = screen.getByRole("button", { name: "Add agent" });
  expect(button).toHaveAttribute("aria-disabled", "true");
  expect(button).not.toHaveAttribute("disabled");
  act(() => button.focus());
  expect(button).toHaveFocus();
  expect(tip()).toHaveTextContent("Choose a coding agent first");
  fireEvent.click(button);
  expect(press).not.toHaveBeenCalled();
  expect(around).not.toHaveBeenCalled();
});

test("the control's own handlers still run", () => {
  const onFocus = vi.fn(), onPointerEnter = vi.fn();
  render(<Tooltip text="Send this answer"><button onFocus={onFocus} onPointerEnter={onPointerEnter}>To main</button></Tooltip>);
  fireEvent.pointerEnter(screen.getByRole("button"));
  act(() => screen.getByRole("button").focus());
  expect(onFocus).toHaveBeenCalledOnce();
  expect(onPointerEnter).toHaveBeenCalledOnce();
});
