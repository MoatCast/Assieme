import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import type { RoleDraft, ToolItem } from "./bridge";
import EditAgents, { agentLabel } from "./EditAgents";
import { KINDS } from "./test/fixtures/editors";

const r = (name: string, extra: Partial<RoleDraft> = {}): RoleDraft =>
  ({ name, agent: "claude", job: "Writes the change in its own copy", checkout: "branch", parent: null, brief: "", kind: "builder", ...extra });
const MODELS = { claude: { models: [{ id: "opus", label: "Opus", efforts: ["high", "max"] }], efforts: ["high"] },
  codex: { models: [{ id: "gpt-5", label: "gpt-5", efforts: ["medium"] }], efforts: ["medium"] } } as never;
const ITEMS: ToolItem[] = [
  { id: "s:github", type: "server", name: "github", description: "", locked: false, why: "" },
  { id: "skill:*", type: "skill", name: "All skills", description: "", locked: false, why: "" },
];

function show(roles: RoleDraft[], extra: Partial<Parameters<typeof EditAgents>[0]> = {}) {
  const calls = { onEdit: vi.fn(), onAdd: vi.fn(), onMore: vi.fn(), onInstall: vi.fn(), onRules: vi.fn(), onToolPicker: vi.fn(), onDefaults: vi.fn() };
  render(<EditAgents roles={roles} seats={roles.map(() => ({ musician: "violin" as const }))} installed={{ claude: true, codex: true }}
    models={MODELS} kinds={KINDS} tools={{}} listKey={(x) => x.agent} changed={[]} notes={{}} roleErrors={{}} foot={null} first={false}
    {...calls} {...extra} />);
  return calls;
}
const open = (name: RegExp) => fireEvent.click(screen.getByRole("button", { name }));
const item = (name: string | RegExp) => fireEvent.click(screen.getByRole("menuitemradio", { name }));

test("a row has its settings in columns: name, role, coding agent, permissions and tools, then the job", () => {
  show([r("builder", { model: "opus", effort: "high" })]);
  screen.getByText("Writes the change in its own copy.");
  expect(agentLabel(r("b", { model: "opus", effort: "high" }), MODELS)).toBe("Claude Code, Opus, High");
  screen.getByRole("button", { name: "Coding agent for builder: Claude Code, Opus, High" });
  screen.getByRole("button", { name: "Permissions for builder: Safe" });
  screen.getByText("every installed tool");
});

test("a first team's row holds the role, the job and what the agent may do; the rest is under More", () => {
  show([r("builder"), r("reviewer", { kind: "reviewer", level: "read-only", job: "Reads builder’s changes and reports what it finds" })], { first: true });
  screen.getByRole("button", { name: "Role of builder: Builder" });
  screen.getByText("writes the change in its own copy.");
  screen.getByRole("button", { name: "Permissions for builder: Safe" });
  screen.getByRole("button", { name: "Permissions for reviewer: Read only" });
  screen.getByRole("button", { name: "More settings for builder, on this team only" });
  expect(screen.queryByRole("button", { name: /^(Coding agent|Tools) for/ })).toBeNull();
  expect(screen.queryByText("every installed tool")).toBeNull();
  // a teammate's name inside the job is in code font
  expect([...document.querySelectorAll(".agent-job code")].map((c) => c.textContent)).toEqual(["builder"]);
});

test("thinking effort looks like chips and stays in the menu's arrow keys", () => {
  show([r("builder", { model: "opus", effort: "high" })]);
  open(/Coding agent for builder/);
  const effort = screen.getByRole("group", { name: "Thinking effort" });
  expect([...effort.querySelectorAll('[role="menuitemradio"]')].map((e) => e.textContent)).toEqual(["Default", "High", "Max"]);
  const max = screen.getByRole("menuitemradio", { name: "Max" });
  screen.getByRole("menuitemradio", { name: "High" }).focus();
  fireEvent.keyDown(document.activeElement!, { key: "ArrowDown" });
  expect(max).toHaveFocus();
  fireEvent.keyDown(max, { key: "ArrowLeft" }); // they stand side by side
  expect(screen.getByRole("menuitemradio", { name: "High" })).toHaveFocus();
  fireEvent.keyDown(document.activeElement!, { key: "ArrowRight" });
  expect(max).toHaveFocus();
});

test("all four menus are 312 wide", () => {
  show([r("builder")], { tools: { claude: ITEMS } });
  for (const name of [/Role of/, /Coding agent for/, /Permissions for/, /Tools for/]) {
    open(name);
    expect(screen.getByRole("menu").style.width).toBe("312px");
    fireEvent.keyDown(document.activeElement!, { key: "Escape" });
  }
});

test("a new role resets the job, instructions, copy and level from the role", () => {
  const c = show([r("helper")]);
  open(/Role of helper/);
  item(/Reviewer/);
  expect(c.onEdit).toHaveBeenCalledWith(0, expect.objectContaining({ kind: "reviewer", job: "reviews", brief: "Reviewer brief.",
    checkout: "read-only", level: "read-only" }));
});

test("a role with no kind set takes it from its name, as a preset's roles do; a chosen Custom stays Custom", () => {
  show([r("builder", { kind: undefined }), r("helper", { kind: undefined }), r("tester-2", { kind: null })]);
  screen.getByRole("button", { name: "Role of builder: Builder" });
  screen.getByRole("button", { name: "Role of helper: Custom" });
  screen.getByRole("button", { name: "Role of tester-2: Custom" });
});

test("coding agent, model and effort; an agent not on this Mac offers Install…; defaults can be set", () => {
  const c = show([r("builder")], { installed: { claude: true } });
  open(/Coding agent for builder/);
  item("Opus");
  expect(c.onEdit).toHaveBeenCalledWith(0, { model: "opus", effort: null });
  open(/Coding agent for builder/);
  fireEvent.click(screen.getByRole("menuitem", { name: /Codex/ }));
  expect(c.onInstall).toHaveBeenCalledWith("codex");
  open(/Coding agent for builder/);
  fireEvent.click(screen.getByRole("menuitem", { name: /^Grok Build/ })); // each missing agent has its own row
  expect(c.onInstall).toHaveBeenLastCalledWith("cursor");
  open(/Coding agent for builder/);
  fireEvent.click(screen.getByRole("menuitem", { name: "Set as default for new teams" }));
  expect(c.onDefaults).toHaveBeenCalledWith({ agent: "claude", model: null });
});

test("no effort chosen ticks the effort's Default; a Codex model shows Codex's own line for it", () => {
  const models = { ...(MODELS as object), codex: { models: [{ id: "gpt-6-luna", label: "gpt-6-luna", efforts: ["low"],
    about: "Fast and affordable model for easier tasks" }], efforts: ["low"] } } as never;
  show([r("reviewer", { agent: "codex", model: "gpt-6-luna" })], { models });
  open(/Coding agent for reviewer/);
  const defaults = screen.getAllByRole("menuitemradio", { name: /^Default/ });
  expect(defaults.map((d) => d.getAttribute("aria-checked"))).toEqual(["false", "true"]);
  const effort = screen.getByRole("group", { name: "Thinking effort" }); // three to a row, the default's hint in the heading
  expect(effort.contains(defaults[1])).toBe(true);
  expect(screen.getByText("Default: Codex chooses")).toBeInTheDocument();
  expect(screen.getByRole("menuitemradio", { name: /gpt-6-luna.*Fast and affordable model for easier tasks/ })).toBeInTheDocument();
});

test("permissions: a level, or a rule in the person's own words", () => {
  const c = show([r("builder")]);
  open(/Permissions for builder/);
  item(/Trusted/);
  expect(c.onEdit).toHaveBeenCalledWith(0, { level: "trusted" });
  open(/Permissions for builder/);
  fireEvent.click(screen.getByRole("menuitem", { name: "Block a program…" }));
  expect(c.onRules).toHaveBeenCalledWith(0);
});

test("tools: a server switches off in the menu, and the count follows", () => {
  const c = show([r("builder", { tools_off: [] })], { tools: { claude: ITEMS } });
  open(/Tools for builder/);
  fireEvent.click(screen.getByRole("switch", { name: "github" }));
  expect(c.onEdit).toHaveBeenCalledWith(0, { tools_off: ["s:github"], tools_new: true });
  cleanup();
  show([r("builder", { tools_off: ["s:github"] })], { tools: { claude: ITEMS } });
  screen.getByText("1 tool");
});

test("a changed setting is ringed, a name error shows on its row, More and Add an agent act", () => {
  const c = show([r("reviewer", { agent: "codex" })], { changed: ["reviewer:agent"], roleErrors: { 0: "Names must differ." } });
  expect(document.querySelector(".ui-dropdown.changed")?.textContent).toContain("Codex");
  screen.getByText("Names must differ.");
  fireEvent.click(screen.getByRole("button", { name: "More settings for reviewer, on this team only" }));
  expect(c.onMore).toHaveBeenCalledWith(0);
  fireEvent.click(screen.getByRole("button", { name: "Add an agent" }));
  expect(c.onAdd).toHaveBeenCalled();
});

test("with more than two coding agents installed, the menu lists the one in use and Change coding agent… shows the rest", () => {
  const c = show([r("builder")], { installed: { claude: true, codex: true, gemini: true, opencode: true } });
  open(/Coding agent for builder/);
  expect(screen.queryByRole("menuitemradio", { name: /^Codex/ })).toBeNull();
  const change = screen.getByRole("menuitem", { name: /^Change coding agent…/ });
  expect(change.textContent).toContain("3 more");
  fireEvent.click(change);
  expect(screen.getByRole("menu")).toBeInTheDocument(); // the menu stays open, now with every installed agent
  item(/^Codex/);
  expect(c.onEdit).toHaveBeenCalledWith(0, { agent: "codex" });
});

test("five or more agents become one-line rows grouped by role, with the card's own line (Paper 5g)", () => {
  const nine = [r("lead", { kind: "planner" }), ...[1, 2, 3, 4].map((n) => r(`builder-${n}`)),
    ...[1, 2, 3].map((n) => r(`reviewer-${n}`, { kind: "reviewer" })), r("tester", { kind: "tester" })];
  const c = show(nine);
  expect([...document.querySelectorAll(".agent-group-title")].map((g) => g.textContent)).toEqual(["Planner", "Builders (4)", "Reviewers (3)", "Tester"]);
  expect(document.querySelectorAll(".agent-line")).toHaveLength(9);
  expect(screen.queryByText(/riting the change|rites the change/)).toBeNull(); // the job sits under More
  expect(screen.queryByText(/grouped by role/)).toBeNull();
  screen.getByRole("button", { name: /^Coding agent for reviewer-2/ });
  expect(screen.getAllByRole("button", { name: /^Permissions for/ })).toHaveLength(9);
  fireEvent.click(screen.getByRole("button", { name: "More settings for tester, on this team only" }));
  expect(c.onMore).toHaveBeenCalledWith(8);
  cleanup();
  show(nine.slice(0, 4));
  expect(document.querySelector(".agent-line")).toBeNull(); // four agents keep the full rows
  screen.getAllByText("Writes the change in its own copy.");
});

test("permissions: an agent without a branch is offered Read only, and says why", () => {
  const c = show([r("planner", { checkout: "read-only", level: "safe" })]);
  open(/Permissions for planner: Read only/);
  expect(screen.getAllByRole("menuitemradio").map((i) => [i.textContent, i.getAttribute("aria-checked")])).toEqual(
    [[expect.stringMatching(/^Read only/), "true"]]);
  screen.getByText("It has no branch, so its edits couldn’t be reviewed or merged. Add a builder to make changes.");
  fireEvent.click(screen.getByRole("menuitem", { name: "Block a program…" }));
  expect(c.onRules).toHaveBeenCalledWith(0);
});

test("permissions: Full control, and its folders with passwords and keys only after a question", () => {
  const calls = show([r("builder")]);
  open(/Permissions for builder/);
  expect(screen.queryByRole("menuitem", { name: /passwords and keys/ })).toBeNull();
  item(/^Full control/);
  expect(calls.onEdit).toHaveBeenCalledWith(0, { level: "full" });
  cleanup();
  const full = show([r("builder", { level: "full" })]);
  open(/Permissions for builder: Full control/);
  fireEvent.click(screen.getByRole("menuitem", { name: "Allow folders with passwords and keys…" }));
  expect(full.onEdit).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Allow" }));
  expect(full.onEdit).toHaveBeenCalledWith(0, { secrets: true });
  cleanup();
  const opened = show([r("builder", { level: "full", secrets: true })]);
  open(/Permissions for builder/);
  item(/^Safe/);
  expect(opened.onEdit).toHaveBeenCalledWith(0, { level: "safe", secrets: undefined });
});

test("permissions: an agent without a branch is offered Full control only when it leads others", () => {
  const planner = r("planner", { kind: "planner", checkout: "read-only", level: "read-only" });
  show([planner, r("builder", { parent: "planner" })]);
  open(/Permissions for planner/);
  expect(screen.getAllByRole("menuitemradio").map((e) => e.textContent!.match(/^(Read only|Full control)/)?.[0])).toEqual(["Read only", "Full control"]);
});
