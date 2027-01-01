import { Fragment, type ButtonHTMLAttributes, type ReactElement, type ReactNode } from "react";
import { Tooltip } from "./Tooltip";
import "./ui.css";

/** `tip` on a shared control: a second fact, or why it can't be used, on pointing at it and on keyboard focus. */
const tipped = (tip: ReactNode, control: ReactElement) => (tip ? <Tooltip text={tip}>{control}</Tooltip> : control);

/** Paper Segmented: one of a few choices; the chosen segment is raised with a text-mute edge and 600 text (ivory is
 *  for the primary key). Arrow keys move the choice; the focus ring goes round the whole control. An unavailable
 *  choice with a `tip` takes focus to say why, and is not chosen. */
export function Segmented<T extends string>({ options, value, onChange, label, disabled, size = "md" }: {
  options: { value: T; label: ReactNode; disabled?: boolean; tip?: ReactNode }[];
  value: T;
  onChange: (value: T) => void;
  label: string;
  disabled?: boolean;
  /** md 36 px; sm 28 px. */
  size?: "md" | "sm";
}) {
  const usable = options.filter((o) => !o.disabled);
  // With no enabled option chosen, the first enabled one takes the Tab stop, so the group can still be reached.
  const stop = usable.some((o) => o.value === value) ? value : usable[0]?.value;
  const onKeyDown = (e: React.KeyboardEvent<HTMLDivElement>) => {
    const step = e.key === "ArrowRight" || e.key === "ArrowDown" ? 1 : e.key === "ArrowLeft" || e.key === "ArrowUp" ? -1 : 0;
    if (!step || disabled || !usable.length) return;
    e.preventDefault();
    const stops = options.filter((o) => !o.disabled || o.tip);
    const on = (e.target as HTMLElement).dataset.value;
    const from = stops.some((o) => o.disabled && o.value === on) ? on : value;
    const next = stops[(stops.findIndex((o) => o.value === from) + step + stops.length) % stops.length];
    if (!next.disabled) onChange(next.value);
    e.currentTarget.querySelector<HTMLElement>(`[data-value="${next.value}"]`)?.focus();
  };
  return (
    <div className={`ui-seg ${size}`} role="radiogroup" aria-label={label} aria-disabled={disabled || undefined} onKeyDown={onKeyDown}>
      {options.map((o) => (
        <Fragment key={o.value}>{tipped(o.tip,
          <button type="button" role="radio" data-value={o.value} aria-checked={o.value === value}
            tabIndex={o.value === stop ? 0 : -1} disabled={disabled || o.disabled} onClick={() => onChange(o.value)}>
            {o.label}
          </button>)}
        </Fragment>
      ))}
    </div>
  );
}

/** Paper Toggle: the wordless ivory switch for one setting, a 36 × 20 track in a 24 px high hit area. `label` names the
 *  setting for a screen reader; the row's text names it on screen. */
export function Toggle({ checked, onChange, label, disabled, tip }:
  { checked: boolean; onChange: (on: boolean) => void; label: string; disabled?: boolean; tip?: ReactNode }) {
  return tipped(tip,
    <button type="button" role="switch" aria-checked={checked} aria-label={label} className="ui-toggle" disabled={disabled}
      onClick={() => onChange(!checked)}>
      <span className="track" aria-hidden="true"><span className="knob" /></span>
    </button>,
  );
}

/** A small choice inside a field or a row of starters. `pressed` marks the chosen one; `mono` for names and paths. */
export function Chip({ pressed, mono, className = "", type = "button", ...rest }:
  ButtonHTMLAttributes<HTMLButtonElement> & { pressed?: boolean; mono?: boolean }) {
  return <button type={type} aria-pressed={pressed} className={`ui-chip${mono ? " mono" : ""} ${className}`.trim()} {...rest} />;
}

const SPOKEN = { more: "More", close: "Close", flag: "Mark for follow-up", list: "Hide the list", reply: "Write a reply",
  previous: "Previous", next: "Next", editor: "Open in editor", edit: "Edit", remove: "Remove",
  expand: "Open full size", shrink: "Show the list", settings: "Settings", history: "Show history", add: "New task",
  bell: "Pause notifications for 1 hour", "bell-off": "Resume notifications", help: "Help" } as const;
export type Icon = keyof typeof SPOKEN;
/** Lucide drawings (ISC licence), unchanged, on a 24 px grid. */
const LUCIDE: Partial<Record<Icon, string>> = {
  previous: "M15 18l-6-6 6-6",
  next: "M9 18l6-6-6-6",
  editor: "M15 3h6v6M10 14L21 3M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6",
  edit: "M21.174 6.812a1 1 0 0 0-3.986-3.987L3.842 16.174a2 2 0 0 0-.5.83l-1.321 4.352a.5.5 0 0 0 .623.622l4.353-1.32a2 2 0 0 0 .83-.497zM15 5l4 4",
  remove: "M10 11v6M14 11v6M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6M3 6h18M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2",
  expand: "M15 3h6v6M21 3l-7 7M3 21l7-7M9 21H3v-6",
  shrink: "M14 10l7-7M20 10h-6V4M3 21l7-7M4 14h6v6",
  settings: "M9.671 4.136a2.34 2.34 0 0 1 4.659 0 2.34 2.34 0 0 0 3.319 1.915 2.34 2.34 0 0 1 2.33 4.033 2.34 2.34 0 0 0 0 3.831 2.34 2.34 0 0 1-2.33 4.033 2.34 2.34 0 0 0-3.319 1.915 2.34 2.34 0 0 1-4.659 0 2.34 2.34 0 0 0-3.32-1.915 2.34 2.34 0 0 1-2.33-4.033 2.34 2.34 0 0 0 0-3.831A2.34 2.34 0 0 1 6.35 6.051a2.34 2.34 0 0 0 3.319-1.915M15 12a3 3 0 1 1-6 0a3 3 0 0 1 6 0z",
  history: "M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8M3 3v5h5M12 7v5l4 2",
  add: "M5 12h14M12 5v14",
  bell: "M10.268 21a2 2 0 0 0 3.464 0M3.262 15.326A1 1 0 0 0 4 17h16a1 1 0 0 0 .74-1.673C19.41 13.956 18 12.499 18 8A6 6 0 0 0 6 8c0 4.499-1.411 5.956-2.738 7.326",
  "bell-off": "M10.268 21a2 2 0 0 0 3.464 0M17 17H4a1 1 0 0 1-.74-1.673C4.59 13.956 6 12.499 6 8a6 6 0 0 1 .258-1.742M2 2l20 20M8.668 3.01A6 6 0 0 1 18 8c0 2.687.77 4.653 1.707 6.05",
};

/** Paper IconButton, in a 24 px hit area, or 36 px beside answer keys (`lg`). `aria-label` defaults to what the icon does.
 *  Its hover text is that name, or `tip` with a shortcut (`keys`); a fact that only `tip` holds also goes into
 *  `aria-label`. `on`: marked (flag) or open (history). `help` is the question mark after a word: pass "About …" as
 *  `aria-label` and the explanation as `tip`, one paragraph for each array element; it opens on a click too. `children`
 *  stand after the icon and take the place of the hover text. */
export function IconButton({ icon, on, lg, tip, keys, className = "", type = "button", children, ...rest }:
  ButtonHTMLAttributes<HTMLButtonElement> & { icon: Icon; lg?: boolean; on?: boolean; tip?: ReactNode; keys?: string }) {
  const name = rest["aria-label"] ?? (icon === "history" && on ? "Hide history" : SPOKEN[icon]);
  const text = tip ?? (children ? undefined : name);
  const help = icon === "help";
  const button = (
    <button type={type} aria-pressed={icon === "flag" ? !!on : undefined}
      className={`ui-icon-button${on ? " on" : ""}${lg ? " lg" : ""} ${className}`.trim()} {...rest} aria-label={name}>
      <svg width="16" height="16" viewBox={LUCIDE[icon] ? "0 0 24 24" : "0 0 16 16"} fill="none" stroke="currentColor" strokeWidth={LUCIDE[icon] ? "2.25" : "1.5"}
        strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
        {LUCIDE[icon] && <path d={LUCIDE[icon]} />}
        {icon === "more" && <g fill="currentColor" stroke="none"><circle cx="3" cy="8" r="1.5" /><circle cx="8" cy="8" r="1.5" /><circle cx="13" cy="8" r="1.5" /></g>}
        {icon === "close" && <path d="M4.5 4.5l7 7M11.5 4.5l-7 7" />}
        {icon === "flag" && <><path d="M4 2v12" /><path d="M4 2.5h9l-2.2 3 2.2 3H4" fill={on ? "currentColor" : "none"} /></>}
        {icon === "list" && <path d="M3.5 2.75h9A1.5 1.5 0 0 1 14 4.25v7.5a1.5 1.5 0 0 1-1.5 1.5h-9A1.5 1.5 0 0 1 2 11.75v-7.5a1.5 1.5 0 0 1 1.5-1.5zM6.25 2.75v10.5" />}
        {help && <><path d="M14.25 8A6.25 6.25 0 1 1 1.75 8a6.25 6.25 0 0 1 12.5 0zM6.25 6.4a1.75 1.75 0 1 1 2.7 1.47c-.6.39-.95.73-.95 1.33" /><circle cx="8" cy="11.3" r="0.9" fill="currentColor" stroke="none" /></>}
        {icon === "reply" && <path d="M3.5 2.75h9A1.5 1.5 0 0 1 14 4.25v5.5a1.5 1.5 0 0 1-1.5 1.5H8l-3 2.5v-2.5H3.5A1.5 1.5 0 0 1 2 9.75v-5.5a1.5 1.5 0 0 1 1.5-1.5zM5 5.75h6M5 8.25h3.5" />}
      </svg>
      {children}
    </button>
  );
  return text ? <Tooltip text={text} keys={keys} said={!help} click={help}>{button}</Tooltip> : button;
}

/** Spread on free-text fields: file names, commands and code words must not be corrected or completed by macOS, whose
 *  offer also takes the Return that was meant for the field. */
export const PLAIN_TEXT = { spellCheck: false, autoCorrect: "off", autoCapitalize: "off", autoComplete: "off", writingsuggestions: "false" } as const;
