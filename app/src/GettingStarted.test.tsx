import { act, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import GettingStarted, { STEPS, tickStep } from "./GettingStarted";
import { flush } from "./test/helpers";

let help: () => void = () => {};
beforeEach(() => {
  vi.resetAllMocks();
  b.getSettings.mockResolvedValue({ getting_started_done: ["first_team", "board"] });
  b.setSetting.mockResolvedValue({});
  b.onGettingStarted.mockImplementation(async (run: () => void) => { help = run; return () => {}; });
});

test("seven steps in their order, the ticked ones counted, a step's › where it leads", async () => {
  const board = vi.fn();
  render(<GettingStarted folded={false} open={{ board, rules: vi.fn() }} />);
  await flush();
  expect(screen.getByText("2 of 7")).toBeInTheDocument();
  expect([...document.querySelectorAll(".gs-label")].map((l) => l.firstChild!.textContent)).toEqual(STEPS.map((s) => s.label));
  expect(screen.queryByRole("button", { name: /Add a task to the Board/ })).toBeNull(); // ticked: no ›
  fireEvent.click(screen.getByRole("button", { name: /Read the team’s goal and decisions in Team brief/ }));
  expect(screen.getByText("Review, preview and merge its work").closest("button")).toBeNull(); // nowhere to go yet
  expect(board).not.toHaveBeenCalled();
});

test("Hide keeps it away until Help › Getting started brings it back, ticks kept", async () => {
  render(<GettingStarted folded={false} open={{}} />);
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "Hide" }));
  await flush();
  expect(b.setSetting).toHaveBeenCalledWith("getting_started_hidden", true);
  expect(screen.queryByText("Getting started")).toBeNull();
  await act(async () => help());
  expect(b.setSetting).toHaveBeenCalledWith("getting_started_hidden", false);
  expect(screen.getByText("2 of 7")).toBeInTheDocument();
});

test("it closes by itself at 7 of 7, and folds to one row when the agents need the space", async () => {
  b.getSettings.mockResolvedValue({ getting_started_done: STEPS.map((s) => s.step) });
  const { unmount } = render(<GettingStarted folded={false} open={{}} />);
  await flush();
  expect(screen.queryByText("Getting started")).toBeNull();
  unmount();
  b.getSettings.mockResolvedValue({ getting_started_done: ["first_team", "board"] });
  render(<GettingStarted folded open={{}} />);
  await flush();
  const row = screen.getByRole("button", { name: "Getting started 2 of 7" });
  expect(row.getAttribute("aria-expanded")).toBe("false");
  fireEvent.click(row);
  expect(screen.getByRole("region", { name: "Getting started" })).toBeInTheDocument();
});

test("Help › Getting started shows the completed list until Hide", async () => {
  b.getSettings.mockResolvedValue({ getting_started_done: STEPS.map((s) => s.step) });
  render(<GettingStarted folded={false} open={{}} />);
  await flush();
  await act(async () => help());
  expect(screen.getByText("7 of 7")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Hide" }));
  expect(screen.queryByText("Getting started")).toBeNull();
});

test("a card asked for from Help still closes by itself when its last step is ticked", async () => {
  const but = STEPS.map((s) => s.step).filter((s) => s !== "board");
  b.getSettings.mockResolvedValue({ getting_started_done: but });
  render(<GettingStarted folded={false} open={{}} />);
  await flush();
  await act(async () => help());
  expect(screen.getByText("6 of 7")).toBeInTheDocument();
  b.setSetting.mockImplementation(async (_: string, done: unknown) => { b.getSettings.mockResolvedValue({ getting_started_done: done }); });
  await act(() => tickStep("board"));
  await flush();
  expect(screen.queryByText("Getting started")).toBeNull();
});

test("without a team it shows only when Help › Getting started asks, and ticks no step", async () => {
  b.getSettings.mockResolvedValue({ getting_started_done: [] });
  render(<GettingStarted team={false} folded={false} open={{}} />);
  await flush();
  expect(screen.queryByText("Getting started")).toBeNull();
  await act(async () => help());
  expect(screen.getByText("0 of 7")).toBeInTheDocument();
  expect(b.setSetting.mock.calls).toEqual([["getting_started_hidden", false]]);
});

test("a step used is ticked once, after the ones before it; the first team ticks itself", async () => {
  b.getSettings.mockResolvedValue({ getting_started_done: ["board"] });
  render(<GettingStarted folded={false} open={{}} />);
  await flush();
  expect(b.setSetting).toHaveBeenCalledWith("getting_started_done", ["board", "first_team"]);
  b.setSetting.mockClear();
  b.getSettings.mockResolvedValue({ getting_started_done: ["board", "first_team"] });
  await tickStep("board");
  expect(b.setSetting).not.toHaveBeenCalled();
});

test("opened in a short window, it folds again when the window becomes short anew", async () => {
  const { rerender } = render(<GettingStarted folded open={{}} />);
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "Getting started 2 of 7" }));
  rerender(<GettingStarted folded={false} open={{}} />);
  expect(screen.getByRole("region", { name: "Getting started" })).toBeInTheDocument();
  rerender(<GettingStarted folded open={{}} />);
  expect(screen.getByRole("button", { name: "Getting started 2 of 7" })).toBeInTheDocument();
});
