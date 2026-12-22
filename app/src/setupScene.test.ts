import { expect, test } from "vitest";
import { box, framesOf, lightAt, PACE, seatSpots, stageFor, walkIn } from "./setupScene";

// The widest seated player (the pianist), at the band's scale 2 on the setup stage.
const WIDE = (() => { const [, , l, , r] = box("band/pianist")!; return (r - l) * 2; })();

test("New team seats: two sit side by side; no two in one row overlap up to seven; all right of the text column and clear of the podium", () => {
  const two = seatSpots(2);
  expect(two[0].y).toBe(two[1].y);
  expect(two[0].x - two[1].x).toBeGreaterThanOrEqual(WIDE);
  for (let n = 1; n <= 12; n++) {
    const s = seatSpots(n);
    for (let i = 0; i < n; i++) for (let j = i + 1; j < n; j++)
      if (s[i].y === s[j].y) expect(Math.abs(s[i].x - s[j].x)).toBeGreaterThanOrEqual(n <= 7 ? 72 : 1); // one row: apart (8 and more crowd: see seatSpots)
    expect(new Set(s.map((p) => `${p.x},${p.y}`)).size).toBe(n); // never two on one spot
    expect(Math.min(...s.map((p) => p.x))).toBeGreaterThanOrEqual(336);
    expect(Math.max(...s.map((p) => p.x)) + 40).toBeLessThanOrEqual(486); // the podium starts at 486
    expect(Math.max(...s.map((p) => p.y))).toBeLessThanOrEqual(332); // feet above the floor's lit edge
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
    expect(l.arrive).toBe(walkIn(i));
    expect(l.x + l.arrive! - ((right - left) / 2) * l.scale, l.key).toBeGreaterThanOrEqual(576); // the art's right edge
    expect(l.arrive! % (l.frames.length * PACE), l.key).toBe(0);
  });
  expect(framesOf("claude-code/walk")).toHaveLength(8);
});

test("a blocked seat's case lies on the chair's seat, drawn over the chair", () => {
  const { layers } = stageFor({ at: "team", seats: [{ role: "a", instrument: "violin", blocked: true }] });
  const chair = layers.find((l) => l.key === "seat:a")!, held = layers.find((l) => l.key === "case:a")!;
  expect(held.over).toBe(chair.y);
  const [, , , top, , bottom] = box("props/chair")!;
  expect(held.y).toBeGreaterThan(chair.y - (bottom - top) * chair.scale); // under the chair's back
  expect(held.y).toBeLessThan(chair.y - 20);                              // well off the floor
});
