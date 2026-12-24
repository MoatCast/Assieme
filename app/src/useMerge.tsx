import { useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { isNotAvailableYet, reviewFolderEdits, reviewMerge, reviewResolve, reviewShowLine, type Clash, type MergeResult } from "./bridge";
import Details, { splitDetail } from "./Details";
import { andList, clock, errorText, upperFirst } from "./format";
import { InlineNote, Key, Sheet, TextAction, withCode } from "./ui";
import "./useMerge.css";

/** Merging with the person's own uncommitted edits, from Paper "Review: states", "Your own uncommitted edits block the
 *  merge" and "Undo after you edited the same files": the same sheets for the review and the finished card. */

const DAYS = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
/** When an undo ends, as Paper writes it: "tomorrow, 14:32". */
export function undoWhen(t: Date, now = new Date()): string {
  const days = Math.round((new Date(t).setHours(0, 0, 0, 0) - new Date(now).setHours(0, 0, 0, 0)) / 86400e3);
  return `${days === 0 ? "today" : days === 1 ? "tomorrow" : DAYS[t.getDay()]}, ${clock(t)}`;
}
/** Until when a merge or a discard made now can be undone. */
export const undoUntil = () => undoWhen(new Date(Date.now() + 24 * 3600e3));

/** File names in the code face: "a", "a and b", "a, b and c". */
export const fileList = (files: string[]): ReactNode => files.map((f, i) => (
  <span key={f}>{i === 0 ? "" : i === files.length - 1 ? " and " : ", "}<code>{f}</code></span>
));

const where = (c: Clash) => andList(c.lines.map(([from, to]) => (from === to ? `line ${from}` : `lines ${from} to ${to}`)));
/** "lines 41 to 48 in retry.py and line 7 in config.py", each file in the code face; a file with no lines by its name. */
const places = (c: Clash[], start = where(c[0])): ReactNode => c.map((x, i) => (
  <span key={x.file}>{i > 0 && (i === c.length - 1 ? " and " : ", ")}{x.lines.length > 0 && `${i ? where(x) : start} in `}<code>{x.file}</code></span>
));

/** "Lines 41 to 48 in `retry.py` differ." A file with no lines to name, such as an image, gets its own sentence. */
export function clashText(c: Clash[], role: string): ReactNode {
  const lined = c.filter((x) => x.lines.length);
  const one = lined.length === 1 && lined[0].lines.length === 1 && lined[0].lines[0][0] === lined[0].lines[0][1];
  return <>
    {lined.length > 0 && <>{places(lined, upperFirst(where(lined[0])))} {one ? "differs" : "differ"}.</>}
    {c.filter((x) => !x.lines.length).map((x, i) => (
      <span key={x.file}>{(i > 0 || lined.length > 0) && " "}Your version of <code>{x.file}</code> differs from <code>{role}</code>’s.</span>
    ))}
  </>;
}

/** The notice after an undo, names in backticks. `kept`: the files whose newer edits it left in place. */
export const undoneText = (role: string, kept: string[] = []) => `Undone. \`${role}\`’s work is back, ready to review.${
  !kept.length ? "" : ` Your edits in ${kept.length > 3 ? `${kept.length} files` : andList(kept.map((f) => `\`${f}\``))} are kept.`}`;

export type MergeFailure = { title: string; text: ReactNode; said: string };

/** The card for a commit that failed, or null when its sentences would not be true of this refusal. */
function commitFailure(refusal: string, role: string): MergeFailure | null {
  const { message, detail } = splitDetail(refusal);
  const [, first, changed] = message.trim().match(/^(Your edits could not be committed|Git could not commit your edits)\.(?: Changed: (.+)\.)?$/) ?? [];
  const check = first === "Your edits could not be committed";
  if (!first || (!check && changed)) return null;
  const unchanged = `Your edits and \`${role}\`’s work are unchanged.`;
  return {
    title: "Not merged: your edits could not be committed",
    text: !check ? withCode(`Git could not commit your edits. ${unchanged}`)
      : changed ? <>A check in your project stopped the commit and changed {fileList(changed.split(", "))}. <code>{role}</code>’s work is unchanged.</>
      : withCode(`A check in your project stopped the commit. ${unchanged}`),
    said: detail,
  };
}

export function MergeFailed({ failed }: { failed: MergeFailure }) {
  const [open, setOpen] = useState(false);
  return (
    <div className="merge-failed" role="alert">
      <InlineNote tone="needs" mark="needs" title={failed.title} text={failed.text}
        actions={failed.said && <TextAction size="sm" align="start" aria-expanded={open} onClick={() => setOpen(!open)}>Show the problems ›</TextAction>} />
      {open && <pre>{failed.said}</pre>}
    </div>
  );
}

/** The service's refusal: its sentence with names in the code face, and git's own words under Details. */
export function Refusal({ text }: { text: string }) {
  const { message, detail } = splitDetail(text);
  return <>{withCode(message)}{detail && <> <Details text={detail} /></>}</>;
}

type Ask = { clashes: Clash[] } | { files: string[]; tip: string; force: boolean; again: boolean };

/** Merges one agent's work. It reads the person's uncommitted edits first: with some it asks to commit them, and with
 *  the same lines changed on both sides it offers to ask the agent instead. `onProblem` gets every other refusal. */
export function useMerge({ team, role, base, off = false, onMerged, onAsked, onProblem }: {
  team: string;
  role: string;
  /** The branch it merges into; left out where the screen does not know it, and then no sentence names one. */
  base?: string;
  /** The merge must wait: an open question can't start it either. */
  off?: boolean;
  onMerged: (m: MergeResult) => void;
  /** The agent was asked to fit its work around the person's version. */
  onAsked: (r: { restarted: boolean; waiting?: boolean }) => void;
  onProblem: (e: unknown) => void;
}) {
  const [ask, setAsk] = useState<Ask | null>(null);
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState<MergeFailure | null>(null);

  const send = async (tip: string, force: boolean, edits?: string[]) => {
    const m = edits ? await reviewMerge(team, role, tip, force, edits) : await reviewMerge(team, role, tip, force);
    setAsk(null);
    onMerged(m);
  };
  const look = async (tip: string, force: boolean, again: boolean) => {
    let found: Partial<Awaited<ReturnType<typeof reviewFolderEdits>>> = {};
    try {
      found = await reviewFolderEdits(team, role);
    } catch (e) {
      if (!isNotAvailableYet(e)) throw e; // an older service: it refuses the merge itself when there are edits
    }
    if (found.ignored?.length) return send(tip, force, []); // no edit is committed, and the refusal says which file is in the way
    if (found.clashes?.length) return setAsk({ clashes: found.clashes });
    if (found.files?.length) return setAsk({ files: found.files, tip, force, again });
    return send(tip, force);
  };
  const act = async (fn: () => Promise<void>) => {
    setBusy(true);
    setFailed(null);
    try {
      await fn();
    } catch (e) {
      setAsk(null);
      const card = commitFailure(errorText(e), role);
      if (card) setFailed(card);
      else onProblem(e);
    } finally {
      setBusy(false);
    }
  };
  const commit = ({ files, tip, force }: Extract<Ask, { files: string[] }>) => act(async () => {
    try {
      await send(tip, force, files);
    } catch (e) {
      if (!errorText(e).startsWith("Your edits changed since.")) throw e;
      await look(tip, force, true);
    }
  });
  const resolve = () => act(async () => {
    const r = await reviewResolve(team, role, true);
    setAsk(null);
    onAsked(r);
  });

  const close = () => !busy && setAsk(null);
  // The sheet opens on its ivory key, which here commits the person's files: a held or double Enter on Merge would answer
  // a question nobody read. So each question starts on "Not now", which ignores a key that is still held.
  const no = useRef<HTMLSpanElement>(null);
  useEffect(() => { if (ask && !busy) no.current?.querySelector("button")?.focus(); }, [ask, busy]);
  const held = (e: KeyboardEvent) => { if (e.repeat && e.key !== "Tab") e.preventDefault(); };
  const notNow = <span ref={no} className="merge-no"><TextAction disabled={busy} onKeyDown={held} onClick={close}>Not now</TextAction></span>;
  const sheet = ask && ("clashes" in ask ? (
    <Sheet title={<>You and <code>{role}</code> changed the same lines</>} onClose={close}
      actions={<>{notNow}<Key kind="primary" disabled={busy} onClick={() => void resolve()}>Ask {role} to resolve it</Key></>}>
      <p>{clashText(ask.clashes, role)} Assieme can send <code>{role}</code> your version, so it can fit its work around yours. Your edits stay as they are, and you merge when it is done.</p>
    </Sheet>
  ) : (
    <Sheet title="Commit your edits before merging?" onClose={close}
      actions={<>{notNow}<Key kind="primary" disabled={busy || off} onClick={() => void commit(ask)}>Commit my edits and merge</Key></>}>
      {ask.again && <p>Your edits changed, so the list is new.</p>}
      <p>Your edits in {fileList(ask.files)} aren’t saved to git yet. Assieme can commit them{base && <> to <code>{base}</code></>} for you, then merge <code>{role}</code>’s work. Your files stay as they are. You can undo both steps until {undoUntil()}.</p>
    </Sheet>
  ));
  return { merge: (tip: string, force: boolean) => act(() => look(tip, force, false)), sheet, busy, failed, clear: () => setFailed(null) };
}

/** An undo of a merge stopped because the person has since edited the lines it would change. */
export function UndoClashSheet({ team, role, clashes, onClose }: { team: string; role: string; clashes: Clash[]; onClose: () => void }) {
  const [problem, setProblem] = useState("");
  const lined = clashes.find((c) => c.lines.length);
  const first = lined ?? clashes[0];
  return (
    <Sheet title="Not undone: your edits change the same lines" onClose={onClose}
      actions={<>
        <TextAction onClick={onClose}>Close</TextAction>
        <Key kind="primary" onClick={() => reviewShowLine(team, first.file, first.lines[0]?.[0] ?? 1).then(onClose, (e: unknown) => setProblem(errorText(e)))}>Show the lines</Key>
      </>}>
      <p>You edited {places(clashes)} after the merge, and they build on <code>{role}</code>’s work. The merge and your edits are unchanged. Change {lined ? "those lines" : "your edits"} back, then undo again.</p>
      {problem && <p role="alert">{problem}</p>}
    </Sheet>
  );
}
