import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import type { Preset, RoleDraft } from "./bridge";
import { KINDS, TABLE } from "./test/fixtures/editors";
import { PRACTICES } from "./test/fixtures/practices";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);
const rm = vi.hoisted(() => ({ remoteMachines: vi.fn(), remoteCheck: vi.fn(), checkProjectOn: vi.fn(), startTeamOn: vi.fn(),
  folderPreviewOn: vi.fn(), folderSaveOn: vi.fn() }));
vi.mock("./remote", async (orig) => ({ ...(await orig<typeof import("./remote")>()), ...rm }));

import NewTeam from "./NewTeam";
import SetupPage from "./SetupPage";
import { Key, Tooltip } from "./ui";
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
  b.usageToday.mockResolvedValue({ used: 0, limit: null, reached: false });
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
const footText = () => document.querySelector(".setup-foot-note")!.textContent;
const said = (el: Element) => document.getElementById(el.getAttribute("aria-describedby")!)!.textContent;
const sideText = () => screen.getByLabelText("What Assieme does for this team").textContent;
/** The agent's own row on Team and start, as text (its names are in code font, so they are elements of their own). */
const rowOf = (agent: string) => button(`More settings for ${agent}, on this team only`).parentElement!.textContent;
async function toTeam(task = "Add rate limiting") {
  fireEvent.change(screen.getByLabelText("Task"), { target: { value: task } });
  fireEvent.click(button("Continue"));
  await flush();
}

test("an unavailable key with a hover text never takes the first focus or ⌘Return", () => {
  const onClick = vi.fn();
  render(<SetupPage step="team" footer={<Tooltip text="x"><Key kind="primary" disabled onClick={onClick}>Go</Key></Tooltip>}>body</SetupPage>);
  expect(button("Go")).not.toHaveFocus();
  fireEvent.keyDown(window, { key: "Enter", metaKey: true });
  expect(button("Go")).not.toHaveFocus();
  expect(onClick).not.toHaveBeenCalled();
});

test("Task opens on the last project, and Continue waits for a task and a usable folder", async () => {
  b.teamPresets.mockResolvedValue({ presets: PRESETS, practices: PRACTICES, last: PRESETS[0], models: MODELS, kinds: KINDS, permissions: TABLE, recent: ["/Users/me/shop"] });
  await open();
  screen.getByRole("heading", { name: "What should the team work on?" });
  expect(b.checkProject).toHaveBeenCalledWith("/Users/me/shop");
  button("Continue without a task");
  fireEvent.change(screen.getByLabelText("Task"), { target: { value: "Fix login" } });
  expect(button("Continue")).toBeEnabled();
});

test("a project with a running team says so on the first screen and offers Add agent to that team", async () => {
  b.checkProject.mockResolvedValue({ ok: true, running_team: "agent-wakegraph" });
  const onAddAgent = vi.fn();
  await open({ onAddAgent });
  expect(screen.getByRole("alert").textContent).toBe("A team already runs in this project");
  fireEvent.change(screen.getByLabelText("Task"), { target: { value: "Fix login" } });
  expect(button("Continue")).toBeDisabled();
  fireEvent.click(button("Add an agent"));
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

test("a first team gets the starters, even with recent projects", async () => {
  await open(); // no earlier team, one recent project
  screen.getByRole("heading", { name: "What should the team work on?" });
  button("Continue without a task");
  fireEvent.click(button("Add missing tests"));
  expect(screen.getByLabelText("Task")).toHaveValue("Add missing tests");
});

test("the first pages say where they are; an import and a later team carry no number", async () => {
  await open({ onBack: vi.fn() });
  screen.getByText("3 of 4 · Task");
  await toTeam();
  screen.getByText("4 of 4 · Team");
  cleanup();
  localStorage.clear(); // no kept draft to continue
  await open({ onBack: vi.fn(), draft: { id: "d1", project: "/p", task: "", practices: {}, why: "", roles: PRESETS[0].roles, from: "herdr" } });
  screen.getByText("Bring your team over");
  cleanup();
  localStorage.clear();
  await open();
  await toTeam();
  expect(document.querySelector(".setup-position")).toBeNull();
});

/** The box that includes the unsaved files or leaves them out. */
const unsavedBox = () => screen.getByRole("checkbox", { name: /^Include .*unsaved files?$/ });

const UNSAVED = { files: 3, sample: ["a.py", "b.py", "c.py"], left_out: [".env"], private: [".env"], empty: false, first: false };

test("a folder with unsaved files does not hold up Continue, and Start saves them first", async () => {
  b.checkProject.mockResolvedValue({ ok: true, uncommitted: 3 });
  b.folderPreview.mockResolvedValue(UNSAVED);
  b.folderSave.mockResolvedValue({ ok: true });
  const { onStarted } = await open();
  fireEvent.change(screen.getByLabelText("Task"), { target: { value: "Fix login" } });
  expect(button("Continue")).toBeEnabled();
  await toTeam();
  screen.getByRole("heading", { name: "Builder and reviewer" });
  expect(b.folderSave).not.toHaveBeenCalled();
  b.folderSave.mockRejectedValueOnce(new Error("Saving took too long."));
  fireEvent.click(button("Start 2 agents"));
  await flush();
  expect(screen.getByRole("alert").textContent).toContain("Saving took too long.");
  expect(b.startTeam).not.toHaveBeenCalled();
  fireEvent.click(button("Start 2 agents"));
  await flush();
  expect(b.folderSave).toHaveBeenLastCalledWith("/Users/me/shop", { without: [] });
  expect(b.folderSave.mock.invocationCallOrder[1]).toBeLessThan(b.startTeam.mock.invocationCallOrder[0]);
  expect(onStarted).toHaveBeenCalledWith("shop");
});

test("unsaved files left out stay out, until another project is chosen", async () => {
  b.checkProject.mockResolvedValue({ ok: true, uncommitted: 3 });
  b.folderPreview.mockResolvedValue(UNSAVED);
  b.folderSave.mockResolvedValue({ ok: true });
  await open();
  fireEvent.click(unsavedBox());
  await toTeam();
  fireEvent.click(button("Start 2 agents"));
  await flush();
  expect(b.folderSave).toHaveBeenLastCalledWith("/Users/me/shop", { leaveOut: true });
  expect(b.startTeam).toHaveBeenCalled();
  b.pickFolder.mockResolvedValue("/Users/me/other");
  fireEvent.click(button("Edit the task"));
  fireEvent.click(screen.getByRole("button", { name: /shop/ }));
  fireEvent.click(screen.getByRole("menuitem", { name: /Choose a folder/ }));
  await flush(); await flush();
  expect(unsavedBox()).toHaveAttribute("aria-checked", "true");
});

test("a private file the person ticks goes with the team, and never into the save on git", async () => {
  b.checkProject.mockResolvedValue({ ok: true, uncommitted: 3 });
  b.folderPreview.mockResolvedValue(UNSAVED);
  b.folderSave.mockResolvedValue({ ok: true });
  await open();
  fireEvent.click(button("Show files"));
  fireEvent.click(screen.getByRole("checkbox", { name: ".env (looks private)" }));
  await toTeam();
  fireEvent.click(button("Start 2 agents"));
  await flush();
  expect(b.startTeam.mock.calls[0][0].private_files).toEqual([".env"]);
  expect(JSON.stringify(b.folderSave.mock.calls)).not.toContain(".env");
  fireEvent.click(button("Edit the task")); // left out together: the private file stays behind too
  fireEvent.click(unsavedBox());
  await toTeam();
  fireEvent.click(button("Start 2 agents"));
  await flush();
  expect(b.startTeam.mock.calls[1][0].private_files).toBeUndefined();
});

test("a private file that is the only unsaved one can go with the team, and git saves none", async () => {
  b.checkProject.mockResolvedValue({ ok: true, private: 1 });
  b.folderPreview.mockResolvedValue({ ...UNSAVED, files: 0, sample: [], empty: true });
  await open();
  fireEvent.click(screen.getByRole("checkbox", { name: "Include .env (looks private)" }));
  await toTeam();
  fireEvent.click(button("Start 2 agents"));
  await flush();
  expect(b.startTeam.mock.calls[0][0].private_files).toEqual([".env"]);
  expect(b.folderSave).not.toHaveBeenCalled();
});

test("a draft or an import whose folder has unsaved files opens on Task, where the line is", async () => {
  b.checkProject.mockResolvedValue({ ok: true, uncommitted: 3 });
  b.folderPreview.mockResolvedValue(UNSAVED);
  for (const from of [undefined, "herdr"] as const) {
    await open({ draft: { id: "d1", project: "/p", task: "Fix login", practices: {}, why: "", roles: PRESETS[0].roles, from } });
    expect(unsavedBox()).toHaveAttribute("aria-checked", "true");
    expect(button("Continue")).toBeEnabled();
    cleanup();
    localStorage.clear();
  }
});

test("Save and continue goes on also when the folder counts files again after its first save", async () => {
  b.checkProject.mockResolvedValue({ ok: false, setup: true });
  b.folderPreview.mockResolvedValue({ files: 2, sample: ["a", "b"], left_out: [], empty: false, first: true });
  b.folderSave.mockResolvedValue({ ok: true });
  await open();
  fireEvent.change(screen.getByLabelText("Task"), { target: { value: "Fix login" } });
  b.checkProject.mockResolvedValue({ ok: true, uncommitted: 2 });
  fireEvent.click(button("Save and continue"));
  await flush();
  screen.getByRole("heading", { name: "Builder and reviewer" });
});

test("Save and continue opens the team once the folder's first version is saved", async () => {
  b.checkProject.mockResolvedValue({ ok: false, setup: true });
  b.folderPreview.mockResolvedValue({ files: 2, sample: ["a", "b"], left_out: [], empty: false, first: true });
  b.folderSave.mockResolvedValue({ ok: true });
  await open();
  fireEvent.change(screen.getByLabelText("Task"), { target: { value: "Fix login" } });
  b.checkProject.mockResolvedValue({ ok: true });
  fireEvent.click(button("Save and continue"));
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

test("an agent that runs in a container without Docker Desktop waits: it goes with the team and starts by itself once Docker is there", async () => {
  b.teamPresets.mockResolvedValue({ presets: [{ id: "builder-reviewer", label: "B", roles: [r("builder", { kind: "builder" }),
    r("reviewer", { kind: "reviewer", checkout: "read-only", container: true })] }], practices: PRACTICES, last: null, models: MODELS,
    kinds: KINDS, permissions: TABLE, recent: ["/Users/me/shop"] });
  b.containerStatus.mockResolvedValue({ tool: null, running: false, image_ready: false });
  await open();
  await toTeam();
  const row = button("More settings for reviewer, on this team only").parentElement!;
  const note = within(row).getByRole("alert");
  expect(note.textContent).toContain("Docker Desktop isn’t installed, so reviewer can’t start yetWith the container off, reviewer can read other files on this Mac.");
  expect(within(note).getAllByRole("button").map((k) => k.textContent)).toEqual(["Turn off the container", "Install Docker Desktop…"]);
  expect(footText()).toContain("Once Docker Desktop is installed, reviewer starts by itself.");
  fireEvent.click(button("Start 1 agent"));
  await flush();
  expect(b.startTeam.mock.calls[0][0].roles.map((x: RoleDraft) => [x.name, x.wait_for])).toEqual([["builder", null], ["reviewer", { kind: "docker" }]]);
});

test("Turn off the container lets the agent start now; each agent without Docker Desktop has its own note", async () => {
  b.teamPresets.mockResolvedValue({ presets: [{ id: "builder-reviewer", label: "B", roles: [
    r("builder", { kind: "builder", agent: "codex", container: true, share_signin: true }),
    r("reviewer", { kind: "reviewer", checkout: "read-only", container: true })] }], practices: PRACTICES, last: null, models: MODELS,
    kinds: KINDS, permissions: TABLE, recent: ["/Users/me/shop"] });
  b.containerStatus.mockResolvedValue({ tool: null, running: false, image_ready: false });
  await open();
  await toTeam();
  expect(screen.getAllByText(/^With the container off/)).toHaveLength(2);
  expect(document.querySelector(".agent-card-foot")!.textContent).toBe("Add an agent"); // no suggestion beside it
  fireEvent.click(within(button("More settings for builder, on this team only").parentElement!).getByRole("button", { name: "Turn off the container" }));
  expect(screen.getAllByText(/^With the container off/)).toHaveLength(1);
  fireEvent.click(button("Start 1 agent"));
  await flush();
  expect(b.startTeam.mock.calls[0][0].roles.map((x: RoleDraft) => [x.name, x.container, x.share_signin, x.wait_for])).toEqual([
    ["builder", false, false, null], ["reviewer", true, undefined, { kind: "docker" }]]);
});

test("Download and build says the container is being built, also after another page, and why a build that failed can be tried again", async () => {
  b.teamPresets.mockResolvedValue({ presets: [{ id: "builder-reviewer", label: "B", roles: [r("builder", { kind: "builder" }),
    r("reviewer", { kind: "reviewer", checkout: "read-only", container: true })] }], practices: PRACTICES, last: null, models: MODELS,
    kinds: KINDS, permissions: TABLE, recent: ["/Users/me/shop"] });
  b.containerStatus.mockResolvedValue({ tool: "docker", running: true, image_ready: false });
  b.containerBuild.mockResolvedValue({ address: "setup-1" });
  b.terminalState.mockResolvedValue("running");
  await open({ recheckMs: 20 });
  await toTeam();
  fireEvent.click(button("Download and build"));
  await flush();
  screen.getByText("Building the container…");
  expect(screen.queryByRole("button", { name: "Download and build" })).toBeNull();
  fireEvent.click(button("Edit the task"));
  await toTeam();
  screen.getByText("Building the container…");
  b.terminalState.mockResolvedValue("finished");
  await act(() => new Promise((res) => setTimeout(res, 60)));
  screen.getByText(/The build didn’t finish\. Its terminal shows why; try again\./);
  fireEvent.click(button("Download and build"));
  await flush();
  expect(b.containerBuild).toHaveBeenCalledTimes(2);
  b.containerStatus.mockResolvedValue({ tool: "docker", running: true, image_ready: true });
  await act(() => new Promise((res) => setTimeout(res, 60)));
  expect(screen.queryByText(/Building the container|The build didn’t finish/)).toBeNull();
  button("Start 2 agents");
});

test("a coding agent not signed in waits at its sign-in: the row says so and Sign in is offered", async () => {
  b.setupStatus.mockResolvedValue({ git: true, agents: { claude: { installed: true, signed_in: false } } });
  await open();
  await toTeam();
  expect(rowOf("builder")).toContain("Claude Code isn’t signed in on this Mac, so builder can’t start yet.");
  expect(screen.getAllByRole("button", { name: "Sign in" })).toHaveLength(3); // the rows' and the footer's
  expect(button("Start 0 agents")).toBeDisabled();
  screen.getByText("Claude Code isn’t signed in on this Mac."); // Paper 5h: no agent can start, so the footer says why
  expect(footText()).toContain("Sign in to start these agents. Sign in");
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

test("an added agent's row counts its tools once the suggested ones are known", async () => {
  const tool = (id: string) => ({ id, type: "server" as const, name: id, description: "", locked: false, why: "" });
  b.toolsFind.mockResolvedValue({ items: [tool("server:a"), tool("server:b"), tool("server:c")] });
  b.toolsSuggest.mockImplementation(async (kind: string) => (kind === "tester" ? ["server:b"] : []));
  b.draftEdit.mockResolvedValue({ roles: [r("builder", { kind: "builder" }), r("tester", { kind: "tester" })], why: "", questions: [] });
  await open();
  await toTeam();
  const words = screen.getByLabelText("Change the team in your own words");
  fireEvent.change(words, { target: { value: "add a tester" } });
  fireEvent.keyDown(words, { key: "Enter" });
  await flush();
  await flush();
  expect(screen.getByRole("region", { name: "What changed" }).textContent).toContain("Safe permissions · 2 tools");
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
  expect(screen.getByRole("alert").textContent).toBe("shop-api is still running in herdr. Stop it there; Start stays off until it has stopped.Check again");
  screen.getByText("Once the team stops in herdr, you can start its 2 agents here.");
  expect(document.querySelector(".team-about")!.textContent).toBe("Add a cartshop on This Mac"); // no Change
  expect(button("Start 2 agents")).toBeDisabled();
  fireEvent.click(button(/^Role of builder-1/)); // the list can be changed meanwhile
  fireEvent.click(screen.getByRole("menuitemradio", { name: /^Tester/ }));
  button("More settings for tester, on this team only");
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
  screen.getByText("Your project’s files stay as they are."); // the same project: no draft is replaced
  expect(document.getElementById(button("Discard").getAttribute("aria-describedby")!)!.textContent).toBe("Removes your answers for shop");
  fireEvent.click(button("Keep as draft"));
  expect(onClose).toHaveBeenCalled();
  expect(JSON.parse(localStorage.getItem("assieme.newteam.draft")!).task).toBe("Fix login");
  cleanup();
  const again = await open();
  screen.getByRole("dialog", { name: "Continue today’s draft?" });
  screen.getByText("Fix login");
  expect(screen.queryByRole("button", { name: "Close" })).toBeNull();
  fireEvent.click(button("Discard and start over"));
  expect(localStorage.getItem("assieme.newteam.draft")).toBeNull();
  expect(again.onClose).not.toHaveBeenCalled();
});

test("Continue on a kept draft opens where it was closed, with its answers", async () => {
  localStorage.setItem("assieme.newteam.draft", JSON.stringify({ machine: null, project: "/Users/me/shop", task: "Add receipts",
    roles: [r("builder", { kind: "builder" })], chosen: "", practices: {}, at: "team", savedAt: Date.now() }));
  await open();
  const dialog = screen.getByRole("dialog", { name: /^Continue .*draft.*\?$/ });
  screen.getByText("Add receipts");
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
  fireEvent.click(within(screen.getByRole("dialog", { name: /^Continue .*draft.*\?$/ })).getByRole("button", { name: "Continue" }));
  await flush();
  expect(rm.checkProjectOn).toHaveBeenCalledWith("~/shop", "gpu-box");
  expect(b.checkProject).not.toHaveBeenCalled();
});

test("Choose a different team picks a ready-made team, in the colours of the step it belongs to", async () => {
  await open();
  await toTeam();
  const colours = () => document.querySelector<HTMLElement>(".setup-page")!.dataset.colours;
  expect(colours()).toBe("team");
  fireEvent.click(button("Choose a different team"));
  expect(colours()).toBe("team");
  fireEvent.click(button(/One agent/));
  screen.getByRole("heading", { name: "Builder" });
});

test("what the whole team may do is one choice, and an agent can differ from it", async () => {
  await open();
  await toTeam();
  const level = (name: string) => within(screen.getByRole("radiogroup", { name: "What this team may do" })).getByRole("radio", { name });
  expect(level("Safe")).toBeChecked();
  fireEvent.click(level("Full control"));
  screen.getByText("Do the whole job: install, push, merge and release. They decide without asking.");
  expect(sideText()).toContain("Tells builder to merge and push");
  expect(sideText()).toContain("Into your branch, once reviewer approves.");
  screen.getByRole("button", { name: /^Permissions for builder: Full control/ });
  screen.getByRole("button", { name: /^Permissions for reviewer: Read only/ });
  fireEvent.click(level("Trusted"));
  fireEvent.click(button("Start 2 agents"));
  await flush();
  expect(b.startTeam.mock.calls[0][0].roles.map((x: RoleDraft) => x.level)).toEqual(["trusted", "read-only"]);
});

test("a steward counts in Start and can be taken off again; at Full control it isn't offered", async () => {
  b.teamPresets.mockResolvedValue({ presets: [{ id: "builder-reviewer", label: "B", roles: ["builder-1", "builder-2", "builder-3", "tester"].map((n) => r(n)) }],
    practices: PRACTICES, last: null, models: MODELS, kinds: KINDS, permissions: TABLE, recent: ["/Users/me/shop"] });
  await open();
  await toTeam();
  button("Start 4 agents");
  expect(said(button("Add a steward"))).toBe("A steward answers the agents’ routine questions for you");
  fireEvent.click(button("Add a steward"));
  button("Start 5 agents");
  fireEvent.click(button("Remove the steward"));
  button("Start 4 agents");
  fireEvent.click(screen.getByRole("radio", { name: "Full control" }));
  expect(screen.queryByRole("button", { name: "Add a steward" })).toBeNull();
});

test("a line written for one agent starts with it; Settings' lines for its role go to the other", async () => {
  const saved = { changed: {}, added: ["Look at the tests first."] };
  b.getSettings.mockResolvedValue({ lines: { reviewer: saved } });
  b.rulesLines.mockResolvedValue({ builder: { lines: [], words: [] }, reviewer: { lines: [], words: [] } });
  await open();
  await toTeam();
  fireEvent.click(button("Read the instructions"));
  await flush();
  const panel = within(screen.getByRole("dialog", { name: "Instructions for builder" }));
  fireEvent.click(panel.getByRole("button", { name: "Add a line" }));
  fireEvent.change(panel.getByLabelText("Your line"), { target: { value: "Write in English." } });
  fireEvent.click(panel.getByRole("button", { name: "Also use for" }));
  fireEvent.click(panel.getByRole("menuitemradio", { name: /^New builders/ }));
  expect(panel.getByRole("menuitemradio", { name: /^New builders/ })).toHaveAttribute("aria-checked", "true");
  expect(b.setSetting).toHaveBeenCalledWith("lines.builder", { changed: {}, added: ["Write in English."] });
  fireEvent.click(panel.getByRole("button", { name: "Done" }));
  fireEvent.click(button("Start 2 agents"));
  await flush();
  expect(b.startTeam.mock.calls[0][0].roles.map((x: RoleDraft) => x.lines)).toEqual([{ changed: {}, added: ["Write in English."] }, saved]);
});

test("lines go only to the agent chosen under Also use for", async () => {
  b.teamPresets.mockResolvedValue({ presets: [{ id: "builder-reviewer", label: "B", roles: ["builder-1", "builder-2", "builder-3"].map((n) => r(n, { kind: "builder" })) }],
    practices: PRACTICES, last: null, models: MODELS, kinds: KINDS, permissions: TABLE, recent: ["/Users/me/shop"] });
  b.rulesLines.mockResolvedValue({ "builder-1": { lines: [], words: [] } });
  await open();
  await toTeam();
  fireEvent.click(button("Read the instructions"));
  await flush();
  const panel = within(screen.getByRole("dialog", { name: "Instructions for builder-1" }));
  fireEvent.click(panel.getByRole("button", { name: "Add a line" }));
  fireEvent.change(panel.getByLabelText("Your line"), { target: { value: "Write in English." } });
  fireEvent.click(panel.getByRole("button", { name: "Also use for" }));
  fireEvent.click(panel.getByRole("menuitemradio", { name: "builder-2" }));
  expect(panel.getByRole("menuitemradio", { name: "builder-2" })).toHaveAttribute("aria-checked", "true");
  expect(panel.getByRole("menuitemradio", { name: "builder-3" })).toHaveAttribute("aria-checked", "false");
  fireEvent.click(panel.getByRole("button", { name: "Done" }));
  fireEvent.click(button("Start 3 agents"));
  await flush();
  const own = { changed: {}, added: ["Write in English."] };
  expect(b.startTeam.mock.calls[0][0].roles.map((x: RoleDraft) => x.lines)).toEqual([own, own, {}]);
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

test("opened for a machine, it starts there and leaves this Mac's last project out", async () => {
  rm.remoteMachines.mockResolvedValue([{ name: "gpu-box" }]);
  rm.remoteCheck.mockResolvedValue({ agents: { claude: { installed: true, signed_in: true } } });
  await open({ on: "gpu-box" });
  screen.getByRole("button", { name: "Machine: gpu-box" });
  expect(b.checkProject).not.toHaveBeenCalled();
  expect((screen.getByLabelText("Project folder") as HTMLInputElement).value).toBe("");
});

test("a herdr import is recorded when it starts, so Activity can undo it", async () => {
  await open({ draft: { id: "d", why: "", project: "/Users/me/shop", task: "Fix login", roles: [r("builder", { kind: "builder" })],
    practices: {}, from: "herdr", label: "shop-api", tool: "herdr", notes: [] } });
  fireEvent.click(button(/^Start/));
  await flush();
  expect(b.startTeam.mock.calls[0][0].origin).toEqual({ tool: "herdr", label: "shop-api" });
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

test("an agent waiting for its sign-in goes with the team: Start counts the others, and the footer says it starts by itself", async () => {
  b.teamPresets.mockResolvedValue({ presets: [{ id: "x", label: "X", roles: [r("planner", { kind: "planner", checkout: "read-only" }),
    r("lead", { kind: "builder", agent: "codex", parent: "planner" }), r("builder", { kind: "builder", parent: "lead" })] }],
    practices: PRACTICES, last: null, models: MODELS, kinds: KINDS, permissions: TABLE, recent: [PROJECT] });
  b.setupStatus.mockResolvedValue({ git: true, agents: { claude: { installed: true, signed_in: true }, codex: { installed: true, signed_in: false } } });
  await open();
  await toTeam();
  expect(rowOf("lead")).toContain("Codex isn’t signed in on this Mac, so lead can’t start yet."); // the waiting row's copy
  expect(footText()).toContain("Once Codex is signed in, lead starts by itself.");
  fireEvent.click(button("Start 2 agents"));
  await flush();
  const f = b.startTeam.mock.calls[0][0];
  expect(f.project).toBe(PROJECT);
  expect(f.roles.map((x: RoleDraft) => [x.name, x.parent, x.wait_for])).toEqual([["planner", null, null],
    ["lead", "planner", { kind: "signin", agent: "codex" }], ["builder", "lead", null]]);
});

test("Docker Desktop installed but not running, or a container not built, also waits; the check repeats", async () => {
  b.teamPresets.mockResolvedValue({ presets: [{ id: "x", label: "X", roles: [r("builder", { kind: "builder" }),
    r("reviewer", { kind: "reviewer", checkout: "read-only", container: true })] }], practices: PRACTICES, last: null, models: MODELS,
    kinds: KINDS, permissions: TABLE, recent: [PROJECT] });
  b.containerStatus.mockResolvedValue({ tool: "docker", running: false, image_ready: true });
  render(<NewTeam clis={{ claude: true }} onClose={() => {}} recheckMs={20} />);
  await flush(); await flush();
  await toTeam();
  expect(within(button("More settings for reviewer, on this team only").parentElement!).getByRole("alert").textContent).toContain("Docker Desktop isn’t running, so reviewer can’t start yet");
  fireEvent.click(button("Open Docker"));
  expect(b.containerOpen).toHaveBeenCalled();
  b.containerStatus.mockResolvedValue({ tool: "docker", running: true, image_ready: true });
  await act(() => new Promise((res) => setTimeout(res, 60)));
  button("Start 2 agents");
});

test("Undo after a change in own words puts back the team, the chosen preset and its reason", async () => {
  b.suggestTeam.mockResolvedValue({ roles: [r("builder", { kind: "builder" })], why: "One is enough." });
  b.draftEdit.mockResolvedValue({ roles: [r("builder", { kind: "builder" }), r("tester", { kind: "tester" })], why: "", questions: [] });
  await open();
  await toTeam();
  expect(screen.queryByText(/^Why this team/)).toBeNull(); // the page gives no reason (Paper 5)
  expect(screen.getAllByRole("radiogroup")).toHaveLength(1); // what the team may do
  const words = screen.getByLabelText("Change the team in your own words");
  fireEvent.change(words, { target: { value: "add a tester" } });
  fireEvent.keyDown(words, { key: "Enter" });
  await flush();
  fireEvent.click(button("Undo"));
  screen.getByRole("heading", { name: "Builder and reviewer" });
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
  screen.getByRole("dialog", { name: /^Continue .*draft.*\?$/ });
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

test("the draft question says when it was kept, and names the project when there is no task", async () => {
  for (const [savedAt, title] of [[Date.now() - 86_400_000, "Continue yesterday’s draft?"], [new Date(2026, 10, 12).getTime(), "Continue the draft from 12 November?"],
    [undefined, "Continue the earlier draft?"]] as const) {
    keep({ task: "", savedAt });
    await open();
    screen.getByRole("dialog", { name: title });
    expect(screen.getByRole("dialog").textContent).toContain("No task yet, in old.");
    cleanup();
  }
});

test("the leave-draft sheet's choices: × stays, Discard clears the draft and closes", async () => {
  const { onClose } = await open();
  fireEvent.change(screen.getByLabelText("Task"), { target: { value: "Fix login" } });
  await flush();
  fireEvent.click(button("Cancel"));
  fireEvent.click(button("Close"));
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

test("the daily limit shows before the team starts; Change opens it, and a reached limit keeps Start off (Paper 5, 5h)", async () => {
  b.usageToday.mockResolvedValue({ used: 400_000, limit: 2_000_000, reached: false });
  const onDailyLimit = vi.fn();
  await open({ onDailyLimit });
  await toTeam();
  await flush();
  const limit = screen.getByText("Daily limit: 2M tokens");
  expect(said(limit)).toBe("The team pauses until midnight if it uses 2M tokens today");
  fireEvent.click(button("Change the daily limit"));
  expect(onDailyLimit).toHaveBeenCalled();
  const over = document.body.appendChild(Object.assign(document.createElement("div"), { className: "settings" }));
  fireEvent.keyDown(window, { key: "Enter" });
  fireEvent.keyDown(window, { key: "Escape" });
  expect(b.startTeam).not.toHaveBeenCalled(); // the keys are Settings' while it lies over New team
  screen.getByText("Daily limit: 2M tokens");
  over.remove();
  cleanup();
  localStorage.clear(); // the first window kept its answers as a draft
  b.usageToday.mockResolvedValue({ used: 2_000_000, limit: 2_000_000, reached: true });
  await open(); // no way to open Settings: no Change link
  await toTeam();
  await flush();
  screen.getByText("Daily limit reached: 2M of 2M tokens used today.");
  screen.getByText("Agents can start after midnight, or once you raise the limit.");
  expect(screen.queryByRole("button", { name: "Change limit…" })).toBeNull();
  expect(button("Start 2 agents")).toBeDisabled();
});

test("offline, Start waits for the connection and says which coding agents need it (Paper 5h)", async () => {
  const was = navigator.onLine;
  Object.defineProperty(navigator, "onLine", { configurable: true, get: () => false });
  try {
    await open();
    await toTeam();
    screen.getByText("This Mac is offline.");
    screen.getByText("Claude Code needs the internet. Start turns on again when the connection is back.");
    expect(button("Start 2 agents")).toBeDisabled();
    Object.defineProperty(navigator, "onLine", { configurable: true, get: () => true });
    act(() => { window.dispatchEvent(new Event("online")); });
    expect(button("Start 2 agents")).toBeEnabled();
  } finally {
    Object.defineProperty(navigator, "onLine", { configurable: true, get: () => was });
  }
});

test("Rename team names the team the service starts; focus starts on Start, and Return presses it", async () => {
  await open();
  await toTeam();
  expect(document.activeElement).toBe(button("Start 2 agents"));
  fireEvent.click(button("Rename team"));
  const field = screen.getByLabelText("Team name");
  fireEvent.change(field, { target: { value: "rate-limits" } });
  fireEvent.keyDown(field, { key: "Enter" });
  screen.getByRole("heading", { name: "rate-limits" });
  fireEvent.keyDown(document.body, { key: "Enter" });
  await flush();
  expect(b.startTeam).toHaveBeenCalledWith(expect.objectContaining({ name: "rate-limits", task: "Add rate limiting" }));
});

test.each([
  ["you", undefined, undefined, "Leaves the merge to youYou read the work first. The agents can’t push."],
  ["you, while an agent under the lead pushes", undefined, "full", "Leaves the other merges to youYou read the work first. builder can push its own branch. The other agents can’t push."],
  ["the lead with Full control", "full", "full", "Tells planner to merge and pushInto your branch. The full tests run before each merge, if the project has any.(Runs [^.]*?(a time|at once))?Lets you undo a merge for 24 hoursUnless it is pushed or the branch gets another commit first."],
] as const)("the side panel says who merges: %s", async (_, top, below, text) => {
  b.teamPresets.mockResolvedValue({ presets: [{ id: "builder-reviewer", label: "B",
    roles: [{ ...r("planner", { kind: "planner" }), checkout: "read-only", level: top }, { ...r("builder", { kind: "builder" }), parent: "planner", level: below }] }],
    practices: PRACTICES, last: null, models: MODELS, kinds: KINDS, permissions: TABLE, recent: [PROJECT] });
  await open();
  await toTeam();
  expect(sideText()).toMatch(new RegExp(`${text}(Keeps folders.*)?$`));
});

test("an Antigravity agent without team tools still starts; its row offers Connect, and Not now puts the note away (Paper 5d)", async () => {
  b.setupStatus.mockResolvedValue({ git: true, agents: { claude: { installed: true, signed_in: true },
    antigravity: { installed: true, signed_in: true, connected: false, connect_command: "agy mcp add assieme" } } });
  b.teamPresets.mockResolvedValue({ presets: [{ id: "builder-reviewer", label: "B", roles: [r("builder", { kind: "builder" }),
    r("builder-2", { kind: "builder", agent: "antigravity" })] }], practices: PRACTICES, last: null, models: MODELS,
    kinds: KINDS, permissions: TABLE, recent: [PROJECT] });
  render(<NewTeam clis={{ claude: true, antigravity: true }} onClose={() => {}} />);
  await flush(); await flush();
  await toTeam();
  expect(rowOf("builder-2")).toContain("Connect Antigravity to give builder-2 access to Assieme’s team tools.");
  expect(footText()).toContain("Until Antigravity is connected, builder-2 runs without team tools.");
  expect(sideText()).toContain("Except builder-2: it can’t tell when Antigravity is stuck.");
  button("Start 2 agents");
  fireEvent.click(button("Not now"));
  expect(rowOf("builder-2")).not.toContain("Connect Antigravity to give");
});

test("Choose a different team names the last team's folder and when it ran (Paper 5e)", async () => {
  const last = { id: "shop", label: "Same as last time", project: "/Users/me/shop", at: new Date(Date.now() - 86_400_000).toISOString(),
    roles: [r("planner", { kind: "planner" }), r("builder-1"), r("builder-2"), r("reviewer")] };
  b.teamPresets.mockResolvedValue({ presets: PRESETS, practices: PRACTICES, last, models: MODELS, kinds: KINDS, permissions: TABLE, recent: ["/Users/me/shop"] });
  await open();
  await toTeam();
  fireEvent.click(button("Choose a different team"));
  expect(button(/^Same as last time/).textContent).toContain("planner, 2 builders, reviewershop, yesterday");
});

test("switching an agent to Antigravity takes it out of its container, and no sign-in stays shared", async () => {
  b.setupStatus.mockResolvedValue({ git: true, agents: { codex: { installed: true, signed_in: true }, antigravity: { installed: true, signed_in: true, connected: true } } });
  b.teamPresets.mockResolvedValue({ presets: [{ id: "builder-reviewer", label: "B", roles: [r("builder", { kind: "builder", agent: "codex", container: true, share_signin: true })] }],
    practices: PRACTICES, last: null, models: MODELS, kinds: KINDS, permissions: TABLE, recent: ["/Users/me/shop"] });
  await open({ clis: { codex: true, antigravity: true } });
  await toTeam();
  fireEvent.click(button("More settings for builder, on this team only"));
  fireEvent.click(screen.getByRole("button", { name: /^Coding agent for builder/ }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: /^Antigravity/ }));
  await flush();
  fireEvent.click(button("Start 1 agent"));
  await flush();
  expect(b.startTeam.mock.calls[0][0].roles[0]).toMatchObject({ agent: "antigravity", container: false, share_signin: false });
});

test("Antigravity is chosen at once, without a question to connect it on this Mac", async () => {
  b.setupStatus.mockResolvedValue({ git: true, agents: { claude: { installed: true, signed_in: true }, antigravity: { installed: true, signed_in: true, connected: false } } });
  await open({ clis: { claude: true, antigravity: true } });
  await toTeam();
  fireEvent.click(button("More settings for builder, on this team only"));
  fireEvent.click(screen.getByRole("button", { name: /^Coding agent for builder/ }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: /^Antigravity/ }));
  await flush();
  expect(screen.queryByRole("dialog", { name: /^Connect Assieme/ })).toBeNull();
  button(/^Coding agent for builder: Antigravity/);
});

test("keeping a draft says when it replaces the draft of another project", async () => {
  await open();
  fireEvent.change(screen.getByLabelText("Task"), { target: { value: "Fix login" } });
  await flush();
  fireEvent.click(button("Cancel"));
  fireEvent.click(button("Keep as draft"));
  cleanup();
  const draft = JSON.parse(localStorage.getItem("assieme.newteam.draft")!);
  localStorage.setItem("assieme.newteam.draft", JSON.stringify({ ...draft, project: "/Users/me/docs-site" }));
  await open();
  fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" }); // neither continued nor discarded
  await flush();
  fireEvent.change(screen.getByLabelText("Task"), { target: { value: "Add dark mode" } });
  fireEvent.click(button(/^Choose a project/));
  fireEvent.click(screen.getByRole("menuitemradio", { name: /^shop/ }));
  await flush();
  fireEvent.click(button("Cancel"));
  expect(screen.getByRole("dialog", { name: "Keep this team as a draft?" }).textContent).toContain("It replaces the draft kept for docs-site.");
});

test("a launch script chosen on the task page shows what it becomes first", async () => {
  b.pickScript.mockResolvedValue("/p/start.sh");
  b.bringOverFind.mockResolvedValue({ projects: [], unreadable: [], problems: [], looked_for: [] });
  b.herdrImport.mockResolvedValue({ id: "d1", project: "/p", task: "", practices: {}, why: "", from: "herdr", roles: [], left_out: [{ name: "scout", why: "Gemini CLI can’t be brought over." }] });
  await open();
  fireEvent.click(screen.getByRole("button", { name: /Choose a project|shop/ }));
  fireEvent.click(screen.getByRole("menuitem", { name: "Choose a launch script…" }));
  await flush();
  expect(b.herdrImport).toHaveBeenCalledWith("script:/p/start.sh");
  screen.getByText("Gemini CLI can’t be brought over.");
});

test("a launch script that can't be read says why", async () => {
  b.pickScript.mockResolvedValue("/p/start.sh");
  b.bringOverFind.mockResolvedValue({ projects: [], unreadable: [], problems: [], looked_for: [] });
  b.herdrImport.mockRejectedValue(new Error("That launch script couldn't be read."));
  await open();
  fireEvent.click(screen.getByRole("button", { name: /Choose a project|shop/ }));
  fireEvent.click(screen.getByRole("menuitem", { name: "Choose a launch script…" }));
  await flush();
  screen.getByText("That launch script couldn't be read.");
});

/** A bridge call that answers when the test says so. */
const later = <T,>() => {
  let answer: (v: T) => void = () => {};
  return { promise: new Promise<T>((res) => { answer = res; }), answer: async (v: T) => { await act(async () => answer(v)); await flush(); } };
};
const say = (value: string) => {
  const words = screen.getByLabelText("Change the team in your own words");
  fireEvent.change(words, { target: { value } });
  fireEvent.keyDown(words, { key: "Enter" });
};

test("an improved brief keeps the settings changed while it was written", async () => {
  const brief = later<{ brief: string }>();
  b.improveBrief.mockReturnValue(brief.promise);
  await open();
  await toTeam();
  fireEvent.click(button("More settings for builder, on this team only"));
  fireEvent.click(button("Improve with Claude Code"));
  fireEvent.click(button("Done"));
  fireEvent.click(button(/^Permissions for builder/));
  fireEvent.click(screen.getByRole("menuitemradio", { name: /^Trusted/ }));
  await brief.answer({ brief: "Improved." });
  fireEvent.click(button("Start 2 agents"));
  await flush();
  expect(b.startTeam.mock.calls[0][0].roles[0]).toMatchObject({ name: "builder", level: "trusted", brief: "Improved." });
});

test("More shows an agent's job once the person changed it", async () => {
  await open();
  await toTeam();
  fireEvent.click(button("More settings for reviewer, on this team only"));
  screen.getByText("Same as the team’s task");
  fireEvent.click(button("Change what reviewer works on"));
  fireEvent.change(screen.getByLabelText("Its job, in one line"), { target: { value: "Checks the wording" } });
  fireEvent.click(button("Save brief"));
  expect(screen.queryByText("Same as the team’s task")).toBeNull();
  screen.getByText("Checks the wording");
});

test("an improved brief for an agent that left the team is dropped", async () => {
  const brief = later<{ brief: string }>();
  b.improveBrief.mockReturnValue(brief.promise);
  await open();
  await toTeam();
  fireEvent.click(button("More settings for reviewer, on this team only"));
  fireEvent.click(button("Improve with Claude Code"));
  fireEvent.click(button("Done"));
  fireEvent.click(button("Choose a different team"));
  fireEvent.click(button(/One agent/));
  await brief.answer({ brief: "Improved." });
  screen.getByRole("heading", { name: "Builder" });
});

test("an improved brief doesn't replace the brief the person wrote in the meantime", async () => {
  const brief = later<{ brief: string }>();
  b.improveBrief.mockReturnValue(brief.promise);
  await open();
  await toTeam();
  fireEvent.click(button("More settings for reviewer, on this team only"));
  fireEvent.click(button("Improve with Claude Code"));
  fireEvent.click(button("Edit the instructions"));
  fireEvent.click(button("You are reviewer."));
  fireEvent.change(screen.getByLabelText("Its part of the task"), { target: { value: "Mine." } });
  fireEvent.click(within(screen.getByRole("dialog", { name: "Instructions for reviewer" })).getByRole("button", { name: "Done" }));
  await brief.answer({ brief: "Improved." });
  fireEvent.click(button("Done"));
  fireEvent.click(button("Start 2 agents"));
  await flush();
  expect(b.startTeam.mock.calls[0][0].roles[1].brief).toBe("Mine.");
});

test("Choose another folder opens the folder picker, and keeps the reason when none is chosen", async () => {
  b.checkProject.mockResolvedValue({ ok: false, reason: "This folder can’t be read." });
  await open();
  b.pickFolder.mockResolvedValueOnce(null).mockResolvedValueOnce("/Users/me/api");
  fireEvent.click(button("Choose another folder"));
  await flush();
  screen.getByText("This folder can’t be read.");
  b.checkProject.mockResolvedValue({ ok: true });
  fireEvent.click(button("Choose another folder"));
  await flush();
  expect(b.checkProject).toHaveBeenLastCalledWith("/Users/me/api");
  button("Project: api");
});

test("for a folder on another machine, Choose another folder goes to the path field", async () => {
  rm.remoteMachines.mockResolvedValue([{ name: "gpu-box" }]);
  rm.remoteCheck.mockResolvedValue({ agents: { claude: { installed: true, signed_in: true } } });
  rm.checkProjectOn.mockResolvedValue({ ok: false, reason: "This folder can’t be read." });
  await open({ on: "gpu-box" });
  const path = screen.getByLabelText("Project folder");
  fireEvent.change(path, { target: { value: "~/shop" } });
  fireEvent.keyDown(path, { key: "Enter" });
  await flush();
  fireEvent.click(button("Choose another folder"));
  expect(document.activeElement).toBe(path);
  expect(b.pickFolder).not.toHaveBeenCalled();
});

test("a kept draft brings back the team's name", async () => {
  await open();
  await toTeam();
  fireEvent.click(button("Rename team"));
  const field = screen.getByLabelText("Team name");
  fireEvent.change(field, { target: { value: "rate-limits" } });
  fireEvent.keyDown(field, { key: "Enter" });
  cleanup();
  await open();
  fireEvent.click(within(screen.getByRole("dialog", { name: /^Continue .*draft.*\?$/ })).getByRole("button", { name: "Continue" }));
  await flush();
  screen.getByRole("heading", { name: "rate-limits" });
});

test("while own words change the team, its agents and Start are locked, and another team chosen meanwhile stays", async () => {
  const draft = later<{ roles: RoleDraft[]; why: string; questions: [] }>();
  b.draftEdit.mockReturnValue(draft.promise);
  await open();
  await toTeam();
  expect(button("More settings for reviewer, on this team only").closest("[inert]")).toBeNull();
  say("add a tester");
  expect(button("More settings for reviewer, on this team only").closest("[inert]")).not.toBeNull();
  expect(button("Start 2 agents")).toBeDisabled();
  fireEvent.keyDown(document.body, { key: "Enter" });
  expect(b.startTeam).not.toHaveBeenCalled();
  fireEvent.click(button("Choose a different team"));
  fireEvent.click(button(/One agent/));
  expect(button("Start 1 agent")).toBeEnabled();
  await draft.answer({ roles: [r("builder"), r("reviewer"), r("tester")], why: "", questions: [] });
  screen.getByRole("heading", { name: "Builder" });
  expect(screen.queryByRole("region", { name: "What changed" })).toBeNull();
});

test("Undo after own words also brings back a brief that was improved while the team changed", async () => {
  const brief = later<{ brief: string }>(), draft = later<{ roles: RoleDraft[]; why: string; questions: [] }>();
  b.improveBrief.mockReturnValue(brief.promise);
  b.draftEdit.mockReturnValue(draft.promise);
  await open();
  await toTeam();
  fireEvent.click(button("More settings for builder, on this team only"));
  fireEvent.click(button("Improve with Claude Code"));
  fireEvent.click(button("Done"));
  say("drop the reviewer");
  await brief.answer({ brief: "Improved." });
  await draft.answer({ roles: [r("builder")], why: "", questions: [] });
  fireEvent.click(button("Undo"));
  fireEvent.click(button("Start 2 agents"));
  await flush();
  expect(b.startTeam.mock.calls[0][0].roles[0].brief).toBe("Improved.");
});

// Remove from team (Paper 5b, 5i)
const CREW = [r("planner", { kind: "planner", checkout: "read-only" }), r("builder", { kind: "builder", parent: "planner" }),
  r("tester", { kind: "tester", parent: "builder" })];
const crew = (roles = CREW) => b.teamPresets.mockResolvedValue({ presets: [{ id: "full", label: "Full", roles }], practices: PRACTICES, last: null, models: MODELS,
  kinds: KINDS, permissions: TABLE, recent: ["/Users/me/shop"] });
const removeAgent = (name: string) => { fireEvent.click(button(`More settings for ${name}, on this team only`)); fireEvent.click(button("Remove from team")); };
const sent = () => b.startTeam.mock.lastCall![0];
const removedLine = () => screen.queryByText(/^You removed/)?.textContent;

test("Remove from team takes the agent out of what Start sends, and the agents below it report to its parent", async () => {
  crew();
  await open();
  await toTeam();
  removeAgent("builder");
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(removedLine()).toBe("You removed builder");
  fireEvent.click(button("Start 2 agents"));
  await flush();
  expect(sent().roles.map((x: RoleDraft) => [x.name, x.parent])).toEqual([["planner", null], ["tester", "planner"]]);
  expect(JSON.stringify(sent().roles.map((x: RoleDraft) => [x.name, x.parent]))).not.toContain("builder");
});

test("Undo puts the agent back in its place with its reports, and keeps what changed since", async () => {
  crew();
  await open();
  await toTeam();
  removeAgent("builder");
  fireEvent.click(button(/^Permissions for tester/));
  fireEvent.click(screen.getByRole("menuitemradio", { name: /^Trusted/ }));
  fireEvent.click(button("Undo"));
  expect(removedLine()).toBeUndefined();
  fireEvent.click(button("Start 3 agents"));
  await flush();
  expect(sent().roles.map((x: RoleDraft) => [x.name, x.parent, x.level])).toEqual([["planner", null, "read-only"], ["builder", "planner", "safe"], ["tester", "builder", "trusted"]]);
});

const BROUGHT = { id: "d1", project: "/p", task: "Fix login", practices: {}, why: "", from: "bringover" as const, tool: "Conductor", label: "shop",
  scripts: {}, allow_scripts: [], notes: [], cards: [{ title: "Rate limit", status: "doing", role: "builder" }, { title: "Tests", status: "todo", role: "tester" }] };

test("a brought-over card of a removed agent belongs to nobody, and is its again after Undo", async () => {
  await open({ draft: { ...BROUGHT, roles: CREW } });
  removeAgent("builder");
  fireEvent.click(button("Start 2 agents"));
  await flush();
  expect(sent().cards.map((c: { role: string | null }) => c.role)).toEqual([null, "tester"]);
  fireEvent.click(button("Undo"));
  fireEvent.click(button("Start 3 agents"));
  await flush();
  expect(sent().cards.map((c: { role: string | null }) => c.role)).toEqual(["builder", "tester"]);
});

test("a new agent that takes a removed agent's name doesn't get its brought-over cards", async () => {
  await open({ draft: { ...BROUGHT, roles: CREW } });
  removeAgent("builder");
  fireEvent.click(button("Add an agent"));
  fireEvent.click(button("Start 3 agents"));
  await flush();
  expect(sent().roles.map((x: RoleDraft) => x.name)).toContain("builder"); // the free name, taken again
  expect(sent().cards.map((c: { role: string | null }) => c.role)).toEqual([null, "tester"]);
});

test("a brought-over card follows its agent's new name, and goes to nobody when own words remove the agent", async () => {
  await open({ draft: { ...BROUGHT, roles: CREW } });
  fireEvent.click(button(/^Role of tester/));
  fireEvent.click(screen.getByRole("menuitemradio", { name: /^Reviewer/ }));
  fireEvent.click(button("Start 3 agents"));
  await flush();
  expect(sent().cards.map((c: { role: string | null }) => c.role)).toEqual(["builder", "reviewer"]);
  b.draftEdit.mockResolvedValue({ roles: [CREW[0]], why: "", questions: [] });
  say("only the planner");
  await flush();
  fireEvent.click(button("Start 1 agent"));
  await flush();
  expect(sent().cards.map((c: { role: string | null }) => c.role)).toEqual([null, null]);
});

test("the last agent can't be removed", async () => {
  crew([r("builder", { kind: "builder" }), r("tester", { kind: "tester" })]);
  await open();
  await toTeam();
  removeAgent("tester");
  fireEvent.click(button("More settings for builder, on this team only"));
  expect(screen.queryByRole("button", { name: "Remove from team" })).toBeNull();
});

test("a new agent or a new name ends the Undo, which could bring back a name in use", async () => {
  crew();
  await open();
  await toTeam();
  removeAgent("builder");
  fireEvent.click(button("Add an agent"));
  expect(removedLine()).toBeUndefined();
  removeAgent("builder");
  expect(removedLine()).toBe("You removed builder");
  fireEvent.click(button(/^Role of tester/));
  fireEvent.click(screen.getByRole("menuitemradio", { name: /^Builder/ }));
  expect(removedLine()).toBeUndefined();
  fireEvent.click(button("Start 2 agents"));
  await flush();
  const names = sent().roles.map((x: RoleDraft) => x.name);
  expect(new Set(names).size).toBe(names.length);
});

test("a change in own words ends the Undo once it lands, and keeps it when it fails", async () => {
  crew();
  await open();
  await toTeam();
  removeAgent("tester");
  b.draftEdit.mockRejectedValueOnce(new Error("Claude Code gave no answer."));
  say("add a reviewer");
  await flush();
  expect(removedLine()).toBe("You removed tester");
  const change = later<{ roles: RoleDraft[]; why: string; questions: [] }>();
  b.draftEdit.mockReturnValueOnce(change.promise);
  say("add a tester");
  expect(button("Undo")).toBeDisabled(); // the answer would replace what Undo puts back
  await change.answer({ roles: CREW, why: "", questions: [] });
  expect(removedLine()).toBeUndefined();
});

test("a brief improved for an agent removed meanwhile reaches no other agent", async () => {
  const brief = later<{ brief: string }>();
  b.improveBrief.mockReturnValue(brief.promise);
  crew();
  await open();
  await toTeam();
  fireEvent.click(button("More settings for builder, on this team only"));
  fireEvent.click(button("Improve with Claude Code"));
  fireEvent.click(button("Remove from team"));
  await brief.answer({ brief: "For the builder." });
  fireEvent.click(button("Start 2 agents"));
  await flush();
  expect(sent().roles.map((x: RoleDraft) => x.brief)).toEqual(["You are planner.", "You are tester."]);
});

test("after an agent is removed from the last team, another project still gets none of its briefs", async () => {
  const last = { id: "shop", label: "Same as last time", project: "/Users/me/shop", at: new Date().toISOString(), task: "Fix login",
    roles: [r("builder", { kind: "builder", brief: "Fix login in auth.py." }), r("reviewer", { kind: "reviewer", checkout: "read-only" })] };
  b.teamPresets.mockResolvedValue({ presets: PRESETS, practices: PRACTICES, last, models: MODELS, kinds: KINDS, permissions: TABLE, recent: ["/Users/me/shop"] });
  await open();
  await toTeam("Fix login");
  removeAgent("reviewer");
  b.pickFolder.mockResolvedValue("/Users/me/other");
  fireEvent.click(button("Edit the task"));
  fireEvent.click(screen.getByRole("button", { name: /shop/ }));
  fireEvent.click(screen.getByRole("menuitem", { name: /Choose a folder/ }));
  await flush(); await flush();
  fireEvent.click(button("Continue"));
  fireEvent.click(button("Start 1 agent"));
  await flush();
  expect(sent().project).toBe("/Users/me/other");
  expect(sent().roles[0].brief).toBe(KINDS.builder.brief);
});

test("the footer says how much of each plan is left and that no daily limit is set; Set a limit… opens it", async () => {
  b.usageToday.mockResolvedValue({ used: 0, limit: null, reached: false });
  const onDailyLimit = vi.fn();
  await open({ onDailyLimit, limits: { claude: { used: 40, reached: false, resets_at: null }, codex: { used: 20, reached: false, resets_at: null } } });
  await toTeam();
  await flush();
  expect(footText()).toBe("Claude plan: 60% left. No daily limit. Set a limit…");
  fireEvent.click(button("Set a limit…"));
  expect(onDailyLimit).toHaveBeenCalled();
  fireEvent.click(button("Use Codex for the reviewer"));
  expect([...document.querySelectorAll(".setup-foot-note > span")].map((x) => x.textContent))
    .toEqual(["Claude plan: 60% left. ChatGPT plan, for the reviewer: 80% left.", "No daily limit. Set a limit…"]);
});

test("a team on another machine shows no plan or daily limit of this Mac", async () => {
  b.usageToday.mockResolvedValue({ used: 0, limit: null, reached: false });
  rm.remoteMachines.mockResolvedValue([{ name: "gpu-box", target: "gpu-box", state: "connected" }]);
  rm.remoteCheck.mockResolvedValue({ ready: true, agents: { claude: { installed: true, signed_in: true } } });
  rm.checkProjectOn.mockResolvedValue({ ok: true });
  await open({ limits: { claude: { used: 40, reached: false, resets_at: null } } });
  await toTeam();
  await flush();
  expect(footText()).toContain("Claude plan");
  fireEvent.click(button("Change the project"));
  fireEvent.click(button("Machine: This Mac"));
  fireEvent.click(screen.getByRole("menuitemradio", { name: /gpu-box/ }));
  await flush();
  const path = screen.getByLabelText("Project folder");
  fireEvent.change(path, { target: { value: "~/shop" } });
  fireEvent.keyDown(path, { key: "Enter" });
  await flush();
  fireEvent.click(button("Continue"));
  expect(footText()).toBe("");
});

test("several agents of kinds Assieme can't watch are named together", async () => {
  crew([r("builder", { kind: "builder", agent: "antigravity" }), r("reviewer", { kind: "reviewer", agent: "gemini" }), r("tester", { kind: "tester" })]);
  await open({ clis: { claude: true, antigravity: true, gemini: true } });
  await toTeam();
  expect(sideText()).toContain("Except builder and reviewer: it can’t tell when Antigravity and Gemini CLI are stuck.");
});

test("⌘Return starts the team from any field, with the name being typed", async () => {
  await open();
  await toTeam();
  fireEvent.keyDown(screen.getByLabelText("Change the team in your own words"), { key: "Enter", metaKey: true });
  await flush();
  expect(b.draftEdit).not.toHaveBeenCalled();
  expect(b.startTeam).toHaveBeenCalledTimes(1);
  cleanup();
  localStorage.clear();
  await open();
  await toTeam();
  fireEvent.click(button("Rename team"));
  const field = screen.getByLabelText("Team name");
  field.focus();
  fireEvent.change(field, { target: { value: "crew" } });
  fireEvent.keyDown(field, { key: "Enter", metaKey: true });
  await flush();
  expect(sent().name).toBe("crew");
});

test("⌘Return in the task field continues, and not without a task", async () => {
  await open();
  fireEvent.keyDown(screen.getByLabelText("Task"), { key: "Enter", metaKey: true });
  screen.getByLabelText("Task");
  fireEvent.change(screen.getByLabelText("Task"), { target: { value: "Fix login" } });
  fireEvent.keyDown(screen.getByLabelText("Task"), { key: "Enter", metaKey: true });
  button("Start 2 agents");
});

/** Start pressed on a project with unsaved files, whose save is still running. */
const saving = async () => {
  const save = later<{ ok: boolean }>();
  b.checkProject.mockResolvedValue({ ok: true, uncommitted: 3 });
  b.folderPreview.mockResolvedValue(UNSAVED);
  b.folderSave.mockReturnValueOnce(save.promise);
  crew();
  await open();
  await toTeam();
  fireEvent.click(button("Start 3 agents"));
  await flush();
  return save;
};

test("a team discarded while its files are being saved never starts", async () => {
  const save = await saving();
  fireEvent.click(button("Cancel"));
  fireEvent.click(button(/^Discard/));
  cleanup(); // the page closes
  await save.answer({ ok: true });
  expect(b.startTeam).not.toHaveBeenCalled();
});

test("going back to the task while the files are being saved doesn't start the team", async () => {
  const save = await saving();
  fireEvent.click(button("Edit the task"));
  await save.answer({ ok: true });
  expect(b.startTeam).not.toHaveBeenCalled();
});

test("an agent removed while the files are being saved doesn't start", async () => {
  const save = await saving();
  removeAgent("builder");
  await save.answer({ ok: true });
  expect(sent().roles.map((x: RoleDraft) => [x.name, x.parent])).toEqual([["planner", null], ["tester", "planner"]]);
});

const GPU = { ready: true, agents: { claude: { installed: true, signed_in: true } } };
/** New team's Task on another machine, in ~/shop. */
const onGpuBox = async () => {
  fireEvent.click(button("Machine: This Mac"));
  fireEvent.click(screen.getByRole("menuitemradio", { name: /gpu-box/ }));
  await flush();
  const path = screen.getByLabelText("Project folder");
  fireEvent.change(path, { target: { value: "~/shop" } });
  fireEvent.keyDown(path, { key: "Enter" });
  await flush();
};

test("another machine's unsaved files are saved, or left out, there", async () => {
  rm.remoteMachines.mockResolvedValue([{ name: "gpu-box", target: "gpu-box", state: "connected" }]);
  rm.remoteCheck.mockResolvedValue(GPU);
  rm.checkProjectOn.mockResolvedValue({ ok: true, uncommitted: 3 });
  rm.folderPreviewOn.mockResolvedValue(UNSAVED);
  rm.folderSaveOn.mockResolvedValue({ ok: true });
  rm.startTeamOn.mockResolvedValue({ team: "shop" });
  await open();
  await onGpuBox();
  fireEvent.click(button("Show files"));
  fireEvent.click(screen.getByRole("checkbox", { name: "a.py" }));
  await toTeam();
  fireEvent.click(button(/^Start/));
  await flush();
  expect(rm.folderSaveOn).toHaveBeenLastCalledWith("~/shop", "gpu-box", { without: ["a.py"] });
  fireEvent.click(button("Edit the task"));
  fireEvent.click(unsavedBox()); // mixed, with a.py left out: one press includes all, the next leaves all out
  fireEvent.click(unsavedBox());
  await toTeam();
  rm.startTeamOn.mockRejectedValueOnce(new Error("builder's copy has changes that aren't saved yet. Save or remove them, then start again.\n\nDetails:\n/there/shop-builder"));
  fireEvent.click(button(/^Start/));
  await flush();
  expect(rm.folderSaveOn).toHaveBeenLastCalledWith("~/shop", "gpu-box", { leaveOut: true });
  fireEvent.click(button("Save them for review and start"));
  await flush();
  expect(rm.folderSaveOn).toHaveBeenCalledWith("/there/shop-builder", "gpu-box");
  expect(b.folderSave).not.toHaveBeenCalled();
});

test("Undo on another machine gives the agent a coding agent that is installed there", async () => {
  rm.remoteMachines.mockResolvedValue([{ name: "gpu-box", target: "gpu-box", state: "connected" }]);
  rm.remoteCheck.mockResolvedValue(GPU);
  rm.checkProjectOn.mockResolvedValue({ ok: true });
  rm.startTeamOn.mockResolvedValue({ team: "shop" });
  crew([CREW[0], r("builder", { kind: "builder", parent: "planner", agent: "codex" })]);
  await open({ clis: { claude: true, codex: true } });
  await toTeam();
  removeAgent("builder");
  fireEvent.click(button("Edit the task"));
  await onGpuBox();
  fireEvent.click(button("Continue"));
  fireEvent.click(button("Undo"));
  fireEvent.click(button(/^Start/));
  await flush();
  expect(rm.startTeamOn.mock.lastCall![0].roles.map((x: RoleDraft) => x.agent)).toEqual(["claude", "claude"]);
});

test("focus goes to Undo after a removal by keyboard, not to the next agent's More", async () => {
  crew();
  await open();
  await toTeam();
  button("More settings for builder, on this team only").focus();
  removeAgent("builder");
  expect(document.activeElement).toBe(button("Undo"));
});

test("a Check again that answers late keeps what changed since, and brings no import back", async () => {
  const still = later<{ projects: [] }>();
  const running = { ...BROUGHT, roles: CREW, running: "shop" };
  b.bringOverFind.mockReturnValue(still.promise);
  await open({ draft: running });
  fireEvent.click(button("Check again"));
  fireEvent.click(button(/^Role of tester/));
  fireEvent.click(screen.getByRole("menuitemradio", { name: /^Reviewer/ }));
  await still.answer({ projects: [] });
  fireEvent.click(button("Start 3 agents"));
  await flush();
  expect(sent().cards.map((c: { role: string | null }) => c.role)).toEqual(["builder", "reviewer"]);
  cleanup();
  localStorage.clear();
  const late = later<{ projects: [] }>();
  b.bringOverFind.mockReturnValue(late.promise);
  await open({ draft: running });
  fireEvent.click(button("Check again"));
  fireEvent.click(button("Choose a different team"));
  fireEvent.click(button(/One agent/));
  await late.answer({ projects: [] });
  fireEvent.click(button("Start 1 agent"));
  await flush();
  expect(sent().origin).toBeUndefined();
});

test("an import shows what didn't carry over from the footer; without notes, and from herdr, there is no link", async () => {
  await open({ draft: { ...BROUGHT, notes: [{ text: "Setup scripts run in bash.", agents: ["builder"] }], roles: CREW } });
  expect(screen.queryByText(/Setup scripts run in bash\./)).toBeNull();
  expect(screen.queryByRole("button", { name: "Change the project" })).toBeNull();
  fireEvent.click(button("Show details"));
  expect(document.querySelector(".becomes-card.notes")!.textContent).toBe("Setup scripts run in bash. (builder)");
  // under the agents, above the field for the person's own words
  expect(document.querySelector(".becomes-card.notes")!.compareDocumentPosition(screen.getByLabelText("Change the team in your own words")))
    .toBe(Node.DOCUMENT_POSITION_FOLLOWING);
  fireEvent.click(button("Hide details"));
  expect(document.querySelector(".becomes-card.notes")).toBeNull();
  for (const extra of [{}, { from: "herdr" as const, notes: [{ text: "Left out.", agents: [] }] }]) {
    cleanup();
    localStorage.clear();
    await open({ draft: { ...BROUGHT, ...extra, roles: CREW } });
    expect(screen.queryByRole("button", { name: "Show details" })).toBeNull();
  }
});

test("a task the line cuts shows whole on hover; one that fits gets none", async () => {
  await open({ draft: { ...BROUGHT, from: undefined, task: "Fix login. Keep the old cookie names.", roles: CREW } });
  const line = screen.getByText("Fix login");
  expect(said(line)).toBe("Fix login. Keep the old cookie names.");
  fireEvent.click(button("Edit the task"));
  fireEvent.change(screen.getByLabelText("Task"), { target: { value: "Fix login." } });
  fireEvent.click(button("Continue"));
  expect(screen.getByText("Fix login")).not.toHaveAttribute("aria-describedby");
});
