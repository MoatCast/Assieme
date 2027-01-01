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
  const calls = { onEdit: vi.fn(), onAdd: vi.fn(), onMore: vi.fn(), onInstall: vi.fn(), onRules: vi.fn(), onDefaults: vi.fn() };
  render(<EditAgents roles={roles} seats={roles.map(() => ({ musician: "violin" as const }))} installed={{ claude: true, codex: true }}
    models={MODELS} kinds={KINDS} tools={{}} suggested={() => []} listKey={(x) => x.agent} changed={[]} notes={{}} roleErrors={{}} foot={null} first={false}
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

test("the role's menu is 312 wide; Add agent's three menus are 360", () => {
  show([r("builder")], { tools: { claude: ITEMS } });
  for (const [name, width] of [[/Role of/, 312], [/Coding agent for/, 360], [/Permissions for/, 360], [/Tools for/, 360]] as const) {
    open(name);
    expect(screen.getByRole("menu").style.width).toBe(`${width}px`);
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
  fireEvent.keyDown(document.activeElement!, { key: "Escape" }); // the menu stays open for a model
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

test("with no effort chosen the menu says Default and no step is on", () => {
  show([r("builder", { model: "opus" })]);
  open(/Coding agent for builder/);
  expect(document.querySelector(".rich-effort strong")!.textContent).toBe("Default");
  expect([...screen.getByRole("group", { name: "Thinking effort" }).querySelectorAll("button")].map((x) => x.getAttribute("aria-checked"))).toEqual(["false", "false"]);
});

test("another coding agent is chosen without a model or effort of the old one", () => {
  const c = show([r("builder", { model: "opus", effort: "high" })]);
  open(/Coding agent for builder/);
  item(/^Codex/);
  expect(c.onEdit).toHaveBeenCalledExactlyOnceWith(0, { agent: "codex" });
});

test("the details of a reviewer that leads others say that Read only is recommended; one that leads none gets the plain menu", () => {
  const reviewer = r("reviewer", { kind: "reviewer", checkout: "read-only", level: "read-only" });
  show([reviewer]);
  open(/Permissions for reviewer/);
  expect(document.querySelector(".rich-details")).toBeNull();
  cleanup();
  show([reviewer, r("builder", { parent: "reviewer" })]);
  open(/Permissions for reviewer/);
  expect(document.querySelector(".rich-details")!.textContent).toContain("Read only, recommended");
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
  fireEvent.click(screen.getByRole("menuitemcheckbox", { name: /^github/ }));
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

test("with six coding agents installed, all six and the models are there at once", () => {
  show([r("builder")], { installed: { claude: true, codex: true, antigravity: true, gemini: true, opencode: true, cursor: true } });
  open(/Coding agent for builder/);
  expect([...document.querySelectorAll('.rich-menu > div > [role="menuitemradio"]')]).toHaveLength(6);
  screen.getByRole("menuitemradio", { name: "Opus" });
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
  expect(Object.keys(opened.onEdit.mock.calls[0][1])).toContain("secrets"); // else the folders stay open
});

test("permissions: an agent without a branch is offered Full control only when it leads others", () => {
  const planner = r("planner", { kind: "planner", checkout: "read-only", level: "read-only" });
  show([planner, r("builder", { parent: "planner" })]);
  open(/Permissions for planner/);
  expect(screen.getAllByRole("menuitemradio").map((e) => e.textContent!.match(/^(Read only|Full control)/)?.[0])).toEqual(["Read only", "Full control"]);
});
