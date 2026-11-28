import type { ReactNode } from "react";
import { TextAction } from "./ui";
import StageSlot, { type StageProps } from "./StageSlot";
import "./Setup.css";

/** A full-window setup page: the 52 px bar (Back, Cancel), the page, and a footer with the key that moves on.
 *  `inert` while a sheet is open over it. */
export default function SetupPage({ stage, onBack, onCancel, footer, children, className = "", inert = false, bodyClass = "setup-body" }: {
  stage: StageProps;
  onBack?: () => void;
  onCancel?: () => void;
  footer?: ReactNode;
  children: ReactNode;
  className?: string;
  inert?: boolean;
  bodyClass?: string;
}) {
  return (
    <div className={`setup ${className}`.trim()} inert={inert}>
      <StageSlot {...stage} />
      <div className="setup-bar" data-tauri-drag-region>
        {onBack && <TextAction onClick={onBack}>‹ Back</TextAction>}
        <div className="grow" data-tauri-drag-region />
        {onCancel && <TextAction onClick={onCancel}>Cancel</TextAction>}
      </div>
      <div className={bodyClass}>{children}</div>
      {footer && <div className="setup-foot">{footer}</div>}
    </div>
  );
}
