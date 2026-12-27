import { expect, test } from "vitest";
import { mergeOrder, shares } from "./mergeOrder";

// Paper "Finished card, merge order and review queue": tester and codex-1 share no file; builder-2 and builder-4 both change launch.rs
const CHANGES = [
  { role: "builder-4", at: 400, files: ["launch.rs", "a.rs", "b.rs"] },
  { role: "codex-1", at: 300, files: ["x.rs", "y.rs", "z.rs", "w.rs"] },
  { role: "builder-2", at: 200, files: ["launch.rs"] },
  { role: "tester", at: 100, files: ["t1", "t2", "t3"] },
];

test("changes that share no file come first in finish order, then each overlapping set with the one to take first on top", () => {
  expect(mergeOrder(CHANGES)).toEqual([
    { roles: ["tester"], files: [], why: null },
    { roles: ["codex-1"], files: [], why: null },
    { roles: ["builder-2", "builder-4"], files: ["launch.rs"], why: "it finished first and is smaller" },
  ]);
});

test("the reason names only what is true; changes linked through a third share one set", () => {
  const sets = mergeOrder([
    { role: "a", at: 1, files: ["one", "two", "three"] },
    { role: "b", at: 2, files: ["one"] },
    { role: "c", at: 3, files: ["four"] },
  ]);
  expect(sets[1]).toEqual({ roles: ["a", "b"], files: ["one"], why: "it finished first" });
  const chain = mergeOrder([
    { role: "a", at: 1, files: ["f"] }, { role: "b", at: 1, files: ["f", "g"] }, { role: "c", at: 2, files: ["g", "h"] },
  ]);
  expect(chain).toEqual([{ roles: ["a", "b", "c"], files: ["f"], why: "it is smaller" }]);
});

test("a Done row names the files its change shares", () => {
  expect(shares(CHANGES[2], CHANGES)).toBe("`launch.rs`");
  expect(shares(CHANGES[3], CHANGES)).toBeNull();
  const two = [{ role: "a", at: 1, files: ["f", "g"] }, { role: "b", at: 2, files: ["f", "g"] }];
  expect(shares(two[0], two)).toBe("`f` and 1 more");
});
