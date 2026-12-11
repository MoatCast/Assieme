import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import type { BoardCard, BoardData } from "./bridge";

const b = vi.hoisted(() => ({ boardGet: vi.fn(), boardMove: vi.fn(), boardRemove: vi.fn(), boardAdd: vi.fn(), boardMoveTell: vi.fn(), boardAssign: vi.fn(),
  boardEdit: vi.fn(), boardUndo: vi.fn(), paneAct: vi.fn(), openLink: vi.fn(), previewList: vi.fn((): Promise<unknown[]> => Promise.resolve([])), previewStart: vi.fn(), previewStop: vi.fn(), }));
vi.mock("./bridge", () => ({ ...b, isNotAvailableYet: (e: unknown) => /^no method /.test(e instanceof Error ? e.message : String(e)) }));

import Board, { NewTask, cardState } from "./Board";
import { flush } from "./test/helpers";

const card = (id: string, over: Partial<BoardCard> = {}): BoardCard => ({
  id, title: `task ${id}`, role: "builder-1", status: "todo", by: "planner", note: "", needs_you: false, moved_s: 0, ...over,
});
const BOARD = (cards: BoardCard[], over: Partial<BoardData> = {}): BoardData => ({ team: "shop", title: "Retry with backoff", cards, spend: null, ...over });

const open = async (data: BoardData, props: Partial<Parameters<typeof Board>[0]> = {}) => {
  b.boardGet.mockResolvedValue(data);
  const calls = { term: vi.fn(), review: vi.fn(), neu: vi.fn(), task: vi.fn() };
  const view = render(<Board team="shop" pollMs={100000} onNewTeam={calls.neu} onNewTask={calls.task} onOpenTerminal={calls.term} onReview={calls.review} {...props} />);
  await flush();
  return { ...calls, ...view };
};
const column = (name: string) => within(screen.getByRole("region", { name }));

beforeEach(() => {
  vi.resetAllMocks();
  b.paneAct.mockResolvedValue({ ok: true, detail: "" });
  b.previewList.mockResolvedValue([]);
});

test("cards sit in their columns, with the head counting them", async () => {
  await open(BOARD([
    card("1", { role: null, by: "you" }), card("2", { status: "doing" }), card("3", { status: "done", note: "212 tests pass", moved_s: 540 }),
  ]));
  expect(screen.getByRole("heading", { name: "Retry with backoff" })).toBeInTheDocument();
  expect(screen.getByText(/3 tasks/).textContent).toBe("3 tasks planned by planner, 1 done");
  expect(screen.queryByText(/Today:/)).toBeNull();
  expect(column("To do").getByText("task 1")).toBeTruthy();
  expect(column("To do").getByText("Not assigned yet")).toBeTruthy();
  expect(column("Doing").getByText("task 2")).toBeTruthy();
  expect(column("Done").getByText("212 tests pass · 9 min ago")).toBeTruthy();
  expect(column("Review").getByText(/No work to review yet/)).toBeTruthy();
});

test("a doing card shows its agent, and its fix when the agent needs you", async () => {
  const fix = { id: "f1", text: "Seems stuck.", buttons: [{ id: "b1", label: "Ask it to try another way", kind: "action" as const }] };
  const { term } = await open(BOARD([
    card("1", { status: "doing", agent: { role: "builder-1", state: "working", since_s: 120, detail: "", fix: null, reachable: true } }),
    card("2", { status: "doing", role: "builder-3", agent: { role: "builder-3", state: "stuck", since_s: 1080, detail: "", fix, reachable: true } }),
  ]));
  expect(screen.getByTestId("task-1").textContent).toContain("working for 2 min");
  const stuck = screen.getByTestId("task-2");
  expect(stuck.className).toContain("needs");
  expect(stuck.textContent).toContain("seems stuck · 18 min");
  fireEvent.click(within(stuck).getByRole("button", { name: "Ask it to try another way" }));
  await flush();
  expect(b.paneAct).toHaveBeenCalledWith({ team: "shop", role: "builder-3", fix: "f1", button: "b1" });
  expect(b.boardGet).toHaveBeenCalledTimes(2); // it reads again after the press
  fireEvent.click(within(stuck).getByRole("button", { name: "Write a reply" }));
  expect(term).toHaveBeenCalledWith("builder-3");
});

test("a review card shows its branch, and Review changes opens that agent's review", async () => {
  const { review } = await open(BOARD([
    card("1", { status: "review", branch: { ahead: 2, files: 3, add: 42, del: 6, tests: { state: "ok", text: "Tests pass" }, notes: ["reviewer", "reviewer"] } }),
    card("2", { status: "review", role: "builder-2", branch: { ahead: 0, files: 0, add: 0, del: 0, tests: null, notes: [] } }),
    card("3", { status: "review", role: "builder-9", branch: null, note: "ready when you are" }),
  ]));
  const one = screen.getByTestId("task-1");
  expect(one.textContent).toContain("3 files · +42 −6");
  expect(one.textContent).toContain("Tests pass");
  expect(one.textContent).toContain("reviewer left 2 comments");
  fireEvent.click(within(one).getByRole("button", { name: "Review changes" }));
  expect(review).toHaveBeenCalledWith("shop", "builder-1");
  expect(within(screen.getByTestId("task-2")).queryByRole("button", { name: "Review changes" })).toBeNull();
  expect(screen.getByTestId("task-3").textContent).toContain("ready when you are");
  expect(screen.queryByText(/No work to review yet/)).toBeNull();
});

test("a card waiting for the person says so, and a fresh merge stands out", async () => {
  await open(BOARD([
    card("1", { role: null, needs_you: true, note: "Waiting for your answer on the flag" }),
    card("2", { status: "done", note: "merged into main", moved_s: 5 }),
    card("3", { status: "done", note: "merged into main", moved_s: 5000 }),
  ]));
  expect(screen.getByTestId("task-1").querySelector(".task-waits")?.textContent).toBe("Waiting for your answer on the flag");
  expect(screen.getByTestId("task-2").textContent).toContain("merged into main · just now");
  expect(screen.getByTestId("task-2").className).toContain("merged");
  expect(screen.getByTestId("task-3").className).not.toContain("merged");
});

test("no team offers New team, and a new refresh key reads again", async () => {
  const { neu, rerender, term, review, task } = await open(BOARD([]), { team: null });
  fireEvent.click(screen.getByRole("button", { name: "New team" }));
  expect(neu).toHaveBeenCalled();
  expect(b.boardGet).not.toHaveBeenCalled();
  rerender(<Board team="shop" pollMs={100000} onNewTeam={neu} onNewTask={task} onOpenTerminal={term} onReview={review} />);
  await flush();
  rerender(<Board team="shop" pollMs={100000} refreshKey={1} onNewTeam={neu} onNewTask={task} onOpenTerminal={term} onReview={review} />);
  await flush();
  expect(b.boardGet).toHaveBeenCalledTimes(2);
  expect(screen.getByText("No tasks yet")).toBeInTheDocument();
  fireEvent.click(column("To do").getByRole("button", { name: "New task" }));
  expect(task).toHaveBeenCalled();
});

test("a card's menu moves it to another column, or removes it, and each change can be undone", async () => {
  b.boardMoveTell.mockResolvedValue({ told: false });
  b.boardRemove.mockResolvedValue({ ok: true });
  b.boardUndo.mockResolvedValue({ told: false });
  await open(BOARD([card("1", { status: "doing" })]));
  expect(screen.queryByRole("menu")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "More for task 1" }));
  const menu = within(screen.getByRole("menu"));
  expect(menu.getAllByRole("menuitemradio").map((i) => i.textContent)).toEqual(["To do", "✓Doing", "Review", "Done" + "builder-1 is told the task is done"]);
  expect((menu.getByRole("menuitemradio", { name: "Doing" }) as HTMLButtonElement)).toBeDisabled();
  fireEvent.click(menu.getByRole("menuitemradio", { name: "Review" }));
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
  fireEvent.click(screen.getByRole("menuitem", { name: "Remove" }));
  await flush();
  expect(b.boardRemove).toHaveBeenCalledWith("shop", "1");
  expect(screen.getByRole("status").textContent).toContain("Removed “task 1”.");
});

test("moving a card to Done tells its agent, and the toast says so", async () => {
  b.boardMoveTell.mockResolvedValue({ told: true });
  await open(BOARD([card("1", { status: "doing" })]));
  fireEvent.click(screen.getByRole("button", { name: "More for task 1" }));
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
    fireEvent.click(screen.getByRole("menuitem", { name: "Remove" }));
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
  fireEvent.click(screen.getByRole("button", { name: "More for task 1" }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: /^Done/ }));
  await flush();
  const status = screen.getByRole("status");
  expect(status.textContent).toContain("No task 1 on this board.");
  expect(within(status).queryByRole("button", { name: "Undo" })).toBeNull();
});

test("Give it to… hands a card to an agent; Edit… changes its words", async () => {
  b.boardAssign.mockResolvedValue({ told: true });
  b.boardEdit.mockResolvedValue({});
  await open(BOARD([card("1", { role: null, by: "you" }), card("2", { status: "doing", role: "builder-3" })]));
  fireEvent.click(screen.getAllByRole("button", { name: /More for/ })[0]);
  fireEvent.click(screen.getByRole("menuitem", { name: /Give it to/ }));
  fireEvent.change(screen.getByRole("combobox"), { target: { value: "builder-3" } });
  fireEvent.click(screen.getByRole("button", { name: "Give it" }));
  await flush();
  expect(b.boardAssign).toHaveBeenCalledWith("shop", "1", "builder-3");
  fireEvent.click(screen.getAllByRole("button", { name: /More for/ })[0]);
  fireEvent.click(screen.getByRole("menuitem", { name: /Edit/ }));
  fireEvent.change(screen.getByLabelText("What needs doing"), { target: { value: "Renamed" } });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  await flush();
  expect(b.boardEdit).toHaveBeenCalledWith("shop", "1", { title: "Renamed", note: "" });
});

test("New task adds a card, for nobody or for an agent", async () => {
  b.boardAdd.mockResolvedValue({ card: card("9"), told: true });
  const close = vi.fn();
  render(<NewTask team="shop" roles={["planner", "builder-1"]} onClose={close} />);
  const add = screen.getByRole("button", { name: "Add task" }) as HTMLButtonElement;
  expect(add).toBeDisabled(); // nothing to add yet
  fireEvent.change(screen.getByLabelText("What needs doing"), { target: { value: "Add retry metrics" } });
  expect(screen.getByText(/Nobody is told/)).toBeInTheDocument();
  fireEvent.click(add);
  await flush();
  expect(b.boardAdd).toHaveBeenCalledWith("shop", "Add retry metrics", null, undefined);
  expect(close).toHaveBeenCalledWith(true, undefined);
  fireEvent.change(screen.getByLabelText(/Give it to/), { target: { value: "builder-1" } });
  expect(screen.getByText(/gets it after its current task/).textContent).toContain("builder-1");
  b.boardAdd.mockResolvedValue({ card: card("10"), told: false });
  fireEvent.click(add);
  await flush();
  expect(b.boardAdd).toHaveBeenLastCalledWith("shop", "Add retry metrics", "builder-1", undefined);
  expect(close).toHaveBeenLastCalledWith(true, "builder-1 isn’t running, so it wasn’t told about the new task.");
});

test("New task: a title past 120 characters keeps the first 120 and puts the rest in Notes, with a counter near the limit (bug 64)", async () => {
  b.boardAdd.mockResolvedValue({ card: card("9"), told: true });
  const close = vi.fn();
  render(<NewTask team="shop" roles={[]} onClose={close} />);
  const field = screen.getByLabelText("What needs doing") as HTMLInputElement;
  fireEvent.change(field, { target: { value: "a".repeat(99) } });
  expect(screen.queryByText(/of 120 characters/)).toBeNull();
  fireEvent.change(field, { target: { value: "a".repeat(108) } });
  expect(screen.getByText("108 of 120 characters")).toBeInTheDocument();
  fireEvent.change(field, { target: { value: "a".repeat(120) } });
  fireEvent.change(field, { target: { value: "a".repeat(121) } }); // typed at the limit: stops
  expect(field.value).toHaveLength(120);
  const long = "b".repeat(100) + "c".repeat(22);
  fireEvent.change(field, { target: { value: long } }); // pasted: the overflow is kept
  expect(field.value).toBe(long.slice(0, 120));
  expect(screen.getByText("The rest went into Notes.")).toBeInTheDocument();
  expect((screen.getByPlaceholderText(/Links, files/) as HTMLTextAreaElement).value).toBe("cc");
  fireEvent.click(screen.getByRole("button", { name: "Add task" }));
  await flush();
  expect(b.boardAdd).toHaveBeenCalledWith("shop", long.slice(0, 120), null, "cc");
});

test("New task with notes sends them with the card", async () => {
  b.boardAdd.mockResolvedValue({ card: card("9"), told: true });
  const close = vi.fn();
  render(<NewTask team="shop" roles={["builder-1"]} onClose={close} />);
  fireEvent.change(screen.getByLabelText("What needs doing"), { target: { value: "Log each retry attempt" } });
  fireEvent.change(screen.getByLabelText(/Notes/), { target: { value: "see retry.py" } });
  fireEvent.click(screen.getByRole("button", { name: "Add task" }));
  await flush();
  expect(b.boardAdd).toHaveBeenCalledWith("shop", "Log each retry attempt", null, "see retry.py");
});

test("New task keeps the sheet open with the reason when adding fails, and Escape closes it", async () => {
  b.boardAdd.mockRejectedValue(new Error("This board is full. Remove some finished cards first."));
  const close = vi.fn();
  render(<NewTask team="shop" roles={[]} onClose={close} />);
  fireEvent.change(screen.getByLabelText("What needs doing"), { target: { value: "x" } });
  fireEvent.click(screen.getByRole("button", { name: "Add task" }));
  await flush();
  expect(screen.getByText(/This board is full/)).toBeInTheDocument();
  expect(close).not.toHaveBeenCalled();
  fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
  expect(close).toHaveBeenCalledWith(false);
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
  expect(two.textContent).toContain("Running at localhost:5175");
  fireEvent.click(within(two).getByRole("button", { name: "Open preview" }));
  expect(b.openLink).toHaveBeenCalledWith("http://localhost:5175");
  fireEvent.click(within(two).getByRole("button", { name: "Stop" }));
  await flush();
  expect(b.previewStop).toHaveBeenCalledWith("shop", "builder-2");
  const three = screen.getByTestId("task-3");
  expect(three.textContent).toContain("The preview didn’t start");
  fireEvent.click(within(three).getByRole("button", { name: "See why" }));
  expect(review).toHaveBeenCalledWith("shop", "builder-3");
});

test("faces: a card's agent chip shows its musician", async () => { // step 31
  await open(BOARD([card("2", { status: "doing", role: "builder-3", agent: { role: "builder-3", state: "stuck", since_s: 1080, detail: "", fix: null, reachable: true } })]));
  expect(within(screen.getByTestId("task-2")).getByRole("img", { name: "builder-3, bass, needs you" })).toBeInTheDocument();
});

test("New task sits in the Board's own header", async () => {
  const { task } = await open(BOARD([card("1")]));
  const head = screen.getByRole("heading", { name: "Retry with backoff" }).parentElement!.parentElement!;
  fireEvent.click(within(head).getByRole("button", { name: "+ New task" }));
  expect(task).toHaveBeenCalled();
});

test("a second change restarts the toast, and a team switch clears it", async () => {
  b.boardMoveTell.mockResolvedValue({ told: false });
  const { rerender, term, review, task, neu } = await open(BOARD([card("1", { status: "doing" })]));
  const more = () => fireEvent.click(screen.getByRole("button", { name: "More for task 1" }));
  more();
  fireEvent.click(screen.getByRole("menuitemradio", { name: "Review" }));
  await flush();
  const first = screen.getByRole("status");
  more();
  fireEvent.click(screen.getByRole("menuitemradio", { name: "To do" }));
  await flush();
  expect(screen.getByRole("status")).not.toBe(first); // a new toast, so its wait starts again
  expect(screen.getByRole("status").textContent).toContain("Moved to To do.");
  b.boardGet.mockResolvedValue({ ...BOARD([]), team: "other" });
  rerender(<Board team="other" pollMs={100000} onNewTeam={neu} onNewTask={task} onOpenTerminal={term} onReview={review} />);
  await flush();
  expect(screen.queryByRole("status")).toBeNull();
});

test("an older service says so plainly on a card", async () => {
  b.boardMoveTell.mockRejectedValue(new Error("no method board.move"));
  await open(BOARD([card("1")]));
  fireEvent.click(screen.getByRole("button", { name: "More for task 1" }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: "Review" }));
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
