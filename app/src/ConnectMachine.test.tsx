import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";

const r = vi.hoisted(() => ({
  remoteHosts: vi.fn(), remoteTest: vi.fn(), remoteSetup: vi.fn(), remoteJob: vi.fn(), remoteTerminal: vi.fn(),
  remoteTrustHost: vi.fn(), remoteForget: vi.fn(), remoteInstallProgress: vi.fn(), remoteInstallStop: vi.fn(),
}));
vi.mock("./remote", async (orig) => ({ ...(await orig<typeof import("./remote")>()), ...r }));
// remote.test with the host key (B4) is in the bridge: the sheet tests through it
vi.mock("./bridge", async (orig) => ({ ...(await orig<typeof import("./bridge")>()), remoteTestKey: r.remoteTest,
  remoteTrustHost: r.remoteTrustHost, remoteInstallProgress: r.remoteInstallProgress, remoteInstallStop: r.remoteInstallStop }));
vi.mock("./InstallSheet", () => ({ default: () => <div role="dialog" aria-label="Install" /> }));

import ConnectMachine from "./ConnectMachine";
import { flush } from "./test/helpers";

const READY = { name: "gpu-box", target: "gpu-box", state: "connected" as const, ready: true, outdated: false,
  agents: { claude: { installed: true, signed_in: true }, codex: { installed: false, signed_in: false } } };
/** A line whose own text is exactly `text`, across its code and text parts. */
const has = (text: string) => (_: string, el: Element | null) => el?.textContent === text && !el.querySelector("p, div");

beforeEach(() => {
  vi.clearAllMocks();
  r.remoteInstallProgress.mockResolvedValue({ done: 2, total: 5, eta_s: null });
  r.remoteHosts.mockResolvedValue({ ssh: [{ target: "gpu-box", address: "dev@10.0.4.12", from: "ssh" }, { target: "devbox", address: "dev:2222", from: "ssh" }], tailscale: [],
    machines: [{ name: "devbox", target: "devbox", state: "connected", set_up: true }] });
});

test("pick a host, test, Assieme installs itself there with progress, then start a team there", async () => {
  const onUse = vi.fn();
  render(<ConnectMachine onClose={() => {}} onUse={onUse} pollMs={1} />);
  await flush();
  screen.getByText("2 found");
  screen.getByText("Already connected"); // devbox is set up already, and reached: no radio
  expect(screen.queryByRole("radio", { name: /devbox/ })).toBeNull();
  expect(screen.queryByText("Dev container or Codespace")).toBeNull(); // step 24, after the MVP
  expect((screen.getByRole("button", { name: "Install and connect" }) as HTMLButtonElement)).toBeDisabled();
  fireEvent.click(screen.getByRole("radio", { name: /gpu-box/ }));
  const steps = (state: string) => (["runtime", "assieme", "brain"] as const).map((id, i) => ({ id, state: i === 0 ? "done" : i === 1 ? state : "waiting" }));
  const job = (done: boolean) => ({ job: { target: "gpu-box", machine: "gpu-box", done, error: null, steps: steps(done ? "done" : "doing") } });
  r.remoteSetup.mockResolvedValue(job(false));
  r.remoteJob.mockResolvedValue(job(false)); // every poll (pollMs 1) answers "still installing" until the test says otherwise, however many fit before the asserts
  r.remoteTest.mockResolvedValueOnce({ result: "not_set_up", target: "gpu-box" });
  fireEvent.click(screen.getByRole("button", { name: "Install and connect" }));
  await flush();
  expect(r.remoteTest).toHaveBeenCalledWith("gpu-box");
  expect(r.remoteSetup).toHaveBeenCalledWith("gpu-box"); // the footer's "Next": it installs without another click
  await flush();
  screen.getByRole("dialog", { name: "Connecting gpu-box" });
  screen.getByText(has("Connected over SSH; the host key matches"));
  await screen.findByText(has("Installing Assieme’s background service · 40%")); // read on the first poll
  screen.getByText(has("Check for Claude Code and Codex"));
  screen.getByText(has("It goes into ~/.local/bin on gpu-box and needs no administrator password. You can close this; the install keeps going. To see the result, open Connect a machine… again and look under Connected machines."));
  screen.getByRole("button", { name: "Stop and remove the install" });
  r.remoteJob.mockResolvedValue(job(true));
  r.remoteTest.mockResolvedValue({ ...READY, result: "ready" });
  await screen.findByRole("dialog", { name: "gpu-box is connected" });
  screen.getByText("It now appears with your other machines.");
  expect(screen.getByRole("button", { name: "Start a team there" })).toHaveFocus(); // the ivory key
  fireEvent.click(screen.getByRole("button", { name: "Start a team there" }));
  expect(onUse).toHaveBeenCalledWith("gpu-box");
});

test("a host typed by hand with its port is one ssh target; an unreachable one goes back to the form", async () => {
  render(<ConnectMachine onClose={() => {}} onUse={() => {}} />);
  await flush();
  expect(screen.getByLabelText("Host")).toBeDisabled();
  fireEvent.click(screen.getByRole("radio", { name: "Enter a host by hand" }));
  fireEvent.change(screen.getByLabelText("Host"), { target: { value: "dev@10.0.4.12" } });
  fireEvent.change(screen.getByLabelText("Port"), { target: { value: "2222" } });
  r.remoteTest.mockResolvedValue({ result: "unreachable", target: "dev@10.0.4.12:2222", why: "ssh: connect to host 10.0.4.12 port 2222: Operation timed out" });
  fireEvent.click(screen.getByRole("button", { name: "Install and connect" }));
  await flush();
  expect(r.remoteTest).toHaveBeenCalledWith("dev@10.0.4.12:2222");
  screen.getByRole("dialog", { name: "10.0.4.12 couldn’t be reached" }); // an IP address stays whole, as the core names it
  screen.getByText(has("There was no answer from 10.0.4.12. Check the address, then try again."));
  screen.getByRole("button", { name: "Close" });
  fireEvent.click(screen.getByRole("button", { name: "Check the address" }));
  expect((screen.getByLabelText("Host") as HTMLInputElement).value).toBe("dev@10.0.4.12");
});

test("a refused key or a new host key is the person's, in Terminal; a changed key can't be tried past", async () => {
  render(<ConnectMachine onClose={() => {}} onUse={() => {}} />);
  await flush();
  fireEvent.click(screen.getByRole("radio", { name: /gpu-box/ }));
  r.remoteTest.mockResolvedValueOnce({ result: "needs_login", target: "gpu-box", why: "Permission denied (publickey)." });
  fireEvent.click(screen.getByRole("button", { name: "Install and connect" }));
  await flush();
  screen.getByRole("dialog", { name: "gpu-box refused your SSH key" });
  screen.getByText("SSH answered: Permission denied (publickey).");
  expect(screen.getByRole("button", { name: "Try again" })).toHaveFocus();
  r.remoteTest.mockResolvedValueOnce({ result: "needs_login", target: "gpu-box" }); // no key named: a password or a code
  fireEvent.click(screen.getByRole("button", { name: "Try again" }));
  await flush();
  screen.getByRole("dialog", { name: "gpu-box asks for a password" });
  screen.getByText(/^Assieme logs in with your SSH keys and agent, and never types a password\./);
  r.remoteTerminal.mockResolvedValue({ ok: true });
  fireEvent.click(screen.getByRole("button", { name: "Show the SSH output" }));
  expect(r.remoteTerminal).toHaveBeenCalledWith({ target: "gpu-box" });
  r.remoteTest.mockResolvedValueOnce({ result: "new_host_key", target: "gpu-box" });
  fireEvent.click(screen.getByRole("button", { name: "Try again" }));
  await flush();
  screen.getByRole("dialog", { name: "This Mac hasn’t connected to gpu-box before" }); // an older service names no key: Terminal, as before
  screen.getByText(/never accepts a host key for you/);
  const key = { type: "ED25519", fingerprint: "SHA256:q4Xv9Lr2", address: "10.0.4.12" };
  r.remoteTest.mockResolvedValueOnce({ result: "new_host_key", target: "gpu-box", key });
  fireEvent.click(screen.getByRole("button", { name: "Try again" }));
  await flush();
  screen.getByRole("dialog", { name: "Trust gpu-box?" });
  screen.getByText(has("This is the first connection to gpu-box (10.0.4.12). Check that its host key matches the one the machine shows:"));
  screen.getByText("ED25519 key fingerprint");
  screen.getByText("SHA256:q4Xv9Lr2");
  screen.getByText(has("On gpu-box, ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub shows it. Assieme saves it in ~/.ssh/known_hosts and does not ask again."));
  r.remoteTrustHost.mockResolvedValue({ ok: true });
  r.remoteTest.mockResolvedValueOnce({ result: "host_key_changed", target: "gpu-box" });
  fireEvent.click(screen.getByRole("button", { name: "Trust and connect" }));
  await flush();
  expect(r.remoteTrustHost).toHaveBeenCalledWith("gpu-box", "SHA256:q4Xv9Lr2");
  screen.getByRole("dialog", { name: "gpu-box’s host key changed" });
  screen.getByText(/Assieme did not connect and sent no data\.$/);
  screen.getByText("ssh-keygen -R gpu-box");
  expect(screen.getAllByRole("button").map((x) => x.textContent).filter(Boolean)).toEqual(["Copy command", "Close"]); // no way past it
});

test("no coding agent there: Set up a coding agent opens the install sheet", async () => {
  render(<ConnectMachine onClose={() => {}} onUse={() => {}} />);
  await flush();
  fireEvent.click(screen.getByRole("radio", { name: /gpu-box/ }));
  r.remoteTest.mockResolvedValueOnce({ ...READY, result: "ready",
    agents: { claude: { installed: false, signed_in: false }, codex: { installed: false, signed_in: false } } });
  fireEvent.click(screen.getByRole("button", { name: "Install and connect" }));
  await flush();
  screen.getByRole("dialog", { name: "No coding agent on gpu-box" });
  screen.getByText("Assieme is installed there. A team needs Claude Code or Codex on the same machine.");
  fireEvent.click(screen.getByRole("button", { name: "Set up a coding agent" }));
  await flush();
  screen.getByRole("dialog", { name: "Install" });
});

test("a set-up that fails says why in words, with Try again", async () => {
  r.remoteSetup.mockResolvedValue({ job: { target: "gpu-box", machine: "gpu-box", done: true,
    error: "Couldn't install Assieme on gpu-box: this machine needs curl to install uv",
    steps: [{ id: "runtime", state: "done" }, { id: "assieme", state: "failed" }, { id: "brain", state: "waiting" }] } });
  r.remoteTest.mockResolvedValueOnce({ result: "not_set_up", target: "gpu-box" });
  render(<ConnectMachine onClose={() => {}} onUse={() => {}} />);
  await flush();
  fireEvent.click(screen.getByRole("radio", { name: /gpu-box/ }));
  fireEvent.click(screen.getByRole("button", { name: "Install and connect" }));
  await flush();
  await flush();
  screen.getByRole("dialog", { name: "Couldn’t install Assieme on gpu-box" });
  screen.getByRole("button", { name: "Close" });
  screen.getByText("this machine needs curl to install uv");
  fireEvent.click(screen.getByRole("button", { name: "Try again" }));
  expect(r.remoteSetup).toHaveBeenCalledTimes(2);
});

test("a changed key's command names the host as known_hosts does, quoted when it has a port", async () => {
  render(<ConnectMachine onClose={() => {}} onUse={() => {}} />);
  await flush();
  fireEvent.click(screen.getByRole("radio", { name: /gpu-box/ }));
  r.remoteTest.mockResolvedValueOnce({ result: "host_key_changed", target: "gpu-box", known_as: "[10.0.4.12]:2222" });
  fireEvent.click(screen.getByRole("button", { name: "Install and connect" }));
  await flush();
  screen.getByText("ssh-keygen -R '[10.0.4.12]:2222'");
});

test("a connected machine can be removed, after a question that says what stays", async () => {
  render(<ConnectMachine onClose={() => {}} onUse={() => {}} />);
  await flush();
  fireEvent.click(screen.getByRole("button", { name: /Connected machines/ }));
  fireEvent.click(screen.getByRole("button", { name: "Remove devbox" }));
  screen.getByRole("dialog", { name: "Remove devbox?" });
  screen.getByText(/agents running there continue/);
  expect(r.remoteForget).not.toHaveBeenCalled();
  r.remoteForget.mockRejectedValueOnce(new Error("The core failed."));
  fireEvent.click(screen.getByRole("button", { name: "Remove" }));
  await flush();
  screen.getByText("The core failed."); // it is still there, and says so
  r.remoteForget.mockResolvedValue({ ok: true });
  r.remoteHosts.mockResolvedValue({ ssh: [], tailscale: [], machines: [] });
  fireEvent.click(screen.getByRole("button", { name: "Remove" }));
  await flush();
  expect(r.remoteForget).toHaveBeenLastCalledWith("devbox");
  screen.getByRole("dialog", { name: "Connect a machine" });
  expect(screen.queryByRole("button", { name: /Connected machines/ })).toBeNull();
});

test("a connected machine can be checked, which offers the update when Assieme there is older", async () => {
  render(<ConnectMachine onClose={() => {}} onUse={() => {}} />);
  await flush();
  fireEvent.click(screen.getByRole("button", { name: /Connected machines/ }));
  r.remoteTest.mockResolvedValueOnce({ ...READY, name: "devbox", target: "devbox", result: "ready", outdated: true });
  fireEvent.click(screen.getByRole("button", { name: "Check devbox" }));
  await flush();
  expect(r.remoteTest).toHaveBeenCalledWith("devbox");
  screen.getByRole("dialog", { name: "devbox is connected" });
  screen.getByText("Assieme there is older than this one.");
  screen.getByRole("button", { name: "Start a team there" }); // still possible
  r.remoteSetup.mockResolvedValue({ job: { target: "devbox", machine: "devbox", done: false, error: null, steps: [] } });
  fireEvent.click(screen.getByRole("button", { name: "Update it" }));
  await flush();
  expect(r.remoteSetup).toHaveBeenCalledWith("devbox");
});

test("the hosts are one radio group, and Escape on the remove question keeps the machine", async () => {
  const onClose = vi.fn();
  render(<ConnectMachine onClose={onClose} onUse={() => {}} />);
  await flush();
  const radios = screen.getAllByRole("radio") as HTMLInputElement[];
  expect(radios.map((x) => [x.tagName, x.name])).toEqual([["INPUT", "cm-host"], ["INPUT", "cm-host"]]);
  fireEvent.click(screen.getByRole("radio", { name: /gpu-box/ }));
  expect(screen.getByRole("radio", { name: /gpu-box/ })).toBeChecked();
  expect(screen.getByRole("button", { name: "Install and connect" })).toBeEnabled();
  fireEvent.click(screen.getByRole("button", { name: /Connected machines/ }));
  fireEvent.click(screen.getByRole("button", { name: "Remove devbox" }));
  expect(screen.getByRole("button", { name: "Keep it" })).toHaveFocus();
  fireEvent.keyDown(screen.getByRole("dialog", { name: "Remove devbox?" }), { key: "Escape" });
  screen.getByRole("dialog", { name: "Connect a machine" });
  expect(onClose).not.toHaveBeenCalled();
  expect(r.remoteForget).not.toHaveBeenCalled();
});

test.each([
  ["Permission denied (publickey,password).", "asks for a password"],
  ["Permission denied (publickey,keyboard-interactive).", "asks for a password"],
  ["Permission denied (publickey,gssapi-keyex,gssapi-with-mic).", "refused your SSH key"],
  ["Too many authentication failures", "asks for a password"],
])("SSH answering “%s” says the machine %s", async (why, says) => {
  render(<ConnectMachine onClose={() => {}} onUse={() => {}} />);
  await flush();
  fireEvent.click(screen.getByRole("radio", { name: /gpu-box/ }));
  r.remoteTest.mockResolvedValueOnce({ result: "needs_login", target: "gpu-box", why });
  fireEvent.click(screen.getByRole("button", { name: "Install and connect" }));
  await flush();
  screen.getByRole("dialog", { name: `gpu-box ${says}` });
});

test.each([
  ["ssh: connect to host 10.0.4.12 port 22: Operation timed out", "SSH’s reason: connect to host 10.0.4.12 port 22: Operation timed out."],
  ["ssh: Could not resolve hostname build-sever: nodename nor servname provided, or not known.",
    "SSH’s reason: Could not resolve hostname build-sever: nodename nor servname provided, or not known."],
  // Assieme's own words, not ssh's, and a line with no prefix: no paragraph
  ["no answer within 20 s", null],
  ["Assieme’s runtime did not answer machine.add within 30 s", null],
  ["", null],
])("a machine that can’t be reached says what SSH said (%j)", async (why, line) => {
  render(<ConnectMachine onClose={() => {}} onUse={() => {}} />);
  await flush();
  fireEvent.click(screen.getByRole("radio", { name: /gpu-box/ }));
  r.remoteTest.mockResolvedValueOnce({ result: "unreachable", target: "gpu-box", why });
  fireEvent.click(screen.getByRole("button", { name: "Install and connect" }));
  await flush();
  screen.getByRole("dialog", { name: "gpu-box couldn’t be reached" });
  expect(document.querySelector(".cm-why")?.textContent ?? null).toBe(line);
});
