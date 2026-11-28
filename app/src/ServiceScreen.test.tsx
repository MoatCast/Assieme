import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

const b = vi.hoisted(() => ({ serviceInstall: vi.fn(), serviceDetails: vi.fn(), diagnostics: vi.fn() }));
vi.mock("./bridge", () => b);

import ServiceScreen from "./ServiceScreen";

const flush = () => act(async () => {});
const button = (name: string) => screen.getByRole("button", { name }) as HTMLButtonElement;

beforeEach(() => {
  vi.useFakeTimers();
  Object.values(b).forEach((f) => f.mockReset());
  b.serviceDetails.mockResolvedValue({ state: "setting_up", reason: null, steps: ["Copied the runtime"], log: "line one" });
});
afterEach(() => { cleanup(); vi.useRealTimers(); });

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
  fireEvent.click(button("Show details ›"));
  await flush();
  expect(screen.getByLabelText("Details").textContent).toBe("Copied the runtime\nline one");
});

test("stopped offers one key; a failed start says so with Try again, Show details and Copy diagnostics", async () => {
  b.serviceInstall.mockRejectedValue(new Error("launchctl said no"));
  render(<ServiceScreen phase="stopped" />);
  screen.getByRole("heading", { name: "Assieme’s background service isn’t running" });
  screen.getByText("It stopped when the Mac restarted. Start the background service to continue.");
  fireEvent.click(button("Start the background service"));
  await flush();
  expect(b.serviceInstall).toHaveBeenCalledTimes(1);
  screen.getByRole("heading", { name: "Assieme couldn’t start its background service" });
  screen.getByText("Assieme needs this service before it can start a team.");
  button("Show details ›");
  button("Copy diagnostics");
  expect(button("Try again").disabled).toBe(false);
});

test("a start in progress disables the key", async () => {
  b.serviceInstall.mockReturnValue(new Promise(() => {}));
  render(<ServiceScreen phase="stopped" />);
  fireEvent.click(button("Start the background service"));
  await flush();
  expect(button("Starting…").disabled).toBe(true);
});

test("Copy diagnostics puts the service's report on the clipboard and says so", async () => {
  b.serviceInstall.mockRejectedValue(new Error("x"));
  b.diagnostics.mockResolvedValue("Assieme 0.1.0\nservice: failed");
  const write = vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(navigator, "clipboard", { value: { writeText: write }, configurable: true });
  render(<ServiceScreen phase="stopped" />);
  fireEvent.click(button("Start the background service"));
  await flush();
  fireEvent.click(button("Copy diagnostics"));
  await flush();
  expect(write).toHaveBeenCalledWith("Assieme 0.1.0\nservice: failed");
  screen.getByText("Copied");
});
