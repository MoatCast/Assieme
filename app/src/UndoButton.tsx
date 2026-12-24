import { useState } from "react";
import { activityUndo, type ActivityRow, type Clash } from "./bridge";
import { TextAction } from "./ui";
import { UndoClashSheet, undoneText } from "./useMerge";

/** A row's Undo or Stop. Where the brain gives a warning, it asks first: an agent is never ended on one click. */
export function UndoButton({ row, onDone, onNote }: {
  row: ActivityRow;
  onDone: () => void;
  onNote: (note: string) => void;
}) {
  const [asking, setAsking] = useState(false);
  const [pending, setPending] = useState(false);
  const [clashes, setClashes] = useState<Clash[] | null>(null); // newer edits stopped a merge's undo
  const act = async () => {
    if (pending) return;
    setPending(true);
    setAsking(false);
    const r = await activityUndo(row.id!).catch((e) => ({ ok: false, detail: String(e), kept: undefined, clashes: undefined }));
    setPending(false);
    if (r.clashes?.length) return setClashes(r.clashes); // the merge still stands, so the row does too
    const workBack = (row.kind === "merge" || row.kind === "discard") && row.agent;
    onNote(!r.ok ? r.detail : workBack ? undoneText(row.agent!, r.kept) : "");
    onDone();
  };
  if (asking)
    return (
      <span className="undo-ask">
        <span>{row.undo!.confirm}</span>
        <TextAction size="sm" onClick={() => setAsking(false)}>Keep it running</TextAction>
        <TextAction size="sm" onClick={act}>{row.undo!.label} it</TextAction>
      </span>
    );
  return (
    <>
      <TextAction size="sm" disabled={pending} onClick={() => (row.undo!.confirm ? setAsking(true) : act())}>{row.undo!.label}</TextAction>
      {clashes && <UndoClashSheet team={row.team!} role={row.agent!} clashes={clashes} onClose={() => setClashes(null)} />}
    </>
  );
}
