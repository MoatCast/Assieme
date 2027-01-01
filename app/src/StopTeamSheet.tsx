import { Fragment, useState, type ReactNode } from "react";
import { stopTeam, type TeamListing } from "./bridge";
import { CheckRow, Key, Sheet } from "./ui";
import { agentsCount, errorText } from "./format";
import "./StopTeamSheet.css";

/** "a", "a and b", "a, b and c" with each name as its own node. */
const list = (items: ReactNode[]) => items.map((n, i) => <Fragment key={i}>{i > 0 && (i === items.length - 1 ? " and " : ", ")}{n}</Fragment>);
/** Names in code: `a`, `b` and `c`. */
export const names = (of: string[]) => list(of.map((n) => <code key={n}>{n}</code>));
const keep = (agents: number) => (agents === 1 ? "Keep it running" : "Keep them running");
/** What a stop keeps, in one sentence. `asking`: whose question waits. */
export const kept = (agents: number, asking: string[]) => (
  <>{agents === 1 ? "Its work" : "Their work"}{asking.length === 0 ? " is" : <> and {asking.length === 1 ? <>{names(asking)}’s question</> : `${asking.length} questions`} are</>} kept.</>
);

/** One team that is still running after Stop waited 10 seconds: the agents that did not exit (`team.stop`'s `running`). */
type Still = { team: string; running: string[] };

function StillRunning({ team, running }: Still) {
  const one = running.length === 1;
  return (
    <CheckRow state="failed">
      <code>{team}</code> is still running. Force stop loses {one ? <>{names(running)}’s last step</> : <>the last steps of {names(running)}</>}.
    </CheckRow>
  );
}

/** Stop team asks first (Paper "stop the team (sheet)"), from the window, the menu bar and Settings. `asking`: whose question
 *  waits; `others`: the teams on this Mac that keep running. The sheet stops the team itself and closes; one that doesn't exit
 *  within 10 seconds turns it into "One team didn't stop" with Force stop. A failed stop says why on the sheet. */
export default function StopTeamSheet({ team, agents, asking, others, onStopped, onClose }:
  { team: string; agents: number; asking: string[]; others: string[]; /** It has stopped. */ onStopped?: () => void; onClose: () => void }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [still, setStill] = useState<string[] | null>(null);
  const run = async (force: boolean) => {
    setBusy(true);
    setError("");
    try {
      const r = await (force ? stopTeam(team, true) : stopTeam(team));
      if (r?.running?.length) setStill(r.running);
      else { onStopped?.(); return onClose(); }
    } catch (e) { setError(errorText(e)); }
    setBusy(false);
  };
  if (still)
    return (
      <Sheet title="One team didn’t stop" onClose={onClose}
        actions={<><Key disabled={busy} onClick={() => void run(true)}>Force stop</Key><Key kind="primary" disabled={busy} onClick={onClose}>{still.length === 1 ? "Keep it running" : "Keep them running"}</Key></>}>
        <div className="stop-all"><StillRunning team={team} running={still} /></div>
        {error && <p className="error" role="alert">{error}</p>}
      </Sheet>
    );
  return (
    <Sheet title={<>Stop <code>{team}</code>?</>} onClose={onClose}
      actions={<><Key disabled={busy} onClick={() => void run(false)}>Stop team</Key><Key kind="primary" disabled={busy} onClick={onClose}>{keep(agents)}</Key></>}>
      <p>{agents === 1 ? "1 agent stops. Its work stays in its own copy" : `${agentsCount(agents)} stop. Their work stays in their own copies`}, ready to review{asking.length > 0 && <>, and {names(asking)}’s question{asking.length > 1 ? "s wait" : " waits"} for you</>}.
        {others.length > 0 && <> {names(others)} keep{others.length > 1 ? "" : "s"} running on this Mac.</>}</p>
      {busy && <p role="status">Stopping. An agent that is working gets up to 10 seconds to exit.</p>}
      {error && <p className="error" role="alert">{error}</p>}
    </Sheet>
  );
}

/** Assieme's teams: those Stop all teams stops, on this Mac, and those on other machines, which keep running. */
export function assiemeTeams(teams: TeamListing[]) {
  const ours = teams.filter((t) => t.kind === "assieme");
  return { here: ours.filter((t) => !t.host), away: ours.filter((t) => t.host) };
}

/** Stop all teams asks first (Paper "Menu bar: stop all teams, and quit"), from the menu bar and the File menu. A team that doesn't
 *  exit within 10 seconds, or can't be stopped, doesn't hold up the others: the sheet stays open as "One team didn't stop",
 *  with the teams that stopped, the ones still running and why, and Force stop for those. */
export function StopAllSheet({ teams, onClose }: { teams: TeamListing[]; onClose: () => void }) {
  const { here, away } = assiemeTeams(teams);
  const [left, setLeft] = useState(here); // still running
  const [done, setDone] = useState<string[]>([]);
  const [still, setStill] = useState<Still[]>([]);
  const [failed, setFailed] = useState<{ team: string; why: string }[]>([]);
  const [busy, setBusy] = useState(false);
  const run = async (force: boolean) => {
    setBusy(true);
    const bad: typeof failed = [], slow: Still[] = [], stopped: string[] = [];
    for (const { name } of left) {
      try {
        const r = await (force ? stopTeam(name, true) : stopTeam(name));
        if (r?.running?.length) slow.push({ team: name, running: r.running });
        else stopped.push(name);
      } catch (e) { bad.push({ team: name, why: errorText(e) }); }
    }
    if (!bad.length && !slow.length) return onClose();
    setLeft(left.filter((t) => !stopped.includes(t.name)));
    setDone((d) => [...d, ...stopped]);
    setStill(slow);
    setFailed(bad);
    setBusy(false);
  };
  const agents = left.reduce((n, t) => n + t.agents, 0);
  const asking = left.flatMap((t) => t.asking ?? []);
  const results = still.length > 0;
  return (
    <Sheet title={results ? (still.length === 1 ? "One team didn’t stop" : `${still.length} teams didn’t stop`) : "Stop all teams on this Mac?"}
      onClose={() => { if (!busy) onClose(); }}
      actions={<>
        <Key disabled={busy} onClick={() => void run(results)}>{results ? "Force stop" : failed.length ? "Try again" : "Stop all teams"}</Key>
        <Key kind="primary" disabled={busy} onClick={onClose}>{results ? (still.length === 1 ? "Keep it running" : "Keep them running") : keep(agents)}</Key>
      </>}>
      <div className="stop-all">
        {results ? <>
          {done.map((t) => <CheckRow key={t} state="done"><code>{t}</code> stopped</CheckRow>)}
          {still.map((t) => <StillRunning key={t.team} {...t} />)}
          {failed.map((f) => <CheckRow key={f.team} state="failed"><code>{f.team}</code> couldn’t be stopped. {f.why}</CheckRow>)}
        </> : <>
          <p>{agentsCount(agents)} in {names(left.map((t) => t.name))} stop{agents === 1 && "s"}. {kept(agents, asking)}</p>
          {away.map((t) => <p key={`${t.host}/${t.name}`}><code>{t.name}</code> keeps running on <code>{t.host}</code>.</p>)}
          {failed.map((f) => <p key={f.team} className="error" role="alert"><code>{f.team}</code> couldn’t be stopped. {f.why}</p>)}
        </>}
        {busy && <p role="status">Stopping. An agent that is working gets up to 10 seconds to exit.</p>}
      </div>
    </Sheet>
  );
}
