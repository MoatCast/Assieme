// The words about findings, shared by the Findings page, the result cards and the list's lines.
import type { FindingCheck, TaskDraft, TeamFinding } from "./bridge";
import { clock, dayKey, plural } from "./format";
import type { Mark } from "./ui/Status";

export const PRIORITY = { high: "High", medium: "Medium", low: "Low" } as const;
const RANK = { high: 0, medium: 1, low: 2 } as const;
const STATE = { open: 0, fixed: 1, ignored: 2 } as const;

export const isOpen = (f: TeamFinding) => f.state === "open";

/** Open findings by priority then age, then the fixed and the ignored ones. */
export const sorted = (all: TeamFinding[]) => [...all].sort((a, b) =>
  STATE[a.state] - STATE[b.state] || RANK[a.priority] - RANK[b.priority] || a.at_ms - b.at_ms || a.id - b.id);

/** "4 findings · 2 high priority", of the open ones. */
export function countLine(all: TeamFinding[]): string {
  const open = all.filter(isOpen);
  if (!open.length) return "No findings";
  const high = open.filter((f) => f.priority === "high").length;
  return plural(open.length, "finding") + (high ? ` · ${high} high priority` : "");
}

const last = (f: TeamFinding, ...results: FindingCheck["result"][]) => f.checks.filter((c) => results.includes(c.result)).pop();

/** The first confirmation, unless a later check could not reproduce the problem. */
export const confirmation = (f: TeamFinding) =>
  last(f, "confirmed", "not_reproduced")?.result === "confirmed" ? f.checks.find((c) => c.result === "confirmed") : undefined;

/** The latest check of a fix; one of a fix the person discarded no longer counts. */
export const lastFix = (f: TeamFinding) => {
  const fix = last(f, "fixed", "not_fixed");
  return fix && fix.at_ms > (f.task?.discarded_ms ?? 0) ? fix : undefined;
};

/** The fixes these agents made that are not on the main branch yet. */
export const unmergedFixes = (all: TeamFinding[], roles: string[]) =>
  all.filter((f) => f.state === "fixed" && roles.includes(f.task?.role ?? "") && f.task?.merged === false);

/** What discarding those fixes does, for the discard sheet; "" without any. */
export function discardLine(fixes: TeamFinding[]): string {
  const n = fixes.length;
  if (!n) return "";
  const high = fixes.filter((f) => f.priority === "high").length;
  const what = high === n ? plural(n, "high priority finding") : plural(n, "finding");
  const are = n === 1 ? "is" : "are";
  const some = high && high < n ? `, ${high} of them high priority` : "";
  return `${what} ${are} fixed in this work${some}. ${n === 1 ? "It opens" : "They open"} again if you discard it.`;
}

/** You moved its Board task to Done, after whatever was checked. */
export const closedByYou = (f: TeamFinding) => {
  const fix = lastFix(f);
  const closed = f.task?.closed_ms;
  return f.state === "fixed" && closed != null && fix?.result !== "fixed" && (!fix || closed > fix.at_ms);
};

/** The line under a row: what happened to the finding, its mark and the agent it names; `short` without the agent. */
export function verdict(f: TeamFinding): { mark: Mark | null; short: string; pre: string; role?: string; post: string; mute?: boolean } {
  const fix = lastFix(f);
  if (fix?.result === "fixed") return { mark: "done", short: "Fix checked", pre: "Fix checked by ", role: fix.by, post: "" };
  if (closedByYou(f)) return { mark: null, short: "Closed by you", pre: "Closed by you", post: "" };
  if (fix) return { mark: "failed", short: "Not fixed", pre: "Not fixed, checked by ", role: fix.by, post: "" };
  if (f.state === "fixed") return { mark: null, short: "Fix not checked", pre: "Fix not checked", post: "" };
  const seen = last(f, "confirmed", "not_reproduced");
  if (seen?.result === "not_reproduced") return { mark: null, short: "Not reproduced", pre: "", role: seen.by, post: " could not reproduce it" };
  if (seen) return { mark: "done", short: "Confirmed", pre: "Confirmed by ", role: seen.by, post: "" };
  return { mark: null, short: "Not confirmed", pre: "Not confirmed by another agent", post: "", mute: true };
}

const punct = (s: string) => (/[.!?…]["”')]?$/.test(s) ? s : `${s}.`);

/** The New task panel filled in from a finding (frame 7). The sentence asking for a check is the panel's to add. */
export function taskDraft(f: TeamFinding): TaskDraft {
  const said = confirmation(f);
  const by = !said ? "." : `, confirmed by ${said.by}${said.evidence ? `: “${said.evidence}”` : "."}`;
  return {
    finding: f.id, title: `Fix: ${f.title}`, fixer: f.fixer, confirmedBy: said?.by ?? null,
    notes: `${f.file}, line ${f.line}. ${PRIORITY[f.priority]} priority. ${punct(f.explanation)} Found by ${f.by}${by}`,
  };
}

/** The end of a fix's notes: whoever confirmed the problem checks the fix, unless that agent makes it. */
export const askCheck = (checker: string | null | undefined, to: string | null) =>
  (checker && checker !== to ? `When fixed, ask ${checker} to check it.` : "");

const day = (ms: number) => new Date(ms).toLocaleDateString("en-GB", { day: "numeric", month: "short" });

/** "14:19"; "yesterday at 23:40"; "21 Dec, 23:40". */
export function stamp(ms: number, now = new Date()): string {
  const d = new Date(ms);
  if (dayKey(d) === dayKey(now)) return clock(d);
  const yesterday = new Date(now);
  yesterday.setDate(now.getDate() - 1);
  return dayKey(d) === dayKey(yesterday) ? `yesterday at ${clock(d)}` : `${day(ms)}, ${clock(d)}`;
}

/** As said in a sentence: "at 14:33". */
export function atTime(ms: number): string {
  const said = stamp(ms);
  return /^\d\d:/.test(said) ? `at ${said}` : said;
}
