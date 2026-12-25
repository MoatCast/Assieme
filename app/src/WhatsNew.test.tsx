import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { answers, handlers, invoke, listen, state } from "./test/updateMock";

vi.mock("@tauri-apps/api/core", () => ({ invoke: (...a: unknown[]) => invoke(...a) }));
vi.mock("@tauri-apps/api/webviewWindow", () => ({ getCurrentWebviewWindow: () => ({ listen }) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: (...a: unknown[]) => listen(...(a as [string, never])) }));

import { WhatsNew, WhatsNewHost, notesBlocks } from "./WhatsNew";

const RELEASES = [
  { version: "0.5.0", date: "2026-12-20", notes: "### Not downloaded here", installed: false },
  { version: "0.4.0", date: "2026-12-13", notes: "## Smarter about your agents\nAssieme reads each agent’s window.\n\nAbout 100 bugs fixed.", installed: true },
  { version: "0.3.1", date: "2026-11-30", notes: "- A fix", installed: false },
  { version: "0.1.0", date: "2026-11-14", notes: "First", installed: false },
];

beforeEach(() => { invoke.mockReset(); handlers.clear(); });

test("notes: headings are bold lines, lines of a paragraph join, list items stand alone", () => {
  expect(notesBlocks("## Teams\nOpen a team\nin a window.\n\n- One\n- **Two**\n")).toEqual([
    { heading: "Teams" }, { text: "Open a team in a window." }, { text: "One" }, { text: "Two" },
  ]);
  expect(notesBlocks("Download `Assieme-0.4.0.dmg`, open it.\n\n**The window**\n- Run `asm`, **now**.")).toEqual([{ sub: "The window" }, { text: "Run asm, now." }]);
});

test("a downloaded update leads, with its key; the installed version is open; older ones fold", async () => {
  answers({ releases: RELEASES });
  const restart = vi.fn();
  invoke.mockImplementation(async (c: string) => (c === "release_notes" ? { releases: RELEASES } : c === "update_restart" ? restart() : undefined));
  render(<WhatsNew onClose={() => {}} state={state({ state: "ready", version: "0.5.0", notes: "## Windows\nOpen a team.", downloaded_at: new Date().toISOString() })} />);
  expect(screen.getByText("Downloaded today. Your agents keep running while it restarts.")).toBeInTheDocument();
  expect(screen.getByText("Windows")).toBeInTheDocument();
  expect(await screen.findByText("13 December · Installed")).toBeInTheDocument();
  expect(screen.getByText("Smarter about your agents")).toBeInTheDocument();
  expect(screen.queryByText("A fix")).toBeNull(); // 0.3.1 is folded
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: /0\.3\.1/ })); });
  expect(screen.getByText("A fix")).toBeInTheDocument();
  expect(screen.getByText("14 November · First release")).toBeInTheDocument();
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Restart to update" })); });
  expect(restart).toHaveBeenCalled();
});

test("an update that didn't install says why under its key", async () => {
  answers({ releases: [] });
  render(<WhatsNew onClose={() => {}} state={state({ state: "ready", version: "0.5.0", error: "Couldn’t install Assieme 0.5.0: no space left" })} />);
  expect((await screen.findByRole("alert")).textContent).toBe("Couldn’t install Assieme 0.5.0: no space left");
});

test("with nothing downloaded there is no key, and a failed list says so", async () => {
  answers({ releases: new Error("offline") });
  render(<WhatsNew onClose={() => {}} state={state()} />);
  expect(await screen.findByText("Couldn’t reach GitHub")).toBeInTheDocument();
  expect(screen.getByText("Installed")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Restart to update" })).toBeNull();
});

test("the menu's event opens the sheet in this window, and Close shuts it", async () => {
  answers({ releases: RELEASES });
  render(<WhatsNewHost />);
  expect(screen.queryByRole("dialog")).toBeNull();
  await waitFor(() => expect(handlers.has("assieme-whats-new")).toBe(true));
  act(() => handlers.get("assieme-whats-new")!({ payload: null }));
  expect(await screen.findByRole("dialog", { name: "What’s new in Assieme" })).toBeInTheDocument();
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Close" })); });
  expect(screen.queryByRole("dialog")).toBeNull();
});
