import { useRef, useState, type ReactNode } from "react";
import type { ToolChoice, ToolItem } from "./bridge";
import { andList } from "./format";
import { counted, sameSet, toolLabel, toolsOn } from "./ToolPicker";
import { DropdownLabel, MenuButton, MenuHeading, MenuNote, MenuSwitch, PLAIN_TEXT } from "./ui";
import "./Sheets.css";

const GROUPS: [ToolItem["type"], string][] = [["server", "Servers"], ["plugin", "Plugins"], ["extension", "Extensions"], ["skill", "Skills"]];

/** "6 tools"; "All tools" for an agent with none to choose. */
const toolsWord = (items: ToolItem[], value: ToolChoice) => {
  const n = toolsOn(items, value);
  return counted(items).length ? `${n} ${n === 1 ? "tool" : "tools"}` : "All tools";
};
/** "github, linear, code-review and 3 more". */
const firstNames = (items: ToolItem[]) => andList(items.length > 3 ? [...items.slice(0, 3).map(toolLabel), `${items.length - 3} more`] : items.map(toolLabel));

/** "6 tools: github, linear, code-review and 3 more": the hover text of its field. */
export const toolsTip = (items: ToolItem[], value: ToolChoice) => {
  const on = counted(items).filter((i) => !value.tools_off.includes(i.id));
  return [toolsWord(items, value), firstNames(on)].filter(Boolean).join(": ");
};

type Props = {
  items: ToolItem[];
  value: ToolChoice;
  suggested: string[];
  roleKind: string | null;
  onChange: (c: ToolChoice) => void;
  /** Replaces "6 tools". */
  label?: string;
  tip?: ReactNode;
  /** For New team: the button is named `${name}: ${label}`; `className` goes on its `.ui-dropdown`. */
  field?: { name: string; className?: string };
};

/** Which servers, plugins and skills an agent gets, Paper "Tools menu": one switch for each, applied at once. */
export default function ToolsDropdown({ label, tip, field, ...menu }: Props) {
  const text = label ?? toolsWord(menu.items, menu.value);
  return (
    <span className={`ui-dropdown inline ${field?.className ?? ""}`.trim()}>
      <MenuButton className="ui-dropdown-field" width={360} tip={tip} ariaLabel={field ? `${field.name}: ${text}` : `Tools ${text}`}
        buttonProps={{ disabled: !menu.items.length }} label={<DropdownLabel>{text}</DropdownLabel>}>
        <Tools {...menu} />
      </MenuButton>
    </span>
  );
}

function Tools({ items, value, suggested, roleKind, onChange }: Pick<Props, "items" | "value" | "suggested" | "roleKind" | "onChange">) {
  const [query, setQuery] = useState("");
  const search = useRef<HTMLInputElement>(null);
  const off = value.tools_off;
  const free = counted(items);
  // Claude Code has one switch for every skill ("skill:*"): its row stands for the locked ones it covers.
  const together = items.some((i) => i.id === "skill:*");
  const covered = together ? items.filter((i) => i.type === "skill" && i.id !== "skill:*") : [];
  const q = query.trim().toLowerCase();
  const hit = (i: ToolItem) => `${i.name} ${i.description}`.toLowerCase().includes(q);
  const shown = items.filter((i) => !covered.includes(i) && (hit(i) || (i.id === "skill:*" && covered.some(hit))));
  const visible = counted(shown).map((i) => i.id);
  const set = (ids: string[], on: boolean) =>
    onChange({ ...value, tools_off: on ? off.filter((x) => !ids.includes(x)) : [...new Set([...off, ...ids])] });
  const advised = free.filter((i) => suggested.includes(i.id));
  const differs = !sameSet(free.filter((i) => off.includes(i.id)).map((i) => i.id), advised.map((i) => i.id));
  return (
    <div className="rich-menu tight" role="presentation">
      <label className="rich-search">
        <svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="var(--color-text-soft)" strokeWidth="1.5" strokeLinecap="round" aria-hidden="true">
          <path d="M7 12A5 5 0 1 0 7 2a5 5 0 0 0 0 10zM10.8 10.8L14 14" />
        </svg>
        <input {...PLAIN_TEXT} ref={search} type="text" aria-label="Search tools" placeholder="Search tools" data-menu-first value={query} onChange={(e) => setQuery(e.target.value)} />
      </label>
      {free.length > 0 && (
        <div className="rich-row" role="presentation" data-chips>
          <strong>{`${toolsOn(items, value)} of ${free.length} on`}</strong>
          <Act onClick={() => set(visible, true)}>All on</Act>
          <Act onClick={() => set(visible, false)}>All off</Act>
        </div>
      )}
      {differs && roleKind && roleKind !== "custom" && (
        <div className="rich-row" role="presentation">
          <span>{`Suggested for a ${roleKind}: ${advised.length ? `${firstNames(advised)} off` : "all on"}`}</span>
          {/* Its row goes with the click, so the focus moves to the search field. */}
          <Act onClick={() => { onChange({ ...value, tools_off: suggested }); search.current?.focus(); }}>Use it</Act>
        </div>
      )}
      {GROUPS.map(([type, heading]) => {
        const here = shown.filter((i) => i.type === type);
        return here.length > 0 && (
          <div key={type} role="group" aria-label={heading}>
            <MenuHeading>{heading}</MenuHeading>
            {here.map((i) => i.id === "skill:*" ? (
              <MenuSwitch key={i.id} checked={!off.includes(i.id)} onChange={(on) => set([i.id], on)} detail="Claude Code turns them on or off together">
                {covered.length ? `All ${covered.length} skills` : "All skills"}
              </MenuSwitch>
            ) : (
              <MenuSwitch key={i.id} mono disabled={i.locked} detail={i.locked ? i.why : undefined} tip={i.description || undefined}
                checked={i.locked || !off.includes(i.id)} onChange={(on) => set([i.id], on)}>{toolLabel(i)}</MenuSwitch>
            ))}
          </div>
        );
      })}
      {q && !shown.length && <MenuNote>{`0 of ${free.length} match “${query.trim()}”.`}</MenuNote>}
      <div className="rich-box rich-later" role="presentation">
        <MenuSwitch checked={value.tools_new} onChange={(on) => onChange({ ...value, tools_new: on })}>Turn on tools I install later</MenuSwitch>
        <p>Fewer tools cost less. Assieme’s own team tools are always on.</p>
      </div>
    </div>
  );
}

/** An item in the look of a small TextAction; the menu stays open. */
const Act = ({ children, onClick }: { children: string; onClick: () => void }) => (
  <button type="button" role="menuitem" tabIndex={-1} data-keep-open className="ui-text-action sm" onClick={onClick}>{children}</button>
);
