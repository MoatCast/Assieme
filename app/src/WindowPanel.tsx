// The window's right side: what the selected row shows, with the review and the notices above it.
import { pickFolder, teamBringBack, teamSetProject, teamStartAgain, type CutOffTeam, type FindingsData, type MergeResult, type ReviewWaiting, type Starting, type TaskDraft, type TeamMap } from "./bridge";
import Activity from "./Activity";
import type { Selection } from "./AgentList";
import AgentPanel from "./AgentPanel";
import { MoreMenu, StartFresh } from "./AgentPanelMenu";
import type { Answer } from "./answers";
import Board from "./Board";
import Findings from "./Findings";
import type { Past } from "./FinishedCard";
import { FindingsLine } from "./ResultCard";
import { heldFor } from "./FixRow";
import { helpedRoles } from "./NewTask";
import { agentsCount, clock, dayKey, errorText } from "./format";
import { shortPath } from "./ProjectStep";
import { isOpen } from "./findingText";
import { agentFinished, bare, failedStart, ran, type ListModel } from "./listModel";
import Offline from "./Offline";
import TeamOverview from "./TeamOverview";
import "./TeamOverview.css";
import { useTask } from "./useTask";
import type { Delivery } from "./MessageWaiting";
import Terminals from "./Terminals";
import { Key, Spinner, StatusMark, TextAction, withCode } from "./ui";
import { useState, type ReactNode } from "react";
import Unreachable from "./Unreachable";

export default function WindowPanel({ team, map, model, sel, waiting, starting, answeredAt, offline, failure, setFailure, failed, review, full, setFull,
  answers, onAnswer, delivery, boardKey, marks, refresh, onSelect, onReview, onNewTask, onOpenFixes, onMerged, past, onPass,
  findings, cut, narrow, onAddTasks, onOtherApps, onMessage, focusTell, onRemoved }: {
  team: string; map: TeamMap; model: ListModel; sel: Selection | null; waiting: ReviewWaiting[]; starting: Starting[]; answeredAt?: number; offline: boolean;
  failure: string; setFailure: (text: string) => void; failed: (e: unknown) => void;
  /** The open review, which takes the place of the selected row. */
  review: React.ReactNode;
  full: boolean; setFull: (full: boolean) => void;
  /** What the person answered, by team/role. */
  answers: Record<string, Answer | null>; onAnswer: (role: string, a: Answer | null) => void;
  delivery: Delivery;
  boardKey: number;
  marks: { on: string[]; toggle: (role: string) => void };
  refresh: () => void; onSelect: (s: Selection) => void; onReview: (team: string, role: string) => void;
  onNewTask: () => void; onOpenFixes: () => void;
  onAddTasks?: (drafts: TaskDraft[]) => void; onOtherApps?: () => void;
  /** Select an agent with typing in its "Tell …" field, or at its question; `focusTell` says so to its panel. */
  onMessage: (role: string) => void; focusTell?: number;
  onMerged?: (m: MergeResult) => void;
  /** The merge order's changes that are merged or left for later; `onPass` leaves one. */
  past: Past[]; onPass: (role: string) => void;
  /** The team's findings; null while unknown. */
  findings: FindingsData | null;
  /** The team runs again, and these agents didn't come back. */
  cut?: CutOffTeam;
  narrow: boolean;
  /** A notice that outlives its page: a task removed from the Findings page, an old session that may still run. */
  onRemoved: (notice: ReactNode) => void;
}) {
  const [startingAgain, setStartingAgain] = useState<string | null>(null); // the team, as this panel stays for the next one
  const startAgain = async (call: (team: string) => Promise<unknown>) => {
    setFailure("");
    setStartingAgain(team);
    await call(team).then(refresh, failed);
    setStartingAgain((t) => (t === team ? null : t));
  };
  const canReturn = map.panes.some((p) => p.can_return);
  const selectedPane = sel?.kind === "agent" ? map.panes.find((p) => p.role === sel.role) ?? bare(sel.role) : null;
  const waitsFor = map.waiting?.find((w) => w.role === selectedPane?.role && !selectedPane.live)?.for ?? null;
  const view = !review && sel?.kind === "view" ? sel.view : null;
  const onSelectAgent = (role: string) => onSelect({ kind: "agent", role });
  const onFindings = (finding: number | null = null) => onSelect({ kind: "findings", finding });
  return (
    <>
      {offline && <div className="panel-offline"><Offline team /></div>}
      {map.unreachable && <div className="panel-away"><Unreachable key={map.unreachable.name} line={map.unreachable} onRetried={refresh} /></div>}
      {failure && <p className="panel-failed" role="alert">{withCode(failure)}</p>}
      {review}
      {!review && model.failed && (selectedPane || view === "overview") && (
        <TeamFailed team={team} agents={model.notStarted.length} failed={model.failed} onChanged={refresh} />
      )}
      {!review && !model.failed && selectedPane && (
        <AgentPanel key={`${team}/${selectedPane.role}`} team={team} pane={waitsFor?.kind === "signin" ? { ...selectedPane, agent: waitsFor.agent } : selectedPane}
          waitsFor={waitsFor} panes={map.panes} limits={map.limits ?? {}} full={full} onFullSize={setFull}
          watchOnly={map.found && !map.run_by_assieme}
          fixes={map.done.filter((r) => (r.agent === selectedPane.role || heldFor(r, selectedPane.role) === selectedPane.role) && r.day === dayKey())}
          waiters={map.waits.filter((x) => x.to === selectedPane.role).map((x) => x.from)}
          failed={failedStart(starting, team, selectedPane.role, map.panes)}
          review={waiting.find((x) => x.team === team && x.role === selectedPane.role) ?? null}
          done={agentFinished(model, selectedPane.role)}
          onFindings={findings?.findings.some((f) => isOpen(f) && f.by === selectedPane.role) ? () => onFindings() : undefined} // its key would hand over the click
          cut={cut} onOpenFixes={onOpenFixes}
          onChanged={refresh} onReview={onReview} answered={answers[`${team}/${selectedPane.role}`]} onAnswered={(a) => onAnswer(selectedPane.role, a)} focusTell={focusTell} delivery={delivery}
          queue={{ order: model.order, past, onSelect: onSelectAgent, onPass }}
          mark={{ on: marks.on.includes(selectedPane.role), toggle: () => marks.toggle(selectedPane.role) }}
          onActivity={() => onSelect({ kind: "view", view: "activity" })} onMerged={onMerged} onNotice={onRemoved} />
      )}
      {!review && sel?.kind === "findings" && (findings ? (
        <Findings key={team} team={team} data={findings} waiting={waiting} open={sel.finding} narrow={narrow}
          onOpen={(finding) => onSelect({ kind: "findings", finding })} onBack={() => onSelect({ kind: "view", view: "overview" })}
          onAddTasks={(drafts) => onAddTasks?.(drafts)} onOpenBoard={() => onSelect({ kind: "view", view: "board" })}
          onReview={(role) => onReview(team, role)} onRemoved={onRemoved} />
      ) : <p className="panel-loading" role="status"><Spinner label={null} />Opening {team}…</p>)}
      {view === "overview" && model.stopped && (
        <div className="panel-empty">
          <h2>{`${map.panes.length === 1 ? map.panes[0].role : `All ${map.panes.length} agents`} stopped at ${map.run?.stopped_at ?? ""}.`.replace(" at .", ".")}</h2>
          {map.run && <p>{[ran(map.run.minutes), `Assieme fixed ${map.run.fixed === 1 ? "1 problem" : `${map.run.fixed} problems`}`,
            map.run.tasks_done && `${map.run.tasks_done === 1 ? "1 task" : `${map.run.tasks_done} tasks`} done`].filter(Boolean).join(" · ")}</p>}
          <div className="panel-empty-buttons">
            <Key kind="primary" disabled={startingAgain === team} onClick={() => void startAgain(canReturn ? teamBringBack : teamStartAgain)}>
              {startingAgain === team ? "Starting…" : canReturn ? "Bring back" : "Start fresh"}</Key>
            <Key onClick={() => onSelect({ kind: "view", view: "activity" })}>Open Activity</Key>
            {canReturn && <MoreMenu label={`More for ${team}`} disabled={startingAgain === team}><StartFresh onSelect={() => void startAgain(teamStartAgain)} /></MoreMenu>}
          </div>
          {findings && <FindingsLine all={findings.findings} onOpen={onFindings} />}
          {/* the stop sheet promised their work stays in their copies, ready to review */}
          <ReadyToReview title="Ready to review" rows={waiting.filter((w) => w.team === team)} onReview={onReview} />
        </div>
      )}
      {view === "overview" && !model.stopped && !model.failed && (
        <TeamOverview team={team} map={map} model={model} findings={findings} waiting={waiting} starting={model.starting} answeredAt={answeredAt}
          onMessage={onMessage} onFindings={onFindings} onNewTask={onNewTask} onOtherApps={() => onOtherApps?.()}
          onRefresh={refresh} onReview={onReview} onOpenFixes={onOpenFixes} cut={cut} onFailed={setFailure} answers={answers} onAnswer={onAnswer}
          onSelectAgent={onSelectAgent} onSeeAll={() => onSelect({ kind: "view", view: "activity" })} />
      )}
      {view === "terminals" && (
        <Terminals team={team} first={map} pollMs={3000} onReview={onReview} onSelect={onSelectAgent}
          checking={Object.fromEntries(map.done.filter((r) => r.agent && r.outcome === "checking").reverse().map((r) => [r.agent!, r]))} />
      )}
      {view === "board" && (
        <Board team={team} pollMs={5000} refreshKey={boardKey} roles={map.nodes.map((n) => n.role)} onNewTask={onNewTask}
          helping={helpedRoles(map)} panes={map.panes} waiting={waiting} findings={findings?.findings}
          onOpenTerminal={onSelectAgent} onReview={onReview} />
      )}
      {view === "activity" && <Activity team={team} roles={map.nodes.map((n) => n.role)} />}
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

/** Paper "Whole team failed to start" (19 Dec): why, what Assieme did, and Choose the folder… or Try again. */
function TeamFailed({ team, agents, failed, onChanged }: { team: string; agents: number; failed: NonNullable<ListModel["failed"]>; onChanged: () => void }) {
  const [note, setNote] = useState("");
  const [busy, setBusy] = useState(false);
  const task = useTask(team);
  const at = clock(new Date(failed.cause.at)); // the steps have no times of their own
  const missing = failed.cause.kind === "project_missing";
  const run = async (call: () => Promise<unknown>) => {
    setBusy(true);
    setNote("");
    try {
      await call();
      onChanged();
    } catch (e) {
      setNote(errorText(e));
    } finally {
      setBusy(false);
    }
  };
  const choose = async () => {
    const folder = await pickFolder().catch(() => null);
    if (folder) await run(() => teamSetProject(team, folder));
  };
  return (
    <div className="agent-panel">
      <div className="overview-head">
        <div className="overview-title"><h2 title={task ?? undefined}>{task ?? team}</h2><p>{agentsCount(agents)}, not started</p></div>
        <Key size="sm" disabled>+ New instruction</Key>
      </div>
      <div className="panel-lower team-failed">
        <div className="panel-card needs" data-testid="card" data-card>
          <div className="card-who needs"><i className="card-dot" /><span>Didn’t start at {at}</span></div>
          <div className="card-big">{missing ? "The project folder isn’t there." : withCode(failed.error ?? "")}</div>
          {missing && <p className="card-sub">{shortPath(failed.project)} was moved, renamed, or is on a disk that isn’t connected. No agent started, and the project’s files are unchanged.</p>}
          {note && <p className="card-note" role="alert">{note}</p>}
          <div className="card-buttons">
            {missing && <Key kind="primary" disabled={busy} onClick={() => void choose()}>Choose the folder…</Key>}
            <Key kind={missing ? "secondary" : "primary"} disabled={busy} onClick={() => void run(() => teamStartAgain(team))}>Try again</Key>
          </div>
        </div>
        {failed.cause.steps.length > 0 && (
          <div className="team-failed-did">
            <h3>What Assieme did</h3>
            <ul className="team-failed-steps" aria-label="What Assieme did">
              {failed.cause.steps.map((x) => <li key={x.text} className={x.state}><time>{at}</time><StatusMark state={x.state} /><span>{withCode(x.text)}</span></li>)}
            </ul>
          </div>
        )}
      </div>
    </div>
  );
}
