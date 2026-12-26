import { act, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import type { BoardCard, Pane, TaskDraft, TeamMap } from "./bridge";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import NewTask, { toldLine } from "./NewTask";
import { flush } from "./test/helpers";

const pane = (role: string, over: Partial<Pane> = {}): Pane => ({
  role, agent: "claude", address: role, state: "idle", since_s: 0, detail: "", live: true, fix: null, edits: true, kind: null, ...over,
});
const team = (...panes: Pane[]) => b.teamMap.mockResolvedValue({ panes } as TeamMap);
const card = { id: "9" } as BoardCard;

const BASE = "auth/login.py, line 42. High priority. The sign-in endpoint checks every password it receives and never slows down or locks the account. Someone can try passwords until one works. Found by builder, confirmed by reviewer: “Sent 500 wrong passwords in a row. All 500 were checked.”";
const CHECK = "When fixed, ask reviewer to check it.";
const SIGN_IN: TaskDraft = { finding: 1, title: "Fix: Sign-in accepts unlimited password attempts", notes: BASE, fixer: "builder", confirmedBy: "reviewer" };
const LOG: TaskDraft = { finding: 2, title: "Fix: Failed sign-ins write the password to the log", notes: "auth/login.py, line 57.", fixer: "builder", confirmedBy: "reviewer" };

const open = async (drafts?: TaskDraft[]) => {
  const close = vi.fn(), add = vi.fn();
  const view = render(<NewTask team="shop" drafts={drafts} onClose={close} onAddAgent={add} />);
  await flush();
  return { close, addAgent: add, ...view };
};
const title = () => screen.getByLabelText("What needs doing") as HTMLInputElement;
const notes = () => screen.getByRole("textbox", { name: /^Notes/ }) as HTMLTextAreaElement;
const key = (name = "Add task") => screen.getByRole("button", { name }) as HTMLButtonElement;
const says = () => document.querySelector(".new-task-says")!.textContent;
const give = (from: string, to: string | RegExp) => {
  fireEvent.click(screen.getByRole("button", { name: new RegExp(`^Give (it|them) to ${from}`) }));
  // a row's name goes on with what its agent is doing
  fireEvent.click(screen.getByRole("menuitemradio", { name: typeof to === "string" ? new RegExp(`^${to}`) : to }));
};
const chosen = () => screen.getByRole("button", { name: /^Give (it|them) to/ }).querySelector("code, .value")!.textContent;
const type = (el: Element, value: string) => fireEvent.change(el, { target: { value } });

beforeEach(() => {
  vi.resetAllMocks();
  b.boardAdd.mockResolvedValue({ card, told: "now" });
  team(pane("builder"), pane("reviewer", { edits: false }));
});

test("one finding fills the panel in, on the agent that suits it, with Give it to focused", async () => {
  const { close } = await open([SIGN_IN]);
  expect(screen.getByRole("dialog", { name: "New task" })).toHaveTextContent("A card on shop’s board.");
  expect(screen.getByText("Filled in from the finding. Change it if you need to.")).toBeInTheDocument();
  expect(title().value).toBe(SIGN_IN.title);
  expect(notes().value).toBe(`${BASE} ${CHECK}`);
  expect(chosen()).toBe("builder");
  await vi.waitFor(() => expect(screen.getByRole("button", { name: /^Give it to/ })).toHaveFocus());
  expect(says()).toBe("The card goes in To do. builder is told now and moves the card as it works.");
  fireEvent.click(key());
  await flush();
  expect(b.boardAdd).toHaveBeenCalledWith("shop", SIGN_IN.title, "builder", `${BASE} ${CHECK}`, 1);
  expect(close).toHaveBeenCalledWith(true, undefined);
});

test("the sentence that asks for a check follows the chosen agent until the notes are edited", async () => {
  team(pane("builder"), pane("reviewer")); // a finding's task can only go to an agent that edits
  await open([SIGN_IN]);
  give("builder", /^reviewer/);
  expect(notes().value).toBe(BASE);
  give("reviewer", "builder");
  expect(notes().value).toBe(`${BASE} ${CHECK}`);
  type(notes(), "my own words");
  give("builder", /^reviewer/);
  expect(notes().value).toBe("my own words");
});

test("no sentence when nobody else in the team confirmed the finding", async () => {
  await open([{ ...SIGN_IN, confirmedBy: null }]);
  expect(notes().value).toBe(BASE);
});

test.each([
  ["only reads", [SIGN_IN], [pane("builder", { edits: false }), pane("fixer")]],
  ["has stopped", [SIGN_IN], [pane("builder", { state: "exited" }), pane("fixer")]],
  ["has left the team", [SIGN_IN], [pane("fixer")]],
  ["differs between the findings", [SIGN_IN, { ...LOG, fixer: "fixer" }], [pane("builder"), pane("fixer")]],
])("starts on Not assigned yet when the suited agent %s", async (_, drafts, panes) => {
  team(...panes);
  await open(drafts);
  expect(chosen()).toBe("Not assigned yet");
});

test("a stopped agent isn’t listed, one that only reads says so, and the others say what they are doing", async () => {
  team(pane("builder"), pane("reviewer", { edits: false }), pane("tester", { state: "exited" }));
  await open([SIGN_IN]);
  fireEvent.click(screen.getByRole("button", { name: /^Give it to/ }));
  expect(screen.getAllByRole("menuitemradio").map((i) => i.textContent)).toEqual(["Not assigned yet", "builderFinished", "reviewer Only reads"]);
});

test("each row says what its agent does: to review, helped by Assieme, working", async () => {
  b.teamMap.mockResolvedValue({ panes: [pane("builder-1", { state: "working" }), pane("builder-2"), pane("builder-3", { state: "stuck" })],
    done: [{ agent: "builder-3", outcome: "checking" }] } as TeamMap);
  b.reviewWaiting.mockResolvedValue([{ team: "shop", role: "builder-2" }, { team: "other", role: "builder-1" }]);
  await open();
  fireEvent.click(screen.getByRole("button", { name: /^Give it to/ }));
  expect(screen.getAllByRole("menuitemradio").map((i) => i.textContent))
    .toEqual(["Not assigned yet", "builder-1Working", "builder-2To review", "builder-3Assieme is helping it"]);
});

test("a task from a finding can’t go to an agent that only reads; a typed one can", async () => {
  const view = await open([SIGN_IN]);
  fireEvent.click(screen.getByRole("button", { name: /^Give it to/ }));
  const reader = screen.getByRole("menuitemradio", { name: /^reviewer/ });
  expect(reader).toHaveAttribute("aria-disabled", "true");
  fireEvent.click(reader);
  expect(chosen()).toBe("builder");
  view.unmount();
  await open();
  give("Not assigned yet", /^reviewer/);
  expect(chosen()).toBe("reviewer");
});

test("the brain’s refusal to give a finding to a reader shows in the panel", async () => {
  b.boardAdd.mockRejectedValue("reviewer only reads, so it can't fix this."); // the bridge rejects with a string
  const { close } = await open([SIGN_IN]);
  fireEvent.click(key());
  await flush();
  expect(screen.getByRole("alert")).toHaveTextContent("reviewer only reads, so it can't fix this.");
  expect(close).not.toHaveBeenCalled();
});

test("+ Add agent gets the cards as the person left them", async () => {
  team(pane("reviewer", { edits: false }));
  const { addAgent } = await open();
  type(title(), "Add retry metrics");
  type(notes(), "see retry.py");
  fireEvent.click(screen.getByRole("button", { name: "+ Add agent" }));
  expect(addAgent).toHaveBeenCalledWith([{ title: "Add retry metrics", notes: "see retry.py", confirmedBy: null }]);
});

test("with no agent that edits, the panel says so and offers + Add agent", async () => {
  team(pane("reviewer", { edits: false }));
  const { addAgent } = await open([SIGN_IN]);
  expect(screen.getByText("No agent in this team can edit files.")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "+ Add agent" }));
  expect(addAgent).toHaveBeenCalled();
});

test("toldLine: what the agent’s state means for telling it", () => {
  const now = "builder is told now and moves the card as it works.";
  const question = "builder is told after you answer its question.";
  const paused = "builder is told when it carries on.";
  const unsent = "builder is told once you send or clear your text in its terminal.";
  const fix = { id: "f", text: "", buttons: [] };
  expect(toldLine("builder", pane("builder"))).toBe(now);
  expect(toldLine("builder", pane("builder", { state: "working" }))).toBe(now);
  expect(toldLine("builder", pane("builder", { state: "asking" }))).toBe(question);
  expect(toldLine("builder", pane("builder", { paused_by_fix: true }))).toBe(paused);
  expect(toldLine("builder", pane("builder", { fix: { ...fix, budget: "*" } }))).toBe(paused);
  expect(toldLine("builder", pane("builder", { fix: { ...fix, pause: { at: "14:00", of: "f" } } }))).toBe(paused);
  expect(toldLine("builder", pane("builder", { waiting: { notes: [], brief: true } }))).toBe(unsent);
  // no claim for an agent that can't get the message
  expect(toldLine("builder", pane("builder", { state: "exited" }))).toBe("");
  expect(toldLine("builder", pane("builder", { reachable: false }))).toBe("");
  expect(toldLine("builder", undefined)).toBe("");
});

test("the sentence stays true while the panel is open: the team is read every 3 s", async () => {
  vi.useFakeTimers();
  try {
    await open([SIGN_IN]);
    team(pane("builder", { state: "asking" }));
    await act(async () => { await vi.advanceTimersByTimeAsync(3000); });
    expect(says()).toBe("The card goes in To do. builder is told after you answer its question.");
    team(pane("builder", { state: "exited" }), pane("fixer"));
    await act(async () => { await vi.advanceTimersByTimeAsync(3000); });
    expect(chosen()).toBe("Not assigned yet");
    expect(says()).toBe("The card goes in To do. You can give it to an agent later.");
  } finally {
    vi.useRealTimers();
  }
});

test("until the team has answered, a filled-in task can’t be added to nobody by mistake", async () => {
  b.teamMap.mockReturnValue(new Promise(() => {}));
  await open([SIGN_IN]);
  expect(key()).toBeDisabled();
});

test("a task the agent can’t get yet is reported in the brain’s words", async () => {
  b.boardAdd.mockResolvedValue({ card, told: "unsent_text" });
  const { close } = await open([SIGN_IN]);
  fireEvent.click(key());
  await flush();
  expect(close).toHaveBeenCalledWith(true, "builder is told once you send or clear your text in its terminal.");
});

test("two findings make two tasks, one agent for both and one line added to each note", async () => {
  const { close } = await open([SIGN_IN, LOG]);
  expect(screen.getByRole("dialog", { name: "2 new tasks" })).toHaveTextContent("2 cards on shop’s board.");
  expect(screen.getByText("Filled in from the findings. Change them if you need to.")).toBeInTheDocument();
  expect(screen.getAllByLabelText("What needs doing").map((e) => (e as HTMLInputElement).value)).toEqual([SIGN_IN.title, LOG.title]);
  expect(screen.getByText("Each card gets its finding’s place, priority, explanation and confirmation. You can edit each card on the Board.")).toBeInTheDocument();
  const shared = screen.getByRole("textbox", { name: /^Add to both notes/ }) as HTMLTextAreaElement;
  expect(shared.value).toBe(CHECK);
  expect(screen.getByRole("button", { name: "Give them to builder" })).toBeInTheDocument();
  expect(says()).toBe("The cards go in To do. builder is told now and moves each card as it works.");
  fireEvent.click(key("Add 2 tasks"));
  await flush();
  expect(b.boardAdd.mock.calls).toEqual([
    ["shop", SIGN_IN.title, "builder", `${BASE} ${CHECK}`, 1],
    ["shop", LOG.title, "builder", `auth/login.py, line 57. ${CHECK}`, 2],
  ]);
  expect(close).toHaveBeenCalledWith(true, undefined);
});

test("three findings share a line labelled for every note; two left over share one for both", async () => {
  b.boardAdd.mockResolvedValueOnce({ card, told: "now" }).mockRejectedValue(new Error("This board is full. Remove some finished cards first."));
  await open([SIGN_IN, LOG, { ...LOG, finding: 3 }]);
  expect(screen.getByRole("dialog", { name: "3 new tasks" })).toBeInTheDocument();
  expect(screen.queryByText(/both/)).toBeNull();
  expect((screen.getByRole("textbox", { name: /^Add to every note Optional/ }) as HTMLTextAreaElement).value).toBe(CHECK);
  fireEvent.click(key("Add 3 tasks"));
  await flush();
  expect(screen.getByRole("textbox", { name: /^Add to both notes Optional/ })).toBeInTheDocument();
});

test("findings confirmed by different agents share no sentence", async () => {
  team(pane("builder"), pane("reviewer"), pane("tester"));
  await open([SIGN_IN, { ...LOG, confirmedBy: "tester" }]);
  expect((screen.getByRole("textbox", { name: /^Add to both notes/ }) as HTMLTextAreaElement).value).toBe("");
});

test("when the second of two fails, only that one stays, and a retry doesn’t add the first again", async () => {
  b.boardAdd.mockResolvedValueOnce({ card, told: "now" }).mockRejectedValueOnce(new Error("This board is full. Remove some finished cards first."));
  const { close } = await open([SIGN_IN, LOG]);
  fireEvent.click(key("Add 2 tasks"));
  await flush();
  expect(close).not.toHaveBeenCalled();
  expect(screen.getByRole("alert")).toHaveTextContent("This board is full. Remove some finished cards first.");
  expect(screen.getByRole("dialog", { name: "New task" })).toBeInTheDocument();
  expect(title().value).toBe(LOG.title);
  expect(notes().value).toBe(`auth/login.py, line 57. ${CHECK}`);
  b.boardAdd.mockClear();
  b.boardAdd.mockResolvedValue({ card, told: "now" });
  fireEvent.click(key());
  await flush();
  expect(b.boardAdd.mock.calls).toEqual([["shop", LOG.title, "builder", `auth/login.py, line 57. ${CHECK}`, 2]]);
  expect(close).toHaveBeenCalledWith(true, undefined);
});

test("closing after a part-way failure still reports that a task was added", async () => {
  b.boardAdd.mockResolvedValueOnce({ card, told: "now" }).mockRejectedValueOnce(new Error("no"));
  const { close } = await open([SIGN_IN, LOG]);
  fireEvent.click(key("Add 2 tasks"));
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect(close).toHaveBeenCalledWith(true, undefined);
});

test("closing while the first is being added keeps the second off the Board", async () => {
  let answer!: (v: unknown) => void;
  b.boardAdd.mockReturnValueOnce(new Promise((r) => { answer = r; }));
  const { close, unmount } = await open([SIGN_IN, LOG]);
  fireEvent.click(key("Add 2 tasks"));
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  unmount();
  await act(async () => answer({ card, told: "now" }));
  expect(b.boardAdd).toHaveBeenCalledTimes(1);
  expect(close).toHaveBeenCalledTimes(1);
});

test("two quick clicks on Add task add one card", async () => {
  b.boardAdd.mockReturnValue(new Promise(() => {}));
  await open([SIGN_IN]);
  const add = key();
  act(() => {
    add.click();
    add.click();
    fireEvent.submit(add.form ?? document.querySelector("form")!);
  });
  expect(b.boardAdd).toHaveBeenCalledTimes(1);
});

test("the Notes counter shows near 2,000 characters, and past it the task can’t be added", async () => {
  await open([SIGN_IN]);
  type(notes(), "a".repeat(1979));
  expect(screen.queryByText(/2,000 characters/)).toBeNull();
  type(notes(), "a".repeat(1985));
  expect(screen.getByText("1,985 of 2,000 characters")).toBeInTheDocument();
  expect(key()).toBeEnabled();
  type(notes(), "a".repeat(2001));
  expect(screen.getByText("Notes can have up to 2,000 characters.")).toBeInTheDocument();
  expect(key()).toBeDisabled();
});

test("New task adds a card, for nobody or for an agent", async () => {
  team(pane("planner", { kind: "planner" }), pane("builder-1"));
  const { close } = await open();
  expect(key()).toBeDisabled(); // nothing to add yet
  type(title(), "Add retry metrics");
  expect(says()).toBe("The card goes in To do. planner, or you, can give it to an agent later.");
  fireEvent.click(key());
  await flush();
  expect(b.boardAdd).toHaveBeenCalledWith("shop", "Add retry metrics", null, undefined, undefined);
  expect(close).toHaveBeenCalledWith(true, undefined);
  give("Not assigned yet", "builder-1");
  expect(says()).toBe("The card goes in To do. builder-1 is told now and moves the card as it works.");
  b.boardAdd.mockResolvedValue({ card, told: "not_running" });
  fireEvent.click(key());
  await flush();
  expect(b.boardAdd).toHaveBeenLastCalledWith("shop", "Add retry metrics", "builder-1", undefined, undefined);
  expect(close).toHaveBeenLastCalledWith(true, "builder-1 isn’t running, so it wasn’t told about the new task.");
  b.boardAdd.mockResolvedValue({ card, told: "no_brief" });
  fireEvent.click(key());
  await flush();
  expect(close).toHaveBeenLastCalledWith(true,
    expect.stringContaining("builder-1 never got its brief, so it wasn’t told. Restart it first."));
});

test("an agent that is still starting is told once it has its brief", async () => {
  team(pane("builder-1", { briefed: false, brief_coming: true }));
  const { close } = await open();
  type(title(), "Add retry metrics");
  give("Not assigned yet", "builder-1");
  expect(says()).toBe("The card goes in To do. builder-1 is told once it has its brief.");
  b.boardAdd.mockResolvedValue({ card, told: "brief" });
  fireEvent.click(key());
  await flush();
  expect(close).toHaveBeenLastCalledWith(true, "builder-1 is told once it has its brief.");
});

test("New task: a title past 120 characters keeps the first 120 and puts the rest in Notes, with a counter near the limit (bug 64)", async () => {
  await open();
  type(title(), "a".repeat(99));
  expect(screen.queryByText(/of 120 characters/)).toBeNull();
  type(title(), "a".repeat(108));
  expect(screen.getByText("108 of 120 characters")).toBeInTheDocument();
  type(title(), "a".repeat(120));
  type(title(), "a".repeat(121)); // typed at the limit: stops
  expect(title().value).toHaveLength(120);
  const long = "b".repeat(100) + "c".repeat(22);
  type(title(), long); // pasted: the overflow is kept
  expect(title().value).toBe(long.slice(0, 120));
  expect(screen.getByText("The rest went into Notes.")).toBeInTheDocument();
  expect((screen.getByPlaceholderText(/Links, files/) as HTMLTextAreaElement).value).toBe("cc");
  fireEvent.click(key());
  await flush();
  expect(b.boardAdd).toHaveBeenCalledWith("shop", long.slice(0, 120), null, "cc", undefined);
});

test("New task with notes sends them with the card", async () => {
  await open();
  type(title(), "Log each retry attempt");
  type(notes(), "see retry.py");
  fireEvent.click(key());
  await flush();
  expect(b.boardAdd).toHaveBeenCalledWith("shop", "Log each retry attempt", null, "see retry.py", undefined);
});

test("New task keeps the sheet open with the reason when adding fails, and Escape closes it", async () => {
  b.boardAdd.mockRejectedValue(new Error("This board is full. Remove some finished cards first."));
  const { close } = await open();
  type(title(), "x");
  fireEvent.click(key());
  await flush();
  expect(screen.getByText(/This board is full/)).toBeInTheDocument();
  expect(close).not.toHaveBeenCalled();
  fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
  expect(close).toHaveBeenCalledWith(false, undefined);
});

test("the agent just added for a finding gets it, before its terminal is listed too", async () => {
  b.boardAdd.mockResolvedValue({ told: "not_running" });
  team(pane("reviewer", { edits: false }));
  const drafts = [{ finding: 3, title: "Fix: sign-in", notes: "", fixer: "reviewer", confirmedBy: null }];
  const close = vi.fn();
  const { rerender } = render(<NewTask team="shop" drafts={drafts} picked="builder-4" onClose={close} onAddAgent={vi.fn()} />);
  await flush();
  expect(screen.getByRole("button", { name: /Give it to/ }).textContent).toContain("builder-4");
  expect(screen.queryByText("No agent in this team can edit files.")).toBeNull();
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Add task" })); });
  expect(b.boardAdd).toHaveBeenCalledWith("shop", "Fix: sign-in", "builder-4", undefined, 3);
  // one that only reads can't get it
  team(pane("reviewer", { edits: false }), pane("reviewer-2", { edits: false }));
  rerender(<NewTask key="again" team="shop" drafts={drafts} picked="reviewer-2" onClose={close} onAddAgent={vi.fn()} />);
  await flush();
  expect(screen.getByRole("button", { name: /Give it to/ }).textContent).toContain("Not assigned yet");
  expect(screen.getByText("No agent in this team can edit files.")).toBeInTheDocument();
});
