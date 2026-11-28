import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

const b = vi.hoisted(() => ({ setupCommands: vi.fn(), openLink: vi.fn() }));
vi.mock("./bridge", () => b);

import ChooseAgent from "./ChooseAgent";

const COMMANDS = { claude: { install: "curl claude" }, codex: { install: "curl codex" } };
const flush = () => act(async () => {});
const button = (name: string | RegExp) => screen.getByRole("button", { name }) as HTMLButtonElement;

beforeEach(() => { Object.values(b).forEach((f) => f.mockReset()); b.setupCommands.mockResolvedValue(COMMANDS); });
afterEach(cleanup);

test("lists the six agents with their plans and shows how the chosen one installs", async () => {
  render(<ChooseAgent onInstall={vi.fn()} onClose={vi.fn()} />);
  await flush();
  screen.getByText("Anthropic: paid Claude plan, recommended");
  screen.getByText("Google: paid key only");
  screen.getByText("Anysphere: Cursor plan");
  screen.getByText("curl claude");
  expect(button(/^(✓\s+)?Claude Code\s*Anthropic/).getAttribute("aria-expanded")).toBe("true");
  fireEvent.click(button(/^Codex/));
  screen.getByText("curl codex");
  expect(button(/^(✓\s+)?Claude Code\s*Anthropic/).getAttribute("aria-expanded")).toBe("false");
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
  expect(button("Install Claude Code").disabled).toBe(true);
});
