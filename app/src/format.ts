/** Small text and time helpers shared by the screens, so a wording change is made in one place. */

/** The words of a caught error. The app's bridge rejects with a plain string, not an Error. */
export const errorText = (e: unknown): string => (e instanceof Error ? e.message : String(e));

/** What a refused action says when the background service is older than the app and has no such method. */
export const NOT_YET = "This action isn’t available yet. Update Assieme to use it.";

/** "1 task", "3 tasks"; a plural that isn't just an "s" is passed as `many`. */
export const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;
/** Tests that did not finish, where no run failed: they are not said to have failed. An older service does not tell. */
export const didNotFinish = (t?: { none_failed?: boolean | null } | null) => !!t?.none_failed;
/** A pass of the change as it merges now, in which a test ran: only that is shown as "Tests pass". */
export const passes = (t?: { state: string; tested?: string | null; none_ran?: boolean | null } | null) =>
  t?.state === "ok" && t.tested === "together" && !t.none_ran;
export const agentsCount = (n: number) => plural(n, "agent");

/** "a", "a and b", "a, b and c". */
export const andList = (xs: string[]) => (xs.length < 2 ? xs.join("") : `${xs.slice(0, -1).join(", ")} and ${xs[xs.length - 1]}`);

/** "14:05" in local time. */
export const clock = (d: Date) => `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;

/** The local day as the brain writes a row's day ("2026-11-20"): fix rows of earlier days are history, not "today". */
export const dayKey = (d = new Date()) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;

export const upperFirst = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);
/** For text that goes on in a sentence; a product's name keeps its capital. */
export const lowerFirst = (s: string) => (/^(Claude|Codex|Assieme)\b/.test(s) ? s : s.charAt(0).toLowerCase() + s.slice(1));

/** A task as a title: its first sentence, up to a full stop, a colon or the line's end. A short opening such as "Fix:" goes on. */
export function taskTitle(task: string): string {
  const line = task.trim().replace(/^#+\s+/, "").split("\n", 1)[0].trim();
  for (const m of line.matchAll(/[.?!:](?=\s|$)/g)) {
    if (m[0] === ":" ? m.index >= 20 : !/\b(e\.g|i\.e|etc|vs)$/.test(line.slice(0, m.index))) return line.slice(0, m.index + (/[?!]/.test(m[0]) ? 1 : 0));
  }
  return line;
}

/** Ends the text with a full stop unless it already ends a sentence. */
export const sentence = (s: string) => (/[.!?”…]$/.test(s) ? s : `${s}.`);

/** Tokens as Paper writes them: 10M, 38K. */
export function tokens(n: number) {
  if (n >= 1e6) return `${(n / 1e6).toFixed(1).replace(/\.0$/, "")}M`; // 10M, as Paper writes it
  if (n >= 1e3) return `${Math.round(n / 1e3)}K`;
  return String(n);
}
