import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { useState, type ReactNode } from "react";
import { beforeEach, expect, test, vi } from "vitest";
import type { FindingsData, Pane, ReviewWaiting, TaskDraft, TeamFinding } from "./bridge";
import { b } from "./test/bridgeMock";
import { at, check, finding, FOUR, task } from "./test/fixtures/findings";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import Findings, { useFindings } from "./Findings";
import { taskDraft } from "./findingText";
import { waitingFor } from "./test/fixtures/window";
import { button, flush } from "./test/helpers";

const pane = (role: string, over: Partial<Pane> = {}) => ({ role, state: "idle", edits: true, ...over }) as Pane;
const CREW = [pane("builder"), pane("reviewer", { edits: false })];
type Props = { panes?: Pane[]; waiting?: ReviewWaiting[]; open?: number | null; narrow?: boolean };
const spies = () => ({
  onBack: vi.fn(), onAddTasks: vi.fn<(d: TaskDraft[], addAgent?: boolean) => void>(), onOpenBoard: vi.fn(), onReview: vi.fn(),
  onRemoved: vi.fn<(n: ReactNode) => void>(),
});

/** The page with its open finding kept by the caller, as Window keeps it. */
function Page({ data, panes = CREW, waiting = [], open: first = null, narrow = false, calls }: Props & { data: FindingsData; calls: ReturnType<typeof spies> }) {
  const [open, setOpen] = useState<number | null>(first);
  return <Findings team="shop" data={data} panes={panes} waiting={waiting} open={open} narrow={narrow} onOpen={setOpen} {...calls} />;
}

const show = async (findings: TeamFinding[], props: Props = {}, files_changed: boolean | null = false) => {
  const calls = spies();
  const data = { findings, files_changed };
  const r = render(<Page {...props} data={data} calls={calls} />);
  await flush();
  const again = async (next: TeamFinding[]) => {
    r.rerender(<Page {...props} data={{ findings: next, files_changed }} calls={calls} />);
    await flush();
  };
  return { ...r, calls, again };
};
const list = () => screen.getByRole("list", { name: "Findings" });
const rows = () => within(list()).getAllByRole("listitem");
const foot = () => document.querySelector(".findings-foot");
const detail = () => document.querySelector(".finding-detail");
const box = (title: string) => screen.getByRole("checkbox", { name: `Choose ${title}` });

beforeEach(() => {
  vi.resetAllMocks();
  b.findingStep.mockResolvedValue(null);
  b.findingIgnore.mockResolvedValue({ ok: true });
  b.boardAdd.mockResolvedValue({ told: "now" });
  b.terminalOpenFile.mockResolvedValue({ ok: true });
});

test("the list's head counts open findings, and the first is open with its code and who checked it", async () => {
  await show([...FOUR, finding({ id: 5, state: "ignored", title: "Old one" })]);
  expect(screen.getByRole("heading", { level: 2 }).textContent).toBe("4 findings");
  expect(screen.getByText("2 high priority · 3 confirmed · No files changed")).toBeInTheDocument();
  expect(rows()).toHaveLength(5);
  expect(rows()[0].textContent).toBe("HighSign-in accepts unlimited password attemptsauth/login.py, line 42Confirmed by reviewer");
  expect(rows()[3].textContent).toContain("Not confirmed by another agent");
  expect(rows()[3].querySelector(".ui-mark")).toBeNull();
  expect(screen.getByRole("heading", { level: 3 }).textContent).toBe("Sign-in accepts unlimited password attempts");
  expect(detail()?.textContent).toContain("High priority");
  expect(detail()?.textContent).toContain("def sign_in(email, password):");
  expect(detail()?.textContent).toContain("14:19builder found it");
  expect(detail()?.textContent).toContain("14:28reviewer confirmed it“Sent 500 wrong passwords in a row. All 500 were checked.”");
});

test("files changed, or unknown, are not said", async () => {
  await show(FOUR, {}, null);
  expect(screen.getByText("2 high priority · 3 confirmed")).toBeInTheDocument();
});

test("‹ Team overview goes back", async () => {
  const { calls } = await show(FOUR);
  fireEvent.click(button("‹ Team overview"));
  expect(calls.onBack).toHaveBeenCalled();
});

test("Have builder fix it gives the open finding to that agent in one click, and asks for a check", async () => {
  const { again } = await show(FOUR);
  expect(foot()?.textContent).toBe("Ignore this findingChoose another agent…Have builder fix it");
  fireEvent.click(button("Have builder fix it"));
  fireEvent.click(button("Have builder fix it"));
  await flush();
  const { title, notes } = taskDraft(FOUR[0]);
  expect(b.boardAdd.mock.calls).toEqual([["shop", title, "builder", `${notes} When fixed, ask reviewer to check it.`, 1]]);
  expect(button("Have builder fix it")).toBeDisabled(); // until the findings show its task
  await again([finding({ task: task(), fixer: null }), ...FOUR.slice(1)]);
  expect(foot()?.textContent).toContain("builder was told at 14:33.");
});

test("findings being given to agents stay as they were until each agent was told", async () => {
  const { again } = await show(FOUR);
  const told: (() => void)[] = [];
  b.boardAdd.mockImplementation(() => new Promise((done) => { told.push(() => done({ card: {}, told: "now" })); }));
  fireEvent.click(button("Have builder fix it"));
  // a poll in between: the card is there, the message is still on its way
  await again([finding({ task: task({ told: "not_running", told_ms: null }), fixer: null }), ...FOUR.slice(1)]);
  expect(document.body.textContent).not.toMatch(/told/);
  expect(button("Have builder fix it")).toBeDisabled();
  told[0]();
  await flush();
  await again([finding({ task: task(), fixer: null }), ...FOUR.slice(1)]);
  expect(foot()?.textContent).toContain("builder was told at 14:33.");
});

test("the note asks only a running agent that doesn't make the fix", async () => {
  const own = finding({ fixer: "reviewer" });
  const first = await show([own], { panes: [pane("reviewer")] });
  fireEvent.click(button("Have reviewer fix it"));
  await flush();
  expect(b.boardAdd).toHaveBeenLastCalledWith("shop", taskDraft(own).title, "reviewer", taskDraft(own).notes, 1);
  first.unmount();
  await show([finding()], { panes: [pane("builder"), pane("reviewer", { state: "exited" })] });
  fireEvent.click(button("Have builder fix it"));
  await flush();
  expect(b.boardAdd).toHaveBeenLastCalledWith("shop", taskDraft(own).title, "builder", taskDraft(own).notes, 1);
});

test("a fix that can't be given says why, and can be tried again", async () => {
  b.boardAdd.mockRejectedValue("This board is full. Remove some finished cards first.");
  await show(FOUR);
  fireEvent.click(button("Have builder fix it"));
  await flush();
  expect(screen.getByRole("alert").textContent).toBe("This board is full. Remove some finished cards first.");
  expect(button("Have builder fix it")).toBeEnabled();
});

test("findings that suit different agents go to each of them; three for one agent are them", async () => {
  await show([finding(), finding({ id: 2, title: "Second", fixer: "builder-2" }), finding({ id: 3, title: "Third" }), finding({ id: 4, title: "Fourth" })]);
  fireEvent.click(box(finding().title));
  fireEvent.click(box("Second"));
  fireEvent.click(button("Have 2 agents fix them"));
  await flush();
  expect(b.boardAdd.mock.calls.map((c) => [c[2], c[4]])).toEqual([["builder", 1], ["builder-2", 2]]);
  fireEvent.click(box("Second"));
  fireEvent.click(box("Third"));
  fireEvent.click(box("Fourth"));
  expect(button("Have builder fix them")).toBeInTheDocument();
});

test("no agent can edit files: the page says so and adds one for the finding; a stopped team only adds the task", async () => {
  const none = finding({ fixer: null });
  const { calls, unmount } = await show([none], { panes: [pane("reviewer", { edits: false })] });
  expect(foot()?.textContent).toBe("Ignore this findingNo agent in this team can edit files.+ Add agent to fix it");
  fireEvent.click(button("+ Add agent to fix it"));
  expect(calls.onAddTasks).toHaveBeenCalledWith([taskDraft(none)], true);
  unmount();
  await show([none], { panes: [pane("builder", { state: "exited" })] });
  expect(foot()?.textContent).toBe("Ignore this findingAdd task…");
});

test("with none ticked, Choose another agent… sends the open finding's draft", async () => {
  const { calls } = await show(FOUR);
  fireEvent.click(within(list()).getByRole("button", { name: /Failed sign-ins/ }));
  fireEvent.click(button("Choose another agent…"));
  expect(calls.onAddTasks).toHaveBeenCalledWith([taskDraft(FOUR[1])], undefined);
  fireEvent.click(button("Ignore this finding"));
  await flush();
  expect(b.findingIgnore).toHaveBeenCalledWith("shop", 2, true);
});

test("two ticked: each becomes a task, both can be ignored, and Clear selection unticks them", async () => {
  const { calls } = await show(FOUR);
  fireEvent.click(box(FOUR[0].title));
  fireEvent.click(box(FOUR[2].title));
  expect(foot()?.textContent).toBe("Ignore 2 findingsClear selectionChoose another agent…Have builder fix both");
  fireEvent.click(button("Choose another agent…"));
  expect(calls.onAddTasks).toHaveBeenCalledWith([taskDraft(FOUR[0]), taskDraft(FOUR[2])], undefined);
  fireEvent.click(button("Clear selection"));
  expect(box(FOUR[0].title)).toHaveAttribute("aria-checked", "false");
  expect(button("Ignore this finding")).toBeInTheDocument();
  fireEvent.click(box(FOUR[0].title));
  fireEvent.click(box(FOUR[2].title));
  fireEvent.click(button("Ignore 2 findings"));
  await flush();
  expect(b.findingIgnore.mock.calls).toEqual([["shop", 1, true], ["shop", 3, true]]);
});

test("an ignore that fails says why", async () => {
  b.findingIgnore.mockRejectedValue("No finding 1 in this team.");
  await show(FOUR);
  fireEvent.click(button("Ignore this finding"));
  await flush();
  expect(screen.getByRole("alert").textContent).toBe("No finding 1 in this team.");
});

test("a task that was told: its column and agent, when it was told, and no checkbox", async () => {
  const { calls } = await show([finding({ task: task() })]);
  expect(rows()[0].textContent).toContain("Task: To do, builder");
  expect(rows()[0].textContent).not.toContain("not told");
  expect(screen.queryByRole("checkbox")).toBeNull();
  expect(foot()?.querySelector(".note")?.textContent).toBe("The task is in To do on the Board. builder was told at 14:33.");
  expect(foot()?.querySelector(".left-note")?.textContent).toBe("builder stops this task. Its edits stay in its copy.");
  fireEvent.click(button("Open Board"));
  expect(calls.onOpenBoard).toHaveBeenCalled();
});

test.each([
  ["question", "builder is told after you answer its question."],
  ["paused", "builder is told when it carries on."],
  ["brief", "builder is told once it has its brief."],
  ["unsent_text", "builder is told once you send or clear your text in its terminal."],
  ["no_brief", "builder never got its brief, so it wasn't told. Restart it first."],
  ["not_running", "builder isn't running, so it wasn't told."],
] as const)("a task not told yet (%s) says why", async (told, said) => {
  await show([finding({ task: task({ told, told_ms: null }) })]);
  expect(rows()[0].textContent).toContain("Task: To do, builder not told yet");
  expect(foot()?.textContent).toContain(`The task is in To do on the Board. ${said}`);
  expect(foot()?.querySelector(".left-note")).toBeNull();
});

const done = (over = {}) => task({ status: "done", finished_ms: at(14, 52), ...over });
const fixedCheck = check({ result: "fixed", at_ms: at(14, 58) });

test("fixed and checked, then fixed and not checked", async () => {
  const { again } = await show([finding({ state: "fixed", task: done(), checks: [check(), fixedCheck] })]);
  expect(rows()[0].textContent).toContain("Fix checked by reviewer");
  expect(rows()[0].textContent).toContain("Task: Done, builder");
  expect(foot()?.textContent).toContain("builder finished the fix at 14:52. reviewer checked it at 14:58.");
  expect(screen.queryByRole("button", { name: "Remove task" })).toBeNull();
  await again([finding({ state: "fixed", task: done() })]);
  expect(rows()[0].textContent).toContain("Fix not checked");
  expect(rows()[0].querySelector(".ui-mark")).toBeNull();
  expect(foot()?.textContent).toContain("builder finished the fix at 14:52. No other agent has checked it.");
});

test("an ignored finding says so and has Undo", async () => {
  await show([finding({ state: "ignored" })]);
  expect(rows()[0].textContent).toContain("Ignored by you");
  expect(screen.queryByRole("checkbox")).toBeNull();
  fireEvent.click(button("Undo"));
  await flush();
  expect(b.findingIgnore).toHaveBeenCalledWith("shop", 1, false);
});

test("a check that failed, and one that could not reproduce it", async () => {
  const { again } = await show([finding({ task: done(), checks: [check({ result: "not_fixed" })] })]);
  expect(rows()[0].textContent).toContain("Not fixed, checked by reviewer");
  expect(detail()?.textContent).toContain("Not fixed, checked by reviewer");
  expect(button("Remove task")).toBeInTheDocument();
  await again([finding({ checks: [check({ result: "not_reproduced" })] })]);
  expect(rows()[0].textContent).toContain("reviewer could not reproduce it");
});

test("the key of a fixed finding reviews its changes while there are some, else opens the Board", async () => {
  const fixed = [finding({ state: "fixed", task: done() })];
  const first = await show(fixed, { waiting: [waitingFor("builder", 2)] });
  fireEvent.click(button("Review changes"));
  expect(first.calls.onReview).toHaveBeenCalledWith("builder");
  first.unmount();
  // another team's same-named agent is not this one
  const merged = await show(fixed, { waiting: [waitingFor("builder", 2, "other")] });
  fireEvent.click(button("Open Board"));
  expect(merged.calls.onOpenBoard).toHaveBeenCalled();
});

test.each([
  ["no check", [], "Closed by you"],
  ["after not fixed", [check({ result: "not_fixed", at_ms: at(14, 40) })], "Closed by you"],
  ["after fixed", [fixedCheck], "Fix checked by reviewer"],
])("a task you moved to Done: %s", async (_, checks, said) => {
  await show([finding({ state: "fixed", checks, task: done({ closed_ms: at(15, 0) }) })]);
  expect(rows()[0].textContent).toContain(said);
});

test("a poll with one more finding keeps the open one and the ticks", async () => {
  const { again } = await show(FOUR);
  fireEvent.click(within(list()).getByRole("button", { name: /Sessions stay valid/ }));
  fireEvent.click(box(FOUR[1].title));
  await again([...FOUR, finding({ id: 5, title: "A new one", at_ms: at(14, 1) })]);
  expect(screen.getByRole("heading", { level: 3 }).textContent).toBe(FOUR[2].title);
  expect(box(FOUR[1].title)).toHaveAttribute("aria-checked", "true");
  expect(foot()?.textContent).toBe("Ignore 1 findingClear selectionChoose another agent…Have builder fix it");
  fireEvent.click(button("Have builder fix it"));
  await flush();
  expect(b.boardAdd.mock.calls.map((c) => c[4])).toEqual([2]); // the ticked one, not the open one
});

test("a ticked finding that got a task or was fixed elsewhere is unticked", async () => {
  const { again } = await show(FOUR);
  fireEvent.click(box(FOUR[0].title));
  fireEvent.click(box(FOUR[1].title));
  await again([finding({ task: task() }), { ...FOUR[1], state: "fixed" }, FOUR[2], FOUR[3]]);
  expect(foot()?.textContent).not.toContain("Clear selection");
  await again(FOUR); // and stays unticked when it opens again
  expect(box(FOUR[0].title)).toHaveAttribute("aria-checked", "false");
});

test("an agent's words are text, never HTML", async () => {
  const title = "<img src=x onerror=alert(1)>";
  await show([finding({ title, explanation: title, checks: [check({ evidence: title })], file: "../../.ssh/config" })]);
  expect(screen.getByRole("heading", { level: 3 }).textContent).toBe(title);
  expect(document.querySelector("img")).toBeNull();
});

test("a confirmation links to its recorded step, which opens with ‹ Findings", async () => {
  b.findingStep.mockResolvedValue({ step: 31, at: "14:27", program: "python3", title: "Bash", command: "python3 try.py", output: "500 checked" });
  await show(FOUR);
  expect(b.findingStep).toHaveBeenCalledWith("shop", 1, 0);
  expect(detail()?.textContent).toContain("Step 31 · 14:27 · python3");
  fireEvent.click(button("Step 31"));
  expect(screen.getByText("Ran a command")).toBeInTheDocument();
  expect(screen.getByText(/Esc or ‹ Findings goes back to the finding\./)).toBeInTheDocument();
  fireEvent.click(button("Findings"));
  expect(button("Step 31")).toHaveFocus();
});

test("a check with no recorded step says so", async () => {
  await show(FOUR);
  expect(screen.getByText("No recorded step")).toBeInTheDocument();
});

test("Open in editor opens the file in an agent's copy, and is left out without one", async () => {
  const { again } = await show([finding()]);
  fireEvent.click(button("Open in editor"));
  await flush();
  expect(b.terminalOpenFile).toHaveBeenCalledWith("t-builder", "auth/login.py", 42);
  b.terminalOpenFile.mockRejectedValue("That file isn't in this agent's folder.");
  fireEvent.click(button("Open in editor"));
  await flush();
  expect(screen.getByRole("alert").textContent).toBe("That file isn't in this agent's folder.");
  await again([finding({ address: null })]);
  expect(screen.queryByRole("button", { name: "Open in editor" })).toBeNull();
});

test("narrow: the list first; an open finding has its place in the list, and Back returns to its row", async () => {
  await show(FOUR, { narrow: true });
  expect(screen.queryByRole("heading", { level: 3 })).toBeNull();
  expect(foot()).toBeNull();
  fireEvent.click(within(list()).getByRole("button", { name: /Sign-in accepts/ }));
  expect(screen.getByText("1 of 4")).toBeInTheDocument();
  expect(screen.queryByRole("list", { name: "Findings" })).toBeNull();
  expect(button("‹ Findings")).toHaveFocus();
  expect(button("Have builder fix it")).toBeInTheDocument();
  fireEvent.click(button("‹ Findings"));
  expect(within(list()).getByRole("button", { name: /Sign-in accepts/ })).toHaveFocus();
});

test("narrow: an open finding's page acts on that finding, not on the ones ticked in the list", async () => {
  await show(FOUR, { narrow: true });
  fireEvent.click(within(list()).getAllByRole("checkbox")[1]);
  expect(button("Clear selection")).toBeInTheDocument();
  fireEvent.click(within(list()).getByRole("button", { name: /Sign-in accepts/ }));
  expect(button("Ignore this finding")).toBeInTheDocument();
  expect(foot()?.textContent).not.toContain("Clear selection");
  fireEvent.click(button("‹ Findings"));
  expect(button("Clear selection")).toBeInTheDocument(); // still ticked
});

test("Remove task removes the Board card and hands the Board's notice with Undo to the window", async () => {
  b.boardRemove.mockResolvedValue({ ok: true, told: "now" });
  b.boardUndo.mockResolvedValue({});
  const { calls } = await show([finding({ task: task() })]);
  fireEvent.click(button("Remove task"));
  await flush();
  expect(b.boardRemove).toHaveBeenCalledWith("shop", "t1");
  const notice = render(<>{calls.onRemoved.mock.calls[0][0]}</>);
  expect(notice.container.textContent).toContain(
    "Removed “Fix: Sign-in accepts unlimited password attempts”. builder stopped this task. Its edits stay in its copy.");
  fireEvent.click(within(notice.container).getByRole("button", { name: "Put it back" }));
  await flush();
  expect(b.boardUndo).toHaveBeenCalledWith("shop", "t1");
  expect(calls.onRemoved).toHaveBeenLastCalledWith(null);
});

test("removing a task whose agent wasn't told keeps Undo", async () => {
  b.boardRemove.mockResolvedValue({ ok: true, told: "no_brief" });
  const { calls } = await show([finding({ task: task({ told: "no_brief", told_ms: null }) })]);
  fireEvent.click(button("Remove task"));
  await flush();
  const notice = render(<>{calls.onRemoved.mock.calls[0][0]}</>);
  expect(within(notice.container).getByRole("button", { name: "Undo" })).toBeInTheDocument();
});

test("a discarded fix: the finding is open and confirmed again, and both lines say the fix is gone", async () => {
  const gone = task({ discarded_ms: at(15, 10), told: "no_brief", told_ms: null });
  await show([finding({ task: gone, checks: [check(), fixedCheck] })]);
  expect(rows()[0].textContent).toContain("Confirmed by reviewer");
  expect(rows()[0].textContent).toContain("Task: To do, builder · fix discarded");
  expect(rows()[0].textContent).not.toContain("not told");
  expect(foot()?.querySelector(".note")?.textContent).toBe(
    "You discarded the fix at 15:10, so this finding is open again. Its task is back in To do.");
  expect(foot()?.querySelector(".left-note")).toBeNull();
  expect(button("Remove task")).toBeInTheDocument();
  expect(button("Open Board")).toBeInTheDocument();
});

test("a fix checked again after a discard counts", async () => {
  const again = check({ result: "fixed", at_ms: at(15, 20) });
  await show([finding({ state: "fixed", task: done({ discarded_ms: at(15, 10) }), checks: [fixedCheck, again] })]);
  expect(rows()[0].textContent).toContain("Fix checked by reviewer");
  expect(rows()[0].textContent).not.toContain("discarded");
});

/** What `useFindings` answers, as text. */
function Probe({ team }: { team: string }) {
  const data = useFindings(team);
  return <output>{data ? data.findings.length : "unknown"}</output>;
}

test("useFindings: null while unknown, then the team's findings, read again every 5 s; an older brain hides them", async () => {
  vi.useFakeTimers();
  b.findingsList.mockResolvedValue({ findings: FOUR, files_changed: null });
  const r = render(<Probe team="shop" />);
  expect(screen.getByRole("status").textContent).toBe("unknown");
  await act(() => vi.advanceTimersByTimeAsync(0));
  expect(screen.getByRole("status").textContent).toBe("4");
  b.findingsList.mockResolvedValue({ findings: [], files_changed: null });
  await act(() => vi.advanceTimersByTimeAsync(5000));
  expect(screen.getByRole("status").textContent).toBe("0");
  r.rerender(<Probe team="other" />);
  expect(screen.getByRole("status").textContent).toBe("unknown");
  await act(() => vi.advanceTimersByTimeAsync(0));
  b.findingsList.mockRejectedValue(new Error("no method findings.list"));
  await act(() => vi.advanceTimersByTimeAsync(5000));
  expect(screen.getByRole("status").textContent).toBe("unknown");
  vi.useRealTimers();
});
