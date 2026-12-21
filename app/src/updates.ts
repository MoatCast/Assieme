import { invoke } from "@tauri-apps/api/core";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { useEffect, useState } from "react";

/** Assieme checks once an hour and downloads a newer signed release by itself, with no dialog (Paper "Updates"). The one
 *  state lives in Tauri (`src-tauri/src/updates.rs`); every window reads it here. It installs at quit or at "Restart to update". */
export type UpdateState = {
  /** `checking` and `failed` show only after the person asked ("Check for updates"). */
  phase: "idle" | "checking" | "ready" | "failed";
  /** This build. */
  current: string;
  /** The version downloaded and ready, with the notes its release came with. */
  version: string | null;
  notes: string | null;
  /** Milliseconds since 1970 of the last answer from GitHub, and of the download. */
  checkedAt: number | null;
  downloadedAt: number | null;
  /** Set once after a restart into a new version ("Updated to 0.5.0") until `updateSeen`. */
  updated: string | null;
};
/** One published release (GitHub), newest first. `date` is "2026-12-13"; `body` is its notes in Markdown. */
export type Release = { version: string; date: string; body: string };

/** Check now (the panel's and Settings' "Check for updates"); the answer comes as the new state. */
export const updateCheck = () => invoke<UpdateState>("update_check");
/** Installs the downloaded update and starts the new version. The agents keep running. */
export const updateRestart = () => invoke<void>("update_restart");
/** The "Updated to" notice was clicked, closed or its hour passed: it does not come back. */
export const updateSeen = () => invoke<void>("update_seen");
export const releaseNotes = () => invoke<Release[]>("release_notes");
/** The change log in the team window used last: for the menu bar panel, which has no room for it. */
export const whatsNewInMain = () => invoke<void>("update_whats_new");

const mine = (event: string, run: () => void) => getCurrentWebviewWindow().listen(event, run);
/** What's New in Assieme (Assieme menu) and Help › What's New. */
export const onWhatsNew = (run: () => void) => mine("assieme-whats-new", run);
/** Help › Getting started. */
export const onGettingStarted = (run: () => void) => mine("assieme-getting-started", run);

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
    const listening = getCurrentWebviewWindow().listen<UpdateState>("assieme-update", (e) => live && setState(e.payload));
    invoke<UpdateState>("update_state").then((s) => live && setState((now) => now ?? s), () => {});
    return () => {
      live = false;
      void listening.then((off) => off());
    };
  }, []);
  return state;
}
