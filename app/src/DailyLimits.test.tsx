// Daily limits (moved from the Team tab's tests; the sheet now opens from Team overview's Change).
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

const b = vi.hoisted(() => ({ budgetSet: vi.fn(), budgetWarnAt: vi.fn(), budgetAllowMore: vi.fn(), teamMap: vi.fn(), teamBand: vi.fn(),
  isNotAvailableYet: (e: unknown) => /not available yet/.test(String((e as Error).message)), fieldOf: (e: unknown) => ({ field: "", message: String((e as Error).message) }) }));
vi.mock("./bridge", () => b);

import DailyLimits, { LimitQuestion, earlyWarning } from "./DailyLimits";

beforeEach(() => {
  vi.resetAllMocks();
  b.teamMap.mockResolvedValue({ limits: { claude: { used: 72, reached: false, resets_at: null }, codex: { used: 41, reached: false, resets_at: null } } });
  b.teamBand.mockResolvedValue({});
});

afterEach(cleanup);

const BUDGET = { limit: null, allowed: null, used: 4.2e6, at_limit: "pause" as const,
  agents: [{ role: "a", used: 3e6, limit: null }, { role: "b", used: 1.2e6, limit: null }] };

test("Daily limits saves millions as tokens, and empty as no limit", async () => {
  b.budgetSet.mockResolvedValue({});
  const onClose = vi.fn();
  render(<DailyLimits team="shop" budget={BUDGET} onClose={onClose} />);
  fireEvent.change(screen.getByLabelText("The whole team, in millions of tokens a day"), { target: { value: "2.5" } });
  fireEvent.change(screen.getByLabelText("a, in millions of tokens a day"), { target: { value: "nope" } });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  expect(screen.getByText(/A limit is a number above zero/)).toBeTruthy();
  expect(b.budgetSet).not.toHaveBeenCalled();
  fireEvent.change(screen.getByLabelText("a, in millions of tokens a day"), { target: { value: "" } });
  fireEvent.click(screen.getByRole("radio", { name: "Keep going and tell me" }));
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  await act(async () => {});
  expect(b.budgetSet).toHaveBeenCalledWith("shop", { "*": 2500000 }, "tell");
  expect(onClose).toHaveBeenCalled();
});

test("shows plan use, saves \"Tell me at\", and warns when a limit is below today's use", async () => {
  b.budgetSet.mockResolvedValue({});
  b.budgetWarnAt.mockResolvedValue({});
  render(<DailyLimits team="shop" budget={{ ...BUDGET, limit: 10e6, warn_at: 80 }} onClose={vi.fn()} />);
  await act(async () => {});
  screen.getByText("Claude plan");
  screen.getByText("72% used");
  screen.getByText("41% used");
  screen.getByText("4.2M of 10M tokens today");
  expect((screen.getByLabelText("Tell me at") as HTMLInputElement).value).toBe("80");
  fireEvent.change(screen.getByLabelText("a, in millions of tokens a day"), { target: { value: "1" } });
  screen.getByText(/has used 3M today, so it would pause as soon as you save\./);
  fireEvent.change(screen.getByLabelText("Tell me at"), { target: { value: "150" } });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  screen.getByText(/share from 1 to 100 percent/);
  expect(b.budgetSet).not.toHaveBeenCalled();
  fireEvent.change(screen.getByLabelText("Tell me at"), { target: { value: "90" } });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  await act(async () => {});
  expect(b.budgetSet).toHaveBeenCalledWith("shop", { "*": 10e6, a: 1e6 }, "pause");
  expect(b.budgetWarnAt).toHaveBeenCalledWith("shop", 90);
});

test("a service without the new limits says so plainly instead of failing", async () => {
  b.budgetSet.mockResolvedValue({});
  b.budgetWarnAt.mockRejectedValue(new Error("This action isn't available yet. Update Assieme to use it."));
  render(<DailyLimits team="shop" budget={BUDGET} onClose={vi.fn()} />);
  await act(async () => {});
  fireEvent.change(screen.getByLabelText("Tell me at"), { target: { value: "80" } });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  await act(async () => {});
  screen.getByText(/The limits were saved\. “Tell me at” was not: This action isn't available yet/);
});

test("Allow 1M more raises that agent's limit; keeping it paused changes nothing", async () => {
  b.budgetAllowMore.mockResolvedValue({});
  const done = vi.fn();
  render(<LimitQuestion team="shop" role="builder-1" limit={3e6} onDone={done} />);
  screen.getByText(/reached its 3M limit for today/);
  fireEvent.click(screen.getByRole("button", { name: /Keep it paused until midnight/ }));
  expect(b.budgetAllowMore).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: /Allow 1M more/ }));
  await act(async () => {});
  expect(b.budgetAllowMore).toHaveBeenCalledWith("shop", "builder-1", 1e6);
  expect(done).toHaveBeenCalledTimes(2);
});

test("the early warning line appears from the chosen share of the limit", () => {
  expect(earlyWarning("shop", 8e6, 10e6, 80)).toBe("shop has used 8M of its 10M tokens today.");
  expect(earlyWarning("shop", 7.9e6, 10e6, 80)).toBeNull();
  expect(earlyWarning("shop", 9e6, null, 80)).toBeNull();
  expect(earlyWarning("shop", 9e6, 10e6, null)).toBeNull();
});

test("two quick presses of Allow 1M more add 1M once", async () => {
  let release!: () => void;
  b.budgetAllowMore.mockReturnValue(new Promise<void>((r) => { release = r; }));
  render(<LimitQuestion team="shop" role="builder-1" limit={3e6} />);
  const allow = screen.getByRole("button", { name: /Allow 1M more/ });
  fireEvent.click(allow);
  fireEvent.click(allow);
  fireEvent.keyDown(window, { key: "1" });
  expect(b.budgetAllowMore).toHaveBeenCalledTimes(1);
  await act(async () => release());
});
