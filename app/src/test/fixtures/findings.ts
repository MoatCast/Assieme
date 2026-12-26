// The trial's sign-in findings (Paper "Main window"), for the Findings page, result cards and the list's lines.
import type { FindingCheck, FindingTask, TeamFinding } from "../../bridge";

/** Today at HH:MM, in the milliseconds the brain sends. */
export const at = (h: number, m: number) => new Date(new Date().setHours(h, m, 0, 0)).getTime();

export const check = (over: Partial<FindingCheck> = {}): FindingCheck => ({
  by: "reviewer", result: "confirmed", evidence: "Sent 500 wrong passwords in a row. All 500 were checked.", at_ms: at(14, 28), ...over,
});

export const task = (over: Partial<FindingTask> = {}): FindingTask => ({
  id: "t1", status: "todo", role: "builder", told: "now", told_ms: at(14, 33), finished_ms: null, closed_ms: null, merged: false, discarded_ms: null, ...over,
});

export const finding = (over: Partial<TeamFinding> = {}): TeamFinding => ({
  id: 1, title: "Sign-in accepts unlimited password attempts", priority: "high", file: "auth/login.py", line: 42,
  explanation: "The sign-in endpoint checks every password it receives and never slows down or locks the account. Someone can try passwords until one works.",
  code: { from: 42, lines: ["def sign_in(email, password):", "    user = find_user(email)"] },
  by: "builder", address: "t-builder", at_ms: at(14, 19), checks: [check()], task: null, state: "open", fixer: "builder", ...over,
});

/** Frame 2's four, as the brain sends them: oldest first. */
export const FOUR: TeamFinding[] = [
  finding(),
  finding({ id: 2, title: "Failed sign-ins write the password to the log", line: 57, at_ms: at(14, 20), code: null }),
  finding({ id: 3, title: "Sessions stay valid for an hour after sign-out", priority: "medium", file: "auth/session.py", line: 88, at_ms: at(14, 21) }),
  finding({ id: 4, title: "Error text shows whether an email has an account", priority: "low", file: "auth/errors.py", line: 19, at_ms: at(14, 22), checks: [] }),
];
