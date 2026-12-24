import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { Pane } from "./bridge";
import { b } from "./test/bridgeMock";
import { button, flush } from "./test/helpers";
import { pane } from "./test/fixtures/window";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import { MessageWaiting, useDelivery } from "./MessageWaiting";

type Waiting = NonNullable<Pane["waiting"]>;
const note = (from: string, text = "Tests pass", at = "14:02") => ({ from, text, at });
const onChanged = vi.fn();
const say = vi.fn();
const Bar = ({ of }: { of: Pane }) => <MessageWaiting pane={of} delivery={useDelivery("shop", say, onChanged)} />;
const bar = (waiting?: Waiting) => <Bar of={pane("planner", { waiting })} />;
const show = (notes: Waiting["notes"], brief = false) => render(bar({ notes, brief }));
const titleOf = () => document.querySelector(".message-waiting-title")!;

test.each([
  ["an agent", "builder-1", "A message from builder-1 is waiting", "builder-1"],
  ["you", "you", "Your message is waiting", undefined],
  ["the board", "the board", "A message from the board is waiting", undefined],
  ["your assistant", "your assistant", "A message from your assistant is waiting", undefined],
  ["Assieme", "Assieme", "A message from Assieme is waiting", undefined],
  ["a terminal's address", "t7", "A message from another terminal is waiting", undefined],
  ["a longer address", "t1b", "A message from another terminal is waiting", undefined],
  ["asm", "asm", "A message from another terminal is waiting", undefined],
  ["an agent whose name starts like an address", "t1-tester", "A message from t1-tester is waiting", "t1-tester"],
])("one message from %s", (_, from, title, code) => {
  show([note(from)]);
  expect(titleOf().textContent).toBe(title);
  expect(titleOf().querySelector("code")?.textContent).toBe(code);
  expect(within(screen.getByRole("status")).getByText("It goes in when you send or clear your text.")).toBeInTheDocument();
  expect(screen.getAllByRole("button").map((x) => x.textContent)).toEqual(["Show message", "Deliver now, keep my text"]);
});

test("three messages: their number, and who sent what, oldest first", () => {
  show([note("builder-1", "First\nsecond line", "14:02"), note("you", "Then mine", "14:05"), note("t7", "Last", "14:09")]);
  expect(titleOf().textContent).toBe("3 messages are waiting");
  const button = screen.getByRole("button", { name: "Show messages" });
  expect(button).toHaveAttribute("aria-expanded", "false");
  expect(screen.queryByRole("list")).toBeNull();
  expect(screen.getByText("They go in when you send or clear your text.")).toBeInTheDocument();
  fireEvent.click(button);
  expect(button).toHaveAttribute("aria-expanded", "true");
  expect(button).toHaveTextContent("Hide messages");
  expect(screen.getAllByRole("listitem").map((x) => x.textContent)).toEqual([
    "builder-1 14:02First\nsecond line", "You 14:05Then mine", "Another terminal 14:09Last"]);
  fireEvent.click(button);
  expect(screen.queryByRole("list")).toBeNull();
  expect(button).toHaveTextContent("Show messages");
});

test("one message can be shown and hidden", () => {
  show([note("builder-1")]);
  fireEvent.click(screen.getByRole("button", { name: "Show message" }));
  fireEvent.click(screen.getByRole("button", { name: "Hide message" }));
  expect(screen.getByRole("button", { name: "Show message" })).toHaveAttribute("aria-expanded", "false");
});

test("the first instructions, alone or with messages", () => {
  const { rerender } = show([], true);
  expect(titleOf().textContent).toBe("planner's first instructions are waiting");
  expect(titleOf().querySelector("code")!.textContent).toBe("planner");
  expect(screen.getByText("They go in when you send or clear your text.")).toBeInTheDocument();
  expect(screen.getAllByRole("button").map((x) => x.textContent)).toEqual(["Deliver now, keep my text"]);
  rerender(bar({ notes: [note("builder-1")], brief: true }));
  expect(titleOf().textContent).toBe("planner's first instructions are waiting");
  expect(screen.getByText("They go in when you send or clear your text.")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Show messages" }));
  expect(screen.getAllByRole("listitem")).toHaveLength(1);
  expect(screen.getByRole("button", { name: "Hide messages" })).toBeInTheDocument();
});

test("no bar when no message waits", () => {
  const { container } = render(bar());
  expect(container).toBeEmptyDOMElement();
});

test("its appearance leaves the focus where the person types", () => {
  const { rerender } = render(<><input aria-label="Prompt" />{bar()}</>);
  screen.getByLabelText("Prompt").focus();
  rerender(<><input aria-label="Prompt" />{bar({ notes: [note("builder-1")], brief: false })}</>);
  expect(screen.getByRole("status")).toBeInTheDocument();
  expect(screen.getByLabelText("Prompt")).toHaveFocus();
});

// "Deliver now, keep my text"
const ONE: Waiting = { notes: [note("builder-1")], brief: false };
const of = (over: Partial<Pane> = {}) => <Bar of={pane("planner", { waiting: ONE, ...over })} />;
const deliver = async () => { fireEvent.click(button("Deliver now, keep my text")); await flush(); };
const words = () => document.querySelector(".message-waiting-words")!;

beforeEach(() => { vi.resetAllMocks(); });
afterEach(() => { vi.useRealTimers(); });

test.each([["claude", true], ["codex", true], ["gemini", false], ["opencode", false]] as const)("Deliver now for %s: %s", (agent, shown) => {
  render(of({ agent }));
  expect(screen.queryByRole("button", { name: "Deliver now, keep my text" }) !== null).toBe(shown);
});

test.each([
  ["one message", ONE, "It goes in after you answer planner's question."],
  ["several", { notes: [note("builder-1"), note("you")], brief: false }, "They go in after you answer planner's question."],
])("while the agent asks its own question, %s: the answer comes first, and no Deliver now", (_, waiting, line) => {
  render(of({ state: "asking", waiting }));
  expect(words().lastElementChild!.textContent).toBe(line);
  expect(words().lastElementChild!.querySelector("code")!.textContent).toBe("planner");
  expect(screen.queryByRole("button", { name: "Deliver now, keep my text" })).toBeNull();
});

test("Deliver now is a brown key, disabled while it runs, then its line shows for 10 s, also once no message waits", async () => {
  vi.useFakeTimers();
  let answer!: (r: object) => void;
  b.heldSendNow.mockReturnValue(new Promise((done) => { answer = done; }));
  const { container, rerender } = render(of());
  expect(button("Deliver now, keep my text").className).toContain("ui-key-secondary");
  fireEvent.click(button("Deliver now, keep my text"));
  expect(button("Deliver now, keep my text")).toBeDisabled();
  expect(b.heldSendNow).toHaveBeenCalledExactlyOnceWith("shop", "planner");
  await act(async () => answer({ sent: 1, at: "14:32", text: "back", detail: "" }));
  expect(onChanged).toHaveBeenCalledOnce();
  rerender(of({ waiting: undefined }));
  expect(words().textContent).toBe("Delivered at 14:32. Your text is back in the prompt.");
  expect(say).toHaveBeenLastCalledWith("Delivered at 14:32. Your text is back in the prompt.");
  expect(screen.queryByRole("status")).toBeNull(); // the window says it
  expect(screen.queryByRole("button")).toBeNull();
  await act(async () => { await vi.advanceTimersByTimeAsync(9_900); });
  expect(words()).toBeInTheDocument();
  await act(async () => { await vi.advanceTimersByTimeAsync(200); });
  expect(container).toBeEmptyDOMElement();
});

test.each([
  [1, "history", "Delivered at 14:32. Press ↑ twice in the prompt for your text."],
  [3, "history", "Delivered at 14:32. Press ↑ in the prompt until your text is back."],
  [1, "away", "Delivered at 14:32."],
  [2, null, "Delivered at 14:32."],
])("%i delivered, the text is %s", async (sent, text, line) => {
  b.heldSendNow.mockResolvedValue({ sent, at: "14:32", text, detail: "" });
  render(of());
  await deliver();
  expect(words().textContent).toBe(line);
});

test("what keeps the message takes the second line's place, and it can be tried again", async () => {
  b.heldSendNow.mockResolvedValue({ sent: 0, at: "14:32", text: null, detail: "`planner`'s prompt could not be cleared. Send or clear your text." });
  render(of());
  await deliver();
  expect(titleOf().textContent).toBe("A message from builder-1 is waiting");
  expect(screen.getByRole("alert").textContent).toBe("planner's prompt could not be cleared. Send or clear your text.");
  expect(screen.getByRole("alert").querySelector("code")!.textContent).toBe("planner");
  expect(screen.queryByText(/It goes in when/)).toBeNull();
  expect(button("Deliver now, keep my text")).toBeEnabled();
});

test("some went in and some could not: both are said", async () => {
  b.heldSendNow.mockResolvedValue({ sent: 1, at: "14:32", text: "back", detail: "Answer `planner`'s question first." });
  render(of());
  await deliver();
  expect(titleOf().textContent).toBe("Delivered at 14:32. Your text is back in the prompt.");
  expect(screen.getByRole("alert").textContent).toBe("Answer planner's question first.");
});

test("a call that fails says why", async () => {
  b.heldSendNow.mockRejectedValue("no method held.send_now");
  render(of());
  await deliver();
  expect(screen.getByRole("alert").textContent).toBe("no method held.send_now");
  expect(button("Deliver now, keep my text")).toBeEnabled();
});
