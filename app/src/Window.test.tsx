import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import type { Pane, TeamMap } from "./bridge";
import { dayKey } from "./format";
import { FOUR } from "./test/fixtures/findings";
import { MAP, Q, fixRow, pane, starting } from "./test/fixtures/window";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);
// The panels have their own tests; here each one only says which it is, and an agent's has its real waiting bar.
const real = vi.hoisted(() => ({ on: false, card: false })); // the real Team overview and agent's panel, for the way from one to the other
vi.mock("./Terminal", () => ({ default: () => <textarea aria-label="Terminal input" /> }));
vi.mock("./AgentPanel", async (actual) => { const Real = (await actual<typeof import("./AgentPanel")>()).default; return { default: (p: Parameters<typeof Real>[0]) => real.on ? <Real {...p} /> : <FakePanel {...p} /> }; });
const FakePanel = vi.hoisted(() => ({ team, pane, fixes, onReview, onFullSize, delivery }: { team: string; pane: Pane; fixes: unknown[]; onReview: (t: string, r: string) => void; onFullSize: (on: boolean) => void; delivery: Delivery }) => (
  <><MessageWaiting pane={pane} delivery={delivery} />{real.card && <div className="agent-panel"><div className="panel-usage"><div data-card><div className="ui-card-actions"><button type="button">Move remaining work</button></div></div></div><div data-card><button type="button">Next: tester ›</button><div className="ui-card-actions"><button type="button">Behind a flag</button></div></div></div>}<div data-testid="panel-agent" data-fixes={fixes.length}>{pane.role}<div data-terminal tabIndex={-1} data-testid="term" /></div>
    <button type="button" onClick={() => onReview(team, pane.role)}>Review changes</button>
    <button type="button" onClick={() => onFullSize(true)}>Open full size</button></>));
vi.mock("./Review", () => ({ default: ({ team, role, from, onBack, onMerged, onDiscarded }: { team: string; role: string; from: string; onBack: () => void; onMerged: (m: object) => void; onDiscarded: (t: string) => void }) => (
  <div data-testid="panel-review" data-team={team}>review of {role} from {from}
    <button type="button" onClick={onBack}>back</button>
    <button type="button" onClick={() => onMerged({ role, base: "main", problem: null, undo: "u1" })}>merge</button>
    <button type="button" onClick={() => onDiscarded("Discarded.")}>discard</button></div>) }));
vi.mock("./TeamOverview", async (actual) => { const Real = (await actual<typeof import("./TeamOverview")>()).default; return { default: (p: Parameters<typeof Real>[0]) => real.on ? <Real {...p} /> : <div data-testid="panel-overview" /> }; });
vi.mock("./Terminals", () => ({ default: () => <div data-testid="panel-terminals" /> }));
vi.mock("./Board", async (actual) => { const Real = (await actual<typeof import("./Board")>()).default; return { default: (p: Parameters<typeof Real>[0]) => real.on ? <Real {...p} /> : <div data-testid="panel-board" /> }; });
vi.mock("./Activity", () => ({ default: () => <div data-testid="panel-activity" /> }));

import { MessageWaiting, type Delivery } from "./MessageWaiting";
import Window, { lastActivity } from "./Window";
import { initialSelection } from "./useWindowSelection";
import { listModel } from "./listModel";
import { flush } from "./test/helpers";
import windowCss from "./Window.css?raw";
import listCss from "./AgentList.css?raw";

const ASKING = MAP({ panes: [pane("planner", { state: "asking", since_s: 720, fix: Q("Flag or main?") }),
  pane("builder-4", { state: "asking", since_s: 10, fix: Q("Go?") }), pane("builder-1")] });
const QUIET = MAP({ panes: [pane("builder-1"), pane("tester", { state: "idle" })] });

const show = async (map: TeamMap, team: string | null = "shop", bar: HTMLElement | null = null) => {
  b.teamMap.mockResolvedValue(map);
  const props = { bar, team: team as string | null, starting: [], open: null, onNewTeam: vi.fn(), onNewTask: vi.fn(), onMerged: vi.fn(), onDiscarded: vi.fn(),
    boardKey: 0, pollMs: 100000 };
  const r = render(<Window {...props} />);
  await flush();
  return { ...r, props };
};
const selectedRow = () => document.querySelector(".agent-list [aria-current='true']");

beforeEach(() => {
  vi.resetAllMocks();
  real.on = real.card = false;
  b.previewList.mockResolvedValue([]);
  localStorage.clear();
  b.reviewWaiting.mockResolvedValue([]);
  b.recentTeams.mockResolvedValue({ teams: [] });
  b.paneAct.mockResolvedValue({ ok: true, detail: "" });
});

test("initialSelection: the longest wait, else Team overview", () => {
  expect(initialSelection(listModel(ASKING, [], [], {}))).toEqual({ kind: "agent", role: "planner" });
  expect(initialSelection(listModel(QUIET, [], [], {}))).toEqual({ kind: "view", view: "overview" });
});

test("opens on the agent that has waited longest", async () => {
  await show(ASKING);
  expect(screen.getByTestId("panel-agent").textContent).toBe("planner");
  expect(selectedRow()?.getAttribute("aria-label")).toMatch(/^planner,/);
});

test("opens on Team overview when nobody needs you", async () => {
  await show(QUIET);
  expect(screen.getByTestId("panel-overview")).toBeInTheDocument();
});

test("clicking a row shows its agent, and a view its panel", async () => {
  await show(QUIET);
  fireEvent.click(screen.getByRole("button", { name: /tester, done/ }));
  expect(screen.getByTestId("panel-agent").textContent).toBe("tester");
  fireEvent.click(screen.getByRole("button", { name: /^Board/ }));
  expect(screen.getByTestId("panel-board")).toBeInTheDocument();
});

test("an agent that stops stays selected, with Start again; one that leaves the team hands the panel to Team overview", async () => { // bug 18
  const { rerender, props } = await show(ASKING);
  b.teamMap.mockResolvedValue(MAP({ panes: [pane("planner", { state: "exited" }), pane("builder-1")] }));
  rerender(<Window {...props} pollMs={100001} />); // a new poll
  await flush();
  expect(screen.getByTestId("panel-agent").textContent).toContain("planner"); // its panel says it stopped, with Start again
  b.teamMap.mockResolvedValue(MAP({ panes: [pane("builder-1")] }));
  rerender(<Window {...props} pollMs={100002} />);
  await flush();
  expect(screen.getByTestId("panel-overview")).toBeInTheDocument();
});

test("a team switch never keeps the old team's agent", async () => {
  const { rerender, props } = await show(MAP({ panes: [pane("builder-1"), pane("tester", { state: "idle" })] }));
  fireEvent.click(screen.getByRole("button", { name: /builder-1, working/ }));
  let answer: (m: TeamMap) => void = () => {};
  b.teamMap.mockReturnValue(new Promise<TeamMap>((r) => { answer = r; }));
  rerender(<Window {...props} team="other" />);
  await flush();
  expect(screen.queryByTestId("panel-agent")).toBeNull(); // the old team's map is gone, so is its agent
  await act(async () => answer(MAP({ team: "other", panes: [pane("builder-1"), pane("x", { state: "asking", since_s: 60, fix: Q("Go?") })] })));
  expect(screen.getByTestId("panel-agent").textContent).toBe("x");
});

test("↑ and ↓ move through the list", async () => {
  await show(QUIET);
  const row = screen.getByRole("button", { name: /builder-1, working/ });
  row.focus();
  fireEvent.keyDown(row, { key: "ArrowDown" });
  expect(document.activeElement?.getAttribute("aria-label")).toMatch(/^tester,/);
  expect(screen.getByTestId("panel-agent").textContent).toBe("tester");
  fireEvent.keyDown(document.activeElement!, { key: "ArrowUp" });
  expect(screen.getByTestId("panel-agent").textContent).toBe("builder-1");
});

test("⌘L returns from the terminal to the list; Escape stays in the terminal", async () => {
  await show(ASKING);
  const term = screen.getByTestId("term");
  term.focus();
  fireEvent.keyDown(term, { key: "Escape" });
  expect(document.activeElement).toBe(term);
  fireEvent.keyDown(term, { key: "l", metaKey: true });
  expect(document.activeElement).toBe(selectedRow());
});

test("Return on a row goes into the panel", async () => {
  await show(QUIET);
  const row = screen.getByRole("button", { name: /builder-1, working/ });
  row.focus();
  fireEvent.keyDown(row, { key: "Enter" });
  await flush();
  expect(document.activeElement).toBe(screen.getByTestId("term"));
});

test("Return on a row whose panel has a card goes to its first answer, not to a button beside the label or on the plan warning above it", async () => {
  real.card = true;
  await show(ASKING);
  const row = screen.getByRole("button", { name: /^planner,/ });
  row.focus();
  fireEvent.keyDown(row, { key: "Enter" });
  await flush();
  expect(document.activeElement).toBe(screen.getByRole("button", { name: "Behind a flag" }));
});

test("⌘3 selects the third agent; views are not on ⌘ digits", async () => {
  await show(ASKING);
  fireEvent.keyDown(window, { key: "3", metaKey: true });
  expect(screen.getByTestId("panel-agent").textContent).toBe("builder-1");
  expect(document.activeElement).toBe(selectedRow());
  fireEvent.keyDown(window, { key: "4", metaKey: true }); // no fourth agent
  expect(screen.queryByTestId("panel-terminals")).toBeNull();
  expect(screen.getByTestId("panel-agent").textContent).toBe("builder-1");
});

test("⌘1–⌘4 move the Board card, its open menu or the chosen cards that have focus; elsewhere they open an agent", async () => {
  await show(QUIET);
  real.on = true;
  const card = (id: string) => ({ id, title: `task ${id}`, role: null, status: "todo", by: "you", note: "", said: "", needs_you: false, moved_s: 0 });
  b.boardGet.mockResolvedValue({ team: "shop", title: "Retry", cards: [card("1"), card("2")], spend: null });
  b.boardMoveTell.mockResolvedValue({ told: "nobody" });
  fireEvent.click(screen.getByRole("button", { name: /^Board/ }));
  await flush();
  const press = async (key: string) => { fireEvent.keyDown(document.activeElement!, { key, metaKey: true }); await flush(); };
  screen.getByTestId("task-1").focus();
  await press("2");
  expect(b.boardMoveTell.mock.calls).toEqual([["shop", "1", "doing"]]);
  fireEvent.click(screen.getByRole("button", { name: "More for task 2" }));
  await press("3");
  expect(b.boardMoveTell).toHaveBeenLastCalledWith("shop", "2", "review");
  fireEvent.click(screen.getByTestId("task-1"), { metaKey: true });
  fireEvent.click(screen.getByRole("button", { name: "Move to…" }));
  await press("4");
  expect(b.boardMoveTell).toHaveBeenLastCalledWith("shop", "1", "done");
  expect(screen.queryByRole("toolbar")).toBeNull();
  real.on = false;
  (document.activeElement as HTMLElement).blur();
  await press("2");
  expect(screen.getByTestId("panel-agent").textContent).toBe("tester");
});

test("⌘3 in the reply field or the terminal types; it doesn't switch agents", async () => {
  await show(ASKING);
  const field = document.createElement("textarea");
  document.body.appendChild(field);
  field.focus();
  expect(fireEvent.keyDown(field, { key: "3", metaKey: true })).toBe(true); // not prevented: the field keeps it
  screen.getByTestId("term").focus();
  fireEvent.keyDown(screen.getByTestId("term"), { key: "3", metaKey: true });
  expect(screen.getByTestId("panel-agent").textContent).toBe("planner");
  field.remove();
});

test("⌘J goes to the next agent that needs you, wrapping", async () => {
  await show(ASKING);
  fireEvent.keyDown(window, { key: "j", metaKey: true });
  expect(screen.getByTestId("panel-agent").textContent).toBe("builder-4");
  fireEvent.keyDown(window, { key: "j", metaKey: true });
  expect(screen.getByTestId("panel-agent").textContent).toBe("planner");
});

test("⌘N and ⌘, open New team and Settings", async () => {
  const onSettings = vi.fn();
  b.teamMap.mockResolvedValue(ASKING);
  const onNewTeam = vi.fn();
  render(<Window team="shop" starting={[]} open={null} onNewTeam={onNewTeam} onNewTask={vi.fn()} onMerged={vi.fn()} onDiscarded={vi.fn()}
    onSettings={onSettings} pollMs={100000} />);
  await flush();
  fireEvent.keyDown(window, { key: "n", metaKey: true });
  fireEvent.keyDown(window, { key: ",", metaKey: true });
  expect([onNewTeam.mock.calls.length, onSettings.mock.calls.length]).toEqual([1, 1]);
});

test("⌘K opens from a text field; the palette filters and opens with Return", async () => {
  await show(ASKING);
  const field = document.createElement("input");
  document.body.appendChild(field);
  field.focus();
  fireEvent.keyDown(field, { key: "k", metaKey: true });
  const box = screen.getByRole("combobox");
  expect(document.activeElement).toBe(box);
  expect(screen.getAllByRole("option").find((o) => o.textContent?.startsWith("planner") && o.textContent.endsWith("⌘1"))).toBeInTheDocument();
  fireEvent.change(box, { target: { value: "BUILDER-1" } });
  expect(screen.getAllByRole("option").map((o) => o.textContent)).toEqual(["builder-1Working⌘3"]);
  fireEvent.keyDown(box, { key: "Enter" });
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.getByTestId("panel-agent").textContent).toBe("builder-1");
  field.remove();
});

test("the palette lists the views with their shortcuts and runs an action", async () => {
  await show(ASKING);
  fireEvent.keyDown(window, { key: "k", metaKey: true });
  const box = screen.getByRole("combobox");
  fireEvent.change(box, { target: { value: "board" } });
  expect(screen.getAllByRole("option").map((o) => o.textContent)).toEqual(["Board⌘⌥3"]);
  fireEvent.change(box, { target: { value: "activity" } });
  fireEvent.keyDown(box, { key: "Enter" });
  expect(screen.getByTestId("panel-activity")).toBeInTheDocument();
});

test("the palette's Answers send an open question's option with one Return", async () => {
  await show(ASKING);
  fireEvent.keyDown(window, { key: "k", metaKey: true });
  const box = screen.getByRole("combobox");
  fireEvent.change(box, { target: { value: "planner: 2" } });
  expect(screen.getAllByRole("option").map((o) => o.textContent)).toEqual(["planner: 2 To main"]);
  await act(async () => { fireEvent.keyDown(box, { key: "Enter" }); });
  expect(b.paneAct).toHaveBeenCalledWith({ team: "shop", role: "planner", fix: "q-Flag or main?", button: "b2" });
  expect(screen.getByTestId("panel-agent").textContent).toBe("planner");
});

test("the palette says what an agent asks, and names the team to stop without a shortcut", async () => {
  b.teamMap.mockResolvedValue(ASKING);
  const onStopTeam = vi.fn();
  render(<Window team="shop" starting={[]} open={null} onNewTeam={vi.fn()} onNewTask={vi.fn()} onMerged={vi.fn()} onDiscarded={vi.fn()} onStopTeam={onStopTeam} pollMs={100000} />);
  await flush();
  fireEvent.keyDown(window, { key: "k", metaKey: true });
  expect([...document.querySelectorAll(".palette-asks")].map((e) => e.textContent)).toEqual(["planner asks: Flag or main?", "builder-4 asks: Go?"]);
  const texts = screen.getAllByRole("option").map((o) => o.textContent);
  expect(texts).toContain("New team…⌘N");
  expect(texts).toContain("Stop shop…");
});

test("⌘⌥1–5 open the views", async () => {
  await show(ASKING);
  fireEvent.keyDown(window, { key: "¡", code: "Digit3", metaKey: true, altKey: true });
  expect(screen.getByTestId("panel-board")).toBeInTheDocument();
  fireEvent.keyDown(window, { key: "™", code: "Digit4", metaKey: true, altKey: true });
  expect(screen.getByTestId("panel-activity")).toBeInTheDocument();
  b.findingsList.mockResolvedValue({ findings: [], files_changed: false });
  await flush();
  fireEvent.keyDown(window, { key: "∞", code: "Digit5", metaKey: true, altKey: true });
  expect(selectedRow()?.textContent).toContain("Findings");
});

test("the button in the top bar hides the list, says who waits meanwhile, and the choice is kept", async () => {
  const bar = document.body.appendChild(document.createElement("div"));
  const { unmount } = await show(ASKING, "shop", bar);
  const list = () => document.querySelector<HTMLElement>(".window-list")!;
  expect(bar.textContent).toBe("");
  fireEvent.click(screen.getByRole("button", { name: "Hide the list" }));
  expect(list().hidden).toBe(true);
  expect(bar.textContent).toBe("2 agents need you");
  unmount();
  await show(ASKING, "shop", bar);
  expect(list().hidden).toBe(true);
  fireEvent.keyDown(window, { key: "s", code: "KeyS", metaKey: true, ctrlKey: true });
  expect(list().hidden).toBe(false);
  fireEvent.click(screen.getByRole("button", { name: "Hide the list" }));
  fireEvent.keyDown(window, { key: "l", code: "KeyL", metaKey: true }); // back to the list
  expect(list().hidden).toBe(false);
  bar.remove();
});

// ⌘⇧M, and the bar it shares with "Deliver now, keep my text"
const sendHeld = () => act(async () => { fireEvent.keyDown(window, { key: "m", code: "KeyM", metaKey: true, shiftKey: true }); });
const inBar = () => document.querySelector(".message-waiting-bar")?.textContent;
/** What VoiceOver hears: each live region with words. */
const heard = () => [...document.querySelectorAll("[role='status'], [role='alert']")].map((x) => x.textContent).filter(Boolean);
const WAITING = MAP({ panes: [pane("builder-1", { state: "asking", fix: Q("Go?"), waiting: { notes: [{ from: "planner", text: "Tests pass", at: "14:02" }], brief: false } })] });
const DELIVERED = "Delivered at 14:32. Your text is back in the prompt.";

test.each([["a message waits", WAITING], ["none waits any more", ASKING]])("⌘⇧M shows its line in the bar for 10 s, and says it once (%s)", async (_, map) => {
  vi.useFakeTimers();
  b.heldSendNow.mockResolvedValue({ sent: 1, at: "14:32", text: "back", detail: "" });
  await show(map);
  await sendHeld();
  expect(b.heldSendNow).toHaveBeenCalledExactlyOnceWith("shop", map.panes[0].role);
  expect(inBar()).toBe(DELIVERED);
  expect(heard()).toEqual([DELIVERED]);
  await act(async () => { await vi.advanceTimersByTimeAsync(9_900); });
  expect(inBar()).toBe(DELIVERED);
  await act(async () => { await vi.advanceTimersByTimeAsync(200); });
  expect(inBar() ?? "").not.toContain("Delivered");
  vi.useRealTimers();
});

test("⌘⇧M with no message waiting says so in the bar", async () => {
  b.heldSendNow.mockResolvedValue({ sent: 0, at: "14:32", text: null, detail: "" });
  await show(ASKING);
  await sendHeld();
  expect(inBar()).toBe("No messages are waiting.");
  expect(heard()).toEqual(["No messages are waiting."]);
});

test.each([["a message waits", WAITING], ["none waits", ASKING]])("⌘⇧M shows what keeps the messages, in one place (%s)", async (_, map) => {
  b.heldSendNow.mockResolvedValue({ sent: 0, at: "14:32", text: null, detail: "Answer `planner`'s question first." });
  await show(map);
  await sendHeld();
  expect(inBar()).toContain("Answer planner's question first.");
  expect(screen.getAllByText(/question first/)).toHaveLength(1);
  expect(heard()).toEqual(["Answer planner's question first."]);
});

test("⌘⇧M and Deliver now don't run at the same time", async () => {
  b.heldSendNow.mockReturnValue(new Promise(() => {}));
  await show(MAP({ panes: [{ ...WAITING.panes[0], state: "idle", fix: null }] }));
  fireEvent.click(screen.getByRole("button", { name: /^builder-1,/ }));
  await sendHeld();
  expect(screen.getByRole("button", { name: "Deliver now, keep my text" })).toBeDisabled();
  await sendHeld();
  expect(b.heldSendNow).toHaveBeenCalledOnce();
});

test("⌘⇧M does nothing while a review covers the bar", async () => {
  await show(ASKING);
  fireEvent.click(screen.getByRole("button", { name: "Review changes" }));
  await sendHeld();
  expect(b.heldSendNow).not.toHaveBeenCalled();
});

test("escape closes the palette and restores focus", async () => {
  await show(ASKING);
  const row = screen.getByRole("button", { name: /builder-1, working/ });
  row.focus();
  fireEvent.keyDown(row, { key: "k", metaKey: true });
  fireEvent.keyDown(screen.getByRole("combobox"), { key: "Escape" });
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(document.activeElement).toBe(row);
});

test("⌘L does nothing while a sheet is open on top", async () => {
  await show(ASKING);
  const sheet = document.createElement("div");
  sheet.setAttribute("role", "dialog");
  sheet.setAttribute("aria-modal", "true");
  const field = document.createElement("input");
  sheet.appendChild(field);
  document.body.appendChild(sheet);
  field.focus();
  fireEvent.keyDown(field, { key: "l", metaKey: true });
  expect(document.activeElement).toBe(field);
  sheet.remove();
});

test("with no team, other teams' work to review is polled, not read once", async () => {
  vi.useFakeTimers();
  try {
    b.reviewWaiting.mockResolvedValue([]);
    render(<Window team={null} starting={[]} open={null} onNewTeam={vi.fn()} onNewTask={vi.fn()} onMerged={vi.fn()} onDiscarded={vi.fn()} pollMs={5000} />);
    await act(async () => {});
    expect(b.reviewWaiting).toHaveBeenCalledTimes(1);
    await act(async () => { vi.advanceTimersByTime(5000); });
    expect(b.reviewWaiting).toHaveBeenCalledTimes(2);
  } finally {
    vi.useRealTimers();
  }
});

test("announces a fix outcome politely", async () => {
  const { rerender, props } = await show(MAP({ panes: [pane("builder-3", { state: "stuck" })], done: [fixRow("builder-3", "checking", "14:22")] }));
  const now = new Date();
  const hhmm = `${String(now.getHours()).padStart(2, "0")}:${String(now.getMinutes()).padStart(2, "0")}`;
  b.teamMap.mockResolvedValue(MAP({ panes: [pane("builder-3")], done: [fixRow("builder-3", "fixed", "14:22", { outcome_at: hhmm })] }));
  rerender(<Window {...props} pollMs={100001} />);
  await flush();
  const live = screen.getByRole("status");
  expect(live.getAttribute("aria-live")).toBe("polite");
  expect(live.textContent).toContain("builder-3: Fixed by Assieme");
  expect(screen.getByText(`Fixed by Assieme at ${hhmm}`)).toBeInTheDocument();
});

test("a new needs-you row is announced", async () => {
  const { rerender, props } = await show(QUIET);
  b.teamMap.mockResolvedValue(MAP({ panes: [pane("builder-1", { state: "asking", fix: Q("Go?") }), pane("tester", { state: "idle" })] }));
  rerender(<Window {...props} pollMs={100001} />);
  await flush();
  expect(screen.getByRole("status").textContent).toContain("builder-1 needs you");
});

test("selecting a fixed row puts its line back to normal", async () => {
  const now = new Date();
  const hhmm = `${String(now.getHours()).padStart(2, "0")}:${String(now.getMinutes()).padStart(2, "0")}`;
  await show(MAP({ panes: [pane("builder-3", { detail: "Editing" })], done: [fixRow("builder-3", "fixed", "14:22", { outcome_at: hhmm })] }));
  expect(screen.getByText(`Fixed by Assieme at ${hhmm}`)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: /^builder-3,/ }));
  expect(screen.queryByText(`Fixed by Assieme at ${hhmm}`)).toBeNull();
});

test("Review opens in the panel; Back returns to the agent; a merge closes it", async () => {
  b.reviewWaiting.mockResolvedValue([{ team: "shop", project: "/p", role: "tester", branch: "b", ahead: 3 }]);
  const { props } = await show(QUIET);
  fireEvent.click(screen.getByRole("button", { name: /tester, done/ }));
  fireEvent.click(screen.getByRole("button", { name: "Review changes" }));
  expect(screen.getByTestId("panel-review").textContent).toContain("review of tester from tester");
  fireEvent.click(screen.getByRole("button", { name: "back" }));
  expect(screen.getByTestId("panel-agent").textContent).toContain("tester");
  fireEvent.click(screen.getByRole("button", { name: "Review changes" }));
  fireEvent.click(screen.getByRole("button", { name: "merge" }));
  expect(props.onMerged).toHaveBeenCalledWith(expect.objectContaining({ role: "tester" }), "shop");
  expect(screen.queryByTestId("panel-review")).toBeNull();
});

test("no team running: a team stopped before the update has only Start fresh, and the panel offers to start one", async () => {
  b.reviewWaiting.mockResolvedValue([{ team: "website", project: "/w", role: "docs-writer", branch: "b", ahead: 2 }]);
  b.recentTeams.mockResolvedValue({ teams: [{ name: "shop", project: "/p", task: null, stopped_at: "12:40", minutes: 192, tasks_done: 3 }] });
  b.teamStartAgain.mockResolvedValue({ team: "shop" });
  const { props } = await show(MAP(), null);
  expect(screen.queryByRole("button", { name: /Team overview/ })).toBeNull(); // no views without a team
  expect(screen.getByText("Recent teams")).toBeInTheDocument();
  expect(screen.getByText("Stopped at 12:40")).toBeInTheDocument();
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Start fresh" })); });
  expect(b.teamStartAgain).toHaveBeenCalledWith("shop");
  expect(screen.queryByRole("button", { name: "Bring back" })).toBeNull();
  expect(screen.queryByRole("button", { name: "More for shop" })).toBeNull();
  expect(screen.getByRole("heading", { name: "Start a team" })).toBeInTheDocument();
  expect(screen.getByText(/fixes\s+problems on its own while they work\.$/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "New team" }));
  expect(props.onNewTeam).toHaveBeenCalled();
  expect(screen.getByText("To review · 1")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Review in order ›" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "docs-writer, website, 2 changes to review" }));
  expect(screen.getByTestId("panel-review").textContent).toContain("review of docs-writer");
});

/** Help › Getting started, with these steps ticked. */
const askGettingStarted = (done: string[]) => {
  let help = () => {};
  b.getSettings.mockResolvedValue({ getting_started_done: done });
  b.setSetting.mockResolvedValue({});
  b.onGettingStarted.mockImplementation(async (run: () => void) => { help = run; return () => {}; });
  return () => act(async () => help());
};

test("Help › Getting started shows its card with no team running, and its first step opens New team", async () => {
  const help = askGettingStarted([]);
  const { props } = await show(MAP(), null);
  expect(screen.queryByRole("region", { name: "Getting started" })).toBeNull();
  await help();
  fireEvent.click(within(screen.getByRole("region", { name: "Getting started" })).getByRole("button", { name: /Start your first team/ }));
  expect(props.onNewTeam).toHaveBeenCalled();
});

test.each([["with a team", "shop"], ["with no team running", null]])("Help › Getting started tells the shell, which closes what covers the card: %s", async (_, team) => {
  const help = askGettingStarted([]);
  b.teamMap.mockResolvedValue(QUIET);
  const onHelp = vi.fn();
  render(<Window team={team} starting={[]} open={null} onNewTeam={vi.fn()} onNewTask={vi.fn()} onMerged={vi.fn()} onDiscarded={vi.fn()} pollMs={100000} onHelp={onHelp} />);
  await flush();
  await help();
  expect(onHelp).toHaveBeenCalledTimes(1);
});

test("Help › Getting started shows its card for a team Assieme only watches", async () => {
  const help = askGettingStarted(["first_team"]);
  await show(MAP({ found: true, run_by_assieme: false, panes: [pane("builder-1")] }));
  expect(screen.queryByRole("region", { name: "Getting started" })).toBeNull();
  await help();
  expect(screen.getByRole("region", { name: "Getting started" })).toBeInTheDocument();
});

test("Help › Getting started brings back the list a full-size terminal hides", async () => {
  const help = askGettingStarted(["first_team"]);
  await show(ASKING);
  fireEvent.click(screen.getByRole("button", { name: "Open full size" }));
  expect(screen.queryByRole("region", { name: "Getting started" })).toBeNull();
  await help();
  expect(screen.getByRole("region", { name: "Getting started" })).toBeInTheDocument();
});

test("Getting started's Claude Code step opens Settings at other apps, not at its first page", async () => {
  askGettingStarted(["first_team"]);
  const { props, rerender } = await show(QUIET);
  const calls = { onOtherApps: vi.fn(), onSettings: vi.fn() };
  rerender(<Window {...props} {...calls} />);
  const step = () => screen.queryByRole("button", { name: /Steer the team from Claude Code/ });
  if (!step()) fireEvent.click(screen.getByRole("button", { name: "Getting started 1 of 7" })); // folded in a short window
  fireEvent.click(step()!);
  expect([calls.onOtherApps.mock.calls.length, calls.onSettings.mock.calls.length]).toEqual([1, 0]);
});

const CUT = { team: "proj", cause: "mac_restart" as const, live: 0, agents: [{ role: "lead", was: "working" as const, then: "carry_on" as const, unsaved: false, problem: null }] };

test("no team running: Review in order goes through the stopped teams' work, one team after another", async () => {
  b.reviewWaiting.mockResolvedValue([{ team: "shop", role: "builder", ahead: 1, at: 20 }, { team: "docs", role: "writer", ahead: 2, at: 5 }, { team: "shop", role: "tester", ahead: 3, at: 10 }]);
  await show(MAP(), null);
  fireEvent.click(screen.getByRole("button", { name: "Review in order ›" }));
  for (const role of ["tester", "builder", "writer"]) {
    expect(screen.getByTestId("panel-review").textContent).toContain(`review of ${role}`);
    expect(document.querySelector(".list-row.selected")!.textContent).toContain(role);
    await act(async () => { fireEvent.click(screen.getByRole("button", { name: "merge" })); });
  }
  expect(screen.queryByTestId("panel-review")).toBeNull();
});

test("no team running and one was cut off: its offer takes the place of Start a team, with the work to review in the list", async () => {
  b.reviewWaiting.mockResolvedValue([{ team: "website", project: "/w", role: "docs-writer", branch: "b", ahead: 2 }]);
  const { props, rerender } = await show(MAP(), null);
  rerender(<Window {...props} cutOff={[CUT]} />);
  await flush();
  expect(screen.queryByRole("heading", { name: "Start a team" })).toBeNull();
  expect(document.querySelector(".window-panel")!.textContent).toMatch(/^proj stopped when your Mac restarted\..*Bring the team backStart freshLeave it stopped$/);
  expect(document.querySelector(".window-list")!.textContent).toContain("To review · 1docs-writerwebsite, 2\u00a0changes\u00a0›");
});

test("VoiceOver is told why an agent can't return after each try, though the offer leaves while the team starts", async () => {
  const { props, rerender } = await show(MAP(), null);
  const lost = { ...CUT, live: 1, agents: [{ ...CUT.agents[0], role: "reviewer", problem: { text: "Codex isn't installed.", fresh: false } }] };
  b.teamBringBack.mockResolvedValue({ team: "proj" });
  const line = document.querySelector(".window > .sr-only")!; // there before its words, or they are not spoken
  expect(line).toHaveAttribute("role", "status");
  rerender(<Window {...props} cutOff={[CUT]} />);
  real.on = true; // the agent's own card tries again
  b.getSettings.mockResolvedValue({ fixes: {} });
  b.teamTask.mockResolvedValue({ task: null });
  b.teamTimeline.mockResolvedValue({ roles: [], handovers: [] });
  for (const name of ["Bring the team back", "Try again"]) {
    await act(async () => { fireEvent.click(screen.getByRole("button", { name })); });
    rerender(<Window {...props} team="proj" cutOff={[]} />);
    await flush();
    expect(line.textContent).toBe("");
    rerender(<Window {...props} team="proj" cutOff={[lost]} />);
    await flush();
    expect(line.textContent).toBe("reviewer: Codex isn't installed.");
  }
  expect(document.contains(line)).toBe(true);
});

test("a team left stopped moves to Recent teams at once", async () => {
  const { props, rerender } = await show(MAP(), null);
  rerender(<Window {...props} cutOff={[CUT]} />);
  await flush();
  expect(screen.queryByText("Recent teams")).toBeNull();
  b.recentTeams.mockResolvedValue({ teams: [{ name: "proj", project: "/p", task: null, stopped_at: "12:40", minutes: 5, tasks_done: 0 }] });
  rerender(<Window {...props} cutOff={[]} />);
  await flush();
  expect(screen.getByText("Recent teams")).toBeInTheDocument();
  expect(screen.getByRole("heading", { name: "Start a team" })).toBeInTheDocument();
});

test("another team runs: the offer is a strip above its panel, also while its map loads", async () => {
  const { props, rerender } = await show(ASKING);
  rerender(<Window {...props} cutOff={[CUT]} />);
  expect(document.querySelector(".window-panel")!.firstElementChild!.textContent).toContain("proj stopped when your Mac restarted.");
  expect(screen.getByTestId("panel-agent")).toBeInTheDocument();
  b.teamMap.mockReturnValue(new Promise(() => {}));
  rerender(<Window {...props} team="other" cutOff={[CUT]} />);
  await flush();
  expect(screen.getByText("Opening other…")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Bring the team back" })).toBeInTheDocument();
});

test("without a team, one just started is opening, not an empty window", async () => {
  const { props, rerender } = await show(ASKING, null);
  expect(screen.getByText("Start a team")).toBeInTheDocument();
  rerender(<Window {...props} opening="shop" cutOff={[CUT]} />);
  expect(screen.getByText("Opening shop…")).toBeInTheDocument();
  expect(screen.queryByText("Start a team")).toBeNull();
  expect(screen.queryByRole("button", { name: "Bring the team back" })).toBeNull(); // it is the one coming back
  rerender(<Window {...props} team="shop" />);
  await flush();
  expect(screen.queryByText("Opening shop…")).toBeNull();
});

test("Recent teams: Clear recent teams asks first; Keep the list keeps it, Clear recent teams empties it", async () => {
  b.recentTeams.mockResolvedValue({ teams: [{ name: "shop", project: "/p", task: null, stopped_at: "12:40", minutes: 5, tasks_done: 1 },
    { name: "docs", project: "/d", task: null, stopped_at: "09:10 on 28 Nov", minutes: 5, tasks_done: 0 }] });
  b.clearRecentTeams.mockResolvedValue({ teams: [] });
  await show(MAP(), null);
  fireEvent.click(screen.getByRole("button", { name: "Clear recent teams" }));
  screen.getByText("The 2 teams leave this list. Their copies, branches and changes to review stay.");
  fireEvent.click(screen.getByRole("button", { name: "Keep the list" }));
  expect(b.clearRecentTeams).not.toHaveBeenCalled();
  expect(screen.getByText("Stopped at 09:10 on 28 Nov")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Clear recent teams" }));
  await act(async () => { fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Clear recent teams" })); });
  expect(b.clearRecentTeams).toHaveBeenCalled();
  expect(screen.queryByText("Recent teams")).toBeNull();
});

test("Recent teams: a Start fresh that fails says why", async () => {
  b.recentTeams.mockResolvedValue({ teams: [{ name: "shop", project: "/p", task: null, stopped_at: "12:40", minutes: 5, tasks_done: 1 }] });
  b.teamStartAgain.mockRejectedValue(new Error("Not available yet."));
  await show(MAP(), null);
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Start fresh" })); });
  expect(screen.getByRole("alert").textContent).toBe("Not available yet.");
  expect(screen.getByText("Stopped at 12:40")).toBeInTheDocument();
});

test("a stopped team's Start fresh that fails shows why in the panel", async () => {
  await show(MAP({ stopped: true, panes: [pane("a", { state: "exited" })], run: { minutes: 5, fixed: 0, tasks_done: 0, stopped_at: "12:40" } }));
  b.teamStartAgain.mockRejectedValue(new Error("The project folder was moved."));
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Start fresh" })); });
  expect(screen.getByRole("alert").textContent).toBe("The project folder was moved.");
});

const RECENT = (over: object) => ({ name: "shop", project: "/p", task: null, stopped_at: "14:40", minutes: 5, tasks_done: 1, bring_back: true, ...over });
test("Recent teams: Bring back returns a team, Start fresh is in its menu, and its row says what waits", async () => {
  b.recentTeams.mockResolvedValue({ teams: [RECENT({ asks: ["planner"] }), RECENT({ name: "docs", asks: ["a", "b"] }), RECENT({ name: "api" })] });
  b.teamBringBack.mockResolvedValue({ team: "shop" });
  b.teamStartAgain.mockResolvedValue({ team: "shop" });
  const { props, rerender } = await show(MAP(), null);
  const onCutOffStarted = vi.fn();
  rerender(<Window {...props} onCutOffStarted={onCutOffStarted} />);
  const rows = () => [...document.querySelectorAll<HTMLElement>(".recent-team")];
  expect(rows()[0].textContent).toContain("Stopped at 14:40. planner will ask its question again");
  expect(rows()[1].textContent).toContain("a and b will ask their questions again");
  expect(rows()[2].textContent).toMatch(/Stopped at 14:40$/);
  await act(async () => { fireEvent.click(within(rows()[0]).getByRole("button", { name: "Bring back" })); });
  expect(b.teamBringBack).toHaveBeenCalledExactlyOnceWith("shop");
  expect(onCutOffStarted).toHaveBeenCalledExactlyOnceWith("shop");
  fireEvent.click(screen.getByRole("button", { name: "More for shop" }));
  expect(screen.getAllByRole("menuitem").map((i) => i.textContent)).toEqual(["Bring back Agents return to their conversations and edits", "Start fresh The same team and task, with new conversations"]);
  await act(async () => { fireEvent.click(screen.getByRole("menuitem", { name: /^Start fresh/ })); });
  expect(b.teamStartAgain).toHaveBeenCalledExactlyOnceWith("shop");
  // a team that starts is no longer a recent one
  rerender(<Window {...props} starting={[{ team: "shop", project: "/p", roles: [], error: null, done: false }]} />);
  expect(rows().map((r) => r.querySelector("code")!.textContent)).toEqual(["docs", "api"]);
});

test("a stopped team that can return: New team first, then Bring back and Start fresh, all in view", async () => {
  await show(MAP({ stopped: true, panes: [pane("a", { state: "exited", can_return: true }), pane("b", { state: "exited" })], run: { minutes: 5, fixed: 0, tasks_done: 0, stopped_at: "12:40" } }));
  b.teamBringBack.mockResolvedValue({ team: "shop" });
  b.teamStartAgain.mockResolvedValue({ team: "shop" });
  expect([...document.querySelectorAll(".panel-empty-buttons button")].map((x) => x.textContent)).toEqual(["New team", "Bring back", "Start fresh"]);
  expect(screen.getByRole("button", { name: "New team" }).className).toContain("ui-key-primary");
  expect(screen.getByText(/^Bring back continues their conversations\./).textContent).toMatch(/Start fresh gives the same task to new ones\.$/);
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Bring back" })); });
  expect(b.teamBringBack).toHaveBeenCalledExactlyOnceWith("shop");
  expect(b.teamStartAgain).not.toHaveBeenCalled();
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Start fresh" })); });
  expect(b.teamStartAgain).toHaveBeenCalledExactlyOnceWith("shop");
});

test("a stopped team: the panel says when it stopped, and its run once", async () => {
  const { props } = await show(MAP({ stopped: true, panes: [pane("a", { state: "exited" }), pane("b", { state: "exited" })],
    run: { minutes: 192, fixed: 4, tasks_done: 3, stopped_at: "12:40" } }));
  expect(screen.getByText("2 agents · Ran 3 h 12 min · Assieme fixed 4 problems · 3 tasks done")).toBeInTheDocument();
  expect(screen.getByRole("heading", { name: "shop stopped at 12:40." })).toBeInTheDocument();
  expect(document.querySelectorAll(".stopped-band .musician.stopped")).toHaveLength(2);
  expect(screen.queryByRole("button", { name: "Bring back" })).toBeNull(); // no agent can return
  expect(screen.getByText("Start fresh gives the same task to new conversations.")).toBeInTheDocument();
  b.teamStartAgain.mockResolvedValue({ team: "shop" });
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Start fresh" })); });
  expect(b.teamStartAgain).toHaveBeenCalledWith("shop");
  fireEvent.click(screen.getByRole("button", { name: "New team" }));
  expect(props.onNewTeam).toHaveBeenCalled();
});

const STOPPED = (tasks_done: number) => MAP({ stopped: true, panes: [pane("a", { state: "exited" })], run: { minutes: 5, fixed: 0, tasks_done, stopped_at: "12:40" } });

test("a stopped team that finished a task: links to star Assieme and to give feedback", async () => {
  await show(STOPPED(3));
  fireEvent.click(screen.getByRole("button", { name: "Star it on GitHub" }));
  expect(b.openLink).toHaveBeenLastCalledWith("https://github.com/MoatCast/assieme");
  fireEvent.click(screen.getByRole("button", { name: "Report a problem or give feedback" }));
  expect(b.openLink).toHaveBeenLastCalledWith("https://github.com/MoatCast/assieme/issues/new/choose");
});

test("a stopped team that finished no task is not asked for a star, only for feedback", async () => {
  await show(STOPPED(0));
  expect(screen.getByRole("button", { name: "Report a problem or give feedback" })).toBeInTheDocument();
  expect(screen.queryByText(/Enjoying Assieme/)).toBeNull();
  expect(screen.queryByRole("button", { name: "Star it on GitHub" })).toBeNull();
});

test("Don't show again hides the star and feedback line at once, and for every team after it", async () => {
  const { unmount } = await show(STOPPED(3));
  fireEvent.click(screen.getByRole("button", { name: "Don’t show again" }));
  expect(screen.queryByRole("button", { name: "Report a problem or give feedback" })).toBeNull();
  unmount();
  await show(STOPPED(3), "docs");
  expect(screen.getByRole("heading", { name: "docs stopped at 12:40." })).toBeInTheDocument();
  expect(screen.queryByText(/Enjoying Assieme/)).toBeNull();
  expect(screen.queryByRole("button", { name: "Report a problem or give feedback" })).toBeNull();
});

test("a stopped team lists its own work waiting in the agents' copies, with Review, and leaves out what it has none of", async () => {
  b.reviewWaiting.mockResolvedValue([{ team: "shop", role: "builder", ahead: 1 }, { team: "other", role: "writer", ahead: 2 }]);
  await show(MAP({ stopped: true, panes: [pane("builder", { state: "exited" })], run: { minutes: 3, fixed: 0, tasks_done: 0, stopped_at: "15:50" } }));
  expect(screen.getByText("1 agent · Ran 3 min")).toBeInTheDocument();
  expect(viewCount("Findings")).not.toBe("None yet"); // a stopped team finds no more
  expect(document.querySelector(".stopped-work")!.textContent).toBe("builder, 1 change to reviewReview ›"); // another team's work isn't this team's
  fireEvent.click(screen.getByRole("button", { name: "Review builder" }));
  expect(screen.getByTestId("panel-review").textContent).toContain("review of builder");
});

test("a stopped team's review, chosen in the team menu, opens over the team shown, which stays", async () => {
  b.reviewWaiting.mockResolvedValue([{ team: "other", role: "writer", ahead: 2 }]);
  const { rerender, props } = await show(QUIET);
  const onWaiting = vi.fn();
  rerender(<Window {...props} onWaiting={onWaiting} pollMs={100001} />);
  await flush();
  expect(onWaiting).toHaveBeenLastCalledWith([{ team: "other", role: "writer", ahead: 2 }]);
  rerender(<Window {...props} open={{ team: "other", role: "writer", view: "review", nonce: 1 }} pollMs={100001} />);
  await flush();
  expect(screen.getByTestId("panel-review").textContent).toContain("review of writer");
  expect(screen.getByRole("button", { name: /builder-1, working/ })).toBeInTheDocument();
});

test("an unreachable machine keeps the rows, hollow, and says when it went", async () => {
  const away = { name: "Mac mini", target: "mini", state: "unreachable" as const, since_ms: new Date(2026, 10, 20, 14, 2).getTime() };
  await show(MAP({ unreachable: away, panes: [pane("a"), pane("b", { state: "idle" })] }));
  expect(screen.getByText("Reconnecting to Mac mini…")).toBeInTheDocument();
  expect(document.querySelector(".agent-list.stale")).toBeTruthy(); // every row hollow
  expect(document.querySelectorAll(".agent-list .list-row.agent")).toHaveLength(2);
  expect(screen.getByText("Since 14:02. Assieme keeps trying and reconnects as soon as Mac mini is back. You can answer and make changes when it is back.")).toBeInTheDocument();
});

test("offline: the last map stays at full strength, and the panel says so", async () => {
  const { rerender, props } = await show(QUIET);
  b.teamMap.mockRejectedValue("cannot reach /Users/me/.local/state/assieme/brain.sock: Connection refused (os error 61)");
  rerender(<Window {...props} pollMs={100001} />);
  await flush();
  expect(screen.getByRole("button", { name: /builder-1, working/ })).toBeInTheDocument();
  expect(screen.getByText("Reconnecting…")).toBeInTheDocument();
  b.teamMap.mockResolvedValue(QUIET);
  rerender(<Window {...props} pollMs={100002} />);
  await flush();
  expect(screen.queryByText("Reconnecting…")).toBeNull();
});

test("a slow brain keeps the last view and never says Reconnecting", async () => { // suggestion §6
  const { rerender, props } = await show(QUIET);
  for (const [i, error] of ["team.map timed out", "no such team"].entries()) {
    b.teamMap.mockRejectedValue(error);
    rerender(<Window {...props} pollMs={100001 + i} />);
    await flush();
    expect(screen.getByRole("button", { name: /builder-1, working/ })).toBeInTheDocument();
    expect(screen.queryByText("Reconnecting…")).toBeNull();
  }
});

test("a link from outside selects its agent once the team's map is in", async () => {
  b.teamMap.mockResolvedValue(QUIET);
  const props = { team: "shop", starting: [], open: { team: "shop", role: "tester", view: null, nonce: 1 }, onNewTeam: vi.fn(), onNewTask: vi.fn(),
    onMerged: vi.fn(), onDiscarded: vi.fn(), boardKey: 0, pollMs: 100000 };
  const { rerender } = render(<Window {...props} />);
  await flush();
  expect(screen.getByTestId("panel-agent").textContent).toBe("tester");
  fireEvent.click(screen.getByRole("button", { name: /builder-1, working/ }));
  rerender(<Window {...props} pollMs={100001} />); // the same link does not take the selection back
  await flush();
  expect(screen.getByTestId("panel-agent").textContent).toBe("builder-1");
  rerender(<Window {...props} open={{ team: "shop", role: "tester", view: "review", nonce: 2 }} />);
  await flush();
  expect(screen.getByTestId("panel-review").textContent).toContain("review of tester");
});

test("a link to an agent that is not there falls back to the team's own rule", async () => {
  b.teamMap.mockResolvedValue(ASKING);
  render(<Window team="shop" starting={[]} open={{ team: "shop", role: "ghost", view: null, nonce: 1 }} onNewTeam={vi.fn()} onNewTask={vi.fn()}
    onMerged={vi.fn()} onDiscarded={vi.fn()} pollMs={100000} />);
  await flush();
  expect(screen.getByTestId("panel-agent").textContent).toBe("planner");
});

test("Open full size really hides the list: author CSS must not undo [hidden]", async () => {
  const style = document.createElement("style");
  style.textContent = windowCss;
  document.head.append(style);
  const list = document.body.appendChild(document.createElement("div"));
  list.className = "window-list";
  list.hidden = true;
  expect(getComputedStyle(list).display).toBe("none");
  style.remove();
  list.remove();
});

test("a link names its team: another team's review opens for that team, and a same-named agent here is not selected", async () => {
  b.teamMap.mockResolvedValue(MAP({ panes: [pane("builder-1"), pane("tester", { state: "idle" })] }));
  const base = { team: "shop", starting: [], onNewTeam: vi.fn(), onNewTask: vi.fn(), onMerged: vi.fn(), onDiscarded: vi.fn(), pollMs: 100000 };
  const { rerender } = render(<Window {...base} open={{ team: "website", role: "builder-1", view: "review", nonce: 1 }} />);
  await flush();
  expect(screen.getByTestId("panel-review").textContent).toContain("review of builder-1");
  expect(screen.getByTestId("panel-review").getAttribute("data-team")).toBe("website");
  rerender(<Window {...base} open={{ team: "website", role: "builder-1", view: null, nonce: 2 }} />);
  await flush();
  expect(screen.queryByTestId("panel-agent")).toBeNull(); // shop's builder-1 is another agent
});

test("a team switch closes a review and leaves full size", async () => {
  b.reviewWaiting.mockResolvedValue([{ team: "shop", project: "/p", role: "tester", branch: "b", ahead: 3 }]);
  const { rerender, props } = await show(QUIET);
  fireEvent.click(screen.getByRole("button", { name: /tester, done/ }));
  fireEvent.click(screen.getByRole("button", { name: "Review changes" }));
  b.teamMap.mockResolvedValue(MAP({ team: "other", panes: [pane("tester", { state: "idle" })] }));
  rerender(<Window {...props} team="other" />);
  await flush();
  expect(screen.queryByTestId("panel-review")).toBeNull();
});

test("only today's fixes count: yesterday's fix at this minute is not 'Fixed by Assieme'", async () => {
  const now = new Date();
  const hhmm = `${String(now.getHours()).padStart(2, "0")}:${String(now.getMinutes()).padStart(2, "0")}`;
  const yesterday = new Date(now); yesterday.setDate(now.getDate() - 1);
  await show(MAP({ panes: [pane("builder-3", { detail: "Editing" })],
    done: [fixRow("builder-3", "fixed", hhmm, { outcome_at: hhmm, day: dayKey(yesterday) })] }));
  expect(screen.queryByText(`Fixed by Assieme at ${hhmm}`)).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: /^builder-3,/ }));
  expect(screen.getByTestId("panel-agent").getAttribute("data-fixes")).toBe("0");
});

test("All terminals counts only the terminals it can show", async () => {
  await show(MAP({ panes: [pane("a"), pane("b", { reachable: false }), pane("c", { state: "exited" })] }));
  expect(screen.getByRole("button", { name: /All terminals/ }).textContent).toContain("1 running");
});

test("after a merge stops the agent, the panel moves to Team overview", async () => {
  b.reviewWaiting.mockResolvedValue([{ team: "shop", project: "/p", role: "tester", branch: "b", ahead: 1 }]);
  const { rerender, props } = await show(QUIET);
  fireEvent.click(screen.getByRole("button", { name: /tester, done/ }));
  fireEvent.click(screen.getByRole("button", { name: "Review changes" }));
  fireEvent.click(screen.getByRole("button", { name: "merge" }));
  b.teamMap.mockResolvedValue(MAP({ panes: [pane("builder-1")] })); // the merge archived tester's copy: it has gone
  rerender(<Window {...props} pollMs={100001} />);
  await flush();
  expect(screen.getByTestId("panel-overview")).toBeInTheDocument();
});

test("after a merge the panel goes on to the next change in merge order, and Undo brings the merged agent back (bugs 59, 60)", async () => {
  b.reviewWaiting.mockResolvedValue([{ team: "shop", project: "/p", role: "tester", branch: "b", ahead: 1 }, { team: "shop", project: "/p", role: "docs", branch: "c", ahead: 2 }]);
  const { rerender, props } = await show(MAP({ panes: [pane("tester", { state: "idle" }), pane("docs", { state: "idle" })] }));
  fireEvent.click(screen.getByRole("button", { name: "Review in order ›" }));
  const first = screen.getByTestId("panel-agent").textContent!.replace(/\W/g, "");
  const second = first === "tester" ? "docs" : "tester";
  fireEvent.click(screen.getByRole("button", { name: "Review changes" }));
  fireEvent.click(screen.getByRole("button", { name: "merge" }));
  expect(screen.getByTestId("panel-agent").textContent).toBe(second);
  rerender(<Window {...props} pollMs={100001} undone={{ role: first, nonce: 1 }} />);
  await flush();
  expect(screen.getByTestId("panel-agent").textContent).toBe(first);
});

test("Activity's last time says the day when it isn't today", () => {
  const cases: [string | null, string | null, string][] = [
    ["20:33", "2026-11-21", "Last at 20:33"],
    ["20:33", "2026-11-08", "Last on 8 Nov"],
    ["20:33", null, "Last at 20:33"],
    [null, "2026-11-08", ""],
  ];
  for (const [at, day, want] of cases) expect(lastActivity(at, day, "2026-11-21")).toBe(want);
});

test("until the first map answers, the window says it is opening the team", async () => {
  b.teamMap.mockReturnValue(new Promise(() => {}));
  render(<Window team="shop" starting={[]} open={null} onNewTeam={vi.fn()} onNewTask={vi.fn()} onMerged={vi.fn()} onDiscarded={vi.fn()}
    boardKey={0} pollMs={100000} />);
  await flush();
  expect(screen.getAllByRole("status").map((x) => x.textContent)).toEqual(["Opening shop…", ""]); // and VoiceOver's own line
});

// The follow-up mark (Paper "Follow-up mark")
const flag = (role: string) => screen.getByRole("button", { name: `Mark ${role} for follow-up` });
const marked = (role: string) => flag(role).getAttribute("aria-pressed") === "true";

test("a mark stays through selecting the agent, another team and a restart, until the person removes it", async () => {
  const { rerender, props, unmount } = await show(QUIET);
  fireEvent.click(flag("tester"));
  expect(marked("tester")).toBe(true);
  expect(screen.getByTestId("panel-overview")).toBeInTheDocument(); // marking doesn't open the agent
  fireEvent.click(screen.getByRole("button", { name: /^tester, done/ }));
  expect(marked("tester")).toBe(true);
  b.teamMap.mockResolvedValue(MAP({ team: "docs", panes: [pane("tester", { state: "idle" })] }));
  rerender(<Window {...props} team="docs" />);
  await flush();
  expect(marked("tester")).toBe(false); // another team's agent of the same name
  unmount();
  await show(QUIET);
  expect(marked("tester")).toBe(true);
  expect(marked("builder-1")).toBe(false);
  fireEvent.click(flag("tester"));
  expect(marked("tester")).toBe(false);
});

test("⌘⇧L in the terminal marks the open agent, says so and stays in the terminal; again removes the mark", async () => {
  await show(ASKING);
  const term = screen.getByTestId("term");
  term.focus();
  fireEvent.keyDown(term, { key: "L", code: "KeyL", metaKey: true, shiftKey: true });
  expect(marked("planner")).toBe(true);
  expect(screen.getByText("planner is marked for follow-up")).toBeInTheDocument();
  expect(document.activeElement).toBe(term);
  fireEvent.keyDown(term, { key: "L", code: "KeyL", metaKey: true, shiftKey: true });
  expect(marked("planner")).toBe(false);
  expect(screen.getByText("planner is no longer marked")).toBeInTheDocument();
});

test("“2 marked ›” opens the next marked agent, wrapping, and leaves out one that left the team", async () => {
  localStorage.setItem("assieme.marks.shop", JSON.stringify(["builder-1", "gone", "planner"]));
  await show(ASKING); // opens on planner
  const next = screen.getByRole("button", { name: "2 marked ›" });
  fireEvent.click(next);
  expect(screen.getByTestId("panel-agent").textContent).toBe("builder-1");
  fireEvent.click(next);
  expect(screen.getByTestId("panel-agent").textContent).toBe("planner");
});

test("marks that can't be read are no marks", async () => {
  localStorage.setItem("assieme.marks.shop", "{not json");
  await show(QUIET);
  expect(marked("tester")).toBe(false);
  fireEvent.click(flag("tester"));
  expect(marked("tester")).toBe(true);
});

test("a whole team that didn't start: the card says why, Choose the folder… sets it and Try again starts again", async () => {
  const cause = { kind: "project_missing" as const, at: new Date(2026, 11, 21, 14, 30).toISOString(), steps: [
    { state: "done" as const, text: "Checked that Claude Code and Codex are signed in" },
    { state: "failed" as const, text: "Looked for ~/code/checkout-service: not found" },
    { state: "pending" as const, text: "Did not make the agents' copies; the team starts when the folder is found" }] };
  const start = starting([{ role: "builder", state: "failed" }, { role: "reviewer", state: "failed" }],
    { done: true, error: "The project folder isn't there.", cause, project: "/Users/me/code/checkout-service" });
  b.teamMap.mockResolvedValue(MAP({ stopped: true, panes: [] }));
  b.pickFolder.mockResolvedValue("/Users/me/code/checkout");
  b.teamSetProject.mockResolvedValue({ team: "shop" });
  b.teamStartAgain.mockResolvedValue({ team: "shop" });
  b.teamTask.mockResolvedValue({ task: "Find security problems in the sign-in code" });
  render(<Window team="shop" starting={[start]} open={null} onNewTeam={vi.fn()} onNewTask={vi.fn()} onMerged={vi.fn()} onDiscarded={vi.fn()} pollMs={100000} />);
  await flush();
  expect(screen.getAllByText("Not started")).toHaveLength(2); // the group, and the overview view's count
  expect(screen.getByText("None running")).toBeInTheDocument();
  const card = screen.getByTestId("card");
  expect(within(card).getByText("Didn’t start at 14:30")).toBeInTheDocument();
  expect(within(card).getByText("The project folder isn’t there.")).toBeInTheDocument();
  expect(within(card).getByText(/^~\/code\/checkout-service was moved, renamed/)).toBeInTheDocument();
  expect(screen.getByRole("list", { name: "What Assieme did" }).querySelectorAll(".ui-mark")).toHaveLength(3);
  expect(screen.getByRole("heading", { level: 2, name: "Find security problems in the sign-in code" })).toBeInTheDocument();
  expect(screen.getByText("2 agents, not started")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "+ New instruction" })).toBeDisabled();
  expect(screen.getByRole("heading", { name: "What Assieme did" })).toBeInTheDocument();
  expect([...screen.getByRole("list", { name: "What Assieme did" }).querySelectorAll("time")].map((t) => t.textContent)).toEqual(["14:30", "14:30", "14:30"]);
  expect(within(card).getByRole("button", { name: "Choose the folder…" }).className).toContain("primary");
  await act(async () => { fireEvent.click(within(card).getByRole("button", { name: "Choose the folder…" })); });
  expect(b.teamSetProject).toHaveBeenCalledWith("shop", "/Users/me/code/checkout");
  await act(async () => { fireEvent.click(within(card).getByRole("button", { name: "Try again" })); });
  expect(b.teamStartAgain).toHaveBeenCalledWith("shop");
});

test("at 750 × 800 (Paper's narrow window): a 264 px list, long names end in …, and the panel takes the rest without clipping", async () => {
  const width = window.innerWidth, height = window.innerHeight;
  Object.assign(window, { innerWidth: 750, innerHeight: 800 });
  const style = document.createElement("style");
  style.textContent = windowCss + listCss;
  document.head.append(style);
  try {
    const long = "checkout-service-integration-builder-2";
    await show(MAP({ panes: [pane(long, { state: "asking", since_s: 60, fix: Q("Flag or main?") }), pane("tester")] }));
    const win = document.querySelector(".window")!;
    expect(win.hasAttribute("data-narrow")).toBe(true);
    expect(getComputedStyle(document.querySelector(".window-list")!).width).toBe("264px");
    const name = screen.getAllByText(long).find((el) => el.classList.contains("row-name"))!;
    const css = getComputedStyle(name);
    expect([css.overflow, css.whiteSpace, css.textOverflow]).toEqual(["hidden", "nowrap", "ellipsis"]);
    expect(name.getAttribute("title")).toBe(long); // the whole name on hover
    expect(getComputedStyle(document.querySelector(".window-panel")!).minWidth).toBe("0px"); // shrinks instead of pushing past the window
    Object.assign(window, { innerWidth: 1280 });
    act(() => { window.dispatchEvent(new Event("resize")); });
    expect(document.querySelector(".window")!.hasAttribute("data-narrow")).toBe(false);
    expect(getComputedStyle(document.querySelector(".window-list")!).width).toBe("320px");
  } finally {
    style.remove();
    Object.assign(window, { innerWidth: width, innerHeight: height });
  }
});

const FINISHED = MAP({ panes: [pane("builder", { state: "idle" }), pane("reviewer", { state: "idle" })], open_tasks: 1, own_task_open: true,
  fixes_today: { fixed: 2, checking: 0 } });
const viewCount = (name: string) => screen.getByRole("button", { name: new RegExp(`^${name}`) }).querySelector(".view-count")?.textContent;

test("a finished team: findings in the list and in the Findings row's count, and its own task off the Board's", async () => {
  b.findingsList.mockResolvedValue({ findings: FOUR, files_changed: false });
  await show(FINISHED);
  expect(screen.getByText("4 findings ›")).toBeInTheDocument();
  expect(screen.getByText("Confirmed 3 findings ›")).toBeInTheDocument();
  expect(viewCount("Findings")).toBe("4 open");
  expect(viewCount("Team overview")).toBe("2 fixed today");
  expect(viewCount("Board")).toBe("No open tasks");
});

test("Team overview's count is the fixes, and the team's own task never counts on the Board", async () => {
  b.findingsList.mockResolvedValue({ findings: [], files_changed: false });
  await show(MAP({ ...FINISHED, panes: [pane("builder"), pane("reviewer", { state: "idle" })] }));
  expect(viewCount("Team overview")).toBe("2 fixed today");
  expect(viewCount("Board")).toBe("No open tasks");
});

test("with only closed findings and no fixes, Team overview has no count and no finding is open", async () => {
  b.findingsList.mockResolvedValue({ findings: [{ ...FOUR[0], state: "fixed" }], files_changed: false });
  await show(QUIET);
  expect(viewCount("Team overview")).toBe("");
  expect(viewCount("Findings")).toBe("None open");
});

test("the counts beside the views before there is anything to count, and once the team has finished", async () => {
  b.findingsList.mockResolvedValue({ findings: [], files_changed: false });
  const asking = await show(MAP({ panes: [pane("planner", { state: "asking", since_s: 60, fix: Q("Go?") }), pane("builder")], open_tasks: 3, own_task_open: true }));
  expect(["Team overview", "All terminals", "Board", "Findings"].map(viewCount)).toEqual(["", "2 running", "2 open tasks", "None yet"]);
  asking.unmount();
  await show(FINISHED);
  expect(viewCount("All terminals")).toBe("2 open");
  expect(viewCount("Findings")).toBe("None");
});

test("a team at work again after its task is done has no open tasks, not none yet", async () => {
  await show(MAP({ ...FINISHED, open_tasks: 0, own_task_open: false, panes: [pane("builder"), pane("reviewer", { state: "idle" })] }));
  expect(viewCount("Board")).toBe("No open tasks");
});

test("a stopped team's screen has the findings line, which opens Findings; Team overview goes back", async () => {
  b.findingsList.mockResolvedValue({ findings: FOUR, files_changed: false });
  b.findingStep.mockResolvedValue(null);
  await show(MAP({ stopped: true, panes: [pane("builder", { state: "exited" })] }));
  fireEvent.click(screen.getByRole("button", { name: "View all findings ›" }));
  await flush();
  expect(screen.getByRole("heading", { level: 2, name: "4 findings" })).toBeInTheDocument();
  expect(selectedRow()?.textContent).toContain("Findings");
  fireEvent.click(screen.getByRole("button", { name: "‹ Team overview" }));
  expect(screen.getByRole("button", { name: "View all findings ›" })).toBeInTheDocument();
});

test("a findings line in the list opens Findings, and the list's keys work from it", async () => {
  b.findingsList.mockResolvedValue({ findings: FOUR, files_changed: false });
  b.findingStep.mockResolvedValue(null);
  await show(FINISHED);
  const line = screen.getByRole("button", { name: "builder, 4 findings. Open Findings" });
  line.focus();
  expect(fireEvent.keyDown(line, { key: "Enter" })).toBe(true); // left to the button, which presses itself
  fireEvent.click(line);
  await flush();
  expect(screen.getByRole("heading", { level: 2, name: "4 findings" })).toBeInTheDocument();
  expect(selectedRow()?.textContent).toContain("Findings");
  line.focus();
  fireEvent.keyDown(line, { key: "ArrowDown" });
  expect(document.activeElement?.getAttribute("data-entry")).toBe("agent:reviewer");
  expect(selectedRow()?.getAttribute("data-entry")).toBe("agent:reviewer");
});

const TEAM = MAP({ panes: [pane("planner", { state: "asking", since_s: 5, fix: Q("Flag or main?") }), pane("builder-1"), pane("tester")] });
const openMenu = async () => {
  real.on = true;
  b.getSettings.mockResolvedValue({ fixes: {} });
  b.teamTask.mockResolvedValue({ task: "Add retry with backoff" });
  b.teamTimeline.mockResolvedValue({ roles: [], handovers: [] });
  b.agentWork.mockResolvedValue({ task: null, part: null, summary: null, finished_at: null });
  await show(TEAM);
  fireEvent.click(screen.getByRole("button", { name: /^Team overview/ }));
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "+ New instruction" }));
  fireEvent.click(screen.getByRole("menuitem", { name: /^Message an agent/ }));
};

test("choosing builder-1 under Message an agent selects it, typing in its terminal, once", async () => {
  await openMenu();
  fireEvent.click(screen.getByRole("menuitem", { name: /^builder-1/ }));
  await flush();
  expect(selectedRow()?.getAttribute("aria-label")).toMatch(/^builder-1,/);
  expect(document.activeElement).toBe(screen.getByLabelText("Terminal input"));
  // a later visit doesn't take the focus
  for (const name of [/^tester, working/, /^builder-1, working/]) {
    const row = screen.getByRole("button", { name });
    row.focus();
    fireEvent.click(row);
    await flush();
    expect(document.activeElement).toBe(row);
  }
});

test("an agent that waits for you opens at its question", async () => {
  await openMenu();
  fireEvent.click(screen.getByRole("menuitem", { name: /^planner/ }));
  await flush();
  expect(document.activeElement).toBe(screen.getByTestId("card"));
  expect(document.activeElement!.textContent).toContain("Flag or main?");
});

test("Choose another agent… on a finding fills the New task panel with its draft", async () => {
  b.findingsList.mockResolvedValue({ findings: FOUR, files_changed: false });
  b.findingStep.mockResolvedValue(null);
  b.teamMap.mockResolvedValue(FINISHED);
  const onAddTasks = vi.fn();
  render(<Window team="shop" starting={[]} open={null} onNewTeam={vi.fn()} onNewTask={vi.fn()} onMerged={vi.fn()} onDiscarded={vi.fn()} pollMs={100000} onAddTasks={onAddTasks} />);
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "builder, 4 findings. Open Findings" }));
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "Choose another agent…" }));
  expect(onAddTasks).toHaveBeenCalledWith([expect.objectContaining({ finding: 1, title: "Fix: Sign-in accepts unlimited password attempts", fixer: "builder", confirmedBy: "reviewer" })], undefined);
});

const overviewReads = () => {
  real.on = true;
  b.findingStep.mockResolvedValue(null);
  b.agentWork.mockResolvedValue({ task: null, part: null, summary: null, finished_at: null });
  b.getSettings.mockResolvedValue({ fixes: {} });
  b.teamTask.mockResolvedValue({ task: null });
  b.teamTimeline.mockResolvedValue({ roles: [], handovers: [] });
};

test("a finding's title on Team overview opens that finding, not the list", async () => {
  overviewReads();
  b.findingsList.mockResolvedValue({ findings: FOUR, files_changed: false });
  await show(MAP({ panes: [pane("builder"), pane("reviewer")] }));
  const second = document.querySelectorAll<HTMLButtonElement>(".finding-item button")[1];
  const title = second.textContent!.replace(" ›", "");
  fireEvent.click(second);
  await flush();
  expect(title).toBe("Failed sign-ins write the password to the log");
  expect(document.querySelector("[data-testid=panel-overview], .overview")).toBeNull();
  expect(screen.getByRole("heading", { name: title })).toBeInTheDocument(); // the open one, not the first
});

test("an agent that didn't come back has its card on Team overview and in its own panel, not a strip; another team keeps its strip", async () => {
  overviewReads();
  const { props, rerender } = await show(MAP({ panes: [pane("builder"), pane("reviewer", { state: "exited", live: false })] }));
  const gone = { ...CUT, team: "shop", live: 1, agents: [{ ...CUT.agents[0], role: "reviewer", problem: { text: "x", fresh: true, why: "conversation" as const } }] };
  rerender(<Window {...props} cutOff={[gone, { ...gone, team: "other", agents: [{ ...gone.agents[0], role: "tester" }] }]} />);
  await flush();
  expect([...document.querySelectorAll(".cut-off h2")].map((x) => x.textContent)).toEqual(["1 agent in other didn’t come back."]);
  expect(document.querySelector(".overview-card")!.textContent).toContain("reviewer didn’t come back after the restart");
  expect(document.querySelector("[data-entry='agent:reviewer']")!.getAttribute("aria-label")).toBe("reviewer, needs you, its conversation was not found");
  fireEvent.click(document.querySelector<HTMLElement>("[data-entry='agent:reviewer']")!);
  await flush();
  expect(document.querySelector(".agent-panel [data-card]")!.textContent).toContain("reviewer didn’t come back after the restart");
});

test("a finished agent's View findings opens Findings", async () => {
  real.on = true;
  b.findingsList.mockResolvedValue({ findings: FOUR, files_changed: false });
  b.findingStep.mockResolvedValue(null);
  b.agentWork.mockResolvedValue({ task: null, part: null, summary: "I found four problems.", finished_at: "14:24" });
  b.getSettings.mockResolvedValue({ fixes: {} });
  b.teamTask.mockResolvedValue({ task: null });
  b.teamTimeline.mockResolvedValue({ roles: [], handovers: [] });
  await show(FINISHED);
  fireEvent.click(document.querySelector<HTMLElement>("[data-entry='agent:builder']")!);
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "View findings" }));
  await flush();
  expect(screen.getByRole("heading", { level: 2, name: "4 findings" })).toBeInTheDocument();
});

test("a team at work: the open findings and the fixes each have their own row's count", async () => {
  b.findingsList.mockResolvedValue({ findings: FOUR, files_changed: false });
  const panes = [pane("builder"), pane("reviewer", { state: "idle" })];
  const { unmount } = await show(MAP({ panes }));
  expect([viewCount("Team overview"), viewCount("Findings")]).toEqual(["", "4 open"]);
  unmount();
  await show(MAP({ panes, fixes_today: { fixed: 2, checking: 0 } }));
  expect([viewCount("Team overview"), viewCount("Findings")]).toEqual(["2 fixed today", "4 open"]);
});

test("a team whose data can't be read says why instead of opening without end", async () => {
  b.teamMap.mockRejectedValue(new Error("The team file is damaged."));
  render(<Window team="shop" starting={[]} open={null} onNewTeam={vi.fn()} onNewTask={vi.fn()} onMerged={vi.fn()} onDiscarded={vi.fn()} pollMs={100000} />);
  await flush();
  expect(screen.getByRole("alert").textContent).toBe("shop could not be opened: The team file is damaged.");
  expect(screen.queryByText("Opening shop…")).toBeNull();
});

test("a stopped team's Start fresh says Starting… and can't be pressed twice", async () => {
  await show(MAP({ stopped: true, panes: [pane("a", { state: "exited" })], run: { minutes: 5, fixed: 0, tasks_done: 0, stopped_at: "12:40" } }));
  let started: (v: unknown) => void = () => {};
  b.teamStartAgain.mockReturnValue(new Promise((r) => { started = r; }));
  fireEvent.click(screen.getByRole("button", { name: "Start fresh" }));
  const key = screen.getByRole("button", { name: "Starting…" });
  expect(key).toBeDisabled();
  fireEvent.click(key);
  expect(b.teamStartAgain).toHaveBeenCalledTimes(1);
  await act(async () => started({ team: "shop" }));
  expect(screen.getByRole("button", { name: "Start fresh" })).toBeEnabled();
});

test("an agent that didn't come back and has no terminal still has its row and its card", async () => {
  overviewReads();
  const { props, rerender } = await show(MAP({ panes: [pane("builder")] }));
  rerender(<Window {...props} cutOff={[{ ...CUT, team: "shop", live: 1, agents: [{ ...CUT.agents[0], role: "tester", problem: null }] }]} />);
  await flush();
  fireEvent.click(document.querySelector<HTMLElement>("[data-entry='agent:tester']")!);
  await flush();
  expect(document.querySelector(".agent-panel [data-card]")!.textContent).toContain("tester didn’t come back after the restart");
});

test("while one missing agent starts, the others keep their rows and cards", async () => {
  overviewReads();
  const { props, rerender } = await show(MAP({ panes: [pane("builder"), pane("reviewer", { state: "exited", live: false })] }));
  const gone = (role: string) => ({ ...CUT.agents[0], role, problem: { text: "x", fresh: true, why: "conversation" as const } });
  rerender(<Window {...props} cutOff={[{ ...CUT, team: "shop", live: 1, agents: [gone("reviewer"), gone("tester")] }]} />);
  await flush();
  const row = (role: string) => document.querySelector(`[data-entry='agent:${role}']`)?.getAttribute("aria-label");
  const start = starting([{ role: "tester", state: "starting" }]);
  rerender(<Window {...props} cutOff={[]} starting={[start]} />); // the service offers no one of a team while a start of it runs
  await flush();
  expect(row("reviewer")).toBe("reviewer, needs you, its conversation was not found");
  expect(row("tester")).toBe("tester, working, starting…");
  rerender(<Window {...props} cutOff={[]} starting={[{ ...start, done: true, roles: [{ role: "tester", state: "running", detail: "" }] }]} />);
  await flush();
  expect(row("reviewer")).toBe("reviewer, done, stopped"); // and once it is over, the service's word counts
});

test("an answer given on Team overview shows as sent, with Undo, in the agent's own panel, and undoing it there brings the card back", async () => {
  overviewReads();
  b.paneAct.mockResolvedValue({ ok: true, detail: "", held: { id: "h1", role: "planner", text: "Behind a flag", at: "14:31", until: Date.now() + 8000 } });
  b.answerUndo.mockResolvedValue({ ok: true, detail: "" });
  await show(TEAM);
  const overview = () => fireEvent.click(screen.getByRole("button", { name: /^Team overview/ }));
  overview();
  await flush();
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Behind a flag" })); });
  expect(document.querySelector(".overview-card")).toBeNull();
  fireEvent.click(document.querySelector<HTMLElement>("[data-entry='agent:planner']")!);
  await flush();
  const panel = document.querySelector<HTMLElement>(".agent-panel")!;
  expect(panel.textContent).toContain("“Behind a flag”");
  expect(within(panel).queryByRole("button", { name: /To main/ })?.hasAttribute("disabled") ?? true).toBe(true);
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Undo" })); });
  overview();
  await flush();
  expect(document.querySelector(".overview-card")!.textContent).toContain("planner is waiting for you");
  fireEvent.click(document.querySelector<HTMLElement>("[data-entry='agent:planner']")!);
  await flush();
  await act(async () => { fireEvent.click(within(document.querySelector<HTMLElement>(".agent-panel")!).getByRole("button", { name: /Behind a flag/ })); });
  overview();
  await flush();
  expect(document.querySelector(".overview-card")).toBeNull(); // and the other way round
  expect(screen.getByRole("button", { name: "Undo" })).toBeInTheDocument();
});

/** Three finished agents whose work waits, with the real agent panel, so the merge order can be read. */
const waitsFor = (...roles: string[]) => roles.map((role) => ({ team: "shop", project: "/p", role, branch: role, ahead: 1,
  tests: { state: role === "docs" ? "bad" : "ok", failed: role === "docs" ? 2 : 0 } }));
async function queueOf(...roles: string[]) {
  real.on = true;
  b.reviewWaiting.mockResolvedValue(waitsFor(...roles));
  b.agentWork.mockResolvedValue({ task: null, part: null, summary: null, finished_at: "14:24" });
  b.getSettings.mockResolvedValue({ fixes: {} });
  b.teamTask.mockResolvedValue({ task: null });
  b.teamTimeline.mockResolvedValue({ roles: [], handovers: [] });
  const shown = await show(MAP({ panes: ["tester", "docs", "api"].map((r) => pane(r, { state: "idle" })) }));
  fireEvent.click(screen.getByRole("button", { name: "Review in order ›" }));
  await flush();
  return shown;
}
const queueRows = () => [...document.querySelectorAll(".queue-one, .queue-set .queue-role")].map((e) => e.textContent);
const inPanel = () => document.querySelector(".queue-role[aria-current], [aria-current='step']")?.textContent;

test("the merge order keeps what Next left for later, with its failed tests, and what was merged", async () => {
  const { rerender, props } = await queueOf("tester", "docs", "api");
  const at = async (role: string) => { while (!inPanel()?.includes(role)) { fireEvent.click(screen.getByRole("button", { name: "Next" })); await flush(); } };
  await at("docs");
  fireEvent.click(screen.getByRole("button", { name: "Next" }));
  await flush();
  expect(queueRows().find((r) => r!.includes("docs"))).toContain("Left for later: 2 tests failed");
  // the one now open is merged from its review: it stays in the order, with the time
  const open = inPanel()!.includes("api") ? "api" : "tester";
  fireEvent.click(screen.getByRole("button", { name: "Review changes" }));
  await flush();
  b.reviewWaiting.mockResolvedValue(waitsFor(...["tester", "docs", "api"].filter((r) => r !== open)));
  fireEvent.click(screen.getByRole("button", { name: "merge" }));
  await flush();
  rerender(<Window {...props} pollMs={100001} />);
  await flush();
  fireEvent.click(screen.getByRole("button", { name: /^docs,/ }));
  await flush();
  expect(queueRows().find((r) => r!.includes(open))).toMatch(/Merged at \d\d:\d\d/);
  // undone: it waits again, in its place, with no word about the merge
  b.reviewWaiting.mockResolvedValue(waitsFor("tester", "docs", "api"));
  rerender(<Window {...props} pollMs={100002} undone={{ team: "shop", role: open, nonce: 1 }} />);
  await flush();
  expect(queueRows().join()).not.toContain("Merged at");
  expect(queueRows().some((r) => r!.includes(open))).toBe(true);
});

test("a change left for later whose tests were stopped is not said to have failed", async () => {
  const { rerender, props } = await queueOf("tester", "docs", "api");
  b.reviewWaiting.mockResolvedValue(waitsFor("tester", "docs", "api").map((w) => ({ ...w, tests: { state: "bad", failed: null, unfinished: true, none_failed: true } })));
  rerender(<Window {...props} pollMs={100001} />);
  await flush();
  const passed = ["tester", "docs", "api"].find((r) => inPanel()!.includes(r))!;
  fireEvent.click(screen.getByRole("button", { name: "Next" }));
  await flush();
  expect(queueRows().find((r) => r!.includes(passed))).toContain("Left for later: some tests did not finish");
});

test("a change left for later leaves the merge order once it no longer waits, as when it was merged elsewhere", async () => {
  const { rerender, props } = await queueOf("tester", "docs", "api");
  const passed = ["tester", "docs", "api"].find((r) => inPanel()!.includes(r))!;
  fireEvent.click(screen.getByRole("button", { name: "Next" }));
  await flush();
  expect(queueRows().find((r) => r!.includes(passed))).toContain("Left for later");
  b.reviewWaiting.mockResolvedValue(waitsFor(...["tester", "docs", "api"].filter((r) => r !== passed)));
  rerender(<Window {...props} pollMs={100001} />);
  await flush();
  expect(queueRows().some((r) => r!.includes(passed))).toBe(false);
});

/** What a key does, to run after its screen has gone: an answer that comes late. */
const later = (key: HTMLElement) => (Object.entries(key).find(([k]) => k.startsWith("__reactProps"))![1] as { onClick: () => void }).onClick;

test("a merge that answers after the person opened another agent leaves that agent open", async () => {
  b.reviewWaiting.mockResolvedValue(["tester", "docs"].map((role) => ({ team: "shop", project: "/p", role, branch: role, ahead: 1 }))); // docs is next in the order
  const { props } = await show(MAP({ panes: [pane("tester", { state: "idle" }), pane("docs", { state: "idle" }), pane("api")] }));
  fireEvent.click(screen.getByRole("button", { name: /^tester,/ }));
  fireEvent.click(screen.getByRole("button", { name: "Review changes" }));
  const late = later(screen.getByRole("button", { name: "merge" }));
  fireEvent.click(screen.getByRole("button", { name: /^api,/ }));
  expect(screen.getByTestId("panel-agent").textContent).toBe("api");
  act(late);
  expect(props.onMerged).toHaveBeenCalledWith(expect.objectContaining({ role: "tester" }), "shop");
  expect(screen.getByTestId("panel-agent").textContent).toBe("api");
});

test("another team's undo leaves what is open here", async () => {
  const { rerender, props } = await show(QUIET);
  fireEvent.click(screen.getByRole("button", { name: /^builder-1,/ }));
  rerender(<Window {...props} undone={{ team: "docs-site", role: "tester", nonce: 1 }} />);
  await flush();
  expect(screen.getByTestId("panel-agent").textContent).toBe("builder-1");
});

test("with no team shown, an undo or a discard that answers late leaves the review opened since", async () => {
  b.recentTeams.mockResolvedValue({ teams: [] });
  b.reviewWaiting.mockResolvedValue([{ team: "old", project: "/p", role: "tester", branch: "b", ahead: 1 }, { team: "old", project: "/p", role: "docs", branch: "c", ahead: 2 }]);
  const props = { team: null, starting: [], open: null, onNewTeam: vi.fn(), onNewTask: vi.fn(), onMerged: vi.fn(), onDiscarded: vi.fn(), pollMs: 100000 };
  const { rerender } = render(<Window {...props} />);
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "tester, old, 1 change to review" }));
  await flush();
  const discard = later(screen.getByRole("button", { name: "discard" }));
  fireEvent.click(screen.getByRole("button", { name: "back" }));
  fireEvent.click(screen.getByRole("button", { name: "docs, old, 2 changes to review" }));
  await flush();
  expect(screen.getByTestId("panel-review").textContent).toContain("review of docs");
  act(discard);
  expect(props.onDiscarded).toHaveBeenCalledWith("Discarded.", undefined, "old");
  expect(screen.getByTestId("panel-review").textContent).toContain("review of docs");
  rerender(<Window {...props} undone={{ team: "old", role: "tester", nonce: 1 }} />);
  await flush();
  expect(screen.getByTestId("panel-review").textContent).toContain("review of docs");
});

test("the keys that choose an agent or a view are off while the window is covered, as by Settings", async () => {
  b.teamMap.mockResolvedValue(QUIET);
  const props = { team: "shop", starting: [], open: null, onNewTeam: vi.fn(), onNewTask: vi.fn(), onMerged: vi.fn(), onDiscarded: vi.fn(), boardKey: 0, pollMs: 100000 };
  const at = (inert: boolean) => <div inert={inert}><Window {...props} /></div>;
  const { rerender } = render(at(true));
  await flush();
  for (const key of ["1", "2", "j"]) fireEvent.keyDown(window, { key, metaKey: true });
  fireEvent.keyDown(window, { key: "¡", code: "Digit3", metaKey: true, altKey: true });
  expect(screen.getByTestId("panel-overview")).toBeInTheDocument();
  rerender(at(false));
  fireEvent.keyDown(window, { key: "1", metaKey: true });
  await flush();
  expect(screen.getByTestId("panel-agent").textContent).toContain("builder-1");
});
