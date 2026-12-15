import { useEffect, useId, useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import "./ui.css";

const ITEMS = '[role^="menuitem"]:not(:disabled)';

/** A button that opens a popover menu (Paper "Appearance menu open", "This Mac menu"). Arrow keys, Home and End move
 *  between items; Escape or Tab closes and focus returns to the button; a click outside or on an item closes it. */
export function MenuButton({ label, children, className = "", align = "start", width, ariaLabel }: {
  label: ReactNode;
  children: ReactNode;
  className?: string;
  align?: "start" | "end";
  width?: number;
  ariaLabel?: string;
}) {
  const [open, setOpen] = useState(false);
  const anchor = useRef<HTMLSpanElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const id = useId();

  useEffect(() => {
    if (!open) return;
    menu.current?.querySelector<HTMLElement>(ITEMS)?.focus();
    const outside = (e: MouseEvent) => !anchor.current?.contains(e.target as Node) && setOpen(false);
    document.addEventListener("mousedown", outside);
    return () => document.removeEventListener("mousedown", outside);
  }, [open]);

  // A menu that would run past the window's bottom opens upward when that fits, else scrolls on the side with more room;
  // one that would run past its right edge moves left to stay inside (bug 7: Add agent's Coding agent menu).
  const [place, setPlace] = useState<CSSProperties>({});
  useLayoutEffect(() => {
    if (!open || !menu.current || !anchor.current) return setPlace({});
    const MARGIN = 8;
    const box = menu.current.getBoundingClientRect(), at = anchor.current.getBoundingClientRect();
    const past = box.right - (window.innerWidth - MARGIN);
    const x: CSSProperties = align === "start" && past > 0 ? { left: -Math.min(past, box.left - MARGIN) } : {};
    const below = window.innerHeight - at.bottom - MARGIN, above = at.top - MARGIN;
    const up = { top: "auto", bottom: "calc(100% + var(--spacing-1_5))" };
    if (box.height <= below) setPlace({ ...x, maxHeight: below, overflowY: "auto" }); // room to grow, then it scrolls
    else if (box.height <= above) setPlace({ ...x, ...up });
    else if (above > below) setPlace({ ...x, ...up, maxHeight: above, overflowY: "auto" });
    else setPlace({ ...x, maxHeight: Math.max(below, 160), overflowY: "auto" });
  }, [open, align]);

  const close = () => {
    setOpen(false);
    button.current?.focus();
  };
  const onKeyDown = (e: React.KeyboardEvent) => {
    const items = [...(menu.current?.querySelectorAll<HTMLElement>(ITEMS) ?? [])];
    const at = items.indexOf(document.activeElement as HTMLElement);
    const go = (i: number) => {
      e.preventDefault();
      items[(i + items.length) % items.length]?.focus();
    };
    if (e.key === "ArrowDown") go(at + 1);
    else if (e.key === "ArrowUp") go(at < 0 ? -1 : at - 1);
    else if (e.key === "Home") go(0);
    else if (e.key === "End") go(-1);
    else if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      close();
    } else if (e.key === "Tab") {
      button.current?.focus(); // the browser then moves on from the menu button
      setOpen(false);
    }
  };
  const onClick = (e: React.MouseEvent) => {
    const item = (e.target as HTMLElement).closest(ITEMS);
    if (item && !item.hasAttribute("data-keep-open")) close();
  };

  return (
    <span className="ui-menu-anchor" ref={anchor}>
      <button ref={button} type="button" className={className} aria-haspopup="menu" aria-expanded={open} aria-controls={open ? id : undefined}
        aria-label={ariaLabel} onClick={() => setOpen((o) => !o)}
        onKeyDown={(e) => e.key === "ArrowDown" && !open && (e.preventDefault(), setOpen(true))}>
        {label}
      </button>
      {open && (
        <div ref={menu} id={id} role="menu" className={`ui-menu${align === "end" ? " end" : ""}`} style={{ ...(width ? { width } : {}), ...place }}
          onKeyDown={onKeyDown} onClick={onClick}>
          {children}
        </div>
      )}
    </span>
  );
}

/** One choice. `checked` makes it a radio item with a ✓; `hint` is the right-hand text (a shortcut or a status).
 *  `keepOpen`: choosing it changes the open menu (shows more items) instead of closing it. `second`: another action
 *  of the same row, an item of its own drawn over the hint while the row is pointed at or holds focus (Paper
 *  "More windows 1"). It is hidden with opacity, so the arrow keys still reach it. */
export function MenuItem({ children, onSelect, checked, hint, disabled, mono, keepOpen, second }: {
  children: ReactNode;
  onSelect?: () => void;
  checked?: boolean;
  hint?: ReactNode;
  disabled?: boolean;
  mono?: boolean;
  keepOpen?: boolean;
  second?: { label: string; spoken: string; onSelect: () => void };
}) {
  const radio = checked !== undefined;
  const item = (
    <button type="button" role={radio ? "menuitemradio" : "menuitem"} aria-checked={radio ? checked : undefined} tabIndex={-1}
      className="ui-menu-item" disabled={disabled} onClick={onSelect} data-keep-open={keepOpen || undefined}>
      {radio && <span className="check" aria-hidden="true">{checked ? "✓" : ""}</span>}
      <span className="label" style={mono ? { fontFamily: "var(--font-code)" } : undefined}>{children}</span>
      {hint !== undefined && <span className="hint">{hint}</span>}
    </button>
  );
  if (!second) return item;
  return (
    <div className="ui-menu-row">
      {item}
      <button type="button" role="menuitem" tabIndex={-1} className="ui-menu-second" aria-label={second.spoken} onClick={second.onSelect}>{second.label}</button>
    </div>
  );
}

/** A small label above a group of items, with an optional right-hand status ("On This Mac · Ready now"). */
export function MenuHeading({ children, aside }: { children: ReactNode; aside?: ReactNode }) {
  return <div className="ui-menu-heading" role="presentation"><span>{children}</span>{aside && <span>{aside}</span>}</div>;
}

export const MenuNote = ({ children }: { children: ReactNode }) => <div className="ui-menu-note" role="presentation">{children}</div>;
export const MenuDivider = () => <div className="ui-menu-divider" role="separator" />;
