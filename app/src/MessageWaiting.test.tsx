import { fireEvent, render, screen, within } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { MessageWaiting } from "./MessageWaiting";
import type { Pane } from "./bridge";
import { pane } from "./test/fixtures/window";

type Waiting = NonNullable<Pane["waiting"]>;
const note = (from: string, text = "Tests pass", at = "14:02") => ({ from, text, at });
const bar = (waiting?: Waiting) => <MessageWaiting team="shop" pane={pane("planner", { waiting })} onChanged={vi.fn()} />;
const show = (notes: Waiting["notes"], brief = false) => render(bar({ notes, brief }));
const titleOf = () => screen.getByRole("status").querySelector(".message-waiting-title")!;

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
  expect(screen.getAllByRole("button").map((x) => x.textContent)).toEqual(["Show message"]);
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
  expect(screen.queryByRole("button")).toBeNull();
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
