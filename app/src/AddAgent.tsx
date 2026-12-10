import { useEffect, useRef, useState } from "react";
import AgentMenu, { ContainerLine } from "./AgentMenu";
import Details, { splitDetail } from "./Details";
import { addAgentWith, fieldOf, isNotAvailableYet, teamPresets, toolsFind, toolsSuggest, type AgentKind, type KindInfo, type Level, type ModelOptions,
  type PermissionTable, type ToolChoice, type ToolItem } from "./bridge";
import { AGENT_KINDS, kindName } from "./kinds";
import InstallSheet from "./InstallSheet";
import { effortLabel } from "./ModelMenu";
import ToolPicker from "./ToolPicker";
import { useSetupStatus } from "./useSetupStatus";
import { forgetBand, guessSeat, useBand } from "./band";
import Musician from "./Musician";
import { PLAIN_TEXT, Key, MenuButton, MenuItem, MenuHeading, MenuDivider, SidePanel, TextAction, Toggle } from "./ui";
import "./Sheets.css";

const KINDS = [["builder", "Builder"], ["reviewer", "Reviewer"], ["tester", "Tester"], ["planner", "Planner"]] as const;
type Kind = (typeof KINDS)[number][0];
const LEVELS: { id: Level; title: string }[] = [{ id: "safe", title: "Safe" }, { id: "read-only", title: "Read-only" }, { id: "trusted", title: "Trusted" }];
// Kinds whose sign-in is a file a container can read; Claude Code and Cursor keep theirs in the Mac's Keychain.
const SHAREABLE: AgentKind[] = ["codex", "gemini", "opencode"];

/** The next free name for this kind: builder-4 when builder-1 to 3 are taken. */
export function nextName(kind: string, taken: string[]) {
  if (!taken.includes(kind) && kind !== "builder") return kind;
  let n = 1;
  while (taken.includes(`${kind}-${n}`)) n++;
  return `${kind}-${n}`;
}

/** The last agent added to a team: its coding agent, model, thinking and who it reports to, offered again next time. */
type Last = { agent: AgentKind; model: string; effort: string; parent: string };
const lastKey = (team: string) => `assieme.add-agent.${team}`;
function lastOf(team: string): Partial<Last> {
  try { return JSON.parse(localStorage.getItem(lastKey(team)) ?? "{}") as Partial<Last>; } catch { return {}; }
}

const Caret = () => <span className="caret" aria-hidden="true">▾</span>;
const enabled = (items: ToolItem[], v: ToolChoice) => items.filter((i) => !i.locked && !v.tools_off.includes(i.id)).length;

/** One more agent for a running team, Paper "Add agent": a side panel with one row per choice. */
export default function AddAgent({ team, roles, clis, onClose }: {
  team: string;
  roles: string[];
  clis: Partial<Record<AgentKind, boolean>> | null;
  onClose: () => void;
}) {
  const installed = AGENT_KINDS.filter((k) => clis?.[k.id]);
  const [last] = useState(() => lastOf(team));
  // every name the team holds, stopped agents' too (its saved roles), not only the running ones
  const band = useBand(team);
  const taken = [...new Set([...roles, ...Object.keys(band)])];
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
  const [error, setError] = useState("");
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
  const levelNow: Level = level ?? (checkout === "read-only" ? "read-only" : "safe");
  const levels = table?.levels.map((l) => ({ id: l.id, title: l.title })) ?? LEVELS;
  const pick = (k: Kind) => {
    setKind(k);
    setLevel(null);
    if (!named) setName(nextName(k, taken));
  };
  const switchCli = (a: AgentKind) => {
    setAgent(a);
    setShareSignin(false);
    setModel(""); // each CLI has its own models and efforts
    setEffort("");
  };
  const modelLabel = cli?.models.find((m) => m.id === model)?.label;
  const codingAgent = [kindName(agent), modelLabel, effort && effortLabel(effort)].filter(Boolean).join(", ");
  const add = async () => {
    if (adding.current) return;
    adding.current = true;
    setPending(true);
    setError("");
    try {
      await addAgentWith(team, { name: name.trim(), agent, kind, parent: parent || null, model: model || null, effort: effort || null, level: levelNow,
        container: inContainer, share_signin: inContainer && shareSignin }, task.trim() || null, items.length ? tools : null);
      forgetBand(team); // its saved instrument: ask again rather than guess from its name
      try { localStorage.setItem(lastKey(team), JSON.stringify({ agent, model, effort, parent } satisfies Last)); } catch { /* not remembered */ }
      onClose();
    } catch (e) {
      setError(isNotAvailableYet(e) ? (e as Error).message : fieldOf(e).message);
    } finally {
      adding.current = false;
      setPending(false);
    }
  };
  const copy = kinds[kind]?.job ?? (kind === "builder" ? "Writes the change in its own copy." : "");
  const cliName = kindName(agent).replace(" CLI", "");

  return (
    <>
      <SidePanel title="Add agent" subtitle={<>Joins <code>{team}</code> in its own copy.</>} onClose={onClose}
        icon={<Musician instrument={guessSeat(name).musician} role={name} state="idle" noDot />}
        footer={<>
          <TextAction onClick={onClose}>Cancel</TextAction>
          <Key kind="primary" disabled={pending || !clis?.[agent] || (inContainer && !containerReady)} onClick={add}>{pending ? "Adding…" : "Add agent"}</Key>
        </>}>
        <div className="sp-body sp-rows">
          <label className="sp-row">
            <span className="sp-label">Name</span>
            <input {...PLAIN_TEXT} className="sp-input mono" style={{ flex: 1 }} value={name} onChange={(e) => { setName(e.target.value); setNamed(true); }} />
          </label>
          <div className="sp-row">
            <span className="sp-label">Role</span>
            <div className="sp-grow">
              <MenuButton className="sp-pick" ariaLabel={`Role: ${kind}`} label={<><span className="name">{KINDS.find(([id]) => id === kind)![1]}</span><Caret /></>}>
                {KINDS.map(([id, label]) => <MenuItem key={id} checked={id === kind} onSelect={() => pick(id)}>{label}</MenuItem>)}
              </MenuButton>
              {copy && <p className="sp-soft">{copy}</p>}
            </div>
          </div>
          <div className="sp-row">
            <span className="sp-label">Coding agent</span>
            <AgentMenu look="field" value={agent} installed={clis ?? {}} label={codingAgent} onChange={(c) => c.agent && switchCli(c.agent)} onInstall={setInstalling}>
              {cli && (
                <>
                  <MenuDivider />
                  <MenuHeading>Model</MenuHeading>
                  <MenuItem checked={!model} onSelect={() => { setModel(""); setEffort(""); }}>Default</MenuItem>
                  {cli.models.map((m) => <MenuItem key={m.id} checked={m.id === model} onSelect={() => { setModel(m.id); setEffort(""); }}>{m.label}</MenuItem>)}
                  {efforts.length > 0 && (
                    <>
                      <MenuHeading>Thinking</MenuHeading>
                      <MenuItem checked={!effort} onSelect={() => setEffort("")}>Default</MenuItem>
                      {efforts.map((e) => <MenuItem key={e} checked={e === effort} onSelect={() => setEffort(e)}>{effortLabel(e)}</MenuItem>)}
                    </>
                  )}
                </>
              )}
            </AgentMenu>
          </div>
          <div className="sp-row">
            <span className="sp-label">Permissions</span>
            <div className="sp-wrap">
              <MenuButton className="sp-pick" ariaLabel="Permissions" label={<><span className="name">{levels.find((l) => l.id === levelNow)?.title}</span><Caret /></>}>
                {levels.map((l) => <MenuItem key={l.id} checked={l.id === levelNow} onSelect={() => setLevel(l.id)}>{l.title}</MenuItem>)}
              </MenuButton>
            </div>
          </div>
          <div className="sp-row">
            <span className="sp-label">Tools</span>
            <div className="sp-wrap">
              <button type="button" className="sp-pick" disabled={!items.length} aria-label="Tools" onClick={() => setPicking(true)}>
                <span className="name">{items.length ? `${enabled(items, tools)} ${enabled(items, tools) === 1 ? "tool" : "tools"}` : "All tools"}</span><Caret />
              </button>
            </div>
          </div>
          <div className="sp-row">
            <span className="sp-label">Reports to</span>
            <MenuButton className="sp-pick mono" ariaLabel="Reports to" label={<><span className="name">{parent || "Nobody"}</span><Caret /></>}>
              <MenuItem checked={!parent} onSelect={() => setParent("")}>Nobody</MenuItem>
              {roles.map((r) => <MenuItem key={r} mono checked={r === parent} onSelect={() => setParent(r)}>{r}</MenuItem>)}
            </MenuButton>
          </div>
          <div className="sp-row top">
            <span className="sp-label">First task</span>
            <div className="sp-grow">
              <input {...PLAIN_TEXT} className="sp-input" aria-label="First task" value={task} placeholder="Optional, for example “Add retry metrics”" onChange={(e) => setTask(e.target.value)} />
              {parent && <span className="sp-small">Or <code>{parent}</code> hands one out.</span>}
            </div>
          </div>
          <div className="sp-row top">
            <span className="sp-label">Runs in</span>
            <div className="sp-grow">
              <div className="sp-switch">
                <div className="sp-grow" style={{ gap: 2 }}>
                  <span className="sp-text">Run in a container</span>
                  <p className="sp-soft">Off: it works on its own copy of the project, in a folder next to yours. On: it sees only that copy.</p>
                </div>
                <Toggle label="Run in a container" checked={inContainer} onChange={setInContainer} />
              </div>
              {inContainer && <ContainerLine key={agent} agent={agent} action="Add agent" onReady={setContainerReady} />}
              {inContainer && SHAREABLE.includes(agent) && (
                <div className="sp-switch">
                  <div className="sp-grow" style={{ gap: 2 }}>
                    <span className="sp-text">Let it use my {cliName} sign-in</span>
                    <p className="sp-soft">{shareSignin ? `On: it can read your ${cliName} sign-in file, read-only, and no other file of yours.` : "Off: it asks you to sign in once, in its terminal."}</p>
                  </div>
                  <Toggle label={`Let it use my ${cliName} sign-in`} checked={shareSignin} onChange={setShareSignin} />
                </div>
              )}
            </div>
          </div>
          {error && <p className="sp-error" role="alert">{splitDetail(error).message} <Details text={splitDetail(error).detail} /></p>}
          <p className="sp-note-line">It starts with the standard {kind} instructions and the team rules.</p>
        </div>
      </SidePanel>
      {picking && (
        <ToolPicker items={items} value={tools} suggested={suggested} roleName={name} roleKind={kind} kindName={kindName(agent)}
          onDone={(v) => { setTools(v); setPicking(false); }} onClose={() => setPicking(false)} />
      )}
      {installing && <InstallSheet agent={installing} start="install" status={setup.status} onClose={() => setInstalling(null)} />}
    </>
  );
}
