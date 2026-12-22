import type { AgentKind } from "./bridge";
import GEN from "./setupScene.gen.json";

/** The setup stage (spec 2026-11-28-setup-stage-design.md): what stands where for each setup moment, from setup state.
 *  Positions are feet (bottom centre) in the stage art's 1x pixels, as art/setup-stage/service.py places them. */

/** The tools the app supports, each with its own player. */
export const PLAYER: Record<string, string> = {
  claude: "claude-code", codex: "codex", gemini: "gemini-cli", opencode: "opencode", cursor: "cursor", antigravity: "antigravity",
};

export type ToolState = "ready" | "waiting" | "installing" | "signing-in" | "cancelled" | "timed-out" | "not-in-plan" | "failed";
export type ToolOnStage = { kind: AgentKind; state: ToolState };
/** One draft agent's seat: its musician (assignMusicians' instrument) and whether it is blocked (Docker, sign-in). */
export type SeatOnStage = { role: string; instrument: string; blocked?: boolean };

export type SetupScene =
  | { at: "service"; state: "working" | "longer" | "stopped" | "failed" | "move" }                 // 0a, 0b, 0c
  | { at: "ready"; tools: ToolOnStage[]; offer?: { kinds: AgentKind[]; highlight?: AgentKind } }   // 2, 2a-2c
  | { at: "bring"; found: AgentKind[] }                                                            // 3
  | { at: "becomes"; chairs: number; waiting?: AgentKind[] }                                       // 6, 6b
  | { at: "task"; later?: boolean }                                                                // 4, 4d
  | { at: "team"; seats: SeatOnStage[]; reading?: boolean; imported?: boolean }                    // 5 family
  | { at: "kept"; seats: SeatOnStage[] }                                                           // 8a
  | { at: "discard"; seats: SeatOnStage[] }                                                        // 8b
  | { at: "start"; seats: SeatOnStage[] };

/** S3's StageSlot props (Paper 0a to 2c): which setup page, and where each coding agent is. */
export type SlotState = "missing" | "installing" | "signin" | "signed_in" | "failed";
export type StageProps = { step: "service" | "welcome" | "why" | "ready" | "install"; git: boolean;
  tools: Partial<Record<AgentKind, SlotState>>; service?: "working" | "longer" | "stopped" | "failed" | "move" };

/** The scene for S3's pages. Welcome and Why keep their own pictures (spec: unchanged), so they have no stage here.
 *  On Ready check a tool that needs a sign-in waits at its mark; in the install sheet it is signing in (tuning). */
export function sceneFromSlot({ step, tools, service }: StageProps): SetupScene | null {
  if (step === "welcome" || step === "why") return null;
  if (step === "service") return { at: "service", state: service ?? "working" };
  const STATE: Record<SlotState, ToolState | null> = { missing: null, installing: "installing", signed_in: "ready", failed: "failed",
    signin: step === "install" ? "signing-in" : "waiting" };
  return { at: "ready", tools: (Object.entries(tools) as [AgentKind, SlotState][])
    .flatMap(([kind, st]) => (STATE[st] ? [{ kind, state: STATE[st]! }] : [])) };
}

/** once: plays when it appears, then holds its last frame. loop: plays while it is the scene's one moving layer. */
export type Kind = "pose" | "once" | "loop";
export type Layer = {
  key: string; frames: string[]; kind: Kind; x: number; y: number;
  scale: 1 | 2; dim?: number; flip?: boolean; flat?: boolean;
  over?: number;       // stands on what has its feet on this line (the podium, a chair, a crate), so it is drawn just over it
  play?: boolean;      // the scene's one moving layer (spec: at most one loop at a time), plus any 1.6 s walk-in
  arrive?: number;     // walks in over this many art px to its mark at the stride's pace: > 0 from the right, < 0 from the left
  blink?: boolean;
};

/** How long a layer holds each frame, on the pace the owner confirmed for the team stage (25 November): a stationary
 *  loop moves like the band, 300 ms a frame; a two-frame idle holds like the band's breath, 900 ms; a gesture that
 *  plays once, or a walk-in, moves like the conductor, 150 ms a frame. */
export function frameMs(layer: Pick<Layer, "kind" | "arrive" | "frames">): number {
  if (layer.kind === "once" || layer.arrive) return 150;
  return layer.frames.length <= 2 ? 900 : 300;
}
/** Art px a walking figure covers per 150 ms frame: about 16 sprite px a step of four frames, at scale 2, so the feet
 *  don't slide. */
export const PACE = 8;
export const walkMs = (travel: number) => (Math.abs(travel) / PACE) * 150;

export type Lights = "work" | "spot-wide" | "full" | "half";
export type Stage = { backdrop: string; origin: number; lights: Lights | "backstage"; layers: Layer[] };

const BOXES = (GEN as { boxes: Record<string, number[]> }).boxes;
export const box = (frame: string) => BOXES[frame] as [number, number, number, number, number, number, number] | undefined;

/** "codex/wait" → its frames in order; a single pose ("codex/stand-case") is itself. A motion with a pose of the
 *  same name ("codex/tune") plays its frames. */
export function framesOf(motion: string): string[] {
  const n = Object.keys(BOXES).filter((k) => k.startsWith(`${motion}-`) && /^\d+$/.test(k.slice(motion.length + 1))).length;
  return n ? Array.from({ length: n }, (_, i) => `${motion}-${i}`) : BOXES[motion] ? [motion] : [];
}

const FRONT = 344, BACK = 312;           // feet lines: the front of the stage and a row further back
const PODIUM_AT = [524, 328] as const;   // the podium's feet
const PODIUM = [522, 304] as const;      // the conductor's feet on it
const STAGE_W = 576, BACKSTAGE_W = 632;  // art px shown (the stage's right 56 px sit past the window edge)
const FLOOR_Y = 318;                     // backstage floor

const prop = (name: string, x: number, y: number, scale: 1 | 2 = 2, extra: Partial<Layer> = {}): Layer =>
  ({ key: `${name}@${x},${y}`, frames: [`props/${name}`], kind: "pose", x, y, scale, ...extra });
/** A once motion holds the frame the manifest names (art/setup-stage/manifest.json), so it plays up to that frame. */
const HOLD: Record<string, number> = { "pick-score": 4, downbeat: 7, uncover: 3, shrug: 2, "step-forward": 4, "open-case": 8,
  "close-case": 8, "turn-away": 1 };
const who = (key: string, motion: string, kind: Kind, x: number, y: number, extra: Partial<Layer> = {}): Layer => {
  const hold = kind === "once" ? HOLD[motion.split("/")[1]] : undefined;
  return { key, frames: framesOf(motion).slice(0, hold === undefined ? undefined : hold + 1), kind, x, y, scale: 2, ...extra };
};
const podium = (covered = false) => prop(covered ? "podium-covered" : "podium", ...PODIUM_AT, 1);
const conductor = (motion: string, kind: Kind, extra: Partial<Layer> = {}) =>
  who("conductor", `conductor/${motion}`, kind, ...PODIUM, { over: PODIUM_AT[1], ...extra });

/** Front-row instruments sit nearest the podium; then the middle, then the back (Stage.tsx's SEATS). */
const ROW: Record<string, number> = { piano: 0, pianist: 0, violin: 0, cello: 0, bass: 0, harp: 0,
  reviewer: 1, flute: 1, clarinet: 1, trumpet: 2, horn: 2, tuba: 2, timpani: 2 };

/** Seats between the text column (x >= 336) and the podium, the first nearest the podium. Neighbours stand one step
 *  apart; a step under a seated player's width (72 px) adds a row further back, so no two in one row overlap and the
 *  rows behind show heads and instruments over the front. Two fit side by side; feet stay clear of the floor's edge.
 *  shortcut: from eight seats the 110 px between the text column and the podium crowds one row; letting the band reach
 *  left of x 336 on wide windows would fix it. */
export function seatSpots(n: number): { x: number; y: number }[] {
  const LEFT = 336, RIGHT = 446, WIDE = 72, BACK_Y = 280, FRONT_Y = 332;
  const step = n > 1 ? Math.min(78, (RIGHT - LEFT) / (n - 1)) : 0;
  const rows = n > 1 ? Math.min(4, Math.ceil(WIDE / step)) : 1;
  return Array.from({ length: n }, (_, i) => ({
    x: Math.round(RIGHT - step * i),
    y: rows === 1 ? FRONT_Y - 8 : Math.round(BACK_Y + ((FRONT_Y - BACK_Y) * (i % rows)) / (rows - 1)),
  }));
}
/** Where an empty chair stands at a seat. Its back legs are further back than a player's feet, so in the back row it
 *  comes forward until they are on the floor, not on the wall. */
const chairY = (y: number) => Math.max(y + 2, 294);
const ordered = (seats: SeatOnStage[]) =>
  seats.map((s, i) => ({ s, i })).sort((a, b) => (ROW[a.s.instrument] ?? 1) - (ROW[b.s.instrument] ?? 1) || a.i - b.i).map((x) => x.s);
const art = (instrument: string) => (instrument === "piano" ? "pianist" : BOXES[`band/${instrument}`] ? instrument : "violin");

function band(seats: SeatOnStage[], blink: Set<string> = new Set()): Layer[] {
  const spots = seatSpots(seats.length);
  return ordered(seats).flatMap((s, i) => {
    const { x, y } = spots[i];
    if (s.blocked) return [  // an empty chair with its closed case on it, the seat's light down
      prop("chair", x, chairY(y), 2, { key: `seat:${s.role}`, dim: 0.6 }),
      prop("case-small", x + 2, chairY(y) - 30, 1, { key: `case:${s.role}`, dim: 0.6, over: chairY(y) }),
    ];
    return [{ key: `seat:${s.role}`, frames: [`band/${art(s.instrument)}`], kind: "pose" as const, x, y, scale: 2 as const,
      blink: blink.has(s.role) }];
  });
}

const PLACES = [[448, FRONT], [392, BACK], [404, FRONT], [436, BACK], [360, FRONT], [480, BACK]] as const;
/** How far the player at a place walks in from the right wing, in art px: from past the window's edge, in whole walk
 *  cycles of eight frames, so the walk ends with the feet together. */
export const walkIn = (place: number) => {
  const cycle = 8 * PACE;
  return Math.ceil((STAGE_W + 28 - PLACES[place % PLACES.length][0]) / cycle) * cycle;
};

function ready(tools: ToolOnStage[], offer: { kinds: AgentKind[]; highlight?: AgentKind } | undefined, arriving: AgentKind[] = [], turning: AgentKind[] = []): Layer[] {
  const layers: Layer[] = [prop("stand", 508, PODIUM[1], 1, { over: PODIUM_AT[1] })];
  if (offer) {
    offer.kinds.filter((k) => k !== offer.highlight).forEach((k, i) =>
      layers.push(who(k, `${PLAYER[k]}/wait`, "loop", 412 + 44 * i, BACK, { dim: 0.6 })));
    // four walking frames, then the stand: four frames' travel
    if (offer.highlight) layers.push(who(offer.highlight, `${PLAYER[offer.highlight]}/step-forward`, "once", 500, FRONT, { play: true, arrive: -4 * PACE }));
    return layers;
  }
  let main = false;  // one moving layer: the first tool doing anything
  tools.slice(0, PLACES.length).forEach((t, i) => {
    const [x, y] = PLACES[i];
    const p = PLAYER[t.kind];
    if (!p) return;
    layers.push(prop("mark-flat", x, y + 1, 1, { key: `mark:${t.kind}`, dim: 0.55, flat: true }));  // lies flat on the boards
    const at = (motion: string, kind: Kind, extra: Partial<Layer> = {}) => {
      // A walk-in always walks; it doesn't take the one moving layer from a tool that is busy.
      const moving = kind !== "pose" && (!!extra.arrive || !main);
      if (moving && !extra.arrive) main = true;
      layers.push(who(t.kind, `${p}/${motion}`, kind, x, y, { play: moving, ...extra }));
    };
    const walks = arriving.includes(t.kind);
    // the walk faces right (the podium), so walking in from the right wing it is mirrored
    if (t.state === "ready") at(walks ? "walk" : "stand-case", walks ? "loop" : "pose", walks ? { arrive: walkIn(i), flip: true } : { flip: turning.includes(t.kind) });
    else if (t.state === "waiting") layers.push(who(t.kind, `${p}/wait`, "loop", x, y, { dim: 0.75 }));
    else if (t.state === "installing") at("open-case", "once");
    else if (t.state === "signing-in") { at("tune", "loop"); layers.push(prop("case-small", x + 34, y + 1)); }
    else if (t.state === "cancelled") at("close-case", "once");
    else if (t.state === "timed-out") at("check-watch", "loop");
    else if (t.state === "not-in-plan") at("turn-away", "once");
    else at("sit-case", "pose");
  });
  return layers;
}

/** Chairs in two rows facing the podium, the back row running left into the dark (service.py's chairs()). */
const chairs = (n: number) => [
  ...Array.from({ length: Math.ceil(n / 2) }, (_, i) => prop("chair", 484 - 40 * i, BACK - 6)),
  ...Array.from({ length: Math.floor(n / 2) }, (_, i) => prop("chair", 464 - 40 * i, FRONT + 2)),
];

/** The stagehand carries the chairs in from the left: two strides of the walk (frame 0, feet together, is not part of
 *  it), then he stops with them on frame 0. */
const carry = (x: number, y: number): Layer => {
  const walk = framesOf("stagehand/carry-chairs").slice(1);
  return who("stagehand", "stagehand/carry-chairs", "once", x, y,
    { play: true, frames: [...walk, ...walk, "stagehand/carry-chairs-0"], arrive: -2 * walk.length * PACE });
};

const SERVICE = {
  working: { lit: true, board: "board-lit", motion: "throw-switches", kind: "loop", x: 352 },
  longer: { lit: true, board: "board-lit", motion: "check-watch", kind: "loop", x: 352 },
  stopped: { lit: false, board: "board-dark", motion: "idle", kind: "loop", x: 348 },
  failed: { lit: false, board: "board-dark", motion: "shrug", kind: "once", x: 348 },
  move: { lit: true, board: "", motion: "lift-crate", kind: "loop", x: 384 },
} as const;

/** 8a: the stagehand stands by the covered podium this many frames, then takes the sheet off (it is in his hands from
 *  uncover's first frame), so the podium shows plain from then on. */
export const UNCOVER_BEAT = 4;

/** The stage for a moment. blink: roles whose seat just changed. arriving: the tools walking in. turning: the tools that
 *  just arrived, still facing the way they walked. uncovered: 8a's sheet is off the podium. */
export function stageFor(scene: SetupScene, opts: { blink?: Set<string>; arriving?: AgentKind[]; turning?: AgentKind[]; uncovered?: boolean } = {}): Stage {
  const stage = (lights: Lights, layers: Layer[], edge: "task" | "team" = "task", covered = false): Stage =>
    ({ backdrop: `stage-${lights}-${edge}`, origin: STAGE_W, lights, layers: [...layers, podium(covered)] });
  switch (scene.at) {
    case "service": {
      const s = SERVICE[scene.state];
      const layers = scene.state === "move"
        ? [prop("stage-door", 316, 272, 2), prop("crate", 424, FLOOR_Y + 2, 1), prop("crate", 424, FLOOR_Y - 17, 1, { over: FLOOR_Y + 2 })]
        : [prop(s.board, 422, FLOOR_Y)];
      return { backdrop: s.lit ? "backstage-lit" : "backstage-dark", origin: BACKSTAGE_W, lights: "backstage",
        layers: [...layers, who("stagehand", `stagehand/${s.motion}`, s.kind, s.x, FLOOR_Y, { play: true })] };
    }
    case "ready": return stage("work", ready(scene.tools, scene.offer, opts.arriving, opts.turning));
    case "bring": return stage("work", [
      prop("chair", 450, BACK + 2),
      ...scene.found.slice(0, 4).map((k, i) => who(k, `${PLAYER[k]}/wait`, "loop", [480, 524, 500, 548][i], [BACK, FRONT, BACK, FRONT][i], { dim: 0.8 })),
      carry(392, FRONT),
    ]);
    case "becomes": return stage("work", [
      ...chairs(scene.chairs),
      ...(scene.waiting ?? []).slice(0, 2).map((k, i) =>
        who(k, `${PLAYER[k]}/wait`, "loop", 520 + 32 * i, FRONT, { dim: 0.75, flip: true, play: i === 0 })),
    ]);
    case "task": return stage("spot-wide", scene.later
      ? [prop("score-stack", 474, FRONT - 8, 1), conductor("pick-score", "once", { flip: true, play: true })]
      : [conductor("open-score", "once", { play: true })]);
    case "team":
      // the art faces right; the band sits to his left
      if (scene.imported) return stage("half", [conductor("score-shut", "pose", { flip: true }), ...chairs(scene.seats.length)], "team");
      if (scene.reading) return stage("spot-wide", [conductor("turn-page", "loop", { flip: true, play: true })], "team");  // while it works
      return stage("full", [...band(scene.seats, opts.blink), conductor("score-open", "pose", { flip: true })], "team");
    case "kept": {
      if (!scene.seats.length) {
        const uncover = who("stagehand", "stagehand/uncover", "once", 470, FRONT, { play: true });
        return stage("half", [{ ...uncover, frames: [...Array(UNCOVER_BEAT).fill("stagehand/stand"), ...uncover.frames] }], "task", !opts.uncovered);
      }
      const spots = seatSpots(scene.seats.length);
      return stage("half", [...spots.map(({ x, y }) => prop("dust-sheet", x, chairY(y))),
        who("stagehand", "stagehand/uncover", "once", 500, FRONT, { play: true })], "team");
    }
    case "discard": {
      const spots = seatSpots(Math.max(1, scene.seats.length));
      return stage("half", [...spots.map(({ x, y }, i) => prop(i === 0 ? "dust-sheet" : "chair", x, chairY(y))),
        who("stagehand", "stagehand/uncover", "once", 498, FRONT, { flip: true, play: true, frames: framesOf("stagehand/uncover").slice(0, 2) })], "team");
    }
    case "start": return stage("full", [...band(scene.seats), conductor("downbeat", "once", { play: true })], "team");
  }
}

const smooth = (a: number, b: number, v: number) => { const t = Math.max(0, Math.min(1, (v - a) / (b - a))); return t * t * (3 - 2 * t); };
/** How bright a figure stands under the scene's light (backdrop/lights.json), as a CSS brightness. Like the approved
 *  stills (service.py), figures dim with the scene: the dark backstage is the scene at 70 %, and the veil behind the text
 *  column (service.veil, left of the text edge, 328 art px or 362 on Team) dims seats there. The veil takes the backdrop
 *  60 % towards the ground but a figure only 20 %, so a healthy agent never looks darker than a blocked chair (0.6). */
export function lightAt({ backdrop, lights }: Pick<Stage, "backdrop" | "lights">, x: number, y: number): number {
  if (lights === "backstage") return backdrop === "backstage-dark" ? 0.7 : 1;
  const edge = backdrop.endsWith("-team") ? 362 : 328;
  const veil = 1 - 0.2 * (1 - smooth(edge - 10, edge + 45, x));
  return veil * stageLight(lights, x, y);
}

function stageLight(lights: Lights, x: number, y: number): number {
  if (lights === "work") return 0.75;
  if (lights === "half") return 0.55;
  if (lights === "spot-wide") {  // dark outside a soft circle round the podium
    const d = Math.hypot(x - 522, y - 40 - 262);
    return 1 - 0.65 * smooth(78, 78 + 26, d);
  }
  return 1;
}
