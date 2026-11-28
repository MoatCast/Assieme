import { useEffect, useState } from "react";
import { assignMusicians } from "./band";
import {
  bringOverFind, bringOverImport, bringOverWorkspaces, herdrImport, pickFolder, pickScript,
  type AgentKind, type BringOverFound, type BringOverProject, type BringOverWorkspaces, type RoleDraft, type ScriptKind, type TeamDraft,
} from "./bridge";
import Musician from "./Musician";
import type { Instrument } from "./musicians.gen";
import SetupStage from "./SetupStage";
import { SetupPage } from "./TaskStep";
import { Key } from "./ui";
import "./BringOver.css";

const message = (e: unknown) => (e instanceof Error ? e.message : String(e));
export const TOOL_NAMES: Record<string, string> = {
  conductor: "Conductor", "vibe-kanban": "Vibe Kanban", "claude-squad": "Claude Squad", herdr: "herdr",
};
/** Each tool's heading, in the order the page lists them (Paper 3). */
export const GROUPS: [string[], string][] = [
  [["conductor"], "From Conductor"], [["vibe-kanban"], "From Vibe Kanban"], [["claude-squad", "herdr"], "From Claude Squad and herdr"],
  [["other"], "Other agent work found in its copies and agent history"],
];
const groupName = (tools: string[], present: string[]) =>
  tools.length > 1 && present.length === 1 ? `From ${TOOL_NAMES[present[0]]}` : GROUPS.find(([t]) => t === tools)![1];
const agents = (n: number) => `${n} agent${n === 1 ? "" : "s"}`;
const SPRITES: Instrument[] = ["violin", "reviewer", "cello"];
const guessKind = (name: string) => /^(planner|builder|reviewer|tester)/.exec(name)?.[1] ?? null;

type Picking = { id: string; w: BringOverWorkspaces; ticked: string[]; allow: ScriptKind[] };
type FromHerdr = { draft: TeamDraft; kept: string[]; list: boolean };

/** Bring your team over (Paper 3), then what each part becomes (6 for workspaces, 6b for a herdr team), then Team and
 *  start filled in. Nothing is started, and the other tool's files stay as they are. */
export default function BringOver({ onClose, onImported }: { onClose: () => void; onImported: (draft: TeamDraft) => void }) {
  const [found, setFound] = useState<BringOverFound | null>(null);
  const [picking, setPicking] = useState<Picking | null>(null);
  const [herdr, setHerdr] = useState<FromHerdr | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState("");

  const look = (folder?: string) => {
    setError("");
    bringOverFind(folder).then(setFound, (e) => {
      setFound({ projects: [], unreadable: [], problems: [], looked_for: [] });
      setError(message(e));
    });
  };
  useEffect(() => look(), []);
  const run = async (key: string, work: () => Promise<void>) => {
    setBusy(key);
    setError("");
    try {
      await work();
    } catch (e) {
      setError(message(e));
    } finally {
      setBusy("");
    }
  };
  const open = (p: BringOverProject) => run(p.id, async () => {
    if (p.tool === "herdr") {
      const d = await herdrImport(p.id.slice("herdr:".length));
      return setHerdr({ draft: d, kept: d.roles.map((r) => r.name), list: false });
    }
    const w = await bringOverWorkspaces(p.id);
    setPicking({ id: p.id, w, ticked: w.rows.filter((r) => r.ticked).map((r) => r.name), allow: w.scripts.filter((s) => s.which !== "run").map((s) => s.which) });
  });
  const folder = () => run("folder", async () => {
    const path = await pickFolder().catch(() => null);
    if (path) look(path);
  });
  const script = () => run("script", async () => {
    const path = await pickScript().catch(() => null);
    if (path) onImported(await herdrImport(`script:${path}`));
  });
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || e.defaultPrevented || document.querySelector("[aria-modal='true']") || busy) return;
      if (picking) setPicking(null); else if (herdr) setHerdr(null); else onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [picking, herdr, busy, onClose]);

  if (picking) return <Workspaces p={picking} busy={busy} error={error} onChange={setPicking} onBack={() => setPicking(null)} onCancel={onClose}
    onContinue={() => run("bring", async () => {
      const ticked = picking.w.rows.map((r) => r.name).filter((n) => picking.ticked.includes(n)); // the page's order
      onImported({ ...(await bringOverImport(picking.id, ticked)), allow_scripts: picking.allow });
    })} />;
  if (herdr) return <Herdr h={herdr} onChange={setHerdr} onBack={() => setHerdr(null)} onCancel={onClose}
    onContinue={() => onImported({ ...herdr.draft, roles: herdr.draft.roles.filter((r) => herdr.kept.includes(r.name)) })} />;

  const projects = found?.projects ?? [];
  const notices = [...(found?.problems ?? []), ...(found?.unreadable ?? []).map((r) => `Couldn’t read ${r}.`)];
  const link = (label: string, onClick: () => void) => <button type="button" className="inline-action" disabled={!!busy} onClick={onClick}>{label}</button>;
  return (
    <SetupPage stage={<SetupStage scene={{ at: "bring", found: [] }} />} onBack={onClose} onCancel={onClose}
      footer={<span className="setup-foot-note">{link("Choose a project folder", folder)} or {link("a launch script", script)} if yours isn’t listed</span>}>
      <div className="setup-body bring">
        <div className="setup-head">
          <h1>Bring your team over</h1>
          <p>{found && !projects.length
            ? `No agent work from other tools on this Mac. Assieme looks for ${(found.looked_for.length ? found.looked_for : ["Conductor", "Vibe Kanban", "Claude Squad", "herdr"]).join(", ").replace(/, ([^,]*)$/, " and $1")}, and for any project with agent branches and history.`
            : "Assieme looked for teams in other tools on this Mac. The other tool’s files stay as they are."}</p>
        </div>
        <div className="bring-list">
          <button type="button" className="bring-new" onClick={onClose}><span>A new team</span><span className="mute">›</span></button>
          {notices.map((n) => <p className="bring-notice" role="status" key={n}>{n}</p>)}
          {found === null && <p className="bring-notice" role="status">Looking for agent work…</p>}
          {GROUPS.map(([tools]) => {
            const its = projects.filter((p) => tools.includes(p.tool));
            if (!its.length) return null;
            return (
              <div key={tools.join()} role="group" aria-label={groupName(tools, [...new Set(its.map((p) => p.tool))])}>
                <div className="bring-section">{groupName(tools, [...new Set(its.map((p) => p.tool))])}</div>
                {its.map((p) => (
                  <div className="bring-source" key={p.id}>
                    <span className="bring-sprites">
                      {SPRITES.slice(0, Math.min(p.count, p.count > 3 ? 2 : 3)).map((s, i) => <Musician key={i} instrument={s} state="idle" role={p.label} scale={1} noDot />)}
                      {p.count > 3 && <span className="bring-more">{`+${p.count - 2}`}</span>}
                    </span>
                    <span className="bring-text">
                      <span><code>{p.label}</code>{`: ${p.summary.replace(/ · /g, ", ")}`}</span>
                      {p.running && <span className="bring-running">{p.running}</span>}
                    </span>
                    <button type="button" className="bring-go" disabled={!!busy} onClick={() => void open(p)}>
                      {busy === p.id ? "Reading…" : "Bring over ›"}
                    </button>
                  </div>
                ))}
              </div>
            );
          })}
        </div>
        {error && <p className="row-error" role="alert">{error}</p>}
      </div>
    </SetupPage>
  );
}

function Box({ on, onChange, label, kind = "agent" }: { on: boolean; onChange: () => void; label: string; kind?: "agent" | "key" }) {
  return <input type="checkbox" className={`bring-box ${kind}`} checked={on} onChange={onChange} aria-label={label} />;
}

/** What it becomes (Paper 6): each workspace kept becomes an agent; the tool's scripts, each its own choice. */
function Workspaces({ p, busy, error, onChange, onBack, onCancel, onContinue }: {
  p: Picking; busy: string; error: string; onChange: (p: Picking) => void; onBack: () => void; onCancel: () => void; onContinue: () => void;
}) {
  const { w } = p;
  const n = p.ticked.length;
  let k = 0;
  const toggle = (name: string) => onChange({ ...p, ticked: p.ticked.includes(name) ? p.ticked.filter((x) => x !== name) : [...p.ticked, name] });
  const allow = (which: ScriptKind) => onChange({ ...p, allow: p.allow.includes(which) ? p.allow.filter((x) => x !== which) : [...p.allow, which] });
  const file = w.tool === "Conductor" ? "conductor.json" : w.tool;
  return (
    <SetupPage stage={<SetupStage scene={{ at: "becomes", chairs: n }} />} onBack={onBack} onCancel={onCancel}
      footer={<>
        <span className="setup-foot-note">{`Agents start from the Team and start page. ${w.tool}’s files stay as they are. You can undo the import from Activity.`}</span>
        <Key kind="primary" disabled={!n || !!busy} onClick={onContinue}>{busy === "bring" ? "Bringing over…" : `Continue with ${agents(n)}`}</Key>
      </>}>
      <div className="setup-body becomes">
        <div className="setup-head">
          <h1>Bring over <code>{w.label}</code></h1>
          <p>{`Found ${w.rows.length} workspace${w.rows.length === 1 ? "" : "s"} in ${w.tool}. Each workspace you keep becomes an agent that keeps working where it already is. No files are copied, and agents keep their memory where the coding agent allows it.`}</p>
        </div>
        <div className="becomes-list">
          {w.rows.map((r) => {
            const on = p.ticked.includes(r.name);
            if (on) k += 1;
            const [role, ...rest] = r.becomes.replace(/^Becomes /, "").split(" · ");
            return (
              <label className={`becomes-row${on ? "" : " out"}`} key={r.name}>
                <Box on={on} onChange={() => toggle(r.name)} label={r.name} />
                {on && <Musician instrument={SPRITES[(k - 1) % 2]} state="idle" role={r.name} scale={1} noDot />}
                <span className="becomes-text">
                  <b>{on ? <><code>{r.name}</code> becomes <code>{role.replace(/builder-\d+/, `builder-${k}`)}</code></> : <><code>{r.name}</code> left out</>}</b>
                  <span>{on ? rest.join(": ") : r.note.replace(/^Left out: /, "") || "Tick it to bring it anyway."}</span>
                </span>
              </label>
            );
          })}
        </div>
        <div className="becomes-block">
          <b>What doesn’t carry over</b>
          <span>{`${agents(n)} will start with safe permissions. Each edits its own copy and you merge changes. Environment variables don’t carry over.`}</span>
        </div>
        {w.scripts.length > 0 && (
          <div className="becomes-scripts">
            <span className="becomes-caption">Scripts from <code>{file}</code></span>
            {w.scripts.map((s) => s.which === "run" ? (
              <span className="becomes-script note" key={s.which}>Preview: <code>{s.line}</code>, set as the preview command</span>
            ) : (
              <label className="becomes-script" key={s.which}>
                <Box kind="key" on={p.allow.includes(s.which)} onChange={() => allow(s.which)} label={s.line} />
                <span>Run <code>{s.line}</code>{s.which === "setup" ? " in each new agent’s copy" : " before a copy is archived"}</span>
              </label>
            ))}
          </div>
        )}
        {error && <p className="row-error" role="alert">{error}</p>}
      </div>
    </SetupPage>
  );
}

/** What it becomes from herdr (Paper 6b): the lead first, the others kept together or chosen one by one. */
function Herdr({ h, onChange, onBack, onCancel, onContinue }: {
  h: FromHerdr; onChange: (h: FromHerdr) => void; onBack: () => void; onCancel: () => void; onContinue: () => void;
}) {
  const { draft: d } = h;
  const [lead, ...rest] = d.roles;
  const seats = assignMusicians(d.roles.map((r) => ({ name: r.name, kind: r.kind ?? guessKind(r.name) })));
  const n = h.kept.length;
  const toggle = (name: string) => onChange({ ...h, kept: h.kept.includes(name) ? h.kept.filter((x) => x !== name) : [...h.kept, name] });
  const restKept = rest.filter((r) => h.kept.includes(r.name)).length;
  const kinds = [...new Set(d.roles.map((r) => r.agent))] as AgentKind[];
  const row = (r: RoleDraft, i: number) => (
    <label className="becomes-row" key={r.name}>
      <Box on={h.kept.includes(r.name)} onChange={() => toggle(r.name)} label={r.name} />
      <Musician instrument={seats[i].musician} state="idle" role={r.name} scale={1} noDot />
      <span className="becomes-text"><b><code>{r.name}</code></b><span>{r.job}</span></span>
    </label>
  );
  return (
    <SetupPage stage={<SetupStage scene={{ at: "becomes", chairs: n, waiting: d.running ? kinds : [] }} />} onBack={onBack} onCancel={onCancel}
      footer={<>
        <span className="setup-foot-note">Agents start from the Team and start page. herdr’s files stay as they are. You can undo the import from Activity.</span>
        <Key kind="primary" disabled={!n} onClick={onContinue}>{`Continue with ${agents(n)}`}</Key>
      </>}>
      <div className="setup-body becomes">
        <div className="setup-head">
          <h1>Bring over <code>{d.label ?? d.project.split("/").pop()}</code> from herdr</h1>
          <p>{`herdr ran ${agents(d.roles.length)} here. Each one kept becomes an agent in its own copy.${d.task ? ` The task comes from ${lead?.name ?? "the lead"}’s first message: “${d.task}”.` : ""} You can change it on Team and start.`}</p>
        </div>
        {d.running && <p className="warn-note" role="alert">{`${d.running} is still running in herdr. Stop it there before you start this team, or two teams will work on the same project.`}</p>}
        <div className="becomes-list">
          {lead && row(lead, 0)}
          {rest.length > 0 && !h.list && (
            <div className="becomes-row group">
              <Box on={restKept === rest.length} label={`${rest.length} agents`}
                onChange={() => onChange({ ...h, kept: restKept === rest.length ? h.kept.filter((x) => !rest.some((r) => r.name === x)) : [...new Set([...h.kept, ...rest.map((r) => r.name)])] })} />
              <span className="becomes-text"><b>{`${agents(rest.length)} keep their names`}</b>
                <button type="button" className="inline-action soft" onClick={() => onChange({ ...h, list: true })}>{`Show all ${rest.length} ›`}</button></span>
              <span className="becomes-strip">{rest.map((r, i) => <Musician key={r.name} instrument={seats[i + 1].musician} state="idle" role={r.name} scale={1} noDot />)}</span>
            </div>
          )}
          {rest.length > 0 && h.list && (<>
            <div className="becomes-row head"><span className="becomes-text"><b>Choose which agents to keep</b>
              <button type="button" className="inline-action soft" onClick={() => onChange({ ...h, list: false })}>Hide list</button></span></div>
            <div className="becomes-nested">{rest.map((r, i) => row(r, i + 1))}</div>
          </>)}
        </div>
        <div className="becomes-block">
          <b>What doesn’t carry over</b>
          <span>{`${agents(n)} will start with safe permissions. Environment variables and per-agent settings from herdr don’t carry over.`}</span>
          {(d.notes ?? []).map((note) => <span key={note.text}>{note.agents.length ? `${note.text} (${note.agents.join(", ")})` : note.text}</span>)}
        </div>
      </div>
    </SetupPage>
  );
}
