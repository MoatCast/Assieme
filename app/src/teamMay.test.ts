import { expect, test } from "vitest";
import type { Level, RoleDraft } from "./bridge";
import { addedAgents, jobNow, levelLine, sideParts } from "./teamMay";

const r = (name: string, extra: Partial<RoleDraft> = {}): RoleDraft =>
  ({ name, agent: "claude", job: "", checkout: "branch", parent: "planner", brief: "", kind: name.replace(/-\d+$/, ""), ...extra });
const team = (planner: Level, one: Level, two: Level) => [r("planner", { checkout: "read-only", parent: null, level: planner }),
  r("builder-1", { level: one }), r("builder-2", { level: two }), r("reviewer", { checkout: "read-only" })];
const SAFE = team("read-only", "safe", "safe"), FULL = team("full", "full", "full"), MIXED = team("read-only", "full", "safe");
const parts = (roles: RoleDraft[], jobs: 0 | 1 | 2 | null = 1) => Object.fromEntries(sideParts(roles, jobs).map((p) => [p.title, p.text]));

test("the sentence beside the level says what the team may do", () => {
  expect(levelLine(SAFE)).toBe("Edit, test and commit in their own copies. They ask you when a decision is needed.");
  expect(levelLine(team("read-only", "trusted", "trusted"))).toBe("Edit, test, commit, install packages and go online. They ask you when a decision is needed.");
  expect(levelLine(FULL)).toBe("Do the whole job: install, push, merge and release. They decide without asking.");
  expect(levelLine(MIXED)).toBe("`builder-1` has Full control, the others don’t. A choice here applies to all.");
  expect(levelLine(team("read-only", "trusted", "safe"))).toBe("The agents have different permissions. A choice here applies to all.");
  expect(levelLine([r("builder", { parent: null })])).toBe("Edits, tests and commits in its own copy. It asks you when a decision is needed.");
  expect(levelLine([r("builder", { parent: null, level: "read-only" })])).toBe("Reads the project and can’t edit it.");
});

test("at Safe the person merges", () => {
  expect(parts(SAFE)).toEqual({
    "Before they start": "Each agent gets instructions written for its role, its coding agent and what it may do. You can change every line.",
    "While they work": "Assieme gets a stalled agent going again. Full tests and builds run one at a time on this Mac. Each step is in Activity.",
    "When work is done": "You read it and merge it. The agents can’t push.",
  });
});

test("at Full control the lead merges, and what stays closed is named", () => {
  expect(parts(FULL)).toEqual({
    "Before they start": "Each agent is told to decide by itself and to record why.",
    "While they work": "They don’t stop to ask you. Full tests and builds run one at a time on this Mac. Decisions are in Activity.",
    "When work is done": "`planner` is told to merge it into your branch once `reviewer` approves, and to push it. Assieme runs the full tests before each merge, if the project has any. You can undo a merge for 24 hours, unless it is pushed or the branch gets another commit first.",
    "Still closed": "Folders with passwords and keys.",
  });
  expect(parts([r("builder", { parent: null, level: "full", secrets: true })])).toMatchObject({
    "When work is done": "`builder` merges it into your branch and pushes it. Assieme runs the full tests before each merge, if the project has any. You can undo a merge for 24 hours, unless it is pushed or the branch gets another commit first." });
  expect(parts([r("builder", { parent: null, level: "full", secrets: true })])["Still closed"]).toBeUndefined();
  expect(parts(FULL.map((x) => (x.name === "builder-1" ? { ...x, secrets: true } : x)))["Still closed"]).toBe("Folders with passwords and keys, except for `builder-1`.");
});

test("an agent with Full control below a lead without it can push, and the person merges", () => {
  expect(parts(MIXED)["When work is done"]).toBe("`builder-1` can push its own branch. You read and merge the rest, and the other agents can’t push.");
});

test("the queue follows its setting, and an agent Assieme can't watch is named", () => {
  expect(parts(SAFE, 2)["While they work"]).toContain("At most two full tests or builds run at once on this Mac.");
  expect(parts(SAFE, 0)["While they work"]).not.toContain("builds");
  expect(parts(SAFE, null)["While they work"]).not.toContain("builds"); // another machine has its own setting
  expect(parts(SAFE.map((x) => (x.name === "builder-2" ? { ...x, agent: "antigravity" as const } : x)))["While they work"])
    .toContain("Assieme gets a stalled agent going again, except `builder-2`: it can’t tell when Antigravity is stuck.");
});

test("the agents the presets for bigger teams add count too", () => {
  expect(addedAgents(SAFE, {})).toBe(0);
  expect(addedAgents(SAFE, { steward: true })).toBe(1);
  expect(addedAgents([...SAFE, r("steward")], { steward: true })).toBe(0);
  expect(addedAgents([r("researcher"), r("investigator"), r("investigator-critic"), r("builder")], { "research-pairs": true })).toBe(1);
});

test("a lead that merges says so in its job, unless the job is the person's own", () => {
  expect(jobNow(FULL[0], FULL, true)).toBe("leads the team: hands out the work, then merges it.");
  expect(jobNow({ ...FULL[0], job: "Plans the release" }, FULL, false)).toBe("Plans the release");
  expect(jobNow({ ...SAFE[0], job: "splits the task" }, SAFE, true)).toBe("splits the task");
});
