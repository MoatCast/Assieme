import { expect, test } from "vitest";
import { box, framesOf, lightAt, PACE, PLAYER, seatSpots, stageFor, walkIn, type SetupScene } from "./setupScene";

const AGENT_LIST = 366, PODIUM_LEFT = 486; // art px: the agent list's right edge at 1280, the podium's left edge
const instruments = ["violin", "cello", "piano", "timpani", "reviewer", "bass", "harp", "flute", "clarinet", "trumpet", "horn", "tuba"];
const team = (n: number, blocked: number[] = []) => instruments.slice(0, n).map((instrument, i) => ({ role: `r${i}`, instrument, blocked: blocked.includes(i) }));

test("New team seats: up to twelve stand between the agent list and the podium, and no head covers another", () => {
  for (let n = 1; n <= 12; n++) {
    const s = seatSpots(n), size = n < 4 ? 2 : 1;
    expect(s).toHaveLength(n);
    for (let i = 0; i < n; i++) for (let j = i + 1; j < n; j++) // a head is about 10 px wide and 12 px high in the art
      expect(Math.abs(s[i].x - s[j].x) >= 10 * size || Math.abs(s[i].y - s[j].y) >= 12 * size, `${n}: ${i} and ${j}`).toBe(true);
    expect(Math.min(...s.map((p) => p.x))).toBeGreaterThanOrEqual(AGENT_LIST + 8 * size); // the head is clear of the list
    expect(Math.max(...s.map((p) => p.x)) + 15 * size).toBeLessThanOrEqual(PODIUM_LEFT + 4);
    expect(Math.max(...s.map((p) => p.y))).toBeLessThanOrEqual(340); // feet above the floor's lit edge
  }
});

test("from four agents the players, chairs and conductor are the smaller size; one to three keep the larger", () => {
  const people = (n: number) => ([{ at: "team", seats: team(n, [0]) }, { at: "team", seats: team(n), imported: true }, { at: "team", seats: team(n), reading: true },
    { at: "start", seats: team(n) }, { at: "kept", seats: team(n) }, { at: "discard", seats: team(n) }, { at: "becomes", chairs: n, waiting: ["codex", "claude"] }] as SetupScene[])
    .flatMap((scene) => stageFor(scene).layers.filter((l) => !/podium|^case/.test(l.key)).map((l) => l.scale));
  expect(new Set(people(3))).toEqual(new Set([2]));
  for (const n of [4, 9, 12]) expect(new Set(people(n)), String(n)).toEqual(new Set([1]));
});

test("bring over: waiting players stand left of the chairs, facing them, and off the podium", () => {
  for (const chairs of [1, 2, 3, 4, 9, 12]) {
    const { layers } = stageFor({ at: "becomes", chairs, waiting: ["codex", "claude"] });
    const seats = layers.filter((l) => l.frames[0] === "props/chair"), waiting = layers.filter((l) => l.key === "codex" || l.key === "claude");
    expect(seats).toHaveLength(chairs);
    expect(waiting).toHaveLength(2);
    for (const w of waiting) {
      expect(w.flip).toBeFalsy(); // the art faces right
      expect(w.x).toBeLessThan(Math.min(...seats.map((c) => c.x)));
    }
  }
  const found = stageFor({ at: "bring", found: ["claude", "codex"] }).layers.filter((l) => l.key === "claude" || l.key === "codex");
  for (const l of found) expect(l.x + 20).toBeLessThan(PODIUM_LEFT);
});

test("Ready check: up to six coding agents spread left of the podium in two rows, clear of the text column", () => {
  const kinds = ["claude", "codex", "gemini", "opencode", "cursor", "antigravity"] as const;
  for (let n = 2; n <= 6; n++) {
    const s = stageFor({ at: "ready", tools: kinds.slice(0, n).map((kind) => ({ kind, state: "ready" })) }).layers.filter((l) => l.key in PLAYER);
    expect(s).toHaveLength(n);
    for (let i = 1; i < n; i++) {
      expect(s[i - 1].x - s[i].x).toBeGreaterThanOrEqual(32);
      expect(s[i].y).not.toBe(s[i - 1].y);
    }
    expect(Math.min(...s.map((l) => l.x))).toBeGreaterThanOrEqual(256 + 24); // the text column ends at 256
  }
});

test("figures dim with the scene they stand in: the dark backstage, and the veil behind the text column", () => {
  expect(lightAt({ backdrop: "backstage-lit", lights: "backstage" }, 348, 318)).toBe(1);
  expect(lightAt({ backdrop: "backstage-dark", lights: "backstage" }, 348, 318)).toBe(0.7);
  // a Team seat at x 336-358 stands in the text column's veil, clear of it from x 407; it stays lighter than a blocked
  // chair in full light (0.6), so a healthy agent never looks switched off
  for (const x of [336, 358]) expect(lightAt({ backdrop: "stage-full-team", lights: "full" }, x, 312)).toBeCloseTo(0.8, 1);
  expect(lightAt({ backdrop: "stage-full-team", lights: "full" }, 446, 312)).toBe(1);
  expect(lightAt({ backdrop: "stage-work-task", lights: "work" }, 448, 344)).toBe(0.75);
});

test("the conductor faces the band at his left in every scene he is in", () => {
  const seats = [{ role: "a", instrument: "violin" }];
  for (const scene of [{ at: "team", seats }, { at: "team", seats, reading: true }, { at: "team", seats, imported: true },
    { at: "task" }, { at: "task", later: true }, { at: "start", seats }] as const)
    expect(stageFor(scene).layers.find((l) => l.key === "conductor")?.flip).toBe(true);  // the art faces right
});

test("a later team: the conductor bends for the score on the floor and stands up with it", () => {
  const pick = stageFor({ at: "task", later: true }).layers.find((l) => l.key === "conductor");
  expect(pick?.frames.slice(-1)[0]).toBe("conductor/pick-score-8");  // it stopped at his crouch
});

test("a tool's player walks in from past the window's edge, in whole walk cycles so the feet end together", () => {
  const kinds = ["claude", "codex", "gemini", "opencode", "cursor", "antigravity"] as const;
  const { layers } = stageFor({ at: "ready", tools: kinds.map((kind) => ({ kind, state: "ready" })) }, { arriving: [...kinds] });
  const walks = layers.filter((l) => l.arrive);
  expect(walks).toHaveLength(6);
  walks.forEach((l, i) => {
    const [, , left, , right] = box(l.frames[0])!;
    expect(l.arrive).toBe(walkIn(i, 6));
    expect(l.x + l.arrive! - ((right - left) / 2) * l.scale, l.key).toBeGreaterThanOrEqual(576); // the art's right edge
    expect(l.arrive! % (l.frames.length * PACE), l.key).toBe(0);
  });
  expect(framesOf("claude-code/walk")).toHaveLength(8);
});

test("a blocked seat's case lies on the chair's seat, drawn over the chair", () => {
  for (const n of [1, 4]) {
    const { layers } = stageFor({ at: "team", seats: team(n, [0]) });
    const chair = layers.find((l) => l.key === "seat:r0")!, held = layers.find((l) => l.key === "case:r0")!;
    expect(held.over).toBe(chair.y);
    const [, , left, top, right, bottom] = box("props/chair")!;
    expect(held.y).toBeGreaterThan(chair.y - (bottom - top) * chair.scale); // under the chair's back
    expect(held.y).toBeLessThan(chair.y - 10 * chair.scale);                // well off the floor
    const [, , l, , r] = box(held.frames[0])!;
    expect((r - l) * held.scale).toBeLessThanOrEqual((right - left) * chair.scale); // no wider than the chair
  }
});
