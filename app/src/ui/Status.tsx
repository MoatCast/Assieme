import { useEffect, useRef, useState, type ReactNode } from "react";
import { IconButton } from "./Controls";
import { TextAction } from "./Key";
import "./ui.css";

/** Paper Spinner. `checking`: Assieme at work, a stage-blue arc on the border track that turns (still under Reduce
 *  Motion). `pending`: not started, a still dashed ring in text-mute. */
export function Spinner({ label = "Working", kind = "checking" }: { label?: string | null; kind?: "checking" | "pending" }) {
  const pending = kind === "pending";
  return (
    <svg className={`ui-spinner${pending ? " pending" : ""}`} width="14" height="14" viewBox="0 0 14 14"
      {...(label ? { role: "img", "aria-label": label } : { "aria-hidden": true })}>
      <circle cx="7" cy="7" r="5.5" fill="none" stroke={pending ? "var(--color-text-mute)" : "var(--color-border-strong)"}
        strokeWidth={pending ? 1.5 : 2} strokeDasharray={pending ? "2.6 1.72" : undefined} />
      {!pending && <path d="M7 1.5 A5.5 5.5 0 0 1 12.5 7" fill="none" stroke="var(--color-assieme)" strokeWidth="2" />}
    </svg>
  );
}

export type Mark = "checking" | "pending" | "done" | "needs" | "note" | "failed";
const INK: Record<"done" | "needs" | "note" | "failed", string> = {
  done: "var(--color-working)", needs: "var(--color-needs-you)", note: "var(--color-note-text)", failed: "var(--color-needs-you)",
};

/** Paper StatusMark: the one 14 × 14 marker for each state, each its own shape so colour is never the only cue. Use it
 *  instead of a typed ✓, ×, ✕, ! or ◌. Silent unless `label` names it for a screen reader. */
export function StatusMark({ state, label }: { state: Mark; label?: string }) {
  if (state === "checking" || state === "pending") {
    return <span className="ui-mark"><Spinner kind={state} label={label ?? null} /></span>;
  }
  const ink = INK[state];
  return (
    <span className="ui-mark">
      <svg width="14" height="14" viewBox="0 0 14 14" fill="none" stroke={ink} strokeWidth="2" strokeLinecap="round" strokeLinejoin="round"
        {...(label ? { role: "img", "aria-label": label } : { "aria-hidden": true })}>
        {state === "done" && <path d="M2.5 7.5l3 3 6-7" />}
        {state === "failed" && <><circle cx="7" cy="7" r="6" strokeWidth="1.5" /><path d="M5 5l4 4M9 5l-4 4" strokeWidth="1.5" /></>}
        {state === "needs" && <>
          <rect x="1" y="1" width="12" height="12" rx="3" fill={ink} stroke="none" />
          <path d="M7 3.8v3.6" stroke="var(--color-ground)" strokeWidth="1.75" />
          <circle cx="7" cy="10.1" r="1" fill="var(--color-ground)" stroke="none" />
        </>}
        {state === "note" && <><circle cx="7" cy="7" r="6" strokeWidth="1.5" /><circle cx="7" cy="7" r="1.75" fill={ink} stroke="none" /></>}
      </svg>
    </span>
  );
}

export type Check = "done" | "failed" | "warn" | "note" | "running" | "pending";
const MARK: Record<Check, Mark> = { done: "done", failed: "failed", warn: "needs", note: "note", running: "checking", pending: "pending" };
const SAID: Record<Check, string> = { done: "Done", failed: "Failed", warn: "Needs you", note: "Note", running: "In progress", pending: "Not started" };

/** One line of a checklist (Ready check, connecting a machine, installing). `detail` is quieter text after it; with
 *  `twoLine` the label is a 600 title and the detail its own line under it. */
export function CheckRow({ state, children, detail, twoLine }: { state: Check; children: ReactNode; detail?: ReactNode; twoLine?: boolean }) {
  return (
    <div className={`ui-check ${state}${twoLine ? " two-line" : ""}`}>
      <span className="mark"><StatusMark state={MARK[state]} /></span>
      <span className="sr-only">{SAID[state]}: </span>
      {twoLine
        ? <span className="text"><span className="title">{children}</span>{detail && <span className="detail">{detail}</span>}</span>
        : <span className="text">{children}{detail && <> <span className="detail">{detail}</span></>}</span>}
    </div>
  );
}

/** Paper Notice: a short message after an action, its mark saying what happened. It goes by itself after 8 s, or 10 s
 *  with an `action` such as Undo (a TextAction sm); `ms` overrides that, 0 keeps it. The wait pauses while the pointer
 *  or keyboard focus is on it and starts again in full when they leave. × or Escape (focus on the notice) closes it. */
export function Notice({ children, onDone, action, state = "done", close = true, ms }: {
  children: ReactNode;
  onDone: () => void;
  action?: ReactNode;
  state?: "done" | "failed" | "note" | "needs";
  /** Off only inside a frame that has its own close. */
  close?: boolean;
  ms?: number;
}) {
  const wait = ms ?? (action ? 10_000 : 8000);
  const done = useRef(onDone);
  done.current = onDone; // a new onDone each render must not restart the wait
  const [held, setHeld] = useState(0);
  useEffect(() => {
    if (!wait || held) return;
    const t = setTimeout(() => done.current(), wait);
    return () => clearTimeout(t);
  }, [wait, held]); // a new message gets a new `key`
  const hold = (d: number) => () => setHeld((n) => Math.max(0, n + d));
  return (
    <div className="notice" role="status" onMouseEnter={hold(1)} onMouseLeave={hold(-1)}
      onFocus={(e) => !e.currentTarget.contains(e.relatedTarget as Node) && hold(1)()}
      onBlur={(e) => !e.currentTarget.contains(e.relatedTarget as Node) && hold(-1)()}
      onKeyDown={(e) => {
        if (e.key !== "Escape") return;
        e.stopPropagation();
        done.current();
      }}>
      <StatusMark state={state} />
      <div className="notice-text">{children}</div>
      {action}
      {close && <IconButton icon="close" onClick={() => done.current()} />}
    </div>
  );
}

/** remove in Cleanup: the older name for a Notice with Undo. `duration` ms (5 s by default, 0 stays). */
export function Toast({ children, onUndo, onClose, duration = 5000 }:
  { children: ReactNode; onUndo?: () => void; onClose: () => void; duration?: number }) {
  return (
    <Notice ms={duration} onDone={onClose}
      action={onUndo && <TextAction size="sm" onClick={() => { onUndo(); onClose(); }}>Undo</TextAction>}>
      {children}
    </Notice>
  );
}

/** The dark frame around a terminal: a header (title, `aside` such as "⌘L to leave", then `action`, a TextAction sm),
 *  the body, and `foot` under it. `focused`: typing goes to the terminal. */
export function TerminalFrame({ title = "Terminal", aside, action, focused, foot, children }:
  { title?: ReactNode; aside?: ReactNode; action?: ReactNode; focused?: boolean; foot?: ReactNode; children: ReactNode }) {
  return (
    <section className={`ui-terminal${focused ? " focused" : ""}`}>
      <header className="ui-terminal-head"><span className="title">{title}</span>{aside && <span className="aside">{aside}</span>}{action}</header>
      <div className="ui-terminal-body">{children}</div>
      {foot}
    </section>
  );
}

/** Assieme's "A", beside the lines Assieme says. */
export const AssiemeBadge = () => <span className="ui-badge" role="img" aria-label="Assieme">A</span>;

/** A sentence whose `quoted` parts are commands, set in code. */
export const withCode = (text: string) => text.split("`").map((part, i) => (i % 2 ? <code key={i}>{part}</code> : part));
