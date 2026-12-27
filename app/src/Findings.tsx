// The Findings page (Paper "Main window", the "Findings" frames): the list on the left, one finding on the right,
// and what can be done with it at the foot.
import { useEffect, useRef, useState, type ReactNode } from "react";
import {
  boardAdd, boardRemove, boardUndo, findingIgnore, findingStep, findingsList, isNotAvailableYet, terminalOpenFile,
  type BoardStatus, type FindingCheck, type FindingStep, type FindingsData, type FindingTask, type Pane, type ReviewWaiting, type TaskDraft, type TeamFinding,
} from "./bridge";
import { askCheck, atTime, closedByYou, confirmation, countLine, isOpen, lastFix, PRIORITY, sorted, stamp, taskDraft, verdict } from "./findingText";
import { errorText, plural } from "./format";
import { tickStep } from "./GettingStarted";
import { StepPane, type OpenStep } from "./ReviewDiff";
import { Checkbox, IconButton, Key, Notice, StatusMark, TextAction } from "./ui";
import { useQueuedPoll } from "./usePoll";
import "./Findings.css";

const POLL_MS = 5000;
const UNDO_MS = 30_000; // as the Board's removal notice
// the Board's column names; not imported, so the page doesn't pull in the Board
const COLUMN: Record<BoardStatus, string> = { todo: "To do", doing: "Doing", review: "Review", done: "Done" };

const refreshers = new Set<() => void>();
/** Reads every team's findings on screen again, after a change made elsewhere. */
export const refreshFindings = () => refreshers.forEach((poll) => poll());

/** The team's findings, read again every 5 s. `null` while unknown, and on a service without findings. */
export function useFindings(team: string): FindingsData | null {
  const [read, setRead] = useState<{ team: string; data: FindingsData } | null>(null);
  const poll = useQueuedPoll(async (live) => {
    try {
      const data = await findingsList(team);
      if (live()) setRead({ team, data });
    } catch (e) {
      if (live() && isNotAvailableYet(e)) {
        setRead(null);
        return false;
      }
    }
  }, POLL_MS, [team], !!team);
  useEffect(() => {
    refreshers.add(poll);
    return () => void refreshers.delete(poll);
  }, [poll]);
  return (read?.team === team && read.data) || null;
}

/** "✓ Confirmed by reviewer" and the like. */
export function FindingVerdict({ finding }: { finding: TeamFinding }) {
  const v = verdict(finding);
  return (
    <span className={v.mute ? "finding-verdict mute" : "finding-verdict"}>
      {v.mark && <StatusMark state={v.mark} />}
      <span>{v.pre}{v.role && <code>{v.role}</code>}{v.post}</span>
    </span>
  );
}

export default function Findings({ team, data, panes, waiting, open, narrow, onOpen, onBack, onAddTasks, onOpenBoard, onReview, onRemoved }: {
  team: string;
  data: FindingsData;
  panes: Pane[];
  waiting: ReviewWaiting[];
  /** The finding the person chose. */
  open: number | null;
  narrow: boolean;
  onOpen: (finding: number | null) => void;
  onBack: () => void;
  /** `addAgent`: no agent can edit files, so one is added first. */
  onAddTasks: (drafts: TaskDraft[], addAgent?: boolean) => void;
  onOpenBoard: () => void;
  onReview: (role: string) => void;
  /** A notice about a removed task, held by the window so it stays while the page is left. */
  onRemoved: (notice: ReactNode) => void;
}) {
  const busy = useRef(false); // a second click before React re-renders must not add them again
  // Being given to an agent: shown as they were until the findings say who was told, since "wasn't told" would be untrue.
  const [fixing, setFixing] = useState<TeamFinding[]>([]);
  const items = sorted(data.findings.map((f) => fixing.find((x) => x.id === f.id) ?? f));
  const openOnes = items.filter(isOpen);
  const chosenByPerson = items.find((f) => f.id === open);
  // the finding on show stays through polls, also when a more urgent one arrives
  const kept = useRef<number | null>(null);
  const current = chosenByPerson ?? items.find((f) => f.id === kept.current) ?? items[0];
  kept.current = current?.id ?? null;
  const shown = narrow && !chosenByPerson ? undefined : current;

  const [ticked, setTicked] = useState<ReadonlySet<number>>(new Set());
  const choosable = (f: TeamFinding) => isOpen(f) && !f.task;
  const chosen = items.filter((f) => ticked.has(f.id) && choosable(f));
  useEffect(() => { // one that got a task or was fixed stays unticked, also if it opens again
    setTicked((t) => {
      const still = [...t].filter((id) => items.some((f) => f.id === id && choosable(f)));
      return still.length === t.size ? t : new Set(still);
    });
  }, [data, fixing]); // eslint-disable-line react-hooks/exhaustive-deps
  const tick = (id: number, on: boolean) => setTicked((t) => {
    const next = new Set(t);
    if (on) next.add(id);
    else next.delete(id);
    return next;
  });

  const [error, setError] = useState("");
  useEffect(() => setError(""), [current?.id]);
  const failed = (e: unknown) => setError(errorText(e));
  const ignore = async (ids: number[], on: boolean) => {
    setError("");
    try {
      for (const id of ids) await findingIgnore(team, id, on);
      if (on) setTicked(new Set());
    } catch (e) {
      failed(e);
    } finally {
      refreshFindings();
    }
  };
  const running = panes.filter((p) => p.state !== "exited");
  useEffect(() => { if (!busy.current) setFixing([]); }, [data]);
  const fix = async (fs: TeamFinding[]) => {
    if (busy.current) return;
    busy.current = true;
    setFixing(fs);
    setError("");
    const why = new Set<string>();
    for (const f of fs) {
      const { title, notes, fixer, confirmedBy } = taskDraft(f);
      const ask = running.some((p) => p.role === confirmedBy) && askCheck(confirmedBy, fixer);
      try {
        await boardAdd(team, title, fixer, [notes, ask].filter(Boolean).join(" "), f.id);
      } catch (e) {
        why.add(errorText(e));
      }
    }
    busy.current = false;
    if (why.size) {
      setError([...why].join(" "));
      setFixing([]);
    }
    if (why.size < fs.length) void tickStep("board");
    refreshFindings();
  };
  const remove = async (f: TeamFinding, task: FindingTask) => {
    setError("");
    try {
      const { told } = await boardRemove(team, task.id);
      const title = `Fix: ${f.title}`; // shortcut: the title Assieme filled in; a title the person edited isn't known here
      const stopped = !!task.role && told === "now";
      const undo = () => {
        onRemoved(null);
        boardUndo(team, task.id).then(refreshFindings, (e) =>
          onRemoved(<Notice key={Date.now()} state="failed" onDone={() => onRemoved(null)}>{errorText(e)}</Notice>));
      };
      onRemoved(
        <Notice key={Date.now()} ms={UNDO_MS} onDone={() => onRemoved(null)} action={<TextAction size="sm" onClick={undo}>{stopped ? "Put it back" : "Undo"}</TextAction>}>
          {stopped
            ? <>Removed “{title}”. <code>{task.role}</code> stopped this task. Its edits stay in its copy.</>
            : `Removed “${title}”.`}
        </Notice>);
      refreshFindings();
    } catch (e) {
      failed(e);
    }
  };

  // ---- recorded steps
  const [steps, setSteps] = useState<Record<string, FindingStep | null>>({});
  useEffect(() => {
    if (!shown) return;
    let gone = false;
    shown.checks.forEach((_, i) => void findingStep(team, shown.id, i).then(
      (step) => { if (!gone) setSteps((s) => ({ ...s, [`${shown.id}:${i}`]: step })); }, () => {}));
    return () => { gone = true; };
  }, [team, shown?.id, shown?.checks.length]); // eslint-disable-line react-hooks/exhaustive-deps
  const [step, setStep] = useState<OpenStep | null>(null);
  const openStep = (s: FindingStep) => setStep({ title: s.title, command: s.command, output: s.output, at: s.at, n: s.step, when: null });

  // ---- focus: back to the step's button, and in a narrow window between the list and the open finding
  const root = useRef<HTMLDivElement>(null);
  const back = useRef<HTMLButtonElement>(null);
  const stepFrom = useRef<number | null>(null);
  useEffect(() => {
    if (step) stepFrom.current = step.n;
    else if (stepFrom.current !== null) {
      root.current?.querySelector<HTMLElement>(`[data-step="${stepFrom.current}"]`)?.focus();
      stepFrom.current = null;
    }
  }, [step]);
  const was = useRef(open);
  useEffect(() => {
    const before = was.current;
    was.current = open;
    if (!narrow || before === open) return;
    if (open !== null) back.current?.focus();
    else root.current?.querySelector<HTMLElement>(`[data-finding="${before}"]`)?.focus();
  }, [open, narrow]);

  if (step) return <div className="review findings-step"><StepPane step={step} back="Findings" onBack={() => setStep(null)} /></div>;

  const listOnly = narrow && !shown;
  const high = openOnes.filter((f) => f.priority === "high").length;
  const subtitle = [high && `${high} high priority`, openOnes.length && `${openOnes.filter(confirmation).length} confirmed`,
    data.files_changed === false && "No files changed"].filter(Boolean).join(" · ");
  return (
    <div ref={root} className="findings" data-narrow={narrow || undefined}>
      <header className="findings-head">
        {narrow && shown ? (
          <>
            <button ref={back} type="button" className="findings-back" onClick={() => onOpen(null)}>‹ Findings</button>
            <span className="findings-sep" aria-hidden="true">/</span>
            <strong>{items.indexOf(shown) + 1} of {items.length}</strong>
          </>
        ) : (
          <>
            <button type="button" className="findings-back" onClick={onBack}>‹ Team overview</button>
            <span className="findings-sep" aria-hidden="true">/</span>
            <strong>Findings</strong>
          </>
        )}
      </header>
      <div className="findings-body">
        {!(narrow && shown) && (
          <div className="findings-list">
            <div className="findings-count">
              <h2>{countLine(openOnes).split(" · ")[0]}</h2>
              {subtitle && <p>{subtitle}</p>}
              {items.length === 0 && <p>Findings from your agents appear here.</p>}
            </div>
            <ul aria-label="Findings">
              {items.map((f) => (
                <li key={f.id} className={f === current ? "selected" : undefined}>
                  <span className="findings-tick">
                    {choosable(f) && <Checkbox checked={ticked.has(f.id)} onChange={(on) => tick(f.id, on)} aria-label={`Choose ${f.title}`} />}
                  </span>
                  <button type="button" className="finding-row" data-finding={f.id} aria-current={f === shown ? "true" : undefined}
                    onClick={() => onOpen(f.id)}>
                    <span className={`finding-priority ${f.priority}`}>{PRIORITY[f.priority]}</span>
                    <span className="finding-text">
                      <span className="finding-title">{f.title}</span>
                      <code className="finding-place">{f.file}, line {f.line}</code>
                      {f.state !== "ignored" && <FindingVerdict finding={f} />}
                      {f.state !== "ignored" && f.task && (
                        <span className="finding-on-board">
                          Task: {COLUMN[f.task.status]}{f.task.role && <>, <code>{f.task.role}</code></>}
                          {isOpen(f) && (f.task.discarded_ms != null ? " · fix discarded"
                            : f.task.role && f.task.told_ms == null && ["question", "paused", "brief", "unsent_text", "no_brief", "not_running"].includes(f.task.told)
                              && " not told yet")}
                        </span>
                      )}
                    </span>
                  </button>
                  {f.state === "ignored" && (
                    <span className="finding-ignored">Ignored by you <TextAction size="sm" onClick={() => void ignore([f.id], false)}>Undo</TextAction></span>
                  )}
                </li>
              ))}
            </ul>
          </div>
        )}
        {shown && <Detail key={shown.id} finding={shown} steps={steps} onStep={openStep}
          onOpenFile={(address) => { setError(""); void terminalOpenFile(address, shown.file, shown.line).catch(failed); }} />}
      </div>
      {error && <p className="findings-error" role="alert">{error}</p>}
      <Foot chosen={narrow && shown ? [] : chosen} current={listOnly ? undefined : current} team={team} waiting={waiting}
        fixing={fixing.length > 0} noEditor={running.length > 0 && running.every((p) => p.edits === false)} onFix={(fs) => void fix(fs)}
        onAdd={(fs, addAgent) => onAddTasks(fs.map(taskDraft), addAgent)} onIgnore={(fs) => void ignore(fs.map((f) => f.id), true)}
        onClear={() => setTicked(new Set())} onOpenBoard={onOpenBoard} onReview={onReview} onRemove={(f, t) => void remove(f, t)} />
    </div>
  );
}

/** Who did what, one entry per check. */
const did = (c: FindingCheck): ReactNode => {
  const by = <code>{c.by}</code>;
  if (c.result === "confirmed") return <>{by} confirmed it<StatusMark state="done" /></>;
  if (c.result === "not_reproduced") return <>{by} could not reproduce it</>;
  return c.result === "fixed" ? <>Fix checked by {by}</> : <>Not fixed, checked by {by}</>;
};

function Detail({ finding: f, steps, onStep, onOpenFile }: {
  finding: TeamFinding;
  steps: Record<string, FindingStep | null>;
  onStep: (step: FindingStep) => void;
  onOpenFile: (address: string) => void;
}) {
  return (
    <div className="finding-detail">
      <div className="finding-about">
        <p className={`finding-priority ${f.priority}`}>{PRIORITY[f.priority]} priority</p>
        <h3>{f.title}</h3>
        <p>{f.explanation}</p>
      </div>
      {(f.code || f.address) && (
        <div className="finding-code">
          <div className="finding-code-head">
            <code>{f.file}</code>
            {f.address && <IconButton icon="editor" onClick={() => onOpenFile(f.address!)} />}
          </div>
          {f.code && (
            <div className="finding-code-lines" role="region" aria-label={f.file} tabIndex={0}>
              <pre>{f.code.lines.map((line, i) => (
                <span key={i}><i>{f.code!.from + i}</i>{line}{"\n"}</span>
              ))}</pre>
            </div>
          )}
        </div>
      )}
      <div className="finding-checks">
        <h4>Who checked it</h4>
        <div className="finding-check">
          <span className="finding-when">{stamp(f.at_ms)}</span>
          <p><code>{f.by}</code> found it</p>
        </div>
        {f.checks.map((c, i) => {
          const s = steps[`${f.id}:${i}`];
          return (
            <div key={i} className="finding-check">
              <span className="finding-when">{stamp(c.at_ms)}</span>
              <div>
                <p>{did(c)}</p>
                {c.evidence && <p className="finding-quote">“{c.evidence}”</p>}
                {s && (
                  <p className="finding-step">
                    <button type="button" data-step={s.step} onClick={() => onStep(s)}>Step {s.step}</button> · {s.at} · <code>{s.program}</code>
                  </p>
                )}
                {s === null && <p className="finding-step">No recorded step</p>}
              </div>
            </div>
          );
        })}
      </div>
    </div>
  );
}

/** Why a task's agent hasn't been told, or when it was. */
function toldLine(task: FindingTask): ReactNode {
  if (!task.role) return null;
  const role = <code>{task.role}</code>;
  if (task.told_ms != null) return <> {role} was told {atTime(task.told_ms)}.</>;
  if (task.status !== "todo") return null;
  switch (task.told) {
    case "question": return <> {role} is told after you answer its question.</>;
    case "paused": return <> {role} is told when it carries on.</>;
    case "brief": return <> {role} is told once it has its brief.</>;
    case "unsent_text": return <> {role} is told once you send or clear your text in its terminal.</>;
    case "no_brief": return <> {role} never got its brief, so it wasn't told. Restart it first.</>;
    case "not_running": return <> {role} isn't running, so it wasn't told.</>;
    default: return null;
  }
}

/** What to do with these open findings: the agent that suits each fixes it, or the person chooses one. */
function FixFoot({ findings, ticked, fixing, noEditor, onFix, onAdd, onIgnore, onClear }: {
  findings: TeamFinding[]; ticked: boolean; fixing: boolean; noEditor: boolean;
  onFix: (findings: TeamFinding[]) => void; onAdd: (findings: TeamFinding[], addAgent?: boolean) => void;
  onIgnore: (findings: TeamFinding[]) => void; onClear: () => void;
}) {
  const n = findings.length;
  const them = n === 1 ? "it" : n === 2 ? "both" : "them";
  const fixers = [...new Set(findings.map((f) => f.fixer))];
  const ready = fixers.every(Boolean);
  return (
    <footer className="findings-foot fix">
      <div className="actions">
        <TextAction onClick={() => onIgnore(findings)}>{ticked ? `Ignore ${plural(n, "finding")}` : "Ignore this finding"}</TextAction>
        {ticked && <TextAction onClick={onClear}>Clear selection</TextAction>}
      </div>
      <div className="next">
        {!ready && noEditor && <p>No agent in this team can edit files.</p>}
        <div className="actions">
          {ready ? (
            <>
              <TextAction onClick={() => onAdd(findings)}>Choose another agent…</TextAction>
              <Key kind="primary" disabled={fixing} onClick={() => onFix(findings)}>
                {fixers.length > 1 ? `Have ${fixers.length} agents fix them` : `Have ${fixers[0]} fix ${them}`}
              </Key>
            </>
          ) : noEditor ? <Key kind="primary" onClick={() => onAdd(findings, true)}>+ Add agent to fix {them}</Key>
            : <Key kind="primary" onClick={() => onAdd(findings)}>{ticked ? `Add ${plural(n, "task")}…` : "Add task…"}</Key>}
        </div>
      </div>
    </footer>
  );
}

function Foot({ chosen, current, team, waiting, fixing, noEditor, onFix, onAdd, onIgnore, onClear, onOpenBoard, onReview, onRemove }: {
  chosen: TeamFinding[]; current: TeamFinding | undefined; team: string; waiting: ReviewWaiting[]; fixing: boolean; noEditor: boolean;
  onFix: (findings: TeamFinding[]) => void; onAdd: (findings: TeamFinding[], addAgent?: boolean) => void; onIgnore: (findings: TeamFinding[]) => void; onClear: () => void;
  onOpenBoard: () => void; onReview: (role: string) => void; onRemove: (finding: TeamFinding, task: FindingTask) => void;
}) {
  const row = (left: ReactNode, leftNote: ReactNode, note: ReactNode, key: ReactNode) => (
    <footer className="findings-foot">
      {leftNote && <p className="left-note">{leftNote}</p>}
      <span className="left">{left}</span><p className="note">{note}</p><span className="key">{key}</span>
    </footer>
  );
  const fixes = { fixing, noEditor, onFix, onAdd, onIgnore, onClear };
  if (chosen.length) return <FixFoot findings={chosen} ticked {...fixes} />;
  if (!current || current.state === "ignored") return null;
  const { task } = current;
  if (current.state === "open") {
    if (!task) return <FixFoot findings={[current]} ticked={false} {...fixes} />;
    const discarded = task.discarded_ms != null && task.status === "todo" ? task.discarded_ms : null;
    const stops = discarded === null && task.role && task.told_ms != null && (task.status === "todo" || task.status === "doing");
    return row(<TextAction onClick={() => onRemove(current, task)}>Remove task</TextAction>,
      stops ? <><code>{task.role}</code> stops this task. Its edits stay in its copy.</> : null,
      discarded === null ? <>The task is in {COLUMN[task.status]} on the Board.{toldLine(task)}</>
        : `You discarded the fix ${atTime(discarded)}, so this finding is open again. Its task is back in To do.`,
      <Key onClick={onOpenBoard}>Open Board</Key>);
  }
  const fix = lastFix(current);
  const closed = closedByYou(current);
  const toReview = waiting.some((w) => w.team === team && w.role === task?.role);
  return row(null, null, !closed && (
    <>
      {task?.role && task.finished_ms != null && <><code>{task.role}</code> finished the fix {atTime(task.finished_ms)}. </>}
      {fix?.result === "fixed" ? <><code>{fix.by}</code> checked it {atTime(fix.at_ms)}.</> : "No other agent has checked it."}
    </>
  ), toReview
    ? <Key kind="primary" onClick={() => onReview(task!.role!)}>Review changes</Key>
    : <Key onClick={onOpenBoard}>Open Board</Key>);
}
