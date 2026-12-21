// Dragging a Board card to another column (Paper "Board: dragging a card to Done"). Pointer events, not HTML drag and
// drop: the window's own drop handling takes every drag before the page sees it.
import { useEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";

/** How far the pointer moves before a press is a drag, in points (as useAgentDrag). */
const START = 6;

type Press = { id: number; card: HTMLElement; x: number; y: number; lifted: HTMLElement | null };

/** Handlers for the element around the columns: each card carries `data-card-id`, each column `data-column`. */
export function useCardDrag(onDrop: (card: string, column: string) => void) {
  const [drag, setDrag] = useState<{ id: string; height: number } | null>(null);
  const [over, setOver] = useState<string | null>(null);
  const press = useRef<Press | null>(null);

  const end = () => {
    press.current?.lifted?.remove();
    press.current = null;
    setDrag(null);
    setOver(null);
  };
  useEffect(() => () => press.current?.lifted?.remove(), []);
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
  }, [drag]);

  const columnAt = (box: HTMLElement, x: number, y: number) =>
    [...box.querySelectorAll<HTMLElement>("[data-column]")].find((c) => {
      const r = c.getBoundingClientRect();
      return x >= r.left && x < r.right && y >= r.top && y < r.bottom;
    })?.dataset.column ?? null;

  const props = {
    onPointerDown: (e: ReactPointerEvent<HTMLElement>) => {
      const t = e.target as HTMLElement;
      const card = t.closest<HTMLElement>("[data-card-id]");
      if (!card || t.closest("button, a, input, textarea, [role=menu]") || e.button !== 0 || e.metaKey || e.ctrlKey || e.altKey || e.shiftKey) return;
      press.current = { id: e.pointerId, card, x: e.clientX, y: e.clientY, lifted: null };
    },
    onPointerMove: (e: ReactPointerEvent<HTMLElement>) => {
      const p = press.current;
      if (!p || e.pointerId !== p.id) return;
      if (!p.lifted) {
        if (Math.hypot(e.clientX - p.x, e.clientY - p.y) < START) return;
        try {
          e.currentTarget.setPointerCapture?.(p.id);
        } catch {
          /* the pointer is already up */
        }
        const at = p.card.getBoundingClientRect();
        p.lifted = p.card.cloneNode(true) as HTMLElement;
        p.lifted.removeAttribute("data-testid");
        p.lifted.removeAttribute("data-card-id");
        p.lifted.setAttribute("aria-hidden", "true");
        p.lifted.inert = true;
        p.lifted.classList.add("lifted");
        Object.assign(p.lifted.style, { left: `${at.left}px`, top: `${at.top}px`, width: `${at.width}px` });
        e.currentTarget.append(p.lifted);
        setDrag({ id: p.card.dataset.cardId!, height: at.height });
      }
      p.lifted.style.translate = `${e.clientX - p.x}px ${e.clientY - p.y}px`;
      setOver(columnAt(e.currentTarget, e.clientX, e.clientY));
    },
    onPointerUp: (e: ReactPointerEvent<HTMLElement>) => {
      const p = press.current;
      if (!p || e.pointerId !== p.id) return;
      const to = p.lifted && columnAt(e.currentTarget, e.clientX, e.clientY);
      end();
      if (to) onDrop(p.card.dataset.cardId!, to);
    },
    onPointerCancel: end,
    onLostPointerCapture: end,
  };
  return { drag, over, props };
}
