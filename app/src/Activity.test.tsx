import { act, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import type { ActivityRow } from "./bridge";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import Activity from "./Activity";

const today = (() => { const d = new Date(); return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`; })();
const row = (id: string, over: Partial<ActivityRow> = {}): ActivityRow =>
  ({ id, at: "14:02", day: today, title: `Row ${id}`, reason: `Because ${id}`, by: "you", ok: true, action: "x", undo: null, agent: null, outcome: null, outcome_at: null, check_until: null, measured: null, problem: null, ...over });
const open = async (rows: ActivityRow[]) => {
  b.activityList.mockResolvedValue({ rows });
  render(<Activity team="shop" pollMs={100000} />);
  await act(async () => {});
};

beforeEach(() => { vi.resetAllMocks(); });

test("filters ask the brain", async () => {
  await open([]);
  expect(b.activityList).toHaveBeenLastCalledWith("shop", "all");
  fireEvent.click(screen.getByRole("radio", { name: "By you" }));
  await act(async () => {});
  expect(b.activityList).toHaveBeenLastCalledWith("shop", "you");
  fireEvent.click(screen.getByRole("radio", { name: "By Assieme" }));
  await act(async () => {});
  expect(b.activityList).toHaveBeenLastCalledWith("shop", "auto");
});

test("rows are grouped by day", async () => {
  await open([row("1"), row("2", { day: "2026-01-02" })]);
  expect(screen.getByText("Today")).toBeInTheDocument();
  expect(screen.getByText("2 Jan")).toBeInTheDocument(); // an earlier day reads as the sidebar writes it
  expect(screen.getByText("Because 1")).toBeInTheDocument();
});

test("the button says what the brain says, and rows without one have none", async () => {
  await open([row("1", { undo: { label: "Undo" } }), row("2", { undo: { label: "Stop" } }), row("3")]);
  expect(screen.getByRole("button", { name: "Undo" })).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Stop" })).toBeInTheDocument();
  expect(screen.getByTestId("row-3").querySelector("button")).toBeNull();
});

test("a refused Undo shows its message on the row", async () => {
  b.activityUndo.mockResolvedValue({ ok: false, detail: "This was already undone." });
  await open([row("1", { undo: { label: "Undo" } })]);
  fireEvent.click(screen.getByRole("button", { name: "Undo" }));
  await act(async () => {});
  expect(b.activityUndo).toHaveBeenCalledWith("1");
  expect(screen.getByText("This was already undone.")).toBeInTheDocument();
});

test("Undo refreshes the list, and its button waits while pending", async () => {
  let done: (v: unknown) => void = () => {};
  b.activityUndo.mockReturnValue(new Promise((r) => { done = r; }));
  await open([row("1", { undo: { label: "Undo" } })]);
  const before = b.activityList.mock.calls.length;
  fireEvent.click(screen.getByRole("button", { name: "Undo" }));
  await act(async () => {});
  expect((screen.getByRole("button", { name: "Undo" }) as HTMLButtonElement)).toBeDisabled();
  fireEvent.click(screen.getByRole("button", { name: "Undo" }));
  expect(b.activityUndo).toHaveBeenCalledTimes(1);
  await act(async () => { done({ ok: true, detail: "" }); });
  expect(b.activityList.mock.calls.length).toBeGreaterThan(before);
});

test("an empty list says so", async () => {
  await open([]);
  expect(screen.getByText("No activity yet.")).toBeInTheDocument();
});

test("Stop on an added agent asks first, and Keep it running changes nothing", async () => {
  b.activityUndo.mockResolvedValue({ ok: true, detail: "" });
  await open([row("1", { undo: { label: "Stop", confirm: "This ends builder-1." } })]);
  fireEvent.click(screen.getByRole("button", { name: "Stop" }));
  expect(screen.getByText("This ends builder-1.")).toBeInTheDocument();
  expect(b.activityUndo).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Keep it running" }));
  expect(b.activityUndo).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Stop" }));
  fireEvent.click(screen.getByRole("button", { name: "Stop it" }));
  await act(async () => {});
  expect(b.activityUndo).toHaveBeenCalledWith("1");
});

test("Assieme's fixes are fix rows, with their outcome as icon and words", async () => {
  await open([row("f", { by: "auto", action: "nudge", agent: "builder-3", title: "Asked builder-3 to try another way", outcome: "still_stuck",
    measured: { minutes: 9, what: "the same test failed 4 times", tokens: null } })]);
  expect(screen.getByText("! Still stuck")).toBeInTheDocument();
  expect(screen.getByTestId("fix-text").textContent).toBe("builder-3 made no progress for 9 min → Assieme asked it to try another way");
  expect(screen.getByLabelText("Assieme")).toBeInTheDocument();
  expect(screen.getByText("The same test failed 4 times.")).toBeInTheDocument();
});

test("Send now on a held row sends the held messages and says how many", async () => {
  b.heldSendNow.mockResolvedValue({ sent: 12 });
  await open([row("q", { by: "auto", action: "quiet", agent: "reviewer", held_for: "planner", outcome: "fixed", undo: { label: "Stop" } })]);
  fireEvent.click(screen.getByRole("button", { name: "Send now" }));
  await act(async () => {});
  expect(b.heldSendNow).toHaveBeenCalledWith("shop", "planner");
  expect(screen.getByText("12 held messages sent.")).toBeInTheDocument();
});

test("Send now on a held row says what keeps the messages", async () => {
  b.heldSendNow.mockResolvedValue({ sent: 0, at: "14:32", text: null, detail: "Answer `planner`'s question first." });
  await open([row("q", { by: "auto", action: "quiet", agent: "reviewer", held_for: "planner", outcome: "fixed", undo: { label: "Stop" } })]);
  fireEvent.click(screen.getByRole("button", { name: "Send now" }));
  await act(async () => {});
  expect(document.body.textContent).toContain("Answer planner's question first.");
  expect(document.body.textContent).not.toContain("0 held messages");
});

test("a refusal that arrives as plain text, as the app's bridge sends it, is shown as it is", async () => {
  b.heldSendNow.mockRejectedValue("no method held.send_now");
  await open([row("1", { action: "quiet", by: "auto", agent: "planner", held_for: "planner" })]);
  fireEvent.click(screen.getByRole("button", { name: "Send now" }));
  await act(async () => {});
  expect(screen.getByText("no method held.send_now")).toBeInTheDocument();
});

test("a checking fix shows its end time, and the agent filter narrows the rows", async () => {
  await open([
    row("a", { by: "auto", action: "nudge", agent: "builder-3", outcome: "checking", check_until: "14:32" }),
    row("b", { agent: "builder-1", title: "You answered builder-1" }),
  ]);
  expect(screen.getByText("◌ Checking until 14:32")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Agent filter" }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: "builder-1" }));
  expect(screen.queryByText("◌ Checking until 14:32")).toBeNull();
  expect(screen.getByTestId("row-b")).toBeInTheDocument();
});
