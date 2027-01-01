// Daily limits (moved from the Team tab's tests; the sheet now opens from Team overview's Change).
import { act, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import DailyLimits, { limitError } from "./DailyLimits";

beforeEach(() => {
  vi.resetAllMocks();
  b.teamMap.mockResolvedValue({ limits: { claude: { used: 72, reached: false, resets_at: null }, codex: { used: 41, reached: false, resets_at: null } } });
  b.teamBand.mockResolvedValue({});
});


const BUDGET = { limit: null, allowed: null, used: 4.2e6, at_limit: "pause" as const,
  agents: [{ role: "a", used: 3e6, limit: null }, { role: "b", used: 1.2e6, limit: null }] };

/** Open one limit's menu and choose from it. The menu's button reads as its name and its value. */
const pick = (name: string, item: string) => {
  fireEvent.click(screen.getByRole("button", { name: new RegExp(`^${name} `) }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: item }));
};
/** "Other…" under one limit's menu, and the number typed into the field it opens. */
const other = (name: string, field: string, value: string) => {
  fireEvent.click(screen.getByRole("button", { name: new RegExp(`^${name} `) }));
  fireEvent.click(screen.getByRole("menuitem", { name: "Other…" }));
  const input = screen.getByRole("textbox", { name: field });
  expect(input).toHaveFocus();
  fireEvent.change(input, { target: { value } });
  return input;
};
const TEAM = "The whole team, million tokens a day";
const A = "a, million tokens a day";
const save = () => screen.getByRole("button", { name: "Save" });
/** The errors drawn under fields and menus, not the copy in Save's tip. */
const messages = () => [...document.querySelectorAll(".ui-field-message")].map((m) => m.textContent);

test("Daily limits saves millions as tokens, and None as no limit", async () => {
  b.budgetSet.mockResolvedValue({});
  const onClose = vi.fn();
  render(<DailyLimits team="shop" budget={BUDGET} onClose={onClose} />);
  expect(screen.queryByRole("button", { name: "Save" })).toBeNull(); // Cancel and Save appear with the first change
  other("The whole team", TEAM, "2.5");
  screen.getByRole("button", { name: "The whole team 2.5M" }); // added to its menu
  other("a", A, "nope");
  expect(messages()).toEqual(["Enter a number above 0."]);
  expect(save()).toHaveAttribute("aria-disabled", "true");
  expect(save()).toHaveAccessibleDescription("Enter a number above 0.");
  fireEvent.click(save());
  expect(b.budgetSet).not.toHaveBeenCalled();
  pick("a", "None");
  expect(screen.queryByRole("textbox", { name: A })).toBeNull();
  pick("At a limit", "Keep going and tell me");
  fireEvent.click(save());
  await act(async () => {});
  expect(b.budgetSet).toHaveBeenCalledWith("shop", { "*": 2500000 }, "tell");
  expect(b.budgetWarnAt).not.toHaveBeenCalled();
  expect(onClose).toHaveBeenCalled();
});

test("shows plan use, saves \"Warn me at\", and warns when a limit is below today's use", async () => {
  b.budgetSet.mockResolvedValue({});
  b.budgetWarnAt.mockResolvedValue({});
  render(<DailyLimits team="shop" budget={{ ...BUDGET, limit: 10e6, warn_at: 80 }} onClose={vi.fn()} />);
  await act(async () => {});
  const atLimit = () => screen.getByRole("button", { name: /^At a limit / });
  expect(atLimit()).toHaveAccessibleDescription("At a limit: the team’s limit pauses every agent");
  pick("At a limit", "Keep going and tell me");
  expect(atLimit()).not.toHaveAccessibleDescription(); // it only tells then
  pick("At a limit", "Pause and ask me");
  screen.getByText("Claude");
  screen.getByText("Codex");
  screen.getByText("72%");
  screen.getByText("41%");
  expect(screen.getByText("4.2M")).toHaveAccessibleDescription("4.2M: up to two minutes behind. Starts again at midnight");
  screen.getByText("tokens today");
  screen.getByRole("button", { name: "The whole team 10M" });
  expect(screen.getByRole("button", { name: "Warn me at 80%" })).toHaveAccessibleDescription("Warn me at: any limit, plans too");
  pick("a", "5M");
  expect(screen.queryByText(/^Already above it/)).toBeNull();
  other("a", A, "1");
  screen.getByText("Already above it: pauses when you save.");
  const percent = other("Warn me at", "Warn me at, percent", "150");
  expect(messages()).toEqual(["Enter a number from 1 to 100."]);
  expect(save()).toHaveAttribute("aria-disabled", "true");
  fireEvent.click(save());
  expect(b.budgetSet).not.toHaveBeenCalled();
  fireEvent.change(percent, { target: { value: "90" } });
  fireEvent.click(save());
  await act(async () => {});
  expect(b.budgetSet).toHaveBeenCalledWith("shop", { "*": 10e6, a: 1e6 }, "pause");
  expect(b.budgetWarnAt).toHaveBeenCalledWith("shop", 90);
});

test("a plan at its limit says its agents wait, and agent limits above the team's say which stops first", async () => {
  b.teamMap.mockResolvedValue({ limits: { claude: { used: 100, reached: true, resets_at: null } } });
  render(<DailyLimits team="shop" budget={{ ...BUDGET, limit: 10e6, agents: [{ role: "a", used: 3e6, limit: 7e6 }, { role: "b", used: 1.2e6, limit: 7e6 }] }} onClose={vi.fn()} />);
  await act(async () => {});
  screen.getByText("100%");
  screen.getByText("Claude Code agents wait until then.");
  screen.getByText("Agent limits add up to 14M. The team stops at 10M first.");
  pick("At a limit", "Keep going and tell me");
  screen.getByText("Agent limits add up to 14M. You are told at 10M first.");
});

test("an agent on the older Cursor CLI says its tokens aren't counted instead of 0 today", async () => {
  b.teamMap.mockResolvedValue({ panes: [{ role: "a", agent: "cursor" }, { role: "c", agent: "cursor", uncounted: true }] });
  render(<DailyLimits team="shop" budget={{ ...BUDGET, agents: [BUDGET.agents[0], { role: "c", used: 0, limit: null }] }} onClose={vi.fn()} />);
  await act(async () => {});
  screen.getByText("Not counted: the older Cursor CLI doesn’t record its tokens");
  screen.getByText("3M");
  expect(screen.queryByText("0")).toBeNull();
});

test("each limit shows its own error and holds Save back; Return in a field moves focus to the first error", async () => {
  b.budgetSet.mockResolvedValue({});
  render(<DailyLimits team="shop" budget={{ ...BUDGET, limit: 3e6 }} onClose={vi.fn()} />);
  await act(async () => {});
  pick("a", "5M"); // a listed number above the team's: the same error, under its menu
  expect(messages()).toEqual(["The team’s limit is 3M. Enter 3 or less."]);
  expect(screen.getByRole("button", { name: "a 5M" })).toHaveAttribute("aria-invalid", "true");
  expect(save()).toHaveAttribute("aria-disabled", "true");
  const a = other("a", A, "0");
  expect(messages()).toEqual(["Enter a number above 0."]);
  expect(a).toHaveAttribute("aria-invalid", "true");
  const team = other("The whole team", TEAM, "x");
  expect(messages()).toEqual(["Enter a number above 0.", "Enter a number above 0."]);
  fireEvent.keyDown(a, { key: "Enter" });
  expect(team).toHaveFocus(); // the first field with an error, in the order drawn
  expect(b.budgetSet).not.toHaveBeenCalled();
  fireEvent.change(team, { target: { value: "6" } });
  fireEvent.change(a, { target: { value: "2" } });
  expect(save()).not.toHaveAttribute("aria-disabled");
});

test("a service without the new limits says so plainly instead of failing", async () => {
  b.budgetSet.mockResolvedValue({});
  b.budgetWarnAt.mockRejectedValue(new Error("This action isn't available yet. Update Assieme to use it."));
  const onClose = vi.fn();
  render(<DailyLimits team="shop" budget={BUDGET} onClose={onClose} />);
  await act(async () => {});
  pick("Warn me at", "80%");
  fireEvent.click(save());
  await act(async () => {});
  screen.getByText(/The limits were saved\. “Warn me at” was not: This action isn't available yet/);
  expect(onClose).not.toHaveBeenCalled(); // or the reason is gone with the sheet
});

test("why a number can't be a limit", () => {
  expect(limitError("", null)).toBe("Enter a number above 0."); // an open field; None is in the menu
  expect(limitError("x", null)).toBe("Enter a number above 0.");
  expect(limitError("12", 10)).toBe("The team’s limit is 10M. Enter 10 or less.");
  expect(limitError("10", 10)).toBeNull();
});

test("a click beside the panel closes it only while the limits are unchanged", async () => {
  const onClose = vi.fn();
  render(<DailyLimits team="shop" budget={BUDGET} onClose={onClose} />);
  await act(async () => {});
  const beside = () => fireEvent.click(document.querySelector(".ui-side-scrim")!);
  beside();
  expect(onClose).toHaveBeenCalledTimes(1);
  pick("Warn me at", "80%");
  beside();
  expect(onClose).toHaveBeenCalledTimes(1);
});
