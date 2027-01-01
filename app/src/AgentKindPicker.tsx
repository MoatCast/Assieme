import { useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { setupStatus, type AgentKind, type ModelOptions } from "./bridge";
import ConnectSheet from "./ConnectSheet";
import { AGENT_KINDS, kindName } from "./kinds";
import { DropdownLabel, MenuButton, MenuChoices, MenuDivider, MenuHeading, MenuItem } from "./ui";
import "./Sheets.css";

const FACES = import.meta.glob<string>("./assets/agent-faces/*.png", { eager: true, query: "?url", import: "default" });
const EFFORT: Record<string, string> = { low: "Low", medium: "Medium", high: "High", xhigh: "Extra high", max: "Max", ultra: "Ultra" };
/** Claude Code's models whose choice costs more or less; the others say what they are for (`about`). */
const TIP: Record<string, string> = { opus: "Uses more of your plan", sonnet: "A good default for reviews" };

/** null: Default, which leaves the choice to the coding agent. */
export type AgentChoice = { agent: AgentKind; model: string | null; effort: string | null };

/** Paper "Coding agent menu": the kinds on this Mac, the chosen one in a box with its model and thinking effort, then the
 *  ones to install. Another kind starts at Default; a model keeps the effort when it offers it. */
export default function AgentKindPicker({ value, installed, models, onChange, onInstall, label, tip, more, field, connects = true }: {
  value: AgentChoice;
  installed: Partial<Record<AgentKind, boolean>>;
  models: ModelOptions | null;
  onChange: (c: AgentChoice) => void;
  onInstall: (k: AgentKind) => void;
  /** Replaces "Claude Code, Opus, High". */
  label?: string;
  tip?: ReactNode;
  /** Rows after a divider, last. */
  more?: ReactNode;
  /** For New team: the button is named `${name}: ${label}`; `className` goes on its `.ui-dropdown`. */
  field?: { name: string; className?: string };
  /** false: Antigravity is chosen without asking to connect it. New team offers that itself, and its team can run on another machine. */
  connects?: boolean;
}) {
  const here = AGENT_KINDS.filter((k) => installed[k.id]);
  const missing = AGENT_KINDS.filter((k) => !installed[k.id]);
  const [connecting, setConnecting] = useState<{ command?: string } | null>(null);
  const anchor = useRef<HTMLSpanElement>(null);
  const start = (agent: AgentKind) => onChange({ agent, model: null, effort: null });
  // Antigravity's team tools come from Assieme's plugin: until it's in, picking it asks to connect first.
  const choose = async (agent: AgentKind) => {
    if (agent === value.agent) return;
    if (agent !== "antigravity" || !connects) return start(agent);
    const agy = await setupStatus().then((s) => s.agents.antigravity, () => undefined);
    if (agy?.connected) start(agent);
    else setConnecting({ command: agy?.connect_command });
  };
  const cli = models?.[value.agent];
  const model = cli?.models.find((m) => m.id === value.model)?.label ?? value.model;
  const effort = value.effort && (EFFORT[value.effort] ?? value.effort);
  const text = label ?? [kindName(value.agent), model, effort].filter(Boolean).join(", ");
  const row = (k: (typeof AGENT_KINDS)[number]) => ({ strong: true, detail: k.maker, picture: <img className="rich-face" src={FACES[`./assets/agent-faces/${k.id}.png`]} alt="" /> });
  return (
    <>
      <span ref={anchor} className={`ui-dropdown inline ${field?.className ?? ""}`.trim()}>
        <MenuButton className="ui-dropdown-field" width={360} tip={tip} ariaLabel={field ? `${field.name}: ${text}` : `Agent: ${kindName(value.agent)}`}
          label={<DropdownLabel>{text}</DropdownLabel>}>
          <div className="rich-menu" role="presentation">
            {here.map((k) => {
              const chosen = k.id === value.agent;
              return (
                <div key={k.id} role="presentation" className={chosen ? "rich-box chosen" : undefined}>
                  <MenuItem {...row(k)} checked={chosen} keepOpen={chosen || k.id !== "antigravity"} onSelect={() => void choose(k.id)}>{k.name}</MenuItem>
                  {chosen && cli && <Settings value={value} cli={cli} model={model} effort={effort} onChange={onChange} />}
                </div>
              );
            })}
            {missing.length > 0 && <>
              {here.length > 0 && <MenuDivider />}
              <MenuHeading>Not on this Mac yet</MenuHeading>
              {missing.map((k) => (
                <MenuItem key={k.id} {...row(k)} hint={<span className="ui-text-action sm">Install…</span>} onSelect={() => onInstall(k.id)}>{k.name}</MenuItem>
              ))}
            </>}
            {more && <><MenuDivider />{more}</>}
          </div>
        </MenuButton>
      </span>
      {connecting && createPortal(inColoursOf(anchor.current,
        <ConnectSheet command={connecting.command} onClose={() => setConnecting(null)}
          onConnected={() => { setConnecting(null); start("antigravity"); }} />), document.body)}
    </>
  );
}

/** The sheet leaves the page it was opened on, so on a setup page it takes that page's colours with it. */
const inColoursOf = (from: HTMLElement | null, sheet: ReactNode) => (from?.closest(".evening")
  ? <div className="evening" data-colours={from.closest<HTMLElement>("[data-colours]")?.dataset.colours}>{sheet}</div> : sheet);

/** The chosen kind's model and thinking effort. Few short model names are one row; others a list beside the menu. */
function Settings({ value, cli, model, effort, onChange }: {
  value: AgentChoice; cli: ModelOptions[AgentKind]; model: string | null; effort: string | null; onChange: (c: AgentChoice) => void;
}) {
  const effortsOf = (id: string | null) => cli.models.find((m) => m.id === id)?.efforts ?? cli.efforts;
  const efforts = effortsOf(value.model);
  const pick = (id: string) => {
    const to = id || null;
    onChange({ ...value, model: to, effort: value.effort && effortsOf(to).includes(value.effort) ? value.effort : null });
  };
  const choices = [{ value: "", label: "Default", tip: undefined as string | undefined },
    ...cli.models.map((m) => ({ value: m.id, label: m.label, tip: (value.agent === "claude" && TIP[m.id]) || m.about }))];
  const short = choices.length <= 5 && choices.every((c) => c.label.length <= 8);
  const chooses = `${kindName(value.agent)} chooses`;
  if (!cli.models.length && !efforts.length) return null;
  return (
    <div className="rich-settings" role="presentation">
      {cli.models.length > 0 && (short
        ? <MenuChoices label="Model" look="segments" options={choices} value={value.model ?? ""} onChange={pick} />
        : <MenuItem keepOpen hint={model ?? chooses} submenuWidth={312} submenu={choices.map((c) => (
            <MenuItem key={c.value} keepOpen checked={c.value === (value.model ?? "")} detail={c.value ? c.tip : undefined} hint={c.value ? undefined : chooses}
              onSelect={() => pick(c.value)}>{c.label}</MenuItem>
          ))}>Model</MenuItem>)}
      {efforts.length > 0 && (
        <div className="rich-effort" role="presentation">
          <span><span>Thinking effort</span><strong>{effort ?? "Default"}</strong></span>
          <MenuChoices label="Thinking effort" look="steps" options={efforts.map((e) => ({ value: e, label: EFFORT[e] ?? e }))} value={value.effort ?? ""}
            onChange={(e) => onChange({ ...value, effort: e === value.effort ? null : e })} />
        </div>
      )}
    </div>
  );
}
