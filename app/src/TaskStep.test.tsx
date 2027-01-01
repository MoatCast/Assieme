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
  const card = screen.getByRole("button", { name: "Retry backoff for payments" });
  expect(document.getElementById(card.getAttribute("aria-describedby")!)!.textContent).toBe("From this project’s Board");
  fireEvent.click(card);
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
  expect(screen.getByRole("button", { name: "Fix the failing tests" })).not.toHaveAttribute("aria-describedby");
});

test("Continue and Return wait for words and a usable folder", () => {
  let c = show({ task: "Fix login", canContinue: false });
  expect(screen.getByRole("button", { name: "Continue" })).toBeDisabled();
  expect(screen.getByRole("button", { name: "Continue" })).not.toHaveAttribute("aria-describedby"); // the folder note says why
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

test("the same key says Continue without a task while the field is empty (Paper 4, 4d)", () => {
  const c = show();
  expect(screen.queryByRole("button", { name: "Continue" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Continue without a task" }));
  expect(c.onSkip).toHaveBeenCalled();
  cleanup();
  show({ first: true, position: "3 of 4 · Task" });
  screen.getByText("3 of 4 · Task");
  screen.getByRole("button", { name: "Continue without a task" });
  cleanup();
  show({ task: "Fix login" });
  expect(screen.queryByRole("button", { name: "Continue without a task" })).toBeNull();
});

test("with no project, the key is an off Continue that says to choose one (Paper 4e)", () => {
  for (const task of ["Fix login", ""]) {
    const c = show({ project: "", canContinue: false, task });
    const key = screen.getByRole("button", { name: "Continue" });
    expect(key).toHaveAttribute("aria-disabled", "true");
    expect(document.getElementById(key.getAttribute("aria-describedby")!)!.textContent).toBe("Choose a project first");
    expect(screen.queryByRole("button", { name: "Continue without a task" })).toBeNull();
    expect(screen.getByLabelText("Task")).toHaveAttribute("placeholder", "Describe the task in one line");
    fireEvent.click(key);
    fireEvent.keyDown(screen.getByLabelText("Task"), { key: "Enter" });
    expect(c.onContinue).not.toHaveBeenCalled();
    cleanup();
  }
});

test("the folder's key is the page's one ivory key (Paper 4b)", () => {
  const setup = { preview: null, error: "", busy: false, save: vi.fn(), retry: vi.fn() };
  for (const check of [{ ok: false, too_large: true }, { ok: false, tools: true }, { ok: true, running_team: "shop" }, { ok: false, reason: "No." }]) {
    show({ task: "Fix login", canContinue: !!check.ok, folder: { check, error: "", setup, onChoose: vi.fn(), onInstallTools: vi.fn(), onSaved: vi.fn(),
      files: { include: true, without: [], private: [] }, onFiles: vi.fn() } });
    expect(document.querySelectorAll(".ui-key-primary")).toHaveLength(1);
    expect(screen.getByRole("button", { name: "Continue" })).not.toHaveClass("ui-key-primary");
    cleanup();
  }
});
