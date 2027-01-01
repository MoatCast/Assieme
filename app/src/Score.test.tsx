import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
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
  const props = { team: "shop", map: { ...TEAM, ...map }, timeline: LINE, finished: false, now: t("14:32"), onSelect: vi.fn(), helpOpen: false, onHelpOpen: vi.fn(), onActivity: vi.fn(), onOpenFixes: vi.fn(), ...over };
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

test("Assieme's line: how often it helped, or how many it watches; closed it shows no row and no notes", async () => {
  const { view } = await show();
  expect(screen.getByText("Assieme is watching 4 agents")).toBeInTheDocument();
  view.unmount();
  const closed = await show({}, { done: [fixRow("reviewer", "fixed", "13:41", { day: DAY })] });
  expect(document.querySelectorAll("[data-help], .fix-notes, .score-over .reach")).toHaveLength(0);
  expect(document.querySelectorAll(".score-track .dot")).toHaveLength(1); // the dot on the agent's own bar stays
  fireEvent.click(screen.getByRole("button", { name: "Assieme helped once today" }));
  expect(closed.onHelpOpen).toHaveBeenCalledWith(true);
  closed.view.unmount();
  const plain = await show({ helpOpen: true, onOpenFixes: undefined });
  expect(screen.queryByRole("button", { name: /^Assieme/ })).toBeNull(); // neither a note nor a link to open
  expect(document.querySelector(".fix-notes")).toBeNull();
  plain.view.unmount();
  await show({ helpOpen: true }, { done: [fixRow("reviewer", "fixed", "13:41", { day: DAY, action: "quiet" }), fixRow("builder-1", "checking", "14:22", { day: DAY })] });
  expect(screen.getByRole("button", { name: "Assieme helped 2 times today" })).toHaveAttribute("aria-expanded", "true");
  expect(document.querySelectorAll("[data-help]")).toHaveLength(2);
  expect(agent(/^reviewer/)).toHaveAccessibleDescription(/Assieme helped at 13:41\. reviewer, 13:41\. .*\.$/);
});

test("Assieme's open row has a dot for each fix, with the notes under it", async () => {
  await show({ helpOpen: true }, { fixes_today: { fixed: 2, checking: 1 }, done: [fixRow("builder-1", "checking", "14:22", { day: DAY }), fixRow("reviewer", "fixed", "13:41", { day: DAY }), fixRow("planner", "fixed", "13:02", { day: DAY })] });
  expect(screen.getAllByRole("listitem").filter((x) => x.closest(".fix-notes")).map((x) => x.querySelector(".who")!.textContent)).toEqual(["planner 13:02", "reviewer 13:41", "builder-1 14:22"]);
  // 13:02 stands at 397 of 748, and each line starts at its dot
  const dots = [...document.querySelectorAll<HTMLElement>("[data-help]")].map((x) => x.style.left);
  expect(dots).toEqual(["397px", "549px", "709px"]);
  expect([...document.querySelectorAll(".fix-note-lines path")].map((x) => x.getAttribute("d")!.split(" ")[0])).toEqual(["M397", "M549", "M709"]);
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

const spoken = () => [...document.querySelectorAll("button.score-row")].map((x) => x.getAttribute("aria-label"));
const setUp = (at: string, agents = 2) => [fixRow("", null, at, { id: "r", day: DAY, agent: null, action: "start_rules", count: 24 }), fixRow("", null, at, { id: "c", day: DAY, agent: null, action: "start_copies", count: agents })];
const notes = () => [...document.querySelectorAll(".fix-note-item")].map((x) => [x.querySelector(".who")!.textContent, x.querySelector(".why")!.textContent, x.querySelector(".fix-result")?.textContent]);
const WATCHING = "When an agent makes no progress or its messages bring no new work, Assieme fixes it and writes it here";

test("a starting team shows its agents before its logs, with its start and no Now", async () => {
  const panes = ["a", "b", "c", "d", "e", "f"].map((r) => pane(r));
  await show({ helpOpen: true, timeline: null, starting: panes.map((p) => p.role), now: t("11:20"), watch: { quiet: true, checkedAt: "11:20" } }, { panes, started_ms: null, done: setUp("11:20", 6) });
  expect(spoken()).toEqual(panes.map((p) => `${p.role}, starting…`));
  expect(document.querySelector(".score-axis")!.textContent).toBe("11:20");
  expect(document.querySelector(".score-under .now")).toBeNull();
  expect(notes().map((n) => n[0])).toEqual(["6 agents 11:20", "Watching Now"]);
  expect([...document.querySelectorAll(".fix-note-lines path")].map((x) => x.getAttribute("d"))).toEqual(["M8 5V32"]);
});

test("a new team's notes: its start and what Assieme watches for, until the first fix", async () => {
  const map = { panes: [pane("builder"), pane("reviewer")], started_ms: t("14:10"), done: setUp("14:10") };
  const watch = { quiet: true, checkedAt: "14:31" };
  const timeline: Timeline = { roles: [{ role: "builder", spans: [busy("14:11", null)], step: 1 }], handovers: [] };
  const { view } = await show({ helpOpen: true, timeline, now: t("14:31"), watch }, map);
  expect(notes()).toEqual([["2 agents 14:10", "Each got its own copy of the project and the instructions for its role", "Set up"], ["Watching Now", WATCHING, "No problems, checked at 14:31"]]);
  expect([...document.querySelectorAll(".fix-note-lines path")].map((x) => x.getAttribute("d"))).toEqual(["M8 5V32", "M747.5 16V32"]);
  view.unmount();
  const { view: held } = await show({ helpOpen: true, timeline, now: t("14:31"), watch: { ...watch, quiet: false } }, map);
  expect(notes()[1]).toEqual(["Watching Now", WATCHING, undefined]); // an agent waits or is stuck: no claim
  held.unmount();
  await show({ helpOpen: true, timeline, now: t("14:31"), watch }, { ...map, done: [fixRow("builder", "fixed", "14:20", { day: DAY }), ...map.done] });
  expect(notes().map((n) => n[0])).toEqual(["builder 14:20"]);
});

test("a finished team that needed no fix has no line and no notes", async () => {
  await show({ helpOpen: true, finished: true, timeline: { roles: [{ role: "builder", spans: [busy("14:10", "14:31")], step: 1 }], handovers: [] } }, { panes: [idle("builder")], started_ms: t("14:10"), done: setUp("14:10", 1) });
  expect(spoken()).toEqual(["builder, finished at 14:31"]);
  expect(document.querySelector(".helped")).toBeNull();
  expect(document.querySelector(".fix-notes")).toBeNull();
});

test("a narrow window has the notes one below the other, the newest first, without lines", async () => {
  width = 418;
  await show({ helpOpen: true }, { done: [fixRow("builder-1", "checking", "14:22", { day: DAY }), fixRow("reviewer", "fixed", "13:41", { day: DAY })] });
  expect(notes().map((n) => n[0])).toEqual(["builder-1 14:22", "reviewer 13:41"]);
  expect(document.querySelector(".fix-note-lines")).toBeNull();
  expect(document.querySelectorAll("[data-help]")).toHaveLength(2); // the dots stay
});

test("the dot of a fix shows its note on pointing, and the newest one while its row has the keyboard", async () => {
  const freed = (at: string, pct: number) => fixRow("tester", "fixed", at, { day: DAY, action: "compact", measured: { minutes: null, what: "", tokens: null, memory_pct: pct } });
  const { onSelect } = await show({}, { panes: [...TEAM.panes, idle("tester")], done: [freed("13:41", 88), freed("13:02", 71)] });
  const row = agent(/^tester/);
  const note = () => document.querySelector(".dot-note");
  const dots = row.querySelectorAll(".dot");
  expect(dots).toHaveLength(2);
  expect(document.querySelectorAll("button.older")).toHaveLength(0);
  expect(row).toHaveAccessibleDescription(/tester, 13:02\. Its memory was 71% full.*tester, 13:41\. Its memory was 88% full, so it was freed before its next task\. Fixed\.$/);
  expect(note()).toBeNull();
  fireEvent.mouseEnter(dots[0]);
  expect(note()!.textContent).toContain("71% full");
  expect(note()).toHaveAttribute("aria-hidden", "true"); // the row's description says it already
  fireEvent.mouseLeave(dots[0]);
  expect(note()).toBeNull();
  act(() => row.focus());
  expect(note()!.textContent).toContain("88% full");
  act(() => row.blur());
  expect(note()).toBeNull();
  fireEvent.click(dots[1]);
  expect(onSelect).toHaveBeenCalledWith("tester");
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

test("a row shows a name and bars; a gap is said only in its description", async () => {
  await show();
  expect(agent(/^builder-1/).textContent).toBe("builder-1");
  expect(agent(/^builder-1/)).toHaveAccessibleDescription(/No activity recorded 12:58 to 13:06\./);
  expect(document.querySelector(".view-face")).toBeNull();
});

test("pointing at a bar says its times", async () => {
  await show();
  vi.useFakeTimers();
  try {
    const point = (el: Element) => { fireEvent.pointerEnter(el); act(() => void vi.advanceTimersByTime(300)); const said = screen.getByRole("tooltip").textContent; fireEvent.pointerLeave(el); act(() => void vi.advanceTimersByTime(100)); return said; };
    expect([...agent(/^builder-1/).querySelectorAll(".bar")].map(point)).toEqual(["Worked from 11:39 to 12:58", "Working since 13:06"]);
    expect(point(agent(/^planner/).querySelector(".bar.waiting")!)).toBe("Waiting for you since 14:20");
  } finally { vi.useRealTimers(); }
});

test("the legend names each mark that is on the view, and no other", async () => {
  const { view } = await show();
  const legend = () => [...document.querySelectorAll(".view-legend > span")].map((x) => x.textContent);
  expect(legend()).toEqual(["Working", "Waiting for you"]);
  view.unmount();
  await show({}, { done: [fixRow("builder-1", "fixed", "14:22", { day: DAY })] });
  expect(legend()).toEqual(["Working", "No progress", "Waiting for you"]);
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

test("without today's logs Assieme's line still opens its notes", async () => {
  const done = [fixRow("reviewer", "fixed", "13:41", { day: DAY })];
  await show({ timeline: null, problem: "No answer" }, { done });
  expect(screen.getByRole("button", { name: "Assieme helped once today" })).toHaveAttribute("aria-expanded", "false");
  cleanup();
  await show({ timeline: null, problem: "No answer", helpOpen: true }, { done });
  expect(screen.getByRole("button", { name: "Assieme helped once today" })).toHaveAttribute("aria-expanded", "true");
  expect(document.querySelector(".fix-note-item .who")!.textContent).toBe("reviewer 13:41");
});

test("until the first answer it says that it reads the logs", async () => {
  await show({ timeline: null });
  expect(screen.getByText("Reading today’s logs…")).toBeInTheDocument();
});
