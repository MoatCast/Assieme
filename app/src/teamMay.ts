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

export type SidePart = { title: string; text?: string };
/** What Assieme does for the team, one row each; the first is the instructions.
 *  `jobs`: Settings' limit on full tests and builds at once (0: none); null: another machine, which has its own. */
export function sideParts(roles: RoleDraft[], jobs: 0 | 1 | 2 | null): SidePart[] {
  const one = roles.length === 1, all = teamLevel(roles) === "full";
  const full = roles.filter((r) => levelOf(r) === "full"), top = mergers(roles), open = full.filter((r) => r.secrets);
  const blind = roles.filter((r) => !isFullKind(r.agent)), kinds = [...new Set(blind.map((r) => kindName(r.agent)))];
  const reviewers = roles.filter((r) => (r.kind ?? guessKind(r.name)) === "reviewer" && top.some((t) => t.name === r.parent));
  const parts: SidePart[] = [all
    ? { title: one ? "Tells the agent to decide by itself" : "Tells each agent to decide by itself", text: "And to record why. Decisions are in Activity." }
    : { title: one ? "Gives the agent its own instructions" : "Gives each role its own instructions" }];
  if (!all) parts.push({ title: one ? "Gets a stalled agent going again" : "Gets stalled agents going again",
    ...(blind.length && { text: `Except ${named(blind)}: it can’t tell when ${andList(kinds)} ${kinds.length === 1 ? "is" : "are"} stuck.` }) });
  // the approval is an instruction to the agent; only the tests are Assieme's own check
  if (top.length) parts.push({ title: `Tells ${named(top)} to merge and push`,
    text: `Into your branch${reviewers.length ? `, once ${named(reviewers)} ${reviewers.length === 1 ? "approves" : "approve"}` : ""}. The full tests run before each merge, if the project has any.` });
  if (jobs) parts.push({ title: jobs === 1 ? "Runs full tests and builds one at a time" : "Runs at most two full tests or builds at once" });
  if (top.length) parts.push({ title: "Lets you undo a merge for 24 hours", text: "Unless it is pushed or the branch gets another commit first." });
  else if (full.length) parts.push({ title: "Leaves the other merges to you",
    text: `You read the work first. ${named(full)} can push ${full.length === 1 ? "its own branch" : "their own branches"}.${full.length < roles.length ? " The other agents can’t push." : ""}` });
  else parts.push({ title: "Leaves the merge to you", text: `You read the work first. The ${one ? "agent" : "agents"} can’t push.` });
  if ((all || open.length) && open.length !== full.length) parts.push({ title: "Keeps folders with passwords and keys closed",
    ...(open.length && { text: `Except for ${named(open)}.` }) });
  return parts;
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
