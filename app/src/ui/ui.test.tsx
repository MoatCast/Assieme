import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { AnswerKeys, CheckRow, Key, MenuButton, MenuDivider, MenuItem, Segmented, Sheet, SidePanel, Toast, Toggle } from ".";

afterEach(cleanup);

test("Key: primary and secondary, sm, disabled; a button that never submits by accident", () => {
  render(<><Key kind="primary">Go</Key><Key size="sm" disabled>Later</Key></>);
  const [go, later] = screen.getAllByRole("button");
  expect(go.className).toContain("ui-key-primary");
  expect(go.getAttribute("type")).toBe("button");
  expect(later.className).toContain("ui-key-secondary ui-key-sm");
  expect((later as HTMLButtonElement).disabled).toBe(true);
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
  expect(screen.getByText("Done:")).toBeTruthy();
  expect(screen.getByRole("img", { name: "Working" })).toBeTruthy();
  expect(screen.getByText("Needs you:")).toBeTruthy();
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
