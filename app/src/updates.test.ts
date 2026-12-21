import { renderHook, waitFor, act } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { answers, handlers, invoke, listen, state } from "./test/updateMock";

vi.mock("@tauri-apps/api/core", () => ({ invoke: (...a: unknown[]) => invoke(...a) }));
vi.mock("@tauri-apps/api/webviewWindow", () => ({ getCurrentWebviewWindow: () => ({ listen }) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: (...a: unknown[]) => listen(...(a as [string, never])) }));

import { onOpenWhatsNew, openWhatsNew, updateCheck, updateRestart, useUpdateState } from "./updates";

beforeEach(() => { invoke.mockReset(); handlers.clear(); });

test("the state is read at once and follows Tauri's announcements", async () => {
  answers({ state: state() });
  const { result } = renderHook(() => useUpdateState());
  expect(result.current).toBeNull();
  await waitFor(() => expect(result.current?.state).toBe("idle"));
  act(() => handlers.get("update-state")!({ payload: state({ state: "ready", version: "0.5.0" }) }));
  expect(result.current).toMatchObject({ state: "ready", version: "0.5.0" });
});

test("a late first read does not overwrite a newer announcement", async () => {
  let late!: (s: unknown) => void;
  invoke.mockImplementation(() => new Promise((r) => { late = r; }));
  const { result } = renderHook(() => useUpdateState());
  await waitFor(() => expect(handlers.has("update-state")).toBe(true));
  act(() => handlers.get("update-state")!({ payload: state({ state: "ready", version: "0.5.0" }) }));
  await act(async () => late(state()));
  expect(result.current?.state).toBe("ready");
});

test("leaving the page stops listening", async () => {
  answers({});
  const { unmount } = renderHook(() => useUpdateState());
  await waitFor(() => expect(handlers.size).toBe(1));
  unmount();
  await waitFor(() => expect(handlers.size).toBe(0));
});

test("check and restart are Tauri's commands", async () => {
  answers({});
  await updateCheck();
  await updateRestart();
  expect(invoke.mock.calls.map((c) => c[0])).toEqual(["update_check", "update_restart"]);
});

test("opening the change log reaches this window's host", () => {
  const run = vi.fn();
  const off = onOpenWhatsNew(run);
  openWhatsNew();
  off();
  openWhatsNew();
  expect(run).toHaveBeenCalledTimes(1);
});
