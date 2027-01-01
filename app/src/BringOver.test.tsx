import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import type { BringOverFound, TeamDraft } from "./bridge";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import BringOver from "./BringOver";
import { flush } from "./test/helpers";

const DRAFT: TeamDraft = { id: "d1", project: "/Users/me/shop", task: "", roles: [], practices: {}, why: "", from: "bringover" };
const FOUND: BringOverFound = {
  projects: [
    { id: "conductor:/p/shop", tool: "conductor", label: "checkout-service", summary: "3 in Conductor, 2 not merged", count: 3, running: null,
      last_used: new Date().toISOString() },
    { id: "claude-squad:/p/ml", tool: "claude-squad", label: "ml-pipeline", summary: "2 in Claude Squad", count: 2, running: null },
    { id: "other:/p/billing", tool: "other", label: "billing-web", summary: "2 copies from Codex and OpenCode", count: 2, running: null },
    { id: "herdr:running:shop-api", tool: "herdr", label: "shop-api", summary: "9 in herdr", where: "Running in herdr", count: 9,
      running: "Still running in herdr. Stop it there first." },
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
    { which: "setup" as const, line: "npm ci", becomes: "runs in each new agent’s copy", text: "#!/bin/sh\nnpm ci", ticked: true },
    { which: "archive" as const, line: "./scripts/cleanup.sh", becomes: "runs before a copy is archived", text: "rm -rf tmp", ticked: false },
    { which: "run" as const, line: "npm run dev", becomes: "becomes the live preview" },
  ],
};

beforeEach(() => {
  vi.clearAllMocks();
  b.bringOverFind.mockResolvedValue(FOUND);
  b.bringOverWorkspaces.mockResolvedValue(WORKSPACES);
  b.bringOverImport.mockResolvedValue(DRAFT);
  b.herdrImport.mockResolvedValue({ ...DRAFT, from: "herdr" });
});

async function open() {
  const onImported = vi.fn();
  const onClose = vi.fn();
  render(<BringOver onClose={onClose} onImported={onImported} />);
  await flush();
  return { onImported, onClose };
}
/** The rows' keys, in the page's order: checkout-service, ml-pipeline, shop-api, billing-web. */
const keys = () => screen.getAllByRole("button", { name: "Bring over" });
/** What is said about a control on pointing and on focus. */
const said = (el: Element) => document.getElementById(el.getAttribute("aria-describedby")!)!.textContent;
/** "Choose a folder…" or "Choose a launch script…", from the footer. */
const choose = (item: "folder" | "launch script") => {
  fireEvent.click(screen.getByRole("button", { name: "Choose a folder or launch script…" }));
  fireEvent.click(screen.getByRole("menuitem", { name: `Choose a ${item}…` }));
};

test("lists what other tools left in one list, other copies last, and says when a team still runs there", async () => {
  await open();
  expect([...document.querySelectorAll(".bring-source code")].map((x) => x.textContent)).toEqual(["checkout-service", "ml-pipeline", "shop-api", "billing-web"]);
  expect(screen.queryByRole("group")).toBeNull(); // no headings
  screen.getByText("3 in Conductor, 2 not merged");
  screen.getByText("Still running in herdr. Stop it there first.");
  expect(screen.queryByText("9 in herdr")).toBeNull(); // the running line stands in its place
  expect(said(screen.getByText("shop-api").closest(".bring-text")!)).toBe("Running in herdr");
  screen.getByText("+7");
});

test("the project used most recently has the ivory key, focused, and says so on focus; Start a new team goes back (Paper 3)", async () => {
  const { onClose, onImported } = await open();
  const ivory = keys()[0];
  expect(ivory).toHaveClass("ui-key-primary");
  expect(keys().slice(1).every((k) => k.classList.contains("ui-key-secondary"))).toBe(true);
  expect(said(ivory)).toBe("Used most recently, today");
  expect(document.activeElement).toBe(ivory);
  fireEvent.keyDown(ivory, { key: "ArrowDown" }); // Up and Down move between the rows
  expect(document.activeElement).toBe(keys()[1]);
  fireEvent.click(screen.getByRole("button", { name: "Start a new team" }));
  expect(onClose).toHaveBeenCalled();
  expect(onImported).not.toHaveBeenCalled();
});

test("a herdr team shows what it becomes; untick its agents and only the kept ones go over", async () => {
  b.herdrImport.mockResolvedValue({ ...DRAFT, from: "herdr", label: "shop-api", running: "shop-api", task: "Add a cart",
    roles: ["lead", "builder-1", "builder-2"].map((name) => ({ name, agent: "claude", job: "", checkout: "branch", parent: null, brief: "" })) });
  const { onImported } = await open();
  fireEvent.click(keys()[2]);
  await flush();
  expect(b.herdrImport).toHaveBeenCalledWith("running:shop-api");
  expect(screen.getByRole("alert").textContent).toContain("shop-api is still running in herdr. Stop it there before you start this team");
  screen.getByText("2 agents keep their names");
  fireEvent.click(screen.getByRole("button", { name: "Choose agents (2)" }));
  fireEvent.click(screen.getByRole("checkbox", { name: "builder-2" }));
  screen.getByText("1 of 2 chosen");
  screen.getByText("2 agents keep their names"); // the heading stays above the list
  screen.getByRole("button", { name: "Hide list" });
  expect(screen.getAllByRole("checkbox", { name: "2 agents" })[0]).toHaveAttribute("aria-checked", "mixed");
  fireEvent.click(screen.getByRole("button", { name: "Continue to Team and start" })); // Continue stays on while herdr runs
  expect(onImported.mock.calls[0][0].roles.map((r: { name: string }) => r.name)).toEqual(["lead", "builder-1"]);
});

test("Back while the workspaces are being brought over stays where Back went", async () => {
  const { onImported } = await open();
  fireEvent.click(keys()[0]);
  await flush();
  let done: (d: typeof DRAFT) => void = () => {};
  b.bringOverImport.mockReturnValueOnce(new Promise((ok) => { done = ok; }));
  fireEvent.click(screen.getByRole("button", { name: "Continue to Team and start" }));
  fireEvent.click(screen.getByRole("button", { name: /Back/ }));
  await act(async () => done(DRAFT));
  screen.getByRole("heading", { name: "Bring your team over" });
  expect(onImported).not.toHaveBeenCalled();
});

test("what it becomes: ticks follow the person, builders renumber, scripts are each a choice, and Back returns", async () => {
  const { onImported } = await open();
  fireEvent.click(keys()[0]);
  await flush();
  screen.getByText("Claude Code, Opus: 4 commits not merged");
  screen.getByText("No new changes in its copy. Tick it to bring it anyway.");
  fireEvent.click(screen.getByRole("checkbox", { name: "tokyo" }));
  screen.getByText("builder-1");  // lisbon is now the first builder
  fireEvent.click(screen.getByRole("checkbox", { name: "npm ci" }));
  fireEvent.click(screen.getByRole("button", { name: "Continue to Team and start" }));
  await flush();
  expect(b.bringOverImport).toHaveBeenCalledWith("conductor:/p/shop", ["lisbon"]);
  expect(onImported).toHaveBeenCalledWith(expect.objectContaining({ allow_scripts: [] }));
  cleanup();
  await open();
  fireEvent.click(keys()[0]);
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "‹ Back" }));
  screen.getByRole("heading", { name: "Bring your team over" });
});

test("nothing ticked can't be brought over", async () => {
  await open();
  fireEvent.click(keys()[0]);
  await flush();
  fireEvent.click(screen.getByRole("checkbox", { name: "tokyo" }));
  fireEvent.click(screen.getByRole("checkbox", { name: "lisbon" }));
  expect((screen.getByRole("button", { name: "Continue to Team and start" }) as HTMLButtonElement)).toBeDisabled();
});

test("nothing found names the tools; a project folder is looked in", async () => {
  b.bringOverFind.mockResolvedValueOnce({ ...FOUND, projects: [] });
  b.pickFolder.mockResolvedValue("/p/shop");
  await open();
  screen.getByText(/No agent work from other tools on this Mac. Assieme looks for Conductor, Vibe Kanban, Claude Squad and herdr/);
  choose("folder");
  await flush();
  expect(b.bringOverFind).toHaveBeenLastCalledWith("/p/shop");
});

test("a launch script imports through herdr's reader, and a failure says why", async () => {
  b.pickScript.mockResolvedValue("/p/start.sh");
  b.herdrImport.mockResolvedValue({ ...DRAFT, from: "herdr", roles: [{ name: "lead", agent: "claude", job: "", checkout: "branch", parent: null, brief: "" }],
    left_out: [{ name: "scout", why: "Gemini CLI can’t be brought over." }], notes: [{ text: "The --verbose setting was left out.", agents: [] }] });
  b.herdrImport.mockRejectedValueOnce(new Error("That script starts no agents."));
  const { onImported } = await open();
  choose("launch script");
  await flush();
  screen.getByText("That script starts no agents.");
  choose("launch script");
  await flush();
  expect(b.herdrImport).toHaveBeenLastCalledWith("script:/p/start.sh");
  // what it becomes comes first, as for a saved workspace: who is left out and what is lost
  expect(onImported).not.toHaveBeenCalled();
  screen.getByText(/This script starts 2 agents\./);
  screen.getByText("Gemini CLI can’t be brought over.");
  screen.getByText("The --verbose setting was left out.");
  fireEvent.click(screen.getByRole("button", { name: "Continue to Team and start" }));
  expect(onImported).toHaveBeenCalled();
});

test("a tool that couldn't be read says so, and Escape closes", async () => {
  b.bringOverFind.mockResolvedValueOnce({ ...FOUND, unreadable: ["Vibe Kanban"] });
  const { onClose } = await open();
  screen.getByText("Couldn’t read Vibe Kanban.");
  fireEvent.keyDown(window, { key: "Escape" });
  expect(onClose).toHaveBeenCalled();
});

test("scripts: setup on, cleanup off until read, and Show script shows what each runs (Paper 6)", async () => {
  await open();
  fireEvent.click(keys()[0]);
  await flush();
  expect(screen.getByRole("checkbox", { name: "npm ci" })).toHaveAttribute("aria-checked", "true");
  expect(screen.getByRole("checkbox", { name: "./scripts/cleanup.sh" })).toHaveAttribute("aria-checked", "false");
  screen.getByText(/before a copy is archived\. Off until you read it\./);
  fireEvent.click(screen.getAllByRole("button", { name: "Show script" })[1]);
  screen.getByText("rm -rf tmp");
  const block = (title: string) => screen.getByText(title).parentElement!.textContent;
  expect(block("How they start")).toBe("How they start2 agents start at the Safe level: each edits files and runs tests in its own copy, and you merge changes. You can change the level for each agent on Team and start.");
  expect(block("What doesn’t carry over")).toBe("What doesn’t carry overEnvironment variables.");
  fireEvent.click(screen.getByRole("checkbox", { name: "tokyo" }));
  expect(block("How they start")).toContain("1 agent starts at the Safe level: it edits files and runs tests in its own copy, and you merge changes.");
  fireEvent.click(screen.getByRole("checkbox", { name: "lisbon" }));
  expect(screen.queryByText("How they start")).toBeNull(); // nobody starts
});

test("herdr: renamed lead, agents left out, a shared folder, and Check again clears the running note (Paper 6b)", async () => {
  b.herdrImport.mockResolvedValue({ ...DRAFT, from: "herdr", label: "shop-api", running: "shop-api", task: "Add a cart",
    roles: [{ name: "planner", agent: "claude", model: "opus", effort: "high", job: "", checkout: "read-only", parent: null, brief: "", kind: "planner" },
      ...["builder-2", "builder-3"].map((name) => ({ name, agent: "claude" as const, job: "", checkout: "branch" as const, parent: "planner", brief: "" }))],
    renamed: [{ from: "lead", to: "planner" }], shared: ["builder-2", "builder-3"],
    left_out: [{ name: "helper", why: "Bringing over a Gemini CLI agent’s memory isn’t supported yet." }] });
  b.herdrFind.mockResolvedValue({ teams: [{ id: "x", label: "shop-api", where: "", agents: 3, running: false }] });
  await open();
  fireEvent.click(keys()[2]);
  await flush();
  expect(document.querySelector(".setup-head p")!.textContent).toContain("The task comes from lead’s first message: “Add a cart”.");
  expect([...document.querySelectorAll(".becomes-text b")].map((x) => x.textContent)).toContain("lead becomes planner");
  screen.getByText("Claude Code, Opus, High");
  screen.getByText("Bringing over a Gemini CLI agent’s memory isn’t supported yet.");
  expect(screen.getByRole("checkbox", { name: "helper" })).toBeDisabled();
  const block = (title: string) => screen.getByText(title).parentElement!.textContent;
  expect(block("How they start")).toBe("How they start2 agents start at the Safe level: each edits files and runs tests in its own copy. You can change the level on Team and start. " +
    "The planner is read-only. builder-2 and builder-3 shared the shop-api folder in herdr, so each gets a fresh copy; the other agents keep their copies.");
  expect(block("What doesn’t carry over")).toBe("What doesn’t carry overEnvironment variables and per-agent settings from herdr.");
  fireEvent.click(screen.getByRole("button", { name: "Check again" }));
  await flush();
  expect(screen.queryByRole("alert")).toBeNull();
  expect(screen.getByRole("status").textContent).toBe("shop-api stopped in herdr. You can start this team.");
});

test("herdr: a Check again that fails says why, and the key waits while it checks", async () => {
  b.herdrImport.mockResolvedValue({ ...DRAFT, from: "herdr", label: "shop-api", running: "shop-api" });
  let fail: (e: Error) => void = () => {};
  b.herdrFind.mockReturnValue(new Promise((_, reject) => { fail = reject; }));
  await open();
  fireEvent.click(keys()[2]);
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "Check again" }));
  expect(screen.getByRole("button", { name: "Checking…" })).toBeDisabled();
  fail(new Error("herdr didn’t answer."));
  await flush();
  screen.getByText("herdr didn’t answer.");
  expect(screen.getByRole("button", { name: "Check again" })).toBeEnabled();
});

/** A herdr team still running there, opened with a check under way; the answer says it has stopped. */
const checking = async () => {
  b.herdrImport.mockResolvedValue({ ...DRAFT, from: "herdr", label: "shop-api", running: "shop-api",
    roles: ["lead", "builder-1"].map((name) => ({ name, agent: "claude", job: "", checkout: "branch", parent: null, brief: "" })) });
  let answer: (r: object) => void = () => {};
  b.herdrFind.mockReturnValue(new Promise((r) => { answer = r; }));
  await open();
  fireEvent.click(keys()[2]);
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "Check again" }));
  return async () => { answer({ teams: [] }); await flush(); };
};

test("herdr: an agent unticked during a check stays unticked", async () => {
  const stopped = await checking();
  fireEvent.click(screen.getByRole("checkbox", { name: "lead" }));
  await stopped();
  expect(screen.getByRole("status").textContent).toContain("stopped in herdr");
  expect(screen.getByRole("checkbox", { name: "lead" })).toHaveAttribute("aria-checked", "false");
});

test("herdr: Back during a check doesn't open the page again", async () => {
  const stopped = await checking();
  fireEvent.click(screen.getByRole("button", { name: "‹ Back" }));
  await stopped();
  expect(screen.getByRole("heading", { name: "Bring your team over" })).toBeInTheDocument();
});

test("herdr: who only reads, and the reviewers stay available (Paper 6b)", async () => {
  const role = (name: string, kind: string, checkout = "branch") => ({ name, kind, agent: "claude" as const, job: "", checkout: checkout as "branch", parent: null, brief: "" });
  b.herdrImport.mockResolvedValue({ ...DRAFT, from: "herdr", label: "shop-api", roles: [role("planner", "planner", "read-only"), role("builder-1", "builder"),
    ...["reviewer-1", "reviewer-2", "reviewer-3"].map((n) => role(n, "reviewer", "read-only"))] });
  await open();
  fireEvent.click(keys()[2]);
  await flush();
  const starts = () => screen.getByText("How they start").parentElement!.textContent;
  expect(starts()).toContain("1 agent starts at the Safe level: it edits files and runs tests in its own copy.");
  expect(starts()).toContain("The planner and 3 reviewers are read-only; the reviewers stay available for work.");
  fireEvent.click(screen.getByRole("checkbox", { name: "planner" }));
  expect(starts()).toContain("3 reviewers are read-only and stay available for work.");
  fireEvent.click(screen.getByRole("button", { name: "Choose agents (4)" }));
  for (const n of ["builder-1", "reviewer-2", "reviewer-3"]) fireEvent.click(screen.getByRole("checkbox", { name: n }));
  expect(starts()).toBe("How they startThe reviewer is read-only and stays available for work.");
});

test("a tick list is one Tab stop: Up and Down move it, and it comes back to the box left last", async () => {
  await open();
  fireEvent.click(keys()[0]);
  await flush();
  const box = (name: string) => screen.getByRole("checkbox", { name });
  const stops = () => ["tokyo", "lisbon", "osaka"].map((n) => box(n).tabIndex);
  expect(stops()).toEqual([0, -1, -1]);
  box("tokyo").focus();
  fireEvent.keyDown(box("tokyo"), { key: "ArrowDown" });
  expect(document.activeElement).toBe(box("lisbon"));
  expect(stops()).toEqual([-1, 0, -1]);
  fireEvent.click(box("lisbon")); // drawn again: the stop stays
  expect(stops()).toEqual([-1, 0, -1]);
});

test("herdr: the agents below one that stays behind report to its parent, so the team can start", async () => {
  const role = (name: string, parent: string | null) => ({ name, agent: "claude" as const, job: "", checkout: "branch" as const, parent, brief: "" });
  b.herdrImport.mockResolvedValue({ ...DRAFT, from: "herdr", label: "shop-api", roles: [role("planner", null), role("builder", "planner"), role("tester", "builder")] });
  const { onImported } = await open();
  fireEvent.click(keys()[2]);
  await flush();
  const goOn = () => {
    fireEvent.click(screen.getByRole("button", { name: "Continue to Team and start" }));
    return onImported.mock.lastCall![0].roles.map((r: { name: string; parent: string | null }) => [r.name, r.parent]);
  };
  fireEvent.click(screen.getByRole("checkbox", { name: "planner" }));
  expect(goOn()).toEqual([["builder", null], ["tester", "builder"]]);
  fireEvent.click(screen.getByRole("button", { name: "Choose agents (2)" }));
  fireEvent.click(screen.getByRole("checkbox", { name: "builder" }));
  expect(goOn()).toEqual([["tester", null]]);
});
