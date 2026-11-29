import "@testing-library/jest-dom/vitest";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

const b = vi.hoisted(() => ({ projectBoard: vi.fn() }));
vi.mock("./bridge", async (orig) => ({ ...(await orig<typeof import("./bridge")>()), ...b }));
import TaskStep from "./TaskStep";

beforeEach(() => b.projectBoard.mockResolvedValue({ cards: [{ id: "1", title: "Retry backoff for payments", team: "t" }] }));
afterEach(cleanup);
const flush = () => act(async () => {});

function show(extra: Partial<Parameters<typeof TaskStep>[0]> = {}) {
  const calls = { onTask: vi.fn(), onContinue: vi.fn(), onSkip: vi.fn(), onBack: vi.fn(), onCancel: vi.fn() };
  render(<TaskStep first={false} task="" chips={null} folder={null} canContinue project="/p/shop" stage={null} {...calls} {...extra} />);
  return calls;
}

test("a later team is offered its project's Board cards, and Skip starts without a task", async () => {
  const c = show();
  await flush();
  expect(b.projectBoard).toHaveBeenCalledWith("/p/shop");
  screen.getByText("From this project’s Board");
  fireEvent.click(screen.getByRole("button", { name: "Retry backoff for payments" }));
  expect(c.onTask).toHaveBeenCalledWith("Retry backoff for payments");
  fireEvent.click(screen.getByRole("button", { name: "Skip" }));
  expect(c.onSkip).toHaveBeenCalled();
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
