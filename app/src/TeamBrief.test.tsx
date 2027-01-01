import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import TeamBrief, { when } from "./TeamBrief";

const BRIEF = { goal: "Ship retries", rules: "No API changes", decisions: [
  { id: "d1", q: "Flag or main?", a: "Behind a flag", role: "planner", by: "you", ms: Date.now() },
  { id: "d2", q: "Which Python?", a: "3.12 only", role: "tester", by: "agent", ms: 0 }] };
const open = async () => {
  const close = vi.fn();
  render(<TeamBrief team="shop" onClose={close} />);
  await act(async () => {});
  return close;
};

/** The goal or the constraints as a field: their pencil first. */
const edit = (what: "goal" | "constraints") => {
  fireEvent.click(screen.getByRole("button", { name: `Edit the ${what}` }));
  return screen.getByRole("textbox", { name: what === "goal" ? "Goal" : "Constraints" }) as HTMLTextAreaElement;
};
/** A row of a decision's answer menu. */
const answer = (question: RegExp, row: string) => {
  fireEvent.click(screen.getByRole("button", { name: question }));
  fireEvent.click(screen.getByRole(/^(Remove|Use)/.test(row) ? "menuitem" : "menuitemradio", { name: row }));
};
const save = () => act(async () => { fireEvent.click(screen.getByRole("button", { name: "Save" })); });

beforeEach(() => {
  vi.resetAllMocks();
  b.teamBand.mockResolvedValue({});
  b.briefGet.mockResolvedValue(BRIEF);
  b.briefSave.mockResolvedValue(BRIEF);
  b.briefRemove.mockResolvedValue(BRIEF);
});

test("shows the goal, the rules and each decision with who asked", async () => {
  await open();
  screen.getByText("Ship retries");
  screen.getByText("No API changes");
  expect(screen.queryByRole("textbox")).toBeNull();
  expect(screen.queryByRole("button", { name: "Save" })).toBeNull(); // nothing to save yet
  expect(screen.getByText("Behind a flag")).toBeInTheDocument();
  expect(screen.getByText("planner")).toBeInTheDocument();
  expect(when(Date.now())).toMatch(/^today at \d\d:\d\d$/);
  expect(when(Date.now() - 864e5)).toBe("yesterday");
  screen.getByText("Constraints: for this team, on top of each agent’s own");
  screen.getByText("Decisions: your answers, so no agent asks twice");
  expect(screen.getByText("tester").parentElement?.textContent).toMatch(/^tester noted /); // an agent's own note
  expect(when(0)).not.toMatch(/today/);
});

test("Save sends the edits and the removals; Cancel sends nothing", async () => {
  const close = await open();
  const goal = edit("goal");
  expect(document.activeElement).toBe(goal);
  fireEvent.change(goal, { target: { value: "Ship backoff" } });
  answer(/Answer: Which Python\?/, "Remove this decision");
  expect(screen.queryByText("3.12 only")).toBeNull();
  expect(b.briefRemove).not.toHaveBeenCalled();
  await save();
  expect(b.briefSave).toHaveBeenCalledWith("shop", "Ship backoff", "No API changes");
  expect(b.briefRemove).toHaveBeenCalledWith("shop", "d2");
  expect(close).toHaveBeenCalled();
  cleanup();
  vi.clearAllMocks();
  const again = await open();
  fireEvent.change(edit("constraints"), { target: { value: "None" } });
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect(again).toHaveBeenCalled();
  expect(b.briefSave).not.toHaveBeenCalled();
});

test("an empty brief says so, and a failed save stays open with the reason", async () => {
  b.briefGet.mockResolvedValue({ goal: "", rules: "", decisions: [] });
  b.briefSave.mockRejectedValue(new Error("The service isn't running."));
  const close = await open();
  screen.getByText("No goal yet");
  screen.getByText("No constraints yet");
  screen.getByText("When an agent asks you a question, your answer is saved here, so no agent asks it again.");
  fireEvent.change(edit("goal"), { target: { value: "Ship retries" } });
  await save();
  expect(screen.getByText("The service isn't running.")).toBeInTheDocument();
  expect(close).not.toHaveBeenCalled();
});

test("a decision with options changes its answer in place; Save sends it with briefAnswer", async () => {
  b.briefGet.mockResolvedValue({ ...BRIEF, decisions: [{ ...BRIEF.decisions[0], options: ["Behind a flag", "On main"] }] });
  b.briefAnswer.mockResolvedValue(BRIEF);
  await open();
  fireEvent.click(screen.getByRole("button", { name: /Answer: Flag or main\?/ }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: "On main" }));
  await save();
  expect(b.briefAnswer).toHaveBeenCalledWith("shop", "d1", "On main");
});

test("a click beside the panel closes it only while the brief is unchanged", async () => {
  const close = await open();
  const beside = () => fireEvent.click(document.querySelector(".ui-side-scrim")!);
  const goal = edit("goal");
  fireEvent.change(goal, { target: { value: "Ship backoff" } });
  beside();
  expect(close).not.toHaveBeenCalled();
  fireEvent.change(goal, { target: { value: "Ship retries" } });
  beside();
  expect(close).toHaveBeenCalledTimes(1);
  answer(/Answer: Which Python\?/, "Remove this decision");
  beside();
  expect(close).toHaveBeenCalledTimes(1);
});

test("an answer of the person's own is typed under the row; an empty one keeps the old answer and says so", async () => {
  b.briefAnswer.mockResolvedValue(BRIEF);
  await open();
  answer(/Answer: Flag or main\?/, "Another answer…");
  const field = screen.getByRole("textbox", { name: "Your answer" });
  expect(document.activeElement).toBe(field);
  await save();
  screen.getByText("Enter an answer.");
  expect(b.briefSave).not.toHaveBeenCalled();
  expect(b.briefAnswer).not.toHaveBeenCalled();
  screen.getByRole("button", { name: /Answer: Flag or main\? Behind a flag/ });
  fireEvent.change(field, { target: { value: " On both " } });
  await save();
  expect(b.briefAnswer).toHaveBeenCalledWith("shop", "d1", "On both");
});

test("when saving fails the typed goal, the error and Save stay, and a second Save sends the same", async () => {
  b.briefSave.mockRejectedValueOnce(new Error("The service isn't running."));
  const close = await open();
  fireEvent.change(edit("goal"), { target: { value: "Ship backoff" } });
  await save();
  screen.getByText("The service isn't running.");
  expect((screen.getByRole("textbox", { name: "Goal" }) as HTMLTextAreaElement).value).toBe("Ship backoff");
  await save();
  expect(b.briefSave.mock.calls).toEqual([["shop", "Ship backoff", "No API changes"], ["shop", "Ship backoff", "No API changes"]]);
  expect(close).toHaveBeenCalled();
});

test("a brief that can't be read says why", async () => {
  b.briefGet.mockRejectedValue(new Error("The service isn't running."));
  await open();
  screen.getByText("The service isn't running.");
});
