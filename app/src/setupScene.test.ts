import { expect, test } from "vitest";
import { lifted, poolOf, seated, seatSpots, toolSpots } from "./eveningScene";
import { fileOf } from "./eveningShow";
import { backstage, box, frameMs, framesOf, PLAYER, sceneFromSlot } from "./setupScene";

const team = (n: number) => ["violin", "cello", "piano", "timpani", "reviewer", "bass", "harp", "flute", "clarinet", "trumpet", "horn", "tuba", "violin"]
  .slice(0, n).map((instrument, i) => ({ role: `r${i}`, instrument }));

test("New team seats: up to twelve stand on the stage around the podium, none on another's spot, all facing the conductor", () => {
  for (let n = 1; n <= 12; n++) {
    const s = seatSpots(n);
    expect(s).toHaveLength(n);
    for (let i = 0; i < n; i++) for (let j = i + 1; j < n; j++) // a head is about 10 px wide and 12 px high in the art
      expect(Math.abs(s[i].x - s[j].x) >= 10 || Math.abs(s[i].y - s[j].y) >= 12, `${n}: ${i} and ${j}`).toBe(true);
    for (const p of s) {
      expect(p.flip, `${n}: ${p.x}`).toBe(p.x > 402); // the art faces right
      expect(p.x).toBeGreaterThanOrEqual(328); expect(p.x).toBeLessThanOrEqual(468);
      expect(p.y).toBeGreaterThanOrEqual(238); expect(p.y).toBeLessThanOrEqual(278); // on the boards
    }
  }
});

test("from four agents up, the team sits on both sides of the podium", () => {
  for (let n = 4; n <= 12; n++) expect(seatSpots(n).filter((p) => p.flip).length, `${n}`).toBeGreaterThanOrEqual(2);
});

test("seated players come to the front row, and agents after the twelfth stay off the stage", () => {
  const nine = seated(team(9)), y = (role: string) => nine.find((s) => s.role === role)!.spot.y;
  expect(y("r0")).toBeGreaterThan(y("r6")); // the violin before the harp
  expect(seated(team(13)).map((s) => s.role)).toEqual(team(12).map((s) => s.role));
});

test("Ready check: up to six coding agents in two rows, clear of each other and of the podium", () => {
  for (let n = 1; n <= 6; n++) {
    const s = toolSpots(n);
    expect(s).toHaveLength(n);
    for (let i = 1; i < n; i++) {
      expect(s[i - 1].x - s[i].x).toBeGreaterThanOrEqual(24);
      expect(s[i].y).not.toBe(s[i - 1].y);
    }
    expect(Math.max(...s.map((p) => p.x)) + 20).toBeLessThanOrEqual(400 - 31);
  }
});

test("the tall pages lift the stage above their footer; an open sign-in moves the light to the podium", () => {
  expect(lifted({ at: "ready", tools: [] })).toBe(false);
  expect(lifted({ at: "task" })).toBe(false);
  expect(lifted({ at: "team", seats: [] })).toBe(true);
  expect(poolOf({ at: "ready", tools: [{ kind: "codex", state: "waiting" }] })).toBe("arrive");
  expect(poolOf({ at: "ready", tools: [{ kind: "codex", state: "cancelled" }] })).toBe("podium");
});

test("every frame of the cast has its file and its feet", () => {
  const motions = [...Object.values(PLAYER).flatMap((p) => ["walk", "wait", "check-watch", "open-case", "tune", "stand-case", "sit-case", "turn-away", "close-case"].map((m) => `${p}/${m}`)),
    ...["downbeat", "open-score", "turn-page", "score-open", "score-shut"].map((m) => `conductor/${m}`),
    ...["idle", "check-watch", "carry-chairs", "pull-sheet"].map((m) => `stagehand/${m}`), ...["podium", "podium-covered", "stand", "chair", "dust-sheet", "case-tiny", "score-stack"].map((p) => `props/${p}`)];
  for (const m of motions) {
    const frames = framesOf(m);
    expect(frames.length, m).toBeGreaterThan(0);
    for (const f of frames) { expect(fileOf(f), f).toBeTruthy(); expect(box(f), f).toBeTruthy(); }
  }
  for (const s of team(12)) for (let i = 0; i < 8; i++) expect(fileOf(`band/${s.instrument === "piano" ? "pianist" : s.instrument}/playing-${i}`), s.instrument).toBeTruthy();
});

test("backstage: the stagehand presses the switches at the band's pace, and a dark backstage dims him", () => {
  const { layers, light } = backstage({ at: "service", state: "working" }), hand = layers.find((l) => l.key === "stagehand")!;
  expect(hand.frames).toEqual(framesOf("stagehand/throw-switches"));
  expect(hand.frames).toHaveLength(16);
  expect(frameMs(hand)).toBe(300);
  expect(light).toBe(1);
  expect(backstage({ at: "service", state: "stopped" }).light).toBe(0.7);
});

test("the slot: a missing coding agent is not on stage, one without a sign-in waits, and an open sign-in says how it stands", () => {
  const tools = { claude: "signed_in", codex: "signin", gemini: "missing" } as const;
  expect(sceneFromSlot({ step: "ready", tools })).toEqual({ at: "ready", tools: [{ kind: "claude", state: "ready" }, { kind: "codex", state: "waiting" }] });
  expect(sceneFromSlot({ step: "ready", tools, signin: { kind: "codex", state: "timed-out" } })).toEqual({ at: "ready", tools: [{ kind: "claude", state: "ready" }, { kind: "codex", state: "timed-out" }] });
  expect(sceneFromSlot({ step: "service", service: "move", tools: {} })).toEqual({ at: "service", state: "move" });
});
