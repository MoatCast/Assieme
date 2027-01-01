import { cloneElement, Fragment, useEffect, useId, useLayoutEffect, useRef, useState, type HTMLAttributes, type ReactElement, type ReactNode, type SyntheticEvent } from "react";
import { coded } from "./Status";
import "./ui.css";

const GAP = 6, EDGE = 8; // --spacing-1_5 from its control, and 8 px from the window's edges, as menus
// The browser's top layer: above sheets, and no box that scrolls cuts the tip off. Without it (jsdom) the fixed position does.
const TOP_LAYER = "showPopover" in HTMLElement.prototype;

/** Paper Tooltip: a second fact, a name or a shortcut, after 300 ms of pointing and at once on keyboard focus. It goes on
 *  leaving (not when the pointer moves onto it), blur, a press, scrolling and Escape. Never the only place of a warning,
 *  an error or the way to do an action. Around a disabled control, the control keeps its place in the Tab order and says
 *  why it can't be used. */
export function Tooltip({ text, keys, said, click, children }: {
  /** One line, or an array of paragraphs: an array (also of one) draws the 312 px explanation box. */
  text: ReactNode | ReactNode[];
  /** A shortcut after the text, in text-mute: "⌘⇧L". */
  keys?: string;
  /** The control's own name already says the text: it is not read twice. */
  said?: boolean;
  /** Also opens on a click, for the question mark. */
  click?: boolean;
  /** One element that passes its props on to an HTML element. */
  children: ReactElement;
}): ReactNode {
  const id = useId();
  const [open, setOpen] = useState(false);
  const control = useRef<HTMLElement>(null);
  const tip = useRef<HTMLSpanElement>(null);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const turn = (on: boolean, ms = 0) => {
    clearTimeout(timer.current);
    const go = () => setOpen(on && !control.current?.matches('[aria-haspopup][aria-expanded="true"]')); // its open menu says more
    if (ms) timer.current = setTimeout(go, ms);
    else go();
  };
  useEffect(() => () => clearTimeout(timer.current), []);

  const place = () => {
    const el = tip.current, to = control.current?.getBoundingClientRect();
    if (!el || !to) return;
    const me = el.getBoundingClientRect();
    const below = to.bottom + GAP;
    el.style.left = `${Math.max(EDGE, Math.min(to.left + (to.width - me.width) / 2, window.innerWidth - EDGE - me.width))}px`;
    el.style.top = `${below + me.height <= window.innerHeight - EDGE ? below : Math.max(EDGE, to.top - GAP - me.height)}px`;
  };
  useLayoutEffect(() => {
    if (!open) return;
    const el = tip.current;
    if (TOP_LAYER) el?.showPopover();
    const since = performance.now();
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      turn(false);
      if ((e.target as HTMLElement).closest?.(".ui-terminal")) return; // it is the agent's: Escape interrupts it
      e.preventDefault();
      e.stopPropagation();
    };
    const onScroll = (e: Event) => {
      if (!(e.target as Node).contains(control.current)) return; // a terminal that prints
      if (performance.now() - since < 100) place(); // focus itself brings a control into view
      else turn(false);
    };
    document.addEventListener("keydown", onKey, true);
    document.addEventListener("scroll", onScroll, true);
    return () => {
      if (TOP_LAYER && el?.isConnected) el.hidePopover();
      document.removeEventListener("keydown", onKey, true);
      document.removeEventListener("scroll", onScroll, true);
    };
  }, [open]); // eslint-disable-line react-hooks/exhaustive-deps
  useLayoutEffect(() => { if (open) place(); }); // the text may have changed

  const own = children.props as HTMLAttributes<HTMLElement> & { disabled?: boolean };
  const then = <E extends SyntheticEvent<HTMLElement>>(theirs: ((e: E) => void) | undefined, ours: () => void) => (e: E) => {
    control.current = e.currentTarget;
    theirs?.(e);
    ours();
  };
  const shown = Array.isArray(text);
  return (
    <>
      {cloneElement(children as ReactElement<typeof own>, {
        ...(own.disabled ? { disabled: undefined, "aria-disabled": true, onKeyDown: undefined } : {}),
        "aria-describedby": [own["aria-describedby"], !said && id].filter(Boolean).join(" ") || undefined,
        onPointerEnter: then(own.onPointerEnter, () => turn(true, 300)),
        onPointerLeave: then(own.onPointerLeave, () => turn(false, 100)),
        onPointerDown: then(own.onPointerDown, () => turn(false)),
        onFocus: then(own.onFocus, () => control.current?.matches(":focus-visible") && turn(true)),
        onBlur: then(own.onBlur, () => turn(false)),
        onClick: then(own.disabled ? (e: SyntheticEvent) => { e.preventDefault(); e.stopPropagation(); } : own.onClick, () => turn(!!click)),
      })}
      {(open || !said) && (
        <span ref={tip} id={id} role="tooltip" popover={TOP_LAYER ? "manual" : undefined} hidden={!open} className={`ui-tip${shown ? " box" : ""}`}
          onPointerEnter={() => turn(true)} onPointerLeave={() => turn(false, 100)}>
          {/* The spaces are not drawn; they keep the words apart for a screen reader. */}
          {shown ? text.map((t, i) => <Fragment key={i}>{i > 0 && " "}<span>{coded(t)}</span></Fragment>) : <span>{coded(text)}</span>}
          {keys && <>{" "}<span className="keys">{keys}</span></>}
        </span>
      )}
    </>
  );
}
