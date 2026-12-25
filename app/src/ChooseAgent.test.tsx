import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import ChooseAgent from "./ChooseAgent";
import { button, flush } from "./test/helpers";

const COMMANDS = { claude: { install: "curl claude" }, codex: { install: "curl codex" } };

beforeEach(() => { Object.values(b).forEach((f) => f.mockReset()); b.setupCommands.mockResolvedValue(COMMANDS); });

test("shows Claude Code and Codex, folds the other four, and shows how the chosen one installs", async () => {
  render(<ChooseAgent onInstall={vi.fn()} onClose={vi.fn()} />);
  await flush();
  screen.getByText("Anthropic: paid Claude plan, recommended");
  screen.getByText("OpenAI: ChatGPT plan, limited on the free plan");
  screen.getByText("curl claude");
  expect(screen.queryByText("Google: paid key only")).toBeNull();
  expect(screen.queryByText(/install guide/)).toBeNull();
  expect(button(/^Claude Code\s*Anthropic/).getAttribute("aria-expanded")).toBe("true");
  fireEvent.click(button(/^Codex/));
  screen.getByText("curl codex");
  expect(button(/^Claude Code\s*Anthropic/).getAttribute("aria-expanded")).toBe("false");
  const more = button(/^Other coding agents \(4\) ›/);
  expect(more).toHaveTextContent("Gemini CLI, Antigravity, OpenCode, Grok Build");
  fireEvent.click(more);
  screen.getByText("Google: paid key only");
  screen.getByText("SpaceX: limited on the free plan");
});

test("an agent from the folded four opens with the others unfolded", async () => {
  render(<ChooseAgent initial="cursor" onInstall={vi.fn()} onClose={vi.fn()} />);
  await flush();
  screen.getByText("SpaceX: limited on the free plan");
  button("Install Grok Build");
});

test("nothing installs until Install is pressed", async () => {
  const install = vi.fn();
  render(<ChooseAgent initial="codex" onInstall={install} onClose={vi.fn()} />);
  await flush();
  expect(install).not.toHaveBeenCalled();
  fireEvent.click(button("Install Codex"));
  expect(install).toHaveBeenCalledWith("codex");
});

test("Not now, × and Escape close it", async () => {
  const close = vi.fn();
  render(<ChooseAgent onInstall={vi.fn()} onClose={close} />);
  await flush();
  fireEvent.click(button("Not now"));
  fireEvent.click(button("Close"));
  fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
  expect(close).toHaveBeenCalledTimes(3);
});

test("Install waits for the exact command so it is never run unseen", async () => {
  b.setupCommands.mockReturnValue(new Promise(() => {}));
  render(<ChooseAgent onInstall={vi.fn()} onClose={vi.fn()} />);
  await flush();
  expect(button("Install Claude Code")).toBeDisabled();
});

test("one that is installed offers its sign-in, not another install", async () => {
  const signIn = vi.fn();
  render(<ChooseAgent initial="codex" signin={(k) => k === "codex"} onSignIn={signIn} onInstall={vi.fn()} onClose={vi.fn()} />);
  await flush();
  expect(screen.queryByRole("button", { name: "Install Codex" })).toBeNull();
  fireEvent.click(button("Sign in to Codex"));
  expect(signIn).toHaveBeenCalledWith("codex");
});
