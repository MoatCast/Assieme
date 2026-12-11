// The list's rules (spec "The list", "Which state goes where"): which agent sits under Needs you, Working or Done, in
// what words, and the three-line heading. Pure, so every rule is a unit test; AgentList only draws what this returns.
import type { ActivityRow, Pane, ReviewWaiting, Starting, TeamMap } from "./bridge";

export type Tone = "needs" | "assieme" | "fixed" | "mute" | "ink" | "limit";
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
};

/** Tokens as Paper writes them: 10M, 38K. */
export function tokens(n: number) {
  if (n >= 1e6) return `${(n / 1e6).toFixed(1).replace(/\.0$/, "")}M`; // 10M, as Paper writes it
  if (n >= 1e3) return `${Math.round(n / 1e3)}K`;
  return String(n);
}

/** Today as the brain writes a row's day: fix rows of earlier days are history, not "today". */
export const today = (d = new Date()) =>
  `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;

export const isGroup = (x: Row | Group): x is Group => "rows" in x;

/** A starting agent has settled when its state is none of these (as the Team tab read it). */
const UNSETTLED = ["needs-you", "not-reporting", "exited", "failed"];

const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;
const lowerFirst = (s: string) => s.charAt(0).toLowerCase() + s.slice(1);
const minutes = (s: number | null) => (s === null ? "" : s < 60 ? "now" : `${Math.round(s / 60)} min`);

/** "Ran 3 h 12 min" */
export function ran(min: number) {
  const h = Math.floor(min / 60);
  return h ? `Ran ${h} h ${min % 60} min` : `Ran ${min} min`;
}

/** What Assieme asked the agent, in its words: "Asked builder-3 to try another way" → "try another way". */
function askedTo(fix: ActivityRow, role: string) {
  const m = new RegExp(`^asked ${role.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")} to (.+)$`, "i").exec(fix.title.trim());
  return m ? m[1].replace(/\.$/, "") : "checking its fix";
}

/** The question in a few words: its first sentence, cut at 40 characters. */
function short(q: string) {
  const first = q.split(/(?<=[?.!])\s/)[0].trim();
  return first.length > 40 ? `${first.slice(0, 39).trimEnd()}…` : first;
}

/** `review`: commits waiting for the person's review; that work stays under Done (decision D2). */
function needsLine(p: Pane, review: boolean): string | null {
  if (p.fix?.budget) return "Paused at the daily limit";
  if (p.paused_by_fix || p.fix?.pause) return "Paused: Assieme’s fix didn’t work";
  if (p.state === "asking") return p.fix ? `Asking: ${lowerFirst(short(p.fix.text))}` : "Asking you";
  if (p.state === "stuck") return p.fix?.text || p.detail || "Seems stuck";
  if (p.state === "waiting" && !review) return "Has work waiting"; // the brain counts it as needs you
  return null;
}

/** Why this agent's start failed, or null (a whole start that failed names every agent in it). */
export function failedStart(starting: Starting[], team: string, role: string, panes: Pane[]): { reason: string } | null {
  for (const s of starting) {
    if (s.team !== team) continue;
    const r = s.roles.find((x) => x.role === role);
    if (!r) continue;
    const live = panes.some((p) => p.role === role && p.state !== "exited");
    if (live) return null; // it came up, even if the start failed for another agent
    if (s.error) return { reason: s.error };
    if (s.done && UNSETTLED.includes(r.state)) return { reason: r.detail || "It didn't come up." };
  }
  return null;
}

export function listModel(map: TeamMap, waiting: ReviewWaiting[], starting: Starting[], fixedRecently: Record<string, string>,
  now: Date = new Date()): ListModel {
  const stale = !!map.unreachable;
  const checking = new Map<string, ActivityRow>();
  for (const r of map.done) if (r.agent && r.outcome === "checking" && !checking.has(r.agent)) checking.set(r.agent, r);
  const review = new Map(waiting.filter((w) => w.team === map.team).map((w) => [w.role, w.ahead]));
  const row = (role: string, dot: Row["dot"], line: string, tone: Tone, section: string, extra: Partial<Row> = {}): Row => {
    const r: Row = { role, dot: stale ? "stale" : dot, line, tone, right: "", spinner: false, review: null, spoken: "", waited: 0,
      pose: dot === "needs" ? "asking" : !stale && (dot === "working" || dot === "assieme") ? "working" : "idle", ...extra };
    const wait = section === "needs you" && r.right && r.right !== "now" ? `, ${r.right.replace("min", "minutes")}` : "";
    r.spoken = `${role}, ${section}, ${lowerFirst(line)}${wait}`;
    return r;
  };

  const needs: Row[] = [], working: Row[] = [], done: Row[] = [];
  const here = starting.filter((s) => s.team === map.team);
  // no terminal reports until the first agent is up: a start under way is not a stopped team
  const open = here.filter((s) => !s.done && !s.error);
  const stopped = map.stopped && !open.length;
  const startingRoles = new Set<string>();
  // a stopped team's agents have all stopped: no failed start to show; a start under way replaces an earlier one's failure
  for (const s of stopped ? [] : open.length ? open : here) {
    for (const r of s.roles) {
      if (!s.done && !s.error) {
        startingRoles.add(r.role);
      } else if (s.error || UNSETTLED.includes(r.state)) {
        const live = map.panes.some((p) => p.role === r.role && p.state !== "exited");
        if (live) continue; // a start that failed part-way: the agents that came up stay where they are
        startingRoles.add(r.role);
        needs.push(row(r.role, "needs", `Didn’t start: ${lowerFirst(s.error || r.detail || "it didn’t come up")}`, "needs", "needs you"));
      }
    }
  }
  for (const p of map.panes) {
    if (startingRoles.has(p.role)) continue;
    if (p.state === "exited") {
      // a stopped agent of a running team stays, seated, so it can be started again (bug 18); outside agents can't be
      const n = review.get(p.role) ?? null; // its commits still wait for review after it stops
      if (!map.stopped && p.reachable !== false)
        done.push(row(p.role, "done", n ? plural(n, "change") + " to review ›" : "Stopped", n ? "ink" : "mute", "done", { pose: "exited", review: n || null }));
      continue;
    }
    const fix = checking.get(p.role);
    if (p.state === "stuck" && fix && !p.paused_by_fix) {
      working.push(row(p.role, "assieme", `Assieme: ${askedTo(fix, p.role)}`, "assieme", "working", { spinner: true }));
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
    const fixed = fixedAt ? { line: `✓ Fixed by Assieme at ${fixedAt}`, tone: "fixed" as Tone } : null;
    if (p.state === "working") {
      working.push(row(p.role, "working", fixed?.line ?? (p.detail || "Working"), fixed?.tone ?? "mute", "working"));
    } else {
      if (p.briefed === false && p.brief_coming) { // its start stopped at a prompt, or it isn't ready: the brief follows
        working.push(row(p.role, "working", "Hasn’t had its brief yet", "mute", "working", { pose: "idle", spinner: false }));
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
        working.push(row(p.role, "working", `Waiting for ${parent}`, "mute", "working", { pose: "idle", spinner: false }));
        continue;
      }
      const line = fixed?.line ?? (n ? plural(n, "change") + " to review ›" : p.detail || "Finished");
      done.push(row(p.role, "done", line, fixed?.tone ?? (n ? "ink" : "mute"), "done", { review: n || null }));
    }
  }
  for (const s of here) for (const r of s.roles)
    if (!s.done && !s.error && !needs.some((x) => x.role === r.role)) working.push(row(r.role, "working", "Starting…", "mute", "working", { pose: "idle", spinner: false }));
  needs.sort((a, b) => b.waited - a.waited);

  const toReview = done.filter((r) => r.review).length;
  const fixing = map.fixes_today?.checking ?? working.filter((r) => r.spinner).length;
  const fixedToday = map.fixes_today?.fixed ?? 0;
  const failed = map.done.filter((r) => r.outcome === "still_stuck" && r.day === today(now)).length;
  const limited = working.filter((r) => r.tone === "limit").length;
  const startingNow = here.some((s) => !s.done && !s.error) && map.panes.every((p) => p.state === "exited" || startingRoles.has(p.role));
  const n = needs.length;
  const verdict = stopped ? "The team has stopped" : startingNow ? "Starting your team"
    : n === 0 ? "No agent needs you" : n === 1 ? "1 agent needs you" : `${n} agents need you`;
  const counts = stopped
    ? [map.run && ran(map.run.minutes), map.run && `Assieme fixed ${plural(map.run.fixed, "problem")}`,
       map.run?.tasks_done && plural(map.run.tasks_done, "task") + " done"].filter(Boolean).join(" · ")  // no "0 tasks done" beside finished work
    : startingNow ? ""
    : [working.length - limited && `${working.length - limited} working`, limited && `${limited} waiting for a limit`, toReview && `${toReview} to review`]
      .filter(Boolean).join(" · ");
  const at = `${String(now.getHours()).padStart(2, "0")}:${String(now.getMinutes()).padStart(2, "0")}`;
  const watched = map.panes.filter((p) => p.state !== "exited").length;
  const assieme = stopped ? null
    : startingNow ? `Assieme is starting ${plural(working.length, "agent")}`
    : map.found && !map.run_by_assieme ? `Watching ${plural(watched, "agent")} ›`
    : fixedToday ? `Assieme fixed ${plural(fixedToday, "problem")} today ›`
    : `Assieme is watching, checked at ${at} ›`;
  const note = stopped || startingNow || !fixedToday ? ""
    : fixing ? `${fixing} checking, checked at ${at}`
    : failed ? `${failed} didn’t work, checked at ${at}`
    : `checked ${at}`;

  return { verdict, counts, assieme, note, starting: startingNow, stopped, needs, working: grouped(map, working, "working"), done: grouped(map, done, "done"), stale };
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

/** "a", "a and b", "a, b and c". */
export const and = (xs: string[]) => (xs.length < 2 ? xs.join("") : `${xs.slice(0, -1).join(", ")} and ${xs[xs.length - 1]}`);
