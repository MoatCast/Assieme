import { vi } from "vitest";
import type { Release, UpdateState } from "../updates";

/** Mocks Tauri's invoke and a window's listen for the update pieces: `import "./test/updateMock"` comes first via vi.mock. */
export const invoke = vi.fn();
export const handlers = new Map<string, (e: { payload: unknown }) => void>();
export const listen = vi.fn(async (event: string, run: (e: { payload: unknown }) => void) => {
  handlers.set(event, run);
  return () => handlers.delete(event);
});

export const state = (over: Partial<UpdateState> = {}): UpdateState => ({
  state: "idle", current: "0.4.0", version: null, checked_at: null, notes: null, downloaded_at: null, updated: null, ...over,
});

/** What each command answers; anything else answers undefined. */
export function answers(a: { state?: UpdateState; releases?: Release[] | Error }) {
  invoke.mockImplementation(async (cmd: string) => {
    if (cmd === "update_state") return a.state ?? state();
    if (cmd === "release_notes") {
      if (a.releases instanceof Error) throw a.releases;
      return { releases: a.releases ?? [] };
    }
  });
}
