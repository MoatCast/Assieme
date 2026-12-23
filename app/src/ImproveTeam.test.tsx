import { fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import ImproveTeam from "./ImproveTeam";
import { flush } from "./test/helpers";

const finding = (id: string, kind: "apply" | "review", extra = {}) =>
  ({ id, kind, title: `${id} title`, detail: `${id} detail`, restart: false, copy: null, draft: null, to: ["a"], ...extra });
const found = (name: string, agents = 2) => ({ name, kind: "found", agents });

beforeEach(() => {
  vi.resetAllMocks();
  b.listTeams.mockResolvedValue({ teams: [found("shop"), { name: "mine", kind: "assieme", agents: 3 }], found_agents: [] });
  b.teamImprove.mockResolvedValue({
    team: "shop", found: true, in_place: ["safe permissions"],
    findings: [finding("practices", "apply"), finding("folder:a", "review", { restart: true })],
  });
  b.teamImproveApply.mockImplementation(async (_t: string, ids: string[]) => ({ ok: true, applied: ids.map((id) => ({ id, entry: `e-${id}` })) }));
  b.activityUndo.mockResolvedValue({ ok: true, detail: "" });
});

async function show() {
  render(<ImproveTeam onClose={vi.fn()} outside onValues={vi.fn()} />);
  await flush();
  await flush();
}

test("one team started outside Assieme opens straight away, with what is in place", async () => {
  await show();
  expect(b.teamImprove).toHaveBeenCalledWith("shop");
  expect(document.body.textContent).toContain("shop was started outside Assieme.");
  expect(document.body.textContent).toContain("found 2 improvements. Each applies at the agent’s next task, never mid-work.");
  screen.getByText("Already in place: safe permissions.");
  screen.getByText("Rule changes can be undone in Activity.");
  expect(screen.queryByRole("button", { name: /Apply \d improvements/ })).toBeNull();
});

test("Apply gives the rules, then Undo takes them back through Activity", async () => {
  await show();
  fireEvent.click(screen.getByRole("button", { name: "Apply" }));
  await flush();
  expect(b.teamImproveApply).toHaveBeenCalledWith("shop", ["practices"]);
  screen.getByText("Applied");
  expect(document.body.textContent).toContain("found 2 improvements; 1 is applied.");
  fireEvent.click(screen.getByRole("button", { name: "Undo" }));
  await flush();
  expect(b.activityUndo).toHaveBeenCalledWith("e-practices");
  screen.getByRole("button", { name: "Apply" });
});

test("a row's key is labelled with the action the runtime sends; Hide dismisses the row", async () => {
  b.teamImprove.mockResolvedValue({ team: "shop", found: true, in_place: [],
    findings: [finding("practices", "apply", { action: "Add the Mac rules" }), finding("other", "review")] });
  await show();
  screen.getByRole("button", { name: "Add the Mac rules" });
  fireEvent.click(screen.getAllByRole("button", { name: "Hide" })[0]);
  expect(screen.queryByText("practices title")).toBeNull();
  screen.getByText("other title");
});

test("a restart fix asks before bringing the team in, and Return keeps the agents as they are", async () => {
  await show();
  fireEvent.click(screen.getByRole("button", { name: "Review" }));
  screen.getByRole("dialog", { name: "Bring shop into Assieme?" });
  const keep = screen.getByRole("button", { name: "Keep them as they are" });
  expect(keep).toHaveFocus();
  expect(document.body.textContent).toContain("This cannot be undone.");
  fireEvent.keyDown(keep, { key: "Enter" });
  fireEvent.click(keep);
  expect(screen.queryByRole("dialog", { name: "Bring shop into Assieme?" })).toBeNull();
  expect(b.teamBringIn).not.toHaveBeenCalled();
});

test("Escape in the Bring-in sheet keeps the agents, and Return on the toggle does too", async () => {
  await show();
  fireEvent.click(screen.getByRole("button", { name: "Review" }));
  fireEvent.keyDown(screen.getByRole("dialog", { name: "Bring shop into Assieme?" }), { key: "Escape" });
  expect(screen.queryByRole("dialog", { name: "Bring shop into Assieme?" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Review" }));
  fireEvent.keyDown(screen.getByRole("switch", { name: "Stop the old agents when the new ones start" }), { key: "Enter" });
  expect(screen.queryByRole("dialog", { name: "Bring shop into Assieme?" })).toBeNull();
  expect(b.teamBringIn).not.toHaveBeenCalled();
});

test("Bring in stops the old agents by default; the toggle turns that off", async () => {
  b.teamBringIn.mockResolvedValue({ team: "shop", agents: 2 });
  await show();
  fireEvent.click(screen.getByRole("button", { name: "Review" }));
  const stop = screen.getByRole("switch", { name: "Stop the old agents when the new ones start" });
  expect(stop).toHaveAttribute("aria-checked", "true");
  fireEvent.click(stop);
  fireEvent.click(screen.getByRole("button", { name: "Bring 2 agents in" }));
  await flush();
  expect(b.teamBringIn).toHaveBeenCalledWith("shop", false);
  screen.getByText("Brought in");
});

test("the whole team comes in at once: every row that needs a restart is done", async () => {
  b.teamBringIn.mockResolvedValue({ team: "shop", agents: 2 });
  b.teamImprove.mockResolvedValue({ team: "shop", found: true, in_place: [],
    findings: ["folder:a", "folder:b"].map((id) => finding(id, "review", { restart: true, action: "Bring into Assieme…" })) });
  await show();
  fireEvent.click(screen.getAllByRole("button", { name: "Bring into Assieme…" })[0]);
  fireEvent.click(screen.getByRole("button", { name: "Bring 2 agents in" }));
  await flush();
  expect(screen.getAllByText("Brought in")).toHaveLength(2);
  expect(screen.queryByRole("button", { name: "Bring into Assieme…" })).toBeNull();
});

test("Bring in with the default stops the old agents", async () => {
  b.teamBringIn.mockResolvedValue({ team: "shop", agents: 2 });
  await show();
  fireEvent.click(screen.getByRole("button", { name: "Review" }));
  fireEvent.click(screen.getByRole("button", { name: "Bring 2 agents in" }));
  await flush();
  expect(b.teamBringIn).toHaveBeenCalledWith("shop", true);
});

test("a refused bring-in says why and keeps the sheet open", async () => {
  b.teamBringIn.mockRejectedValue(new Error("shop is already in Assieme."));
  await show();
  fireEvent.click(screen.getByRole("button", { name: "Review" }));
  fireEvent.click(screen.getByRole("button", { name: "Bring 2 agents in" }));
  await flush();
  screen.getByRole("alert");
  screen.getByRole("dialog", { name: "Bring shop into Assieme?" });
});

test("after one row is applied by hand and the rest are applied, the check repeats", async () => {
  b.teamImprove.mockResolvedValueOnce({ team: "shop", found: true, in_place: [], findings: [finding("a", "apply"), finding("b", "apply")] });
  await show();
  fireEvent.click(screen.getAllByRole("button", { name: "Apply" })[0]);
  await flush();
  expect(b.teamImproveApply).toHaveBeenLastCalledWith("shop", ["a"]);
  expect(screen.getAllByRole("button", { name: "Apply" })).toHaveLength(1);
});

test("rules for an agent Assieme can't reach: the first three, all of them on request, then Send", async () => {
  const writeText = vi.fn().mockResolvedValue(undefined);
  Object.assign(navigator, { clipboard: { writeText } });
  b.agentHint.mockResolvedValue({});
  const copy = "assieme: your owner added these.\n- Rule one\n- Rule two\n- Rule three\n- Rule four";
  b.teamImprove.mockResolvedValue({ team: "shop", found: true, in_place: [],
    findings: [finding("practices", "review", { copy, to: ["reviewer"], action: "Add the team rules…" })] });
  await show();
  fireEvent.click(screen.getByRole("button", { name: "Add the team rules…" }));
  screen.getByRole("dialog", { name: /An agent doesn’t have the team rules/ });
  expect(document.body.textContent).toContain("Assieme can send the 4 team rules to reviewer as its next message. The first three:");
  expect(screen.queryByText(/Rule four/)).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Show all 4 rules" }));
  expect(document.body.textContent).toContain("- Rule four");
  fireEvent.click(screen.getByRole("button", { name: "Copy the rules" }));
  await flush();
  expect(writeText).toHaveBeenCalledWith(copy);
  screen.getByText("Copied");
  fireEvent.click(screen.getByRole("button", { name: "Send to reviewer" }));
  await flush();
  expect(b.agentHint).toHaveBeenCalledWith("shop", "reviewer", copy);
  screen.getByText("Sent");
});

test("several teams: choose one first", async () => {
  b.listTeams.mockResolvedValue({ teams: [found("shop"), found("docs", 1)], found_agents: [] });
  await show();
  expect(b.teamImprove).not.toHaveBeenCalled();
  screen.getByText("1 agent");
  fireEvent.click(screen.getAllByRole("button", { name: "Check this team" })[1]);
  await flush();
  expect(b.teamImprove).toHaveBeenCalledWith("docs");
});

test("nothing to improve", async () => {
  b.teamImprove.mockResolvedValue({ team: "shop", found: true, in_place: ["team practices"], findings: [] });
  await show();
  screen.getByRole("dialog", { name: "No improvements to suggest for shop" });
  screen.getByText("This team already matches the recommended setup.");
  screen.getByText("Already in place: team practices.");
});

test("with agents started outside Assieme hidden, it says so and can show them", async () => {
  const values = { show_found_teams: true };
  const onValues = vi.fn();
  const sheet = (outside: boolean) => <ImproveTeam onClose={vi.fn()} outside={outside} onValues={onValues} />;
  b.listTeams.mockResolvedValueOnce({ teams: [], found_agents: [] });
  b.setSetting.mockRejectedValueOnce(new Error("The settings file could not be written.")).mockResolvedValue(values);
  const { rerender } = render(sheet(false));
  onValues.mockImplementation(() => rerender(sheet(true))); // as Settings does with the new values
  await flush();
  expect(document.body.textContent).not.toContain("No teams started outside Assieme are running");
  const on = () => fireEvent.click(screen.getByRole("button", { name: "Turn it on" }));
  on();
  await flush();
  expect(screen.getByRole("alert").textContent).toBe("The settings file could not be written.");
  on();
  await flush();
  await flush();
  expect(b.setSetting).toHaveBeenLastCalledWith("show_found_teams", true);
  expect(onValues).toHaveBeenCalledWith(values);
  expect(b.teamImprove).toHaveBeenCalledWith("shop");
});

test("rules that reach only some agents: it names them, and the next Send goes to the rest", async () => {
  const copy = "assieme: your owner added these.\n- Rule one";
  b.teamImprove.mockResolvedValue({ team: "shop", found: true, in_place: [],
    findings: [finding("practices", "review", { copy, to: ["a", "b", "c"], action: "Add the team rules…" })] });
  b.agentHint.mockImplementation(async (_t: string, role: string) => { if (role === "b") throw new Error("b isn't running."); return {}; });
  await show();
  fireEvent.click(screen.getByRole("button", { name: "Add the team rules…" }));
  fireEvent.click(screen.getByRole("button", { name: "Send to 3 agents" }));
  await flush();
  expect(screen.getByRole("alert").textContent).toBe("Sent to a and c. Not sent to b: b isn't running.");
  fireEvent.click(within(screen.getByRole("dialog", { name: /team rules/ })).getByRole("button", { name: "Hide" }));
  fireEvent.click(screen.getByRole("button", { name: "Add the team rules…" })); // opened again, it still knows
  b.agentHint.mockClear();
  b.agentHint.mockResolvedValue({});
  fireEvent.click(screen.getByRole("button", { name: "Send to b" }));
  await flush();
  expect(b.agentHint.mock.calls).toEqual([["shop", "b", copy]]);
  screen.getByText("Sent");
});
