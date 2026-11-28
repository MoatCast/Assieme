import { Fragment, useEffect, useState } from "react";
import { activityList, heldSendNow, isNotAvailableYet, type ActivityRow } from "./bridge";
import { didText } from "./FixRow";
import { tokens } from "./listModel";
import { UndoButton } from "./UndoButton";
import { AssiemeBadge, Key, MenuButton, MenuHeading, MenuItem, Segmented } from "./ui";
import "./Activity.css";

const FILTERS = [{ value: "all", label: "All" }, { value: "you", label: "By you" }, { value: "auto", label: "By Assieme" }] as const;
type Filter = (typeof FILTERS)[number]["value"];

function dayLabel(day: string, now = new Date()) {
  const pad = (d: Date) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
  const yesterday = new Date(now);
  yesterday.setDate(now.getDate() - 1);
  if (day === pad(now)) return "Today";
  if (day === pad(yesterday)) return "Yesterday";
  const [y, m, d] = day.split("-").map(Number);
  return new Date(y, m - 1, d).toLocaleDateString("en-GB", { day: "numeric", month: "short" }); // "8 Nov", as the sidebar says
}

/** Assieme's own fixes: the problem as measured → what it did, then the outcome. */
const isFix = (r: ActivityRow) => r.by === "auto" && ["nudge", "compact", "tell", "quiet"].includes(r.action);
const upperFirst = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);

/** The agent's name reads as code wherever it appears in a sentence. */
function withAgent(text: string, agent: string | null) {
  const at = agent ? text.indexOf(agent) : -1;
  if (!agent || at < 0) return text;
  return <>{text.slice(0, at)}<code>{agent}</code>{text.slice(at + agent.length)}</>;
}

function Tag({ row }: { row: ActivityRow }) {
  if (!row.outcome) return null;
  const text = row.outcome === "checking" ? `◌ Checking${row.check_until ? ` until ${row.check_until}` : ""}`
    : row.outcome === "fixed" ? `✓ Fixed${row.measured?.tokens ? `: about ${tokens(row.measured.tokens)} tokens saved` : ""}`
    : row.outcome === "stopped" ? "Stopped" : "! Still stuck";
  return <span className={`activity-tag ${row.outcome}`}>{text}</span>;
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
      {(sentence || row.outcome) && <span className="activity-sub">{sentence} <Tag row={row} /></span>}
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

  useEffect(() => {
    let stopped = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const poll = async () => {
      try {
        const r = await activityList(team, filter);
        if (!stopped) { setRows(r.rows); setFailed(false); }
      } catch {
        if (!stopped) setFailed(true); // an earlier list stays on screen
      }
      if (!stopped) timer = setTimeout(poll, pollMs);
    };
    void poll();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [team, filter, pollMs, tick]);

  const agents = [...new Set([...(rows ?? []).map((r) => r.agent).filter((a): a is string => !!a), ...(agent ? [agent] : [])])].sort();
  const shown = (rows ?? []).filter((r) => !agent || r.agent === agent);
  const days = new Map<string, ActivityRow[]>();
  for (const r of shown) days.set(r.day, [...(days.get(r.day) ?? []), r]);
  const note = (r: ActivityRow, text: string) => r.id && setNotes((n) => ({ ...n, [r.id!]: text }));

  const sendNow = async (r: ActivityRow) => {
    if (!team || !r.agent) return;
    try {
      const { sent } = await heldSendNow(team, r.agent);
      note(r, sent === 1 ? "1 held message sent." : `${sent} held messages sent.`);
      setTick((t) => t + 1);
    } catch (e) {
      note(r, isNotAvailableYet(e) || e instanceof Error ? (e as Error).message : String(e));
    }
  };

  return (
    <div className="activity">
      <div className="activity-head">
        <div>
          <h1>Activity</h1>
          <p>What Assieme did, and why. An action you can undo keeps its Undo for 24 hours.</p>
        </div>
        <div className="activity-filters">
          <Segmented label="Show" options={[...FILTERS]} value={filter} onChange={setFilter} />
          <span className="activity-filters-line" aria-hidden="true" />
          <MenuButton className="activity-agents" align="end" label={<>{agent ? <code>{agent}</code> : "All agents"} ⌄</>} ariaLabel="Agent filter">
            <MenuHeading>Show activity for</MenuHeading>
            <MenuItem checked={agent === null} onSelect={() => setAgent(null)}>All agents</MenuItem>
            {agents.map((a) => <MenuItem key={a} mono checked={agent === a} onSelect={() => setAgent(a)}>{a}</MenuItem>)}
          </MenuButton>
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
                  {r.id && notes[r.id] && <span className="activity-sub activity-note">{notes[r.id]}</span>}
                </div>
                <div className="activity-actions">
                  {r.action === "quiet" && r.agent && team && <Key size="sm" onClick={() => void sendNow(r)}>Send now</Key>}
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
