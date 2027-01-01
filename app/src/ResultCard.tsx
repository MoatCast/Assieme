// What a finished team hands over (Paper "Main window": "findings and no files changed", "the other three result
// cards"), and the findings block of a team that still runs or has stopped ("Score", "Flow").
import { useState } from "react";
import { agentWork, type AgentWork, type FindingsData, type ReviewWaiting, type TeamFinding, type TeamMap } from "./bridge";
import { cut } from "./FinishedCard";
import { FindingVerdict } from "./Findings";
import { countLine, isOpen, PRIORITY, sorted, unmergedFixes, verdict } from "./findingText";
import { andList, clock, passes, plural, didNotFinish } from "./format";
import { isGroup, type ListModel } from "./listModel";
import { Key, StatusMark, TextAction, withCode } from "./ui";
import { usePoll } from "./usePoll";
import "./ResultCard.css";

const SHOWN = 3; // findings or changes on the card; "Review changes" and "View all findings" open the rest

export default function ResultCard({ team, map, model, data, waiting, onFindings, onReview, onTerminal }: {
  team: string;
  map: TeamMap;
  model: ListModel;
  data: FindingsData | null;
  waiting: ReviewWaiting[];
  onFindings: (finding?: number) => void;
  onReview: (role: string) => void;
  onTerminal: (role: string) => void;
}) {
  const mine = waiting.filter((w) => w.team === team);
  const finished = model.done.flatMap((x) => (isGroup(x) ? x.rows : [x])).filter((r) => r.pose !== "exited").map((r) => r.role);
  // the changes' task titles too, also a stopped agent's
  const roles = [...new Set([...finished, ...mine.map((w) => w.role)])];
  const key = `${team}/${roles.join()}`;
  const [read, setRead] = useState<{ key: string; work: (AgentWork & { role: string })[] } | null>(null);
  usePoll(async (live) => {
    const work = await Promise.all(roles.map((role) => agentWork(team, role).then((w) => ({ ...w, role }),
      () => ({ role, task: null, part: null, summary: null, finished_at: null }))));
    if (live()) setRead({ key, work });
  }, 5000, [key], roles.length > 0);

  // latest finish first; a time later than now is yesterday's. One that finished without a report: its last activity.
  const now = clock(new Date());
  const when = (at: string | null) => (at ? `${at > now ? 0 : 1} ${at}` : "");
  const lastActive = (role: string) => {
    const s = map.panes.find((p) => p.role === role)?.since_s ?? null;
    return s === null ? null : clock(new Date(Date.now() - s * 1000));
  };
  const reports = read?.key === key ? read.work : [];
  const work = reports.filter((w) => finished.includes(w.role)).map((w) => ({ ...w, finished_at: w.finished_at ?? lastActive(w.role) })).sort((a, b) => when(b.finished_at).localeCompare(when(a.finished_at)));

  const changes = mine.reduce((n, w) => n + w.ahead, 0);
  const open = sorted(data?.findings.filter(isOpen) ?? []);
  if (!data && !changes) return null; // nothing is known about what the team did

  const unchanged = !changes && data?.files_changed === false ? " · No files changed" : "";
  const headline = changes
    ? `${plural(changes, "change")} to review${open.length ? ` · ${plural(open.length, "finding")} open` : ""}`
    : `${countLine(open)}${unchanged}`;
  const quiet = !changes && !open.length;
  const closing = quiet ? work.find((w) => w.summary) : undefined;
  const terminal = closing?.role ?? work[0]?.role ?? finished[0];
  const reviewRole = model.order[0]?.roles[0] ?? mine[0]?.role;
  const order = model.order.flatMap((s) => s.roles);
  const place = (role: string) => (order.includes(role) ? order.indexOf(role) : order.length);
  const rows = [...mine].sort((a, b) => place(a.role) - place(b.role));
  const title = (role: string) => reports.find((w) => w.role === role)?.task?.trim();
  const fixes = unmergedFixes(data?.findings ?? [], mine.map((w) => w.role)).filter((f) => f.priority === "high").length;

  const todo = map.tasks?.todo ?? [];
  const named = todo.length > 2 ? [...todo.slice(0, 2), `${todo.length - 2} more`] : todo;

  return (
    <section className="result" aria-label="Result">
      <div className="result-card">
        <div className="result-head">
          <div className="result-words">
            {work[0]?.finished_at && <p className="result-finished">Finished at {work[0].finished_at}</p>}
            <h3>{headline}</h3>
            {todo.length > 0 && <p className="result-note result-todo">{todo.length} of {plural(map.tasks!.total, "task")} {todo.length === 1 ? "is" : "are"} still in To do: {andList(named)}</p>}
            {fixes > 0 && <p className="result-note">Includes {plural(fixes, "high priority fix", "high priority fixes")}, not merged yet</p>}
          </div>
          <div className="result-keys">
            {open.length > 0 && <Key kind={changes ? "secondary" : "primary"} onClick={() => onFindings()}>View all findings</Key>}
            {changes > 0 && <Key kind="primary" onClick={() => onReview(reviewRole)}>Review changes</Key>}
            {quiet && terminal && <Key onClick={() => onTerminal(terminal)}>Open {terminal}’s terminal</Key>}
          </div>
        </div>
        {closing && (
          <div className="result-summary">
            <code>{closing.role}</code>
            <p>“{withCode(cut(closing.summary!, 300))}”</p>
          </div>
        )}
        {changes > 0 ? (
          <>
            <ul className="result-changes">
              {rows.slice(0, SHOWN).map((w) => (
                <li key={w.role}>
                  <code>{w.role}</code>
                  <span className="result-change">
                    <span>{title(w.role) || plural(w.ahead, "change")}</span>
                    {w.files && <small>{plural(w.files.length, "file")}</small>}
                  </span>
                  <Tests tests={w.tests} />
                </li>
              ))}
            </ul>
            {rows.length > SHOWN && <p className="result-more">{rows.length - SHOWN} more</p>}
          </>
        ) : open.length > 0 && (
          <ul className="result-findings">
            {open.slice(0, SHOWN).map((f) => <li key={f.id}><FindingItem finding={f} onOpen={onFindings} /></li>)}
          </ul>
        )}
      </div>
    </section>
  );
}

function Tests({ tests }: { tests: ReviewWaiting["tests"] }) {
  if (!tests) return null;
  const [mark, text] = tests.state === "bad" && !didNotFinish(tests) ? ["failed" as const, tests.failed ? `${plural(tests.failed, "test")} failed` : "Tests failed"]
    : passes(tests) ? ["done" as const, "Tests pass"]
    : ["pending" as const, tests.state === "bad" ? "Some tests did not finish" : tests.none_ran ? "No test ran"
      : tests.tested === "earlier" ? "Tests passed earlier" : "Tested on its own branch only"];
  return (
    <span className="result-tests">
      <StatusMark state={mark} />
      {text}
    </span>
  );
}

/** One open finding in the result card: its priority, title and place, what it means and who confirmed it. */
function FindingItem({ finding: f, onOpen }: { finding: TeamFinding; onOpen: (id: number) => void }) {
  return (
    <div className="finding-item card">
      <span className={`finding-priority ${f.priority}`}>{PRIORITY[f.priority]}</span>
      <div className="finding-text">
        <button type="button" onClick={() => onOpen(f.id)}>{f.title} ›</button>
        <code>{f.file}, line {f.line}</code>
        <p>{f.explanation}</p>
      </div>
      <FindingVerdict finding={f} />
    </div>
  );
}

/** The open high priority findings on Team overview, at most three, each a row that opens it; null without one. The Findings
 *  row in the list counts the rest. */
export function HighFindings({ all, onOpen }: { all: TeamFinding[]; onOpen: (id: number) => void }) {
  const high = sorted(all.filter((f) => isOpen(f) && f.priority === "high")).slice(0, SHOWN);
  if (!high.length) return null;
  return (
    <ul className="findings-block" aria-label="High priority findings">
      {high.map((f) => {
        const v = verdict(f);
        return (
          <li key={f.id}>
            {/* The spaces are not drawn; they keep the columns apart for a screen reader. */}
            <button type="button" className="finding-item" onClick={() => onOpen(f.id)}>
              <span className="finding-priority high">High priority</span>{" "}
              <span className="finding-title">{f.title}</span>{" "}
              <code>{f.file}, line {f.line}</code>{" "}
              <span className={v.mute ? "finding-verdict mute" : "finding-verdict"}>
                <span className="slot">{v.mark && <StatusMark state={v.mark} />}</span>
                <span>{v.short}</span>
              </span>
            </button>
          </li>
        );
      })}
    </ul>
  );
}

/** "3 findings · 1 high priority" on a stopped team's page, with the way to the Findings page; null without an open one. */
export function FindingsLine({ all, onOpen }: { all: TeamFinding[]; onOpen: () => void }) {
  const open = all.filter(isOpen);
  if (!open.length) return null;
  return (
    <div className="findings-line">
      <span>{countLine(open)}</span>
      <TextAction size="sm" onClick={onOpen}>View all findings ›</TextAction>
    </div>
  );
}
