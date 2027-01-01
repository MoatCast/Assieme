// One history of an agent (Paper "An agent's page: question, typing, history shown", Components "HistoryStep"): what it
// did, what Assieme did and the question that waits, newest first, with the subagents it started above.
import { useState } from "react";
import type { ActivityRow, AgentDetail, Pane } from "./bridge";
import { heldFor, SendNow } from "./FixRow";
import { clock, dayKey } from "./format";
import { CheckRow, StatusMark, withCode } from "./ui";
import { UndoButton } from "./UndoButton";

export type Step = {
  id: string;
  ms: number;
  time: string;
  /** Names in backticks. */
  text: string;
  parts?: { role: string; text: string }[];
  mark: "agent" | "you" | "assieme";
  state: "none" | "checking" | "fixed" | "stuck" | "stopped";
  row?: ActivityRow;
};

/** "Ran git 4 times" names the program in code; "Ran the tests: 708 passed" and "Committed" stay plain. */
const withProgram = (text: string) =>
  text.replace(/^((?:Ran|Not allowed to run)(?! the tests\b)|Edited|Not allowed to edit|Took a note from) (.+?)((?:, failed)?(?: \d+ times)?)$/, "$1 `$2`$3");

/** A row's title with its agent in code. */
const withAgent = ({ title, agent }: ActivityRow) => !agent || title.includes("`") ? title
  : title.replace(new RegExp(`(?<![\\w-])${agent.replace(/[^\w-]/g, "\\$&")}(?![\\w-])`, "g"), "`$&`");

const STATE = { checking: "checking", fixed: "fixed", still_stuck: "stuck", stopped: "stopped" } as const;

function ofRow(r: ActivityRow): Pick<Step, "text" | "state"> {
  const state = r.outcome ? STATE[r.outcome] : "none";
  const m = r.measured;
  if (!r.ok) return { text: [withAgent(r), r.reason].filter(Boolean).join(". "), state }; // the sentences below say that it worked
  if (r.by === "auto") {
    if (r.action === "nudge" && m?.filling != null) return { text: "Memory kept filling up, so Assieme asked it to read less at a time", state };
    if (r.action === "nudge" && !r.outcome) return { text: "Assieme gave it a hint before its next step", state };
    if (r.action === "nudge") return { text: `No progress${m?.minutes ? ` for ${m.minutes} min` : ""}, so Assieme asked it to try another way`, state };
    if (r.action === "compact") return { text: `Memory was ${m?.memory_pct ? `${m.memory_pct}% ` : ""}full, so Assieme freed it`, state: state === "fixed" ? "none" : state };
    const from = r.from ?? r.agent;
    if (r.action === "quiet" && from && r.waiting === false && !r.held_until) return { text: r.title, state: "none" }; // none held yet, or Stop ended it
    if (r.action === "quiet" && from)
      return { text: `\`${from}\`’s message had no new work, so Assieme ${r.held_until ? `held it until ${r.held_until}` : "is holding it"}`, state: "none" };
    if (r.action === "tell" && r.reason) return { text: r.reason, state };
  }
  return { text: withAgent(r), state };
}

const QUESTION = "question";
const RANK = { you: 0, assieme: 1, agent: 2 };
/** Newest first. Assieme's rows have no seconds, so within a minute the question leads, then Assieme, then the agent. */
export function historySteps({ recent, fixes, pane, now }: { recent: AgentDetail["recent"]; fixes: ActivityRow[]; pane: Pane; now: number }): Step[] {
  const at = (day: string, time: string) => new Date(`${day}T${time}`).getTime();
  const steps: Step[] = [
    ...recent.map((r, i): Step => ({ id: `agent-${r.ms ?? r.at}-${i}`, ms: r.ms ?? at(dayKey(new Date(now)), r.at), time: r.at,
      text: withProgram(r.text), parts: r.parts, mark: "agent", state: "none" })),
    ...fixes.map((r, i): Step => ({ id: r.id ?? `fix-${i}`, ms: at(r.day, r.at), time: r.at, ...ofRow(r), mark: r.by === "auto" ? "assieme" : "you", row: r })),
  ];
  if (pane.state === "asking" && pane.fix) {
    const ms = now - (pane.since_s ?? 0) * 1000;
    steps.push({ id: QUESTION, ms, time: pane.since_s == null ? "" : clock(new Date(ms)), text: `Asked you: ${pane.fix.text}`, mark: "you", state: "none" });
  }
  const minute = (s: Step) => Math.floor(s.ms / 60_000);
  return steps.sort((a, b) => minute(b) - minute(a) || RANK[a.mark] - RANK[b.mark] || b.ms - a.ms);
}

const WORD = { checking: "Checking", fixed: "Fixed", stuck: "Still stuck", stopped: "Stopped" };
const MARK = { checking: "checking", fixed: "done", stuck: "failed" } as const;

function HistoryStep({ step: { id, time, text, parts, mark, state, row }, team, role, onChanged }: { step: Step; team: string; role: string; onChanged: () => void }) {
  const [note, setNote] = useState("");
  const held = row && row.outcome !== "checking" ? heldFor(row, role) : null;
  return (
    <li className={`step ${mark}`}>
      <span className="step-mark" aria-hidden="true" />
      <div className="step-words">
        <span className={id === QUESTION ? "step-text short" : "step-text"}>{withCode(text)}</span>
        {parts?.map((p, i) => <span key={i} className="step-part"><code>{p.role}</code> {p.text}</span>)}
        <span className="step-after">
          {time && <time>{time}</time>}
          {state !== "none" && <span className={`step-state ${state}`}>{state !== "stopped" && <StatusMark state={MARK[state]} />}{WORD[state]}</span>}
        </span>
        {row && (held || row.undo) && (
          <span className="step-actions">
            {held && <SendNow team={team} role={held} waiting={!!row.waiting} onChanged={onChanged} />}
            {row.undo && <UndoButton row={row} onDone={onChanged} onNote={setNote} />}
          </span>
        )}
        {note && <span className="step-note" role="status">{withCode(note)}</span>}
      </div>
    </li>
  );
}

export default function AgentHistory({ team, pane, recent, fixes, onChanged }: {
  team: string;
  pane: Pane;
  /** undefined: still loading. */
  recent?: AgentDetail["recent"];
  /** Assieme's fix rows for this agent, newest first. */
  fixes: ActivityRow[];
  onChanged: () => void;
}) {
  const steps = historySteps({ recent: recent ?? [], fixes, pane, now: Date.now() });
  return (
    <div className="panel-side" role="region" aria-label={`What ${pane.role} and Assieme did`} tabIndex={0}>
      {pane.subagents && (
        <section>
          <h3>Subagents</h3>
          {pane.subagents.map((s, i) => <CheckRow key={i} state={s.state === "silent" ? "note" : s.state}
            detail={`${s.state === "silent" ? "No output, " : ""}${s.seconds < 60 ? "under 1 min" : `${Math.round(s.seconds / 60)} min`}`}>{s.task}</CheckRow>)}
        </section>
      )}
      {steps.length > 0
        ? <ol role="list" aria-label="History">{steps.map((s) => <HistoryStep key={s.id} step={s} team={team} role={pane.role} onChanged={onChanged} />)}</ol>
        : <p>{recent ? "No actions yet." : "Loading…"}</p>}
    </div>
  );
}
