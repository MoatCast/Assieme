// One poll feeds the list and the panel: the team's map and every team's work to review (this team's first).
import { useState } from "react";
import { reviewWaiting, teamMap, type ReviewWaiting, type TeamMap } from "./bridge";
import { errorText } from "./format";
import { brainGone } from "./Offline";
import { usePoll, useQueuedPoll } from "./usePoll";

export function useTeamMap(team: string | null, pollMs: number) {
  const [got, setGot] = useState<{ team: string; map: TeamMap; at: number } | null>(null);
  const [waiting, setWaiting] = useState<ReviewWaiting[]>([]);
  const [offline, setOffline] = useState(false);
  const [failed, setFailed] = useState<{ team: string; text: string } | null>(null);

  usePoll(async (live) => { // no team: only other teams' work to review (the empty panel lists it), on the same interval
    const w = await reviewWaiting().catch(() => null);
    if (w && live()) setWaiting(w);
  }, pollMs, [], !team);
  const refresh = useQueuedPoll(async (live) => {
    try {
      const [m, w] = await Promise.all([teamMap(team!), reviewWaiting().catch(() => null)]);
      if (!live()) return;
      setGot({ team: team!, map: m, at: Date.now() });
      if (w) setWaiting([...w.filter((x) => x.team === team), ...w.filter((x) => x.team !== team)]); // else the last list stays
      setOffline(false);
      setFailed(null);
    } catch (e) {
      if (!live()) return;
      setFailed({ team: team!, text: errorText(e) });
      setOffline(brainGone(e)); // the last map stays: rows keep their strength (Review Focus 3)
    }
  }, pollMs, [team], !!team);

  // Another team's map never shows under this team's name, even for the moment before the new poll answers.
  const mine = got && got.team === team ? got : null;
  return { map: mine?.map ?? null, answeredAt: mine?.at, waiting, offline, refresh,
    /** Why the team could not be read, while there is no map to show. */
    error: !mine && failed?.team === team ? failed.text : "" };
}
