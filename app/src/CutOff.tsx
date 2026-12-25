// The offer to bring back a team that was cut off (Paper "Main window", "Team cut off", 14 Dec).
import { useEffect, useState } from "react";
import { agentStartFresh, teamBringBack, teamLeaveStopped, teamStartAgain, type CutOffAgent, type CutOffTeam } from "./bridge";
import { agentsCount, errorText } from "./format";
import { MoreMenu, StartFresh } from "./AgentPanelMenu";
import { Key, TextAction } from "./ui";
import "./CutOff.css";

const CAUSE = { mac_restart: "stopped when your Mac restarted.", quit: "stopped when you quit Assieme.", unexpected: "stopped unexpectedly.",
  stopped: "didn’t come back." };
const WAS = { asking: "Was asking you", working: "Was working", waiting: "Was waiting for work", paused: "Was paused" };

function will({ was, then, unsaved }: CutOffAgent) {
  const next = then === "brief" ? "Will start with its brief" : then === "wait" ? (was === "paused" ? "Will stay paused" : "Will wait")
    : was === "asking" ? "Will ask again" : "Will carry on";
  return unsaved ? `${next}. Has edits` : next;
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
  const stuck = (a: CutOffAgent) => {
    const of = (words: string) => `${words}, ${a.role}${several ? ` in ${team}` : ""}`;
    const back = a.problem ? "Try again" : "Bring it back";
    return (
      <li key={a.role} className="cut-off-stuck">
        <p><code>{a.role}</code>{reason(a).slice(a.role.length)}</p>
        <TextAction aria-label={of("Leave it stopped")} disabled={busy} onClick={() => void run("", () => teamLeaveStopped(team, a.role), `${a.role} stays stopped.`, false)}>Leave it stopped</TextAction>
        {a.problem?.fresh
          ? <Key aria-label={of("Start it fresh")} disabled={busy} onClick={() => void run(`Starting ${a.role} fresh…`, () => agentStartFresh(team, a.role), `Starting ${a.role} fresh. It stays listed here if it can’t start.`)}>Start it fresh</Key>
          : <Key aria-label={of(back)} disabled={busy} onClick={() => void bringBack()}>{back}</Key>}
      </li>
    );
  };
  const rows = (
    <ul>
      {agents.map((a) => (live || a.problem ? stuck(a) : (
        <li key={a.role}><code>{a.role}</code><span className="was">{WAS[a.was]}</span><span>{will(a)}</span></li>
      )))}
    </ul>
  );
  const outcome = <>
    {error && <p className="cut-off-error" role="alert">{error}</p>}
    <p className="cut-off-said" role="status">{said}</p>
  </>;
  const primary = <Key kind="primary" aria-label={named("Bring the team back")} disabled={busy} onClick={() => void bringBack()}>Bring the team back</Key>;
  const more = <MoreMenu label={`More for ${team}`} disabled={busy}><StartFresh onSelect={() => void startFresh()} /></MoreMenu>;
  const leaveAll = <TextAction aria-label={named("Leave it stopped")} disabled={busy} onClick={() => void leave()}>Leave it stopped</TextAction>;

  if (live) return (
    <section className="cut-off-strip cut-off-partial">
      <div className="cut-off-head"><div>
        <h2>{agentsCount(agents.length)} in <code>{team}</code> didn’t come back.</h2>
        <p>{agentsCount(live)} {live === 1 ? "is" : "are"} running again. {agents.length === 1 ? "The other waits" : "The others wait"} for you.</p>
      </div></div>
      {rows}{outcome}
    </section>
  );

  const title = <h2><code>{team}</code> {CAUSE[cut.cause]}</h2>;
  const able = agents.filter((a) => !a.problem).length;
  const can = able === 0 ? "" : able === 1 ? "1 agent can go back to its conversation." : `${able} agents can go back to their conversations.`;
  if (full) return (
    <section className="cut-off-team">
      {title}
      <p>{agents.length === 1 ? "1 agent was running." : `${agents.length} agents were running.`}{" "}
        {able < agents.length ? can : `${able === 1 ? "It" : "Each"} can go back to its own conversation, with its edits.`}</p>
      {rows}
      <div className="cut-off-keys">{primary}{leaveAll}{more}</div>
      {outcome}
    </section>
  );
  const open = toggled ?? able < agents.length; // a reason it didn't return is never hidden at first
  return (
    <section className="cut-off-strip">
      <div className="cut-off-head">
        <div>
          {title}
          <p>{can} <button type="button" className="cut-off-toggle" aria-label={named(open ? "Hide agents" : "Show agents")} aria-expanded={open} onClick={() => setToggled(!open)}>
            {open ? "Hide agents" : "Show agents"} <span aria-hidden="true">{open ? "⌃" : "⌄"}</span></button></p>
        </div>
        <div className="cut-off-keys">{leaveAll}{primary}{more}</div>
      </div>
      {open && rows}
      {outcome}
    </section>
  );
}
