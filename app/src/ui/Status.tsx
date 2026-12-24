import { useEffect, useRef, useState, type ReactNode } from "react";
import { IconButton } from "./Controls";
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

export type Mark = "checking" | "pending" | "done" | "needs" | "note" | "failed" | "limit";
const INK: Record<Exclude<Mark, "checking" | "pending">, string> = {
  done: "var(--color-working)", needs: "var(--color-needs-you)", note: "var(--color-note-text)", failed: "var(--color-needs-you)",
  limit: "var(--color-text-mute)",
};

/** Paper StatusMark: the one 14 × 14 marker for each state, each its own shape so colour is never the only cue. Use it
 *  instead of a typed ✓, ×, ✕, ! or ◌. `limit`: not allowed, as intended, so a mute × and never coral. `inLine`: as high
 *  as a 14 px line, so it sits on the first line of text that wraps. Silent unless `label` names it for a screen reader. */
export function StatusMark({ state, label, inLine }: { state: Mark; label?: string; inLine?: boolean }) {
  const box = `ui-mark${inLine ? " in-line" : ""}`;
  if (state === "checking" || state === "pending") {
    return <span className={box}><Spinner kind={state} label={label ?? null} /></span>;
  }
  const ink = INK[state];
  return (
    <span className={box}>
      <svg width="14" height="14" viewBox="0 0 14 14" fill="none" stroke={ink} strokeWidth="2" strokeLinecap="round" strokeLinejoin="round"
        {...(label ? { role: "img", "aria-label": label } : { "aria-hidden": true })}>
        {state === "done" && <path d="M2.5 7.5l3 3 6-7" />}
        {state === "failed" && <><circle cx="7" cy="7" r="6" strokeWidth="1.5" /><path d="M5 5l4 4M9 5l-4 4" strokeWidth="1.5" /></>}
        {state === "limit" && <path d="M3.5 3.5l7 7M10.5 3.5l-7 7" strokeWidth="1.5" />}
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
 *  `twoLine` the label is a 600 title and the detail its own line under it. `action`: a TextAction sm or a small key at
 *  the end, which doesn't make the row taller. `opens`: a › at the end, for a row that opens more. */
export function CheckRow({ state, children, detail, twoLine, action, opens }: {
  state: Check; children: ReactNode; detail?: ReactNode; twoLine?: boolean; action?: ReactNode; opens?: boolean;
}) {
  return (
    <div className={`ui-check ${state}${twoLine ? " two-line" : ""}`}>
      <span className="mark"><StatusMark state={MARK[state]} /></span>
      <span className="sr-only">{SAID[state]}: </span>
      {twoLine
        ? <span className="text"><span className="title">{coded(children)}</span>{detail && <span className="detail">{coded(detail)}</span>}</span>
        : <span className="text">{coded(children)}{detail && <> <span className="detail">{coded(detail)}</span></>}</span>}
      {action && <span className="action">{action}</span>}
      {opens && <span className="opens" aria-hidden="true">›</span>}
    </div>
  );
}

/** Paper Notice: a short message after an action, its mark saying what happened. It goes by itself after 8 s, or 10 s
 *  with an `action` such as Undo (a TextAction sm) or with two, `actionBelow`, which stand under the message so it keeps
 *  its width; `ms` overrides that, 0 keeps it. The wait pauses while the pointer
 *  or keyboard focus is on it and starts again in full when they leave. × or Escape (focus on the notice) closes it. */
export function Notice({ children, onDone, action, actionBelow, state = "done", ms }: {
  children: ReactNode;
  onDone: () => void;
  action?: ReactNode;
  actionBelow?: ReactNode;
  state?: "done" | "failed" | "note" | "needs";
  ms?: number;
}) {
  const wait = ms ?? (action || actionBelow ? 10_000 : 8000);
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
    <div className={`notice${actionBelow ? " tall" : ""}`} role="status" onMouseEnter={hold(1)} onMouseLeave={hold(-1)}
      onFocus={(e) => !e.currentTarget.contains(e.relatedTarget as Node) && hold(1)()}
      onBlur={(e) => !e.currentTarget.contains(e.relatedTarget as Node) && hold(-1)()}
      onKeyDown={(e) => {
        if (e.key !== "Escape") return;
        e.stopPropagation();
        done.current();
      }}>
      <StatusMark state={state} inLine={!!actionBelow} />
      {actionBelow
        ? <div className="notice-lines"><div className="notice-text">{coded(children)}</div><div className="below">{actionBelow}</div></div>
        : <div className="notice-text">{coded(children)}</div>}
      {action}
      <IconButton icon="close" onClick={() => done.current()} />
    </div>
  );
}

/** The dark frame around a terminal: a header (title, `aside` such as "⌘L to leave", then `action`, a TextAction sm),
 *  the body, and `foot` under it. `focused`: typing goes to the terminal, so the frame has the focus ring; false also
 *  hides `aside`, the hint for leaving it. Leave it out where `aside` is another note, such as "Read at 14:20". */
export function TerminalFrame({ title = "Terminal", aside, action, foot, focused, children }:
  { title?: ReactNode; aside?: ReactNode; action?: ReactNode; foot?: ReactNode; focused?: boolean; children: ReactNode }) {
  return (
    <section className={`ui-terminal${focused ? " focused" : ""}`}>
      <header className="ui-terminal-head"><span className="title">{title}</span>{aside && focused !== false && <span className="aside">{aside}</span>}{action}</header>
      <div className="ui-terminal-body">{children}</div>
      {foot}
    </section>
  );
}

/** Assieme's "A", beside the lines Assieme says. */
export const AssiemeBadge = () => <span className="ui-badge" role="img" aria-label="Assieme">A</span>;

/** A sentence whose `quoted` parts are commands, set in code. */
export const withCode = (text: string) => text.split("`").map((part, i) => (i % 2 ? <code key={i}>{part}</code> : part));

/** The shared parts' own texts: a plain string gets `withCode`; anything else is drawn as it comes. */
export const coded = (text: ReactNode) => (typeof text === "string" ? withCode(text) : text);
