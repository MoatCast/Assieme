import { useEffect, useRef, useState } from "react";
import AgentKindPicker from "./AgentKindPicker";
import { ContainerLine } from "./container";
import Details, { splitDetail } from "./Details";
import { addAgentWith, fieldOf, teamPresets, toolsFind, toolsSuggest, type AgentKind, type KindInfo, type Level, type ModelOptions,
  type PermissionTable, type ToolChoice, type ToolItem } from "./bridge";
import { AGENT_KINDS, canContain, canShareSignin, isFullKind, kindName } from "./kinds";
import InstallSheet from "./InstallSheet";
import ToolPicker from "./ToolPicker";
import { ROLES } from "./EditAgents";
import { useSetupStatus } from "./useSetupStatus";
import { forgetBand, guessSeat, useBand } from "./band";
import Musician from "./Musician";
import { Dropdown, Key, MenuItem, MenuHeading, SidePanel, TextAction, TextField, Toggle } from "./ui";
import "./Sheets.css";
import { andList } from "./format";
import { NO_BRANCH } from "./PermissionsEditor";

const EFFORT: Record<string, string> = {
  low: "Low", medium: "Medium", high: "High", xhigh: "Extra high", max: "Max", ultra: "Ultra",
};
/** A thinking effort as the menus name it; Model and Effort sit in the coding agent's menu (Paper "Add agent"). */
const effortLabel = (e: string) => EFFORT[e] ?? e;

const KINDS = [["builder", "Builder"], ["reviewer", "Reviewer"], ["tester", "Tester"], ["planner", "Planner"]] as const;
type Kind = (typeof KINDS)[number][0];
const LEVELS: { id: Level; title: string }[] = [{ id: "safe", title: "Safe" }, { id: "read-only", title: "Read-only" }, { id: "trusted", title: "Trusted" }, { id: "full", title: "Full control" }];

/** The next free name for this kind: builder-4 when builder-1 to 3 are taken. */
export function nextName(kind: string, taken: string[]) {
  if (!taken.includes(kind) && kind !== "builder") return kind;
  let n = 1;
  while (taken.includes(`${kind}-${n}`)) n++;
  return `${kind}-${n}`;
}

/** `n` free names in turn: builder-4, builder-5, … */
function nextNames(kind: string, taken: string[], n: number) {
  const names: string[] = [];
  while (names.length < n) names.push(nextName(kind, [...taken, ...names]));
  return names;
}

const MAX_AT_ONCE = 10;
/** Why adds failed, each reason with the names it stopped; `started` of the ones asked for went through. `notes`: what
 *  an agent that was added is missing. */
type Problem = { failed: [why: string, names: string[]][]; started: number; several: boolean; notes: string[] };

/** The last agent added to a team: its coding agent, model, thinking and who it reports to, offered again next time. */
type Last = { agent: AgentKind; model: string; effort: string; parent: string };
const lastKey = (team: string) => `assieme.add-agent.${team}`;
function lastOf(team: string): Partial<Last> {
  try { return JSON.parse(localStorage.getItem(lastKey(team)) ?? "{}") as Partial<Last>; } catch { return {}; }
}

const Caret = () => (
  <svg width="12" height="12" viewBox="0 0 12 12" fill="none" stroke="var(--color-text-soft)" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
    <path d="M3 4.5 6 7.5l3-3" />
  </svg>
);
const enabled = (items: ToolItem[], v: ToolChoice) => items.filter((i) => !i.locked && !v.tools_off.includes(i.id)).length;
/** The first few tools that are on, then "…": "git, npm, pytest, rg, …". */
const toolsLine = (items: ToolItem[], v: ToolChoice) => {
  const on = items.filter((i) => !i.locked && !v.tools_off.includes(i.id)).map((i) => i.name);
  return on.length > 4 ? `${on.slice(0, 4).join(", ")}, …` : on.join(", ");
};
/** What each permission level lets the agent do, under the Permissions dropdown (Paper words the Safe line). */
const LEVEL_LINE: Record<Level, string> = {
  safe: "Edits its copy and runs tests; common install and network commands are blocked.",
  "read-only": "Reads and runs tests; never edits.",
  trusted: "Edits its copy; installs packages and goes online without asking. Never pushes.",
  full: "Edits its copy; also pushes, releases and closes programs without asking.",
};

/** One or more agents for a running team, Paper "Add agent": a side panel with one row per choice. */
export default function AddAgent({ team, roles, clis, onClose }: {
  team: string;
  roles: string[];
  clis: Partial<Record<AgentKind, boolean>> | null;
  /** With the names of the agents it added. */
  onClose: (added: string[]) => void;
}) {
  const installed = AGENT_KINDS.filter((k) => clis?.[k.id]);
  const [last] = useState(() => lastOf(team));
  // every name the team holds, stopped agents' too (its saved roles), not only the running ones
  const band = useBand(team);
  const [added, setAdded] = useState<string[]>([]); // added from this sheet, before the team's next poll shows them
  const taken = [...new Set([...roles, ...Object.keys(band), ...added])];
  const [count, setCount] = useState(1);
  const many = count > 1;
  const [kind, setKind] = useState<Kind>("builder");
  const [name, setName] = useState(nextName("builder", taken));
  const [named, setNamed] = useState(false);
  const [agent, setAgent] = useState<AgentKind>(last.agent && clis?.[last.agent] ? last.agent : installed[0]?.id ?? "claude");
  const [inContainer, setInContainer] = useState(false);
  const [shareSignin, setShareSignin] = useState(false);
  const [containerReady, setContainerReady] = useState(false);
  const [installing, setInstalling] = useState<AgentKind | null>(null);
  const setup = useSetupStatus(installing !== null);
  const [models, setModels] = useState<ModelOptions | null>(null);
  const [kinds, setKinds] = useState<Record<string, KindInfo>>({});
  const [table, setTable] = useState<PermissionTable | null>(null);
  const [model, setModel] = useState(agent === last.agent ? last.model ?? "" : "");
  const [effort, setEffort] = useState(agent === last.agent ? last.effort ?? "" : "");
  const [level, setLevel] = useState<Level | null>(null);
  const [items, setItems] = useState<ToolItem[]>([]);
  const [tools, setTools] = useState<ToolChoice>({ tools_off: [], tools_new: true });
  const [suggested, setSuggested] = useState<string[]>([]);
  const [picking, setPicking] = useState(false);
  const [parent, setParent] = useState(last.parent !== undefined && (!last.parent || roles.includes(last.parent)) ? last.parent : roles[0] ?? "");
  const [task, setTask] = useState("");
  const [pending, setPending] = useState(false);
  const [problem, setProblem] = useState<Problem | null>(null);
  const adding = useRef(false); // a second click before React re-renders must not add a second agent

  const takenKey = taken.join(" ");
  useEffect(() => { if (!named) setName(nextName(kind, taken)); }, [takenKey]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    void teamPresets().then((p) => { setModels(p.models); setKinds(p.kinds ?? {}); setTable(p.permissions ?? null); })
      .catch(() => {}); // Default still works without the lists
  }, []);
  // Its tools: what this kind has installed, with the ones the role should avoid turned off as the New team row does.
  useEffect(() => {
    let live = true;
    setItems([]);
    void Promise.all([toolsFind(agent, null), toolsSuggest(kind, agent, null)]).then(([found, suggested]) => {
      if (!live) return;
      setItems(found.items);
      setSuggested(suggested);
      setTools({ tools_off: suggested, tools_new: true });
    }).catch(() => {}); // without the list the agent keeps all its tools
    return () => { live = false; };
  }, [agent, kind]);

  const cli = models?.[agent];
  const efforts = cli?.models.find((m) => m.id === model)?.efforts ?? cli?.efforts ?? [];
  const checkout = kinds[kind]?.checkout ?? (kind === "builder" || kind === "tester" ? "branch" : "read-only");
  const noBranch = checkout === "read-only"; // the brain keeps it from editing, so there is one level to offer
  const levelNow: Level = noBranch ? "read-only" : level ?? "safe";
  const levels = (table?.levels.map((l) => ({ id: l.id, title: l.title })) ?? LEVELS).filter((l) => !noBranch || l.id === "read-only");
  const pick = (k: Kind) => {
    setKind(k);
    setLevel(null);
    if (!named) setName(nextName(k, taken));
  };
  const switchCli = (a: AgentKind) => {
    setAgent(a);
    setShareSignin(false);
    if (!canContain(a)) setInContainer(false);
    setModel(""); // each CLI has its own models and efforts
    setEffort("");
  };
  const modelLabel = cli?.models.find((m) => m.id === model)?.label;
  const codingAgent = [kindName(agent), modelLabel, effort && effortLabel(effort)].filter(Boolean).join(", ");
  const names = many ? nextNames(kind, taken, count) : [name.trim()];
  const addLabel = many ? `Add ${count} agents` : "Add agent";
  const add = async () => {
    if (adding.current) return;
    adding.current = true;
    setPending(true);
    setProblem(null);
    const started: string[] = [];
    const failed = new Map<string, string[]>();
    const notes: string[] = [];
    for (const n of names) { // one at a time: one that fails doesn't stop the rest
      try {
        const { note } = await addAgentWith(team, { name: n, agent, kind, parent: parent || null, model: model || null, effort: effort || null, level: levelNow,
          container: inContainer, share_signin: inContainer && shareSignin }, task.trim() || null, items.length ? tools : null);
        started.push(n);
        if (note) notes.push(note);
      } catch (e) {
        const why = fieldOf(e).message;
        failed.set(why, [...(failed.get(why) ?? []), n]);
      }
    }
    adding.current = false;
    setPending(false);
    if (started.length) {
      forgetBand(team); // its saved instrument: ask again rather than guess from its name
      try { localStorage.setItem(lastKey(team), JSON.stringify({ agent, model, effort, parent } satisfies Last)); } catch { /* not remembered */ }
    }
    if (!failed.size && !notes.length) return onClose([...added, ...started]);
    setProblem({ failed: [...failed], started: started.length, several: names.length > 1, notes });
    if (started.length || names.length > 1) { // Add now asks only for the ones that are missing
      setAdded((a) => [...a, ...started]);
      setCount(Math.max(1, names.length - started.length));
      setNamed(false);
    }
  };
  const copy = kind === "builder" ? "Writes the change in its own copy." : ROLES.find(([k]) => k === kind)?.[1];
  const cliName = kindName(agent).replace(" CLI", "");

  return (
    <>
      <SidePanel title={many ? "Add agents" : "Add agent"} subtitle={<>{many ? "Each joins" : "Joins"} <code>{team}</code> in its own copy, with the standard {kind} instructions and the team rules.</>} onClose={() => onClose(added)}
        icon={<Musician instrument={guessSeat(names[0]).musician} role={names[0]} state="idle" noDot />}
        footer={<>
          <TextAction onClick={() => onClose(added)}>Cancel</TextAction>
          <Key kind="primary" disabled={pending || !clis?.[agent] || (inContainer && !containerReady)} onClick={add}>{pending ? "Adding…" : addLabel}</Key>
        </>}>
        <div className="sp-body sp-rows">
          <div className="sp-row">
            <span className="sp-label">How many</span>
            <div className="sp-step" role="group" aria-label="How many">
              <button type="button" aria-label="One fewer" disabled={pending || !many} onClick={() => setCount(count - 1)}>−</button>
              <output>{count}</output>
              <button type="button" aria-label="One more" disabled={pending || count >= MAX_AT_ONCE} onClick={() => setCount(count + 1)}>+</button>
            </div>
            {many && <span className="sp-soft">Named <code>{names[0]}</code> to <code>{names[count - 1]}</code></span>}
          </div>
          {!many && (
            <div className="sp-row">
              <span className="sp-label">Name</span>
              <TextField mono aria-label="Name" className="sp-grow" value={name} onChange={(v) => { setName(v); setNamed(true); }} />
            </div>
          )}
          <div className="sp-row top">
            <span className="sp-label">Role</span>
            <div className="sp-grow">
              <Dropdown size="inline" label="Role" value={kind} onChange={pick} options={KINDS.map(([id, label]) => ({ value: id, label }))} />
              {copy && <p className="sp-soft">{copy}</p>}
            </div>
          </div>
          <div className="sp-row top">
            <span className="sp-label">Coding agent</span>
            <div className="sp-grow">
            <AgentKindPicker value={agent} installed={clis ?? {}} label={codingAgent} onChange={switchCli} onInstall={setInstalling}>
              {cli && (
                <>
                  <MenuHeading>{kindName(agent)} settings</MenuHeading>
                  <MenuItem keepOpen hint={modelLabel ?? "Default"} submenu={<>
                    <MenuItem checked={!model} onSelect={() => { setModel(""); setEffort(""); }}>Default</MenuItem>
                    {cli.models.map((m) => <MenuItem key={m.id} checked={m.id === model} onSelect={() => { setModel(m.id); setEffort(""); }}>{m.label}</MenuItem>)}
                  </>}>Model</MenuItem>
                  {efforts.length > 0 && (
                    <MenuItem keepOpen hint={effort ? effortLabel(effort) : "Default"} submenu={<>
                      <MenuItem checked={!effort} onSelect={() => setEffort("")}>Default</MenuItem>
                      {efforts.map((e) => <MenuItem key={e} checked={e === effort} onSelect={() => setEffort(e)}>{effortLabel(e)}</MenuItem>)}
                    </>}>Effort</MenuItem>
                  )}
                </>
              )}
            </AgentKindPicker>
            {!isFullKind(agent) && <p className="sp-hint">Assieme can’t tell when {kindName(agent)} is stuck.</p>}
            </div>
          </div>
          <div className="sp-row top">
            <span className="sp-label">Permissions</span>
            <div className="sp-grow">
              <Dropdown size="inline" label="Permissions" value={levelNow} onChange={setLevel} options={levels.map((l) => ({ value: l.id, label: l.title }))} />
              <p className="sp-hint">{noBranch ? NO_BRANCH : LEVEL_LINE[levelNow]}</p>
            </div>
          </div>
          <div className="sp-row top">
            <span className="sp-label">Tools</span>
            <div className="sp-grow">
              <button type="button" className="sp-pick" disabled={!items.length} aria-label="Tools" onClick={() => setPicking(true)}>
                <span className="name">{items.length ? `${enabled(items, tools)} ${enabled(items, tools) === 1 ? "tool" : "tools"}` : "All tools"}</span><Caret />
              </button>
              {items.length > 0 && <p className="sp-hint">{toolsLine(items, tools)}</p>}
            </div>
          </div>
          <div className="sp-row top">
            <span className="sp-label">Reports to</span>
            <Dropdown size="inline" mono label="Reports to" value={parent} onChange={setParent}
              options={[{ value: "", label: <span className="sans">Nobody</span> }, ...roles.map((r) => ({ value: r, label: r }))]} />
          </div>
          <div className="sp-row field">
            <span className="sp-label">First task</span>
            <div className="sp-grow">
              <TextField aria-label="First task" value={task} placeholder="Optional, for example “Add retry metrics”" onChange={setTask} />
              {many
                ? <span className="sp-hint">Each of the {count} starts on it.{parent && <> Or <code>{parent}</code> hands work out.</>}</span>
                : parent && <span className="sp-hint">Or <code>{parent}</code> hands one out.</span>}
            </div>
          </div>
          <div className="sp-row top">
            <span className="sp-label">Runs in</span>
            <div className="sp-grow" style={{ gap: "var(--spacing-3)" }}>
              <div className="sp-switch">
                <div>
                  <span className="sp-text">Run in a container</span>
                  <p className="sp-soft">{canContain(agent) ? "Off: works in its own copy and can read other files on this Mac. On: can read only its copy, inside a Docker container."
                    : `${kindName(agent)} can’t run in a container. It works in its own copy and can read other files on this Mac.`}</p>
                </div>
                {canContain(agent) && <Toggle label="Run in a container" checked={inContainer} onChange={setInContainer} />}
              </div>
              {inContainer && <ContainerLine key={agent} agent={agent} action={addLabel} onReady={setContainerReady} onTurnOff={() => setInContainer(false)} />}
              {inContainer && canShareSignin(agent) && (
                <div className="sp-switch">
                  <div>
                    <span className="sp-text">Let it use my {cliName} sign-in</span>
                    <p className="sp-soft">{shareSignin ? `On: it can read your ${cliName} sign-in file, read-only, and no other file of yours.` : "Off: it asks you to sign in once, in its terminal."}</p>
                  </div>
                  <Toggle label={`Let it use my ${cliName} sign-in`} checked={shareSignin} onChange={setShareSignin} />
                </div>
              )}
            </div>
          </div>
          <p className="sp-hint">Your choices stay for the next Add agent in this team.</p>
          {problem && (
            <div className="sp-error" role="alert">
              {problem.failed.map(([why, who]) => (
                <span key={why}>
                  {problem.several && <><code>{andList(who)}</code> {who.length === 1 ? "wasn’t" : "weren’t"} added: </>}
                  {splitDetail(why).message} <Details text={splitDetail(why).detail} />
                </span>
              ))}
              {problem.notes.map((n) => <span key={n}>{n}</span>)}
              {problem.failed.length > 0 && problem.started > 0 && <span>{problem.started === 1 ? "The other one is starting." : `The other ${problem.started} are starting.`}</span>}
            </div>
          )}
        </div>
      </SidePanel>
      {picking && (
        <ToolPicker items={items} value={tools} suggested={suggested} roleName={names[0]} roleKind={kind} kindName={kindName(agent)}
          onDone={(v) => { setTools(v); setPicking(false); }} onClose={() => setPicking(false)} />
      )}
      {installing && <InstallSheet agent={installing} start="install" status={setup.status} onClose={() => setInstalling(null)} />}
    </>
  );
}
