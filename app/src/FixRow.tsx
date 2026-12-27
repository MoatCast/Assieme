// One fix row everywhere (Team overview, the agent's panel, Activity): time, the Assieme mark, the problem as measured
// → what Assieme did, and the outcome under it with a mark, so colour is never the only signal (Paper "What Assieme did").
import { useState } from "react";
import { heldSendNow, type ActivityRow } from "./bridge";
import { UndoButton } from "./UndoButton";
import { AssiemeBadge, Key, Spinner, StatusMark, withCode } from "./ui";
import "./FixRow.css";
import { errorText, lowerFirst, tokens } from "./format";


/** "made no progress for 9 min, the same test failed 4 times (38K tokens)" */
function measuredText(row: ActivityRow) {
  const m = row.measured;
  if (!m) return "";
  const own = row.agent && m.what?.startsWith(`${row.agent} `) ? m.what.slice(row.agent.length + 1) : m.what; // the row names it already
  const what = own ? lowerFirst(own) : "";
  const stuck = row.action === "nudge" && m.minutes != null ? `made no progress for ${m.minutes} min` : "";
  return [stuck, what].filter(Boolean).join(", ") + (m.tokens ? ` (${tokens(m.tokens)} tokens)` : "");
}

/** What Assieme did, said about the agent as "it": "Asked builder-3 to try another way" → "asked it to try another way". */
export function didText(row: ActivityRow) {
  const a = row.agent;
  const t = a ? row.title.split(`${a}'s`).join("its").split(`${a}’s`).join("its").split(a).join("it") : row.title;
  return lowerFirst(t);
}

/** The agent whose routine messages Assieme holds: named in the row as "sender -> receiver", else the agent whose panel
 *  shows a row it did not send. Null when it can't be told. */
export function heldFor(row: ActivityRow, panel?: string): string | null {
  if (row.action !== "quiet") return null;
  const m = /(\S+) -> (\S+)/.exec(`${row.reason} ${row.title}`);
  if (m) return m[2];
  return panel && row.agent !== panel ? panel : null;
}

export function OutcomeTag({ row }: { row: ActivityRow }) {
  if (!row.outcome) return null;
  if (row.outcome === "checking") return <span className="outcome-tag checking"><Spinner label={null} />Checking</span>;
  if (row.outcome === "fixed") return <span className="outcome-tag fixed"><StatusMark state="done" />Fixed</span>;
  if (row.outcome === "stopped") return <span className="outcome-tag stopped">Stopped</span>;
  return <span className="outcome-tag still_stuck"><StatusMark state="failed" />Still stuck</span>;
}

/** Send now: the messages held for a busy agent go to it at once. Its note stays once none wait. */
function SendNow({ team, role, waiting, onChanged }: { team: string; role: string; waiting: boolean; onChanged?: () => void }) {
  const [state, setState] = useState<"idle" | "busy" | "sent">("idle");
  const [note, setNote] = useState("");
  const send = async () => {
    setState("busy");
    try {
      const r = await heldSendNow(team, role);
      setState(r.detail ? "idle" : "sent"); // some still wait: it can be tried again
      const sent = r.sent === 1 ? "1 message sent" : `${r.sent} messages sent`;
      setNote(!r.detail ? sent : r.sent ? `${sent}. ${r.detail}` : r.detail);
      onChanged?.();
    } catch (e) {
      setState("idle");
      setNote(errorText(e));
    }
  };
  return (
    <>
      {waiting && state !== "sent" && <Key size="sm" disabled={state === "busy"} onClick={() => void send()}>Send now</Key>}
      {note && <span className="fix-note" role="status">{withCode(note)}</span>}
    </>
  );
}

/** "`builder-3` made no progress for 9 min → Assieme asked it to try another way" */
function Sentence({ row }: { row: ActivityRow }) {
  const measured = measuredText(row);
  const did = row.action === "quiet" ? `Assieme ${lowerFirst(row.title)}` : `Assieme ${didText(row)}`;
  if (!row.agent) return <>{row.title}</>;
  return measured ? <><code>{row.agent}</code> {withCode(measured)} → {did}</> : <>{row.title}</>;
}

export default function FixRow({ row, compact = false, team, panel, onChanged }: {
  row: ActivityRow;
  compact?: boolean;
  /** With a team, a row holding routine messages offers Send now. */
  team?: string;
  /** The agent whose panel shows the row. */
  panel?: string;
  onChanged?: () => void;
}) {
  const [note, setNote] = useState("");
  const held = team && row.outcome !== "checking" ? heldFor(row, panel) : null;
  return (
    <div className={compact ? "fix-row compact" : "fix-row"}>
      <span className="fix-at">{row.at}</span>
      {compact && <AssiemeBadge />}
      <span className="fix-lines">
        <span className="fix-text" data-testid="fix-text">{note || <Sentence row={row} />}</span>
        {(row.outcome || held || row.undo) && (
          <span className="fix-after">
            <OutcomeTag row={row} />
            {held && team && <SendNow team={team} role={held} waiting={!!row.waiting} onChanged={onChanged} />}
            {row.undo && onChanged && <UndoButton row={row} onDone={onChanged} onNote={setNote} />}
          </span>
        )}
      </span>
    </div>
  );
}
