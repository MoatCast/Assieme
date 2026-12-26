import { useEffect, useRef, useState, type ReactNode } from "react";
import { fieldOf, suggestTeam, type LastPreset, type Preset, type RoleDraft, type Suggestion } from "./bridge";
import { assignMusicians } from "./band";
import Musician from "./Musician";
import { keptWhen, PLAN, presetNote, teamSummary } from "./newTeamSteps";
import { suggestTeamOn } from "./remote";
import { SetupPage } from "./TaskStep";
import { Spinner, TextAction } from "./ui";
import { agentsCount } from "./format";

const guessKind = (name: string) => /^(planner|builder|reviewer|tester)/.exec(name)?.[1] ?? null;
const DESC: Record<string, string> = { "one-agent": "One agent", "builder-reviewer": "Builder and reviewer", full: "Full team" };

function Band({ roles }: { roles: RoleDraft[] }) {
  const seats = assignMusicians(roles.map((r) => ({ name: r.name, kind: r.kind ?? guessKind(r.name) })));
  return <span className="option-band">{roles.map((r, i) => <Musician key={i} instrument={seats[i].musician} state="idle" role={r.name} noDot />)}</span>;
}

/** Choose a different team (Paper 5e): ready-made teams, the last one first, and Help me choose, which reads the task with the
 *  person's own agent inline. The other options stay usable while it works; Stop drops its answer. */
export default function HelpMeChoose({ presets, last, project, task, machine, agent, stage, onHelping, onPick, onSuggested, onBack, onCancel }: {
  presets: Preset[]; last: LastPreset | null; project: string; task: string; machine: string | null;
  agent: RoleDraft["agent"]; stage: ReactNode; onHelping: (on: boolean) => void;
  onPick: (p: Preset) => void; onSuggested: (s: Suggestion) => void; onBack: () => void; onCancel: () => void;
}) {
  const [since, setSince] = useState<number | null>(null);
  const [now, setNow] = useState(Date.now());
  const [error, setError] = useState("");
  const asking = useRef(0); // Stop or leaving: a late answer must not replace the agents
  useEffect(() => () => void (asking.current = -1), []);
  useEffect(() => {
    onHelping(since !== null);
    if (since === null) return;
    const t = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(t);
  }, [since]); // eslint-disable-line react-hooks/exhaustive-deps
  const name = project.split("/").filter(Boolean).pop() ?? project;

  const help = async () => {
    const id = ++asking.current;
    setSince(Date.now());
    setNow(Date.now());
    setError("");
    try {
      const a = { project, size: task.trim() ? "" : "feature", review: "every", budget: "lean", ...(task.trim() ? { task: task.trim() } : {}) };
      const s = await (machine ? suggestTeamOn(a, machine) : suggestTeam(a));
      if (id === asking.current) onSuggested(s);
    } catch (e) {
      if (id === asking.current) setError(fieldOf(e).message);
    } finally {
      if (id === asking.current) setSince(null);
    }
  };
  const stop = () => { asking.current++; setSince(null); };
  const option = (key: string, title: string, desc: ReactNode, roles: RoleDraft[], count: string, act: () => void) => (
    <button key={key} type="button" className="team-option" onClick={act}>
      <span className="option-text"><b>{title}</b><span>{desc}</span></span>
      <Band roles={roles} />
      <span className="option-count">{count}</span>
    </button>
  );
  return (
    <SetupPage step="team" stage={stage} onBack={onBack} onCancel={onCancel}>
      <div className="setup-body">
        <div className="setup-head">
          <h1>Choose a different team</h1>
          <p>Pick a ready-made team. You can change any agent before you start.</p>
        </div>
        <div className="team-options">
          {last && option("last", "Same as last time", <>{teamSummary(last.roles)}<br /><code>{name}</code>{last.at && `, ${keptWhen(Date.parse(last.at))}`}</>, last.roles, agentsCount(last.roles.length), () => onPick(last))}
          {presets.map((p) => option(p.id, DESC[p.id] ?? p.label, presetNote(p, false), p.roles,
            `${agentsCount(p.roles.length)}${p.id === "builder-reviewer" ? ", recommended" : ""}`, () => onPick(p)))}
          <div className={`team-option help${since !== null ? " working" : ""}`}>
            {since === null ? (
              <button type="button" className="option-text plain" onClick={() => void help()}><b>Help me choose</b>
                {error && <span className="row-error" role="alert">{error}</span>}</button>
            ) : (<>
              <span className="option-text"><b>Help me choose</b>
                <span className="option-status" role="status"><Spinner label={null} />
                  {`Reading the task for ${Math.max(0, Math.round((now - since) / 1000))} s. Uses your ${PLAN[agent] ?? "coding agent’s"} plan`}</span></span>
              <TextAction align="end" onClick={stop}>Stop</TextAction>
            </>)}
          </div>
        </div>
      </div>
    </SetupPage>
  );
}
