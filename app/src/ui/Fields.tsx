import { useId, type HTMLAttributes, type InputHTMLAttributes, type ReactNode } from "react";
import { PLAIN_TEXT } from "./Controls";
import { MenuButton, MenuDivider, MenuItem } from "./Menu";
import { coded, StatusMark } from "./Status";
import "./ui.css";

/** What is wrong and how to fix it, under a field: a failed mark and 14 px coral text. */
const Message = ({ id, children }: { id: string; children: ReactNode }) => (
  <div id={id} className="ui-field-message"><StatusMark state="failed" inLine /><span>{children}</span></div>
);

/** What a Dropdown's field shows: the chosen label and the chevron. For a menu richer than a list of options, give it to a
 *  MenuButton with the class `ui-dropdown-field`, inside a `ui-dropdown` (and `inline`) box. */
export const DropdownLabel = ({ children }: { children: ReactNode }) => (
  <><span className="value">{children}</span>
    <svg className="chevron" width="12" height="12" viewBox="0 0 12 12" fill="none" stroke="var(--color-text-soft)" strokeWidth="1.5"
      strokeLinecap="round" strokeLinejoin="round" aria-hidden="true"><path d="M3 4.5 6 7.5l3-3" /></svg></>
);

/** Paper Dropdown: one choice from a menu, in place of a native select. md (36 px) sits in forms; inline (24 px) inside a
 *  sentence or a row, with only an underline until pointed at. Arrow Down or a click opens the menu on the chosen item;
 *  arrows, Home and End move; Escape closes. `label` names it for a screen reader (the row names it on screen), or
 *  above the field too with `showLabel`; `error` marks it invalid and is read with it. */
export function Dropdown<T extends string>({ options, value, onChange, label, size = "md", error, mono, disabled, wide, showLabel, tip, more, align }: {
  /** `hint`: a quiet word at the end of the option's row, such as an agent's state. */
  options: { value: T; label: ReactNode; detail?: ReactNode; hint?: ReactNode; disabled?: boolean }[];
  value: T;
  onChange: (value: T) => void;
  label: string;
  size?: "md" | "inline";
  error?: string | null;
  mono?: boolean;
  disabled?: boolean;
  /** The 360 px menu, for lists of teams or machines. */
  wide?: boolean;
  showLabel?: boolean;
  /** A second fact, or why it can't be used, on pointing at the field and on keyboard focus. */
  tip?: ReactNode;
  /** Rows after a divider, such as "Other…". */
  more?: ReactNode;
  /** The side on which the menu lines up with the field. */
  align?: "start" | "end";
}) {
  const id = useId();
  const chosen = options.find((o) => o.value === value);
  return (
    <div className={`ui-dropdown ${size}`}>
      <span id={`${id}-name`} className="ui-field-label" hidden={!showLabel}>{label}</span>
      <MenuButton className={`ui-dropdown-field${mono ? " mono" : ""}`} width={wide ? 360 : undefined} tip={tip} align={align}
        label={<DropdownLabel><span id={`${id}-value`}>{coded(chosen?.label)}</span></DropdownLabel>}
        buttonProps={{ disabled, "aria-labelledby": `${id}-name ${id}-value`, "aria-invalid": error ? true : undefined,
          "aria-describedby": error ? `${id}-error` : undefined }}>
        {options.map((o) => (
          <MenuItem key={o.value} checked={o.value === value} disabled={o.disabled} detail={o.detail} hint={o.hint} mono={mono} onSelect={() => onChange(o.value)}>
            {o.label}
          </MenuItem>
        ))}
        {more && <><MenuDivider />{more}</>}
      </MenuButton>
      {error && <Message id={`${id}-error`}>{error}</Message>}
    </div>
  );
}

type FieldProps = Omit<InputHTMLAttributes<HTMLInputElement & HTMLTextAreaElement>, "onChange" | "value" | "size">;

/** Paper TextField: a 14/20 field on the ground with the control edge, 1 to 8 `lines` (a textarea past 1). `label` sits
 *  above it at 600; leave it out where the row names the field and pass `aria-label`. `error` marks it invalid and is
 *  read with it. `mono` for names, paths and commands, which also turns off autocorrect. */
export function TextField({ value, onChange, label, error, mono, lines = 1, className = "", id: given, ...rest }:
  FieldProps & { value: string; onChange: (value: string) => void; label?: ReactNode; error?: string | null; mono?: boolean; lines?: number }) {
  const made = useId();
  const id = given ?? made;
  const field = {
    ...(mono ? PLAIN_TEXT : {}), ...rest, id, value, className: `ui-text-field-input${mono ? " mono" : ""}`,
    "aria-invalid": error ? true : undefined, "aria-describedby": error ? `${id}-error` : undefined,
    onChange: (e: React.ChangeEvent<HTMLInputElement | HTMLTextAreaElement>) => onChange(e.target.value),
  };
  return (
    <div className={`ui-text-field ${className}`.trim()}>
      {label && <label htmlFor={id} className="ui-field-label">{label}</label>}
      {lines > 1 ? <textarea {...field} rows={Math.min(lines, 8)} /> : <input type="text" {...field} />}
      {error && <Message id={`${id}-error`}>{error}</Message>}
    </div>
  );
}

/** Paper Checkbox: for choosing items in a list. Checked and mixed (some of a group chosen) are ivory with a dark tick
 *  or bar; unchecked an empty box with the control edge. The 16 px box sits in a 24 px hit area. Space toggles; mixed
 *  becomes checked. Without `children`, pass `aria-label`. */
export function Checkbox({ checked, mixed, onChange, disabled, children, "aria-label": ariaLabel, onPointerEnter, onPointerLeave, onPointerDown, ...rest }: {
  checked: boolean;
  mixed?: boolean;
  onChange: (checked: boolean) => void;
  disabled?: boolean;
  children?: ReactNode;
  "aria-label"?: string;
} & Pick<HTMLAttributes<HTMLElement>, "aria-describedby" | "onFocus" | "onBlur" | "onClick" | "onPointerEnter" | "onPointerLeave" | "onPointerDown">) {
  // A Tooltip around it: pointing at the words counts, and the box carries the description and the focus.
  const flip = () => onChange(mixed ? true : !checked);
  return (
    <label className={`ui-checkbox${disabled ? " disabled" : ""}`} onPointerEnter={onPointerEnter} onPointerLeave={onPointerLeave} onPointerDown={onPointerDown}>
      <button {...rest} type="button" role="checkbox" aria-checked={mixed ? "mixed" : checked} aria-label={ariaLabel} disabled={disabled}
        className="box" onClick={(e) => { rest.onClick?.(e); flip(); }}
        onKeyDown={(e) => {
          // A checkbox answers Space only, on key down; the button would also answer Enter, and Space on key up.
          if (e.key !== " " && e.key !== "Enter") return;
          e.preventDefault();
          if (e.key === " " && !e.repeat) flip();
        }}>
        <span className="square">
          {(checked || mixed) && (
            <svg width="12" height="12" viewBox="0 0 12 12" fill="none" stroke="var(--color-key-text)" strokeWidth="1.75" strokeLinecap="round"
              strokeLinejoin="round" aria-hidden="true">
              <path d={mixed ? "M3 6h6" : "M2.5 6.25 5 8.75l4.5-5.5"} />
            </svg>
          )}
        </span>
      </button>
      {children && <span className="label">{children}</span>}
    </label>
  );
}
