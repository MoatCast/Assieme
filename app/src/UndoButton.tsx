import { useState } from "react";
import { activityUndo, type ActivityRow } from "./bridge";
import { TextAction } from "./ui";

/** A row's Undo or Stop. Where the brain gives a warning, it asks first: an agent is never ended on one click. */
export function UndoButton({ row, onDone, onNote, className = "" }: {
  row: ActivityRow;
  onDone: () => void;
  onNote: (note: string) => void;
  className?: string;
}) {
  const [asking, setAsking] = useState(false);
  const [pending, setPending] = useState(false);
  const act = async () => {
    if (pending) return;
    setPending(true);
    setAsking(false);
    const r = await activityUndo(row.id!).catch((e) => ({ ok: false, detail: String(e) }));
    onNote(r.ok ? "" : r.detail);
    setPending(false);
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
    <TextAction size="sm" className={className} disabled={pending} onClick={() => (row.undo!.confirm ? setAsking(true) : act())}>{row.undo!.label}</TextAction>
  );
}
