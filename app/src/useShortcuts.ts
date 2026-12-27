// The main window's keys (spec "Keyboard and command palette"). ⌘K, ⌘L (back to the list), ⌃⌘S (hide the list) and ⌘⇧L (mark for follow-up)
// work everywhere, even in a text field or a terminal; the others only while neither has focus, so ⌘3 in the reply field stays the field's. A
// sheet open on top keeps its keys.
import { useEffect, useRef } from "react";

export type Shortcuts = { palette(): void; list(): void; agent(i: number): void; needsYou(): void; newTeam(): void; settings(): void;
  /** ⌘⌥1–5: Team overview, All terminals, Board, Activity, Findings. */
  view?(i: number): void;
  /** ⌘⌥R: review changes. */
  review?(): void;
  /** ⌘⇧M: send held messages now. */
  sendHeld?(): void;
  /** ⌘⇧L: mark the open agent for follow-up, or remove the mark. */
  mark?(): void;
  /** ⌃⌘S: hide the list, or show it again. */
  toggleList?(): void };

/** A text field, a menu or a terminal (xterm types through a hidden textarea) has focus. */
export function typing(el: Element | null) {
  if (!el) return false;
  return el.matches("input:not([type='radio']), textarea, select, [contenteditable=''], [contenteditable='true']") || !!el.closest("[data-terminal]");
}

export function useShortcuts(handlers: Shortcuts, enabled = true) {
  const h = useRef(handlers);
  h.current = handlers;
  useEffect(() => {
    if (!enabled) return;
    const onKey = (e: KeyboardEvent) => {
      if (!e.metaKey || document.querySelector("[aria-modal='true']")) return;
      const key = e.key.toLowerCase();
      const run = (f: () => void) => { e.preventDefault(); e.stopPropagation(); f(); };
      if (e.ctrlKey) {
        if (e.code === "KeyS" && !e.altKey && !e.shiftKey && h.current.toggleList) run(() => h.current.toggleList!());
        return;
      }
      if (key === "k" && !e.altKey && !e.shiftKey) return run(() => h.current.palette());
      if (key === "l" && e.shiftKey && !e.altKey && h.current.mark) return run(() => h.current.mark!());
      if (key === "l" && !e.altKey && !e.shiftKey) return run(() => h.current.list()); // Escape is left alone: agents use it to interrupt
      if (typing(document.activeElement)) return; // the terminal, the reply and hint fields keep every other key
      // ⌥ changes e.key on a Mac keyboard (⌥1 is "¡"), so the views go by the physical key.
      if (e.altKey && !e.shiftKey) {
        const digit = /^Digit([1-5])$/.exec(e.code)?.[1];
        if (digit && h.current.view) return run(() => h.current.view!(Number(digit) - 1));
        if (e.code === "KeyR" && h.current.review) return run(() => h.current.review!());
        return;
      }
      if (e.shiftKey) {
        if (e.code === "KeyM" && h.current.sendHeld) return run(() => h.current.sendHeld!());
        return;
      }
      if (e.altKey) return;
      if (/^[1-4]$/.test(key) && document.activeElement?.closest("[data-move-keys]")) return; // they move the Board's card
      if (/^[1-9]$/.test(key)) return run(() => h.current.agent(Number(key) - 1));
      if (key === "j") return run(() => h.current.needsYou());
      if (key === "n") return run(() => h.current.newTeam());
      if (key === ",") return run(() => h.current.settings());
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [enabled]);
}
