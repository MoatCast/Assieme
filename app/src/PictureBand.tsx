import type { Instrument } from "./instruments";
import { ART, sprite } from "./Musician";
import { useMusicianMode } from "./musicianMode";

/** Where feet stand in the 230 x 84 drawing of Team brief, in filling order; the podium stays free. */
const FEET = [[98, 80], [66, 80], [116, 64], [82, 64], [34, 80], [50, 64], [18, 64], [132, 80]];

/** Corner in px of each of `n` people, in filling order. */
export function places(at: "add" | "brief", n: number): { left: number; top: number }[] {
  if (at === "brief") return FEET.slice(0, n).map(([x, y]) => ({ left: 2 * (x - 20), top: 2 * (y - 52) }));
  const shown = Math.min(n, 5);
  return Array.from({ length: shown }, (_, i) => ({ left: 190 - 45 * (shown - 1) + 90 * i, top: 76 }));
}

/** People for `SheetPicture.children`, 80 × 104 px each. Draws only those who fit. */
export default function PictureBand({ people, at }: { people: Instrument[]; at: "add" | "brief" }) {
  if (useMusicianMode() === "off") return null;
  return places(at, people.length)
    .map((place, i) => ({ ...place, i }))
    .sort((a, b) => a.top - b.top) // the front row is painted over the back row
    .map(({ i, left, top }) => (
      <img key={i} alt="" draggable={false} src={sprite(ART[people[i]] ?? people[i], "playing-0")}
        style={{ position: "absolute", left, top, width: 80, height: 104, imageRendering: "pixelated" }} />
    ));
}
