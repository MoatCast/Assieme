import { useEffect, useState, useSyncExternalStore } from "react";
import { HEIGHT, LETTERS, SPRITES, WIDTH, type Instrument } from "./musicians.gen";
import { useMusicianMode } from "./musicianMode";
import "./Musician.css";

export type Pose = "play" | "rest" | "hand" | "grey";

/** Working plays; asking or stuck raises a hand; stopped is grey; any other state, known or not yet, rests. */
export function poseFor(state: string): Pose {
  if (state === "working") return "play";
  if (state === "asking" || state === "stuck") return "hand";
  if (state === "exited") return "grey";
  return "rest";
}

const NAMES: Record<Instrument, string> = { piano: "piano", reviewer: "score", violin: "violin", cello: "cello", bass: "bass",
  timpani: "timpani", flute: "flute", clarinet: "clarinet", trumpet: "trumpet" };
const WORDS: Record<string, string> = { working: "working", asking: "needs you", stuck: "needs you", idle: "idle",
  waiting: "has work waiting", exited: "stopped" };

/** "builder-2, violin, needs you": what a screen reader hears. The state words stay on screen beside the picture too. */
export const musicianLabel = (role: string, instrument: Instrument, state: string) =>
  `${role}, ${NAMES[instrument] ?? instrument}, ${WORDS[state] ?? state}`;

function useReducedMotion() {
  const query = typeof window.matchMedia === "function" ? window.matchMedia("(prefers-reduced-motion: reduce)") : null;
  const [reduced, setReduced] = useState(!!query?.matches);
  useEffect(() => {
    if (!query?.addEventListener) return;
    const on = (e: MediaQueryListEvent) => setReduced(e.matches);
    query.addEventListener("change", on);
    return () => query.removeEventListener("change", on);
  }, [query]);
  return reduced;
}

// The PixelLab sprites (art/test-2026-11-25/states/final): 40 x 52, needs you 56 x 66 with the 40 x 52 window at (8, 14).
const FILES = import.meta.glob<string>("./assets/musicians/*/*.png", { eager: true, query: "?url", import: "default" });
const sprite = (name: string, file: string) => FILES[`./assets/musicians/${name}/${file}.png`];
const ART: Partial<Record<Instrument, string>> = { piano: "pianist" };
export const SPRITE_W = 40;
export const SPRITE_H = 52;
const HAND = { w: 56, h: 66, x: 8, y: 14 };
const LOOP = [0, 1, 2, 3, 4, 5, 4, 3, 2, 1]; // the loops play forward and back
export const FRAME_MS = 300; // Paper "the stage, storyboard": the band moves 300 ms a frame

/** One clock for every playing musician, so they keep time together. It stops while the window is not in front. */
const clock = { frame: 0, timer: 0 as ReturnType<typeof setInterval> | 0, subs: new Set<() => void>() };
const front = () => typeof document === "undefined" || (!document.hidden && (typeof document.hasFocus !== "function" || document.hasFocus()));
function tick() {
  clock.frame = (clock.frame + 1) % LOOP.length;
  clock.subs.forEach((f) => f());
}
function runClock() {
  const run = clock.subs.size > 0 && front();
  if (run && !clock.timer) clock.timer = setInterval(tick, FRAME_MS);
  if (!run && clock.timer) {
    clearInterval(clock.timer);
    clock.timer = 0;
    clock.subs.forEach((f) => f()); // repaint as still
  }
}
function subscribe(f: () => void) {
  clock.subs.add(f);
  if (clock.subs.size === 1) ["focus", "blur", "visibilitychange"].forEach((e) => window.addEventListener(e, runClock));
  runClock();
  return () => {
    clock.subs.delete(f);
    if (!clock.subs.size) ["focus", "blur", "visibilitychange"].forEach((e) => window.removeEventListener(e, runClock));
    runClock();
  };
}
const noop = () => () => {};
/** The loop frame now, or 0 when still. */
function useBandFrame(playing: boolean) {
  return useSyncExternalStore(playing ? subscribe : noop, () => (playing && clock.timer ? LOOP[clock.frame] : 0));
}

/** Whether the element is drawn: one inside a `hidden` or `display: none` subtree, or scrolled away, never intersects.
 *  Where there is no IntersectionObserver it counts as shown. */
function useShown(el: Element | null) {
  const [shown, setShown] = useState(typeof IntersectionObserver === "undefined");
  useEffect(() => {
    if (!el || typeof IntersectionObserver === "undefined") return;
    const io = new IntersectionObserver((entries) => setShown(entries.some((e) => e.isIntersecting)));
    io.observe(el);
    return () => io.disconnect();
  }, [el]);
  return shown;
}

/** One rect per run of the same letter in a row, in that letter's colour token. */
export function Frame({ grid, colour, className }: { grid: string[]; colour: (k: string) => string; className?: string }) {
  const rects = [];
  for (let y = 0; y < grid.length; y++) {
    const row = grid[y];
    for (let x = 0; x < row.length;) {
      const k = row[x];
      let end = x + 1;
      while (end < row.length && row[end] === k) end++;
      if (k !== ".") rects.push(<rect key={`${x}.${y}`} x={x} y={y} width={end - x} height={1} fill={colour(k)} />);
      x = end;
    }
  }
  return <g className={className}>{rects}</g>;
}

/** `scale`: whole-number scale of the 40 x 52 sprite (1 in list rows). `size` and `palette` are the old 16 x 18 drawing,
 *  kept for screens not yet rebuilt; remove with musicians.gen.ts in Wave 3. `noDot`: with Musicians off, show nothing. */
type Props = { instrument: Instrument; state: string; role: string; scale?: 1 | 2 | 3; size?: 1 | 2 | 3; palette?: 0 | 1; noDot?: boolean };

/** An agent as its musician, never smoothed and never shrunk. Needs you raises a hand above the row (56 x 66 at 1x). */
export default function Musician({ instrument, state, role, scale = 1, size, palette = 0, noDot = false }: Props) {
  const reduced = useReducedMotion();
  const mode = useMusicianMode();
  const pose = poseFor(state);
  const playing = pose === "play" && !reduced && mode === "animated"; // Still, or Reduce Motion: first frame
  const [el, setEl] = useState<HTMLSpanElement | null>(null);
  const shown = useShown(el);
  const frame = useBandFrame(playing && size === undefined && shown);
  const label = musicianLabel(role, instrument, state);
  if (mode === "off") return noDot ? null : <span className={`dot state-${state}`} role="img" aria-label={label} />; // as before
  if (size !== undefined) return <OldMusician {...{ instrument, pose, size, palette, label, playing }} />;
  const name = ART[instrument] ?? (sprite(instrument, "resting") ? instrument : "violin");
  const hand = pose === "hand";
  const file = hand ? "needs-you" : pose === "grey" ? "stopped" : pose === "rest" ? "resting" : `playing-${frame}`;
  return (
    <span ref={setEl} className={`musician sprite${pose === "grey" ? " stopped" : ""}${playing ? " playing" : ""}`} role="img" aria-label={label}
      style={{ width: SPRITE_W * scale, height: SPRITE_H * scale }}>
      <img src={sprite(name, file)} alt="" draggable={false} width={(hand ? HAND.w : SPRITE_W) * scale} height={(hand ? HAND.h : SPRITE_H) * scale}
        style={hand ? { left: -HAND.x * scale, top: -HAND.y * scale } : undefined} />
    </span>
  );
}

function OldMusician({ instrument, pose, size, palette, label, playing }:
  { instrument: Instrument; pose: Pose; size: 1 | 2 | 3; palette: 0 | 1; label: string; playing: boolean }) {
  const sprite = SPRITES[instrument] ?? SPRITES.violin;
  const swap: Record<string, string> = palette === 1 ? { M: "C", C: "M" } : {};
  const colour = pose === "grey" ? () => "var(--quiet-musician-grey)" : (k: string) => `var(${LETTERS[swap[k] ?? k]})`;
  return (
    <span className={`musician${playing ? " playing" : ""}`} role="img" aria-label={label}>
      <svg width={WIDTH * size} height={HEIGHT * size} viewBox={`0 0 ${WIDTH} ${HEIGHT}`} shapeRendering="crispEdges" aria-hidden="true">
        {pose === "play" ? (
          <>
            <Frame grid={sprite.play[0]} colour={colour} className="f1" />
            {playing && <Frame grid={sprite.play[1]} colour={colour} className="f2" />}
          </>
        ) : <Frame grid={pose === "hand" ? sprite.hand : sprite.rest} colour={colour} />}
      </svg>
    </span>
  );
}
