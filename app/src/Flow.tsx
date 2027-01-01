import { useId, type CSSProperties } from "react";
import { guessSeat, useBand } from "./band";
import type { Instrument } from "./instruments";
import Musician, { poseFor } from "./Musician";
import { ViewFrame, ViewNote, useWidth, type ViewProps } from "./Score";
import { FixNotes, HelpedLine } from "./FixNotes";
import { flowLayout, flowModel, helpedLine, teamNotes, type FlowAgent, type FlowMap, type MarkState } from "./teamView";
import { StatusMark, Tooltip } from "./ui";
import "./Flow.css";

const LIST_BELOW = 560;
/** The Score of as many agents, so that switching keeps Assieme's line and the notes in their place: its head and times, a
 *  row for each agent and Assieme's `line`. shortcut: a map taller than that stands lower, when switching must never move them. */
const SCORE_HEIGHT = (agents: number, line: boolean) => 56 + 32 * (agents + (line ? 1 : 0));

// Where the 40 x 52 musician sits in its 28 px window, so that the head and the instrument show.
const CROP: Partial<Record<Instrument, [number, number]>> = { piano: [4, -4], violin: [0, 1], cello: [1, 1], bass: [-7, 1], timpani: [5, 3], reviewer: [-6, 0] };
// With a hand up there is a "!" bubble beside the head: these are moved so that no piece of it is cut into the window.
const HAND_UP: typeof CROP = { clarinet: [-8, 1], flute: [-10, 1], cello: [1, -3], bass: [-12, 1], timpani: [9, 3], reviewer: [-3, 0], trumpet: [-2, 1], tuba: [6, 1] };
function Face({ team, role, state }: { team: string; role: string; state: string }) {
  const { musician } = useBand(team)[role] ?? guessSeat(role);
  const [left, top] = (poseFor(state) === "hand" && HAND_UP[musician]) || CROP[musician] || [-6, 1];
  return <span className="view-face"><span style={{ left, top }}><Musician instrument={musician} role={role} state={state} /></span></span>;
}

function StateWords({ mark, words, faint }: { mark: MarkState; words: string; faint?: boolean }) {
  return <span className={`view-state${mark ? ` ${mark}` : ""}${faint ? " faint" : ""}`}><span className="slot">{mark && <StatusMark state={mark} />}</span><Tooltip text={words} said><span className="words">{words}</span></Tooltip></span>;
}

let pen: CanvasRenderingContext2D | null = null;
/** The width of a card's line of words in the font it is drawn in; undefined where there is no canvas (tests). */
const wide = typeof CanvasRenderingContext2D === "undefined" ? undefined : (words: string) => {
  pen ??= document.createElement("canvas").getContext("2d");
  if (!pen) return words.length * 7.1;
  pen.font = `14px ${getComputedStyle(document.documentElement).getPropertyValue("--font-ui")}`;
  return pen.measureText(words).width;
};

/** How work moves between agents: a map for a small team, a list in numbered steps for a large one or a narrow window. */
export default function Flow({ team, map, timeline, finished, now, onSelect, switcher, problem, starting, watch = null, fixesOn, helpOpen, onHelpOpen, onActivity, onOpenFixes }: ViewProps & { finished: boolean }) {
  const [ref, width] = useWidth();
  const id = useId();
  const m = flowModel({ map, timeline: timeline ?? { roles: [], handovers: [] }, now, finished, starting });
  const any = m.lines.length > 0;
  const narrow = width > 0 && width < LIST_BELOW;
  const drawn = !narrow ? flowLayout(m, width || 892, now, wide) : null;
  const states = new Map(map.panes.map((p) => [p.role, p.state]));

  const agent = (a: FlowAgent, n: string) => {
    const card = drawn?.cards.find((c) => c.role === a.role);
    const said = a.said ? `${id}-${n}` : undefined;
    const note = [a.cause, a.held && "Routine messages held"].filter(Boolean).join(" · ");
    return (
      <li key={a.role}>
        <button type="button" className={card ? `flow-card ${a.state.mark ?? ""}` : "flow-row"} aria-label={a.spoken} aria-describedby={said}
          onClick={() => onSelect(a.role)} style={card && { left: card.x, top: card.y, width: card.w }}>
          {card ? <>
            <Face team={team} role={a.role} state={a.state.mark === "checking" ? "working" : states.get(a.role) ?? "idle"} />
            <span className="text">
              <span className="name"><Tooltip text={a.role} said><span className="role">{a.role}</span></Tooltip>{a.state.mark && <StatusMark state={a.state.mark} />}</span>
              <Tooltip text={a.state.words} said><span className="state">{a.state.words}</span></Tooltip>
            </span>
          </> : <>
            <Tooltip text={a.role} said><span className="role">{a.role}</span></Tooltip>
            <StateWords {...a.state} />
            <span className="work">{a.work}</span>
          </>}
        </button>
        {card && drawn && note && (
          <Tooltip text={note} said>
            <span className={`flow-note${a.cause ? "" : " held"}`} aria-hidden="true" style={card.note === "beside"
              ? { left: card.x + card.w + 12, top: card.y + 16, maxWidth: drawn.width - card.x - card.w - 12 } : { left: card.x + 8, top: card.y + 54, maxWidth: card.w }}>{note}</span>
          </Tooltip>
        )}
        {said && <span id={said} className="sr-only">{a.said}</span>}
      </li>
    );
  };
  const steps = m.steps.map((s, i) => (
    <li key={s.step}><span className={drawn ? "sr-only" : "step"}>Step {s.step}</span><ul>{s.agents.map((a, k) => agent(a, `${i}-${k}`))}</ul></li>
  ));

  const early = !!starting?.length && map.panes.every((p) => starting.includes(p.role)); // an agent that starts has no log yet
  const reading = !early && (!timeline || timeline.ready === false);
  const { notes, more } = teamNotes(map, now, watch);
  const helped = helpedLine(map, now, finished, starting);
  const canOpen = notes.length > 0 || !!onOpenFixes;
  const opened = helpOpen && canOpen && helped !== null;
  const body = <>
    <ViewNote problem={problem} reading={reading} />
    {(any || early || !reading) && (drawn
      ? <div className="flow-map" style={{ width: drawn.width, height: drawn.height } as CSSProperties}><Lines drawn={drawn} id={id} /><ol>{steps}</ol></div>
      : <ol className="flow-list">{steps}</ol>)}
    {helped !== null && <HelpedLine words={helped} open={opened} onOpen={canOpen ? onHelpOpen : undefined} />}
  </>;
  return <>
    <ViewFrame refTo={ref} className={`flow${narrow ? " narrow" : ""}`} title="How work moves through the team" tools={switcher} body={body} style={drawn ? { minHeight: SCORE_HEIGHT(map.panes.length, helped !== null) } : undefined} />
    {opened && <FixNotes notes={notes} more={more} stacked={narrow} fixesOn={fixesOn} onActivity={onActivity} onOpenFixes={onOpenFixes} />}
  </>;
}

/** The lines and their times. A screen reader has them in each agent's own words. */
function Lines({ drawn, id }: { drawn: FlowMap; id: string }) {
  const head = `${id}-arrow`;
  return <>
    <svg className="flow-lines" width={drawn.width} height={drawn.height} aria-hidden="true">
      <defs><marker id={head} viewBox="0 0 6 10" refX="5" refY="5" markerWidth="6" markerHeight="10" markerUnits="userSpaceOnUse" orient="auto-start-reverse"><path className="flow-line" d="M1 1l4 4-4 4" /></marker></defs>
      {drawn.lines.map((l) => (
        <path key={`${l.a} ${l.b}`} className="flow-line" data-line={`${l.a} ${l.b}`} d={rounded(l.points)} markerEnd={`url(#${head})`} markerStart={l.both ? `url(#${head})` : undefined} />
      ))}
    </svg>
    {drawn.lines.map((l) => l.label && (
      <span key={`${l.a} ${l.b}`} className="flow-time" aria-hidden="true" style={{ left: l.label.x, top: l.label.y }}>
        {l.label.above && <span className="above">{l.label.above}</span>}{l.label.below && <span className="below">{l.label.below}</span>}
      </span>
    ))}
  </>;
}

/** Level and upright pieces with 8 px corners, which stop 3 px before the card they point at. */
function rounded(points: [number, number][]): string {
  const p = points.map((x) => [...x] as [number, number]);
  const end = p.length - 1;
  p[end] = toward(p[end], p[end - 1], 3);
  let d = `M${p[0][0]} ${p[0][1]}`;
  for (let i = 1; i < end; i++) {
    const r = Math.min(8, far(p[i - 1], p[i]) / 2, far(p[i], p[i + 1]) / 2);
    const [a, b] = [toward(p[i], p[i - 1], r), toward(p[i], p[i + 1], r)];
    d += `L${a[0]} ${a[1]}Q${p[i][0]} ${p[i][1]} ${b[0]} ${b[1]}`;
  }
  return `${d}L${p[end][0]} ${p[end][1]}`;
}
const far = (a: [number, number], b: [number, number]) => Math.abs(a[0] - b[0]) + Math.abs(a[1] - b[1]);
const toward = (a: [number, number], b: [number, number], by: number): [number, number] => [a[0] + Math.sign(b[0] - a[0]) * by, a[1] + Math.sign(b[1] - a[1]) * by];
