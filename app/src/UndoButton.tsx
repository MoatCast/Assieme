import { useState, type ReactNode } from "react";
import { activityUndo, type ActivityRow, type Clash } from "./bridge";
import { TextAction, Tooltip, withCode } from "./ui";
import { UndoClashSheet, undoneText } from "./useMerge";

/** A row's Undo or Stop. Where the brain gives a warning, it asks first: an agent is never ended on one click. */
export function UndoButton({ row, onDone, onNote, onAsk, tip }: {
  row: ActivityRow;
  onDone: () => void;
  onNote: (note: string) => void;
  /** The row shows the question itself; null when it is over. */
  onAsk?: (text: string | null) => void;
  /** How long it stays, on pointing at it and on keyboard focus. */
  tip?: ReactNode;
}) {
  const [asking, setAsking] = useState(false);
  const [pending, setPending] = useState(false);
  const [clashes, setClashes] = useState<Clash[] | null>(null); // newer edits stopped a merge's undo
  const ask = (on: boolean) => {
    setAsking(on);
    onAsk?.(on ? row.undo!.confirm! : null);
  };
  const act = async () => {
    if (pending) return;
    setPending(true);
    ask(false);
    const r = await activityUndo(row.id!).catch((e) => ({ ok: false, detail: String(e), kept: undefined, clashes: undefined }));
    setPending(false);
    if (r.clashes?.length) return setClashes(r.clashes); // the merge still stands, so the row does too
    const workBack = (row.kind === "merge" || row.kind === "discard") && row.agent;
    onNote(!r.ok ? r.detail : workBack ? undoneText(row.agent!, r.kept) : "");
    onDone();
  };
  if (asking) {
    const keys = <>
      <TextAction size="sm" onClick={() => ask(false)}>Keep it running</TextAction>
      <TextAction size="sm" onClick={act}>{row.undo!.label} it</TextAction>
    </>;
    return onAsk ? keys : <span className="undo-ask"><span>{withCode(row.undo!.confirm!)}</span>{keys}</span>;
  }
  const key = <TextAction size="sm" disabled={pending} onClick={() => (row.undo!.confirm ? ask(true) : act())}>{row.undo!.label}</TextAction>;
  return (
    <>
      {tip ? <Tooltip text={tip}>{key}</Tooltip> : key}
      {clashes && <UndoClashSheet team={row.team!} role={row.agent!} clashes={clashes} onClose={() => setClashes(null)} />}
    </>
  );
}
