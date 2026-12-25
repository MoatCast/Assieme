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

test("a typed name opens that agent, before the answers to its question", () => {
  const run = vi.fn(), onAgent = vi.fn();
  render(<CommandPalette agents={[{ row: row("runner", "Asks you"), key: null }]} actions={[]} onAgent={onAgent} onClose={vi.fn()}
    answers={[{ label: "`runner`: 1 Yes, release", asks: "`runner` asks: Release it?", run }]} />);
  const box = screen.getByRole("combobox");
  fireEvent.change(box, { target: { value: "runner" } });
  expect(screen.getAllByRole("option").map((o) => o.textContent)).toEqual(["runnerAsks you", "runner: 1 Yes, release"]);
  fireEvent.keyDown(box, { key: "Enter" });
  expect(onAgent).toHaveBeenCalledWith("runner");
  expect(run).not.toHaveBeenCalled();
  fireEvent.change(box, { target: { value: "release" } });
  fireEvent.keyDown(box, { key: "Enter" });
  expect(run).toHaveBeenCalledOnce();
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

test("an agent's question stands once above its answers, also when only some of them are left", () => {
  const run = vi.fn();
  const of = (who: string, asks: string, labels: string[]) => labels.map((l, i) => ({ label: `\`${who}\`: ${i + 1} ${l}`, asks: `\`${who}\` asks: ${asks}`, run }));
  render(<CommandPalette agents={[]} actions={[]} onAgent={vi.fn()} onClose={vi.fn()}
    answers={[...of("planner", "Flag or main?", ["Behind a flag", "Straight to main"]), ...of("builder-4", "Go on?", ["Yes"])]} />);
  const asks = () => [...document.querySelectorAll(".palette-asks")].map((e) => e.textContent);
  expect(asks()).toEqual(["planner asks: Flag or main?", "builder-4 asks: Go on?"]);
  expect(document.querySelector(".palette-asks")).toHaveAttribute("role", "presentation");
  expect(screen.getAllByRole("option")).toHaveLength(3);
  const box = screen.getByRole("combobox");
  fireEvent.change(box, { target: { value: "straight" } });
  expect(asks()).toEqual(["planner asks: Flag or main?"]);
  expect(screen.getAllByRole("option").map((o) => o.textContent)).toEqual(["planner: 2 Straight to main"]);
  fireEvent.change(box, { target: { value: "flag or main" } }); // the question itself is found too
  expect(screen.getAllByRole("option")).toHaveLength(2);
});

test("agents are in the list's order, as their numbers", () => {
  render(<CommandPalette agents={["tester", "builder", "planner"].map((r, i) => ({ row: row(r, "Working"), key: `⌘${i + 1}` }))} actions={[]} answers={[]} onAgent={vi.fn()} onClose={vi.fn()} />);
  expect(screen.getAllByRole("option").map((o) => /tester|builder|planner/.exec(o.textContent!)![0])).toEqual(["tester", "builder", "planner"]);
});
