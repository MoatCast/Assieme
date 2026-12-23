import { fireEvent, render, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import CommandPalette from "./CommandPalette";
import type { Row } from "./listModel";


const row = (role: string, line: string, tone: Row["tone"] = "ink"): Row =>
  ({ role, line, tone, dot: "working", right: "", spinner: false, review: null, pose: "working", spoken: role, waited: 0 });

function setup() {
  const p = { onAgent: vi.fn(), onClose: vi.fn(), a: vi.fn(), n: vi.fn() };
  render(<CommandPalette
    agents={[{ row: row("builder-1", "Editing retry.py"), key: "⌘1" }, { row: row("builder-3", "Assieme: try another way", "assieme"), key: null }]}
    actions={[{ label: "New team", key: "⌘N", run: p.n }]}
    answers={[{ label: "planner: 1 Behind a flag", run: p.a }]}
    onAgent={p.onAgent} onClose={p.onClose} />);
  return p;
}

test("groups appear in order and Return runs the first row", () => {
  const p = setup();
  expect(["Answers", "Agents", "Actions"].every((g) => screen.getByText(g))).toBe(true);
  fireEvent.keyDown(screen.getByRole("combobox"), { key: "Enter" });
  expect(p.a).toHaveBeenCalled();
  expect(p.onClose).toHaveBeenCalled();
});

test("typing filters, arrows move, Escape closes", () => {
  const p = setup();
  const box = screen.getByRole("combobox");
  fireEvent.change(box, { target: { value: "builder" } });
  expect(screen.queryByText("New team")).toBeNull();
  fireEvent.keyDown(box, { key: "ArrowDown" });
  fireEvent.keyDown(box, { key: "Enter" });
  expect(p.onAgent).toHaveBeenCalledWith("builder-3");
  fireEvent.keyDown(box, { key: "Escape" });
  expect(p.onClose).toHaveBeenCalledTimes(2);
});

test("the highlighted row is scrolled into view as the arrows move", () => {
  const into = vi.fn();
  Element.prototype.scrollIntoView = into;
  setup();
  into.mockClear();
  fireEvent.keyDown(screen.getByRole("combobox"), { key: "ArrowDown" });
  expect(into.mock.contexts).toEqual([screen.getByRole("option", { selected: true })]);
  expect(into).toHaveBeenCalledWith({ block: "nearest" });
  delete (Element.prototype as Partial<Element>).scrollIntoView;
});

test("an Assieme line takes the Assieme colour class", () => {
  setup();
  expect(screen.getByText("Assieme: try another way").className).toContain("assieme");
});

test("a search that matches no agent or action says so", () => {
  setup();
  fireEvent.change(screen.getByRole("combobox"), { target: { value: "stop" } });
  expect(screen.getByRole("status").textContent).toBe("No agent or action matches “stop”.");
});
