import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { flush } from "./test/helpers";

const r = vi.hoisted(() => ({ remoteConnect: vi.fn(), remoteTerminal: vi.fn(), remoteSetup: vi.fn(), remoteJob: vi.fn() }));
vi.mock("./remote", async (orig) => ({ ...(await orig<typeof import("./remote")>()), ...r }));

import Unreachable, { awayTitle } from "./Unreachable";

beforeEach(() => vi.clearAllMocks());

// The Connect a machine sheet's own tests live in ConnectMachine.test.tsx.
test("the team view while its machine is away: reconnecting, or a login in Terminal", async () => {
  const line = { name: "gpu-box", target: "gpu-box", state: "unreachable" as const, since_ms: Date.UTC(2026, 10, 13, 14, 2) };
  expect(awayTitle(line).title).toBe("Can’t reach gpu-box");
  expect(awayTitle(line).subtitle).toMatch(/^Since \d\d:\d\d\. Assieme keeps trying and reconnects as soon as gpu-box is back\. You can answer and make changes when it is back\.$/);
  const retried = vi.fn();
  r.remoteConnect.mockResolvedValue(line);
  render(<Unreachable line={line} onRetried={retried} />);
  screen.getByText("Reconnecting to gpu-box…");
  fireEvent.click(screen.getByRole("button", { name: "Try now" }));
  await flush();
  expect(r.remoteConnect).toHaveBeenCalledWith("gpu-box");
  expect(retried).toHaveBeenCalled();
  cleanup();
  r.remoteTerminal.mockResolvedValue({ ok: true });
  render(<Unreachable line={{ ...line, state: "needs_login" }} onRetried={retried} />);
  screen.getByText("gpu-box wants you to log in again");
  fireEvent.click(screen.getByRole("button", { name: "Open Terminal" }));
  await flush();
  expect(r.remoteTerminal).toHaveBeenCalledWith({ machine: "gpu-box" });
});

test("a machine whose Assieme is too old offers the update, not another try", async () => {
  const line = { name: "gpu-box", target: "dev@gpu-box", state: "needs_update" as const, since_ms: 1 };
  const job = (over = {}) => ({ job: { target: "dev@gpu-box", machine: null, done: false, error: null, steps: [], ...over } });
  const retried = vi.fn();
  r.remoteSetup.mockResolvedValue(job());
  r.remoteJob.mockResolvedValueOnce(job({ done: true, error: "gpu-box has no disk space left." })).mockResolvedValue(job({ done: true }));
  render(<Unreachable line={line} onRetried={retried} />);
  screen.getByText("Assieme on gpu-box is older than this one");
  expect(screen.queryByText(/Reconnecting|keeps trying/)).toBeNull();
  expect(screen.queryByRole("button", { name: "Try now" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Update it" }));
  await flush();
  expect(r.remoteSetup).toHaveBeenCalledWith("dev@gpu-box");
  expect(r.remoteConnect).not.toHaveBeenCalled();
  screen.getByText("gpu-box has no disk space left.");
  fireEvent.click(screen.getByRole("button", { name: "Update it" }));
  await flush();
  expect(screen.queryByText("gpu-box has no disk space left.")).toBeNull();
  expect(retried).toHaveBeenCalled();
});

test("while a machine updates, its key can't be pressed again, also as its line goes down and up", async () => {
  const line = { name: "gpu-box", target: "gpu-box", state: "needs_update" as const, since_ms: 1 };
  const running = { job: { target: "gpu-box", machine: null, done: false, error: null, steps: [] } };
  r.remoteSetup.mockResolvedValue(running);
  r.remoteJob.mockResolvedValue(running);
  const { rerender } = render(<Unreachable line={line} onRetried={vi.fn()} />);
  fireEvent.click(screen.getByRole("button", { name: "Update it" }));
  await flush();
  expect(screen.getByRole("button", { name: "Updating…" })).toBeDisabled();
  rerender(<Unreachable line={{ ...line, state: "connecting" }} onRetried={vi.fn()} />);
  expect(screen.getByRole("button", { name: "Updating…" })).toBeDisabled();
});
