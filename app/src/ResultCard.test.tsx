import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import type { FindingsData, ReviewWaiting } from "./bridge";
import { b } from "./test/bridgeMock";
import { finding, FOUR } from "./test/fixtures/findings";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import { listModel } from "./listModel";
import ResultCard, { FindingsLine } from "./ResultCard";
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

test("open findings: the counts, the two that matter most and the last agent's finish", async () => {
  const { calls, container } = await show({ findings: [...FOUR].reverse(), files_changed: false });
  expect(headline()).toBe("4 findings · 2 high priority · No files changed");
  expect(screen.getByText("Finished at 14:31")).toBeInTheDocument();
  expect([...container.querySelectorAll("li")].map((li) => li.textContent)).toEqual([
    "HighSign-in accepts unlimited password attemptsauth/login.py, line 42Confirmed by reviewer",
    "HighFailed sign-ins write the password to the logauth/login.py, line 57Confirmed by reviewer",
  ]);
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
  expect(container.querySelectorAll("li")).toHaveLength(2);
  expect(primary()).toEqual(["Review changes"]);
  fireEvent.click(button("Review changes"));
  expect(calls.onReview).toHaveBeenCalledWith("builder");
  expect(button("View all findings")).toBeInTheDocument();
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
