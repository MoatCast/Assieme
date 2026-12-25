import { useState } from "react";
import { remoteConnect, remoteJob, remoteSetup, remoteTerminal, since, type Machine } from "./remote";
import { Key } from "./ui";
import "./Remote.css";
import { errorText } from "./format";
import { usePoll } from "./usePoll";


/** The team view's words while a team's machine can't be reached: Paper "v2 — Team: remote machine unreachable". */
export function awayTitle(line: Pick<Machine, "name" | "since_ms">) {
  return {
    title: `Can’t reach ${line.name}`,
    subtitle: `${line.since_ms ? `Since ${since(line.since_ms)}. ` : ""}Assieme keeps trying and reconnects as soon as ${line.name} is back. You can answer and make changes when it is back.`,
  };
}

/** The card at the top of the panel while a machine is away: reconnecting, a login only the person can give, in
 *  Terminal, or an Assieme there that is too old to connect. */
export default function Unreachable({ line, onRetried }: { line: Machine; onRetried: () => void }) {
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState("");
  const [updating, setUpdating] = useState(false); // also while its line goes down and up during the update
  const login = line.state === "needs_login";
  const old = updating || line.state === "needs_update";
  usePoll(async (live) => {
    const { job } = await remoteJob(line.target);
    if (!live() || (job && !job.done)) return;
    setUpdating(false);
    setNote(job?.error ?? "");
    onRetried();
    return false;
  }, 1000, [line.target], updating);
  const act = async () => {
    setBusy(true);
    setNote("");
    try {
      if (old) {
        await remoteSetup(line.target);
        return setUpdating(true);
      }
      if (login) await remoteTerminal({ machine: line.name });
      else await remoteConnect(line.name);
      onRetried();
    } catch (e) {
      setNote(errorText(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="rm-away" role="status">
      {login ? (
        <svg width="22" height="22" viewBox="0 0 22 22" aria-hidden="true" fill="none" stroke="var(--color-note-text)" strokeWidth="1.7" strokeLinecap="round">
          <circle cx="7.5" cy="11" r="4" /><path d="M11.5 11H19M16.5 11v3M19 11v2.5" />
        </svg>
      ) : (
        <svg width="22" height="22" viewBox="0 0 22 22" aria-hidden="true" fill="none" stroke="var(--color-control-edge)" strokeWidth="1.7" strokeLinecap="round">
          <path d="M3 8.5a12 12 0 0 1 16 0M6 11.8a7.5 7.5 0 0 1 10 0M9 15a3 3 0 0 1 4 0M3.5 3.5l15 15" />
        </svg>
      )}
      <b>{old ? `Assieme on ${line.name} is older than this one` : login ? `${line.name} wants you to log in again` : `Reconnecting to ${line.name}…`}</b>
      <p>{old ? "This Mac can’t connect to it until it is updated. Its agents keep working, and Assieme reconnects right after the update." : login ? "Its agents keep working. Open Terminal to log in, and Assieme reconnects right after." : awayTitle(line).subtitle}</p>
      {note && <p className="rm-error">{note}</p>}
      <Key size="sm" kind={login || old ? "primary" : "secondary"} disabled={busy || updating} onClick={act}>
        {old ? (busy || updating ? "Updating…" : "Update it") : login ? "Open Terminal" : busy ? "Trying…" : "Try now"}
      </Key>
    </div>
  );
}
