import { expect, test } from "vitest";
import type { Handover, Pane, Span, TeamMap, Timeline } from "./bridge";
import { MAP, fixRow, pane } from "./test/fixtures/window";
import { barText, details, fixNotes, flowLayout, flowModel, gaps, helpedLine, noteLayout, scoreModel, ticks, when, type Range } from "./teamView";

const DAY = "2026-12-23";
const t = (hm: string, day = DAY) => new Date(`${day}T${hm}:00`).getTime();
const iso = (hm: string, day = DAY) => new Date(t(hm, day)).toISOString();
const busy = (from: string, to: string | null): Span => ({ from: iso(from), to: to && iso(to), state: "busy" });
const waits = (from: string): Span => ({ from: iso(from), to: null, state: "waiting" });
const gave = (from: string, to: string, at: string): Handover => ({ from, to, at: iso(at) });
const line = (spans: Record<string, Span[]>, handovers: Handover[] = []): Timeline =>
  ({ roles: Object.entries(spans).map(([role, s]) => ({ role, spans: s, step: 1 })), handovers });
const fix = (agent: string, outcome: "checking" | "fixed" | "still_stuck", at: string, over = {}) => fixRow(agent, outcome, at, { day: DAY, ...over });
const idle = (role: string, over: Partial<Pane> = {}) => pane(role, { state: "idle", ...over });
const score = (map: Partial<TeamMap>, timeline: Timeline, over: { now?: number; finished?: boolean; range?: Range } = {}) =>
  scoreModel({ map: MAP(map), timeline, now: t("14:32"), finished: false, range: "4h", ...over });

// ---- times

test("a time today is the clock; before today it names the day", () => {
  const now = t("14:32");
  expect(when(t("14:20"), now)).toBe("14:20");
  expect(when(t("23:40", "2026-12-22"), now)).toBe("yesterday at 23:40");
  expect(when(t("23:40", "2026-12-21"), now)).toBe("21 Dec, 23:40");
  expect(when(t("23:59", "2026-12-31"), t("00:01", "2027-01-01"))).toBe("yesterday at 23:59");
});

// ---- the axis

test("a team over 4 hours opens on the last 4, and can show the whole day", () => {
  const map = { panes: [pane("a")], started_ms: t("08:00") };
  const line1 = line({ a: [busy("08:00", null)] });
  const short = score(map, line1);
  expect([short.from, short.to, short.canWiden]).toEqual([t("10:32"), t("14:32"), true]);
  const day = score(map, line1, { range: "day" });
  expect([day.from, day.to, day.canWiden]).toEqual([t("08:00"), t("14:32"), true]);
  expect(score(map, line1, { range: "hour" }).from).toBe(t("13:32"));
});

test("under 4 hours the axis starts at the team's start", () => {
  const m = score({ panes: [pane("a")], started_ms: t("11:20") }, line({ a: [busy("11:44", null)] }));
  expect([m.from, m.canWiden]).toEqual([t("11:20"), false]);
  // a team with no start on record: its first bar
  expect(score({ panes: [pane("a")] }, line({ a: [busy("11:44", null)] })).from).toBe(t("11:44"));
});

test("a finished team's axis ends when its last agent finished", () => {
  const m = score({ panes: [idle("builder"), idle("reviewer")], started_ms: t("10:10") },
    line({ builder: [busy("10:10", "10:24")], reviewer: [busy("10:24", "10:31")] }), { finished: true });
  expect([m.from, m.to]).toEqual([t("10:10"), t("10:31")]);
});

test("after midnight a span that began yesterday starts at the axis' left edge", () => {
  const night = { panes: [pane("a"), pane("b", { state: "asking", since_s: 90 * 60 })], started_ms: t("22:00", "2026-12-22") };
  const m = scoreModel({ map: MAP(night), finished: false, range: "4h", now: t("01:00"), timeline: line({
    a: [{ from: iso("23:40", "2026-12-22"), to: null, state: "busy" }], b: [{ from: iso("23:30", "2026-12-22"), to: null, state: "waiting" }],
  }) });
  expect(m.from).toBe(t("00:00"));
  expect(m.rows[0].bars).toEqual([{ from: t("00:00"), to: t("01:00"), kind: "working", began: null }]);
  expect(m.rows[0].state.words).toBe("Working since yesterday at 23:40");
  expect(m.rows[1].bars).toEqual([{ from: t("00:00"), to: t("01:00"), kind: "waiting", began: null }]);
});

test("a bar cut at midnight doesn't claim that the work began then", () => {
  const m = score({ panes: [pane("a")], started_ms: t("22:00", "2026-12-22") }, line({ a: [busy("00:00", null)] }), { now: t("01:00") });
  expect(m.rows[0].state.words).toBe("Working");
});

test("an agent that finished yesterday says so", () => {
  const m = score({ panes: [pane("a"), idle("b", { since_s: 80 * 60 })], started_ms: t("22:00", "2026-12-22") }, line({ a: [busy("00:00", null)], b: [] }), { now: t("01:00") });
  expect(m.rows[1].state).toEqual({ mark: "done", words: "Finished yesterday at 23:40" });
});

test("hour marks are round times, never more than fit", () => {
  const at = (from: string, to: string, most: number) => ticks(t(from), t(to), most).map((x) => new Date(x).toTimeString().slice(0, 5));
  expect(at("11:20", "14:32", 4)).toEqual(["12:00", "13:00", "14:00"]);
  expect(at("14:10", "14:31", 4)).toEqual(["14:20", "14:30"]);
  expect(at("00:00", "23:00", 4)).toEqual(["06:00", "12:00", "18:00"]);
  expect(at("13:32", "14:32", 2)).toEqual(["14:00", "14:30"]);
  expect(ticks(t("14:32"), t("14:32"), 4)).toEqual([]);
});

// ---- what each agent did

test("each state in the frame's words", () => {
  const m = score({
    panes: [pane("planner", { state: "asking", since_s: 720 }), pane("builder-1"), idle("builder-2"), pane("builder-3", { state: "stuck", since_s: 1140 })],
    done: [fix("builder-3", "checking", "14:22")], started_ms: t("11:20"),
  }, line({ planner: [busy("11:35", "14:20"), waits("14:20")], "builder-1": [busy("11:39", "12:58"), busy("13:06", null)],
    "builder-2": [busy("11:39", "14:20")], "builder-3": [busy("11:39", "14:30"), waits("14:13")] }));
  expect(m.rows.map((r) => [r.role, r.state.mark, r.state.words])).toEqual([
    ["planner", "needs", "Waiting for you, 12 min"], ["builder-1", null, "Working since 13:06"],
    ["builder-2", "done", "Finished at 14:20"], ["builder-3", "checking", "Assieme is helping it"],
  ]);
});

test("an agent that waits for its turn says what it waits to run", () => {
  const p = pane("builder-1", { detail: "Waits to run the full tests", queued: { what: "test", label: "pytest", at: "14:40", behind: null } });
  const m = score({ panes: [p], started_ms: t("11:20") }, line({ "builder-1": [busy("11:39", null)] }));
  expect([m.rows[0].state.mark, m.rows[0].state.words]).toEqual([null, "Waits to run the full tests"]);
});

test("an agent that needs you without a question says how long it made no progress", () => {
  const m = score({ panes: [pane("a", { state: "stuck", since_s: 720 })] }, line({ a: [busy("13:00", "14:32"), waits("14:20")] }));
  expect(m.rows[0].state).toEqual({ mark: "needs", words: "No progress for 12 min" });
  expect(m.rows[0].spoken).toBe("a, needs you, no progress for 12 min");
  expect(m.rows[0].bars).toEqual([{ from: t("13:00"), to: t("14:20"), kind: "working", began: t("13:00") }, { from: t("14:20"), to: t("14:32"), kind: "no_progress", began: t("14:20") }]);
});

test("an agent paused after a fix, or at its daily limit, waits for you", () => {
  const paused = { id: "f", text: "Paused", buttons: [], budget: "b" };
  const m = score({ panes: [idle("a", { paused_by_fix: true, since_s: 300 }), idle("b", { fix: paused, since_s: 20 }),
    idle("c", { fix: { ...paused, budget: "c", kept: true } }), idle("d", { fix: { ...paused, budget: "*" } })] }, line({ a: [busy("13:00", "14:00")], b: [], c: [busy("13:00", "14:00")] }));
  expect(m.rows.map((r) => [r.state.mark, r.state.words])).toEqual([["needs", "Waiting for you, 5 min"], ["needs", "Waiting for you"],
    ["note", "Paused until midnight"], ["note", "Paused until midnight"]]);
});

test("agents that never worked, wait for another agent, or stopped are not called finished", () => {
  const m = score({
    panes: [pane("planner"), idle("reviewer", { since_s: 60 }), idle("scout", { since_s: 60 }), pane("tester", { state: "exited" }), pane("docs", { state: "at-limit", detail: "" })],
    nodes: [{ role: "reviewer", state: "idle", since_s: 60, agent: "claude", parent: "planner", group: null }],
  }, line({ planner: [busy("13:00", null)], tester: [busy("13:00", "13:10")] }));
  expect(m.rows.map((r) => [r.state.mark, r.state.words])).toEqual([
    [null, "Working since 13:00"], [null, "Waiting for planner"], [null, "No activity recorded"], [null, "Stopped"], ["note", "Waiting for a limit"]]);
});

test("an agent that worked and waits for its parent again is not called finished, until it has reported", () => {
  const at = (reported: number) => score({
    panes: [pane("planner"), idle("reviewer", { since_s: 60 })],
    nodes: [{ role: "reviewer", state: "idle", since_s: 60, agent: "claude", parent: "planner", group: null }],
    edges: [{ from: "reviewer", to: "planner", wakes: reported }] as TeamMap["edges"],
  }, line({ planner: [busy("13:00", null)], reviewer: [busy("13:00", "13:20")] })).rows[1].state.words;
  expect([at(0), at(1)]).toEqual(["Waiting for planner", "Finished at 13:20"]);
});

test("no progress: a stuck agent now, and an earlier fix with its minutes, ending when Assieme helped", () => {
  const m = score({ panes: [pane("a"), pane("b", { state: "stuck", since_s: 1140 })], started_ms: t("12:00"),
    done: [fix("a", "fixed", "13:30"), fix("b", "checking", "14:22")] },
    line({ a: [busy("12:00", null)], b: [busy("12:00", "14:30"), waits("14:13")] }));
  expect(m.rows[0].bars).toMatchObject([
    { from: t("12:00"), to: t("13:21"), kind: "working" }, { from: t("13:21"), to: t("13:30"), kind: "no_progress" }, { from: t("13:30"), to: t("14:32"), kind: "working" }]);
  expect(m.rows[1].bars).toMatchObject([
    { from: t("12:00"), to: t("14:13"), kind: "working" }, { from: t("14:13"), to: t("14:22"), kind: "no_progress" }, { from: t("14:22"), to: t("14:30"), kind: "working" }]);
  expect(m.helps).toMatchObject([{ role: "a", at: t("13:30") }, { role: "b", at: t("14:22") }]);
});

test("help is Assieme's own fix on an agent of this run: no setup step, no click of yours, no failed send, no earlier run", () => {
  const m = score({ panes: [pane("a")], started_ms: t("12:00"), done: [
    fix("a", "fixed", "13:41", { action: "quiet", measured: null }), fix("a", "still_stuck", "13:00", { action: "tell" }),
    fix("a", "fixed", "12:30", { by: "you" }), fix("a", "fixed", "12:31", { ok: false }), fix("a", "fixed", "12:32", { action: "start_rules" }),
    fix("gone", "fixed", "12:33"), fix("a", "fixed", "", {}), fix("a", "fixed", "09:00", { day: "2026-12-22" }),
  ] }, line({ a: [busy("12:00", null)] }));
  expect(m.helps.map((h) => h.at)).toEqual([t("13:00"), t("13:41")]);
  // a warning isn't a stretch of no progress
  expect(m.rows[0].bars).toEqual([{ from: t("12:00"), to: t("14:32"), kind: "working", began: t("12:00") }]);
});

test("the spoken sentence says the state and who got its work", () => {
  const m = score({ panes: [pane("planner"), idle("builder-2"), idle("tester"), pane("reviewer")] },
    line({ planner: [busy("11:35", null)], "builder-2": [busy("11:39", "14:20")], tester: [busy("12:18", "14:09")], reviewer: [busy("13:34", null)] },
      [gave("planner", "builder-2", "11:39"), gave("builder-2", "tester", "12:18"), gave("builder-2", "reviewer", "13:34"), gave("builder-2", "tester", "13:50")]));
  expect(m.rows[1].spoken).toBe("builder-2, finished at 14:20, handed work to tester and reviewer");
  expect(m.rows[1].received).toEqual([{ from: "planner", at: t("11:39") }]);
});

test("every mark on a row has words for a screen reader", () => {
  const m = score({ panes: [pane("planner"), pane("b", { state: "asking", since_s: 720 })], started_ms: t("12:00"), done: [fix("b", "fixed", "13:30")] },
    line({ planner: [busy("12:00", null)], b: [busy("12:00", "13:00"), busy("13:15", "14:20"), waits("14:20")] }, [gave("planner", "b", "12:00")]));
  expect(details(m.rows[1], m)).toBe("Working 12:00 to 13:00. No activity recorded 13:00 to 13:15. Working 13:15 to 13:21. No progress 13:21 to 13:30. "
    + "Working 13:30 to 14:20. Waiting for you 14:20 to now. Work received from planner at 12:00. Assieme helped at 13:30.");
});

test("a gap is any stretch without a bar, up to where a finished agent's line ends", () => {
  const m = score({ panes: [pane("a"), idle("b")], started_ms: t("12:00") }, line({ a: [busy("12:00", "13:00"), busy("13:30", null)], b: [busy("12:20", "13:00")] }));
  expect(gaps(m.rows[0], m)).toEqual([{ from: t("13:00"), to: t("13:30") }]);
  expect(gaps(m.rows[1], m)).toEqual([{ from: t("12:00"), to: t("12:20") }]);
});

test("a bar says since when it goes on, or from when to when it was", () => {
  const bar = (kind: "working" | "waiting" | "no_progress", began: string | null, to: string) => barText({ kind, from: t("13:00"), to: t(to), began: began === null ? null : t(began) }, { to: t("14:32") }, true);
  expect([bar("working", "13:06", "14:32"), bar("waiting", "14:20", "14:32"), bar("no_progress", "14:12", "14:32")]).toEqual(["Working since 13:06", "Waiting for you since 14:20", "No progress since 14:12"]);
  expect([bar("working", "13:46", "14:20"), bar("waiting", "14:12", "14:20"), bar("no_progress", "14:12", "14:22")]).toEqual(["Worked from 13:46 to 14:20", "Waited for you from 14:12 to 14:20", "No progress from 14:12 to 14:22"]);
  expect([bar("working", null, "14:32"), bar("waiting", null, "14:32"), bar("no_progress", null, "14:32")]).toEqual(["Working", "Waiting for you", "No progress"]);
  expect([bar("working", null, "09:10"), bar("waiting", null, "09:10"), bar("no_progress", null, "09:10")]).toEqual(["Worked until 09:10", "Waited for you until 09:10", "No progress until 09:10"]);
  // a finished team's axis ends with its last bar
  expect(barText({ kind: "working", from: t("13:00"), to: t("14:32"), began: t("13:00") }, { to: t("14:32") }, false)).toBe("Worked from 13:00 to 14:32");
});

test("a bar that starts before the 4 hours shown says its real start", () => {
  const m = score({ panes: [pane("a")], started_ms: t("08:00") }, line({ a: [busy("08:05", null)] }));
  expect(m.rows[0].bars[0].from).toBe(t("10:32"));
  expect(barText(m.rows[0].bars[0], m, true)).toBe("Working since 08:05");
});

// ---- large teams

const team = (n: number) => ({
  panes: Array.from({ length: n }, (_, i) => i === n - 1 ? pane(`a${i}`, { state: "asking", since_s: 720 }) : i % 2 ? idle(`a${i}`) : pane(`a${i}`)),
  timeline: line(Object.fromEntries(Array.from({ length: n }, (_, i) => [`a${i}`, i % 2 && i < n - 1 ? [busy("13:00", `14:0${i}`)] : [busy("13:00", null)]]))),
});

test("nine agents: those that need you come first and the finished fold", () => {
  const { panes, timeline } = team(9);
  const m = score({ panes }, timeline);
  expect(m.rows.map((r) => r.role)).toEqual(["a8", "a0", "a2", "a4", "a6"]);
  expect(m.folded.map((r) => r.role)).toEqual(["a1", "a3", "a5", "a7"]);
});

test("eight agents keep the team's order and none folds", () => {
  const { panes, timeline } = team(8);
  const m = score({ panes }, timeline);
  expect(m.rows.map((r) => r.role)).toEqual(panes.map((p) => p.role));
  expect(m.folded).toEqual([]);
});

test("a large team in which every agent finished shows them, not one folded row", () => {
  const panes = Array.from({ length: 9 }, (_, i) => idle(`a${i}`));
  const m = score({ panes }, line(Object.fromEntries(panes.map((p) => [p.role, [busy("13:00", "13:30")]]))), { finished: true });
  expect([m.rows.length, m.folded.length]).toEqual([9, 0]);
});

// ---- data that isn't as it should be

test("times that are missing, unreadable, reversed, unsorted or in the future never break the axis", () => {
  const bad = line({ a: [busy("14:00", "14:10"), busy("13:00", "12:00"), busy("12:30", "12:40"), { from: "", to: null, state: "busy" },
    { from: iso("14:20"), to: "?", state: "busy" }, busy("15:00", "16:00")], b: [] }, [gave("b", "a", "14:00"), gave("b", "a", "12:30"), { from: "b", to: "a", at: "" }, gave("x", "a", "13:00")]);
  const m = score({ panes: [idle("a"), idle("b")], started_ms: t("12:00") }, bad);
  expect(m.rows[0].bars.map((x) => [x.from, x.to])).toEqual([[t("12:30"), t("12:40")], [t("13:00"), t("13:00")], [t("14:00"), t("14:10")], [t("14:20"), t("14:20")]]);
  expect(m.rows[0].received).toEqual([{ from: "b", at: t("12:30") }, { from: "b", at: t("14:00") }]);
  expect(m.rows[0].state.words).toBe("Finished at 14:20");
});

test("no activity and no agents give an empty view, not an error", () => {
  const m = score({ panes: [idle("a", { since_s: null })] }, line({}));
  expect(m.rows[0].bars).toEqual([]);
  expect(m.from).toBeLessThan(m.to);
  expect(score({}, line({})).rows).toEqual([]);
  expect(score({ panes: [idle("a")] }, line({}), { finished: true }).to).toBe(t("14:32"));
});

// ---- Flow

const steps = (o: Record<string, number>, handovers: Handover[]): Timeline =>
  ({ roles: Object.entries(o).map(([role, step]) => ({ role, spans: [busy("08:00", null)], step })), handovers });
const flow = (map: Partial<TeamMap>, timeline: Timeline, now = t("17:00")) => flowModel({ map: MAP(map), timeline, now });
const works = (m: ReturnType<typeof flow>) => Object.fromEntries(m.steps.flatMap((s) => s.agents.map((a) => [a.role, a.work])));

const FRAME6 = {
  panes: [pane("planner", { state: "asking", since_s: 720 }), pane("builder-1"), idle("builder-2"), pane("builder-3", { state: "stuck", since_s: 1140 }), idle("builder-4"),
    idle("builder-5"), idle("docs"), pane("tester-1"), idle("tester-2"), pane("reviewer")],
  done: [fix("builder-3", "checking", "16:50")],
  edges: [{ from: "reviewer", to: "planner", wakes: 9, empty: 8, noisy: { per_hour: 9 } }],
};
const FRAME6_LINE = steps({ planner: 1, "builder-1": 2, "builder-2": 2, "builder-3": 2, "builder-4": 2, "builder-5": 2, docs: 2, "tester-1": 3, "tester-2": 3, reviewer: 4 }, [
  ...["builder-1", "builder-2", "builder-3", "builder-4", "builder-5", "docs"].map((r) => gave("planner", r, "08:20")),
  gave("builder-1", "reviewer", "10:00"), gave("reviewer", "builder-1", "11:00"), gave("builder-1", "reviewer", "14:30"), gave("reviewer", "builder-1", "15:00"),
  gave("builder-2", "tester-1", "13:20"), gave("builder-2", "reviewer", "15:40"), gave("builder-4", "tester-1", "16:10"), gave("builder-5", "tester-2", "12:45"),
  gave("docs", "reviewer", "11:30"), gave("tester-2", "reviewer", "14:00"),
]);

test("Flow: each line of the frame from the handovers that lead to it", () => {
  const m = flow(FRAME6, FRAME6_LINE);
  expect(works(m)).toEqual({
    planner: "Gave work to 6 agents, 08:20",
    "builder-1": "Back and forth with reviewer, 4 times, last at 15:00",
    "builder-2": "To tester-1, 13:20 · To reviewer, 15:40",
    "builder-3": "Same test failed 4 times",
    "builder-4": "To tester-1, 16:10",
    "builder-5": "To tester-2, 12:45",
    docs: "To reviewer, 11:30",
    "tester-1": "Has work from builder-2 and builder-4",
    "tester-2": "To reviewer, 14:00",
    reviewer: "Has work from 4 agents · Routine messages held",
  });
  expect(m.steps.map((s) => [s.step, s.agents.length])).toEqual([[1, 1], [2, 6], [3, 2], [4, 1]]);
  expect(m.steps[0].agents[0].state).toEqual({ mark: "needs", words: "Waiting for you, 12 min" });
});

test("four handovers between two agents are one line with a count, on the agent with the lower step", () => {
  const m = flow(FRAME6, FRAME6_LINE);
  expect(m.lines.filter((l) => l.b === "reviewer")).toContainEqual({ a: "builder-1", b: "reviewer", count: 4, at: t("15:00"), both: true });
  expect(m.lines.filter((l) => l.a === "reviewer")).toEqual([]);
  expect(m.lines).toContainEqual({ a: "builder-2", b: "tester-1", count: 1, at: t("13:20"), both: false });
  // the same whichever of the two spoke first or stands first in the team
  const two = flow({ panes: [pane("a"), pane("b")] }, steps({ b: 1, a: 2 }, [gave("a", "b", "09:10"), gave("b", "a", "09:00")]));
  expect(two.lines).toEqual([{ a: "b", b: "a", count: 2, at: t("09:10"), both: true }]);
  expect(works(two)).toEqual({ b: "Back and forth with a, 2 times, last at 09:10", a: "Has work from b" });
});

test("two agents in one step that hand work back and forth: the first of the team has the line", () => {
  const m = flow({ panes: [pane("a"), pane("b")] }, steps({ a: 1, b: 1 }, [gave("b", "a", "09:00"), gave("a", "b", "09:10")]));
  expect(works(m)).toEqual({ a: "Back and forth with b, 2 times, last at 09:10", b: "Has work from a" });
});

test("work given twice to one agent has its latest time; to three agents the first time", () => {
  const m = flow({ panes: [pane("a"), pane("b")] }, steps({ a: 1, b: 2 }, [gave("a", "b", "10:00"), gave("a", "b", "09:00")]));
  expect(works(m)).toEqual({ a: "To b, 10:00", b: "Has work from a" });
  const three = flow({ panes: ["a", "b", "c", "d"].map((r) => pane(r)) }, steps({ a: 1, b: 2, c: 2, d: 2 }, [gave("a", "b", "12:00"), gave("a", "c", "09:00"), gave("a", "d", "10:00")]));
  expect(works(three).a).toBe("Gave work to 3 agents, 09:00");
});

test("the cause of no progress without a fix under way is the pane's own reason", () => {
  const m = flow({ panes: [pane("a", { state: "stuck", since_s: 700, why: "`cargo test` runs with no output since 14:20." }), pane("b", { state: "stuck", detail: "" })] }, steps({ a: 1, b: 1 }, []));
  expect(works(m)).toEqual({ a: "`cargo test` runs with no output since 14:20.", b: "" });
});

test("Flow: an agent the timeline doesn't know is in step 1, one the team no longer has is left out", () => {
  const m = flow({ panes: [pane("a"), pane("new")] }, steps({ a: 2, gone: 1 }, [gave("gone", "a", "09:00"), { from: "a", to: "new", at: "later" }]));
  expect(m.steps.map((s) => [s.step, s.agents.map((a) => a.role)])).toEqual([[1, ["new"]], [2, ["a"]]]);
  expect(m.lines).toEqual([]);
});

test("Flow: a screen reader hears each handover that a line shows", () => {
  const all = flow(FRAME6, FRAME6_LINE).steps.flatMap((s) => s.agents);
  expect(all[2].spoken).toBe("builder-2, finished at 17:00, handed work to tester-1 and reviewer");
  expect(all[2].said).toBe("To tester-1, 13:20 · To reviewer, 15:40. Work received from planner at 08:20.");
  expect(all[0].said).toBe("Gave work to 6 agents, 08:20.");
});

test("the map: a column for each step, straight lines where the way is free, and no line across a card", () => {
  const m = flow({ panes: ["planner", "builder-1", "builder-2", "builder-3", "tester", "reviewer"].map((r) => pane(r)) },
    steps({ planner: 1, "builder-1": 2, "builder-2": 2, "builder-3": 2, tester: 3, reviewer: 4 }, [
      gave("planner", "builder-1", "11:39"), gave("planner", "builder-2", "11:39"), gave("planner", "builder-3", "11:39"), gave("builder-1", "reviewer", "12:02"),
      gave("builder-2", "tester", "12:18"), gave("builder-2", "reviewer", "13:34"), gave("tester", "reviewer", "14:09")]));
  const map = flowLayout(m, 892, t("17:00"))!;
  const y = (r: string) => map.cards.find((c) => c.role === r)!.y;
  expect([y("builder-1"), y("builder-2"), y("builder-3")]).toEqual([4, 84, 164]);
  expect([y("planner"), y("tester"), y("reviewer")]).toEqual([84, 84, 84]);
  for (const l of map.lines) for (let i = 1; i < l.points.length; i++) {
    const [[x1, y1], [x2, y2]] = [l.points[i - 1], l.points[i]];
    expect(x1 === x2 || y1 === y2).toBe(true); // only level and upright
    const hit = map.cards.filter((c) => Math.max(x1, x2) > c.x + 1 && Math.min(x1, x2) < c.x + c.w - 1 && Math.max(y1, y2) > c.y + 1 && Math.min(y1, y2) < c.y + 51);
    expect([l.a, l.b, hit.map((c) => c.role)]).toEqual([l.a, l.b, []]);
  }
  // the three lines from the planner say their one time once
  expect(map.lines.filter((l) => l.a === "planner" && l.label).length).toBe(1);
});

test("the map: work given at two different times has both times", () => {
  const m = flow({ panes: ["a", "b", "c"].map((r) => pane(r)) }, steps({ a: 1, b: 2, c: 2 }, [gave("a", "b", "09:00"), gave("a", "c", "09:10")]));
  expect(flowLayout(m, 892, t("17:00"))!.lines.map((l) => l.label?.above)).toEqual(["09:00", "09:10"]);
});

test("the map needs room between its columns, or the view is a list", () => {
  const m = flow(FRAME6, FRAME6_LINE);
  expect(flowLayout(m, 1200, t("17:00"))).toBeNull(); // ten agents
  const two = flow({ panes: [pane("a"), pane("b")] }, steps({ a: 1, b: 2 }, [gave("a", "b", "09:00")]));
  expect(flowLayout(two, 600, t("17:00"))).not.toBeNull();
  expect(flowLayout(two, 300, t("17:00"))).toBeNull();
});

// ---- Assieme's notes

test("a line goes straight down, or bends into its note", () => {
  expect(noteLayout([295, 408, 527], 748)).toEqual([
    { left: 0, width: 236, path: "M295 5V18Q295 22 291 22H232Q228 22 228 26V32" },
    { left: 256, width: 236, path: "M408 5V32" },
    { left: 512, width: 236, path: "M527 5V32" }]);
});
test("right bends mirror left ones", () =>
  expect(noteLayout([20, 100, 527], 748)[1].path).toBe("M100 5V18Q100 22 104 22H260Q264 22 264 26V32"));
test("two bends that overlap use two lanes, the outer one above", () => {
  const [a, b, c] = noteLayout([500, 510, 520], 748).map((p) => p.path);
  expect(a).toBe("M500 5V8Q500 12 496 12H232Q228 12 228 16V32");
  expect(b).toBe("M510 5V18Q510 22 506 22H488Q484 22 484 26V32");
  expect(c).toBe("M520 5V32");
});
test("one note stands under its dot, two share the width", () => {
  expect(noteLayout([100], 748)[0]).toMatchObject({ left: 0, width: 236 });
  expect(noteLayout([200], 748)[0].left).toBe(0);     // stays left while its dot is within the note
  expect(noteLayout([400], 748)[0].left).toBe(282);   // else centred under the dot, kept inside the area
  expect(noteLayout([100, 500], 748).map((p) => [p.left, p.width])).toEqual([[0, 364], [384, 364]]);
});
test("a fix before the range has a note without a line", () =>
  expect(noteLayout([null, 408, 527], 748)[0].path).toBeNull());

test("Assieme's line: how often it helped today, else how many agents it watches; a finished team without help has none", () => {
  const says = (done: TeamMap["done"], over: { now?: number; finished?: boolean; starting?: string[]; panes?: Pane[] } = {}) =>
    helpedLine(MAP({ panes: over.panes ?? [pane("a"), pane("b")], done, started_ms: t("20:00", "2026-12-22") }), over.now ?? t("14:32"), over.finished ?? false, over.starting);
  const three = [fix("a", "fixed", "14:20"), fix("b", "checking", "14:10"), fix("a", "fixed", "13:00")];
  expect(says(three)).toBe("Assieme helped 3 times today");
  expect(says(three.slice(0, 1))).toBe("Assieme helped once today");
  expect(says(three, { finished: true })).toBe("Assieme helped 3 times today");
  expect(says([])).toBe("Assieme is watching 2 agents");
  expect(says([], { panes: [pane("a"), pane("b", { state: "exited" })], starting: ["b"] })).toBe("Assieme is watching 2 agents");
  expect(says([], { finished: true })).toBeNull();
  // after midnight a fix of the evening before no longer counts
  expect(says([fix("a", "fixed", "23:50", { day: "2026-12-22" })], { now: t("00:20") })).toBe("Assieme is watching 2 agents");
});

const noted = (...done: TeamMap["done"]) => fixNotes(MAP({ panes: [pane("tester"), pane("reviewer"), pane("planner")], done }), t("14:32"));
const measured = (over: object) => ({ minutes: null, what: "", tokens: null, ...over });

test("a note says why and what: full memory, with its share when it is known", () => {
  const full = (over: object) => noted(fix("tester", "fixed", "13:02", { action: "compact", measured: measured(over) }))[0];
  expect(full({ memory_pct: 88 })).toMatchObject({ kind: "fix", role: "tester", at: t("13:02"), result: "fixed",
    text: "Its memory was 88% full, so it was freed before its next task" });
  expect(full({}).text).toBe("Its memory was full, so it was freed before its next task");
});

test("a note says why and what: no progress, and a hint before a step", () => {
  expect(noted(fix("tester", "checking", "14:22", { measured: measured({ minutes: 10 }) }))[0]).toMatchObject({
    text: "It made no progress for 10 min, so it was asked to try another way", result: "checking", until: "14:32" });
  const stuck = (state: Pane["state"]) => fixNotes(MAP({ panes: [pane("tester", { state })], done: [fix("tester", "still_stuck", "14:22")] }), t("14:32"))[0].result;
  expect([stuck("stuck"), stuck("working")]).toEqual(["stuck", null]); // it has gone on since
  expect(noted(fixRow("tester", null, "14:22", { day: DAY, measured: null }))[0]).toMatchObject({ text: "Assieme gave it a hint before its next step", result: null });
});

test("a note says why and what: the warning's own reason", () => {
  expect(noted(fix("tester", "fixed", "14:05", { action: "tell", measured: measured({}), reason: "It reads `big.log` again and again" }))[0].text)
    .toBe("It reads `big.log` again and again");
});

test("a note says why and what: a held message, before and after it is delivered, belongs to its sender", () => {
  const held = (held_until: string | null, waiting?: boolean) => noted(fixRow("reviewer to planner", null, "13:41", { day: DAY, action: "quiet", from: "reviewer", held_for: "planner", held_until, waiting, measured: null,
    title: "Held reviewer's routine notes until planner was free" }))[0];
  expect(held(null, false).text).toBe("Held reviewer's routine notes until planner was free"); // none waits
  expect(held("13:58", false).text).toContain("it was held until 13:58");
  expect(held(null)).toMatchObject({ role: "reviewer", result: "fixed", text: "Its message to `planner` had no new work, so it is held until `planner` is working" });
  expect(held("13:58")).toMatchObject({ role: "reviewer", result: "fixed", text: "Its message to `planner` had no new work, so it was held until 13:58" });
});

test("the notes are today's, oldest to newest, also within one minute", () => {
  const found = noted(fix("planner", "fixed", "13:30"), fix("tester", "fixed", "13:30"), fix("reviewer", "fixed", "09:10"), fix("tester", "fixed", "13:00", { day: "2026-12-22" }));
  expect(found.map((n) => n.role)).toEqual(["reviewer", "tester", "planner"]); // the brain gives the newest first
});
