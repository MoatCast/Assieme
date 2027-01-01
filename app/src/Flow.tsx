import { useId, type CSSProperties } from "react";
import { Face, StateWords, ViewFrame, ViewNote, useWidth, type ViewProps } from "./Score";
import { FixNotes } from "./FixNotes";
import { flowLayout, flowModel, helpedLine, teamNotes, type FlowAgent, type FlowMap } from "./teamView";
import { AssiemeBadge, StatusMark } from "./ui";
import "./Flow.css";

const LIST_BELOW = 560;
/** The Score of as many agents, so that switching keeps the notes in their place: its head and times, a row for each agent
 *  and Assieme's, and the 12 px its notes stand lower. */
const SCORE_HEIGHT = (agents: number) => 56 + 32 * (agents + 1) + 12;

let pen: CanvasRenderingContext2D | null = null;
/** The width of a card's line of words in the font it is drawn in; undefined where there is no canvas (tests). */
const wide = typeof CanvasRenderingContext2D === "undefined" ? undefined : (words: string) => {
  pen ??= document.createElement("canvas").getContext("2d");
  if (!pen) return words.length * 7.1;
  pen.font = `14px ${getComputedStyle(document.documentElement).getPropertyValue("--font-ui")}`;
  return pen.measureText(words).width;
};

/** How work moves between agents: a map for a small team, a list in numbered steps for a large one or a narrow window. */
export default function Flow({ team, map, timeline, finished, now, onSelect, switcher, problem, starting, watch = null, fixesOn, onActivity, onOpenFixes }: ViewProps & { finished: boolean }) {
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
              <span className="name"><span className="role" title={a.role}>{a.role}</span>{a.state.mark && <StatusMark state={a.state.mark} />}</span>
              <span className="state" title={a.state.words}>{a.state.words}</span>
            </span>
          </> : <>
            <span className="role" title={a.role}>{a.role}</span>
            <StateWords {...a.state} />
            <span className="work">{a.work}</span>
          </>}
        </button>
        {card && drawn && note && (
          <span className={`flow-note${a.cause ? "" : " held"}`} aria-hidden="true" title={note} style={card.note === "beside"
            ? { left: card.x + card.w + 12, top: card.y + 16, maxWidth: drawn.width - card.x - card.w - 12 } : { left: card.x + 8, top: card.y + 54, maxWidth: card.w }}>{note}</span>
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
  const body = <>
    <ViewNote problem={problem} reading={reading} />
    {(any || early || !reading) && (drawn
      ? <div className="flow-map" style={{ width: drawn.width, height: drawn.height } as CSSProperties}><Lines drawn={drawn} id={id} /><ol>{steps}</ol></div>
      : <ol className="flow-list">{steps}</ol>)}
    <div className="flow-assieme">
      <span className="view-name"><span className="view-face badge" aria-hidden="true"><AssiemeBadge /></span><span className="role">Assieme</span></span>
      <StateWords mark={null} words={helpedLine(map, now, finished, starting) ?? ""} />
    </div>
  </>;
  const legend = drawn && any && <span><svg width="20" height="10" viewBox="0 0 20 10"><path className="flow-line" d="M1 5h17M14 1l4 4-4 4" /></svg>Work handed over, and when</span>;
  const { notes, more } = teamNotes(map, now, watch);
  return <>
    <ViewFrame refTo={ref} className={`flow${narrow ? " narrow" : ""}`} title="How work moves through the team" legend={legend} tools={switcher} body={body} style={drawn ? { minHeight: SCORE_HEIGHT(map.panes.length) } : undefined} />
    <FixNotes notes={notes} more={more} stacked={narrow} fixesOn={fixesOn} onActivity={onActivity} onOpenFixes={onOpenFixes} />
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
