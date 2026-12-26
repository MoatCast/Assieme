import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import type { CutOffAgent, CutOffTeam } from "./bridge";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import CutOff from "./CutOff";
import { button } from "./test/helpers";

const agent = (role: string, over: Partial<CutOffAgent> = {}): CutOffAgent => ({ role, was: "working", then: "carry_on", unsaved: false, problem: null, ...over });
const TEAM = (over: Partial<CutOffTeam> = {}): CutOffTeam => ({ team: "proj", cause: "mac_restart", live: 0, agents: [
  agent("lead", { was: "asking" }), agent("builder", { unsaved: true }), agent("reviewer", { was: "waiting", then: "wait" })], ...over });
const LOST = agent("reviewer", { problem: { text: "reviewer can't go back to its conversation: it was not found.", fresh: true } });
const SWITCHED = agent("builder", { problem: { text: "builder's copy is on the branch fix-login. Switch it back to assieme/proj/builder, then try again.", fresh: false } });

const show = (teams: CutOffTeam[], full = true) => {
  const onStarted = vi.fn();
  return { onStarted, ...render(<CutOff teams={teams} full={full} onStarted={onStarted} />) };
};
const press = (name: string) => act(async () => { fireEvent.click(button(name)); });
const row = (role: string) => screen.getByText(role, { selector: "li code" }).closest("li")!;

beforeEach(() => {
  vi.resetAllMocks();
  for (const call of [b.teamBringBack, b.agentStartFresh, b.teamStartAgain]) call.mockResolvedValue({ team: "proj" });
  b.teamLeaveStopped.mockResolvedValue({ ok: true });
});

test.each([
  ["mac_restart", "proj stopped when your Mac restarted."],
  ["quit", "proj stopped when you quit Assieme."],
  ["unexpected", "proj stopped unexpectedly."],
] as const)("says why the team stopped and what each agent will do: %s", (cause, line) => {
  show([TEAM({ cause })]);
  expect(screen.getByRole("heading", { name: line })).toBeInTheDocument();
  expect(screen.getByText("3 agents can go back to their conversations and edits.")).toBeInTheDocument();
  expect(row("lead").textContent).toBe("leadWill ask its question again");
  expect(row("builder").textContent).toBe("builderWill carry on with its edits");
  expect(row("reviewer").textContent).toBe("reviewerWill wait for work");
});

test("a paused agent returns paused, and one without its brief starts with it", () => {
  show([TEAM({ agents: [agent("lead", { was: "paused", then: "wait" }), agent("builder", { was: "waiting", then: "brief" })] })]);
  expect(row("lead").textContent).toBe("leadWill stay paused");
  expect(row("builder").textContent).toBe("builderWill start with its brief");
});

test("one agent is spoken of as one", () => {
  const { rerender } = show([TEAM({ agents: [agent("lead")] })]);
  expect(screen.getByText("1 agent can go back to its conversation and edits.")).toBeInTheDocument();
  rerender(<CutOff teams={[TEAM({ agents: [agent("lead")] })]} full={false} onStarted={() => {}} />);
  expect(screen.getByText(/^1 agent can go back to its conversation and edits\./)).toBeInTheDocument();
  rerender(<CutOff teams={[TEAM({ live: 2, agents: [LOST] })]} full={false} onStarted={() => {}} />);
  expect(screen.getByRole("heading", { name: "1 agent in proj didn’t come back." })).toBeInTheDocument();
  expect(screen.getByText("2 agents are running again. The other waits for you.")).toBeInTheDocument();
});

test("two clicks call the service once, and every button of the team waits for it", async () => {
  let answer: (v: object) => void = () => {};
  b.teamBringBack.mockReturnValue(new Promise((r) => { answer = r; }));
  const { onStarted } = show([TEAM()]);
  fireEvent.click(button("Bring the team back"));
  fireEvent.click(button("Bring the team back"));
  expect(b.teamBringBack).toHaveBeenCalledExactlyOnceWith("proj");
  for (const name of ["Bring the team back", "Start fresh", "Leave it stopped"]) expect(button(name)).toBeDisabled();
  expect(screen.getByRole("status").textContent).toBe("Bringing proj back…");
  expect(onStarted).not.toHaveBeenCalled();
  await act(async () => answer({ team: "proj" }));
  expect(onStarted).toHaveBeenCalledWith("proj");
  expect(screen.getByRole("status").textContent).toBe("Bringing proj back. An agent that can’t return stays listed here.");
  expect(button("Bring the team back")).toBeEnabled();
});

test("a refused Start fresh shows its reason and keeps the offer", async () => {
  b.teamStartAgain.mockRejectedValue(new Error("builder's copy has changes that aren't saved yet."));
  const { onStarted } = show([TEAM()]);
  await press("Start fresh");
  expect(b.teamStartAgain).toHaveBeenCalledWith("proj");
  expect(screen.getByRole("alert").textContent).toBe("builder's copy has changes that aren't saved yet.");
  expect(screen.getByRole("status").textContent).toBe("");
  expect(onStarted).not.toHaveBeenCalled();
  expect(button("Bring the team back")).toBeEnabled();
  await press("Leave it stopped"); // the next choice clears the reason
  expect(screen.queryByRole("alert")).toBeNull();
  expect(b.teamLeaveStopped).toHaveBeenCalledWith("proj");
  expect(onStarted).not.toHaveBeenCalled();
});

test("an agent that can't return has Start it fresh or Try again, and Leave it stopped", async () => {
  const { onStarted } = show([TEAM({ live: 1, agents: [LOST, SWITCHED] })], false);
  expect(row("reviewer").textContent).toContain("reviewer can't go back to its conversation: it was not found.");
  expect(row("builder").textContent).toContain("builder's copy is on the branch fix-login.");
  expect(within(row("reviewer")).queryByRole("button", { name: /^Try again/ })).toBeNull();
  expect(within(row("builder")).queryByRole("button", { name: /^Start it fresh/ })).toBeNull();
  await press("Start it fresh, reviewer");
  expect(b.agentStartFresh).toHaveBeenCalledWith("proj", "reviewer");
  await press("Try again, builder");
  expect(b.teamBringBack).toHaveBeenCalledWith("proj");
  expect(onStarted).toHaveBeenCalledTimes(2);
  await act(async () => { fireEvent.click(within(row("builder")).getByRole("button", { name: "Leave it stopped, builder" })); });
  expect(b.teamLeaveStopped).toHaveBeenCalledExactlyOnceWith("proj", "builder");
});

test("a reason that doesn't name its agent is shown after the agent's name", () => {
  show([TEAM({ live: 1, agents: [agent("codexer", { problem: { text: "Codex isn't installed.", fresh: false } })] })], false);
  expect(row("codexer").textContent).toContain("codexer: Codex isn't installed.");
});

test("with agents running, only the rows show", () => {
  show([TEAM({ live: 1, agents: [LOST, SWITCHED] })], false);
  expect(screen.getByRole("heading", { name: "2 agents in proj didn’t come back." })).toBeInTheDocument();
  expect(screen.getByText("1 agent is running again. The others wait for you.")).toBeInTheDocument();
  expect(screen.getAllByRole("listitem")).toHaveLength(2);
  for (const name of ["Bring the team back", "Start fresh", /agents/]) expect(screen.queryByRole("button", { name })).toBeNull();
});

test("an agent cut off while the others kept running can be brought back", async () => {
  show([TEAM({ live: 2, cause: "unexpected", agents: [agent("builder")] })], false);
  expect(row("builder").textContent).toContain("builder stopped, and can go back to its conversation.");
  await press("Bring it back, builder");
  expect(b.teamBringBack).toHaveBeenCalledWith("proj");
});

test("the strip keeps its agents behind Show agents, with Start fresh in view", () => {
  show([TEAM()], false);
  expect(screen.getByRole("heading", { name: "proj stopped when your Mac restarted." })).toBeInTheDocument();
  expect(screen.getByText(/^3 agents can go back to their conversations and edits\./)).toBeInTheDocument();
  expect(button("Bring the team back")).toBeEnabled();
  expect(screen.queryAllByRole("listitem")).toHaveLength(0);
  expect(button("Start fresh")).toBeEnabled();
  expect(button("Show agents")).toHaveAttribute("aria-expanded", "false");
  fireEvent.click(button("Show agents"));
  expect(screen.getAllByRole("listitem")).toHaveLength(3);
  fireEvent.click(button("Hide agents"));
  expect(screen.queryAllByRole("listitem")).toHaveLength(0);
});

test("no agent came back: the strip opens on the reasons and still offers the rest", () => {
  show([TEAM({ agents: [agent("lead"), LOST] })], false);
  expect(screen.getByText(/^1 of 2 agents can go back to its conversation and edits\./)).toBeInTheDocument();
  expect(row("lead").textContent).toContain("Will carry on");
  expect(within(row("reviewer")).getByRole("button", { name: "Start it fresh, reviewer" })).toBeEnabled();
  expect(button("Bring the team back")).toBeEnabled();
});

test("in the full offer an agent that can't return says why in its row, with the one action that helps", async () => {
  const lost = { ...LOST, problem: { ...LOST.problem!, why: "conversation" as const } };
  show([TEAM({ agents: [agent("lead"), agent("tester"), lost, SWITCHED] })]);
  expect(screen.getByText("2 of 4 agents can go back to their conversations and edits.")).toBeInTheDocument();
  expect(row("reviewer").textContent).toBe("reviewerIts conversation was not foundStart it fresh");
  expect(row("builder").textContent).toBe(`builder${SWITCHED.problem!.text}Try again`);
  await press("Start it fresh, reviewer");
  expect(b.agentStartFresh).toHaveBeenCalledWith("proj", "reviewer");
});

test("several teams: the first in full where no team runs, the others as strips", () => {
  show([TEAM(), TEAM({ team: "docs" })]);
  expect(screen.getAllByRole("heading").map((h) => h.textContent)).toEqual(["proj stopped when your Mac restarted.", "docs stopped when your Mac restarted."]);
  expect(screen.getAllByRole("button", { name: /^Bring the team back/ })).toHaveLength(2);
  expect(screen.getAllByRole("button", { name: /^Show agents/ })).toHaveLength(1);
  expect(screen.getAllByRole("listitem")).toHaveLength(3);
});

test("with several teams, VoiceOver hears which agent and team each button acts on", () => {
  show([TEAM({ live: 1, agents: [LOST, SWITCHED] }), TEAM({ team: "docs" })], false);
  const names = (b: HTMLElement) => [b.textContent!.replace(/ ⌄$/, ""), b.getAttribute("aria-label")];
  expect(screen.getAllByRole("button").map(names)).toEqual([
    ["Leave it stopped", "Leave it stopped, reviewer in proj"], ["Start it fresh", "Start it fresh, reviewer in proj"],
    ["Leave it stopped", "Leave it stopped, builder in proj"], ["Try again", "Try again, builder in proj"],
    ["Show agents", "Show agents, docs"], ["Bring the team back", "Bring the team back, docs"], ["Start fresh", "Start fresh, docs"], ["Leave it stopped", "Leave it stopped, docs"]]);
});

test("no team was cut off: no offer", () => {
  const { container } = show([]);
  expect(container).toBeEmptyDOMElement();
});
