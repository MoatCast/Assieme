import { useEffect, useState } from "react";
import { serviceInstall } from "./bridge";
import { Key } from "./ui";
import { errorText } from "./format";

/** Whether a failed call means the service is gone: its socket can't be reached (bridge.rs `connect`). A call that timed
 *  out or came back with an error did reach it, so the last view stays as it is. */
export const brainGone = (e: unknown) => /cannot reach .*brain\.sock: /.test(String(e));

/** Shown while the background service is gone: a short drop stays quiet, a long one offers the fix.
 *  team: a running team is on this screen, so it says that nothing is watching it. */
export default function Offline({ afterMs = 15000, team = false }: { afterMs?: number; team?: boolean }) {
  const [long, setLong] = useState(afterMs === 0);
  const [starting, setStarting] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    if (long) return;
    const timer = setTimeout(() => setLong(true), afterMs);
    return () => clearTimeout(timer);
  }, [afterMs, long]);

  if (!long) return <div className="offline">Reconnecting…</div>;

  const start = async () => {
    setStarting(true);
    setError("");
    try {
      await serviceInstall(); // the view's own poll hides this once the service answers
    } catch (e) {
      setError(errorText(e));
    } finally {
      setStarting(false);
    }
  };

  return (
    <div className="offline offline-long" role="alert">
      <p>{team
        ? "Assieme’s background service isn’t answering. Your agents keep running, but no fixes or notifications reach you until it does."
        : "Assieme’s service isn’t running. Start it to continue. Any agents you have running keep going."}</p>
      <Key kind="primary" size="sm" disabled={starting} onClick={start}>Start the background service</Key>
      {error && <p className="offline-error">It didn’t start: {error}</p>}
    </div>
  );
}
