import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import ChooseAgent from "./ChooseAgent";
import { button, flush } from "./test/helpers";

const COMMANDS = { claude: { install: "curl claude" }, codex: { install: "curl codex" } };

beforeEach(() => { Object.values(b).forEach((f) => f.mockReset()); b.setupCommands.mockResolvedValue(COMMANDS); });

const NOT = { installed: false, signed_in: false };
const show = async (props: Partial<Parameters<typeof ChooseAgent>[0]> = {}) => {
  const p = { status: null, onSignIn: vi.fn(), onInstall: vi.fn(), onClose: vi.fn(), ...props };
  render(<ChooseAgent {...p} />);
  await flush();
  return p;
};
const radio = (name: RegExp) => screen.getByRole("radio", { name });
const tipOf = (el: Element) => document.getElementById(el.getAttribute("aria-describedby")!)!.textContent;

test("shows Claude Code and Codex, folds the other four, and shows how the chosen one installs", async () => {
  await show();
  screen.getByRole("heading", { name: "Choose a coding agent" });
  screen.getByRole("radiogroup", { name: "Coding agent" });
  expect(radio(/^Claude Code/)).toHaveTextContent("Claude CodeRecommendedPaid Claude plan");
  expect(radio(/^Codex/)).toHaveTextContent("ChatGPT plan, free or paid");
  expect(tipOf(radio(/^Codex/))).toBe("Limited on the free plan");
  expect(radio(/^Claude Code/)).toBeChecked();
  expect(screen.queryByText("Paid Google key")).toBeNull();
  expect(screen.queryByText("curl claude")).toBeNull();
  expect(tipOf(button("Install Claude Code"))).toBe("Runs Anthropic’s installer from claude.ai, in your home folder");
  fireEvent.click(button("Show command"));
  expect(button("Hide command")).toHaveAttribute("aria-expanded", "true");
  screen.getByText("curl claude");
  fireEvent.click(radio(/^Codex/));
  screen.getByText("curl codex");
  fireEvent.click(button(/^Other coding agents\s*4 ›/));
  expect(screen.getAllByRole("radio")).toHaveLength(6);
  expect(radio(/^Gemini CLI/)).toHaveFocus();
  expect(screen.queryByRole("button", { name: /^Other coding agents/ })).toBeNull();
  expect(radio(/^Grok Build/)).toHaveTextContent("SpaceX plan, free or paid");
});

test("an agent from the folded four opens with the others unfolded; Grok Build's command has its note", async () => {
  await show({ initial: "cursor" });
  expect(radio(/^Grok Build/)).toBeChecked();
  button("Install Grok Build");
  expect(screen.queryByText(/cursor-agent/)).toBeNull();
  fireEvent.click(button("Show command"));
  screen.getByText(/The older Cursor CLI stays as cursor-agent/);
});

test("the arrow keys move and choose", async () => {
  await show();
  radio(/^Claude Code/).focus();
  fireEvent.keyDown(radio(/^Claude Code/), { key: "ArrowDown" });
  expect(radio(/^Codex/)).toBeChecked();
  expect(radio(/^Codex/)).toHaveFocus();
  expect(radio(/^Claude Code/)).toHaveAttribute("tabindex", "-1");
});

test("nothing installs until Install is pressed", async () => {
  const p = await show({ initial: "codex" });
  expect(p.onInstall).not.toHaveBeenCalled();
  fireEvent.click(button("Install Codex"));
  expect(p.onInstall).toHaveBeenCalledWith("codex");
});

test("× and Escape close it", async () => {
  const p = await show();
  expect(screen.queryByRole("button", { name: "Not now" })).toBeNull();
  fireEvent.click(button("Close"));
  // Install has the focus and shows its hover text: the first Escape puts that away, the second closes.
  fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
  expect(p.onClose).toHaveBeenCalledTimes(1);
  fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
  expect(p.onClose).toHaveBeenCalledTimes(2);
});

test("Install waits for the exact command so it is never run unseen", async () => {
  b.setupCommands.mockReturnValue(new Promise(() => {}));
  const p = await show();
  expect(button("Install Claude Code")).toHaveAttribute("aria-disabled", "true");
  fireEvent.click(button("Install Claude Code"));
  expect(p.onInstall).not.toHaveBeenCalled();
});

test("one that is installed offers its sign-in, not another install", async () => {
  const p = await show({ initial: "codex", status: { git: true, agents: { claude: NOT, codex: { installed: true, signed_in: false } } } });
  expect(screen.queryByRole("button", { name: "Install Codex" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Show command" })).toBeNull();
  fireEvent.click(button("Sign in to Codex"));
  expect(p.onSignIn).toHaveBeenCalledWith("codex");
});

test("an installed and signed-in agent is not listed", async () => {
  await show({ initial: "claude", status: { git: true, agents: { claude: { installed: true, signed_in: true }, codex: NOT } } });
  expect(screen.queryByRole("radio", { name: /^Claude Code/ })).toBeNull();
  expect(radio(/^Codex/)).toBeChecked();
});
