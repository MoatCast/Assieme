import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import type { TeamMap } from "./bridge";
import { dayKey } from "./format";
import { MAP, fixRow, pane, waitingFor } from "./test/fixtures/window";
import { b } from "./test/bridgeMock";

const stage = vi.hoisted(() => ({ shown: true, setShown: vi.fn() }));
vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);
vi.mock("./Stage", () => ({
  default: ({ onSelect }: { onSelect: (role: string) => void }) => <div data-testid="band"><button type="button" onClick={() => onSelect("b")}>musician b</button></div>,
  useStageShown: () => [stage.shown, stage.setShown],
}));
vi.mock("./TeamMap", () => ({ default: () => <section data-testid="timeline">Today, agent by agent</section> }));
vi.mock("./DailyLimits", async (actual) => ({ ...(await actual<typeof import("./DailyLimits")>()), default: () => <div data-testid="limits-sheet" /> }));

import TeamOverview from "./TeamOverview";
import { flush } from "./test/helpers";

const node = (role: string) => ({ role, state: "working" as const, since_s: 60, agent: "claude" as const, parent: null, group: null });
const show = async (map: TeamMap, over: Partial<Parameters<typeof TeamOverview>[0]> = {}) => {
  const props = { team: "shop", map, waiting: [], onSelectAgent: vi.fn(), onSeeAll: vi.fn(), onReview: vi.fn(), onRefresh: vi.fn(), onOpenFixes: vi.fn(), ...over };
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
  stage.shown = true;
});

test("the header: the task, the agents, and the token bar with Change…", async () => {
  await show(MAP({ panes: [pane("a"), pane("b")], running_min: 90, spend: { tokens: 1_200_000, waste_share: 0.1 },
    budget: { limit: 2_000_000, allowed: 2_000_000, used: 1_200_000, at_limit: "pause", agents: [] } }));
  expect(screen.getByRole("heading", { name: "Team overview" })).toBeInTheDocument();
  expect(screen.getByText("Add retry with backoff.").tagName).toBe("B");
  expect(screen.getByRole("heading", { name: "Team overview" }).nextElementSibling!.textContent).toMatch(/^Task: Add retry with backoff\. 2 agents, running since \d\d:\d\d$/);
  expect(screen.getByRole("img", { name: "60% of today’s limit used" })).toBeInTheDocument();
  expect(screen.getByText("1.2M of 2M tokens today")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Change…" }));
  expect(screen.getByTestId("limits-sheet")).toBeInTheDocument();
  expect(screen.getByTestId("timeline")).toBeInTheDocument();
});

test("a task that ends with a full stop gets no second one (bug 52)", async () => {
  b.teamTask.mockResolvedValue({ task: "Work on its own branch." });
  await show(MAP({ panes: [pane("a")] }));
  expect(screen.getByRole("heading", { name: "Team overview" }).nextElementSibling!.textContent).toBe("Task: Work on its own branch. 1 agent");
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
    expect(screen.getByRole("heading", { name: "Team overview" }).nextElementSibling!.textContent).toMatch(/started at 15:46$/);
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

test("a musician on the stage selects its agent; the stage can be hidden and shown", async () => {
  const props = await show(MAP({ panes: [pane("a"), pane("b")], nodes: [node("a"), node("b")] }));
  fireEvent.click(screen.getByRole("button", { name: "musician b" }));
  expect(props.onSelectAgent).toHaveBeenCalledWith("b");
  fireEvent.click(screen.getByRole("button", { name: "Hide the stage" }));
  expect(stage.setShown).toHaveBeenCalledWith(false);
  cleanup();
  stage.shown = false;
  await show(MAP({ panes: [pane("a")], nodes: [node("a")] }));
  expect(screen.queryByTestId("band")).toBeNull();
  expect(screen.getByText("The stage is hidden")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Show the stage" }));
  expect(stage.setShown).toHaveBeenCalledWith(true);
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
