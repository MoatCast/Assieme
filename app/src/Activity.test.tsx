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

beforeEach(() => { vi.resetAllMocks(); b.listTeams.mockResolvedValue({ teams: [], found_agents: [] }); });

test("filters ask the brain", async () => {
  await open([]);
  expect(b.activityList).toHaveBeenLastCalledWith("shop", "all", null);
  fireEvent.click(screen.getByRole("radio", { name: "By you" }));
  await act(async () => {});
  expect(b.activityList).toHaveBeenLastCalledWith("shop", "you", null);
  fireEvent.click(screen.getByRole("radio", { name: "By Assieme" }));
  await act(async () => {});
  expect(b.activityList).toHaveBeenLastCalledWith("shop", "auto", null);
  fireEvent.click(screen.getByRole("radio", { name: "By agents" }));
  await act(async () => {});
  expect(b.activityList).toHaveBeenLastCalledWith("shop", "agent", null);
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
  expect(screen.getByText("Still stuck")).toBeInTheDocument();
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

test("a checking fix shows its end time", async () => {
  await open([row("a", { by: "auto", action: "nudge", agent: "builder-3", outcome: "checking", check_until: "14:32" })]);
  expect(screen.getByText("Checking until 14:32")).toBeInTheDocument();
});

test("Show activity for lists every role of the team, and the choice goes to the service", async () => {
  b.listTeams.mockResolvedValue({ teams: [{ name: "shop", kind: "assieme", agents: 3, roles: ["planner", "builder-1", "builder-3"] }], found_agents: [] });
  // builder-1 alone has a row, yet the menu still offers planner and builder-3
  b.activityList.mockImplementation(async (_t: string, _f: string, agent: string | null) =>
    ({ rows: agent === "builder-1" ? [row("b", { agent: "builder-1", title: "You answered builder-1" })] : [row("b", { agent: "builder-1", title: "You answered builder-1" }), row("p", { agent: "planner", title: "You answered planner" })] }));
  render(<Activity team="shop" pollMs={100000} />);
  await act(async () => {});
  fireEvent.click(screen.getByRole("button", { name: "Agent filter" }));
  expect(screen.getAllByRole("menuitemradio").map((x) => x.textContent)).toEqual(["All agents", "planner", "builder-1", "builder-3"]);
  expect(screen.getByRole("menuitemradio", { name: "All agents" })).toHaveAttribute("aria-checked", "true");
  fireEvent.click(screen.getByRole("menuitemradio", { name: "builder-1" }));
  await act(async () => {});
  expect(b.activityList).toHaveBeenLastCalledWith("shop", "all", "builder-1");
  expect(screen.queryByTestId("row-p")).toBeNull();
  expect(screen.getByTestId("row-b")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("radio", { name: "By you" })); // it narrows the chosen tab
  await act(async () => {});
  expect(b.activityList).toHaveBeenLastCalledWith("shop", "you", "builder-1");
});

/** 14:28 on the day `plus` days from today, as the ISO time the service sends. */
const at = (plus: number, hour = 14, minute = 28) => { const d = new Date(); d.setDate(d.getDate() + plus); d.setHours(hour, minute, 0, 0); return d.toISOString(); };

test("a merge or discard says until when Undo stays, as the Mac's clock reads", async () => {
  await open([
    row("m", { kind: "merge", reason: "4 files changed.", undo: { label: "Undo" }, undo_until: at(1) }),
    row("d", { kind: "discard", reason: "Assieme keeps its copy’s branch, so Undo brings the changes back to review.", undo: { label: "Undo" }, undo_until: at(0, 23, 59) }),
  ]);
  expect(screen.getByText("4 files changed. Undo until 14:28 tomorrow.")).toBeInTheDocument();
  expect(screen.getByText(/so Undo brings the changes back to review\. Undo until 23:59 today\.$/)).toBeInTheDocument();
});

test("an answer the agent has not read keeps its Undo until the agent reads it", async () => {
  await open([row("a", { kind: "answer", agent: "reviewer", reason: "Waiting until reviewer finishes its current step.", undo: { label: "Undo" }, undo_until: null })]);
  expect(screen.getByText("Waiting until reviewer finishes its current step. Undo until reviewer reads it.")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Undo" })).toBeInTheDocument();
});

test("a row whose Undo has ended says why and has no button", async () => {
  await open([
    row("r", { kind: "answer", agent: "builder-1", reason: "Saved to the team brief as a decision.", undo_ended: "builder-1 read it at 11:41." }),
    row("m", { kind: "merge", reason: "4 files changed.", undo_ended: "2 later merges change the same files." }),
  ]);
  expect(screen.getByText("Saved to the team brief as a decision. Undo has ended: builder-1 read it at 11:41.")).toBeInTheDocument();
  expect(screen.getByText("Revert it by hand from main. Undo has ended: 2 later merges change the same files.")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Undo" })).toBeNull();
});

test("an added agent says how long Stop stays, and the branch of a merge reads as code", async () => {
  const until = new Date(); until.setHours(23, 59, 0, 0);
  await open([row("1", { action: "add_agent", title: "You added builder-1", undo: { label: "Stop" }, undo_until: until.toISOString() }),
    row("2", { action: "merge", agent: "builder", title: "You merged builder's work into main" }),
    row("3", { action: "answer", agent: "builder", title: "You answered builder: “Merge it into main”" })]);
  expect(screen.getByText("Because 1 You can stop it here until 23:59 today.")).toBeInTheDocument();
  expect([...screen.getByTestId("row-2").querySelectorAll("code")].map((c) => c.textContent)).toEqual(["builder", "main"]);
  expect([...screen.getByTestId("row-3").querySelectorAll("code")].map((c) => c.textContent)).toEqual(["builder"]);
});
