// What Assieme did, under Assieme's line of the Score or Flow (Paper component "FixNote"): the latest three, and the ways to
// all of them and to their settings.
import type { CSSProperties } from "react";
import { clock } from "./format";
import { noteLayout, type FixNote } from "./teamView";
import { StatusMark, withCode } from "./ui";
import "./FixNotes.css";

function Result({ note: { result, until } }: { note: FixNote }) {
  if (!result) return null;
  const words = { fixed: "Fixed", checking: until ? `Checking until ${until}` : "Checking", stuck: "Still stuck" };
  return <span className={`result ${result}`}><StatusMark state={({ fixed: "done", checking: "checking", stuck: "needs" } as const)[result]} />{words[result]}</span>;
}

export function Note({ note, style }: { note: FixNote; style?: CSSProperties }) {
  return (
    <li className="fix-note-item" style={style}>
      <span className="who"><code title={note.role}>{note.role}</code> <time>{clock(new Date(note.at))}</time></span>
      <span className="why" title={note.text.replace(/`/g, "")}>{withCode(note.text)}</span>
      <Result note={note} />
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
  const places = xs && !stacked && notes.length ? noteLayout(xs, trackWidth) : null;
  return (
    <div className={`fix-notes${stacked ? " stacked" : ""}${notes.length ? "" : " bare"}`}>
      <div className="fix-links">
        {notes.length > 0 && <button type="button" className="strong" onClick={onActivity}>See all {more ? `${notes.length + more} ` : ""}in Activity ›</button>}
        {onOpenFixes && <button type="button" onClick={onOpenFixes}>Automatic fixes: {fixesOn ? "on" : "off"} ›</button>}
      </div>
      {notes.length > 0 && (
        <ul aria-label="Assieme’s latest fixes">
          {(stacked ? [...notes].reverse() : notes).map((n, i) => <Note key={n.id} note={n} style={places ? { position: "absolute", left: places[i].left, width: places[i].width } : undefined} />)}
        </ul>
      )}
      {places && (
        <svg className="fix-lines" width="100%" height="32" aria-hidden="true">
          {places.map((p, i) => p.path && <path key={notes[i].id} d={p.path} />)}
        </svg>
      )}
    </div>
  );
}
