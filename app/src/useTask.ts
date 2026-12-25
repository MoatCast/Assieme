import { useEffect, useState } from "react";
import { teamTask } from "./bridge";

/** The team's task, its page's title; null while unknown and without one, where the team's name stands. */
export function useTask(team: string): string | null {
  const [task, setTask] = useState<string | null>(null);
  useEffect(() => {
    let stopped = false;
    setTask(null);
    teamTask(team).then((t) => !stopped && setTask(t.task || null), () => {});
    return () => { stopped = true; };
  }, [team]);
  return task;
}
