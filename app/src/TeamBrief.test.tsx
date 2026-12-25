import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import TeamBrief, { when } from "./TeamBrief";

const BRIEF = { goal: "Ship retries", rules: "No API changes", rule_count: 14, decisions: [
  { id: "d1", q: "Flag or main?", a: "Behind a flag", role: "planner", by: "you", ms: Date.now() },
  { id: "d2", q: "Which Python?", a: "3.12 only", role: "tester", by: "agent", ms: 0 }] };
const open = async () => {
  const close = vi.fn();
  render(<TeamBrief team="shop" onClose={close} />);
  await act(async () => {});
  return close;
};

beforeEach(() => {
  vi.resetAllMocks();
  b.briefGet.mockResolvedValue(BRIEF);
  b.briefSave.mockResolvedValue(BRIEF);
  b.briefRemove.mockResolvedValue(BRIEF);
});

test("shows the goal, the rules and each decision with who asked", async () => {
  await open();
  expect((screen.getByLabelText("Goal") as HTMLTextAreaElement).value).toBe("Ship retries");
  expect((screen.getByLabelText(/Constraints/) as HTMLTextAreaElement).value).toBe("No API changes");
  expect(screen.getByText("Behind a flag")).toBeInTheDocument();
  expect(screen.getByText("planner")).toBeInTheDocument();
  expect(when(Date.now())).toMatch(/^today at \d\d:\d\d$/);
  expect(when(Date.now() - 864e5)).toBe("yesterday");
  expect(document.body.textContent).toContain("Constraints for this team only. The 14 team rules apply as well.");
  expect(when(0)).not.toMatch(/today/);
});

test("Save sends the edits and the removals; Cancel sends nothing", async () => {
  const close = await open();
  fireEvent.change(screen.getByLabelText("Goal"), { target: { value: "Ship backoff" } });
  fireEvent.click(screen.getByRole("button", { name: "Remove: Which Python?" }));
  expect(screen.queryByText("3.12 only")).toBeNull();
  expect(b.briefRemove).not.toHaveBeenCalled();
  await act(async () => fireEvent.click(screen.getByRole("button", { name: "Save" })));
  expect(b.briefSave).toHaveBeenCalledWith("shop", "Ship backoff", "No API changes");
  expect(b.briefRemove).toHaveBeenCalledWith("shop", "d2");
  expect(close).toHaveBeenCalled();
  cleanup();
  vi.clearAllMocks();
  const again = await open();
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect(again).toHaveBeenCalled();
  expect(b.briefSave).not.toHaveBeenCalled();
});

test("an empty brief says so, and a failed save stays open with the reason", async () => {
  b.briefGet.mockResolvedValue({ goal: "", rules: "", decisions: [] });
  b.briefSave.mockRejectedValue(new Error("The service isn't running."));
  const close = await open();
  expect(screen.getByText("None yet.")).toBeInTheDocument();
  await act(async () => fireEvent.click(screen.getByRole("button", { name: "Save" })));
  expect(screen.getByText("The service isn't running.")).toBeInTheDocument();
  expect(close).not.toHaveBeenCalled();
});

test("a decision with options changes its answer in place; Save sends it with briefAnswer", async () => {
  b.briefGet.mockResolvedValue({ ...BRIEF, decisions: [{ ...BRIEF.decisions[0], options: ["Behind a flag", "On main"] }] });
  b.briefAnswer.mockResolvedValue(BRIEF);
  await open();
  fireEvent.click(screen.getByRole("button", { name: /Answer: Flag or main\?/ }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: "On main" }));
  await act(async () => fireEvent.click(screen.getByRole("button", { name: "Save" })));
  expect(b.briefAnswer).toHaveBeenCalledWith("shop", "d1", "On main");
});

test("a click beside the panel closes it only while the brief is unchanged", async () => {
  const close = await open();
  const beside = () => fireEvent.click(document.querySelector(".ui-side-scrim")!);
  fireEvent.change(screen.getByLabelText("Goal"), { target: { value: "Ship backoff" } });
  beside();
  expect(close).not.toHaveBeenCalled();
  fireEvent.change(screen.getByLabelText("Goal"), { target: { value: "Ship retries" } });
  beside();
  expect(close).toHaveBeenCalledTimes(1);
  fireEvent.click(screen.getByRole("button", { name: "Remove: Which Python?" }));
  beside();
  expect(close).toHaveBeenCalledTimes(1);
});
