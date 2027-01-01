import { Fragment, useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { agentDetail, agentSetRole, agentTools, improveBrief, onWindowClose, setupStatus, teamMap, teamPresets, windowDestroy, type AgentDetail as Detail,
  type AgentKind, type AgentTools, type Level, type Lines, type MapNode, type RoleChange, type RoleDraft, type Rule, type SetupStatus } from "./bridge";
import { sameLines } from "./agentLines";
import AgentKindPicker, { type AgentChoice } from "./AgentKindPicker";
import { AGENT_KINDS, kindName } from "./kinds";
import { guessKind } from "./BriefEditor";
import InstallSheet from "./InstallSheet";
import Instructions, { useRulesLines, writtenFor } from "./Instructions";
import PermissionMenu from "./PermissionMenu";
import PermissionsEditor, { levelOf, offered, SecretsSheet } from "./PermissionsEditor";
import { sameSet, toolLabel, toolSummary } from "./ToolPicker";
import ToolsDropdown from "./ToolsDropdown";
import { forgetBand, useBand } from "./band";
import Musician from "./Musician";
import { useMusicianMode } from "./musicianMode";
import { useSetupStatus } from "./useSetupStatus";
import { DropdownLabel, IconButton, Key, MenuButton, MenuItem, Sheet, SidePanel, StatusMark, TextAction } from "./ui";
import type { Instrument } from "./instruments";
import { errorText, upperFirst } from "./format";
import useChanges from "./useChanges";
import { useKept } from "./useKept";
import { usePoll } from "./usePoll";
import "./AgentDetail.css";

type Presets = Awaited<ReturnType<typeof teamPresets>>;

const PLAYS: [Instrument, string][] = [["piano", "Piano"], ["reviewer", "Score"], ["violin", "Violin"], ["cello", "Cello"],
  ["bass", "Bass"], ["timpani", "Timpani"], ["flute", "Flute"], ["clarinet", "Clarinet"],
  ["trumpet", "Trumpet"], ["harp", "Harp"], ["horn", "Horn"], ["tuba", "Tuba"]];

/** What can be changed here, as it is saved. */
type Form = { brief: string; level: string | null; rules: Rule[]; secrets: boolean; lines: Lines | null; agent: AgentKind | undefined;
  model: string | null; effort: string | null; tools_off: string[]; tools_new: boolean; musician: string | undefined };

/** "You turned off `gsap-timeline` and 6 more." */
function turnedOff(t: AgentTools, ids: string[]) {
  const off = t.items.filter((i) => !i.locked && ids.includes(i.id)).map((i) => (i.id === "skill:*" ? "all skills" : `\`${toolLabel(i)}\``));
  return off.length ? `You turned off ${off[0]}${off.length > 1 ? ` and ${off.length - 1} more` : ""}.` : undefined;
}

/** One setting: its name, its value at the right, and what there is to say about it below. */
const Row = ({ name, children, below }: { name: ReactNode; children?: ReactNode; below?: ReactNode }) => (
  <div className="ad-row">
    <div className="ad-lead"><span>{name}</span>{children}</div>
    {below}
  </div>
);

/** What the question about unsaved changes says the form holds: "You changed its model and tools and haven’t saved them." */
function unsaved(d: RoleChange) {
  const names = ([
    [d.brief !== undefined || d.lines !== undefined, "instructions"],
    [d.level !== undefined || d.rules !== undefined || d.secrets !== undefined, "permissions"],
    [d.agent !== undefined, "coding agent"],
    [!d.agent && d.model !== undefined, "model"], // another coding agent stands for its model and effort too
    [!d.agent && d.effort !== undefined, "thinking effort"],
    [d.tools_off !== undefined || d.tools_new !== undefined, "tools"],
    [d.musician !== undefined, "instrument"],
  ] as const).filter(([changed]) => changed).map(([, name]) => name as string);
  const list = names.length > 1 ? `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}` : names[0];
  const them = names.length > 1 || ["instructions", "permissions", "tools"].includes(names[0]);
  return `You changed its ${list} and haven’t saved ${them ? "them" : "it"}.`;
}
const idle = (n: number) => `${n === 1 ? "One" : n} of today’s messages did no work.`;

/** The open agent details, while they hold changes that aren't saved. */
let unsavedAt: { team: string; role: string; ask: (go: () => void) => void } | null = null;
/** `go` opens another place, such as from a notification: at once, or after "Discard" where that would drop unsaved changes. */
export function leaveDetails(to: { team: string; role: string | null; review: boolean }, go: () => void) {
  const stays = !!unsavedAt && to.team === unsavedAt.team && (!to.role || (to.role === unsavedAt.role && !to.review));
  if (unsavedAt && !stays) unsavedAt.ask(go);
  else go();
}

/** Paper "Agent details": everything that can be changed about one agent, kept as a draft until Save. */
export default function AgentDetail({ team, role, alone = false, pollMs = 5000, onClose, onChanged }: {
  team: string;
  role: string;
  /** In the agent's own window, whose ⌘W and close button ask too. */
  alone?: boolean;
  pollMs?: number;
  onClose: () => void;
  onChanged: () => void;
}) {
  const [d, setD] = useKept<Detail | null>(`agent/${team}/${role}`);
  const [tools, setTools] = useState<AgentTools | null>(null);
  const [presets, setPresets] = useState<Presets | null>(null);
  const [agents, setAgents] = useState<SetupStatus["agents"] | null>(null);
  const [nodes, setNodes] = useState<MapNode[]>([]);
  const [open, setOpen] = useState<"brief" | "rules" | "secrets" | null>(null);
  const [improving, setImproving] = useState(false);
  const [before, setBefore] = useState<string | null>(null); // the text "Improve with …" replaced, for Undo
  const [installing, setInstalling] = useState<AgentKind | null>(null);
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);
  const [leaving, setLeaving] = useState(false); // asking whether to drop the changes
  const sending = useRef(false);
  const setup = useSetupStatus(installing !== null);
  const band = useBand(team);
  const seat = band[role];
  const mode = useMusicianMode();

  usePoll(async (live) => {
    try {
      const got = await agentDetail(team, role);
      if (live()) setD(got);
    } catch {
      // the last answer stays on screen; the map behind it says Reconnecting
    }
  }, pollMs, [team, role]);

  // asked once per opening; a section whose answer hasn't come shows less, never a wrong value
  useEffect(() => {
    const ask = <T,>(call: () => Promise<T>, got: (v: T) => void) => void Promise.resolve(call()).then((v) => v && got(v), () => {});
    ask(() => agentTools(team, role), setTools);
    ask(teamPresets, setPresets);
    ask(setupStatus, (s) => setAgents(s.agents));
    ask(() => teamMap(team), (m) => setNodes(m.nodes));
  }, [team, role]);

  const saved = d?.project !== undefined; // an agent brought in from outside has no saved settings
  // the saved one, which `agent.tools` answers: a change that waits leaves the old one running as `d.cli`
  const savedAgent = tools?.agent ?? d?.cli;
  const was: Form = {
    brief: d?.brief ?? "", level: d?.level ?? null, rules: d?.rules ?? [], secrets: d?.secrets ?? false, lines: d?.lines ?? null,
    agent: savedAgent, model: d?.model ?? null, effort: d?.effort ?? null,
    tools_off: tools?.value.tools_off ?? [], tools_new: tools?.value.tools_new ?? true, musician: seat?.musician,
  };
  const form = useChanges(was);
  const changes = form.changes as RoleChange;
  const { brief, rules, secrets, lines, model, effort, tools_off, tools_new } = form.value;
  const agent: AgentKind = form.value.agent ?? "claude";
  const other = changes.agent !== undefined;

  const pickLevel = (to: string) => {
    if (to !== levelOf(asRole)) form.set({ level: to, ...(to !== "full" && { secrets: false }) });
  };
  const pickCoding = (c: AgentChoice) => {
    // another coding agent has its own models and tools, so what was picked for the last one goes
    if (c.agent !== agent) {
      const back = c.agent === savedAgent;
      return form.set({ agent: c.agent, model: back ? was.model : null, effort: back ? was.effort : null, tools_off: was.tools_off, tools_new: was.tools_new });
    }
    // an effort dropped for a model that lacks it returns with the saved model
    const back = !other && c.model !== model && effort === null && c.model === was.model;
    form.set({ model: c.model, effort: c.effort ?? (back ? was.effort : null) });
  };

  const status = setup.status?.agents ?? agents;
  const installed = status
    ? Object.fromEntries(AGENT_KINDS.map((k) => [k.id, !!status[k.id]?.installed])) as Record<AgentKind, boolean>
    : { [agent]: true };
  const asker = status && !status.claude?.installed && status.codex?.installed ? "Codex" : "Claude Code";
  const asRole: RoleDraft = {
    name: role, agent, job: d?.job ?? "",
    checkout: d?.checkout ?? "branch", // an older brain doesn’t say: all four levels
    parent: nodes.find((n) => n.role === role)?.parent ?? null, brief, level: form.value.level as Level | null, secrets, rules, owns: d?.owns,
  };

  const people = nodes.map((n) => ({ name: n.role, parent: n.parent }));
  const fullToo = offered("full", asRole, people);
  const summary = tools && toolSummary(tools.items, { tools_off, tools_new });

  // Assieme's lines follow the level and the coding agent, also before they are saved.
  const asked = useRulesLines(d?.brief === undefined ? null : { team, role, change: {
    ...(changes.level !== undefined && { level: changes.level }), ...(changes.secrets !== undefined && { secrets: changes.secrets }), ...(changes.agent && { agent: changes.agent }) } });
  // What was typed counts to the letter while the instructions are open; spaces and empty lines alone are no change once they close.
  useEffect(() => {
    if (open === "brief") return;
    if (changes.brief?.trim() === was.brief.trim()) form.set({ brief: was.brief });
    if (changes.lines !== undefined && sameLines(changes.lines, was.lines)) form.set({ lines: was.lines });
  }, [open]); // eslint-disable-line react-hooks/exhaustive-deps
  const improve = async () => {
    setImproving(true);
    setError("");
    try {
      const better = (await improveBrief(d?.project ?? "", asRole)).brief;
      setBefore(brief);
      form.set({ brief: better });
    } catch (e) {
      setError(errorText(e));
    } finally {
      setImproving(false);
    }
  };

  const save = async () => {
    if (sending.current) return; // a double click sends one call
    if (!form.changed) return onClose();
    sending.current = true;
    setSaving(true);
    setError("");
    try {
      const change = { ...changes };
      // another coding agent starts at Default, so a model or effort picked for it is sent also when the last agent had the same
      if (other) for (const key of ["model", "effort"] as const) {
        if (form.value[key] === null) delete change[key];
        else change[key] = form.value[key];
      }
      await agentSetRole(team, role, change);
      if (change.musician) forgetBand(team);
      onChanged();
      onClose();
      next.current?.();
    } catch (e) {
      setError(errorText(e));
      next.current = null;
      sending.current = false;
      setSaving(false);
    }
  };

  const next = useRef<(() => void) | null>(null); // where the person goes on to, after Discard or the Save on its way
  const ask = useCallback((go: () => void) => {
    next.current = go;
    if (!sending.current) setLeaving(true);
  }, []);
  useEffect(() => {
    if (!form.changed) return;
    const mine = unsavedAt = { team, role, ask };
    const off = alone ? onWindowClose(() => ask(() => void windowDestroy())) : null;
    return () => {
      if (unsavedAt === mine) unsavedAt = null;
      void off?.then((f) => f());
    };
  }, [form.changed, team, role, alone, ask]);

  /** Keep editing: a Save later on goes nowhere either. */
  const stay = () => { next.current = null; setLeaving(false); };
  /** Cancel, × and Escape all leave through here. */
  const leave = () => {
    if (sending.current) return; // while Save is on its way the panel stays, so a refusal is seen
    next.current = null;
    if (form.changed) setLeaving(true);
    else onClose();
  };

  const playing = seat && mode !== "off" ? (form.value.musician as Instrument) : null;
  const nameOf = (m: Instrument) => PLAYS.find(([x]) => x === m)?.[1] ?? m;
  const taken = new Map(Object.entries(band).filter(([r]) => r !== role).map(([r, s]) => [s.musician, r]));
  const messages = d?.wakers.reduce((n, w) => n + w.count, 0) ?? 0;
  const note = d?.state === "exited" ? <>Changes apply when <code>{role}</code> next starts.</>
    : d?.pending ? <>Waiting: <code>{role}</code> gets your change at its next task.</>
    : <>Changes reach <code>{role}</code> at its next task, never mid-work.</>;

  return (
    // a held Escape would open and close the question in turn; a held Enter would land on the key that gets focus back
    <div className="ad-keys" onKeyDownCapture={(e) => {
      if (!e.repeat) return;
      if (e.key === "Escape") e.stopPropagation();
      else if (e.key === "Enter" && (e.target as HTMLElement).closest("button")) e.preventDefault();
    }}>
      <SidePanel title={<span className="mono">{role}</span>} subtitle={d ? (saved ? upperFirst(d.job) : [kindName(d.cli), d.job].filter(Boolean).join(": ")) : undefined}
        icon={d && playing ? <Musician instrument={playing} state={d.state} role={role} noDot /> : undefined}
        changed={form.changed} onClose={leave}
        footer={saved && (form.changed || error || d.pending || d.state === "exited") ? <>
          {error
            ? <p className="ad-note failed" role="alert"><StatusMark state="failed" inLine /> {error}</p>
            : <p className="ad-note">{note}</p>}
          {form.changed && <>
            <TextAction size="sm" onClick={leave}>Cancel</TextAction>
            <Key kind="primary" disabled={saving || improving} onClick={() => void save()}>Save</Key>
          </>}
        </> : undefined}>
        {!d && <p className="ad-note" role="status">Loading…</p>}
        {d && (
          <div className="ad">
            {saved && (
              <div className="ad-rows">
                <Row name="Instructions" below={<p>{brief}</p>}>
                  <span className="ad-acts">
                    {before !== null && !improving && <TextAction size="sm" onClick={() => { form.set({ brief: before }); setBefore(null); }}>Undo</TextAction>}
                    <TextAction size="sm" disabled={improving} onClick={() => void improve()}>
                      {improving ? `Asking ${asker}…` : `Improve with ${asker === "Codex" ? "Codex" : "Claude"}`}</TextAction>
                    <IconButton icon="edit" aria-label="Edit the instructions" disabled={improving} onClick={() => setOpen("brief")} />
                  </span>
                </Row>
                <Row name="Coding agent" below={other && <p><code>{role}</code> starts a new conversation with {kindName(agent)}. Its copy and changes stay.</p>}>
                  <AgentKindPicker value={{ agent, model, effort }} installed={installed} models={presets?.models ?? null} onChange={pickCoding} onInstall={setInstalling} />
                </Row>
                <Row name="Permissions">
                  <PermissionMenu role={role} value={levelOf(asRole)} onChange={pickLevel} secrets={secrets}
                    noBranch={d.checkout === "read-only" && !fullToo} levels={d.checkout === "read-only" && fullToo ? ["read-only", "full"] : undefined}
                    onOwnRules={presets?.permissions && (() => setOpen("rules"))}
                    more={levelOf(asRole) === "full" && (secrets
                      ? <MenuItem onSelect={() => form.set({ secrets: false })}>Close folders with passwords and keys</MenuItem>
                      : <MenuItem onSelect={() => setOpen("secrets")}>Allow folders with passwords and keys…</MenuItem>)} />
                </Row>
                {!other && tools && (summary ? (
                  <Row name="Tools">
                    <ToolsDropdown items={tools.items} value={{ tools_off, tools_new }} suggested={tools.suggested} roleKind={tools.role_kind}
                      label={summary} tip={turnedOff(tools, tools_off)}
                      onChange={(c) => form.set({ ...c, tools_off: sameSet(c.tools_off, was.tools_off) ? was.tools_off : c.tools_off })} />
                  </Row>
                ) : tools.notices.length > 0 && <Row name="Tools" below={tools.notices.map((n) => <p key={n}>{n}</p>)} />)}
                {playing && (
                  <Row name="Instrument">
                    <span className="ui-dropdown inline">
                      <MenuButton className="ui-dropdown-field" width={340} align="end" ariaLabel={`Instrument ${nameOf(playing)}`} label={<DropdownLabel>{nameOf(playing)}</DropdownLabel>}>
                        <div className="ad-instruments" role="group" aria-label="Instrument" data-chips>
                          {PLAYS.map(([m, label]) => {
                            const who = taken.get(m);
                            return (
                              <button key={m} type="button" role="menuitemradio" tabIndex={-1} aria-label={who ? `${label}, ${who} plays it` : label} aria-checked={playing === m}
                                onClick={() => form.set({ musician: m })}>
                                <Musician instrument={m} state="idle" role={role} noDot />
                                <span>{label}</span>
                                {who && <code>{who}</code>}
                              </button>
                            );
                          })}
                        </div>
                      </MenuButton>
                    </span>
                  </Row>
                )}
              </div>
            )}

            <div className="ad-now">
              <h3>Right now</h3>
              {d.memory && (
                <Row name="Memory" below={d.memory.amber && <p>Once it’s done, Assieme can have it sum up its conversation so far to make room. Small details can be lost.</p>}>
                  <span className={`ad-memory${d.memory.amber ? " amber" : ""}`}>
                    <span className="ad-bar" aria-hidden="true"><span style={{ width: `${d.memory.pct}%` }} /></span>
                    <span>{d.memory.pct}% full</span>
                  </span>
                </Row>
              )}
              <Row name={<>Messages in the last hour <IconButton icon="help" aria-label="About messages in the last hour"
                tip={[`Messages that other agents sent to \`${role}\`.`, ...(d.empty_wakes > 0 ? [idle(d.empty_wakes)] : [])]} /></>}
                below={messages > 0 && <p>{d.wakers.map((w, i) => <Fragment key={w.role}>{i > 0 && ", "}{w.count} from <code>{w.role}</code></Fragment>)}</p>}>
                {messages > 0 ? <span>{messages}</span> : <span className="ad-none">None</span>}
              </Row>
            </div>
          </div>
        )}
      </SidePanel>
      {open === "brief" && (
        <Instructions title={<>Instructions for <code>{role}</code></>}
          icon={playing ? <Musician instrument={playing} state="idle" role={role} noDot /> : undefined}
          who={writtenFor({ ...asRole, kind: tools?.role_kind ?? guessKind(role) }, people)}
          brief={brief} onBrief={(text) => { setBefore(null); form.set({ brief: text }); }} lines={lines} onLines={(l) => form.set({ lines: l })}
          asked={asked} name={role} onClose={() => setOpen(null)} />
      )}
      {open === "rules" && presets?.permissions && (
        <PermissionsEditor role={asRole} project={d?.project ?? ""} table={presets.permissions} asker={asker}
          roles={nodes.map((n) => ({ ...asRole, name: n.role, parent: n.parent }))} onCancel={() => setOpen(null)}
          onSave={(c) => {
            pickLevel(c.level);
            form.set({ rules: c.rules });
            setOpen(null);
          }} />
      )}
      {open === "secrets" && <SecretsSheet role={role} onAllow={() => form.set({ secrets: true })} onClose={() => setOpen(null)} />}
      {installing && <InstallSheet agent={installing} start="install" status={setup.status} onClose={() => setInstalling(null)} />}
      {leaving && (
        <Sheet title={<>Discard your changes to <code>{role}</code>?</>} onClose={stay} actions={<>
          <Key onClick={() => { onClose(); next.current?.(); }}>Discard</Key>
          <Key kind="primary" onClick={stay}>Keep editing</Key>
        </>}>
          <p>{unsaved(changes)}</p>
        </Sheet>
      )}
    </div>
  );
}
