import type { Instrument } from "./instruments";
import { ART, sprite } from "./Musician";
import { useMusicianMode } from "./musicianMode";
import { AssiemeBadge } from "./ui";

/** The head's top left corner in resting.png, in its own pixels (40 x 52). */
const HEAD: Record<Instrument, [number, number]> = { piano: [3, 10], reviewer: [12, 9], violin: [9, 6], cello: [7, 6], bass: [13, 6],
  timpani: [2, 5], flute: [15, 5], clarinet: [14, 6], trumpet: [11, 2], harp: [5, 9], horn: [13, 4], tuba: [4, 2] };

/** Paper AgentFace: an agent's head, 28 px, at twice the sprite's size; `assieme` is Assieme's own "A". It always stands
 *  beside the name, so it says nothing of its own. With Musicians off its place stays empty and names stay in line. */
export default function AgentFace({ instrument }: { instrument: Instrument | "assieme" }) {
  const off = useMusicianMode() === "off";
  if (instrument === "assieme") return <span className="ui-face" aria-hidden="true"><AssiemeBadge /></span>;
  if (off) return <span className="ui-face off" aria-hidden="true" />;
  const [x, y] = HEAD[instrument];
  return <span className="ui-face" aria-hidden="true" style={{ backgroundImage: `url("${sprite(ART[instrument] ?? instrument, "resting")}")`, backgroundPosition: `${-2 * x}px ${-2 * y}px` }} />;
}
