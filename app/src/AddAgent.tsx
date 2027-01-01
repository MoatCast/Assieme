import { useEffect, useId, useRef, useState } from "react";
import AgentFace from "./AgentFace";
import AgentKindPicker from "./AgentKindPicker";
import { ContainerLine } from "./container";
import Details, { splitDetail } from "./Details";
import { addAgentWith, fieldOf, teamMap, teamPresets, toolsFind, toolsSuggest, type AgentKind, type KindInfo, type Level, type MapNode,
  type ModelOptions, type ToolChoice, type ToolItem } from "./bridge";
import { AGENT_KINDS, canContain, canShareSignin, isFullKind, kindName } from "./kinds";
import InstallSheet from "./InstallSheet";
import { useSetupStatus } from "./useSetupStatus";
import { forgetBand, guessSeat, useBand } from "./band";
import Musician from "./Musician";
import PermissionMenu from "./PermissionMenu";
import PictureBand from "./PictureBand";
import ToolsDropdown, { toolsTip } from "./ToolsDropdown";
import { DropdownLabel, IconButton, Key, MenuButton, MenuDivider, MenuItem, PLAIN_TEXT, SidePanel, TextField, Toggle, Tooltip } from "./ui";
import addMany from "./assets/sheets/add-many.png";
import addOne from "./assets/sheets/add-one.png";
import "./Sheets.css";
import { andList } from "./format";

/** The roles, each with what its tile says on pointing. */
const KINDS = [
  ["builder", "Builder", "Builder: writes the change in its own copy"],
  ["reviewer", "Reviewer", "Reviewer: checks finished work. Never edits"],
  ["tester", "Tester", "Tester: runs the tests in its own copy"],
  ["planner", "Planner", "Planner: splits the work and hands it out. Never edits"],
] as const;
type Kind = (typeof KINDS)[number][0];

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

/** What the Permissions field says on pointing, Paper "Add agent: five agents, menus and states". */
const LEVEL_TIP: Record<Level, string> = {
  "read-only": "Read only: reads files and runs read-only commands. Can’t edit files.",
  safe: "Safe: edits its copy and runs tests. Blocks common installs and network use",
  trusted: "Trusted: also installs packages and goes online. Can’t push, release or close programs.",
  full: "Full control: also pushes, releases and closes programs. If it leads the team, it merges approved work. Folders with passwords and keys stay closed.",
};

/** One or more agents for a running team, Paper "Add agent": a side panel under their musicians. */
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
  const [model, setModel] = useState(agent === last.agent ? last.model ?? "" : "");
  const [effort, setEffort] = useState(agent === last.agent ? last.effort ?? "" : "");
  const [level, setLevel] = useState<Level | null>(null);
  const [items, setItems] = useState<ToolItem[]>([]);
  const [tools, setTools] = useState<ToolChoice>({ tools_off: [], tools_new: true });
  const [suggested, setSuggested] = useState<string[]>([]);
  const [parent, setParent] = useState(last.parent !== undefined && (!last.parent || roles.includes(last.parent)) ? last.parent : roles[0] ?? "");
  const [task, setTask] = useState("");
  const [nodes, setNodes] = useState<MapNode[]>([]); // the team as it stands, for Reports to
  const [editing, setEditing] = useState(false); // the name, as a field
  const who = useRef<HTMLSpanElement>(null);
  const backToPencil = useRef(false); // Return or Escape closed the field: focus must not fall out of the panel
  const taskId = useId();
  const [pending, setPending] = useState(false);
  const [problem, setProblem] = useState<Problem | null>(null);
  const adding = useRef(false); // a second click before React re-renders must not add a second agent

  const takenKey = taken.join(" ");
  useEffect(() => { if (!named) setName(nextName(kind, taken)); }, [takenKey]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    void teamPresets().then((p) => { setModels(p.models); setKinds(p.kinds ?? {}); })
      .catch(() => {}); // Default still works without the lists
    void Promise.resolve(teamMap(team)).then((m) => setNodes(m?.nodes ?? [])).catch(() => {}); // without it: the team in its own order
  }, []); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    if (editing || !backToPencil.current) return;
    backToPencil.current = false;
    who.current?.querySelector("button")?.focus();
  }, [editing]);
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

  const checkout = kinds[kind]?.checkout ?? (kind === "builder" || kind === "tester" ? "branch" : "read-only");
  const noBranch = checkout === "read-only"; // the brain keeps it from editing, so there is one level to offer
  const levelNow: Level = noBranch ? "read-only" : level ?? "safe";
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
  const cliName = kindName(agent).replace(" CLI", "");

  const why = !clis?.[agent] ? `Install ${kindName(agent)} first` : inContainer && !containerReady ? "Available when the container is ready" : null;
  // Reports to: the lead first, the others under it. Without a map, or a lead, the team as it comes.
  const lead = roles.find((r) => !nodes.find((n) => n.role === r)?.parent && nodes.some((n) => n.parent === r));
  const team_ = lead ? [lead, ...roles.filter((r) => r !== lead)] : roles;
  const face = (r: string) => <AgentFace instrument={band[r]?.musician ?? guessSeat(r).musician} />;
  const roleKeys = (e: React.KeyboardEvent<HTMLDivElement>) => {
    const i = KINDS.findIndex(([k]) => k === kind), n = KINDS.length;
    const to = { ArrowRight: i + 1, ArrowDown: i + 1, ArrowLeft: i - 1, ArrowUp: i - 1, Home: 0, End: n - 1 }[e.key];
    if (to === undefined) return;
    e.preventDefault();
    pick(KINDS[(to + n) % n][0]);
    e.currentTarget.querySelectorAll<HTMLElement>('[role="radio"]')[(to + n) % n].focus();
  };
  const closeName = (back: boolean) => { backToPencil.current = back; setEditing(false); };
  const title = many ? <span className="sp-who several"><code>{names[0]}</code> to <code>{names[count - 1]}</code></span>
    : <span ref={who} className="sp-who">
        {editing
          ? <TextField mono autoFocus aria-label="Name" value={name} onChange={(v) => { setName(v); setNamed(true); }}
              onFocus={(e) => e.currentTarget.select()} onBlur={() => closeName(false)}
              onKeyDown={(e) => {
                if (e.key !== "Enter" && e.key !== "Escape") return;
                e.preventDefault();
                e.stopPropagation(); // Escape closes the field, not the panel
                closeName(true);
              }} />
          : <><code>{name}</code><IconButton icon="edit" aria-label="Change the name" onClick={() => setEditing(true)} /></>}
      </span>;
  const placeholder = [many ? `Optional. Each of the ${count} starts on it.` : "Optional.",
    parent ? `Without one, ${parent} hands out work.` : ""].filter(Boolean).join(" ");

  return (
    <>
      <SidePanel name={many ? "Add agents" : "Add agent"} title={title} subtitle={<>{many ? "Join" : "Joins"} <code className="sp-code">{team}</code></>} onClose={() => onClose(added)}
        picture={{ src: many ? addMany : addOne, height: 192, children: <PictureBand at="add" people={names.map((n) => guessSeat(n).musician)} /> }}
        footer={<>
          <div className="sp-step" role="group" aria-label="How many">
            <button type="button" aria-label="One fewer" disabled={pending || !many} onClick={() => setCount(count - 1)}>−</button>
            <output>{count === 1 ? "1 agent" : `${count} agents`}</output>
            <button type="button" aria-label="One more" disabled={pending || count >= MAX_AT_ONCE} onClick={() => setCount(count + 1)}>+</button>
          </div>
          <Tooltip text={why ?? "Add agent: your choices stay for the next one"}>
            <Key kind="primary" disabled={pending || why !== null} onClick={add}>{pending ? "Adding…" : addLabel}</Key>
          </Tooltip>
        </>}>
        <div className="sp-body sp-add">
          <div className="sp-roles" role="radiogroup" aria-label="Role" onKeyDown={roleKeys}>
            {KINDS.map(([id, label, tip]) => (
              <Tooltip key={id} text={tip}>
                <button type="button" role="radio" aria-checked={id === kind} tabIndex={id === kind ? 0 : -1} onClick={() => pick(id)}>
                  <span aria-hidden="true"><Musician instrument={guessSeat(nextName(id, taken)).musician} role={id} state="idle" noDot /></span>
                  {label}
                </button>
              </Tooltip>
            ))}
          </div>
          <div className="sp-add-group">
            <div className="sp-task">
              <label htmlFor={taskId}>First task</label>
              <textarea {...PLAIN_TEXT} id={taskId} value={task} placeholder={placeholder} onChange={(e) => setTask(e.target.value)} />
              <div className="sp-runs">
                <AgentKindPicker value={{ agent, model: model || null, effort: effort || null }} installed={clis ?? {}} models={models} onInstall={setInstalling}
                  onChange={(c) => { if (c.agent !== agent) switchCli(c.agent); else { setModel(c.model ?? ""); setEffort(c.effort ?? ""); } }} />
                <PermissionMenu role={many ? `${names[0]} to ${names[count - 1]}` : names[0]} value={levelNow} onChange={setLevel} noBranch={noBranch} tip={LEVEL_TIP[levelNow]} />
                <ToolsDropdown items={items} value={tools} suggested={suggested} roleKind={kind} onChange={setTools} tip={toolsTip(items, tools)} />
              </div>
            </div>
            {!isFullKind(agent) && <p className="sp-soft">Assieme can’t tell when {kindName(agent)} is stuck.</p>}
          </div>
          <div className="sp-add-group wide">
            <div className="sp-setting">
              <span className="sp-text">{many ? "Report to" : "Reports to"}</span>
              <span className="ui-dropdown inline">
                <MenuButton className={`ui-dropdown-field${parent ? " mono" : ""}`} width={312} align="end"
                  ariaLabel={`${many ? "Report to" : "Reports to"} ${parent || "Nobody"}`} label={<DropdownLabel>{parent || "Nobody"}</DropdownLabel>}>
                  {team_.map((r) => (
                    <MenuItem key={r} mono picture={face(r)} checked={parent === r} indent={!!lead && r !== lead} onSelect={() => setParent(r)}>
                      {r === lead ? <>{r} <span className="sp-lead">leads the team</span></> : r}
                    </MenuItem>
                  ))}
                  <MenuDivider />
                  <MenuItem checked={!parent} detail="Only you give it work" onSelect={() => setParent("")}>Nobody</MenuItem>
                </MenuButton>
              </span>
            </div>
            <div className="sp-run-in">
              {canContain(agent) ? <>
                <div className="sp-setting">
                  <span className="sp-text">{many ? "Run in containers" : "Run in a container"}</span>
                  <Toggle label={many ? "Run in containers" : "Run in a container"} checked={inContainer} onChange={setInContainer}
                    tip={inContainer ? many ? "Containers on: they can read only their copies" : "Container on: it can read only its copy" : undefined} />
                </div>
                {inContainer ? <ContainerLine key={agent} agent={agent} many={many} onReady={setContainerReady} />
                  : <p className="sp-soft">{many ? "Off: they can read other files on this Mac." : "Off: it can read other files on this Mac."}</p>}
              </> : <p className="sp-soft">{kindName(agent)} can’t run in a container. It can read other files on this Mac.</p>}
            </div>
            {inContainer && canShareSignin(agent) && (
              <div className="sp-setting">
                <div>
                  <span className="sp-text">Let it use my {cliName} sign-in</span>
                  <p className="sp-soft">{shareSignin ? `On: it can read your ${cliName} sign-in file, read-only, and no other file of yours.` : "Off: it asks you to sign in once, in its terminal."}</p>
                </div>
                <Toggle label={`Let it use my ${cliName} sign-in`} checked={shareSignin} onChange={setShareSignin} />
              </div>
            )}
          </div>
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
      {installing && <InstallSheet agent={installing} start="install" status={setup.status} onClose={() => setInstalling(null)} />}
    </>
  );
}
