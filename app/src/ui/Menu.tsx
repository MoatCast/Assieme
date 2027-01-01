import { Fragment, useEffect, useId, useLayoutEffect, useRef, useState, type ButtonHTMLAttributes, type CSSProperties, type ReactNode } from "react";
import { PLAIN_TEXT } from "./Controls";
import { coded, StatusMark } from "./Status";
import { Tooltip } from "./Tooltip";
import "./ui.css";

const ITEMS = '[role^="menuitem"]:not(:disabled)';
/** What the arrow keys reach: a menu's items and its text field. Not those of a row menu or submenu open inside it
 *  (each a `data-popover`). */
const own = (box: HTMLElement | null, inside: HTMLElement | null = null) =>
  [...(box?.querySelectorAll<HTMLElement>(`${ITEMS}, input:not(:disabled)`) ?? [])].filter((el) => el.parentElement?.closest("[data-popover]") === inside);
/** Arrow keys, Home and End move between `items`; true when the key was one of them. */
function moveFocus(e: React.KeyboardEvent, items: HTMLElement[]) {
  const at = items.indexOf(document.activeElement as HTMLElement);
  const go = (i: number) => {
    e.preventDefault();
    items[(i + items.length) % items.length]?.focus();
  };
  const chips = !!document.activeElement?.closest("[data-chips]"); // items side by side: Left and Right move too
  if (e.key === "ArrowDown" || (chips && e.key === "ArrowRight")) go(at + 1);
  else if (e.key === "ArrowUp" || (chips && e.key === "ArrowLeft")) go(at < 0 ? -1 : at - 1);
  else if (document.activeElement instanceof HTMLInputElement) return false; // Home and End are the field's
  else if (e.key === "Home") go(0);
  else if (e.key === "End") go(-1);
  else return false;
  return true;
}

/** A button that opens a popover menu (Paper "Appearance menu open", "This Mac menu"). Arrow keys, Home and End move
 *  between items; Escape or Tab closes and focus returns to the button; a click outside or on an item closes it. The
 *  chosen item takes focus first, or the element with `data-menu-first`, such as a search field. */
export function MenuButton({ label, children, className = "", align = "start", width, ariaLabel, onOpen, buttonProps, tip }: {
  label: ReactNode;
  children: ReactNode;
  className?: string;
  align?: "start" | "end";
  width?: number;
  ariaLabel?: string;
  /** Runs each time the menu opens. */
  onOpen?: () => void;
  /** More attributes for the button (Dropdown: its name, description, invalid and disabled). */
  buttonProps?: ButtonHTMLAttributes<HTMLButtonElement>;
  /** A second fact, or why it can't be used, on pointing at the button and on keyboard focus. */
  tip?: ReactNode;
}) {
  const [open, setOpen] = useState(false);
  const anchor = useRef<HTMLSpanElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const id = useId();

  const opened = useRef(onOpen);
  opened.current = onOpen;
  useEffect(() => {
    if (!open) return;
    opened.current?.();
    const items = own(menu.current).filter((i) => i.matches(ITEMS));
    (menu.current?.querySelector<HTMLElement>("[data-menu-first]") ?? items.find((i) => i.getAttribute("aria-checked") === "true") ?? items[0])?.focus();
    const outside = (e: MouseEvent) => !anchor.current?.contains(e.target as Node) && setOpen(false);
    document.addEventListener("mousedown", outside);
    return () => document.removeEventListener("mousedown", outside);
  }, [open]); // eslint-disable-line react-hooks/exhaustive-deps

  // Placed against the window, so no scrolling column or panel cuts it off. A menu that would run past the window's
  // bottom opens upward when that fits, else scrolls on the side with more room; one that would run past its right edge
  // moves left to stay inside (bug 7: Add agent's Coding agent menu). It follows its button when the page scrolls.
  const [at, setAt] = useState<CSSProperties>({});
  useLayoutEffect(() => {
    if (!open || !menu.current || !anchor.current) return setAt({});
    const GAP = 6, MARGIN = 8; // --spacing-1_5, and the menus' 8 px from the window's edges
    const box = menu.current.getBoundingClientRect(); // its own size, before any limit
    const place = () => {
      const to = anchor.current!.getBoundingClientRect();
      const left = Math.max(MARGIN, Math.min(align === "end" ? to.right - box.width : to.left, window.innerWidth - MARGIN - box.width));
      const below = window.innerHeight - to.bottom - MARGIN, above = to.top - MARGIN;
      const down = { left, top: to.bottom + GAP }, up = { left, bottom: window.innerHeight - to.top + GAP };
      if (box.height + GAP <= below) setAt({ ...down, maxHeight: below - GAP }); // room to grow, then it scrolls
      else if (box.height + GAP <= above) setAt(up);
      else if (above > below) setAt({ ...up, maxHeight: above - GAP });
      else setAt({ ...down, maxHeight: Math.max(below - GAP, 160) });
    };
    place();
    const scrolled = (e: Event) => !menu.current?.contains(e.target as Node) && place();
    window.addEventListener("scroll", scrolled, true);
    window.addEventListener("resize", place);
    return () => {
      window.removeEventListener("scroll", scrolled, true);
      window.removeEventListener("resize", place);
    };
  }, [open, align]);

  const close = () => {
    setOpen(false);
    button.current?.focus();
  };
  // A name field done (MenuNameField): a name saved from a row menu ends the menu, as choosing an item does; otherwise
  // focus goes to the row that takes the field's place.
  useEffect(() => {
    const el = menu.current;
    if (!open || !el) return;
    const done = (e: Event) => {
      const field = e.target as HTMLElement;
      const box = field.closest<HTMLElement>('[role="menu"]')!;
      const inside = box.hasAttribute("data-popover") ? box : null;
      if ((e as CustomEvent<{ saved: boolean }>).detail.saved && inside) return close();
      const at = own(box, inside).filter((i) => i.compareDocumentPosition(field) & Node.DOCUMENT_POSITION_FOLLOWING).length;
      setTimeout(() => own(box, inside)[at]?.focus());
    };
    el.addEventListener("ui-name-done", done);
    return () => el.removeEventListener("ui-name-done", done);
  }, [open]); // eslint-disable-line react-hooks/exhaustive-deps
  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.altKey && (e.key === "ArrowUp" || e.key === "ArrowDown")) return; // Alt+arrows reorder rows (This Mac menu)
    if (moveFocus(e, own(menu.current))) return;
    if (e.key === "Escape") {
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

  const opener = (
    <button ref={button} type="button" className={className} aria-haspopup="menu" aria-expanded={open} aria-controls={open ? id : undefined}
      aria-label={ariaLabel} {...buttonProps} onClick={() => setOpen((o) => !o)}
      onKeyDown={(e) => e.key === "ArrowDown" && !open && (e.preventDefault(), setOpen(true))}>
      {label}
    </button>
  );
  return (
    <span className="ui-menu-anchor" ref={anchor}>
      {tip ? <Tooltip text={tip}>{opener}</Tooltip> : opener}
      {open && (
        <div ref={menu} id={id} role="menu" className="ui-menu" style={{ ...(width ? { width } : {}), ...at }}
          onKeyDown={onKeyDown} onClick={onClick}>
          {/* The rows scroll in a plain box inside: a menu that scrolled itself would cut off its submenus in WebKit. */}
          <div className="ui-menu-scroll" role="presentation">{children}</div>
        </div>
      )}
    </span>
  );
}

/** A row menu or submenu: a `role="menu"` beside its row, inside the menu's element so a click in it is not "outside".
 *  Its keys stay in it; Escape (and ArrowLeft for a submenu) closes only it, with focus back on its row, and a press
 *  outside it and its row closes it. `focus`: its first item takes focus (not when it opened on pointing). */
function Popover({ children, owner, onClose, sub, width, focus = true }: {
  children: ReactNode; owner: React.RefObject<HTMLElement | null>; onClose: () => void; sub?: boolean; width?: number; focus?: boolean;
}) {
  const box = useRef<HTMLDivElement>(null);
  const [at, setAt] = useState<CSSProperties>({});
  // Placed before the first paint; a hidden element could not take focus.
  useLayoutEffect(() => {
    const row = owner.current?.getBoundingClientRect(), me = box.current?.getBoundingClientRect();
    if (!row || !me) return;
    const GAP = 4, MARGIN = 8; // --spacing-1, and the menus' 8 px from the window's edges
    const out = owner.current!.closest(".ui-menu")?.getBoundingClientRect();
    const right = sub ? row.right + GAP : (out?.right ?? row.right) + GAP;
    const left = right + me.width > window.innerWidth - MARGIN ? Math.max(MARGIN, row.left - GAP - me.width) : right;
    const top = Math.max(MARGIN, Math.min(row.top - GAP * 1.5, window.innerHeight - MARGIN - me.height));
    setAt({ left, top });
  }, [owner, sub]);
  useLayoutEffect(() => {
    if (focus) own(box.current, box.current)[0]?.focus();
  }, [focus]);
  const closing = useRef(onClose);
  closing.current = onClose;
  useEffect(() => {
    const press = (e: MouseEvent) => {
      const t = e.target as Node;
      if (!box.current?.contains(t) && !owner.current?.contains(t)) closing.current();
    };
    document.addEventListener("mousedown", press);
    return () => document.removeEventListener("mousedown", press);
  }, [owner]);
  const close = () => {
    onClose();
    owner.current?.focus();
  };
  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === "Tab") return; // the menu closes
    e.stopPropagation();
    if (moveFocus(e, own(box.current, box.current))) return;
    if (e.key === "Escape" || (sub && e.key === "ArrowLeft")) {
      e.preventDefault();
      close();
    }
  };
  return (
    <div ref={box} role="menu" data-popover className={`ui-menu ui-menu-pop${sub ? " sub" : ""}`} style={{ width, ...at }} onKeyDown={onKeyDown}
      onContextMenu={(e) => { e.preventDefault(); e.stopPropagation(); }}>
      {children}
    </div>
  );
}

/** A row that may carry a row menu (Control-click, Shift+F10 or the ContextMenu key) and a submenu (pointing at it,
 *  a click, Enter or ArrowRight; pointing at another item of the same menu closes it, unless a name is being typed
 *  in it). `item` draws the row's own item with the props these need. */
function MenuRow({ rowMenu, submenu, submenuWidth, extra, item }: {
  rowMenu?: ReactNode;
  submenu?: ReactNode;
  submenuWidth?: number;
  extra?: ReactNode;
  item: (p: { ref: React.RefObject<HTMLButtonElement | null>; onKeyDown?: (e: React.KeyboardEvent) => void; onClick?: () => void;
    onMouseEnter?: () => void; "aria-haspopup"?: "menu"; "aria-expanded"?: boolean }) => ReactNode;
}) {
  const ref = useRef<HTMLButtonElement>(null);
  const wrap = useRef<HTMLDivElement>(null);
  const [pop, setPop] = useState(false);
  const [sub, setSub] = useState<false | "point" | "focus">(false);
  useEffect(() => {
    const parent = wrap.current?.parentElement?.closest('[role="menu"]');
    if (!sub || !parent) return;
    const over = (e: Event) => {
      const t = e.target as HTMLElement;
      if (t.closest('[role^="menuitem"]') && !wrap.current?.contains(t) && !wrap.current?.querySelector("input")) setSub(false);
    };
    parent.addEventListener("mouseover", over);
    return () => parent.removeEventListener("mouseover", over);
  }, [sub]);
  if (!rowMenu && !submenu && !extra) return <>{item({ ref })}</>;
  const onKeyDown = (e: React.KeyboardEvent) => {
    if (rowMenu && ((e.key === "F10" && e.shiftKey) || e.key === "ContextMenu")) {
      e.preventDefault();
      e.stopPropagation();
      setPop(true);
    } else if (submenu && e.key === "ArrowRight") {
      e.preventDefault();
      e.stopPropagation();
      setSub("focus");
    }
  };
  return (
    <div ref={wrap} className="ui-menu-row" onContextMenu={rowMenu ? (e) => { e.preventDefault(); setPop(true); } : undefined}>
      {item({ ref, onKeyDown, ...(submenu ? { onClick: () => setSub("focus"), onMouseEnter: () => setSub((o) => o || "point"),
        "aria-haspopup": "menu" as const, "aria-expanded": !!sub } : {}) })}
      {extra}
      {pop && <Popover owner={ref} onClose={() => setPop(false)}>{rowMenu}</Popover>}
      {sub && <Popover owner={ref} sub width={submenuWidth} focus={sub === "focus"} onClose={() => setSub(false)}>{submenu}</Popover>}
    </div>
  );
}

/** The mark of the chosen row, for a row that is not a MenuItem. */
export const TICK = <svg width="14" height="14" viewBox="0 0 14 14" fill="none" stroke="var(--color-text)" strokeWidth="2" strokeLinecap="round"
  strokeLinejoin="round" aria-hidden="true"><path d="M2.5 7.5l3 3 6-7" /></svg>;
const CHEVRON = <svg className="chevron" width="12" height="12" viewBox="0 0 12 12" fill="none" stroke="currentColor" strokeWidth="1.5"
  strokeLinecap="round" strokeLinejoin="round" aria-hidden="true"><path d="M4.5 3 7.5 6l-3 3" /></svg>;

/** Paper MenuItem. `checked` makes it a radio item with a ✓ at the start; `hint` is the right-hand text (a shortcut or
 *  a status), and `needs` follows it in the needs-you colour. Lines under the label: `detail` (what choosing it does),
 *  `allowed` and `refused` (with a done or limit mark). A disabled
 *  row with a `detail` dims only its label, so the reason stays readable. `strong`: a 600 label. `keepOpen`: choosing it changes the open
 *  menu (shows more items) instead of closing it. `second`: another action of the same row, an item of its own drawn
 *  over the hint while the row is pointed at or holds focus (Paper "More windows 1"). It is hidden with opacity, so the
 *  arrow keys still reach it. `indent`: a team inside an open folder. `rowMenu`: the items of its row menu; `submenu`:
 *  the items it opens beside it, with a chevron at the end. `picture`: before the label; the tick then stands at the end. */
export function MenuItem({ children, onSelect, checked, hint, needs, detail, allowed, refused, strong, disabled, mono, keepOpen, second,
  indent, rowMenu, submenu, submenuWidth, picture }: {
  children: ReactNode;
  onSelect?: () => void;
  checked?: boolean;
  hint?: ReactNode;
  needs?: string;
  detail?: ReactNode;
  allowed?: ReactNode;
  refused?: ReactNode;
  strong?: boolean;
  disabled?: boolean;
  mono?: boolean;
  keepOpen?: boolean;
  second?: { label: string; spoken: string; onSelect: () => void };
  indent?: boolean;
  rowMenu?: ReactNode;
  submenu?: ReactNode;
  /** px; as wide as its rows without it. */
  submenuWidth?: number;
  picture?: ReactNode;
}) {
  const radio = checked !== undefined;
  const tick = radio && <span className="check">{checked && TICK}</span>;
  const label = <span className={`label${mono ? " mono" : ""}${strong ? " strong" : ""}`}>{coded(children)}</span>;
  return (
    <MenuRow rowMenu={rowMenu} submenu={submenu} submenuWidth={submenuWidth}
      extra={second && <button type="button" role="menuitem" tabIndex={-1} className="ui-menu-second" aria-label={second.spoken} onClick={second.onSelect}>{second.label}</button>}
      item={({ onClick, ...p }) => (
        <button type="button" role={radio ? "menuitemradio" : "menuitem"} aria-checked={radio ? checked : undefined} tabIndex={-1}
          className={`ui-menu-item${picture ? " pictured" : ""}${indent ? " indent" : ""}${disabled && detail ? " says-why" : ""}`} disabled={disabled} aria-disabled={disabled || undefined} onClick={() => { onClick?.(); onSelect?.(); }}
          data-keep-open={keepOpen || submenu ? true : undefined} {...p}>
          {picture ?? tick}
          {detail || allowed || refused
            ? <span className="text">
              {/* The spaces between lines are not drawn in the column; they keep the words apart for a screen reader. */}
              {label}
              {detail && <>{" "}<span className="detail">{coded(detail)}</span></>}
              {allowed && <>{" "}<span className="line"><StatusMark state="done" label="Allowed" inLine /> {allowed}</span></>}
              {refused && <>{" "}<span className="line"><StatusMark state="limit" label="Not allowed" inLine /> {refused}</span></>}
            </span>
            : label}
          <Hint hint={hint} needs={needs} />
          {submenu && CHEVRON}
          {picture && tick}
        </button>
      )} />
  );
}

/** A setting in a menu, on or off: the whole row switches it and the menu stays open. `detail`: a second line; a disabled
 *  row's `detail` says why and stays readable. `mono` for names. `tip`: hover text. */
export function MenuSwitch({ children, checked, onChange, detail, mono, disabled, tip }: {
  children: ReactNode; checked: boolean; onChange: (on: boolean) => void; detail?: ReactNode; mono?: boolean; disabled?: boolean; tip?: ReactNode;
}) {
  const row = (
    <button type="button" role="menuitemcheckbox" aria-checked={checked} tabIndex={-1} data-keep-open disabled={disabled}
      className={`ui-menu-item ui-menu-switch${disabled && detail ? " says-why" : ""}`} onClick={() => onChange(!checked)}>
      <span className="text">
        <span className={`label${mono ? " mono" : ""}`}>{coded(children)}</span>
        {detail && <>{" "}<span className="detail">{coded(detail)}</span></>}
      </span>
      <span className="ui-toggle" aria-hidden="true"><span className="track"><span className="knob" /></span></span>
    </button>
  );
  return tip ? <Tooltip text={tip}>{row}</Tooltip> : row;
}

/** One of a few choices on one row of a menu, which stays open: `segments` are words, `steps` bars that rise and are filled
 *  up to the chosen one. A step has no words, so its hover text is its `label`; a segment has one only with a `tip`. */
export function MenuChoices<T extends string>({ label, options, value, onChange, look }: {
  label: string; options: { value: T; label: string; /** Hover text. */ tip?: string }[]; value: T; onChange: (value: T) => void; look: "segments" | "steps";
}) {
  const at = options.findIndex((o) => o.value === value);
  const steps = look === "steps";
  return (
    <div role="group" aria-label={label} data-chips className={`ui-menu-choices ${steps ? "steps" : "ui-seg md"}`}>
      {options.map((o, i) => {
        const choice = (
          <button type="button" role="menuitemradio" aria-checked={i === at} aria-label={steps ? o.label : undefined} tabIndex={-1} data-keep-open
            className={steps && i <= at ? "on" : ""} onClick={() => onChange(o.value)}>
            {steps ? <span style={{ height: Math.round(12 + (24 * i) / Math.max(1, options.length - 1)) }} /> : o.label}
          </button>
        );
        const tip = o.tip ?? (steps ? o.label : undefined);
        return <Fragment key={o.value}>{tip ? <Tooltip text={tip} said={tip === o.label}>{choice}</Tooltip> : choice}</Fragment>;
      })}
    </div>
  );
}

/** The right-hand text, then " · " and `needs` in the needs-you colour. */
function Hint({ hint, needs }: { hint?: ReactNode; needs?: string }) {
  if (hint === undefined && !needs) return null;
  return <span className="hint">{coded(hint)}{hint !== undefined && needs ? " · " : ""}{needs && <span className="needs">{needs}</span>}</span>;
}

/** A folder of teams (Paper MenuFolder): a chevron, its name, and when closed how many teams it holds and how many need
 *  the person. Choosing it opens or closes it and keeps the menu open. */
export function MenuFolder({ name, open, hint, needs, onToggle, rowMenu }: {
  name: string;
  open: boolean;
  hint?: string;
  needs?: string;
  onToggle: () => void;
  rowMenu?: ReactNode;
}) {
  return (
    <MenuRow rowMenu={rowMenu} item={(p) => (
      <button type="button" role="menuitem" tabIndex={-1} className="ui-menu-item ui-menu-folder" aria-expanded={open} data-keep-open
        onClick={onToggle} {...p}>
        <svg className="chevron" width="12" height="12" viewBox="0 0 12 12" fill="none" aria-hidden="true">
          <path d="M4.5 2.5 8 6l-3.5 3.5" stroke="var(--color-text-soft)" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" />
        </svg>
        <span className="label">{name}</span>
        <Hint hint={hint} needs={needs} />
      </button>
    )} />
  );
}

/** A folder name typed in a menu row (New folder…, Rename folder…): Enter saves, Escape cancels, and its keys stay in
 *  it. `error` shows under it until `onChange` (each edit) clears it. `onSave` answers whether the name was taken; a
 *  refused one keeps the field. */
export function MenuNameField({ initial = "", onSave, onCancel, onChange, error }: {
  initial?: string;
  onSave: (name: string) => boolean | void;
  onCancel: () => void;
  onChange?: () => void;
  error?: string | null;
}) {
  const [name, setName] = useState(initial);
  const id = useId();
  return (
    <div className="ui-menu-field" role="presentation">
      <input {...PLAIN_TEXT} type="text" aria-label="Folder name" value={name} autoFocus onFocus={(e) => e.currentTarget.select()}
        aria-invalid={!!error || undefined} aria-describedby={error ? id : undefined} onChange={(e) => { setName(e.target.value); onChange?.(); }}
        onKeyDown={(e) => {
          e.stopPropagation(); // Tab included: the menu would close under it
          const done = (saved: boolean) => e.currentTarget.dispatchEvent(new CustomEvent("ui-name-done", { bubbles: true, detail: { saved } }));
          if (e.key === "Enter") {
            e.preventDefault();
            if (onSave(name) !== false) done(true);
          } else if (e.key === "Escape") {
            e.preventDefault();
            onCancel();
            done(false);
          }
        }} />
      {error && <span id={id} className="error">{error}</span>}
    </div>
  );
}

/** A small label above a group of items, with an optional right-hand status ("On This Mac · Ready now"). */
export function MenuHeading({ children, aside }: { children: ReactNode; aside?: ReactNode }) {
  return <div className="ui-menu-heading" role="presentation"><span>{children}</span>{aside && <span>{aside}</span>}</div>;
}

export const MenuNote = ({ children }: { children: ReactNode }) => <div className="ui-menu-note" role="presentation">{children}</div>;
export const MenuDivider = () => <div className="ui-menu-divider" role="separator" />;
