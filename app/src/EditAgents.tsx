import { useEffect, useRef, useState, type ReactNode } from "react";
import type { AgentKind, KindInfo, Level, ModelOptions, RoleDraft, TeamDefaults, TeamDraft, ToolChoice, ToolItem } from "./bridge";
import { AGENT_KINDS, kindName } from "./kinds";
import Musician from "./Musician";
import type { Instrument } from "./instruments";
import { guessKind } from "./BriefEditor";
import { jobPhrase } from "./newTeamSteps";
import { defaultLevel } from "./PermissionsEditor";
import type { Clis } from "./newTeamSteps";
import { ToolsMenu, toolsOn } from "./ToolPicker";
import { MenuButton, MenuDivider, MenuHeading, MenuItem, MenuNote, TextAction } from "./ui";
import { upperFirst } from "./format";

/** An import from herdr or another tool: what didn't carry over, and the team still running there (if it is). */
export type Imported = Pick<TeamDraft, "notes" | "running" | "from" | "tool" | "label" | "scripts" | "allow_scripts" | "cards">;

const EFFORT: Record<string, string> = { low: "Low", medium: "Medium", high: "High", xhigh: "Extra high", max: "Max", ultra: "Ultra" };
const ROLES: [string, string][] = [
  ["planner", "Splits the work and hands it out. Read only."], ["builder", "Writes changes in its own copy."],
  ["reviewer", "Reviews a builder’s changes and reports what it finds."], ["tester", "Writes and runs tests in its own copy."],
];
// Paper 5a: what each level allows and refuses, each line with its mark (MenuItem's allowed and refused).
const LEVELS: { id: Level; title: string; allowed: string; refused: string }[] = [
  { id: "read-only", title: "Read only", allowed: "Reads the project, runs read-only commands", refused: "Can’t edit files" },
  { id: "safe", title: "Safe", allowed: "Edits files in its own copy, runs tests", refused: "Other actions ask you first" },
  { id: "trusted", title: "Trusted", allowed: "Also installs packages, uses the network", refused: "Pushing stays blocked" },
];
const LEVEL_NAME: Record<Level, string> = { "read-only": "Read only", safe: "Safe", trusted: "Trusted" };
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
      <MenuItem key={k.id} checked={agent === k.id} hint={AGENT_HINT[k.id] && <span className="menu-side-hint">{AGENT_HINT[k.id]}</span>}
        onSelect={() => onPick(k.id)}>{k.name}</MenuItem>
    ))}
    {missing.length > 0 && <>
      <MenuHeading>Not on this Mac yet</MenuHeading>
      <MenuItem hint="Install…" onSelect={() => onInstall(missing[0].id)}>
        <span className="soft">{missing.map((k) => k.name).join(", ")}</span>
      </MenuItem>
    </>}
  </div>;
}
const MODEL_NOTE: Partial<Record<AgentKind, string>> = { claude: "Opus uses more of your plan. Sonnet is a good default for reviews." };

/** "Claude Code, Opus, High": the coding agent chip. */
export function agentLabel(r: RoleDraft, models: ModelOptions | null) {
  const model = r.model ? models?.[r.agent]?.models.find((m) => m.id === r.model)?.label ?? r.model : null;
  return [kindName(r.agent), model, r.effort && (EFFORT[r.effort] ?? r.effort)].filter(Boolean).join(", ");
}

const Chip = ({ children, ring }: { children: ReactNode; ring?: boolean }) =>
  <span className={`agent-chip${ring ? " changed" : ""}`}>{children}<span className="caret">▾</span></span>;

export type RowProps = {
  roles: RoleDraft[]; seats: { musician: Instrument }[]; installed: Clis; models: ModelOptions | null;
  kinds: Record<string, KindInfo>; tools: Record<string, ToolItem[]>; listKey: (r: RoleDraft) => string;
  changed: string[]; // "reviewer:agent": settings an own-words edit just changed
  notes: Record<string, ReactNode>; // a notice under an agent's settings (sign-in, Connect)
  roleErrors: Record<number, string>;
  onEdit: (i: number, c: Partial<RoleDraft>) => void; onMore: (i: number) => void; onInstall: (k: AgentKind) => void;
  onRules: (i: number) => void; onToolPicker: (i: number) => void; onDefaults: (d: Partial<TeamDefaults>) => void;
};

/** One agent on Team and start (Paper 5, 5a): its musician, name, role, and its settings as chips that open menus. */
function AgentRow({ i, p }: { i: number; p: RowProps }) {
  const r = p.roles[i];
  const ring = (f: string) => p.changed.includes(`${r.name}:${f}`);
  const cli = p.models?.[r.agent];
  const model = cli?.models.find((m) => m.id === r.model);
  const efforts = model?.efforts ?? cli?.efforts ?? [];
  const level = r.level ?? defaultLevel(r);
  const items = p.tools[p.listKey(r)];
  const here = AGENT_KINDS.filter((k) => p.installed[k.id]);
  const missing = AGENT_KINDS.filter((k) => !p.installed[k.id]);
  // An unset kind means the role's name decides it, as everywhere else in New team; null is a chosen Custom.
  const kind = r.kind !== undefined ? r.kind : guessKind(r.name);
  const setKind = (k: string | null) => {
    const info = k ? p.kinds[k] : undefined;
    const base: Partial<RoleDraft> = { kind: k, tools_off: undefined, tools_new: undefined, container: false };
    p.onEdit(i, info ? { ...base, job: info.job, brief: info.brief, checkout: info.checkout, level: defaultLevel(info) } : base);
  };
  return (
    <div className="agent-row">
      <Musician instrument={p.seats[i]?.musician ?? "violin"} state="idle" role={r.name} scale={1} noDot />
      <div className="agent-main">
        <div className="agent-title">
          <code className="agent-name">{r.name}</code>
          <MenuButton className="chip-button" width={292} ariaLabel={`Role of ${r.name}: ${upperFirst(kind ?? "custom")}`}
            label={<Chip ring={ring("kind")}>{upperFirst(kind ?? "custom")}</Chip>}>
            <MenuHeading>Role</MenuHeading>
            {ROLES.map(([k, hint]) => (
              <MenuItem key={k} checked={kind === k} onSelect={() => setKind(k)}>
                <span className="menu-two"><b>{upperFirst(k)}</b><span>{hint}</span></span>
              </MenuItem>
            ))}
            <MenuItem checked={!kind} onSelect={() => setKind(null)}>
              <span className="menu-two"><b>Custom</b><span>You write its job and instructions.</span></span>
            </MenuItem>
            <MenuDivider />
            <MenuNote>A new role resets the agent’s copy, permissions, job and instructions.</MenuNote>
          </MenuButton>
          {ring("new") && <span className="agent-new">New</span>}
          <span className="agent-job">{jobPhrase(r.job)}</span>
        </div>
        <div className="agent-settings">
          <span>Uses</span>
          <MenuButton className="chip-button" width={292} ariaLabel={`Coding agent for ${r.name}: ${agentLabel(r, p.models)}`}
            label={<Chip ring={ring("agent")}>{agentLabel(r, p.models)}</Chip>}>
            <MenuHeading>Coding agent</MenuHeading>
            <AgentChoices here={here} missing={missing} agent={r.agent} onPick={(agent) => agent !== r.agent && p.onEdit(i, { agent })}
              onInstall={p.onInstall} />
            {cli && <>
              <MenuDivider />
              <MenuHeading>Model</MenuHeading>
              {MODEL_NOTE[r.agent] && <MenuNote>{MODEL_NOTE[r.agent]}</MenuNote>}
              <MenuItem checked={!r.model} hint={`${kindName(r.agent)} chooses`} onSelect={() => p.onEdit(i, { model: null, effort: null })}>Default</MenuItem>
              {cli.models.map((m) => (
                <MenuItem key={m.id} checked={r.model === m.id}
                  onSelect={() => p.onEdit(i, { model: m.id, effort: r.effort && m.efforts.includes(r.effort) ? r.effort : null })}>
                  {m.about ? <span className="menu-two"><b>{m.label}</b><span>{m.about}</span></span> : m.label}</MenuItem>
              ))}
              {efforts.length > 0 && <>
                <MenuHeading aside={`Default: ${kindName(r.agent)} chooses`}>Thinking effort</MenuHeading>
                <div className="ui-menu-grid" role="group" aria-label="Thinking effort">
                  <MenuItem checked={!r.effort} onSelect={() => p.onEdit(i, { effort: null })}>Default</MenuItem>
                  {efforts.map((e) => <MenuItem key={e} checked={r.effort === e} onSelect={() => p.onEdit(i, { effort: e })}>{EFFORT[e] ?? e}</MenuItem>)}
                </div>
              </>}
            </>}
            <MenuDivider />
            <MenuNote>Another coding agent resets the model, effort and tools.</MenuNote>
            <MenuItem onSelect={() => p.onDefaults({ agent: r.agent, model: r.model ?? null })}>Set as default for new teams</MenuItem>
          </MenuButton>
          <span>with</span>
          <MenuButton className="chip-button" width={292} ariaLabel={`Permissions for ${r.name}: ${LEVEL_NAME[level]}`}
            label={<Chip ring={ring("level")}>{LEVEL_NAME[level]}</Chip>}>
            <MenuHeading>{`What ${r.name} can do`}</MenuHeading>
            {LEVELS.map((l) => (
              <MenuItem key={l.id} strong checked={level === l.id} allowed={l.allowed} refused={l.refused} onSelect={() => p.onEdit(i, { level: l.id })}>
                {l.title}{l.id === defaultLevel(r) && ", recommended"}
              </MenuItem>
            ))}
            <MenuDivider />
            <MenuItem onSelect={() => p.onRules(i)}>Block a program…</MenuItem>
            <MenuItem onSelect={() => p.onRules(i)}>Add a rule in your own words…</MenuItem>
            <MenuDivider />
            <MenuItem onSelect={() => p.onDefaults({ level })}>Set as default for new teams</MenuItem>
          </MenuButton>
          <span>permissions and</span>
          {items?.length ? (
            <MenuButton className="chip-button" width={292} ariaLabel={`Tools for ${r.name}`}
              label={<Chip>{toolsOn(items, r) === 1 ? "1 tool" : `${toolsOn(items, r)} tools`}</Chip>}>
              <ToolsMenu items={items} role={r} onChange={(c: ToolChoice) => p.onEdit(i, c)} onChoose={() => p.onToolPicker(i)} />
            </MenuButton>
          ) : <span className="agent-chip fixed">every installed tool</span>}
        </div>
        {p.notes[r.name]}
        {p.roleErrors[i] && <p className="row-error" role="alert">{p.roleErrors[i]}</p>}
      </div>
      <TextAction size="sm" onClick={() => p.onMore(i)} aria-label={`More for ${r.name}`}>More ›</TextAction>
    </div>
  );
}

/** Team and start's agent card: one row per agent, then the card's own line (a suggestion, a change report with Undo,
 *  or a blocker) and + Add an agent. */
export default function EditAgents({ foot, onAdd, ...p }: RowProps & { foot: ReactNode; onAdd: () => void }) {
  return (
    <div className="agent-card">
      {p.roles.map((_, i) => <AgentRow key={i} i={i} p={p} />)}
      <div className="agent-card-foot">
        <span className="grow">{foot}</span>
        <TextAction size="sm" onClick={onAdd}>Add an agent</TextAction>
      </div>
    </div>
  );
}
