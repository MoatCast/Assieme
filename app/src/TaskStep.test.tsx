import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);
import TaskStep from "./TaskStep";
import { flush } from "./test/helpers";

beforeEach(() => b.projectBoard.mockResolvedValue({ cards: [{ id: "1", title: "Retry backoff for payments", team: "t" }] }));

function show(extra: Partial<Parameters<typeof TaskStep>[0]> = {}) {
  const calls = { onTask: vi.fn(), onContinue: vi.fn(), onSkip: vi.fn(), onBack: vi.fn(), onCancel: vi.fn() };
  render(<TaskStep first={false} task="" chips={null} folder={null} canContinue project="/p/shop" stage={null} {...calls} {...extra} />);
  return calls;
}

test("a later team is offered its project's Board cards, and can start without a task", async () => {
  const c = show();
  await flush();
  expect(b.projectBoard).toHaveBeenCalledWith("/p/shop");
  screen.getByText("From this project’s Board");
  fireEvent.click(screen.getByRole("button", { name: "Retry backoff for payments" }));
  expect(c.onTask).toHaveBeenCalledWith("Retry backoff for payments");
  fireEvent.click(screen.getByRole("button", { name: "Continue without a task" }));
  expect(c.onSkip).toHaveBeenCalled();
});

test("cards with the same title are offered once, and go when another project is chosen", async () => {
  b.projectBoard.mockResolvedValueOnce({ cards: ["1", "2", "3"].map((id) => ({ id, title: "Same task", team: "t" })) });
  const props = { first: false, task: "", chips: null, folder: null, canContinue: true, stage: null,
    onTask: vi.fn(), onContinue: vi.fn(), onSkip: vi.fn(), onCancel: vi.fn() };
  const { rerender } = render(<TaskStep {...props} project="/p/shop" />);
  await flush();
  expect(screen.getAllByRole("button", { name: "Same task" })).toHaveLength(1);
  b.projectBoard.mockResolvedValueOnce({ cards: [] });
  rerender(<TaskStep {...props} project="/p/other" />);
  await flush();
  expect(screen.queryByRole("button", { name: "Same task" })).toBeNull();
});

test("choosing a project leads back to the task field, not to the menu button", () => {
  const props = { first: false, task: "", chips: <button>in shop</button>, folder: null, canContinue: true, stage: null,
    onTask: vi.fn(), onContinue: vi.fn(), onSkip: vi.fn(), onCancel: vi.fn() };
  const { rerender } = render(<TaskStep {...props} project="/p/shop" />);
  screen.getByRole("button", { name: "in shop" }).focus();
  rerender(<TaskStep {...props} project="/p/other" />);
  expect(screen.getByLabelText("Task")).toHaveFocus();
});

test("a Board with no cards falls back to the starters", async () => {
  b.projectBoard.mockResolvedValue({ cards: [] });
  show();
  await flush();
  screen.getByText("Or start with one of these");
});

test("Continue and Return wait for words and a usable folder", () => {
  let c = show({ task: "Fix login", canContinue: false });
  expect(screen.getByRole("button", { name: "Continue" })).toBeDisabled();
  fireEvent.keyDown(screen.getByLabelText("Task"), { key: "Enter" });
  expect(c.onContinue).not.toHaveBeenCalled();
  cleanup();
  c = show({ task: "Fix login" });
  fireEvent.keyDown(screen.getByLabelText("Task"), { key: "Enter" });
  expect(c.onContinue).toHaveBeenCalled();
});

test("Back shows only when there is somewhere to go back to; Cancel cancels", () => {
  const c = show({ onBack: undefined });
  expect(screen.queryByRole("button", { name: "‹ Back" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect(c.onCancel).toHaveBeenCalled();
});

test("the task field leaves macOS autocorrect off, so calc.py stays calc.py", async () => {
  show();
  await flush();
  const f = screen.getByRole("textbox", { name: "Task" });
  expect(f).toHaveAttribute("spellcheck", "false");
  expect(f).toHaveAttribute("autocorrect", "off");
  expect(f).toHaveAttribute("autocapitalize", "off");
});

test("the bar covers the page's text once it scrolls (row 86)", () => {
  show();
  const page = document.querySelector(".setup-page")!, bar = page.querySelector(".setup-bar")!;
  expect(bar).not.toHaveClass("over");
  page.scrollTop = 40;
  fireEvent.scroll(page);
  expect(bar).toHaveClass("over");
});

test("Continue without a task sits beside Continue while the field is empty (Paper 4, 4d)", () => {
  const c = show();
  expect(screen.getByRole("button", { name: "Continue" })).toBeDisabled();
  fireEvent.click(screen.getByRole("button", { name: "Continue without a task" }));
  expect(c.onSkip).toHaveBeenCalled();
  screen.getByText("Without a task, agents start and wait for one.");
  cleanup();
  show({ first: true, position: "3 of 4 · Task" });
  screen.getByText("3 of 4 · Task");
  screen.getByRole("button", { name: "Continue without a task" });
  cleanup();
  show({ task: "Fix login" });
  expect(screen.queryByRole("button", { name: "Continue without a task" })).toBeNull();
  expect(screen.queryByText("Without a task, agents start and wait for one.")).toBeNull();
});

test("with no project, Continue is off with and without a task, and the field says why (Paper 4e)", () => {
  const c = show({ project: "", canContinue: false, task: "Fix login" });
  expect(screen.getByRole("button", { name: "Continue" })).toBeDisabled();
  screen.getByText("Choose a project folder to continue. Assieme lists folders you opened recently and git repositories in your home folder.");
  expect(screen.getByLabelText("Task")).toHaveAttribute("placeholder", "Describe the task in one line, for example “Fix the failing tests”");
  fireEvent.keyDown(screen.getByLabelText("Task"), { key: "Enter" });
  expect(c.onContinue).not.toHaveBeenCalled();
  cleanup();
  show({ project: "", canContinue: false });
  expect(screen.getByRole("button", { name: "Continue without a task" })).toBeDisabled();
  screen.getByText("Choose a project folder to continue. Assieme lists folders you opened recently and git repositories in your home folder. Without a task, agents start and wait for one.");
});
