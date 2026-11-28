import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { BringOverFound, TeamDraft } from "./bridge";

const b = vi.hoisted(() => ({
  bringOverFind: vi.fn(), bringOverWorkspaces: vi.fn(), bringOverImport: vi.fn(), herdrImport: vi.fn(),
  pickScript: vi.fn(), pickFolder: vi.fn(),
}));
vi.mock("./bridge", async (orig) => ({ ...(await orig<typeof import("./bridge")>()), ...b }));

import BringOver from "./BringOver";

const DRAFT: TeamDraft = { id: "d1", project: "/Users/me/shop", task: "", roles: [], practices: {}, why: "", from: "bringover" };
const FOUND: BringOverFound = {
  projects: [
    { id: "conductor:/p/shop", tool: "conductor", label: "checkout-service", summary: "3 workspaces · Claude Code, Codex · 2 with unmerged work", count: 3, running: null },
    { id: "claude-squad:/p/ml", tool: "claude-squad", label: "ml-pipeline", summary: "2 sessions · Claude Code", count: 2, running: null },
    { id: "herdr:running:shop-api", tool: "herdr", label: "shop-api", summary: "Running in herdr · 9 agents", count: 9,
      running: "Still running in herdr: stop it there first." },
    { id: "other:/p/billing", tool: "other", label: "billing-web", summary: "2 workspaces · Codex", count: 2, running: null },
  ],
  unreadable: [], problems: [], looked_for: ["Conductor", "Vibe Kanban", "Claude Squad", "herdr"],
};
const WORKSPACES = {
  label: "checkout-service", tool: "Conductor",
  rows: [
    { name: "tokyo", branch: "feature/retry-backoff", ticked: true, becomes: "Becomes builder-1 · Claude Code, Opus · 4 commits not merged", note: "" },
    { name: "lisbon", branch: "fix/tax-rounding", ticked: true, becomes: "Becomes builder-2 · Codex · 1 commit not merged", note: "" },
    { name: "osaka", branch: "chore/deps", ticked: false, becomes: "Becomes builder-3 · Claude Code · nothing new yet",
      note: "Left out: nothing new on its branch. Tick it to bring it anyway." },
  ],
  scripts: [
    { which: "setup" as const, line: "npm ci", becomes: "runs in each new agent’s copy" },
    { which: "run" as const, line: "npm run dev", becomes: "becomes the live preview" },
  ],
};
const flush = () => act(async () => {});

beforeEach(() => {
  vi.clearAllMocks();
  b.bringOverFind.mockResolvedValue(FOUND);
  b.bringOverWorkspaces.mockResolvedValue(WORKSPACES);
  b.bringOverImport.mockResolvedValue(DRAFT);
  b.herdrImport.mockResolvedValue({ ...DRAFT, from: "herdr" });
});
afterEach(cleanup);

async function open() {
  const onImported = vi.fn();
  const onClose = vi.fn();
  render(<BringOver onClose={onClose} onImported={onImported} />);
  await flush();
  return { onImported, onClose };
}

test("lists what other tools left, grouped by tool, and says when a team still runs there", async () => {
  await open();
  for (const h of ["From Conductor", "From Claude Squad and herdr", "Other agent work found in its copies and agent history"]) screen.getByText(h);
  screen.getByText(": 3 workspaces, Claude Code, Codex, 2 with unmerged work");
  screen.getByText("Still running in herdr: stop it there first.");
  screen.getByText("+7");
});

test("A new team goes back to New team", async () => {
  const { onClose } = await open();
  fireEvent.click(screen.getByRole("button", { name: /A new team/ }));
  expect(onClose).toHaveBeenCalled();
});

test("a herdr team shows what it becomes; untick its agents and only the kept ones go over", async () => {
  b.herdrImport.mockResolvedValue({ ...DRAFT, from: "herdr", label: "shop-api", running: "shop-api", task: "Add a cart",
    roles: ["lead", "builder-1", "builder-2"].map((name) => ({ name, agent: "claude", job: "", checkout: "branch", parent: null, brief: "" })) });
  const { onImported } = await open();
  fireEvent.click(screen.getAllByRole("button", { name: "Bring over ›" })[2]);
  await flush();
  expect(b.herdrImport).toHaveBeenCalledWith("running:shop-api");
  screen.getByText(/shop-api is still running in herdr/);
  screen.getByText("2 agents keep their names");
  fireEvent.click(screen.getByRole("button", { name: "Show all 2 ›" }));
  fireEvent.click(screen.getByRole("checkbox", { name: "builder-2" }));
  fireEvent.click(screen.getByRole("button", { name: "Continue with 2 agents" }));
  expect(onImported.mock.calls[0][0].roles.map((r: { name: string }) => r.name)).toEqual(["lead", "builder-1"]);
});

test("what it becomes: ticks follow the person, builders renumber, scripts are each a choice, and Back returns", async () => {
  const { onImported } = await open();
  fireEvent.click(screen.getAllByRole("button", { name: "Bring over ›" })[0]);
  await flush();
  screen.getByText("Claude Code, Opus: 4 commits not merged");
  screen.getByText("Tick it to bring it anyway.", { exact: false });
  fireEvent.click(screen.getByRole("checkbox", { name: "tokyo" }));
  screen.getByText("builder-1");  // lisbon is now the first builder
  fireEvent.click(screen.getByRole("checkbox", { name: "npm ci" }));
  fireEvent.click(screen.getByRole("button", { name: "Continue with 1 agent" }));
  await flush();
  expect(b.bringOverImport).toHaveBeenCalledWith("conductor:/p/shop", ["lisbon"]);
  expect(onImported).toHaveBeenCalledWith(expect.objectContaining({ allow_scripts: [] }));
  cleanup();
  await open();
  fireEvent.click(screen.getAllByRole("button", { name: "Bring over ›" })[0]);
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "‹ Back" }));
  screen.getByRole("heading", { name: "Bring your team over" });
});

test("nothing ticked can't be brought over", async () => {
  await open();
  fireEvent.click(screen.getAllByRole("button", { name: "Bring over ›" })[0]);
  await flush();
  fireEvent.click(screen.getByRole("checkbox", { name: "tokyo" }));
  fireEvent.click(screen.getByRole("checkbox", { name: "lisbon" }));
  expect((screen.getByRole("button", { name: "Continue with 0 agents" }) as HTMLButtonElement).disabled).toBe(true);
});

test("nothing found names the tools; a project folder is looked in", async () => {
  b.bringOverFind.mockResolvedValueOnce({ ...FOUND, projects: [] });
  b.pickFolder.mockResolvedValue("/p/shop");
  await open();
  screen.getByText(/No agent work from other tools on this Mac. Assieme looks for Conductor, Vibe Kanban, Claude Squad and herdr/);
  fireEvent.click(screen.getByRole("button", { name: "Choose a project folder" }));
  await flush();
  expect(b.bringOverFind).toHaveBeenLastCalledWith("/p/shop");
});

test("a launch script imports through herdr's reader, and a failure says why", async () => {
  b.pickScript.mockResolvedValue("/p/start.sh");
  b.herdrImport.mockRejectedValueOnce(new Error("That script starts no agents."));
  const { onImported } = await open();
  fireEvent.click(screen.getByRole("button", { name: "a launch script" }));
  await flush();
  screen.getByText("That script starts no agents.");
  fireEvent.click(screen.getByRole("button", { name: "a launch script" }));
  await flush();
  expect(b.herdrImport).toHaveBeenLastCalledWith("script:/p/start.sh");
  expect(onImported).toHaveBeenCalled();
});

test("a tool that couldn't be read says so, and Escape closes", async () => {
  b.bringOverFind.mockResolvedValueOnce({ ...FOUND, unreadable: ["Vibe Kanban"] });
  const { onClose } = await open();
  screen.getByText("Couldn’t read Vibe Kanban.");
  fireEvent.keyDown(window, { key: "Escape" });
  expect(onClose).toHaveBeenCalled();
});
