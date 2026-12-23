import type { RoleDraft } from "./bridge";

/** New team's answers, kept when the window closes mid-setup so the next New team can offer to continue. */
export type Saved = { machine: string | null; project: string; task: string; roles: RoleDraft[]; chosen: string;
  practices: Record<string, boolean>; at: "task" | "team";
  /** The name given with Rename team; absent or empty: the service names it. */
  name?: string;
  /** When it was kept (ms), for 8a's "You started a team here yesterday". */
  savedAt?: number };
const KEY = "assieme.newteam.draft";

export function saveDraft(s: Saved): void {
  try {
    localStorage.setItem(KEY, JSON.stringify({ ...s, savedAt: s.savedAt ?? Date.now() }));
  } catch {
    // storage refused: the draft is simply not kept
  }
}

export function loadDraft(): Saved | null {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) ?? "null");
    return v && typeof v.project === "string" && v.project && Array.isArray(v.roles) && typeof v.at === "string" ? v as Saved : null;
  } catch {
    return null;
  }
}

export function clearDraft(): void {
  try {
    localStorage.removeItem(KEY);
  } catch {
    // nothing to clear when storage is refused
  }
}
