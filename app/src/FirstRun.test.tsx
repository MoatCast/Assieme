import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { Snapshot } from "./bridge";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);
vi.mock("./ServiceScreen", () => ({ default: ({ phase }: { phase: string }) => <div>{`service ${phase}`}</div> }));
vi.mock("./ReadyCheck", () => ({
  default: ({ onContinue, onBack, onCancel }: { onContinue: () => void; onBack: () => void; onCancel?: () => void }) => (
    <div><h1>ready check</h1><button type="button" onClick={onBack}>back</button><button type="button" onClick={onCancel}>cancel</button>
      <button type="button" onClick={onContinue}>continue</button></div>
  ),
}));
vi.mock("./NewTeam", () => ({
  default: ({ clis, draft, onBack, onClose, onStarted }: { clis: { codex: boolean } | null; draft?: { task: string } | null; onBack?: () => void; onClose: () => void; onStarted?: (t: string) => void }) => (
    <div>
      <h2>New team screen</h2>
      {draft && <span>{`draft: ${draft.task}`}</span>}
      <span>{clis?.codex ? "codex on" : "codex off"}</span>
      <button type="button" onClick={onBack}>back to ready check</button>
      <button type="button" onClick={onClose}>cancel new team</button>
      <button type="button" onClick={() => { onStarted?.("delta"); onClose(); }}>start the team</button>
    </div>
  ),
}));
vi.mock("./BringOver", () => ({
  default: ({ onImported }: { onImported: (d: { id: string; task: string }) => void }) => (
    <button type="button" onClick={() => onImported({ id: "d1", task: "Add a cart" })}>pick a herdr team</button>
  ),
}));

import FirstRun from "./FirstRun";
import { button, flush } from "./test/helpers";

const SNAP: Snapshot = {
  at: "2026-11-07T12:00:00Z", clis: { claude: true, codex: false }, agents: [], alerts: [], queue: [], stalls: [], teams: [], starting: [],
} as unknown as Snapshot;


beforeEach(() => {
  vi.useFakeTimers();
  b.snapshot.mockReset();
  b.serviceInstalling.mockReset();
  b.serviceInstalling.mockResolvedValue(false);
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

test("before the first answer it draws only the ground, claiming nothing", async () => {
  b.snapshot.mockReturnValue(new Promise(() => {}));
  const { container } = render(<FirstRun pollMs={5000} />);
  await flush();
  expect(container.querySelector(".setup")?.getAttribute("aria-busy")).toBe("true");
  expect(screen.queryByText("Continue")).toBeNull();
});

test("a service that is being installed shows the Getting ready screen, with no offer to start it", async () => {
  b.snapshot.mockRejectedValue(new Error("no socket"));
  b.serviceInstalling.mockResolvedValue(true);
  render(<FirstRun pollMs={5000} />);
  await flush();
  screen.getByText("service starting");
});

test("a service that doesn't answer shows the stopped screen after one quiet retry", async () => {
  b.snapshot.mockRejectedValue(new Error("no socket"));
  render(<FirstRun pollMs={5000} />);
  await flush();
  expect(screen.queryByText("service stopped")).toBeNull();
  await act(async () => { await vi.advanceTimersByTimeAsync(1000); });
  screen.getByText("service stopped");
});

test("one snapshot call at a time", async () => {
  b.snapshot.mockReturnValue(new Promise(() => {}));
  render(<FirstRun pollMs={1000} />);
  await flush();
  await act(async () => { await vi.advanceTimersByTimeAsync(10000); });
  expect(b.snapshot).toHaveBeenCalledTimes(1);
});

test("a team just started is asked for at once, not at the next poll", async () => {
  b.snapshot.mockResolvedValue(SNAP);
  const { rerender } = render(<FirstRun pollMs={5000} shown={false} justStarted={null} />);
  await flush();
  expect(b.snapshot).toHaveBeenCalledTimes(1);
  rerender(<FirstRun pollMs={5000} shown={false} justStarted="delta" />);
  await flush();
  expect(b.snapshot).toHaveBeenCalledTimes(2);
  rerender(<FirstRun pollMs={5000} shown={false} justStarted={null} />); // the shell shows it: no third call
  await flush();
  expect(b.snapshot).toHaveBeenCalledTimes(2);
});

test("the first team, started from setup, is named to the shell, which has it asked for at once", async () => {
  b.snapshot.mockResolvedValue(SNAP);
  const open = vi.fn();
  render(<FirstRun pollMs={5000} onOpenTeam={open} />);
  await flush();
  fireEvent.click(button("Moving from another tool?"));
  fireEvent.click(button("pick a herdr team"));
  fireEvent.click(screen.getByText("start the team"));
  expect(open).toHaveBeenCalledWith("delta");
});

test("the service coming back replaces the stopped screen with Welcome", async () => {
  b.snapshot.mockRejectedValue(new Error("no socket"));
  render(<FirstRun pollMs={1000} />);
  await act(async () => { await vi.advanceTimersByTimeAsync(2500); });
  screen.getByText("service stopped");
  b.snapshot.mockResolvedValue(SNAP);
  await act(async () => { await vi.advanceTimersByTimeAsync(1500); });
  screen.getByRole("heading", { name: /Run a team of coding agents/ });
});

test("Welcome, Ready check, then New team: Back goes one page back", async () => {
  b.snapshot.mockResolvedValue(SNAP);
  render(<FirstRun pollMs={5000} />);
  await flush();
  screen.getByText("1 of 4 · Welcome");
  screen.getByText("Setup takes four short pages: this one, what’s on this Mac, the task and the team.");
  fireEvent.click(button("Continue"));
  screen.getByText("ready check");
  fireEvent.click(button("back"));
  screen.getByRole("heading", { name: /Run a team of coding agents/ });
  fireEvent.click(button("Continue"));
  fireEvent.click(button("continue"));
  screen.getByText("New team screen");
  screen.getByText("codex off");
  fireEvent.click(button("back to ready check"));
  screen.getByText("ready check");
});

test("Back from Task returns to Ready check; starting the team opens the window and does not leave", async () => {
  b.snapshot.mockResolvedValue(SNAP);
  const open = vi.fn();
  const leave = vi.fn();
  render(<FirstRun pollMs={5000} onOpenTeam={open} onLeave={leave} />);
  await flush();
  fireEvent.click(button("Continue"));
  fireEvent.click(button("continue"));
  fireEvent.click(button("back to ready check"));
  screen.getByText("ready check");
  expect(leave).not.toHaveBeenCalled();
  fireEvent.click(button("continue"));
  fireEvent.click(button("start the team"));
  expect(open).toHaveBeenCalledTimes(1);
  expect(leave).not.toHaveBeenCalled();
});

test("Cancel on Task or Team and start lands on the empty main window, without saying setup is done", async () => {
  b.snapshot.mockResolvedValue(SNAP);
  const open = vi.fn();
  const leave = vi.fn();
  render(<FirstRun pollMs={5000} onOpenTeam={open} onLeave={leave} />);
  await flush();
  fireEvent.click(button("Continue"));
  fireEvent.click(button("continue"));
  fireEvent.click(button("cancel new team"));
  expect(leave).toHaveBeenCalledTimes(1);
  expect(open).not.toHaveBeenCalled();
});

test("Cancel on Welcome has no key, and Cancel on Ready check leaves setup the same way", async () => {
  b.snapshot.mockResolvedValue(SNAP);
  const open = vi.fn();
  const leave = vi.fn();
  render(<FirstRun pollMs={5000} onOpenTeam={open} onLeave={leave} />);
  await flush();
  expect(screen.queryByRole("button", { name: "Cancel" })).toBeNull();
  fireEvent.click(button("Continue"));
  fireEvent.click(button("cancel"));
  expect(leave).toHaveBeenCalledTimes(1);
  expect(open).not.toHaveBeenCalled();
});

test("a service that stops mid-setup shows the stopped screen over the pages, which keep their place", async () => {
  b.snapshot.mockResolvedValue(SNAP);
  render(<FirstRun pollMs={1000} />);
  await flush();
  fireEvent.click(button("Continue"));
  b.snapshot.mockRejectedValue(new Error("no socket"));
  await act(async () => { await vi.advanceTimersByTimeAsync(3500); });
  screen.getByText("service stopped");
  b.snapshot.mockResolvedValue(SNAP);
  await act(async () => { await vi.advanceTimersByTimeAsync(1500); });
  expect(screen.queryByText("service stopped")).toBeNull();
  screen.getByText("ready check");
});

test("the pages stay mounted while another tab shows, and Show first run starts again at Welcome", async () => {
  b.snapshot.mockResolvedValue(SNAP);
  const { rerender, container } = render(<FirstRun pollMs={5000} shown />);
  await flush();
  fireEvent.click(button("Continue"));
  fireEvent.click(button("continue"));
  screen.getByText("New team screen");
  rerender(<FirstRun pollMs={5000} shown={false} />);
  expect(container.querySelector(".setup-keep")!.hasAttribute("hidden")).toBe(true);
  screen.getByText("New team screen"); // still mounted, answers kept
  rerender(<FirstRun pollMs={5000} shown />);
  expect(screen.queryByText("New team screen")).toBeNull();
  screen.getByRole("heading", { name: /Run a team of coding agents/ });
});

test("Moving from another tool opens the import, then New team from the pick", async () => {
  b.snapshot.mockResolvedValue(SNAP);
  render(<FirstRun pollMs={5000} />);
  await flush();
  fireEvent.click(button("Moving from another tool?"));
  fireEvent.click(button("pick a herdr team"));
  screen.getByText("draft: Add a cart");
});

test("it hands the shell each snapshot, and tells it while the setup pages cover the window", async () => {
  b.snapshot.mockResolvedValue(SNAP);
  const onSnapshot = vi.fn();
  const covering = vi.fn();
  const { rerender } = render(<FirstRun pollMs={5000} onSnapshot={onSnapshot} onCovering={covering} />);
  await flush();
  expect(onSnapshot).toHaveBeenCalledWith(SNAP);
  expect(covering).toHaveBeenLastCalledWith(true);
  rerender(<FirstRun pollMs={5000} onSnapshot={onSnapshot} onCovering={covering} shown={false} />);
  expect(covering).toHaveBeenLastCalledWith(false);
});
