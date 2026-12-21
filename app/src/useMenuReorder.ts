// Dragging a team or a folder up or down in the This Mac menu (Paper "Projects in folders", C: drag to reorder).
// Pointer events, not HTML drag and drop: the window's own drop handling would take it.
import { useEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";
import type { Ref } from "./folders";

/** How far the pointer moves before a press is a drag, in points (as useAgentDrag). */
const START = 6;
/** Near the menu's top or bottom edge, in points, a drag scrolls it by STEP on each move. */
const EDGE = 24, STEP = 8;

/** Where a release would drop: in front of `before` (null: after the machine's last row), or into the folder `into`.
 *  `line`: the row the 2 px line is drawn on, at its top, or at the bottom of `after`. */
export type Target = { before: Ref | null; into?: string; line?: string; after?: string };
type Press = { id: number; key: string; group: HTMLElement; x: number; y: number; captured: boolean;
  rows: { el: HTMLElement; top: number; bottom: number }[]; scroll: number };

const refOf = (key: string): Ref => (key.startsWith("folder:") ? { folder: key.slice(7) } : { team: key.slice(5) });

/** Handlers for the menu's list of rows. Each row is an element with `data-reorder` ("team:<name>" or "folder:<name>"),
 *  `data-in` (the folder holding it, when open) inside a `data-machine` group: a drag never leaves its machine. */
export function useMenuReorder(onDrop: (dragged: Ref, target: Target) => void) {
  const [drag, setDrag] = useState<{ key: string; machine: string } | null>(null);
  const [target, setTarget] = useState<Target | null>(null);
  const press = useRef<Press | null>(null);
  const box = useRef<HTMLElement | null>(null);
  const swallow = useRef(false); // the click after a drag selects nothing and keeps the menu open

  const scroller = () => box.current?.closest<HTMLElement>(".ui-menu-scroll") ?? null;
  const targetAt = (p: Press, x: number, y: number): Target | null => {
    const menu = scroller()?.getBoundingClientRect();
    if (!menu || x < menu.left || x >= menu.right || y < menu.top || y >= menu.bottom) return null;
    y += (scroller()?.scrollTop ?? 0) - p.scroll; // rows were measured before the menu scrolled
    const at = p.rows.findIndex((r) => y >= r.top && y < r.bottom);
    if (at < 0 || p.rows[at].el.closest("[data-machine]") !== p.group) return null;
    const row = p.rows[at], key = row.el.dataset.reorder!;
    const team = p.key.startsWith("team:");
    if (team && key.startsWith("folder:")) // a team held over a folder goes into it; over its top quarter, above it
      return y < row.top + (row.bottom - row.top) / 4 ? { before: refOf(key), line: key } : { before: null, into: key.slice(7) };
    if (y < (row.top + row.bottom) / 2) return { before: refOf(key), line: key };
    const mine = p.rows.filter((r) => r.el.closest("[data-machine]") === p.group);
    let i = mine.indexOf(row) + 1;
    if (!team) while (mine[i]?.el.dataset.in) i++; // a folder lands between top-level items
    const next = mine[i]?.el.dataset.reorder;
    return next ? { before: refOf(next), line: next } : { before: null, after: mine[mine.length - 1].el.dataset.reorder };
  };

  /** `how`: released (its click follows now), cancelled by Esc (a click follows the release, wherever it is), or
   *  cancelled by the system (no click follows). The swallow flag never outlives the click it is for. */
  const end = (how: "up" | "esc" | "cancel") => {
    const p = press.current;
    press.current = null;
    setDrag(null);
    setTarget(null);
    if (!p?.captured) return;
    swallow.current = how !== "cancel";
    const clear = () => setTimeout(() => (swallow.current = false));
    if (how === "up") clear();
    else if (how === "esc") window.addEventListener("pointerup", clear, { once: true, capture: true });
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
      end("esc");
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
      press.current = { id: e.pointerId, key: row.dataset.reorder!, group, x: e.clientX, y: e.clientY, captured: false, rows: [], scroll: 0 };
    },
    onPointerMove: (e: ReactPointerEvent<HTMLElement>) => {
      delete e.currentTarget.dataset.settled;
      const p = press.current;
      if (!p || e.pointerId !== p.id) return;
      if (!p.captured) {
        if (Math.hypot(e.clientX - p.x, e.clientY - p.y) < START) return;
        p.captured = true;
        p.scroll = scroller()?.scrollTop ?? 0;
        // where each row sits now: the dragged one only lifts, so these stay true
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
      const menu = scroller(), edge = menu?.getBoundingClientRect();
      if (menu && edge && menu.scrollHeight > menu.clientHeight) { // near an edge a menu that scrolls does, to reach a row out of view
        if (e.clientY > edge.bottom - EDGE) menu.scrollTop += STEP;
        else if (e.clientY < edge.top + EDGE) menu.scrollTop -= STEP;
      }
      setDrag({ key: p.key, machine: p.group.dataset.machine! });
      setTarget(targetAt(p, e.clientX, e.clientY));
    },
    onPointerUp: (e: ReactPointerEvent<HTMLElement>) => {
      const p = press.current;
      if (!p || e.pointerId !== p.id) return;
      const t = p.captured ? targetAt(p, e.clientX, e.clientY) : null;
      if (p.captured) e.currentTarget.dataset.settled = ""; // WebKit keeps a moved row's hover until the pointer moves
      end("up");
      if (t) onDrop(refOf(p.key), t);
    },
    onPointerCancel: () => end("cancel"),
    onLostPointerCapture: () => press.current?.captured && end("cancel"),
    onClickCapture: (e: React.MouseEvent) => {
      if (!swallow.current) return;
      swallow.current = false;
      e.preventDefault();
      e.stopPropagation();
    },
  };
  return { drag, target, props };
}
