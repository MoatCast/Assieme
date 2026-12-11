import type { Practices, Preset, ProjectCheck, RoleDraft, Settings } from "./bridge";

/** New team, one question per step: which steps show, the indicator, and the copy that depends on data. */
export type StepId = "tools" | "agent" | "where" | "project" | "task" | "team" | "start";
const ORDER: StepId[] = ["tools", "agent", "where", "project", "task", "team", "start"];
export const STEP_LABEL: Record<StepId, string> = {
  tools: "Developer tools", agent: "Agent", where: "Where", project: "Project", task: "Task", team: "Team", start: "Start",
};

export type Needs = { tools: boolean; agent: boolean; remote: boolean };
export const stepsShown = (n: Needs): StepId[] =>
  ORDER.filter((s) => (s === "tools" ? n.tools : s === "agent" ? n.agent : s === "where" ? n.remote : true));

export const nextStep = (steps: StepId[], at: StepId): StepId => steps[Math.min(steps.indexOf(at) + 1, steps.length - 1)];
export const prevStep = (steps: StepId[], at: StepId): StepId | null => steps[steps.indexOf(at) - 1] ?? null;

export type IndicatorItem = { id: StepId; text: string; state: "done" | "current" | "later" };
export function indicator(steps: StepId[], at: StepId, answers: Partial<Record<StepId, string>>): IndicatorItem[] {
  const here = steps.indexOf(at);
  return steps.map((id, i) => i < here
    ? { id, text: answers[id] || STEP_LABEL[id], state: "done" }
    : { id, text: STEP_LABEL[id], state: i === here ? "current" : "later" });
}

/** Project moves on by itself only for a folder that needs no setup, no install and has no warning. */
export const folderMovesOn = (c: ProjectCheck | null) =>
  !!c && c.ok && !c.setup && !c.tools && !c.too_large && !c.uncommitted && !c.running_team;

/** "planner, 3 builders, reviewer, tester": each name without its number, counted in first-seen order. */
export function teamSummary(roles: RoleDraft[]): string {
  const counts = new Map<string, number>();
  for (const r of roles) {
    const base = r.name.replace(/-\d+$/, "");
    counts.set(base, (counts.get(base) ?? 0) + 1);
  }
  return [...counts].map(([b, n]) => (n > 1 ? `${n} ${b}s` : b)).join(", ");
}

const NOTES: Record<string, string> = {
  "one-agent": "Works through the task on its own.",
  "builder-reviewer": "One builds; a second checks every change before you see it.",
  full: "A planner splits the work for 3 builders, a reviewer and a tester.",
};
export const presetNote = (p: Preset, last: boolean) =>
  last ? `${teamSummary(p.roles)} · your last team, ${p.id}` : NOTES[p.id] ?? teamSummary(p.roles);

export function taskAnswer(task: string) {
  const t = task.trim();
  return !t ? "No task" : t.length > 28 ? `${t.slice(0, 28)}…` : t;
}

const PHRASE: Record<string, string> = {
  messages: "short messages", safety: "safe commands", reviews: "careful reviews", stopping: "clear stops",
  machine: "a light load on your Mac",
};
const and = (xs: string[]) => (xs.length < 2 ? xs.join("") : `${xs.slice(0, -1).join(", ")} and ${xs[xs.length - 1]}`);

/** Start's "Before they start" line: the rules each agent gets, and any group turned off. */
export function rulesLine(practices: Practices, value: Record<string, boolean>) {
  const on = practices.groups.filter((g) => value[g.id] !== false);
  const off = practices.groups.filter((g) => value[g.id] === false);
  const n = on.reduce((sum, g) => sum + g.rules.filter((r) => value[r.id] !== false).length, 0);
  const offNote = off.length ? ` (${and(off.map((g) => g.title))} off)` : "";
  return `Each agent gets ${n} team rules${offNote}: ${and(on.map((g) => PHRASE[g.id] ?? g.title.toLowerCase()))}.`;
}

/** Start's "While they work" line: it follows Settings › Fixes. */
export function whileTheyWork(fixes: Pick<Settings["fixes"], "nudge" | "compact" | "tell"> | null) {
  const start = "When an agent loops, repeats a refused command or runs low on memory, Assieme";
  return fixes && fixes.nudge === "auto" && fixes.compact === "auto" && fixes.tell === "auto"
    ? `${start} fixes it on its own and lists the result. If a fix doesn’t work, it pauses the agent and asks you.`
    : `${start} tells you and offers a fix. Change this in Settings › Fixes.`;
}

// ---- Setup flow pages 4 to 8b (Paper "Setup flow"): Task, Team and start, Other teams, Team rules. ----

const NUMBER = ["", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve"];
const cap = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);
export const agentsCount = (n: number) => `${n} agent${n === 1 ? "" : "s"}`;

/** "Builder and reviewer", "Builder, reviewer and tester", "Two builders, a reviewer and a tester". */
export function teamTitle(roles: Pick<RoleDraft, "name">[]): string {
  const counts = new Map<string, number>();
  for (const r of roles) {
    const b = r.name.replace(/-\d+$/, "");
    counts.set(b, (counts.get(b) ?? 0) + 1);
  }
  const many = [...counts.values()].some((n) => n > 1);
  const parts = [...counts].map(([b, n]) => (n > 1 ? `${NUMBER[n] ?? n} ${b}s` : many ? `${/^[aeiou]/.test(b) ? "an" : "a"} ${b}` : b));
  return cap(and(parts));
}

/** The row's description: the role's job as a phrase ("writes the change in its own copy."). */
export const jobPhrase = (job: string) => {
  const j = job.trim();
  return !j ? "" : `${j.charAt(0).toLowerCase()}${j.slice(1)}${/[.!?]$/.test(j) ? "" : "."}`;
};

/** Whose plan each coding agent's tokens come from. */
export const PLAN: Partial<Record<string, string>> = { claude: "Claude", codex: "ChatGPT", gemini: "Google", antigravity: "Google", cursor: "Cursor" };

/** One agent that can't start yet, and why: "needs Docker Desktop", "waits for Codex sign-in". */
export type Waiting = { name: string; why: string };

/** Team and start's footer note: whose plan the starting agents use, and who can't start yet. */
export function planNote(roles: Pick<RoleDraft, "name" | "agent">[], waiting: Waiting[]): string {
  const out = new Set(waiting.map((w) => w.name));
  const starting = roles.filter((r) => !out.has(r.name));
  const plans = [...new Set(starting.map((r) => PLAN[r.agent]).filter(Boolean))] as string[];
  const parts: string[] = [];
  if (!waiting.length && plans.length === 1) {
    parts.push(starting.length === 1 ? `This agent uses tokens from your ${plans[0]} plan.`
      : `These agents use tokens from your ${plans[0]} plan.`);
    if (starting.length > 1) parts.push(`${cap(NUMBER[starting.length] ?? String(starting.length))} active agents can use the plan faster than one.`);
  } else if (waiting.length && starting.length) {
    for (const p of plans) {
      const who = starting.filter((r) => PLAN[r.agent] === p).map((r) => r.name);
      parts.push(`${and(who)} use${who.length === 1 ? "s" : ""} tokens from your ${p} plan.`);
    }
    parts.push(`Only ${and(starting.map((r) => r.name))} can start.`);
  } else if (!waiting.length) {
    for (const p of plans) {
      const who = starting.filter((r) => PLAN[r.agent] === p).map((r) => r.name);
      parts.push(`${and(who)} use${who.length === 1 ? "s" : ""} tokens from your ${p} plan.`);
    }
  }
  for (const w of waiting) parts.push(`${w.name} ${w.why}.`);
  return parts.join(" ");
}

const LEVEL_WORD: Record<string, string> = { "read-only": "Read only", safe: "Safe", trusted: "Trusted" };

/** One change an own-words edit or the two questions made: Paper 5c "What changed". */
export type TeamChange = { tag: "Added" | "Changed" | "Removed"; name: string; what: string; from?: string; to?: string };

/** How the agents card names an agent's settings, so the change list says what its chips say. */
export type Describe = { label: (r: RoleDraft) => string; level: (r: RoleDraft) => string; kind: (r: RoleDraft) => string | null };

/** What an edit changed, a row per change, and which settings to ring (":new" marks an added agent). */
export function editReport(before: RoleDraft[], after: RoleDraft[], d: Describe): { changes: TeamChange[]; changed: string[] } {
  const was = new Map(before.map((r) => [r.name, r]));
  const now = new Set(after.map((r) => r.name));
  const changes: TeamChange[] = [];
  const changed: string[] = [];
  const { label } = d;
  const role = (r: RoleDraft) => cap(d.kind(r) ?? "custom");
  const level = (r: RoleDraft) => `${LEVEL_WORD[d.level(r)] ?? d.level(r)} permissions`;
  for (const r of after.filter((r) => !was.has(r.name))) {
    const k = d.kind(r);
    changes.push({ tag: "Added", name: r.name, what: k ? `a ${cap(k)}` : "a custom role", to: `${label(r)} · ${level(r)}` });
    changed.push(`${r.name}:new`);
  }
  for (const r of before.filter((r) => !now.has(r.name))) changes.push({ tag: "Removed", name: r.name, what: role(r), from: label(r) });
  for (const r of after) {
    const o = was.get(r.name);
    if (!o) continue;
    if (o.agent !== r.agent || o.model !== r.model || o.effort !== r.effort) {
      changes.push({ tag: "Changed", name: r.name, what: "coding agent", from: label(o), to: label(r) });
      changed.push(`${r.name}:agent`);
    }
    if (d.level(o) !== d.level(r)) {
      changes.push({ tag: "Changed", name: r.name, what: "permissions", from: level(o), to: level(r) });
      changed.push(`${r.name}:level`);
    }
    if (d.kind(o) !== d.kind(r)) {
      changes.push({ tag: "Changed", name: r.name, what: "role", from: role(o), to: role(r) });
      changed.push(`${r.name}:kind`);
    }
  }
  return { changes, changed };
}

/** Settings › Defaults for new teams, applied to a preset's agent as New team opens. A read-only agent keeps its level. */
export function withDefaults(r: RoleDraft, d: Settings["defaults"] | undefined, installed: (k: string) => boolean): RoleDraft {
  if (!d) return r;
  const agent = d.agent && installed(d.agent) ? d.agent : r.agent;
  return {
    ...r, agent,
    ...(agent !== r.agent ? { model: null, effort: null } : {}),
    ...(d.agent && agent === d.agent && d.model ? { model: d.model } : {}),
    ...(d.level && r.checkout === "branch" ? { level: d.level } : {}),
    ...(d.container ? { container: true } : {}),
  };
}

/** "today", "yesterday" or "on 12 November": when a draft was kept. */
export function keptWhen(at: number | undefined, now = Date.now()): string {
  if (!at) return "earlier";
  const day = (t: number) => new Date(t).setHours(0, 0, 0, 0);
  const days = Math.round((day(now) - day(at)) / 86_400_000);
  return days <= 0 ? "today" : days === 1 ? "yesterday" : `on ${new Date(at).toLocaleDateString("en-GB", { day: "numeric", month: "long" })}`;
}

/** The agents a Start sends: all but those that can't start yet. An agent whose lead is left out reports to that lead's
 *  own lead, or to the person. */
export function startingRoles(roles: RoleDraft[], out: Set<string>): RoleDraft[] {
  const byName = new Map(roles.map((r) => [r.name, r]));
  const lead = (p: string | null): string | null => {
    for (let seen = 0; p && out.has(p) && seen < roles.length; seen++) p = byName.get(p)?.parent ?? null;
    return p && !out.has(p) ? p : null;
  };
  return roles.filter((r) => !out.has(r.name)).map((r) => (r.parent && out.has(r.parent) ? { ...r, parent: lead(r.parent) } : r));
}

/** Which kinds of agent are installed and signed in on a machine. */
export type Clis = Partial<Record<import("./bridge").AgentKind, boolean>>;
