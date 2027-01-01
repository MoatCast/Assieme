import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import AddAgent, { nextName } from "./AddAgent";
import { forgetBand } from "./band";

const MODELS = { claude: { models: [{ id: "opus", label: "Opus", efforts: ["high"] }], efforts: ["low"] }, codex: { models: [], efforts: [] } };
/** A model or a thinking effort, in the coding agent's menu, which stays open: closed again after the choice. */
const chooseSetting = (row: "Model" | "Thinking effort", option: string) => {
  fireEvent.click(screen.getByRole("button", { name: /Agent: / }));
  fireEvent.click(within(screen.getByRole("group", { name: row })).getByRole("menuitemradio", { name: option }));
  fireEvent.click(screen.getByRole("button", { name: /Agent: / }));
};
/** The name stands as text until its pencil is pressed. */
const editName = () => {
  fireEvent.click(screen.getByRole("button", { name: "Change the name" }));
  return screen.getByRole("textbox", { name: "Name" }) as HTMLInputElement;
};
/** The names in the title, without opening the field (the pencil's hover text sits beside them). */
const shownName = () => [...screen.getByRole("heading").querySelectorAll("code")].map((c) => c.textContent).join(" to ");
const role = (name: string) => fireEvent.click(screen.getByRole("radio", { name }));
const addKey = (name = "Add agent") => screen.getByRole("button", { name });
const unavailable = (key: HTMLElement) => expect(key).toHaveAttribute("aria-disabled", "true");
const open = async (clis: Record<string, boolean> = { claude: true, codex: true }) => {
  const close = vi.fn();
  render(<AddAgent team="shop" roles={["planner", "builder-1", "builder-2", "builder-3"]} clis={clis} onClose={close} />);
  await act(async () => {});
  return close;
};

beforeEach(() => {
  vi.resetAllMocks();
  b.teamPresets.mockResolvedValue({ models: MODELS });
  b.addAgentWith.mockResolvedValue({ team: "shop" });
  b.toolsFind.mockResolvedValue({ items: [], notices: [] });
  b.toolsSuggest.mockResolvedValue([]);
  b.teamBand.mockResolvedValue({});
  b.teamMap.mockResolvedValue({ nodes: [] });
  forgetBand();
  localStorage.clear();
});

test("the name defaults to the next free one, and follows the kind until edited", async () => {
  expect(nextName("builder", ["builder-1"])).toBe("builder-2");
  expect(nextName("reviewer", [])).toBe("reviewer");
  expect(nextName("reviewer", ["reviewer"])).toBe("reviewer-1");
  await open();
  expect(shownName()).toBe("builder-4");
  role("Reviewer");
  expect(shownName()).toBe("reviewer");
  const name = editName();
  expect(name.value).toBe("reviewer");
  expect(document.activeElement).toBe(name);
  fireEvent.change(name, { target: { value: "mine" } });
  fireEvent.keyDown(name, { key: "Enter" });
  expect(screen.queryByRole("textbox", { name: "Name" })).toBeNull();
  expect(document.activeElement).toBe(screen.getByRole("button", { name: "Change the name" }));
  role("Tester");
  expect(shownName()).toBe("mine");
});

test("Escape closes the name's field, not the panel; so does leaving it", async () => {
  const close = await open();
  fireEvent.keyDown(editName(), { key: "Escape" });
  expect(screen.queryByRole("textbox", { name: "Name" })).toBeNull();
  expect(close).not.toHaveBeenCalled();
  fireEvent.blur(editName());
  expect(screen.queryByRole("textbox", { name: "Name" })).toBeNull();
});

test("the arrow keys, Home and End move between the four roles", async () => {
  await open();
  const chosen = () => screen.getByRole("radio", { checked: true });
  expect(screen.getAllByRole("radio").map((r) => r.textContent)).toEqual(["Builder", "Reviewer", "Tester", "Planner"]);
  expect(screen.getAllByRole("radio").map((r) => r.tabIndex)).toEqual([0, -1, -1, -1]);
  fireEvent.keyDown(chosen(), { key: "ArrowRight" });
  expect(chosen()).toHaveTextContent("Reviewer");
  expect(document.activeElement).toBe(chosen());
  fireEvent.keyDown(chosen(), { key: "End" });
  expect(chosen()).toHaveTextContent("Planner");
  fireEvent.keyDown(chosen(), { key: "ArrowDown" });
  expect(chosen()).toHaveTextContent("Builder");
  fireEvent.keyDown(chosen(), { key: "ArrowLeft" });
  expect(chosen()).toHaveTextContent("Planner");
  fireEvent.keyDown(chosen(), { key: "Home" });
  expect(chosen()).toHaveTextContent("Builder");
  screen.getByText("Planner: splits the work and hands it out. Never edits");
});

test("installed agents can be chosen; the others offer Install…", async () => {
  await open({ claude: true, codex: false });
  fireEvent.click(screen.getByRole("button", { name: "Agent: Claude Code" }));
  expect(screen.getByRole("menuitemradio", { name: /Claude Code/ }).getAttribute("aria-checked")).toBe("true");
  expect(screen.queryByRole("menuitemradio", { name: /Codex/ })).toBeNull();
  expect(screen.getByText("Not on this Mac yet")).toBeInTheDocument();
  for (const name of ["Codex", "Gemini CLI", "OpenCode", "Grok Build"])
    expect(screen.getByRole("menuitem", { name: new RegExp(`${name}.*Install…`) })).toBeInTheDocument();
});

test("a coding agent Assieme can't watch says so under its field", async () => {
  await open({ claude: true, gemini: true });
  expect(screen.queryByText(/can’t tell when/)).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Agent: Claude Code" }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: /Gemini CLI/ }));
  screen.getByText("Assieme can’t tell when Gemini CLI is stuck.");
});

test("a container agent says what it sees, and Add waits for the container", async () => {
  b.containerStatus.mockResolvedValue({ tool: "docker", running: false, image_ready: false });
  await open({ claude: true, codex: true, gemini: true });
  fireEvent.click(screen.getByRole("button", { name: "Agent: Claude Code" }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: /Gemini CLI/ }));
  fireEvent.click(screen.getByRole("switch", { name: "Run in a container" }));
  await act(async () => {});
  expect(screen.getByText("Docker isn’t running.")).toBeInTheDocument();
  screen.getByText("Available when the container is ready");
  unavailable(addKey());
  fireEvent.click(addKey());
  expect(b.addAgentWith).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("switch", { name: "Let it use my Gemini sign-in" }));
  expect(screen.getByText("On: it can read your Gemini sign-in file, read-only, and no other file of yours.")).toBeInTheDocument();
});

test("Grok Build keeps its sign-in in the Keychain, so sharing isn't offered; no Docker says so", async () => {
  b.containerStatus.mockResolvedValue({ tool: null, running: false, image_ready: false });
  await open({ claude: true, cursor: true });
  fireEvent.click(screen.getByRole("button", { name: "Agent: Claude Code" }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: /Grok Build/ }));
  fireEvent.click(screen.getByRole("switch", { name: "Run in a container" }));
  await act(async () => {});
  expect(screen.queryByRole("switch", { name: /sign-in/ })).toBeNull();
  screen.getByText("Needs Docker Desktop, about 1.5 GB.");
  screen.getByRole("button", { name: "Install…" });
  fireEvent.click(screen.getByRole("switch", { name: "Run in a container" })); // off again: what that means, and Add works
  screen.getByText("Off: it can read other files on this Mac.");
  screen.getByText("Add agent: your choices stay for the next one");
  expect(addKey()).not.toHaveAttribute("aria-disabled");
});

test("Claude Code in a container is never offered a shared sign-in", async () => {
  b.containerStatus.mockResolvedValue({ tool: "docker", running: true, image_ready: true });
  await open();
  fireEvent.click(screen.getByRole("switch", { name: "Run in a container" }));
  await act(async () => {});
  expect(screen.getByText("On: it can read only its copy.")).toBeInTheDocument();
  expect(screen.queryByRole("switch", { name: /sign-in/ })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Add agent" }));
  await act(async () => {});
  expect(b.addAgentWith).toHaveBeenCalledWith("shop", expect.objectContaining({ agent: "claude", container: true, share_signin: false }), null, null);
});

test("reports-to lists this team, and Add sends the choices then closes", async () => {
  const close = await open();
  fireEvent.click(screen.getByRole("button", { name: "Reports to planner" }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: "builder-2" }));
  chooseSetting("Model", "Opus");
  chooseSetting("Thinking effort", "High");
  fireEvent.change(screen.getByLabelText("First task"), { target: { value: " Add retry metrics " } });
  fireEvent.click(screen.getByRole("button", { name: "Add agent" }));
  await act(async () => {});
  expect(b.addAgentWith).toHaveBeenCalledWith("shop", { name: "builder-4", agent: "claude", kind: "builder", parent: "builder-2", model: "opus", effort: "high",
    level: "safe", container: false, share_signin: false }, "Add retry metrics", null);
  expect(close).toHaveBeenCalled();
});

test("switching CLI clears a model only the other one has", async () => {
  await open();
  chooseSetting("Model", "Opus");
  expect(screen.getByRole("button", { name: "Agent: Claude Code" }).textContent).toContain("Claude Code, Opus");
  fireEvent.click(screen.getByRole("button", { name: "Agent: Claude Code" }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: /Codex/ }));
  expect(screen.getByRole("button", { name: "Agent: Codex" }).textContent).toContain("Codex");
  expect(screen.getByRole("button", { name: "Agent: Codex" }).textContent).not.toContain("Opus");
});

test("a bad name shows the brain's message and stays open", async () => {
  b.addAgentWith.mockRejectedValue(new Error("Names use lower-case letters."));
  const close = await open();
  fireEvent.click(screen.getByRole("button", { name: "Add agent" }));
  await act(async () => {});
  expect(screen.getByText("Names use lower-case letters.")).toBeInTheDocument();
  expect(close).not.toHaveBeenCalled();
});

test("two quick clicks add one agent", async () => {
  await open();
  const add = screen.getByRole("button", { name: "Add agent" });
  fireEvent.click(add);
  fireEvent.click(add);
  await act(async () => {});
  expect(b.addAgentWith).toHaveBeenCalledTimes(1);
});

test("after an agent is added, every face of the team asks for its instrument again", async () => { // step 31, final review
  const heard = vi.fn();
  window.addEventListener("assieme-band", heard);
  await open();
  fireEvent.click(screen.getByRole("button", { name: "Add agent" }));
  await act(async () => {});
  expect(b.addAgentWith).toHaveBeenCalled();
  expect(heard).toHaveBeenCalled();
  window.removeEventListener("assieme-band", heard);
});

test("a reviewer starts read-only, its tools are sent, and a service without the action says so plainly", async () => {
  b.teamPresets.mockResolvedValue({ models: MODELS, kinds: { reviewer: { brief: "", job: "Reads the changes.", checkout: "read-only" } } });
  b.toolsFind.mockResolvedValue({ items: [{ id: "s1", type: "skill", name: "S1", description: "", locked: false, why: "" },
    { id: "s2", type: "skill", name: "S2", description: "", locked: false, why: "" }], notices: [] });
  b.toolsSuggest.mockResolvedValue(["s2"]);
  b.addAgentWith.mockRejectedValue(new Error("This action isn't available yet. Update Assieme to use it."));
  await open();
  role("Reviewer");
  await act(async () => {});
  expect(screen.getByRole("button", { name: "Permissions Read only" })).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Tools 1 tool" })).toBeInTheDocument();
  screen.getByText("1 tool: S1");
  fireEvent.click(screen.getByRole("button", { name: "Add agent" }));
  await act(async () => {});
  expect(b.addAgentWith).toHaveBeenCalledWith("shop", expect.objectContaining({ kind: "reviewer", level: "read-only" }), null, { tools_off: ["s2"], tools_new: true });
  screen.getByText("This action isn't available yet. Update Assieme to use it.");
});

test("the suggested name skips the team's stopped agents too, not only the running ones", async () => { // bugs 8 and 18
  b.teamBand.mockResolvedValue({ "builder-4": { musician: "violin", palette: 0, chosen_for: null } });
  await open(); // running: planner, builder-1 to 3; builder-4 is saved in the team and stopped
  await act(async () => {});
  expect(shownName()).toBe("builder-5");
});

test("the next Add agent in this team offers the last coding agent, model, thinking and Reports to", async () => { // bug 9
  await open();
  chooseSetting("Model", "Opus");
  chooseSetting("Thinking effort", "High");
  fireEvent.click(screen.getByRole("button", { name: "Reports to planner" }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: /^Nobody/ }));
  fireEvent.click(screen.getByRole("button", { name: "Add agent" }));
  await act(async () => {});
  cleanup();
  await open();
  expect(screen.getByRole("button", { name: "Agent: Claude Code" }).textContent).toContain("Claude Code, Opus, High");
  expect(screen.getByRole("button", { name: "Reports to Nobody" })).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Add agent" }));
  await act(async () => {});
  expect(b.addAgentWith).toHaveBeenLastCalledWith("shop", expect.objectContaining({ model: "opus", effort: "high", parent: null }), null, null);
});

const more = (n: number) => { for (let i = 1; i < n; i++) fireEvent.click(screen.getByRole("button", { name: "One more" })); };
const added = () => b.addAgentWith.mock.calls.map((c) => c[1].name);

test("a count adds several with the same choices, named in turn", async () => { // suggestion §3
  const close = await open();
  expect((screen.getByRole("button", { name: "One fewer" }) as HTMLButtonElement)).toBeDisabled();
  expect(screen.getByRole("status").textContent).toBe("1 agent");
  more(5);
  screen.getByRole("dialog", { name: "Add agents" });
  expect(screen.getByRole("status").textContent).toBe("5 agents");
  expect(screen.queryByRole("button", { name: "Change the name" })).toBeNull();
  expect(shownName()).toBe("builder-4 to builder-8");
  expect(document.body.textContent).toContain("Join shop");
  expect(screen.getByRole("button", { name: "Report to planner" })).toBeInTheDocument();
  expect(screen.getByLabelText("First task")).toHaveAttribute("placeholder", "Optional. Each of the 5 starts on it. Without one, planner hands out work.");
  fireEvent.change(screen.getByLabelText("First task"), { target: { value: "Add retry metrics" } });
  const add = screen.getByRole("button", { name: "Add 5 agents" });
  fireEvent.click(add);
  fireEvent.click(add);
  await act(async () => {});
  expect(added()).toEqual(["builder-4", "builder-5", "builder-6", "builder-7", "builder-8"]);
  for (const [, role, task] of b.addAgentWith.mock.calls) {
    expect(role).toMatchObject({ agent: "claude", kind: "builder", parent: "planner", level: "safe" });
    expect(task).toBe("Add retry metrics");
  }
  expect(close).toHaveBeenCalledTimes(1);
});

test("an added agent whose task isn't on the board says so, and stays added", async () => {
  const note = "builder-4 has been added, but its task isn't on the board: This board is full. Remove some finished cards first.";
  b.addAgentWith.mockResolvedValue({ team: "shop", note });
  const close = await open();
  fireEvent.click(screen.getByRole("button", { name: "Add agent" }));
  await act(async () => {});
  expect(screen.getByRole("alert").textContent).toBe(note);
  expect(close).not.toHaveBeenCalled();
  expect(shownName()).toBe("builder-5"); // builder-4 is taken now
});

test("when one of several can't be added, the rest start, the sheet says which, and Add tries only that one", async () => {
  b.addAgentWith.mockImplementation((_team: string, role: { name: string }) =>
    role.name === "builder-6" ? Promise.reject(new Error("No room for its copy.")) : Promise.resolve({ team: "shop" }));
  const close = await open();
  more(5);
  fireEvent.click(screen.getByRole("button", { name: "Add 5 agents" }));
  await act(async () => {});
  expect(added()).toHaveLength(5);
  expect(close).not.toHaveBeenCalled();
  expect(screen.getByRole("alert").textContent?.trim()).toBe("builder-6 wasn’t added: No room for its copy. The other 4 are starting.");
  expect(shownName()).toBe("builder-6");
  b.addAgentWith.mockReset();
  b.addAgentWith.mockResolvedValue({ team: "shop" });
  fireEvent.click(screen.getByRole("button", { name: "Add agent" }));
  await act(async () => {});
  expect(added()).toEqual(["builder-6"]);
  expect(close).toHaveBeenCalled();
});

test("Antigravity can't run in a container: no switch, and switching to it turns the container off", async () => {
  b.setupStatus.mockResolvedValue({ git: true, agents: { antigravity: { installed: true, signed_in: true, connected: true } } });
  await open({ claude: true, antigravity: true });
  fireEvent.click(screen.getByRole("switch", { name: "Run in a container" }));
  fireEvent.click(screen.getByRole("button", { name: "Agent: Claude Code" }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: /Antigravity/ }));
  await act(async () => {});
  expect(screen.queryByRole("switch", { name: "Run in a container" })).toBeNull();
  expect(screen.getByText("Antigravity can’t run in a container. It can read other files on this Mac.")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Add agent" }));
  await act(async () => {});
  expect(b.addAgentWith).toHaveBeenCalledWith("shop", expect.objectContaining({ agent: "antigravity", container: false }), null, null);
});

const NOTE = "It has no branch, so its edits couldn’t be reviewed or merged. Add a builder to make changes.";
const choose = async (menu: RegExp, option: RegExp) => {
  fireEvent.click(screen.getByRole("button", { name: menu }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: option }));
  await act(async () => {});
};
/** The levels the permissions menu offers, and what else it says. */
const offered = () => {
  fireEvent.click(screen.getByRole("button", { name: /^Permissions / }));
  const menu = screen.getByRole("menu");
  const got = { levels: within(menu).getAllByRole("menuitemradio").map((i) => i.textContent), text: menu.textContent };
  fireEvent.keyDown(menu, { key: "Escape" });
  return got;
};
const FOUR = ["Read only", "Safe", "Trusted", "Full control"];
/** The level the next Add asks for. */
const sent = async () => {
  fireEvent.click(addKey());
  await act(async () => {});
  return b.addAgentWith.mock.calls[b.addAgentWith.mock.calls.length - 1][1].level;
};

test.each(["Planner", "Reviewer"])("a %s has no branch: only Read only, and why", async (kind) => {
  await open();
  role(kind);
  await act(async () => {});
  const menu = offered();
  expect(menu.levels).toEqual(["Read only"]);
  expect(menu.text).toContain(NOTE);
  expect(await sent()).toBe("read-only");
});

test.each(["Builder", "Tester"])("a %s keeps all four levels", async (kind) => {
  await open();
  role(kind);
  await act(async () => {});
  expect(offered().levels).toEqual(FOUR);
  expect(offered().text).not.toContain(NOTE);
  screen.getByText("Safe: edits its copy and runs tests. Blocks common installs and network use");
  await choose(/^Permissions /, /^Read only/);
  screen.getByText("Read only: reads files and runs read-only commands. Can’t edit files."); // what the field says on pointing
  expect(await sent()).toBe("read-only");
});

test("a builder at Trusted turned reviewer is left neither Trusted nor Safe", async () => {
  b.teamPresets.mockResolvedValue({ models: MODELS, kinds: { reviewer: { brief: "", job: "", checkout: "read-only" } } });
  await open();
  await choose(/^Permissions /, /^Trusted/);
  role("Reviewer");
  await act(async () => {});
  expect(screen.getByRole("button", { name: /^Permissions / })).toHaveTextContent("Read only");
  expect(offered().levels).toEqual(["Read only"]);
  role("Builder");
  await act(async () => {});
  expect(offered().levels).toEqual(FOUR);
  role("Reviewer");
  await act(async () => {});
  expect(await sent()).toBe("read-only");
});

test("closing says which agents were added, so what opened it can choose them", async () => {
  const close = await open();
  fireEvent.click(screen.getByRole("button", { name: "Close" }));
  expect(close).toHaveBeenLastCalledWith([]);
  fireEvent.click(screen.getByRole("button", { name: "One more" }));
  b.addAgentWith.mockResolvedValueOnce({ team: "shop" }).mockRejectedValueOnce(new Error("No room."));
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Add 2 agents" })); });
  fireEvent.click(screen.getByRole("button", { name: "Close" }));
  expect(close).toHaveBeenLastCalledWith(["builder-4"]);
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Add agent" })); });
  expect(close).toHaveBeenLastCalledWith(["builder-4", "builder-5"]);
});

test("Reports to lists the team as it stands: the lead first, the others under it, then Nobody", async () => {
  b.teamMap.mockResolvedValue({ nodes: [
    { role: "builder-1", parent: "planner" }, { role: "builder-2", parent: "planner" }, { role: "builder-3", parent: "builder-2" }, { role: "planner", parent: null },
  ] });
  render(<AddAgent team="shop" roles={["builder-1", "builder-2", "builder-3", "planner"]} clis={{ claude: true }} onClose={() => {}} />);
  await act(async () => {});
  expect(b.teamMap).toHaveBeenCalledWith("shop");
  fireEvent.click(screen.getByRole("button", { name: "Reports to builder-1" })); // the first choice is the first of the team, as before
  const rows = within(screen.getByRole("menu")).getAllByRole("menuitemradio");
  expect(rows.map((r) => r.textContent)).toEqual(["planner leads the team", "builder-1", "builder-2", "builder-3", "Nobody Only you give it work"]);
  expect(rows.map((r) => r.classList.contains("indent"))).toEqual([false, true, true, true, false]);
});
