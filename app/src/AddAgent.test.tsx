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
  forgetBand();
  localStorage.clear();
});

test("the name defaults to the next free one, and follows the kind until edited", async () => {
  expect(nextName("builder", ["builder-1"])).toBe("builder-2");
  expect(nextName("reviewer", [])).toBe("reviewer");
  expect(nextName("reviewer", ["reviewer"])).toBe("reviewer-1");
  await open();
  const name = screen.getByLabelText("Name") as HTMLInputElement;
  expect(name.value).toBe("builder-4");
  fireEvent.click(screen.getByRole("button", { name: "Role Builder" }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: "Reviewer" }));
  expect(name.value).toBe("reviewer");
  fireEvent.change(name, { target: { value: "mine" } });
  fireEvent.click(screen.getByRole("button", { name: "Role Reviewer" }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: "Tester" }));
  expect(name.value).toBe("mine");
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
  expect(screen.getByText("Docker is on this Mac but not running.")).toBeInTheDocument();
  screen.getByText("Docker not running: Add agent is unavailable");
  expect((screen.getByRole("button", { name: "Add agent" }) as HTMLButtonElement)).toBeDisabled();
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
  const line = screen.getByText(/^Containers need Docker Desktop/);
  expect(line.textContent).toBe("Containers need Docker Desktop, and it isn’t installed on this Mac. Turn off the container · Install Docker Desktop…");
  screen.getByText("Your choices stay for the next Add agent in this team.");
});

test("Claude Code in a container is never offered a shared sign-in", async () => {
  b.containerStatus.mockResolvedValue({ tool: "docker", running: true, image_ready: true });
  await open();
  fireEvent.click(screen.getByRole("switch", { name: "Run in a container" }));
  await act(async () => {});
  expect(screen.getByText("Uses Docker, already on this Mac. Takes a little longer to start.")).toBeInTheDocument();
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
  fireEvent.click(screen.getByRole("button", { name: "Role Builder" }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: "Reviewer" }));
  await act(async () => {});
  expect(screen.getByRole("button", { name: "Permissions Read-only" })).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Tools" }).textContent).toContain("1 tool");
  fireEvent.click(screen.getByRole("button", { name: "Add agent" }));
  await act(async () => {});
  expect(b.addAgentWith).toHaveBeenCalledWith("shop", expect.objectContaining({ kind: "reviewer", level: "read-only" }), null, { tools_off: ["s2"], tools_new: true });
  screen.getByText("This action isn't available yet. Update Assieme to use it.");
});

test("the suggested name skips the team's stopped agents too, not only the running ones", async () => { // bugs 8 and 18
  b.teamBand.mockResolvedValue({ "builder-4": { musician: "violin", palette: 0, chosen_for: null } });
  await open(); // running: planner, builder-1 to 3; builder-4 is saved in the team and stopped
  await act(async () => {});
  expect((screen.getByLabelText("Name") as HTMLInputElement).value).toBe("builder-5");
});

test("the next Add agent in this team offers the last coding agent, model, thinking and Reports to", async () => { // bug 9
  await open();
  chooseSetting("Model", "Opus");
  chooseSetting("Thinking effort", "High");
  fireEvent.click(screen.getByRole("button", { name: "Reports to planner" }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: "Nobody" }));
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
  more(5);
  screen.getByText("Add agents");
  expect(screen.queryByLabelText("Name")).toBeNull();
  for (const line of ["Each joins shop in its own copy, with the instructions for its role.", "Named builder-4 to builder-8", "Each of the 5 starts on it. Or planner hands work out."])
    expect(document.body.textContent).toContain(line);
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
  expect((screen.getByLabelText("Name") as HTMLInputElement).value).toBe("builder-5"); // builder-4 is taken now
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
  expect((screen.getByLabelText("Name") as HTMLInputElement).value).toBe("builder-6");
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
  expect(screen.getByText("Antigravity can’t run in a container. It works in its own copy and can read other files on this Mac.")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Add agent" }));
  await act(async () => {});
  expect(b.addAgentWith).toHaveBeenCalledWith("shop", expect.objectContaining({ agent: "antigravity", container: false }), null, null);
});

const NOTE = "It has no branch, so its edits couldn’t be reviewed or merged. Add a builder to make changes.";
const chooseIn = async (menu: RegExp, option: string) => {
  fireEvent.click(screen.getByRole("button", { name: menu }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: option }));
  await act(async () => {});
};
const offered = () => {
  fireEvent.click(screen.getByRole("button", { name: /^Permissions / }));
  const got = screen.getAllByRole("menuitemradio").map((i) => i.textContent);
  fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
  return got;
};
/** The level the next Add asks for. */
const sent = async () => {
  fireEvent.click(screen.getByRole("button", { name: "Add agent" }));
  await act(async () => {});
  return b.addAgentWith.mock.calls[b.addAgentWith.mock.calls.length - 1][1].level;
};

test.each(["Planner", "Reviewer"])("a %s has no branch: only Read only, and why", async (kind) => {
  await open();
  await chooseIn(/^Role /, kind);
  expect(offered()).toEqual(["Read-only"]);
  screen.getByText(NOTE);
  expect(screen.queryByText("Reads and runs tests; never edits.")).toBeNull(); // the note says it
  expect(await sent()).toBe("read-only");
});

test.each(["Builder", "Tester"])("a %s keeps all four levels", async (kind) => {
  await open();
  await chooseIn(/^Role /, kind);
  expect(offered()).toEqual(["Safe", "Read-only", "Trusted", "Full control"]);
  expect(screen.queryByText(NOTE)).toBeNull();
  await chooseIn(/^Permissions /, "Read-only");
  screen.getByText("Reads and runs tests; never edits."); // with a branch, Read only is a choice and says what it does
  expect(screen.queryByText(NOTE)).toBeNull();
  expect(await sent()).toBe("read-only");
});

test("a builder at Trusted turned reviewer is left neither Trusted nor Safe", async () => {
  b.teamPresets.mockResolvedValue({ models: MODELS, kinds: { reviewer: { brief: "", job: "", checkout: "read-only" } } });
  await open();
  await chooseIn(/^Permissions /, "Trusted");
  await chooseIn(/^Role /, "Reviewer");
  expect(screen.getByRole("button", { name: /^Permissions / })).toHaveTextContent("Read-only");
  expect(offered()).toEqual(["Read-only"]);
  await chooseIn(/^Role /, "Builder");
  expect(offered()).toEqual(["Safe", "Read-only", "Trusted", "Full control"]);
  await chooseIn(/^Role /, "Reviewer");
  expect(await sent()).toBe("read-only");
});

test("closing says which agents were added, so what opened it can choose them", async () => {
  const close = await open();
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect(close).toHaveBeenLastCalledWith([]);
  fireEvent.click(screen.getByRole("button", { name: "One more" }));
  b.addAgentWith.mockResolvedValueOnce({ team: "shop" }).mockRejectedValueOnce(new Error("No room."));
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Add 2 agents" })); });
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect(close).toHaveBeenLastCalledWith(["builder-4"]);
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Add agent" })); });
  expect(close).toHaveBeenLastCalledWith(["builder-4", "builder-5"]);
});
