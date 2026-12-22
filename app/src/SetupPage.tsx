import { isValidElement, useEffect, useRef, useState, type ReactNode } from "react";
import { TextAction } from "./ui";
import StageSlot, { type StageProps } from "./StageSlot";
import "./Setup.css";

/** The page every Setup page shares (Paper "Setup flow"): the 52 px bar with Back at the left, the position label
 *  ("2 of 3 · This Mac") in the middle and Cancel at the right, the stage behind, the body, and a footer with the keys.
 *  `stage` is either what the slot draws (Welcome, Ready check) or a drawn stage (the pages after Ready check).
 *  `inert` while a sheet is open over it. */
export default function SetupPage({ stage, position, onBack, onCancel, footer, children, className = "", inert = false, bodyClass, refocus }: {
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
  /** Focus goes to the ivory key when this changes (for a key that appears once the page has loaded). */
  refocus?: unknown;
}) {
  const [scrolled, setScrolled] = useState(false); // at the top the bar is clear, so the stage shows behind it
  const drawn = stage == null || isValidElement(stage);
  const root = useRef<HTMLDivElement>(null);
  // Keyboard (Paper 3k): focus starts on the page's ivory key, unless something inside the page already has it (a field).
  // Tab then runs Back, Cancel, the rows, the footer links, the footer keys, which is the order on the page.
  const first = useRef(true);
  useEffect(() => {
    const kept = first.current && root.current?.contains(document.activeElement);
    first.current = false;
    if (inert || kept) return;
    root.current?.querySelector<HTMLElement>(".ui-key-primary:not(:disabled)")?.focus({ preventScroll: true }); // the page opens at its title, also when the key is further down
  }, [inert, refocus]);
  // Escape is Cancel, unless a menu or sheet has the keyboard.
  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key !== "Escape" || e.defaultPrevented || !onCancel) return;
    if ((e.target as HTMLElement).closest('[role="menu"], [role="listbox"], [role="dialog"]')) return;
    e.preventDefault();
    onCancel();
  };
  return (
    <div ref={root} className={`setup-page setup ${className}`.trim()} inert={inert} onKeyDown={onKeyDown} onScroll={(e) => setScrolled(e.currentTarget.scrollTop > 0)}>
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
