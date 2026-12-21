import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import { onUpdateState, updateState, type UpdateState as Bridged } from "./bridge";

export { onGettingStarted, onWhatsNew, releaseNotes, updateCheck, updateRestart, type Release } from "./bridge";

/** Assieme checks once an hour and downloads a newer signed release by itself, with no dialog (Paper "Updates"). The one
 *  state lives in Tauri (`src-tauri/src/updates.rs`); every window reads it here. It installs at quit or at "Restart to
 *  update". The bridge's `UpdateState`, plus what the notices and the sheet need. */
export type UpdateState = Bridged & {
  /** The notes the ready release came with. */
  notes?: string | null;
  /** ISO time of the download. */
  downloaded_at?: string | null;
  /** Set once after a restart into a new version ("Updated to 0.5.0") until `updateSeen`. */
  updated?: string | null;
};

/** The "Updated to" notice was clicked, closed or its hour passed: it does not come back. */
export const updateSeen = () => invoke<void>("update_seen");
/** The change log in the team window used last: for the menu bar panel, which has no room for it. */
export const whatsNewInMain = () => invoke<void>("update_whats_new");

const OPEN = "assieme-whats-new-open";
/** Opens the change log in this window (the notices, Settings). */
export const openWhatsNew = () => window.dispatchEvent(new Event(OPEN));
export const onOpenWhatsNew = (run: () => void) => {
  window.addEventListener(OPEN, run);
  return () => window.removeEventListener(OPEN, run);
};

/** The update state, now and as it changes (a check, a download, a restart). `null` until the first answer. */
export function useUpdateState(): UpdateState | null {
  const [state, setState] = useState<UpdateState | null>(null);
  useEffect(() => {
    let live = true;
    const listening = onUpdateState((s) => live && setState(s));
    updateState().then((s) => live && setState((now) => now ?? s), () => {});
    return () => {
      live = false;
      void listening.then((off) => off());
    };
  }, []);
  return state;
}
