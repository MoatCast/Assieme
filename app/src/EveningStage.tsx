import { useEffect, useRef, useState } from "react";
import { ART, lifted, PODIUM } from "./eveningScene";
import { Show, type Tag } from "./eveningShow";
import type { EveningScene } from "./setupScene";

/** The stage behind the setup pages after Welcome: Welcome's painted set after sunset. The drawing is in eveningShow.ts;
 *  this places it and names the player the light is on. */
export default function EveningStage({ scene, still, paused }: { scene: EveningScene; still: boolean; paused: boolean }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const show = useRef<Show | null>(null);
  const [tag, setTag] = useState<Tag | null>(null);
  const [moved, setMoved] = useState(false); // the page before stood at the other height, so the stage travels here
  const up = lifted(scene);
  useEffect(() => {
    const s = show.current = new Show(canvas.current!, scene, still);
    s.onTag = setTag;
    setMoved(!still && s.arrivesFromOtherHeight);
    return () => { s.stop(); show.current = null; };
  }, []); // eslint-disable-line react-hooks/exhaustive-deps
  const key = JSON.stringify(scene);
  useEffect(() => { show.current?.update(scene); }, [key]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    if (!show.current) return;
    show.current.still = still;
    show.current.run(!still && !paused);
  }, [still, paused]);
  // The agent's row lights up with its player.
  const role = tag?.role;
  useEffect(() => {
    const row = role === undefined ? null : [...document.querySelectorAll(".evening .agent-card [data-role]")].find((r) => r.getAttribute("data-role") === role);
    row?.setAttribute("data-cue", "");
    return () => row?.removeAttribute("data-cue");
  }, [role]);
  return (
    <div className={`evening-stage${up ? " up" : ""}${moved ? " travels" : ""}${still ? " still" : ""}`} aria-hidden="true">
      <div className="evening-scene">
        <canvas ref={canvas} width={ART[0]} height={ART[1]} />
        {tag && <p className={`evening-tag${tag.x > PODIUM ? " right" : ""}${tag.waits ? " waits" : ""}`} style={{ ["--x" as string]: tag.x, ["--y" as string]: tag.y }}><code>{tag.role}</code>{tag.waits && ` ${tag.waits}`}</p>}
      </div>
    </div>
  );
}
