import { expect, test } from "vitest";
import type { RoleDraft } from "./bridge";
import { editReport, folderMovesOn, folderUsable, keptWhen, laterLine, planLine, sizeLine, teamTitle, withDefaults, presetNote, removeRole, restoreRole, teamSummary } from "./newTeamSteps";

const role = (name: string) => ({ name, agent: "claude", job: "", checkout: "branch", parent: null, brief: "" }) as RoleDraft;

const r = (name: string, parent: string | null = null): RoleDraft => ({ ...role(name), parent });
const team = [r("planner"), r("builder", "planner"), r("tester", "builder")]; // name, parent
test("the agents below move up to the removed agent's own parent", () => {
  const { roles, removed } = removeRole(team, 1);
  expect(roles.map((x) => [x.name, x.parent])).toEqual([["planner", null], ["tester", "planner"]]);
  expect(removed).toMatchObject({ at: 1, children: ["tester"] });
});
test("removing the lead leaves its agents reporting to you", () =>
  expect(removeRole(team, 0).roles[0].parent).toBeNull());
test("Undo restores place and parents, and keeps later edits", () => {
  const { roles, removed } = removeRole(team, 1);
  const edited = roles.map((x) => (x.name === "tester" ? { ...x, model: "opus" } : x));
  expect(restoreRole(edited, removed)).toEqual([team[0], team[1], { ...team[2], model: "opus" }]);
});
test("two agents that report to each other: the one left reports to you, and Undo joins them again", () => {
  const pair = [r("builder", "tester"), r("tester", "builder")];
  const { roles, removed } = removeRole(pair, 0);
  expect(roles[0].parent).toBeNull();
  expect(restoreRole(roles, removed)).toEqual(pair);
});
test("a parent the person changed since stays", () => {
  const { roles, removed } = removeRole(team, 1);
  const moved = roles.map((x) => (x.name === "tester" ? { ...x, parent: null } : x));
  expect(restoreRole(moved, removed)[2].parent).toBeNull();
});

test("folderMovesOn only for a clean, passing folder", () => {
  expect(folderMovesOn({ ok: true })).toBe(true);
  for (const c of [null, { ok: true, uncommitted: 3 }, { ok: true, private: 1 }, { ok: false, setup: true }, { ok: false, tools: true }, { ok: false, too_large: true }])
    expect(folderMovesOn(c)).toBe(false);
  expect(folderUsable({ ok: true, private: 1 })).toBe(true); // Continue stays on
});

test("teamSummary counts each kind", () => {
  expect(teamSummary(["planner", "builder-1", "builder-2", "builder-3", "reviewer", "tester"].map(role))).toBe("planner, 3 builders, reviewer, tester");
  expect(teamSummary(["builder", "reviewer"].map(role))).toBe("builder, reviewer");
});

test("presetNote says what each team does", () => {
  expect(presetNote({ id: "one-agent", label: "", roles: [] }, false)).toBe("Works through the task on its own.");
  expect(presetNote({ id: "builder-reviewer", label: "", roles: [] }, false)).toBe("One builds; a second checks every change.");
  expect(presetNote({ id: "full", label: "", roles: [] }, false)).toBe("A planner splits the work for 3 builders, a reviewer and a tester.");
  expect(presetNote({ id: "checkout-service", label: "", roles: ["planner", "builder-1", "builder-2", "reviewer"].map(role) }, true))
    .toBe("planner, 2 builders, reviewer · your last team, checkout-service");
});

test("teamTitle names the team as Paper does", () => {
  expect(teamTitle([role("builder"), role("reviewer")])).toBe("Builder and reviewer");
  expect(teamTitle([role("builder"), role("reviewer"), role("tester")])).toBe("Builder, reviewer and tester");
  expect(teamTitle([role("builder-1"), role("builder-2"), role("reviewer"), role("tester")])).toBe("Two builders, a reviewer and a tester");
});

test("laterLine says who starts later, one sentence per condition (Paper 5b, 5d)", () => {
  expect(laterLine([])).toBe("");
  expect(laterLine([{ name: "reviewer", once: "Codex is signed in" }])).toBe("Once Codex is signed in, `reviewer` starts by itself.");
  expect(laterLine([{ name: "reviewer", once: "Docker Desktop is installed" }, { name: "tester", once: "Docker Desktop is installed" },
    { name: "builder-2", once: "Codex is signed in" }]))
    .toBe("Once Docker Desktop is installed, `reviewer` and `tester` start by themselves. Once Codex is signed in, `builder-2` starts by itself.");
});

test("planLine says how much of each plan is left, and whose agents use the second one (Paper 5, 5b, 5g)", () => {
  const a = (name: string, agent = "claude") => ({ ...role(name), agent, kind: name.replace(/-\d+$/, "") }) as RoleDraft;
  const used = (n: number | null) => ({ used: n, reached: false, resets_at: null });
  const both = { claude: used(40), codex: used(20) };
  const pair = [a("builder"), a("reviewer", "codex")];
  expect(planLine([a("builder"), a("reviewer")], both)).toBe("Claude plan: 60% left.");
  expect(planLine(pair, both)).toBe("Claude plan: 60% left. ChatGPT plan, for the reviewer: 80% left.");
  expect(planLine([a("builder-1"), a("builder-2"), a("builder-3", "codex"), a("reviewer-1", "codex"), a("reviewer-2"), a("reviewer-3", "codex")], both))
    .toBe("Claude plan: 60% left. ChatGPT plan, for `builder-3` and two reviewers: 80% left.");
  expect(planLine([a("builder"), { ...a("docs", "codex"), kind: null }], both)).toBe("Claude plan: 60% left. ChatGPT plan, for `docs`: 80% left.");
  expect(planLine([a("builder", "codex"), a("reviewer", "codex")], both)).toBe("ChatGPT plan: 80% left.");
  expect(planLine(pair, { claude: used(40) })).toBe("Claude plan: 60% left."); // no reading: no sentence
  expect(planLine(pair, { claude: used(null), codex: used(20) })).toBe("ChatGPT plan, for the reviewer: 80% left.");
  expect(planLine(pair, { claude: used(103.2), codex: used(19.6) })).toBe("Claude plan: 0% left. ChatGPT plan, for the reviewer: 80% left.");
  expect(planLine(pair, {})).toBeNull();
});

test("sizeLine warns only from the grouped size up (Paper 5g)", () => {
  expect(sizeLine(4, 5)).toBe("");
  expect(sizeLine(9, 5)).toBe("Nine agents use the plan faster than one. Start fewer to make your plan last longer.");
});

const describe = {
  label: (r: RoleDraft) => [r.agent === "codex" ? "Codex" : "Claude Code", r.model].filter(Boolean).join(", "),
  level: (r: RoleDraft) => r.level ?? (r.checkout === "read-only" ? "read-only" : "safe"),
  kind: (r: RoleDraft) => (r.kind !== undefined ? r.kind : /^(planner|builder|reviewer|tester)/.exec(r.name)?.[1] ?? null),
};

test("editReport lists each change with its before and after, and rings those settings", () => {
  const before = [role("builder"), role("reviewer")];
  const after = [role("builder"), { ...role("reviewer"), agent: "codex" as const }, role("tester")];
  expect(editReport(before, after, describe)).toEqual({
    changes: [
      { tag: "Added", name: "tester", what: "a Tester", to: "Claude Code · Safe permissions" },
      { tag: "Changed", name: "reviewer", what: "coding agent", from: "Claude Code", to: "Codex" },
    ],
    changed: ["tester:new", "reviewer:agent"],
  });
  expect(editReport(before, after, { ...describe, tools: () => "4 tools" }).changes[0].to).toBe("Claude Code · Safe permissions · 4 tools");
});

test("editReport names model, permission, role and removed agents, and an unchanged team has no rows", () => {
  const before = [role("builder"), role("reviewer"), role("tester")];
  const after = [{ ...role("builder"), model: "haiku" }, { ...role("reviewer"), level: "trusted" as const, kind: "planner" }];
  expect(editReport(before, after, describe).changes).toEqual([
    { tag: "Removed", name: "tester", what: "Tester", from: "Claude Code" },
    { tag: "Changed", name: "builder", what: "coding agent", from: "Claude Code", to: "Claude Code, haiku" },
    { tag: "Changed", name: "reviewer", what: "permissions", from: "Safe permissions", to: "Trusted permissions" },
    { tag: "Changed", name: "reviewer", what: "role", from: "Reviewer", to: "Planner" },
  ]);
  expect(editReport(before, before, describe).changes).toEqual([]);
});

test("withDefaults applies Settings defaults, never to a read-only agent's level", () => {
  const d = { agent: "codex" as const, model: "gpt-5", level: "trusted" as const, container: false };
  expect(withDefaults(role("builder"), d, () => true)).toMatchObject({ agent: "codex", model: "gpt-5", level: "trusted" });
  expect(withDefaults({ ...role("reviewer"), checkout: "read-only" }, d, () => true).level).toBeUndefined();
  const lead = { ...role("planner"), checkout: "read-only" as const };
  expect(withDefaults(lead, { ...d, level: "full" }, () => true, true).level).toBe("full"); // or it could not merge
  expect(withDefaults(lead, d, () => true, true).level).toBeUndefined();
  expect(withDefaults(role("builder"), d, (k) => k === "claude").agent).toBe("claude");
  const boxed = { ...d, container: true };
  expect(withDefaults(role("builder"), boxed, () => true).container).toBe(true);
  expect(withDefaults(role("builder"), { ...boxed, agent: "antigravity" }, () => true).container).toBeUndefined();
});

test("a default model saved without a coding agent is Claude Code's, as Settings shows it", () => {
  const d = { agent: null, model: "opus", level: null, container: false };
  expect(withDefaults({ ...role("reviewer"), agent: "codex" }, d, () => true)).toMatchObject({ agent: "claude", model: "opus" });
  expect(withDefaults({ ...role("reviewer"), agent: "codex" }, d, (k) => k === "codex")).toMatchObject({ agent: "codex" });
  expect(withDefaults({ ...role("reviewer"), agent: "codex" }, { ...d, model: null }, () => true).agent).toBe("codex");
});

test("keptWhen", () => {
  const now = new Date(2026, 10, 28, 15).getTime();
  expect(keptWhen(now - 3_600_000, now)).toBe("today");
  expect(keptWhen(now - 86_400_000, now)).toBe("yesterday");
});
