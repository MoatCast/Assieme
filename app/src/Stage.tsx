// The stage is the team map (Paper "Main window: the stage, storyboard"): the band seated on the 1x backdrop, Assieme
// conducting from the podium, a name tag above each musician that selects its agent, and work moving as notes that hop
// from one musician to another. Hovering or selecting a tag dims the agents it has no exchange with today and shows its
// partners' counts on their tags. A big team sits in sections with a sign each. Pace: band 300 ms a frame (Musician's
// clock), conductor 1.2 s a bar, a note's flight 2.5 s, one moment at a time with at least 4 s of quiet between; still
// under Reduce Motion, with Musicians Still, or while the window is not in front.
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { guessSeat, useBand } from "./band";
import type { MapEdge, MapGroup, MapNode } from "./bridge";
import Musician, { poseFor } from "./Musician";
import { useMusicianMode } from "./musicianMode";
import type { Instrument } from "./instruments";
import { AssiemeBadge } from "./ui";
import backdrop from "./assets/stage/backdrop.png";
import note from "./assets/stage/note.png";
import "./Stage.css";

const FILES = import.meta.glob<string>("./assets/stage/conductor-*.png", { eager: true, query: "?url", import: "default" });
const conductor = (k: number | "hold") => FILES[`./assets/stage/conductor-${k}.png`];

/** The 1x stage (art/band/stage, stage_v2.py): 445 × 100, floors at y 72 (back) and 95 (front). */
export const W = 445;
export const H = 100;
const FRONT = 95;
const BACK = 72;
const COND = { x: 351, y: 84 }; // the podium: centre x, top surface y
const COND_H = 53; // his frame: 48 px from hair to soles, and the raised baton
const BAND = { from: 28, to: 312 }; // x the band sits across, clear of the left curtain (its edge is at 24) and the podium
const BAR_MS = 150; // 8 conductor frames make a 1.2 s bar
const FLIGHT_MS = 2500;
const QUIET_MS = 4000;
const FOCUS_FLIGHT_MS = 2000;

export type Flight = { from: string; to: string; t: number };

/** With an agent in focus only its traffic plays (spec 2026-11-25, "Only its traffic plays"): each of its links sends a
 *  note in its own direction every 14 s / √messages (never more often than every 2.5 s), the links staggered 0.5 s
 *  apart, each flight taking 2 s. The notes in the air `ms` after the focus began. */
export function focusFlights(links: MapEdge[], ms: number): Flight[] {
  return links.flatMap((e, i) => {
    const since = ms - 500 * i;
    if (since < 0) return [];
    const t = (since % Math.max(2500, 14000 / Math.sqrt(e.wakes))) / FOCUS_FLIGHT_MS;
    return t < 1 ? [{ from: e.from, to: e.to, t }] : [];
  });
}
const BIG = 8; // more agents than this, with groups: sections
const SPREAD = 96; // the widest gap between neighbours, so a small band still fills the stage
const TAG_MAX = 128; // a name tag's widest, CSS px (Stage.css)
const TAG_H = 26; // a tag's height with its edge, CSS px
const ASSIEME_TAG = 96; // about the width of the Assieme tag, CSS px
const BUBBLE = 12; // the "!" bubble rises up to 11 px above the 40 × 52 sprite (cello): a raised hand's tag sits over it

/** Strings and the reviewer in front; the piano and the bass at the back, as in the storyboard. */
const BACK_ROW: Instrument[] = ["piano", "bass", "trumpet"];
/** Their art starts in the top 3 rows of the sprite's box: the bass's and the cello's scrolls, a tall player's hair. */
const TALL: Instrument[] = ["bass", "cello", "flute", "trumpet", "horn", "tuba"];

/** Hide the stage leaves a slim "Show the stage" bar; shown by default. Follows the other windows. */
export const STAGE_KEY = "assieme.stage";
const CHANGED = "assieme-stage";
const savedShown = () => {
  try {
    return localStorage.getItem(STAGE_KEY) !== "hidden";
  } catch {
    return true;
  }
};
export function useStageShown(): [boolean, (shown: boolean) => void] {
  const [shown, setShown] = useState(savedShown);
  useEffect(() => {
    const follow = () => setShown(savedShown());
    const fromOther = (e: StorageEvent) => (e.key === STAGE_KEY || e.key === null) && follow();
    window.addEventListener(CHANGED, follow);
    window.addEventListener("storage", fromOther);
    return () => { window.removeEventListener(CHANGED, follow); window.removeEventListener("storage", fromOther); };
  }, []);
  const set = (on: boolean) => {
    try {
      if (on) localStorage.removeItem(STAGE_KEY);
      else localStorage.setItem(STAGE_KEY, "hidden");
    } catch {
      // storage refused: the choice lasts until the window closes
    }
    window.dispatchEvent(new Event(CHANGED));
  };
  return [shown, set];
}

function useReducedMotion() {
  const q = typeof window.matchMedia === "function" ? window.matchMedia("(prefers-reduced-motion: reduce)") : null;
  const [reduced, setReduced] = useState(!!q?.matches);
  useEffect(() => {
    if (!q?.addEventListener) return;
    const on = (e: MediaQueryListEvent) => setReduced(e.matches);
    q.addEventListener("change", on);
    return () => q.removeEventListener("change", on);
  }, [q]);
  return reduced;
}

/** The window is in front: the stage moves only then. */
export function useInFront() {
  const get = () => typeof document === "undefined" || (!document.hidden && (typeof document.hasFocus !== "function" || document.hasFocus()));
  const [front, setFront] = useState(get);
  useEffect(() => {
    const on = () => setFront(get());
    ["focus", "blur", "visibilitychange"].forEach((e) => window.addEventListener(e, on));
    return () => ["focus", "blur", "visibilitychange"].forEach((e) => window.removeEventListener(e, on));
  }, []);
  return front;
}

export type Seat = { role: string; instrument: Instrument; x: number; floor: number; group: string | null };

/** Where each musician sits: evenly across the band's width, the piano and the bass a row back. A big team sits
 *  group by group, so each section is together. */
export function seat(nodes: { role: string; group: string | null }[], instrumentOf: (role: string) => Instrument, sections: boolean): Seat[] {
  const order = sections
    ? [...nodes].sort((a, b) => (a.group === b.group ? 0 : a.group === null ? 1 : b.group === null ? -1 : a.group.localeCompare(b.group)))
    : nodes;
  const n = order.length;
  const step = n > 1 ? Math.min(SPREAD, (BAND.to - BAND.from - 40) / (n - 1)) : 0;
  const start = BAND.from + (BAND.to - BAND.from - 40 - step * (n - 1)) / 2; // the band centred, not bunched on the left
  return order.map((node, i) => {
    const instrument = instrumentOf(node.role);
    // Crowded: alternate rows so no two neighbours stand on one line.
    const back = step < 44 ? i % 2 === 1 : BACK_ROW.includes(instrument);
    return { role: node.role, instrument, x: Math.round(start + i * step), floor: back ? BACK : FRONT, group: sections ? node.group : null };
  });
}

/** Where a tag's bottom edge sits, CSS px from the stage's top: on the musician's head (over the top of an instrument
 *  that rises above it), or above the "!" bubble of a raised hand. Never above the stage's top edge, where it would be cut off. */
export function tagBottom(s: Seat, k: number, raised: boolean): number {
  return Math.max(TAG_H, Math.round((s.floor - 52 + (raised ? -BUBBLE : TALL.includes(s.instrument) ? 1 : 4)) * k));
}

/** How wide each name tag may be, in CSS px at scale k, so no two tags overlap: half the gap to the nearest tag on a
 *  line near enough to touch, the Assieme tag over the podium included. A long name ends in "…". */
export function tagRoom(seats: Seat[], k: number, raised: ReadonlySet<string> = new Set()): number[] {
  const tagY = (s: Seat) => tagBottom(s, k, raised.has(s.role));
  return seats.map((s) => {
    let room = TAG_MAX;
    for (const t of seats) {
      if (t === s || Math.abs(tagY(t) - tagY(s)) >= TAG_H) continue;
      room = Math.min(room, Math.abs(t.x - s.x) * k - 4); // two tags each this wide meet halfway, 4 px apart
    }
    if (Math.abs((COND.y - COND_H) * k - tagY(s)) < TAG_H) room = Math.min(room, 2 * ((COND.x - s.x - 20) * k - ASSIEME_TAG / 2 - 4));
    return Math.max(24, Math.floor(room));
  });
}

/** The stage's scale and left edge, CSS px, in a box `width` wide (Paper "the stage, storyboard", sketch 8). Whole
 *  pixels only. The whole stage at the largest scale that fits; below 2x, still 2x when the band and the podium fit,
 *  with the curtains and the empty floor at the sides cut off and the band and podium centred. Name tags (TAG_MAX
 *  and ASSIEME_TAG CSS px wide) count, so a musician or a tag is never cut. */
export function stageFit(width: number, seats: Seat[]): { k: number; x0: number } {
  const whole = Math.max(1, Math.floor(width / W));
  const k = whole >= 2 ? whole : 2;
  const lo = Math.min(COND.x - 19, ...seats.map((s) => Math.min(s.x, s.x + 20 - TAG_MAX / 2 / k))) - 4;
  const hi = Math.max(COND.x + 19, COND.x + ASSIEME_TAG / 2 / k) + 4;
  if (whole < 2 && (hi - lo) * k > width) return { k: 1, x0: Math.max(0, Math.round((width - W) / 2)) };
  if (W * k <= width) return { k, x0: Math.round((width - W * k) / 2) };
  const centred = Math.round(width / 2 - ((lo + hi) / 2) * k);
  return { k, x0: Math.min(0, Math.max(width - W * k, centred)) }; // the art always fills the box
}

/** A note's place along its arc from one head to another, u in [0, 1]; longer hops rise higher. */
export function arc(a: { x: number; y: number }, b: { x: number; y: number }, u: number) {
  const lift = 6 + 0.12 * Math.hypot(b.x - a.x, b.y - a.y);
  const mx = (a.x + b.x) / 2;
  const my = Math.max(4, Math.min(a.y, b.y) - lift);
  const v = 1 - u;
  return { x: v * v * a.x + 2 * v * u * mx + u * u * b.x, y: v * v * a.y + 2 * v * u * my + u * u * b.y };
}

/** Who an agent exchanged messages with today, from its side: "sent 41", "received 5", "3 messages with no new work". */
export function partners(role: string, edges: MapEdge[]) {
  const out = new Map<string, { sent: number; received: number; empty: number }>();
  for (const e of edges) {
    if (e.from !== role && e.to !== role) continue;
    const other = e.from === role ? e.to : e.from;
    const p = out.get(other) ?? { sent: 0, received: 0, empty: 0 };
    if (e.from === role) p.received += e.wakes; // the partner's side: it received what this agent sent
    else p.sent += e.wakes;
    p.empty += e.empty;
    out.set(other, p);
  }
  return out;
}

const needsYou = (s: string) => s === "asking" || s === "stuck";
/** A stuck agent Assieme is fixing keeps playing; it raises its hand only when it needs the person. */
export const poseOf = (n: MapNode, fixing: boolean) => (n.paused ? "asking" : n.state === "stuck" && fixing ? "working" : n.state === "waiting" ? "idle" : n.state);

export default function Stage({ team, nodes, edges = [], groups = [], checking = [], selected = null, onSelect, onOpenGroup }: {
  team?: string | null;
  /** Agents Assieme is fixing now. */
  checking?: string[];
  nodes: MapNode[];
  edges?: MapEdge[];
  groups?: MapGroup[] | null;
  /** The agent selected in the list: its tag turns ivory and the stage shows its traffic. */
  selected?: string | null;
  onSelect?: (role: string) => void;
  /** A section's sign opens that group in the list. */
  onOpenGroup?: (group: string) => void;
}) {
  const band = useBand(team);
  const mode = useMusicianMode();
  const reduced = useReducedMotion();
  const front = useInFront();
  // The conductor conducts, and notes fly, only while someone plays; otherwise Assieme rests with the baton down.
  const playing = nodes.some((n) => poseOf(n, checking.includes(n.role)) === "working");
  const moving = mode === "animated" && !reduced && front && playing;
  const box = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(2 * W);
  const [hover, setHover] = useState<string | null>(null);
  useEffect(() => { setHover(null); setHoverGroup(null); }, [team]);
  const [hoverGroup, setHoverGroup] = useState<string | null>(null);
  const [bar, setBar] = useState(0);
  const [flights, setFlights] = useState<Flight[]>([]);

  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    // Whole pixels only: the art never smooths, and the spare width is shared on both sides.
    const fit = () => el.clientWidth && setWidth(el.clientWidth);
    fit();
    if (typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(fit);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const sections = nodes.length > BIG && !!groups?.length;
  const seats = useMemo(
    () => seat(nodes, (r) => (band[r] ?? guessSeat(r)).musician, sections),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [nodes.map((n) => n.role + n.group).join(), JSON.stringify(band), sections],
  );
  const { k, x0 } = stageFit(width, seats);
  const at = new Map(seats.map((s) => [s.role, s]));
  const raised = new Set(nodes.filter((n) => poseFor(poseOf(n, checking.includes(n.role))) === "hand").map((n) => n.role));
  const room = tagRoom(seats, k, raised);
  const head = (role: string) => {
    const s = at.get(role);
    return s ? { x: s.x + 20, y: s.floor - 52 + 4 } : { x: COND.x, y: COND.y - COND_H };
  };
  const focus = hover ?? selected;
  const mates = focus ? partners(focus, edges) : null;
  const groupOf = new Map(nodes.map((n) => [n.role, n.group]));

  // The conductor keeps a 1.2 s bar while the stage moves.
  useEffect(() => {
    if (!moving) return setBar(0);
    const t = setInterval(() => setBar((b) => (b + 1) % 8), BAR_MS);
    return () => clearInterval(t);
  }, [moving]);

  // One note at a time along today's links, a busier link more often; with an agent in focus, only its traffic, every
  // link on its own clock.
  useEffect(() => {
    if (!moving) return setFlights([]);
    const links = edges.filter((e) => at.has(e.from) && at.has(e.to) && e.wakes > 0 && (!focus || e.from === focus || e.to === focus));
    if (!links.length) return setFlights([]);
    if (focus) {
      const start = Date.now();
      const t = setInterval(() => setFlights(focusFlights(links, Date.now() - start)), 100);
      return () => { clearInterval(t); setFlights([]); };
    }
    let stopped = false;
    let timer: ReturnType<typeof setTimeout>;
    const next = () => {
      const total = links.reduce((n, e) => n + e.wakes, 0);
      let pick = Math.random() * total;
      const e = links.find((l) => (pick -= l.wakes) < 0) ?? links[0];
      const start = Date.now();
      const step = () => {
        if (stopped) return;
        const t = (Date.now() - start) / FLIGHT_MS;
        if (t >= 1) {
          setFlights([]);
          timer = setTimeout(next, QUIET_MS);
          return;
        }
        setFlights([{ from: e.from, to: e.to, t }]);
        timer = setTimeout(step, 100);
      };
      step();
    };
    timer = setTimeout(next, 1000);
    return () => { stopped = true; clearTimeout(timer); };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [moving, focus, JSON.stringify(edges), seats]);

  const dim = (role: string) => {
    if (raised.has(role)) return false; // who needs you stays lit, whoever is in focus
    if (hoverGroup) return groupOf.get(role) !== hoverGroup;
    return !!focus && role !== focus && !mates?.has(role);
  };
  const tagShown = (s: Seat) => !sections || !s.group || s.group === hoverGroup;
  const signs = sections ? groups!.map((g) => {
    const xs = seats.filter((s) => s.group === g.name).map((s) => s.x);
    return xs.length ? { name: g.name, count: g.roles.length, x: (Math.min(...xs) + Math.max(...xs)) / 2 + 20 } : null;
  }).filter(Boolean) as { name: string; count: number; x: number }[] : [];

  const waiting = nodes.filter((n) => (needsYou(n.state) && !checking.includes(n.role)) || n.paused).length;
  const label = `The band: ${nodes.length} ${nodes.length === 1 ? "agent" : "agents"}${waiting ? `, ${waiting} ${waiting === 1 ? "needs" : "need"} you` : ""}`;
  const notes = flights.map((f) => arc(head(f.from), head(f.to), f.t));
  const px = (n: number) => Math.round(n * k);

  return (
    <div className="stage" ref={box} style={{ height: px(H) }} role="group" aria-label={label} onMouseLeave={() => { setHover(null); setHoverGroup(null); }}>
      <div className="stage-art" style={{ transform: `scale(${k})`, left: x0 }} aria-hidden="true">
        <img className="stage-backdrop" src={backdrop} alt="" width={W} height={H} draggable={false} />
        {[...seats].sort((a, b) => a.floor - b.floor).map((s) => {
          const n = nodes.find((x) => x.role === s.role)!;
          const done = n.state === "idle"; // stopped already shows grey (Musician.css): one treatment, not both
          return (
            <span key={s.role} className={`stage-player${dim(s.role) ? " dim" : ""}${done ? " done" : ""}`} style={{ left: s.x, top: s.floor - 52 }}>
              <Musician instrument={s.instrument} state={poseOf(n, checking.includes(s.role))} role={s.role} scale={1} />
            </span>
          );
        })}
        <img className={`stage-conductor${focus || hoverGroup ? " dim" : ""}`} src={conductor(moving ? bar : playing ? 0 : "hold")} alt="" width={38} height={COND_H}
          style={{ left: COND.x - 19, top: COND.y - COND_H }} draggable={false} />
      </div>
      {signs.map((g) => (g.name === hoverGroup ? null : (
        <button key={g.name} type="button" className="stage-sign" style={{ left: x0 + px(g.x), top: Math.max(0, px(BACK - 52) - 26) }}
          onMouseEnter={() => setHoverGroup(g.name)} onFocus={() => setHoverGroup(g.name)} onClick={() => onOpenGroup?.(g.name)}>
          {g.name} <span>· {g.count}</span>
        </button>
      )))}
      {seats.map((s, i) => [s, room[i]] as const).filter(([s]) => tagShown(s)).map(([s, max]) => {
        const mate = mates?.get(s.role);
        return (
          <span key={s.role} className={`stage-tag-slot${s.role === focus ? " focus" : ""}`} style={{ left: x0 + px(s.x + 20), top: tagBottom(s, k, raised.has(s.role)) }}>
            {mate && s.role !== focus && (
              <span className="stage-chips">
                {mate.sent > 0 && <span className="stage-chip">sent {mate.sent}</span>}
                {mate.received > 0 && <span className="stage-chip">received {mate.received}</span>}
                {mate.empty > 0 && <span className="stage-chip warm">{mate.empty} {mate.empty === 1 ? "message" : "messages"} with no new work</span>}
              </span>
            )}
            <button type="button" className={`stage-tag${s.role === selected ? " selected" : ""}`} aria-pressed={s.role === selected}
              onMouseEnter={() => setHover(s.role)} onFocus={() => setHover(s.role)} onBlur={() => setHover(null)}
              onClick={() => onSelect?.(s.role)} style={max < TAG_MAX && s.role !== focus ? { maxWidth: max } : undefined}>{/* in focus: its whole name, over its neighbours */}
              <span className="stage-tag-name">{s.role}</span>
            </button>
          </span>
        );
      })}
      {nodes.length > 0 && <span className="stage-tag-slot" style={{ left: x0 + px(COND.x), top: px(COND.y - COND_H) }}>
        <span className="stage-tag assieme"><AssiemeBadge />Assieme</span>
      </span>}
      {/* Notes fly over the tags. Whole art pixels: the stage never smooths its art. */}
      <div className="stage-art stage-notes" style={{ transform: `scale(${k})`, left: x0 }} aria-hidden="true">
        {notes.map((p, i) => (
          <img key={i} className="stage-note" src={note} alt="" width={10} height={14} style={{ left: Math.round(p.x - 5), top: Math.round(p.y - 7) }} />
        ))}
      </div>
    </div>
  );
}
