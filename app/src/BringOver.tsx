import { useEffect, useRef, useState, type ReactNode } from "react";
import { assignMusicians } from "./band";
import {
  bringOverFind, bringOverImport, bringOverWorkspaces, herdrFind, herdrImport, pickFolder, pickScript, type BringOverFound, type BringOverProject, type BringOverWorkspaces, type RoleDraft, type ScriptKind, type TeamDraft,
} from "./bridge";
import { agentLabel } from "./EditAgents";
import Musician from "./Musician";
import type { Instrument } from "./instruments";
import { USABLE } from "./SetupPage";
import SetupStage from "./SetupStage";
import { SetupPage } from "./TaskStep";
import { Checkbox, InlineNote, Key, MenuButton, MenuItem, StatusMark, TextAction, Tooltip, withCode } from "./ui";
import { code, keptWhen, removeRole } from "./newTeamSteps";
import "./BringOver.css";
import { agentsCount, andList, errorText, upperFirst } from "./format";

const SPRITES: Instrument[] = ["violin", "reviewer", "cello"];
const guessKind = (name: string) => /^(planner|builder|reviewer|tester)/.exec(name)?.[1] ?? null;

type Picking = { id: string; w: BringOverWorkspaces; ticked: string[]; allow: ScriptKind[] };
type FromHerdr = { draft: TeamDraft; kept: string[]; list: boolean; cleared?: boolean; script?: boolean };

/** Up and Down move between a list's rows (gap 3 A5): `pick` is what each row's tab stop matches. */
const arrows = (pick: string) => (e: React.KeyboardEvent<HTMLElement>) => {
  if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
  const all = [...e.currentTarget.querySelectorAll<HTMLElement>(pick)].filter((x) => x.matches(USABLE));
  const at = all.indexOf(document.activeElement as HTMLElement);
  if (at < 0) return;
  e.preventDefault();
  all[Math.max(0, Math.min(all.length - 1, at + (e.key === "ArrowDown" ? 1 : -1)))]?.focus();
};

/** Bring your team over (Paper 3), then what each part becomes (6 for workspaces, 6b for a herdr team), then Team and
 *  start filled in. Nothing is started, and the other tool's files stay as they are.
 *  `script`: a launch script already chosen on the task page. */
export default function BringOver({ onClose, onImported, script: chosen }: {
  onClose: () => void; onImported: (draft: TeamDraft) => void; script?: string | null;
}) {
  const [found, setFound] = useState<BringOverFound | null>(null);
  const [picking, setPicking] = useState<Picking | null>(null);
  const [herdr, setHerdr] = useState<FromHerdr | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState("");
  const ivory = useRef<HTMLDivElement>(null);

  const shown = useRef<BringOverWorkspaces | null>(null); // the workspaces on the page now
  shown.current = picking?.w ?? null;
  useEffect(() => () => { shown.current = null; }, []);

  const look = (folder?: string) => {
    setError("");
    bringOverFind(folder).then(setFound, (e) => {
      setFound({ projects: [], unreadable: [], problems: [], looked_for: [] });
      setError(errorText(e));
    });
  };
  useEffect(() => look(), []);
  const run = async (key: string, work: () => Promise<void>) => {
    setBusy(key);
    setError("");
    try {
      await work();
    } catch (e) {
      setError(errorText(e));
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
    // a cleanup script stays off until the person has read it (Paper 6)
    setPicking({ id: p.id, w, ticked: w.rows.filter((r) => r.ticked).map((r) => r.name),
      allow: w.scripts.filter((s) => s.ticked !== false).map((s) => s.which) });
  });
  const folder = () => run("folder", async () => {
    const path = await pickFolder().catch(() => null);
    if (path) look(path);
  });
  const script = (given?: string) => run("script", async () => {
    const path = given ?? await pickScript().catch(() => null);
    if (!path) return;
    const d = await herdrImport(`script:${path}`);
    setHerdr({ draft: d, kept: d.roles.map((r) => r.name), list: false, script: true });
  });
  useEffect(() => { if (chosen) void script(chosen); }, [chosen]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || e.defaultPrevented || document.querySelector("[aria-modal='true']") || busy) return;
      if (picking) setPicking(null); else if (herdr) setHerdr(null); else onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [picking, herdr, busy, onClose]);

  // one list, in the order the service sends it; copies of no known tool come last
  const projects = [...(found?.projects ?? [])].sort((a, b) => Number(a.tool === "other") - Number(b.tool === "other"));
  // Paper 3: the project used most recently is recommended, with the page's ivory key
  const used = (p: BringOverProject) => (p.last_used ? Date.parse(p.last_used) : 0);
  const best = projects.reduce<BringOverProject | null>((a, p) => (used(p) > (a ? used(a) : 0) ? p : a), null);
  useEffect(() => { if (!picking && !herdr) ivory.current?.querySelector<HTMLElement>(`.ui-key-primary${USABLE}`)?.focus(); }, [best?.id, picking, herdr]);

  if (picking) return <Workspaces p={picking} busy={busy} error={error} onChange={setPicking} onBack={() => setPicking(null)} onCancel={onClose}
    onContinue={() => run("bring", async () => {
      const ticked = picking.w.rows.map((r) => r.name).filter((n) => picking.ticked.includes(n)); // the page's order
      const draft = await bringOverImport(picking.id, ticked);
      // the service saves the preview command from `scripts.run`, so an unticked one is left out there
      const { run: preview, ...others } = draft.scripts ?? {};
      const scripts = preview && !picking.allow.includes("run") ? others : draft.scripts;
      if (shown.current === picking.w) onImported({ ...draft, scripts, allow_scripts: picking.allow.filter((x) => x !== "run") }); // else Back or Cancel was pressed meanwhile
    })} />;
  if (herdr) return <Herdr h={herdr} busy={busy} error={error} onChange={setHerdr} onBack={() => setHerdr(null)} onCancel={onClose}
    onCheck={() => run("check", async () => {
      const still = (await herdrFind()).teams.some((t) => t.running && (t.label === herdr.draft.running || t.label === herdr.draft.label));
      // as it is now: agents may have been unticked, or Back pressed, since the check began
      if (!still) setHerdr((now) => now && { ...now, draft: { ...now.draft, running: null }, cleared: true });
    })}
    onContinue={() => onImported({ ...herdr.draft, roles: herdr.draft.roles.filter((r) => !herdr.kept.includes(r.name))
      .reduce((left, out) => removeRole(left, left.findIndex((r) => r.name === out.name)).roles, herdr.draft.roles) })} />;

  const notices = [...(found?.problems ?? []), ...(found?.unreadable ?? []).map((r) => `Couldn’t read ${r}.`)];
  const row = (p: BringOverProject) => {
    const key = <Key kind={p === best ? "primary" : "secondary"} size="sm" className="bring-go" disabled={!!busy} onClick={() => void open(p)}>
      {busy === p.id ? "Reading…" : "Bring over"}</Key>;
    const text = (
      <span className="bring-text" tabIndex={p.where ? 0 : undefined}>
        <code>{p.label}</code>
        {p.running ? <span className="bring-running"><StatusMark state="needs" inLine />{p.running}</span> : <span>{p.summary}</span>}
      </span>
    );
    return (
      // the whole row brings over; its key is what Up and Down move between
      <div className="bring-source" key={p.id} onClick={(e) => { if (!busy && !(e.target as HTMLElement).closest("button")) void open(p); }}>
        <span className="bring-sprites">
          {SPRITES.slice(0, Math.min(p.count, p.count > 3 ? 2 : 3)).map((s, i) => <Musician key={i} instrument={s} state="idle" role={p.label} noDot />)}
          {p.count > 3 && <span className="bring-more">{`+${p.count - 2}`}</span>}
        </span>
        {p.where ? <Tooltip text={p.where}>{text}</Tooltip> : text}
        {p === best ? <Tooltip text={`Used most recently, ${keptWhen(used(p))}`}>{key}</Tooltip> : key}
      </div>
    );
  };
  return (
    <SetupPage step="task" stage={<SetupStage scene={{ at: "bring" }} />} onBack={onClose} onCancel={onClose}
      footer={<>
        <MenuButton className="ui-text-action bring-other" label="Choose a folder or launch script…" buttonProps={{ disabled: !!busy }}>
          <MenuItem onSelect={() => void folder()}>Choose a folder…</MenuItem>
          <MenuItem onSelect={() => void script()}>Choose a launch script…</MenuItem>
        </MenuButton>
        <Key onClick={onClose}>Start a new team</Key>
      </>}>
      <div className="setup-body bring">
        <div className="setup-head">
          <h1>Bring your team over</h1>
          {found && !projects.length && <p>{`No agent work from other tools on this Mac. Assieme looks for ${(found.looked_for.length ? found.looked_for : ["Conductor", "Vibe Kanban", "Claude Squad", "herdr"]).join(", ").replace(/, ([^,]*)$/, " and $1")}, and for any project with agent branches and history.`}</p>}
        </div>
        {(!found || notices.length > 0 || projects.length > 0) && (
          <div className="bring-list" ref={ivory} onKeyDown={arrows(".bring-go")}>
            {notices.map((n) => <p className="bring-notice" role="status" key={n}>{n}</p>)}
            {found === null && <p className="bring-notice" role="status">Looking for agent work…</p>}
            {projects.map(row)}
          </div>
        )}
        {error && <p className="row-error" role="alert">{error}</p>}
      </div>
    </SetupPage>
  );
}

function Box({ on, mixed, onChange, label, disabled }: { on: boolean; mixed?: boolean; onChange: () => void; label: string; disabled?: boolean }) {
  return <Checkbox checked={on} mixed={mixed} onChange={onChange} disabled={disabled} aria-label={label} />;
}

/** A list of ticks (gap 3 A5): one Tab stop, the box used last; Up and Down move between them, ⌘A ticks every one. */
function TickList({ className, all, children }: { className: string; all: () => void; children: ReactNode }) {
  const list = useRef<HTMLDivElement>(null);
  const last = useRef<Element | null>(null);
  // Set on the boxes themselves: the shared Checkbox takes no tabIndex.
  const stop = () => {
    const boxes = [...list.current!.querySelectorAll<HTMLElement>(`[role='checkbox']${USABLE}`)];
    const at = boxes.find((x) => x === last.current) ?? boxes[0];
    for (const x of boxes) x.tabIndex = x === at ? 0 : -1;
  };
  useEffect(stop);
  return (
    <div ref={list} className={className} onFocus={(e) => { if (e.target.matches("[role='checkbox']")) { last.current = e.target; stop(); } }}
      onKeyDown={(e) => {
        if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "a") { e.preventDefault(); all(); return; }
        arrows("[role='checkbox']")(e);
      }}>{children}</div>
  );
}

/** One of the two blocks under the list: how the agents start, and what stays behind. */
const Block = ({ title, children }: { title: string; children: ReactNode }) => <div className="becomes-block"><b>{title}</b>{children}</div>;
/** "2 agents start at the Safe level: each edits files and runs tests in its own copy" */
const startsSafe = (n: number) => `${agentsCount(n)} ${n === 1 ? "starts at the Safe level: it" : "start at the Safe level: each"} edits files and runs tests in its own copy`;

const WHEN: Record<ScriptKind, string> = { setup: "in each new copy", run: "for the preview", archive: "before a copy is archived" };

/** One script line with its own tick and Show script (Paper 6). */
function Script({ s, on, onChange }: { s: BringOverWorkspaces["scripts"][number]; on: boolean; onChange: () => void }) {
  const [shown, setShown] = useState(false);
  const off = s.which === "archive" && !on;
  const when = <span className="becomes-when" tabIndex={off ? 0 : undefined}>{WHEN[s.which]}</span>;
  return (<>
    <div className="becomes-script">
      <Box on={on} onChange={onChange} label={s.line} />
      <code>{s.line}</code>
      {off ? <Tooltip text="Off until you read it">{when}</Tooltip> : when}
      {!!s.text && <TextAction size="sm" align="end" aria-expanded={shown} onClick={() => setShown(!shown)}>{shown ? "Hide script" : "Show script"}</TextAction>}
    </div>
    {shown && <pre className="becomes-script-text" tabIndex={0} aria-label={`Script ${s.line}`}>{s.text}</pre>}
  </>);
}

/** What the agent a workspace becomes runs as, and what it keeps; none for a coding agent Assieme doesn't know. */
function keeps(r: BringOverWorkspaces["rows"][number]) {
  if (!r.kind) return "";
  const how = r.in_place === false ? "Starts in a fresh copy of its branch."
    : r.resumes === false ? "Starts without its memory, where it already is." : "Keeps its memory and works where it already is.";
  return `${runsAs({ agent: r.kind, model: r.model ?? undefined } as RoleDraft)}. ${how}`;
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
  return (
    <SetupPage step="task" stage={<SetupStage scene={{ at: "becomes", chairs: n }} />} onBack={onBack} onCancel={onCancel}
      footer={<>
        <span className="setup-foot-note">{`Environment variables don’t carry over. ${upperFirst(w.tool)}’s files stay as they are.`}</span>
        <Tooltip text={n ? "Agents start from Team and start. You can undo this from Activity." : "Choose at least one agent"}>
          <Key kind="primary" disabled={!n || !!busy} onClick={onContinue}>{busy === "bring" ? "Bringing over…" : "Continue"}</Key>
        </Tooltip>
      </>}>
      <div className="setup-body becomes">
        <div className="setup-head">
          <h1>Bring over <code>{w.label}</code></h1>
        </div>
        <TickList className="becomes-card" all={() => onChange({ ...p, ticked: w.rows.map((r) => r.name) })}>
          {w.rows.map((r) => {
            const on = p.ticked.includes(r.name);
            if (on) k += 1;
            const names = <span className="becomes-names" tabIndex={on && keeps(r) ? 0 : undefined}>
              {on ? <><code className="was">{r.name}</code>{" "}<span className="arrow" aria-hidden="true">→</span><span className="sr-only">becomes</span>{" "}<code>{`builder-${k}`}</code></>
                : <code className="was">{r.name}</code>}
            </span>;
            return (
              <label className={`becomes-row${on ? " tall" : ""}`} key={r.name}>
                <Box on={on} onChange={() => toggle(r.name)} label={r.name} />
                {on && <Musician instrument={SPRITES[(k - 1) % 2]} state="idle" role={r.name} noDot />}
                {on && keeps(r) ? <Tooltip text={keeps(r)}>{names}</Tooltip> : names}
                <span className="becomes-work">{r.work}</span>
              </label>
            );
          })}
        </TickList>
        {w.scripts.length > 0 && (
          <div className="becomes-card">
            {w.scripts.map((s) => <Script key={s.which} s={s} on={p.allow.includes(s.which)} onChange={() => allow(s.which)} />)}
          </div>
        )}
        {error && <p className="row-error" role="alert">{error}</p>}
      </div>
    </SetupPage>
  );
}

/** "Claude Code, Opus, High": what a herdr agent runs as (Paper 6b). */
const runsAs = (r: RoleDraft) => agentLabel({ ...r, model: r.model && upperFirst(r.model) }, null);

/** What it becomes from herdr (Paper 6b): the lead first, the others kept together or chosen one by one, then those
 *  that can't come. A team still running there can be checked again; Continue stays on. */
function Herdr({ h, busy, error, onChange, onBack, onCancel, onCheck, onContinue }: {
  h: FromHerdr; busy: string; error: string; onChange: (h: FromHerdr) => void; onBack: () => void; onCancel: () => void; onCheck: () => void; onContinue: () => void;
}) {
  const { draft: d } = h;
  const [lead, ...rest] = d.roles;
  const seats = assignMusicians(d.roles.map((r) => ({ name: r.name, kind: r.kind ?? guessKind(r.name) })));
  const kept = d.roles.filter((r) => h.kept.includes(r.name));
  const n = kept.length;
  const toggle = (name: string) => onChange({ ...h, kept: h.kept.includes(name) ? h.kept.filter((x) => x !== name) : [...h.kept, name] });
  const restKept = rest.filter((r) => h.kept.includes(r.name)).length;
  const allRest = () => onChange({ ...h, kept: [...new Set([...h.kept, ...rest.map((r) => r.name)])] });
  const toggleRest = () => onChange({ ...h, kept: restKept === rest.length ? h.kept.filter((x) => !rest.some((r) => r.name === x)) : [...new Set([...h.kept, ...rest.map((r) => r.name)])] });
  const label = d.label ?? d.project.split("/").pop();
  const was = (r: RoleDraft) => d.renamed?.find((x) => x.to === r.name)?.from;
  const kindOf = (r: RoleDraft) => r.kind ?? guessKind(r.name) ?? "custom";
  const readers = kept.filter((r) => r.checkout === "read-only");
  const reviewers = readers.filter((r) => kindOf(r) === "reviewer").length;
  // "The planner and 3 reviewers are read-only; the reviewers stay available for work."
  const reading = () => {
    const who = [...new Set(readers.map((r) => {
      const its = readers.filter((x) => kindOf(x) === kindOf(r)).length;
      return kindOf(r) === "custom" ? code(r.name) : its > 1 ? `${its} ${kindOf(r)}s` : `the ${kindOf(r)}`;
    }))];
    const stay = reviewers === 1 ? "stays available for work" : "stay available for work";
    return `${upperFirst(andList(who))} ${readers.length === 1 ? "is" : "are"} read-only${
      !reviewers ? "" : reviewers === readers.length ? ` and ${stay}` : `; the reviewer${reviewers === 1 ? "" : "s"} ${stay}`}.`;
  };
  const shared = (d.shared ?? []).filter((x) => h.kept.includes(x));
  const player = (r: RoleDraft, i: number) => (
    <span className={`becomes-player${h.kept.includes(r.name) ? "" : " off"}`} key={r.name}><Musician instrument={seats[i].musician} state="idle" role={r.name} noDot /></span>
  );
  const row = (r: RoleDraft, i: number) => (
    <label className="becomes-row" key={r.name}>
      <Box on={h.kept.includes(r.name)} onChange={() => toggle(r.name)} label={r.name} />
      {player(r, i)}
      <span className="becomes-text"><b>{was(r) ? <><code>{was(r)}</code> becomes <code>{r.name}</code></> : <code>{r.name}</code>}</b><span>{runsAs(r)}</span></span>
    </label>
  );
  const line = (r: RoleDraft, i: number) => (
    <label className="becomes-line" key={r.name}>
      <Box on={h.kept.includes(r.name)} onChange={() => toggle(r.name)} label={r.name} />
      <span className="becomes-line-avatar">{player(r, i)}</span>
      <code>{r.name}</code>
      <span className="mute">{upperFirst(kindOf(r))}</span>
    </label>
  );
  return (
    <SetupPage step="task" stage={<SetupStage scene={{ at: "becomes", chairs: n }} />} position="Bring your team over" onBack={onBack} onCancel={onCancel}
      footer={<>
        <span className="setup-foot-note">Agents start from the Team and start page. herdr’s files stay as they are. You can undo the import from Activity.</span>
        <Key kind="primary" disabled={!n} onClick={onContinue}>Continue to Team and start</Key>
      </>}>
      <div className="setup-body becomes">
        <div className="setup-head">
          <h1>Bring over <code>{label}</code> from herdr</h1>
          <p>{`${h.script ? "This script starts" : "herdr ran"} ${agentsCount(d.roles.length + (d.left_out?.length ?? 0))}${h.script ? "" : " here"}. Each one kept becomes an agent in its own copy.`}{d.task && <> The task comes from {lead ? <code>{was(lead) ?? lead.name}</code> : "the lead"}{`’s first message: “${d.task}”.`}</>} You can change it on Team and start.</p>
        </div>
        {d.running && (<>
          <div className="becomes-note" role="alert">
            <InlineNote tone="needs" beside text={`${code(d.running)} is still running in herdr. Stop it there before you start this team, or two teams will work on the same project.`}
              actions={<Key size="sm" disabled={!!busy} onClick={onCheck}>{busy === "check" ? "Checking…" : "Check again"}</Key>} />
          </div>
          {error && <p className="row-error" role="alert">{error}</p>}
        </>)}
        {h.cleared && <div className="becomes-note" role="status"><InlineNote tone="neutral" mark="done" text={`\`${label}\` stopped in herdr. You can start this team.`} /></div>}
        <div className="becomes-card">
        <div className="becomes-list">
          {lead && row(lead, 0)}
          {rest.length > 0 && (
            <div className="becomes-row group">
              <Box on={restKept === rest.length} mixed={restKept > 0 && restKept < rest.length} label={`${rest.length} agents`} onChange={toggleRest} />
              <span className="becomes-text"><b>{`${agentsCount(rest.length)} keep their names`}</b>
                <span className="becomes-choose">
                  {h.list && <span>{`${restKept} of ${rest.length} chosen`}</span>}
                  <TextAction size="sm" align={h.list ? undefined : "start"} aria-expanded={h.list} onClick={() => onChange({ ...h, list: !h.list })}>
                    {h.list ? "Hide list" : `Choose agents (${rest.length})`}</TextAction>
                </span></span>
              {!h.list && <span className="becomes-strip">{rest.map((r, i) => player(r, i + 1))}</span>}
            </div>
          )}
          {rest.length > 0 && h.list && <TickList className="becomes-nested" all={allRest}>{rest.map((r, i) => line(r, i + 1))}</TickList>}
          {(d.left_out ?? []).map((o) => (
            <div className="becomes-row out" key={o.name}>
              <Box on={false} disabled onChange={() => {}} label={o.name} />
              <span className="becomes-text"><b><code>{o.name}</code> left out</b><span>{o.why}</span></span>
            </div>
          ))}
        </div>
        {n > 0 && <Block title="How they start">
          <span>{withCode([
            n > readers.length ? `${startsSafe(n - readers.length)}. You can change the level on Team and start.` : "",
            readers.length ? reading() : "",
            shared.length ? `${andList(shared.map(code))} shared the \`${label}\` folder in herdr, so ${shared.length === 1 ? "it" : "each"} gets a fresh copy${n > shared.length ? "; the other agents keep their copies" : ""}.` : "",
          ].filter(Boolean).join(" "))}</span>
        </Block>}
        <Block title="What doesn’t carry over">
          <span>Environment variables and per-agent settings from herdr.</span>
          {(d.notes ?? []).map((note) => <span key={note.text}>{note.text}{note.agents.length > 0 && <> ({withCode(note.agents.map(code).join(", "))})</>}</span>)}
        </Block>
        </div>
      </div>
    </SetupPage>
  );
}
