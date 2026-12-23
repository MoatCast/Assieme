import { useId, type ReactNode } from "react";
import useModal from "../useModal";
import { IconButton } from "./Controls";
import "./ui.css";

const SIZE = { sm: "var(--size-sheet)", md: "var(--size-sheet-md)", lg: "var(--size-sheet-lg)" };

/** Paper Sheet: centred over a scrim, sm 440 (a question with keys), md 560 (a form), lg 720 (a list or a preview).
 *  Escape closes; Tab stays inside; focus starts on the primary key in `actions`, and goes back to the opener on close.
 *  `close`: form sheets only, the × at the end of the title row (pass `true` for one that calls `onClose`). */
export function Sheet({ title, children, actions, onClose, size = "sm", close }:
  { title: ReactNode; children?: ReactNode; actions?: ReactNode; onClose: () => void; size?: "sm" | "md" | "lg";
    close?: ReactNode | true }) {
  const { ref, onKeyDown } = useModal(onClose, []);
  const id = useId();
  return (
    <div className="ui-scrim">
      <div ref={ref} className="ui-sheet" role="dialog" aria-modal="true" aria-labelledby={id} tabIndex={-1} onKeyDown={onKeyDown}
        style={{ width: SIZE[size] }}>
        <div className="ui-sheet-head">
          <h2 id={id} className="ui-sheet-title">{title}</h2>
          {close === true ? <IconButton icon="close" onClick={onClose} /> : close}
        </div>
        {children && <div className="ui-sheet-body">{children}</div>}
        {actions && <div className="ui-actions sheet-actions">{actions}</div>}
      </div>
    </div>
  );
}

/** A panel from the right over a scrim (Paper "Team: team brief", "Add agent"). Same keyboard rules as Sheet.
 *  `changed`: its form has unsaved changes, so a click beside it no longer closes it. */
export function SidePanel({ title, subtitle, icon, children, footer, changed = false, onClose }:
  { title: ReactNode; subtitle?: ReactNode; /** Left of the title: the agent's musician (Paper "Add agent"). */ icon?: ReactNode;
    children: ReactNode; footer?: ReactNode; changed?: boolean; onClose: () => void }) {
  const { ref, onKeyDown } = useModal(onClose, []);
  const id = useId();
  return (
    <>
      <div className="ui-side-scrim" onClick={changed ? undefined : onClose} />
      <div ref={ref} className="ui-side" role="dialog" aria-modal="true" aria-labelledby={id} tabIndex={-1} onKeyDown={onKeyDown}>
        <div className="ui-side-head">
          {icon && <div className="ui-side-icon" aria-hidden="true">{icon}</div>}
          <div>
            <h2 id={id}>{title}</h2>
            {subtitle && <p>{subtitle}</p>}
          </div>
          <IconButton icon="close" onClick={onClose} />
        </div>
        <div className="ui-side-body">{children}</div>
        {footer && <div className="ui-side-foot sheet-actions">{footer}</div>}
      </div>
    </>
  );
}
