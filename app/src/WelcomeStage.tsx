import { useEffect, useRef, useState } from "react";

/** The website's opening scene (site/src/assets/scenes, shared so the two never differ). Each strip holds 22 frames, one
 *  above the other; the still is one of the frames, so the picture never jumps when it starts to move. */
const FILES = import.meta.glob<string>("../../site/src/assets/scenes/{opening,phone-opening}-*.webp", { eager: true, query: "?url", import: "default" });
const file = (name: string, part: string) => FILES[`../../site/src/assets/scenes/${name}-${part}.webp`]!;
const STRIP = 22, STRIPS = 10, STILL = 111;
const FRAME_MS = 150;
/** The frames where the planner has a hand up. */
const asks = (frame: number) => frame >= 110 && frame < 155;

const SIZES = { opening: [480, 331], "phone-opening": [240, 396] } as const;

/** The scene behind Welcome. It pauses when `paused` and shows its still when `still`. Mount it anew for another scene. */
export default function WelcomeStage({ name, still, paused }: { name: keyof typeof SIZES; still: boolean; paused: boolean }) {
  const [w, h] = SIZES[name];
  const canvas = useRef<HTMLCanvasElement>(null);
  const frame = useRef(STILL);
  const [asking, setAsking] = useState(true);
  useEffect(() => { frame.current = STILL; setAsking(true); }, [still]);
  useEffect(() => {
    if (still || paused) return;
    const strips = new Map<number, HTMLImageElement>(); // this strip and the next: a decoded strip takes about 14 MB
    const strip = (n: number) => {
      let img = strips.get(n);
      if (!img) strips.set(n, img = Object.assign(new Image(), { src: file(name, String(n).padStart(2, "0")) }));
      return img;
    };
    const timer = setInterval(() => {
      const next = (frame.current + 1) % (STRIP * STRIPS), n = Math.floor(next / STRIP), after = (n + 1) % STRIPS;
      const img = strip(n);
      strip(after);
      for (const k of strips.keys()) if (k !== n && k !== after) strips.delete(k);
      if (!img.complete || !img.naturalWidth) return; // the last picture stays until the strip is there
      canvas.current?.getContext("2d")?.drawImage(img, 0, (next % STRIP) * h, w, h, 0, 0, w, h);
      frame.current = next;
      setAsking(asks(next));
    }, FRAME_MS);
    return () => clearInterval(timer);
  }, [name, w, h, still, paused]);
  return (
    <div className="setup-stage-slot welcome-stage" data-scene={name} aria-hidden="true">
      <div className="welcome-scene">
        <img src={file(name, "still")} alt="" />
        {!still && <canvas ref={canvas} width={w} height={h} />}
        {asking && <p className="welcome-tag"><code>planner</code> needs you</p>}
      </div>
    </div>
  );
}
