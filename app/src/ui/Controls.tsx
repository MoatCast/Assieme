import type { ButtonHTMLAttributes, ReactNode } from "react";
import "./ui.css";

/** Paper Segmented: one of a few choices; the chosen segment is raised with a text-mute edge and 600 text (ivory is
 *  for the primary key). Arrow keys move the choice; the focus ring goes round the whole control. */
export function Segmented<T extends string>({ options, value, onChange, label, disabled, size = "md" }: {
  options: { value: T; label: ReactNode; disabled?: boolean }[];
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
    const next = usable[(usable.findIndex((o) => o.value === value) + step + usable.length) % usable.length];
    onChange(next.value);
    e.currentTarget.querySelector<HTMLElement>(`[data-value="${next.value}"]`)?.focus();
  };
  return (
    <div className={`ui-seg ${size}`} role="radiogroup" aria-label={label} aria-disabled={disabled || undefined} onKeyDown={onKeyDown}>
      {options.map((o) => (
        <button key={o.value} type="button" role="radio" data-value={o.value} aria-checked={o.value === value}
          tabIndex={o.value === stop ? 0 : -1} disabled={disabled || o.disabled} onClick={() => onChange(o.value)}>
          {o.label}
        </button>
      ))}
    </div>
  );
}

/** Paper Toggle: the wordless ivory switch for one setting, a 36 × 20 track in a 24 px high hit area. `label` names the
 *  setting for a screen reader; the row's text names it on screen. */
export function Toggle({ checked, onChange, label, disabled }: { checked: boolean; onChange: (on: boolean) => void; label: string; disabled?: boolean }) {
  return (
    <button type="button" role="switch" aria-checked={checked} aria-label={label} className="ui-toggle" disabled={disabled}
      onClick={() => onChange(!checked)}>
      <span className="track" aria-hidden="true"><span className="knob" /></span>
    </button>
  );
}

/** A small choice inside a field or a row of starters. `pressed` marks the chosen one; `mono` for names and paths. */
export function Chip({ pressed, mono, className = "", type = "button", ...rest }:
  ButtonHTMLAttributes<HTMLButtonElement> & { pressed?: boolean; mono?: boolean }) {
  return <button type={type} aria-pressed={pressed} className={`ui-chip${mono ? " mono" : ""} ${className}`.trim()} {...rest} />;
}

const SPOKEN = { more: "More", close: "Close", flag: "Mark for follow-up", list: "Hide the list", reply: "Write a reply",
  previous: "Previous", next: "Next", editor: "Open in editor", edit: "Edit", remove: "Remove" } as const;
/** Lucide drawings (ISC licence), unchanged, on a 24 px grid. Each says its name on pointing at it. */
const LUCIDE: Partial<Record<keyof typeof SPOKEN, string>> = {
  previous: "M15 18l-6-6 6-6",
  next: "M9 18l6-6-6-6",
  editor: "M15 3h6v6M10 14L21 3M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6",
  edit: "M21.174 6.812a1 1 0 0 0-3.986-3.987L3.842 16.174a2 2 0 0 0-.5.83l-1.321 4.352a.5.5 0 0 0 .623.622l4.353-1.32a2 2 0 0 0 .83-.497zM15 5l4 4",
  remove: "M10 11v6M14 11v6M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6M3 6h18M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2",
};

/** Paper IconButton: the one × (close), ••• (more), flag (follow-up, `on` when marked) list (hides the list),
 *  reply, previous, next, editor, edit and remove, in a 24 px hit area, or 36 px beside answer keys (`lg`). `aria-label` defaults to what the icon does; `children` stand after the icon. */
export function IconButton({ icon, on, lg, className = "", type = "button", children, ...rest }:
  ButtonHTMLAttributes<HTMLButtonElement> & { icon: keyof typeof SPOKEN; lg?: boolean; on?: boolean }) {
  return (
    <button type={type} aria-label={SPOKEN[icon]} title={LUCIDE[icon] && SPOKEN[icon]} aria-pressed={icon === "flag" ? !!on : undefined}
      className={`ui-icon-button${on ? " on" : ""}${lg ? " lg" : ""} ${className}`.trim()} {...rest}>
      <svg width="16" height="16" viewBox={LUCIDE[icon] ? "0 0 24 24" : "0 0 16 16"} fill="none" stroke="currentColor" strokeWidth={LUCIDE[icon] ? "2.25" : "1.5"}
        strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
        {LUCIDE[icon] && <path d={LUCIDE[icon]} />}
        {icon === "more" && <g fill="currentColor" stroke="none"><circle cx="3" cy="8" r="1.5" /><circle cx="8" cy="8" r="1.5" /><circle cx="13" cy="8" r="1.5" /></g>}
        {icon === "close" && <path d="M4.5 4.5l7 7M11.5 4.5l-7 7" />}
        {icon === "flag" && <><path d="M4 2v12" /><path d="M4 2.5h9l-2.2 3 2.2 3H4" fill={on ? "currentColor" : "none"} /></>}
        {icon === "list" && <path d="M3.5 2.75h9A1.5 1.5 0 0 1 14 4.25v7.5a1.5 1.5 0 0 1-1.5 1.5h-9A1.5 1.5 0 0 1 2 11.75v-7.5a1.5 1.5 0 0 1 1.5-1.5zM6.25 2.75v10.5" />}
        {icon === "reply" && <path d="M3.5 2.75h9A1.5 1.5 0 0 1 14 4.25v5.5a1.5 1.5 0 0 1-1.5 1.5H8l-3 2.5v-2.5H3.5A1.5 1.5 0 0 1 2 9.75v-5.5a1.5 1.5 0 0 1 1.5-1.5zM5 5.75h6M5 8.25h3.5" />}
      </svg>
      {children}
    </button>
  );
}

/** Spread on free-text fields: file names, commands and code words must not be corrected or completed by macOS, whose
 *  offer also takes the Return that was meant for the field. */
export const PLAIN_TEXT = { spellCheck: false, autoCorrect: "off", autoCapitalize: "off", autoComplete: "off", writingsuggestions: "false" } as const;
