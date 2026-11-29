import { PLAIN_TEXT } from "./ui";
import { useEffect, useState } from "react";
import { remoteRepos } from "./remote";
import "./Remote.css";

/** The project on a remote machine: typed (the folder picker can't see there), with its git repositories offered. */
export function RemoteProject({ machine, value, onChange, onDone }: {
  machine: string;
  value: string;
  onChange: (p: string) => void;
  onDone: (p: string) => void;
}) {
  const [repos, setRepos] = useState<string[]>([]);
  useEffect(() => { if (machine) void remoteRepos(machine).then(setRepos, () => setRepos([])); }, [machine]);
  return (
    <>
      <input {...PLAIN_TEXT} className="grow rm-path" aria-label="Project folder" list="rm-repos" value={value} disabled={!machine}
        placeholder={machine ? `~/project on ${machine}` : "Choose a machine first"} onChange={(e) => onChange(e.target.value)}
        onBlur={(e) => e.target.value.trim() && onDone(e.target.value.trim())}
        onKeyDown={(e) => e.key === "Enter" && value.trim() && onDone(value.trim())} />
      <datalist id="rm-repos">{repos.map((r) => <option key={r} value={r} />)}</datalist>
      {machine && <span className="muted">on {machine}</span>}
    </>
  );
}
