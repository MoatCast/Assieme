// The last answer to a question a screen asks when it opens, for as long as the window is open: the screen shows it at once
// when it opens again, in place of "Loading…", until the next answer comes.
import { useCallback, useState } from "react";

export const kept = new Map<string, unknown>();

/** `key`: the screen, and the team or agent it is about. undefined: never answered. */
export function useKept<T>(key: string): [T | undefined, (v: T) => void] {
  const [, setTick] = useState(0);
  const keep = useCallback((v: T) => {
    kept.set(key, v);
    setTick((n) => n + 1);
  }, [key]);
  return [kept.get(key) as T | undefined, keep];
}
