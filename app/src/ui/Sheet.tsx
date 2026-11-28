import { useId, type ReactNode } from "react";
import useModal from "../useModal";
import "./ui.css";

/** A centred sheet over a scrim (Paper "stop the team (sheet)"). Escape closes; Tab stays inside; focus starts on the
 *  primary key in `actions`, and goes back to the opener on close. */
export function Sheet({ title, children, actions, onClose, width }:
  { title: ReactNode; children?: ReactNode; actions?: ReactNode; onClose: () => void;
    /** px; 440 by default (Paper's centred sheet). */ width?: number }) {
  const { ref, onKeyDown } = useModal(onClose, []);
  const id = useId();
  return (
    <div className="ui-scrim">
      <div ref={ref} className="ui-sheet" role="dialog" aria-modal="true" aria-labelledby={id} tabIndex={-1} onKeyDown={onKeyDown}
        style={width ? { width } : undefined}>
        <h2 id={id} className="ui-sheet-title">{title}</h2>
        {children && <div className="ui-sheet-body">{children}</div>}
        {actions && <div className="ui-actions sheet-actions">{actions}</div>}
      </div>
    </div>
  );
}

/** A panel from the right over a scrim (Paper "Team: team brief", "Add agent"). Same keyboard rules as Sheet. */
export function SidePanel({ title, subtitle, icon, children, footer, onClose }:
  { title: ReactNode; subtitle?: ReactNode; /** Left of the title: the agent's musician (Paper "Add agent"). */ icon?: ReactNode;
    children: ReactNode; footer?: ReactNode; onClose: () => void }) {
  const { ref, onKeyDown } = useModal(onClose, []);
  const id = useId();
  return (
    <>
      <div className="ui-side-scrim" onClick={onClose} />
      <div ref={ref} className="ui-side" role="dialog" aria-modal="true" aria-labelledby={id} tabIndex={-1} onKeyDown={onKeyDown}>
        <div className="ui-side-head">
          {icon && <div className="ui-side-icon" aria-hidden="true">{icon}</div>}
          <div>
            <h2 id={id}>{title}</h2>
            {subtitle && <p>{subtitle}</p>}
          </div>
          <button type="button" className="ui-close" aria-label="Close" onClick={onClose}>×</button>
        </div>
        <div className="ui-side-body">{children}</div>
        {footer && <div className="ui-side-foot sheet-actions">{footer}</div>}
      </div>
    </>
  );
}
