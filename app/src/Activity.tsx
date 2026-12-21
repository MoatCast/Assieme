import { Fragment, useState } from "react";
import { activityList, heldSendNow, type ActivityRow } from "./bridge";
import { didText } from "./FixRow";
import { dayKey, errorText, tokens, upperFirst } from "./format";
import { UndoButton } from "./UndoButton";
import { AssiemeBadge, Key, MenuButton, MenuHeading, MenuItem, Segmented, StatusMark, withCode } from "./ui";
import "./Activity.css";
import { usePoll } from "./usePoll";

const CHEVRON = <svg className="chevron" width="12" height="12" viewBox="0 0 12 12" fill="none" stroke="var(--color-text-soft)" strokeWidth="1.5"
  strokeLinecap="round" strokeLinejoin="round" aria-hidden="true"><path d="M3 4.5 6 7.5l3-3" /></svg>;
const FILTERS = [{ value: "all", label: "All" }, { value: "you", label: "By you" }, { value: "auto", label: "By Assieme" }] as const;
type Filter = (typeof FILTERS)[number]["value"];

function dayLabel(day: string, now = new Date()) {
  const yesterday = new Date(now);
  yesterday.setDate(now.getDate() - 1);
  if (day === dayKey(now)) return "Today";
  if (day === dayKey(yesterday)) return "Yesterday";
  const [y, m, d] = day.split("-").map(Number);
  return new Date(y, m - 1, d).toLocaleDateString("en-GB", { day: "numeric", month: "short" }); // "8 Nov", as the sidebar says
}

/** Assieme's own fixes: the problem as measured → what it did, then the outcome. */
const isFix = (r: ActivityRow) => r.by === "auto" && ["nudge", "compact", "tell", "quiet"].includes(r.action);

/** The agent's name reads as code wherever it appears in a sentence. */
function withAgent(text: string, agent: string | null) {
  const at = agent ? text.indexOf(agent) : -1;
  if (!agent || at < 0) return text;
  return <>{text.slice(0, at)}<code>{agent}</code>{text.slice(at + agent.length)}</>;
}

function Tag({ row }: { row: ActivityRow }) {
  if (!row.outcome) return null;
  const mark = row.outcome === "checking" ? "checking" : row.outcome === "fixed" ? "done" : row.outcome === "still_stuck" ? "needs" : null;
  const text = row.outcome === "checking" ? `Checking${row.check_until ? ` until ${row.check_until}` : ""}`
    : row.outcome === "fixed" ? `Fixed${row.measured?.tokens ? `: about ${tokens(row.measured.tokens)} tokens saved` : ""}`
    : row.outcome === "stopped" ? "Stopped" : "Still stuck";
  return <span className={`activity-tag ${row.outcome}`}>{mark && <StatusMark state={mark} />}{text}</span>;
}

function Lines({ row }: { row: ActivityRow }) {
  if (!isFix(row)) return <><span className="activity-title">{withAgent(row.title, row.agent)}</span>{row.reason && <span className="activity-sub">{row.reason}</span>}</>;
  const m = row.measured;
  const stuck = row.action === "nudge" && m?.minutes != null && row.agent ? `made no progress for ${m.minutes} min` : "";
  const sentence = m?.what ? `${upperFirst(m.what)}.` : row.reason;
  return (
    <>
      <span className="activity-title" data-testid="fix-text">
        {stuck ? <><code>{row.agent}</code> {stuck} → Assieme {didText(row)}</> : withAgent(row.title, row.agent)}
      </span>
      {(sentence || row.outcome) && <span className="activity-sub">{sentence && <span>{sentence}</span>}<Tag row={row} /></span>}
    </>
  );
}

export default function Activity({ team, pollMs = 10000 }: { team: string | null; pollMs?: number }) {
  const [filter, setFilter] = useState<Filter>("all");
  const [agent, setAgent] = useState<string | null>(null);
  const [rows, setRows] = useState<ActivityRow[] | null>(null);
  const [failed, setFailed] = useState(false);
  const [notes, setNotes] = useState<Record<string, string>>({});
  const [tick, setTick] = useState(0);

  usePoll(async (live) => {
    try {
      const r = await activityList(team, filter);
      if (live()) { setRows(r.rows); setFailed(false); }
    } catch {
      if (live()) setFailed(true); // an earlier list stays on screen
    }
  }, pollMs, [team, filter, tick]);

  const agents = [...new Set([...(rows ?? []).map((r) => r.agent).filter((a): a is string => !!a), ...(agent ? [agent] : [])])].sort();
  const shown = (rows ?? []).filter((r) => !agent || r.agent === agent);
  const days = new Map<string, ActivityRow[]>();
  for (const r of shown) days.set(r.day, [...(days.get(r.day) ?? []), r]);
  const note = (r: ActivityRow, text: string) => r.id && setNotes((n) => ({ ...n, [r.id!]: text }));

  const sendNow = async (r: ActivityRow) => {
    if (!team || !r.held_for) return;
    try {
      const { sent, detail } = await heldSendNow(team, r.held_for);
      note(r, [(sent || !detail) && (sent === 1 ? "1 held message sent." : `${sent} held messages sent.`), detail].filter(Boolean).join(" "));
      setTick((t) => t + 1);
    } catch (e) {
      note(r, errorText(e));
    }
  };

  return (
    <div className="activity">
      <div className="activity-head">
        <div>
          <h1>Activity</h1>
          <p>What agents, you and Assieme did, and why. Undo stays on its row for 24 hours; an answer can be undone until the agent reads it.</p>
        </div>
        <div className="activity-filters">
          <Segmented label="Show" options={[...FILTERS]} value={filter} onChange={setFilter} />
          {/* The Dropdown's look with the menu heading Paper draws ("Show activity for"), which Dropdown has no room for. */}
          <div className="ui-dropdown inline">
            <MenuButton className="ui-dropdown-field" align="end" ariaLabel="Agent filter"
              label={<><span className="value">{agent ? <code>{agent}</code> : "All agents"}</span>{CHEVRON}</>}>
              <MenuHeading>Show activity for</MenuHeading>
              <MenuItem checked={agent === null} onSelect={() => setAgent(null)}>All agents</MenuItem>
              {agents.map((a) => <MenuItem key={a} mono checked={agent === a} onSelect={() => setAgent(a)}>{a}</MenuItem>)}
            </MenuButton>
          </div>
        </div>
      </div>
      <div className="activity-body">
        {rows === null && !failed && <p className="activity-empty">Loading activity…</p>}
        {rows === null && failed && <p className="activity-error" role="alert">Activity can’t be read. Assieme’s background service isn’t answering.</p>}
        {rows && shown.length === 0 && <p className="activity-empty">No activity yet.</p>}
        {[...days].map(([day, list]) => (
          <Fragment key={day}>
            <div className="activity-day-name">{dayLabel(day)}</div>
            {list.map((r, i) => (
              <div className="activity-row" key={r.id ?? `${day}-${i}`} data-testid={`row-${r.id ?? i}`}>
                <span className="activity-at">{r.at}</span>
                <span className="activity-mark">{r.by === "auto" && <AssiemeBadge />}</span>
                <div className="activity-text">
                  <Lines row={r} />
                  {r.id && notes[r.id] && <span className="activity-sub activity-note">{withCode(notes[r.id])}</span>}
                </div>
                <div className="activity-actions">
                  {r.held_for && team && <Key size="sm" onClick={() => void sendNow(r)}>Send now</Key>}
                  {r.undo && r.id && <UndoButton row={r} onDone={() => setTick((t) => t + 1)} onNote={(text) => note(r, text)} />}
                </div>
              </div>
            ))}
          </Fragment>
        ))}
      </div>
    </div>
  );
}
