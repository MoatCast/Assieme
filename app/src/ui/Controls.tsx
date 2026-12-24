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

const SPOKEN = { more: "More", close: "Close", flag: "Mark for follow-up" } as const;

/** Paper IconButton: the one × (close), ••• (more) and flag (follow-up, `on` when marked), in a 24 px hit area.
 *  `aria-label` defaults to what the icon does. */
export function IconButton({ icon, on, className = "", type = "button", ...rest }:
  ButtonHTMLAttributes<HTMLButtonElement> & { icon: "more" | "close" | "flag"; on?: boolean }) {
  return (
    <button type={type} aria-label={SPOKEN[icon]} aria-pressed={icon === "flag" ? !!on : undefined}
      className={`ui-icon-button${on ? " on" : ""} ${className}`.trim()} {...rest}>
      <svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round"
        strokeLinejoin="round" aria-hidden="true">
        {icon === "more" && <g fill="currentColor" stroke="none"><circle cx="3" cy="8" r="1.5" /><circle cx="8" cy="8" r="1.5" /><circle cx="13" cy="8" r="1.5" /></g>}
        {icon === "close" && <path d="M4.5 4.5l7 7M11.5 4.5l-7 7" />}
        {icon === "flag" && <><path d="M4 2v12" /><path d="M4 2.5h9l-2.2 3 2.2 3H4" fill={on ? "currentColor" : "none"} /></>}
      </svg>
    </button>
  );
}

/** Spread on free-text fields: file names, commands and code words must not be corrected or completed by macOS, whose
 *  offer also takes the Return that was meant for the field. */
export const PLAIN_TEXT = { spellCheck: false, autoCorrect: "off", autoCapitalize: "off", autoComplete: "off", writingsuggestions: "false" } as const;
