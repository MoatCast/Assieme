/** What the Score and Flow views show, worked out from the team map and today's timeline. Pure: every function takes `now`.
 *  The timeline holds one day (the brain cuts it at midnight), and a time in it can be missing or out of order. */
import type { ActivityRow, Pane, Span, TeamMap, Timeline } from "./bridge";
import { andList, clock, dayKey, lowerFirst, plural, sentence as stop, upperFirst } from "./format";
import { quietPause, waitsForParent } from "./listModel";
import type { Mark } from "./ui";

/** A team with more agents folds its finished ones (Score) and shows Flow as a list. */
export const LARGE_TEAM = 8;

export type MarkState = Mark | null; // null: working, or a state that needs no mark
export type Bar = { from: number; to: number; kind: "working" | "waiting" | "no_progress"; // epoch ms
  /** Its real start, before the cut to the time shown; null when it began before midnight. */
  began: number | null };
export type ScoreRow = { role: string; bars: Bar[]; received: { from: string; at: number }[]; state: State; spoken: string };
export type Range = "hour" | "4h" | "day";
export type ScoreModel = { from: number; to: number; rows: ScoreRow[]; folded: ScoreRow[]; helps: FixNote[]; canWiden: boolean;
  /** At least one agent is past its start; before that there is no "Now". */
  begun: boolean };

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

/** What Assieme does to an agent by itself. Starting copies and writing the instructions are setup. */
const HELP = ["nudge", "compact", "tell", "quiet"];
type Help = { row: ActivityRow; role: string; at: number; stalled: number | null; checking: boolean };

function helpsOf(map: TeamMap, now: number): Help[] {
  const since = Math.min(midnightOf(now), startOf(map, now) ?? now);
  const roles = new Set(map.panes.map((p) => p.role));
  return [...map.done].reverse().flatMap((r) => { // the brain's newest first; times are whole minutes, so the order within one is the rows' own
    const at = Date.parse(`${r.day}T${r.at}:00`);
    const role = r.from ?? r.agent; // a held message is about its sender
    if (!role || !roles.has(role) || r.by !== "auto" || !r.ok || !HELP.includes(r.action) || Number.isNaN(at) || at < since || at > now) return [];
    // only a nudge's minutes are a stretch without progress; the others count other time
    const minutes = r.action === "nudge" ? r.measured?.minutes ?? null : null;
    return [{ row: r, role, at, stalled: minutes, checking: r.outcome === "checking" }];
  }).sort((a, b) => a.at - b.at);
}

const startOf = (map: TeamMap, now: number) => map.started_ms ?? (map.running_min != null ? now - map.running_min * MIN : null);

/** `text` holds names in backticks. `result` null: a hint, which has no outcome, or a fix the person stopped. */
export type FixNote = { id: string; kind: "fix" | "setup" | "watching"; role: string; at: number; text: string;
  result: "fixed" | "checking" | "stuck" | null; until?: string };

function noteText(r: ActivityRow): string {
  const { memory_pct: pct, minutes: min } = r.measured ?? {};
  if (r.action === "compact") return `Its memory was ${pct ? `${pct}% ` : ""}full, so it was freed before its next task`;
  if (r.action === "tell") return r.reason || r.title;
  if (r.action === "quiet") {
    if (!r.held_for) return "Its message had no new work, so it was held";
    if (r.waiting === false && !r.held_until) return r.title; // none held yet, or Stop ended it
    return `Its message to \`${r.held_for}\` had no new work, so ${r.held_until ? `it was held until ${r.held_until}` : `it is held until \`${r.held_for}\` is working`}`;
  }
  if (r.measured?.filling != null) return "Its memory kept filling up, so it was asked to read less at a time";
  // a hint before a step is never checked, so it has no outcome
  return r.outcome === null ? "Assieme gave it a hint before its next step" : `It made no progress${min ? ` for ${min} min` : ""}, so it was asked to try another way`;
}

const RESULT = { fixed: "fixed", checking: "checking", still_stuck: "stuck", stopped: null } as const;

/** Today's fixes of the team's agents, oldest to newest. */
export function fixNotes(map: TeamMap, now: number): FixNote[] {
  const stillStuck = (role: string) => map.panes.some((p) => p.role === role && (p.state === "stuck" || p.paused_by_fix)); // else it has gone on since
  return helpsOf(map, now).filter((h) => h.at >= midnightOf(now)).map(({ row: r, role, at }) => ({
    id: r.id ?? `${r.action}-${role}-${at}`, kind: "fix", role, at, text: noteText(r),
    result: r.action === "quiet" ? "fixed" : r.outcome && (r.outcome !== "still_stuck" || stillStuck(role) ? RESULT[r.outcome] : null), // holding a message is the whole fix, and the brain counts it as one
    ...(r.outcome === "checking" && r.check_until ? { until: r.check_until } : {}),
  }));
}

/** The notes there is room for, and how many fixes came before them. */
export const latest = (all: FixNote[]) => ({ notes: all.slice(-3), more: Math.max(0, all.length - 3) });

/** What the team's start did today, in one note. */
function setupNote(map: TeamMap, now: number): FixNote | null {
  const found = (action: string) => map.done.find((r) => r.action === action && r.by === "auto" && r.ok && r.day === dayKey(new Date(now)));
  const [copies, rules] = [found("start_copies"), found("start_rules")];
  if (!copies && !rules) return null;
  const agents = copies?.count ?? map.panes.length; // an agent that only reads can go without a copy
  const got = [copies && "its own copy of the project", rules && "the instructions for its role"].filter(Boolean).join(" and ");
  return { id: "setup", kind: "setup", role: plural(agents, "agent"), at: Math.max(...[copies, rules].flatMap((r) => (r ? [Date.parse(`${r.day}T${r.at}:00`)] : []))),
    text: `${agents === 1 ? "It" : "Each"} got ${got}`, result: "fixed" };
}

/** Whether Assieme watches the team, and what it says about it. `quiet`: no agent waits, is stuck or is held at a limit. */
export type Watch = { quiet: boolean; checkedAt: string };

/** The notes under both views: the latest fixes, and until the first one the team's start and what Assieme watches for. */
export function teamNotes(map: TeamMap, now: number, watch: Watch | null): { notes: FixNote[]; more: number } {
  const fixes = fixNotes(map, now);
  if (fixes.length) return latest(fixes);
  const watching: FixNote | null = watch && { id: "watching", kind: "watching", role: "Watching", at: now, result: watch.quiet ? "fixed" : null, until: watch.checkedAt,
    text: "When an agent makes no progress or its messages bring no new work, Assieme fixes it and writes it here" };
  return { notes: [setupNote(map, now), watching].filter((n) => n !== null), more: 0 };
}

/** What Assieme's line under the view says. Null: a finished team that needed no help has no line. */
export function helpedLine(map: TeamMap, now: number, finished: boolean, starting: string[] = []): string | null {
  const times = fixNotes(map, now).length;
  if (times) return `Assieme helped ${times === 1 ? "once" : `${times} times`} today`;
  return finished ? null : `Assieme is watching ${plural(map.panes.filter((p) => p.state !== "exited" || starting.includes(p.role)).length, "agent")}`;
}

// ---- an agent's state, in the list's words

const minutes = (s: number | null) => (s === null || s < 60 ? "" : `${Math.round(s / 60)} min`);
type State = { mark: MarkState; words: string; faint?: boolean };
const STARTING: State = { mark: null, words: "Starting…", faint: true };

const waitsForYou = (p: Pane) => p.state === "asking" || p.state === "waiting" || !!p.paused_by_fix || !!p.asks_fix || !!p.fix?.budget;

function stateOf(p: Pane, map: TeamMap, spans: NonNullable<ReturnType<typeof read>>[], helping: boolean, now: number, finished: boolean): State {
  const long = minutes(p.since_s);
  if (p.state === "stuck" && helping && !p.paused_by_fix) return { mark: "checking", words: "Assieme is helping it" };
  if (quietPause(p)) return { mark: "note", words: "Paused until midnight" };
  if (waitsForYou(p)) return { mark: "needs", words: long ? `Waiting for you, ${long}` : "Waiting for you" };
  if (p.state === "stuck") return { mark: "needs", words: long ? `No progress for ${long}` : "No progress" };
  if (p.state === "at-limit") return { mark: "note", words: p.detail || "Waiting for a limit" };
  if (p.queued) return { mark: null, words: p.detail };
  const busy = spans.filter((s) => s.state === "busy");
  if (p.state === "working") {
    const last = [...busy].reverse().find((s) => s.open) ?? busy[busy.length - 1];
    // the brain cuts a stretch at midnight: one that starts there began at an unknown time before it
    return { mark: null, words: last && last.began !== midnightOf(now) ? `Working since ${when(last.began, now)}` : "Working" };
  }
  if (p.state === "exited" && !finished) return { mark: null, words: "Stopped" };
  if (p.briefed === false) return { mark: p.brief_coming ? null : "needs", words: "Hasn’t had its brief yet" };
  const parent = waitsForParent(p, map);
  if (parent) return { mark: null, words: `Waiting for ${parent}` };
  if (p.dismissed) return { mark: null, words: "Question dismissed" };
  if (busy.length) return { mark: "done", words: `Finished ${atWhen(Math.max(...busy.map((s) => s.to)), now)}` };
  const last = p.since_s === null ? now : now - p.since_s * 1000;
  return last < midnightOf(now) ? { mark: "done", words: `Finished ${atWhen(last, now)}` } : { mark: null, words: "No activity recorded" };
}


/** The sentence an agent's button is read as: "builder-2, finished at 14:20, handed work to tester and reviewer". */
function sentence(role: string, state: State, handovers: ReturnType<typeof handoversOf>): string {
  const gave = [...new Set(handovers.filter((h) => h.from === role).map((h) => h.to))];
  const need = state.mark === "needs" && !state.words.startsWith("Waiting for you") ? "needs you, " : "";
  return `${role}, ${need}${lowerFirst(state.words)}${gave.length ? `, handed work to ${andList(gave)}` : ""}`;
}

const spansOf = (timeline: Timeline, role: string, now: number) => (timeline.roles.find((r) => r.role === role)?.spans ?? [])
  .flatMap((s) => read(s, midnightOf(now), now) ?? []).sort((a, b) => a.from - b.from);
const helpingNow = (helps: Help[], role: string) => [...helps].reverse().find((h) => h.role === role && h.checking);

/** Handovers between agents of this team with a readable time, oldest first. */
function handoversOf(map: TeamMap, timeline: Timeline, now: number) {
  const roles = new Set(map.panes.map((p) => p.role));
  return timeline.handovers.map((h) => ({ from: h.from, to: h.to, at: Date.parse(h.at) }))
    .filter((h) => roles.has(h.from) && roles.has(h.to) && h.from !== h.to && h.at <= now) // NaN fails the comparison
    .sort((a, b) => a.at - b.at);
}

// ---- Score

/** `starting`: the agents that are still starting. */
export function scoreModel({ map, timeline, now, finished, range, starting = [] }: { map: TeamMap; timeline: Timeline; now: number; finished: boolean; range: Range; starting?: string[] }): ScoreModel {
  const midnight = midnightOf(now);
  const helps = helpsOf(map, now);
  const handovers = handoversOf(map, timeline, now);
  const all = map.panes.map((p): ScoreRow => {
    const spans = spansOf(timeline, p.role, now);
    const mine = helps.filter((h) => h.role === p.role);
    const helping = helpingNow(helps, p.role);
    // the brain says "waiting" for a stuck agent too: that stretch is time without progress
    const waiting = p.state === "stuck" ? [] : merge(spans.filter((s) => s.state === "waiting"));
    const stalled = mine.flatMap((h) => (h.stalled ? [{ from: h.at - h.stalled * MIN, to: h.at }] : []));
    if (p.state === "stuck" && p.since_s !== null) {
      const from = now - p.since_s * 1000;
      stalled.push({ from, to: helping && helping.at > from ? helping.at : now });
    }
    const stuck = cut(merge(stalled.filter((x) => x.to > midnight).map((x) => ({ from: Math.max(x.from, midnight), to: x.to }))), waiting);
    const bars = ([["waiting", waiting], ["no_progress", stuck], ["working", cut(spans.filter((s) => s.state === "busy"), [...waiting, ...stuck])]] as const)
      .flatMap(([kind, xs]) => xs.map((x): Bar => ({ from: x.from, to: x.to, kind, began: x.from > midnight ? x.from : null }))).sort((a, b) => a.from - b.from);
    const state = starting.includes(p.role) ? STARTING : stateOf(p, map, spans, !!helping, now, finished);
    return { role: p.role, bars, received: handovers.filter((h) => h.to === p.role).map(({ from, at }) => ({ from, at })), state,
      spoken: sentence(p.role, state, handovers) };
  });

  const bars = all.flatMap((r) => r.bars);
  let to = finished && bars.length ? Math.max(...bars.map((x) => x.to)) : now;
  const start = Math.max(midnight, Math.min(startOf(map, now) ?? setupNote(map, now)?.at ?? to, ...bars.map((x) => x.from)));
  const length = range === "day" ? Infinity : range === "4h" ? 4 * HOUR : HOUR;
  // a team that has just started still has an axis; while it starts, from its start on
  const begun = !all.length || all.some((r) => r.state !== STARTING);
  const from = begun ? Math.min(Math.max(start, to - length), to - MIN) : start;
  to = Math.max(to, from + MIN);
  for (const r of all) r.bars = r.bars.filter((x) => x.to >= from).map((x) => ({ ...x, from: Math.max(x.from, from) }));

  const large = all.length > LARGE_TEAM;
  const isDone = (r: ScoreRow) => r.state.mark === "done";
  const folds = large && !all.every(isDone);
  const first = (r: ScoreRow) => (r.state.mark === "needs" ? 0 : r.state.mark === "checking" ? 1 : 2);
  return { from, to, begun, canWiden: to - start > 4 * HOUR,
    rows: large ? all.filter((r) => !folds || !isDone(r)).sort((a, b) => first(a) - first(b)) : all,
    folded: folds ? all.filter(isDone) : [],
    helps: fixNotes(map, now) };
}

// ---- where the notes under Assieme's line stand

export type NotePlace = { left: number; width: number; path: string | null };
/** The names and the space between them and the track, which takes the rest of the view. */
export const NAMES = 132;
export const COLUMN_GAP = 12;
const NOTE = 236;
const NOTE_GAP = 20;
const INSET = 8; // a line enters its note at least this far from its corners
const LANE = 22;

/** One to three notes under the track, oldest first, and the line from each dot (`xs`, null outside the time shown) down into
 *  its note. y 0 is the middle of Assieme's line, y 32 the notes' top edge. */
export function noteLayout(xs: (number | null)[], trackWidth: number): NotePlace[] {
  const room = trackWidth;
  const n = xs.length;
  const width = n === 1 ? Math.min(NOTE, room) : (room - NOTE_GAP * (n - 1)) / n;
  const left = (k: number, x: number | null) => (n > 1 ? k * (width + NOTE_GAP) : x === null || x <= width ? 0 : Math.min(Math.max(x - width / 2, 0), room - width));
  const all = xs.map((x, k) => {
    const l = left(k, x);
    return { left: l, x, into: x === null ? 0 : Math.min(Math.max(x, l + INSET), l + width - INSET) };
  });
  return all.map(({ left: l, x, into }, k) => {
    if (x === null) return { left: l, width, path: null };
    if (into === x) return { left: l, width, path: `M${x} 5V32` };
    const way = Math.sign(into - x);
    // the outer one of two bends that would lie on each other goes above
    const crosses = all.some((o, i) => o.x !== null && Math.sign(o.into - o.x) === way && (way < 0 ? i > k && o.into < x : i < k && o.into > x));
    const y = crosses ? 12 : LANE;
    const r = Math.min(4, Math.abs(into - x) / 2);
    return { left: l, width, path: `M${x} 5V${y - r}Q${x} ${y} ${x + way * r} ${y}H${into - way * r}Q${into} ${y} ${into} ${y + r}V32` };
  });
}

type Axis = Pick<ScoreModel, "from" | "to" | "helps">;
const within = (m: Axis, t: number) => t >= m.from && t <= m.to;
/** Where a row's line ends: at its finish for an agent that has finished, else with the axis. */
export const lineEnd = (r: ScoreRow, m: Axis) => (r.state.mark === "done" ? Math.max(m.from, ...r.bars.map((x) => x.to)) : m.to);

/** The stretches of a row's line with no bar. Under a minute there is no gap to see. */
export const gaps = (r: ScoreRow, m: Axis): Stretch[] => r.state === STARTING ? [] :
  cut([{ from: m.from, to: lineEnd(r, m) }], r.bars).filter((g) => g.to - g.from >= MIN);

/** What pointing at a bar says. `running`: the axis ends now. */
export function barText({ kind, to, began }: Bar, axis: { to: number }, running: boolean): string {
  const [now, then] = { working: ["Working", "Worked"], waiting: ["Waiting for you", "Waited for you"], no_progress: ["No progress", "No progress"] }[kind];
  const from = began === null ? "" : clock(new Date(began));
  if (running && to === axis.to) return from ? `${now} since ${from}` : now;
  return `${then} ${from ? `from ${from} to` : "until"} ${clock(new Date(to))}`;
}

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

// ---- Flow

/** `work`: the list's line. The map draws the handovers, and writes only `cause` and `held` beside a card.
 *  `said`: the line and each handover the agent received, for a screen reader. */
export type FlowAgent = { role: string; state: State; work: string; cause: string; held: boolean; spoken: string; said: string };
export type FlowLine = { a: string; b: string; count: number; at: number; both: boolean };
export type FlowModel = { steps: { step: number; agents: FlowAgent[] }[]; lines: FlowLine[] };

export function flowModel({ map, timeline, now, finished = false, starting = [] }: { map: TeamMap; timeline: Timeline; now: number; finished?: boolean; starting?: string[] }): FlowModel {
  const helps = helpsOf(map, now);
  const handovers = handoversOf(map, timeline, now);
  const stepOf = new Map(map.panes.map((p) => [p.role, timeline.roles.find((r) => r.role === p.role)?.step ?? 1]));
  const place = new Map([...map.panes].sort((x, y) => stepOf.get(x.role)! - stepOf.get(y.role)!).map((p, i) => [p.role, i])); // the order they are read in

  const lines: FlowLine[] = [];
  for (const h of handovers) {
    const known = lines.find((l) => (l.a === h.from && l.b === h.to) || (l.a === h.to && l.b === h.from));
    if (!known) { lines.push({ a: h.from, b: h.to, count: 1, at: h.at, both: false }); continue; }
    known.count += 1;
    known.at = h.at; // oldest first, so the last one stays
    if (known.a !== h.from) known.both = true;
  }
  for (const l of lines) if (l.both && place.get(l.a)! > place.get(l.b)!) [l.a, l.b] = [l.b, l.a];

  const agent = (p: Pane): FlowAgent => {
    const helping = helpingNow(helps, p.role);
    const state = starting.includes(p.role) ? STARTING : stateOf(p, map, spansOf(timeline, p.role, now), !!helping, now, finished);
    const row = map.done.find((r) => r.agent === p.role && r.outcome === "checking");
    const cause = p.state === "stuck" ? upperFirst(((helping && row?.measured?.what) || p.why || p.detail).replace(/^the /i, "")) : "";
    const held = map.edges.some((e) => e.from === p.role && e.noisy);
    const work = [cause || given(p.role, lines, handovers, now), held ? "Routine messages held" : ""].filter(Boolean).join(" · ");
    const received = handovers.filter((h) => h.to === p.role).map((h) => `Work received from ${h.from} ${atWhen(h.at, now)}`);
    return { role: p.role, state, work, cause, held, spoken: sentence(p.role, state, handovers), said: [work, ...received].filter(Boolean).map(stop).join(" ") };
  };
  const numbers = [...new Set(stepOf.values())].sort((x, y) => x - y);
  return { lines, steps: numbers.map((step) => ({ step, agents: map.panes.filter((p) => stepOf.get(p.role) === step).map(agent) })) };
}

/** An agent's part in the handovers: the first of back and forth, work it gave, work it has. */
function given(role: string, lines: FlowLine[], handovers: ReturnType<typeof handoversOf>, now: number): string {
  const back = lines.filter((l) => l.both && l.a === role);
  if (back.length) return back.map((l) => `Back and forth with ${l.b}, ${l.count} times, last ${atWhen(l.at, now)}`).join(" · ");
  const gave = lines.filter((l) => !l.both && l.a === role);
  if (gave.length > 2) return `Gave work to ${gave.length} agents, ${when(handovers.find((h) => h.from === role && gave.some((l) => l.b === h.to))!.at, now)}`;
  if (gave.length) return gave.map((l) => `To ${l.b}, ${when(l.at, now)}`).join(" · ");
  const from = [...new Set(handovers.filter((h) => h.to === role).map((h) => h.from))];
  return from.length ? `Has work from ${from.length > 2 ? `${from.length} agents` : andList(from)}` : "";
}

// ---- Flow's map: a column for each step, and lines that keep to the space between cards

export const CARD_HEIGHT = 52;
const PITCH = 80; // a card and the 28 px under it, which holds a note or a line
const TOP = 4;
const GUTTER = 44; // the least room between two columns: a time over a line
const MOST_GUTTER = 160;
type Point = [number, number];
type Label = { x: number; y: number; above: string; below: string };
export type FlowMap = { height: number; width: number; cards: { role: string; x: number; y: number; w: number; note: "beside" | "under" }[];
  lines: { a: string; b: string; both: boolean; points: Point[]; label: Label | null }[] };

const overlap = (a: Label, b: Label) => Math.abs(a.x - b.x) < 34 && Math.abs(a.y - b.y) < 16;

/** Where the cards, lines and times stand, or null when the team is too large, the width too small, or the lines too many
 *  to tell apart: then the list says it. `wide` measures a card's line of words. */
export function flowLayout(model: FlowModel, width: number, now: number, wide = (words: string) => words.length * 7.1): FlowMap | null {
  const agents = model.steps.flatMap((s) => s.agents);
  if (agents.length > LARGE_TEAM || !agents.length) return null;
  // before work is handed over every agent is in the first step: up to three columns, not one high one
  const high = Math.ceil(agents.length / 3);
  const m = model.lines.length ? model : { lines: [], steps: [0, 1, 2].map((k) => ({ step: 1, agents: agents.slice(k * high, (k + 1) * high) })).filter((s) => s.agents.length) };
  const widths = m.steps.map((s) => Math.min(220, Math.max(...s.agents.map((a) => 55 + Math.ceil(Math.max(wide(a.state.words), a.role.length * 8.4 + 20))))));
  const room = (width - widths.reduce((x, y) => x + y, 0)) / Math.max(1, m.steps.length - 1);
  if (room < (m.steps.length > 1 ? GUTTER : 0)) return null;
  const gutter = Math.min(room, MOST_GUTTER);

  const rows = Math.max(...m.steps.map((s) => s.agents.length));
  const left = m.steps.map((_, i) => widths.slice(0, i).reduce((x, y) => x + y + gutter, 0));
  const at = new Map<string, { col: number; row: number }>();
  const taken = new Set<string>();
  m.steps.forEach((s, col) => s.agents.forEach((a, i) => {
    const row = Math.floor((rows - s.agents.length) / 2) + i; // whole rows, so the space under a row is free in every column
    at.set(a.role, { col, row });
    taken.add(`${col} ${row}`);
  }));
  const free = (from: number, to: number, row: number) => { for (let c = from; c <= to; c++) if (taken.has(`${c} ${row}`)) return false; return true; };
  const middle = (row: number) => TOP + row * PITCH + CARD_HEIGHT / 2;

  // Each upright piece has its own place in its gutter: the ones near the next column from the right, the others from the left.
  const used = new Map<string, number>();
  const upright = (key: string, side: "l" | "r", col: number) => {
    if (!used.has(key)) used.set(key, [...used.keys()].filter((k) => k.startsWith(`${side}${col}:`)).length);
    const n = used.get(key)!;
    return side === "r" ? left[col] - Math.min(16, gutter - 34) - n * 8 : left[col] + widths[col] + 14 + n * 8;
  };
  const lanes = new Set<number>(); // the space under a row holds one line round the cards
  let crowded = false;

  // Pairs from left to right. A line that turns back has the same course with its arrow at the other end.
  const pairs = m.lines.map((l) => ({ l, flip: at.get(l.a)!.col > at.get(l.b)!.col }));
  const routed = pairs.map(({ l, flip }) => {
    const [s, e] = flip ? [l.b, l.a] : [l.a, l.b];
    const [p, q] = [at.get(s)!, at.get(e)!];
    const way = p.col === q.col ? "same" : q.col === p.col + 1 || (p.row === q.row && free(p.col + 1, q.col - 1, p.row)) ? "direct"
      : p.row < q.row && free(p.col + 1, q.col, p.row) && ![...Array(q.row - p.row).keys()].some((i) => taken.has(`${q.col} ${p.row + i}`)) ? "over" : "lane";
    return { l, flip, s, e, p, q, way };
  });
  // A straight line that shares a card's side with a line round the cards steps up, at both its ends so that it stays
  // straight, and the agent's other lines on that side leave or arrive with it.
  const laned = (role: string, side: "s" | "e") => routed.some((r) => r.way === "lane" && r[side] === role);
  const straight = routed.filter((r) => r.way === "direct" && r.p.row === r.q.row);
  const out = (role: string) => (laned(role, "s") || straight.some((r) => r.s === role && laned(r.e, "e")) ? -8 : 0);
  const into = (role: string) => (laned(role, "e") || straight.some((r) => r.e === role && laned(r.s, "s")) ? -8 : 0);

  const lines = routed.map(({ l, flip, s, e, p, q, way }) => {
    const [x1, x2] = [left[p.col] + widths[p.col], left[q.col]];
    const time = when(l.at, now);
    const label = (x: number, y: number): Label => ({ x, y, above: time, below: l.both ? `${l.count} times` : "" });
    let points: Point[];
    let where: Label | null;
    if (way === "same") {
      const down = p.row < q.row ? 1 : -1;
      const [ya, yb] = [middle(p.row) + 18 * down, middle(q.row) - 18 * down];
      const last = p.col === m.steps.length - 1 && p.col > 0; // no room to its right: round the other side
      const side = upright(`${last ? "r" : "l"}${p.col}:${s} ${e}`, last ? "r" : "l", p.col);
      const edge = last ? left[p.col] : x1;
      points = [[edge, ya], [side, ya], [side, yb], [edge, yb]];
      where = label(side, (ya + yb) / 2 + 8);
    } else if (way === "direct") {
      const [ya, yb] = [middle(p.row) + out(s), middle(q.row) + into(e)];
      // Work given to several agents at one moment leaves on one line, with its time once. Else each has its own time where it arrives.
      const fan = routed.filter((r) => r.way === "direct" && r.s === s);
      const oneTime = fan.every((r) => r === fan[0] || (!r.l.both && !fan[0].l.both && r.l.at === fan[0].l.at && r.flip === fan[0].flip));
      const says = !oneTime || fan[0].l === l;
      if (ya === yb) {
        points = [[x1, ya], [x2, yb]];
        where = label((x1 + x2) / 2, ya);
      } else {
        const x = oneTime ? upright(`r${q.col}:${s}`, "r", q.col) : upright(`l${p.col}:${s}`, "l", p.col);
        points = [[x1, ya], [x, ya], [x, yb], [x2, yb]];
        where = oneTime ? label((x1 + x) / 2, ya) : label((x + x2) / 2, yb);
      }
      if (!says) where = null;
    } else if (way === "over") {
      const x = left[q.col] + widths[q.col] / 2;
      points = [[x1, middle(p.row) + out(s)], [x, middle(p.row) + out(s)], [x, TOP + q.row * PITCH]];
      where = label((x1 + x) / 2, middle(p.row) + out(s));
    } else {
      const lane = [p.row, p.row - 1, q.row, q.row - 1].find((r) => r >= 0 && !lanes.has(r));
      if (lane === undefined) crowded = true;
      else lanes.add(lane);
      const y = TOP + (lane ?? 0) * PITCH + CARD_HEIGHT + 22;
      const [xa, xb] = [upright(`l${p.col}:${s} ${e}`, "l", p.col), upright(`r${q.col}:${s} ${e}`, "r", q.col)];
      points = [[x1, middle(p.row) + 10], [xa, middle(p.row) + 10], [xa, y], [xb, y], [xb, middle(q.row) + 10], [x2, middle(q.row) + 10]];
      where = label((xa + xb) / 2, y);
    }
    return { a: l.a, b: l.b, both: l.both, points: flip ? points.reverse() : points, label: where };
  });

  const labels = lines.flatMap((l) => l.label ?? []);
  if (crowded || labels.some((x, i) => labels.slice(i + 1).some((y) => overlap(x, y)))) return null;

  const cards = agents.map((a) => {
    const { col, row } = at.get(a.role)!;
    const alone = free(col + 1, m.steps.length - 1, row) && !routed.some((r) => r.s === a.role || (r.way === "same" && r.e === a.role));
    return { role: a.role, x: left[col], y: TOP + row * PITCH, w: widths[col], note: alone && col < m.steps.length - 1 ? "beside" as const : "under" as const };
  });
  // the space under the last row only when a note or a line stands in it
  const under = lanes.has(rows - 1) || agents.some((a) => (a.cause || a.held) && at.get(a.role)!.row === rows - 1 && cards.find((c) => c.role === a.role)!.note === "under");
  return { width: left[left.length - 1] + widths[widths.length - 1], height: TOP + rows * PITCH - (under ? 4 : 24), cards, lines };
}
