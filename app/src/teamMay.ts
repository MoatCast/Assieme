// What a team may do, in words: the line beside New team's level choice and the panel "What Assieme does for this team".
import type { RoleDraft } from "./bridge";
import { guessKind } from "./BriefEditor";
import { andList } from "./format";
import { isFullKind, kindName } from "./kinds";
import { code } from "./newTeamSteps";
import { leads, levelOf, teamLevel } from "./PermissionsEditor";

const named = (rs: RoleDraft[]) => andList(rs.map((r) => code(r.name)));
/** The agents that merge, as the service has it (`preset::merges`): at the top with Full control, with work to merge. */
const mergers = (roles: RoleDraft[]) => roles.filter((r) => levelOf(r) === "full" && !r.parent && (r.checkout !== "read-only" || leads(r.name, roles)));

export function levelLine(roles: RoleDraft[]): string {
  const one = roles.length === 1, level = teamLevel(roles);
  const all = one ? "" : " A choice here applies to all.";
  const full = roles.filter((r) => levelOf(r) === "full");
  if (level === "full") return one ? "Does the whole job: installs, pushes, merges and releases. It decides without asking."
    : "Do the whole job: install, push, merge and release. They decide without asking.";
  if (level) {
    const what = level === "safe" ? (one ? "Edits, tests and commits in its own copy." : "Edit, test and commit in their own copies.")
      : one ? "Edits, tests, commits, installs packages and goes online." : "Edit, test, commit, install packages and go online.";
    return `${what} ${one ? "It asks" : "They ask"} you when a decision is needed.`;
  }
  if (full.length) return `${named(full)} ${full.length === 1 ? "has" : "have"} Full control, ${roles.length - full.length === 1 ? "the other doesn’t" : "the others don’t"}.${all}`;
  if (roles.every((r) => levelOf(r) === "read-only")) return `${one ? "Reads" : "Read"} the project and can’t edit it.${all}`;
  return `The agents have different permissions.${all}`;
}

export type SidePart = { title: string; text: string };
/** `jobs`: Settings' limit on full tests and builds at once (0: none); null: another machine, which has its own. */
export function sideParts(roles: RoleDraft[], jobs: 0 | 1 | 2 | null): SidePart[] {
  const one = roles.length === 1, all = teamLevel(roles) === "full";
  const full = roles.filter((r) => levelOf(r) === "full"), top = mergers(roles), open = full.filter((r) => r.secrets);
  const blind = roles.filter((r) => !isFullKind(r.agent)), kinds = [...new Set(blind.map((r) => kindName(r.agent)))];
  const stalled = blind.length
    ? `Assieme gets a stalled agent going again, except ${named(blind)}: it can’t tell when ${andList(kinds)} ${kinds.length === 1 ? "is" : "are"} stuck.`
    : "Assieme gets a stalled agent going again.";
  const queue = jobs === 1 ? " Full tests and builds run one at a time on this Mac." : jobs === 2 ? " At most two full tests or builds run at once on this Mac." : "";
  const reviewers = roles.filter((r) => (r.kind ?? guessKind(r.name)) === "reviewer" && top.some((t) => t.name === r.parent));
  // the approval is an instruction to the agent; only the tests are Assieme's own check
  const merging = reviewers.length
    ? `${top.length === 1 ? "is" : "are"} told to merge it into your branch once ${named(reviewers)} ${reviewers.length === 1 ? "approves" : "approve"}, and to push it.`
    : top.length === 1 ? "merges it into your branch and pushes it." : "merge it into your branch and push it.";
  const done = top.length ? `${named(top)} ${merging} Assieme runs the full tests before each merge, if the project has any. You can undo a merge for 24 hours, unless it is pushed or the branch gets another commit first.`
    : full.length ? `${named(full)} can push ${full.length === 1 ? "its own branch" : "their own branches"}. You read and merge the rest${full.length < roles.length ? ", and the other agents can’t push" : ""}.`
    : `You read it and merge it. The ${one ? "agent" : "agents"} can’t push.`;
  const closed = !all && !open.length || open.length === full.length ? "" : `Folders with passwords and keys${open.length ? `, except for ${named(open)}` : ""}.`;
  return [
    { title: one ? "Before it starts" : "Before they start", text: all ? `${one ? "The" : "Each"} agent is told to decide by itself and to record why.`
      : `${one ? "The" : "Each"} agent gets instructions written for its role, its coding agent and what it may do. You can change every line.` },
    { title: one ? "While it works" : "While they work", text: all ? `${one ? "It doesn’t" : "They don’t"} stop to ask you.${queue} Decisions are in Activity.` : `${stalled}${queue} Each step is in Activity.` },
    { title: "When work is done", text: done },
    ...(closed ? [{ title: "Still closed", text: closed }] : []),
  ];
}

/** How many agents the presets for bigger teams add when the team starts (the service's `preset::bigger`). */
export function addedAgents(roles: Pick<RoleDraft, "name">[], practices: Record<string, boolean>): number {
  const has = (n: string) => roles.some((r) => r.name === n);
  const critics = practices["research-pairs"] ? roles.filter((r) => /^(research|investigat)/i.test(r.name) && !r.name.endsWith("-critic") && !has(`${r.name}-critic`)).length : 0;
  return critics + (practices.steward && !has("steward") ? 1 : 0);
}

/** An agent's job on its row. The lead's own job says that it never edits; with Full control it also merges. */
export const jobNow = (r: RoleDraft, roles: RoleDraft[], builtIn: boolean) =>
  builtIn && r.checkout === "read-only" && mergers(roles).includes(r) ? "leads the team: hands out the work, then merges it." : r.job;
