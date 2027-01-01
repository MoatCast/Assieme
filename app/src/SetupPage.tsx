import { isValidElement, useEffect, useRef, useState, type ReactNode } from "react";
import { flushSync } from "react-dom";
import { TextAction } from "./ui";
import StageSlot, { type StageProps } from "./StageSlot";
import "./Setup.css";

export type SetupStep = "mac" | "task" | "team";

/** Over these, ⌘Return is theirs. */
const OVER = "[role='menu'], [role='listbox'], [aria-modal='true'], .settings, .service-over";
/** A key that can be used: one with a hover text is not `disabled` when it is off, only `aria-disabled`. */
export const USABLE = ':not(:disabled, [aria-disabled="true"])';

/** The page every Setup page shares (Paper "Setup flow"): the 52 px bar with Back at the left, the position label
 *  ("2 of 4 · This Mac") in the middle and Cancel at the right, the stage behind, the body, and a footer with the keys.
 *  `stage` is either what the slot draws (Welcome, Ready check) or a drawn stage (the pages after Ready check).
 *  `step` is the step it belongs to, for its colours: setup turns from red to brown on the way (tokens.css, .evening).
 *  `inert` while a sheet is open over it. */
export default function SetupPage({ step, stage, position, onBack, backLabel = "‹ Back", onCancel, cancelLabel = "Cancel", footer, children, className = "", inert = false, bodyClass, refocus }: {
  step: SetupStep;
  stage?: StageProps | ReactNode;
  /** "N of 4 · Name"; none on the pages Paper leaves it off. */
  position?: string;
  onBack?: () => void;
  backLabel?: string;
  onCancel?: () => void;
  cancelLabel?: string;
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
    root.current?.querySelector<HTMLElement>(`.ui-key-primary${USABLE}`)?.focus({ preventScroll: true }); // the page opens at its title, also when the key is further down
  }, [inert, refocus]);
  // ⌘Return presses the page's ivory key from anywhere (Paper 3k), the footer's first: a row or a note can hold one too. Caught on
  // its way down, before a field or a tick box takes it for a plain Return.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Enter" || !e.metaKey || document.querySelector(OVER)) return;
      const page = root.current!;
      if (page.closest("[hidden], [inert]") || [...document.querySelectorAll(".setup-page:not(.setup-ghost *)")].pop() !== page) return;
      e.preventDefault();
      e.stopPropagation();
      if (e.repeat) return; // a held key would run through the pages
      const from = page.querySelector(".setup-foot .ui-key-primary") ? ".setup-foot " : "";
      const key = page.querySelector<HTMLButtonElement>(`${from}.ui-key-primary${USABLE}`);
      if (!key) return;
      flushSync(() => key.focus()); // as a click does: a field that saves when it is left saves first
      key.click();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, []);
  // Escape is Cancel, unless a menu or sheet has the keyboard.
  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key !== "Escape" || e.defaultPrevented || !onCancel) return;
    if ((e.target as HTMLElement).closest('[role="menu"], [role="listbox"], [role="dialog"]')) return;
    e.preventDefault();
    onCancel();
  };
  return (
    <div ref={root} className={`setup-page setup ${className}`.trim()} data-colours={step} inert={inert} onKeyDown={onKeyDown} onScroll={(e) => setScrolled(e.currentTarget.scrollTop > 0)}>
      {drawn ? stage : <StageSlot {...(stage as StageProps)} />}
      <div className={`setup-bar${scrolled ? " over" : ""}`} data-tauri-drag-region>
        <div className="setup-bar-start">{onBack && <TextAction onClick={onBack}>{backLabel}</TextAction>}</div>
        {position && <div className="setup-position" data-tauri-drag-region>{position}</div>}
        <div className="setup-bar-end">{onCancel && <TextAction onClick={onCancel}>{cancelLabel}</TextAction>}</div>
      </div>
      {bodyClass ? <div className={bodyClass}>{children}</div> : children}
      {footer && <div className="setup-foot">{footer}</div>}
    </div>
  );
}
