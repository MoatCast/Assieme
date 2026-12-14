// The person's own follow-up marks (Paper "Follow-up mark"): kept on this Mac per team, until they remove them.
// Assieme never sets or clears one; "needs you" is its signal, this one is the person's.
import { useSyncExternalStore } from "react";

const key = (team: string) => `assieme.marks.${team}`;

function subscribe(changed: () => void) {
  window.addEventListener("storage", changed);
  return () => window.removeEventListener("storage", changed);
}

function parse(stored: string | null): string[] {
  try {
    const v: unknown = JSON.parse(stored ?? "[]");
    return Array.isArray(v) ? v.filter((r) => typeof r === "string") : [];
  } catch {
    return [];
  }
}

export function useMarks(team: string | null) {
  const on = parse(useSyncExternalStore(subscribe, () => (team ? localStorage.getItem(key(team)) : null)));
  const toggle = (role: string) => {
    if (!team) return;
    localStorage.setItem(key(team), JSON.stringify(on.includes(role) ? on.filter((r) => r !== role) : [...on, role]));
    window.dispatchEvent(new Event("storage")); // the browser tells only the other windows
  };
  return { on, toggle };
}

/** Filled when marked, an outline when a click would mark. */
export function Flag({ on }: { on: boolean }) {
  return (
    <svg className={on ? "flag on" : "flag"} width="16" height="16" viewBox="0 0 16 16" aria-hidden="true" stroke="currentColor" strokeWidth="1.5"
      strokeLinecap="round" strokeLinejoin="round" fill="none">
      <path d="M4 2v12" />
      <path d="M4 2.5h9l-2.2 3 2.2 3H4" fill={on ? "currentColor" : "none"} />
    </svg>
  );
}
