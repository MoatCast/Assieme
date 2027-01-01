import { useEffect, useState } from "react";
import { ownLines, sameLines, yours } from "../agentLines";
import ImproveTeam from "../ImproveTeam";
import Instructions, { useRulesLines, writtenFor } from "../Instructions";
import { teamPresets, type Level, type Lines, type Practices, type RoleDraft, type Settings as Values } from "../bridge";
import { errorText, upperFirst } from "../format";
import { levelAt } from "../PermissionsEditor";
import { guessSeat } from "../band";
import Musician from "../Musician";
import { Key, Segmented, Spinner, TextAction, Toggle, Tooltip } from "../ui";
import { useKept } from "../useKept";
import { Group, Head, radioArrows, Row, Section } from "./parts";

const KINDS = ["planner", "builder", "reviewer", "tester"];
const QUEUE = "Full tests and builds";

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
    <Instructions title={`Instructions for new ${kind}s`} subtitle={`Running ${kind}s get a change at their next task.`}
      icon={<Musician instrument={guessSeat(kind).musician} state="working" role={kind} noDot />}
      links={ownLines(mine) && <TextAction size="sm" align="start" onClick={() => setMine(null)}>Put back Assieme’s text</TextAction>}
      who={writtenFor(team.find((r) => r.name === kind)!, team)} lines={mine} onLines={setMine} asked={asked} name={kind} onClose={() => setClosing(true)} />
  );
}

const LEVELS: [Level, string, number][] = [["safe", "Safe", 1], ["trusted", "Trusted", 2], ["full", "Full control", 4]];
/** What a level allows: the first one, two or four of these. */
const MAY = ["Edit, test and commit", "Install and go online", "Push and release", "Merge approved work"];
const LEVEL_HELP = ["At every level, no agent can raise its own permissions or approve a request in your place.",
  "Claude Code and Codex also keep their own limits. Claude Code, for example, can refuse a force push.",
  "With Full control, the lead or an agent that works alone merges. Folders with passwords and keys stay closed."];

/** Team rules (Paper "Settings › Team rules"): what new teams may do, the instructions of each role, the presets for bigger teams,
 *  and what all teams on this Mac share. */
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
  const choose = (to: Level) => set("defaults", { ...defaults, level: to });
  return (
    <>
      <Head title="Team rules" extra={waiting > 0 && (
        <div className="set-waiting"><Spinner kind="pending" label={null} />
          <span>Waiting: {waiting === 1 ? "1 agent gets" : `${waiting} agents get`} your latest change at {waiting === 1 ? "its" : "their"} next task</span></div>
      )}>Every new team starts this way. You can still change each team and each agent.</Head>
      {error && <p className="set-error">{error}</p>}
      <Section title="What new teams may do" help={LEVEL_HELP}>
        <div className="set-levels" role="radiogroup" aria-label="What new teams may do" onKeyDown={radioArrows(LEVELS.map(([v]) => v), level, choose)}>
          {LEVELS.map(([value, name, allowed]) => (
            <button key={value} type="button" role="radio" data-value={value} aria-checked={level === value} tabIndex={level === value ? 0 : -1}
              className="set-level" onClick={() => choose(value)}>
              <span className="set-level-name"><b>{name}</b>{value === "safe" && <span>Default</span>}</span>
              <span className="set-may">
                {MAY.map((what, i) => (
                  <span key={what} className={i < allowed ? undefined : "no"}>
                    <svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
                      <path d={i < allowed ? "M3.5 8.5l3 3 6-7" : "M4.5 4.5l7 7M11.5 4.5l-7 7"} />
                    </svg>
                    <span><span className="sr-only">{i < allowed ? "Allowed: " : "Not allowed: "}</span>{what}</span>
                  </span>
                ))}
              </span>
            </button>
          ))}
        </div>
      </Section>
      <Section title="Instructions for each role" sub="Choose a role to edit its lines. Assieme never changes one you wrote.">
        <div className="set-roles">
          {KINDS.map((k) => {
            const mine = yours(values.lines?.[k]);
            return (
              <Tooltip key={k} text="Running agents get a change at their next task.">
                <button type="button" className="set-role" aria-label={`Instructions for new ${k}s`} aria-describedby={`set-role-${k}`} onClick={() => setEditing(k)}>
                  <Musician instrument={guessSeat(k).musician} state="working" role={k} noDot />
                  <span id={`set-role-${k}`}><b>{upperFirst(k)}</b><span className={mine ? "mine" : undefined}>{mine || "Assieme’s text"}</span></span>
                </button>
              </Tooltip>
            );
          })}
        </div>
      </Section>
      {!!practices?.bigger.length && (
        <Section title="For bigger teams" sub="These add agents to the next team you start.">
          <Group>
            {practices.bigger.map((b) => (
              <Row key={b.id} title={b.title} sub={b.summary}>
                <Toggle label={b.title} checked={values.practices[b.id] === true} onChange={(on) => set(`practices.${b.id}`, on)} />
              </Row>
            ))}
          </Group>
        </Section>
      )}
      <Section title="All teams on this Mac">
        <Group>
          <Row title={QUEUE} sub="All teams share one queue." help={["After 9 minutes a waiting job starts anyway.", "Works for Claude Code and Codex. Other agents are asked to wait."]}>
            <Segmented<"0" | "1" | "2"> size="sm" label={QUEUE} value={`${values.heavy_jobs ?? 1}`} onChange={(n) => set("heavy_jobs", Number(n))}
              options={[{ value: "1", label: "One at a time" }, { value: "2", label: "Two" }, { value: "0", label: "No limit" }]} />
          </Row>
          <Row title="Teams started outside Assieme" sub="Compare one with these instructions and copy what it lacks.">
            <Key size="sm" onClick={() => setImproving(true)}>Improve a team…</Key>
          </Row>
        </Group>
      </Section>
      {editing && <RoleLines key={editing} kind={editing} team={team} lines={values.lines?.[editing] ?? null} onSave={(l) => set(`lines.${editing}`, l)} onClose={() => setEditing(null)} />}
      {improving && <ImproveTeam onClose={() => setImproving(false)} outside={values.show_found_teams === true} onValues={onValues} />}
    </>
  );
}
