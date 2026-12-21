import { fireEvent, render, screen } from "@testing-library/react";
import { expect, test } from "vitest";
import { EXPLAIN } from "./Explain";
import PlanBars, { hhmm } from "./PlanBars";


const AT_15 = new Date(2026, 10, 21, 15, 0).getTime() / 1000;

test("bar shows percent", () => {
  render(<PlanBars limits={{ claude: { used: 84.4, reached: false, resets_at: AT_15 } }} />);
  expect(screen.getByText("Claude")).toBeInTheDocument();
  expect(screen.getByText("84% · resets 15:00")).toBeInTheDocument();
});

test("reached shows back at", () => {
  render(<PlanBars limits={{ codex: { used: 100, reached: true, resets_at: AT_15 } }} />);
  expect(screen.getByText("Back at 15:00").parentElement?.className).toBe("plan-bar reached");
});

test("a ? explains plan limits", () => {
  render(<PlanBars limits={{ claude: { used: 90, reached: false, resets_at: AT_15 } }} />);
  fireEvent.click(screen.getByRole("button", { name: "What are plan limits?" }));
  expect(screen.getByRole("note").textContent).toBe(EXPLAIN["plan-limits"]);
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

test("hhmm is local time", () => expect(hhmm(AT_15)).toBe("15:00"));

test("a Tokens bar shows today's tokens against the daily limit", () => {
  render(<PlanBars limits={{}} tokens={{ used: 8_200_000, limit: 10_000_000 }} />);
  expect(screen.getByText("8.2M of 10M today")).toBeInTheDocument();
});

test("no daily limit, no Tokens bar", () => {
  const { container } = render(<PlanBars limits={{}} tokens={{ used: 4_200_000, limit: null }} />);
  expect(container.innerHTML).toBe("");
});
