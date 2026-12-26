import type { EveningScene, SeatOnStage } from "./setupScene";
import { box } from "./setupScene";

/** Where everyone stands on the evening stage: Welcome's painted set after sunset, 480 x 300 art px, with the podium at
 *  the right (docs/paper-assets/setup-evening/build.py). A spot is the feet: bottom centre. */
export type Spot = { x: number; y: number; flip?: boolean; z?: number };

export const ART = [480, 300] as const;
export const PODIUM = 402;                           // left of it the players face right, right of it they are mirrored
/** Beside the podium, clear of the sign-in sheet over the middle of the page. */
export const WINGS: Spot = { x: 456, y: 269, flip: true };

/** The coding agents on Ready check, the first nearest the podium, front row and back row in turn. */
export function toolSpots(n: number): Spot[] {
  if (n <= 2) return [{ x: 344, y: 268 }, { x: 288, y: 260 }].slice(0, n);
  const step = n > 5 ? 24 : 28;
  return Array.from({ length: n }, (_, i) => ({ x: 346 - step * i, y: i % 2 ? 260 : 270 }));
}

const at = (x: number, y: number, z = y): Spot => ({ x, y, z, flip: x > PODIUM });
const FEW: Spot[][] = [
  [],
  [at(340, 270)],
  [at(340, 270), at(358, 256)],
  [at(340, 270), at(358, 256), at(454, 262)],
  [at(340, 270), at(448, 269), at(362, 257), at(462, 252)],
];
/** Filled in this order, so a team of five already sits on both sides of the podium. */
const GRID = [at(345, 277), at(374, 277), at(446, 269), at(351, 250), at(458, 251), at(366, 250), at(466, 267), at(346, 264), at(371, 264)];
const BEHIND = [at(380, 242, 240), at(424, 242, 240), at(441, 243, 240)]; // seats ten to twelve stand behind the podium
/** shortcut: the stage holds twelve; agents after the twelfth are in the list only. Add a row if teams grow. */
export const MOST = GRID.length + BEHIND.length;
export const seatSpots = (n: number): Spot[] => FEW[n] ?? [...GRID, ...BEHIND].slice(0, n);

/** The empty chairs of a team that is still to come, right of the two players who wait for them. */
export const chairSpots = (n: number): Spot[] => (n > 3 ? seatSpots(n) : [at(338, 258), at(352, 270), at(366, 254)].slice(0, n));

/** Who sits in front: seated players first, then those who hold a small instrument, then the tall and the wide. */
const ROW: Record<string, number> = { piano: 0, pianist: 0, violin: 0, cello: 0, reviewer: 1, flute: 1, clarinet: 1, timpani: 2, trumpet: 2, horn: 2, tuba: 2, harp: 2, bass: 2 };
export const art = (instrument: string) => (instrument === "piano" ? "pianist" : box(`band/${instrument}`) ? instrument : "violin");

/** Each seat with its spot, in the order of the seats. */
export function seated(seats: SeatOnStage[]): (SeatOnStage & { spot: Spot })[] {
  const few = seats.length < FEW.length;
  const spots = few ? seatSpots(seats.length) : [...seatSpots(seats.length)].sort((a, b) => b.y - a.y);
  const places = new Map(seats.slice(0, MOST).map((s, i) => ({ s, i }))
    .sort((a, b) => (ROW[a.s.instrument] ?? 1) - (ROW[b.s.instrument] ?? 1) || a.i - b.i).map(({ i }, n) => [i, spots[n]]));
  return seats.flatMap((s, i) => (places.has(i) ? [{ ...s, spot: places.get(i)! }] : []));
}

/** The pages with a tall card: the stage stands higher, above the footer, and the moon and the cloud are up out of sight. */
export const lifted = (scene: EveningScene) => scene.at !== "ready" && scene.at !== "task" && scene.at !== "kept";

/** Where the light falls on the boards. */
export function poolOf(scene: EveningScene): "arrive" | "podium" | "full" {
  if (scene.at === "ready") return scene.tools.some(inWings) ? "podium" : "arrive";
  return scene.at === "bring" ? "arrive" : scene.at === "task" || scene.at === "kept" ? "podium" : "full";
}

/** A coding agent whose sign-in sheet is open waits in the wings; one being installed is not here yet. */
export const inWings = (t: { state: string }) => t.state !== "ready" && t.state !== "waiting" && t.state !== "installing";

/** Where the cat sleeps: never under a player's feet. */
export function catSpot(scene: EveningScene): number {
  switch (scene.at) {
    case "ready": { const n = scene.tools.filter((t) => t.state !== "installing").length; return !n ? 350 : n > 3 ? 180 : 226; }
    case "task": return scene.later ? 312 : 350;
    case "kept": return 350;
    case "bring": return 394;
    case "becomes": return scene.chairs > 3 ? 412 : 394;
    default: return scene.seats.length > 4 ? 412 : 394;
  }
}
