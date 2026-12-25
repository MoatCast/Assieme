import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { answers, handlers, invoke, listen, state } from "./test/updateMock";

vi.mock("@tauri-apps/api/core", () => ({ invoke: (...a: unknown[]) => invoke(...a) }));
vi.mock("@tauri-apps/api/webviewWindow", () => ({ getCurrentWebviewWindow: () => ({ listen }) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: (...a: unknown[]) => listen(...(a as [string, never])) }));

import { UPDATED_NOTICE_MS, UpdateNotice, UpdatedNotice } from "./UpdateNotice";
import { onOpenWhatsNew } from "./updates";

beforeEach(() => { invoke.mockReset(); handlers.clear(); });
const calls = () => invoke.mock.calls.map((c) => c[0]);

test("no notice until an update is downloaded; then a menu with Restart to update and What's new", async () => {
  answers({ state: state() });
  const { container } = render(<UpdateNotice />);
  await waitFor(() => expect(handlers.has("update-state")).toBe(true));
  expect(container).toBeEmptyDOMElement();
  act(() => handlers.get("update-state")!({ payload: state({ state: "ready", version: "0.5.0" }) }));
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Assieme 0.5.0 is ready" })); });
  expect(screen.getByText("Your agents keep running. Assieme is back in a few seconds.")).toBeInTheDocument();
  const whats = vi.fn();
  const off = onOpenWhatsNew(whats);
  await act(async () => { fireEvent.click(screen.getByRole("menuitem", { name: "What’s new in 0.5.0" })); });
  off();
  expect(whats).toHaveBeenCalled();
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Assieme 0.5.0 is ready" })); });
  await act(async () => { fireEvent.click(screen.getByRole("menuitem", { name: /Restart to update/ })); });
  expect(calls()).toContain("update_restart");
});

test("an update that didn't install says so, and why, until it is tried again", async () => {
  answers({ state: state({ state: "ready", version: "0.5.0", error: "Couldn’t install Assieme 0.5.0: no space left" }) });
  render(<UpdateNotice />);
  const notice = await screen.findByRole("button", { name: "Assieme 0.5.0 wasn’t installed" });
  await act(async () => { fireEvent.click(notice); });
  expect(screen.getByText("Couldn’t install Assieme 0.5.0: no space left")).toBeInTheDocument();
  await act(async () => { fireEvent.click(screen.getByRole("menuitem", { name: /Restart to update/ })); });
  expect(calls()).toContain("update_restart");
});

test("Updated to: What's new and × each end it for good; nothing opens by itself", async () => {
  answers({ state: state({ current: "0.5.0", updated: "0.5.0" }) });
  const whats = vi.fn();
  const off = onOpenWhatsNew(whats);
  render(<UpdatedNotice />);
  expect(await screen.findByText("Updated to 0.5.0")).toBeInTheDocument();
  expect(whats).not.toHaveBeenCalled();
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "What’s new" })); });
  expect(whats).toHaveBeenCalled();
  expect(calls()).toContain("update_seen");
  invoke.mockClear();
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Close" })); });
  expect(calls()).toEqual(["update_seen"]);
  off();
});

test("after an hour the notice goes for good", async () => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  answers({ state: state({ updated: "0.5.0" }) });
  render(<UpdatedNotice />);
  await act(async () => { await vi.advanceTimersByTimeAsync(0); });
  expect(screen.getByText("Updated to 0.5.0")).toBeInTheDocument();
  await act(async () => { await vi.advanceTimersByTimeAsync(UPDATED_NOTICE_MS); });
  expect(calls()).toContain("update_seen");
});
