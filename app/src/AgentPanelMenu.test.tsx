import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";

const b = vi.hoisted(() => ({ agentRestart: vi.fn(), agentStop: vi.fn(), agentRemove: vi.fn() }));
vi.mock("./bridge", () => b);

import { AgentPanelMenu } from "./AgentPanelMenu";

afterEach(cleanup);

const menu = (over: Partial<Parameters<typeof AgentPanelMenu>[0]> = {}) => {
  const props = { team: "shop", role: "builder-3", full: false, onDetails: vi.fn(), onFullSize: vi.fn(), onChanged: vi.fn(), onNote: vi.fn(), ...over };
  render(<AgentPanelMenu {...props} />);
  fireEvent.click(screen.getByRole("button", { name: "More for builder-3" }));
  return props;
};

test("••• menu: Stop agent asks first in a sheet, and only Stop calls agentStop", async () => {
  b.agentStop.mockResolvedValue({ ok: true, detail: "" });
  const props = menu({ question: "Go?" });
  fireEvent.click(screen.getByRole("menuitem", { name: /^Stop builder-3/ }));
  expect(b.agentStop).not.toHaveBeenCalled();
  const sheet = screen.getByRole("dialog", { name: "Stop builder-3?" });
  expect(sheet.textContent).toContain("Its question to you closes.");
  fireEvent.click(screen.getByRole("button", { name: "Keep it running" }));
  expect(b.agentStop).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "More for builder-3" }));
  fireEvent.click(screen.getByRole("menuitem", { name: /^Stop builder-3/ }));
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Stop builder-3" })); });
  expect(b.agentStop).toHaveBeenCalledWith("shop", "builder-3");
  expect(props.onNote).toHaveBeenCalledWith({ text: "builder-3 stopped.", startAgain: true });
  expect(props.onChanged).toHaveBeenCalled();
});

test("••• menu: each action is one line, its note under it (the item is a column)", () => {
  menu();
  const lines = [...document.querySelectorAll(".more-item")].map((item) => [...item.children].map((c) => c.textContent));
  expect(lines).toEqual([
    ["Restart builder-3", "Stops the current task, then resumes with its memory"],
    ["Stop builder-3…", "Its copy and changes stay, ready to review"],
    ["Remove builder-3 from the team…", "Its copy and changes stay"],
  ]);
});

test("••• menu: a refused stop says why", async () => {
  b.agentStop.mockRejectedValue(new Error("Not available yet."));
  const props = menu();
  fireEvent.click(screen.getByRole("menuitem", { name: /^Stop builder-3/ }));
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Stop builder-3" })); });
  expect(props.onNote).toHaveBeenCalledWith({ text: "Not available yet." });
});
