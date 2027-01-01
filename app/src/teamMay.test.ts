import { expect, test } from "vitest";
import type { Level, RoleDraft } from "./bridge";
import { addedAgents, jobNow, levelLine, sideParts } from "./teamMay";

const r = (name: string, extra: Partial<RoleDraft> = {}): RoleDraft =>
  ({ name, agent: "claude", job: "", checkout: "branch", parent: "planner", brief: "", kind: name.replace(/-\d+$/, ""), ...extra });
const team = (planner: Level, one: Level, two: Level) => [r("planner", { checkout: "read-only", parent: null, level: planner }),
  r("builder-1", { level: one }), r("builder-2", { level: two }), r("reviewer", { checkout: "read-only" })];
const SAFE = team("read-only", "safe", "safe"), FULL = team("full", "full", "full"), MIXED = team("read-only", "full", "safe");
const parts = (roles: RoleDraft[], jobs: 0 | 1 | 2 | null = 1) => sideParts(roles, jobs);
const titles = (roles: RoleDraft[], jobs: 0 | 1 | 2 | null = 1) => sideParts(roles, jobs).map((p) => p.title);

test("the sentence beside the level says what the team may do", () => {
  expect(levelLine(SAFE)).toBe("Edit, test and commit in their own copies. They ask you when a decision is needed.");
  expect(levelLine(team("read-only", "trusted", "trusted"))).toBe("Edit, test, commit, install packages and go online. They ask you when a decision is needed.");
  expect(levelLine(FULL)).toBe("Do the whole job: install, push, merge and release. They decide without asking.");
  expect(levelLine(MIXED)).toBe("`builder-1` has Full control, the others don’t. A choice here applies to all.");
  expect(levelLine(team("read-only", "trusted", "safe"))).toBe("The agents have different permissions. A choice here applies to all.");
  expect(levelLine([r("builder", { parent: null })])).toBe("Edits, tests and commits in its own copy. It asks you when a decision is needed.");
  expect(levelLine([r("builder", { parent: null, level: "read-only" })])).toBe("Reads the project and can’t edit it.");
});

const QUEUE = { title: "Runs full tests and builds one at a time" };
const UNDO = { title: "Lets you undo a merge for 24 hours", text: "Unless it is pushed or the branch gets another commit first." };
const CLOSED = "Keeps folders with passwords and keys closed";

test("at Safe the person merges", () => {
  expect(parts(SAFE)).toEqual([
    { title: "Gives each role its own instructions" },
    { title: "Gets stalled agents going again" },
    QUEUE,
    { title: "Leaves the merge to you", text: "You read the work first. The agents can’t push." },
  ]);
  expect(parts([r("builder", { parent: null })])).toEqual([
    { title: "Gives the agent its own instructions" },
    { title: "Gets a stalled agent going again" },
    QUEUE,
    { title: "Leaves the merge to you", text: "You read the work first. The agent can’t push." },
  ]);
});

test("at Full control the lead merges, and what stays closed is named", () => {
  expect(parts(FULL)).toEqual([
    { title: "Tells each agent to decide by itself", text: "And to record why. Decisions are in Activity." },
    { title: "Tells `planner` to merge and push", text: "Into your branch, once `reviewer` approves. The full tests run before each merge, if the project has any." },
    QUEUE,
    UNDO,
    { title: CLOSED },
  ]);
  const alone = [r("builder", { parent: null, level: "full", secrets: true })];
  expect(parts(alone)).toEqual([
    { title: "Tells the agent to decide by itself", text: "And to record why. Decisions are in Activity." },
    { title: "Tells `builder` to merge and push", text: "Into your branch. The full tests run before each merge, if the project has any." },
    QUEUE,
    UNDO,
  ]);
  expect(parts(FULL.map((x) => (x.name === "builder-1" ? { ...x, secrets: true } : x))).slice(-1)[0]).toEqual({ title: CLOSED, text: "Except for `builder-1`." });
});

test("an agent with Full control below a lead without it can push, and the person merges", () => {
  expect(parts(MIXED).find((p) => p.title === "Leaves the other merges to you")!.text)
    .toBe("You read the work first. `builder-1` can push its own branch. The other agents can’t push.");
  expect(titles(MIXED)).not.toContain(CLOSED);
});

test("the queue follows its setting, and an agent Assieme can't watch is named", () => {
  expect(titles(SAFE, 2)).toContain("Runs at most two full tests or builds at once");
  expect(titles(SAFE, 0).join()).not.toContain("builds");
  expect(titles(SAFE, null).join()).not.toContain("builds"); // another machine has its own setting
  expect(parts(SAFE.map((x) => (x.name === "builder-2" ? { ...x, agent: "antigravity" as const } : x)))[1])
    .toEqual({ title: "Gets stalled agents going again", text: "Except `builder-2`: it can’t tell when Antigravity is stuck." });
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
