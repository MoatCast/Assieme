import { useCallback, useEffect, useRef, useState } from "react";
import { agentDetail, agentSetRole, agentTools, improveBrief, onWindowClose, setupStatus, teamMap, teamPresets, windowDestroy, type AgentDetail as Detail,
  type AgentKind, type AgentTools, type Level, type Lines, type MapNode, type RoleChange, type RoleDraft, type SetupStatus,
  type ToolChoice } from "./bridge";
import { linesLine, sameLines } from "./agentLines";
import AgentKindPicker from "./AgentKindPicker";
import { AGENT_KINDS, kindName } from "./kinds";
import { guessKind } from "./BriefEditor";
import InstallSheet from "./InstallSheet";
import Instructions, { useRulesLines, writtenFor } from "./Instructions";
import PermissionsEditor, { levelOf, NO_BRANCH, offered, SecretsSheet } from "./PermissionsEditor";
import ToolPicker, { toolLabel, toolSummary } from "./ToolPicker";
import { forgetBand, useBand } from "./band";
import Musician from "./Musician";
import { useMusicianMode } from "./musicianMode";
import { useSetupStatus } from "./useSetupStatus";
import { Dropdown, DropdownLabel, Key, MenuButton, MenuHeading, MenuItem, MenuNote, Sheet, SidePanel, StatusMark, TextAction } from "./ui";
import type { Instrument } from "./instruments";
import { errorText } from "./format";
import { useKept } from "./useKept";
import { usePoll } from "./usePoll";
import "./AgentDetail.css";

/** "Ran pytest, failed" with the program in the mono face, as on Paper. */
function Recent({ text }: { text: string }) {
  // "Ran the tests: 708 passed" and "Committed" are plain; "Ran git 4 times" sets only `git` in code
  const m = /^((?:Ran|Not allowed to run)(?! the tests\b)|Edited|Not allowed to edit|Took a note from) (.+?)((?:, failed)?(?: \d+ times)?)$/.exec(text);
  if (!m) return <>{text}</>;
  return <>{m[1]} <code>{m[2]}</code>{m[3]}</>;
}

export { Recent };

type Presets = Awaited<ReturnType<typeof teamPresets>>;

const EFFORT: Record<string, string> = { low: "Low", medium: "Medium", high: "High", xhigh: "Extra high", max: "Max", ultra: "Ultra" };
const LEVELS: { value: string; label: string }[] = [{ value: "read-only", label: "Read only" }, { value: "safe", label: "Safe" },
  { value: "trusted", label: "Trusted" }, { value: "full", label: "Full control" }];
// Paper's order first; the four it doesn't draw come last
const PLAYS: [Instrument, string][] = [["piano", "Piano"], ["violin", "Violin"], ["cello", "Cello"], ["bass", "Bass"],
  ["timpani", "Timpani"], ["flute", "Flute"], ["trumpet", "Trumpet"], ["clarinet", "Clarinet"], ["reviewer", "Score"],
  ["harp", "Harp"], ["horn", "French horn"], ["tuba", "Tuba"]];

/** "2 of 3 on. You turned off gsap-timeline and 6 more." */
function toolsLine(t: AgentTools, v: ToolChoice) {
  const off = t.items.filter((i) => !i.locked && v.tools_off.includes(i.id)).map((i) => (i.id === "skill:*" ? "all skills" : toolLabel(i)));
  const more = off.length > 1 ? ` and ${off.length - 1} more` : "";
  return `${toolSummary(t.items, v)} on.${off.length ? ` You turned off ${off[0]}${more}.` : ""}`;
}

/** What the question about unsaved changes says the draft holds: "You changed its model and tools and haven’t saved them." */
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
const sameIds = (a: string[], b: string[]) => a.length === b.length && a.every((x) => b.includes(x));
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
  const [draft, setDraft] = useState<RoleChange>({}); // only what differs; a poll never touches it
  const [tools, setTools] = useState<AgentTools | null>(null);
  const [presets, setPresets] = useState<Presets | null>(null);
  const [agents, setAgents] = useState<SetupStatus["agents"] | null>(null);
  const [nodes, setNodes] = useState<MapNode[]>([]);
  const [open, setOpen] = useState<"brief" | "rules" | "tools" | "secrets" | null>(null);
  const [improving, setImproving] = useState(false);
  const [before, setBefore] = useState<string | null>(null); // the text "Improve with …" replaced, for Undo
  const [installing, setInstalling] = useState<AgentKind | null>(null);
  const [choosing, setChoosing] = useState(false);
  const [pointed, setPointed] = useState<Instrument | null>(null);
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
  const agent: AgentKind = draft.agent ?? savedAgent ?? "claude";
  const other = !!draft.agent && draft.agent !== savedAgent;
  const base = draft.agent ? { model: null, effort: null } : { model: d?.model ?? null, effort: d?.effort ?? null };
  const model = draft.model !== undefined ? draft.model : base.model;
  const effort = draft.effort !== undefined ? draft.effort : base.effort;
  const level = draft.level ?? d?.level ?? null;
  const secrets = draft.secrets ?? d?.secrets ?? false;
  const rules = draft.rules ?? d?.rules ?? [];
  const brief = draft.brief ?? d?.brief ?? "";
  const dirty = Object.keys(draft).length > 0;

  const set = <K extends keyof RoleChange>(key: K, value: RoleChange[K], same: boolean) => setDraft((was) => {
    const next = { ...was };
    if (same) delete next[key];
    else next[key] = value;
    return next;
  });
  const pickLevel = (to: string) => {
    set("level", to, to === d?.level);
    if (to !== "full") set("secrets", false, !d?.secrets);
  };
  // another coding agent has its own models and tools, so what was picked for the last one goes
  const pickAgent = (k: AgentKind) => {
    if (k === agent) return;
    setDraft(({ agent: _a, model: _m, effort: _e, tools_off: _o, tools_new: _n, ...rest }) => (k === savedAgent ? rest : { ...rest, agent: k }));
  };
  const pickModel = (m: string | null) => {
    if (m === model) return;
    set("model", m, m === base.model);
    // the effort stays when the new model offers it; one dropped for a model that lacks it returns with the saved model
    const offered = cli?.models.find((x) => x.id === m)?.efforts ?? cli?.efforts ?? [];
    const next = effort && !offered.includes(effort) ? null : effort ?? (m === base.model ? base.effort : null);
    set("effort", next, next === base.effort);
  };

  const status = setup.status?.agents ?? agents;
  const installed = status
    ? Object.fromEntries(AGENT_KINDS.map((k) => [k.id, !!status[k.id]?.installed])) as Record<AgentKind, boolean>
    : { [agent]: true };
  const asker = status && !status.claude?.installed && status.codex?.installed ? "Codex" : "Claude Code";
  const cli = presets?.models?.[agent];
  const chosen = cli?.models.find((m) => m.id === model);
  const efforts = chosen?.efforts ?? cli?.efforts ?? [];
  const codingAgent = [kindName(agent), chosen?.label ?? model, effort && (EFFORT[effort] ?? effort)].filter(Boolean).join(", ");
  const toolsValue: ToolChoice | null = tools && {
    tools_off: draft.tools_off ?? tools.value.tools_off, tools_new: draft.tools_new ?? tools.value.tools_new,
  };

  const asRole: RoleDraft = {
    name: role, agent, job: d?.job ?? "",
    checkout: d?.checkout ?? "branch", // an older brain doesn’t say: today’s three levels
    parent: nodes.find((n) => n.role === role)?.parent ?? null, brief, level: level as Level | null, secrets, rules, owns: d?.owns,
  };

  const lines: Lines | null = draft.lines !== undefined ? draft.lines : d?.lines ?? null;
  // Assieme's lines follow the level and the coding agent, also while they are only in the draft.
  const asked = useRulesLines(d?.brief === undefined ? null : { team, role, change: {
    ...(draft.level !== undefined && { level: draft.level }), ...(draft.secrets !== undefined && { secrets: draft.secrets }), ...(draft.agent && { agent: draft.agent }) } });
  const setBrief = (text: string) => set("brief", text, text === (d?.brief ?? ""));
  /** What was typed counts to the letter while the panel is open; spaces and empty lines alone are no change once it closes. */
  const closeInstructions = () => {
    setDraft((was) => {
      const next = { ...was };
      if (next.brief?.trim() === (d?.brief ?? "").trim()) delete next.brief;
      if (sameLines(next.lines, d?.lines)) delete next.lines;
      return next;
    });
    setOpen(null);
  };
  const improve = async () => {
    setImproving(true);
    setError("");
    try {
      const better = (await improveBrief(d?.project ?? "", asRole)).brief;
      setBefore(brief);
      setBrief(better);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setImproving(false);
    }
  };

  const save = async () => {
    if (sending.current) return; // a double click sends one call
    if (!dirty) return onClose();
    sending.current = true;
    setSaving(true);
    setError("");
    try {
      await agentSetRole(team, role, draft);
      if (draft.musician) forgetBand(team);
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
    if (!dirty) return;
    const mine = unsavedAt = { team, role, ask };
    const off = alone ? onWindowClose(() => ask(() => void windowDestroy())) : null;
    return () => {
      if (unsavedAt === mine) unsavedAt = null;
      void off?.then((f) => f());
    };
  }, [dirty, team, role, alone, ask]);

  /** Keep editing: a Save later on goes nowhere either. */
  const stay = () => { next.current = null; setLeaving(false); };
  /** Cancel, × and Escape all leave through here. */
  const leave = () => {
    if (sending.current) return; // while Save is on its way the panel stays, so a refusal is seen
    next.current = null;
    if (dirty) setLeaving(true);
    else onClose();
  };

  const playing = seat && mode !== "off" ? ((draft.musician as Instrument | undefined) ?? seat.musician) : null;
  const nameOf = (m: Instrument) => PLAYS.find(([x]) => x === m)?.[1] ?? m;
  const taken = new Set(Object.entries(band).filter(([r]) => r !== role).map(([, s]) => s.musician));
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
      <SidePanel title={<span className="mono">{role}</span>} subtitle={d ? [kindName(d.cli), d.job].filter(Boolean).join(": ") : undefined}
        icon={d && playing ? <Musician instrument={playing} state={d.state} role={role} noDot /> : undefined}
        changed={dirty} onClose={leave}
        footer={(d ? !saved : !error) ? undefined : <>
          {error
            ? <p className="ad-note failed" role="alert"><StatusMark state="failed" inLine /> {error}</p>
            : <p className="ad-note">{note}</p>}
          <TextAction size="sm" onClick={leave}>Cancel</TextAction>
          {d && <Key kind="primary" disabled={saving || improving} onClick={() => void save()}>Save</Key>}
        </>}>
        {!d && !error && <p className="ad-note" role="status">Loading…</p>}
        {d && (
          <div className="ad">
            {saved && (
              <section>
                <div className="ad-head"><h3>Instructions</h3><TextAction size="sm" align="end" disabled={improving} onClick={() => setOpen("brief")}>Edit…</TextAction></div>
                <p className="ad-brief">{brief}</p>
                {asked.lines?.[role] && <p>{linesLine(asked.lines[role], lines)}</p>}
                <div className="ad-improve">
                  <TextAction size="sm" align="start" disabled={improving} onClick={() => void improve()}>
                    {improving ? `Asking ${asker}…` : `Improve with ${asker === "Codex" ? "Codex" : "Claude"}`}</TextAction>
                  {before !== null && !improving && <TextAction size="sm" onClick={() => { setBrief(before); setBefore(null); }}>Undo</TextAction>}
                </div>
                <div className="ad-row">
                  <span aria-hidden="true">Permissions</span>
                  {d.checkout === "read-only" && !offered("full", asRole, nodes.map((n) => ({ name: n.role, parent: n.parent }))) ? (
                    // the one level it can have, and why; a Dropdown holds no heading or note
                    <div className="ui-dropdown inline">
                      <MenuButton className="ui-dropdown-field" width={312} ariaLabel="Permissions Read only" label={<DropdownLabel>Read only</DropdownLabel>}>
                        <MenuHeading>What <code>{role}</code> may do</MenuHeading>
                        <MenuItem checked>Read only</MenuItem>
                        {presets?.permissions && <MenuItem checked={false} onSelect={() => setOpen("rules")}>Your own rules…</MenuItem>}
                        <MenuNote>{NO_BRANCH}</MenuNote>
                      </MenuButton>
                    </div>
                  ) : (
                    <Dropdown size="inline" label="Permissions" value={d.checkout === "read-only" ? levelOf(asRole) : level ?? ""}
                      options={[...LEVELS.filter((l) => d.checkout !== "read-only" || ["read-only", "full"].includes(l.value)),
                        ...(presets?.permissions ? [{ value: "own", label: "Your own rules…" }] : []),
                        ...(level === "full" ? [{ value: "secrets", label: secrets ? "Close folders with passwords and keys" : "Allow folders with passwords and keys…" }] : [])]}
                      onChange={(v) => (v === "own" ? setOpen("rules") : v !== "secrets" ? pickLevel(v)
                        : secrets ? set("secrets", false, !d.secrets) : setOpen("secrets"))} />
                  )}
                </div>
                <div className="ad-row">
                  <span aria-hidden="true">Coding agent</span>
                  <AgentKindPicker value={agent} installed={installed} label={codingAgent}
                    onChange={pickAgent} onInstall={setInstalling}>
                    {cli && (
                      <>
                        <MenuHeading>{kindName(agent)} settings</MenuHeading>
                        <MenuItem keepOpen hint={chosen?.label ?? model ?? "Default"} submenu={<>
                          <MenuItem checked={!model} onSelect={() => pickModel(null)}>Default</MenuItem>
                          {cli.models.map((m) => <MenuItem key={m.id} checked={m.id === model} onSelect={() => pickModel(m.id)}>{m.label}</MenuItem>)}
                        </>}>Model</MenuItem>
                        {efforts.length > 0 && (
                          <MenuItem keepOpen hint={effort ? EFFORT[effort] ?? effort : "Default"} submenu={<>
                            <MenuItem checked={!effort} onSelect={() => set("effort", null, base.effort === null)}>Default</MenuItem>
                            {efforts.map((e) => (
                              <MenuItem key={e} checked={e === effort} onSelect={() => set("effort", e, e === base.effort)}>{EFFORT[e] ?? e}</MenuItem>
                            ))}
                          </>}>Effort</MenuItem>
                        )}
                      </>
                    )}
                  </AgentKindPicker>
                </div>
                {other && <p><code>{role}</code> starts a new conversation with {kindName(agent)}. Its copy and changes stay.</p>}
              </section>
            )}

            {saved && !other && tools && toolsValue && (toolSummary(tools.items, toolsValue) ? (
              <section>
                <div className="ad-head"><h3>Tools</h3><TextAction size="sm" align="end" onClick={() => setOpen("tools")}>Change…</TextAction></div>
                <p>{toolsLine(tools, toolsValue)}</p>
              </section>
            ) : tools.notices.length > 0 && (
              <section><h3>Tools</h3>{tools.notices.map((n) => <p key={n}>{n}</p>)}</section>
            ))}

            {d.memory && (
              <section>
                <div className="ad-head">
                  <h3>Memory</h3><span className={d.memory.amber ? "ad-full amber" : "ad-full"}>{d.memory.pct}% full</span>
                </div>
                <div className={d.memory.amber ? "ad-bar amber" : "ad-bar"} aria-hidden="true"><span style={{ width: `${d.memory.pct}%` }} /></div>
                {d.memory.amber && (
                  <p>Once it’s done, Assieme can have it sum up its conversation so far to make room. Small details can be lost.</p>
                )}
              </section>
            )}

            <section>
              <h3>Who messages it</h3>
              {d.wakers.length > 0 && (
                <ul className="ad-wakers">
                  {d.wakers.map((w) => (
                    <li key={w.role}><code>{w.role}</code> {w.count} {w.count === 1 ? "time" : "times"}</li>
                  ))}
                </ul>
              )}
              <p>
                {d.wakers.length > 0 ? "All in the last hour." : "No agent messaged it in the last hour."}
                {d.empty_wakes > 0 && ` ${idle(d.empty_wakes)}`}
              </p>
            </section>

            {saved && playing && (
              <section>
                <div className="ad-head">
                  {choosing ? <h3 className="ad-choose">Choose an instrument</h3>
                    : <p className="ad-playing"><span>Instrument:</span> {nameOf(playing)}</p>}
                  <TextAction size="sm" align="end" onClick={() => setChoosing(!choosing)}>{choosing ? "Hide" : "Change…"}</TextAction>
                </div>
                {choosing && (
                  <>
                    <div className="ad-strip" role="group" aria-label="Instrument">
                      {PLAYS.map(([m, label]) => (
                        <button key={m} type="button" aria-label={label} aria-pressed={playing === m} className={taken.has(m) ? "taken" : undefined}
                          onClick={() => set("musician", m, m === seat.musician)}
                          onMouseEnter={() => setPointed(m)} onMouseLeave={() => setPointed(null)}
                          onFocus={() => setPointed(m)} onBlur={() => setPointed(null)}>
                          <Musician instrument={m} state="idle" role={role} noDot />
                        </button>
                      ))}
                    </div>
                    <p className="ad-names">
                      <span className="on">{nameOf(playing)}</span>
                      {pointed && pointed !== playing && <span>{nameOf(pointed)}</span>}
                    </p>
                  </>
                )}
              </section>
            )}
          </div>
        )}
      </SidePanel>
      {open === "brief" && (
        <Instructions title={<>Instructions for <code>{role}</code></>} subtitle="It reads this text before it starts. Edit, add or delete any line."
          icon={playing ? <Musician instrument={playing} state="idle" role={role} noDot /> : undefined}
          who={writtenFor({ ...asRole, kind: tools?.role_kind ?? guessKind(role) }, nodes.map((n) => ({ name: n.role, parent: n.parent })))}
          brief={brief} onBrief={(text) => { setBefore(null); setBrief(text); }} lines={lines} onLines={(l) => set("lines", l, false)}
          asked={asked} name={role} onClose={closeInstructions} />
      )}
      {open === "rules" && presets?.permissions && (
        <PermissionsEditor role={asRole} project={d?.project ?? ""} table={presets.permissions} asker={asker}
          roles={nodes.map((n) => ({ ...asRole, name: n.role, parent: n.parent }))} onCancel={() => setOpen(null)}
          onSave={(c) => {
            if (c.level !== levelOf(asRole)) pickLevel(c.level);
            set("rules", c.rules, JSON.stringify(c.rules) === JSON.stringify(d?.rules ?? []));
            setOpen(null);
          }} />
      )}
      {open === "secrets" && <SecretsSheet role={role} onAllow={() => set("secrets", true, !!d?.secrets)} onClose={() => setOpen(null)} />}
      {open === "tools" && tools && toolsValue && (
        <ToolPicker items={tools.items} value={toolsValue} suggested={tools.suggested} roleName={role} roleKind={tools.role_kind}
          kindName={kindName(agent)} onClose={() => setOpen(null)}
          onDone={(v) => {
            set("tools_off", v.tools_off, sameIds(v.tools_off, tools.value.tools_off));
            set("tools_new", v.tools_new, v.tools_new === tools.value.tools_new);
            setOpen(null);
          }} />
      )}
      {installing && <InstallSheet agent={installing} start="install" status={setup.status} onClose={() => setInstalling(null)} />}
      {leaving && (
        <Sheet title={<>Discard your changes to <code>{role}</code>?</>} onClose={stay} actions={<>
          <Key onClick={() => { onClose(); next.current?.(); }}>Discard</Key>
          <Key kind="primary" onClick={stay}>Keep editing</Key>
        </>}>
          <p>{unsaved(draft)}</p>
        </Sheet>
      )}
    </div>
  );
}
