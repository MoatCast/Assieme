// Dragging an agent's row out of the list opens its own window under the pointer (Paper "More windows 5").
import { useEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";
import { agentDrag, agentDrop } from "./bridge";

/** How far the pointer moves before a press is a drag, in points. */
const START = 6;

type Press = { id: number; role: string; x: number; y: number; captured: boolean; outside: boolean };

/** Handlers for `.agent-sections`, which stays mounted while rows move between sections. `dragging`: the row being dragged. */
export function useAgentDrag(team: string | null) {
  const [dragging, setDragging] = useState<string | null>(null);
  const press = useRef<Press | null>(null);
  const box = useRef<HTMLElement | null>(null);
  // Every call waits for the one before, so a drop never overtakes the window being made.
  const chain = useRef<Promise<unknown>>(Promise.resolve());
  const making = useRef(false); // an agent_drag is queued or under way: one at a time
  const again = useRef(false); // the pointer moved meanwhile: send the last position once it answers
  const open = useRef(false); // a window was asked for and not yet dropped
  const swallow = useRef(false); // the click after a drag selects nothing
  const after = (call: () => Promise<unknown>) => (chain.current = chain.current.then(call).catch(() => {}));

  const drag = (role: string) => {
    open.current = true;
    if (making.current) return void (again.current = true);
    making.current = true;
    void after(() => agentDrag(team!, role)).finally(() => {
      making.current = false;
      if (!again.current) return;
      again.current = false;
      if (press.current?.outside) drag(press.current.role);
    });
  };
  const drop = (keep: boolean) => {
    if (!open.current) return;
    open.current = false;
    again.current = false;
    void after(() => agentDrop(keep));
  };
  const end = () => {
    const p = press.current;
    press.current = null;
    setDragging(null);
    if (p?.captured) {
      swallow.current = true;
      try {
        box.current?.releasePointerCapture?.(p.id);
      } catch {
        /* already gone */
      }
    }
  };
  const cancel = () => {
    if (!press.current) return;
    drop(false);
    end();
  };

  // Esc is the agent's key otherwise: caught before the terminal's, and stopped there.
  useEffect(() => {
    if (!dragging) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopPropagation();
      cancel();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [dragging]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => () => drop(false), []); // eslint-disable-line react-hooks/exhaustive-deps

  const props = {
    onPointerDown: (e: ReactPointerEvent<HTMLElement>) => {
      swallow.current = false;
      const t = e.target as HTMLElement;
      const row = t.closest<HTMLElement>("[data-entry^='agent:']");
      if (!team || !row || t.closest(".row-flag") || e.button !== 0 || e.metaKey || e.ctrlKey || e.altKey || e.shiftKey) return;
      box.current = e.currentTarget;
      press.current = { id: e.pointerId, role: row.dataset.entry!.slice("agent:".length), x: e.clientX, y: e.clientY, captured: false, outside: false };
    },
    onPointerMove: (e: ReactPointerEvent<HTMLElement>) => {
      const p = press.current;
      if (!p || e.pointerId !== p.id) return;
      if (!p.captured) {
        if (Math.hypot(e.clientX - p.x, e.clientY - p.y) < START) return;
        p.captured = true;
        try {
          e.currentTarget.setPointerCapture?.(p.id);
        } catch {
          /* the pointer is already up */
        }
        setDragging(p.role);
      }
      const outside = e.clientX < 0 || e.clientY < 0 || e.clientX >= window.innerWidth || e.clientY >= window.innerHeight;
      if (outside) {
        p.outside = true;
        drag(p.role);
      } else if (p.outside) {
        p.outside = false;
        drop(false);
      }
    },
    onPointerUp: (e: ReactPointerEvent<HTMLElement>) => {
      const p = press.current;
      if (!p || e.pointerId !== p.id) return;
      if (p.outside) drop(true);
      end();
    },
    onPointerCancel: cancel,
    onLostPointerCapture: cancel,
    onClickCapture: (e: React.MouseEvent) => {
      if (!swallow.current) return;
      swallow.current = false;
      e.preventDefault();
      e.stopPropagation();
    },
  };
  return { dragging, props };
}
