import { act, render, screen } from "@testing-library/react";
import { expect, test } from "vitest";
import { resetsAt } from "./DailyLimits";
import PlanBars from "./PlanBars";


const AT_15 = new Date().setHours(15, 0, 0, 0) / 1000;

test("bar shows percent", () => {
  render(<PlanBars limits={{ claude: { used: 84.4, reached: false, resets_at: AT_15 } }} />);
  expect(screen.getByText("Claude")).toBeInTheDocument();
  expect(screen.getByText("84% · resets 15:00")).toBeInTheDocument();
});

test("reached shows back at", () => {
  render(<PlanBars limits={{ codex: { used: 100, reached: true, resets_at: AT_15 } }} />);
  expect(screen.getByText("Back at 15:00").parentElement?.className).toBe("plan-bar reached");
});

test("a reset on another day names the day", () => {
  const later = new Date();
  later.setDate(later.getDate() + 3);
  const [resets_at, day] = [later.getTime() / 1000, later.toLocaleDateString([], { weekday: "long" })];
  render(<PlanBars limits={{ claude: { used: 84, reached: false, resets_at }, codex: { used: 100, reached: true, resets_at } }} />);
  expect(screen.getByText(`84% · resets ${day}`)).toBeInTheDocument();
  expect(screen.getByText(`Back on ${day}`)).toBeInTheDocument();
});

test("the help icon explains plan limits", () => {
  render(<PlanBars limits={{ claude: { used: 90, reached: false, resets_at: AT_15 } }} />);
  act(() => screen.getByRole("button", { name: "About plan limits" }).focus());
  expect(screen.getByRole("tooltip")).toHaveTextContent("Your Claude or ChatGPT plan allows a certain amount of work every few hours. Agents wait when it runs out.");
});

test("far from the limit there is no bar", () => {
  const { container } = render(<PlanBars limits={{ codex: { used: 11, reached: false, resets_at: AT_15 } }} tokens={{ used: 4_200_000, limit: 10_000_000 }} />);
  expect(container.innerHTML).toBe("");
});

test("no limits no bars", () => {
  const { container } = render(<PlanBars limits={{}} />);
  expect(container.innerHTML).toBe("");
});

test("a kind with no percent and no limit reached gets no bar, never 0% used", () => {
  const { container } = render(<PlanBars limits={{ claude: { used: null, reached: false, resets_at: null } }} />);
  expect(container.innerHTML).toBe("");
});

test("a reset today is local time", () => expect(resetsAt(AT_15)).toBe("15:00"));

test("a Tokens bar shows today's tokens against the daily limit", () => {
  render(<PlanBars limits={{}} tokens={{ used: 8_200_000, limit: 10_000_000 }} />);
  expect(screen.getByText("8.2M of 10M today")).toBeInTheDocument();
});

test("the Tokens bar shows from the person's own warning, and at the latest from 80%", () => {
  const day = (used: number, warnAt: number | null) => <PlanBars limits={{}} tokens={{ used, limit: 10_000_000, warnAt }} />;
  const { container, rerender } = render(day(5_000_000, 50));
  expect(screen.getByText("5M of 10M today")).toBeInTheDocument();
  rerender(day(4_900_000, 50));
  expect(container.innerHTML).toBe("");
  rerender(day(8_000_000, 90));
  expect(screen.getByText("8M of 10M today")).toBeInTheDocument();
  rerender(day(7_900_000, null));
  expect(container.innerHTML).toBe("");
});

test("no daily limit, no Tokens bar", () => {
  const { container } = render(<PlanBars limits={{}} tokens={{ used: 4_200_000, limit: null }} />);
  expect(container.innerHTML).toBe("");
});
