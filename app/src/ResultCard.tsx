// What a finished team hands over (Paper "Main window": "findings and no files changed", "the other two result cards"),
// and the one findings line of a team that still runs or has stopped ("Score view", "Flow view").
import { useState } from "react";
import { agentWork, type AgentWork, type FindingsData, type ReviewWaiting, type TeamFinding, type TeamMap } from "./bridge";
import { cut } from "./FinishedCard";
import { FindingVerdict } from "./Findings";
import { countLine, isOpen, PRIORITY, sorted } from "./findingText";
import { clock, plural } from "./format";
import { isGroup, type ListModel } from "./listModel";
import { Key, TextAction, withCode } from "./ui";
import { usePoll } from "./usePoll";
import "./ResultCard.css";

const SHOWN = 2;

export default function ResultCard({ team, map, model, data, waiting, onFindings, onReview, onTerminal }: {
  team: string;
  map: TeamMap;
  model: ListModel;
  data: FindingsData | null;
  waiting: ReviewWaiting[];
  onFindings: () => void;
  onReview: (role: string) => void;
  onTerminal: (role: string) => void;
}) {
  const roles = model.done.flatMap((x) => (isGroup(x) ? x.rows : [x])).filter((r) => r.pose !== "exited").map((r) => r.role);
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
  const work = read?.key === key ? read.work.map((w) => ({ ...w, finished_at: w.finished_at ?? lastActive(w.role) })).sort((a, b) => when(b.finished_at).localeCompare(when(a.finished_at))) : [];

  const mine = waiting.filter((w) => w.team === team);
  const changes = mine.reduce((n, w) => n + w.ahead, 0);
  const open = sorted(data?.findings.filter(isOpen) ?? []);
  if (!data && !changes) return null; // nothing is known about what the team did

  const unchanged = !changes && data?.files_changed === false ? " · No files changed" : "";
  const headline = changes
    ? `${plural(changes, "change")} to review${open.length ? ` · ${plural(open.length, "finding")} open` : ""}`
    : `${countLine(open)}${unchanged}`;
  const quiet = !changes && !open.length;
  const closing = quiet ? work.find((w) => w.summary) : undefined;
  const terminal = closing?.role ?? work[0]?.role ?? roles[0];
  const reviewRole = model.order[0]?.roles[0] ?? mine[0]?.role;

  return (
    <section className="result" aria-label="Result">
      <div className="result-card">
        <div className="result-head">
          <div className="result-words">
            {work[0]?.finished_at && <p className="result-finished">Finished at {work[0].finished_at}</p>}
            <h3>{headline}</h3>
          </div>
          <div className="result-keys">
            {open.length > 0 && <Key kind={changes ? "secondary" : "primary"} onClick={onFindings}>View all findings</Key>}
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
        {open.length > 0 && (
          <ul className="result-findings">
            {open.slice(0, SHOWN).map((f) => (
              <li key={f.id}>
                <span className={`finding-priority ${f.priority}`}>{PRIORITY[f.priority]}</span>
                <span className="result-finding">
                  <span>{f.title}</span>
                  <code>{f.file}, line {f.line}</code>
                </span>
                <FindingVerdict finding={f} />
              </li>
            ))}
          </ul>
        )}
      </div>
    </section>
  );
}

/** "3 findings · 1 high priority", with the way to the Findings page; nothing without an open one. */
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
