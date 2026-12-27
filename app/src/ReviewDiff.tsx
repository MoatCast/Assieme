import { useEffect, useMemo, useRef, type ReactNode } from "react";
import {
  computeNewLineNumber, computeOldLineNumber, Decoration, Diff, getChangeKey, getCollapsedLinesCountBetween, Hunk, isDelete,
  isInsert, parseDiff, type ChangeData, type HunkData,
} from "react-diff-view";
import "react-diff-view/style/index.css";
import { type ReviewData, type ReviewNote, type ReviewerStep, type ReviewView } from "./bridge";
import { plural } from "./format";
import { Breadcrumb, StatusMark, TextAction } from "./ui";
import "./Review.css";

/** The diff viewer of Review: one agent's change file by file, a check's view, and a step opened from the evidence note. */

function NoteCard({ note, role, away, busy, onAct }: {
  note: ReviewNote;
  role: string;
  away: false | "line" | "file"; // its line, or its whole file, is not in this change
  busy: boolean;
  onAct: (id: string, action: "fix" | "ignore") => void;
}) {
  // Paper "Review: a note for a line no longer in the diff": the mark, "commented on", and Hide in place of Ignore.
  if (away)
    return (
      <div className="line-note away">
        <div className="note-head"><StatusMark state="note" /><span><code>{note.author}</code> commented on {away === "file" && <><code>{note.file}</code>, </>}line {note.line}, which this change {away === "file" ? "doesn’t touch" : "no longer includes"}:</span></div>
        <div className="note-text">{note.text}</div>
        <div className="note-actions">
          <TextAction size="sm" disabled={busy} onClick={() => onAct(note.id, "fix")}>Ask {role} to fix it</TextAction>
          <TextAction size="sm" disabled={busy} onClick={() => onAct(note.id, "ignore")}>Hide</TextAction>
        </div>
      </div>
    );
  return (
    <div className="line-note">
      <div className="note-head"><span><code>{note.author}</code> on line {note.line}</span></div>
      <div className="note-text">{note.text}</div>
      <div className="note-actions">
        <TextAction size="sm" disabled={busy} onClick={() => onAct(note.id, "ignore")}>Ignore</TextAction>
      </div>
    </div>
  );
}

/** One line number per row, as in Paper: deleted lines keep their old number, the rest show their new one. */
function gutter({ change, side }: { change: ChangeData; side: "old" | "new" }) {
  if (side === "old") return null;
  return isDelete(change) ? computeOldLineNumber(change) : computeNewLineNumber(change);
}

export function firstLine(hunks: HunkData[]): number | undefined {
  const changes = hunks.flatMap((h) => h.changes);
  return computeNewLineNumber(changes.find(isInsert) ?? changes[0]) || undefined;
}

/** Git ends a path that has spaces with a tab on its ---/+++ lines. */
const samePath = (a: string, b: string) => a.trimEnd() === b;
export const fileIn = (files: ReturnType<typeof parseDiff>, path: string) =>
  files.find((f) => samePath(f.newPath, path)) ?? files.find((f) => samePath(f.oldPath, path));

function DiffTable({ file, hunks, widgets, selected = [] }: {
  file: ReturnType<typeof parseDiff>[number];
  hunks: HunkData[];
  widgets: Record<string, ReactNode>;
  selected?: string[];
}) {
  return (
    <Diff viewType="unified" diffType={file.type} hunks={hunks} widgets={widgets} renderGutter={gutter} selectedChanges={selected}
          className="review-diff">
          {(hs) => hs.flatMap((h, i) => {
            const hidden = i ? getCollapsedLinesCountBetween(hs[i - 1], h) : 0;
            return [
              ...(hidden > 0 ? [
                <Decoration key={`gap-${h.content}`} className="unchanged">
                  {/* one child: a second one puts the words in the number column, letter under letter */}
                  <span><span className="unchanged-mark">⋯</span>{plural(hidden, "unchanged line")}</span>
                </Decoration>,
              ] : []),
              <Hunk key={h.content} hunk={h} />,
            ];
          })}
    </Diff>
  );
}

/** A check's view (conflicts, a comparison, unsaved changes): git's diff, file by file. */
export function ViewPane({ view, onBack }: { view: ReviewView; onBack: () => void }) {
  const files = useMemo(() => {
    try {
      return parseDiff(view.diff);
    } catch {
      return [];
    }
  }, [view.diff]);
  return (
    <>
      <div className="step-head"><Breadcrumb label="Changes" onClick={onBack} /><span className="crumb-sep">/</span><strong>{view.title}</strong></div>
      {view.files.length > 0 && <p className="view-files">{view.files.join(", ")}</p>}
      <div className="diff-area">
        {files.length === 0 ? <p className="diff-message">This change has no lines to show.</p> : files.map((f) => (
          <div key={`${f.oldPath}>${f.newPath}`}>
            <div className="file-head"><span className="file-name">{f.newPath === "/dev/null" ? f.oldPath : f.newPath}</span></div>
            <DiffTable file={f} hunks={f.hunks} widgets={{}} />
          </div>
        ))}
      </div>
    </>
  );
}

/** What a row of the evidence note opened: a step, with its number and time, what it did and the end of its output, or
 *  the message of the agent `by` names. */
export type OpenStep = ReviewerStep & { n: number; when: string | null; by?: string };
const RAN = ["Bash", "exec_command"];
const EDITED = ["Edit", "Write", "MultiEdit", "NotebookEdit", "apply_patch"];

/** Escape goes back from a page shown in place of the diff. */
export function useEscape(onBack: () => void) {
  const leave = useRef(onBack);
  leave.current = onBack;
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      // a sheet or menu open over the review owns Esc
      if (e.key !== "Escape" || e.defaultPrevented || document.querySelector('[aria-modal="true"], [role="menu"]')) return;
      leave.current();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
}

/** What a step did and the end of its output, or an agent's message. */
export function StepBody({ step, foot }: { step: OpenStep; foot: string }) {
  const title = step.title === undefined ? null
    : RAN.includes(step.title) ? "Ran a command" : EDITED.includes(step.title) ? "Edited a file" : step.title;
  return <>
    {title === null ? <p className="step-missing">Assieme could not find this {step.by ? "message" : "step"}</p> : step.by ? <p className="step-message">{step.output}</p> : (
      <>
        <div className="step-title">
          <h2>{title}</h2>
          {step.command && <code>{step.command}</code>}
        </div>
        {step.output && <pre className="step-output">{step.output}</pre>}
      </>
    )}
    <p className="step-foot">{foot}</p>
  </>;
}

/** Paper "Main window: a step opened from the evidence note (row D, 8 Dec)", in place of the diff. */
/** `end`: at the end of its head, "This warning is wrong". */
export function StepPane({ step, onBack, back = "Changes", end }: { step: OpenStep; onBack: () => void; back?: "Changes" | "Findings"; end?: ReactNode }) {
  useEscape(onBack);
  return (
    <>
      <div className="step-head">
        <Breadcrumb label={back} onClick={onBack} />
        <span className="crumb-sep">/</span>
        <strong>{step.by ? <><code>{step.by}</code>’s message</> : `Step ${step.n}`}</strong>
        {(step.at ?? step.when) && <span className="step-at">{step.at ?? step.when}</span>}
        <span className="grow" />
        {end}
      </div>
      <div className="step-area">
        <StepBody step={step} foot={`${step.by ? "The message as the agent’s session recorded it, with keys hidden." : "The step as the agent’s session recorded it: the last 4,000 characters of its output, with keys hidden."} ${back === "Changes" ? "Esc or ‹ Changes goes back to the diff." : "Esc or ‹ Findings goes back to the finding."}`} />
      </div>
    </>
  );
}

export function FileDiff({ data, path, line, busy, onNote }: {
  data: ReviewData;
  path: string;
  line?: number; // a citation's line: marked and scrolled to
  busy: boolean;
  onNote: (id: string, action: "fix" | "ignore") => void;
}) {
  const area = useRef<HTMLDivElement>(null);
  const parsed = useMemo(() => {
    try {
      return parseDiff(data.diff);
    } catch {
      return null; // the file list and Open in editor still work
    }
  }, [data.diff]);
  const file = parsed ? fileIn(parsed, path) : undefined;
  const notes = data.notes.filter((n) => n.file === path);
  // A note on a file outside the change has no diff of its own: it shows over the first file, where "Show ›" lands.
  const elsewhere = path === data.files[0]?.path ? data.notes.filter((n) => !data.files.some((f) => f.path === n.file)) : [];
  const hunks = file?.hunks ?? [];
  const changes = hunks.flatMap((h) => h.changes);
  const widgets: Record<string, ReactNode> = {};
  const away: ReviewNote[] = [];
  for (const note of notes) {
    const change = changes.find((c) => !isDelete(c) && computeNewLineNumber(c) === note.line);
    if (!change) away.push(note);
  }
  for (const change of changes) {
    const here = isDelete(change) ? [] : notes.filter((n) => n.line === computeNewLineNumber(change));
    if (here.length)
      widgets[getChangeKey(change)] = here.map((n) => <NoteCard key={n.id} note={n} role={data.role} away={false} busy={busy} onAct={onNote} />);
  }
  // a new line first; a deleted file has only old lines
  const cited = !line ? undefined : changes.find((c) => !isDelete(c) && computeNewLineNumber(c) === line)
    ?? changes.find((c) => isDelete(c) && computeOldLineNumber(c) === line);
  const selected = cited ? [getChangeKey(cited)] : [];
  useEffect(() => {
    area.current?.querySelector(".diff-code-selected")?.scrollIntoView?.({ block: "center" });
  }, [path, line]);
  const info = data.files.find((f) => f.path === path);
  const message = !parsed ? "This diff couldn't be read. Open the file in your editor."
    : info?.binary ? "This is a binary file, so its changes can’t be shown here."
    : !hunks.length ? "No lines changed in this file." : null;
  return (
    <div className="diff-area" ref={area}>
      {elsewhere.map((n) => <NoteCard key={n.id} note={n} role={data.role} away="file" busy={busy} onAct={onNote} />)}
      {away.map((n) => <NoteCard key={n.id} note={n} role={data.role} away="line" busy={busy} onAct={onNote} />)}
      {message ? <p className="diff-message">{message}</p> : file && (
        <DiffTable file={file} hunks={hunks} widgets={widgets} selected={selected} />
      )}
    </div>
  );
}
