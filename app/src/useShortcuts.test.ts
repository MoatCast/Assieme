import { fireEvent, renderHook } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { useShortcuts } from "./useShortcuts";

afterEach(() => { document.body.innerHTML = ""; });

const handlers = () => ({ palette: vi.fn(), list: vi.fn(), agent: vi.fn(), needsYou: vi.fn(), newTeam: vi.fn(), settings: vi.fn(), view: vi.fn(), review: vi.fn(), sendHeld: vi.fn(), mark: vi.fn() });

test("⌘⌥1–4, ⌘⌥R and ⌘⇧M act from the list, by physical key", () => {
  const h = handlers();
  renderHook(() => useShortcuts(h));
  fireEvent.keyDown(window, { key: "¡", code: "Digit1", metaKey: true, altKey: true });
  fireEvent.keyDown(window, { key: "®", code: "KeyR", metaKey: true, altKey: true });
  fireEvent.keyDown(window, { key: "M", code: "KeyM", metaKey: true, shiftKey: true });
  expect(h.view).toHaveBeenCalledWith(0);
  expect(h.review).toHaveBeenCalled();
  expect(h.sendHeld).toHaveBeenCalled();
});

test("in a text field or the terminal only ⌘K, ⌘L and ⌘⇧L work: ⌘⇧M and the views stay the field's", () => {
  const h = handlers();
  renderHook(() => useShortcuts(h));
  const field = document.body.appendChild(document.createElement("textarea"));
  field.focus();
  fireEvent.keyDown(field, { key: "M", code: "KeyM", metaKey: true, shiftKey: true });
  fireEvent.keyDown(field, { key: "¡", code: "Digit1", metaKey: true, altKey: true });
  fireEvent.keyDown(field, { key: "k", code: "KeyK", metaKey: true });
  expect(h.sendHeld).not.toHaveBeenCalled();
  expect(h.view).not.toHaveBeenCalled();
  expect(h.palette).toHaveBeenCalled();
  fireEvent.keyDown(field, { key: "l", code: "KeyL", metaKey: true });
  expect(h.list).toHaveBeenCalled();
});

test("⌘⇧L marks the agent, also from the terminal, and no longer goes back to the list", () => {
  const h = handlers();
  renderHook(() => useShortcuts(h));
  const field = document.body.appendChild(document.createElement("textarea"));
  field.focus();
  fireEvent.keyDown(field, { key: "L", code: "KeyL", metaKey: true, shiftKey: true });
  expect(h.mark).toHaveBeenCalledTimes(1);
  expect(h.list).not.toHaveBeenCalled();
});

test("a focused radio takes no text, so ⌘1 to ⌘9 still open agents", () => {
  const h = handlers();
  renderHook(() => useShortcuts(h));
  const radio = document.body.appendChild(document.createElement("input"));
  radio.type = "radio";
  radio.focus();
  fireEvent.keyDown(radio, { key: "2", code: "Digit2", metaKey: true });
  expect(h.agent).toHaveBeenCalledWith(1);
});
