import { Fragment, useState, type ReactNode } from "react";
import { stopTeam, type TeamListing } from "./bridge";
import { Key, Sheet } from "./ui";
import { agentsCount, errorText } from "./format";

/** "a", "a and b", "a, b and c" with each name as its own node. */
const list = (items: ReactNode[]) => items.map((n, i) => <Fragment key={i}>{i > 0 && (i === items.length - 1 ? " and " : ", ")}{n}</Fragment>);
const names = (of: string[]) => list(of.map((n) => <code key={n}>{n}</code>));
const keep = (agents: number) => (agents === 1 ? "Keep it running" : "Keep them running");

/** Stop team asks first (Paper "stop the team (sheet)"), from the window, the menu bar and Settings. `asking`: whose question
 *  waits; `others`: the teams on this Mac that keep running. `stop` closes the sheet; one that fails with it still open says why on it. */
export default function StopTeamSheet({ team, agents, asking, others, stop, onClose }:
  { team: string; agents: number; asking: string[]; others: string[]; stop: () => Promise<unknown>; onClose: () => void }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const run = async () => {
    setBusy(true);
    setError("");
    try { await stop(); } catch (e) { setError(errorText(e)); }
    setBusy(false);
  };
  return (
    <Sheet title={<>Stop <code>{team}</code>?</>} onClose={onClose}
      actions={<><Key disabled={busy} onClick={() => void run()}>Stop team</Key><Key kind="primary" disabled={busy} onClick={onClose}>{keep(agents)}</Key></>}>
      <p>{agents === 1 ? "1 agent stops. Its work stays in its own copy" : `${agentsCount(agents)} stop. Their work stays in their own copies`}, ready to review{asking.length > 0 && <>, and {names(asking)}’s question{asking.length > 1 ? "s wait" : " waits"} for you</>}.
        {others.length > 0 && <> {names(others)} keep{others.length > 1 ? "" : "s"} running on this Mac.</>}</p>
      {error && <p className="error" role="alert">{error}</p>}
    </Sheet>
  );
}

/** Assieme's teams: those Stop all teams stops, on this Mac, and those on other machines, which keep running. */
export function assiemeTeams(teams: TeamListing[]) {
  const ours = teams.filter((t) => t.kind === "assieme");
  return { here: ours.filter((t) => !t.host), away: ours.filter((t) => t.host) };
}

/** Stop all teams asks first (Paper "Menu bar: stop all teams"), from the menu bar and the File menu. A team that can't be
 *  stopped doesn't hold up the others: the sheet stays open with the teams still running, and says why. */
export function StopAllSheet({ teams, onClose }: { teams: TeamListing[]; onClose: () => void }) {
  const { here, away } = assiemeTeams(teams);
  const [left, setLeft] = useState(here); // still running
  const [failed, setFailed] = useState<{ team: string; why: string }[]>([]);
  const [busy, setBusy] = useState(false);
  const run = async () => {
    setBusy(true);
    const bad: typeof failed = [];
    for (const { name } of left) {
      try { await stopTeam(name); } catch (e) { bad.push({ team: name, why: errorText(e) }); }
    }
    if (!bad.length) return onClose();
    setLeft(left.filter((t) => bad.some((f) => f.team === t.name)));
    setFailed(bad);
    setBusy(false);
  };
  const agents = left.reduce((n, t) => n + t.agents, 0);
  const asking = left.flatMap((t) => t.asking ?? []);
  return (
    <Sheet title="Stop all teams on this Mac?" onClose={() => { if (!busy) onClose(); }}
      actions={<><Key disabled={busy} onClick={() => void run()}>{failed.length ? "Try again" : "Stop all teams"}</Key><Key kind="primary" disabled={busy} onClick={onClose}>{keep(agents)}</Key></>}>
      <div className="stop-all">
        <p>{agentsCount(agents)} in {names(left.map((t) => t.name))} stop{agents === 1 ? "s. Its work stays in its own copy" : ". Their work stays in their own copies"}, ready to review{
          asking.length === 1 ? <>, and {names(asking)}’s question waits for you</> : asking.length > 1 && `, and ${asking.length} questions wait for you`}.</p>
        {away.map((t) => <p key={`${t.host}/${t.name}`}><code>{t.name}</code> keeps running on <code>{t.host}</code>.</p>)}
        {failed.map((f) => <p key={f.team} className="error" role="alert"><code>{f.team}</code> couldn’t be stopped. {f.why}</p>)}
      </div>
    </Sheet>
  );
}
