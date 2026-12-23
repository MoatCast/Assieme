/** What the Score and Flow views show, worked out from the team map and today's timeline. Pure: every function takes `now`.
 *  The timeline holds one day (the brain cuts it at midnight), and a time in it can be missing or out of order. */
import type { Pane, Span, TeamFinding, TeamMap, Timeline } from "./bridge";
import { andList, clock, dayKey, lowerFirst } from "./format";
import type { Mark } from "./ui";

/** Both views, whatever they show: the panel under them never moves. */
export const VIEW_HEIGHT = 285;
/** A team with more agents folds its finished ones (Score) and shows Flow as a list. */
export const LARGE_TEAM = 8;

export type MarkState = Mark | null; // null: working, or a state that needs no mark
export type Bar = { from: number; to: number; kind: "working" | "waiting" | "no_progress" }; // epoch ms
export type ScoreRow = { role: string; bars: Bar[]; received: { from: string; at: number }[]; state: { mark: MarkState; words: string }; spoken: string };
export type Range = "hour" | "4h" | "day";
export type ScoreModel = { from: number; to: number; rows: ScoreRow[]; folded: ScoreRow[]; helps: { role: string; at: number }[]; canWiden: boolean };

const MIN = 60_000;
const HOUR = 60 * MIN;

// ---- times

const midnightOf = (now: number) => new Date(now).setHours(0, 0, 0, 0);

/** "14:20" today, "yesterday at 23:40", "21 Dec, 23:40". */
export function when(ms: number, now: number): string {
  const d = new Date(ms);
  if (ms >= midnightOf(now)) return clock(d);
  const yesterday = new Date(now);
  yesterday.setDate(yesterday.getDate() - 1);
  return dayKey(d) === dayKey(yesterday) ? `yesterday at ${clock(d)}`
    : `${d.toLocaleDateString("en-GB", { day: "numeric", month: "short" })}, ${clock(d)}`;
}
/** The same after a verb: "at 14:20", "yesterday at 23:40". */
export const atWhen = (ms: number, now: number) => (ms >= midnightOf(now) ? `at ${when(ms, now)}` : when(ms, now));

// no 5 and 20: a short run reads 14:10, 14:20 as Paper draws it
const STEPS = [1, 2, 10, 15, 30, 60, 120, 180, 240, 360, 720];
/** Round times strictly inside the axis, at most `most` of them, counted from local midnight. */
export function ticks(from: number, to: number, most: number): number[] {
  const start = midnightOf(from);
  for (const step of STEPS) {
    if ((to - from) / (step * MIN) > most + 1) continue;
    const found: number[] = [];
    for (let k = Math.floor((from - start) / (step * MIN)); ; k++) {
      const t = new Date(start).setMinutes(k * step); // by the clock, so the day the clocks change stays right
      if (t >= to) break;
      if (t > from) found.push(t);
    }
    if (found.length <= most) return found;
  }
  return [];
}

// ---- stretches of time

type Stretch = { from: number; to: number };

/** A span with readable times that ends no earlier than it starts, or null. `began` is its start before the cut at midnight. */
function read(s: Span, midnight: number, now: number): (Stretch & { began: number; open: boolean; state: Span["state"] }) | null {
  const began = Date.parse(s.from);
  if (Number.isNaN(began) || began > now) return null;
  const end = s.to === null ? now : Date.parse(s.to);
  const to = Math.min(Math.max(Number.isNaN(end) ? began : end, began), now);
  return to < midnight ? null : { from: Math.max(began, midnight), to, began, open: s.to === null, state: s.state };
}

/** `xs` without the parts that `holes` cover. */
function cut(xs: Stretch[], holes: Stretch[]): Stretch[] {
  return holes.reduce((left, h) => left.flatMap((x) => {
    if (h.to <= x.from || h.from >= x.to) return [x];
    return [{ from: x.from, to: h.from }, { from: h.to, to: x.to }].filter((p) => p.to > p.from);
  }), xs);
}

function merge(xs: Stretch[]): Stretch[] {
  const out: Stretch[] = [];
  for (const x of [...xs].sort((a, b) => a.from - b.from)) {
    const last = out[out.length - 1];
    if (last && x.from <= last.to) last.to = Math.max(last.to, x.to);
    else out.push({ ...x });
  }
  return out;
}

// ---- Assieme's help

/** What Assieme does to an agent by itself. Starting copies and writing the team rules are setup. */
const HELP = ["nudge", "compact", "tell", "quiet"];
type Help = { role: string; at: number; stalled: number | null; checking: boolean };

function helpsOf(map: TeamMap, now: number): Help[] {
  const since = Math.min(midnightOf(now), startOf(map, now) ?? now);
  const roles = new Set(map.panes.map((p) => p.role));
  return map.done.flatMap((r) => {
    const at = Date.parse(`${r.day}T${r.at}:00`);
    if (!r.agent || !roles.has(r.agent) || r.by !== "auto" || !r.ok || !HELP.includes(r.action) || Number.isNaN(at) || at < since || at > now) return [];
    // only a nudge's minutes are a stretch without progress; the others count other time
    const minutes = r.action === "nudge" ? r.measured?.minutes ?? null : null;
    return [{ role: r.agent, at, stalled: minutes, checking: r.outcome === "checking" }];
  }).sort((a, b) => a.at - b.at);
}

const startOf = (map: TeamMap, now: number) => map.started_ms ?? (map.running_min != null ? now - map.running_min * MIN : null);

// ---- an agent's state, in the list's words

const minutes = (s: number | null) => (s === null || s < 60 ? "" : `${Math.round(s / 60)} min`);
type State = { mark: MarkState; words: string };

const waitsForYou = (p: Pane) => p.state === "asking" || p.state === "waiting" || !!p.paused_by_fix || !!p.asks_fix || !!p.fix?.budget;

function stateOf(p: Pane, map: TeamMap, spans: NonNullable<ReturnType<typeof read>>[], helping: boolean, now: number, finished: boolean): State {
  const long = minutes(p.since_s);
  if (p.state === "stuck" && helping && !p.paused_by_fix) return { mark: "checking", words: "Assieme is helping it" };
  if (waitsForYou(p)) return { mark: "needs", words: long ? `Waiting for you, ${long}` : "Waiting for you" };
  if (p.state === "stuck") return { mark: "needs", words: long ? `No progress for ${long}` : "No progress" };
  if (p.state === "at-limit") return { mark: "note", words: p.detail || "Waiting for a limit" };
  const busy = spans.filter((s) => s.state === "busy");
  if (p.state === "working") {
    const last = [...busy].reverse().find((s) => s.open) ?? busy[busy.length - 1];
    // the brain cuts a stretch at midnight: one that starts there began at an unknown time before it
    return { mark: null, words: last && last.began !== midnightOf(now) ? `Working since ${when(last.began, now)}` : "Working" };
  }
  if (p.state === "exited" && !finished) return { mark: null, words: "Stopped" };
  if (p.briefed === false) return { mark: p.brief_coming ? null : "needs", words: "Hasn’t had its brief yet" };
  if (busy.length) return { mark: "done", words: `Finished ${atWhen(Math.max(...busy.map((s) => s.to)), now)}` };
  const parent = map.nodes.find((n) => n.role === p.role)?.parent;
  if (parent && map.panes.some((x) => x.role === parent && ["working", "asking", "stuck"].includes(x.state))) return { mark: null, words: `Waiting for ${parent}` };
  const last = p.since_s === null ? now : now - p.since_s * 1000;
  return last < midnightOf(now) ? { mark: "done", words: `Finished ${atWhen(last, now)}` } : { mark: null, words: "No activity recorded" };
}

/** Handovers between agents of this team with a readable time, oldest first. */
function handoversOf(map: TeamMap, timeline: Timeline, now: number) {
  const roles = new Set(map.panes.map((p) => p.role));
  return timeline.handovers.map((h) => ({ from: h.from, to: h.to, at: Date.parse(h.at) }))
    .filter((h) => roles.has(h.from) && roles.has(h.to) && h.from !== h.to && h.at <= now) // NaN fails the comparison
    .sort((a, b) => a.at - b.at);
}

// ---- Score

const lowerWords = (s: string) => (s.startsWith("Assieme") ? s : lowerFirst(s));

export function scoreModel({ map, timeline, now, finished, range }: { map: TeamMap; timeline: Timeline; findings: TeamFinding[]; now: number; finished: boolean; range: Range }): ScoreModel {
  const midnight = midnightOf(now);
  const helps = helpsOf(map, now);
  const handovers = handoversOf(map, timeline, now);
  const all = map.panes.map((p): ScoreRow => {
    const spans = (timeline.roles.find((r) => r.role === p.role)?.spans ?? [])
      .flatMap((s) => read(s, midnight, now) ?? []).sort((a, b) => a.from - b.from);
    const mine = helps.filter((h) => h.role === p.role);
    const helping = [...mine].reverse().find((h) => h.checking);
    // the brain says "waiting" for a stuck agent too: that stretch is time without progress
    const waiting = p.state === "stuck" ? [] : merge(spans.filter((s) => s.state === "waiting"));
    const stalled = mine.flatMap((h) => (h.stalled ? [{ from: h.at - h.stalled * MIN, to: h.at }] : []));
    if (p.state === "stuck" && p.since_s !== null) {
      const from = now - p.since_s * 1000;
      stalled.push({ from, to: helping && helping.at > from ? helping.at : now });
    }
    const stuck = cut(merge(stalled.filter((x) => x.to > midnight).map((x) => ({ from: Math.max(x.from, midnight), to: x.to }))), waiting);
    const bars = ([["waiting", waiting], ["no_progress", stuck], ["working", cut(spans.filter((s) => s.state === "busy"), [...waiting, ...stuck])]] as const)
      .flatMap(([kind, xs]) => xs.map((x): Bar => ({ from: x.from, to: x.to, kind }))).sort((a, b) => a.from - b.from);
    const state = stateOf(p, map, spans, !!helping, now, finished);
    const gave = [...new Set(handovers.filter((h) => h.from === p.role).map((h) => h.to))];
    const need = state.mark === "needs" && !state.words.startsWith("Waiting for you") ? "needs you, " : "";
    return { role: p.role, bars, received: handovers.filter((h) => h.to === p.role).map(({ from, at }) => ({ from, at })), state,
      spoken: `${p.role}, ${need}${lowerWords(state.words)}${gave.length ? `, handed work to ${andList(gave)}` : ""}` };
  });

  const bars = all.flatMap((r) => r.bars);
  const to = finished && bars.length ? Math.max(...bars.map((x) => x.to)) : now;
  const start = Math.max(midnight, Math.min(startOf(map, now) ?? to, ...bars.map((x) => x.from)));
  const length = range === "day" ? Infinity : range === "4h" ? 4 * HOUR : HOUR;
  const from = Math.min(Math.max(start, to - length), to - MIN); // a team that has just started still has an axis
  for (const r of all) r.bars = r.bars.filter((x) => x.to >= from).map((x) => ({ ...x, from: Math.max(x.from, from) }));

  const large = all.length > LARGE_TEAM;
  const isDone = (r: ScoreRow) => r.state.mark === "done";
  const folds = large && !all.every(isDone);
  const first = (r: ScoreRow) => (r.state.mark === "needs" ? 0 : r.state.mark === "checking" ? 1 : 2);
  return { from, to, canWiden: to - start > 4 * HOUR,
    rows: large ? all.filter((r) => !folds || !isDone(r)).sort((a, b) => first(a) - first(b)) : all,
    folded: folds ? all.filter(isDone) : [],
    helps: helps.map(({ role, at }) => ({ role, at })) };
}

type Axis = Pick<ScoreModel, "from" | "to" | "helps">;
const within = (m: Axis, t: number) => t >= m.from && t <= m.to;
/** Where a row's line ends: at its finish for an agent that has finished, else with the axis. */
export const lineEnd = (r: ScoreRow, m: Axis) => (r.state.mark === "done" ? Math.max(m.from, ...r.bars.map((x) => x.to)) : m.to);

/** The stretches of a row's line with no bar. Under a minute there is no gap to see. */
export const gaps = (r: ScoreRow, m: Axis): Stretch[] =>
  cut([{ from: m.from, to: lineEnd(r, m) }], r.bars).filter((g) => g.to - g.from >= MIN);

const SAID: Record<Bar["kind"], string> = { working: "Working", waiting: "Waiting for you", no_progress: "No progress" };
/** Every mark drawn on a row, in words, for a screen reader. `running`: the axis ends now. */
export function details(r: ScoreRow, m: Axis, running = true): string {
  const end = (t: number) => (running && t === m.to ? "now" : clock(new Date(t)));
  const said = [...r.bars.map((x) => ({ ...x, words: SAID[x.kind] })), ...gaps(r, m).map((g) => ({ ...g, words: "No activity recorded" }))]
    .sort((a, b) => a.from - b.from).map((x) => `${x.words} ${clock(new Date(x.from))} to ${end(x.to)}`);
  const received = r.received.filter((x) => within(m, x.at)).map((x) => `Work received from ${x.from} at ${clock(new Date(x.at))}`);
  const helped = m.helps.filter((h) => h.role === r.role && within(m, h.at)).map((h) => `Assieme helped at ${clock(new Date(h.at))}`);
  return [...said, ...received, ...helped].map((s) => `${s}.`).join(" ");
}
