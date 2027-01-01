import { Fragment, useId, useState, type ReactNode } from "react";
import type { Level } from "./bridge";
import { NO_BRANCH } from "./PermissionsEditor";
import { DropdownLabel, MenuButton, MenuDivider, MenuHeading, MenuItem, MenuNote, StatusMark, TICK } from "./ui";
import "./Sheets.css";

export const LEVEL_NAME: Record<Level, string> = { "read-only": "Read only", safe: "Safe", trusted: "Trusted", full: "Full control" };
/** From the least to the most: each level can do one more of CAN than the one before. */
const LEVELS: Level[] = ["read-only", "safe", "trusted", "full"];
const CAN = ["edit", "go online", "push"];
const SAYS: Record<Level, { allowed: string; refused: string }> = {
  "read-only": { allowed: "Reads files, runs read-only commands", refused: "Can’t edit files" },
  safe: { allowed: "Edits, tests and commits in its own copy", refused: "Can’t install packages, go online or push" },
  trusted: { allowed: "Also installs packages and goes online", refused: "Can’t push, release or close programs" },
  full: { allowed: "Also pushes, releases and closes programs. If it leads the team, it merges approved work.", refused: "Folders with passwords and keys stay closed" },
};

type Props = {
  /** "builder-4", or "builder-4 to builder-8". */
  role: string;
  value: Level;
  onChange: (l: Level) => void;
  /** The levels to offer; default all four, and Read only with `noBranch`. */
  levels?: Level[];
  /** Its details say ", recommended". */
  recommended?: Level;
  /** It has no branch: the plain menu. */
  noBranch?: boolean;
  /** Draws "Your own rules…" last. */
  onOwnRules?: () => void;
  /** Replaces the level's name, such as "Your own rules". */
  label?: string;
  tip?: ReactNode;
  /** MenuItems after a divider, last. */
  more?: ReactNode;
  /** Folders with passwords and keys are open: Full control's refused line is not drawn. */
  secrets?: boolean;
  /** For New team: the button is named `${name}: ${label}`; `className` goes on its `.ui-dropdown`. */
  field?: { name: string; className?: string };
};

/** What an agent may do, Paper "Permissions menu": the levels side by side, and the two lines of one of them. */
export default function PermissionMenu(p: Props) {
  const text = p.label ?? LEVEL_NAME[p.value];
  return (
    <span className={`ui-dropdown inline ${p.field?.className ?? ""}`.trim()}>
      <MenuButton className="ui-dropdown-field" width={p.noBranch ? 312 : 360} tip={p.tip} ariaLabel={p.field ? `${p.field.name}: ${text}` : `Permissions ${text}`}
        label={<DropdownLabel>{text}</DropdownLabel>}>
        {p.noBranch ? <Plain {...p} /> : <Table {...p} />}
      </MenuButton>
    </span>
  );
}

const named = (role: string) => role.split(" to ").map((r, i) => <Fragment key={r}>{i > 0 && " to "}<code>{r}</code></Fragment>);

function Plain({ role, value, onChange, levels = ["read-only"], onOwnRules, more }: Props) {
  return (
    <>
      <MenuHeading>What {named(role)} may do</MenuHeading>
      {levels.map((l) => <MenuItem key={l} checked={l === value} onSelect={() => onChange(l)}>{LEVEL_NAME[l]}</MenuItem>)}
      {onOwnRules && <MenuItem checked={false} onSelect={onOwnRules}>Your own rules…</MenuItem>}
      <MenuNote>{NO_BRANCH}</MenuNote>
      {more && <><MenuDivider />{more}</>}
    </>
  );
}

function Table({ role, value, onChange, levels = LEVELS, recommended = "safe", onOwnRules, more, secrets }: Props) {
  const [pointed, setPointed] = useState<Level | null>(null);
  const [focused, setFocused] = useState<Level | null>(null);
  const shown = pointed ?? focused ?? value;
  const id = useId();
  return (
    <div className="rich-menu" role="presentation">
      <div className="rich-columns" aria-hidden="true"><span>{named(role)} may</span><span>Edit</span><span>Go online</span><span>Push</span></div>
      {levels.map((l) => {
        const can = LEVELS.indexOf(l);
        return (
          <button key={l} type="button" role="menuitemradio" aria-checked={l === value} tabIndex={-1} className="ui-menu-item rich-level" aria-describedby={`${id}-${l}`}
            aria-label={`${LEVEL_NAME[l]}: ${CAN.map((c, i) => `${i < can ? "can" : "can’t"} ${c}`).join(", ")}`}
            onClick={() => onChange(l)} onMouseEnter={() => setPointed(l)} onMouseLeave={() => setPointed(null)} onFocus={() => setFocused(l)} onBlur={() => setFocused(null)}>
            <span className="name">{LEVEL_NAME[l]}{l === value && TICK}</span>
            {CAN.map((c, i) => <span key={c} className="can"><StatusMark state={i < can ? "done" : "limit"} /></span>)}
          </button>
        );
      })}
      {/* All of them in one place, so the box is as high as its tallest text and the menu doesn't jump. */}
      <div className="rich-box rich-details" role="presentation">
        {levels.map((l) => (
          <div key={l} id={`${id}-${l}`} role="presentation" style={{ visibility: l === shown ? undefined : "hidden" }}>
            <strong>{LEVEL_NAME[l]}{l === recommended && ", recommended"}</strong>{" "}
            <span><StatusMark state="done" inLine /><span>{SAYS[l].allowed}</span></span>{" "}
            {!(l === "full" && secrets) && <span><StatusMark state="limit" inLine /><span>{SAYS[l].refused}</span></span>}
          </div>
        ))}
      </div>
      {(onOwnRules || more) && <MenuDivider />}
      {onOwnRules && <MenuItem onSelect={onOwnRules}>Your own rules…</MenuItem>}
      {more}
    </div>
  );
}
