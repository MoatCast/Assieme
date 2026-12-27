// The live demo. Answers every request the real Assieme window makes, from a made-up team and a short story that waits for
// the visitor at each of the five clicks (guide.ts).
import { mockIPC, mockWindows } from "@mocks";
import { JOBS, KINDS, TABLE } from "./roles";
import PRACTICES from "./practices.json"; // made from runtime/crates/assieme-brain/assets/practices.toml: make it again when the rules change
import { version } from "@app-package";

const TEAM = "bookshop", PROJECT = "/Users/you/bookshop";
// One clock for the story and the app: each second of the story is 20 on screen, so the bars, marks and times agree.
// It moves ahead only as the app asks for the team (catchUp): in between it runs normally, for the app's short waits.
const SPEED = 20, RealDate = Date, t0 = Date.now();
let skipped = 0; // seconds jumped over, or below zero: seconds waited for the visitor
let hold = 2; // the story stops here until the next click
const t = () => {
  const s = (RealDate.now() - t0) / 1000 + skipped;
  if (s > hold) skipped -= s - hold;
  return Math.min(s, hold);
};
const secs = (s: number) => Math.round(s * SPEED);
const ms = (s: number) => t0 + s * SPEED * 1000;
let ahead = 0;
const catchUp = () => { if (answeredAt === null || sinceAnswer() > 6) ahead = Math.round(ms(t())) - RealDate.now(); }; // not while an answer can be undone
window.Date = class extends RealDate {
  constructor(...a: any[]) { super(...((a.length ? a : [RealDate.now() + ahead]) as [number])); }
  static now() { return RealDate.now() + ahead; }
} as DateConstructor;
let answeredAt: number | null = null, answer = "", mergedAt: number | null = null;
const missing = new Set<string>();
// The visitor may open every page. An action that needs a real Mac is refused with this sentence, which the app shows where it shows any error.
const NEEDS_MAC = "This needs the Mac app. The demo has one example team.";
// The next click of the visitor, or null while the team works. guide.ts calls open() and go() after two of the clicks.
export type Click = "answer" | "open" | "continue" | "review" | "end";
let opened = false, went = false;
const to = (s: number) => { skipped += Math.max(0, answeredAt! + s - t()); };
export const story = {
  next: (): Click | null => mergedAt !== null ? "end" : answeredAt === null ? "answer" : went ? "review" : opened ? "continue" : sinceAnswer() > 5 ? "open" : null,
  open: () => { opened = true; to(9); }, // builder-1 has read Assieme's message
  go: () => { went = true; hold = answeredAt! + 45; to(44); },
  get question() { return QUESTION.text; },
  missing, // what the app asked for and this file does not know
};

// the story, in seconds. The question has been asked when the demo opens, and the rest counts from the answer.
let STUCK = 1e9, HELPED = 1e9, MOVING = 1e9, TESTED = 1e9;
const ASKS = -5, DONE_AFTER = 22, CHECKS_AFTER = 26, REVIEWED_AFTER = 32, ALL_AFTER = 36, HELD = -20, B1_AFTER = 18;
const afterAnswer = () => { const a = answeredAt!; HELPED = a + 4; STUCK = HELPED - 30; MOVING = a + 13; TESTED = a + 17; hold = a + 11; };
const sinceAnswer = () => (answeredAt === null ? -1 : t() - answeredAt);
const finished = () => sinceAnswer() > DONE_AFTER;
const reviewed = () => sinceAnswer() > REVIEWED_AFTER;
const checking = () => sinceAnswer() > CHECKS_AFTER && !reviewed(); // the tester checks what the reviewer found
const allDone = () => sinceAnswer() > ALL_AFTER;

const pad = (n: number) => String(n).padStart(2, "0");
const at = (s: number) => { const d = new Date(ms(s)); return `${pad(d.getHours())}:${pad(d.getMinutes())}`; };
const day = () => { const d = new Date(); return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`; };
const tomorrow = () => new Date(ms(mergedAt ?? t()) + 24 * 3600_000).toISOString();
const SENT = "assieme: you have had no saved edit or passing test for a while. Try a different approach, or say what is blocking you."; // live.rs NO_PROGRESS_NUDGE

const ROLES = [
  { role: "planner", agent: "claude", musician: "piano", palette: 0 },
  { role: "builder-1", agent: "claude", musician: "violin", palette: 0 },
  { role: "builder-2", agent: "codex", musician: "cello", palette: 0 },
  { role: "tester", agent: "claude", musician: "timpani", palette: 0 },
  { role: "reviewer", agent: "codex", musician: "reviewer", palette: 0 },
] as const;

const QUESTION = { id: "q1", ask: "question", text: "Should a discount code work in capitals and small letters alike?", buttons: [
  { id: "yes", label: "Yes, both work", kind: "answer" }, { id: "no", label: "No, exact match", kind: "answer" }, { id: "r", label: "Reply", kind: "reply" }] };

// the tester has two parts of the checkout tried side by side
const SUBAGENTS = [{ task: "Try the basket on a phone screen", state: "running", seconds: 140 }, { task: "Read the checkout pages", state: "done", seconds: 95 }];

function pane(role: string, agent: string) {
  const s = t();
  const p = { role, agent, address: `t-${role}`, session: "assieme", reachable: true, command: null, live: true, briefed: true, fix: null as any, state: "working", since_s: secs(s), detail: "Working" };
  if (role === "planner") return allDone() ? { ...p, state: "idle", since_s: secs(sinceAnswer() - ALL_AFTER), detail: "Finished" } : { ...p, detail: "Following the reports" };
  if (role === "builder-1") {
    if (s > HELPED - 0.5 && s < MOVING) return { ...p, state: "stuck", since_s: secs(s - STUCK), detail: "No saved edit or passing test", why: "No saved edit or passing test." };
    if (finished()) return { ...p, state: "idle", since_s: secs(sinceAnswer() - B1_AFTER), detail: "Finished" };
    return { ...p, detail: s < MOVING ? "Running npm test" : "Fixing the date in the test" };
  }
  if (role === "builder-2") {
    if (answeredAt === null) return { ...p, state: "asking", since_s: secs(s - ASKS), detail: QUESTION.text, fix: QUESTION, key: "q1" };
    if (mergedAt !== null) return { ...p, live: false, state: "exited", since_s: secs(t() - mergedAt), detail: "Stopped" }; // a merge stops the agent
    if (finished()) return { ...p, state: "idle", since_s: secs(sinceAnswer() - DONE_AFTER), detail: "Finished" };
    return { ...p, detail: "Finishing the discount codes" };
  }
  if (role === "tester" && checking()) return { ...p, detail: "Checking a finding from reviewer" };
  if (role === "tester" && reviewed()) return { ...p, state: "idle", since_s: secs(sinceAnswer() - REVIEWED_AFTER), detail: "Finished" };
  if (role === "tester") return s > TESTED ? { ...p, state: "idle", since_s: secs(s - TESTED), detail: "The checkout works" } : { ...p, detail: "Trying the checkout", subagents: SUBAGENTS };
  if (reviewed()) return { ...p, state: "idle", since_s: secs(sinceAnswer() - REVIEWED_AFTER), detail: "Finished" };
  return finished() ? { ...p, detail: "Reading builder-2’s changes", reading: "builder-2" } : { ...p, state: "idle", detail: "Waiting for work" };
}

function activity() {
  const rows: any[] = [], s = t();
  if (s > HELPED) {
    const ok = s > MOVING;
    rows.push({ id: "f1", at: at(HELPED), day: day(), title: "Asked builder-1 to try another way", reason: "It had no saved edit or passing test for 10 min.", by: "auto", ok: true,
      action: "nudge", undo: null, agent: "builder-1", outcome: ok ? "fixed" : "checking", outcome_at: ok ? at(MOVING) : null, check_until: at(HELPED + 600 / SPEED),
      measured: { minutes: 10, what: "no saved edit or passing test", tokens: null }, problem: "stuck", sent: SENT, team: TEAM, kind: "fix" });
  }
  rows.unshift({ id: "f2", at: at(HELD), day: day(), title: "Held planner's routine notes until reviewer was free", reason: "9% of today's tokens went on these wake-ups.", by: "auto", ok: true,
    action: "quiet", undo: null, agent: "planner to reviewer", from: "planner", held_for: "reviewer", held_until: finished() ? at(answeredAt! + DONE_AFTER) : null, outcome: "fixed", outcome_at: at(HELD), check_until: null,
    measured: { what: "Repeated wake-ups with no work", minutes: null, tokens: null }, problem: null, team: TEAM, kind: "fix" });
  if (answeredAt !== null) rows.unshift({ id: "a1", at: at(answeredAt), day: day(), title: `Answered builder-2: ${answer}`, reason: QUESTION.text, by: "you", ok: true, action: "answer", undo: null,
    agent: "builder-2", outcome: null, outcome_at: null, check_until: null, measured: null, problem: null, team: TEAM, kind: "answer",
    undo_ended: sinceAnswer() > 5 ? `builder-2 read it at ${at(answeredAt + 5)}.` : null });
  if (mergedAt !== null) rows.unshift({ id: "m1", at: at(mergedAt), day: day(), title: "Merged builder-2’s work into main", reason: "", by: "you", ok: true, action: "merge",
    undo: { label: "Undo" }, undo_until: tomorrow(), agent: "builder-2", outcome: null, outcome_at: null, check_until: null, measured: null, problem: null, team: TEAM, kind: "merge" });
  return rows;
}

const day0 = t0 - 21 * 60000; // the team started 21 minutes before the story
const edge = (from: string, to: string, wakes: number) => ({ from, to, wakes, empty: 0, noisy: null });
function map() {
  const panes = ROLES.map((r) => pane(r.role, r.agent)), done = activity().filter((r) => r.by === "auto");
  const need = panes.filter((p) => p.state === "asking").length;
  return { team: TEAM, found: false, stopped: false, title: need ? "1 agent needs you" : "All quiet", subtitle: "", panes, strip: [],
    nodes: panes.map((p) => ({ role: p.role, state: p.state, since_s: p.since_s, agent: p.agent, parent: p.role === "planner" ? null : "planner", group: null })),
    edges: [edge("planner", "builder-1", 2), edge("planner", "builder-2", 2), edge("planner", "tester", 1), ...(t() > TESTED ? [edge("tester", "planner", 1)] : []), { ...edge("planner", "reviewer", 3), empty: 3 }, ...(sinceAnswer() > B1_AFTER ? [edge("builder-1", "planner", 1)] : []), ...(finished() ? [edge("builder-2", "reviewer", 1), edge("builder-2", "planner", 1)] : []), ...(sinceAnswer() > CHECKS_AFTER ? [edge("reviewer", "tester", 1)] : []), ...(reviewed() ? [edge("reviewer", "planner", 1), edge("tester", "reviewer", 1)] : [])],
    waits: [], groups: null, tips: [], done, fixes_today: { fixed: done.filter((r) => r.outcome === "fixed").length, checking: done.filter((r) => r.outcome === "checking").length },
    run: null, open_tasks: 3 - (mergedAt !== null ? 1 : 0) - (t() > TESTED ? 1 : 0), running_min: Math.floor((Date.now() - day0) / 60000), started_ms: day0, last_at: activity()[0]?.at ?? null, last_day: activity()[0]?.day ?? null,
    spend: null, limits: {}, shares: {}, spend_ready: true, budget: { limit: 6_000_000, allowed: null, used: Math.round(900_000 + t() * 14_000), agents: {}, warn_at: null, at_limit: "pause" } };
}

const when = (s: number) => new Date(ms(s)).toISOString();
function spans(role: string) {
  // "waiting" is the chart's "Waiting for you"; time an agent spends idle has no span
  const START = (day0 - t0) / 1000 / SPEED;
  type Cut = [number, "busy" | "waiting" | null];
  const a = answeredAt, after = (c: Cut[]) => (a === null ? [] : c);
  const cuts: Cut[] = role === "planner" ? [[START, "busy"], ...after([[a! + ALL_AFTER, null]])]
    : role === "builder-1" ? [[START + 3, "busy"], ...after([[a! + B1_AFTER, null]])]
    : role === "builder-2" ? [[START + 3, "busy"], [ASKS, "waiting"], ...after([[a!, "busy"], [a! + DONE_AFTER, null]])]
    : role === "tester" ? [[START + 4, "busy"], [TESTED, null], ...after([[a! + CHECKS_AFTER, "busy"], [a! + REVIEWED_AFTER, null]])]
    : after([[a! + DONE_AFTER, "busy"], [a! + REVIEWED_AFTER, null]]);
  const seen = cuts.filter(([s]) => s <= t());
  return seen.flatMap(([s, state], i) => (state ? [{ from: when(s), to: i + 1 < seen.length ? when(seen[i + 1][0]) : null, state }] : []));
}

const STEPS: Record<string, number> = { planner: 1, "builder-1": 2, "builder-2": 2, tester: 2, reviewer: 3 };
function handovers() {
  const a = answeredAt ?? 1e9, START = (day0 - t0) / 1000 / SPEED;
  const all: [number, string, string][] = [[START + 3, "planner", "builder-1"], [START + 3, "planner", "builder-2"], [START + 4, "planner", "tester"], [TESTED, "tester", "planner"],
    [a + B1_AFTER, "builder-1", "planner"], [a + DONE_AFTER, "builder-2", "reviewer"], [a + DONE_AFTER, "builder-2", "planner"], [a + CHECKS_AFTER, "reviewer", "tester"], [a + REVIEWED_AFTER, "reviewer", "planner"]];
  return all.filter(([s]) => s <= t()).map(([s, from, to]) => ({ from, to, at: when(s) }));
}

// ---- what the reviewer found, and the tester checked
function findings() {
  if (!finished()) return [];
  const a = answeredAt!, f = (o: any) => ({ code: null, by: "reviewer", address: "t-reviewer", checks: [], task: null, state: "open", ...o });
  const ok = (s: number, evidence: string) => (sinceAnswer() > s ? [{ by: "tester", result: "confirmed", evidence, at_ms: ms(a + s) }] : []);
  return [
    f({ id: 1, title: "An order is saved even when the payment fails", priority: "high", file: "src/checkout/order.ts", line: 31, at_ms: ms(a + DONE_AFTER + 2),
      explanation: "The order is saved before the payment answers, and a refused payment does not remove it. The shop would send books that nobody paid for.",
      code: { from: 31, lines: ["const order = await saveOrder(basket);", "const paid = await pay(order.total, card);", "return { order, paid };"] },
      checks: ok(DONE_AFTER + 6, "Paid with a card that is always refused. The page asked to try another card, but the order was already saved.") }),
    f({ id: 2, title: "A delivery date can fall on a public holiday", priority: "medium", file: "src/checkout/delivery.ts", line: 12, at_ms: ms(a + DONE_AFTER + 3),
      explanation: "The rule skips Sundays but not public holidays, so the shop could promise a day without deliveries.", checks: ok(DONE_AFTER + 8, "Placed an order on 31 December. The page promised delivery on 1 January.") }),
    f({ id: 3, title: "The empty basket shows its total twice", priority: "low", file: "src/checkout/Empty.tsx", line: 9, at_ms: ms(a + DONE_AFTER + 4),
      explanation: "The total stands in the heading and again under it." }),
  ].filter((x) => x.at_ms <= ms(t()));
}

const DIFF = `diff --git a/src/checkout/discount.ts b/src/checkout/discount.ts
new file mode 100644
index 0000000..3f1c2aa
--- /dev/null
+++ b/src/checkout/discount.ts
@@ -0,0 +1,11 @@
+import { codes } from "../data/codes";
+
+/** The price after a discount code. An unknown code changes nothing. */
+export function withDiscount(total: number, entered: string) {
+  const wanted = entered.trim().toUpperCase();
+  const code = codes.find((c) => c.name.toUpperCase() === wanted);
+  if (!code) return { total, applied: false };
+
+  const off = Math.round(total * code.percent) / 100;
+  return { total: Math.max(0, total - off), applied: true };
+}
diff --git a/src/checkout/Summary.tsx b/src/checkout/Summary.tsx
index 8a41d02..c07be19 100644
--- a/src/checkout/Summary.tsx
+++ b/src/checkout/Summary.tsx
@@ -1,9 +1,12 @@
 import { money } from "../format";
+import { withDiscount } from "./discount";
 
-export function Summary({ total }: { total: number }) {
+export function Summary({ total, code }: { total: number; code: string }) {
+  const { total: pay, applied } = withDiscount(total, code);
   return (
     <section>
-      <b>{money(total)}</b>
+      <b>{money(pay)}</b>
+      {applied && <span>Discount applied</span>}
     </section>
   );
 }
diff --git a/src/checkout/discount.test.ts b/src/checkout/discount.test.ts
new file mode 100644
index 0000000..5b7d0e4
--- /dev/null
+++ b/src/checkout/discount.test.ts
@@ -0,0 +1,10 @@
+import { expect, test } from "vitest";
+import { withDiscount } from "./discount";
+
+test("a code works in small letters", () => {
+  expect(withDiscount(2000, "spring10").total).toBe(1800);
+});
+
+test("an unknown code changes nothing", () => {
+  expect(withDiscount(2000, "WINTER")).toEqual({ total: 2000, applied: false });
+});
`;
const TIP = "c07be19d";
const TESTS_AT = 10; // seconds after the answer: builder-2's last test run
const exact = () => answer.startsWith("No"); // the finished work follows the visitor's answer
const SAID = { get 0() { return exact() ? "A discount code works only as it is written." : "Discount codes work in capitals and small letters."; }, 1: "All 42 tests pass.", 2: "The production build works." };
const buildCall = () => ({ ...testCall(), row: 11, step: 15, at: at((answeredAt ?? 0) + TESTS_AT + 1) });
const testCall = () => ({ row: 9, file: null, line: null, step: 14, at: at((answeredAt ?? 0) + TESTS_AT), command: "npm" });
const review = () => ({ team: TEAM, role: "builder-2", project: "bookshop", base: "main", branch: "assieme/builder-2", tip: TIP, ahead: 1,
  files: [{ path: "src/checkout/discount.ts", add: 11, del: 0, binary: false, missing: false }, { path: "src/checkout/Summary.tsx", add: 5, del: 2, binary: false, missing: false },
    { path: "src/checkout/discount.test.ts", add: 10, del: 0, binary: false, missing: false }],
  diff: exact() ? DIFF.replace("entered.trim().toUpperCase()", "entered.trim()").replace("c.name.toUpperCase()", "c.name")
    .replace("a code works in small letters", "a code in small letters does not work").replace("toBe(1800)", "toBe(2000)") : DIFF, too_big: false, uncommitted: [], claim_check: null, notes: [], agent: { live: true, working: false, address: "t-builder-2" },
  checks: [{ id: "tests", state: "ok", text: "Tests pass, 42 of 42", detail: "", command: "npm test", passed: 42, failed: 0, skipped: 0, with: "main" }, { id: "conflicts", state: "ok", text: "No conflicts with main", detail: "" },
    ...(finished() && !reviewed() ? [{ id: "reviewer", state: "running", text: "reviewer is still reading", detail: "" }] : [])], reading: finished() && !reviewed() ? "reviewer" : null });

const SETTINGS = { getting_started_hidden: true, fixes: { nudge: "auto", compact: "off", quiet: "auto" }, fixes_notice: false, practices: {}, notify: { needs_you: true, stalls: true, finished: true },
  show_commands: false, show_found_teams: true, groups: {}, first_run_done: true, thresholds: { quiet_minutes: 10, memory_full: 0.75 }, keep_awake: false,
  folders: [{ folder: "Work", open: true, teams: ["bookshop", "payments-api"] }, { folder: "Open source", open: false, teams: ["docs-site", "date-tools", "csv-import"] }, { team: "notes" }] };
const TEAMS: [string, number, number][] = [["bookshop", 5, 1], ["payments-api", 4, 0], ["docs-site", 2, 0], ["date-tools", 3, 0], ["csv-import", 2, 0], ["notes", 1, 0]];
const EXTRA = TEAMS.filter(([n]) => n !== TEAM);

const DRAFT = ROLES.map((r) => { const kind = r.role.replace(/-\d$/, ""), reads = kind === "planner" || kind === "reviewer";
  return { name: r.role, agent: r.agent, musician: r.musician, kind, parent: kind === "planner" ? null : "planner", brief: "", model: null, effort: null, checkout: reads ? "read-only" : "branch", level: reads ? "read-only" : "safe", job: JOBS[kind] }; });

const now = (f: (p: any) => unknown) => f;
const ANSWERS: Record<string, (p: any) => unknown> = {
  "brain.snapshot": now(() => { return { at: new Date().toISOString(), clis: { claude: true, codex: true, asm: true, hc: true, herdr: false }, agents: [], alerts: [], queue: [], stalls: [],
    teams: ROLES.map((r) => ({ team: TEAM, role: r.role, address: `t-${r.role}`, state: "live", status: pane(r.role, r.agent).state === "asking" ? "blocked" : "working", briefed: true, cwd: PROJECT })).concat(EXTRA.flatMap(([team, n, need]) => Array.from({ length: n }, (_, i) => ({ team, role: `agent-${i}`, address: `x-${team}-${i}`, state: "live", status: i < need ? "blocked" : "working", briefed: true, cwd: `/Users/you/${team}` })) as any)),
    starting: [], found_teams: [], scheduled_teams: [], first_run_done: true, limits: {}, draft: null }; }),
  "teams.list": () => ({ teams: [{ name: TEAM, kind: "assieme", agents: 5, need: map().panes.filter((p) => p.state === "asking").length, roles: ROLES.map((r) => r.role), asking: [] }, ...EXTRA.map(([name, agents, need]) => ({ name, kind: "assieme", agents, need, roles: [], asking: [] }))], found_agents: [] }),
  "teams.recent": () => ({ teams: [] }),
  "team.map": () => { catchUp(); return map(); },
  "team.view": () => ({ team: TEAM, panes: map().panes, strip: [] }),
  "team.band": () => Object.fromEntries(ROLES.map((r) => [r.role, { musician: r.musician, palette: r.palette, chosen_for: null }])),
  "team.timeline": () => ({ ready: true, roles: ROLES.map((r) => ({ role: r.role, spans: spans(r.role), step: STEPS[r.role] ?? 1 })), handovers: handovers() }),
  "findings.list": () => ({ findings: findings(), files_changed: allDone() ? true : null }),
  "findings.step": ({ id }) => id === 3 ? null : { step: id === 1 ? 21 : 24, at: at((answeredAt ?? 0) + DONE_AFTER + (id === 1 ? 6 : 8)), program: "npx", title: "Ran a command", command: id === 1 ? "npx vitest run src/checkout/order.test.ts" : "npx vitest run src/checkout/delivery.test.ts", output: id === 1 ? "✗ a refused payment leaves no order\n  expected 0 orders, got 1" : "✗ a public holiday has no delivery\n  expected 2027-01-02, got 2027-01-01" },
  "brief.get": () => ({ goal: "Add discount codes to the checkout", rules: "", rule_count: 14, decisions: answeredAt === null ? [] : [{ id: "d1", q: QUESTION.text, a: answer, role: "builder-2", by: "you", ms: ms(answeredAt) }] }),
  "activity.list": ({ filter }) => ({ rows: activity().filter((r) => filter === "all" || r.by === filter) }),
  "agent.detail": ({ role }) => { const p = map().panes.find((x) => x.role === role)!; return { role, cli: p.agent, job: "", state: p.state, since_s: p.since_s, detail: p.detail, fix: p.fix, reachable: true, command: p.agent, memory: { pct: 31, amber: false }, recent: role === "builder-2" ? [{ at: at(26), text: "Ran the tests: 40 passed" }, { at: at(20), text: "Edited discount.ts" }].filter(() => t() > 26) : role === "builder-1" ? [{ at: at(MOVING), text: "Ran the tests: 42 passed" }, { at: at(Math.min(12, Math.floor(t() / 3) * 3)), text: "Ran the tests: 41 passed, 1 failed" }].filter((_, i) => t() > (i ? 3 : MOVING)) : [], wakers: [], empty_wakes: 0 }; },
  "agent.work": ({ role }) => ({ task: ({ "builder-1": "Delivery dates", "builder-2": "Discount codes" } as any)[role] ?? null, part: null, summary: role === "builder-2" && finished() ? `${SAID[0]} ${SAID[1]} ${SAID[2]}` : null, finished_at: allDone() ? at(answeredAt! + ({ planner: ALL_AFTER, "builder-1": 8, "builder-2": DONE_AFTER, tester: REVIEWED_AFTER, reviewer: REVIEWED_AFTER } as any)[role]) : null }),
  "agent.tools": () => ({ items: [], notices: [] }),
  "activity.undo": ({ id }) => { if (id === "m1") mergedAt = null; else answeredAt = null; return { ok: true, detail: "" }; },
  "pane.act": ({ role, button }) => {
    catchUp();
    answer = QUESTION.buttons.find((b) => b.id === button)?.label ?? button; answeredAt = t(); afterAnswer();
    return { ok: true, detail: "", held: { id: "h1", role, text: answer, at: at(answeredAt), until: Date.now() + 5000 } };
  },
  "answer.undo": () => { answeredAt = null; return { ok: true, detail: "" }; },
  "review.waiting": () => (finished() && mergedAt === null ? [{ team: TEAM, project: PROJECT, role: "builder-2", branch: "assieme/builder-2", ahead: 1, tip: TIP, at: Math.round(ms(answeredAt! + DONE_AFTER) / 1000), files: review().files.map((f) => f.path), tests: { state: "ok", passed: 42, failed: 0, tested: "together" } }] : []),
  "review.get": review,
  "review.merge": () => {
    mergedAt = t();
    hold = mergedAt + 4;
    return { role: "builder-2", base: "main", problem: null, undo: "m1", undo_until: tomorrow(), committed: [] };
  },
  "review.merge_step": () => null,
  "review.folder_edits": () => ({ files: [], ignored: [], clashes: [] }),
  "reviewer.wrong": () => ({}),
  "review.undo": () => { mergedAt = null; return { role: "builder-2", base: "main" }; },
  "reviewer.headline": () => ({ tip: TIP, committed: TIP, uncommitted: false, lint: false, base: "main", unchecked: [], tests: { by: "assieme", state: "passed", passed: 42, total: 42, skipped: 0, tested: "together", with: "main" } }),
  "reviewer.note": () => ({ state: "ready", session: { started: at((day0 - t0) / 1000 / SPEED) }, facts: [{ kind: "tests", mark: "matches", state: "passed", more: 0, text: { files: [] }, cites: [testCall()], passed: 42, total: 42 },
      { kind: "outside_edits", mark: "matches", state: "all_from_edits", more: 0, text: { files: [] }, cites: [] }, { kind: "skip_markers", mark: "matches", state: "none_added", more: 0, text: { files: [] }, cites: [] }],
    claims: [{ claim: { kind: "tests_pass", sentence: 1 }, mark: "matches", row: 9, step: 14, at: testCall().at, sentence_text: SAID[1] },
      { claim: { kind: "builds", sentence: 2 }, mark: "matches", row: 11, step: 15, at: buildCall().at, sentence_text: SAID[2] }],
    claims_state: "ready", reason: null, source: "your Claude plan", cap: 20 }),
  "reviewer.step": ({ row }) => row === 9 ? { title: "Ran a command", command: "npm test", at: testCall().at, output: "✓ 42 passed" }
    : row === 11 ? { title: "Ran a command", command: "npm run build", at: buildCall().at, output: "✓ built in 1.4 s" }
    : { title: "Ran a command", command: "git commit", at: at((answeredAt ?? 0) + DONE_AFTER), output: "3 files changed, 26 insertions(+), 2 deletions(-)" },
  "team.presets": () => ({ presets: [{ id: "bookshop", label: "Bookshop", roles: DRAFT }], last: { id: "bookshop", label: "Bookshop", project: PROJECT, roles: DRAFT }, practices: PRACTICES, kinds: KINDS, permissions: TABLE, recent: [PROJECT],
    models: Object.fromEntries(["claude", "codex"].map((k) => [k, { models: [], efforts: [] }])) }),
  "project.check": () => ({ ok: true }), "board.for_project": () => ({ cards: [] }), "projects.list": () => ({ projects: [{ path: PROJECT, name: "bookshop", git: true, last_used: null }] }),
  "setup.status": () => ({ git: true, agents: { claude: { installed: true, signed_in: true }, codex: { installed: true, signed_in: true } } }),
  "tools.find": () => ({ items: [] }), "tools.suggest": () => [], "usage.today": () => ({ used: 0, limit: null, reached: false }), "herdr.find": () => ({ teams: [] }), "bringover.find": () => ({ teams: [] }),
  "settings.get": () => SETTINGS, "settings.set": ({ key, value }) => Object.assign(SETTINGS, { [key]: value }), // kept until the page is closed
  "assistants.status": () => ({ apps: [{ app: "claude-code", label: "Claude Code", kind: "plugin", available: true, installed: false }, { app: "codex", label: "Codex", kind: "plugin", available: true, installed: false }] }),
  "quiet.pairs": () => ({ pairs: [], agents: [], held: 0 }), "remote.hosts": () => ({ ssh: [], tailscale: [], machines: [] }), "schedule.list": () => [],
  "preview.list": () => [], "remote.machines": () => [],
  "terminal.has_files": ({ paths }) => ({ found: paths.map(() => false) }),
  "board.get": () => ({ team: TEAM, title: "Bookshop", spend: null, spend_ready: true, cards: [
    { id: "1", title: "Discount codes", role: "builder-2", status: mergedAt !== null ? "done" : finished() ? "review" : "doing", by: "planner", note: "", said: mergedAt !== null ? "merged into main" : "", needs_you: false, moved_s: secs(mergedAt !== null ? t() - mergedAt : finished() ? sinceAnswer() - DONE_AFTER : t()) },
    { id: "2", title: "Delivery dates", role: "builder-1", status: finished() ? "review" : "doing", by: "planner", note: "", said: "", needs_you: false, moved_s: secs(t()) },
    { id: "3", title: "Try the checkout in a browser", role: "tester", status: t() > TESTED ? "done" : "doing", by: "planner", note: "", said: "", needs_you: false, moved_s: secs(t() > TESTED ? t() - TESTED : t()) }] }),
};

// ---- the agents' terminals: [second, text]; answered lines count from the answer
const G = "\x1b[32m", R = "\x1b[31m", M = "\x1b[90m", B = "\x1b[1m", X = "\x1b[0m";
const fail = `${M}$ npm test${X}\r\n${R}  ✗ delivery date skips Sunday${X}\r\n    expected 2026-12-21, got 2026-12-20\r\n  ${R}1 failed${X}, 41 passed\r\n`;
const wrap = (text: string, n: number) => text.replace(new RegExp(`(.{1,${n}})(?: |$)`, "g"), "$1\r\n").trimEnd();
const LINES: Record<string, [number, string][]> = {
  planner: [[0, `${B}Task:${X} add discount codes to the checkout\r\n\r\nI split the work in three:\r\n  1. builder-2  discount codes\r\n  2. builder-1  delivery dates\r\n  3. tester     try the checkout in a browser\r\n`], [8, "\r\nAll three have started. I wait for their reports.\r\n"]],
  "builder-1": [[0, "Delivery dates must skip Sundays.\r\nEditing src/checkout/delivery.ts\r\n\r\n"], [3, fail], [6, fail], [9, fail], [12, fail],
    [HELPED, `\r\n\x1b[38;5;153m> ${wrap(SENT, 40).replaceAll("\r\n", "\r\n  ")}${X}\r\n`], [21, `\r\n${wrap("I was changing the rule, but the rule is right. The test compares dates in a different time zone. I will fix the test’s date instead.", 42)}\r\n`],
    [MOVING, `\r\n${M}$ npm test${X}\r\n${G}  ✓ 42 passed${X}\r\n`]],
  "builder-2": [[0, "Reading src/checkout/Summary.tsx\r\n"], [7, "Writing src/checkout/discount.ts\r\n"], [22, `\r\n${M}$ npm test${X}\r\n${G}  ✓ 40 passed${X}\r\n`], [ASKS, `\r\n${B}${wrap(QUESTION.text, 42)}${X}\r\n  1. Yes, both work\r\n  2. No, exact match\r\n`]],
  reviewer: [[0, `${M}Waiting for work to review.${X}\r\n`]],
  tester: [[0, "Opening the checkout at localhost:5173\r\n"], [14, "Added two books to the basket. The total is right.\r\n"], [33, "Trying an empty basket next.\r\n"], [TESTED, "The empty basket works too. The checkout works in a browser.\r\n"]],
};
const AFTER: Record<string, [number, () => string][]> = {
  "builder-2": [[5, () => `\r\n> ${answer}\r\n\r\nUpdating src/checkout/discount.ts\r\n`], [10, () => `\r\n${M}$ npm test${X}\r\n${G}  ✓ 42 passed${X}\r\n`], [11, () => `${M}$ npm run build${X}\r\n${G}  ✓ built in 1.4 s${X}\r\n`], [DONE_AFTER, () => `\r\nDone. The change is ready to review.\r\n`]],
  reviewer: [[DONE_AFTER, () => "\r\nReading builder-2’s changes, 3 files\r\n"], [REVIEWED_AFTER, () => `${exact() ? "Only the exact code changes the price." : "Both spellings of a code give the same price."} Three problems in other files are in Findings.\r\n`]],
};

{ // what was on screen when the demo opens; builder-1's help counts from the answer
  const [sent, thought, fixed] = LINES["builder-1"].splice(5).map(([, text]) => () => text);
  AFTER["builder-1"] = [[4, sent], [8, thought], [13, fixed]];
  LINES["builder-2"].forEach((l) => (l[0] = -1)); LINES["builder-1"].forEach((l) => (l[0] = -1)); LINES.planner.forEach((l) => (l[0] = -1)); LINES.tester.forEach((l) => (l[0] = -1));
}
let nextId = 1;
const open = new Map<number, ReturnType<typeof setInterval>>();
const typed = new Map<number, () => void>(); // says once, in the terminal, that the agent does not read what is typed
function terminal(p: any) {
  const role = String(p.address).slice(2), id = nextId++;
  let a = 0, b = 0;
  const send = (s: string) => p.onData.onmessage(new TextEncoder().encode(s).buffer);
  const tick = () => {
    while (a < (LINES[role]?.length ?? 0) && LINES[role][a][0] <= t()) send(LINES[role][a++][1]);
    const after = AFTER[role] ?? [];
    while (b < after.length && answeredAt !== null && after[b][0] <= sinceAnswer()) send(after[b++][1]());
  };
  typed.set(id, () => { typed.delete(id); send(`\r\n${M}This is an example. In the Mac app, you type to the agent here.${X}\r\n`); });
  setTimeout(tick, 60);
  open.set(id, setInterval(tick, 400));
  return id;
}

export function start() {
  mockWindows("main");
  mockIPC((cmd, args: any) => {
    if (cmd === "brain_call") {
      const f = ANSWERS[args.method];
      if (f) return f(args.params ?? {});
      missing.add(args.method);
      throw NEEDS_MAC;
    }
    if (cmd === "terminal_open") return terminal(args);
    if (cmd === "terminal_close") { clearInterval(open.get(args.id)); return null; }
    if (cmd === "terminal_read") return { text: (LINES[String(args.address).slice(2)] ?? []).filter(([s]) => s <= t()).map(([, x]) => x).join("") };
    if (cmd === "terminal_input") { typed.get(args.id)?.(); return null; }
    if (cmd === "cli_status") return { state: "missing", path: null };
    if (/^(cli_install|window_new|window_open|agent_window|diagnostics|service_details|service_install|notification_settings_open)$/.test(cmd)) throw NEEDS_MAC;
    if (cmd === "app_misplaced") return false;
    if (cmd === "update_state") return { state: "idle", version: null, current: version, checked_at: null };
    if (cmd === "notifications_ask" || cmd === "service_running") return true;
    if (cmd === "release_notes") return { releases: [{ version, date: "2026-12-27", notes: "The full list of changes is on the releases page on GitHub.", installed: true }] };
    if (/^(terminal_|stop_menu|quit_sheet|page_ready|window_shows|plugin:)/.test(cmd)) return null;
    missing.add(cmd);
    throw NEEDS_MAC;
  }, { shouldMockEvents: true });
}
