import type { Limit, Preset, ProjectCheck, RoleDraft, Settings } from "./bridge";
import { andList, upperFirst } from "./format";
import { canContain } from "./kinds";

/** Project moves on by itself only for a folder that needs no setup, no install and has no warning. */
export const folderMovesOn = (c: ProjectCheck | null) =>
  !!c && c.ok && !c.setup && !c.tools && !c.too_large && !c.uncommitted && !c.private && !c.running_team;
/** A team can work in the folder: unsaved files are no hindrance, Start includes them or leaves them out. */
export const folderUsable = (c: ProjectCheck | null) => !!c && folderMovesOn({ ...c, uncommitted: 0, private: 0 });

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
  "builder-reviewer": "One builds; a second checks every change.",
  full: "A planner splits the work for 3 builders, a reviewer and a tester.",
};
export const presetNote = (p: Preset, last: boolean) =>
  last ? `${teamSummary(p.roles)} · your last team, ${p.id}` : NOTES[p.id] ?? teamSummary(p.roles);

// ---- Setup flow pages 4 to 8b (Paper "Setup flow"): Task, Team and start, Choose a different team. ----

const NUMBER = ["", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve"];

/** "Builder and reviewer", "Builder, reviewer and tester", "Two builders, a reviewer and a tester". */
export function teamTitle(roles: Pick<RoleDraft, "name">[]): string {
  const counts = new Map<string, number>();
  for (const r of roles) {
    const b = r.name.replace(/-\d+$/, "");
    counts.set(b, (counts.get(b) ?? 0) + 1);
  }
  const many = [...counts.values()].some((n) => n > 1);
  const parts = [...counts].map(([b, n]) => (n > 1 ? `${NUMBER[n] ?? n} ${b}s` : many ? `${/^[aeiou]/.test(b) ? "an" : "a"} ${b}` : b));
  return upperFirst(andList(parts));
}

/** The row's description: the role's job as a phrase ("writes the change in its own copy."). */
export const jobPhrase = (job: string) => {
  const j = job.trim();
  return !j ? "" : `${j.charAt(0).toLowerCase()}${j.slice(1)}${/[.!?]$/.test(j) ? "" : "."}`;
};

/** Whose plan each coding agent's tokens come from. */
export const PLAN: Partial<Record<string, string>> = { claude: "Claude", codex: "ChatGPT", gemini: "Google", antigravity: "Google", cursor: "Grok" };

/** An agent's name in a text `withCode` draws. */
export const code = (name: string) => `\`${name}\``;

/** One agent that starts later, and the condition it waits for: "Codex is signed in", "Docker Desktop is installed". */
export type Later = { name: string; once: string };

/** Team and start's footer, the agents that start later (Paper 5b, 5d): "Once Codex is signed in, reviewer starts by
 *  itself." One sentence per condition. */
export function laterLine(later: Later[]): string {
  const by = new Map<string, string[]>();
  for (const l of later) by.set(l.once, [...(by.get(l.once) ?? []), l.name]);
  return [...by].map(([once, names]) =>
    `Once ${once}, ${andList(names.map(code))} ${names.length === 1 ? "starts by itself" : "start by themselves"}.`).join(" ");
}

/** How much of each plan is left, in the footer (Paper 5, 5b, 5g): "Claude plan: 60% left. ChatGPT plan, for the
 *  reviewer: 80% left." A plan with no reading, or with no agent in the team, has no sentence. */
export function planLine(roles: RoleDraft[], limits: Record<string, Limit>): string | null {
  const who = (mine: RoleDraft[]) => andList([...new Set(mine.map((r) => {
    if (!r.kind) return code(r.name);
    const n = mine.filter((x) => x.kind === r.kind).length;
    return n > 1 ? `${NUMBER[n] ?? n} ${r.kind}s` : roles.filter((x) => x.kind === r.kind).length > 1 ? code(r.name) : `the ${r.kind}`;
  }))]);
  const lines = ["claude", "codex"].flatMap((agent) => {
    const mine = roles.filter((r) => r.agent === agent);
    const used = limits[agent]?.used;
    if (!mine.length || used == null) return [];
    const whose = agent === "claude" || mine.length === roles.length ? "" : `, for ${who(mine)}`;
    return `${PLAN[agent]} plan${whose}: ${Math.max(0, 100 - Math.round(used))}% left.`;
  });
  return lines.join(" ") || null;
}

/** Paper 5g: a big team's footer warns that it uses the plan faster ("Nine agents use the plan faster than one."). */
export const sizeLine = (n: number, from: number) =>
  n < from ? "" : `${upperFirst(NUMBER[n] ?? String(n))} agents use the plan faster than one. Start fewer to make your plan last longer.`;

const LEVEL_WORD: Record<string, string> = { "read-only": "Read only", safe: "Safe", trusted: "Trusted", full: "Full control" };

/** One change an own-words edit or the two questions made: Paper 5c "What changed". */
export type TeamChange = { tag: "Added" | "Changed" | "Removed"; name: string; what: string; from?: string; to?: string };

/** How the agents card names an agent's settings, so the change list says what its chips say. */
export type Describe = { label: (r: RoleDraft) => string; level: (r: RoleDraft) => string; kind: (r: RoleDraft) => string | null;
  tools?: (r: RoleDraft) => string };

/** What an edit changed, a row per change, and which settings to ring (":new" marks an added agent). */
export function editReport(before: RoleDraft[], after: RoleDraft[], d: Describe): { changes: TeamChange[]; changed: string[] } {
  const was = new Map(before.map((r) => [r.name, r]));
  const now = new Set(after.map((r) => r.name));
  const changes: TeamChange[] = [];
  const changed: string[] = [];
  const { label } = d;
  const role = (r: RoleDraft) => upperFirst(d.kind(r) ?? "custom");
  const level = (r: RoleDraft) => `${LEVEL_WORD[d.level(r)] ?? d.level(r)} permissions`;
  for (const r of after.filter((r) => !was.has(r.name))) {
    const k = d.kind(r);
    changes.push({ tag: "Added", name: r.name, what: k ? `a ${upperFirst(k)}` : "a custom role", to: [label(r), level(r), d.tools?.(r)].filter(Boolean).join(" · ") });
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

/** Settings › Defaults for new teams, applied to a preset's agent as New team opens. A read-only agent keeps its level,
 *  except a lead at Full control: it has to have that level to merge the work of its agents. */
export function withDefaults(r: RoleDraft, d: Settings["defaults"] | undefined, installed: (k: string) => boolean, lead = false): RoleDraft {
  if (!d) return r;
  const wanted = d.agent ?? (d.model ? "claude" : null); // a model saved without an agent: Settings shows it as Claude Code's
  const agent = wanted && installed(wanted) ? wanted : r.agent;
  return {
    ...r, agent,
    ...(agent !== r.agent ? { model: null, effort: null } : {}),
    ...(agent === wanted && d.model ? { model: d.model } : {}),
    ...(d.level && (r.checkout === "branch" || (d.level === "full" && lead)) ? { level: d.level } : {}),
    ...(d.container && canContain(agent) ? { container: true } : {}),
  };
}

/** "today", "yesterday" or "on 12 November": when a draft was kept. */
export function keptWhen(at: number | undefined, now = Date.now()): string {
  if (!at) return "earlier";
  const day = (t: number) => new Date(t).setHours(0, 0, 0, 0);
  const days = Math.round((day(now) - day(at)) / 86_400_000);
  return days <= 0 ? "today" : days === 1 ? "yesterday" : `on ${new Date(at).toLocaleDateString("en-GB", { day: "numeric", month: "long" })}`;
}

/** Which kinds of agent are installed and signed in on a machine. */
export type Clis = Partial<Record<import("./bridge").AgentKind, boolean>>;

/** An agent taken out of the draft: where it stood, and the agents that reported to it. */
export type Removed = { role: RoleDraft; at: number; children: string[] };
/** Who the agents below `role` report to without it: its own parent, or you when that is the agent itself (a loop). */
const above = (role: RoleDraft, below: string) => (role.parent === below ? null : role.parent);
/** Without agent `i`. The agents below it move up to its own parent, as the brain does for a saved team: Start refuses
 *  an agent that reports to one the team doesn't have. */
export function removeRole(roles: RoleDraft[], i: number): { roles: RoleDraft[]; removed: Removed } {
  const role = roles[i];
  const below = (r: RoleDraft) => r.parent === role.name;
  return {
    roles: roles.filter((_, j) => j !== i).map((r) => (below(r) ? { ...r, parent: above(role, r.name) } : r)),
    removed: { role, at: i, children: roles.filter(below).map((r) => r.name) },
  };
}
/** The agent back in its place; the agents below it report to it again, unless the person gave them another parent since. */
export function restoreRole(roles: RoleDraft[], { role, at, children }: Removed): RoleDraft[] {
  const back = roles.map((r) => (children.includes(r.name) && r.parent === above(role, r.name) ? { ...r, parent: role.name } : r));
  return [...back.slice(0, at), role, ...back.slice(at)];
}
