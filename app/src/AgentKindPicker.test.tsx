import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

const b = vi.hoisted(() => ({ setupStatus: vi.fn(), connectAntigravity: vi.fn(), terminalState: vi.fn(), installStop: vi.fn(),
  containerStatus: vi.fn(), containerBuild: vi.fn(), containerOpen: vi.fn(), openLink: vi.fn() }));
vi.mock("./bridge", () => b);
vi.mock("./Terminal", () => ({ default: () => <div /> }));

import AgentKindPicker from "./AgentKindPicker";
import { ContainerLine } from "./container";

const flush = () => act(async () => {});
const status = (connected: boolean) => ({ git: true, agents: { antigravity: { installed: true, signed_in: true, connected } } });

beforeEach(() => vi.clearAllMocks());
afterEach(cleanup);

test("Antigravity before it is connected opens Connect, and is picked only once it is", async () => {
  b.setupStatus.mockResolvedValue(status(false));
  const onChange = vi.fn();
  render(<AgentKindPicker look="field" value="claude" installed={{ claude: true, antigravity: true }} onChange={onChange} onInstall={() => {}} />);
  fireEvent.click(screen.getByRole("button", { name: /Agent: Claude Code/ }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: /Antigravity/ }));
  await flush();
  screen.getByRole("dialog", { name: "Connect Assieme to Antigravity" });
  expect(onChange).not.toHaveBeenCalled();
});

test("Antigravity already connected is picked straight away", async () => {
  b.setupStatus.mockResolvedValue(status(true));
  const onChange = vi.fn();
  render(<AgentKindPicker look="field" value="claude" installed={{ claude: true, antigravity: true }} onChange={onChange} onInstall={() => {}} />);
  fireEvent.click(screen.getByRole("button", { name: /Agent: Claude Code/ }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: /Antigravity/ }));
  await flush();
  expect(onChange).toHaveBeenCalledWith({ agent: "antigravity" });
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("the container line names the unavailable action only when it is given one", async () => {
  b.containerStatus.mockResolvedValue({ tool: null, running: false, image_ready: false });
  const { rerender } = render(<ContainerLine agent="claude" pollMs={1e9} />);
  await flush();
  screen.getByText("Docker missing");
  rerender(<ContainerLine agent="claude" action="Add agent" pollMs={1e9} />);
  await flush();
  screen.getByText("Docker missing: Add agent is unavailable");
});

test("the Coding agent chip keeps its caret beside the label, whatever other sheets style", async () => { // bug 7
  // @ts-expect-error type error without @types/node package, as in vite.config.ts
  const { readFileSync } = (await import("node:fs")) as { readFileSync: (f: string, e: string) => string };
  const style = document.createElement("style");
  style.textContent = readFileSync("src/Board.css", "utf8"); // its .field is a column of label and input
  document.head.append(style);
  render(<AgentKindPicker look="field" value="claude" installed={{ claude: true }} onChange={() => {}} onInstall={() => {}} />);
  const btn = screen.getByRole("button", { name: /Agent: Claude Code/ });
  expect(getComputedStyle(btn).flexDirection).not.toBe("column");
  style.remove();
});
