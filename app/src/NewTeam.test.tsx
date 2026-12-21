import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import type { Preset, RoleDraft } from "./bridge";
import { KINDS, TABLE } from "./test/fixtures/editors";
import { PRACTICES } from "./test/fixtures/practices";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);
const rm = vi.hoisted(() => ({ remoteMachines: vi.fn(), remoteCheck: vi.fn(), checkProjectOn: vi.fn(), startTeamOn: vi.fn() }));
vi.mock("./remote", async (orig) => ({ ...(await orig<typeof import("./remote")>()), ...rm }));

import NewTeam from "./NewTeam";
import { button, flush } from "./test/helpers";

const r = (name: string, extra: Partial<RoleDraft> = {}): RoleDraft => ({
  name, agent: "claude", job: `Does the ${name} work`, checkout: "branch", parent: null, brief: `You are ${name}.`, ...extra,
});
const PRESETS: Preset[] = [
  { id: "one-agent", label: "One agent", roles: [r("builder", { kind: "builder" })] },
  { id: "builder-reviewer", label: "Builder and reviewer",
    roles: [r("builder", { kind: "builder" }), r("reviewer", { kind: "reviewer", checkout: "read-only", parent: "builder" })] },
];
const MODELS = { claude: { models: [{ id: "opus", label: "Opus", efforts: ["high"] }], efforts: ["high"] },
  codex: { models: [{ id: "gpt-5", label: "gpt-5", efforts: ["medium"] }], efforts: ["medium"] } };
const READY = { git: true, agents: { claude: { installed: true, signed_in: true }, codex: { installed: true, signed_in: true } } };

beforeEach(() => {
  vi.clearAllMocks();
  localStorage.clear();
  b.teamPresets.mockResolvedValue({ presets: PRESETS, practices: PRACTICES, last: null, models: MODELS, kinds: KINDS,
    permissions: TABLE, recent: ["/Users/me/shop"] });
  b.checkProject.mockResolvedValue({ ok: true });
  b.setupStatus.mockResolvedValue(READY);
  b.getSettings.mockResolvedValue({});
  b.toolsFind.mockResolvedValue({ items: [] });
  b.toolsSuggest.mockResolvedValue([]);
  b.projectBoard.mockResolvedValue({ cards: [] });
  b.startTeam.mockResolvedValue({ team: "shop" });
  b.containerStatus.mockResolvedValue({ tool: "docker", running: true, image_ready: true });
  b.setTeamDefaults.mockResolvedValue({});
  rm.remoteMachines.mockResolvedValue([]);
  b.call.mockRejectedValue(new Error("no method remote.repos")); // remoteRepos: the machine lists no repositories
});

async function open(extra: Partial<Parameters<typeof NewTeam>[0]> = {}) {
  const onClose = vi.fn();
  const onStarted = vi.fn();
  render(<NewTeam clis={{ claude: true, codex: true }} onClose={onClose} onStarted={onStarted} {...extra} />);
  await flush();
  await flush();
  return { onClose, onStarted };
}
async function toTeam(task = "Add rate limiting") {
  fireEvent.change(screen.getByLabelText("Task"), { target: { value: task } });
  fireEvent.click(button("Continue"));
  await flush();
}

test("Task opens on the last project, and Continue waits for a task and a usable folder", async () => {
  b.teamPresets.mockResolvedValue({ presets: PRESETS, practices: PRACTICES, last: PRESETS[0], models: MODELS, kinds: KINDS, permissions: TABLE, recent: ["/Users/me/shop"] });
  await open();
  screen.getByRole("heading", { name: "What should the team work on?" });
  expect(b.checkProject).toHaveBeenCalledWith("/Users/me/shop");
  expect(button("Continue")).toBeDisabled();
  fireEvent.change(screen.getByLabelText("Task"), { target: { value: "Fix login" } });
  expect(button("Continue")).toBeEnabled();
});

test("a project with a running team says so on the first screen and offers Add agent to that team", async () => {
  b.checkProject.mockResolvedValue({ ok: true, running_team: "agent-wakegraph" });
  const onAddAgent = vi.fn();
  await open({ onAddAgent });
  expect(screen.getByRole("alert").textContent).toBe(
    "This project already has a running team: agent-wakegraph. Add an agent to it, or stop it first from the team menu.Add an agent to agent-wakegraph");
  fireEvent.change(screen.getByLabelText("Task"), { target: { value: "Fix login" } });
  expect(button("Continue")).toBeDisabled();
  fireEvent.click(button("Add an agent to agent-wakegraph"));
  expect(onAddAgent).toHaveBeenCalledWith("agent-wakegraph");
});

test("once the running team is stopped, the folder is checked again and Continue works", async () => {
  b.checkProject.mockResolvedValue({ ok: true, running_team: "crew" });
  await open({ recheckMs: 20 });
  fireEvent.change(screen.getByLabelText("Task"), { target: { value: "Fix login" } });
  expect(button("Continue")).toBeDisabled();
  b.checkProject.mockResolvedValue({ ok: true });
  await act(() => new Promise((res) => setTimeout(res, 60)));
  expect(button("Continue")).toBeEnabled();
});

test("a first team gets the first-team heading and starters, and no Skip line, even with recent projects", async () => {
  await open(); // no earlier team, one recent project
  screen.getByRole("heading", { name: "What should your first team work on?" });
  screen.getByText("One line is enough.");
  expect(screen.queryByRole("button", { name: "Skip" })).toBeNull();
  fireEvent.click(button("Add missing tests"));
  expect(screen.getByLabelText("Task")).toHaveValue("Add missing tests");
});

test("a folder with unsaved files blocks Continue until it is saved or skipped", async () => {
  b.checkProject.mockResolvedValue({ ok: true, uncommitted: 3 });
  await open();
  fireEvent.change(screen.getByLabelText("Task"), { target: { value: "Fix login" } });
  expect(button("Continue")).toBeDisabled();
  screen.getByText(/has 3 files unsaved/);
  fireEvent.click(button("Continue without them"));
  await flush();
  screen.getByRole("heading", { name: "Builder and reviewer" });
});

test("a copy left with unsaved changes says so plainly, keeps the path under Details, and can be saved before starting", async () => {
  const { onStarted } = await open();
  await toTeam();
  const path = "/Users/me/shop/.assieme/worktrees/builder";
  b.startTeam.mockRejectedValueOnce(new Error(`builder's copy has changes that aren't saved yet. Save or remove them, then start again.\n\nDetails:\n${path}`));
  b.folderSave.mockResolvedValue({ ok: true });
  fireEvent.click(button("Start 2 agents"));
  await flush();
  const alert = screen.getByRole("alert");
  expect(alert.textContent).toContain("builder's copy has changes from an earlier run that aren't saved yet.");
  expect(alert.textContent).not.toContain(path);
  fireEvent.click(button("Save them for review and start"));
  await flush();
  expect(b.folderSave).toHaveBeenCalledWith(path);
  expect(b.startTeam).toHaveBeenCalledTimes(2);
  expect(onStarted).toHaveBeenCalledWith("shop");
});

test("Start sends the team with its task, and says how many agents start", async () => {
  const { onStarted, onClose } = await open();
  await toTeam();
  fireEvent.click(button("Start 2 agents"));
  await flush();
  expect(b.startTeam).toHaveBeenCalledWith(expect.objectContaining({ project: "/Users/me/shop", task: "Add rate limiting",
    roles: [expect.objectContaining({ name: "builder", level: "safe" }), expect.objectContaining({ name: "reviewer", level: "read-only" })] }));
  expect(onStarted).toHaveBeenCalledWith("shop");
  expect(onClose).toHaveBeenCalled();
  expect(localStorage.getItem("assieme.newteam.draft")).toBeNull();
});

test("Settings defaults for new teams apply to a preset, never to a read-only agent's level", async () => {
  b.getSettings.mockResolvedValue({ defaults: { agent: "codex", model: "gpt-5", level: "trusted", container: false } });
  await open();
  await toTeam();
  fireEvent.click(button("Start 2 agents"));
  await flush();
  const roles = b.startTeam.mock.calls[0][0].roles;
  expect(roles[0]).toMatchObject({ agent: "codex", model: "gpt-5", level: "trusted" });
  expect(roles[1]).toMatchObject({ agent: "codex", level: "read-only" });
});

test("an agent that runs in a container without Docker Desktop is left out of the start, and says so", async () => {
  b.teamPresets.mockResolvedValue({ presets: [{ id: "builder-reviewer", label: "B", roles: [r("builder", { kind: "builder" }),
    r("reviewer", { kind: "reviewer", checkout: "read-only", container: true })] }], practices: PRACTICES, last: null, models: MODELS,
    kinds: KINDS, permissions: TABLE, recent: ["/Users/me/shop"] });
  b.containerStatus.mockResolvedValue({ tool: null, running: false, image_ready: false });
  await open();
  await toTeam();
  screen.getByText(/Docker Desktop isn’t installed, so reviewer can’t start yet/);
  screen.getByText("builder uses tokens from your Claude plan. Only builder can start. reviewer needs Docker Desktop.");
  fireEvent.click(button("Start 1 agent"));
  await flush();
  expect(b.startTeam.mock.calls[0][0].roles.map((x: RoleDraft) => x.name)).toEqual(["builder"]);
});

test("a coding agent not signed in waits at its sign-in: the row says so and Sign in is offered", async () => {
  b.setupStatus.mockResolvedValue({ git: true, agents: { claude: { installed: true, signed_in: false } } });
  await open();
  await toTeam();
  screen.getByText("Claude Code isn’t signed in on this Mac, so builder can’t start yet.");
  expect(screen.getAllByRole("button", { name: "Sign in" })).toHaveLength(2);
  expect(button("Start 0 agents")).toBeDisabled();
});

test("own words change the team, report it with Undo, and Undo puts the agents back", async () => {
  b.draftEdit.mockResolvedValue({ roles: [r("builder", { kind: "builder" }), r("reviewer", { kind: "reviewer", agent: "codex", checkout: "read-only" }),
    r("tester", { kind: "tester" })], why: "", questions: [] });
  await open();
  await toTeam();
  const words = screen.getByLabelText("Change the team in your own words");
  fireEvent.change(words, { target: { value: "add a tester" } });
  fireEvent.keyDown(words, { key: "Enter" });
  await flush();
  screen.getByRole("heading", { name: "Builder, reviewer and tester" });
  expect(b.draftEdit).toHaveBeenLastCalledWith(expect.anything(), "add a tester", "claude");
  const list = screen.getByRole("region", { name: "What changed" });
  expect(list.textContent).toContain("Claude Code made 2 changes");
  expect(list.textContent).toContain("Addedtester, a Tester");
  expect(list.textContent).toContain("Changedreviewer’s coding agentClaude Code → Codex");
  screen.getByText("New"); // beside the added agent in the agents card
  fireEvent.click(button("Undo"));
  screen.getByRole("heading", { name: "Builder and reviewer" });
  expect(screen.queryByRole("region", { name: "What changed" })).toBeNull();
});

test("a change that fails says so right under the field, above the last change's list, and scrolls into view (row 84)", async () => {
  const into = vi.fn();
  Element.prototype.scrollIntoView = into;
  b.draftEdit.mockResolvedValueOnce({ roles: [r("builder", { kind: "builder" })], why: "", questions: [] }).mockRejectedValueOnce(new Error("Claude Code gave no answer"));
  await open();
  await toTeam();
  const words = screen.getByLabelText("Change the team in your own words");
  for (const value of ["one builder", "add a tester"]) {
    fireEvent.change(words, { target: { value } });
    fireEvent.keyDown(words, { key: "Enter" });
    await flush();
  }
  const error = screen.getByRole("alert");
  expect(error.previousElementSibling).toHaveClass("own-words");
  expect(into.mock.contexts).toContain(error);
});

test("with Claude Code and Codex installed, the person picks who changes the team, and the pick is remembered", async () => {
  localStorage.removeItem("assieme.team-editor");
  b.draftEdit.mockResolvedValue({ roles: [r("builder", { kind: "builder" })], why: "", questions: [] });
  await open();
  await toTeam();
  fireEvent.click(button("Changes made by Claude Code"));
  fireEvent.click(screen.getByRole("menuitemradio", { name: "Codex" }));
  expect(localStorage.getItem("assieme.team-editor")).toBe("codex");
  const words = screen.getByLabelText("Change the team in your own words");
  fireEvent.change(words, { target: { value: "one builder" } });
  fireEvent.keyDown(words, { key: "Enter" });
  await flush();
  expect(b.draftEdit).toHaveBeenLastCalledWith(expect.anything(), "one builder", "codex");
  expect(screen.getByRole("region", { name: "What changed" }).textContent).toContain("Codex made");
  localStorage.removeItem("assieme.team-editor");
});

test("an imported team still running in herdr can't start until Check again finds it stopped", async () => {
  b.herdrFind.mockResolvedValue({ teams: [{ id: "x", label: "shop-api", where: "", agents: 2, running: false }] });
  await open({ draft: { id: "d", project: "/Users/me/shop", task: "Add a cart", roles: [r("lead"), r("builder-1")], practices: {}, why: "",
    from: "herdr", running: "shop-api", label: "shop-api", tool: "herdr", notes: [] } });
  screen.getByText(/shop-api is still running in herdr/);
  expect(button("Start 2 agents")).toBeDisabled();
  fireEvent.click(button("Check again"));
  await flush();
  expect(button("Start 2 agents")).toBeEnabled();
});

test("Cancel offers to keep the draft; Discard clears it, Keep as draft keeps it", async () => {
  const { onClose } = await open();
  fireEvent.change(screen.getByLabelText("Task"), { target: { value: "Fix login" } });
  await flush();
  fireEvent.click(button("Cancel"));
  screen.getByRole("dialog", { name: "Keep this team as a draft?" });
  fireEvent.click(button("Keep as draft"));
  expect(onClose).toHaveBeenCalled();
  expect(JSON.parse(localStorage.getItem("assieme.newteam.draft")!).task).toBe("Fix login");
  cleanup();
  const again = await open();
  screen.getByRole("dialog", { name: /Continue setting up/ });
  fireEvent.click(button("Discard and start over"));
  expect(localStorage.getItem("assieme.newteam.draft")).toBeNull();
  expect(again.onClose).not.toHaveBeenCalled();
});

test("Continue on a kept draft opens where it was closed, with its answers", async () => {
  localStorage.setItem("assieme.newteam.draft", JSON.stringify({ machine: null, project: "/Users/me/shop", task: "Add receipts",
    roles: [r("builder", { kind: "builder" })], chosen: "", practices: {}, at: "team", savedAt: Date.now() }));
  await open();
  const dialog = screen.getByRole("dialog", { name: /Continue setting up/ });
  screen.getByText(/closed the window at Team and start/);
  fireEvent.click(within(dialog).getByRole("button", { name: "Continue" }));
  await flush();
  screen.getByRole("heading", { name: "Builder" });
  screen.getByText(/Add receipts/);
});

test("Continue on a draft for another machine checks its folder there", async () => {
  rm.remoteMachines.mockResolvedValue([{ name: "gpu-box", target: "gpu-box", state: "connected" }]);
  rm.remoteCheck.mockResolvedValue({ ready: true, agents: { claude: { installed: true, signed_in: true } } });
  rm.checkProjectOn.mockResolvedValue({ ok: true });
  localStorage.setItem("assieme.newteam.draft", JSON.stringify({ machine: "gpu-box", project: "~/shop", task: "Add receipts",
    roles: [r("builder", { kind: "builder" })], chosen: "", practices: {}, at: "team", savedAt: Date.now() }));
  await open();
  b.checkProject.mockClear();
  fireEvent.click(within(screen.getByRole("dialog", { name: /Continue setting up/ })).getByRole("button", { name: "Continue" }));
  await flush();
  expect(rm.checkProjectOn).toHaveBeenCalledWith("~/shop", "gpu-box");
  expect(b.checkProject).not.toHaveBeenCalled();
});

test("Other teams picks a ready-made team; Team rules count what is on", async () => {
  await open();
  await toTeam();
  screen.getByText(/Each agent follows 15 team rules, 10 of which you can change/);
  fireEvent.click(button("See team rules"));
  fireEvent.click(screen.getByRole("switch", { name: "Fewer, smaller messages" }));
  fireEvent.click(button("Done"));
  screen.getByText(/Each agent follows 13 team rules, 10 of which you can change/);
  fireEvent.click(button("Other teams"));
  fireEvent.click(button(/One agent/));
  screen.getByRole("heading", { name: "Builder" });
});

test("a remote machine's project is typed for it, checked there and started there", async () => {
  rm.remoteMachines.mockResolvedValue([{ name: "gpu-box", target: "gpu-box", state: "connected" }]);
  rm.remoteCheck.mockResolvedValue({ ready: true, agents: { claude: { installed: true, signed_in: true } } });
  rm.checkProjectOn.mockResolvedValue({ ok: true });
  rm.startTeamOn.mockResolvedValue({ team: "shop" });
  await open();
  fireEvent.click(button("Machine: This Mac"));
  fireEvent.click(screen.getByRole("menuitemradio", { name: /gpu-box/ }));
  await flush();
  const path = screen.getByLabelText("Project folder");
  fireEvent.change(path, { target: { value: "~/shop" } });
  fireEvent.keyDown(path, { key: "Enter" });
  await flush();
  expect(rm.checkProjectOn).toHaveBeenCalledWith("~/shop", "gpu-box");
  await toTeam();
  fireEvent.click(button(/^Start/));
  await flush();
  expect(rm.startTeamOn).toHaveBeenCalledWith(expect.objectContaining({ project: "~/shop" }), "gpu-box");
  expect(b.startTeam).not.toHaveBeenCalled();
});

test("a machine that can't be reached says so, and still says so once a folder is typed", async () => {
  rm.remoteMachines.mockResolvedValue([{ name: "gpu-box", target: "gpu-box", state: "connected" }]);
  rm.remoteCheck.mockRejectedValue(new Error("ssh: connect to host gpu-box: Connection refused"));
  rm.checkProjectOn.mockRejectedValue(new Error("unreachable"));
  await open();
  fireEvent.click(button("Machine: This Mac"));
  fireEvent.click(screen.getByRole("menuitemradio", { name: /gpu-box/ }));
  await flush();
  screen.getByText(/gpu-box can’t be reached, so its agents can’t be listed\. ssh: connect/);
  const path = screen.getByLabelText("Project folder");
  fireEvent.change(path, { target: { value: "~/shop" } });
  fireEvent.keyDown(path, { key: "Enter" });
  await flush();
  screen.getByText(/gpu-box can’t be reached/);
});

const PROJECT = "/Users/me/shop";
const stored = () => JSON.parse(localStorage.getItem("assieme.newteam.draft") ?? "null");
const keep = (extra = {}) => localStorage.setItem("assieme.newteam.draft", JSON.stringify({ machine: null, project: "/Users/me/old",
  task: "Old task", roles: [r("builder", { kind: "builder" })], chosen: "", practices: {}, at: "task", savedAt: 1, ...extra }));

test("Start sends only the agents that can start: one waiting for sign-in is left out, and its reports move to its lead", async () => {
  b.teamPresets.mockResolvedValue({ presets: [{ id: "x", label: "X", roles: [r("planner", { kind: "planner", checkout: "read-only" }),
    r("lead", { kind: "builder", agent: "codex", parent: "planner" }), r("builder", { kind: "builder", parent: "lead" })] }],
    practices: PRACTICES, last: null, models: MODELS, kinds: KINDS, permissions: TABLE, recent: [PROJECT] });
  b.setupStatus.mockResolvedValue({ git: true, agents: { claude: { installed: true, signed_in: true }, codex: { installed: true, signed_in: false } } });
  await open();
  await toTeam();
  screen.getByText(/Only planner and builder can start\. lead waits for Codex sign-in\./);
  fireEvent.click(button("Start 2 agents"));
  await flush();
  const f = b.startTeam.mock.calls[0][0];
  expect(f.project).toBe(PROJECT);
  expect(f.roles.map((x: RoleDraft) => [x.name, x.parent])).toEqual([["planner", null], ["builder", "planner"]]);
});

test("Docker Desktop installed but not running, or a container not built, also waits; the check repeats", async () => {
  b.teamPresets.mockResolvedValue({ presets: [{ id: "x", label: "X", roles: [r("builder", { kind: "builder" }),
    r("reviewer", { kind: "reviewer", checkout: "read-only", container: true })] }], practices: PRACTICES, last: null, models: MODELS,
    kinds: KINDS, permissions: TABLE, recent: [PROJECT] });
  b.containerStatus.mockResolvedValue({ tool: "docker", running: false, image_ready: true });
  render(<NewTeam clis={{ claude: true }} onClose={() => {}} recheckMs={20} />);
  await flush(); await flush();
  await toTeam();
  screen.getByText(/Docker Desktop isn’t running, so reviewer can’t start yet/);
  fireEvent.click(button("Open Docker"));
  expect(b.containerOpen).toHaveBeenCalled();
  b.containerStatus.mockResolvedValue({ tool: "docker", running: true, image_ready: true });
  await act(() => new Promise((res) => setTimeout(res, 60)));
  button("Start 2 agents");
});

test("Undo after a change in own words puts back the team, the chosen preset and the answers", async () => {
  b.suggestTeam.mockResolvedValue({ roles: [r("builder", { kind: "builder" })], why: "One is enough." });
  b.draftEdit.mockResolvedValue({ roles: [r("builder", { kind: "builder" }), r("tester", { kind: "tester" })], why: "", questions: [] });
  await open();
  await toTeam();
  screen.getByText(/Why this team: one agent builds/); // the chosen preset's reason
  fireEvent.click(screen.getByRole("radio", { name: "Fewer tokens" }));
  await flush();
  fireEvent.click(button("Undo"));
  expect(screen.getByRole("radio", { name: "Fewer tokens" })).toHaveAttribute("aria-checked", "false");
  screen.getByText(/Why this team: one agent builds/);
  const words = screen.getByLabelText("Change the team in your own words");
  fireEvent.change(words, { target: { value: "add a tester" } });
  fireEvent.keyDown(words, { key: "Enter" });
  await flush();
  fireEvent.click(button("Undo"));
  screen.getByRole("heading", { name: "Builder and reviewer" });
  screen.getByText(/Why this team: one agent builds/);
});

test("a new agent from own words starts from Settings defaults; the agents already there keep theirs", async () => {
  b.getSettings.mockResolvedValue({ defaults: { agent: "codex", model: null, level: null, container: false } });
  b.draftEdit.mockImplementation(async (form: { roles: RoleDraft[] }) => ({ roles: [...form.roles.map((x) => ({ ...x, agent: "claude" as const })),
    r("tester", { kind: "tester" })], why: "", questions: [] }));
  await open();
  await toTeam();
  const words = screen.getByLabelText("Change the team in your own words");
  fireEvent.change(words, { target: { value: "add a tester" } });
  fireEvent.keyDown(words, { key: "Enter" });
  await flush();
  fireEvent.click(button(/^Start/));
  await flush();
  expect(b.startTeam.mock.calls[0][0].roles.map((x: RoleDraft) => x.agent)).toEqual(["claude", "claude", "codex"]);
});

test("Escape keeps the stored draft and New team saves nothing over it", async () => {
  keep();
  await open();
  screen.getByRole("dialog", { name: /Continue setting up/ });
  fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
  expect(screen.queryByRole("dialog")).toBeNull();
  fireEvent.change(screen.getByLabelText("Task"), { target: { value: "New work" } });
  await flush();
  expect(stored().task).toBe("Old task");
});

test("an assistant's draft or an import opened while a draft is stored doesn't overwrite it", async () => {
  keep();
  await open({ draft: { id: "d", project: PROJECT, task: "From the assistant", roles: [r("builder")], practices: {}, why: "" } });
  expect(screen.queryByRole("dialog")).toBeNull();
  fireEvent.click(button("Add an agent"));
  await flush();
  expect(stored().task).toBe("Old task");
});

test("an added agent does a builder's job, and a new role renames an agent named after its old one", async () => {
  await open({ draft: { id: "d", project: PROJECT, task: "Fix login", roles: [r("builder")], practices: {}, why: "" } });
  fireEvent.click(button("Add an agent"));
  await flush();
  expect(screen.getByText("builds.", { selector: "*" })).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: /^Role of builder-2/ }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: /^Reviewer/ }));
  await flush();
  expect(screen.getByRole("button", { name: /^Role of reviewer: Reviewer/ })).toBeInTheDocument();
  expect(screen.queryByText("builder-2")).toBeNull();
  expect(screen.getByRole("heading", { name: "Builder and reviewer" })).toBeInTheDocument();
  fireEvent.click(button("Start 2 agents"));
  await flush();
  expect(b.startTeam.mock.calls[0][0].roles.map((x: RoleDraft) => [x.name, x.parent])).toEqual([["builder", null], ["reviewer", "builder"]]);
});

test("an added agent starts on the first agent's coding agent, model and effort", async () => {
  await open({ draft: { id: "d", project: PROJECT, task: "Fix login", practices: {}, why: "",
    roles: [{ ...r("builder"), agent: "claude", model: "haiku", effort: "low" }] } });
  fireEvent.click(button("Add an agent"));
  await flush();
  fireEvent.click(button("Start 2 agents"));
  await flush();
  const added = b.startTeam.mock.calls[0][0].roles[1] as RoleDraft;
  expect([added.agent, added.model, added.effort]).toEqual(["claude", "haiku", "low"]);
});

test("the last project chosen for the person is no draft: Cancel closes without asking", async () => {
  const { onClose } = await open();
  expect(stored()).toBeNull();
  fireEvent.click(button("Cancel"));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(onClose).toHaveBeenCalled();
});

test("the leave-draft sheet's choices: Keep setting up stays, Discard clears the draft and closes", async () => {
  const { onClose } = await open();
  fireEvent.change(screen.getByLabelText("Task"), { target: { value: "Fix login" } });
  await flush();
  fireEvent.click(button("Cancel"));
  fireEvent.click(button("Keep setting up"));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(onClose).not.toHaveBeenCalled();
  fireEvent.click(button("Cancel"));
  fireEvent.click(button("Discard"));
  expect(onClose).toHaveBeenCalled();
  expect(stored()).toBeNull();
});

test("Escape does nothing while New team is hidden behind another page", async () => {
  const onClose = vi.fn();
  render(<div hidden><NewTeam clis={{ claude: true }} onClose={onClose} /></div>);
  await flush(); await flush();
  fireEvent.change(screen.getByLabelText("Task", { hidden: true } as never), { target: { value: "Fix login" } });
  fireEvent.keyDown(window, { key: "Escape" });
  expect(screen.queryByRole("dialog", { hidden: true } as never)).toBeNull();
});

test("Same as last time stays with its own folder: another folder starts from the ready-made team and its briefs", async () => {
  const last: Preset & { project: string } = { id: "asm-switch-check", label: "Same as last time", project: "/Users/me/shop",
    roles: [r("builder", { kind: "builder", brief: "Your first task, step by step: create notes/a.txt" })] };
  b.teamPresets.mockResolvedValue({ presets: PRESETS, practices: PRACTICES, last, models: MODELS, kinds: KINDS, permissions: TABLE,
    recent: ["/Users/me/shop", "/Users/me/new"] });
  await open();
  fireEvent.click(button("Project: shop"));
  fireEvent.click(screen.getByRole("menuitemradio", { name: "new" }));
  await flush();
  await toTeam();
  fireEvent.click(button(/^Start/));
  await flush();
  const sent = b.startTeam.mock.calls[0][0];
  expect(sent.project).toBe("/Users/me/new");
  expect(sent.roles.map((x: RoleDraft) => x.brief)).toEqual(["You are builder.", "You are reviewer."]);
});

test("Same as last time is kept in its own folder, for the same task", async () => {
  const last: Preset & { project: string; task: string } = { id: "shop", label: "Same as last time", project: "/Users/me/shop",
    task: "Add rate limiting",
    roles: [r("builder", { kind: "builder", brief: "Mine." })] };
  b.teamPresets.mockResolvedValue({ presets: PRESETS, practices: PRACTICES, last, models: MODELS, kinds: KINDS, permissions: TABLE,
    recent: ["/Users/me/shop"] });
  await open();
  await toTeam();
  fireEvent.click(button(/^Start/));
  await flush();
  expect(b.startTeam.mock.calls[0][0].roles.map((x: RoleDraft) => x.brief)).toEqual(["Mine."]);
});

test("Same as last time for another task starts each agent from its role's brief, not the last task's", async () => {
  const last: Preset & { project: string; task: string } = { id: "shop", label: "Same as last time", project: "/Users/me/shop",
    task: "Check agent states", roles: [r("builder", { kind: "builder", brief: "Your first task, step by step: create notes/a.txt" })] };
  b.teamPresets.mockResolvedValue({ presets: PRESETS, practices: PRACTICES, last, models: MODELS, kinds: KINDS, permissions: TABLE,
    recent: ["/Users/me/shop"] });
  await open();
  await toTeam("Implement src/slugify.js");
  fireEvent.click(button(/^Start/));
  await flush();
  expect(b.startTeam.mock.calls[0][0].roles.map((x: RoleDraft) => x.brief)).toEqual(["Builder brief."]);
});
