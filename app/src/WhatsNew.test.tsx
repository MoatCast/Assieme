import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { answers, handlers, invoke, listen, state } from "./test/updateMock";

vi.mock("@tauri-apps/api/core", () => ({ invoke: (...a: unknown[]) => invoke(...a) }));
vi.mock("@tauri-apps/api/webviewWindow", () => ({ getCurrentWebviewWindow: () => ({ listen }) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: (...a: unknown[]) => listen(...(a as [string, never])) }));

import { WhatsNew, WhatsNewHost, notesBlocks, releaseParts } from "./WhatsNew";

const RELEASES = [
  { version: "0.5.0", date: "2026-12-20", notes: "### Not downloaded here", installed: false },
  { version: "0.4.0", date: "2026-12-13", notes: "## Smarter about your agents\nAssieme reads each agent’s window.\n\nAbout 100 bugs fixed.", installed: true },
  { version: "0.3.1", date: "2026-11-30", notes: "- A fix", installed: false },
  { version: "0.1.0", date: "2026-11-14", notes: "First", installed: false },
];

const ART = "https://raw.githubusercontent.com/MoatCast/assieme/main/art/releases/0.10.0/teams-come-back.png";
const MARKED = `## Teams come back <!-- feature -->
![](${ART})
After a restart, one click
continues each conversation.

- <!-- icon: message --> Messages wait while you type. An agent’s prompt keeps your unsent text.`;

beforeEach(() => { invoke.mockReset(); handlers.clear(); });

test("release parts: a marked heading is a feature, a marked item a small change, the rest stays notes", () => {
  expect(releaseParts(MARKED)).toEqual({
    features: [{ title: "Teams come back", text: "After a restart, one click continues each conversation.", picture: ART }],
    small: [{ icon: "message", text: "Messages wait while you type", more: "An agent’s prompt keeps your unsent text." }],
    rest: [],
  });
  const three = releaseParts(["One", "Two", "Three"].map((t) => `## ${t} <!-- feature -->\nAbout ${t}.`).join("\n\n"));
  expect(three.features.map((f) => f.title)).toEqual(["One", "Two"]);
  expect(three.rest).toEqual([{ heading: "Three" }, { text: "About Three." }]);
  expect(releaseParts("- <!-- icon: rocket --> Faster").small).toEqual([{ icon: "change", text: "Faster", more: "" }]);
  for (const url of ["https://example.com/a.png", "https://raw.githubusercontent.com/MoatCast/assieme/../../other/a.png"]) {
    expect(releaseParts(`## A <!-- feature -->\n![](${url})\nText.`).features[0].picture).toBeNull();
  }
  const old = "## Security\nFixed **two** holes.\n\n- A fix";
  expect(releaseParts(old)).toEqual({ features: [], small: [], rest: notesBlocks(old) });
});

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
  expect(screen.getByText("Downloaded today. Your agents keep running.")).toBeInTheDocument();
  expect(screen.getByRole("heading", { name: "What’s new in 0.5.0" })).toBeInTheDocument();
  expect(screen.getByText("Windows")).toBeInTheDocument();
  expect(await screen.findByText("The version you have")).toBeInTheDocument();
  expect(screen.getByText("13 December")).toBeInTheDocument();
  expect(screen.getByText("Smarter about your agents")).toBeInTheDocument();
  expect(screen.queryByText("Up to date")).toBeNull();
  expect(screen.queryByText("A fix")).toBeNull(); // the older versions are folded
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "2 older versions" })); });
  expect(screen.getByText("14 November, first release")).toBeInTheDocument();
  expect(screen.queryByText("A fix")).toBeNull();
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: /0\.3\.1/ })); });
  expect(screen.getByText("A fix")).toBeInTheDocument();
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
  expect(screen.getByRole("heading", { name: "What’s new in 0.4.0" })).toBeInTheDocument();
  expect(screen.queryByText("Up to date")).toBeNull(); // not known: the list never came
  expect(screen.queryByRole("button", { name: "Restart to update" })).toBeNull();
});

test("with no update waiting it shows the version you have, up to date", async () => {
  answers({ releases: RELEASES.slice(1) });
  render(<WhatsNew onClose={() => {}} state={state()} />);
  expect(await screen.findByText("Up to date")).toBeInTheDocument();
  expect(screen.getByText("Smarter about your agents")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Restart to update" })).toBeNull();
});

test("a marked release shows its features and small changes, and folds the rest", async () => {
  answers({ releases: [] });
  render(<WhatsNew onClose={() => {}} state={state({ state: "ready", version: "0.5.0", notes: `${MARKED}\n\n## Security\nOne hole closed.` })} />);
  expect(screen.getByText("Teams come back")).toBeInTheDocument();
  expect(screen.getByText("Messages wait while you type")).toHaveAccessibleDescription("An agent’s prompt keeps your unsent text.");
  expect(screen.queryByText("One hole closed.")).toBeNull();
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "All changes in 0.5.0" })); });
  expect(screen.getByText("One hole closed.")).toBeInTheDocument();
  const image = document.querySelector("img")!;
  expect(image.src).toBe(ART);
  fireEvent.error(image);
  expect(document.querySelector("img")).toBeNull();
  expect(screen.getByText("After a restart, one click continues each conversation.")).toBeInTheDocument();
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
