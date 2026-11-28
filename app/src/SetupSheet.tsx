import { useId, type ReactNode } from "react";
import useModal from "./useModal";
import "./Setup.css";

/** The shell of the 560 px sheets of Setup 2a, 2b and 2c: a centred dialog over the scrim with a × and Escape.
 *  `escape` is what Escape and × do (Not now); `deps` refocus the primary key when the sheet's step changes. */
export function SetupSheetFrame({ titleId, escape, deps = [], children }: { titleId: string; escape: () => void; deps?: unknown[]; children: ReactNode }) {
  const { ref, onKeyDown } = useModal(escape, deps);
  return (
    <div className="ui-scrim">
      <div ref={ref} className="ui-sheet setup-sheet" role="dialog" aria-modal="true" aria-labelledby={titleId} tabIndex={-1} onKeyDown={onKeyDown}>
        {children}
      </div>
    </div>
  );
}

export function SheetHead({ id, title, subtitle, onClose }: { id: string; title: ReactNode; subtitle?: ReactNode; onClose: () => void }) {
  return (
    <div className="setup-sheet-head">
      <div className="top">
        <h2 id={id}>{title}</h2>
        <button type="button" className="setup-close" aria-label="Close" onClick={onClose}>×</button>
      </div>
      {subtitle && <p>{subtitle}</p>}
    </div>
  );
}

export default function SetupSheet({ title, subtitle, onClose, children }: { title: ReactNode; subtitle?: ReactNode; onClose: () => void; children: ReactNode }) {
  const id = useId();
  return (
    <SetupSheetFrame titleId={id} escape={onClose}>
      <SheetHead id={id} title={title} subtitle={subtitle} onClose={onClose} />
      {children}
    </SetupSheetFrame>
  );
}
