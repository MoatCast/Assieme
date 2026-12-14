import { useEffect, useRef, useState, type ReactNode } from "react";
import { TextAction } from "./Key";
import "./ui.css";

/** Assieme at work: a stage-blue arc on the border track (Paper row "builder-3, Assieme checking"). Still under Reduce Motion. */
export function Spinner({ label = "Working" }: { label?: string | null }) {
  return (
    <svg className="ui-spinner" width="14" height="14" viewBox="0 0 14 14" {...(label ? { role: "img", "aria-label": label } : { "aria-hidden": true })}>
      <circle cx="7" cy="7" r="5.5" fill="none" stroke="var(--color-border-strong)" strokeWidth="2" />
      <path d="M7 1.5 A5.5 5.5 0 0 1 12.5 7" fill="none" stroke="var(--color-assieme)" strokeWidth="2" />
    </svg>
  );
}

export type Check = "done" | "failed" | "warn" | "running" | "pending";
const MARK: Record<Check, ReactNode> = { done: "✓", failed: "×", warn: "!", running: <Spinner label={null} />, pending: "" };
const SAID: Record<Check, string> = { done: "Done", failed: "Failed", warn: "Needs you", running: "In progress", pending: "Not started" };

/** One line of a checklist (Ready check, connecting a machine, installing). `detail` is quieter text after it. */
export function CheckRow({ state, children, detail }: { state: Check; children: ReactNode; detail?: ReactNode }) {
  return (
    <div className={`ui-check ${state}`}>
      <span className="mark" aria-hidden="true">{MARK[state]}</span>
      <span className="sr-only">{SAID[state]}: </span>
      <span>{children}{detail && <> <span className="detail">{detail}</span></>}</span>
    </div>
  );
}

/** The result of an action ("✓ Sent to planner at 14:33"), with Undo while it can be taken back. It closes itself after
 *  `duration` ms (the 5 s an answer is held), or stays when `duration` is 0. */
export function Toast({ children, onUndo, onClose, duration = 5000 }:
  { children: ReactNode; onUndo?: () => void; onClose: () => void; duration?: number }) {
  const close = useRef(onClose);
  close.current = onClose; // a new onClose each render must not restart the timer
  const [held, setHeld] = useState(0); // hover and focus inside hold it open; leaving starts the full time again
  useEffect(() => {
    if (!duration || held) return;
    const t = setTimeout(() => close.current(), duration);
    return () => clearTimeout(t);
  }, [duration, held]);
  const hold = (d: number) => () => setHeld((n) => Math.max(0, n + d));
  return (
    <div className="ui-toast" role="status" onMouseEnter={hold(1)} onMouseLeave={hold(-1)}
      onFocus={hold(1)} onBlur={(e) => !e.currentTarget.contains(e.relatedTarget as Node) && hold(-1)()}>
      <span>{children}</span>
      {onUndo && <TextAction onClick={() => { onUndo(); onClose(); }}>Undo</TextAction>}
    </div>
  );
}

/** The dark frame around a terminal: a small header (title, then `aside` such as "⌘L to leave"), the body, and `foot` under it. */
export function TerminalFrame({ title = "Terminal", aside, foot, children }: { title?: ReactNode; aside?: ReactNode; foot?: ReactNode; children: ReactNode }) {
  return (
    <section className="ui-terminal">
      <header className="ui-terminal-head"><span className="title">{title}</span>{aside}</header>
      <div className="ui-terminal-body">{children}</div>
      {foot}
    </section>
  );
}

/** Assieme's "A", beside the lines Assieme says. */
export const AssiemeBadge = () => <span className="ui-badge" role="img" aria-label="Assieme">A</span>;

/** The notice from Paper "v2 — Board: after merge": a raised card with a tick. It goes by itself after `ms`. */
export function Notice({ children, ms, onDone, action }: {
  children: ReactNode;
  ms: number;
  onDone: () => void;
  action?: ReactNode;
}) {
  const done = useRef(onDone);
  done.current = onDone;
  useEffect(() => {
    const t = setTimeout(() => done.current(), ms);
    return () => clearTimeout(t);
  }, [ms]); // a new message gets a new `key`; a re-render must not restart the wait
  return (
    <div className="notice" role="status">
      <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true"><path d="M3 8.5l3 3 7-7" fill="none" stroke="var(--color-working)" strokeWidth="2" strokeLinecap="round" /></svg>
      <div className="notice-text">{children}</div>
      {action}
    </div>
  );
}

/** A sentence whose `quoted` parts are commands, set in code. */
export const withCode = (text: string) => text.split("`").map((part, i) => (i % 2 ? <code key={i}>{part}</code> : part));
