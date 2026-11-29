import type { ButtonHTMLAttributes, ReactNode } from "react";
import "./ui.css";

/** One of a few choices, the chosen one an ivory segment (Paper "Defaults: when to review"). Arrow keys move the choice. */
export function Segmented<T extends string>({ options, value, onChange, label, disabled }: {
  options: { value: T; label: ReactNode; disabled?: boolean }[];
  value: T;
  onChange: (value: T) => void;
  label: string;
  disabled?: boolean;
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
    <div className="ui-seg" role="radiogroup" aria-label={label} onKeyDown={onKeyDown}>
      {options.map((o) => (
        <button key={o.value} type="button" role="radio" data-value={o.value} aria-checked={o.value === value}
          tabIndex={o.value === stop ? 0 : -1} disabled={disabled || o.disabled} onClick={() => onChange(o.value)}>
          {o.label}
        </button>
      ))}
    </div>
  );
}

/** Off / On, as in Paper's "Keep this Mac awake" row. `label` names the setting for a screen reader. */
export function Toggle({ checked, onChange, label, disabled }: { checked: boolean; onChange: (on: boolean) => void; label: string; disabled?: boolean }) {
  return (
    <button type="button" role="switch" aria-checked={checked} aria-label={label} className="ui-toggle" disabled={disabled}
      onClick={() => onChange(!checked)}>
      <span className="off" aria-hidden="true">Off</span>
      <span className="on" aria-hidden="true">On</span>
    </button>
  );
}

/** A small choice inside a field or a row of starters. `pressed` marks the chosen one; `mono` for names and paths. */
export function Chip({ pressed, mono, className = "", type = "button", ...rest }:
  ButtonHTMLAttributes<HTMLButtonElement> & { pressed?: boolean; mono?: boolean }) {
  return <button type={type} aria-pressed={pressed} className={`ui-chip${mono ? " mono" : ""} ${className}`.trim()} {...rest} />;
}

/** Spread on free-text fields: file names, commands and code words must not be autocorrected by macOS. */
export const PLAIN_TEXT = { spellCheck: false, autoCorrect: "off", autoCapitalize: "off", autoComplete: "off" } as const;
