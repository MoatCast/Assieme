import { expect, test } from "vitest";
import type { CutOffAgent, CutOffTeam } from "./bridge";
import { failedStart, isGroup, listModel, stateWord, teamFinished, type Group, type Row } from "./listModel";
import { finding, FOUR } from "./test/fixtures/findings";
import { MAP, Q, fixRow, pane, starting, waitingFor } from "./test/fixtures/window";

const AT_1426 = new Date(2026, 10, 20, 14, 26);
const model = (...a: Parameters<typeof listModel>) => listModel(a[0], a[1], a[2], a[3], a[4] ?? AT_1426);

test("stateWord: one word or two per agent, the first that fits", () => {
  const word = (over: Parameters<typeof pane>[1], helping = false, review = false) => stateWord(pane("builder", over), helping, review);
  const fix = { id: "f", text: "", buttons: [] };
  expect(word({ state: "stuck" }, true, true)).toBe("Assieme is helping it");
  expect(word({ state: "asking", paused_by_fix: true })).toBe("Paused");
  expect(word({ state: "asking", fix: { ...fix, budget: "*" } })).toBe("Paused");
  expect(word({ state: "asking" }, false, true)).toBe("Asking you");
  expect(word({ state: "stuck" }, false, true)).toBe("No progress");
  expect(word({ state: "at-limit" }, false, true)).toBe("Waiting for a limit");
  expect(word({ state: "working" }, false, true)).toBe("To review");
  expect(word({ state: "working" })).toBe("Working");
  expect(word({ state: "exited" })).toBe("Stopped");
  expect(word({ state: "idle" })).toBe("Finished");
  expect(word({ state: "idle", dismissed: true })).toBe("Question dismissed"); // it still waits in its terminal
});

test("stateWord says what the list says of work waiting and of a missing brief", () => {
  const word = (over: Parameters<typeof pane>[1], review = false) => stateWord(pane("builder", over), false, review);
  expect(word({ state: "waiting" })).toBe("Has work waiting");
  expect(word({ state: "waiting" }, true)).toBe("To review");
  expect(word({ state: "waiting", briefed: false })).toBe("Has work waiting"); // as the list, which says it first
  expect(word({ state: "idle", briefed: false })).toBe("Hasn’t had its brief");
  expect(word({ state: "working", briefed: false })).toBe("Working");
  expect(word({ state: "exited", briefed: false })).toBe("Stopped");
});

test("an asking agent needs you, with how long it has waited", () => {
  const m = model(MAP({ panes: [pane("planner", { state: "asking", since_s: 720, fix: Q("Flag or main?") })] }), [], [], {});
  expect(m.needs[0]).toMatchObject({ role: "planner", dot: "needs", line: "Asking: flag or main?", tone: "needs", right: "12 min" });
});

test("the line shows the question, not the sentences before it", () => {
  const q = Q("Status: needs a decision. Delete build/, or keep it? Or leave it?");
  const m = model(MAP({ panes: [pane("planner", { state: "asking", since_s: 720, fix: q })] }), [], [], {});
  expect(m.needs[0].line).toBe("Asking: delete build/, or keep it?");
});

test("spoken name", () => {
  const m = model(MAP({ panes: [pane("planner", { state: "asking", since_s: 720, fix: Q("Flag or main?") })] }), [], [], {});
  expect(m.needs[0].spoken).toBe("planner, needs you, asking: flag or main?, 12 minutes");
  const soon = model(MAP({ panes: [pane("planner", { state: "asking", since_s: 60 })] }), [], [], {});
  expect(soon.needs[0].spoken).toMatch(/, 1 minute$/);
});

test("the row of a working agent counts the subagents that run", () => {
  const sub = (state: "running" | "silent" | "done") => ({ task: "Find every caller", state, seconds: 60 });
  const line = (over: Parameters<typeof pane>[1]) => (model(MAP({ panes: [pane("builder", over)] }), [], [], {}).working[0] as Row).line;
  expect(line({ detail: "Running the tests", subagents: [sub("running"), sub("running"), sub("done")] })).toBe("Running the tests, 2 subagents");
  expect(line({ detail: "", subagents: [sub("running"), sub("silent")] })).toBe("Working, 1 subagent");
  expect(line({ detail: "", subagents: [sub("silent")] })).toBe("Working");
  expect(line({ detail: "", reading: "builder", subagents: [sub("running")] })).toBe("Reading `builder`’s changes, 1 subagent");
});

test("an agent that stopped is with the steward while the steward settles it", () => {
  const settling = pane("builder", { state: "idle", settling: true });
  const m = model(MAP({ panes: [settling, pane("steward")] }), [], [], {});
  expect(m.done).toEqual([]);
  expect(m.working[0]).toMatchObject({ role: "builder", line: "Stopped, `steward` is settling it", tone: "held", pose: "idle", spinner: false });
  const changed = model(MAP({ panes: [settling, pane("steward")] }), [waitingFor("builder", 3)], [], {});
  expect(changed.done[0]).toMatchObject({ role: "builder", line: "Stopped, `steward` is settling it", tone: "held", review: 3 });
  expect(stateWord(settling, false, false)).toBe("Stopped");
});

test("a stuck agent with a fix being checked is under Working, in Assieme's words", () => {
  const m = model(MAP({ panes: [pane("builder-3", { state: "stuck" })], done: [fixRow("builder-3", "checking", "14:22")] }), [], [], {});
  expect(m.needs).toEqual([]);
  expect(m.working[0]).toMatchObject({ role: "builder-3", dot: "assieme", line: "Assieme is helping it", tone: "assieme", spinner: true, right: "" });
});

test("a stuck agent with no automatic fix pending needs you, with the fix's words", () => {
  const fix = { id: "f", text: "Nudge it to try another way", buttons: [] };
  const m = model(MAP({ panes: [pane("a", { state: "stuck", fix, since_s: 300 })], done: [fixRow("a", "fixed", "13:00")] }), [], [], {});
  expect(m.needs[0]).toMatchObject({ role: "a", line: "Nudge it to try another way", right: "5 min" });
});

test("work to review stays under Done and is counted", () => {
  const m = model(MAP({ panes: [pane("tester", { state: "waiting" })] }), [waitingFor("tester", 3)], [], {});
  expect(m.needs).toEqual([]);
  expect(m.done[0]).toMatchObject({ line: "3 changes to review ›", tone: "ink", review: 3, dot: "done" });
  expect(m.toReview).toBe(1);
});

test("another team's work to review is not counted here", () => {
  const m = model(MAP({ panes: [pane("tester", { state: "waiting" })] }), [waitingFor("tester", 3, "other")], [], {});
  expect(m.toReview).toBe(0);
});

test("an idle agent is under Done", () => {
  const m = model(MAP({ panes: [pane("a", { state: "idle", detail: "" })] }), [], [], {});
  expect(m.done[0]).toMatchObject({ role: "a", dot: "done", tone: "mute", review: null });
});

test("a fix that worked in the last minutes shows on the row", () => {
  const m = model(MAP({ panes: [pane("builder-3")] }), [], [], { "builder-3": "14:02" });
  expect(m.working[0]).toMatchObject({ line: "Fixed by Assieme at 14:02", tone: "fixed" });
});

test("an agent being added shows as starting under Working", () => {
  const m = model(MAP({ panes: [pane("a")] }), [], [starting([{ role: "b", state: "starting" }])], {});
  expect(m.working.map((r) => (r as Row).role)).toEqual(["a", "b"]);
  expect(m.working[1]).toMatchObject({ line: "Starting…", tone: "mute" });
});

test("an agent that has started works while the rest of its team still starts", () => {
  const s = starting([{ role: "a", state: "running" }, { role: "b", state: "starting" }]);
  const m = model(MAP({ panes: [pane("a"), pane("b")] }), [], [s], {});
  expect((m.working as Row[]).map((r) => [r.role, r.line])).toEqual([["a", "Working"], ["b", "Starting…"]]);
});

test("an agent that asks while its team starts needs you", () => {
  const s = starting([{ role: "a", state: "starting" }, { role: "b", state: "starting" }]);
  const m = model(MAP({ panes: [pane("a", { state: "asking", since_s: 20, fix: { id: "q", text: "Red or blue?", buttons: [] } }), pane("b")] }), [], [s], {});
  expect((m.needs as Row[]).map((r) => [r.role, r.line])).toEqual([["a", "Asking: red or blue?"]]);
  expect((m.working as Row[]).map((r) => [r.role, r.line])).toEqual([["b", "Starting…"]]);
  expect(m.starting).toBe(false);
});

test("a failed start needs you", () => {
  const s = starting([{ role: "builder-4", state: "needs-you", detail: "Codex sign-in" }], { done: true });
  const m = model(MAP({ panes: [pane("a")] }), [], [s], {});
  expect(m.needs[0]).toMatchObject({ role: "builder-4", line: "Didn’t start: Codex sign-in", tone: "needs" });
});

test("another team's start is not in this list", () => {
  const m = model(MAP({ panes: [pane("a")] }), [], [starting([{ role: "b", state: "starting" }], { team: "other" })], {});
  expect(m.working).toHaveLength(1);
});

test("an agent paused after a fix needs you", () => {
  const fix = { id: "fixpause:shop/a", text: "Still stuck", buttons: [], pause: { at: "14:32", of: "f1" } };
  const m = model(MAP({ panes: [pane("a", { state: "idle", fix, paused_by_fix: true })] }), [], [], {});
  expect(m.needs[0]).toMatchObject({ role: "a", line: "Paused: Assieme’s fix didn’t work" });
  const full = { ...fix, pause: { ...fix.pause, memory: true } };
  expect(model(MAP({ panes: [pane("a", { state: "idle", fix: full, paused_by_fix: true })] }), [], [], {}).needs[0].line).toBe("Paused: its memory fills up");
});

test("an agent paused at a daily limit needs you, and says whose limit", () => {
  const line = (over: object) => model(MAP({ panes: [pane("a", { state: "working", fix: { id: "b", text: "Paused", buttons: [], ...over } })] }), [], [], {}).needs[0].line;
  expect(line({ budget: "a", limit: 3_000_000 })).toBe("Paused at its 3M limit");
  expect(line({ budget: "a" })).toBe("Paused at its daily limit"); // an older service doesn't name it
});

test("agents the person keeps paused, or that the team's limit paused, have a quiet group of their own", () => {
  const at = (role: string, over: object) => pane(role, { state: "idle", since_s: 600, fix: { id: "b", text: "Paused", buttons: [], limit: 3_000_000, ...over } });
  const m = model(MAP({ panes: [at("a", { budget: "a", kept: true }), at("b", { budget: "*" }), at("c", { budget: "*", kept: true }), pane("d", { state: "idle" })] }), [], [], {});
  expect(m.needs).toEqual([]);
  expect(m.paused.map((r) => [r.role, r.line, r.tone, r.right])).toEqual([
    ["a", "Until midnight, at its 3M limit", "mute", ""], ["b", "Until midnight, at the team’s limit", "mute", ""], ["c", "Until midnight, at the team’s limit", "mute", ""]]);
  expect(m.paused[0].spoken).toBe("a, paused, until midnight, at its 3M limit");
  expect(teamFinished(m)).toBe(false);
});

test("an agent whose coding agent isn't signed in needs you, and says why", () => {
  const out = (over: object) => model(MAP({ panes: [pane("a", { agent: "codex", state: "asking", signed_out: true, fix: Q("Sign in"), ...over })] }), [], [], {}).needs[0].line;
  expect(out({ briefed: false })).toBe("Didn’t start: Codex isn’t signed in");
  expect(out({})).toBe("Codex isn’t signed in");
});

test("with folded groups, the group with changes to review comes first, and in it the agent that has them", () => {
  const group = (name: string, roles: string[]) => ({ name, roles, states: {}, need_you: 0, edges: [] });
  const m = model(MAP({ groups: [group("api", ["api", "routes"]), group("web", ["web", "forms"])],
    panes: ["api", "routes", "web", "forms", "docs"].map((r) => pane(r, { state: "idle" })) }), [waitingFor("forms", 1), waitingFor("docs", 1)], [], {});
  expect(m.done.map((x) => ("rows" in x ? [x.name, ...x.rows.map((r) => r.role)] : x.role))).toEqual([["web", "forms", "web"], "docs", ["api", "api", "routes"]]);
});

test("a start that failed says since when, and names the coding agent as it is written", () => {
  const s = starting([{ role: "builder-4", state: "needs-you", detail: "Codex isn’t signed in on this Mac." }], { done: true, done_at: AT_1426.getTime() / 1000 - 120 });
  const m = model(MAP({ panes: [pane("a"), pane("b", { state: "asking", since_s: 60, fix: Q("Go?") })] }), [], [s], {});
  expect(m.needs.map((r) => [r.role, r.line, r.right])).toEqual([["builder-4", "Didn’t start: Codex isn’t signed in", "2 min"], ["b", "Asking: go?", "1 min"]]);
});

test("each agent that didn't come back is under Needs you, first, in place of its own row", () => {
  const gone = (role: string, problem: CutOffAgent["problem"]): CutOffAgent => ({ role, was: "working", then: "carry_on", unsaved: false, problem });
  const cut: CutOffTeam = { team: "shop", cause: "mac_restart", live: 1, agents: [
    gone("reviewer", { text: "long", fresh: true, why: "conversation" }), gone("builder-1", { text: "long", fresh: false, why: "branch" }),
    gone("tester", null), gone("planner", { text: "long", fresh: true, why: "conversation" })] };
  const s = starting([{ role: "builder-1", state: "failed", detail: "it didn't come up" }], { done: true });
  const m = listModel(MAP({ panes: [pane("reviewer", { state: "exited", live: false }), pane("planner"), pane("b", { state: "asking", since_s: 900, fix: Q("Go?") })] }),
    [], [s], {}, AT_1426, [], false, cut);
  expect(m.needs.map((r) => [r.role, r.line])).toEqual([["reviewer", "Its conversation was not found"], ["builder-1", "Its copy is on another branch"],
    ["tester", "Can go back to its conversation"], ["b", "Asking: go?"]]);
  expect(m.done).toEqual([]);
  expect((m.working as Row[]).map((r) => r.role)).toEqual(["planner"]); // it runs: newer than the list of who is missing
});

test("a reviewer at work says whose changes it reads; a held message or a fix still leads", () => {
  const reads = pane("reviewer", { detail: "Bash(git diff)", reading: "tester" });
  const m = model(MAP({ panes: [reads] }), [], [], {});
  expect(m.working[0]).toMatchObject({ line: "Reading `tester`’s changes", tone: "mute", spoken: "reviewer, working, reading tester’s changes" });
  expect(model(MAP({ panes: [{ ...reads, waiting: WAITS }] }), [], [], {}).working[0]).toMatchObject(HELD);
  expect(model(MAP({ panes: [reads] }), [], [], { reviewer: "14:20" }).working[0]).toMatchObject({ line: "Fixed by Assieme at 14:20" });
});

test("a stopped agent of a running team stays under Done, seated; empty sections are left out", () => { // bug 18
  const m = model(MAP({ panes: [pane("a", { state: "exited" }), pane("b"), pane("c", { state: "exited", reachable: false })] }), [], [], {});
  expect(m.working.map((r) => (r as Row).role)).toEqual(["b"]);
  expect(m.needs).toEqual([]);
  expect(m.done).toEqual([expect.objectContaining({ role: "a", line: "Stopped", pose: "exited" })]); // c: an outside agent, not Assieme's to start
});

test("a stopped agent with commits to review keeps its review line", () => { // review of bug 18
  const m = model(MAP({ panes: [pane("a", { state: "exited" })] }), [waitingFor("a", 2)], [], {});
  expect(m.done[0]).toMatchObject({ role: "a", line: "2 changes to review ›", review: 2, pose: "exited" });
});

test("groups nest under Working and Done, with Assieme's work last", () => {
  const groups = [
    { name: "frontend", roles: ["f1", "f2", "f3", "f4"], states: {}, need_you: 0, edges: [] },
    { name: "backend", roles: ["b1", "b2"], states: {}, need_you: 0, edges: [] },
  ];
  const m = model(MAP({
    groups,
    panes: [pane("f1", { state: "stuck" }), pane("f2"), pane("f3"), pane("f4"), pane("b1"), pane("b2", { state: "idle" })],
    done: [fixRow("f1", "checking", "14:22")],
  }), [], [], {});
  const [front, back] = m.working as Group[];
  expect(front).toMatchObject({ name: "frontend", summary: "3 working · 1 being helped", fixing: 1, open: true });
  expect(front.rows).toHaveLength(4);
  expect(back).toMatchObject({ name: "backend", summary: "1 working", open: false });
  expect((m.done[0] as Group)).toMatchObject({ name: "backend", summary: "1 done" });
});

test("the lead's own row comes first in its group", () => { // suggestion §23
  const node = (role: string, parent: string | null) => ({ role, state: "idle" as const, since_s: 0, agent: "claude" as const, parent, group: null });
  const group = (name: string, roles: string[]) => ({ name, roles, states: {}, need_you: 0, edges: [] });
  const m = model(MAP({
    // "builder" is named after its lead; "api" is not, so the one the others report to leads it
    groups: [group("builder", ["builder-1", "builder-2", "builder"]), group("api", ["routes", "chief"])],
    nodes: [node("builder", null), node("builder-1", "builder"), node("builder-2", "builder"), node("chief", null), node("routes", "chief")],
    panes: ["builder-1", "builder-2", "builder", "routes", "chief"].map((r) => pane(r)),
  }), [], [], {});
  expect((m.working as Group[]).map((g) => g.rows.map((r) => r.role))).toEqual([["builder", "builder-1", "builder-2"], ["chief", "routes"]]);
});

test("an unreachable machine keeps every row, with hollow dots", () => {
  const m = model(MAP({ unreachable: { name: "Mac mini" } as never, panes: [pane("a"), pane("b", { state: "asking", fix: Q("Go?") })] }), [], [], {});
  expect(m.stale).toBe(true);
  expect([...m.needs, ...(m.working as Row[])].map((r) => r.dot)).toEqual(["stale", "stale"]);
  expect((m.working as Row[])[0].pose).toBe("idle"); // the data is old: a working musician stops playing
});

test("right after Start, before any agent reports, the team is starting, not stopped", () => {
  const m = model(MAP({ stopped: true, panes: [] }), [], [starting([{ role: "builder", state: "starting" }])], {});
  expect(m).toMatchObject({ stopped: false, starting: true });
  expect(m.working[0]).toMatchObject({ role: "builder", line: "Starting…" });
  expect(model(MAP({ stopped: true, panes: [] }), [], [], {}).stopped).toBe(true);
});

test("Start again after a failed start shows the new start, not the old failure", () => {
  const failed = starting([{ role: "builder", state: "failed", detail: "it didn't come up" }], { done: true });
  const again = starting([{ role: "builder", state: "starting" }]);
  const m = model(MAP({ stopped: true, panes: [] }), [], [failed, again], {});
  expect(m.needs).toEqual([]);
  expect(m.working[0]).toMatchObject({ role: "builder", line: "Starting…" });
});

test("a whole team that didn't start: Not started, why, and no stopped team (Paper, 19 Dec)", () => {
  const cause = { kind: "project_missing" as const, at: new Date(2026, 11, 21, 14, 30).toISOString(), steps: [] };
  const s = starting([{ role: "builder", state: "failed" }, { role: "reviewer", state: "failed" }],
    { done: true, error: "The project folder isn't there.", cause, project: "/Users/me/code/checkout-service" });
  const m = model(MAP({ stopped: true, panes: [] }), [], [s], {});
  expect(m).toMatchObject({ stopped: false, needs: [] });
  expect(m.failed).toMatchObject({ project: "/Users/me/code/checkout-service", cause });
  expect(m.notStarted.map((r) => [r.role, r.line])).toEqual([["builder", "Waiting for the project folder"], ["reviewer", "Waiting for the project folder"]]);
  // an agent that runs means the team did start: its failed agents are under Needs you as before
  expect(model(MAP({ panes: [pane("builder")] }), [], [s], {}).failed).toBeNull();
});

test("needs-you rows are ordered by how long they have waited", () => {
  const m = model(MAP({ panes: [pane("a", { state: "asking", since_s: 60, fix: Q("A?") }), pane("b", { state: "asking", since_s: 900, fix: Q("B?") })] }), [], [], {});
  expect(m.needs.map((r) => r.role)).toEqual(["b", "a"]);
});

test("a start that failed part-way leaves the agents that came up alone", () => {
  const s = starting([{ role: "a", state: "ok" }, { role: "b", state: "needs-you" }], { done: true, error: "boom" });
  const panes = [pane("a")];
  const m = model(MAP({ panes }), [], [s], {});
  expect(m.needs.map((r) => r.role)).toEqual(["b"]);
  expect(m.working.map((r) => (r as Row).role)).toEqual(["a"]);
  expect(failedStart([s], "shop", "a", panes)).toBeNull();
  expect(failedStart([s], "shop", "b", panes)).toEqual({ reason: "boom", at: null });
});

test("one agent's failed start names only that agent, with its own reason", () => {
  const s = starting([{ role: "a", state: "running" }, { role: "b", state: "failed", detail: "It was asking a question before it got its task." }],
    { done: true, error: null, done_at: new Date(2026, 11, 24, 14, 30, 12).getTime() / 1000 });
  const panes = [pane("a")];
  const m = model(MAP({ panes }), [], [s], {});
  expect(m.needs.map((r) => (r as Row).line)).toEqual(["Didn’t start: it was asking a question before it got its task."]);
  expect(failedStart([s], "shop", "a", panes)).toBeNull();
  expect(failedStart([s], "shop", "b", panes)).toEqual({ reason: "It was asking a question before it got its task.", at: "14:30" });
});

test("work waiting with nothing to review needs you, as the brain counts it", () => {
  const m = model(MAP({ panes: [pane("tester", { state: "waiting", since_s: 300 })] }), [], [], {});
  expect(m.needs[0]).toMatchObject({ role: "tester", line: "Has work waiting", tone: "needs", right: "5 min" });
});

test("a stopped team shows no failed start", () => {
  const s = starting([{ role: "b", state: "exited", detail: "it stopped" }], { done: true });
  const m = model(MAP({ stopped: true, panes: [pane("b", { state: "exited" })] }), [], [s], {});
  expect(m.needs).toEqual([]);
});

test("at-limit is not needs-you", () => {
  const m = model(MAP({ panes: [pane("builder-2", { state: "at-limit", detail: "Codex limit · back at 15:00" })] }), [], [], {});
  expect(m.needs).toEqual([]);
});

test("at-limit row note", () => {
  const m = model(MAP({ panes: [pane("builder-1", { state: "working", detail: "Editing retry.py" }),
    pane("builder-2", { state: "at-limit", detail: "Codex limit · back at 15:00" })] }), [], [], {});
  expect(m.working[1]).toMatchObject({ role: "builder-2", dot: "limit", line: "Codex limit · back at 15:00", tone: "limit" });
});

test("limit cleared returns the agent to working", () => {
  const m = model(MAP({ panes: [pane("builder-2", { state: "working", detail: "Editing retry.py" })] }), [], [], {});
  expect(m.working[0]).toMatchObject({ dot: "working", line: "Editing retry.py" });
});

test("an idle agent whose parent still works waits for it; once the parent is done too, it has finished", () => {
  const node = (role: string, parent: string | null) => ({ role, state: "idle" as const, since_s: 0, agent: "claude" as const, parent, group: null });
  const nodes = [node("builder", null), node("reviewer", "builder")];
  const m = model(MAP({ nodes, panes: [pane("builder", { state: "working" }), pane("reviewer", { state: "idle", detail: "" })] }), [], [], {});
  expect((m.working as Row[]).find((r) => r.role === "reviewer")).toMatchObject({ line: "Waiting for builder" });
  expect(m.done).toEqual([]);
  const after = model(MAP({ nodes, panes: [pane("builder", { state: "idle", detail: "" }), pane("reviewer", { state: "idle", detail: "" })] }), [], [], {});
  expect((after.done as Row[]).map((r) => r.line)).toEqual(["Finished", "Finished"]);
});

test("an agent that has not had its brief says so, not that it waits for its parent (bug row 44)", () => {
  const node = (role: string, parent: string | null) => ({ role, state: "idle" as const, since_s: 0, agent: "codex" as const, parent, group: null });
  const nodes = [node("builder", null), node("codex-1", "builder")];
  const m = model(MAP({ nodes, panes: [pane("builder", { state: "working" }), pane("codex-1", { state: "idle", detail: "", briefed: false, brief_coming: true })] }), [], [], {});
  expect((m.working as Row[]).find((r) => r.role === "codex-1")).toMatchObject({ line: "Hasn’t had its brief yet" });
  // nothing will send it: the person is told how
  const none = model(MAP({ nodes, panes: [pane("builder", { state: "working" }), pane("codex-1", { state: "idle", detail: "", briefed: false })] }), [], [], {});
  expect((none.needs as Row[]).find((r) => r.role === "codex-1")).toMatchObject({ line: "Hasn’t had its brief. Restart it to start it with one" });
});

test("a reviewer that has sent its verdict has finished, even while its parent asks", () => {
  const node = (role: string, parent: string | null) => ({ role, state: "idle" as const, since_s: 0, agent: "claude" as const, parent, group: null });
  const nodes = [node("builder", null), node("reviewer", "builder")];
  const edges = [{ from: "reviewer", to: "builder", wakes: 1, empty: 0, noisy: null }];
  const m = model(MAP({ nodes, edges, panes: [pane("builder", { state: "asking" }), pane("reviewer", { state: "idle", detail: "" })] }), [], [], {});
  expect((m.done as Row[]).find((r) => r.role === "reviewer")).toMatchObject({ line: "Finished" });
});

test("Done lists changes to review in finish order, each with its tests and files or what it shares", () => {
  const w = (role: string, at: number, files: string[], tests: ReturnType<typeof waitingFor>["tests"] = null) =>
    ({ ...waitingFor(role, 2), at, files, tests });
  const m = model(MAP({ panes: ["builder-4", "codex-1", "builder-2", "tester"].map((r) => pane(r, { state: "idle" })) }), [
    w("builder-4", 400, ["launch.rs", "a.rs"], { state: "ok", passed: 9, failed: 0, tested: "together" }),
    w("codex-1", 300, ["x", "y", "z", "w"], { state: "bad", passed: 210, failed: 2 }),
    w("builder-2", 200, ["launch.rs"], { state: "ok", passed: 9, failed: 0, tested: "together" }),
    w("tester", 100, ["t1", "t2", "t3"], { state: "ok", passed: 9, failed: 0, tested: "together" }),
  ], [], {});
  expect((m.done as Row[]).map((r) => [r.role, r.line, r.share])).toEqual([
    ["tester", "2 changes to review ›", undefined],
    ["builder-2", "Tests passed", "shares `launch.rs`"],
    ["codex-1", "2 of 212 tests failed", undefined],
    ["builder-4", "Tests passed", "shares `launch.rs`"],
  ]);
  expect((m.done[1] as Row).spoken).toBe("builder-2, done, tests passed, shares launch.rs");
  expect(m.toReview).toBe(4);
  expect(m.order.flatMap((s) => s.roles)).toEqual(["tester", "codex-1", "builder-2", "builder-4"]);
});

test("a change whose tests failed says how many, of all where that is known", () => {
  const line = (failed: number | null, passed: number | null) => (model(MAP({ panes: [pane("t", { state: "idle" })] }),
    [{ ...waitingFor("t", 3), at: 1, files: ["a", "b", "c", "d"], tests: { state: "bad", failed, passed } }], [], {}).done[0] as Row).line;
  expect(line(1, 650)).toBe("1 of 651 tests failed");
  expect(line(2, null)).toBe("2 tests failed · 4 files");
  expect(line(1, null)).toBe("1 test failed · 4 files");
  expect(line(null, null)).toBe("Tests failed · 4 files");
});

test("a result that is no pass of the change as it merges now counts its changes, as one without tests", () => {
  const line = (tests: ReturnType<typeof waitingFor>["tests"], files = ["a"]) => (model(MAP({ panes: [pane("t", { state: "idle" }), pane("u", { state: "idle" })] }),
    [{ ...waitingFor("t", 3), at: 2, files: ["a"], tests }, { ...waitingFor("u", 1), at: 1, files }], [], {}).done as Row[]).find((r) => r.role === "t")!.line;
  const ok = { state: "ok" as const, passed: 9, failed: 0 };
  expect(line({ ...ok, tested: "together" })).toBe("Tests passed");
  for (const tests of [ok, { ...ok, tested: "earlier" as const }, { ...ok, tested: "conflict" as const }, { ...ok, tested: "together" as const, none_ran: true },
    { state: "bad" as const, passed: null, failed: null, unfinished: true, none_failed: true }]) {
    expect(line(tests)).toBe("3 changes");
    expect(line(tests, ["b"])).toBe("3 changes to review ›");
  }
  expect(line({ state: "bad", passed: 9, failed: 1, unfinished: true })).toBe("1 of 10 tests failed");
  expect(line({ state: "bad", passed: null, failed: null, unfinished: true })).toBe("Tests failed");
});

test("a change not tested yet counts its changes", () => {
  const m = model(MAP({ panes: [pane("tester", { state: "idle" })] }), [{ ...waitingFor("tester", 3), at: 1, files: ["a"] }], [], {});
  expect(m.done[0]).toMatchObject({ line: "3 changes to review ›", review: 3 });
});

const WAITS = { notes: [{ from: "builder-1", text: "Tests pass", at: "14:02" }], brief: false };
const HELD = { line: "Message held: your unsent text", tone: "held" };
const flat = (rows: (Row | Group)[]) => rows as Row[];

test("a held message leads the line of a working and of a finished agent, and moves neither", () => {
  const of = (waiting?: typeof WAITS) => model(MAP({ panes: [
    pane("planner", { detail: "Reading", waiting }), pane("builder-1", { detail: "Editing" }),
    pane("tester", { state: "idle", detail: "", waiting }), pane("reviewer", { state: "idle", detail: "" }),
  ] }), [waitingFor("tester", 3)], [], {});
  const [was, now] = [of(), of(WAITS)];
  for (const s of ["working", "done"] as const) expect(flat(now[s]).map((r) => r.role)).toEqual(flat(was[s]).map((r) => r.role));
  expect(flat(now.working)[0]).toMatchObject({ role: "planner", dot: "working", ...HELD });
  expect(flat(now.done)[0]).toMatchObject({ role: "tester", dot: "done", review: 3, ...HELD });
  expect(now.needs).toEqual([]);
  expect(flat(now.working)[0].spoken).toBe("planner, working, message held: your unsent text");
});

test("a held message: a line that needs the person wins, a fix and a shared file give way", () => {
  const asks = model(MAP({ panes: [pane("planner", { state: "asking", since_s: 60, fix: Q("Flag or main?"), waiting: WAITS })] }), [], [], {});
  expect(asks.needs[0]).toMatchObject({ line: "Asking: flag or main?", tone: "needs" });
  const files = (role: string) => ({ ...waitingFor(role, 1), at: 1, files: ["launch.rs"] });
  const m = model(MAP({ panes: [pane("a", { waiting: WAITS }), pane("b", { state: "idle", waiting: WAITS }), pane("c", { state: "idle" })] }),
    [files("b"), files("c")], [], { a: "14:20" });
  expect(flat(m.working)[0]).toMatchObject(HELD);
  expect(flat(m.done).map((r) => [r.role, r.line, r.share])).toEqual([["b", HELD.line, undefined], ["c", "1 change", "shares `launch.rs`"]]);
});

test("a held message keeps an agent that waits for its brief or its parent under Working", () => {
  const node = (role: string, parent: string | null) => ({ role, state: "idle" as const, since_s: 0, agent: "codex" as const, parent, group: null });
  const nodes = [node("builder", null), node("codex-1", "builder"), node("codex-2", "builder")];
  const m = model(MAP({ nodes, panes: [pane("builder"),
    pane("codex-1", { state: "idle", detail: "", briefed: false, brief_coming: true, waiting: { notes: [], brief: true } }),
    pane("codex-2", { state: "idle", detail: "", waiting: WAITS })] }), [], [], {});
  expect(flat(m.working).map((r) => [r.role, r.line])).toEqual([["builder", "Working"], ["codex-1", HELD.line], ["codex-2", HELD.line]]);
});

const TO_START = [{ role: "reviewer", for: { kind: "signin" as const, agent: "codex" as const } }, { role: "tester", for: { kind: "docker" as const } }];

test("an agent that waits for a sign-in or Docker has a row that says what it waits for", () => {
  const m = model(MAP({ panes: [pane("builder")], waiting: TO_START }), [], [], {});
  expect((m.working as Row[]).map((r) => [r.role, r.line, r.pose])).toEqual([
    ["builder", "Working", "working"],
    ["reviewer", "Starts once Codex is signed in", "idle"],
    ["tester", "Starts once Docker is running and its container is built", "idle"],
  ]);
});

test("a waiting agent isn't listed as starting, twice, or in a stopped team", () => {
  const roles = [{ role: "builder", state: "starting" }, { role: "reviewer", state: "waiting" }];
  const m = model(MAP({ waiting: [TO_START[0]] }), [], [starting(roles)], {});
  expect((m.working as Row[]).map((r) => [r.role, r.line])).toEqual([["builder", "Starting…"], ["reviewer", "Starts once Codex is signed in"]]);
  expect(model(MAP({ panes: [pane("reviewer")], waiting: [TO_START[0]] }), [], [], {}).working).toHaveLength(1);
  expect(model(MAP({ stopped: true, waiting: TO_START }), [], [], {}).working).toEqual([]);
});

test("a fix that asks first needs you, also while the agent works or rests", () => {
  const fix = { id: "f", text: "dev: `git push` refused 2 times", buttons: [] };
  const m = model(MAP({ panes: [pane("dev", { fix, asks_fix: true }), pane("lead", { fix })] }), [], [], {});
  expect(m.needs.map((r) => [r.role, r.line])).toEqual([["dev", "dev: git push refused 2 times"]]);
});

test("a finished team's list says who found and who confirmed the open findings", () => {
  const map = MAP({ panes: [pane("builder", { state: "idle" }), pane("reviewer", { state: "idle" })] });
  const found = [...FOUR, finding({ id: 9, state: "ignored" })];
  const wide = listModel(map, [], [], {}, AT_1426, found);
  expect(wide.done.map((r) => !isGroup(r) && r.line)).toEqual(["4 findings ›", "Confirmed 3 findings ›"]);
  expect(teamFinished(wide)).toBe(true);
  const narrow = listModel(map, [], [], {}, AT_1426, found, true);
  expect(narrow.done.map((r) => !isGroup(r) && r.line)).toEqual(["4 findings ›", "Confirmed 3 ›"]);
});

test("an agent with changes to review keeps that line", () => {
  const map = MAP({ panes: [pane("builder", { state: "idle" })] });
  const m = listModel(map, [waitingFor("builder", 3)], [], {}, AT_1426, FOUR);
  expect(m.done.map((r) => !isGroup(r) && r.line)).toEqual(["3 changes to review ›"]);
});

test("a team is finished once one agent has finished and none works, needs you, starts or waits", () => {
  const of = (...panes: ReturnType<typeof pane>[]) => teamFinished(model(MAP({ panes }), [], [], {}));
  expect(of(pane("builder", { state: "idle" }))).toBe(true);
  expect(of(pane("builder", { state: "idle" }), pane("reviewer"))).toBe(false);
  expect(of(pane("builder", { state: "idle" }), pane("reviewer", { state: "asking" }))).toBe(false);
  expect(of(pane("builder", { state: "idle" }), pane("reviewer", { state: "at-limit" }))).toBe(false);
  expect(of(pane("builder", { state: "exited" }))).toBe(false); // stopped, not finished
});
