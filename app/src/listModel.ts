// The list's rules (spec "The list", "Which state goes where"): which agent sits under Needs you, Working or Done, in
// what words, and the three-line heading. Pure, so every rule is a unit test; AgentList only draws what this returns.
import type { ActivityRow, Pane, ReviewWaiting, StartCause, Starting, TeamFinding, TeamMap, WaitFor } from "./bridge";
import { isOpen } from "./findingText";
import { kindName } from "./kinds";
import { mergeOrder, shares, type Change, type Step } from "./mergeOrder";
import { clock, dayKey, lowerFirst, plural } from "./format";

export type Tone = "needs" | "assieme" | "fixed" | "mute" | "ink" | "limit" | "held";
export type Row = {
  role: string;
  dot: "needs" | "working" | "assieme" | "done" | "limit" | "stale";
  line: string; tone: Tone;
  right: string;            // "12 min" (needs you), "4 min" (fixing), "" otherwise
  spinner: boolean;          // Assieme checking
  review: number | null;     // commits to review
  spoken: string;            // aria-label, e.g. "planner, needs you, asking: flag or main?, 12 minutes"
  pose: string;              // the musician's state: "asking" raises a hand, "working" plays, anything else rests
  waited: number;            // seconds the person has kept it waiting (needs you), for ordering and the first selection
  share?: string;            // Done: "shares launch.rs", after the line in the note colour
  findings?: string;         // Done: the line is about open findings and opens them; its button's name
  at?: number;               // Done: when its last change was made, for the finish order
};
export type Group = { name: string; summary: string; fixing: number; open: boolean; rows: Row[] };
export type ListModel = {
  verdict: string; counts: string;
  assieme: string | null;    // "Assieme fixed 2 problems today ›"
  note: string;              // under it: "1 checking, checked at 14:31"
  starting: boolean;         // every agent still starting: the heading reads "Starting your team"
  stopped: boolean;          // no agent runs and none is starting
  needs: Row[]; working: (Row | Group)[]; done: (Row | Group)[];
  stale: boolean;
  toReview: number;          // "To review · 4"
  /** The whole team didn't start (Paper "whole team failed to start"): its agents are listed under Not started and the
   *  panel says why. */
  failed: { cause: StartCause; error: string | null; project: string } | null;
  notStarted: Row[];
  order: Step[];             // the merge order of the changes to review
};

/** The line of an agent that is still starting. */
export const STARTING = "Starting…";
/** An agent with no terminal yet (still starting) still has a place in the views and a panel. */
export const bare = (role: string): Pane => ({ role, agent: "claude", address: "", state: "working", since_s: null, detail: "", live: false, fix: null });

export const isGroup = (x: Row | Group): x is Group => "rows" in x;

/** A starting agent has settled when its state is none of these (as the Team tab read it). */
const UNSETTLED = ["needs-you", "not-reporting", "exited", "failed"];

const minutes = (s: number | null) => (s === null ? "" : s < 60 ? "now" : `${Math.round(s / 60)} min`);

/** "Ran 3 h 12 min" */
export function ran(min: number) {
  const h = Math.floor(min / 60);
  return h ? `Ran ${h} h ${min % 60} min` : `Ran ${min} min`;
}

/** A row is one plain line: an agent's own backticks are left out. */
const plain = (s: string) => s.replace(/`/g, "");

/** What an agent that hasn't started waits for, in the brain's words (`waits_for`). */
export const startsOnce = (w: WaitFor) => w.kind === "docker" ? "Starts once Docker is running and its container is built"
  : `Starts once ${kindName(w.agent)} is signed in`;

/** The question in a few words: the first sentence that asks, else the first one, cut at 40 characters. */
function short(q: string) {
  const all = plain(q).split(/(?<=[?.!])\s/);
  const first = (all.find((s) => s.trim().endsWith("?")) ?? all[0]).trim();
  return first.length > 40 ? `${first.slice(0, 39).trimEnd()}…` : first;
}

/** What an agent is doing, in a few words, for "Give it to" and the Board. `review`: it has changes to review. */
export function stateWord(p: Pane, helping: boolean, review: boolean): string {
  if (helping) return "Assieme is helping it";
  if (p.paused_by_fix || p.fix?.budget) return "Paused";
  if (p.state === "asking") return "Asking you";
  if (p.state === "stuck") return "No progress";
  if (p.state === "at-limit") return "Waiting for a limit";
  if (review) return "To review";
  if (p.state === "working") return "Working";
  if (p.state === "waiting") return "Has work waiting"; // as needsLine
  if (p.state === "exited") return "Stopped";
  return p.briefed === false ? "Hasn’t had its brief" : "Finished";
}

/** `review`: commits waiting for the person's review; that work stays under Done (decision D2). */
function needsLine(p: Pane, review: boolean): string | null {
  if (p.fix?.budget) return "Paused at the daily limit";
  if (p.paused_by_fix || p.fix?.pause) return "Paused: Assieme’s fix didn’t work";
  if (p.state === "asking") return p.fix ? `Asking: ${lowerFirst(short(p.fix.text))}` : "Asking you";
  if (p.state === "stuck") return plain(p.fix?.text || p.detail || "Seems stuck");
  if (p.state === "waiting" && !review) return "Has work waiting"; // the brain counts it as needs you
  if (p.asks_fix && p.fix) return plain(p.fix.text);
  return null;
}

/** Why this agent's start failed and when ("14:30", null from an older service), or null (a whole start that failed names every agent in it). */
export function failedStart(starting: Starting[], team: string, role: string, panes: Pane[]): { reason: string; at: string | null } | null {
  for (const s of starting) {
    if (s.team !== team) continue;
    const at = s.done_at ? clock(new Date(s.done_at * 1000)) : null;
    const r = s.roles.find((x) => x.role === role);
    if (!r) continue;
    const live = panes.some((p) => p.role === role && p.state !== "exited");
    if (live) return null; // it came up, even if the start failed for another agent
    if (s.error) return { reason: s.error, at };
    if (s.done && UNSETTLED.includes(r.state)) return { reason: r.detail || "It didn't come up.", at };
  }
  return null;
}

const finishedRows = (done: (Row | Group)[]) => done.flatMap((x) => (isGroup(x) ? x.rows : [x])).filter((r) => r.pose !== "exited");

/** The agent is one of those that finished: not resting until another's work comes, and not stopped. */
export const agentFinished = (m: ListModel, role: string) => finishedRows(m.done).some((r) => r.role === role);

/** At least one agent has finished, and none works, needs you, starts or waits. */
export const teamFinished = (m: ListModel) => !m.stopped && !m.starting && !m.failed && !m.needs.length && !m.working.length && finishedRows(m.done).length > 0;

export function listModel(map: TeamMap, waiting: ReviewWaiting[], starting: Starting[], fixedRecently: Record<string, string>,
  now: Date = new Date(), findings: TeamFinding[] = [], narrow = false): ListModel {
  const openFindings = findings.filter(isOpen);
  /** A finished agent's part in the open findings: what it found, else what it confirmed. */
  const findingsLine = (role: string) => {
    const found = openFindings.filter((f) => f.by === role).length;
    if (found) return { line: `${plural(found, "finding")} ›`, findings: plural(found, "finding") };
    const confirmed = openFindings.filter((f) => f.checks.some((c) => c.by === role && c.result === "confirmed")).length;
    if (!confirmed) return null;
    const said = `Confirmed ${plural(confirmed, "finding")}`;
    return { line: narrow ? `Confirmed ${confirmed} ›` : `${said} ›`, findings: said };
  };
  const stale = !!map.unreachable;
  const checking = new Map<string, ActivityRow>();
  for (const r of map.done) if (r.agent && r.outcome === "checking" && !checking.has(r.agent)) checking.set(r.agent, r);
  const mine = waiting.filter((w) => w.team === map.team);
  const review = new Map(mine.map((w) => [w.role, w.ahead]));
  const changes: Change[] = mine.map((w) => ({ role: w.role, at: w.at ?? 0, files: w.files ?? [] }));
  /** A change to review in its Done row: "Tests pass · 3 files", "2 tests fail · shares launch.rs". An older brain
   *  without files: "3 changes to review ›". */
  const reviewRow = (role: string, n: number): Partial<Row> & { line: string } => {
    const w = mine.find((x) => x.role === role)!;
    if (!w.files) return { line: plural(n, "change") + " to review ›" };
    const t = w.tests;
    const tests = !t ? plural(n, "change") : t.state === "ok" ? "Tests pass"
      : t.failed ? `${t.failed} ${t.failed === 1 ? "test fails" : "tests fail"}` : "Tests fail";
    const share = shares(changes.find((c) => c.role === role)!, changes);
    return share ? { line: tests, share: `shares ${share}`, at: w.at } : { line: `${tests} · ${plural(w.files.length, "file")}`, at: w.at };
  };
  const row = (role: string, dot: Row["dot"], line: string, tone: Tone, section: string, extra: Partial<Row> = {}): Row => {
    const r: Row = { role, dot: stale ? "stale" : dot, line, tone, right: "", spinner: false, review: null, spoken: "", waited: 0,
      pose: dot === "needs" ? "asking" : !stale && (dot === "working" || dot === "assieme") ? "working" : "idle", ...extra };
    const wait = section === "needs you" && r.right && r.right !== "now" ? `, ${r.right.replace("min", r.right === "1 min" ? "minute" : "minutes")}` : "";
    r.spoken = `${role}, ${section}, ${lowerFirst(line)}${r.share ? `, ${r.share}` : ""}${wait}`;
    return r;
  };

  const needs: Row[] = [], working: Row[] = [], done: Row[] = [];
  const here = starting.filter((s) => s.team === map.team);
  // no terminal reports until the first agent is up: a start under way is not a stopped team
  const open = here.filter((s) => !s.done && !s.error);
  // Every agent of a start with a cause failed and none runs: the team didn't start (Paper, 19 Dec), not "stopped"
  const whole = open.length || map.panes.some((p) => p.state !== "exited") ? undefined
    : here.find((s) => s.cause && (s.error || s.cause.kind === "project_missing"));
  const stopped = map.stopped && !open.length && !whole;
  // saved with the team but not started: each starts by itself, in a team that runs
  const toStart = stopped || whole ? [] : (map.waiting ?? []).filter((w) => !map.panes.some((p) => p.role === w.role && p.state !== "exited"));
  const waits = new Set(toStart.map((w) => w.role));
  const startingRoles = new Set<string>(waits);
  // it has started, while others of its team still do
  const up = (r: { role: string; state: string }) => ["running", "already-running"].includes(r.state) && map.panes.some((p) => p.role === r.role && p.state !== "exited");
  // a stopped team's agents have all stopped: no failed start to show; a start under way replaces an earlier one's failure
  for (const s of stopped ? [] : open.length ? open : here) {
    for (const r of s.roles) {
      if (waits.has(r.role)) continue;
      if (!s.done && !s.error) {
        if (!up(r)) startingRoles.add(r.role);
      } else if (s.error || UNSETTLED.includes(r.state)) {
        const live = map.panes.some((p) => p.role === r.role && p.state !== "exited");
        if (live) continue; // a start that failed part-way: the agents that came up stay where they are
        startingRoles.add(r.role);
        needs.push(row(r.role, "needs", `Didn’t start: ${lowerFirst(s.error || r.detail || "it didn’t come up")}`, "needs", "needs you"));
      }
    }
  }
  for (const p of map.panes) {
    if (p.state === "asking") startingRoles.delete(p.role); // its question holds up the start until the person answers
    if (startingRoles.has(p.role)) continue;
    if (p.state === "exited") {
      // a stopped agent of a running team stays, seated, so it can be started again (bug 18); outside agents can't be
      const n = review.get(p.role) ?? null; // its commits still wait for review after it stops
      if (!map.stopped && p.reachable !== false) {
        const r = n ? reviewRow(p.role, n) : { line: "Stopped" };
        done.push(row(p.role, "done", r.line, n ? "ink" : "mute", "done", { ...r, pose: "exited", review: n || null }));
      }
      continue;
    }
    const fix = checking.get(p.role);
    if (p.state === "stuck" && fix && !p.paused_by_fix) {
      working.push(row(p.role, "assieme", "Assieme is helping it", "assieme", "working", { spinner: true }));
      continue;
    }
    const need = needsLine(p, review.has(p.role));
    if (need) {
      needs.push(row(p.role, "needs", need, "needs", "needs you", { right: minutes(p.since_s), waited: p.since_s ?? 0 }));
      continue;
    }
    if (p.state === "at-limit") { // the plan's limit: it waits for the reset, and the person can do nothing about it
      working.push(row(p.role, "limit", p.detail || "Waiting for a limit", "limit", "working"));
      continue;
    }
    const fixedAt = fixedRecently[p.role];
    const fixed = fixedAt ? { line: `Fixed by Assieme at ${fixedAt}`, tone: "fixed" as Tone } : null; // the row draws the done mark
    // only the person can let it in, so it leads; the agent keeps its section and its place
    const held = p.waiting ? { line: "Message held: your unsent text", tone: "held" as Tone } : null;
    const lead = held ?? fixed;
    if (p.state === "working") {
      working.push(row(p.role, "working", lead?.line ?? (p.detail || "Working"), lead?.tone ?? "mute", "working"));
    } else {
      if (p.briefed === false && p.brief_coming) { // its start stopped at a prompt, or it isn't ready: the brief follows
        working.push(row(p.role, "working", held?.line ?? "Hasn’t had its brief yet", held?.tone ?? "mute", "working", { pose: "idle", spinner: false }));
        continue;
      }
      if (p.briefed === false) { // nothing will send it: a fresh start does
        needs.push(row(p.role, "needs", "Hasn’t had its brief. Restart it to start it with one", "needs", "needs you", { pose: "idle" }));
        continue;
      }
      const n = review.get(p.role) ?? null;
      // idle while its parent still works: it waits for work from it, it hasn't finished (a reviewer before the first commit)
      const parent = map.nodes.find((x) => x.role === p.role)?.parent ?? null;
      const busy = map.panes.find((x) => x.role === parent && ["working", "asking", "stuck"].includes(x.state));
      const reported = map.edges.some((e) => e.from === p.role && e.to === parent && e.wakes > 0); // it sent its parent a result
      if (!n && !fixed && busy && !reported) {
        working.push(row(p.role, "working", lead?.line ?? `Waiting for ${parent}`, lead?.tone ?? "mute", "working", { pose: "idle", spinner: false }));
        continue;
      }
      const found = n ? null : findingsLine(p.role);
      const r: Partial<Row> & { line: string } = n ? reviewRow(p.role, n) : found ?? { line: plain(p.detail || "Finished") };
      // a fix's line leads while it is fresh; the review's facts come back after it
      done.push(row(p.role, "done", lead?.line ?? r.line, lead?.tone ?? (n || found ? "ink" : "mute"), "done",
        { ...(lead ? {} : r), at: r.at, review: n || null }));
    }
  }
  for (const s of here) for (const r of s.roles)
    if (!s.done && !s.error && !waits.has(r.role) && !up(r) && !needs.some((x) => x.role === r.role)) working.push(row(r.role, "working", STARTING, "mute", "working", { pose: "idle", spinner: false }));
  for (const w of toStart) working.push(row(w.role, "working", startsOnce(w.for), "mute", "working", { pose: "idle" }));
  needs.sort((a, b) => b.waited - a.waited);
  // changes to review first, in the order they finished; the rest keep their places after them
  const finished = done.filter((r) => r.review).sort((a, b) => (a.at ?? 0) - (b.at ?? 0));
  done.splice(0, done.length, ...finished, ...done.filter((r) => !r.review));

  const toReview = done.filter((r) => r.review).length;
  const teamFailed = whole ? { cause: whole.cause!, error: whole.error, project: whole.project } : null;
  const notStarted = whole ? whole.roles.map((r) => row(r.role, "stale", whole.cause!.kind === "project_missing" ? "Waiting for the project folder"
    : `Didn’t start: ${lowerFirst(whole.error || r.detail || "it didn’t come up")}`, "mute", "not started", { pose: "idle" })) : [];
  if (whole) needs.splice(0, needs.length, ...needs.filter((r) => !whole.roles.some((x) => x.role === r.role)));
  const fixing = map.fixes_today?.checking ?? working.filter((r) => r.spinner).length;
  const fixedToday = map.fixes_today?.fixed ?? 0;
  const failed = map.done.filter((r) => r.outcome === "still_stuck" && r.day === dayKey(now)).length;
  const limited = working.filter((r) => r.tone === "limit").length;
  // at rest until another agent's work or its brief comes: not counted as working
  const resting = working.filter((r) => r.pose === "idle" && r.dot === "working" && r.line !== STARTING).length;
  const busyNow = working.length - limited - resting;
  const startingNow = here.some((s) => !s.done && !s.error) && map.panes.every((p) => p.state === "exited" || startingRoles.has(p.role));
  const n = needs.length;
  const verdict = teamFailed ? "The team didn’t start" : stopped ? "The team has stopped" : startingNow ? "Starting your team"
    : n === 0 ? "No agent needs you" : n === 1 ? "1 agent needs you" : `${n} agents need you`;
  // a finished team with open findings: "2 finished · 4 findings"
  const finishedTeam = openFindings.length > 0 && !stopped && !startingNow && !teamFailed && !n && !working.length ? finishedRows(done).length : 0;
  const counts = teamFailed ? `${plural(notStarted.length, "agent")} not started` : stopped
    ? [map.run && ran(map.run.minutes), map.run && `Assieme fixed ${plural(map.run.fixed, "problem")}`,
       map.run?.tasks_done && plural(map.run.tasks_done, "task") + " done"].filter(Boolean).join(" · ")  // no "0 tasks done" beside finished work
    : startingNow ? ""
    : finishedTeam ? [`${finishedTeam} finished`, toReview && `${toReview} to review`, plural(openFindings.length, "finding")].filter(Boolean).join(" · ")
    : [busyNow && `${busyNow} working`, resting && `${resting} waiting`, limited && `${limited} waiting for a limit`, toReview && `${toReview} to review`]
      .filter(Boolean).join(" · ");
  const at = clock(now);
  const watched = map.panes.filter((p) => p.state !== "exited").length;
  const assieme = teamFailed ? (teamFailed.cause.kind === "project_missing" ? "Assieme looked for the project folder" : null) : stopped ? null
    : startingNow ? `Assieme is starting ${plural(working.length - toStart.length, "agent")}`
    : map.found && !map.run_by_assieme ? `Watching ${plural(watched, "agent")} ›`
    : fixedToday ? `Assieme fixed ${plural(fixedToday, "problem")} today ›`
    : `Assieme is watching, checked at ${at} ›`;
  const note = teamFailed ? (teamFailed.cause.kind === "project_missing" ? `Not found at ${clock(new Date(teamFailed.cause.at))}` : "")
    : stopped || startingNow || !fixedToday ? ""
    : fixing ? `${fixing} checking, checked at ${at}`
    : failed ? `${failed} didn’t work, checked at ${at}`
    : `checked ${at}`;

  const listed = new Set(finished.map((r) => r.role));
  const order = mergeOrder(changes.filter((c) => listed.has(c.role)));
  return { verdict, counts, assieme, note, starting: startingNow, stopped, needs, working: grouped(map, working, "working"),
    done: grouped(map, done, "done"), stale, toReview, order, failed: teamFailed, notStarted };
}

/** With groups, rows nest by group; a group's summary leads with Assieme's work, and one it is fixing opens. */
function grouped(map: TeamMap, rows: Row[], section: "working" | "done"): (Row | Group)[] {
  if (!map.groups) return rows;
  const out: (Row | Group)[] = [];
  const taken = new Set<string>();
  for (const g of map.groups) {
    const mine = rows.filter((r) => g.roles.includes(r.role));
    if (!mine.length) continue;
    mine.forEach((r) => taken.add(r.role));
    // the lead's own row first: the one the group is named after, else one the others in it report to
    const rank = (r: Row) => (r.role === g.name ? 0 : map.nodes.some((n) => n.parent === r.role && g.roles.includes(n.role)) ? 1 : 2);
    mine.sort((a, b) => rank(a) - rank(b));
    const fixing = mine.filter((r) => r.spinner).length;
    const review = mine.filter((r) => r.review).length;
    const rest = section === "working" ? `${mine.length} working`
      : [review && `${review} to review`, mine.length - review && `${mine.length - review} done`].filter(Boolean).join(" · ");
    out.push({ name: g.name, summary: [fixing && `Assieme fixing ${fixing}`, rest].filter(Boolean).join(" · "), fixing, open: fixing > 0, rows: mine });
  }
  return [...out, ...rows.filter((r) => !taken.has(r.role))];
}
