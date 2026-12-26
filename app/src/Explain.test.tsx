import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { expect, test } from "vitest";
import Explain, { EXPLAIN } from "./Explain";


test("opens the text for each term", () => {
  for (const term of Object.keys(EXPLAIN) as (keyof typeof EXPLAIN)[]) {
    render(<Explain term={term} />);
    const q = screen.getByRole("button");
    expect(q).toHaveAttribute("aria-expanded", "false");
    fireEvent.click(q);
    expect(screen.getByRole("note")).toHaveTextContent(EXPLAIN[term]);
    cleanup();
  }
  render(<Explain term="plan-limits" />);
  screen.getByRole("button", { name: "What are plan limits?" });
});

test("escape closes and focus returns", () => {
  let outer = 0;
  render(<div onKeyDown={() => outer++}><Explain term="plan-limits" /></div>);
  const q = screen.getByRole("button", { name: "What are plan limits?" });
  fireEvent.click(q);
  fireEvent.keyDown(screen.getByRole("note"), { key: "Escape" });
  expect(screen.queryByRole("note")).toBeNull();
  expect(q).toHaveFocus();
  expect(outer).toBe(0); // the sheet around it stays open
});

test("a click outside closes it", () => {
  render(<><p>Outside</p><Explain term="plan-limits" /></>);
  fireEvent.click(screen.getByRole("button", { name: "What are plan limits?" }));
  fireEvent.mouseDown(screen.getByText("Outside"));
  expect(screen.queryByRole("note")).toBeNull();
});

test("no link out", () => {
  render(<Explain term="plan-limits" />);
  fireEvent.click(screen.getByRole("button", { name: "What are plan limits?" }));
  expect(screen.queryByRole("link")).toBeNull();
});
