import { useEffect, useState } from "react";
import { teamTimeline, type TeamMap, type Timeline } from "./bridge";
import { errorText } from "./format";
import { usePoll } from "./usePoll";

/** The team's day for Score and Flow, read every 15 s; `problem` says why it couldn't be, and what was read before stays. */
export function useTimeline(team: string, map: TeamMap) {
  const [timeline, setTimeline] = useState<Timeline | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [now, setNow] = useState(() => Date.now());
  // An agent's state changing (working → done) reloads at once: a 15 s wait left its bar open and growing after it finished.
  const states = map.panes.map((p) => `${p.role}:${p.state}`).join(",");

  useEffect(() => setTimeline(null), [team]); // another team's bars never carry over; a failed reload of this team's keeps its own (bug 62)

  usePoll(async (live) => {
    let next: number | undefined;
    try {
      const t = await teamTimeline(team);
      if (!live()) return;
      setTimeline(t);
      setProblem(null);
      if (t.ready === false) next = 2000; // the service has just started and is still reading today's logs
    } catch (e) {
      if (!live()) return;
      setProblem(errorText(e));
    }
    setNow(Date.now());
    return next;
  }, 15000, [team, states]);

  return { timeline, problem, now };
}
