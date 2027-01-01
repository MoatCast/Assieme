import type { ReactNode } from "react";
import { coded } from "./Status";
import "./ui.css";

/** Paper Breadcrumb: "‹" and the place it goes back to. `mono` for an agent's name. */
export function Breadcrumb({ label, mono, onClick }: { label: ReactNode; mono?: boolean; onClick: () => void }) {
  return (
    <button type="button" className={`ui-breadcrumb${mono ? " mono" : ""}`} onClick={onClick}>
      <span aria-hidden="true">‹</span><span>{label}</span>
    </button>
  );
}

/** Paper Radio: a native radio, so the arrow keys, Tab and a disabled one work as the platform has them. Put the radios
 *  of one question in a `role="radiogroup"` with a name; `name` ties them together, so no other group on screen may use
 *  it. Without `children` give it an `aria-label`. */
export function Radio({ checked, onChange, name, disabled, children, "aria-label": label }: {
  checked: boolean; onChange: () => void; name: string; disabled?: boolean; children?: ReactNode; "aria-label"?: string;
}) {
  return (
    <label className={`ui-radio${disabled ? " disabled" : ""}`}>
      <input type="radio" name={name} checked={checked} disabled={disabled} onChange={onChange} aria-label={label} />
      {children && <span>{coded(children)}</span>}
    </label>
  );
}

/** Paper PanelHeader: whose panel this is, one line under it, and its buttons at the `end` (the flag and •••). `mono` for
 *  an agent's name. `hint`: quiet words before the buttons, such as "⌘L to leave the terminal". */
export function PanelHeader({ name, mono, line, hint, end }: { name: ReactNode; mono?: boolean; line?: ReactNode; hint?: ReactNode; end?: ReactNode }) {
  return (
    <div className="ui-panel-header">
      <div className="who">
        <h2 className={mono ? "mono" : undefined}>{name}</h2>
        {line && <p>{coded(line)}</p>}
      </div>
      {(hint || end) && <div className="end">{hint && <span className="hint">{hint}</span>}{end}</div>}
    </div>
  );
}
