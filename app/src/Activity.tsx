import { useEffect, useId, useState, type MouseEvent, type ReactNode } from "react";
import AgentFace from "./AgentFace";
import { guessSeat, useBand } from "./band";
import { activityList, heldSendNow, listTeams, reviewRemove, windowOpen, type ActivityFilter, type ActivityRow } from "./bridge";
import { PRIORITY } from "./findingText";
import { didText } from "./FixRow";
import { clock, dayKey, errorText, plural, sentence, tokens, upperFirst } from "./format";
import type { Instrument } from "./instruments";
import { UndoButton } from "./UndoButton";
import { DropdownLabel, Key, MenuButton, MenuDivider, MenuHeading, MenuItem, PanelHeader, Sheet, StatusMark, TextAction, Tooltip, withCode, type Mark } from "./ui";
import "./Activity.css";
import TeamBrief from "./TeamBrief";
import { useKept } from "./useKept";
import { usePoll } from "./usePoll";

const CHEVRON = <svg className="chevron" width="12" height="12" viewBox="0 0 12 12" fill="none" stroke="var(--color-text-soft)" strokeWidth="1.5"
  strokeLinecap="round" strokeLinejoin="round" aria-hidden="true"><path d="M3 4.5 6 7.5l3-3" /></svg>;
const FILTERS: [ActivityFilter, string][] = [["all", "Everyone"], ["you", "You"], ["auto", "Assieme"], ["agent", "All agents"]];
const FINDING = { confirmed: "finding confirmed", not_reproduced: "finding not reproduced", fixed: "fix confirmed", not_fixed: "fix did not work" };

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

/** How long Undo or Stop stays: as the last sentence of the details, and as the button's hover text. */
function leftOf(r: ActivityRow) {
  if (r.undo && r.undo_until) {
    const until = untilText(r.undo_until);
    if (r.undo.label !== "Undo") return { text: `You can stop it here until ${until}.`, tip: `You can stop it here until ${until}` };
    const pushed = r.kind === "merge" && r.actor ? ", or until it is pushed" : "";
    return { text: `Undo until ${until}${pushed}.`, tip: `Until ${until}${pushed}` };
  }
  return unread(r) ? { text: `Undo until \`${r.agent}\` reads it.`, tip: `Until \`${r.agent}\` reads it` } : null;
}

/** An answer that still waits for its agent. */
const unread = (r: ActivityRow) => r.kind === "answer" && !!r.undo && !r.undo_until && !!r.agent;

/** Whose work a merge row names, what it was and the branch it went into. A row without these facts has them in its
 *  title: "You merged dev's work into main", or with Full control "dev merged its work into main". */
function mergeOf(row: ActivityRow) {
  const [, by, whose, work, base] = /^(\S+) merged (?:(\S+?)['’]s|its) (.+) into (\S+)$/.exec(row.title) ?? [];
  return { role: whose ?? by ?? row.agent, work: row.task ? `“${row.task}”` : work, base: row.base ?? base ?? "main" };
}

/** Asks before an agent is started to take a merge out, whose Undo has ended. */
function RemoveSheet({ row, onClose, onStarted }: { row: ActivityRow; onClose: () => void; onStarted: () => void }) {
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState("");
  const { role, work, base } = mergeOf(row);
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

/** The agent's name, the branch a merge went into and the project agents got copies of, read as code in a sentence. */
function withAgent(text: string, agent: string | null) {
  const into = /^(.* (?:into|own copy of) )([^\s”]+)$/.exec(text); // a quoted answer or task keeps its last word
  const said = into ? into[1] : text;
  const end = into && <code>{into[2]}</code>;
  const at = agent ? said.indexOf(agent) : -1;
  if (!agent || at < 0) return <>{withCode(said)}{end}</>;
  return <>{said.slice(0, at)}<code>{agent}</code>{said.slice(at + agent.length)}{end}</>;
}

/** A row's title as what happened. One of an agent with Full control starts with that agent's name; the name the row
 *  already shows goes. */
function titleOf(row: ActivityRow, shown: string) {
  if (row.title.startsWith(`${shown} `)) return withAgent(upperFirst(row.title.slice(shown.length + 1)), row.agent);
  const [, by, rest] = row.by === "agent" && row.kind === "merge" ? /^(\S+)( .+)$/.exec(row.title) ?? [] : [];
  return by ? <><code>{by}</code>{withAgent(rest, row.agent)}</> : withAgent(row.title, row.agent);
}

/** Every mention of the row's agent in the code face, beside what is marked as code. */
const said = (text: string, agent: string | null) => text.split("`").map((part, i) => {
  if (i % 2) return <code key={i}>{part}</code>;
  if (!agent) return part;
  return part.split(new RegExp(`(?<![\\w-])(${agent.replace(/[^\w-]/g, "\\$&")})(?![\\w-])`)).map((p, j) => (j % 2 ? <code key={`${i}-${j}`}>{p}</code> : p));
});

/** A held-messages row whose messages reached their agent. Without one the row is only about the hold itself. */
const delivered = (r: ActivityRow) => !!r.held_until && !r.waiting;

/** Rows whose `agent` is a setting, a schedule or the team itself. */
const noAgent = (r: ActivityRow) => ["practice", "lines", "fix_mode"].includes(r.action) || r.action.startsWith("schedule_")
  || (r.action === "undo" && !r.team) || (r.agent === r.team && /^(budget_|bring_back$|run_found$|stop_team$)/.test(r.action));

type Tone = "note" | "soft" | "checking";
type Words = { who: { name: string; agent: boolean } | null; what: ReactNode; how: ReactNode; always?: { text: ReactNode; tone: Tone }; details?: ReactNode };

/** A row in words: who, what happened and how, what shows without a click, and the details behind one. A row without the
 *  facts for these, and every other action, shows its title. */
export function wordsOf(row: ActivityRow): Words {
  const agent = (row.action === "quiet" && row.from) || (noAgent(row) ? null : row.agent) || null;
  const who = agent ? { name: agent, agent: true } : row.by === "auto" ? { name: "Assieme", agent: false } : row.by === "you" ? { name: "You", agent: false } : null;
  const auto = row.by === "auto", m = row.measured;
  const ended = row.undo_ended ? `Undo has ended: ${row.undo_ended}` : "";
  const reason = row.ok ? row.reason : ""; // a failed row's reason is what went wrong, and that always shows
  let what: ReactNode = titleOf(row, who?.name ?? "");
  let how: ReactNode = null;
  let why = [reason];

  if (row.finding) {
    const f = row.finding;
    [what, how] = [withCode(f.title), FINDING[f.result]];
    why = [`${PRIORITY[f.priority]}, \`${f.file}\`, line ${f.line}`];
  } else if (row.action === "nudge" && auto) {
    if (m?.minutes != null && m.filling == null) [what, how] = [`No progress for ${m.minutes} min`, `Assieme ${didText(row)}`];
    why = [m?.what ? sentence(upperFirst(m.what)) : reason];
  } else if (row.action === "compact" && auto) {
    if (m?.memory_pct != null) [what, how] = [`Memory ${m.memory_pct}% full`, "Assieme freed it"];
    why = [m?.what ? sentence(upperFirst(m.what)) : reason];
  } else if (row.action === "tell" && auto) {
    why = [m?.what ? sentence(upperFirst(m.what)) : reason];
  } else if (row.kind === "finished") {
    if (row.task) [what, how] = [withCode(row.task), "finished"];
  } else if (row.kind === "answer") {
    if (row.said) [what, how] = [<>“{row.said}”</>, "your answer"];
    if (unread(row)) why.push(`Waiting until \`${row.agent}\` finishes its current step.`);
  } else if (row.kind === "merge") {
    if (row.base) [what, how] = [row.task ? withCode(row.task) : "Its work", <>merged into <code>{row.base}</code> by {row.actor ? <code>{row.actor}</code> : "you"}</>];
    if (row.files != null) why.push(`${plural(row.files, "file")} changed.`);
  } else if (row.kind === "discard") {
    if (row.file || row.files) [what, how] = [row.file ? <code>{row.file}</code> : plural(row.files!, "file"), "changes discarded by you"];
    if (row.undo) why.unshift("Assieme keeps its copy’s branch, so Undo brings the changes back to review.");
  } else if (row.kind === "push") {
    if (row.base) [what, how] = [<code>{row.base}</code>, `pushed to ${row.host ?? "origin"}`];
    why.push("A push can’t be undone from Assieme. Undo has ended for the merges in it.");
  } else if (row.kind === "decision") {
    if (row.decision) [what, how] = [withCode(row.decision), "decided without asking you"];
    why = ["It has Full control. The reason is in its report."];
  } else if (row.action === "quiet" && auto && row.from && row.held_for && (row.waiting !== false || row.held_until)) {
    what = <>Message to <code>{row.held_for}</code></>;
    how = `no new work in it, so Assieme ${delivered(row) ? `held it until ${row.held_until}` : "is holding it"}`;
  } else if (row.action === "add_agent" && row.by === "you") {
    [what, how] = ["New agent", "added by you"];
    if (reason === "You added it to this team.") why = [];
  }

  let always: Words["always"];
  const undoes = row.kind === "merge" || row.kind === "discard";
  if (!row.ok) always = { text: said(row.reason, agent), tone: "note" };
  else if (row.removing) always = { tone: "checking", text: <><code>{row.removing}</code> is removing it in its own copy. You review the result before it reaches <code>{mergeOf(row).base}</code>.</> };
  else if (ended && undoes) always = { text: said(ended, agent), tone: "note" };
  else if (row.no_tests) always = { text: said(row.no_tests, agent), tone: "note" };
  if (row.no_tests) { // once: in its own line, else in the details; an agent's merge has it as its reason too
    why = why.map((w) => w.replace(row.no_tests!, "").trim());
    if (!row.ok || row.removing || ended) why.push(row.no_tests);
  }
  const details = [...why, leftOf(row)?.text, undoes ? "" : ended].filter(Boolean).join(" ");
  return { who, what, how, always, details: details ? said(details, agent) : undefined };
}

/** What came of Assieme's help, or whether an answer was read, before the row's actions. */
function Outcome({ row }: { row: ActivityRow }) {
  const [mark, text]: [Mark | null, string] = row.outcome === "checking" ? ["checking", `Checking${row.check_until ? ` until ${row.check_until}` : ""}`]
    : row.outcome === "fixed" && (row.action !== "quiet" || delivered(row)) ? ["done", row.measured?.tokens ? `About ${tokens(row.measured.tokens)} tokens saved` : "Fixed"]
    : row.outcome === "still_stuck" ? ["needs", "Still stuck"]
    : row.outcome === "stopped" ? [null, "Stopped"]
    : [null, unread(row) ? "Not read yet" : ""];
  return text ? <span className={`activity-outcome ${row.outcome ?? ""}`}>{mark && <StatusMark state={mark} />}{text}</span> : null;
}

function Who({ name, agent, instrument }: { name: string; agent: boolean; instrument: Instrument | "assieme" | null }) {
  const text = <span className="activity-who" tabIndex={name.length > 10 ? 0 : undefined}>{agent ? <code>{name}</code> : name}</span>; // ten letters of code fit in its 88 px
  return (
    <>
      {instrument ? <AgentFace instrument={instrument} /> : <span className="ui-face off" aria-hidden="true" />}
      {name.length > 10 ? <Tooltip said text={agent ? `\`${name}\`` : name}>{text}</Tooltip> : text}
    </>
  );
}

const TONE: Record<Tone, Mark | null> = { note: "note", checking: "checking", soft: null };
const Line = ({ tone, children }: { tone: Tone; children: ReactNode }) => (
  <span className={`activity-sub ${tone}`}>{TONE[tone] && <StatusMark inLine state={TONE[tone]!} />}<span>{children}</span></span>
);

function Row({ row, testid, instrument, note, end, onNote, onDone }: {
  row: ActivityRow;
  testid: string;
  instrument: (name: string) => Instrument;
  note?: string;
  /** The row's own actions, before Undo. */
  end: ReactNode;
  onNote: (text: string) => void;
  onDone: () => void;
}) {
  const id = useId();
  const [opened, setOpened] = useState(false);
  const [asks, setAsks] = useState<string | null>(null);
  const { who, what, how, always, details } = wordsOf(row);
  const open = opened && !!details;
  const line = <span className="line"><span className="what">{what}</span>{how && <> <span className="how">{how}</span></>}</span>;
  const click = (e: MouseEvent<HTMLElement>) => {
    const on = e.target as HTMLElement;
    if (!e.currentTarget.contains(on) || on.closest("button, [role=dialog], [role=tooltip]") || window.getSelection()?.toString()) return; // an action, a sheet, or words being copied
    setOpened(!open);
  };
  return (
    <div className={`activity-row${details ? " opens" : ""}${open ? " open" : ""}`} data-testid={testid} onClick={details ? click : undefined}>
      <Who name={who?.name ?? ""} agent={!!who?.agent} instrument={who?.agent ? instrument(who.name) : who?.name === "Assieme" ? "assieme" : null} />
      <div className="activity-text">
        <div className="activity-first">
          {details ? <button type="button" className="activity-words" aria-expanded={open} aria-controls={id} onClick={() => setOpened(!open)}>{line}{CHEVRON}</button>
            : <span className="activity-words">{line}</span>}
          <div className="activity-end">
            <Outcome row={row} />
            {end}
            {row.undo && row.id && <UndoButton row={row} tip={leftOf(row)?.tip} onAsk={setAsks} onDone={onDone} onNote={onNote} />}
          </div>
          <span className="activity-at">{row.at}</span>
        </div>
        {always && <Line tone={always.tone}>{always.text}</Line>}
        {asks && row.undo && <Line tone="soft">{withCode(asks)}</Line>}
        {note && <Line tone="note">{withCode(note)}</Line>}
        {open && <span id={id} className="activity-sub soft">{details}</span>}
      </div>
    </div>
  );
}

/** Help of Assieme that ended well and waits for nothing: two or more of a day are told in one line. */
const helped = (r: ActivityRow) => r.by === "auto" && r.ok && (r.action === "quiet" ? delivered(r) : r.outcome === "fixed");

/** `roles`: the team's roles for "About one agent"; left out, Activity asks the service for them. */
export default function Activity({ team, pollMs = 10000, roles: given }: { team: string | null; pollMs?: number; roles?: string[] }) {
  const [{ filter, agent }, setShow] = useState<{ filter: ActivityFilter; agent: string | null }>({ filter: "all", agent: null });
  const [rows, setRows] = useKept<ActivityRow[]>(JSON.stringify(["activity", team, filter, agent]));
  const [failed, setFailed] = useState(false);
  const [notes, setNotes] = useState<Record<string, string>>({});
  const [tick, setTick] = useState(0);
  const [listed, setListed] = useState<string[]>([]);
  const [removing, setRemoving] = useState<ActivityRow | null>(null); // the merge "Remove it from main…" asks about
  const [seen, setSeen] = useState<string[]>([]); // agents with a row, also those that left the team
  const [shownHelp, setShownHelp] = useState<Record<string, boolean>>({}); // the days whose finished help is open
  const band = useBand(team);
  const [reading, setReading] = useState<string | null>(null); // the team whose decisions "Read why" shows

  useEffect(() => {
    setShow((s) => (s.agent ? { filter: "all", agent: null } : s));
    setSeen([]);
  }, [team]);
  const isGiven = !!given; // a new array each time the window draws
  useEffect(() => {
    if (isGiven || !team) return;
    let live = true;
    listTeams().then((r) => live && setListed(r.teams.find((t) => t.name === team)?.roles ?? []), () => {});
    return () => { live = false; };
  }, [team, isGiven]);

  usePoll(async (live) => {
    try {
      const r = await activityList(team, filter, agent);
      if (!live()) return;
      setRows(r.rows);
      setFailed(false);
      const names = r.rows.flatMap((x) => { const { who } = wordsOf(x); return who?.agent ? [who.name] : []; });
      setSeen((s) => (names.every((n) => s.includes(n)) ? s : [...new Set([...s, ...names])]));
    } catch {
      if (live()) setFailed(true); // an earlier list stays on screen
    }
  }, pollMs, [team, filter, agent, tick]);

  const agents = [...new Set([...(given ?? listed), ...seen, ...(agent ? [agent] : [])])]; // every role of the team, as the team lists them, then the others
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

  const choice = agent ? <code>{agent}</code> : FILTERS.find(([f]) => f === filter)![1];
  const draw = (r: ActivityRow, i: number) => (
    <Row key={r.id ?? `${r.day}-${i}`} row={r} testid={`row-${r.id ?? i}`} note={r.id ? notes[r.id] : undefined}
      instrument={(name) => band[name]?.musician ?? guessSeat(name).musician} onNote={(text) => note(r, text)} onDone={() => setTick((t) => t + 1)}
      end={<>
        {r.held_for && r.waiting && team && <TextAction size="sm" onClick={() => void sendNow(r)}>Deliver now, keep my text</TextAction>}
        {r.remove && !r.removing && r.id && <TextAction size="sm" onClick={() => setRemoving(r)}>Remove it from {mergeOf(r).base}…</TextAction>}
        {r.removing && <TextAction size="sm" onClick={() => void windowOpen({ team: r.team ?? team ?? undefined, role: r.removing!, view: "terminals" })}>Open {r.removing}</TextAction>}
        {r.kind === "decision" && (r.team ?? team) && <TextAction size="sm" onClick={() => setReading(r.team ?? team)}>Read why</TextAction>}
      </>} />
  );
  const drawDay = (day: string, list: ActivityRow[]) => {
    const good = list.filter((r) => helped(r) && !(r.id && notes[r.id])); // a note just written stays in sight
    if (good.length < 2) return list.map(draw);
    const rest = list.filter((r) => !good.includes(r));
    const saved = good.reduce((n, r) => n + (r.measured?.tokens ?? 0), 0);
    const open = !!shownHelp[day];
    return (
      <>
        {rest.map(draw)}
        <div className="activity-row" data-testid={`helped-${day}`}>
          <Who name="Assieme" agent={false} instrument="assieme" />
          <div className="activity-text">
            <div className="activity-first">
              <span className="activity-words"><span className="line"><span className="what">Helped {good.length}{rest.some((r) => r.by === "auto") ? " more" : ""} times</span>
                {saved > 0 && <> <span className="how">about {tokens(saved)} tokens saved</span></>}</span></span>
              <div className="activity-end"><TextAction size="sm" aria-expanded={open} onClick={() => setShownHelp((s) => ({ ...s, [day]: !open }))}>{open ? "Hide" : "Show"}</TextAction></div>
              <span className="activity-at" />
            </div>
          </div>
        </div>
        {open && good.map((r, i) => draw(r, rest.length + i))}
      </>
    );
  };

  return (
    <div className="activity">
      <PanelHeader name="Activity" end={
        // The Dropdown's look with a heading among its rows, which Dropdown has no room for.
        <div className="ui-dropdown inline">
          <MenuButton className="ui-dropdown-field" align="end" width={280} ariaLabel="Activity filter" label={<DropdownLabel>{choice}</DropdownLabel>}
            buttonProps={{ "aria-description": agent ?? FILTERS.find(([f]) => f === filter)![1] }}>
            {FILTERS.map(([f, name]) => <MenuItem key={f} checked={!agent && filter === f} onSelect={() => setShow({ filter: f, agent: null })}>{name}</MenuItem>)}
            {agents.length > 0 && <><MenuDivider /><MenuHeading>About one agent</MenuHeading></>}
            {agents.map((a) => <MenuItem key={a} mono checked={agent === a} onSelect={() => setShow({ filter: "all", agent: a })}>{a}</MenuItem>)}
          </MenuButton>
        </div>} />
      <div className="activity-body">
        {!rows && !failed && <p className="activity-empty">Loading activity…</p>}
        {!rows && failed && <p className="activity-error" role="alert">Activity can’t be read. Assieme’s background service isn’t answering.</p>}
        {rows && shown.length === 0 && <p className="activity-empty">No activity yet.</p>}
        {[...days].map(([day, list]) => (
          <section className="activity-day" key={day}>
            <h3>{dayLabel(day)}</h3>
            {drawDay(day, list)}
          </section>
        ))}
      </div>
      {reading && <TeamBrief team={reading} onClose={() => setReading(null)} />}
      {removing && <RemoveSheet row={removing} onClose={() => setRemoving(null)} onStarted={() => { setRemoving(null); setTick((t) => t + 1); }} />}
    </div>
  );
}
