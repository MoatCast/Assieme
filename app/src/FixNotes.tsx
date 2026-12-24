// What Assieme did, under Assieme's line of the Score or Flow (Paper component "FixNote"): the latest three, and the ways to
// all of them and to their settings.
import type { CSSProperties } from "react";
import { clock } from "./format";
import { noteLayout, type FixNote } from "./teamView";
import { StatusMark, withCode } from "./ui";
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
      <span className="who">{note.kind === "fix" ? <code title={note.role}>{note.role}</code> : <b>{note.role}</b>} <time>{note.kind === "watching" ? "Now" : clock(new Date(note.at))}</time></span>
      <span className="why" title={plain(note.text)}>{withCode(note.text)}</span>
      {ended && <span className={`fix-result ${note.result}`}><StatusMark state={MARK[note.result!]} />{ended}</span>}
    </li>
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
  return (
    <div className={`fix-notes${stacked ? " stacked" : ""}${notes.length ? "" : " bare"}`}>
      <div className="fix-links">
        {notes.length > 0 && <button type="button" className="strong" onClick={onActivity}>See all {more ? `${notes.length + more} ` : ""}in Activity ›</button>}
        {onOpenFixes && <button type="button" onClick={onOpenFixes}>Automatic fixes: {fixesOn ? "on" : "off"} ›</button>}
      </div>
      {notes.length > 0 && (
        <ul aria-label="Assieme’s latest fixes">
          {(stacked ? [...notes].reverse() : notes).map((n, i) => <Note key={n.id} note={n} style={places && i === 0 ? { marginLeft: places[0].left } : undefined} />)}
        </ul>
      )}
      {lines.some(Boolean) && (
        <svg className="fix-note-lines" width="100%" height="32" aria-hidden="true">
          {lines.map((d, i) => d && <path key={notes[i].id} d={d} />)}
        </svg>
      )}
    </div>
  );
}
