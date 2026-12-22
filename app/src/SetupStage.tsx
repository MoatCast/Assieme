import { useEffect, useRef, useState } from "react";
import type { AgentKind } from "./bridge";
import { useMusicianMode } from "./musicianMode";
import { useInFront } from "./Stage";
import { box, frameMs, lightAt, sceneFromSlot, sizeFor, stageFor, UNCOVER_BEAT, walkIn, walkMs, type Layer, type SeatOnStage, type SetupScene, type Stage, type StageProps } from "./setupScene";
import "./SetupStage.css";

export type { SetupScene, SeatOnStage, StageProps, ToolOnStage, ToolState } from "./setupScene";

const FILES = import.meta.glob<string>("./assets/setup-stage/**/*.png", { eager: true, query: "?url", import: "default" });
const BAND = import.meta.glob<string>("./assets/musicians/*/resting.png", { eager: true, query: "?url", import: "default" });
const url = (frame: string) => frame.startsWith("band/")
  ? BAND[`./assets/musicians/${frame.slice(5)}/resting.png`]
  : FILES[`./assets/setup-stage/${frame}.png`];

const WIN = 2;          // window px per stage art px
const TURN_MS = 300;    // a tool's player who has walked in stands before turning to the podium
const DIP_MS = 900;     // the lights dip and come up (step 5's scene change, 5c's new seating)
const BLINK_MS = 400;

export function useReducedMotion() {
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

/** The frame a layer shows: a once motion plays to its last frame and holds; a loop plays while it is the moving
 *  layer. Still (Reduce Motion, Musicians Still): a once motion shows its last frame, a loop its first. Paused (the
 *  window behind others): it stays on the frame it shows. */
function useFrame(layer: Layer, moving: boolean, paused: boolean) {
  const n = layer.frames.length;
  const [i, setI] = useState(0);
  useEffect(() => setI(0), [moving, n, layer.kind, layer.frames[0], layer.arrive]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    if (!moving || paused || n < 2 || layer.kind === "pose") return;
    const t = setInterval(() => setI((f) => {
      if (layer.kind === "once" && f >= n - 1) { clearInterval(t); return f; }
      return (f + 1) % n;
    }), frameMs(layer));
    return () => clearInterval(t);
  }, [moving, paused, n, layer.kind, layer.frames[0], layer.arrive]); // eslint-disable-line react-hooks/exhaustive-deps
  if (!moving && layer.kind === "once") return n - 1;
  return Math.min(i, n - 1);
}

function Figure({ layer, stage, still, paused }: { layer: Layer; stage: Stage; still: boolean; paused: boolean }) {
  const frame = layer.frames[useFrame(layer, !!layer.play && !still, paused)];
  const b = box(frame);
  const src = url(frame);
  if (!b || !src) return null;
  const [w, h, , , , bottom, ax] = b;
  const s = layer.scale * WIN;  // window px per sprite px
  const cx = layer.flip ? w - ax : ax;
  const light = lightAt(stage, layer.x, layer.y) * (layer.dim ?? 1);
  return (
    <img className={`setup-figure${layer.arrive && !still ? " arrive" : ""}${layer.blink && !still ? " blink" : ""}`}
      src={src} alt="" draggable={false} width={w * s} height={h * s}
      style={{
        left: layer.x * WIN - cx * s, top: layer.y * WIN - bottom * s,
        zIndex: layer.flat ? 0 : layer.over !== undefined ? layer.over + 1 : layer.y,  // a floor mark lies under everyone's feet
        transform: layer.flip ? "scaleX(-1)" : undefined,
        filter: light < 1 ? `brightness(${light.toFixed(2)})` : undefined,
        ...(layer.arrive ? { ["--arrive-from" as string]: `${layer.arrive * WIN}px`, ["--arrive-ms" as string]: `${walkMs(layer.arrive)}ms`,
          ["--arrive-steps" as string]: Math.abs(layer.arrive) / layer.scale } : {}),
      }} />
  );
}

const roster = (seats: SeatOnStage[]) => seats.map((s) => `${s.role}:${s.instrument}:${!!s.blocked}`);

/** The stage behind every Setup page but Team rules, drawn from setup state: a scene (S4's pages) or S3's StageSlot
 *  props. Place it first inside a page that is `position: relative`; it fills the page, right-aligned, and never takes
 *  clicks. Musicians Off hides it, and Welcome and Why have none. */
export default function SetupStage(props: { scene: SetupScene } | StageProps) {
  const scene = "scene" in props ? props.scene : sceneFromSlot(props);
  return scene ? <Stage scene={scene} /> : null;
}

function Stage({ scene }: { scene: SetupScene }) {
  const mode = useMusicianMode();
  const reduced = useReducedMotion();
  const still = reduced || mode === "still";
  const paused = !useInFront();  // rests while the window is behind others, like the Team stage and Welcome

  // A tool that becomes ready walks in; tools ready in the same update walk in together.
  const readyNow = scene.at === "ready" ? scene.tools.filter((t) => t.state === "ready").map((t) => t.kind) : [];
  const wasReady = useRef<AgentKind[] | null>(null);
  const [arriving, setArriving] = useState<AgentKind[]>([]);
  const [turning, setTurning] = useState<AgentKind[]>([]);
  const readyKey = readyNow.join(",");
  useEffect(() => {
    const before = wasReady.current;
    wasReady.current = readyNow;
    const fresh = before ? readyNow.filter((k) => !before.includes(k)) : [];  // none on the first draw: those were already there
    setArriving(fresh);
    setTurning([]);
    if (!fresh.length || scene.at !== "ready") return;
    const timers = fresh.flatMap((k) => {
      const ms = walkMs(walkIn(scene.tools.findIndex((t) => t.kind === k), scene.tools.length));
      const without = (all: AgentKind[]) => all.filter((x) => x !== k);
      return [
        setTimeout(() => { setArriving(without); setTurning((all) => [...all, k]); }, ms),
        setTimeout(() => setTurning(without), ms + TURN_MS),
      ];
    });
    return () => timers.forEach(clearTimeout);
  }, [readyKey]); // eslint-disable-line react-hooks/exhaustive-deps

  // Seats: entering step 5, a new seating (5c) or a change of size dips the lights; one seat added or changed blinks its light.
  const seats = scene.at === "team" && !scene.imported && !scene.reading ? roster(scene.seats) : null;
  const seatKey = seats?.join("|") ?? "";
  const wasSeats = useRef<string[] | null>(null);
  const [dip, setDip] = useState(0);
  const [blink, setBlink] = useState<Set<string>>(new Set());
  useEffect(() => {
    const before = wasSeats.current;
    wasSeats.current = seats;
    if (!seats) return;
    const changed = before ? seats.filter((s) => !before.includes(s)) : [];
    const gone = before ? before.filter((s) => !seats.includes(s)) : [];
    if (!before || changed.length + gone.length > 2 || sizeFor(before.length) !== sizeFor(seats.length)) setDip((d) => d + 1);
    else if (changed.length) {
      setBlink(new Set(changed.map((s) => s.split(":")[0])));
      const t = setTimeout(() => setBlink(new Set()), BLINK_MS);
      return () => clearTimeout(t);
    }
  }, [seatKey]); // eslint-disable-line react-hooks/exhaustive-deps

  // 8a: the podium's sheet comes off when the stagehand takes it, after his beat beside it.
  const covering = scene.at === "kept" && !scene.seats.length;
  const [uncovered, setUncovered] = useState(false);
  useEffect(() => {
    setUncovered(false);
    if (!covering) return;
    const t = setTimeout(() => setUncovered(true), UNCOVER_BEAT * 150);
    return () => clearTimeout(t);
  }, [covering]);

  if (mode === "off") return null;
  const stage = stageFor(scene, { blink, ...(still ? {} : { arriving, turning }), uncovered: uncovered || still });
  const backdrop = url(stage.backdrop);
  return (
    <div className={`setup-stage${paused ? " paused" : ""}`} aria-hidden="true">
      <div key={dip} className={`setup-stage-art${dip && !still ? " dip" : ""}`}
        style={{ width: stage.origin * WIN, height: 400 * WIN, ["--dip-ms" as string]: `${DIP_MS}ms`,
          ["--blink-ms" as string]: `${BLINK_MS}ms` }}>
        {backdrop && <img className="setup-backdrop" src={backdrop} alt="" draggable={false} width={stage.origin * WIN} height={400 * WIN} />}
        {stage.layers.map((l) => <Figure key={`${l.key}:${l.frames[0]}`} layer={l} stage={stage} still={still} paused={paused} />)}
      </div>
    </div>
  );
}
