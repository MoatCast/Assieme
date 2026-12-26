import { useEffect, useState } from "react";
import EveningStage from "./EveningStage";
import { useMusicianMode } from "./musicianMode";
import { useInFront, useMedia, useReducedMotion } from "./motion";
import { BACKSTAGE_W, backstage, box, frameMs, sceneFromSlot, type Layer, type ServiceScene, type SetupScene, type StageProps } from "./setupScene";
import "./SetupStage.css";

export type { SetupScene, SeatOnStage, StageProps, ToolOnStage, ToolState } from "./setupScene";

const FILES = import.meta.glob<string>("./assets/setup-stage/**/*.png", { eager: true, query: "?url", import: "default" });
const url = (frame: string) => FILES[`./assets/setup-stage/${frame}.png`];

const WIN = 2;          // window px per stage art px

/** The frame a layer shows: a once motion plays to its last frame and holds. Still (Reduce Motion, Musicians Still): a
 *  once motion shows its last frame, a loop its first. Paused (the window behind others): it stays on the frame it shows. */
function useFrame(layer: Layer, still: boolean, paused: boolean) {
  const n = layer.frames.length;
  const [i, setI] = useState(0);
  useEffect(() => setI(0), [still, n, layer.kind, layer.frames[0]]);
  useEffect(() => {
    if (still || paused || n < 2 || layer.kind === "pose") return;
    const t = setInterval(() => setI((f) => {
      if (layer.kind === "once" && f >= n - 1) { clearInterval(t); return f; }
      return (f + 1) % n;
    }), frameMs(layer));
    return () => clearInterval(t);
  }, [still, paused, n, layer.kind, layer.frames[0]]); // eslint-disable-line react-hooks/exhaustive-deps
  if (still && layer.kind === "once") return n - 1;
  return Math.min(i, n - 1);
}

function Figure({ layer, light, still, paused }: { layer: Layer; light: number; still: boolean; paused: boolean }) {
  const frame = layer.frames[useFrame(layer, still, paused)];
  const b = box(frame);
  const src = url(frame);
  if (!b || !src) return null;
  const [w, h, , , , bottom, ax] = b;
  const s = layer.scale * WIN;  // window px per sprite px
  return (
    <img className="setup-figure" src={src} alt="" draggable={false} width={w * s} height={h * s}
      style={{ left: layer.x * WIN - ax * s, top: layer.y * WIN - bottom * s, zIndex: layer.over !== undefined ? layer.over + 1 : layer.y,
        filter: light < 1 ? `brightness(${light})` : undefined }} />
  );
}

/** The stage behind every Setup page but Team rules, drawn from setup state: a scene, or the service screens' and Ready
 *  check's StageSlot props. Place it first inside a page that is `position: relative`; it never takes clicks. Musicians
 *  Off hides it; Welcome has its own (WelcomeStage). */
export default function SetupStage(props: { scene: SetupScene } | StageProps) {
  const scene = "scene" in props ? props.scene : sceneFromSlot(props);
  const mode = useMusicianMode();
  const still = useReducedMotion() || mode === "still";
  const paused = !useInFront();  // rests while the window is behind others, like the Team stage and Welcome
  const narrow = useMedia("(max-width: 1023px)");  // the narrow window (Paper 5j) has no stage: the page is the column alone
  if (mode === "off" || narrow) return null;
  return scene.at === "service" ? <Backstage scene={scene} still={still} paused={paused} /> : <EveningStage scene={scene} still={still} paused={paused} />;
}

function Backstage({ scene, still, paused }: { scene: ServiceScene; still: boolean; paused: boolean }) {
  const { backdrop, light, layers } = backstage(scene);
  return (
    <div className="setup-stage" aria-hidden="true">
      <div className="setup-stage-art" style={{ width: BACKSTAGE_W * WIN, height: 400 * WIN }}>
        <img className="setup-backdrop" src={url(backdrop)} alt="" draggable={false} width={BACKSTAGE_W * WIN} height={400 * WIN} />
        {layers.map((l) => <Figure key={`${l.key}:${l.frames[0]}`} layer={l} light={light} still={still} paused={paused} />)}
      </div>
    </div>
  );
}
