// The agent's own window (Paper "More windows 3"): one agent's panel, with its question and terminal, and nothing else.
import { useState, type ReactNode } from "react";
import { snapshot, windowClose, windowOpen, type Starting } from "./bridge";
import AgentPanel from "./AgentPanel";
import { heldFor } from "./FixRow";
import { dayKey } from "./format";
import { agentFinished, bare, failedStart, listModel } from "./listModel";
import { useMarks } from "./marks";
import { useDelivery } from "./MessageWaiting";
import Offline from "./Offline";
import { Key, Spinner } from "./ui";
import { usePoll } from "./usePoll";
import { useTeamMap } from "./useTeamMap";
import Unreachable from "./Unreachable";
import "./tokens.css";
import "./Sheets.css";
import "./AgentWindow.css";

export default function AgentWindow({ team, agent }: { team: string; agent: string }) {
  const { map, waiting, offline, error, refresh } = useTeamMap(team, 5000);
  // A failed start is only in the snapshot, as in Shell.
  const [starting, setStarting] = useState<Starting[] | null>(null);
  usePoll(async (live) => {
    const s = await snapshot();
    if (live()) setStarting(s.starting ?? []);
  }, 5000, []);
  const [said, setSaid] = useState("");
  const [notice, setNotice] = useState<ReactNode>(null);
  const delivery = useDelivery(team, setSaid, refresh);
  const marks = useMarks(team);

  // until the first answers (after a restart the service takes a few seconds): say so, not a blank window
  if (!map || starting === null) return (
    <div className="agent-window" data-tauri-drag-region>
      {offline ? <Offline team /> : error ? <p className="panel-loading" role="alert">{agent} could not be opened: {error}</p> : <p className="panel-loading" role="status"><Spinner label={null} />Opening {agent}…</p>}
    </div>
  );
  const pane = map.panes.find((p) => p.role === agent);
  const failed = failedStart(starting, team, agent, map.panes);
  const shown = pane ?? bare(agent);
  const waitsFor = map.waiting?.find((w) => w.role === agent && !shown.live)?.for ?? null;
  if (!pane && !failed && !waitsFor && !map.nodes.some((n) => n.role === agent)) return (
    <div className="agent-window agent-left" data-tauri-drag-region>
      <p><code>{agent}</code> is no longer in {team}.</p>
      <Key onClick={() => void windowClose()}>Close window</Key>
    </div>
  );
  return (
    <div className="agent-window">
      {offline && <div className="panel-offline"><Offline team /></div>}
      {map.unreachable && <div className="panel-away"><Unreachable key={map.unreachable.name} line={map.unreachable} onRetried={refresh} /></div>}
      {said && <p className="panel-said" role="status">{said}</p>}
      <AgentPanel alone team={team} pane={waitsFor?.kind === "signin" ? { ...shown, agent: waitsFor.agent } : shown}
        waitsFor={waitsFor} panes={map.panes} limits={map.limits ?? {}} onFullSize={() => {}}
        watchOnly={map.found && !map.run_by_assieme}
        fixes={map.done.filter((r) => (r.agent === agent || heldFor(r, agent) === agent) && r.day === dayKey())}
        failed={failed} mark={{ on: marks.on.includes(agent), toggle: () => marks.toggle(agent) }}
        review={waiting.find((x) => x.team === team && x.role === agent) ?? null}
        done={agentFinished(listModel(map, waiting, starting, {}), agent)}
        onChanged={refresh} onReview={(t, role) => void windowOpen({ team: t, role, view: "review" })} delivery={delivery} onNotice={setNotice} />
      {notice}
    </div>
  );
}
