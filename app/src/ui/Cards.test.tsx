import { render, screen } from "@testing-library/react";
import { expect, test } from "vitest";
import { Checkbox, CheckRow, InlineNote, Key, QuestionCard, TextAction } from ".";
import tokensCss from "../tokens.css?raw";
import uiCss from "./ui.css?raw";

const css = tokensCss + uiCss;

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

test("a Checkbox in a coral card keeps its own look", () => {
  const { container } = render(<><style>{css}</style><QuestionCard tone="needs" label="Asking you"><Checkbox checked={false} onChange={() => {}} aria-label="Always" /></QuestionCard></>);
  const fill = (q: string) => getComputedStyle(container.querySelector(q)!).backgroundColor;
  expect(fill(".ui-checkbox .square")).toBe(fill(".ui-checkbox")); // unfilled, as its row is
  expect(fill(".ui-card-label .square")).not.toBe(fill(".ui-checkbox"));
});

test("InlineNote: a name in it keeps the note's colour where the sheet around it colours names", () => {
  const { container } = render(<><style>{css + " .ui-sheet-body code { color: var(--color-text); }"}</style>
    <div className="ui-sheet-body"><InlineNote tone="needs" title="`reviewer` can’t start yet" /></div></>);
  expect(getComputedStyle(container.querySelector("code")!).color).toBe(getComputedStyle(container.querySelector(".title")!).color);
});

test("CheckRow: a link inside its text doesn't make the line taller, so the mark stays beside it", () => {
  const { container } = render(<><style>{css}</style><CheckRow state="running">Waiting. <TextAction>Open the page again</TextAction></CheckRow></>);
  const link = getComputedStyle(container.querySelector(".ui-text-action")!);
  expect([link.marginTop, link.marginBottom]).toEqual(["-8px", "-8px"]);
});
