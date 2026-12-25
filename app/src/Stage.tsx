// The picture over "Start a team": the empty stage with the conductor at rest on the podium.
import { useLayoutEffect, useRef, useState } from "react";
import backdrop from "./assets/stage/backdrop.png";
import conductor from "./assets/stage/conductor-hold.png";
import "./Stage.css";

/** The 1x stage (art/band/stage, stage_v2.py): 445 × 100. */
export const W = 445;
const H = 100;
const COND = { x: 351, y: 84 }; // the podium: centre x, top surface y
const COND_H = 53; // his frame: 48 px from hair to soles, and the raised baton

/** The scale and left edge, CSS px, in a box `width` wide. Whole pixels only, 2x at least: a narrower box cuts the
 *  sides and keeps the podium centred, and the art always fills the box. */
export function stageFit(width: number): { k: number; x0: number } {
  const k = Math.max(2, Math.floor(width / W));
  if (W * k <= width) return { k, x0: Math.round((width - W * k) / 2) };
  return { k, x0: Math.min(0, Math.max(width - W * k, Math.round(width / 2 - COND.x * k))) };
}

export default function Stage() {
  const box = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(2 * W);
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const fit = () => el.clientWidth && setWidth(el.clientWidth);
    fit();
    if (typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(fit);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  const { k, x0 } = stageFit(width);
  return (
    <div className="stage" ref={box} style={{ height: H * k }} aria-hidden="true">
      <div className="stage-art" style={{ transform: `scale(${k})`, left: x0 }}>
        <img src={backdrop} alt="" width={W} height={H} draggable={false} />
        <img src={conductor} alt="" width={38} height={COND_H} style={{ left: COND.x - 19, top: COND.y - COND_H }} draggable={false} />
      </div>
    </div>
  );
}
