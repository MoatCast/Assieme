import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import type { AgentDetail as Detail } from "./bridge";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import AgentDetail, { leaveDetails } from "./AgentDetail";
import { forgetBand } from "./band";

const D = (over: Partial<Detail> = {}): Detail => ({
  role: "planner", cli: "claude", job: "splits the retry work and hands it out", state: "working", since_s: 40, detail: "", fix: null,
  reachable: true, command: null, memory: null, recent: [], wakers: [], empty_wakes: 0, brief: "Split the retry work into parts.",
  level: "read-only", rules: [], model: "opus", effort: "high", project: "/p/checkout-service", pending: null, ...over,
});
/** An agent brought in from outside: no saved team, so no saved settings. */
const outside = (over: Partial<Detail> = {}): Detail => {
  const { brief: _b, level: _l, rules: _r, model: _m, effort: _e, project: _p, pending: _w, ...d } = D(over);
  return d;
};

const items = ["skill:gsap-core", "skill:gsap-timeline", "server:context7"].map((id) => ({
  id, type: id.split(":")[0] as "skill" | "server", name: id.split(":")[1], description: "", locked: false, why: "" }));

beforeEach(() => {
  vi.resetAllMocks();
  localStorage.clear();
  forgetBand();
  b.teamBand.mockResolvedValue({ planner: { musician: "piano", palette: 0 }, "builder-1": { musician: "cello", palette: 0 } });
  b.agentTools.mockResolvedValue({ items, notices: [], value: { tools_off: [], tools_new: true }, suggested: [], role_kind: "planner", agent: "claude" });
  b.teamPresets.mockResolvedValue({
    models: { claude: { models: [{ id: "opus", label: "Opus", efforts: ["high"] }], efforts: ["high"] },
      codex: { models: [{ id: "gpt", label: "GPT", efforts: [] }], efforts: [] } },
    permissions: { levels: [{ id: "read-only", title: "Read only", about: "", allowed: [], blocked: [] },
      { id: "safe", title: "Safe", about: "", allowed: [], blocked: [] }], items: {} },
  });
  b.setupStatus.mockResolvedValue({ git: true, agents: { claude: { installed: true, signed_in: true }, codex: { installed: true, signed_in: true } } });
  b.teamMap.mockResolvedValue({ nodes: [] });
  b.agentSetRole.mockResolvedValue({ ok: true, id: "x", when: "next_task", new_conversation: false });
});

const flush = () => act(async () => {});
const open = async (d: Detail, pollMs = 100000) => {
  b.agentDetail.mockResolvedValue(d);
  const calls = { close: vi.fn(), changed: vi.fn() };
  render(<AgentDetail team="shop" role="planner" pollMs={pollMs} onClose={calls.close} onChanged={calls.changed} />);
  await flush();
  await flush();
  return calls;
};
const click = async (name: string | RegExp, role = "button") => {
  fireEvent.click(screen.getByRole(role, { name }));
  await flush();
};
/** Opens the instructions and writes the agent's part of the task. */
const write = async (value: string) => {
  await click("Edit the instructions");
  await click("Split the retry work into parts.");
  fireEvent.change(screen.getByLabelText("Its part of the task"), { target: { value } });
};
/** Choose from one of the panel's menus. */
const choose = async (menu: RegExp, option: string | RegExp, item = "menuitemradio") => {
  await click(menu);
  await click(option, item);
};
const row = (name: string) => screen.getByText(name, { selector: ".ad-lead > span" }).closest<HTMLElement>(".ad-row")!;
const openStrip = () => click(/^Instrument /);
const writes = () => [b.agentSetRole, b.agentRestart];

test("Save sends what changed, once", async () => {
  const calls = await open(D());
  await choose(/^Permissions /, /^Safe/);
  await openStrip();
  await click("Violin", "menuitemradio");
  const save = screen.getByRole("button", { name: "Save" });
  fireEvent.click(save);
  fireEvent.click(save);
  await flush();
  expect(b.agentSetRole).toHaveBeenCalledTimes(1);
  expect(b.agentSetRole).toHaveBeenCalledWith("shop", "planner", { level: "safe", musician: "violin" });
  expect(calls.changed).toHaveBeenCalled();
  expect(calls.close).toHaveBeenCalled();
});

const question = () => screen.queryByRole("dialog", { name: "Discard your changes to planner?" });
const panel = () => screen.getByRole("dialog", { name: "planner" });
const escape = async (on: HTMLElement, repeat = false) => {
  fireEvent.keyDown(on, { key: "Escape", repeat });
  await flush();
};

test("Cancel, × and Escape each ask before dropping a change, and Discard sends none", async () => {
  const calls = await open(D());
  await choose(/^Permissions /, /^Safe/);
  for (const way of [() => click("Cancel"), () => click("Close"), () => escape(panel())]) {
    await way();
    expect(question()).not.toBeNull();
    expect(screen.getByRole("button", { name: "Keep editing" })).toHaveFocus();
    await click("Keep editing");
    expect(question()).toBeNull();
  }
  await click("Cancel");
  await escape(question()!); // Escape keeps editing, and stays in the question
  expect(question()).toBeNull();
  expect(calls.close).not.toHaveBeenCalled();
  expect(screen.getByRole("button", { name: /^Permissions / })).toHaveTextContent("Safe");
  await click("Cancel");
  await click("Discard");
  expect(calls.close).toHaveBeenCalledTimes(1);
  for (const write of writes()) expect(write).not.toHaveBeenCalled();
});

test("with no change, or one put back, leaving doesn’t ask", async () => {
  const calls = await open(D());
  await choose(/^Permissions /, /^Safe/);
  await choose(/^Permissions /, /^Read only/);
  await click("Close");
  await escape(panel());
  expect(question()).toBeNull();
  expect(calls.close).toHaveBeenCalledTimes(2);
});

test("a held Escape doesn’t open and close the question in turn", async () => {
  await open(D());
  await choose(/^Permissions /, /^Safe/);
  await escape(panel());
  await escape(question()!, true);
  expect(question()).not.toBeNull();
  await escape(question()!);
  await escape(panel(), true);
  expect(question()).toBeNull();
});

test("the question names what changed", async () => {
  await two();
  await open(D());
  const asks = async (line: string) => {
    await click("Cancel");
    expect(question()).toHaveTextContent(line);
    await click("Keep editing");
  };
  await pickModel("Sonnet");
  await asks("You changed its model and haven’t saved it.");
  await openStrip();
  await click("Violin", "menuitemradio");
  await asks("You changed its model and instrument and haven’t saved them.");
  await choose(/^Permissions /, /^Safe/);
  await asks("You changed its permissions, model and instrument and haven’t saved them.");
});

test("one plural name is “them”, and another coding agent stands for its model", async () => {
  await open(D());
  await choose(/^Permissions /, /^Safe/);
  await click("Cancel");
  expect(question()).toHaveTextContent("You changed its permissions and haven’t saved them.");
  await click("Keep editing");
  await choose(/^Permissions /, /^Read only/);
  await click("Agent: Claude Code");
  await click(/^Codex/, "menuitemradio");
  await click("Cancel");
  expect(question()).toHaveTextContent("You changed its coding agent and haven’t saved it.");
});

/** The rows by name, from the top. */
const rows = () => [...document.querySelectorAll(".ad-lead > span:first-child")].map((n) => n.firstChild!.textContent!.trim());
/** What a row says at the right. */
const at = (name: string) => row(name).querySelector(".ad-lead")!.lastElementChild!.textContent;
const key = (name: string) => screen.queryByRole("button", { name });

test("the footer comes with the first change, and goes when the choice is put back", async () => {
  await open(D());
  expect([key("Save"), key("Cancel"), document.querySelector(".ui-side-foot")]).toEqual([null, null, null]);
  await choose(/^Permissions /, /^Safe/);
  expect(screen.getByText(/^Changes reach/)).toHaveTextContent("Changes reach planner at its next task, never mid-work.");
  expect([key("Save"), key("Cancel")]).not.toContain(null);
  await choose(/^Permissions /, /^Read only/);
  expect(document.querySelector(".ui-side-foot")).toBeNull();
  expect(b.agentSetRole).not.toHaveBeenCalled();
});

test("why Improve failed shows also when there is nothing to save", async () => {
  b.improveBrief.mockRejectedValue(new Error("Claude Code isn’t signed in."));
  await open(D());
  await click("Improve with Claude");
  expect(screen.getByRole("alert")).toHaveTextContent("Claude Code isn’t signed in.");
  expect(key("Save")).toBeNull();
});

test("one row for each setting, and then memory and messages", async () => {
  await open(D({ memory: { pct: 88, amber: true }, wakers: [{ role: "reviewer", count: 5 }, { role: "builder-1", count: 1 }], empty_wakes: 1 }));
  expect(screen.getByRole("dialog", { name: "planner" })).toHaveTextContent("Splits the retry work and hands it out");
  expect(screen.getByRole("dialog", { name: "planner" })).not.toHaveTextContent("Claude Code: ");
  expect(rows())
    .toEqual(["Instructions", "Coding agent", "Permissions", "Tools", "Instrument", "Memory", "Messages in the last hour"]);
  expect(row("Instructions")).toHaveTextContent("Split the retry work into parts.");
  expect(screen.getByRole("button", { name: "Permissions Read only" })).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Agent: Claude Code" })).toHaveTextContent("Claude Code, Opus, High");
  expect(screen.getByRole("button", { name: "Tools 3 of 3" })).toBeInTheDocument();
  expect(screen.getByText("88% full")).toBeInTheDocument();
  expect(screen.getByText(/Assieme can have it sum up its conversation so far to make room/)).toBeInTheDocument();
  expect(at("Messages in the last hour")).toBe("6");
  expect(row("Messages in the last hour").querySelector("p")).toHaveTextContent(/^5 from reviewer, 1 from builder-1$/);
  await click("About messages in the last hour");
  expect(screen.getByText(/^Messages that other agents sent to/)).toHaveTextContent("Messages that other agents sent to planner.");
  expect(screen.getByText("One of today’s messages did no work.")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Instrument Piano" })).toBeInTheDocument();
});

test("a memory that isn't nearly full only shows how full it is; without messages it says None", async () => {
  await open(D({ memory: { pct: 40, amber: false } }));
  expect(screen.getByText("40% full")).toBeInTheDocument();
  expect(screen.queryByText(/sum up its conversation/)).toBeNull();
  expect(at("Messages in the last hour")).toBe("None");
  expect(row("Messages in the last hour").querySelector("p")).toBeNull();
  await click("About messages in the last hour");
  expect(screen.getByText(/^Messages that other agents sent to/)).toBeInTheDocument();
  expect(screen.queryByText(/did no work/)).toBeNull();
});

test("a poll while the panel is open keeps the draft", async () => {
  await open(D(), 10);
  await choose(/^Permissions /, /^Safe/);
  b.agentDetail.mockResolvedValue(D({ job: "polled again" }));
  await act(() => new Promise((r) => setTimeout(r, 60)));
  expect(screen.getByRole("dialog")).toHaveTextContent("Polled again");
  expect(screen.getByRole("button", { name: "Permissions Safe" })).toBeInTheDocument();
});

test("another coding agent says before Save that it starts a new conversation, and takes no model or tools along", async () => {
  await open(D());
  await click(/^Tools /);
  await click("gsap-timeline", "menuitemcheckbox");
  await click(/^Tools /);
  await click("Agent: Claude Code");
  await click(/^Codex/, "menuitemradio");
  expect(screen.getByText(/starts a new conversation with Codex/)).toHaveTextContent(
    "planner starts a new conversation with Codex. Its copy and changes stay.");
  expect(screen.queryByText("Tools")).toBeNull();
  await click("Save");
  expect(b.agentSetRole).toHaveBeenCalledWith("shop", "planner", { agent: "codex" });
});

test("a saved change of coding agent that waits shows the new agent, and can be put back", async () => {
  b.agentTools.mockResolvedValue({ items, notices: [], value: { tools_off: [], tools_new: true }, suggested: [], role_kind: "planner", agent: "codex" });
  await open(D({ model: null, effort: null, pending: { restart: true, new_conversation: true } })); // still running Claude Code
  await click("Agent: Codex");
  await click(/^Claude Code/, "menuitemradio");
  await click("Save");
  expect(b.agentSetRole).toHaveBeenCalledWith("shop", "planner", { agent: "claude" });
});

test("Cancel, × and Escape don’t close while Save is on its way, so a refusal is seen", async () => {
  let refuse!: (e: Error) => void;
  b.agentSetRole.mockReturnValue(new Promise((_, no) => { refuse = no; }));
  const calls = await open(D());
  await choose(/^Permissions /, /^Safe/);
  await click("Save");
  await click("Cancel");
  await click("Close");
  fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
  expect(calls.close).not.toHaveBeenCalled();
  await act(async () => refuse(new Error("not installed: codex")));
  expect(screen.getByRole("alert")).toHaveTextContent("not installed: codex");
  await click("Cancel");
  await click("Discard");
  expect(calls.close).toHaveBeenCalled();
});

test("instructions can’t be opened while Improve runs; its text waits for Save and can be undone", async () => {
  let answer!: (v: { brief: string }) => void;
  b.improveBrief.mockReturnValue(new Promise((yes) => { answer = yes; }));
  await open(D());
  await choose(/^Permissions /, /^Safe/); // so that there is a Save
  await click("Improve with Claude");
  expect(screen.getByRole("button", { name: "Edit the instructions" })).toHaveAttribute("aria-disabled", "true");
  await click("Edit the instructions");
  screen.getByRole("button", { name: "Edit the instructions" }); // still here: it did not open
  expect(screen.getByRole("button", { name: "Save" })).toBeDisabled();
  await act(async () => answer({ brief: "Split it by file." }));
  expect(screen.getByRole("button", { name: "Save" })).toBeEnabled();
  await choose(/^Permissions /, /^Read only/);
  screen.getByText("Split it by file.");
  await click("Undo");
  screen.getByText("Split the retry work into parts.");
  expect(await asked()).toBeNull();
});

test("the recommended level comes from the saved one, not the one just picked", async () => {
  await open(D({ level: "safe" }));
  await choose(/^Permissions /, /^Read only/);
  await choose(/^Permissions /, "Your own rules…", "menuitem");
  expect(screen.getByRole("radio", { name: /recommended/ })).toHaveAccessibleName(/^Safe/);
});

test("tools: what is turned off waits for Save", async () => {
  await open(D());
  await click(/^Tools /);
  await click("gsap-timeline", "menuitemcheckbox");
  await click(/^Tools /);
  const tools = screen.getByRole("button", { name: "Tools 2 of 3" });
  act(() => tools.focus());
  await act(() => new Promise((r) => setTimeout(r, 400)));
  expect(screen.getByText(/^You turned off/)).toHaveTextContent("You turned off gsap-timeline.");
  for (const write of writes()) expect(write).not.toHaveBeenCalled();
  await click("Save");
  expect(b.agentSetRole).toHaveBeenCalledWith("shop", "planner", { tools_off: ["skill:gsap-timeline"] });
});

test("tools the brain can't choose show why", async () => {
  b.agentTools.mockResolvedValue({ items: [], notices: ["Antigravity can't be given its own set of skills and servers yet: it gets everything installed."],
    value: { tools_off: [], tools_new: true }, suggested: [], role_kind: null, agent: "antigravity" });
  await open(D({ cli: "antigravity", model: null, effort: null }));
  expect(screen.getByText(/Antigravity can't be given its own set/)).toBeInTheDocument();
});

test("instructions: Done keeps them for Save", async () => {
  await open(D());
  await click("Edit the instructions");
  expect(screen.getByRole("dialog", { name: "Instructions for planner" })).toBeInTheDocument();
  await click("Split the retry work into parts.");
  fireEvent.change(screen.getByLabelText("Its part of the task"), { target: { value: "Read the brief first." } });
  await click("Done");
  expect(screen.getByText("Read the brief first.")).toBeInTheDocument();
  expect(b.agentSetRole).not.toHaveBeenCalled();
  await click("Save");
  expect(b.agentSetRole).toHaveBeenCalledWith("shop", "planner", { brief: "Read the brief first." });
});

test("instructions: Escape closes only their panel, and an empty text goes back to what it was", async () => {
  const calls = await open(D());
  await write(" ");
  expect(screen.getByText("Every agent needs instructions.")).toBeInTheDocument();
  fireEvent.keyDown(screen.getByLabelText("Its part of the task"), { key: "Escape" }); // leaves the text
  await flush();
  fireEvent.keyDown(screen.getByRole("dialog", { name: "Instructions for planner" }), { key: "Escape" });
  await flush();
  expect(screen.queryByRole("dialog", { name: "Instructions for planner" })).toBeNull();
  screen.getByText("Split the retry work into parts.");
  expect(calls.close).not.toHaveBeenCalled();
});

test("instructions: lines on how it works are counted, and one added is saved with the rest", async () => {
  b.rulesLines.mockResolvedValue({ planner: { lines: [{ id: "report-line", text: "Tell the person when done." }], words: [] } });
  await open(D({ lines: { changed: {}, added: ["Write in English."] } }));
  expect(screen.queryByText(/^How it works/)).toBeNull(); // they stand in the instructions
  await click("Edit the instructions");
  await click("Add a line");
  fireEvent.change(screen.getByLabelText("Your line"), { target: { value: "Keep it short." } });
  await click("Done");
  await click("Save");
  expect(b.agentSetRole).toHaveBeenCalledWith("shop", "planner", { lines: { changed: {}, added: ["Write in English.", "Keep it short."] } });
});

test("your own rules are kept for Save with their level", async () => {
  await open(D());
  await choose(/^Permissions /, "Your own rules…", "menuitem");
  const editor = screen.getByRole("dialog", { name: "What planner may do" });
  fireEvent.click(within(editor).getByRole("radio", { name: /^Safe/ }));
  fireEvent.click(within(editor).getByRole("button", { name: "Save" }));
  await flush();
  expect(b.agentSetRole).not.toHaveBeenCalled();
  await click("Save");
  expect(b.agentSetRole).toHaveBeenCalledWith("shop", "planner", { level: "safe" });
});

test("an agent with file limits doesn’t read that it may edit any file", async () => {
  const presets = await b.teamPresets("shop");
  b.teamPresets.mockResolvedValue({ ...presets, permissions: { levels: [{ id: "safe", title: "Safe", about: "", allowed: ["edit_owned"], blocked: [] }],
    items: { edit_owned: { words: "Edit files it owns" } } } });
  await open(D({ level: "safe", owns: ["src/api/**"] }));
  await choose(/^Permissions /, "Your own rules…", "menuitem");
  expect(screen.getByRole("dialog", { name: "What planner may do" }).textContent).toContain("Edit files it owns");
  expect(screen.queryByText("Edit any file in its own copy")).toBeNull();
});

test("a change that waits, and an agent that isn't running, say when it applies", async () => {
  await open(D({ pending: { restart: true, new_conversation: false } }));
  expect(screen.getByText(/^Waiting:/)).toHaveTextContent("Waiting: planner gets your change at its next task.");
  expect([key("Save"), key("Cancel")]).toEqual([null, null]);
});

test("an agent that isn't running takes the change when it next starts", async () => {
  await open(D({ state: "exited" }));
  expect(screen.getByText(/^Changes apply/)).toHaveTextContent("Changes apply when planner next starts.");
  expect([key("Save"), key("Cancel")]).toEqual([null, null]);
});

test("a refusal keeps the panel open with the reason", async () => {
  b.agentSetRole.mockRejectedValue(new Error("not installed: codex. Install it, then change planner."));
  const calls = await open(D());
  await choose(/^Permissions /, /^Safe/);
  await click("Save");
  expect(screen.getByRole("alert")).toHaveTextContent("Install it, then change planner.");
  expect(calls.close).not.toHaveBeenCalled();
  await click("Save");
  expect(b.agentSetRole).toHaveBeenCalledTimes(2);
});

test("an agent without a saved team shows only what happens right now", async () => {
  await open(outside({ memory: { pct: 40, amber: false } }));
  expect(screen.getAllByRole("heading", { level: 3 }).map((h) => h.textContent)).toEqual(["Right now"]);
  expect(rows()).toEqual(["Memory", "Messages in the last hour"]);
  expect(screen.getByRole("dialog")).toHaveTextContent("Claude Code: splits the retry work and hands it out");
  // nothing to change, so no promise that a change will reach it
  expect(screen.queryByRole("button", { name: "Save" })).toBeNull();
  expect(document.querySelector(".ui-side-foot")).toBeNull();
});

test("instruments: each with its name; another agent's shows who plays it and can still be chosen", async () => {
  await open(D());
  await openStrip();
  const group = screen.getByRole("group", { name: "Instrument" });
  const all = within(group).getAllByRole("menuitemradio");
  expect(all).toHaveLength(12);
  expect(all.map((x) => x.querySelector("span:not(.musician)")!.textContent)).toContain("Violin");
  expect(within(group).getByRole("menuitemradio", { name: "Violin" }).querySelector("code")).toBeNull();
  const cello = within(group).getByRole("menuitemradio", { name: "Cello, builder-1 plays it" });
  expect(cello.querySelector("code")!.textContent).toBe("builder-1");
  expect(within(group).getByRole("menuitemradio", { name: "Piano" })).toHaveFocus(); // the one it plays
  fireEvent.keyDown(document.activeElement!, { key: "ArrowRight" });
  expect(within(group).getByRole("menuitemradio", { name: "Score" })).toHaveFocus();
  fireEvent.click(cello);
  expect(screen.queryByRole("group", { name: "Instrument" })).toBeNull();
  await click("Instrument Cello");
  expect(screen.getByRole("menuitemradio", { name: "Cello, builder-1 plays it" })).toHaveAttribute("aria-checked", "true");
  expect(b.agentSetRole).not.toHaveBeenCalled();
});

test("Musicians Off: no instrument choice and no picture", async () => {
  localStorage.setItem("assieme.musicians", "off");
  await open(D({ state: "stuck" }));
  expect(screen.queryByText("Instrument")).toBeNull();
  expect(screen.queryByRole("img", { hidden: true, name: /^planner, / })).toBeNull();
});

const two = async () => {
  const presets = await b.teamPresets("shop");
  b.teamPresets.mockResolvedValue({ ...presets, models: { ...presets.models,
    claude: { models: [{ id: "opus", label: "Opus", efforts: ["high"] }, { id: "sonnet", label: "Sonnet", efforts: ["high"] }], efforts: ["high"] } } });
};
/** A model or a thinking effort, in the coding agent's menu, which stays open: closed again after the choice. */
const inMenu = async (agent: string, group: string, label: string) => {
  await click(`Agent: ${agent}`);
  fireEvent.click(within(screen.getByRole("group", { name: group })).getByRole("menuitemradio", { name: label }));
  await flush();
  await click(`Agent: ${agent}`);
};
const pickModel = (label: string) => inMenu("Claude Code", "Model", label);

test("a model that offers the same thinking effort keeps it", async () => {
  await two();
  await open(D());
  await pickModel("Sonnet");
  await click("Save");
  expect(b.agentSetRole).toHaveBeenCalledWith("shop", "planner", { model: "sonnet" });
});

const NOTE = "It has no branch, so its edits couldn’t be reviewed or merged. Add a builder to make changes.";
const withSheet = async () => {
  const presets = await b.teamPresets("shop");
  b.teamPresets.mockResolvedValue({ ...presets, permissions: { levels: ["read-only", "safe", "trusted"].map((id) => (
    { id, title: id === "read-only" ? "Read only" : id === "safe" ? "Safe" : "Trusted", about: "", allowed: [], blocked: [] })), items: {} } });
};
const permissions = async () => {
  await click(/^Permissions /);
  // a level's own name, without what it can do
  return [...screen.getByRole("menu").querySelectorAll('[role^="menuitem"]')].map((i) => [i.getAttribute("aria-label")?.split(":")[0] ?? i.textContent, i.getAttribute("aria-checked")]);
};

test.each(["read-only", "safe"])("an agent without a branch, saved as %s, is offered Read only and says why", async (level) => {
  await withSheet();
  await open(D({ checkout: "read-only", level }));
  expect(screen.getByRole("button", { name: /^Permissions / })).toHaveTextContent("Read only");
  expect(await permissions()).toEqual([["Read only", "true"], ["Your own rules…", "false"]]);
  screen.getByText("What", { exact: false, selector: ".ui-menu-heading span" });
  screen.getByText(NOTE);
  await click("Your own rules…", "menuitemradio");
  const editor = screen.getByRole("dialog", { name: "What planner may do" });
  expect(within(editor).getAllByRole("radio").map((r) => r.getAttribute("aria-label"))).toEqual(["Read only, recommended: "]);
  expect(within(editor).getByRole("radio")).toBeChecked();
  fireEvent.click(within(editor).getByRole("button", { name: "Save" }));
  await flush();
  await click("Close"); // saving no rule changed nothing
  expect(screen.queryByRole("dialog", { name: /^Discard/ })).toBeNull();
});

test("a builder at Read only keeps all four levels", async () => {
  await withSheet();
  await open(D({ checkout: "branch", level: "read-only" }));
  expect((await permissions()).map(([label]) => label)).toEqual(["Read only", "Safe", "Trusted", "Full control", "Your own rules…"]);
  expect(screen.queryByText(NOTE)).toBeNull();
  await click("Your own rules…", "menuitem");
  const editor = screen.getByRole("dialog", { name: "What planner may do" });
  expect(within(editor).getAllByRole("radio")).toHaveLength(3);
  expect(within(editor).getByRole("radio", { name: /recommended/ })).toHaveAccessibleName(/^Safe/);
});

test("an older brain that sends no checkout keeps today’s menu", async () => {
  await open(D({ level: "safe" }));
  expect((await permissions()).map(([label]) => label)).toEqual(["Read only", "Safe", "Trusted", "Full control", "Your own rules…"]);
  expect(screen.queryByText(NOTE)).toBeNull();
});

const efforts = async () => {
  const presets = await b.teamPresets("shop");
  b.teamPresets.mockResolvedValue({ ...presets, models: {
    claude: { models: [{ id: "opus", label: "Opus", efforts: ["low", "high"] }, { id: "sonnet", label: "Sonnet", efforts: ["low", "high"] },
      { id: "haiku", label: "Haiku", efforts: [] }], efforts: ["low", "high"] },
    codex: { models: [{ id: "gpt", label: "GPT", efforts: ["high"] }], efforts: ["high"] } } });
};
const pickEffort = (agent: string, label: string) => inMenu(agent, "Thinking effort", label);
const asked = async () => {
  await click("Close");
  const line = question()?.querySelector("p")?.textContent ?? null;
  if (line) await click("Keep editing");
  return line;
};

test("a model that lacks the thinking effort drops it, and the question names both", async () => {
  await efforts();
  await open(D());
  await pickModel("Haiku");
  expect(await asked()).toBe("You changed its model and thinking effort and haven’t saved them.");
  await pickModel("Opus"); // back to the saved model, and to its effort
  expect(await asked()).toBeNull();
});

test("going back to the saved model keeps the thinking effort the person picked", async () => {
  await efforts();
  await open(D());
  await pickEffort("Claude Code", "Low");
  await pickModel("Sonnet");
  await pickModel("Opus");
  await click("Save");
  expect(b.agentSetRole).toHaveBeenCalledWith("shop", "planner", { effort: "low" });
});

test("a thinking effort picked for another coding agent is sent, also when the last one had the same", async () => {
  await efforts();
  await open(D());
  await click("Agent: Claude Code");
  await click(/^Codex/, "menuitemradio");
  await click("Agent: Codex");
  await pickEffort("Codex", "High");
  await click("Save");
  expect(b.agentSetRole).toHaveBeenCalledWith("shop", "planner", { agent: "codex", effort: "high" });
});

test("another coding agent stands for the model and effort picked for it", async () => {
  await efforts();
  await open(D());
  await click("Agent: Claude Code");
  await click(/^Codex/, "menuitemradio");
  await click("Agent: Codex"); // closes the menu, which stayed open
  await inMenu("Codex", "Model", "GPT");
  await pickEffort("Codex", "High");
  expect(await asked()).toBe("You changed its coding agent and haven’t saved it.");
});

test("instructions, tools and a rule alone are each named", async () => {
  await withSheet();
  await open(D({ level: "safe", rules: [{ decision: "block", program: ["rm"], words: "No rm" }] }));
  await choose(/^Permissions /, "Your own rules…", "menuitem");
  await click("Remove the rule No rm");
  fireEvent.click(within(screen.getByRole("dialog", { name: "What planner may do" })).getByRole("button", { name: "Save" }));
  await flush();
  expect(await asked()).toBe("You changed its permissions and haven’t saved them.");
  await write("Read the brief first.");
  await click("Done");
  await click(/^Tools /);
  await click("gsap-timeline", "menuitemcheckbox");
  await click(/^Tools /);
  expect(await asked()).toBe("You changed its instructions, permissions and tools and haven’t saved them.");
});

test("a line break added at the end of the instructions is no change", async () => {
  await open(D());
  await write("Split the retry work into parts.\n");
  expect(screen.getByLabelText("Its part of the task")).toHaveValue("Split the retry work into parts.\n"); // typing goes on after it
  await click("Done");
  expect(await asked()).toBeNull();
});

test("a held Enter presses no key twice", async () => {
  await open(D());
  await choose(/^Permissions /, /^Safe/);
  const save = screen.getByRole("button", { name: "Save" });
  expect(fireEvent.keyDown(save, { key: "Enter", repeat: true })).toBe(false); // its click is cancelled
  expect(fireEvent.keyDown(save, { key: "Enter" })).toBe(true);
  await write("Read the brief first.");
  expect(fireEvent.keyDown(screen.getByLabelText("Its part of the task"), { key: "Enter", repeat: true })).toBe(true);
});

const away = { team: "other", role: null, review: false };

test("a link to another place asks before dropping a change, and goes on only after Discard", async () => {
  const calls = await open(D());
  const go = vi.fn();
  act(() => leaveDetails(away, go));
  expect(go).toHaveBeenCalledTimes(1); // no change: at once
  await choose(/^Permissions /, /^Safe/);
  act(() => leaveDetails({ team: "shop", role: "planner", review: false }, go));
  expect([go.mock.calls.length, question()]).toEqual([2, null]); // the same agent: these details stay open
  for (const to of [away, { team: "shop", role: "builder-1", review: false }, { team: "shop", role: "planner", review: true }]) {
    act(() => leaveDetails(to, go));
    expect(question()).not.toBeNull();
    await click("Keep editing");
  }
  expect(go).toHaveBeenCalledTimes(2);
  await click("Cancel"); // the person's own way out goes nowhere else, even after a link that was refused
  await click("Discard");
  expect([calls.close.mock.calls.length, go.mock.calls.length]).toEqual([1, 2]);
  act(() => leaveDetails(away, go));
  await click("Discard");
  expect([calls.close.mock.calls.length, go.mock.calls.length]).toEqual([2, 3]);
  for (const write of writes()) expect(write).not.toHaveBeenCalled();
});

test("a link that comes while Save is on its way waits for it, and is dropped when it is refused", async () => {
  await open(D());
  await choose(/^Permissions /, /^Safe/);
  let end = { ok: (_: object) => {}, no: (_: Error) => {} };
  b.agentSetRole.mockImplementation(() => new Promise((ok, no) => { end = { ok, no }; }));
  const go = vi.fn();
  await click("Save");
  act(() => leaveDetails(away, go));
  expect([question(), go.mock.calls.length]).toEqual([null, 0]);
  await act(async () => end.no(new Error("The team file is damaged.")));
  await click("Save");
  await act(async () => end.ok({ ok: true, id: "x", when: "next_task", new_conversation: false }));
  expect(go).not.toHaveBeenCalled(); // the refusal was shown, so the person stays here
  cleanup();
  await open(D());
  await choose(/^Permissions /, /^Safe/);
  await click("Save");
  act(() => leaveDetails(away, go));
  await act(async () => end.ok({ ok: true, id: "x", when: "next_task", new_conversation: false }));
  expect(go).toHaveBeenCalledTimes(1);
});

test("in the agent's own window, ⌘W asks while there are changes, and Discard closes the window", async () => {
  let close = () => {};
  const off = vi.fn();
  b.onWindowClose.mockImplementation(async (run: () => void) => { close = run; return off; });
  b.windowDestroy.mockResolvedValue(undefined);
  b.agentDetail.mockResolvedValue(D());
  render(<AgentDetail team="shop" role="planner" alone pollMs={100000} onClose={vi.fn()} onChanged={vi.fn()} />);
  await flush();
  await flush();
  expect(b.onWindowClose).not.toHaveBeenCalled(); // without a change the window closes as always
  await choose(/^Permissions /, /^Safe/);
  act(() => close());
  expect(question()).not.toBeNull();
  await click("Keep editing");
  expect(b.windowDestroy).not.toHaveBeenCalled();
  act(() => close());
  await click("Discard");
  expect(b.windowDestroy).toHaveBeenCalledTimes(1);
  await choose(/^Permissions /, /^Read only/);
  expect(off).toHaveBeenCalled(); // put back: ⌘W is free again
});

test("after Keep editing, Save goes nowhere: only Discard follows the link or closes the window", async () => {
  const calls = await open(D());
  const go = vi.fn();
  await choose(/^Permissions /, /^Safe/);
  act(() => leaveDetails(away, go));
  await click("Keep editing");
  await click("Save");
  expect(calls.close).toHaveBeenCalledTimes(1);
  expect(go).not.toHaveBeenCalled();
  cleanup();
  await open(D());
  await choose(/^Permissions /, /^Safe/);
  act(() => leaveDetails(away, go));
  await escape(question()!); // Escape keeps editing too
  await click("Save");
  expect(go).not.toHaveBeenCalled();
});

test("instructions still being typed are a change too: a link asks, and Keep editing returns to them", async () => {
  await open(D());
  const go = vi.fn();
  await write("Split the work by file.");
  act(() => leaveDetails(away, go));
  expect(go).not.toHaveBeenCalled();
  expect(question()).toHaveTextContent("You changed its instructions and haven’t saved them.");
  await click("Keep editing");
  expect(screen.getByLabelText("Its part of the task")).toHaveValue("Split the work by file.");
});

test("a lead without a branch can have Full control; its folders with keys close again with the level", async () => {
  b.teamMap.mockResolvedValue({ nodes: [{ role: "planner", parent: null }, { role: "builder-1", parent: "planner" }] });
  await open(D({ checkout: "read-only" }));
  await choose(/^Permissions /, /^Full control/);
  await choose(/^Permissions /, "Allow folders with passwords and keys…", "menuitem");
  await click("Allow");
  await click("Save");
  expect(b.agentSetRole).toHaveBeenCalledWith("shop", "planner", { level: "full", secrets: true });
  cleanup();
  await open(D({ checkout: "read-only", level: "full", secrets: true }));
  await choose(/^Permissions /, /^Read only/);
  await click("Save");
  expect(b.agentSetRole).toHaveBeenLastCalledWith("shop", "planner", { level: "read-only", secrets: false });
});
