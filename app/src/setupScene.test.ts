import { expect, test } from "vitest";
import { box, lightAt, seatSpots } from "./setupScene";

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
  // a Team seat at x 336-358 stands where 40-42 % of the backdrop shows (service.veil), clear of it from x 407
  for (const x of [336, 358]) expect(lightAt({ backdrop: "stage-full-team", lights: "full" }, x, 312)).toBeCloseTo(0.41, 1);
  expect(lightAt({ backdrop: "stage-full-team", lights: "full" }, 446, 312)).toBe(1);
  expect(lightAt({ backdrop: "stage-work-task", lights: "work" }, 448, 344)).toBe(0.75);
});
