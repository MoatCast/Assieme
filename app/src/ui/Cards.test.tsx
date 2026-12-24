import { render, screen } from "@testing-library/react";
import { expect, test } from "vitest";
import { InlineNote, Key, QuestionCard } from ".";

const before = (a: Element, b: Element) => !!(a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING);

test("QuestionCard: its tone, its label's row, and the question before what the person can do", () => {
  render(<QuestionCard tone="note" testId="card" label="`builder-1` paused at its daily limit" badge={<i data-testid="badge" />} end={<button>More</button>}
    question="It used 3M tokens today." actions={<Key>Allow 1M more</Key>} more={<p>Used by 2 agents</p>}><p>Nobody waits for it.</p></QuestionCard>);
  const card = screen.getByTestId("card");
  expect(card).toHaveAttribute("data-card");
  expect(card).toHaveClass("note");
  expect(card.querySelector("code")!.textContent).toBe("builder-1");
  const row = card.firstElementChild!;
  expect(row).toHaveTextContent("builder-1 paused at its daily limit");
  expect(row).toContainElement(screen.getByRole("button", { name: "More" }));
  expect(row).toContainElement(screen.getByTestId("badge"));
  const order = [row, screen.getByText("It used 3M tokens today."), screen.getByText("Nobody waits for it."),
    screen.getByRole("button", { name: "Allow 1M more" }), screen.getByText("Used by 2 agents")];
  for (let i = 1; i < order.length; i++) expect(before(order[i - 1], order[i]), String(i)).toBe(true);
});

test("QuestionCard: a neutral card has no square; compact is a size of its own; parts left out draw no empty boxes", () => {
  const { container, rerender } = render(<QuestionCard tone="needs" label="Asking you" />);
  const card = () => container.firstElementChild!;
  expect(card().querySelector(".square")).not.toBeNull();
  expect(card().children).toHaveLength(1);
  rerender(<QuestionCard tone="neutral" size="compact" label="Finished" />);
  expect(card()).toHaveClass("neutral", "compact");
  expect(card().querySelector(".square")).toBeNull();
});

test("InlineNote: actions stand under the text, or share its row with `beside`", () => {
  const note = (beside: boolean) => <InlineNote tone="needs" title="`reviewer` can’t start yet" text="Codex isn’t signed in." beside={beside} actions={<Key size="sm">Sign in</Key>} />;
  const { container, rerender } = render(note(false));
  const text = () => container.querySelector(".text")!;
  expect(text()).toContainElement(screen.getByRole("button", { name: "Sign in" }));
  rerender(note(true));
  expect(text()).not.toContainElement(screen.getByRole("button", { name: "Sign in" }));
  expect(text().nextElementSibling).toContainElement(screen.getByRole("button", { name: "Sign in" }));
  expect(container.firstElementChild).toHaveClass("needs", "beside");
  expect(container.querySelector("code")!.textContent).toBe("reviewer");
});

test("InlineNote: a mark only when asked, said aloud since a note's colour is not", () => {
  const { container, rerender } = render(<InlineNote tone="neutral" text="Assieme has not checked this branch yet." />);
  expect(container.querySelector("svg")).toBeNull();
  rerender(<InlineNote tone="note" mark="note" text="main moved on by 2 commits." />);
  expect(screen.getByRole("img", { name: "Note" })).toBeTruthy();
});
