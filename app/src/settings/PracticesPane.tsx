import { useEffect, useState } from "react";
import { ownLines, sameLines, yours } from "../agentLines";
import ImproveTeam from "../ImproveTeam";
import Instructions, { useRulesLines, writtenFor } from "../Instructions";
import { teamPresets, type Level, type Lines, type Practices, type RoleDraft, type Settings as Values } from "../bridge";
import { errorText, upperFirst } from "../format";
import { levelAt } from "../PermissionsEditor";
import { levelLine } from "../teamMay";
import { Key, Segmented, Spinner, TextAction, Toggle } from "../ui";
import { useKept } from "../useKept";
import { Head, Row } from "./parts";

const KINDS = ["planner", "builder", "reviewer", "tester"];
const QUEUE = "Full tests and builds on this Mac";

/** One agent of each role, as a new team has them at this level: whom the instructions here are written for. */
function newTeam(level: Level, agent: RoleDraft["agent"]): RoleDraft[] {
  const team = KINDS.map((k): RoleDraft => ({ name: k, kind: k, agent, job: "", brief: "", parent: k === "planner" ? null : "planner",
    checkout: k === "planner" || k === "reviewer" ? "read-only" : "branch" }));
  return team.map((r) => ({ ...r, level: levelAt(level, r, team) }));
}

/** The lines new agents of a role get, saved when the panel closes. */
function RoleLines({ kind, team, lines, onSave, onClose }: { kind: string; team: RoleDraft[]; lines: Lines | null; onSave: (l: Lines | null) => void; onClose: () => void }) {
  const [mine, setMine] = useState<Lines | null>(lines);
  const asked = useRulesLines({ roles: team, practices: {}, project: "" });
  // the panel tidies the lines as it closes, in the same event: the newest are saved once it has gone
  const [closing, setClosing] = useState(false);
  useEffect(() => {
    if (!closing) return;
    if (!sameLines(mine, lines)) onSave(ownLines(mine));
    onClose();
  }, [closing]); // eslint-disable-line react-hooks/exhaustive-deps
  return (
    <Instructions title={`Instructions for new ${kind}s`} subtitle={`Each new ${kind} reads this text before it starts. Edit, add or delete any line.`}
      who={writtenFor(team.find((r) => r.name === kind)!, team)} lines={mine} onLines={setMine} asked={asked} name={kind} onClose={() => setClosing(true)} />
  );
}

/** Team rules (Paper "Settings › Team rules"): what new teams may do, the queue on this Mac, the instructions of each role, and the
 *  presets for bigger teams. */
export function PracticesPane({ values, set, onValues }: { values: Values; set: (k: string, v: unknown) => void; onValues: (v: Values) => void }) {
  const [practices, setPractices] = useKept<Practices>("practices");
  const [improving, setImproving] = useState(false);
  const [editing, setEditing] = useState<string | null>(null);
  const [error, setError] = useState("");
  useEffect(() => {
    void teamPresets().then((p) => setPractices(p.practices)).catch((e) => setError(errorText(e)));
  }, []);
  const waiting = values.practices_pending ?? 0;
  const defaults = values.defaults ?? { agent: null, model: null, level: null, container: false };
  const level = defaults.level ?? "safe";
  const team = newTeam(level, defaults.agent ?? "claude");
  return (
    <>
      <Head title="Team rules" extra={waiting > 0 && (
        <div className="set-waiting"><Spinner kind="pending" label={null} />
          <span>Waiting: {waiting === 1 ? "1 agent gets" : `${waiting} agents get`} your latest change at {waiting === 1 ? "its" : "their"} next task</span></div>
      )}>Every new team starts this way. You can still change each team and each agent.</Head>
      {error && <p className="set-error">{error}</p>}
      <div className="settings-rules-layout">
        <div className="set-list">
          <Row title="What new teams may do" sub={`${levelLine(team)}${level === "full" ? " Assieme starts at Safe until you choose this." : ""}`}>
            <Segmented<Level> size="sm" label="What new teams may do" value={level} onChange={(to) => set("defaults", { ...defaults, level: to })}
              options={[{ value: "safe", label: "Safe" }, { value: "trusted", label: "Trusted" }, { value: "full", label: "Full control" }]} />
          </Row>
          <Row title={QUEUE} sub="All teams share one queue. After 9 minutes a waiting job starts anyway. Works for Claude Code and Codex; other agents are asked to wait.">
            <Segmented<"0" | "1" | "2"> size="sm" label={QUEUE} value={`${values.heavy_jobs ?? 1}`} onChange={(n) => set("heavy_jobs", Number(n))}
              options={[{ value: "1", label: "One at a time" }, { value: "2", label: "Two" }, { value: "0", label: "No limit" }]} />
          </Row>
          <Row title="Instructions for each role" sub="Assieme updates its own lines, never one you wrote. Running agents get a change at their next task." />
          {KINDS.map((k) => {
            const mine = values.lines?.[k];
            return (
              <div key={k} className="role-lines">
                <span className="role">{upperFirst(k)}</span>
                <span className="grow">{yours(mine) || "Assieme’s text"}</span>
                {ownLines(mine) && <TextAction size="sm" aria-label={`Put back Assieme’s text for ${k}s`} onClick={() => set(`lines.${k}`, null)}>Put back Assieme’s text</TextAction>}
                <TextAction size="sm" align="end" aria-label={`Edit the instructions for ${k}s`} onClick={() => setEditing(k)}>Edit</TextAction>
              </div>
            );
          })}
        </div>
        <aside className="always-card" aria-label="The same at every level">
          <h2>The same at every level</h2>
          <p>No agent can raise its own permissions or approve a request in your place.</p>
          <p>Claude Code and Codex also keep their own limits: Claude Code, for example, can refuse a force push.</p>
        </aside>
      </div>
      {!!practices?.bigger.length && (
        <div className="set-block">
          <span className="set-small-label">For bigger teams: these add agents to the next team you start</span>
          <div className="set-list">
            {practices.bigger.map((b) => (
              <Row key={b.id} title={b.title} sub={b.summary}>
                <Toggle label={b.title} checked={values.practices[b.id] === true} onChange={(on) => set(`practices.${b.id}`, on)} />
              </Row>
            ))}
          </div>
        </div>
      )}
      <div className="set-foot">
        <span className="grow">To check a team you started outside Assieme, compare it with these instructions and copy what it lacks.</span>
        <Key size="sm" onClick={() => setImproving(true)}>Improve a team…</Key>
      </div>
      {editing && <RoleLines key={editing} kind={editing} team={team} lines={values.lines?.[editing] ?? null} onSave={(l) => set(`lines.${editing}`, l)} onClose={() => setEditing(null)} />}
      {improving && <ImproveTeam onClose={() => setImproving(false)} outside={values.show_found_teams === true} onValues={onValues} />}
    </>
  );
}
