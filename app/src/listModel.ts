// The list's rules (spec "The list", "Which state goes where"): which agent sits under Needs you, Working or Done, in
// what words. Pure, so every rule is a unit test; AgentList only draws what this returns.
import type { ActivityRow, CutOffTeam, Pane, ReviewWaiting, StartCause, Starting, TeamFinding, TeamMap, WaitFor } from "./bridge";
import { isOpen } from "./findingText";
import { kindName } from "./kinds";
import { mergeOrder, shares, type Change, type Step } from "./mergeOrder";
import { clock, lowerFirst, passes, plural, didNotFinish, tokens } from "./format";
import { returnReason } from "./NeedsCards";

export type Tone = "needs" | "assieme" | "fixed" | "mute" | "ink" | "limit" | "held";
export type Row = {
  role: string;
  dot: "needs" | "working" | "assieme" | "done" | "limit" | "stale";
  line: string; tone: Tone;  // a name in it stands between backticks
  right: string;            // "12 min" (needs you), "4 min" (fixing), "" otherwise
  spinner: boolean;          // Assieme checking
  review: number | null;     // commits to review
  spoken: string;            // aria-label, e.g. "planner, needs you, asking: flag or main?, 12 minutes"
  pose: string;              // the musician's state: "asking" raises a hand, "working" plays, anything else rests
  waited: number;            // seconds the person has kept it waiting (needs you), for ordering and the first selection
  share?: string;            // Done: "shares `launch.rs`", after the line in the note colour
  findings?: string;         // Done: the line is about open findings and opens them; its button's name
  at?: number;               // Done: when its last change was made, for the finish order
  asks?: boolean;            // Paused: the question about its limit is still open
};
export type Group = { name: string; summary: string; fixing: number; open: boolean; rows: Row[] };
export type ListModel = {
  starting: boolean;         // every agent still starting
  startingCount: number;     // how many start: none that has merged or stopped earlier
  stopped: boolean;          // no agent runs and none is starting
  needs: Row[]; working: (Row | Group)[]; done: (Row | Group)[];
  /** Paused until midnight, by the team's daily limit or by the person's own choice; `asks`: the limit's question is open. */
  paused: Row[];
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

/** Why a start failed, after "Didn't start: ". A coding agent keeps its capital. */
const didntStart = (why: string) => `Didn’t start: ${lowerFirst(why).replace(/ on this Mac\.?$/, "")}`;

/** The agents that didn't come back; one whose terminal runs again is newer than the list. */
export const missing = (cut: CutOffTeam | undefined, panes: Pane[]) =>
  (cut?.agents ?? []).filter((a) => !panes.some((p) => p.role === a.role && p.live));

/** What an agent that hasn't started waits for, in the brain's words (`waits_for`). */
export const startsOnce = (w: WaitFor) => w.kind === "docker" ? "Starts once Docker is running and its container is built"
  : `Starts once ${kindName(w.agent)} is signed in`;

/** ", 2 subagents": those that run now, after what the agent is doing. */
function withSubagents(p: Pane) {
  const n = p.subagents?.filter((s) => s.state === "running").length;
  return n ? `, ${plural(n, "subagent")}` : "";
}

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
  if (p.waiting) return "Message held"; // as its row
  if (p.settling) return "Stopped"; // as its row
  if (review) return "To review";
  if (p.state === "working") return "Working";
  if (p.state === "waiting") return "Has work waiting"; // as needsLine
  if (p.state === "exited") return "Stopped";
  return p.briefed === false ? "Hasn’t had its brief" : p.dismissed ? "Question dismissed" : "Finished";
}

/** Paused at a daily limit with no coral row: the whole team is, or the person keeps this agent paused. */
export const quietPause = (p: Pane) => !!p.fix?.budget && (p.fix.budget === "*" || !!p.fix.kept);

/** Idle while its parent still works: it waits for work from it, it hasn't finished (a reviewer before the first commit). */
export function waitsForParent(p: Pane, map: TeamMap): string | null {
  const parent = map.nodes.find((x) => x.role === p.role)?.parent ?? null;
  const busy = map.panes.some((x) => x.role === parent && ["working", "asking", "stuck"].includes(x.state));
  const reported = map.edges.some((e) => e.from === p.role && e.to === parent && e.wakes > 0); // it sent its parent a result
  return busy && !reported ? parent : null;
}

/** `review`: commits waiting for the person's review; that work stays under Done (decision D2). */
function needsLine(p: Pane, review: boolean): string | null {
  if (p.signed_out) return p.briefed === false ? didntStart(`${kindName(p.agent)} isn’t signed in`) : `${kindName(p.agent)} isn’t signed in`;
  if (p.fix?.budget) return p.fix.limit ? `Paused at its ${tokens(p.fix.limit)} limit` : "Paused at its daily limit";
  if (p.fix?.pause?.memory) return "Paused: its memory fills up";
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
export const teamFinished = (m: ListModel) => !m.stopped && !m.starting && !m.failed && !m.needs.length && !m.paused.length && !m.working.length && finishedRows(m.done).length > 0;

export function listModel(map: TeamMap, waiting: ReviewWaiting[], starting: Starting[], fixedRecently: Record<string, string>,
  now: Date = new Date(), findings: TeamFinding[] = [], narrow = false, cut?: CutOffTeam,
  /** When this window merged an agent's work: role → "HH:MM". */ merged: Record<string, string> = {}): ListModel {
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
  /** A change to review in its row: its size, unless tests failed or it shares a file with another one. */
  const reviewRow = (role: string, n: number): Partial<Row> & { line: string } => {
    const w = mine.find((x) => x.role === role)!;
    const all = { line: `${plural(n, "change")} to review ›`, at: w.at };
    if (!w.files) return all; // an older brain
    const t = w.tests;
    const file = shares(changes.find((c) => c.role === role)!, changes);
    const share = file ? `shares ${file}` : undefined;
    if (t?.state !== "bad" || didNotFinish(t)) return share ? { line: passes(t) ? "Tests passed" : plural(n, "change"), share, at: w.at } : all;
    if (t.failed && t.passed !== null) return { line: `${t.failed} of ${t.failed + t.passed} tests failed`, share, at: w.at };
    const failed = t.failed ? `${plural(t.failed, "test")} failed` : "Tests failed";
    return { line: share ? failed : `${failed} · ${plural(w.files.length, "file")}`, share, at: w.at };
  };
  const row = (role: string, dot: Row["dot"], line: string, tone: Tone, section: string, extra: Partial<Row> = {}): Row => {
    const r: Row = { role, dot: stale ? "stale" : dot, line, tone, right: "", spinner: false, review: null, spoken: "", waited: 0,
      pose: dot === "needs" ? "asking" : !stale && (dot === "working" || dot === "assieme") ? "working" : "idle", ...extra };
    const wait = section === "needs you" && r.right && r.right !== "now" ? `, ${r.right.replace("min", r.right === "1 min" ? "minute" : "minutes")}` : "";
    r.spoken = plain(`${role}, ${section}, ${lowerFirst(line)}${r.share ? `, ${r.share}` : ""}${wait}`);
    return r;
  };

  const needs: Row[] = [], working: Row[] = [], paused: Row[] = [], done: Row[] = [];
  const gone = missing(cut, map.panes);
  const isGone = (role: string) => gone.some((a) => a.role === role);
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
      if (waits.has(r.role) || isGone(r.role)) continue;
      if (!s.done && !s.error) {
        if (!up(r)) startingRoles.add(r.role);
      } else if (s.error || UNSETTLED.includes(r.state)) {
        const live = map.panes.some((p) => p.role === r.role && p.state !== "exited");
        if (live) continue; // a start that failed part-way: the agents that came up stay where they are
        startingRoles.add(r.role);
        const waited = s.done_at ? Math.max(0, now.getTime() / 1000 - s.done_at) : null;
        needs.push(row(r.role, "needs", didntStart(s.error || r.detail || "it didn’t come up"), "needs", "needs you", { right: minutes(waited), waited: waited ?? 0 }));
      }
    }
  }
  for (const p of map.panes) {
    if (isGone(p.role)) continue;
    if (p.state === "asking") startingRoles.delete(p.role); // its question holds up the start until the person answers
    if (startingRoles.has(p.role)) continue;
    if (p.state === "exited") {
      // a stopped agent of a running team stays, seated, so it can be started again (bug 18); outside agents can't be
      const n = review.get(p.role) ?? null; // its commits still wait for review after it stops
      if (!map.stopped && p.reachable !== false) {
        const r = n ? reviewRow(p.role, n) : { line: merged[p.role] ? `Merged at ${merged[p.role]}` : "Stopped" };
        done.push(row(p.role, "done", r.line, n ? "ink" : "mute", "done", { ...r, pose: "exited", review: n || null }));
      }
      continue;
    }
    const fix = checking.get(p.role);
    if (p.state === "stuck" && fix && !p.paused_by_fix) {
      working.push(row(p.role, "assieme", "Assieme is helping it", "assieme", "working", { spinner: true }));
      continue;
    }
    if (quietPause(p)) {
      const whose = p.fix!.budget === "*" ? "the team’s limit" : p.fix!.limit ? `its ${tokens(p.fix!.limit)} limit` : "its daily limit";
      paused.push(row(p.role, "done", `Until midnight, at ${whose}`, "mute", "paused", { asks: !p.fix!.kept }));
      continue;
    }
    const need = needsLine(p, review.has(p.role));
    if (need) {
      needs.push(row(p.role, "needs", need, "needs", "needs you", { right: minutes(p.since_s), waited: p.since_s ?? 0 }));
      continue;
    }
    if (p.state === "at-limit") { // the plan's limit: it waits for the reset, and the person can do nothing about it
      working.push(row(p.role, "limit", plain(p.detail || "Waiting for a limit"), "limit", "working"));
      continue;
    }
    const fixedAt = fixedRecently[p.role];
    const fixed = fixedAt ? { line: `Fixed by Assieme at ${fixedAt}`, tone: "fixed" as Tone } : null; // the row draws the done mark
    // only the person can let it in, so it leads; the agent keeps its section and its place
    const held = p.waiting ? { line: "Message held: your unsent text", tone: "held" as Tone } : null;
    const settling = p.settling ? { line: "Stopped, `steward` is settling it", tone: "held" as Tone } : null;
    const lead = held ?? fixed ?? settling;
    if (p.state === "working") {
      working.push(row(p.role, "working", lead?.line ?? (p.reading ? `Reading \`${p.reading}\`’s changes` : plain(p.detail || "Working")) + withSubagents(p), lead?.tone ?? "mute", "working"));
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
      const parent = waitsForParent(p, map);
      if (!n && !fixed && (settling || parent)) {
        working.push(row(p.role, "working", lead?.line ?? `Waiting for ${parent}`, lead?.tone ?? "mute", "working", { pose: "idle", spinner: false }));
        continue;
      }
      const found = n ? null : findingsLine(p.role);
      const r: Partial<Row> & { line: string } = n ? reviewRow(p.role, n) : found ?? { line: plain(p.detail || (p.dismissed ? "Question dismissed" : "Finished")) };
      // a fix's line leads while it is fresh; the review's facts come back after it
      done.push(row(p.role, "done", lead?.line ?? r.line, lead?.tone ?? (n || found ? "ink" : "mute"), "done",
        { ...(lead ? {} : r), at: r.at, review: n || null }));
    }
  }
  for (const s of here) for (const r of s.roles)
    if (!s.done && !s.error && !waits.has(r.role) && !up(r) && !isGone(r.role) && !needs.some((x) => x.role === r.role)) working.push(row(r.role, "working", STARTING, "mute", "working", { pose: "idle", spinner: false }));
  for (const w of toStart) working.push(row(w.role, "working", startsOnce(w.for), "mute", "working", { pose: "idle" }));
  needs.sort((a, b) => b.waited - a.waited);
  // before them the agents that didn't come back: no wait is known, and none of them can go on by itself
  needs.unshift(...gone.map((a) => row(a.role, "needs", returnReason(a), "needs", "needs you")));
  // changes to review first, in the order they finished; the rest keep their places after them
  const finished = done.filter((r) => r.review).sort((a, b) => (a.at ?? 0) - (b.at ?? 0));
  done.splice(0, done.length, ...finished, ...done.filter((r) => !r.review));

  const toReview = done.filter((r) => r.review).length;
  const teamFailed = whole ? { cause: whole.cause!, error: whole.error, project: whole.project } : null;
  const notStarted = whole ? whole.roles.map((r) => row(r.role, "stale", whole.cause!.kind === "project_missing" ? "Waiting for the project folder"
    : didntStart(whole.error || r.detail || "it didn’t come up"), "mute", "not started", { pose: "idle" })) : [];
  if (whole) needs.splice(0, needs.length, ...needs.filter((r) => !whole.roles.some((x) => x.role === r.role)));
  const startingNow = here.some((s) => !s.done && !s.error) && map.panes.every((p) => p.state === "exited" || startingRoles.has(p.role));
  const listed = new Set(finished.map((r) => r.role));
  const order = mergeOrder(changes.filter((c) => listed.has(c.role)));
  return { starting: startingNow, startingCount: startingRoles.size, stopped, needs, paused, working: grouped(map, working, "working"),
    done: grouped(map, done, "done"), stale, toReview, order, failed: teamFailed, notStarted };
}

/** With groups, rows nest by group; a group's summary ends with Assieme's work, and one it is helping opens. */
function grouped(map: TeamMap, rows: Row[], section: "working" | "done"): (Row | Group)[] {
  if (!map.groups) return rows;
  const out: (Row | Group)[] = [];
  const taken = new Set<string>();
  for (const g of map.groups) {
    const mine = rows.filter((r) => g.roles.includes(r.role));
    if (!mine.length) continue;
    // a group of one agent has nothing to fold
    if (map.panes.filter((p) => g.roles.includes(p.role)).length === 1) continue;
    mine.forEach((r) => taken.add(r.role));
    // the lead's own row first: the one the group is named after, else one the others in it report to
    const rank = (r: Row) => (r.role === g.name ? 0 : map.nodes.some((n) => n.parent === r.role && g.roles.includes(n.role)) ? 1 : 2);
    const first = (r: Row) => (r.review ? 0 : 1); // changes to review before the lead
    mine.sort((a, b) => first(a) - first(b) || rank(a) - rank(b));
    const fixing = mine.filter((r) => r.spinner).length;
    const review = mine.filter((r) => r.review).length;
    const rest = section === "working" ? mine.length > fixing && `${mine.length - fixing} working`
      : [review && `${review} to review`, mine.length - review && `${mine.length - review} done`].filter(Boolean).join(" · ");
    out.push({ name: g.name, summary: [rest, fixing && `${fixing} being helped`].filter(Boolean).join(" · "), fixing, open: fixing > 0, rows: mine });
  }
  const all = [...out, ...rows.filter((r) => !taken.has(r.role))];
  const waits = (x: Row | Group) => (isGroup(x) ? x.rows.some((r) => r.review) : !!x.review);
  return [...all.filter(waits), ...all.filter((x) => !waits(x))];
}
