import { act, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import type { AgentDetail as Detail } from "./bridge";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import AgentDetail from "./AgentDetail";
import { forgetBand } from "./band";

const D = (over: Partial<Detail> = {}): Detail => ({
  role: "builder-3", cli: "codex", job: "tests the backoff", state: "working", since_s: 40, detail: "", fix: null, reachable: true, command: null,
  memory: null, recent: [], wakers: [], empty_wakes: 0, ...over,
});
const open = async (d: Detail) => {
  b.agentDetail.mockResolvedValue(d);
  const calls = { close: vi.fn(), term: vi.fn(), changed: vi.fn() };
  render(<AgentDetail team="shop" role="builder-3" pollMs={100000} onClose={calls.close} onChanged={calls.changed} />);
  await act(async () => {});
  return calls;
};

beforeEach(() => { vi.resetAllMocks(); });

test("closes on X and on Escape", async () => {
  const calls = await open(D());
  fireEvent.click(screen.getByRole("button", { name: "Close" }));
  fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
  expect(calls.close).toHaveBeenCalledTimes(2);
});

test("skills and servers: change them, then restart with them or later", async () => {
  const items = ["skill:gsap-core", "skill:gsap-timeline", "server:context7"].map((id) => ({
    id, type: id.split(":")[0] as "skill" | "server", name: id.split(":")[1], description: "", locked: false, why: "" }));
  b.agentTools.mockResolvedValue({ items, notices: [], value: { tools_off: [], tools_new: true }, suggested: [],
    role_kind: "builder", agent: "codex" });
  b.agentSetTools.mockResolvedValue({ ok: true, id: "x" });
  b.agentRestart.mockResolvedValue({ ok: true, detail: "" });
  const calls = await open(D());
  expect(screen.getByText("3 of 3 on.")).toBeInTheDocument();
  fireEvent.click(screen.getByText("Change…"));
  fireEvent.click(screen.getByRole("checkbox", { name: "gsap-timeline" }));
  fireEvent.click(screen.getByText("Done"));
  await act(async () => {});
  expect(b.agentSetTools).toHaveBeenCalledWith("shop", "builder-3", { tools_off: ["skill:gsap-timeline"], tools_new: true });
  expect(screen.getByText("2 of 3 on. You turned off gsap-timeline.")).toBeInTheDocument();
  expect(screen.getByText(/This applies when builder-3 next starts/)).toBeInTheDocument();
  fireEvent.click(screen.getByText("Restart with these"));
  await act(async () => {});
  expect(b.agentRestart).toHaveBeenCalledWith("shop", "builder-3");
  expect(calls.changed).toHaveBeenCalled();
  expect(screen.queryByText(/This applies when builder-3 next starts/)).toBeNull();
});

test("a double click on Restart with these restarts once", async () => {
  const items = [{ id: "server:a", type: "server" as const, name: "a", description: "", locked: false, why: "" }];
  b.agentTools.mockResolvedValue({ items, notices: [], value: { tools_off: [], tools_new: true }, suggested: [], role_kind: null, agent: "claude" });
  b.agentSetTools.mockResolvedValue({ ok: true, id: "x" });
  b.agentRestart.mockReturnValue(new Promise(() => {}));
  await open(D());
  fireEvent.click(screen.getByText("Change…"));
  fireEvent.click(screen.getByRole("checkbox", { name: "a" }));
  fireEvent.click(screen.getByText("Done"));
  await act(async () => {});
  const button = screen.getByText("Restart with these");
  fireEvent.click(button);
  fireEvent.click(button);
  expect(b.agentRestart).toHaveBeenCalledTimes(1);
});

test("no tools section when the brain has none for this agent", async () => {
  b.agentTools.mockResolvedValue({ items: [], notices: ["Antigravity can't be given its own set of skills and servers yet: it gets everything installed."],
    value: { tools_off: [], tools_new: true }, suggested: [], role_kind: null, agent: "antigravity" });
  await open(D());
  expect(screen.getByText(/Antigravity can't be given its own set/)).toBeInTheDocument();
  expect(screen.queryByText("Change…")).toBeNull();
});

test("instrument: picking Cello saves it and the face changes; a refusal shows its message", async () => { // step 31
  forgetBand();
  b.teamBand.mockResolvedValue({ "builder-3": { musician: "bass", palette: 0 } });
  b.agentSetMusician.mockResolvedValue({ ok: true });
  await open(D());
  const group = screen.getByRole("group", { name: "Instrument" });
  expect(group.querySelector("[aria-pressed=true]")?.getAttribute("aria-label")).toBe("Bass");
  b.teamBand.mockResolvedValue({ "builder-3": { musician: "cello", palette: 0 } });
  fireEvent.click(screen.getByRole("button", { name: "Cello" }));
  await act(async () => {});
  expect(b.agentSetMusician).toHaveBeenCalledWith("shop", "builder-3", "cello");
  expect(screen.getByRole("button", { name: "Cello" }).getAttribute("aria-pressed")).toBe("true");
  b.agentSetMusician.mockRejectedValue(new Error("That instrument isn't one Assieme draws."));
  fireEvent.click(screen.getByRole("button", { name: "Flute" }));
  await act(async () => {});
  expect(screen.getByRole("alert").textContent).toContain("isn't one Assieme draws");
});

test("instrument: the caption says why the rule chose it, and nothing once the person picked another", async () => { // Paper
  forgetBand();
  b.teamBand.mockResolvedValue({ "builder-3": { musician: "bass", palette: 0, chosen_for: "the third builder" } });
  await open(D());
  expect(screen.getByText("Bass, chosen for the third builder. Changing it changes only how builder-3 looks.")).toBeInTheDocument();
  forgetBand();
  b.teamBand.mockResolvedValue({ "builder-3": { musician: "flute", palette: 0, chosen_for: null } });
  await act(async () => {});
  expect(screen.getByText("Flute. Changing it changes only how builder-3 looks.")).toBeInTheDocument();
});

test("instrument: no saved team, no choice", async () => { // step 31
  forgetBand();
  b.teamBand.mockResolvedValue({});
  await open(D());
  expect(screen.queryByRole("group", { name: "Instrument" })).toBeNull();
});

test("Musicians Off: no instrument choice and no picture in the sheet, as before", async () => { // step 31, final review
  forgetBand();
  localStorage.setItem("assieme.musicians", "off");
  b.teamBand.mockResolvedValue({ "builder-3": { musician: "bass", palette: 0 } });
  await open(D({ state: "stuck" }));
  expect(screen.queryByRole("group", { name: "Instrument" })).toBeNull();
  expect(screen.queryByRole("img", { name: /^builder-3, / })).toBeNull();
  localStorage.clear();
});

test("the panel's ••• shows only settings: no fix, memory, history or wakers", async () => {
  b.agentDetail.mockResolvedValue(D({ memory: { pct: 40, amber: false }, recent: [{ at: "14:20", text: "Edited retry.py" }],
    wakers: [{ role: "planner", count: 2 }], fix: { id: "f", text: "Go?", buttons: [] }, state: "asking" }));
  render(<AgentDetail team="shop" role="builder-3" pollMs={100000} onClose={vi.fn()} onChanged={vi.fn()} />);
  await act(async () => {});
  expect(screen.getByRole("dialog", { name: "builder-3" })).toBeInTheDocument();
  for (const gone of ["Memory", "Who wakes it", "What it’s been doing", "Asking you"]) expect(screen.queryByText(gone)).toBeNull();
});

test("changed tools of an agent that can't continue its conversation: the restart line says it starts a new one", async () => {
  const items = [{ id: "server:a", type: "server" as const, name: "a", description: "", locked: false, why: "" }];
  b.agentTools.mockResolvedValue({ items, notices: [], value: { tools_off: [], tools_new: true }, suggested: [], role_kind: null, agent: "gemini" });
  b.agentSetTools.mockResolvedValue({ ok: true, id: "x" });
  await open(D());
  fireEvent.click(screen.getByText("Change…"));
  fireEvent.click(screen.getByRole("checkbox", { name: "a" }));
  fireEvent.click(screen.getByText("Done"));
  await act(async () => {});
  expect(screen.getByText("This applies when builder-3 next starts. Restarting now stops what it is doing and starts a new conversation.")).toBeInTheDocument();
});
