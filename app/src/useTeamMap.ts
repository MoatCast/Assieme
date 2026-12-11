// One poll feeds the list and the panel: the team's map and every team's work to review (this team's first).
import { useCallback, useEffect, useRef, useState } from "react";
import { reviewWaiting, teamMap, type ReviewWaiting, type TeamMap } from "./bridge";
import { brainGone } from "./Offline";

export function useTeamMap(team: string | null, pollMs: number) {
  const [got, setGot] = useState<{ team: string; map: TeamMap; at: number } | null>(null);
  const [waiting, setWaiting] = useState<ReviewWaiting[]>([]);
  const [offline, setOffline] = useState(false);
  const refresh = useRef<() => void>(() => {});

  useEffect(() => {
    if (!team) { // no team: only other teams' work to review (the empty panel lists it), on the same interval
      let stopped = false;
      let timer: ReturnType<typeof setTimeout> | undefined;
      const poll = async () => {
        const w = await reviewWaiting().catch(() => null);
        if (stopped) return;
        if (w) setWaiting(w);
        timer = setTimeout(poll, pollMs);
      };
      void poll();
      return () => { stopped = true; clearTimeout(timer); };
    }
    let stopped = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let busy = false;
    let again = false; // a refresh asked for while a poll was out: that poll may have read the state before the change
    const poll = async () => {
      if (busy) { again = true; return; }
      busy = true;
      again = false;
      clearTimeout(timer);
      try {
        const [m, w] = await Promise.all([teamMap(team), reviewWaiting().catch(() => null)]);
        if (!stopped) {
          setGot({ team, map: m, at: Date.now() });
          if (w) setWaiting([...w.filter((x) => x.team === team), ...w.filter((x) => x.team !== team)]); // else the last list stays
          setOffline(false);
        }
      } catch (e) {
        if (!stopped) setOffline(brainGone(e)); // the last map stays: rows keep their strength (Review Focus 3)
      }
      busy = false;
      if (!stopped) timer = setTimeout(poll, again ? 0 : pollMs);
    };
    refresh.current = () => void poll();
    void poll();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [team, pollMs]);

  // Another team's map never shows under this team's name, even for the moment before the new poll answers.
  const mine = got && got.team === team ? got : null;
  return { map: mine?.map ?? null, answeredAt: mine?.at, waiting, offline, refresh: useCallback(() => refresh.current(), []) };
}
