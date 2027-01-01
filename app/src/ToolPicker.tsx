import { useState } from "react";
import type { RoleDraft, ToolChoice, ToolItem } from "./bridge";
import { PLAIN_TEXT, AssiemeBadge, Key, MenuDivider, MenuHeading, MenuItem, TextAction, Toggle } from "./ui";
import useModal from "./useModal";
import "./ToolPicker.css";

const GROUPS: [ToolItem["type"], string][] = [["server", "MCP servers"], ["plugin", "Plugins"], ["extension", "Extensions"],
  ["skill", "Skills"]];
const AVOIDS: Record<string, string> = { reviewer: "browser and deploy tools are off.", planner: "browser and deploy tools are off.",
  builder: "deploy tools are off.", tester: "deploy tools are off." };

/** What a chip says: "All skills", a plugin without its marketplace ("planban", not "planban@planban"), else its name. */
export const toolLabel = (i: ToolItem) =>
  i.id === "skill:*" ? "All skills" : i.type === "plugin" ? i.name.split("@")[0] : i.name;

export const sameSet = (a: string[], b: string[]) => a.length === b.length && a.every((x) => b.includes(x));
/** What the person can choose: a locked tool comes with the coding agent. */
export const counted = (items: ToolItem[]) => items.filter((i) => !i.locked);

/** "6 of 8": what is on, of what this agent's kind lets Assieme choose. Empty when there is nothing to choose. */
export function toolSummary(items: ToolItem[], value: ToolChoice) {
  const all = counted(items);
  return all.length ? `${all.filter((i) => !value.tools_off.includes(i.id)).length} of ${all.length}` : "";
}

const Lock = () => (
  <svg width="12" height="12" viewBox="0 0 12 12" fill="none" aria-hidden="true">
    <rect x="2.5" y="5.5" width="7" height="5" rx="1.2" stroke="currentColor" strokeWidth="1.3" />
    <path d="M4 5.5V4a2 2 0 0 1 4 0v1.5" stroke="currentColor" strokeWidth="1.3" />
  </svg>
);
const Check = () => (
  <svg width="12" height="12" viewBox="0 0 12 12" fill="none" aria-hidden="true">
    <path d="M2.5 6.2L5 8.5L9.5 3.5" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" />
  </svg>
);

type Props = { items: ToolItem[]; value: ToolChoice; suggested: string[]; roleName: string; roleKind: string | null;
  kindName: string; onDone: (v: ToolChoice) => void; onClose: () => void };

/** Step 32: which skills, plugins and MCP servers one agent gets (Paper "v2 — Tools: picker for a reviewer", "… builder,
 *  changed and searched", "… Grok Build in the shared folder"). Nothing is saved until Done. */
export default function ToolPicker({ items, value, suggested, roleName, roleKind, kindName, onDone, onClose }: Props) {
  const [off, setOff] = useState<string[]>(value.tools_off);
  const [fresh, setFresh] = useState(value.tools_new);
  const [query, setQuery] = useState("");
  const { ref, onKeyDown } = useModal(onClose, []);

  const q = query.trim().toLowerCase();
  const shown = items.filter((i) => !q || `${i.name} ${i.description}`.toLowerCase().includes(q));
  const free = counted(items).map((i) => i.id);
  const toggle = (id: string) => setOff(off.includes(id) ? off.filter((x) => x !== id) : [...off, id]);
  const visible = counted(shown).map((i) => i.id);
  const all = () => setOff(off.filter((id) => !visible.includes(id)));
  const none = () => setOff([...new Set([...off, ...visible])]);
  const isSuggested = sameSet(off.filter((id) => free.includes(id)), suggested.filter((id) => free.includes(id)));
  const allSkills = items.some((i) => i.id === "skill:*");

  return (
    <div className="modal-dim">
      <div className="modal tools" role="dialog" aria-modal="true" aria-label={`Skills and servers for ${roleName}`}
        tabIndex={-1} ref={ref} onKeyDown={onKeyDown}>
        <div className="modal-head">
          <h2>{`Skills and servers for ${roleName}`}</h2>
          <p className="big">{`${kindName} · Only what is on here goes into this agent’s context, so it uses fewer tokens and stays on its job.`}</p>
        </div>
        {roleKind && AVOIDS[roleKind] && (
          <div className="tools-note">
            <span>{isSuggested ? `Suggested for a ${roleKind}: ${AVOIDS[roleKind]}` : `You changed this from the ${roleKind} suggestion.`}</span>
            {!isSuggested && <button type="button" className="link-btn" onClick={() => setOff(suggested)}>Use suggestion</button>}
          </div>
        )}
        <div className="tools-search">
          <label className="tools-field">
            <svg width="14" height="14" viewBox="0 0 14 14" fill="none" aria-hidden="true">
              <circle cx="6" cy="6" r="4.5" stroke="currentColor" strokeWidth="1.4" />
              <path d="M9.5 9.5L12.5 12.5" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" />
            </svg>
            <input {...PLAIN_TEXT} type="search" placeholder="Search skills and servers" value={query} onChange={(e) => setQuery(e.target.value)} />
          </label>
          <button type="button" className="link-btn" onClick={all}>Select all</button>
          <button type="button" className="link-btn" onClick={none}>Clear</button>
          <strong className="tools-count">{`${free.filter((id) => !off.includes(id)).length} of ${free.length}`}</strong>
        </div>
        <div className="tools-groups">
          {GROUPS.map(([type, heading]) => {
            const here = shown.filter((i) => i.type === type);
            const hiddenLocked = type === "skill" && allSkills;  // its single skills are one line, not chips
            const chips = here.filter((i) => !(hiddenLocked && i.locked));
            const lines = [...new Set(here.filter((i) => i.locked).map((i) => i.why))];
            if (!here.length && !(type === "server" && !q)) return null;
            return (
              <div className="tools-group" key={type}>
                <p className="tools-heading">{heading}</p>
                <div className="tools-chips">
                  {chips.map((i) => i.locked ? (
                    <span key={i.id} className="tools-chip locked" aria-disabled="true" title={i.why}><Lock />{toolLabel(i)}</span>
                  ) : (
                    <button key={i.id} type="button" role="checkbox" aria-checked={!off.includes(i.id)} title={i.description || undefined}
                      className={`tools-chip ${off.includes(i.id) ? "off" : "on"}`} onClick={() => toggle(i.id)}>
                      {!off.includes(i.id) && <Check />}{toolLabel(i)}
                    </button>
                  ))}
                  {type === "server" && <span className="tools-chip locked"><Lock />Assieme’s team tools: always on</span>}
                </div>
                {lines.map((w) => <p className="tools-locked" key={w}><Lock />{w}</p>)}
              </div>
            );
          })}
          {q && <p className="tools-match">{`${visible.length} of ${free.length} match “${query.trim()}”.`}</p>}
        </div>
        <div className="tools-new">
          <div>
            <strong>Add newly installed ones</strong>
            <span>A skill or server you install later is on for this agent.</span>
          </div>
          <Toggle label="Add newly installed ones" checked={fresh} onChange={setFresh} />
        </div>
        <div className="sheet-actions">
          <TextAction onClick={onClose}>Cancel</TextAction>
          <Key kind="primary" onClick={() => onDone({ tools_off: off, tools_new: fresh })}>Done</Key>
        </div>
      </div>
    </div>
  );
}

/** How many tools are on for an agent: what its kind lets Assieme choose and is not turned off. */
export const toolsOn = (items: ToolItem[], r: Pick<RoleDraft, "tools_off">) => counted(items).filter((i) => !(r.tools_off ?? []).includes(i.id)).length;

/** Team and start's tools menu (Paper 5a, the fourth menu): servers one by one, plugins through the picker, skills
 *  together, and whether tools installed later start on. Each switch applies at once. */
export function ToolsMenu({ items, role, onChange, onChoose }: {
  items: ToolItem[]; role: Pick<RoleDraft, "name" | "tools_off" | "tools_new">; onChange: (c: ToolChoice) => void; onChoose: () => void;
}) {
  const [query, setQuery] = useState("");
  const off = role.tools_off ?? [];
  const fresh = role.tools_new ?? true;
  const free = counted(items);
  const set = (ids: string[], on: boolean) => onChange({ tools_off: on ? off.filter((x) => !ids.includes(x)) : [...new Set([...off, ...ids])], tools_new: fresh });
  const q = query.trim().toLowerCase();
  const servers = free.filter((i) => i.type === "server" && (!q || i.name.toLowerCase().includes(q)));
  const plugins = free.filter((i) => i.type === "plugin" || i.type === "extension");
  const skills = free.filter((i) => i.type === "skill");
  // Claude Code has one switch for every skill ("skill:*"), so the line counts the skills it covers.
  const together = skills.some((i) => i.id === "skill:*");
  const covered = together ? items.filter((i) => i.type === "skill" && i.id !== "skill:*").length : skills.length;
  const onCount = (xs: ToolItem[]) => xs.filter((i) => !off.includes(i.id)).length;
  return (
    <div className="tools-menu">
      <input {...PLAIN_TEXT} className="tools-search" aria-label="Search tools" value={query} onChange={(e) => setQuery(e.target.value)}
        placeholder={`Search tools (${onCount(free)} of ${free.length} on)`} />
      {servers.length > 0 && <>
        <MenuHeading>Servers</MenuHeading>
        {servers.map((i) => (
          <div className="tools-row" key={i.id}>
            <code>{i.name}</code>
            <Toggle label={i.name} checked={!off.includes(i.id)} onChange={(on) => set([i.id], on)} />
          </div>
        ))}
      </>}
      {(plugins.length > 0 || skills.length > 0) && <MenuHeading>Plugins and skills</MenuHeading>}
      {plugins.length > 0 && (
        <MenuItem hint="Choose…" onSelect={onChoose}>{`Plugins: ${onCount(plugins)} of ${plugins.length} on`}</MenuItem>
      )}
      {skills.length > 0 && (
        <div className="tools-row">
          <span className="tools-two"><span>{onCount(skills) === skills.length ? `Skills: all ${covered || ""}`.trim() : together ? "Skills: off" : `Skills: ${onCount(skills)} of ${covered}`}</span>
            <small>{together && "Claude Code turns skills on or off together. "}Only tools that are on are used, so fewer tools cost less.</small></span>
          <Toggle label="Skills" checked={onCount(skills) > 0} onChange={(on) => set(skills.map((i) => i.id), on)} />
        </div>
      )}
      <div className="tools-note"><AssiemeBadge /><span>Assieme’s team tools are always on.</span></div>
      <MenuDivider />
      <div className="tools-row">
        <span className="tools-two"><span>Turn on tools I install later</span><small>For <code>{role.name}</code> on this team</small></span>
        <Toggle label="Turn on tools I install later" checked={fresh} onChange={(on) => onChange({ tools_off: off, tools_new: on })} />
      </div>
    </div>
  );
}
