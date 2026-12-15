import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { AnswerKeys, CheckRow, Key, MenuButton, MenuDivider, MenuItem, Segmented, Sheet, SidePanel, Toast, Toggle } from ".";


test("Key: primary and secondary, sm, disabled; a button that never submits by accident", () => {
  render(<><Key kind="primary">Go</Key><Key size="sm" disabled>Later</Key></>);
  const [go, later] = screen.getAllByRole("button");
  expect(go.className).toContain("ui-key-primary");
  expect(go.getAttribute("type")).toBe("button");
  expect(later.className).toContain("ui-key-secondary ui-key-sm");
  expect((later as HTMLButtonElement)).toBeDisabled();
});

test("AnswerKeys: 1 is the only ivory key; digits answer unless the person is typing", () => {
  const onAnswer = vi.fn();
  render(<><AnswerKeys answers={["Behind a flag", "To main"]} onAnswer={onAnswer} /><textarea aria-label="reply" /></>);
  const keys = screen.getAllByRole("button");
  expect(keys[0].className).toContain("primary");
  expect(keys[1].className).toContain("secondary");
  fireEvent.keyDown(window, { key: "2" });
  expect(onAnswer).toHaveBeenLastCalledWith(1);
  fireEvent.keyDown(window, { key: "3" }); // no third answer
  fireEvent.keyDown(screen.getByLabelText("reply"), { key: "1" });
  fireEvent.keyDown(window, { key: "1", metaKey: true });
  expect(onAnswer).toHaveBeenCalledTimes(1);
  fireEvent.click(keys[0]);
  expect(onAnswer).toHaveBeenLastCalledWith(0);
});

test("Sheet: focus on the primary key, Tab stays inside, Escape closes, focus returns to the opener", () => {
  const onClose = vi.fn();
  const opener = document.createElement("button");
  document.body.append(opener);
  opener.focus();
  const { unmount } = render(
    <Sheet title="Stop checkout-service?" onClose={onClose} actions={<><Key>Stop team</Key><Key kind="primary">Keep them running</Key></>}>
      <p>6 agents stop.</p>
    </Sheet>,
  );
  const dialog = screen.getByRole("dialog", { name: "Stop checkout-service?" });
  const [stop, keep] = dialog.querySelectorAll("button");
  expect(document.activeElement).toBe(keep);
  fireEvent.keyDown(keep, { key: "Tab" });
  expect(document.activeElement).toBe(stop);
  fireEvent.keyDown(dialog, { key: "Escape" });
  expect(onClose).toHaveBeenCalled();
  unmount();
  expect(document.activeElement).toBe(opener);
  opener.remove();
});

test("SidePanel: × and the scrim close it", () => {
  const onClose = vi.fn();
  const { container } = render(<SidePanel title="Team brief" subtitle="Agents read it." onClose={onClose}>Goal</SidePanel>);
  fireEvent.click(screen.getByRole("button", { name: "Close" }));
  fireEvent.click(container.querySelector(".ui-side-scrim")!);
  expect(onClose).toHaveBeenCalledTimes(2);
});

test("Menu: opens on the button, arrows move, Escape closes back to the button, an item closes it", () => {
  const pick = vi.fn();
  render(
    <MenuButton label="Appearance">
      <MenuItem checked onSelect={pick}>Dark</MenuItem>
      <MenuItem checked={false} disabled hint="Coming soon">Light</MenuItem>
      <MenuDivider />
      <MenuItem checked={false} onSelect={pick}>Still</MenuItem>
    </MenuButton>,
  );
  const button = screen.getByRole("button", { name: "Appearance" });
  fireEvent.click(button);
  const menu = screen.getByRole("menu");
  const items = screen.getAllByRole("menuitemradio");
  expect(items[0].getAttribute("aria-checked")).toBe("true");
  expect(document.activeElement).toBe(items[0]);
  fireEvent.keyDown(menu, { key: "ArrowDown" }); // skips the disabled Light
  expect(document.activeElement).toBe(items[2]);
  fireEvent.keyDown(menu, { key: "ArrowDown" }); // wraps
  expect(document.activeElement).toBe(items[0]);
  fireEvent.keyDown(menu, { key: "Escape" });
  expect(screen.queryByRole("menu")).toBeNull();
  expect(document.activeElement).toBe(button);
  fireEvent.click(button);
  fireEvent.click(screen.getByText("Still"));
  expect(pick).toHaveBeenCalledOnce();
  expect(screen.queryByRole("menu")).toBeNull();
  fireEvent.click(button);
  fireEvent.mouseDown(document.body);
  expect(screen.queryByRole("menu")).toBeNull();
});

test("Segmented: one choice checked, arrows change it", () => {
  const onChange = vi.fn();
  render(<Segmented label="Review" value="end" onChange={onChange}
    options={[{ value: "every", label: "Every change" }, { value: "end", label: "At the end" }]} />);
  const end = screen.getByRole("radio", { name: "At the end" });
  expect(end.getAttribute("aria-checked")).toBe("true");
  fireEvent.keyDown(end, { key: "ArrowRight" });
  expect(onChange).toHaveBeenLastCalledWith("every");
  fireEvent.click(screen.getByRole("radio", { name: "Every change" }));
  expect(onChange).toHaveBeenCalledTimes(2);
});

test("Toggle: a switch that flips", () => {
  const onChange = vi.fn();
  render(<Toggle label="Keep this Mac awake" checked={false} onChange={onChange} />);
  const sw = screen.getByRole("switch", { name: "Keep this Mac awake" });
  expect(sw.getAttribute("aria-checked")).toBe("false");
  fireEvent.click(sw);
  expect(onChange).toHaveBeenCalledWith(true);
});

test("CheckRow: each state says what it is", () => {
  render(<><CheckRow state="done">Connected</CheckRow><CheckRow state="running">Installing</CheckRow><CheckRow state="warn">Sign in</CheckRow></>);
  expect(screen.getByText("Done:")).toBeInTheDocument();
  expect(screen.getByText("In progress:")).toBeInTheDocument();
  expect(screen.queryByRole("img", { name: "Working" })).toBeNull(); // one label, not two
  expect(screen.getByText("Needs you:")).toBeInTheDocument();
});

test("Toast: Undo then closes; closes by itself after its time, even when re-rendered", () => {
  vi.useFakeTimers();
  const onUndo = vi.fn();
  const onClose = vi.fn();
  const { rerender } = render(<Toast onUndo={onUndo} onClose={onClose}>✓ Sent to planner</Toast>);
  act(() => vi.advanceTimersByTime(3000));
  rerender(<Toast onUndo={onUndo} onClose={() => onClose()}>✓ Sent to planner</Toast>);
  act(() => vi.advanceTimersByTime(2000));
  expect(onClose).toHaveBeenCalledOnce();
  fireEvent.click(screen.getByRole("button", { name: "Undo" }));
  expect(onUndo).toHaveBeenCalledOnce();
  vi.useRealTimers();
});

test("AnswerKeys: ignores held keys, handled keys, and keys inside a sheet or menu open over it", () => {
  const onAnswer = vi.fn();
  render(<>
    <AnswerKeys answers={["Behind a flag", "To main"]} onAnswer={onAnswer} />
    <div role="dialog"><button type="button">Stop team</button></div>
  </>);
  fireEvent.keyDown(window, { key: "1", repeat: true });
  fireEvent.keyDown(screen.getByRole("button", { name: "Stop team" }), { key: "1" });
  const handled = new KeyboardEvent("keydown", { key: "1", cancelable: true });
  handled.preventDefault();
  window.dispatchEvent(handled);
  expect(onAnswer).not.toHaveBeenCalled();
  fireEvent.keyDown(screen.getByRole("button", { name: /Behind a flag/ }), { key: "2" }); // focus on its own key still answers
  expect(onAnswer).toHaveBeenCalledWith(1);
});

test("Sheet: Tab also reaches inputs, selects and links", () => {
  render(<Sheet title="Connect" onClose={() => {}} actions={<Key kind="primary">Test</Key>}><input aria-label="Address" /><a href="#x">Help</a></Sheet>);
  const dialog = screen.getByRole("dialog");
  const key = screen.getByRole("button", { name: "Test" });
  fireEvent.keyDown(key, { key: "Tab" }); // last → first
  expect(document.activeElement).toBe(screen.getByLabelText("Address"));
  fireEvent.keyDown(dialog, { key: "Tab", shiftKey: true });
  expect(document.activeElement).toBe(key);
});

test("Segmented: with no enabled choice selected, the first enabled option is the Tab stop", () => {
  render(<Segmented label="Review" value="end" onChange={() => {}}
    options={[{ value: "every", label: "Every change", disabled: true }, { value: "mine", label: "Decide for me" }, { value: "end", label: "At the end", disabled: true }]} />);
  expect(screen.getByRole("radio", { name: "Decide for me" }).tabIndex).toBe(0);
});

test("Toast: hover or focus holds it; leaving starts the full time again", () => {
  vi.useFakeTimers();
  const onClose = vi.fn();
  render(<Toast onUndo={() => {}} onClose={onClose}>✓ Sent</Toast>);
  const toast = screen.getByRole("status");
  act(() => vi.advanceTimersByTime(4000));
  fireEvent.mouseEnter(toast);
  act(() => vi.advanceTimersByTime(10_000));
  expect(onClose).not.toHaveBeenCalled();
  fireEvent.mouseLeave(toast);
  fireEvent.focus(screen.getByRole("button", { name: "Undo" }));
  act(() => vi.advanceTimersByTime(10_000));
  expect(onClose).not.toHaveBeenCalled();
  fireEvent.blur(screen.getByRole("button", { name: "Undo" }));
  act(() => vi.advanceTimersByTime(4999));
  expect(onClose).not.toHaveBeenCalled();
  act(() => vi.advanceTimersByTime(1));
  expect(onClose).toHaveBeenCalledOnce();
  vi.useRealTimers();
});

test("Menu: Tab closes it with focus back on its button", () => {
  render(<MenuButton label="Appearance"><MenuItem checked>Dark</MenuItem></MenuButton>);
  fireEvent.click(screen.getByRole("button", { name: "Appearance" }));
  fireEvent.keyDown(screen.getByRole("menu"), { key: "Tab" });
  expect(screen.queryByRole("menu")).toBeNull();
  expect(document.activeElement).toBe(screen.getByRole("button", { name: "Appearance" }));
});

test("AnswerKeys: a modal open elsewhere owns the digits, even with focus on the page behind it", () => {
  const onAnswer = vi.fn();
  render(<><AnswerKeys answers={["Behind a flag", "To main"]} onAnswer={onAnswer} /><div role="dialog" aria-modal="true">Stop planner?</div></>);
  fireEvent.keyDown(document.body, { key: "1" });
  expect(onAnswer).not.toHaveBeenCalled();
});

test("a menu that would pass the window's bottom opens upward, or scrolls when neither side has room", () => {
  const rect = (top: number, height: number) => ({ top, bottom: top + height, height, left: 0, right: 0, width: 0, x: 0, y: top, toJSON: () => ({}) });
  const spy = vi.spyOn(HTMLElement.prototype, "getBoundingClientRect");
  const open = (anchorTop: number, menuHeight: number) => {
    spy.mockImplementation(function (this: HTMLElement) {
      return (this.getAttribute("role") === "menu" ? rect(anchorTop + 30, menuHeight) : rect(anchorTop, 24)) as DOMRect;
    });
    render(<MenuButton label="Model"><MenuItem>Haiku</MenuItem></MenuButton>);
    fireEvent.click(screen.getByRole("button", { name: "Model" }));
    const style = screen.getByRole("menu").style;
    cleanup();
    return style;
  };
  vi.stubGlobal("innerHeight", 800);
  expect(open(100, 300).bottom).toBe(""); // fits below
  expect(open(600, 300).bottom).toBe("calc(100% + var(--spacing-1_5))"); // room above
  const tall = open(300, 700);
  expect([tall.maxHeight, tall.overflowY]).toEqual(["468px", "auto"]); // the room below
  spy.mockRestore();
  vi.unstubAllGlobals();
});

test("a menu that would pass the window's right edge moves left to stay inside it", () => { // bug 7
  const box = (left: number, width: number) => ({ top: 100, bottom: 124, height: 24, left, right: left + width, width, x: left, y: 100, toJSON: () => ({}) });
  const spy = vi.spyOn(HTMLElement.prototype, "getBoundingClientRect");
  const open = (anchorLeft: number) => {
    spy.mockImplementation(function (this: HTMLElement) {
      return (this.getAttribute("role") === "menu" ? box(anchorLeft, 352) : box(anchorLeft, 120)) as DOMRect;
    });
    render(<MenuButton label="Coding agent"><MenuItem>Codex</MenuItem></MenuButton>);
    fireEvent.click(screen.getByRole("button", { name: "Coding agent" }));
    const left = screen.getByRole("menu").style.left;
    cleanup();
    return left;
  };
  vi.stubGlobal("innerWidth", 1000);
  vi.stubGlobal("innerHeight", 800);
  expect(open(100)).toBe(""); // fits
  expect(open(800)).toBe("-160px"); // 800 + 352 ends at 1152: 160 px left, 8 px inside the edge
  spy.mockRestore();
  vi.unstubAllGlobals();
});

test("a menu row can carry a second action", () => {
  const pick = vi.fn(), second = vi.fn();
  render(
    <MenuButton label="This Mac">
      <MenuItem checked={false} hint="2 agents" onSelect={pick} second={{ label: "Open in new window", spoken: "Open docs-site in new window", onSelect: second }}>docs-site</MenuItem>
      <MenuItem>New team…</MenuItem>
    </MenuButton>,
  );
  fireEvent.click(screen.getByRole("button", { name: "This Mac" }));
  const other = screen.getByRole("menuitem", { name: "Open docs-site in new window" });
  expect(other.textContent).toBe("Open in new window");
  fireEvent.keyDown(document.activeElement!, { key: "ArrowDown" });
  expect(document.activeElement).toBe(other);
  fireEvent.click(other);
  expect(second).toHaveBeenCalledOnce();
  expect(pick).not.toHaveBeenCalled();
  expect(screen.queryByRole("menu")).toBeNull();
});
