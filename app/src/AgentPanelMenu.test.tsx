import { act, fireEvent, render, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import { AgentPanelMenu } from "./AgentPanelMenu";


const menu = (over: Partial<Parameters<typeof AgentPanelMenu>[0]> = {}) => {
  const props = { team: "shop", role: "builder-3", agent: "claude", full: false, onDetails: vi.fn(), onFullSize: vi.fn(), onChanged: vi.fn(), onNote: vi.fn(), ...over };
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
  expect(sheet.textContent).toContain("Its copy and changes stay, ready to review. Its question stays until you bring builder-3 back. The other agents keep working.");
  fireEvent.click(screen.getByRole("button", { name: "Keep it running" }));
  expect(b.agentStop).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "More for builder-3" }));
  fireEvent.click(screen.getByRole("menuitem", { name: /^Stop builder-3/ }));
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Stop builder-3" })); });
  expect(b.agentStop).toHaveBeenCalledWith("shop", "builder-3");
  expect(props.onNote).toHaveBeenCalledWith("builder-3 stopped.");
  expect(props.onChanged).toHaveBeenCalled();
});

test("••• menu: each action is one line, its note under it (the item is a column)", () => {
  menu();
  const lines = [...document.querySelectorAll(".ui-menu-item .text")].map((item) => [...item.children].map((c) => c.textContent));
  expect(lines).toEqual([
    ["Restart builder-3", "Stops the current task and its background commands, then resumes with its memory"],
    ["Stop builder-3…", "Its copy and changes stay, ready to review"],
    ["Remove builder-3 from the team…", "Its copy and changes stay"],
  ]);
});

test("••• menu: an agent without a question stops with nothing said about one", () => {
  menu({ holds: "Add retry metrics", only: true });
  fireEvent.click(screen.getByRole("menuitem", { name: /^Stop builder-3/ }));
  expect(screen.getByRole("dialog").textContent).toContain("Its copy and changes stay, ready to review.");
  expect(screen.getByRole("dialog").textContent).not.toContain("other agents"); // the team's only agent
});

test("••• menu: a refused stop says why", async () => {
  b.agentStop.mockRejectedValue(new Error("Not available yet."));
  const props = menu();
  fireEvent.click(screen.getByRole("menuitem", { name: /^Stop builder-3/ }));
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Stop builder-3" })); });
  expect(props.onNote).toHaveBeenCalledWith("Not available yet.");
});

test("an agent opens in its own window", () => {
  b.agentWindow.mockResolvedValue(undefined);
  menu();
  const items = screen.getAllByRole("menuitem").map((i) => i.textContent);
  expect(items.indexOf("Open in its own window")).toBe(items.indexOf("Open terminal full size") + 1);
  fireEvent.click(screen.getByRole("menuitem", { name: "Open in its own window" }));
  expect(b.agentWindow).toHaveBeenCalledWith("shop", "builder-3");
});

test("in the agent's own window, neither full size nor its own window is offered", () => {
  menu({ alone: true });
  expect(screen.queryByRole("menuitem", { name: "Open in its own window" })).toBeNull();
  expect(screen.queryByRole("menuitem", { name: "Open terminal full size" })).toBeNull();
  expect(screen.getByRole("menuitem", { name: "Agent details" })).toBeInTheDocument();
});

test("Restart promises its memory only for the coding agents that can continue a conversation", () => {
  menu({ agent: "gemini" });
  expect(screen.getByRole("menuitem", { name: /^Restart builder-3/ }).textContent).toBe("Restart builder-3 Stops the current task and its background commands, then starts a new conversation in the same copy");
});
