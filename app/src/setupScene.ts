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
/** One draft agent's seat: its musician (assignMusicians' instrument) and what it waits for ("needs a sign-in"). */
export type SeatOnStage = { role: string; instrument: string; blocked?: string };

/** The pages that stand on the evening stage (EveningStage). */
export type EveningScene =
  | { at: "ready"; tools: ToolOnStage[] }                       // 2, 2a-2c
  | { at: "bring" }                                             // 3
  | { at: "becomes"; chairs: number }                           // 6, 6b
  | { at: "task"; later?: boolean; reading?: boolean }          // 4, 4d; 5e, reading while Help me choose works
  | { at: "team"; seats: SeatOnStage[]; imported?: boolean }    // 5 family; imported: still running in the other tool
  | { at: "kept" }                                              // 8a
  | { at: "discard"; seats: SeatOnStage[] }                     // 8b
  | { at: "start"; seats: SeatOnStage[] };
export type ServiceScene = { at: "service"; state: "working" | "longer" | "stopped" | "failed" | "move" };  // 0a, 0b, 0c
export type SetupScene = ServiceScene | EveningScene;

/** What the setup stage needs to draw (Paper 0a to 2c): the page the person is on, where each coding agent known so far
 *  is and, on the service screens, which one (0a, 0a taking longer, 0b, 0b start didn't work, 0c). */
export type SlotState = "missing" | "installing" | "signin" | "signed_in" | "failed";
export type StageProps = { step: "service" | "ready";
  /** The agent whose sign-in sheet is open, and how that sign-in stands. */
  signin?: { kind: AgentKind; state: ToolState } | null;
  tools: Partial<Record<AgentKind, SlotState>>; service?: "working" | "longer" | "stopped" | "failed" | "move" };

/** The scene for the service screens and Ready check. Welcome has its own (WelcomeStage). */
export function sceneFromSlot({ step, tools, signin, service }: StageProps): SetupScene {
  if (step === "service") return { at: "service", state: service ?? "working" };
  const STATE: Record<SlotState, ToolState | null> = { missing: null, installing: "installing", signed_in: "ready", failed: "failed", signin: "waiting" };
  return { at: "ready", tools: (Object.entries(tools) as [AgentKind, SlotState][])
    .flatMap(([kind, st]) => (STATE[st] ? [{ kind, state: signin?.kind === kind ? signin.state : STATE[st]! }] : [])) };
}

const BOXES = (GEN as { boxes: Record<string, number[]> }).boxes;
/** [width, height, left, top, right, bottom, the feet's x] of a frame's drawing. */
export const box = (frame: string) => BOXES[frame] as [number, number, number, number, number, number, number] | undefined;

/** "codex/wait" → its frames in order; a single pose ("codex/stand-case") is itself. A motion with a pose of the
 *  same name ("codex/tune") plays its frames. */
export function framesOf(motion: string): string[] {
  const n = Object.keys(BOXES).filter((k) => k.startsWith(`${motion}-`) && /^\d+$/.test(k.slice(motion.length + 1))).length;
  return n ? Array.from({ length: n }, (_, i) => `${motion}-${i}`) : BOXES[motion] ? [motion] : [];
}

/** once: plays when it appears, then holds its last frame. loop: plays on. */
export type Layer = { key: string; frames: string[]; kind: "pose" | "once" | "loop"; x: number; y: number; scale: 1 | 2;
  over?: number };  // stands on what has its feet on this line (a crate), so it is drawn just over it

/** How long a layer holds each frame, on the pace the owner confirmed for the team stage (25 November): a loop moves like
 *  the band, 300 ms a frame; a two-frame idle holds like the band's breath, 900 ms; a gesture that plays once, 150 ms. */
export const frameMs = (layer: Pick<Layer, "kind" | "frames">) => (layer.kind === "once" ? 150 : layer.frames.length <= 2 ? 900 : 300);

export const BACKSTAGE_W = 632;  // art px shown
const FLOOR_Y = 318;
const prop = (name: string, x: number, y: number, scale: 1 | 2 = 2, over?: number): Layer =>
  ({ key: `${name}@${x},${y}`, frames: [`props/${name}`], kind: "pose", x, y, scale, over });

const SERVICE = {
  working: { lit: true, board: "board-lit", motion: "throw-switches", kind: "loop", x: 358 },
  longer: { lit: true, board: "board-lit", motion: "check-watch", kind: "loop", x: 358 },
  stopped: { lit: false, board: "board-dark", motion: "idle", kind: "loop", x: 348 },
  failed: { lit: false, board: "board-dark", motion: "shrug", kind: "once", x: 348 },
  move: { lit: true, board: "", motion: "lift-crate", kind: "loop", x: 372 },
} as const;
const SHRUG = 3;  // the shrug holds its third frame (art/setup-stage/manifest.json)

/** Backstage, for the service screens. The dark backstage is the scene at 70 %, and its figures dim with it. */
export function backstage({ state }: ServiceScene): { backdrop: string; light: number; layers: Layer[] } {
  const s = SERVICE[state], frames = framesOf(`stagehand/${s.motion}`);
  const layers = state === "move"
    ? [prop("stage-door", 316, 272), prop("crate", 424, FLOOR_Y + 2, 1), prop("crate", 424, FLOOR_Y - 17, 1, FLOOR_Y + 2)]
    : [prop(s.board, 422, FLOOR_Y)];
  return { backdrop: s.lit ? "backstage-lit" : "backstage-dark", light: s.lit ? 1 : 0.7,
    layers: [...layers, { key: "stagehand", frames: s.kind === "once" ? frames.slice(0, SHRUG) : frames, kind: s.kind, x: s.x, y: FLOOR_Y, scale: 2 }] };
}
