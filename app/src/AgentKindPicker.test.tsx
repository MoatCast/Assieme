import { act, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);
vi.mock("./Terminal", () => ({ default: () => <div /> }));

import AgentKindPicker from "./AgentKindPicker";
import { ContainerLine } from "./container";
import boardCss from "./Board.css?raw";
import { flush } from "./test/helpers";

const status = (connected: boolean) => ({ git: true, agents: { antigravity: { installed: true, signed_in: true, connected } } });

beforeEach(() => vi.clearAllMocks());

test("Antigravity before it is connected opens Connect, and is picked only once it is", async () => {
  b.setupStatus.mockResolvedValue({ git: true, agents: { antigravity: { installed: true, signed_in: true, connected: false, connect_command: "/opt/agy plugin install /state/agy-plugin" } } });
  const onChange = vi.fn();
  render(<AgentKindPicker look="field" value="claude" installed={{ claude: true, antigravity: true }} onChange={onChange} onInstall={() => {}} />);
  fireEvent.click(screen.getByRole("button", { name: /Agent: Claude Code/ }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: /Antigravity/ }));
  await flush();
  screen.getByRole("dialog", { name: "Connect Assieme to Antigravity" });
  screen.getByText("/opt/agy plugin install /state/agy-plugin"); // as the service runs it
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
  screen.getByText("Docker missing: Add agent is unavailable until Docker is installed or the container is turned off.");
});

test("the container line drops a failed check's error once a check succeeds, and keeps a button's own error", async () => {
  vi.useFakeTimers();
  try {
    b.containerStatus.mockResolvedValue({ tool: "docker", running: false, image_ready: false });
    b.containerOpen.mockRejectedValue(new Error("Docker could not be opened."));
    render(<ContainerLine agent="claude" pollMs={1000} />);
    await flush();
    b.containerStatus.mockRejectedValueOnce(new Error("The service isn’t answering."));
    await act(async () => { await vi.advanceTimersByTimeAsync(1000); });
    screen.getByText("The service isn’t answering.");
    await act(async () => { await vi.advanceTimersByTimeAsync(1000); });
    expect(screen.queryByText("The service isn’t answering.")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Open Docker" }));
    await act(async () => { await vi.advanceTimersByTimeAsync(1000); });
    screen.getByText("Docker could not be opened.");
  } finally {
    vi.useRealTimers();
  }
});

/** Presses Download and build; `end` finishes it, between two of the line's checks. */
const building = async () => {
  let ended = false;
  b.containerStatus.mockImplementation(async () => ({ tool: "docker", running: true, image_ready: ended }));
  b.containerBuild.mockResolvedValue({ address: "setup-1" });
  b.terminalState.mockResolvedValue("running");
  const line = render(<ContainerLine agent="claude" pollMs={1000} />);
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "Download and build" }));
  await flush();
  const end = async () => {
    b.terminalState.mockImplementation(async () => { ended = true; return "finished"; });
    await act(async () => { await vi.advanceTimersByTimeAsync(1000); });
  };
  return { line, end };
};

test("a container build that ends between two checks counts as built, not as failed", async () => {
  vi.useFakeTimers();
  try {
    const { end } = await building();
    await end();
    expect(screen.queryByText(/The build didn’t finish/)).toBeNull();
    screen.getByText(/already on this Mac/);
  } finally {
    vi.useRealTimers();
  }
});

test("a container build under way is still shown when its line opens again", async () => {
  vi.useFakeTimers();
  try {
    const { line, end } = await building();
    line.unmount();
    render(<ContainerLine agent="claude" pollMs={1000} />);
    await flush();
    screen.getByText("Building the container…");
    await end();
    screen.getByText(/already on this Mac/);
  } finally {
    vi.useRealTimers();
  }
});

test("the Coding agent chip keeps its caret beside the label, whatever other sheets style", async () => { // bug 7
  const style = document.createElement("style");
  style.textContent = boardCss; // it stacks its fields in a column
  document.head.append(style);
  render(<AgentKindPicker look="field" value="claude" installed={{ claude: true }} onChange={() => {}} onInstall={() => {}} />);
  const btn = screen.getByRole("button", { name: /Agent: Claude Code/ });
  expect(getComputedStyle(btn).flexDirection).not.toBe("column");
  style.remove();
});
