import { useCallback, useEffect, useRef } from "react";

/** Runs `fn` now and again `ms` after each run settles, until the screen goes away or `deps` change. `fn` is handed
 *  `live()` to check before it sets state, and answers `false` to stop, or a number of ms to wait instead of `ms`
 *  (0 asks again at once). Returns a function that polls now. `enabled` false pauses it. */
export function usePoll(fn: (live: () => boolean) => Promise<number | false | void>, ms: number, deps: unknown[], enabled = true) {
  const now = useRef(() => {});
  useEffect(() => {
    if (!enabled) return;
    let stopped = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const poll = async () => {
      clearTimeout(timer);
      const next = await fn(() => !stopped).catch(() => undefined); // each poll reports its own errors; a thrown one must not end the loop
      if (!stopped && next !== false) timer = setTimeout(poll, next ?? ms);
    };
    now.current = () => void poll();
    void poll();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [...deps, ms, enabled]); // eslint-disable-line react-hooks/exhaustive-deps
  return () => now.current();
}

/** usePoll whose "poll now" never overlaps the poll that is out: asked for meanwhile, it polls once more right after,
 *  as that poll may have read the state before the change. */
export function useQueuedPoll(fn: (live: () => boolean) => Promise<number | false | void>, ms: number, deps: unknown[], enabled = true) {
  const out = useRef<{ again: boolean } | null>(null); // the newest run, while it is out
  const now = usePoll(async (live) => {
    const run = (out.current = { again: false });
    const next = await fn(live).catch(() => undefined);
    if (out.current === run) out.current = null;
    return run.again ? 0 : next;
  }, ms, deps, enabled);
  const poll = useRef(now);
  poll.current = now;
  return useCallback(() => {
    if (out.current) out.current.again = true;
    else poll.current();
  }, []);
}
