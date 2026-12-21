// The window's right side: what the selected row shows, with the review and the notices above it.
import { teamStartAgain, type Pane, type ReviewWaiting, type Starting, type TeamMap } from "./bridge";
import Activity from "./Activity";
import type { Selection } from "./AgentList";
import AgentPanel from "./AgentPanel";
import Board from "./Board";
import { heldFor } from "./FixRow";
import { dayKey } from "./format";
import { failedStart, ran, type ListModel } from "./listModel";
import Offline from "./Offline";
import TeamOverview from "./TeamOverview";
import type { Delivery } from "./MessageWaiting";
import Terminals from "./Terminals";
import { Key, StatusMark, TextAction, withCode } from "./ui";
import Unreachable from "./Unreachable";

/** A row with no pane yet (an agent still starting) still opens a panel. */
export const bare = (role: string): Pane => ({ role, agent: "claude", address: "", state: "working", since_s: null, detail: "", live: false, fix: null });

export default function WindowPanel({ team, map, model, sel, waiting, starting, offline, failure, setFailure, failed, review, merged, full, setFull,
  answered, delivery, boardKey, marks, refresh, onSelect, onReview, onNewTeam, onNewTask, onOpenFixes }: {
  team: string; map: TeamMap; model: ListModel; sel: Selection | null; waiting: ReviewWaiting[]; starting: Starting[]; offline: boolean;
  failure: string; setFailure: (text: string) => void; failed: (e: unknown) => void;
  /** The open review, which takes the place of the selected row. */
  review: React.ReactNode;
  merged: { role: string; text: string; next?: string } | null;
  full: boolean; setFull: (full: boolean) => void;
  answered: Parameters<typeof AgentPanel>[0]["answered"];
  delivery: Delivery;
  boardKey: number;
  marks: { on: string[]; toggle: (role: string) => void };
  refresh: () => void; onSelect: (s: Selection) => void; onReview: (team: string, role: string) => void;
  onNewTeam: () => void; onNewTask: () => void; onOpenFixes: () => void;
}) {
  const selectedPane = sel?.kind === "agent" ? map.panes.find((p) => p.role === sel.role) ?? bare(sel.role) : null;
  const view = !review && sel?.kind === "view" ? sel.view : null;
  const onSelectAgent = (role: string) => onSelect({ kind: "agent", role });
  return (
    <>
      {offline && <div className="panel-offline"><Offline team /></div>}
      {map.unreachable && <div className="panel-away"><Unreachable line={map.unreachable} onRetried={refresh} /></div>}
      {failure && <p className="panel-failed" role="alert">{withCode(failure)}</p>}
      {review}
      {/* until the person picks another row: the merge usually stops the agent, and the panel then moves to Team overview */}
      {!review && merged && (selectedPane?.role === merged.role || selectedPane?.role === merged.next || sel?.kind === "view") && <p className="panel-merged" role="status"><StatusMark state="done" />{merged.text}</p>}
      {!review && selectedPane && (
        <AgentPanel key={`${team}/${selectedPane.role}`} team={team} pane={selectedPane} panes={map.panes} limits={map.limits ?? {}} full={full} onFullSize={setFull}
          watchOnly={map.found && !map.run_by_assieme}
          fixes={map.done.filter((r) => (r.agent === selectedPane.role || heldFor(r, selectedPane.role) === selectedPane.role) && r.day === dayKey())}
          waiters={map.waits.filter((x) => x.to === selectedPane.role).map((x) => x.from)}
          failed={failedStart(starting, team, selectedPane.role, map.panes)}
          review={waiting.find((x) => x.team === team && x.role === selectedPane.role) ?? null}
          onChanged={refresh} onReview={onReview} answered={answered} delivery={delivery}
          queue={{ order: model.order, onSelect: onSelectAgent }}
          mark={{ on: marks.on.includes(selectedPane.role), toggle: () => marks.toggle(selectedPane.role) }}
          onActivity={() => onSelect({ kind: "view", view: "activity" })} />
      )}
      {view === "overview" && model.stopped && (
        <div className="panel-empty">
          <h2>{`${map.panes.length === 1 ? map.panes[0].role : `All ${map.panes.length} agents`} stopped at ${map.run?.stopped_at ?? ""}.`.replace(" at .", ".")}</h2>
          {map.run && <p>{[ran(map.run.minutes), `Assieme fixed ${map.run.fixed === 1 ? "1 problem" : `${map.run.fixed} problems`}`,
            map.run.tasks_done && `${map.run.tasks_done === 1 ? "1 task" : `${map.run.tasks_done} tasks`} done`].filter(Boolean).join(" · ")}</p>}
          <div className="panel-empty-buttons">
            <Key kind="primary" onClick={() => { setFailure(""); void teamStartAgain(team).then(refresh, failed); }}>Start again</Key>
            <Key onClick={() => onSelect({ kind: "view", view: "activity" })}>Open Activity</Key>
          </div>
          {/* the stop sheet promised their work stays in their copies, ready to review */}
          <ReadyToReview title="Ready to review" rows={waiting.filter((w) => w.team === team)} onReview={onReview} />
        </div>
      )}
      {view === "overview" && !model.stopped && (
        <TeamOverview team={team} map={map} waiting={waiting} starting={model.starting} selected={null}
          onRefresh={refresh} onReview={onReview} onOpenFixes={onOpenFixes}
          onSelectAgent={onSelectAgent} onSeeAll={() => onSelect({ kind: "view", view: "activity" })} />
      )}
      {view === "terminals" && (
        <Terminals team={team} pollMs={3000} onNewTeam={onNewTeam} onReview={onReview} onSelect={onSelectAgent}
          checking={Object.fromEntries(map.done.filter((r) => r.agent && r.outcome === "checking").reverse().map((r) => [r.agent!, r]))} />
      )}
      {view === "board" && (
        <Board team={team} pollMs={5000} refreshKey={boardKey} roles={map.nodes.map((n) => n.role)} onNewTeam={onNewTeam} onNewTask={onNewTask}
          onOpenTerminal={onSelectAgent} onReview={onReview} />
      )}
      {view === "activity" && <Activity team={team} />}
    </>
  );
}

/** Work waiting in agents' copies, each with Review (Paper "Main window: no team running"). Nothing when there is none. */
export function ReadyToReview({ title, rows, onReview }: { title: string; rows: ReviewWaiting[]; onReview: (team: string, role: string) => void }) {
  if (!rows.length) return null;
  return (
    <section className="panel-start-review" aria-label={title}>
      <h3>{title}</h3>
      {rows.map((w) => (
        <div className="panel-start-row" key={`${w.team}/${w.role}`}>
          <span className="grow"><code>{w.role}</code><small>{`${w.team}, ${w.ahead === 1 ? "1 change" : `${w.ahead} changes`}`}</small></span>
          <TextAction onClick={() => onReview(w.team, w.role)}>Review ›</TextAction>
        </div>
      ))}
    </section>
  );
}
