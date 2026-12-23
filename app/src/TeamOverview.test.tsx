import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import type { TeamMap } from "./bridge";
import { dayKey } from "./format";
import { FOUR } from "./test/fixtures/findings";
import { MAP, Q, fixRow, pane, starting, waitingFor } from "./test/fixtures/window";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);
vi.mock("./DailyLimits", async (actual) => ({ ...(await actual<typeof import("./DailyLimits")>()), default: () => <div data-testid="limits-sheet" /> }));

import { listModel } from "./listModel";
import TeamOverview, { teamNote } from "./TeamOverview";
import { button, flush } from "./test/helpers";

const node = (role: string) => ({ role, state: "working" as const, since_s: 60, agent: "claude" as const, parent: null, group: null });
const show = async (map: TeamMap, over: Partial<Parameters<typeof TeamOverview>[0]> = {}) => {
  const props = { team: "shop", map, model: listModel(map, over.waiting ?? [], [], {}), findings: null, waiting: [], onSelectAgent: vi.fn(), onMessage: vi.fn(),
    onFindings: vi.fn(), onNewTask: vi.fn(), onOtherApps: vi.fn(), onSeeAll: vi.fn(), onReview: vi.fn(), onRefresh: vi.fn(), onOpenFixes: vi.fn(), ...over };
  render(<TeamOverview {...props} />);
  await flush();
  return props;
};
const SETTINGS = (notice: boolean) => ({ fixes: { nudge: "auto", compact: "auto", tell: "auto", quiet: "auto" }, fixes_notice: notice, practices: {},
  notify: { needs_you: true, stalls: true, finished: true }, show_commands: false, groups: {}, first_run_done: true });

beforeEach(() => {
  vi.resetAllMocks();
  b.getSettings.mockResolvedValue(SETTINGS(false));
  b.setSetting.mockResolvedValue(SETTINGS(false));
  b.runFound.mockResolvedValue({ ok: true });
  b.teamTask.mockResolvedValue({ task: "Add retry with backoff" });
  b.teamTimeline.mockResolvedValue({ roles: [], handovers: [] });
  b.agentWork.mockResolvedValue({ task: null, part: null, summary: "I found four problems.", finished_at: "14:31" });
  localStorage.clear();
});

test("the header: the task, the agents, and the token bar with Change…", async () => {
  await show(MAP({ panes: [pane("a"), pane("b")], running_min: 90, spend: { tokens: 1_200_000, waste_share: 0.1 },
    budget: { limit: 2_000_000, allowed: 2_000_000, used: 1_200_000, at_limit: "pause", agents: [] } }));
  expect(screen.getByRole("heading", { level: 2, name: "Add retry with backoff" }).nextElementSibling!.textContent).toMatch(/^Team overview\. 2 agents, running since \d\d:\d\d$/);
  expect(screen.getByRole("img", { name: "60% of today’s limit used" })).toBeInTheDocument();
  expect(screen.getByText("1.2M of 2M tokens today")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Change…" }));
  expect(screen.getByTestId("limits-sheet")).toBeInTheDocument();
});

test("a task that ends with a full stop gets no second one (bug 52)", async () => {
  b.teamTask.mockResolvedValue({ task: "Work on its own branch." });
  await show(MAP({ panes: [pane("a")] }));
  expect(screen.getByRole("heading", { level: 2 }).textContent).toBe("Work on its own branch.");
});

test("a team with no brief leaves the task line out", async () => {
  b.teamTask.mockResolvedValue({ task: null });
  await show(MAP({ panes: [pane("a")] }));
  expect(screen.getByRole("heading", { name: "Team overview" }).nextElementSibling!.textContent).toBe("1 agent");
});

test("What Assieme did today counts the fixes and the ones being checked", async () => {
  await show(MAP({ panes: [pane("a")], fixes_today: { fixed: 2, checking: 1 } }));
  expect(screen.getByText("What Assieme did today: 2 fixed, 1 checking")).toBeInTheDocument();
});

test("no fixes yet: Assieme says what it is watching for", async () => {
  await show(MAP({ panes: [pane("a"), pane("b")] }));
  const did = screen.getByTestId("assieme-today");
  expect(within(did).getByText("What Assieme did today")).toBeInTheDocument();
  expect(within(did).getByText("Watching 2 agents")).toBeInTheDocument();
  for (const t of ["Every agent making progress", "No refused commands", "No agent’s memory is full"]) expect(within(did).getByText(t, { exact: false })).toBeTruthy();
  expect(within(did).queryByRole("button", { name: "See all in Activity ›" })).toBeNull();
});

test("a team's start shows in order until Assieme has fixed a problem", async () => {
  const step = (action: string, title: string) => ({ ...fixRow("", "fixed", "11:20"), action, title, agent: null, outcome: null });
  const start = [step("start_rules", "Added the 14 team rules to each agent’s instructions"), step("start_copies", "Gave 2 agents their own copy of shop")]; // newest first
  await show(MAP({ panes: [pane("a")], done: start }));
  const steps = () => [...document.querySelectorAll(".overview-step .grow")].map((x) => x.textContent);
  expect(steps()).toEqual(["Gave 2 agents their own copy of shop", "Added the 14 team rules to each agent’s instructions"]);
  cleanup();
  await show(MAP({ panes: [pane("a")], done: [fixRow("a", "fixed", "13:00"), ...start] }));
  expect(steps()).toEqual([]);
});

test("the all-quiet checks don't show while an agent waits on you", async () => {
  await show(MAP({ panes: [pane("a"), pane("b", { state: "asking" })] }));
  expect(within(screen.getByTestId("assieme-today")).queryByText("Every agent making progress", { exact: false })).toBeNull();
});

test("no progress is claimed for an agent paused after a fix or held at a limit", async () => {
  for (const b of [pane("b", { state: "idle", paused_by_fix: true }), pane("b", { state: "at-limit" })]) {
    await show(MAP({ panes: [pane("a"), b] }));
    expect(within(screen.getByTestId("assieme-today")).queryByText("Every agent making progress", { exact: false })).toBeNull();
    cleanup();
  }
});

test("started at: the brain's start time, not now minus whole minutes", async () => {
  const started = new Date(2026, 10, 29, 15, 46, 50).getTime();
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date(2026, 10, 29, 15, 48, 10)); // 1 min 20 s later: now minus 1 whole minute reads 15:47
  try {
    await show(MAP({ panes: [pane("a")], running_min: 1, started_ms: started }));
    expect(screen.getByRole("heading", { level: 2 }).nextElementSibling!.textContent).toMatch(/started at 15:46$/);
  } finally { vi.useRealTimers(); }
});

test("what Assieme did: at most three rows, then See all in Activity", async () => {
  const done = ["a", "b", "c", "d"].map((r, i) => fixRow(r, "fixed", `13:0${i}`));
  const props = await show(MAP({ panes: [pane("a")], done, fixes_today: { fixed: 4, checking: 0 } }));
  const did = screen.getByTestId("assieme-today");
  expect(within(did).getByText("What Assieme did today: 4 fixed")).toBeInTheDocument();
  expect(within(did).getAllByText("Fixed")).toHaveLength(3);
  fireEvent.click(within(did).getByRole("button", { name: "See all in Activity ›" }));
  expect(props.onSeeAll).toHaveBeenCalled();
  fireEvent.click(within(did).getByRole("button", { name: "Automatic fixes: on ›" }));
  expect(props.onOpenFixes).toHaveBeenCalled();
});

test("while the team starts it says what Assieme will do", async () => {
  await show(MAP({ panes: [pane("a")], nodes: [node("a"), node("b")] }), { starting: true });
  expect(screen.getByText("No problems yet")).toBeInTheDocument();
  expect(screen.getByText("Watching your agents")).toBeInTheDocument();
  expect(screen.getByText(/^When an agent makes no progress, repeats a refused command or fills its memory, Assieme fixes it on its own/)).toBeInTheDocument();
});

test("the one-time notice shows until OK", async () => {
  b.getSettings.mockResolvedValue(SETTINGS(true));
  const props = await show(MAP({ panes: [pane("a")] }));
  expect(screen.getByText("Assieme now fixes problems on its own:")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Change in Settings › Fixes" }));
  expect(props.onOpenFixes).toHaveBeenCalled();
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "OK" })); });
  expect(b.setSetting).toHaveBeenCalledWith("fixes_notice", false);
  expect(screen.queryByText("Assieme now fixes problems on its own:")).toBeNull();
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
const ORDER = [".overview-head", ".overview-note", ".result", ".findings-line", ".overview-view", ".overview-did", ".overview-others"];
/** The parts of the page, as they stand in it. */
const parts = () => [...document.querySelector(".overview")!.children].map((x) => ORDER.find((c) => x.matches(c)));

test("the order: header, note, findings line, the view, what Assieme did, other teams", async () => {
  const props = await show(MAP({ panes: [pane("builder"), TWO[1]] }), { findings: { findings: FOUR, files_changed: false }, waiting: [waitingFor("docs-writer", 3, "website")] });
  expect(parts()).toEqual([".overview-head", ".overview-note", ".findings-line", ".overview-view", ".overview-did", ".overview-others"]);
  expect(screen.getByText("4 findings · 2 high priority")).toBeInTheDocument();
  fireEvent.click(button("View all findings ›"));
  expect(props.onFindings).toHaveBeenCalled();
});

test("a finished team shows its result card, and no note or findings line", async () => {
  const props = await show(MAP({ panes: TWO }), { findings: { findings: FOUR, files_changed: false } });
  expect(parts()).toEqual([".overview-head", ".result", ".overview-view", ".overview-did"]);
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
  expect(screen.getByText("Today, agent by agent")).toBeInTheDocument();
  expect(within(seg("Score")).getByTitle("Each agent over time")).toBeInTheDocument();
  expect(within(seg("Flow")).getByTitle("How work moves between agents")).toBeInTheDocument();
  fireEvent.click(seg("Flow"));
  expect(screen.getByText("How work moves through the team")).toBeInTheDocument();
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

test("+ New instruction sits on the token line, also without a token limit, and never on a team Assieme only watches", async () => {
  const props = await show(MAP({ panes: [pane("a")] }));
  expect(button("+ New instruction").closest(".overview-limit")).not.toBeNull();
  fireEvent.click(button("+ New instruction"));
  fireEvent.click(screen.getByRole("menuitem", { name: /^Add a Board task…/ }));
  expect(props.onNewTask).toHaveBeenCalled();
  cleanup();
  await show(MAP({ panes: [pane("a")], budget: { limit: 2_000_000, allowed: 2_000_000, used: 1_200_000, at_limit: "pause", agents: [] } }));
  expect(button("+ New instruction").closest(".overview-limit")).toBe(button("Change…").closest(".overview-limit"));
  cleanup();
  await show(MAP({ found: true, run_by_assieme: false, panes: [pane("a")] }));
  expect(screen.queryByRole("button", { name: "+ New instruction" })).toBeNull();
});

const note = (panes: TeamMap["panes"], over: Partial<TeamMap> = {}, ...rest: [Parameters<typeof listModel>[1]?, Parameters<typeof listModel>[2]?]) => {
  const map = MAP({ panes, ...over });
  return teamNote(map, listModel(map, rest[0] ?? [], rest[1] ?? [], {}));
};
const asks = (role: string, since_s: number) => pane(role, { state: "asking", since_s, fix: Q("Flag or main?") });
const done = (role: string) => pane(role, { state: "idle" });

test("the note: a question, with what the others do", () => {
  expect(note([asks("planner", 720), pane("builder-1"), pane("builder-3"), pane("reviewer"), done("builder-2"), done("tester")])).toEqual({
    title: "planner is waiting for your answer", detail: "Its question: flag or main? 3 agents are working and 2 have finished.",
    key: { label: "Answer planner", role: "planner" } });
  expect(note([asks("planner", 720), pane("a")]).detail).toBe("Its question: flag or main? 1 agent is working.");
  expect(note([asks("planner", 720), done("a")]).detail).toBe("Its question: flag or main? 1 has finished.");
  expect(note([pane("planner", { state: "asking" })]).detail).toBe("");
});

test("the note: several agents need you, one does without a question, none does", () => {
  expect(note([asks("builder", 60), pane("planner", { state: "stuck", since_s: 720, detail: "Same test failed 4 times" }), pane("a")])).toEqual({
    title: "2 agents need you", detail: "Same test failed 4 times.", key: { label: "Open planner", role: "planner" } });
  expect(note([pane("builder", { state: "idle", paused_by_fix: true }), pane("a")])).toEqual({
    title: "builder needs you", detail: "Paused: Assieme’s fix didn’t work.", key: { label: "Open builder", role: "builder" } });
  expect(note([pane("a"), pane("b"), pane("c"), done("d"), done("e")])).toEqual({ title: "3 agents are working", detail: "2 have finished.", key: null });
  expect(note([pane("a"), done("b")])).toEqual({ title: "1 agent is working", detail: "1 has finished.", key: null });
  expect(note([pane("a")]).detail).toBe("");
});

test("the note: agents held at a limit are not said to work", () => {
  expect(note([pane("a", { state: "at-limit" }), done("b")])).toEqual({ title: "No agent needs you", detail: "1 waiting for a limit", key: null });
});

test("the note's key opens its agent; no note while the team starts or its machine can't be reached", async () => {
  const props = await show(MAP({ panes: [asks("planner", 720), pane("a")] }));
  fireEvent.click(button("Answer planner"));
  expect(props.onMessage).toHaveBeenCalledWith("planner");
  cleanup();
  const early = MAP({ panes: [] });
  await show(early, { starting: true, model: listModel(early, [], [starting([{ role: "a", state: "starting" }])], {}) });
  expect(document.querySelector(".overview-note")).toBeNull();
  cleanup();
  await show(MAP({ panes: [pane("a")], unreachable: "gpu-box can’t be reached" as unknown as TeamMap["unreachable"] }));
  expect(document.querySelector(".overview-note")).toBeNull();
});

test("other teams' work to review sits at the bottom, only when there is some", async () => {
  const props = await show(MAP({ panes: [pane("a")] }), { waiting: [waitingFor("a", 2), waitingFor("docs-writer", 3, "website")] });
  expect(screen.getByText(/^Ready to review in other teams:/).textContent).toBe("Ready to review in other teams: website, 3 changes");
  fireEvent.click(screen.getByRole("button", { name: "Review ›" }));
  expect(props.onReview).toHaveBeenCalledWith("website", "docs-writer");
  cleanup();
  await show(MAP({ panes: [pane("a")] }), { waiting: [waitingFor("a", 2)] });
  expect(screen.queryByText(/Ready to review in other teams/)).toBeNull();
});

test("What Assieme did today leaves out earlier days", async () => {
  const y = new Date(); y.setDate(y.getDate() - 1);
  await show(MAP({ panes: [pane("a")], done: [fixRow("a", "fixed", "13:00", { day: dayKey(y) })] }));
  expect(screen.queryByText("Fixed")).toBeNull();
  expect(screen.getByText("Watching 1 agent")).toBeInTheDocument();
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
