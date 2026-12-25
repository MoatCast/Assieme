// Daily limits (moved from the Team tab's tests; the sheet now opens from Team overview's Change).
import { act, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import DailyLimits, { earlyWarning } from "./DailyLimits";

beforeEach(() => {
  vi.resetAllMocks();
  b.teamMap.mockResolvedValue({ limits: { claude: { used: 72, reached: false, resets_at: null }, codex: { used: 41, reached: false, resets_at: null } } });
  b.teamBand.mockResolvedValue({});
});


const BUDGET = { limit: null, allowed: null, used: 4.2e6, at_limit: "pause" as const,
  agents: [{ role: "a", used: 3e6, limit: null }, { role: "b", used: 1.2e6, limit: null }] };

test("Daily limits saves millions as tokens, and empty as no limit", async () => {
  b.budgetSet.mockResolvedValue({});
  const onClose = vi.fn();
  render(<DailyLimits team="shop" budget={BUDGET} onClose={onClose} />);
  fireEvent.change(screen.getByLabelText("The whole team, in millions of tokens a day"), { target: { value: "2.5" } });
  fireEvent.change(screen.getByLabelText("a, in millions of tokens a day"), { target: { value: "nope" } });
  expect(screen.getByText("Enter a number, for example 3.")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Save" })).toBeDisabled();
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
  screen.getByText("The team limit pauses every agent");
  screen.getByRole("radio", { name: "Pause and ask me" });
  fireEvent.click(screen.getByRole("radio", { name: "Keep going and tell me" }));
  expect(screen.queryByText("The team limit pauses every agent")).toBeNull(); // it only tells then
  fireEvent.click(screen.getByRole("radio", { name: "Pause and ask me" }));
  screen.getByText("Claude plan");
  screen.getByText("72% used");
  screen.getByText("41% used");
  screen.getByText("4.2M of 10M tokens today");
  expect((screen.getByLabelText("Tell me at") as HTMLInputElement).value).toBe("80");
  fireEvent.change(screen.getByLabelText("a, in millions of tokens a day"), { target: { value: "1" } });
  screen.getByText(/has used 3M today, so it would pause as soon as you save\./);
  fireEvent.change(screen.getByLabelText("Tell me at"), { target: { value: "150" } });
  screen.getByText("Enter a number from 1 to 100, or leave it empty for no early warning.");
  expect(screen.getByRole("button", { name: "Save" })).toBeDisabled();
  expect(b.budgetSet).not.toHaveBeenCalled();
  fireEvent.change(screen.getByLabelText("Tell me at"), { target: { value: "90" } });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  await act(async () => {});
  expect(b.budgetSet).toHaveBeenCalledWith("shop", { "*": 10e6, a: 1e6 }, "pause");
  expect(b.budgetWarnAt).toHaveBeenCalledWith("shop", 90);
});

test("an agent on the older Cursor CLI says its tokens aren't counted instead of 0 today", async () => {
  b.teamMap.mockResolvedValue({ panes: [{ role: "a", agent: "cursor" }, { role: "c", agent: "cursor", uncounted: true }] });
  render(<DailyLimits team="shop" budget={{ ...BUDGET, agents: [BUDGET.agents[0], { role: "c", used: 0, limit: null }] }} onClose={vi.fn()} />);
  await act(async () => {});
  screen.getByText("Not counted: the older Cursor CLI doesn’t record its tokens");
  screen.getByText("3M today");
  expect(screen.queryByText("0 today")).toBeNull();
});

test("each field shows its own error and holds Save back; Return in a field moves focus to the first error", async () => {
  b.budgetSet.mockResolvedValue({});
  render(<DailyLimits team="shop" budget={{ ...BUDGET, limit: 3e6 }} onClose={vi.fn()} />);
  await act(async () => {});
  const save = screen.getByRole("button", { name: "Save" });
  const team = screen.getByLabelText("The whole team, in millions of tokens a day");
  const a = screen.getByLabelText("a, in millions of tokens a day");
  expect(save).toBeEnabled();
  fireEvent.change(a, { target: { value: "0" } });
  screen.getByText("Enter a number above 0, or leave it empty for no limit.");
  expect(a).toHaveAttribute("aria-invalid", "true");
  expect(save).toBeDisabled();
  fireEvent.change(a, { target: { value: "5" } });
  screen.getByText("Above the team’s 3M limit. Enter 3 or less.");
  fireEvent.change(team, { target: { value: "x" } });
  screen.getByText("Enter a number, for example 3.");
  expect(save).toBeDisabled();
  fireEvent.keyDown(a, { key: "Enter" });
  expect(team).toHaveFocus(); // the first field with an error, in the order drawn
  expect(b.budgetSet).not.toHaveBeenCalled();
  fireEvent.change(team, { target: { value: "6" } });
  fireEvent.change(a, { target: { value: "2" } });
  expect(save).toBeEnabled();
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

test("the early warning line appears from the chosen share of the limit", () => {
  expect(earlyWarning("shop", 8e6, 10e6, 80)).toBe("shop has used 8M of its 10M tokens today.");
  expect(earlyWarning("shop", 7.9e6, 10e6, 80)).toBeNull();
  expect(earlyWarning("shop", 9e6, null, 80)).toBeNull();
  expect(earlyWarning("shop", 9e6, 10e6, null)).toBeNull();
});


test("a click beside the panel closes it only while the limits are unchanged", async () => {
  const onClose = vi.fn();
  render(<DailyLimits team="shop" budget={BUDGET} onClose={onClose} />);
  await act(async () => {});
  const beside = () => fireEvent.click(document.querySelector(".ui-side-scrim")!);
  beside();
  expect(onClose).toHaveBeenCalledTimes(1);
  fireEvent.change(screen.getByLabelText("Tell me at"), { target: { value: "80" } });
  beside();
  expect(onClose).toHaveBeenCalledTimes(1);
});
