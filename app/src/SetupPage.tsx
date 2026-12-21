import { isValidElement, useState, type ReactNode } from "react";
import { TextAction } from "./ui";
import StageSlot, { type StageProps } from "./StageSlot";
import "./Setup.css";

/** The page every Setup page shares (Paper "Setup flow"): the 52 px bar with Back at the left, the position label
 *  ("2 of 3 · This Mac") in the middle and Cancel at the right, the stage behind, the body, and a footer with the keys.
 *  `stage` is either what the slot draws (Welcome, Ready check) or a drawn stage (the pages after Ready check).
 *  `inert` while a sheet is open over it. */
export default function SetupPage({ stage, position, onBack, onCancel, footer, children, className = "", inert = false, bodyClass }: {
  stage?: StageProps | ReactNode;
  /** "N of 3 · Name"; none on the pages Paper leaves it off. */
  position?: string;
  onBack?: () => void;
  onCancel?: () => void;
  footer?: ReactNode;
  children: ReactNode;
  className?: string;
  inert?: boolean;
  /** A body wrapper for the page's children; the pages after Ready check draw their own. */
  bodyClass?: string;
}) {
  const [scrolled, setScrolled] = useState(false); // at the top the bar is clear, so the stage shows behind it
  const drawn = stage == null || isValidElement(stage);
  return (
    <div className={`setup-page setup ${className}`.trim()} inert={inert} onScroll={(e) => setScrolled(e.currentTarget.scrollTop > 0)}>
      {drawn ? stage : <StageSlot {...(stage as StageProps)} />}
      <div className={`setup-bar${scrolled ? " over" : ""}`} data-tauri-drag-region>
        <div className="setup-bar-start">{onBack && <TextAction onClick={onBack}>‹ Back</TextAction>}</div>
        {position && <div className="setup-position" data-tauri-drag-region>{position}</div>}
        <div className="setup-bar-end">{onCancel && <TextAction onClick={onCancel}>Cancel</TextAction>}</div>
      </div>
      {bodyClass ? <div className={bodyClass}>{children}</div> : children}
      {footer && <div className="setup-foot">{footer}</div>}
    </div>
  );
}
