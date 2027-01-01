import { lightSeat } from "./eveningShow";
import { useState, type ReactNode } from "react";
import type { AgentKind, KindInfo, Level, ModelOptions, RoleDraft, TeamDefaults, TeamDraft, ToolItem } from "./bridge";
import AgentKindPicker from "./AgentKindPicker";
import { kindName } from "./kinds";
import Musician from "./Musician";
import type { Instrument } from "./instruments";
import { guessKind } from "./BriefEditor";
import { jobPhrase } from "./newTeamSteps";
import { defaultLevel, leads, levelAt, levelOf, offered, SecretsSheet, teamLevel } from "./PermissionsEditor";
import PermissionMenu from "./PermissionMenu";
import type { Clis } from "./newTeamSteps";
import { toolsOn } from "./ToolPicker";
import ToolsDropdown from "./ToolsDropdown";
import { DropdownLabel, IconButton, MenuButton, MenuDivider, MenuHeading, MenuItem, MenuNote, TextAction, withCode } from "./ui";
import { upperFirst } from "./format";

/** An import from herdr or another tool: what didn't carry over, and the team still running there (if it is). */
export type Imported = Pick<TeamDraft, "notes" | "running" | "from" | "tool" | "label" | "scripts" | "allow_scripts" | "cards">;

const LEVELS: Level[] = ["read-only", "safe", "trusted", "full"];
const EFFORT: Record<string, string> = { low: "Low", medium: "Medium", high: "High", xhigh: "Extra high", max: "Max", ultra: "Ultra" };
export const ROLES: [string, string][] = [
  ["planner", "Splits the work and hands it out. Read only."], ["builder", "Writes changes in its own copy."],
  ["reviewer", "Reviews a builder’s changes and reports what it finds."], ["tester", "Writes and runs tests in its own copy."],
];
/** "Claude Code, Opus, High": the coding agent chip. */
export function agentLabel(r: RoleDraft, models: ModelOptions | null) {
  const model = r.model ? models?.[r.agent]?.models.find((m) => m.id === r.model)?.label ?? r.model : null;
  return [kindName(r.agent), model, r.effort && (EFFORT[r.effort] ?? r.effort)].filter(Boolean).join(", ");
}

/** An agent's setting: an inline Dropdown whose menu is richer than a list. `ring`: an own-words edit just changed it. */
function Setting({ name, label, ring, children }: { name: string; label: string; ring?: boolean; children: ReactNode }) {
  return (
    <div className={`ui-dropdown inline${ring ? " changed" : ""}`}>
      <MenuButton className="ui-dropdown-field" width={312} ariaLabel={`${name}: ${label}`} label={<DropdownLabel>{label}</DropdownLabel>}>{children}</MenuButton>
    </div>
  );
}

/** The job with the team's agents in code font: "reads `builder`’s changes". `capital`: on a line of its own. */
export const jobLine = (job: string, roles: Pick<RoleDraft, "name">[], capital?: boolean) =>
  withCode((capital ? upperFirst(jobPhrase(job)) : jobPhrase(job)).replace(/[a-z0-9-]+/g, (w) => (roles.some((r) => r.name === w) ? `\`${w}\`` : w)));

export type RowProps = {
  roles: RoleDraft[]; seats: { musician: Instrument }[]; installed: Clis; models: ModelOptions | null;
  kinds: Record<string, KindInfo>; tools: Record<string, ToolItem[]>; listKey: (r: RoleDraft) => string;
  changed: string[]; // "reviewer:agent": settings an own-words edit just changed
  jobOf?: (r: RoleDraft) => string; // the job its row says; left out: its own
  notes: Record<string, ReactNode>; // a notice under an agent's settings (sign-in, Connect)
  roleErrors: Record<number, string>;
  onEdit: (i: number, c: Partial<RoleDraft>) => void; onMore: (i: number) => void; onInstall: (k: AgentKind) => void;
  onRules: (i: number) => void; onDefaults: (d: Partial<TeamDefaults>) => void;
  suggested: (r: RoleDraft) => string[]; // the tools Assieme advises turning off for the agent's role
};
/** What the coding agent and tools menus need: they sit in the rows and in More. */
export type MenuProps = Pick<RowProps, "roles" | "installed" | "models" | "tools" | "listKey" | "changed" | "onEdit" | "onInstall" | "suggested" | "onDefaults">;

/** Everything a row's menus need about one agent. */
function agentOf(i: number, p: Pick<RowProps, "roles" | "changed">) {
  const r = p.roles[i];
  // An unset kind means the role's name decides it, as everywhere else in New team; null is a chosen Custom.
  const kind = r.kind !== undefined ? r.kind : guessKind(r.name);
  return { r, kind, ring: (f: string) => p.changed.includes(`${r.name}:${f}`) };
}

/** The role and its menu (5a, the first menu). */
function RoleMenu({ i, p }: { i: number; p: RowProps }) {
  const { r, kind, ring } = agentOf(i, p);
  const setKind = (k: string | null) => {
    const info = k ? p.kinds[k] : undefined;
    const base: Partial<RoleDraft> = { kind: k, tools_off: undefined, tools_new: undefined, container: false, lines: undefined };
    p.onEdit(i, info ? { ...base, job: info.job, brief: info.brief, checkout: info.checkout,
      level: levelAt(teamLevel(p.roles) ?? "safe", { name: r.name, checkout: info.checkout }, p.roles), secrets: undefined } : base);
  };
  return (
    <Setting name={`Role of ${r.name}`} label={upperFirst(kind ?? "custom")} ring={ring("kind")}>
      <MenuHeading>Role</MenuHeading>
      {ROLES.map(([k, hint]) => (
        <MenuItem key={k} checked={kind === k} detail={hint} onSelect={() => setKind(k)}>{upperFirst(k)}</MenuItem>
      ))}
      <MenuItem checked={!kind} detail="You write its job and instructions." onSelect={() => setKind(null)}>Custom</MenuItem>
      <MenuDivider />
      <MenuNote>A new role resets the agent’s copy, permissions, job and instructions.</MenuNote>
    </Setting>
  );
}

/** The coding agent, model and effort: Add agent's menu (5a, the second menu). */
export function AgentMenu({ i, p }: { i: number; p: MenuProps }) {
  const { r, ring } = agentOf(i, p);
  return (
    <AgentKindPicker value={{ agent: r.agent, model: r.model ?? null, effort: r.effort ?? null }} installed={p.installed} models={p.models} connects={false}
      field={{ name: `Coding agent for ${r.name}`, className: ring("agent") ? "changed" : "" }} onInstall={p.onInstall}
      // another coding agent brings its own model and effort: the team's form resets them
      onChange={(c) => p.onEdit(i, c.agent !== r.agent ? { agent: c.agent } : { model: c.model, effort: c.effort })}
      more={<>
        <MenuNote>Another coding agent resets the model, effort and tools.</MenuNote>
        <MenuItem onSelect={() => p.onDefaults({ agent: r.agent, model: r.model ?? null })}>Set as default for new teams</MenuItem>
      </>} />
  );
}

/** What the agent may do: Add agent's menu (5a, the third menu). */
export function PermissionsMenu({ i, p }: { i: number; p: RowProps }) {
  const { r, ring } = agentOf(i, p);
  const level = levelOf(r);
  const [asking, setAsking] = useState(false);
  return (<>
    <PermissionMenu role={r.name} value={level} levels={LEVELS.filter((l) => offered(l, r, p.roles))} recommended={defaultLevel(r)}
      noBranch={r.checkout === "read-only" && !leads(r.name, p.roles)} secrets={r.secrets}
      field={{ name: `Permissions for ${r.name}`, className: ring("level") ? "changed" : "" }}
      onChange={(l) => p.onEdit(i, { level: l, ...(l !== "full" && { secrets: undefined }) })}
      more={<>
        {level === "full" && <MenuItem checked={r.secrets || undefined} onSelect={() => (r.secrets ? p.onEdit(i, { secrets: undefined }) : setAsking(true))}>
          {r.secrets ? "Folders with passwords and keys are open" : "Allow folders with passwords and keys…"}</MenuItem>}
        <MenuItem onSelect={() => p.onRules(i)}>Block a program…</MenuItem>
        {level !== "read-only" && <MenuItem onSelect={() => p.onDefaults({ level })}>Set as default for new teams</MenuItem>}
      </>} />
    {asking && <SecretsSheet role={r.name} onAllow={() => p.onEdit(i, { secrets: true })} onClose={() => setAsking(false)} />}
  </>);
}

/** "all 9 tools", "4 tools", "1 tool"; without a list to choose from, "every installed tool". */
export function toolsWord(items: ToolItem[] | undefined, r: RoleDraft) {
  if (!items?.length) return "every installed tool";
  const on = toolsOn(items, r);
  return on === toolsOn(items, {}) ? `all ${on} tools` : on === 1 ? "1 tool" : `${on} tools`;
}

/** The agent's tools: Add agent's menu (5a, the fourth menu); without a list to choose from, what it gets. */
export function ToolsButton({ i, p }: { i: number; p: MenuProps }) {
  const { r, kind } = agentOf(i, p);
  const items = p.tools[p.listKey(r)];
  if (!items?.length) return <span>{toolsWord(items, r)}</span>;
  return (
    <ToolsDropdown items={items} value={{ tools_off: r.tools_off ?? [], tools_new: r.tools_new ?? true }} suggested={p.suggested(r)} roleKind={kind}
      label={toolsWord(items, r)} field={{ name: `Tools for ${r.name}` }} onChange={(c) => p.onEdit(i, c)} />
  );
}

const More = ({ i, p }: { i: number; p: RowProps }) =>
  <IconButton icon="more" onClick={() => p.onMore(i)} aria-label={`More settings for ${p.roles[i].name}, on this team only`} />;

/** The row's player has the light on the stage while the pointer or the keyboard is on the row. */
const lit = (role: string) => ({ "data-role": role, onMouseEnter: () => lightSeat(role), onMouseLeave: () => lightSeat(null), onFocus: () => lightSeat(role), onBlur: () => lightSeat(null) });

/** One agent on Team and start. A first team (Paper 5): musician, name (left out when it only repeats the role), role,
 *  job and permissions, the rest under the three dots. A later team (5d): the settings in columns, the job under them. */
function AgentRow({ i, p, first }: { i: number; p: RowProps; first: boolean }) {
  const { r, kind, ring } = agentOf(i, p);
  const note = p.notes[r.name], error = p.roleErrors[i];
  const job = p.jobOf?.(r) ?? r.job;
  const isNew = ring("new") && <span className="agent-new">New</span>;
  const under = <>{note}{error && <p className="row-error" role="alert">{error}</p>}</>;
  return (
    <div className={`agent-row${!first ? " later" : !note && !error ? " one-line" : ""}`} {...lit(r.name)}>
      <Musician instrument={p.seats[i]?.musician ?? "violin"} state="idle" role={r.name} noDot />
      {first ? (
        <div className="agent-main">
          <div className="agent-title">
            {r.name !== kind && <code className="agent-name">{r.name}</code>}
            <RoleMenu i={i} p={p} />
            <span className="agent-job">{isNew}{jobLine(job, p.roles)}</span>
            <PermissionsMenu i={i} p={p} />
          </div>
          {under}
        </div>
      ) : (
        <div className="agent-main">
          {/* each in a box of its own width, so the rows line up; a longer value is cut, and shows whole on hover */}
          <div className="agent-columns">
            <code className="agent-cell agent-name" title={r.name}>{r.name}</code>
            <span className="agent-cell role"><RoleMenu i={i} p={p} /></span>
            <span className="agent-cell coding" title={agentLabel(r, p.models)}><AgentMenu i={i} p={p} /></span>
            <span className="agent-cell permissions"><PermissionsMenu i={i} p={p} /></span>
            <span className="agent-cell tools" title={toolsWord(p.tools[p.listKey(r)], r)}><ToolsButton i={i} p={p} /></span>
          </div>
          <span className="agent-job">{isNew}{jobLine(job, p.roles, true)}</span>
          {under}
        </div>
      )}
      <More i={i} p={p} />
    </div>
  );
}

/** One line per agent for teams of five or more (Paper 5g): musician, name, role, coding agent and permissions; the rest
 *  under More. */
function CompactRow({ i, p }: { i: number; p: RowProps }) {
  const r = p.roles[i];
  return (<>
    <div className="agent-line" {...lit(r.name)}>
      <span className="agent-line-avatar"><Musician instrument={p.seats[i]?.musician ?? "violin"} state="idle" role={r.name} noDot /></span>
      <code className="agent-name">{r.name}</code>
      <RoleMenu i={i} p={p} />
      <AgentMenu i={i} p={p} />
      <PermissionsMenu i={i} p={p} />
      <More i={i} p={p} />
    </div>
    {(p.notes[r.name] || p.roleErrors[i]) && <div className="agent-line-notes">
      {p.notes[r.name]}
      {p.roleErrors[i] && <p className="row-error" role="alert">{p.roleErrors[i]}</p>}
    </div>}
  </>);
}

const ORDER = ["planner", "builder", "reviewer", "tester"];
/** Five or more agents are grouped by role: "Planner", "Builders (4)", "Reviewers (3)", "Tester". */
export function roleGroups(roles: RoleDraft[]): { title: string; at: number[] }[] {
  const kindOf = (r: RoleDraft) => (r.kind !== undefined ? r.kind : guessKind(r.name)) ?? "custom";
  const kinds = [...ORDER, "custom"].filter((k) => roles.some((r) => kindOf(r) === k));
  return kinds.map((k) => {
    const at = roles.flatMap((r, i) => (kindOf(r) === k ? [i] : []));
    return { title: at.length > 1 ? `${upperFirst(k)}s (${at.length})` : upperFirst(k), at };
  });
}
export const GROUP_FROM = 5;

/** Team and start's agent card: what the whole team may do (`head`), one row per agent, then the card's own line: a
 *  suggestion (`foot`) and Add an agent. `first`: the person's first team, with one line per agent. */
export default function EditAgents({ head, foot, first, onAdd, ...p }: RowProps & { head?: ReactNode; foot: ReactNode; first: boolean; onAdd: () => void }) {
  const grouped = p.roles.length >= GROUP_FROM;
  return (
    <div className={`agent-card${grouped ? " grouped" : first ? " first" : ""}`}>
      {head}
      {grouped ? (
        <div className="agent-groups" role="region" aria-label="Agents" tabIndex={0}>
          {roleGroups(p.roles).map((g) => (
            <div key={g.title} role="group" aria-label={g.title} className="agent-group">
              <div className="agent-group-title">{g.title}</div>
              {g.at.map((i) => <CompactRow key={i} i={i} p={p} />)}
            </div>
          ))}
        </div>
      ) : p.roles.map((_, i) => <AgentRow key={i} i={i} p={p} first={first} />)}
      <div className="agent-card-foot">
        {foot}
        <TextAction size="sm" onClick={onAdd}>Add an agent</TextAction>
      </div>
    </div>
  );
}
