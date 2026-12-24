import { useEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { guessSeat, useBand } from "./band";
import type { TeamMap, Timeline } from "./bridge";
import { clock } from "./format";
import type { Instrument } from "./instruments";
import Musician, { poseFor } from "./Musician";
import { FixNotes } from "./FixNotes";
import { COLUMN_GAP, NAMES, STATES, atWhen, details, gaps, latest, lineEnd, scoreModel, ticks, type Bar, type MarkState, type Range, type ScoreRow } from "./teamView";
import { AssiemeBadge, Segmented, StatusMark, TextAction } from "./ui";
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
  fixesOn?: boolean;
  onActivity: () => void;
  /** The fixes' settings; absent on a team Assieme only watches. */
  onOpenFixes?: () => void;
};

const NARROW_NAMES = 168;
type Place = (t: number) => number;
const NARROW = 560; // under it the marks, names and states no longer fit side by side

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

export function StateWords({ mark, words }: { mark: MarkState; words: string }) {
  return <span className={`view-state${mark ? ` ${mark}` : ""}`}><span className="slot">{mark && <StatusMark state={mark} />}</span><span className="words">{words}</span></span>;
}

/** The frame both views stand in: as high as its content; the page scrolls. */
export function ViewFrame({ title, legend, tools, body, className, refTo }: { title: string; legend: ReactNode; tools?: ReactNode; body: ReactNode; className: string; refTo: React.Ref<HTMLElement> }) {
  return (
    <section ref={refTo} className={`team-view ${className}`} aria-label={title}>
      <div className="view-head"><h3>{title}</h3><div className="view-legend" aria-hidden="true">{legend}</div>{tools}</div>
      <div className="view-body">{body}</div>
    </section>
  );
}

/** What stands above, or in place of, the view: a problem, the logs still being read, or that there is no activity. */
export function ViewNote({ problem, reading, empty }: { problem?: string | null; reading: boolean; empty: string | null }) {
  const text = problem || (reading ? "Reading today’s logs…" : empty);
  return text ? <p className="view-note" role={problem ? "alert" : undefined}>{text}</p> : null;
}

const LEGEND: Record<Bar["kind"], string> = { working: "Working", no_progress: "No progress", waiting: "Waiting for you" };

/** Each agent over time: what it did today, when it waited or made no progress, and where Assieme helped. */
export default function Score({ team, map, timeline, finished, now, onSelect, switcher, problem, fixesOn, onActivity, onOpenFixes }: ViewProps & { finished: boolean }) {
  const [ref, width] = useWidth();
  const narrow = width > 0 && width < NARROW;
  const [chosen, setChosen] = useState<Range>("4h");
  const [open, setOpen] = useState(false); // the finished agents of a large team
  const [pointed, setPointed] = useState<string | null>(null);
  const [focused, setFocused] = useState<string | null>(null);
  const list = useRef<HTMLUListElement>(null);
  const day = scoreModel({ map, timeline: timeline ?? { roles: [], handovers: [] }, now, finished, range: "day" });
  const m = scoreModel({ map, timeline: timeline ?? { roles: [], handovers: [] }, now, finished, range: narrow ? "hour" : chosen });

  const folded = open ? [] : m.folded;
  const rows = open ? [...m.rows, ...m.folded] : m.rows;
  const firstFolded = useRef(0);
  useEffect(() => { if (open) list.current?.children[firstFolded.current]?.querySelector("button")?.focus(); }, [open]); // the key that opened them is gone

  const reading = !timeline || timeline.ready === false;
  const active = [...day.rows, ...day.folded].some((r) => r.bars.length) || day.helps.length > 0;
  const running = m.to === now;
  const height = narrow ? 40 : 32;
  const track = Math.max(0, (width || 892) - (narrow ? NARROW_NAMES + COLUMN_GAP : NAMES + STATES + 2 * COLUMN_GAP));
  const left: Place = (t) => Math.round(((t - m.from) / (m.to - m.from)) * track); // the one place of a time on the track
  const dotAt = (t: number) => Math.max(left(t), 8); // a dot at the start stays whole
  const seen = (t: number) => t >= m.from && t <= m.to;
  const middle = (i: number) => (i + 0.5) * height;
  const indexOf = (role: string) => rows.findIndex((r) => r.role === role);
  const assieme = rows.length + (folded.length ? 1 : 0);
  const helps = m.helps.filter((h) => seen(h.at));
  const lit = pointed ?? focused;
  const handovers = [...rows, ...folded].flatMap((r) => r.received.map((x) => ({ from: x.from, to: r.role, at: x.at })))
    .filter((h) => seen(h.at) && lit && (h.from === lit || h.to === lit) && (indexOf(h.from) >= 0 || indexOf(h.to) >= 0)).sort((a, b) => a.at - b.at);
  const edge = (narrow ? 0.25 : 0.12) * (m.to - m.from); // a label nearer to an end would run into the end's own
  const round = ticks(m.from, m.to, narrow ? 2 : 4).filter((t) => t > m.from + edge && t < m.to - edge);
  const { fixed = 0, checking = 0 } = map.fixes_today ?? {};
  const counted = [fixed && `${fixed} fixed`, checking && `${checking} checking`].filter(Boolean).join(", ");
  const { notes, more } = latest(m.helps);
  const kinds = new Set(rows.flatMap((r) => r.bars.map((b) => b.kind)));
  const lastDone = Math.max(...day.folded.flatMap((r) => r.bars.map((b) => b.to)));
  let labelled = -Infinity; // shortcut: a folded agent's name is left out where it would cover the one before, stack them if it is missed

  const legend = <>
    {(["working", "no_progress", "waiting"] as const).filter((k) => kinds.has(k)).map((k) => <span key={k}><i className={`score-mark ${k}`} />{LEGEND[k]}</span>)}
    {rows.some((r) => r.received.some((x) => seen(x.at))) && <span><i className="score-mark received" />Work received</span>}
    {helps.length > 0 && <span><i className="score-mark helped" />Assieme helped</span>}
  </>;

  const body = <>
    <ViewNote problem={problem} reading={reading} empty={timeline && !active ? "No activity recorded today" : null} />
    {reading && !active && !problem && <div className="score-room" style={{ height: assieme * height }} />}{/* the note takes the last row's place: the page stays still when the rows come */}
    {timeline && active && (
      <div className="score-grid" style={{ "--score-row": `${height}px` } as CSSProperties}>
        <div className="score-axis" aria-hidden="true">
          <span className="score-track">
            <span>{clock(new Date(m.from))}</span>
            {round.map((t) => <span key={t} className="at" style={{ left: left(t) }}>{clock(new Date(t))}</span>)}
            <span className={running ? "end now" : "end"}>{running ? "Now" : clock(new Date(m.to))}</span>
          </span>
        </div>
        <ul ref={list}>
          {rows.map((r) => {
            const said = details(r, m, running);
            const id = `score-${team}-${r.role}`.replace(/\s/g, "-");
            return (
              <li key={r.role} className={lit === r.role ? "lit" : undefined}>
                <button type="button" className="score-row" aria-label={r.spoken} aria-describedby={said ? id : undefined}
                  onClick={() => onSelect(r.role)} onMouseEnter={() => setPointed(r.role)} onMouseLeave={() => setPointed(null)}
                  onFocus={() => setFocused(r.role)} onBlur={() => setFocused(null)}>
                  <span className="view-name">
                    {!narrow && <Face team={team} role={r.role} state={r.state.mark === "checking" ? "working" : map.panes.find((p) => p.role === r.role)?.state ?? "idle"} />}
                    <span className="role" title={r.role}>{r.role}</span>
                  </span>
                  <Track r={r} m={m} left={left} />
                  <StateWords {...r.state} />
                </button>
                {said && <span id={id} className="sr-only">{said}</span>}
              </li>
            );
          })}
          {folded.length > 0 && (
            <li className="score-row">
              <span className="view-name"><TextAction className="score-more" onClick={() => { firstFolded.current = rows.length; setOpen(true); }}>Show {folded.length} finished</TextAction></span>
              <span className="score-track" />
              {Number.isFinite(lastDone) && <StateWords mark="done" words={`Last one ${atWhen(lastDone, now)}`} />}
            </li>
          )}
          <li className="score-row assieme">
            <span className="view-name">{!narrow && <span className="view-face badge" aria-hidden="true"><AssiemeBadge /></span>}<span className="role">Assieme</span></span>
            <span className="score-track"><i className="line" /></span>
            <StateWords mark={null} words={counted || (m.helps.length ? `Last helped ${atWhen(m.helps[m.helps.length - 1].at, now)}` : "No agent needed help")} />
          </li>
        </ul>
        <div className="score-under" aria-hidden="true">{round.map((t) => <i key={t} style={{ left: left(t) }} />)}</div>
        <div className="score-over" aria-hidden="true">
          {running && <i className="now" />}
          {helps.map((h, i) => {
            const row = indexOf(h.role);
            return (
              <span key={i}>
                {row >= 0 && <i className="reach" style={{ left: dotAt(h.at), top: middle(row) + 8, height: middle(assieme) - middle(row) - 8 }} />}
                {row >= 0 && <i className="dot" style={{ left: dotAt(h.at), top: middle(row) }} />}
                <i className="dot own" data-help={h.role} style={{ left: dotAt(h.at), top: middle(assieme) }} />
              </span>
            );
          })}
          {handovers.map((h, i) => {
            const [a, b] = [indexOf(h.from), indexOf(h.to)];
            const hidden = a < 0 ? h.from : b < 0 ? h.to : null; // folded: the line ends at its name on the folded row
            const [y1, y2] = hidden ? [middle(Math.max(a, b)), rows.length * height + 6] : [middle(Math.min(a, b)), middle(Math.max(a, b))];
            const x = left(h.at);
            const name = hidden && x - labelled > 0.16 * track ? hidden : null;
            if (name) labelled = x;
            return (
              <span key={i}>
                <i className="handover" data-handover={`${h.from} ${h.to}`} style={{ left: left(h.at), top: y1, height: y2 - y1 }} />
                {name && <span className="partner" style={{ left: x, top: rows.length * height + 8, transform: `translateX(-${(100 * x) / track}%)` }}>{name}</span>}
              </span>
            );
          })}
          {rows.flatMap((r, row) => r.received.filter((x) => seen(x.at)).map((x, i) => <i key={`${r.role}-${i}`} className="received" style={{ left: left(x.at), top: middle(row) }} />))}
        </div>
      </div>
    )}
  </>;

  const tools = <>
    {m.canWiden && !narrow && <Segmented size="sm" label="Time shown" value={chosen} onChange={setChosen} options={[{ value: "4h", label: "4 hours" }, { value: "day", label: "Whole day" }]} />}
    {switcher}
  </>;
  return <>
    <ViewFrame refTo={ref} className={`score${narrow ? " narrow" : ""}`} title="Today, agent by agent" legend={timeline && active ? legend : null} tools={tools} body={body} />
    <FixNotes notes={notes} more={more} xs={timeline && active ? notes.map((n) => (seen(n.at) ? dotAt(n.at) : null)) : undefined} trackWidth={track} stacked={narrow}
      fixesOn={fixesOn} onActivity={onActivity} onOpenFixes={onOpenFixes} />
  </>;
}

/** An agent's line with its bars, and the words for each stretch without one. */
function Track({ r, m, left }: { r: ScoreRow; m: ReturnType<typeof scoreModel>; left: Place }) {
  const end = left(m.to);
  const empty = gaps(r, m);
  const longest = empty.reduce((a, b) => (b.to - b.from > a.to - a.from ? b : a), empty[0]);
  return (
    <span className="score-track">
      <i className="line" style={{ width: left(lineEnd(r, m)) }} />
      {r.bars.map((b, i) => (
        // 2 px of the line show between two bars that touch
        <i key={i} className={`bar ${b.kind}`} style={{ left: left(b.from), width: Math.max(0, left(b.to) - left(b.from) - (b.to === m.to ? 0 : 2)) }} />
      ))}
      {empty.map((g) => {
        const x = (left(g.from) + left(g.to)) / 2;
        return (
          <span key={g.from} className={`score-gap${g === longest ? " longest" : ""}`}>
            <i style={{ left: x, width: left(g.to) - left(g.from) }} />
            <span style={{ left: x, transform: `translateX(-${end ? (100 * x) / end : 0}%)` }}>No activity recorded</span>
          </span>
        );
      })}
    </span>
  );
}
