import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

const r = vi.hoisted(() => ({
  remoteHosts: vi.fn(), remoteTest: vi.fn(), remoteSetup: vi.fn(), remoteJob: vi.fn(), remoteTerminal: vi.fn(),
}));
vi.mock("./remote", async (orig) => ({ ...(await orig<typeof import("./remote")>()), ...r }));
vi.mock("./InstallSheet", () => ({ default: () => <div role="dialog" aria-label="Install" /> }));

import ConnectMachine from "./ConnectMachine";

const flush = async () => { await act(async () => {}); };
const READY = { name: "gpu-box", target: "gpu-box", state: "connected" as const, ready: true, outdated: false,
  agents: { claude: { installed: true, signed_in: true }, codex: { installed: false, signed_in: false } } };
/** A line whose own text is exactly `text`, across its code and text parts. */
const has = (text: string) => (_: string, el: Element | null) => el?.textContent === text && !el.querySelector("p, div");

beforeEach(() => {
  vi.clearAllMocks();
  r.remoteHosts.mockResolvedValue({ ssh: [{ target: "gpu-box", address: "dev@10.0.4.12", from: "ssh" }, { target: "devbox", address: "dev:2222", from: "ssh" }], tailscale: [],
    machines: [{ name: "devbox", target: "devbox", state: "connected", set_up: true }] });
});
afterEach(cleanup);

test("pick a host, test, Assieme installs itself there with progress, then start a team there", async () => {
  const onUse = vi.fn();
  render(<ConnectMachine onClose={() => {}} onUse={onUse} pollMs={1} />);
  await flush();
  screen.getByText("2 found");
  screen.getByText("Already connected"); // devbox is set up already, and reached: no radio
  expect(screen.queryByRole("radio", { name: /devbox/ })).toBeNull();
  expect(screen.queryByText("Dev container or Codespace")).toBeNull(); // step 24, after the MVP
  expect((screen.getByRole("button", { name: "Test connection" }) as HTMLButtonElement).disabled).toBe(true);
  fireEvent.click(screen.getByRole("radio", { name: /gpu-box/ }));
  const steps = (state: string) => (["runtime", "assieme", "brain"] as const).map((id, i) => ({ id, state: i === 0 ? "done" : i === 1 ? state : "waiting" }));
  const job = (done: boolean) => ({ job: { target: "gpu-box", machine: "gpu-box", done, error: null, steps: steps(done ? "done" : "doing") } });
  r.remoteSetup.mockResolvedValue(job(false));
  r.remoteJob.mockResolvedValue(job(false)); // every poll (pollMs 1) answers "still installing" until the test says otherwise, however many fit before the asserts
  r.remoteTest.mockResolvedValueOnce({ result: "not_set_up", target: "gpu-box" });
  fireEvent.click(screen.getByRole("button", { name: "Test connection" }));
  await flush();
  expect(r.remoteTest).toHaveBeenCalledWith("gpu-box");
  expect(r.remoteSetup).toHaveBeenCalledWith("gpu-box"); // the footer's "Next": it installs without another click
  screen.getByText(has("Connected to gpu-box over SSH"));
  screen.getByText(has("Installing Assieme’s service on gpu-box…"));
  screen.getByText("Checking for Claude Code and Codex");
  r.remoteJob.mockResolvedValue(job(true));
  r.remoteTest.mockResolvedValue({ ...READY, result: "ready" });
  await screen.findByText(/is connected and appears in the This Mac menu\./);
  fireEvent.click(screen.getByRole("button", { name: "Start a team there" }));
  expect(onUse).toHaveBeenCalledWith("gpu-box");
});

test("a host typed by hand with its port is one ssh target; an unreachable one goes back to the form", async () => {
  render(<ConnectMachine onClose={() => {}} onUse={() => {}} />);
  await flush();
  fireEvent.change(screen.getByLabelText("Host"), { target: { value: "dev@10.0.4.12" } });
  fireEvent.change(screen.getByLabelText("Port"), { target: { value: "2222" } });
  r.remoteTest.mockResolvedValue({ result: "unreachable", target: "dev@10.0.4.12:2222", why: "ssh: connect to host 10.0.4.12 port 2222: Operation timed out" });
  fireEvent.click(screen.getByRole("button", { name: "Test connection" }));
  await flush();
  expect(r.remoteTest).toHaveBeenCalledWith("dev@10.0.4.12:2222");
  screen.getByText(has("10.0.4.12 couldn’t be reached. Check the address and try again")); // an IP address stays whole, as the core names it
  expect(screen.getByText(/Operation timed out/).className).toBe("cm-detail");
  fireEvent.click(screen.getByRole("button", { name: "Check the address and try again" }));
  expect((screen.getByLabelText("Host") as HTMLInputElement).value).toBe("dev@10.0.4.12");
});

test("a refused key or a new host key is the person's, in Terminal; a changed key can't be tried past", async () => {
  render(<ConnectMachine onClose={() => {}} onUse={() => {}} />);
  await flush();
  fireEvent.click(screen.getByRole("radio", { name: /gpu-box/ }));
  r.remoteTest.mockResolvedValueOnce({ result: "needs_login", target: "gpu-box", why: "Permission denied, publickey" });
  fireEvent.click(screen.getByRole("button", { name: "Test connection" }));
  await flush();
  screen.getByText("gpu-box refused your SSH key (Permission denied, publickey).");
  r.remoteTest.mockResolvedValueOnce({ result: "needs_login", target: "gpu-box" }); // no key named: a password or a code
  fireEvent.click(screen.getByRole("button", { name: "Try again" }));
  await flush();
  screen.getByText(/gpu-box asks for a password\. Assieme logs in with your SSH keys/);
  r.remoteTerminal.mockResolvedValue({ ok: true });
  fireEvent.click(screen.getByRole("button", { name: "Show the SSH output" }));
  expect(r.remoteTerminal).toHaveBeenCalledWith({ target: "gpu-box" });
  r.remoteTest.mockResolvedValueOnce({ result: "new_host_key", target: "gpu-box" });
  fireEvent.click(screen.getByRole("button", { name: "Try again" }));
  await flush();
  screen.getByText(/This Mac hasn’t connected to gpu-box before/);
  screen.getByText(/never accepts a host key for you/);
  r.remoteTest.mockResolvedValueOnce({ result: "host_key_changed", target: "gpu-box" });
  fireEvent.click(screen.getByRole("button", { name: "Try again" }));
  await flush();
  screen.getByText(/gpu-box isn’t the machine it was/);
  expect(screen.queryByRole("button", { name: "Try again" })).toBeNull();
  screen.getByRole("button", { name: "Show the SSH output" });
});

test("no coding agent there: Set up a coding agent opens the install sheet", async () => {
  render(<ConnectMachine onClose={() => {}} onUse={() => {}} />);
  await flush();
  fireEvent.click(screen.getByRole("radio", { name: /gpu-box/ }));
  r.remoteTest.mockResolvedValueOnce({ ...READY, result: "ready",
    agents: { claude: { installed: false, signed_in: false }, codex: { installed: false, signed_in: false } } });
  fireEvent.click(screen.getByRole("button", { name: "Test connection" }));
  await flush();
  screen.getByText(/No supported coding agent was found on/);
  fireEvent.click(screen.getByRole("button", { name: "Set up a coding agent" }));
  await flush();
  screen.getByRole("dialog", { name: "Install" });
});

test("a set-up that fails says why in words, with Try again", async () => {
  r.remoteSetup.mockResolvedValue({ job: { target: "gpu-box", machine: "gpu-box", done: true,
    error: "Couldn't install Assieme on gpu-box: this machine needs curl to install uv",
    steps: [{ id: "runtime", state: "done" }, { id: "assieme", state: "failed" }, { id: "brain", state: "waiting" }] } });
  render(<ConnectMachine onClose={() => {}} onUse={() => {}} setUp="gpu-box" />);
  await flush();
  screen.getByText("Couldn’t install Assieme on gpu-box");
  screen.getByText("this machine needs curl to install uv");
  fireEvent.click(screen.getByRole("button", { name: "Try again" }));
  expect(r.remoteSetup).toHaveBeenCalledTimes(2);
});
