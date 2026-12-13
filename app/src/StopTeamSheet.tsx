import { Fragment, useState, type ReactNode } from "react";
import { Key, Sheet } from "./ui";
import { agentsCount, errorText } from "./format";

/** "a", "a and b", "a, b and c" with each name as its own node. */
const list = (items: ReactNode[]) => items.map((n, i) => <Fragment key={i}>{i > 0 && (i === items.length - 1 ? " and " : ", ")}{n}</Fragment>);

/** Stop team asks first (Paper "stop the team (sheet)"), from the window and from the menu bar. `asking`: whose question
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
      actions={<><Key disabled={busy} onClick={() => void run()}>Stop team</Key><Key kind="primary" disabled={busy} onClick={onClose}>{agents === 1 ? "Keep it running" : "Keep them running"}</Key></>}>
      <p>{agents === 1 ? "1 agent stops. Its work stays in its own copy" : `${agentsCount(agents)} stop. Their work stays in their own copies`}, ready to review{asking.length > 0 && <>, and {list(asking.map((r) => <code key={r}>{r}</code>))}’s question{asking.length > 1 ? "s wait" : " waits"} for you</>}.
        {others.length > 0 && <> {list(others.map((t) => <code key={t}>{t}</code>))} keep{others.length > 1 ? "" : "s"} running on this Mac.</>}</p>
      {error && <p className="error" role="alert">{error}</p>}
    </Sheet>
  );
}
