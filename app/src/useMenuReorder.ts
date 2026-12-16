// Dragging a team or a folder up or down in the This Mac menu (Paper "Projects in folders", C: drag to reorder).
// Pointer events, not HTML drag and drop: the window's own drop handling would take it.
import { useEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";
import type { Ref } from "./folders";

/** How far the pointer moves before a press is a drag, in points (as useAgentDrag). */
const START = 6;

/** Where a release would drop: in front of `before` (null: after the machine's last row), or into the folder `into`.
 *  `line`: the row the 2 px line is drawn on, at its top, or at the bottom of `after`. */
export type Target = { before: Ref | null; into?: string; line?: string; after?: string };
type Press = { id: number; key: string; group: HTMLElement; x: number; y: number; captured: boolean;
  rows: { el: HTMLElement; top: number; bottom: number }[] };

const refOf = (key: string): Ref => (key.startsWith("folder:") ? { folder: key.slice(7) } : { team: key.slice(5) });

/** Handlers for the menu's list of rows. Each row is an element with `data-reorder` ("team:<name>" or "folder:<name>"),
 *  `data-in` (the folder holding it, when open) inside a `data-machine` group: a drag never leaves its machine. */
export function useMenuReorder(onDrop: (dragged: Ref, target: Target) => void) {
  const [drag, setDrag] = useState<{ key: string; machine: string; dx: number; dy: number } | null>(null);
  const [target, setTarget] = useState<Target | null>(null);
  const press = useRef<Press | null>(null);
  const box = useRef<HTMLElement | null>(null);
  const swallow = useRef(false); // the click after a drag selects nothing and keeps the menu open

  const targetAt = (p: Press, x: number, y: number): Target | null => {
    const menu = box.current?.closest(".ui-menu")?.getBoundingClientRect();
    if (!menu || x < menu.left || x >= menu.right || y < menu.top || y >= menu.bottom) return null;
    const at = p.rows.findIndex((r) => y >= r.top && y < r.bottom);
    if (at < 0 || p.rows[at].el.closest("[data-machine]") !== p.group) return null;
    const row = p.rows[at], key = row.el.dataset.reorder!;
    const team = p.key.startsWith("team:");
    if (team && key.startsWith("folder:")) return { before: null, into: key.slice(7) }; // a team held over a folder
    if (y < (row.top + row.bottom) / 2) return { before: refOf(key), line: key };
    const mine = p.rows.filter((r) => r.el.closest("[data-machine]") === p.group);
    let i = mine.indexOf(row) + 1;
    if (!team) while (mine[i]?.el.dataset.in) i++; // a folder lands between top-level items
    const next = mine[i]?.el.dataset.reorder;
    return next ? { before: refOf(next), line: next } : { before: null, after: mine[mine.length - 1].el.dataset.reorder };
  };

  const end = () => {
    const p = press.current;
    press.current = null;
    setDrag(null);
    setTarget(null);
    if (!p?.captured) return;
    swallow.current = true;
    try {
      box.current?.releasePointerCapture?.(p.id);
    } catch {
      /* already gone */
    }
  };

  // Esc during a drag cancels it and leaves the menu open: caught before the menu's own Escape.
  useEffect(() => {
    if (!drag) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopPropagation();
      end();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [drag]); // eslint-disable-line react-hooks/exhaustive-deps

  const props = {
    "data-reorder-list": true,
    onPointerDown: (e: ReactPointerEvent<HTMLElement>) => {
      swallow.current = false;
      const row = (e.target as HTMLElement).closest<HTMLElement>("[data-reorder]");
      const group = row?.closest<HTMLElement>("[data-machine]");
      if (!row || !group || (e.target as HTMLElement).closest(".ui-menu-second, [data-popover], .ui-menu-field") || e.button !== 0
        || e.metaKey || e.ctrlKey || e.altKey || e.shiftKey) return;
      box.current = e.currentTarget;
      press.current = { id: e.pointerId, key: row.dataset.reorder!, group, x: e.clientX, y: e.clientY, captured: false, rows: [] };
    },
    onPointerMove: (e: ReactPointerEvent<HTMLElement>) => {
      const p = press.current;
      if (!p || e.pointerId !== p.id) return;
      if (!p.captured) {
        if (Math.hypot(e.clientX - p.x, e.clientY - p.y) < START) return;
        p.captured = true;
        // where each row sits now: the dragged one then moves with the pointer
        p.rows = [...e.currentTarget.querySelectorAll<HTMLElement>("[data-reorder]")].map((el) => {
          const r = el.getBoundingClientRect();
          return { el, top: r.top, bottom: r.bottom };
        });
        try {
          e.currentTarget.setPointerCapture?.(p.id);
        } catch {
          /* the pointer is already up */
        }
      }
      setDrag({ key: p.key, machine: p.group.dataset.machine!, dx: e.clientX - p.x, dy: e.clientY - p.y });
      setTarget(targetAt(p, e.clientX, e.clientY));
    },
    onPointerUp: (e: ReactPointerEvent<HTMLElement>) => {
      const p = press.current;
      if (!p || e.pointerId !== p.id) return;
      const t = p.captured ? targetAt(p, e.clientX, e.clientY) : null;
      end();
      if (t) onDrop(refOf(p.key), t);
    },
    onPointerCancel: end,
    onLostPointerCapture: () => press.current?.captured && end(),
    onClickCapture: (e: React.MouseEvent) => {
      if (!swallow.current) return;
      swallow.current = false;
      e.preventDefault();
      e.stopPropagation();
    },
  };
  return { drag, target, props };
}
