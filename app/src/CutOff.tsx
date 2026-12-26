// The offer to bring back a team that was cut off (Paper "Main window", "Team cut off", 26 Dec).
import { useEffect, useState } from "react";
import { agentStartFresh, teamBringBack, teamLeaveStopped, teamStartAgain, type CutOffAgent, type CutOffTeam } from "./bridge";
import { agentsCount, errorText } from "./format";
import { Face } from "./AgentList";
import { Key, TextAction, withCode } from "./ui";
import "./CutOff.css";

const CAUSE = { mac_restart: "stopped when your Mac restarted.", quit: "stopped when you quit Assieme.", unexpected: "stopped unexpectedly.",
  stopped: "didn’t come back." };

function will({ was, then, unsaved }: CutOffAgent) {
  if (then === "brief") return "Will start with its brief";
  if (then === "wait") return was === "paused" ? "Will stay paused" : "Will wait for work";
  return was === "asking" ? "Will ask its question again" : unsaved ? "Will carry on with its edits" : "Will carry on";
}

/** Why this agent can't return, or that it can, always naming it. */
export function reason({ role, problem }: Pick<CutOffAgent, "role" | "problem">) {
  const why = problem?.text ?? `${role} stopped, and can go back to its conversation.`;
  return why.startsWith(role) ? why : `${role}: ${why}`;
}

/** One offer per team. `full`: no team runs, so the first is drawn in full and the rest as strips. */
export default function CutOff({ teams, full, onStarted }: { teams: CutOffTeam[]; full: boolean; onStarted: (team: string) => void }) {
  if (!teams.length) return null;
  return (
    <div className={`cut-off${full ? " cut-off-full" : ""}`}>
      {teams.map((t, i) => <Offer key={t.team} cut={t} full={full && i === 0 && !t.live} several={teams.length > 1} onStarted={onStarted} />)}
    </div>
  );
}

function Offer({ cut, full, several, onStarted }: { cut: CutOffTeam; full: boolean; several: boolean; onStarted: (team: string) => void }) {
  const { team, live, agents } = cut;
  const [busy, setBusy] = useState(false);
  const [said, setSaid] = useState("");
  const [error, setError] = useState("");
  const [toggled, setToggled] = useState<boolean | null>(null);
  useEffect(() => setSaid(""), [JSON.stringify(cut)]); // the rows now say what came of it

  const run = async (doing: string, call: () => Promise<unknown>, done: string, starts = true) => {
    setBusy(true);
    setError("");
    setSaid(doing);
    try {
      const got = await call();
      if ((got as { stays?: unknown } | null)?.stays) return setSaid(""); // no agent returns: the rows say why
      setSaid(done);
      if (starts) onStarted(team);
    } catch (e) {
      setSaid("");
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  };
  const bringBack = () => run(`Bringing ${team} back…`, () => teamBringBack(team), `Bringing ${team} back. An agent that can’t return stays listed here.`);
  const startFresh = () => run(`Starting ${team} fresh…`, () => teamStartAgain(team), `Starting ${team} fresh.`);
  const leave = () => run("", () => teamLeaveStopped(team), `${team} stays stopped.`, false);

  // VoiceOver hears who a button acts on, where the same words are there more than once
  const named = (words: string) => (several ? `${words}, ${team}` : undefined);
  const of = (words: string, a: CutOffAgent) => `${words}, ${a.role}${several ? ` in ${team}` : ""}`;
  const fresh = (a: CutOffAgent) => run(`Starting ${a.role} fresh…`, () => agentStartFresh(team, a.role), `Starting ${a.role} fresh. It stays listed here if it can’t start.`);
  const outcome = <>
    {error && <p className="cut-off-error" role="alert">{error}</p>}
    <p className="cut-off-said" role="status">{said}</p>
  </>;

  if (live) return (
    <section className="cut-off-strip cut-off-partial">
      <h2>{agentsCount(agents.length)} in <code>{team}</code> didn’t come back.</h2>
      <p>{agentsCount(live)} {live === 1 ? "is" : "are"} running again. {agents.length === 1 ? "The other waits" : "The others wait"} for you.</p>
      <ul>
        {agents.map((a) => {
          const back = a.problem ? "Try again" : "Bring it back";
          return (
            <li key={a.role} className="cut-off-stuck">
              <p><code>{a.role}</code>{reason(a).slice(a.role.length)}</p>
              <TextAction aria-label={of("Leave it stopped", a)} disabled={busy} onClick={() => void run("", () => teamLeaveStopped(team, a.role), `${a.role} stays stopped.`, false)}>Leave it stopped</TextAction>
              {a.problem?.fresh
                ? <Key aria-label={of("Start it fresh", a)} disabled={busy} onClick={() => void fresh(a)}>Start it fresh</Key>
                : <Key aria-label={of(back, a)} disabled={busy} onClick={() => void bringBack()}>{back}</Key>}
            </li>
          );
        })}
      </ul>
      {outcome}
    </section>
  );

  const able = agents.filter((a) => !a.problem).length;
  const open = full || (toggled ?? able < agents.length); // a reason it didn't return is never hidden at first
  return (
    <section className={full ? "cut-off-team" : "cut-off-strip"}>
      <h2><code>{team}</code> {CAUSE[cut.cause]}</h2>
      <p>{able > 0 && `${able < agents.length ? `${able} of ` : ""}${agentsCount(agents.length)} can go back to ${able === 1 ? "its conversation" : "their conversations"} and edits. `}
        {!full && <button type="button" className="cut-off-toggle" aria-label={named(open ? "Hide agents" : "Show agents")} aria-expanded={open} onClick={() => setToggled(!open)}>
          {open ? "Hide agents" : "Show agents"} <span aria-hidden="true">{open ? "⌃" : "⌄"}</span></button>}</p>
      {open && (
        <ul className="cut-off-agents">
          {agents.map((a) => (
            <li key={a.role}>
              <Face team={team} role={a.role} pose="exited" />
              <span className="row-lines">
                <code className="row-name">{a.role}</code>
                <span className={a.problem ? "row-line needs" : "row-line"}>{a.problem?.why === "conversation" ? "Its conversation was not found" : a.problem ? withCode(a.problem.text) : will(a)}</span>
              </span>
              {a.problem && (a.problem.fresh
                ? <TextAction size="sm" align="end" aria-label={of("Start it fresh", a)} disabled={busy} onClick={() => void fresh(a)}>Start it fresh</TextAction>
                : <TextAction size="sm" align="end" aria-label={of("Try again", a)} disabled={busy} onClick={() => void bringBack()}>Try again</TextAction>)}
            </li>
          ))}
        </ul>
      )}
      <div className="cut-off-keys">
        <Key kind="primary" aria-label={named("Bring the team back")} disabled={busy} onClick={() => void bringBack()}>Bring the team back</Key>
        <TextAction size="sm" aria-label={named("Start fresh")} disabled={busy} onClick={() => void startFresh()}>Start fresh</TextAction>
        <TextAction size="sm" aria-label={named("Leave it stopped")} disabled={busy} onClick={() => void leave()}>Leave it stopped</TextAction>
      </div>
      {outcome}
    </section>
  );
}
