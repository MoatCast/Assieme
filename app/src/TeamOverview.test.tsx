import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { useState } from "react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { CutOffTeam, Pane, TeamMap } from "./bridge";
import { FOUR } from "./test/fixtures/findings";
import { MAP, Q, fixRow, pane, starting, waitingFor } from "./test/fixtures/window";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import { listModel } from "./listModel";
import type { Answer } from "./answers";
import Overview from "./TeamOverview";
import { button, flush } from "./test/helpers";

/** Team overview in its window, which keeps what was answered. */
const TeamOverview = (p: Omit<Parameters<typeof Overview>[0], "answers" | "onAnswer">) => {
  const [answers, setAnswers] = useState<Record<string, Answer | null>>({});
  return <Overview {...p} answers={answers} onAnswer={(role, a) => setAnswers((all) => ({ ...all, [`${p.team}/${role}`]: a }))} />;
};
const node = (role: string) => ({ role, state: "working" as const, since_s: 60, agent: "claude" as const, parent: null, group: null });
const show = async (map: TeamMap, over: Partial<Parameters<typeof TeamOverview>[0]> = {}) => {
  const props = { team: "shop", map, model: listModel(map, over.waiting ?? [], [], {}, new Date(), [], over.cut), cut: undefined, onFailed: vi.fn(), findings: null, waiting: [], onSelectAgent: vi.fn(), onMessage: vi.fn(),
    onFindings: vi.fn(), onNewTask: vi.fn(), onOtherApps: vi.fn(), onSeeAll: vi.fn(), onReview: vi.fn(), onRefresh: vi.fn(), onOpenFixes: vi.fn(), ...over };
  const view = render(<TeamOverview {...props} />);
  await flush();
  return { ...props, view };
};
const SETTINGS = { fixes: { nudge: "auto", compact: "off", quiet: "auto" }, practices: {},
  notify: { needs_you: true, stalls: true, finished: true }, show_commands: false, groups: {}, first_run_done: true };

beforeEach(() => {
  vi.resetAllMocks();
  b.getSettings.mockResolvedValue(SETTINGS);
  b.runFound.mockResolvedValue({ ok: true });
  b.teamTask.mockResolvedValue({ task: "Add retry with backoff" });
  b.teamTimeline.mockResolvedValue({ roles: [], handovers: [] });
  b.agentWork.mockResolvedValue({ task: null, part: null, summary: "I found four problems.", finished_at: "14:31" });
  b.paneAct.mockResolvedValue({ ok: true, detail: "" });
  localStorage.clear();
});

const line = () => document.querySelector(".overview-head p")?.textContent;
const at = (h: number, m: number) => new Date(2026, 11, 23, h, m).getTime();
afterEach(() => { vi.useRealTimers(); });
const BUDGET = { limit: 10_000_000, allowed: null, used: 4_200_000, at_limit: "pause" as const, agents: [] };

test("the header: the task, and how far it is", async () => {
  await show(MAP({ panes: [pane("a"), pane("b")], tasks: { done: 1, review: 2, total: 6 }, started_ms: at(11, 20), running_min: 191, budget: { ...BUDGET, warn_at: 40 } }));
  expect(screen.getByRole("heading", { level: 2, name: "Add retry with backoff" })).toBeInTheDocument();
  expect(line()).toBe("1 of 6 tasks done");
});

test("the header while the team starts, once it has finished, and without tasks", async () => {
  const early = MAP({ nodes: ["a", "b"].map(node), tasks: { done: 0, review: 0, total: 3 }, budget: { ...BUDGET, used: 0 } });
  await show(early, { starting: true, model: listModel(early, [], [starting([{ role: "a", state: "starting" }, { role: "b", state: "starting" }])], {}) });
  expect(line()).toBe("2 agents are starting");
  cleanup();
  await show(MAP({ panes: [pane("a", { state: "idle", since_s: 540 })], tasks: { done: 1, review: 0, total: 1 }, started_ms: at(14, 10), running_min: 30 }));
  expect(line()).toBe("1 of 1 task done");
  cleanup();
  await show(MAP({ panes: [pane("a")], started_ms: at(14, 10), running_min: 30, budget: BUDGET }));
  expect(line()).toBeUndefined();
});

test("pointing at a title that shows less than the whole task says the task", async () => {
  await show(MAP({ panes: [pane("a")] }));
  expect(document.querySelector(".overview-title [role=tooltip]")).toBeNull();
  cleanup();
  b.teamTask.mockResolvedValue({ task: "Add retry with backoff. Keep the old limit." });
  await show(MAP({ panes: [pane("a")] }));
  expect(screen.getByRole("heading", { level: 2, name: "Add retry with backoff" })).toHaveAccessibleDescription("Add retry with backoff. Keep the old limit.");
});

test("a task that ends with a full stop gets no second one (bug 52)", async () => {
  b.teamTask.mockResolvedValue({ task: "Work on its own branch." });
  await show(MAP({ panes: [pane("a")] }));
  expect(screen.getByRole("heading", { level: 2 }).textContent).toBe("Work on its own branch");
});

test("a team with no brief has its own name as the title", async () => {
  b.teamTask.mockResolvedValue({ task: null });
  await show(MAP({ panes: [pane("a")] }));
  expect(screen.getByRole("heading", { level: 2, name: "shop" })).toBeInTheDocument();
});

test("what Assieme did stands under the view, once: at most three notes, the link to all, and the fixes' settings", async () => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date(2026, 11, 23, 14, 32));
  try {
    const done = ["a", "b", "c", "d"].map((r, i) => fixRow(r, "fixed", `13:0${i}`)).reverse();
    const props = await show(MAP({ panes: ["a", "b", "c", "d"].map((r) => pane(r)), done: [...done, fixRow("a", "fixed", "13:00", { day: "2026-12-22" })], fixes_today: { fixed: 4, checking: 0 } }));
    openHelp();
    const score = within(document.querySelector<HTMLElement>(".overview-view > :not([inert])")!);
    expect(score.getAllByText("Fixed")).toHaveLength(3);
    fireEvent.click(score.getByRole("button", { name: "See all 4 in Activity ›" })); // yesterday's isn't one of them
    expect(props.onSeeAll).toHaveBeenCalled();
    fireEvent.click(score.getByRole("button", { name: "Automatic fixes: on ›" }));
    expect(props.onOpenFixes).toHaveBeenCalled();
  } finally { vi.useRealTimers(); }
});

test("Assieme's line opens its row in place and is remembered: after a remount, for another team, and in Flow", async () => {
  const map = MAP({ panes: [pane("a")] });
  await show(map);
  const line = () => chosen().getByRole("button", { name: "Assieme is watching 1 agent" });
  const first = line();
  expect(first).toHaveAttribute("aria-expanded", "false");
  expect(document.querySelector(".score ~ .fix-notes")).toBeNull();
  first.focus();
  fireEvent.click(first);
  expect(line()).toBe(first);
  expect(first).toHaveFocus();
  expect(first).toHaveAttribute("aria-expanded", "true");
  expect(document.querySelector(".score ~ .fix-notes")).not.toBeNull();
  expect(localStorage.getItem("assieme.helpOpen")).toBe("open");
  cleanup();
  await show({ ...map, team: "other" }, { team: "other" });
  fireEvent.click(line());
  expect(line()).toHaveAttribute("aria-expanded", "false");
  expect(document.querySelector(".score ~ .fix-notes")).toBeNull();
  expect(localStorage.getItem("assieme.helpOpen")).toBeNull();
});

const openHelp = () => fireEvent.click(chosen().getByRole("button", { name: /^Assieme (helped|is watching)/ }));
const chosen = () => within(document.querySelector<HTMLElement>(".overview-view > :not([inert])")!);

test("a starting team shows every agent, in the team's order", async () => {
  const early = MAP({ panes: [pane("b")], nodes: [node("a"), node("b")] });
  await show(early, { starting: true, model: listModel(early, [], [starting([{ role: "a", state: "starting" }, { role: "b", state: "starting" }])], {}) });
  expect([...document.querySelectorAll("button.score-row")].map((x) => x.getAttribute("aria-label"))).toEqual(["a, starting…", "b, starting…"]);
});

test("no problems is claimed only while no agent waits or is stuck", async () => {
  const NONE = { findings: [], files_changed: false };
  await show(MAP({ panes: [pane("a"), pane("b")] }), { findings: NONE, answeredAt: new Date(2026, 11, 23, 14, 31).getTime() });
  openHelp();
  expect(chosen().getByText("No problems, checked at 14:31")).toBeInTheDocument();
  for (const p of [pane("b", { state: "asking" }), pane("b", { state: "stuck" }), pane("b", { state: "idle", paused_by_fix: true }), pane("b", { state: "at-limit" })]) {
    cleanup();
    await show(MAP({ panes: [pane("a"), p] }), { findings: NONE });
    expect(chosen().getByText("Watching")).toBeInTheDocument(); // still open
    expect(screen.queryByText(/No problems/)).toBeNull();
  }
});

test("with the fixes off Assieme doesn't say that it fixes problems", async () => {
  b.getSettings.mockResolvedValue({ ...SETTINGS, fixes: { nudge: "off", compact: "off", quiet: "off" } });
  await show(MAP({ panes: [pane("a")] }));
  openHelp();
  expect(screen.queryByText(/Assieme fixes it/)).toBeNull();
  expect(chosen().getByRole("button", { name: "Automatic fixes: off ›" })).toBeInTheDocument();
});

test("a herdr team not handed over yet can be", async () => {
  const props = await show(MAP({ found: true, run_by_assieme: false, panes: [pane("a")] }));
  expect(screen.getByText("Assieme only watches this team. Let it run the team to fix problems on its own.")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: /Automatic fixes/ })).toBeNull();
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Let Assieme run this team" })); });
  expect(b.runFound).toHaveBeenCalledWith("shop", true);
  expect(props.onRefresh).toHaveBeenCalled();
});

test("an agent in the view selects it; the stage and its keys are gone", async () => {
  const at = new Date(new Date().setHours(0, 0, 1, 0)).toISOString();
  b.teamTimeline.mockResolvedValue({ roles: ["a", "b"].map((role) => ({ role, step: 1, spans: [{ from: at, to: null, state: "busy" }] })), handovers: [] });
  const props = await show(MAP({ panes: [pane("a"), pane("b")], nodes: [node("a"), node("b")] }));
  fireEvent.click(screen.getByRole("button", { name: /^b, working/ }));
  expect(props.onSelectAgent).toHaveBeenCalledWith("b");
  expect(screen.queryByRole("group", { name: /^The band/ })).toBeNull();
  expect(screen.queryByText(/the stage/i)).toBeNull();
});

const TWO = [pane("builder", { state: "idle" }), pane("reviewer", { state: "idle" })];
const ORDER = [".overview-notice", ".overview-head", ".overview-card", ".result", ".findings-line", ".findings-block", ".overview-view"];
/** The parts of the page, as they stand in it. */
const parts = () => [...document.querySelector(".overview")!.children].map((x) => ORDER.find((c) => x.matches(c)));

test("the order: header, the card, the high priority findings, the view, and no line about other teams", async () => {
  const props = await show(MAP({ panes: [pane("builder"), TWO[1]] }), { findings: { findings: FOUR, files_changed: false }, waiting: [waitingFor("docs-writer", 3, "website")] });
  expect(parts()).toEqual([".overview-head", ".findings-block", ".overview-view"]);
  expect(document.body.textContent).not.toContain("website"); // the team switcher says it
  const block = document.querySelector(".findings-block")!.textContent;
  fireEvent.click(document.querySelectorAll(".finding-item")[1]);
  expect(props.onFindings).toHaveBeenCalledWith(2);
  cleanup();
  await show(MAP({ panes: [asking("builder", 60), TWO[1]] }), { findings: { findings: FOUR, files_changed: false } });
  expect(parts()).toEqual([".overview-head", ".overview-card", ".findings-block", ".overview-view"]);
  expect(document.querySelector(".findings-block")!.textContent).toBe(block);
  expect(screen.queryByText("View all findings ›")).toBeNull();
});

test("a finished team shows its result card, and no other card or findings line", async () => {
  const props = await show(MAP({ panes: TWO }), { findings: { findings: FOUR, files_changed: false } });
  expect(parts()).toEqual([".overview-head", ".result", ".overview-view"]);
  expect(screen.queryByText("Every agent making progress")).toBeNull(); // they have finished
  fireEvent.click(button("View all findings"));
  expect(props.onFindings).toHaveBeenCalled();
});

test("a finished team without findings opens the agent whose words it shows; with changes it reviews them", async () => {
  const props = await show(MAP({ panes: TWO }), { findings: { findings: [], files_changed: false } });
  fireEvent.click(button(/’s terminal$/));
  expect(props.onSelectAgent).toHaveBeenCalledWith("builder");
  cleanup();
  const { onReview } = await show(MAP({ panes: TWO }), { findings: { findings: [], files_changed: true }, waiting: [waitingFor("builder", 2)] });
  fireEvent.click(button("Review changes"));
  expect(onReview).toHaveBeenCalledWith("shop", "builder");
});

test("Score is the default; Flow stays chosen after a remount and for another team; each has its tooltip", async () => {
  const map = MAP({ panes: [pane("a")] });
  await show(map);
  const seg = (name: string) => screen.getByRole("radio", { name });
  expect(seg("Score")).toBeChecked();
  expect(screen.getByRole("region", { name: "Today, agent by agent" })).toBeInTheDocument();
  expect(seg("Score")).toHaveAccessibleDescription("Each agent over time");
  expect(seg("Flow")).toHaveAccessibleDescription("How work moves between agents");
  fireEvent.click(seg("Flow"));
  expect(screen.getByRole("region", { name: "How work moves through the team" })).toBeInTheDocument();
  expect(localStorage.getItem("assieme.overviewView")).toBe("flow");
  cleanup();
  await show({ ...map, team: "other" }, { team: "other" });
  expect(seg("Flow")).toBeChecked();
  act(() => { // chosen in another window
    localStorage.removeItem("assieme.overviewView");
    window.dispatchEvent(new StorageEvent("storage", { key: "assieme.overviewView" }));
  });
  expect(seg("Score")).toBeChecked();
});

test("both views take up their place, so switching never moves the page; only the chosen one can be seen and reached", async () => {
  await show(MAP({ panes: [pane("a")] }));
  const slot = (label: string) => document.querySelector(`[aria-label="${label}"]`)!.parentElement!;
  const [score, flow] = [slot("Today, agent by agent"), slot("How work moves through the team")];
  expect(score).toBeVisible();
  expect(flow).not.toBeVisible();
  expect(flow).toHaveAttribute("inert");
  fireEvent.click(screen.getByRole("radio", { name: "Flow" }));
  expect(flow).toBeVisible();
  expect(flow).not.toHaveAttribute("inert");
  expect(score).not.toBeVisible();
  expect(score).toHaveAttribute("inert");
});

test("the view keeps focus on its control when it changes", async () => {
  await show(MAP({ panes: [pane("a")] }));
  screen.getByRole("radio", { name: "Score" }).focus();
  fireEvent.keyDown(document.activeElement!, { key: "ArrowRight" });
  expect(document.activeElement).toBe(screen.getByRole("radio", { name: "Flow" }));
});

test("New instruction is in the header, can't be used until an agent runs, and never on a team Assieme only watches", async () => {
  const props = await show(MAP({ panes: [pane("a")] }));
  expect(button("New instruction").closest(".overview-head")).not.toBeNull();
  fireEvent.click(button("New instruction"));
  fireEvent.click(screen.getByRole("menuitem", { name: /^Add a Board task…/ }));
  expect(props.onNewTask).toHaveBeenCalled();
  cleanup();
  await show(MAP({ nodes: [node("a")] }), { starting: true });
  expect(button("New instruction")).toBeDisabled();
  cleanup();
  await show(MAP({ found: true, run_by_assieme: false, panes: [pane("a")] }));
  expect(screen.queryByRole("button", { name: "New instruction" })).toBeNull();
});

// ---- the one card

const asking = (role: string, since_s: number) => pane(role, { state: "asking", since_s, fix: Q(`${role}?`) });
const cardLabel = () => document.querySelector(".overview-card .ui-card-label")?.textContent;
const next = () => document.querySelector<HTMLButtonElement>(".overview-card .overview-next");
const answer = (name: string) => act(async () => { fireEvent.click(button(name)); });
const digit = (key: string) => act(async () => { fireEvent.keyDown(document.body, { key }); });
const tick = (ms: number) => act(async () => { await new Promise((r) => setTimeout(r, ms)); });

test("the digit does not answer a question that has just appeared", async () => {
  await show(MAP({ panes: [asking("planner", 720), asking("tester", 240)] }));
  await answer("Behind a flag");
  await flush();                               // planner is answered: tester's card stands in its place
  expect(cardLabel()).toBe("tester is waiting for you");
  await digit("1");
  expect(b.paneAct).toHaveBeenCalledTimes(1);  // the digits wait 600 ms after the card changed
  await tick(650);
  await digit("1");
  expect(b.paneAct).toHaveBeenCalledTimes(2);
  expect(b.paneAct.mock.calls.map(([x]) => x.role)).toEqual(["planner", "tester"]);
});

test("a question that comes up where there was no card, or another kind of card, waits for the digits too", async () => {
  const cut: CutOffTeam = { team: "shop", cause: "mac_restart", live: 1, agents: [{ role: "reviewer", was: "working", then: "carry_on", unsaved: false, problem: { text: "x", fresh: true, why: "conversation" } }] };
  for (const before of [{ map: MAP({ panes: [pane("planner")] }) }, { map: MAP({ panes: [pane("planner")] }), cut }]) {
    const { view, ...props } = await show(before.map, { cut: before.cut });
    const map = MAP({ panes: [asking("planner", 10)] });
    view.rerender(<TeamOverview {...props} map={map} model={listModel(map, [], [], {})} cut={undefined} />);
    await digit("1");
    expect(b.paneAct).not.toHaveBeenCalled();
    cleanup();
  }
});

test("the agent that waits longest has the card; Next shows the others in the same place, round and round", async () => {
  const props = await show(MAP({ panes: [asking("tester", 240), asking("planner", 720), pane("a")] }));
  expect(cardLabel()).toBe("planner is waiting for you");
  expect(next()!.textContent).toBe("Next: tester, 4 min ›");
  fireEvent.click(next()!);
  expect(cardLabel()).toBe("tester is waiting for you");
  expect(next()!.textContent).toBe("Next: planner, 12 min ›");
  fireEvent.click(next()!);
  expect(cardLabel()).toBe("planner is waiting for you");
  expect(props.onSelectAgent).not.toHaveBeenCalled(); // not the agent's own panel
});

test("the card on screen stays when another agent has waited longer, and one agent alone has no Next", async () => {
  const { view, ...props } = await show(MAP({ panes: [asking("tester", 240), pane("planner")] }));
  expect(next()).toBeNull();
  const map = MAP({ panes: [asking("tester", 245), asking("planner", 720)] });
  view.rerender(<TeamOverview {...props} map={map} model={listModel(map, [], [], {})} />);
  expect(cardLabel()).toBe("tester is waiting for you");
  expect(next()!.textContent).toContain("planner");
});

test("what was sent is said with Undo, and undoing brings the question back", async () => {
  b.paneAct.mockResolvedValue({ ok: true, detail: "", held: { id: "h1", role: "planner", text: "Behind a flag", at: "14:31", until: Date.now() + 8000 } });
  b.answerUndo.mockResolvedValue({ ok: true, detail: "" });
  await show(MAP({ panes: [asking("planner", 720)] }));
  await answer("Behind a flag");
  expect(cardLabel()).toBeUndefined();
  expect(document.querySelector(".notice")!.textContent).toContain("Sent to planner at 14:31: “Behind a flag”");
  await answer("Undo");
  expect(b.answerUndo).toHaveBeenCalledWith("h1");
  expect(cardLabel()).toBe("planner is waiting for you");
});

test("an answer that never arrived, or that waits for the person's own text, is not hidden", async () => {
  const { view, ...props } = await show(MAP({ panes: [asking("planner", 720)] }));
  await answer("Behind a flag");
  const later = (over: Partial<Pane>) => {
    const map = MAP({ panes: [{ ...asking("planner", 725), ...over }] });
    view.rerender(<TeamOverview {...props} map={map} model={listModel(map, [], [], {})} />);
  };
  later({});
  expect(cardLabel()).toBeUndefined(); // sent, and the agent hasn't moved on yet
  later({ waiting: { notes: [{ from: "you", text: "Behind a flag", at: "14:31" }], brief: false } });
  expect(document.querySelector(".overview-card .held-line")).not.toBeNull();
  fireEvent.click(button("Open planner"));
  expect(props.onMessage).toHaveBeenCalledWith("planner");
  later({ fix: { ...Q("planner?")!, failed: "The answer didn’t arrive." } });
  expect(screen.getByText("The answer didn’t arrive.")).toBeInTheDocument();
});

test("no card and no sentence when no agent waits, or when its machine can't be reached", async () => {
  await show(MAP({ panes: [pane("a"), pane("b", { state: "idle" })] }));
  expect(document.querySelector(".overview-card")).toBeNull();
  expect(screen.queryByText(/working$|have finished|No agent needs you/)).toBeNull();
  cleanup();
  await show(MAP({ panes: [asking("a", 60)], unreachable: "gpu-box can’t be reached" as unknown as TeamMap["unreachable"] }));
  expect(document.querySelector(".overview-card")).toBeNull();
});

test("a whole team at its daily limit is one card, and so are agents stopped by one cause", async () => {
  const limit = { id: "l", text: "Paused", budget: "*", limit: 2_000_000, buttons: [{ id: "more", label: "Allow 2M more", kind: "budget" as const }, { id: "keep", label: "Keep paused", kind: "keep" as const }] };
  await show(MAP({ panes: ["a", "b", "c"].map((r) => pane(r, { state: "idle", fix: { ...limit, id: `l-${r}` } })) }));
  expect(cardLabel()).toBe("Team paused at its daily limit");
  expect(screen.getByText("All 3 agents are paused until midnight")).toBeInTheDocument();
  expect(next()).toBeNull();
  cleanup();
  await show(MAP({ panes: ["a", "b"].map((r) => pane(r, { state: "stuck", since_s: 900, cause: "can’t reach the network", fix: Q("Wait?") })) }));
  expect(cardLabel()).toMatch(/^2 agents stopped for one reason/);
  expect(next()).toBeNull();
});

test("agents that didn't come back have their cards first, also without a terminal", async () => {
  const cut: CutOffTeam = { team: "shop", cause: "mac_restart", live: 1, agents: [
    { role: "reviewer", was: "working", then: "carry_on", unsaved: false, problem: { text: "x", fresh: true, why: "conversation" } },
    { role: "builder", was: "working", then: "carry_on", unsaved: false, problem: null }] };
  await show(MAP({ panes: [asking("planner", 60), pane("builder")] }), { cut }); // builder's terminal is newer than the list
  expect(cardLabel()).toBe("reviewer didn’t come back after the restart");
  expect(next()!.textContent).toBe("Next: planner, 1 min ›");
  expect(button("Start it fresh")).toBeInTheDocument();
});

test("an agent that needs the person without a question of its own has a card that opens it", async () => {
  const props = await show(MAP({ panes: [pane("a"), pane("planner", { state: "asking", since_s: 60 })] }));
  expect(cardLabel()).toBe("planner needs you");
  fireEvent.click(button("Open planner"));
  expect(props.onMessage).toHaveBeenCalledWith("planner");
  cleanup();
  const watched = await show(MAP({ found: true, run_by_assieme: false, panes: [asking("planner", 60)] })); // answered in its own terminal
  expect(screen.queryByRole("button", { name: /Behind a flag/ })).toBeNull();
  fireEvent.click(button("Open planner"));
  expect(watched.onMessage).toHaveBeenCalledWith("planner");
});

test("the notice about automatic fixes stands first until it is closed, for good; never on a team Assieme only watches", async () => {
  b.getSettings.mockResolvedValue({ ...SETTINGS, fixes_notice: true });
  b.setSetting.mockResolvedValue(SETTINGS);
  const props = await show(MAP({ panes: [pane("a")] }));
  expect(parts()[0]).toBe(".overview-notice");
  expect(document.querySelector(".overview-notice")!.textContent).toContain("Assieme now fixes problems on its ownIf a fix doesn’t work, it pauses the agent and asks you. Change in Settings › Fixes");
  fireEvent.click(button("Change in Settings › Fixes"));
  expect(props.onOpenFixes).toHaveBeenCalled();
  await answer("Close notice");
  expect(b.setSetting).toHaveBeenCalledWith("fixes_notice", false);
  expect(document.querySelector(".overview-notice")).toBeNull();
  cleanup();
  await show(MAP({ found: true, run_by_assieme: false, panes: [pane("a")] }));
  expect(screen.queryByText(/Assieme now fixes problems/)).toBeNull();
});

test("other teams' work to review has no line here: the team switcher and its menu say it", async () => {
  await show(MAP({ panes: [pane("a")] }), { waiting: [waitingFor("a", 2), waitingFor("docs-writer", 3, "website")] });
  expect(screen.queryByText(/other teams/)).toBeNull();
  expect(screen.queryByRole("button", { name: "Review ›" })).toBeNull();
});

test("Let Assieme run this team says why when it fails, and clears that on the next try", async () => {
  b.runFound.mockRejectedValueOnce(new Error("The settings file could not be written."));
  await show(MAP({ found: true, run_by_assieme: false, panes: [pane("a")] }));
  const press = () => act(async () => { fireEvent.click(button("Let Assieme run this team")); });
  await press();
  expect(screen.getByRole("alert").textContent).toBe("The settings file could not be written.");
  await press();
  expect(screen.queryByRole("alert")).toBeNull();
});

// ---- from the review of the branch

test("an answer that was lost, or a question asked again, brings the card back", async () => {
  const at = Date.now();
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(at);
  const ask = (key: string, since_s = 720) => MAP({ panes: [{ ...asking("planner", since_s), key }] });
  const { view, ...props } = await show(ask("q|1"));
  const later = (map: TeamMap) => view.rerender(<TeamOverview {...props} map={map} model={listModel(map, [], [], {})} />);
  await answer("Behind a flag");
  later(ask("q|1", 725));
  expect(cardLabel()).toBeUndefined();
  later(ask("q|2", 5)); // the same words, asked again
  expect(cardLabel()).toBe("planner is waiting for you");
  await tick(650);
  await answer("Behind a flag");
  later(ask("q|2", 10));
  expect(cardLabel()).toBeUndefined();
  vi.setSystemTime(at + 40_000); // the service restarted and never sent it: no reason comes, and the agent still waits
  later(ask("q|2", 50));
  expect(cardLabel()).toBe("planner is waiting for you");
});

test("suggested answers that join an answered question don't bring it back", async () => {
  const { view, ...props } = await show(MAP({ panes: [{ ...asking("planner", 720), key: "q|1" }] }));
  await answer("Behind a flag");
  const map = MAP({ panes: [{ ...asking("planner", 725), key: "q|1", fix: { ...Q("planner?")!, id: "another" } }] });
  view.rerender(<TeamOverview {...props} map={map} model={listModel(map, [], [], {})} />);
  expect(cardLabel()).toBeUndefined();
});

test("Keep paused for the whole team leaves the place to the next agent that waits, for as long as the service keeps it", async () => {
  const limit = (r: string, kept = false) => pane(r, { state: "idle", since_s: 900, fix: { id: `l-${r}`, text: "Paused", budget: "*", kept, limit: 2_000_000, buttons: [{ id: "more", label: "Allow 2M more", kind: "budget" }, { id: "keep", label: "Keep paused", kind: "keep" }] } });
  const map = (kept: boolean) => MAP({ panes: [limit("a", kept), limit("b", kept), asking("planner", 60)] });
  await show(map(false));
  expect(next()).not.toBeNull(); // the pause waits for an answer too, after the agent that needs the person
  fireEvent.click(next()!);
  await tick(650);
  await answer("Keep paused");
  expect(cardLabel()).toBe("planner is waiting for you");
  cleanup();
  await show(map(true)); // another window, or after a restart
  expect(cardLabel()).toBe("planner is waiting for you");
  expect(next()).toBeNull();
});

test("no digit answers in the first moment after Team overview opens", async () => {
  await show(MAP({ panes: [asking("planner", 720)] }));
  await digit("1");
  expect(b.paneAct).not.toHaveBeenCalled();
  await tick(650);
  await digit("1");
  expect(b.paneAct).toHaveBeenCalledTimes(1);
});

test("answering from the keyboard moves the focus to the next card", async () => {
  await show(MAP({ panes: [asking("planner", 720), asking("tester", 240)] }));
  button("Behind a flag").focus();
  await answer("Behind a flag");
  expect(document.activeElement).toBe(document.querySelector(".overview-card [data-card]"));
  expect(document.activeElement!.textContent).toContain("tester is waiting for you");
});

test("“No problems” is not said while a change waits for the person", async () => {
  const NONE = { findings: [], files_changed: false };
  const waiting = [waitingFor("tester", 2)];
  const { view, ...props } = await show(MAP({ panes: [pane("a"), pane("b")] }), { findings: NONE });
  openHelp();
  expect(chosen().getByText(/^No problems/)).toBeInTheDocument();
  const map = MAP({ panes: [pane("a"), pane("tester", { state: "waiting" })] });
  view.rerender(<TeamOverview {...props} map={map} model={listModel(map, waiting, [], {})} waiting={waiting} />);
  expect(screen.queryByText(/^No problems/)).toBeNull();
});
