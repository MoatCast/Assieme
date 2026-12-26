import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import type { Handover, Span, TeamMap, Timeline } from "./bridge";
import { MAP, fixRow, pane } from "./test/fixtures/window";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import Score from "./Score";
import scoreCss from "./Score.css?raw";
import flowCss from "./Flow.css?raw";
import { flush } from "./test/helpers";

const DAY = "2026-12-23";
const t = (hm: string) => new Date(`${DAY}T${hm}:00`).getTime();
const iso = (hm: string) => new Date(t(hm)).toISOString();
const busy = (from: string, to: string | null): Span => ({ from: iso(from), to: to && iso(to), state: "busy" });
const gave = (from: string, to: string, at: string): Handover => ({ from, to, at: iso(at) });
const idle = (role: string) => pane(role, { state: "idle" });
const TEAM = MAP({ started_ms: t("11:20"), panes: [pane("planner", { state: "asking", since_s: 720 }), pane("builder-1"), idle("builder-2"), pane("reviewer")] });
const LINE: Timeline = {
  roles: [
    { role: "planner", step: 1, spans: [busy("11:35", "14:20"), { from: iso("14:20"), to: null, state: "waiting" }] },
    { role: "builder-1", step: 2, spans: [busy("11:39", "12:58"), busy("13:06", null)] },
    { role: "builder-2", step: 2, spans: [busy("11:39", "14:20")] },
    { role: "reviewer", step: 3, spans: [busy("13:34", null)] },
  ],
  handovers: [gave("planner", "builder-1", "11:39"), gave("planner", "builder-2", "11:39"), gave("builder-2", "reviewer", "13:34")],
};
const show = async (over: Partial<Parameters<typeof Score>[0]> = {}, map: Partial<TeamMap> = {}) => {
  const props = { team: "shop", map: { ...TEAM, ...map }, timeline: LINE, finished: false, now: t("14:32"), onSelect: vi.fn(), onActivity: vi.fn(), onOpenFixes: vi.fn(), ...over };
  const view = render(<Score {...props} />);
  await flush();
  return { ...props, view };
};
const agent = (name: RegExp) => screen.getByRole("button", { name });
const lines = () => document.querySelectorAll("[data-handover]");

let width = 892;
beforeEach(() => {
  vi.resetAllMocks();
  b.teamBand.mockResolvedValue({});
  width = 892;
  vi.stubGlobal("ResizeObserver", class {
    constructor(private run: (e: { contentRect: { width: number } }[]) => void) {}
    observe() { this.run([{ contentRect: { width } }]); }
    disconnect() {}
  });
});

test("each agent is one button that says its state and opens it", async () => {
  const { onSelect } = await show();
  expect([...document.querySelectorAll("button.score-row")].map((x) => x.getAttribute("aria-label"))).toEqual([
    "planner, waiting for you, 12 min, handed work to builder-1 and builder-2", "builder-1, working since 13:06",
    "builder-2, finished at 14:20, handed work to reviewer", "reviewer, working since 13:34"]);
  expect(agent(/^builder-2/)).toHaveAccessibleDescription(/^No activity recorded 11:20 to 11:39\. Working 11:39 to 14:20\. Work received from planner at 11:39\.$/);
  fireEvent.click(agent(/^reviewer/));
  expect(onSelect).toHaveBeenCalledWith("reviewer");
  expect(screen.getByRole("region", { name: "Today, agent by agent" }).style.maxHeight).toBe(""); // the page scrolls, not the view
  expect(screen.getByRole("region", { name: "Today, agent by agent" }).style.height).toBe(""); // a small team leaves no empty space
});

test("Assieme's line: the agents it helped, or how many it watches", async () => {
  const { view } = await show();
  expect(screen.getByText("Watching 4 agents")).toBeInTheDocument();
  view.unmount();
  await show({}, { done: [fixRow("reviewer", "fixed", "13:41", { day: DAY, action: "quiet" }), fixRow("builder-1", "checking", "14:22", { day: DAY })] });
  expect(screen.getByText("Last helped at 14:22")).toBeInTheDocument();
  expect(document.querySelectorAll("[data-help]")).toHaveLength(2);
  expect(agent(/^reviewer/)).toHaveAccessibleDescription(/Assieme helped at 13:41\.$/);
});

test("Assieme's row counts what it fixed and what it checks, with the notes under it", async () => {
  await show({}, { fixes_today: { fixed: 2, checking: 1 }, done: [fixRow("builder-1", "checking", "14:22", { day: DAY }), fixRow("reviewer", "fixed", "13:41", { day: DAY }), fixRow("planner", "fixed", "13:02", { day: DAY })] });
  expect(document.querySelector(".score-row.assieme .view-state")!.textContent).toBe("2 fixed, 1 checking");
  expect(screen.getAllByRole("listitem").filter((x) => x.closest(".fix-notes")).map((x) => x.querySelector(".who")!.textContent)).toEqual(["planner 13:02", "reviewer 13:41", "builder-1 14:22"]);
  // Paper's own numbers: 13:02 stands at 295 of 556, and each line starts at its dot
  const dots = [...document.querySelectorAll<HTMLElement>("[data-help]")].map((x) => x.style.left);
  expect(dots).toEqual(["295px", "408px", "527px"]);
  expect([...document.querySelectorAll(".fix-note-lines path")].map((x) => x.getAttribute("d")!.split(" ")[0])).toEqual(["M295", "M408", "M527"]);
});

test("the times stand above the agents", async () => {
  await show();
  const [axis, rows] = [document.querySelector(".score-axis")!, document.querySelector(".score-grid ul")!];
  expect(axis.compareDocumentPosition(rows) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
});

test("a day without activity still shows its agents, once today's logs are read", async () => {
  const none: Timeline = { roles: [{ role: "planner", spans: [], step: 1 }], handovers: [] };
  const { view, ...props } = await show({ timeline: none });
  const rows = () => document.querySelectorAll("button.score-row").length;
  expect(rows()).toBe(4);
  view.rerender(<Score {...props} timeline={{ ...none, ready: false }} />);
  expect(rows()).toBe(0);
  expect(screen.getByText("Reading today’s logs…")).toBeInTheDocument();
  expect(document.querySelector(".score-room")).not.toBeNull(); // the rows' height is kept for them
  view.rerender(<Score {...props} timeline={null} problem="No answer" />);
  expect(screen.getByText("No answer")).toBeInTheDocument();
  expect(document.querySelector(".score-room")).toBeNull();
});

const words = () => [...document.querySelectorAll(".score-row .view-state")].map((x) => x.textContent);
const setUp = (at: string, agents = 2) => [fixRow("", null, at, { id: "r", day: DAY, agent: null, action: "start_rules", count: 24 }), fixRow("", null, at, { id: "c", day: DAY, agent: null, action: "start_copies", count: agents })];
const notes = () => [...document.querySelectorAll(".fix-note-item")].map((x) => [x.querySelector(".who")!.textContent, x.querySelector(".why")!.textContent, x.querySelector(".fix-result")?.textContent]);
const WATCHING = "When an agent makes no progress, repeats a refused command or fills its memory, Assieme fixes it and writes it here";

test("a starting team shows its agents before its logs, with its start and no Now", async () => {
  const panes = ["a", "b", "c", "d", "e", "f"].map((r) => pane(r));
  await show({ timeline: null, starting: panes.map((p) => p.role), now: t("11:20"), watch: { quiet: true, checkedAt: "11:20" } }, { panes, started_ms: null, done: setUp("11:20", 6) });
  expect(words()).toEqual([...Array(6).fill("Starting…"), "Watching 6 agents"]);
  expect(document.querySelector(".score-axis")!.textContent).toBe("11:20");
  expect(document.querySelector(".score-over .now")).toBeNull();
  expect(notes().map((n) => n[0])).toEqual(["6 agents 11:20", "Watching Now"]);
  expect([...document.querySelectorAll(".fix-note-lines path")].map((x) => x.getAttribute("d"))).toEqual(["M8 5V32"]);
});

test("a new team's notes: its start and what Assieme watches for, until the first fix", async () => {
  const map = { panes: [pane("builder"), pane("reviewer")], started_ms: t("14:10"), done: setUp("14:10") };
  const watch = { quiet: true, checkedAt: "14:31" };
  const timeline: Timeline = { roles: [{ role: "builder", spans: [busy("14:11", null)], step: 1 }], handovers: [] };
  const { view } = await show({ timeline, now: t("14:31"), watch }, map);
  expect(notes()).toEqual([["2 agents 14:10", "Each got its own copy of the project and the instructions for its role", "Set up"], ["Watching Now", WATCHING, "No problems, checked at 14:31"]]);
  expect([...document.querySelectorAll(".fix-note-lines path")].map((x) => x.getAttribute("d"))).toEqual(["M8 5V32", "M555.5 16V32"]);
  view.unmount();
  const { view: held } = await show({ timeline, now: t("14:31"), watch: { ...watch, quiet: false } }, map);
  expect(notes()[1]).toEqual(["Watching Now", WATCHING, undefined]); // an agent waits or is stuck: no claim
  held.unmount();
  await show({ timeline, now: t("14:31"), watch }, { ...map, done: [fixRow("builder", "fixed", "14:20", { day: DAY }), ...map.done] });
  expect(notes().map((n) => n[0])).toEqual(["builder 14:20"]);
});

test("a finished team that needed no fix says so, and has only its start as a note", async () => {
  await show({ finished: true, timeline: { roles: [{ role: "builder", spans: [busy("14:10", "14:31")], step: 1 }], handovers: [] } }, { panes: [idle("builder")], started_ms: t("14:10"), done: setUp("14:10", 1) });
  expect(words()).toEqual(["Finished at 14:31", "No fixes needed"]);
  expect(notes()).toEqual([["1 agent 14:10", "It got its own copy of the project and the instructions for its role", "Set up"]]);
});

test("a narrow window has the notes one below the other, the newest first, without lines", async () => {
  width = 418;
  await show({}, { done: [fixRow("builder-1", "checking", "14:22", { day: DAY }), fixRow("reviewer", "fixed", "13:41", { day: DAY })] });
  expect(notes().map((n) => n[0])).toEqual(["builder-1 14:22", "reviewer 13:41"]);
  expect(document.querySelector(".fix-note-lines")).toBeNull();
  expect(document.querySelectorAll("[data-help]")).toHaveLength(2); // the dots stay
});

test("an older fix's dot opens its note with the keyboard and by pointing; Escape closes it and focus stays", async () => {
  const fixes = [fixRow("tester", "fixed", "13:02", { day: DAY, action: "compact", measured: { minutes: null, what: "", tokens: null, memory_pct: 88 } }), ...["13:41", "14:05", "14:22"].map((at) => fixRow("reviewer", "fixed", at, { day: DAY }))];
  await show({}, { panes: [...TEAM.panes, idle("tester")], done: fixes.reverse() });
  const older = [...document.querySelectorAll("button.older")];
  expect(older.map((x) => x.getAttribute("aria-label"))).toEqual(["tester, 13:02. Its memory was 88% full, so it was freed before its next task. Fixed"]); // the others have their notes
  const dot = older[0] as HTMLButtonElement;
  const note = () => document.querySelector(".older-note");
  expect(note()).toBeNull();
  act(() => dot.focus());
  expect(note()!.textContent).toContain("88% full");
  expect(note()).toHaveAttribute("aria-hidden", "true"); // the button says it already
  const outside = vi.fn();
  document.addEventListener("keydown", outside);
  fireEvent.keyDown(dot, { key: "Escape" });
  expect(note()).toBeNull();
  expect(dot).toHaveFocus();
  expect(outside).not.toHaveBeenCalled(); // closing the note is all this Escape does
  document.removeEventListener("keydown", outside);
  fireEvent.mouseEnter(dot);
  expect(note()).not.toBeNull();
});

test("a quiet last 4 hours is not a day without activity", async () => {
  await show({ timeline: { roles: [{ role: "planner", spans: [busy("08:00", "09:00")], step: 1 }], handovers: [] }, now: t("14:32") }, { panes: [idle("planner")], started_ms: t("08:00") });
  expect(screen.queryByText("No activity recorded today")).toBeNull();
  expect(agent(/^planner, finished at 09:00/)).toBeInTheDocument();
});

test("pointing at or focusing an agent draws its handovers", async () => {
  await show();
  expect(lines()).toHaveLength(0);
  fireEvent.mouseEnter(agent(/^planner/));
  expect(lines()).toHaveLength(2);
  fireEvent.mouseLeave(agent(/^planner/));
  expect(lines()).toHaveLength(0);
  act(() => agent(/^reviewer/).focus());
  expect(lines()).toHaveLength(1);
  act(() => agent(/^reviewer/).blur());
  expect(lines()).toHaveLength(0);
});

test("a gap says that no activity was recorded", async () => {
  await show();
  const found = agent(/^builder-1/).querySelectorAll(".score-gap");
  expect([...found].map((g) => g.textContent)).toEqual(["No activity recorded", "No activity recorded"]);
  expect(agent(/^builder-1/).querySelectorAll(".score-gap.longest")).toHaveLength(1); // the one that shows on focus
});

test("the legend names each mark that is on the view, and no other", async () => {
  const { view } = await show();
  const legend = () => [...document.querySelectorAll(".view-legend > span")].map((x) => x.textContent);
  expect(legend()).toEqual(["Working", "Waiting for you", "Work received"]);
  view.unmount();
  await show({}, { done: [fixRow("builder-1", "fixed", "14:22", { day: DAY })] });
  expect(legend()).toEqual(["Working", "No progress", "Waiting for you", "Work received", "Assieme helped"]);
});

test("a long day opens on 4 hours with Whole day beside it; a narrow view shows the last hour", async () => {
  const long = { started_ms: t("08:00") };
  const { view } = await show({}, long);
  expect(screen.getByRole("radio", { name: "4 hours" })).toBeChecked();
  expect(screen.getByText("10:32")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("radio", { name: "Whole day" }));
  expect(screen.getByText("08:00")).toBeInTheDocument();
  view.unmount();
  width = 418;
  await show({}, long);
  expect(screen.getByText("13:32")).toBeInTheDocument();
  expect(screen.queryByRole("radio", { name: "4 hours" })).toBeNull();
});

test("a running team's axis ends now, a finished team's when its last agent finished", async () => {
  const { view } = await show();
  expect(screen.getByText("Now")).toBeInTheDocument();
  view.unmount();
  await show({ finished: true, timeline: { roles: [{ role: "builder-2", spans: [busy("13:10", "13:31")], step: 1 }], handovers: [] } }, { panes: [idle("builder-2")], started_ms: t("13:10") });
  expect(screen.queryByText("Now")).toBeNull();
  expect(screen.getByText("13:31")).toBeInTheDocument();
});

test("a large team folds its finished agents into one row that opens", async () => {
  const roles = Array.from({ length: 10 }, (_, i) => `a${i}`);
  await show({ timeline: { roles: roles.map((role, i) => ({ role, step: 1, spans: [busy("13:00", i < 5 ? null : `14:0${i}`)] })), handovers: [gave("a7", "a0", "13:30")] } },
    { panes: roles.map((r, i) => (i < 5 ? pane(r) : idle(r))), started_ms: t("13:00") });
  expect(screen.getByText("Last one at 14:09")).toBeInTheDocument();
  fireEvent.mouseEnter(agent(/^a0/));
  expect(within(document.querySelector(".score-over") as HTMLElement).getByText("a7")).toBeInTheDocument(); // the folded agent is named on its line
  fireEvent.click(screen.getByRole("button", { name: "Show 5 finished" }));
  expect(agent(/^a5/)).toHaveFocus();
  expect(screen.queryByRole("button", { name: "Show 5 finished" })).toBeNull();
  expect(agent(/^a9/)).toBeInTheDocument();
});

test("an agent's name is text, whatever it holds", async () => {
  const role = "<img src=x onerror=alert(1)>";
  await show({ timeline: { roles: [{ role, spans: [busy("13:00", null)], step: 1 }], handovers: [] } }, { panes: [pane(role)] });
  expect(document.querySelector("img[src=x]")).toBeNull();
  expect(screen.getByText(role)).toBeInTheDocument();
});

// useWidth measures inside the side padding and picks the layout, so a layout that changes that padding flips without end.
test.each([["Score.css", scoreCss], ["Flow.css", flowCss]])("%s: the narrow layout leaves the view's sides alone", (_, css) => {
  const rules = [...css.replace(/\/\*[^]*?\*\//g, "").matchAll(/([^{}]+)\{([^}]*)\}/g)];
  const own = rules.filter(([, selector]) => /\.narrow\s*$/.test(selector));
  expect(own.filter(([, , body]) => /(^|[\s;])(padding|margin|border|width)(-inline|-left|-right)?[\w-]*\s*:/.test(body)).map(([rule]) => rule.trim())).toEqual([]);
});

test("until the first answer it says that it reads the logs", async () => {
  await show({ timeline: null });
  expect(screen.getByText("Reading today’s logs…")).toBeInTheDocument();
});
