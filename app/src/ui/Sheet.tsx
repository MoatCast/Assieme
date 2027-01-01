import { useId, type ReactNode } from "react";
import useModal from "../useModal";
import { IconButton } from "./Controls";
import "./ui.css";

const SIZE = { sm: "var(--size-sheet)", md: "var(--size-sheet-md)", lg: "var(--size-sheet-lg)" };

/** Paper PictureHeader: pixel art across the top, which does not scroll, with the × on it. */
export type SheetPicture = {
  /** Drawn at twice its size. */
  src: string;
  /** px, default 168. */
  height?: number;
  /** Musicians, placed absolutely by the caller. */
  children?: ReactNode;
};
const Picture = ({ src, height = 168, children, onClose }: SheetPicture & { onClose: () => void }) => (
  <div className="ui-picture">
    <div className="ui-picture-art" aria-hidden="true" style={{ height, backgroundImage: `url("${src}")` }}>{children}</div>
    <IconButton icon="close" onClick={onClose} />
  </div>
);
/** Under a picture the title scrolls with the page. */
const Title = ({ id, title, subtitle, end }: { id: string; title: ReactNode; subtitle?: ReactNode; end?: ReactNode }) => (
  <div className="ui-title-row"><div><h2 id={id}>{title}</h2>{subtitle && <p>{subtitle}</p>}</div>{end}</div>
);

/** Paper Sheet: centred over a scrim, sm 440 (a question with keys), md 560 (a form), lg 720 (a list or a preview).
 *  Escape closes; Tab stays inside; focus starts on the primary key in `actions`, and goes back to the opener on close.
 *  `close`: form sheets only, the × at the end of the title row (pass `true` for one that calls `onClose`).
 *  `picture`: pixel art above the title, with its own ×; `subtitle` and `titleEnd` (a key) go with it. `name`: the
 *  dialog's spoken name, for a title that is not plain text. */
export function Sheet({ title, children, actions, onClose, size = "sm", close, picture, subtitle, titleEnd, name }:
  { title: ReactNode; children?: ReactNode; actions?: ReactNode; onClose: () => void; size?: "sm" | "md" | "lg";
    close?: ReactNode | true; picture?: SheetPicture; subtitle?: ReactNode; /** At the end of the title's row. */ titleEnd?: ReactNode; name?: string }) {
  const { ref, onKeyDown } = useModal(onClose, []);
  const id = useId();
  return (
    <div className="ui-scrim">
      <div ref={ref} className={`ui-sheet${picture ? " pictured" : ""}`} role="dialog" aria-modal="true" aria-label={name} aria-labelledby={name ? undefined : id} tabIndex={-1} onKeyDown={onKeyDown}
        style={{ width: SIZE[size] }}>
        {picture ? <>
          <Picture {...picture} onClose={onClose} />
          <div className="ui-sheet-body"><Title id={id} title={title} subtitle={subtitle} end={titleEnd} />{children}</div>
        </> : <>
          <div className="ui-sheet-head">
            <h2 id={id} className="ui-sheet-title">{title}</h2>
            {close === true ? <IconButton icon="close" onClick={onClose} /> : close}
          </div>
          {children && <div className="ui-sheet-body">{children}</div>}
        </>}
        {actions && <div className="ui-actions sheet-actions">{actions}</div>}
      </div>
    </div>
  );
}

/** A panel from the right over a scrim (Paper "Team: team brief", "Add agent"). Same keyboard rules as Sheet.
 *  `changed`: its form has unsaved changes, so a click beside it no longer closes it. `picture`: pixel art above a centred
 *  title, in place of `icon`. `name`: as for Sheet. */
export function SidePanel({ title, subtitle, icon, children, footer, changed = false, onClose, picture, name }:
  { title: ReactNode; subtitle?: ReactNode; /** Left of the title: the agent's musician (Paper "Add agent"). */ icon?: ReactNode;
    children: ReactNode; footer?: ReactNode; changed?: boolean; onClose: () => void; picture?: SheetPicture; name?: string }) {
  const { ref, onKeyDown } = useModal(onClose, []);
  const id = useId();
  return (
    <>
      <div className="ui-side-scrim" onClick={changed ? undefined : onClose} />
      <div ref={ref} className={`ui-side${picture ? " pictured" : ""}`} role="dialog" aria-modal="true" aria-label={name} aria-labelledby={name ? undefined : id} tabIndex={-1} onKeyDown={onKeyDown}>
        {picture ? <Picture {...picture} onClose={onClose} /> : <div className="ui-side-head">
          {icon && <div className="ui-side-icon" aria-hidden="true">{icon}</div>}
          <div>
            <h2 id={id}>{title}</h2>
            {subtitle && <p>{subtitle}</p>}
          </div>
          <IconButton icon="close" onClick={onClose} />
        </div>}
        <div className="ui-side-body">{picture && <Title id={id} title={title} subtitle={subtitle} />}{children}</div>
        {footer && <div className="ui-side-foot sheet-actions">{footer}</div>}
      </div>
    </>
  );
}
