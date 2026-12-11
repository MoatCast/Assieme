import { useState } from "react";
import { setupStatus, type SetupStatus } from "./bridge";
import { errorText } from "./format";
import { usePoll } from "./usePoll";


/** The setup status, asked every pollMs, one call at a time, only while `enabled`:
 *  asking starts the agents' own status commands, so it runs only while a setup step or an install needs it. */
export function useSetupStatus(enabled: boolean, pollMs = 3000) {
  const [status, setStatus] = useState<SetupStatus | null>(null);
  const [error, setError] = useState("");

  usePoll(async (live) => {
    try {
      const s = await setupStatus();
      if (live()) {
        setStatus(s);
        setError("");
      }
    } catch (e) {
      if (live()) setError(errorText(e));
    }
  }, pollMs, [], enabled);

  return { status, error };
}
