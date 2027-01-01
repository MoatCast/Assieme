import { useEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { guessSeat, useBand } from "./band";
import type { TeamMap, Timeline } from "./bridge";
import { clock } from "./format";
import type { Instrument } from "./instruments";
import Musician, { poseFor } from "./Musician";
import { FixNotes, HelpedLine, Note, said } from "./FixNotes";
import { COLUMN_GAP, NAMES, barText, details, helpedLine, lineEnd, scoreModel, teamNotes, ticks, type FixNote, type Bar, type MarkState, type Range, type ScoreRow, type Watch } from "./teamView";
import { Segmented, StatusMark, TextAction, Tooltip } from "./ui";
import "./Score.css";

/** What Score and Flow share: Team overview reads the timeline once and gives it to both. */
export type ViewProps = {
  team: string;
  map: TeamMap;
  /** null until the first answer; `ready: false` while the service still reads today's logs. */
  timeline: Timeline | null;
  now: number;
  onSelect: (role: string) => void;
  /** The "Score | Flow" control, at the end of the heading's line. */
  switcher?: ReactNode;
  /** Why the timeline couldn't be read; what was read before stays. */
  problem?: string | null;
  /** The agents still starting. */
  starting?: string[];
  /** null when Assieme doesn't watch: a finished team, one it doesn't run, fixes switched off. */
  watch?: Watch | null;
  fixesOn?: boolean;
  /** Assieme's line under the view is open and shows what it did. */
  helpOpen: boolean;
  onHelpOpen: (open: boolean) => void;
  onActivity: () => void;
  /** The fixes' settings; absent on a team Assieme only watches. */
  onOpenFixes?: () => void;
};

const ROW = 32;
type Place = (t: number) => number;
const NARROW = 560; // under it the track has room for the last hour only

/** The width of the element `ref` is on, 0 until it is known. */
export function useWidth() {
  const ref = useRef<HTMLElement>(null);
  const [width, setWidth] = useState(0);
  useEffect(() => {
    const el = ref.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    const watch = new ResizeObserver(([e]) => setWidth(e.contentRect.width));
    watch.observe(el);
    return () => watch.disconnect();
  }, []);
  return [ref, width] as const;
}

// Where the 40 x 52 musician sits in its 28 px window, so that the head and the instrument show.
const CROP: Partial<Record<Instrument, [number, number]>> = { piano: [4, -4], violin: [0, 1], cello: [1, 1], bass: [-7, 1], timpani: [5, 3], reviewer: [-6, 0] };
// With a hand up there is a "!" bubble beside the head: these are moved so that no piece of it is cut into the window.
const HAND_UP: typeof CROP = { clarinet: [-8, 1], flute: [-10, 1], cello: [1, -3], bass: [-12, 1], timpani: [9, 3], reviewer: [-3, 0], trumpet: [-2, 1], tuba: [6, 1] };
export function Face({ team, role, state }: { team: string; role: string; state: string }) {
  const { musician } = useBand(team)[role] ?? guessSeat(role);
  const [left, top] = (poseFor(state) === "hand" && HAND_UP[musician]) || CROP[musician] || [-6, 1];
  return <span className="view-face"><span style={{ left, top }}><Musician instrument={musician} role={role} state={state} /></span></span>;
}

export function StateWords({ mark, words, faint }: { mark: MarkState; words: string; faint?: boolean }) {
  return <span className={`view-state${mark ? ` ${mark}` : ""}${faint ? " faint" : ""}`}><span className="slot">{mark && <StatusMark state={mark} />}</span><span className="words" title={words}>{words}</span></span>;
}

/** The frame both views stand in: as high as its content; the page scrolls. The switcher names the view, so its title is not drawn. */
export function ViewFrame({ title, legend, tools, body, className, refTo, style }: { title: string; legend: ReactNode; tools?: ReactNode; body: ReactNode; className: string; refTo: React.Ref<HTMLElement>; style?: CSSProperties }) {
  return (
    <section ref={refTo} className={`team-view ${className}`} aria-label={title} style={style}>
      <div className="view-head"><div className="view-legend" aria-hidden="true">{legend}</div>{tools}</div>
      <div className="view-body">{body}</div>
    </section>
  );
}

/** What stands above, or in place of, the view: a problem, or the logs still being read. */
export function ViewNote({ problem, reading }: { problem?: string | null; reading: boolean }) {
  const text = problem || (reading && "Reading today’s logs…");
  return text ? <p className="view-note" role={problem ? "alert" : undefined}>{text}</p> : null;
}

const LEGEND: Record<Bar["kind"], string> = { working: "Working", no_progress: "No progress", waiting: "Waiting for you" };

/** Each agent over time: what it did today, when it waited or made no progress, and where Assieme helped. */
export default function Score({ team, map, timeline, finished, now, onSelect, switcher, problem, starting = [], watch = null, fixesOn, helpOpen, onHelpOpen, onActivity, onOpenFixes }: ViewProps & { finished: boolean }) {
  const [ref, width] = useWidth();
  const narrow = width > 0 && width < NARROW;
  const [chosen, setChosen] = useState<Range>("4h");
  const [open, setOpen] = useState(false); // the finished agents of a large team
  const [pointed, setPointed] = useState<string | null>(null);
  const [focused, setFocused] = useState<string | null>(null);
  const [keyed, setKeyed] = useState(false); // the focus came from the keyboard
  const [dot, setDot] = useState<string | null>(null); // the fix whose dot is pointed at
  const list = useRef<HTMLUListElement>(null);
  const day = scoreModel({ map, timeline: timeline ?? { roles: [], handovers: [] }, now, finished, starting, range: "day" });
  const m = scoreModel({ map, timeline: timeline ?? { roles: [], handovers: [] }, now, finished, starting, range: narrow ? "hour" : chosen });

  const folded = open ? [] : m.folded;
  const rows = open ? [...m.rows, ...m.folded] : m.rows;
  const firstFolded = useRef(0);
  useEffect(() => { if (open) list.current?.children[firstFolded.current]?.querySelector("button")?.focus(); }, [open]); // the key that opened them is gone

  const reading = m.begun && (!timeline || timeline.ready === false); // an agent that starts has no log yet
  const active = [...day.rows, ...day.folded].some((r) => r.bars.length) || day.helps.length > 0;
  const drawn = !m.begun || (!!timeline && (active || !reading));
  const running = m.begun && m.to === now;
  const track = Math.max(0, (width || 892) - NAMES - COLUMN_GAP);
  const left: Place = (t) => Math.round(((t - m.from) / (m.to - m.from)) * track); // the one place of a time on the track
  const dotAt = (t: number) => Math.max(left(t), 8); // a dot at the start stays whole
  const seen = (t: number) => t >= m.from && t <= m.to;
  const middle = (i: number) => (i + 0.5) * ROW;
  const indexOf = (role: string) => rows.findIndex((r) => r.role === role);
  const assieme = rows.length + (folded.length ? 1 : 0); // the index of Assieme's line
  const helps = m.helps.filter((h) => seen(h.at));
  const lit = pointed ?? focused;
  const handovers = [...rows, ...folded].flatMap((r) => r.received.map((x) => ({ from: x.from, to: r.role, at: x.at })))
    .filter((h) => seen(h.at) && lit && (h.from === lit || h.to === lit) && (indexOf(h.from) >= 0 || indexOf(h.to) >= 0)).sort((a, b) => a.at - b.at);
  const edge = (narrow ? 0.25 : 0.12) * (m.to - m.from); // a label nearer to an end would run into the end's own
  const round = (m.begun ? ticks(m.from, m.to, narrow ? 2 : 4) : []).filter((t) => t > m.from + edge && t < m.to - edge);
  const { notes, more } = teamNotes(map, now, watch);
  const helped = helpedLine(map, now, finished, starting);
  const canOpen = notes.length > 0 || !!onOpenFixes;
  const opened = helpOpen && canOpen && helped !== null; // Assieme's line is one more row, with its notes under it
  /** Where a note's dot stands; the team's start can be a minute before its first agent's. Null: before the time shown. */
  const noteAt = (n: FixNote) => {
    if (n.kind === "watching") return running ? track - 0.5 : null;
    const at = n.kind === "setup" ? Math.max(n.at, day.from) : n.at;
    return seen(at) ? dotAt(at) : null;
  };
  const setup = notes.find((n) => n.kind === "setup");
  const setupX = setup ? noteAt(setup) : null;
  const kinds = new Set(rows.flatMap((r) => r.bars.map((b) => b.kind)));
  let labelled = -Infinity; // shortcut: a folded agent's name is left out where it would cover the one before, stack them if it is missed

  const legend = <>
    {(["working", "no_progress", "waiting"] as const).filter((k) => kinds.has(k) || (k === "working" && !kinds.size)).map((k) => <span key={k}><i className={`score-mark ${k}`} />{LEGEND[k]}</span>)}
  </>;

  const body = <>
    <ViewNote problem={problem} reading={reading} />
    {!drawn && !problem && <div className="score-room" style={{ height: (assieme - (helped === null ? 1 : 0)) * ROW }} />}{/* the note takes the last row's place: the page stays still when the rows come */}
    {drawn && (
      <div className="score-grid">
        <div className="score-axis" aria-hidden="true">
          <span className="score-track">
            <span>{clock(new Date(m.from))}</span>
            {round.map((t) => <span key={t} className="at" style={{ left: left(t) }}>{clock(new Date(t))}</span>)}
            {m.begun && <span className={running ? "end now" : "end"}>{running ? "Now" : clock(new Date(m.to))}</span>}
          </span>
        </div>
        <ul ref={list}>
          {rows.map((r) => {
            const dots = helps.filter((h) => h.role === r.role);
            const words = [details(r, m, running), ...dots.map((h) => `${said(h)}.`)].filter(Boolean).join(" ");
            const note = dots.find((h) => h.id === dot) ?? (keyed && focused === r.role ? dots[dots.length - 1] : undefined);
            const id = `score-${team}-${r.role}`.replace(/\s/g, "-");
            return (
              <li key={r.role} className={lit === r.role ? "lit" : undefined}>
                <button type="button" className="score-row" aria-label={r.spoken} aria-describedby={words ? id : undefined}
                  onClick={() => onSelect(r.role)} onMouseEnter={() => setPointed(r.role)} onMouseLeave={() => setPointed(null)}
                  onFocus={(e) => { setFocused(r.role); setKeyed(e.currentTarget.matches(":focus-visible")); }} onBlur={() => setFocused(null)}>
                  <span className="view-name"><Tooltip text={r.role} said><span className="role">{r.role}</span></Tooltip></span>
                  <Track r={r} m={m} left={left} running={running}>
                    {dots.map((h) => <span key={h.id} className="dot" style={{ left: dotAt(h.at) }} onMouseEnter={() => setDot(h.id)} onMouseLeave={() => setDot(null)} />)}
                  </Track>
                </button>
                {/* the row's description says it already */}
                {note && <ul className="dot-note" aria-hidden="true" style={{ left: NAMES + COLUMN_GAP + Math.max(0, Math.min(dotAt(note.at) - 118, track - 236)) }}><Note note={note} /></ul>}
                {words && <span id={id} className="sr-only">{words}</span>}
              </li>
            );
          })}
          {folded.length > 0 && (
            <li className="score-row">
              <span className="view-name"><TextAction className="score-more" onClick={() => { firstFolded.current = rows.length; setOpen(true); }}>Show {folded.length} finished</TextAction></span>
              <span className="score-track" />
            </li>
          )}
          {helped !== null && (
            <li className={`score-helped${opened ? " open" : ""}`}>
              <HelpedLine words={helped} open={opened} row={opened} onOpen={canOpen ? onHelpOpen : undefined} />
              {opened && <span className="score-track"><i className="line" /></span>}
            </li>
          )}
        </ul>
        <div className="score-under" aria-hidden="true" style={{ bottom: helped === null || opened ? 0 : ROW }}>{/* the last row ends them */}{round.map((t) => <i key={t} style={{ left: left(t) }} />)}{running && <i className="now" />}</div>
        <div className="score-over" aria-hidden="true">
          {opened && setupX !== null && <i className="dot own" style={{ left: setupX, top: middle(assieme) }} />}
          {opened && helps.map((h, i) => {
            const row = indexOf(h.role);
            return (
              <span key={i}>
                {row >= 0 && <i className="reach" style={{ left: dotAt(h.at), top: middle(row) + 8, height: middle(assieme) - middle(row) - 8 }} />}
                <i className="dot own" data-help={h.role} style={{ left: dotAt(h.at), top: middle(assieme) }} />
              </span>
            );
          })}
          {handovers.map((h, i) => {
            const [a, b] = [indexOf(h.from), indexOf(h.to)];
            const hidden = a < 0 ? h.from : b < 0 ? h.to : null; // folded: the line ends at its name on the folded row
            const [y1, y2] = hidden ? [middle(Math.max(a, b)), rows.length * ROW + 6] : [middle(Math.min(a, b)), middle(Math.max(a, b))];
            const x = left(h.at);
            const name = hidden && x - labelled > 0.16 * track ? hidden : null;
            if (name) labelled = x;
            return (
              <span key={i}>
                <i className="handover" data-handover={`${h.from} ${h.to}`} style={{ left: left(h.at), top: y1, height: y2 - y1 }} />
                {name && <span className="partner" style={{ left: x, top: rows.length * ROW + 8, transform: `translateX(-${(100 * x) / track}%)` }}>{name}</span>}
              </span>
            );
          })}
        </div>
      </div>
    )}
  </>;

  const tools = <>
    {m.canWiden && !narrow && <Segmented size="sm" label="Time shown" value={chosen} onChange={setChosen} options={[{ value: "4h", label: "4 hours" }, { value: "day", label: "Whole day" }]} />}
    {switcher}
  </>;
  return <>
    <ViewFrame refTo={ref} className={`score${narrow ? " narrow" : ""}`} title="Today, agent by agent" legend={drawn ? legend : null} tools={tools} body={body} />
    {opened && <FixNotes notes={notes} more={more} xs={drawn ? notes.map(noteAt) : undefined} trackWidth={track} stacked={narrow}
      fixesOn={fixesOn} onActivity={onActivity} onOpenFixes={onOpenFixes} />}
  </>;
}

/** An agent's line with its bars, each saying its times when it is pointed at, and the dots on it (`children`). */
function Track({ r, m, left, running, children }: { r: ScoreRow; m: ReturnType<typeof scoreModel>; left: Place; running: boolean; children: ReactNode }) {
  return (
    <span className="score-track">
      <i className="line" style={{ width: left(lineEnd(r, m)) }} />
      {r.bars.map((b, i) => (
        <Tooltip key={i} text={barText(b, m, running)} said>
          {/* 2 px of the line show between two bars that touch */}
          <i className={`bar ${b.kind}`} style={{ left: left(b.from), width: Math.max(0, left(b.to) - left(b.from) - (b.to === m.to ? 0 : 2)) }} />
        </Tooltip>
      ))}
      {children}
    </span>
  );
}
