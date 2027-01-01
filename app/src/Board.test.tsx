import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import type { BoardCard, BoardData, Pane, ReviewWaiting } from "./bridge";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import Board, { cardState } from "./Board";
import { finding, task } from "./test/fixtures/findings";
import { flush } from "./test/helpers";

const card = (id: string, over: Partial<BoardCard> = {}): BoardCard => ({
  id, title: `task ${id}`, role: "builder-1", status: "todo", by: "planner", note: "", said: "", needs_you: false, moved_s: 0, ...over,
});
const BOARD = (cards: BoardCard[], over: Partial<BoardData> = {}): BoardData => ({ team: "shop", title: "Retry with backoff", cards, spend: null, ...over });

const open = async (data: BoardData, props: Partial<Parameters<typeof Board>[0]> = {}) => {
  b.boardGet.mockResolvedValue(data);
  const calls = { term: vi.fn(), review: vi.fn(), task: vi.fn() };
  const view = render(<Board team="shop" pollMs={100000} helping={[]} onNewTask={calls.task} onOpenTerminal={calls.term} onReview={calls.review} {...props} />);
  await flush();
  return { ...calls, ...view };
};
/** A card's lines under its title, without the texts that show on pointing. */
const news = (id: string) => [...screen.getByTestId(`task-${id}`).querySelectorAll(".task-line")].map((l) => {
  const line = l.cloneNode(true) as HTMLElement;
  line.querySelectorAll("[role=tooltip]").forEach((t) => t.remove());
  return line.textContent;
});
/** A card's menu, with the list under "Move to" or "Give it to" open beside it. */
const menuOf = (id: string, sub?: "Move to" | "Give it to") => {
  fireEvent.click(screen.getByRole("button", { name: `More for task ${id}` }));
  if (sub) fireEvent.click(screen.getByRole("menuitem", { name: new RegExp(`^${sub}`) }));
};
const column = (name: string) => within(screen.getByRole("region", { name }));

beforeEach(() => {
  vi.resetAllMocks();
  b.paneAct.mockResolvedValue({ ok: true, detail: "" });
  b.previewList.mockResolvedValue([]);
});

const BRANCH = { ahead: 2, files: 1, add: 4, del: 2, tests: null, notes: [] };

test("Done for work that isn't merged says so in its menu and notice", async () => {
  b.boardMoveTell.mockResolvedValue({ told: "now" });
  const { review } = await open(BOARD([card("1", { status: "doing", branch: BRANCH }), card("2", { status: "doing", branch: { ...BRANCH, ahead: 0 } })]));
  menuOf("1", "Move to");
  expect(screen.getByRole("menuitemradio", { name: /^Done/ }).textContent).toContain("builder-1 is told the task is done. Its changes are not merged.");
  fireEvent.click(screen.getByRole("menuitemradio", { name: /^Done/ }));
  await flush();
  const status = () => screen.getByRole("status");
  expect(status().textContent).toContain("Moved to Done. builder-1’s changes are not merged.");
  expect(within(status()).getByRole("button", { name: "Move back" })).toBeInTheDocument();
  fireEvent.click(within(status()).getByRole("button", { name: "Review changes" }));
  expect(review).toHaveBeenCalledWith("shop", "builder-1");
  menuOf("2", "Move to"); // all merged: today's notice
  fireEvent.click(screen.getByRole("menuitemradio", { name: /^Done/ }));
  await flush();
  expect(status().textContent).toContain("Moved to Done. builder-1 was told the task is done.");
  expect(within(status()).queryByRole("button", { name: "Review changes" })).toBeNull();
});

test("two chosen cards with work that isn't merged say so before and after the move", async () => {
  b.boardMoveTell.mockResolvedValue({ told: "now" });
  await open(BOARD([card("1", { role: "builder-3", status: "doing", branch: BRANCH }), card("2", { status: "doing", branch: BRANCH })]));
  for (const id of ["1", "2"]) fireEvent.click(screen.getByTestId(`task-${id}`), { metaKey: true });
  fireEvent.click(screen.getByRole("button", { name: "Move to…" }));
  const done = screen.getByRole("menuitemradio", { name: /^Done/ });
  expect(done.textContent).toContain("builder-3 and builder-1 are told their tasks are done. Their changes are not merged.");
  fireEvent.click(done);
  await flush();
  expect(screen.getByRole("status").textContent).toContain("Moved 2 tasks to Done. Their changes are not merged.");
});

test("a move held behind a question, of work that isn't merged, says both", async () => {
  b.boardMoveTell.mockResolvedValue({ told: "question" });
  await open(BOARD([card("1", { status: "doing", branch: BRANCH })]));
  menuOf("1", "Move to");
  fireEvent.click(screen.getByRole("menuitemradio", { name: /^Done/ }));
  await flush();
  expect(screen.getByRole("status").textContent).toContain("Moved to Done. builder-1 is told after you answer its question. Its changes are not merged.");
});

test("the planner's own card says it plans, the head leaves it out, and in Done it counts what it made", async () => {
  const own = { own: true, role: "planner", by: "you", status: "doing" as const,
    agent: { role: "planner", state: "working" as const, since_s: 120, detail: "", fix: null, reachable: true } };
  const made = ["2", "3", "4", "5", "6", "7"].map((id) => card(id, id === "7" ? { status: "done", moved_s: 60 } : {}));
  const view = await open(BOARD([card("1", own), ...made]));
  expect(news("1")).toEqual(["Planning. Its tasks appear here."]);
  expect(screen.getByText("1 of 6 tasks done").textContent).toBe("1 of 6 tasks done");
  expect(screen.getByText("1 of 6 tasks done")).toHaveAttribute("tabindex", "0");
  expect(screen.getByText("1 of 6 tasks done")).toHaveAccessibleDescription("Planned by planner");
  view.unmount();
  await open(BOARD([card("1", { ...own, status: "done", agent: null, moved_s: 3 * 3600 }), ...made]));
  expect(news("1")).toEqual(["planner made 6 tasks"]);
});

test("a working card has no line, its musician says since when; a paused one resumes at its agent", async () => {
  const agent = (over: object) => ({ role: "builder-1", state: "working" as const, since_s: 120, detail: "", fix: null, reachable: true, ...over });
  const pause = { id: "p", text: "No progress.", buttons: [{ id: "resume", label: "Resume", kind: "action" as const }], pause: { at: "14:12", of: "x" } };
  const { term } = await open(BOARD([
    card("1", { status: "doing", agent: agent({}) }),
    card("2", { status: "doing", agent: agent({ since_s: 7200 }) }),
    card("3", { status: "doing", agent: agent({ state: "stuck", fix: pause }) }),
    card("4", { status: "review", said: "Committed. Ready to review.", branch: BRANCH }),
    card("5", { status: "done", said: "merged into main", moved_s: 7200 }),
  ]));
  expect([news("1"), news("2")]).toEqual([[], []]);
  expect(screen.getByTestId("task-1").querySelector(".task-face")).toHaveAccessibleDescription(/^Working since \d\d:\d\d$/);
  const paused = screen.getByTestId("task-3");
  expect(news("3")).toEqual(["Paused at 14:12"]);
  expect(within(paused).getByText("Paused at 14:12")).toHaveAccessibleDescription("The task waits until builder-1 resumes.");
  fireEvent.click(within(paused).getByRole("button", { name: "Resume" })); // its own buttons are at the agent
  expect(b.paneAct).not.toHaveBeenCalled();
  expect(term).toHaveBeenCalledWith("builder-1");
  expect(screen.getByTestId("task-4").textContent).not.toContain("Ready to review");
  expect(news("5")[0]).toMatch(/^builder-1, merged \d\d:\d\d$/);
});

test("Assieme helping, and a running preview with a still mark", async () => {
  b.previewList.mockResolvedValue([PREVIEW("builder-1")]);
  await open(BOARD([
    card("1", { status: "doing", agent: { role: "builder-1", state: "stuck", since_s: 60, detail: "", fix: null, reachable: true } }),
    card("2", { status: "review", branch: BRANCH }),
  ]), { helping: ["builder-1"] });
  expect(news("1")).toEqual(["Assieme is helping it"]);
  const preview = screen.getByTestId("task-2");
  expect(within(preview).getByRole("button", { name: "Open preview" })).toHaveAccessibleDescription("Running at localhost:5175");
  expect(preview.querySelector(".ui-spinner")).toBeNull();
});

test("cards sit in their columns, with the head counting them, and no planner named for the person's own tasks", async () => {
  await open(BOARD([
    card("1", { role: null, by: "you" }), card("2", { status: "doing" }), card("3", { status: "done", note: "see retry.py", said: "212 tests pass", moved_s: 540 }),
  ]));
  expect(screen.getByRole("heading", { name: "Retry with backoff" })).toBeInTheDocument();
  expect(screen.getByText("1 of 3 tasks done")).not.toHaveAttribute("tabindex"); // no second fact
  expect(screen.queryByText(/Today:/)).toBeNull();
  expect(column("To do").getByText("task 1")).toBeTruthy();
  expect(news("1")).toEqual([]); // nobody has it: "Give it to" says so
  expect(column("Doing").getByText("task 2")).toBeTruthy();
  expect(news("3")).toEqual(["builder-1, 212 tests pass"]);
  expect(screen.queryByText(/see retry\.py/)).toBeNull(); // a done card keeps to what happened
  expect(column("Review").queryByText(/No work to review yet/)).toBeNull(); // Paper leaves an empty column empty
});

test("a card whose agent makes no progress, has work waiting or asks says so in a few words, and opens the agent", async () => {
  const agent = (role: string, state: Pane["state"]) => ({ status: "doing" as const, role, agent: { role, state, since_s: 1080, detail: "", reachable: true,
    fix: { id: "f1", text: "Use a flag?", buttons: [{ id: "b1", label: "Yes", kind: "answer" as const }] } } });
  const { term } = await open(BOARD([card("1", agent("builder-1", "asking")), card("2", agent("builder-3", "stuck")), card("3", agent("builder-2", "waiting"))]));
  expect([news("1"), news("2"), news("3")]).toEqual([["Has a question"], ["No progress"], ["Has work waiting"]]);
  expect(screen.queryByText(/Use a flag/)).toBeNull(); // the question and its answers are at the agent
  expect(screen.queryByRole("button", { name: "Yes" })).toBeNull();
  const press = (id: string, name: string) => fireEvent.click(within(screen.getByTestId(`task-${id}`)).getByRole("button", { name }));
  press("1", "Answer");
  press("2", "See why");
  press("3", "See why");
  expect(term.mock.calls).toEqual([["builder-1"], ["builder-3"], ["builder-2"]]);
});

test("at a limit, idle or stopped: the card says it quietly, with no key", async () => {
  const agent = (state: Pane["state"]) => ({ status: "doing" as const, agent: { role: "builder-1", state, since_s: 5, detail: "", fix: null, reachable: true } });
  await open(BOARD([card("1", agent("at-limit")), card("2", agent("idle")), card("3", agent("exited")), card("4")]));
  expect(["1", "2", "3", "4"].map(news)).toEqual([["Waiting for a limit"], ["Not working right now"], ["Stopped"], ["builder-1 takes it next"]]);
  expect(screen.queryByRole("button", { name: /Answer|See why|Resume/ })).toBeNull();
});

test("a review card shows its branch, and Review opens that agent's review", async () => {
  const { review } = await open(BOARD([
    card("1", { status: "review", branch: { ahead: 2, files: 3, add: 42, del: 6, tests: { state: "ok", text: "Tests pass, 212 of 212", passed: 212, failed: 0 }, notes: ["reviewer", "qa", "reviewer"] } }),
    card("2", { status: "review", role: "builder-2", branch: { ahead: 0, files: 0, add: 0, del: 0, tests: null, notes: [] } }),
    card("3", { status: "review", role: "builder-9", branch: null, note: "ready when you are" }),
    card("4", { status: "review", role: "builder-4", branch: { ...BRANCH, tests: { state: "none", text: "Tests passed earlier" } } }),
    card("5", { status: "review", role: "builder-5", branch: { ...BRANCH, tests: { state: "ok", text: "Tests pass, 9 of 10", passed: 9, failed: 1 } } }),
  ]));
  const one = screen.getByTestId("task-1");
  expect(news("1")).toEqual(["Tests pass", "3 comments"]);
  // a second fact shows on keyboard focus too
  for (const [words, tip] of [["Tests pass", "212 of 212, after the last edit"], ["3 comments", "From reviewer and qa"], ["+42 −6", "3 files"]]) {
    const el = within(one).getByText((_, e) => e?.textContent === words && e.hasAttribute("tabindex"));
    expect(el).toHaveAttribute("tabindex", "0");
    expect(el).toHaveAccessibleDescription(tip);
  }
  fireEvent.click(within(one).getByRole("button", { name: "Review" }));
  expect(review).toHaveBeenCalledWith("shop", "builder-1");
  expect(within(screen.getByTestId("task-2")).queryByRole("button", { name: "Review" })).toBeNull();
  expect(screen.getByTestId("task-3").textContent).not.toContain("ready when you are"); // its notes are in Edit…
  expect([news("4"), news("5")]).toEqual([["Tests passed earlier"], ["Tests pass, 9 of 10"]]); // the service's words, where they say more
  expect(screen.queryByText(/No work to review yet/)).toBeNull();
});

test("a card waiting for the person says so, and Answer opens who asks; a merge says when", async () => {
  const { term } = await open(BOARD([
    card("1", { role: null, needs_you: true, note: "see retry.py", said: "planner asks: flag or main?" }),
    card("2", { status: "done", said: "merged into main", moved_s: 5 }),
    card("4", { status: "done", note: "merged into the notes only", moved_s: 5 }),
    card("5", { role: null, by: "you", needs_you: true, note: "see retry.py" }),
    card("6", { role: "builder-2", needs_you: true, said: "Flag or main?" }),
  ]));
  expect([news("1"), news("5"), news("6")]).toEqual([["planner asks: flag or main?"], ["Waiting for your answer"], ["Has a question"]]);
  expect(within(screen.getByTestId("task-1")).getByText("planner").tagName).toBe("CODE");
  fireEvent.click(within(screen.getByTestId("task-1")).getByRole("button", { name: "Answer" }));
  expect(term).toHaveBeenLastCalledWith("planner");
  expect(within(screen.getByTestId("task-5")).queryByRole("button", { name: "Answer" })).toBeNull(); // no agent to open
  fireEvent.click(within(screen.getByTestId("task-6")).getByRole("button", { name: "Answer" }));
  expect(term).toHaveBeenLastCalledWith("builder-2");
  expect(news("2")[0]).toMatch(/^builder-1, merged \d\d:\d\d$/);
  expect(news("4")).toEqual(["builder-1"]);
});

test("a card's notes and its agent's latest line are not on it; Edit… has the notes", async () => {
  b.boardEdit.mockResolvedValue({});
  await open(BOARD([card("1", { note: "see retry.py" }), card("2", { note: "see retry.py", said: "halfway there" })]));
  expect(screen.queryByText(/see retry\.py|halfway there/)).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "More for task 2" }));
  fireEvent.click(screen.getByRole("menuitem", { name: /Edit/ }));
  expect((screen.getByLabelText("Notes") as HTMLTextAreaElement).value).toBe("see retry.py");
});

test.each([
  ["unsent_text", "builder-1 is told once you send or clear your text in its terminal."],
  ["question", "builder-1 is told after you answer its question."],
  ["paused", "builder-1 is told when it carries on."],
  ["no_brief", "It wasn’t told: it never got its brief. Restart it first."],
  ["not_running", "It wasn’t told: it isn’t running."],
] as const)("Give it to says what happened when the agent wasn't told at once: %s", async (told, says) => {
  b.boardAssign.mockResolvedValue({ told });
  await open(BOARD([card("1", { role: null, by: "you" })], {}), { roles: ["builder-1"] });
  menuOf("1", "Give it to");
  fireEvent.click(screen.getByRole("menuitemradio", { name: "builder-1" }));
  await flush();
  expect(screen.getByRole("status").textContent).toContain(`Given to builder-1. ${says}`);
});

test("a move or a removal held behind a question doesn't claim the agent knows yet", async () => {
  b.boardMoveTell.mockResolvedValue({ told: "question" });
  b.boardRemove.mockResolvedValue({ ok: true, told: "question" });
  await open(BOARD([card("1", { status: "doing" }), card("2")]));
  menuOf("1", "Move to");
  fireEvent.click(screen.getByRole("menuitemradio", { name: /^Done/ }));
  await flush();
  expect(screen.getByRole("status").textContent).toContain("Moved to Done. builder-1 is told after you answer its question.");
  expect(within(screen.getByRole("status")).getByRole("button", { name: "Move back" })).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "More for task 2" }));
  fireEvent.click(screen.getByRole("menuitem", { name: /^Remove/ }));
  await flush();
  expect(screen.getByRole("status").textContent).toContain("Removed “task 2”. builder-1 is told after you answer its question.");
});

test("a new refresh key reads again", async () => {
  const { rerender, term, review, task } = await open(BOARD([]));
  rerender(<Board team="shop" pollMs={100000} helping={[]} refreshKey={1} onNewTask={task} onOpenTerminal={term} onReview={review} />);
  await flush();
  expect(b.boardGet).toHaveBeenCalledTimes(2);
  expect(screen.getByText("No tasks yet")).toBeInTheDocument();
  fireEvent.click(column("To do").getByRole("button", { name: "+ New task" }));
  expect(task).toHaveBeenCalled();
});

test("Done: × removes one card and Clear all the rest, each with Undo, and cleared cards still count", async () => {
  b.boardRemove.mockResolvedValue({ ok: true, told: "nobody" });
  b.boardUndo.mockResolvedValue({ told: "nobody" });
  await open(BOARD([card("1", { status: "done" }), card("2", { status: "done" }), card("3", { status: "doing" }), card("4", { status: "done", cleared: true })]));
  expect(screen.getByText("3 of 4 tasks done")).toBeInTheDocument();
  expect(screen.queryByTestId("task-4")).toBeNull();
  expect(screen.queryByRole("button", { name: "Remove task 3" })).toBeNull(); // only on finished cards
  fireEvent.click(screen.getByRole("button", { name: "Remove task 1" }));
  await flush();
  expect(b.boardRemove.mock.calls).toEqual([["shop", "1"]]);
  expect(screen.getByRole("status").textContent).toContain("Removed “task 1”.");
  fireEvent.click(screen.getByRole("button", { name: "More for Done" }));
  const clear = screen.getByRole("menuitem", { name: /^Clear all/ });
  expect(clear.textContent).toBe("Clear all The tasks leave the Board and still count as done.");
  fireEvent.click(clear);
  await flush();
  expect(b.boardRemove.mock.calls.slice(1)).toEqual([["shop", "1"], ["shop", "2"]]);
  expect(screen.getByRole("status").textContent).toContain("Cleared 2 tasks from Done.");
  fireEvent.click(within(screen.getByRole("status")).getByRole("button", { name: "Undo" }));
  await flush();
  expect(b.boardUndo.mock.calls).toEqual([["shop", "1"], ["shop", "2"]]);
});

test("a card's menu moves it to another column, or removes it, and each change can be undone", async () => {
  b.boardMoveTell.mockResolvedValue({ told: "nobody" });
  b.boardRemove.mockResolvedValue({ ok: true });
  b.boardUndo.mockResolvedValue({ told: "nobody" });
  await open(BOARD([card("1", { status: "doing" })]));
  expect(screen.queryByRole("menu")).toBeNull();
  menuOf("1");
  const main = screen.getByRole("menu");
  expect(within(main).getAllByRole("menuitem").map((i) => i.textContent)).toEqual(["Give it tobuilder-1", "Move toDoing", "Edit…",
    "Remove builder-1 stops this task. Its edits stay in its copy.⌫"]);
  fireEvent.click(within(main).getByRole("menuitem", { name: /^Move to/ }));
  const menu = within(main);
  expect(menu.getAllByRole("menuitemradio").map((i) => (i.getAttribute("aria-checked") === "true" ? "✓" : "") + i.textContent)).toEqual(["To do⌘1", "✓Doing⌘2", "Review⌘3", "Done builder-1 is told the task is done.⌘4"]);
  expect((menu.getByRole("menuitemradio", { name: /^Doing/ }) as HTMLButtonElement)).toBeDisabled();
  fireEvent.click(menu.getByRole("menuitemradio", { name: /^Review/ }));
  await flush();
  expect(b.boardMoveTell).toHaveBeenCalledWith("shop", "1", "review");
  expect(screen.queryByRole("menu")).toBeNull();
  expect(b.boardGet).toHaveBeenCalledTimes(2);
  expect(screen.getByRole("status").textContent).toContain("Moved to Review.");
  fireEvent.click(within(screen.getByRole("status")).getByRole("button", { name: "Undo" }));
  await flush();
  expect(b.boardUndo).toHaveBeenCalledWith("shop", "1");
  fireEvent.click(screen.getByRole("button", { name: "More for task 1" }));
  fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
  expect(screen.queryByRole("menu")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "More for task 1" }));
  fireEvent.click(screen.getByRole("menuitem", { name: /^Remove/ }));
  await flush();
  expect(b.boardRemove).toHaveBeenCalledWith("shop", "1");
  expect(screen.getByRole("status").textContent).toContain("Removed “task 1”.");
});

test("moving a card to Done tells its agent, and the toast says so", async () => {
  b.boardMoveTell.mockResolvedValue({ told: "now" });
  await open(BOARD([card("1", { status: "doing" })]));
  menuOf("1", "Move to");
  fireEvent.click(screen.getByRole("menuitemradio", { name: /^Done/ }));
  await flush();
  expect(screen.getByRole("status").textContent).toContain("Moved to Done. builder-1 was told the task is done.");
});

test("the undo toast stays as long as the brain keeps the undo: 30 s", async () => {
  vi.useFakeTimers();
  try {
    b.boardRemove.mockResolvedValue({ ok: true });
    await open(BOARD([card("1")]));
    fireEvent.click(screen.getByRole("button", { name: "More for task 1" }));
    fireEvent.click(screen.getByRole("menuitem", { name: /^Remove/ }));
    await flush();
    await act(async () => { await vi.advanceTimersByTimeAsync(29_000); });
    expect(screen.getByRole("status")).toBeInTheDocument();
    await act(async () => { await vi.advanceTimersByTimeAsync(1_500); });
    expect(screen.queryByRole("status")).toBeNull();
  } finally {
    vi.useRealTimers();
  }
});

test("a move the brain refuses says why, with no Undo", async () => {
  b.boardMoveTell.mockRejectedValue(new Error("No task 1 on this board."));
  await open(BOARD([card("1")]));
  menuOf("1", "Move to");
  fireEvent.click(screen.getByRole("menuitemradio", { name: /^Done/ }));
  await flush();
  const status = screen.getByRole("status");
  expect(status.textContent).toContain("No task 1 on this board.");
  expect(within(status).queryByRole("button", { name: "Undo" })).toBeNull();
});

test("Give it to hands a card to an agent; Edit… changes its words", async () => {
  b.boardAssign.mockResolvedValue({ told: "now" });
  b.boardEdit.mockResolvedValue({});
  await open(BOARD([card("1", { role: null, by: "you" }), card("2", { status: "doing", role: "builder-3" })]));
  menuOf("1", "Give it to");
  fireEvent.click(screen.getByRole("menuitemradio", { name: "builder-3" }));
  await flush();
  expect(b.boardAssign).toHaveBeenCalledWith("shop", "1", "builder-3");
  fireEvent.click(screen.getAllByRole("button", { name: /More for/ })[0]);
  fireEvent.click(screen.getByRole("menuitem", { name: /Edit/ }));
  fireEvent.change(screen.getByLabelText("What needs doing"), { target: { value: "Renamed" } });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  await flush();
  expect(b.boardEdit).toHaveBeenCalledWith("shop", "1", { title: "Renamed", note: "" });
});

test("Give it to says what each agent does, and who only reads", async () => {
  const pane = (role: string, over: object) => ({ role, state: "working" as const, edits: true, fix: null, ...over }) as Pane;
  await open(BOARD([card("1", { role: null, by: "you" })]), { roles: ["builder-1", "builder-2", "reviewer"],
    panes: [pane("builder-1", {}), pane("builder-2", { state: "idle" }), pane("reviewer", { edits: false })],
    waiting: [{ team: "shop", role: "builder-2" } as ReviewWaiting] });
  menuOf("1", "Give it to");
  expect(screen.getAllByRole("menuitemradio").map((i) => i.textContent))
    .toEqual(["Not assigned yet", "builder-1Working", "builder-2To review", "reviewerOnly reads"]);
  expect(screen.getByRole("menuitemradio", { name: "Not assigned yet" })).toHaveAttribute("aria-checked", "true");
  fireEvent.click(screen.getByRole("menuitemradio", { name: "Not assigned yet" })); // as it is now
  expect(b.boardAssign).not.toHaveBeenCalled();
});

test("Give it to doesn't offer a task made from a finding to an agent that only reads", async () => {
  await open(BOARD([card("1", { role: null, by: "you" })]), { roles: ["builder-1", "reviewer"],
    panes: [{ role: "reviewer", state: "idle", edits: false, fix: null } as Pane], findings: [finding({ task: task({ id: "1", role: null }) })] });
  menuOf("1", "Give it to");
  const reader = screen.getByRole("menuitemradio", { name: /reviewer/ });
  expect(reader.textContent).toBe("reviewerOnly reads");
  fireEvent.click(reader);
  await flush();
  expect(b.boardAssign).not.toHaveBeenCalledWith("shop", "1", "reviewer");
});

const PREVIEW = (role: string, more: object = {}) => ({ team: "shop", role, project: "checkout", state: "running", command: "npm run dev",
  url: "http://localhost:5175", port: 5175, reason: "", output: "", fix: null, ...more });

test("a review card previews its branch: start, then open and stop, or see why it didn't start", async () => {
  const branch = { ahead: 2, files: 1, add: 4, del: 2, tests: null, notes: [] };
  b.previewStart.mockResolvedValue(PREVIEW("builder-1", { state: "starting", url: null }));
  const { review } = await open(BOARD([card("1", { status: "review", branch }), card("2", { status: "review", role: "builder-2", branch }),
    card("3", { status: "review", role: "builder-3", branch })]));
  b.previewList.mockResolvedValue([PREVIEW("builder-2"), PREVIEW("builder-3", { state: "failed", url: null, reason: "npm run dev stopped." })]);
  fireEvent.click(within(screen.getByTestId("task-1")).getByRole("button", { name: "Start preview" }));
  await flush();
  expect(b.previewStart).toHaveBeenCalledWith("shop", "builder-1", null, false, null);
  await flush();
  const two = screen.getByTestId("task-2");
  fireEvent.click(within(two).getByRole("button", { name: "Open preview" }));
  expect(b.openLink).toHaveBeenCalledWith("http://localhost:5175");
  fireEvent.click(within(two).getByRole("button", { name: "More for task 2" }));
  fireEvent.click(screen.getByRole("menuitem", { name: /^Stop preview/ }));
  await flush();
  expect(b.previewStop).toHaveBeenCalledWith("shop", "builder-2");
  const three = screen.getByTestId("task-3");
  expect(news("3")).toEqual(["The preview didn’t start"]);
  fireEvent.click(within(three).getByRole("button", { name: "See why" }));
  expect(review).toHaveBeenCalledWith("shop", "builder-3");
});

test("faces: a card's agent chip shows its musician", async () => { // step 31
  await open(BOARD([card("2", { status: "doing", role: "builder-3", agent: { role: "builder-3", state: "stuck", since_s: 1080, detail: "", fix: null, reachable: true } })]));
  expect(within(screen.getByTestId("task-2")).getByRole("img", { name: "builder-3, bass, needs you" })).toBeInTheDocument();
});

test("New task sits in the To do column's head", async () => {
  const { task } = await open(BOARD([card("1")]));
  const head = screen.getByRole("heading", { name: "To do" }).parentElement!;
  fireEvent.click(within(head).getByRole("button", { name: "New task" }));
  expect(task).toHaveBeenCalled();
});

test("a second change restarts the toast, and a team switch clears it", async () => {
  b.boardMoveTell.mockResolvedValue({ told: "nobody" });
  const { rerender, term, review, task } = await open(BOARD([card("1", { status: "doing" })]));
  menuOf("1", "Move to");
  fireEvent.click(screen.getByRole("menuitemradio", { name: /^Review/ }));
  await flush();
  const first = screen.getByRole("status");
  menuOf("1", "Move to");
  fireEvent.click(screen.getByRole("menuitemradio", { name: /^To do/ }));
  await flush();
  expect(screen.getByRole("status")).not.toBe(first); // a new toast, so its wait starts again
  expect(screen.getByRole("status").textContent).toContain("Moved to To do.");
  b.boardGet.mockResolvedValue({ ...BOARD([]), team: "other" });
  rerender(<Board team="other" pollMs={100000} helping={[]} onNewTask={task} onOpenTerminal={term} onReview={review} />);
  await flush();
  expect(screen.queryByRole("status")).toBeNull();
});

test("an older service says so plainly on a card", async () => {
  b.boardMoveTell.mockRejectedValue(new Error("no method board.move"));
  await open(BOARD([card("1")]));
  menuOf("1", "Move to");
  fireEvent.click(screen.getByRole("menuitemradio", { name: /^Review/ }));
  await flush();
  expect(screen.getByRole("status").textContent).toBe("This action isn’t available yet. Update Assieme to use it.");
});

test("a card's musician shows the card's own state; only Doing follows the agent live", () => {
  const card = (status: BoardCard["status"], needs_you = false) => ({ status, needs_you });
  expect(cardState(card("done"), "working")).toBe("done");
  expect(cardState(card("review"), "working")).toBe("done");
  expect(cardState(card("todo"), "working")).toBe("idle");
  expect(cardState(card("doing"), "working")).toBe("working");
  expect(cardState(card("doing"), undefined)).toBe("idle");
  expect(cardState(card("review", true), "working")).toBe("asking");
});

test("⌘-click and Shift-click choose two cards; Move to… moves both, tells their agents, and one Undo takes both back", async () => {
  b.boardMoveTell.mockResolvedValue({ told: "now" });
  b.boardUndo.mockResolvedValue({ told: "nobody" });
  await open(BOARD([card("1", { role: "builder-3" }), card("2", { status: "doing" }), card("3")]));
  expect(screen.queryByRole("checkbox")).toBeNull();
  fireEvent.click(screen.getByTestId("task-1"), { metaKey: true });
  fireEvent.click(screen.getByTestId("task-2"), { shiftKey: true });
  // once one is chosen, every card shows its checkbox
  expect(screen.getAllByRole("checkbox").map((c) => c.getAttribute("aria-checked"))).toEqual(["true", "false", "true"]);
  const bar = within(screen.getByRole("toolbar", { name: "Chosen tasks" }));
  expect(bar.getByText("2 tasks chosen")).toBeInTheDocument();
  fireEvent.click(bar.getByRole("button", { name: "Move to…" }));
  const menu = within(screen.getByRole("menu"));
  expect(menu.getByText("Move 2 tasks to")).toBeInTheDocument();
  expect(menu.getByRole("menuitemradio", { name: /^Done/ }).textContent).toContain("builder-3 and builder-1 are told their tasks are done");
  fireEvent.click(menu.getByRole("menuitemradio", { name: /^Review/ }));
  await flush();
  expect(b.boardMoveTell.mock.calls).toEqual([["shop", "1", "review"], ["shop", "2", "review"]]);
  expect(screen.queryByRole("toolbar")).toBeNull();
  expect(screen.queryByRole("checkbox")).toBeNull();
  const status = screen.getByRole("status");
  expect(status.textContent).toContain("Moved 2 tasks to Review.");
  fireEvent.click(within(status).getByRole("button", { name: "Undo" }));
  await flush();
  expect(b.boardUndo.mock.calls).toEqual([["shop", "1"], ["shop", "2"]]);
  expect(screen.getByRole("status").textContent).toContain("Undone.");
});

test("a column every chosen card is in is ticked and off; Escape and × let the cards go", async () => {
  await open(BOARD([card("1"), card("2")]));
  fireEvent.click(screen.getByTestId("task-1"), { metaKey: true });
  fireEvent.click(screen.getByRole("checkbox", { name: "Choose task 2" }));
  fireEvent.click(screen.getByRole("button", { name: "Move to…" }));
  const todo = screen.getByRole("menuitemradio", { name: /^To do/ });
  expect(todo).toHaveAttribute("aria-checked", "true");
  expect(todo).toBeDisabled();
  fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
  expect(screen.getByText("2 tasks chosen")).toBeInTheDocument(); // Escape closed the menu first
  fireEvent.keyDown(window, { key: "Escape" });
  expect(screen.queryByRole("toolbar")).toBeNull();
  fireEvent.click(screen.getByTestId("task-2"), { ctrlKey: true });
  fireEvent.click(screen.getByRole("button", { name: "Dismiss" }));
  expect(screen.queryByRole("checkbox")).toBeNull();
});

test("dragging a card to Done shows where it lands and who is told, then moves it", async () => {
  // Pointer events, as the real window sends them: Tauri takes every HTML drag before the page sees it.
  b.boardMoveTell.mockResolvedValue({ told: "now" });
  await open(BOARD([card("1", { status: "doing" })]));
  const cols = ["todo", "doing", "review", "done"];
  const spy = vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
    const i = cols.indexOf(this.dataset.column ?? "");
    return new DOMRect(i < 0 ? 0 : i * 200, 0, 200, i < 0 ? 100 : 600);
  });
  const task = screen.getByTestId("task-1"), done = screen.getByRole("region", { name: "Done" });
  const columns = task.closest(".board-columns")!;
  const at = (x: number) => ({ clientX: x, clientY: 50, pointerId: 1, button: 0 });
  const lifted = () => document.querySelector(".task.lifted");
  fireEvent.pointerDown(task, at(250));
  fireEvent.pointerMove(columns, at(253));
  expect(lifted()).toBeNull(); // a press, not yet a drag
  fireEvent.pointerMove(columns, at(700));
  expect(task).toHaveClass("dragging");
  expect(lifted()).toHaveAttribute("aria-hidden", "true");
  expect(done.querySelector(".board-cards")!.firstElementChild).toHaveClass("board-drop"); // it pushes the other cards down
  expect(done.querySelector(".board-drop")!.textContent).toBe("builder-1 is told the task is done.");
  fireEvent.keyDown(window, { key: "Escape" });
  expect(lifted()).toBeNull();
  fireEvent.pointerUp(columns, at(700));
  expect(b.boardMoveTell).not.toHaveBeenCalled(); // Escape let go of it
  fireEvent.pointerDown(task, at(250));
  fireEvent.pointerMove(columns, at(700));
  fireEvent.pointerUp(columns, at(700));
  await flush();
  spy.mockRestore();
  expect(b.boardMoveTell).toHaveBeenCalledWith("shop", "1", "done");
  expect(document.querySelector(".board-drop, .task.lifted")).toBeNull();
  const status = screen.getByRole("status");
  expect(status.textContent).toContain("Moved to Done. builder-1 was told the task is done.");
  expect(within(status).getByRole("button", { name: "Move back" })).toBeInTheDocument();
});

test("a card's keys: ⌘1–⌘4 move it, ⌫ removes it, and a told agent's removal says it stopped", async () => {
  b.boardMoveTell.mockResolvedValue({ told: "nobody" });
  b.boardRemove.mockResolvedValue({ ok: true, told: "now" });
  b.boardUndo.mockResolvedValue({ told: "nobody" });
  await open(BOARD([card("1", { status: "doing", title: "Backoff in retry.py" })]));
  const task = screen.getByTestId("task-1");
  fireEvent.keyDown(task, { key: "2", metaKey: true }); // already in Doing
  expect(b.boardMoveTell).not.toHaveBeenCalled();
  fireEvent.keyDown(task, { key: "3", metaKey: true });
  await flush();
  expect(b.boardMoveTell).toHaveBeenCalledWith("shop", "1", "review");
  fireEvent.keyDown(task, { key: "Backspace" });
  await flush();
  expect(b.boardRemove).toHaveBeenCalledWith("shop", "1");
  const status = screen.getByRole("status");
  expect(status.textContent).toContain("Removed “Backoff in retry.py”. builder-1 stopped this task. Its edits stay in its copy.");
  fireEvent.click(within(status).getByRole("button", { name: "Put it back" }));
  await flush();
  expect(b.boardUndo).toHaveBeenCalledWith("shop", "1");
});

test("an empty board, with or without a planner, offers + New task; it says so while it loads", async () => {
  b.boardGet.mockReturnValue(new Promise(() => {}));
  const view = render(<Board team="shop" pollMs={100000} helping={[]} roles={["planner", "builder-1"]} onNewTask={vi.fn()} onOpenTerminal={vi.fn()} onReview={vi.fn()} />);
  await flush();
  expect(screen.getByText("Loading the tasks…")).toBeInTheDocument();
  view.unmount();
  const { task } = await open(BOARD([]), { roles: ["planner", "builder-1"] });
  expect(screen.getByRole("heading", { name: "No tasks yet" })).toBeInTheDocument();
  expect(screen.getByText("Tasks you add appear here, and any agent can take one.")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "+ New task" }));
  expect(task).toHaveBeenCalled();
});

test("an edit the brain refuses keeps the sheet open with the words typed, and says why", async () => {
  b.boardEdit.mockRejectedValueOnce(new Error("Notes can have up to 2,000 characters.")).mockResolvedValue({});
  await open(BOARD([card("1")]));
  fireEvent.click(screen.getByRole("button", { name: "More for task 1" }));
  fireEvent.click(screen.getByRole("menuitem", { name: /Edit/ }));
  fireEvent.change(screen.getByLabelText("Notes"), { target: { value: "a long note" } });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  await flush();
  const sheet = within(screen.getByRole("dialog", { name: "Edit task" }));
  expect(sheet.getByRole("alert").textContent).toBe("Notes can have up to 2,000 characters.");
  expect(sheet.getByLabelText("Notes")).toHaveValue("a long note");
  fireEvent.click(sheet.getByRole("button", { name: "Save" }));
  await flush();
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.getByRole("status").textContent).toContain("Saved.");
});

test("moving several cards that stops partway says how many moved, and Undo takes those back", async () => {
  b.boardMoveTell.mockResolvedValueOnce({ told: "nobody" }).mockRejectedValue(new Error("No task 2 on this board."));
  b.boardUndo.mockResolvedValue({ told: "nobody" });
  await open(BOARD([card("1"), card("2"), card("3")]));
  for (const id of ["1", "2", "3"]) fireEvent.click(screen.getByTestId(`task-${id}`), { metaKey: true });
  fireEvent.click(screen.getByRole("button", { name: "Move to…" }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: /^Review/ }));
  await flush();
  const status = screen.getByRole("status");
  expect(status.textContent).toContain("Moved 1 of 3 tasks to Review. No task 2 on this board.");
  fireEvent.click(within(status).getByRole("button", { name: "Undo" }));
  await flush();
  expect(b.boardUndo.mock.calls).toEqual([["shop", "1"]]);
});

test("the keys a card's menu shows work while it is open, and close it", async () => {
  b.boardMoveTell.mockResolvedValue({ told: "nobody" });
  b.boardRemove.mockResolvedValue({ ok: true });
  await open(BOARD([card("1")]));
  const more = () => fireEvent.click(screen.getByRole("button", { name: "More for task 1" }));
  more();
  fireEvent.keyDown(document.activeElement!, { key: "1", metaKey: true }); // already in To do
  expect(b.boardMoveTell).not.toHaveBeenCalled();
  fireEvent.keyDown(document.activeElement!, { key: "2", metaKey: true });
  await flush();
  expect(b.boardMoveTell.mock.calls).toEqual([["shop", "1", "doing"]]);
  expect(screen.queryByRole("menu")).toBeNull();
  expect(screen.getByTestId("task-1")).toHaveFocus();
  menuOf("1", "Move to"); // the list that shows the keys holds the focus
  fireEvent.keyDown(document.activeElement!, { key: "3", metaKey: true });
  await flush();
  expect(b.boardMoveTell.mock.calls.slice(1)).toEqual([["shop", "1", "review"]]);
  expect(screen.queryByRole("menu")).toBeNull();
  more();
  fireEvent.keyDown(document.activeElement!, { key: "Backspace" });
  await flush();
  expect(b.boardRemove).toHaveBeenCalledWith("shop", "1");
  expect(screen.queryByRole("menu")).toBeNull();
});

test("undoing several moves takes back every card it can, says how many, and offers Undo again for the rest", async () => {
  b.boardMoveTell.mockResolvedValue({ told: "nobody" });
  b.boardUndo.mockResolvedValueOnce({ told: "nobody" }).mockRejectedValueOnce(new Error("The service is away.")).mockResolvedValue({ told: "nobody" });
  await open(BOARD([card("1"), card("2"), card("3")]));
  for (const id of ["1", "2", "3"]) fireEvent.click(screen.getByTestId(`task-${id}`), { metaKey: true });
  fireEvent.click(screen.getByRole("button", { name: "Move to…" }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: /^Review/ }));
  await flush();
  const undo = async () => { fireEvent.click(within(screen.getByRole("status")).getByRole("button", { name: "Undo" })); await flush(); };
  await undo();
  expect(b.boardUndo.mock.calls).toEqual([["shop", "1"], ["shop", "2"], ["shop", "3"]]);
  expect(screen.getByRole("status").textContent).toContain("Undone for 2 of 3 tasks. The service is away.");
  await undo();
  expect(b.boardUndo.mock.calls.slice(3)).toEqual([["shop", "2"]]);
  expect(screen.getByRole("status").textContent).toContain("Undone.");
});

test("a Review card without commits keeps its agent's sentence", async () => {
  await open(BOARD([card("1", { status: "review", said: "No change needed.", branch: { ...BRANCH, ahead: 0, files: 0, add: 0, del: 0 } })]));
  expect(screen.getByTestId("task-1").textContent).toContain("No change needed."); // and no Review key
  expect(screen.queryByRole("button", { name: "Review" })).toBeNull();
});

test("an agent that asks while Assieme's help is still on the map is shown as asking", async () => {
  const agent = { role: "builder-1", state: "asking" as const, since_s: 5, detail: "", reachable: true,
    fix: { id: "f", text: "Go?", buttons: [{ id: "yes", label: "Yes", kind: "answer" as const }] } };
  await open(BOARD([card("1", { status: "doing", agent })]), { helping: ["builder-1"] });
  expect(news("1")).toEqual(["Has a question"]);
});

test("moving two cards that stops partway still says the moved work isn't merged", async () => {
  b.boardMoveTell.mockResolvedValueOnce({ told: "now" }).mockRejectedValue(new Error("No task 2 on this board."));
  await open(BOARD([card("1", { status: "doing", branch: BRANCH }), card("2", { status: "doing" })]));
  for (const id of ["1", "2"]) fireEvent.click(screen.getByTestId(`task-${id}`), { metaKey: true });
  fireEvent.click(screen.getByRole("button", { name: "Move to…" }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: /^Done/ }));
  await flush();
  expect(screen.getByRole("status").textContent).toContain("Moved 1 of 2 tasks to Done. No task 2 on this board. Its changes are not merged.");
});

test("the drop place of work that isn't merged says so", async () => {
  await open(BOARD([card("1", { status: "doing", branch: BRANCH })]));
  const cols = ["todo", "doing", "review", "done"];
  const spy = vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
    const i = cols.indexOf(this.dataset.column ?? "");
    return new DOMRect(i < 0 ? 0 : i * 200, 0, 200, i < 0 ? 100 : 600);
  });
  const task = screen.getByTestId("task-1"), columns = task.closest(".board-columns")!;
  const at = (x: number) => ({ clientX: x, clientY: 50, pointerId: 1, button: 0 });
  fireEvent.pointerDown(task, at(250));
  fireEvent.pointerMove(columns, at(700));
  expect(document.querySelector(".board-drop")!.textContent).toBe("builder-1 is told the task is done. Its changes are not merged.");
  fireEvent.keyDown(window, { key: "Escape" });
  spy.mockRestore();
});

test("the times are counted back from now, and a pause at the daily limit says so", async () => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date(2026, 11, 24, 15, 6));
  try {
    const agent = { role: "builder-1", state: "working" as const, since_s: 7200, detail: "", fix: null, reachable: true };
    const spent = { id: "b", text: "Limit reached.", buttons: [], budget: {} };
    await open(BOARD([
      card("1", { status: "doing", agent }),
      card("2", { status: "done", said: "merged into main", moved_s: 7440 }),
      card("3", { status: "doing", agent: { ...agent, state: "stuck", fix: spent as never } }),
    ]));
    expect(screen.getByTestId("task-1").querySelector(".task-face")).toHaveAccessibleDescription("Working since 13:06");
    expect(news("2")).toEqual(["builder-1, merged 13:02"]);
    expect(news("3")).toEqual(["Paused at the daily limit"]);
  } finally { vi.useRealTimers(); }
});
