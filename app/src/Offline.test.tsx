import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import Offline from "./Offline";

beforeEach(() => {
  vi.useFakeTimers();
  b.serviceInstall.mockReset();
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

test("a short drop only says Reconnecting", async () => {
  render(<Offline afterMs={15000} />);
  expect(screen.getByText("Reconnecting…")).toBeInTheDocument();
  await act(async () => { vi.advanceTimersByTime(14000); });
  expect(screen.queryByRole("button", { name: "Start the background service" })).toBeNull();
});

test("after a while it says what's wrong and offers to start the service", async () => {
  b.serviceInstall.mockResolvedValue(undefined);
  render(<Offline afterMs={15000} />);
  await act(async () => { vi.advanceTimersByTime(15000); });
  expect(screen.getByText("Assieme’s service isn’t running. Start it to continue. Any agents you have running keep going.")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Start the background service" }));
  await act(async () => {});
  expect(b.serviceInstall).toHaveBeenCalledTimes(1);
});

test("a failed start shows why and can be tried again", async () => {
  b.serviceInstall.mockRejectedValue(new Error("launchctl said no"));
  render(<Offline afterMs={0} />);
  fireEvent.click(screen.getByRole("button", { name: "Start the background service" }));
  await act(async () => {});
  expect(screen.getByText(/launchctl said no/)).toBeInTheDocument();
  expect((screen.getByRole("button", { name: "Start the background service" }) as HTMLButtonElement)).toBeEnabled();
});

test("with a team it keeps the longer line about nothing watching", async () => {
  render(<Offline afterMs={0} team />);
  expect(screen.getByText("Assieme’s background service isn’t answering. Your agents keep running, but no fixes or notifications reach you until it does.")).toBeInTheDocument();
});
