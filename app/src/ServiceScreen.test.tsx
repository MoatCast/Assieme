import { act, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import ServiceScreen from "./ServiceScreen";
import { button, flush } from "./test/helpers";


beforeEach(() => {
  vi.useFakeTimers();
  Object.values(b).forEach((f) => f.mockReset());
  b.serviceDetails.mockResolvedValue({ state: "setting_up", reason: null, steps: ["Copied the runtime"], log: "line one" });
});

test("getting ready says it takes a few seconds, then after the limit that it is taking longer", async () => {
  render(<ServiceScreen phase="starting" longMs={20000} />);
  screen.getByRole("heading", { name: "Getting Assieme ready…" });
  screen.getByText(/This takes a few seconds\./);
  expect(screen.queryByText(/taking longer/)).toBeNull();
  await act(async () => { await vi.advanceTimersByTimeAsync(20000); });
  screen.getByText(/This is taking longer than expected\./);
  expect(screen.queryByText(/This takes a few seconds\./)).toBeNull();
});

test("Show details lists the service's own steps and log", async () => {
  render(<ServiceScreen phase="starting" longMs={0} />);
  await act(async () => { await vi.advanceTimersByTimeAsync(1); });
  fireEvent.click(button("Show details"));
  await flush();
  expect(screen.getByLabelText("Details").textContent).toBe("Copied the runtime\nline one");
});

test("taking longer offers Show details, Copy diagnostics and Quit Assieme", async () => {
  render(<ServiceScreen phase="starting" longMs={1000} />);
  await act(async () => { await vi.advanceTimersByTimeAsync(1000); });
  button("Show details");
  button("Copy diagnostics");
  fireEvent.click(button("Quit Assieme"));
  expect(b.quitApp).toHaveBeenCalledWith(false);
});

test("a stopped service is started by the screen itself, which looks like getting ready", async () => {
  b.serviceInstall.mockReturnValue(new Promise(() => {}));
  render(<ServiceScreen phase="stopped" />);
  await flush();
  expect(b.serviceInstall).toHaveBeenCalledTimes(1);
  screen.getByRole("heading", { name: "Getting Assieme ready…" });
  expect(screen.queryByText("Assieme’s background service isn’t running")).toBeNull();
});

test("a failed start says so with Try again, Quit Assieme, Show details, Copy diagnostics and Report this problem", async () => {
  b.serviceInstall.mockRejectedValue(new Error("launchctl said no"));
  render(<ServiceScreen phase="stopped" />);
  await flush();
  expect(b.serviceInstall).toHaveBeenCalledTimes(1);
  screen.getByRole("heading", { name: "Assieme couldn’t start its background service" });
  screen.getByText("Assieme needs this service before it can start a team.");
  expect(screen.queryByText(/Likely cause/)).toBeNull();
  button("Show details");
  button("Copy diagnostics");
  expect(button("Try again")).toBeEnabled();
  fireEvent.click(button("Quit Assieme"));
  expect(b.quitApp).toHaveBeenCalledWith(false);
  fireEvent.click(button("Report this problem…"));
  expect(b.openLink).toHaveBeenCalledWith("https://github.com/MoatCast/assieme/issues/new/choose");
});

test("with Login Items turned off the failed screen says where to turn it on", async () => {
  b.serviceInstall.mockRejectedValue(new Error("x"));
  b.serviceDetails.mockResolvedValue({ state: "failed", reason: null, steps: [], log: "", cause: "login_items_off" });
  render(<ServiceScreen phase="stopped" />);
  await flush();
  screen.getByText("macOS turned off Assieme in Login Items, and Assieme needs this service before it can start a team. Turn it on there and Assieme continues by itself.");
  expect(screen.queryByRole("button", { name: "Try again" })).toBeNull();
  expect(button("Open Login Items")).toHaveClass("ui-key-primary");
});

const tick = (ms: number) => act(async () => { await vi.advanceTimersByTimeAsync(ms); });

test("once Login Items is on again, Assieme goes on by itself, once", async () => {
  b.serviceInstall.mockRejectedValue(new Error("x"));
  b.serviceDetails.mockResolvedValue({ state: "failed", reason: null, steps: [], log: "", cause: "login_items_off" });
  render(<ServiceScreen phase="stopped" />);
  await flush();
  fireEvent.click(button("Open Login Items"));
  expect(b.loginItemsOpen).toHaveBeenCalledOnce();
  await tick(3000);
  expect(b.serviceInstall).toHaveBeenCalledTimes(1); // still off
  b.serviceDetails.mockResolvedValue({ state: "failed", reason: null, steps: [], log: "", cause: null });
  await tick(3000); await tick(3000);
  expect(b.serviceInstall).toHaveBeenCalledTimes(2); // the first try and one more
  expect(button("Try again")).toHaveClass("ui-key-primary"); // it failed for another reason: the person decides
  expect(button("Quit Assieme").compareDocumentPosition(button("Try again"))).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
});

test("Try again starts the service once more and returns to getting ready", async () => {
  b.serviceInstall.mockRejectedValueOnce(new Error("x")).mockReturnValue(new Promise(() => {}));
  render(<ServiceScreen phase="stopped" />);
  await flush();
  fireEvent.click(button("Try again"));
  await flush();
  expect(b.serviceInstall).toHaveBeenCalledTimes(2);
  screen.getByRole("heading", { name: "Getting Assieme ready…" });
});

test("Copy diagnostics puts the service's report on the clipboard and says so", async () => {
  b.serviceInstall.mockRejectedValue(new Error("x"));
  b.diagnostics.mockResolvedValue("Assieme 0.1.0\nservice: failed");
  const write = vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(navigator, "clipboard", { value: { writeText: write }, configurable: true });
  render(<ServiceScreen phase="stopped" />);
  await flush();
  fireEvent.click(button("Copy diagnostics"));
  await flush();
  expect(write).toHaveBeenCalledWith("Assieme 0.1.0\nservice: failed");
  screen.getByText("Copied");
});
