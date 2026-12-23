import { expect, test } from "vitest";
import type { Handover, Pane, Span, TeamMap, Timeline } from "./bridge";
import { MAP, fixRow, pane } from "./test/fixtures/window";
import { details, gaps, scoreModel, ticks, when, type Range } from "./teamView";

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
  scoreModel({ map: MAP(map), timeline, findings: [], now: t("14:32"), finished: false, range: "4h", ...over });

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
  const m = scoreModel({ map: MAP(night), findings: [], finished: false, range: "4h", now: t("01:00"), timeline: line({
    a: [{ from: iso("23:40", "2026-12-22"), to: null, state: "busy" }], b: [{ from: iso("23:30", "2026-12-22"), to: null, state: "waiting" }],
  }) });
  expect(m.from).toBe(t("00:00"));
  expect(m.rows[0].bars).toEqual([{ from: t("00:00"), to: t("01:00"), kind: "working" }]);
  expect(m.rows[0].state.words).toBe("Working since yesterday at 23:40");
  expect(m.rows[1].bars).toEqual([{ from: t("00:00"), to: t("01:00"), kind: "waiting" }]);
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

test("an agent that needs you without a question says how long it made no progress", () => {
  const m = score({ panes: [pane("a", { state: "stuck", since_s: 720 })] }, line({ a: [busy("13:00", "14:32"), waits("14:20")] }));
  expect(m.rows[0].state).toEqual({ mark: "needs", words: "No progress for 12 min" });
  expect(m.rows[0].spoken).toBe("a, needs you, no progress for 12 min");
  expect(m.rows[0].bars).toEqual([{ from: t("13:00"), to: t("14:20"), kind: "working" }, { from: t("14:20"), to: t("14:32"), kind: "no_progress" }]);
});

test("an agent paused after a fix, or at its daily limit, waits for you", () => {
  const paused = { id: "f", text: "Paused", buttons: [], budget: "*" };
  const m = score({ panes: [idle("a", { paused_by_fix: true, since_s: 300 }), idle("b", { fix: paused, since_s: 20 })] }, line({ a: [busy("13:00", "14:00")], b: [] }));
  expect(m.rows.map((r) => r.state.words)).toEqual(["Waiting for you, 5 min", "Waiting for you"]);
});

test("agents that never worked, wait for another agent, or stopped are not called finished", () => {
  const m = score({
    panes: [pane("planner"), idle("reviewer", { since_s: 60 }), idle("scout", { since_s: 60 }), pane("tester", { state: "exited" }), pane("docs", { state: "at-limit", detail: "" })],
    nodes: [{ role: "reviewer", state: "idle", since_s: 60, agent: "claude", parent: "planner", group: null }],
  }, line({ planner: [busy("13:00", null)], tester: [busy("13:00", "13:10")] }));
  expect(m.rows.map((r) => [r.state.mark, r.state.words])).toEqual([
    [null, "Working since 13:00"], [null, "Waiting for planner"], [null, "No activity recorded"], [null, "Stopped"], ["note", "Waiting for a limit"]]);
});

test("no progress: a stuck agent now, and an earlier fix with its minutes, ending when Assieme helped", () => {
  const m = score({ panes: [pane("a"), pane("b", { state: "stuck", since_s: 1140 })], started_ms: t("12:00"),
    done: [fix("a", "fixed", "13:30"), fix("b", "checking", "14:22")] },
    line({ a: [busy("12:00", null)], b: [busy("12:00", "14:30"), waits("14:13")] }));
  expect(m.rows[0].bars).toEqual([
    { from: t("12:00"), to: t("13:21"), kind: "working" }, { from: t("13:21"), to: t("13:30"), kind: "no_progress" }, { from: t("13:30"), to: t("14:32"), kind: "working" }]);
  expect(m.rows[1].bars).toEqual([
    { from: t("12:00"), to: t("14:13"), kind: "working" }, { from: t("14:13"), to: t("14:22"), kind: "no_progress" }, { from: t("14:22"), to: t("14:30"), kind: "working" }]);
  expect(m.helps).toEqual([{ role: "a", at: t("13:30") }, { role: "b", at: t("14:22") }]);
});

test("help is Assieme's own fix on an agent of this run: no setup step, no click of yours, no failed send, no earlier run", () => {
  const m = score({ panes: [pane("a")], started_ms: t("12:00"), done: [
    fix("a", "fixed", "13:41", { action: "quiet", measured: null }), fix("a", "still_stuck", "13:00", { action: "tell" }),
    fix("a", "fixed", "12:30", { by: "you" }), fix("a", "fixed", "12:31", { ok: false }), fix("a", "fixed", "12:32", { action: "start_rules" }),
    fix("gone", "fixed", "12:33"), fix("a", "fixed", "", {}), fix("a", "fixed", "09:00", { day: "2026-12-22" }),
  ] }, line({ a: [busy("12:00", null)] }));
  expect(m.helps.map((h) => h.at)).toEqual([t("13:00"), t("13:41")]);
  // "Told it why a command is blocked" isn't a stretch of no progress
  expect(m.rows[0].bars).toEqual([{ from: t("12:00"), to: t("14:32"), kind: "working" }]);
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
