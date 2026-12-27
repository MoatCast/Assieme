// The order to merge finished changes in (Paper "Finished card, merge order and review queue"): changes that share no file
// first, in the order they finished; then each set that shares files, the one to take first on top. A suggestion from
// file overlap only: changes to different files can still clash in meaning, and the merge check says so.

import type { ReviewWaiting } from "./bridge";

export type Change = { role: string; at: number; files: string[] };
/** One stop of the order: a change alone, or changes sharing `files`, `roles[0]` to take first and `why`. */
export type Step = { roles: string[]; files: string[]; why: string | null };

const shared = (a: Change, b: Change) => a.files.filter((f) => b.files.includes(f));

/** Finished first, then fewer files. */
const before = (a: Change, b: Change) => a.at - b.at || a.files.length - b.files.length;

export function mergeOrder(changes: Change[]): Step[] {
  const left = [...changes].sort(before);
  const alone: Step[] = [], sets: Step[] = [];
  while (left.length) {
    // the change and every change reachable through shared files
    const set = [left.shift()!];
    for (let i = 0; i < set.length; i++)
      for (let j = left.length - 1; j >= 0; j--)
        if (shared(set[i], left[j]).length) set.push(...left.splice(j, 1));
    if (set.length === 1) { alone.push({ roles: [set[0].role], files: [], why: null }); continue; }
    set.sort(before);
    const [first, ...rest] = set;
    const files = [...new Set(rest.flatMap((c) => shared(first, c)))];
    const earlier = rest.every((c) => first.at < c.at), smaller = rest.every((c) => first.files.length < c.files.length);
    const why = earlier && smaller ? "it finished first and is smaller" : earlier ? "it finished first" : smaller ? "it is smaller" : null;
    sets.push({ roles: set.map((c) => c.role), files, why });
  }
  return [...alone, ...sets];
}

/** The files a change shares with any other, for its Done row: "launch.rs", "launch.rs and 2 more". */
export function shares(change: Change, all: Change[]): string | null {
  const files = [...new Set(all.filter((c) => c.role !== change.role).flatMap((c) => shared(change, c)))];
  if (!files.length) return null;
  return files.length === 1 ? `\`${files[0]}\`` : `\`${files[0]}\` and ${files.length - 1} more`;
}

/** Work of several teams, one team after another, each in its merge order. */
export const waitingInOrder = (waiting: ReviewWaiting[]): ReviewWaiting[] => [...new Set(waiting.map((w) => w.team))].flatMap((team) => {
  const mine = waiting.filter((w) => w.team === team);
  const roles = mergeOrder(mine.map((w) => ({ role: w.role, at: w.at ?? 0, files: w.files ?? [] }))).flatMap((s) => s.roles);
  return roles.map((r) => mine.find((w) => w.role === r)!);
});
