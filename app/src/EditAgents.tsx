import { lightSeat } from "./eveningShow";
import { useEffect, useRef, useState, type ReactNode } from "react";
import type { AgentKind, KindInfo, Level, ModelOptions, RoleDraft, TeamDefaults, TeamDraft, ToolChoice, ToolItem } from "./bridge";
import { AGENT_KINDS, kindName } from "./kinds";
import Musician from "./Musician";
import type { Instrument } from "./instruments";
import { guessKind } from "./BriefEditor";
import { jobPhrase } from "./newTeamSteps";
import { defaultLevel, levelAt, levelOf, NO_BRANCH, offered, SecretsSheet, teamLevel } from "./PermissionsEditor";
import type { Clis } from "./newTeamSteps";
import { ToolsMenu, toolsOn } from "./ToolPicker";
import { DropdownLabel, IconButton, MenuButton, MenuDivider, MenuHeading, MenuItem, MenuNote, TextAction, withCode } from "./ui";
import { upperFirst } from "./format";

/** An import from herdr or another tool: what didn't carry over, and the team still running there (if it is). */
export type Imported = Pick<TeamDraft, "notes" | "running" | "from" | "tool" | "label" | "scripts" | "allow_scripts" | "cards">;

const EFFORT: Record<string, string> = { low: "Low", medium: "Medium", high: "High", xhigh: "Extra high", max: "Max", ultra: "Ultra" };
export const ROLES: [string, string][] = [
  ["planner", "Splits the work and hands it out. Read only."], ["builder", "Writes changes in its own copy."],
  ["reviewer", "Reviews a builder’s changes and reports what it finds."], ["tester", "Writes and runs tests in its own copy."],
];
// Paper 5a: what each level allows and refuses, each line with its mark (MenuItem's allowed and refused).
const LEVELS: { id: Level; title: string; allowed: string; refused: string }[] = [
  { id: "read-only", title: "Read only", allowed: "Reads files, runs read-only commands", refused: "Can’t edit files" },
  { id: "safe", title: "Safe", allowed: "Edits, tests and commits in its own copy", refused: "Can’t install packages, go online or push" },
  { id: "trusted", title: "Trusted", allowed: "Also installs packages and goes online", refused: "Can’t push, release or close programs" },
  { id: "full", title: "Full control", allowed: "Also pushes, releases and closes programs. If it leads the team, it merges approved work.", refused: "Folders with passwords and keys stay closed" },
];
const LEVEL_NAME: Record<Level, string> = { "read-only": "Read only", safe: "Safe", trusted: "Trusted", full: "Full control" };
const AGENT_HINT: Partial<Record<AgentKind, string>> = { codex: "OpenAI: ChatGPT plan, limited on the free plan" };

type Kind = (typeof AGENT_KINDS)[number];
/** The coding agents in the agent menu (Paper "5a Coding agent menu, more than two agents installed"). With more than
 *  two installed, only the one in use and "Change coding agent…", which lists them all in the open menu, so the model
 *  and thinking effort fit the window. */
function AgentChoices({ here, missing, agent, onPick, onInstall }: {
  here: Kind[]; missing: Kind[]; agent: AgentKind; onPick: (agent: AgentKind) => void; onInstall: (agent: AgentKind) => void;
}) {
  const [all, setAll] = useState(here.length <= 2);
  const first = useRef<HTMLDivElement>(null);
  const [opened, setOpened] = useState(false);
  useEffect(() => { if (opened) first.current?.querySelector<HTMLElement>("[role^=menuitem]")?.focus(); }, [opened]);
  if (!all) {
    const current = here.find((k) => k.id === agent);
    return <>
      {current && <MenuItem checked onSelect={() => {}}>{current.name}</MenuItem>}
      <MenuItem keepOpen hint={`${here.length - (current ? 1 : 0)} more`} onSelect={() => { setAll(true); setOpened(true); }}>
        Change coding agent…</MenuItem>
    </>;
  }
  return <div ref={first} style={{ display: "contents" }}>
    {here.map((k) => (
      <MenuItem key={k.id} checked={agent === k.id} detail={AGENT_HINT[k.id]}
        onSelect={() => onPick(k.id)}>{k.name}</MenuItem>
    ))}
    {missing.length > 0 && <>
      <MenuHeading>Not on this Mac yet</MenuHeading>
      {missing.map((k) => <MenuItem key={k.id} hint="Install…" onSelect={() => onInstall(k.id)}>{k.name}</MenuItem>)}
    </>}
  </div>;
}
const MODEL_NOTE: Partial<Record<AgentKind, string>> = { claude: "Opus uses more of your plan. Sonnet is a good default for reviews." };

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
  onRules: (i: number) => void; onToolPicker: (i: number) => void; onDefaults: (d: Partial<TeamDefaults>) => void;
};
/** What the coding agent and tools menus need: they sit in the rows and in More. */
export type MenuProps = Pick<RowProps, "roles" | "installed" | "models" | "tools" | "listKey" | "changed" | "onEdit" | "onInstall" | "onToolPicker" | "onDefaults">;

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

/** The coding agent, model and effort, and their menu (5a, the second menu). */
export function AgentMenu({ i, p }: { i: number; p: MenuProps }) {
  const { r, ring } = agentOf(i, p);
  const cli = p.models?.[r.agent];
  const model = cli?.models.find((m) => m.id === r.model);
  const efforts = model?.efforts ?? cli?.efforts ?? [];
  const here = AGENT_KINDS.filter((k) => p.installed[k.id]);
  const missing = AGENT_KINDS.filter((k) => !p.installed[k.id]);
  return (
    <Setting name={`Coding agent for ${r.name}`} label={agentLabel(r, p.models)} ring={ring("agent")}>
      <MenuHeading>Coding agent</MenuHeading>
      <AgentChoices here={here} missing={missing} agent={r.agent} onPick={(agent) => agent !== r.agent && p.onEdit(i, { agent })}
        onInstall={p.onInstall} />
      {cli && <>
        <MenuDivider />
        <MenuHeading>Model</MenuHeading>
        {MODEL_NOTE[r.agent] && <MenuNote>{MODEL_NOTE[r.agent]}</MenuNote>}
        <MenuItem checked={!r.model} hint={`${kindName(r.agent)} chooses`} onSelect={() => p.onEdit(i, { model: null, effort: null })}>Default</MenuItem>
        {cli.models.map((m) => (
          <MenuItem key={m.id} checked={r.model === m.id} detail={m.about}
            onSelect={() => p.onEdit(i, { model: m.id, effort: r.effort && m.efforts.includes(r.effort) ? r.effort : null })}>{m.label}</MenuItem>
        ))}
        {efforts.length > 0 && <>
          <MenuHeading aside={`Default: ${kindName(r.agent)} chooses`}>Thinking effort</MenuHeading>
          <div className="effort-chips" data-chips role="group" aria-label="Thinking effort">
            <MenuItem checked={!r.effort} onSelect={() => p.onEdit(i, { effort: null })}>Default</MenuItem>
            {efforts.map((e) => <MenuItem key={e} checked={r.effort === e} onSelect={() => p.onEdit(i, { effort: e })}>{EFFORT[e] ?? e}</MenuItem>)}
          </div>
        </>}
      </>}
      <MenuDivider />
      <MenuNote>Another coding agent resets the model, effort and tools.</MenuNote>
      <MenuItem onSelect={() => p.onDefaults({ agent: r.agent, model: r.model ?? null })}>Set as default for new teams</MenuItem>
    </Setting>
  );
}

/** What the agent may do, and its menu (5a, the third menu). */
export function PermissionsMenu({ i, p }: { i: number; p: RowProps }) {
  const { r, ring } = agentOf(i, p);
  const level = levelOf(r);
  const [asking, setAsking] = useState(false);
  return (<>
    <Setting name={`Permissions for ${r.name}`} label={LEVEL_NAME[level]} ring={ring("level")}>
      <MenuHeading>What <code>{r.name}</code> may do</MenuHeading>
      {LEVELS.filter((l) => offered(l.id, r, p.roles)).map((l) => (
        <MenuItem key={l.id} strong checked={level === l.id} allowed={l.allowed}
          refused={l.id === "full" && r.secrets ? undefined : l.refused} onSelect={() => p.onEdit(i, { level: l.id, ...(l.id !== "full" && { secrets: undefined }) })}>
          {l.title}{l.id === defaultLevel(r) && ", recommended"}
        </MenuItem>
      ))}
      {r.checkout === "read-only" && level === "read-only" && <MenuNote>{NO_BRANCH}</MenuNote>}
      <MenuDivider />
      {level === "full" && <MenuItem checked={r.secrets || undefined} onSelect={() => (r.secrets ? p.onEdit(i, { secrets: undefined }) : setAsking(true))}>
        {r.secrets ? "Folders with passwords and keys are open" : "Allow folders with passwords and keys…"}</MenuItem>}
      <MenuItem onSelect={() => p.onRules(i)}>Block a program…</MenuItem>
      {level !== "read-only" && <>
        <MenuDivider />
        <MenuItem onSelect={() => p.onDefaults({ level })}>Set as default for new teams</MenuItem>
      </>}
    </Setting>
    {asking && <SecretsSheet role={r.name} onAllow={() => p.onEdit(i, { secrets: true })} onClose={() => setAsking(false)} />}
  </>);
}

/** "all 9 tools", "4 tools", "1 tool"; without a list to choose from, "every installed tool". */
export function toolsWord(items: ToolItem[] | undefined, r: RoleDraft) {
  if (!items?.length) return "every installed tool";
  const on = toolsOn(items, r);
  return on === toolsOn(items, {}) ? `all ${on} tools` : on === 1 ? "1 tool" : `${on} tools`;
}

/** The agent's tools and their menu (5a, the fourth menu); without a list to choose from, what it gets. */
export function ToolsButton({ i, p }: { i: number; p: MenuProps }) {
  const r = p.roles[i];
  const items = p.tools[p.listKey(r)];
  if (!items?.length) return <span>{toolsWord(items, r)}</span>;
  return (
    <Setting name={`Tools for ${r.name}`} label={toolsWord(items, r)}>
      <ToolsMenu items={items} role={r} onChange={(c: ToolChoice) => p.onEdit(i, c)} onChoose={() => p.onToolPicker(i)} />
    </Setting>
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
