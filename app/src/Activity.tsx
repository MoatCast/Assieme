import { Fragment, useEffect, useState } from "react";
import { activityList, heldSendNow, listTeams, reviewRemove, windowOpen, type ActivityRow } from "./bridge";
import { didText } from "./FixRow";
import { clock, dayKey, errorText, tokens, upperFirst } from "./format";
import { UndoButton } from "./UndoButton";
import { AssiemeBadge, Key, MenuButton, MenuHeading, MenuItem, Segmented, Sheet, StatusMark, TextAction, withCode } from "./ui";
import "./Activity.css";
import TeamBrief from "./TeamBrief";
import { useKept } from "./useKept";
import { usePoll } from "./usePoll";

const CHEVRON = <svg className="chevron" width="12" height="12" viewBox="0 0 12 12" fill="none" stroke="var(--color-text-soft)" strokeWidth="1.5"
  strokeLinecap="round" strokeLinejoin="round" aria-hidden="true"><path d="M3 4.5 6 7.5l3-3" /></svg>;
const FILTERS = [{ value: "all", label: "All" }, { value: "agent", label: "By agents" }, { value: "you", label: "By you" }, { value: "auto", label: "By Assieme" }] as const;
type Filter = (typeof FILTERS)[number]["value"];

function dayLabel(day: string, now = new Date()) {
  const yesterday = new Date(now);
  yesterday.setDate(now.getDate() - 1);
  if (day === dayKey(now)) return "Today";
  if (day === dayKey(yesterday)) return "Yesterday";
  const [y, m, d] = day.split("-").map(Number);
  return new Date(y, m - 1, d).toLocaleDateString("en-GB", { day: "numeric", month: "short" }); // "8 Nov", as the sidebar says
}

/** "14:28 tomorrow": when an Undo ends, as the Mac's clock says it. */
export function untilText(iso: string, now = new Date()) {
  const at = new Date(iso);
  const days = Math.round((new Date(at.getFullYear(), at.getMonth(), at.getDate()).getTime() - new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime()) / 86_400_000);
  const day = days === 0 ? "today" : days === 1 ? "tomorrow" : at.toLocaleDateString("en-GB", { weekday: "long" });
  return `${clock(at)} ${day}`;
}

/** The row's second line: why, then how long Undo stays (an answer: until its agent reads it) or why it has ended. */
function detailOf(r: ActivityRow) {
  if (r.undo_ended) {
    const reason = r.kind === "merge" ? "" : r.reason;
    return { text: `${reason} Undo has ended: ${r.undo_ended}`.trim(), note: r.kind === "merge" || r.kind === "discard" };
  }
  const left = r.undo_until ? (r.undo && r.undo.label !== "Undo" ? `You can stop it here until ${untilText(r.undo_until)}.` : `Undo until ${untilText(r.undo_until)}.`) : r.undo && r.kind === "answer" && r.agent ? `Undo until ${r.agent} reads it.` : "";
  return { text: [r.reason, left].filter(Boolean).join(" "), note: false };
}

/** Whose work a merge row names, what it was and the branch it went into, out of its title: "You merged dev's work into
 *  main", or with Full control "planner merged dev's work into main" and "dev merged its work into main". */
function mergeOf(title: string) {
  const [, by, whose, work, base] = /^(\S+) merged (?:(\S+?)['’]s|its) (.+) into (\S+)$/.exec(title) ?? [];
  return { role: whose ?? by, work, base: base ?? "main" };
}

/** Asks before an agent is started to take a merge out, whose Undo has ended. */
function RemoveSheet({ row, onClose, onStarted }: { row: ActivityRow; onClose: () => void; onStarted: () => void }) {
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState("");
  const { role, work, base } = mergeOf(row.title);
  const why = (row.undo_ended ?? "").replace(/\.$/, "");
  const lead = /later merges? change/.test(why) ? "Later merges changed the same files" : why.replace(/^this /, "This ");
  const start = async () => {
    setBusy(true);
    setProblem("");
    try {
      await reviewRemove(row.id!);
      onStarted();
    } catch (e) {
      setProblem(errorText(e));
      setBusy(false);
    }
  };
  return (
    <Sheet title={<>Remove {work && work !== "work" ? work : role ? <><code>{role}</code>’s work</> : "this merge"} from <code>{base}</code>?</>}
      onClose={() => { if (!busy) onClose(); }}
      actions={<>
        <TextAction disabled={busy} onClick={onClose}>Cancel</TextAction>
        <Key kind="primary" disabled={busy} onClick={() => void start()}>Start an agent to remove it</Key>
      </>}>
      <p>{withAgent(lead, why.startsWith(`${base} `) ? base : role ?? null)}, so an agent has to take this change out and keep the later work. It works in its own copy and uses tokens from the team’s daily limit. You review and merge the result.</p>
      {problem && <p role="alert">{withCode(problem)}</p>}
    </Sheet>
  );
}

/** Assieme's own fixes: the problem as measured → what it did, then the outcome. */
const isFix = (r: ActivityRow) => r.by === "auto" && ["nudge", "compact", "tell", "quiet"].includes(r.action);

/** The agent's name, the branch a merge went into and the project agents got copies of, read as code in a sentence. */
export function withAgent(text: string, agent: string | null) {
  const into = /^(.* (?:into|own copy of) )([^\s”]+)$/.exec(text); // a quoted answer or task keeps its last word
  const said = into ? into[1] : text;
  const end = into && <code>{into[2]}</code>;
  const at = agent ? said.indexOf(agent) : -1;
  if (!agent || at < 0) return <>{withCode(said)}{end}</>;
  return <>{said.slice(0, at)}<code>{agent}</code>{said.slice(at + agent.length)}{end}</>;
}

/** A row's title. One of an agent with Full control starts with that agent's name. */
function Title({ row }: { row: ActivityRow }) {
  const [, by, rest] = row.by === "agent" && ["merge", "push", "decision"].includes(row.kind ?? "") ? /^(\S+)( .+)$/.exec(row.title) ?? [] : [];
  return <span className="activity-title">{by ? <><code>{by}</code>{withAgent(rest, row.agent === by ? null : row.agent)}</> : withAgent(row.title, row.agent)}</span>;
}

/** Every mention of the row's agent in the code face. */
const mention = (text: string, agent: string | null) => !agent ? withCode(text)
  : text.split(new RegExp(`(?<![\\w-])(${agent.replace(/[^\w-]/g, "\\$&")})(?![\\w-])`)).map((part, i) => (i % 2 ? <code key={i}>{part}</code> : part));

function Tag({ row }: { row: ActivityRow }) {
  if (!row.outcome) return null;
  const mark = row.outcome === "checking" ? "checking" : row.outcome === "fixed" ? "done" : row.outcome === "still_stuck" ? "needs" : null;
  const text = row.outcome === "checking" ? `Checking${row.check_until ? ` until ${row.check_until}` : ""}`
    : row.outcome === "fixed" ? `Fixed${row.measured?.tokens ? `: about ${tokens(row.measured.tokens)} tokens saved` : ""}`
    : row.outcome === "stopped" ? "Stopped" : "Still stuck";
  return <span className={`activity-tag ${row.outcome}`}>{mark && <StatusMark state={mark} />}{text}</span>;
}

function Lines({ row }: { row: ActivityRow }) {
  if (row.removing)
    return (
      <>
        <Title row={row} />
        <span className="activity-sub activity-removing">
          <StatusMark state="checking" />
          <span><code>{row.removing}</code> is removing it in its own copy. You review the result before it reaches <code>{mergeOf(row.title).base}</code>.</span>
        </span>
      </>
    );
  if (!isFix(row)) {
    const { text, note } = detailOf(row);
    return (
      <>
        <Title row={row} />
        {text && (note ? <span className="activity-sub activity-note"><StatusMark state="note" /><span>{mention(text, row.agent)}</span></span> : <span className="activity-sub">{mention(text, row.agent)}</span>)}
      </>
    );
  }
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

/** `roles`: the team's roles for "Show activity for"; left out, Activity asks the service for them. */
export default function Activity({ team, pollMs = 10000, roles: given }: { team: string | null; pollMs?: number; roles?: string[] }) {
  const [filter, setFilter] = useState<Filter>("all");
  const [agent, setAgent] = useState<string | null>(null);
  const [rows, setRows] = useKept<ActivityRow[]>(JSON.stringify(["activity", team, filter, agent]));
  const [failed, setFailed] = useState(false);
  const [notes, setNotes] = useState<Record<string, string>>({});
  const [tick, setTick] = useState(0);
  const [listed, setListed] = useState<string[]>([]);
  const [removing, setRemoving] = useState<ActivityRow | null>(null); // the merge "Remove it from main…" asks about

  const [reading, setReading] = useState<string | null>(null); // the team whose decisions "Read why" shows

  useEffect(() => {
    setAgent(null);
    if (given || !team) return;
    let live = true;
    listTeams().then((r) => live && setListed(r.teams.find((t) => t.name === team)?.roles ?? []), () => {});
    return () => { live = false; };
  }, [team, given]);

  usePoll(async (live) => {
    try {
      const r = await activityList(team, filter, agent);
      if (live()) { setRows(r.rows); setFailed(false); }
    } catch {
      if (live()) setFailed(true); // an earlier list stays on screen
    }
  }, pollMs, [team, filter, agent, tick]);

  const agents = [...new Set([...(given ?? listed), ...(agent ? [agent] : [])])]; // every role of the team, as the team lists them
  const shown = rows ?? []; // the service narrows them to the chosen agent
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
        {!rows && !failed && <p className="activity-empty">Loading activity…</p>}
        {!rows && failed && <p className="activity-error" role="alert">Activity can’t be read. Assieme’s background service isn’t answering.</p>}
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
                  {r.id && notes[r.id] && <span className="activity-sub activity-note"><span>{withCode(notes[r.id])}</span></span>}
                </div>
                <div className="activity-actions">
                  {r.held_for && r.waiting && team && <Key size="sm" onClick={() => void sendNow(r)}>Deliver now, keep my text</Key>}
                  {r.remove && !r.removing && r.id && <TextAction size="sm" onClick={() => setRemoving(r)}>Remove it from {mergeOf(r.title).base}…</TextAction>}
                  {r.removing && <TextAction size="sm" onClick={() => void windowOpen({ team: r.team ?? team ?? undefined, role: r.removing!, view: "terminals" })}>Open {r.removing} ›</TextAction>}
                  {r.kind === "decision" && (r.team ?? team) && <TextAction size="sm" onClick={() => setReading(r.team ?? team)}>Read why</TextAction>}
                  {r.undo && r.id && <UndoButton row={r} onDone={() => setTick((t) => t + 1)} onNote={(text) => note(r, text)} />}
                </div>
              </div>
            ))}
          </Fragment>
        ))}
      </div>
      {reading && <TeamBrief team={reading} onClose={() => setReading(null)} />}
      {removing && <RemoveSheet row={removing} onClose={() => setRemoving(null)} onStarted={() => { setRemoving(null); setTick((t) => t + 1); }} />}
    </div>
  );
}
