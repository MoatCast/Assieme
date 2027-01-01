// Assieme's line under the Score and Flow (Paper component "HelpedLine") and what it opens: what Assieme did (Paper component
// "FixNote"), the latest three, with the ways to all of them and to their settings.
import type { CSSProperties } from "react";
import { clock } from "./format";
import { noteLayout, type FixNote } from "./teamView";
import { StatusMark, Tooltip, withCode } from "./ui";
import "./FixNotes.css";

/** How it ended, or null: a hint has no outcome, and Assieme can't say "No problems" while an agent waits. */
function result({ kind, result: r, until }: FixNote) {
  if (!r) return null;
  if (kind === "setup") return "Set up";
  if (kind === "watching") return `No problems${until ? `, checked at ${until}` : ""}`;
  return { fixed: "Fixed", checking: until ? `Checking until ${until}` : "Checking", stuck: "Still stuck" }[r];
}
const plain = (text: string) => text.replace(/`/g, "");

/** The whole note in words: "tester, 13:02. Its memory was full, so it was freed before its next task. Fixed" */
export const said = (n: FixNote) => [`${n.role}, ${clock(new Date(n.at))}`, plain(n.text), result(n)].filter(Boolean).join(". ");

const MARK = { fixed: "done", checking: "checking", stuck: "needs" } as const;
export function Note({ note, style }: { note: FixNote; style?: CSSProperties }) {
  const ended = result(note);
  return (
    <li className={`fix-note-item kind-${note.kind}`} style={style}>
      <span className="who">{note.kind === "fix" ? <Tooltip text={note.role} said><code>{note.role}</code></Tooltip> : <b>{note.role}</b>} <time>{note.kind === "watching" ? "Now" : clock(new Date(note.at))}</time></span>
      <Tooltip text={note.text} said><span className="why">{withCode(note.text)}</span></Tooltip>
      {ended && <span className={`fix-result ${note.result}`}><StatusMark state={MARK[note.result!]} />{ended}</span>}
    </li>
  );
}

/** "Assieme helped 3 times today", which opens the notes. It stays one element, so the focus stays on it. */
export function HelpedLine({ words, open, row = false, onOpen }: {
  words: string; open: boolean;
  /** The Score's open row: the button reads "Assieme". */
  row?: boolean;
  /** Absent when there is neither a note nor the link to the fixes: plain words. */
  onOpen?: (open: boolean) => void;
}) {
  if (!onOpen) return <span className="helped"><i className="dot" />{words}</span>;
  return (
    <button type="button" className={`helped${row ? " row" : ""}`} aria-expanded={open} aria-label={words} onClick={() => onOpen(!open)}>
      {!row && <i className="dot" />}<span>{row ? "Assieme" : words}</span>
      <svg width="12" height="12" viewBox="0 0 12 12" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
        <path d={open ? "M3 7.5 6 4.5l3 3" : "M3 4.5 6 7.5l3-3"} /></svg>
    </button>
  );
}

/** `notes`: the ones shown, oldest first; `more`: how many came before them. With `xs` a line joins each to its dot. */
export function FixNotes({ notes, more, xs, trackWidth = 0, stacked = false, fixesOn = true, onActivity, onOpenFixes }: {
  notes: FixNote[]; more: number; xs?: (number | null)[]; trackWidth?: number; stacked?: boolean; fixesOn?: boolean;
  onActivity: () => void;
  /** Absent on a team Assieme only watches. */
  onOpenFixes?: () => void;
}) {
  if (!notes.length && !onOpenFixes) return null;
  // the fixes' notes share the width; the start's stands under its dot at the left, and "Watching" takes the rest and joins "Now"
  const fixes = notes[0]?.kind === "fix";
  const places = xs && !stacked && fixes ? noteLayout(xs, trackWidth) : null;
  const lines = !xs || stacked ? [] : places?.map((p) => p.path) ?? notes.map((n, i) => {
    const x = xs[i];
    if (x === null || (n.kind === "watching" && i > 0 && x < 264)) return null; // no room: the line would enter the other note
    return `M${x} ${n.kind === "watching" ? 16 : 5}V32`;
  });
  const links = (
    <div className="fix-links">
      {notes.length > 0 && <button type="button" className="strong" onClick={onActivity}>See all {more ? `${notes.length + more} ` : ""}in Activity ›</button>}
      {onOpenFixes && <button type="button" onClick={onOpenFixes}>Automatic fixes: {fixesOn ? "on" : "off"} ›</button>}
    </div>
  );
  return (
    <div className={`fix-notes${stacked ? " stacked" : ""}${notes.length ? "" : " bare"}`}>
      {!stacked && links}
      {notes.length > 0 && (
        <ul aria-label="Assieme’s latest fixes">
          {(stacked ? [...notes].reverse() : notes).map((n, i) => <Note key={n.id} note={n} style={places && i === 0 ? { marginLeft: places[0].left } : undefined} />)}
        </ul>
      )}
      {stacked && links}
      {lines.some(Boolean) && (
        <svg className="fix-note-lines" width="100%" height="32" aria-hidden="true">
          {lines.map((d, i) => d && <path key={notes[i].id} d={d} />)}
        </svg>
      )}
    </div>
  );
}
