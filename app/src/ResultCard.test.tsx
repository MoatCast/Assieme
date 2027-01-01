import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import type { FindingsData, ReviewWaiting } from "./bridge";
import { b } from "./test/bridgeMock";
import { finding, FOUR, task } from "./test/fixtures/findings";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import { listModel } from "./listModel";
import ResultCard, { FindingsLine, HighFindings } from "./ResultCard";
import { MAP, pane, waitingFor } from "./test/fixtures/window";
import { button, flush } from "./test/helpers";

const map = MAP({ panes: [pane("builder", { state: "idle" }), pane("reviewer", { state: "idle" })] });
const work: Record<string, { summary: string | null; finished_at: string | null }> = {
  builder: { summary: "Read the sign-in code and reported four problems.", finished_at: "14:24" },
  reviewer: { summary: "I tried 12 attacks. The code stopped all 12.", finished_at: "14:31" },
};

const show = async (data: FindingsData | null, waiting: ReviewWaiting[] = []) => {
  const calls = { onFindings: vi.fn(), onReview: vi.fn(), onTerminal: vi.fn() };
  const r = render(<ResultCard team="shop" map={map} model={listModel(map, waiting, [], {})} data={data} waiting={waiting} {...calls} />);
  await flush();
  return { ...r, calls };
};
const headline = () => screen.getByRole("heading", { level: 3 }).textContent;
const primary = () => [...document.querySelectorAll(".ui-key-primary")].map((k) => k.textContent);

beforeEach(() => {
  vi.resetAllMocks();
  b.agentWork.mockImplementation(async (_: string, role: string) => ({ task: null, part: null, ...work[role] }));
});

const texts = (selector: string) => [...document.querySelectorAll(selector)].map((e) => e.textContent);
const change = (role: string, files: number, tests: ReviewWaiting["tests"] = { state: "ok", passed: 9, failed: 0, tested: "together" }): ReviewWaiting =>
  ({ ...waitingFor(role, 1), files: Array.from({ length: files }, (_, i) => `${role}-${i}.py`), tests });

test("open findings: the counts, the three that matter most and the last agent's finish", async () => {
  const { calls, container } = await show({ findings: [...FOUR].reverse(), files_changed: false });
  expect(headline()).toBe("4 findings · 2 high priority · No files changed");
  expect(screen.getByText("Finished at 14:31")).toBeInTheDocument();
  expect([...container.querySelectorAll("li")].map((li) => li.textContent)).toEqual([
    `HighSign-in accepts unlimited password attempts ›auth/login.py, line 42${FOUR[0].explanation}Confirmed by reviewer`,
    `HighFailed sign-ins write the password to the log ›auth/login.py, line 57${FOUR[1].explanation}Confirmed by reviewer`,
    `MediumSessions stay valid for an hour after sign-out ›auth/session.py, line 88${FOUR[2].explanation}Confirmed by reviewer`,
  ]);
  fireEvent.click(button("Failed sign-ins write the password to the log ›"));
  expect(calls.onFindings).toHaveBeenLastCalledWith(2);
  expect(primary()).toEqual(["View all findings"]);
  fireEvent.click(button("View all findings"));
  expect(calls.onFindings).toHaveBeenCalled();
});

test("no findings: the last finisher's own words and its terminal", async () => {
  const { calls, container } = await show({ findings: [], files_changed: false });
  expect(headline()).toBe("No findings · No files changed");
  expect(container.textContent).toContain("reviewer“I tried 12 attacks. The code stopped all 12.”");
  expect(container.textContent).not.toContain("four problems");
  fireEvent.click(button("Open reviewer’s terminal"));
  expect(calls.onTerminal).toHaveBeenCalledWith("reviewer");
});

test("several finished without findings: the closing words of the last agent that has any", async () => {
  b.agentWork.mockImplementation(async (_: string, role: string) =>
    ({ task: null, part: null, ...work[role], ...(role === "reviewer" && { summary: null }) }));
  const { container } = await show({ findings: [], files_changed: false });
  expect(container.textContent).toContain("builder“Read the sign-in code and reported four problems.”");
  expect(screen.getByText("Finished at 14:31")).toBeInTheDocument();
});

test("changes to review and open findings: Review changes is the main key", async () => {
  const waiting = [waitingFor("builder", 2), waitingFor("reviewer", 5, "other")];
  const { calls, container } = await show({ findings: [FOUR[2], FOUR[3]], files_changed: true }, waiting);
  expect(headline()).toBe("2 changes to review · 2 findings open");
  expect(container.querySelectorAll("li")).toHaveLength(1); // the other team's change is not this one's
  expect(primary()).toEqual(["Review changes"]);
  fireEvent.click(button("Review changes"));
  expect(calls.onReview).toHaveBeenCalledWith("builder");
  expect(button("View all findings")).toBeInTheDocument();
});

test("changes are listed by agent with their task, files and tests, and no finding item", async () => {
  b.agentWork.mockImplementation(async (_: string, role: string) =>
    ({ part: null, ...work[role], task: role === "builder" ? "Limit password attempts" : null }));
  await show({ findings: [FOUR[2], FOUR[3]], files_changed: true }, [change("builder", 2), change("reviewer", 1)]);
  expect(headline()).toBe("2 changes to review · 2 findings open");
  expect(texts(".result-changes li")).toEqual(["reviewer1 change1 fileTests pass", "builderLimit password attempts2 filesTests pass"]); // review order: smaller first
  expect(document.querySelectorAll(".result-changes .ui-mark")).toHaveLength(2);
  expect(document.querySelector(".finding-item")).toBeNull();
});

test("failed tests say how many, and unknown tests say nothing", async () => {
  await show({ findings: [], files_changed: true },
    [change("builder", 2, { state: "bad", passed: 7, failed: 2 }), change("reviewer", 1, null)]);
  expect(texts(".result-changes li")).toEqual(["reviewer1 change1 file", "builder1 change2 files2 tests failed"]);
  expect(document.querySelectorAll(".result-changes .ui-mark")).toHaveLength(1);
});

test.each<[string, NonNullable<ReviewWaiting["tests"]>, string, boolean]>([
  ["together with main now", { state: "ok", passed: 9, failed: 0, tested: "together" }, "Tests pass", false],
  ["before main changed", { state: "ok", passed: 9, failed: 0, tested: "earlier" }, "Tests passed earlier", true],
  ["without main, as they conflict", { state: "ok", passed: 9, failed: 0, tested: "conflict" }, "Tested on its own branch only", true],
  ["by an older service", { state: "ok", passed: 9, failed: 0 }, "Tested on its own branch only", true],
  ["with no test in them", { state: "ok", passed: null, failed: null, tested: "together", none_ran: true }, "No test ran", true],
  ["and stopped", { state: "bad", passed: null, failed: null, tested: "together", unfinished: true, none_failed: true }, "Some tests did not finish", true],
  ["and failed without counts beside others that did not run", { state: "bad", passed: null, failed: null, tested: "together", unfinished: true }, "Tests failed", false],
  ["and stopped after a failure", { state: "bad", passed: 7, failed: 2, tested: "together", unfinished: true }, "2 tests failed", false],
  ["and failed without counts", { state: "bad", passed: null, failed: null, tested: "together" }, "Tests failed", false],
])("the team's card says of tests that ran %s", async (_, tests, text, neutral) => {
  await show({ findings: [], files_changed: true }, [change("builder", 2, tests)]);
  expect(texts(".result-tests")).toEqual([text]);
  expect(!!document.querySelector(".result-tests .ui-spinner.pending")).toBe(neutral);
});

test("a stopped agent's change has a row too", async () => {
  b.agentWork.mockImplementation(async (_: string, role: string) =>
    ({ part: null, summary: null, finished_at: "14:00", task: `${role}'s task` }));
  const stopped = MAP({ panes: [pane("builder", { state: "exited" }), pane("reviewer", { state: "idle" })] });
  render(<ResultCard team="shop" map={stopped} model={listModel(stopped, [change("builder", 2)], [], {})} data={null}
    waiting={[change("builder", 2)]} onFindings={vi.fn()} onReview={vi.fn()} onTerminal={vi.fn()} />);
  await flush();
  expect(texts(".result-changes li")).toEqual(["builderbuilder's task2 filesTests pass"]);
});

test("more than three changes: three rows and how many more", async () => {
  await show({ findings: [], files_changed: true }, ["builder", "reviewer", "tester", "docs"].map((role) => change(role, 1)));
  expect(document.querySelectorAll(".result-changes li")).toHaveLength(3);
  expect(screen.getByText("1 more")).toBeInTheDocument();
});

test("high priority fixes among the changes are named until they are merged", async () => {
  const fixed = (id: number, over = {}) => finding({ id, state: "fixed", task: task({ status: "done" }), ...over });
  const two = await show({ findings: [fixed(1), fixed(2), fixed(3, { priority: "medium" })], files_changed: true }, [change("builder", 2)]);
  expect(screen.getByText("Includes 2 high priority fixes, not merged yet")).toBeInTheDocument();
  expect(primary()).toEqual(["Review changes"]);
  two.unmount();
  const one = await show({ findings: [fixed(1)], files_changed: true }, [change("builder", 2)]);
  expect(screen.getByText("Includes 1 high priority fix, not merged yet")).toBeInTheDocument();
  one.unmount();
  await show({ findings: [fixed(1, { task: task({ status: "done", merged: true }) }), fixed(3, { priority: "medium" })], files_changed: true },
    [change("builder", 2)]);
  expect(document.querySelector(".result-note")).toBeNull();
});

test("changes and no findings", async () => {
  await show({ findings: [finding({ state: "fixed" })], files_changed: true }, [waitingFor("builder", 2)]);
  expect(headline()).toBe("2 changes to review");
  expect(screen.queryByRole("button", { name: "View all findings" })).toBeNull();
});

test("files that changed, with nothing left to review, are not called unchanged", async () => {
  await show({ findings: FOUR, files_changed: true });
  expect(headline()).toBe("4 findings · 2 high priority");
});

test("without findings from the service: changes to review still show, else no card", async () => {
  const none = await show(null);
  expect(none.container.textContent).toBe("");
  none.unmount();
  await show(null, [waitingFor("builder", 1)]);
  expect(headline()).toBe("1 change to review");
});

test("the findings line counts the open ones, and is absent without any", () => {
  const onOpen = vi.fn();
  const one = render(<FindingsLine all={[FOUR[2], finding({ id: 9, state: "ignored" })]} onOpen={onOpen} />);
  expect(one.container.textContent).toBe("1 findingView all findings ›");
  fireEvent.click(button("View all findings ›"));
  expect(onOpen).toHaveBeenCalled();
  one.rerender(<FindingsLine all={[finding({ state: "fixed" })]} onOpen={onOpen} />);
  expect(one.container.textContent).toBe("");
});

test("the high priority findings: open ones only, at most three, and each row opens its own", () => {
  const onOpen = vi.fn();
  const five = [FOUR[2], FOUR[1], FOUR[0], finding({ id: 6, checks: [], at_ms: 2 }), finding({ id: 5, checks: [], at_ms: 1 })];
  const r = render(<HighFindings all={five} onOpen={onOpen} />);
  expect(screen.getByRole("list", { name: "High priority findings" })).toBeInTheDocument();
  const rows = screen.getAllByRole("button");
  expect(rows).toHaveLength(3);
  expect(rows[0]).toHaveAccessibleName("High priority Sign-in accepts unlimited password attempts auth/login.py, line 42 Not confirmed");
  expect(rows[2].textContent).toBe("High priority Sign-in accepts unlimited password attempts auth/login.py, line 42 Confirmed");
  expect(document.querySelectorAll(".finding-item .ui-mark")).toHaveLength(1);
  fireEvent.click(rows[0]);
  expect(onOpen).toHaveBeenLastCalledWith(5);
  r.rerender(<HighFindings all={[FOUR[2], FOUR[3], { ...FOUR[0], state: "fixed" }]} onOpen={onOpen} />);
  expect(r.container.innerHTML).toBe("");
});

test("the last agent finished without a report: its own last activity is the finish", async () => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date(2026, 11, 23, 14, 40)); // each agent was last active 2 minutes ago
  try {
    b.agentWork.mockImplementation(async (_: string, role: string) =>
      ({ task: null, part: null, ...work[role], ...(role === "reviewer" && { summary: null, finished_at: null }) }));
    await show({ findings: FOUR, files_changed: false });
    expect(screen.getByText("Finished at 14:38")).toBeInTheDocument();
  } finally { vi.useRealTimers(); }
});

test("tasks still in To do are named, and an older brain names none", async () => {
  const line = async (tasks: object | undefined) => {
    const m = { ...map, tasks } as typeof map;
    const r = render(<ResultCard team="shop" map={m} model={listModel(m, [], [], {})} data={{ findings: [], files_changed: false }} waiting={[]}
      onFindings={vi.fn()} onReview={vi.fn()} onTerminal={vi.fn()} />);
    await flush();
    const out = r.container.querySelector(".result-todo")?.textContent ?? null;
    r.unmount();
    return out;
  };
  const counts = { done: 1, review: 0, total: 5 };
  expect(await line({ ...counts, todo: ["Add CSV export"] })).toBe("1 of 5 tasks is still in To do: Add CSV export");
  expect(await line({ done: 0, review: 0, total: 1, todo: ["Add CSV export"] })).toBe("1 of 1 task is still in To do: Add CSV export");
  expect(await line({ ...counts, todo: ["A", "B"] })).toBe("2 of 5 tasks are still in To do: A and B");
  expect(await line({ ...counts, todo: ["A", "B", "C", "D"] })).toBe("4 of 5 tasks are still in To do: A, B and 2 more");
  expect(await line({ ...counts, todo: [] })).toBeNull();
  expect(await line(counts)).toBeNull();
  expect(await line(undefined)).toBeNull();
});
