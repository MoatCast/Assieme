import { useEffect, useMemo, useRef, type ReactNode } from "react";
import {
  computeNewLineNumber, computeOldLineNumber, Decoration, Diff, getChangeKey, getCollapsedLinesCountBetween, Hunk, isDelete,
  isInsert, parseDiff, type ChangeData, type HunkData,
} from "react-diff-view";
import "react-diff-view/style/index.css";
import { type ReviewData, type ReviewNote, type ReviewerStep, type ReviewView } from "./bridge";
import { plural } from "./format";
import { Breadcrumb, IconButton, InlineNote, TextAction, Tooltip } from "./ui";
import "./Review.css";

/** The diff viewer of Review: one agent's change file by file, a check's view, and a step opened from the evidence note. */

function NoteCard({ note, role, away, busy, onAct }: {
  note: ReviewNote;
  role: string;
  away: false | "line" | "file"; // its line, or its whole file, is not in this change
  busy: boolean;
  onAct: (id: string, action: "fix" | "ignore") => void;
}) {
  const close = (name: string) => <IconButton icon="close" aria-label={name} disabled={busy} onClick={() => onAct(note.id, "ignore")} />;
  // Paper "Review: a note for a line no longer in the diff": the mark, "commented on", and Hide on its ×.
  if (away)
    return (
      <div className="line-note away">
        <InlineNote tone="note" mark="note" text={note.text}
          title={<><code>{note.author}</code> commented on {away === "file" && <><code>{note.file}</code>, </>}line {note.line}, which this change {away === "file" ? "doesn’t touch" : "no longer includes"}:</>}
          actions={<TextAction size="sm" align="start" disabled={busy} onClick={() => onAct(note.id, "fix")}>Ask {role} to fix it</TextAction>} />
        {close("Hide")}
      </div>
    );
  return (
    <div className="line-note">
      <InlineNote tone="note" title={<code>{note.author}</code>} text={note.text} />
      {close("Ignore this comment")}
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
                  <span><Tooltip text={plural(hidden, "unchanged line")}><span className="unchanged-mark" tabIndex={0}>⋯</span></Tooltip></span>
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
  useEscape(onBack);
  const files = useMemo(() => {
    try {
      return parseDiff(view.diff);
    } catch {
      return [];
    }
  }, [view.diff]);
  return (
    <>
      <p className="view-title">{view.title}</p>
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

const LAST = "The last 4,000 characters of the output, with keys hidden";
const WHOLE = "The message as the agent’s session recorded it, with keys hidden.";

/** What a step did and the end of its output, or an agent's message. `role`: whose step it is, when its page does not
 *  say so. `end`: at the end of its row, "This warning is wrong". */
export function StepBody({ step, role, end }: { step: OpenStep; role?: string; end?: ReactNode }) {
  const found = step.title !== undefined, at = step.at ?? step.when;
  const tip = !found ? null : step.by ? WHOLE : step.output ? LAST : null;
  const where = <span className="step-where" tabIndex={tip ? 0 : undefined}>
    {step.by ? <><code>{step.by}</code>’s message</> : role ? <><code>{role}</code>’s step {step.n}</> : `Step ${step.n}`}{at && `, ${at}`}</span>;
  return <>
    <div className="step-row">
      {found && !step.by && <code className="step-did">{step.command || step.title}</code>}
      {tip ? <Tooltip text={tip}>{where}</Tooltip> : where}
      {end && <span className="step-end">{end}</span>}
    </div>
    {!found ? <p className="step-missing">Assieme could not find this {step.by ? "message" : "step"}</p>
      : step.by ? <p className="step-message">{step.output}</p> : step.output && <pre className="step-output">{step.output}</pre>}
  </>;
}

/** A step or a message, in place of the diff. `back`: where its head goes back to; in Review the open line does that. */
export function StepPane({ step, role, onBack, back, end }: { step: OpenStep; role?: string; onBack: () => void; back?: "Findings"; end?: ReactNode }) {
  useEscape(onBack);
  return (
    <>
      {back && <div className="step-head">
        <Breadcrumb label={back} onClick={onBack} />
        <span className="crumb-sep">/</span>
        <strong>Step {step.n}</strong>
        {(step.at ?? step.when) && <span className="step-at">{step.at ?? step.when}</span>}
      </div>}
      <div className="step-area"><StepBody step={step} role={role} end={end} /></div>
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
