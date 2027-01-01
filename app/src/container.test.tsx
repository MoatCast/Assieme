import { act, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);
vi.mock("./Terminal", () => ({ default: () => <div /> }));

import { ContainerLine, GET_DOCKER } from "./container";
import { flush } from "./test/helpers";

beforeEach(() => vi.clearAllMocks());

test("with no Docker the line says what the container needs and offers to install it", async () => {
  b.containerStatus.mockResolvedValue({ tool: null, running: false, image_ready: false });
  render(<ContainerLine agent="claude" pollMs={1e9} />);
  await flush();
  screen.getByText("Needs Docker Desktop, about 1.5 GB.");
  fireEvent.click(screen.getByRole("button", { name: "Install…" }));
  expect(b.openLink).toHaveBeenCalledWith(GET_DOCKER);
});

test("Apple's container tool not running is named, with no key to open it; several agents are 'they'", async () => {
  b.containerStatus.mockResolvedValue({ tool: "container", running: false, image_ready: false });
  const { unmount } = render(<ContainerLine agent="claude" pollMs={1e9} />);
  await flush();
  screen.getByText("Apple’s container tool isn’t running.");
  expect(screen.queryByRole("button")).toBeNull();
  unmount();
  b.containerStatus.mockResolvedValue({ tool: "docker", running: true, image_ready: true });
  render(<ContainerLine agent="claude" many pollMs={1e9} />);
  await flush();
  screen.getByText("On: they can read only their copies.");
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
    screen.getByText("On: it can read only its copy.");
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
    screen.getByText("On: it can read only its copy.");
  } finally {
    vi.useRealTimers();
  }
});
