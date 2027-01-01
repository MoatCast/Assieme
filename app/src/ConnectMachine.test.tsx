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
/** The ••• menu at a machine's row. */
const act = (machine: string, item: string) => {
  fireEvent.click(screen.getByRole("button", { name: `Actions for ${machine}` }));
  fireEvent.click(screen.getByRole("menuitem", { name: item }));
};
const install = () => screen.getByRole("button", { name: "Install and connect" });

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
  screen.getByText("Connected"); // the SSH config's hosts are visible at once; devbox is set up already, and reached: no radio
  expect(screen.queryByRole("radio", { name: /devbox/ })).toBeNull();
  expect(screen.queryByText("Dev container or Codespace")).toBeNull(); // step 24, after the MVP
  expect(install()).toHaveAttribute("aria-disabled", "true");
  expect(install()).toHaveAccessibleDescription("Choose a machine first");
  fireEvent.click(install());
  expect(r.remoteTest).not.toHaveBeenCalled();
  screen.getByText("gpu-box: from your SSH config");
  fireEvent.click(screen.getByRole("radio", { name: /gpu-box/ }));
  expect(install()).toHaveAccessibleDescription("Install: opens no port, then checks for Claude Code and Codex");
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
  screen.getByText("Connected, and the key matches");
  expect(await screen.findByText("Installing, 40%")).toHaveAccessibleDescription("Installing: in ~/.local/bin, no administrator password"); // read on the first poll
  screen.getByText("Check for Claude Code and Codex");
  screen.getByText("It keeps going when you close this.");
  expect(screen.getByRole("button", { name: "Close" })).toHaveAccessibleDescription("Close: open Connect a machine again to see the result");
  screen.getByRole("button", { name: "Stop and remove" });
  r.remoteJob.mockResolvedValue(job(true));
  r.remoteTest.mockResolvedValue({ ...READY, result: "ready" });
  await screen.findByRole("dialog", { name: "gpu-box is connected" });
  expect(screen.getByRole("button", { name: "Start a team there" })).toHaveFocus(); // the ivory key
  fireEvent.click(screen.getByRole("button", { name: "Start a team there" }));
  expect(onUse).toHaveBeenCalledWith("gpu-box");
});

test("a host typed by hand with its port is one ssh target; an unreachable one goes back to the form", async () => {
  render(<ConnectMachine onClose={() => {}} onUse={() => {}} />);
  await flush();
  expect(screen.queryByLabelText("Address")).toBeNull();
  fireEvent.click(screen.getByRole("radio", { name: "Another machine" }));
  expect(screen.getByLabelText("Address")).toHaveFocus();
  expect(screen.getByLabelText("Port")).toHaveAccessibleDescription("22: the SSH port");
  fireEvent.change(screen.getByLabelText("Address"), { target: { value: "dev@10.0.4.12" } });
  fireEvent.change(screen.getByLabelText("Port"), { target: { value: "2222" } });
  r.remoteTest.mockResolvedValue({ result: "unreachable", target: "dev@10.0.4.12:2222", why: "ssh: connect to host 10.0.4.12 port 2222: Operation timed out" });
  fireEvent.click(screen.getByRole("button", { name: "Install and connect" }));
  await flush();
  expect(r.remoteTest).toHaveBeenCalledWith("dev@10.0.4.12:2222");
  screen.getByRole("dialog", { name: "10.0.4.12 couldn’t be reached" }); // an IP address stays whole, as the core names it
  screen.getByText("No answer from 10.0.4.12, port 2222: the operation timed out.");
  screen.getByRole("button", { name: "Close" });
  fireEvent.click(screen.getByRole("button", { name: "Check the address" }));
  expect((screen.getByLabelText("Address") as HTMLInputElement).value).toBe("dev@10.0.4.12");
  expect(screen.getByLabelText("Address")).toHaveFocus();
});

test("a refused key or a new host key is the person's, in Terminal; a changed key can't be tried past", async () => {
  render(<ConnectMachine onClose={() => {}} onUse={() => {}} />);
  await flush();
  fireEvent.click(screen.getByRole("radio", { name: /gpu-box/ }));
  r.remoteTest.mockResolvedValueOnce({ result: "needs_login", target: "gpu-box", why: "Permission denied (publickey)." });
  fireEvent.click(screen.getByRole("button", { name: "Install and connect" }));
  await flush();
  screen.getByRole("dialog", { name: "gpu-box refused your SSH key" });
  screen.getByText("Permission denied (publickey).");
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
  screen.getByText("Check that 10.0.4.12 shows this same ED25519 key:");
  screen.getByText("SHA256:q4Xv9Lr2");
  screen.getByText("To see it there, run:");
  screen.getByText("ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub");
  expect(screen.getByRole("button", { name: "Trust and connect" })).toHaveAccessibleDescription("Trust and connect: saved in ~/.ssh/known_hosts, asked once");
  r.remoteTrustHost.mockResolvedValue({ ok: true });
  r.remoteTest.mockResolvedValueOnce({ result: "host_key_changed", target: "gpu-box" });
  fireEvent.click(screen.getByRole("button", { name: "Trust and connect" }));
  await flush();
  expect(r.remoteTrustHost).toHaveBeenCalledWith("gpu-box", "SHA256:q4Xv9Lr2");
  screen.getByRole("dialog", { name: "gpu-box’s host key changed" });
  screen.getByText(/Assieme did not connect and sent no data\.$/);
  screen.getByText("ssh-keygen -R gpu-box");
  expect(screen.getAllByRole("button").map((x) => x.textContent).filter(Boolean)).toEqual(["Copy", "Close"]); // no way past it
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
  screen.getByText("A team there needs Claude Code or Codex.");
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
  act("devbox", "Remove…");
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
  expect(screen.queryByRole("button", { name: /Actions for/ })).toBeNull();
});

test("a connected machine can be checked, which offers the update when Assieme there is older", async () => {
  render(<ConnectMachine onClose={() => {}} onUse={() => {}} />);
  await flush();
  r.remoteTest.mockResolvedValueOnce({ ...READY, name: "devbox", target: "devbox", result: "ready", outdated: true });
  act("devbox", "Check the connection");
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
  expect(radios.map((x) => [x.tagName, x.name])).toEqual([["INPUT", "cm-host"], ["INPUT", "cm-host"]]); // gpu-box and another machine
  fireEvent.click(screen.getByRole("radio", { name: /gpu-box/ }));
  expect(screen.getByRole("radio", { name: /gpu-box/ })).toBeChecked();
  expect(install()).not.toHaveAttribute("aria-disabled");
  act("devbox", "Remove…");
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
  ["ssh: connect to host 10.0.4.12 port 22: Operation timed out", "No answer from 10.0.4.12, port 22: the operation timed out."],
  ["ssh: Could not resolve hostname build-sever: nodename nor servname provided, or not known.",
    "ssh: Could not resolve hostname build-sever: nodename nor servname provided, or not known."],
  ["no answer within 20 s", "no answer within 20 s"],
  ["Assieme’s runtime did not answer machine.add within 30 s", "Assieme’s runtime did not answer machine.add within 30 s"],
  ["", "There was no answer from gpu-box. Check the address, then try again."],
])("a machine that can’t be reached says why (%j)", async (why, line) => {
  render(<ConnectMachine onClose={() => {}} onUse={() => {}} />);
  await flush();
  fireEvent.click(screen.getByRole("radio", { name: /gpu-box/ }));
  r.remoteTest.mockResolvedValueOnce({ result: "unreachable", target: "gpu-box", why });
  fireEvent.click(screen.getByRole("button", { name: "Install and connect" }));
  await flush();
  screen.getByRole("dialog", { name: "gpu-box couldn’t be reached" });
  expect(document.querySelector(".cm-why")?.textContent).toBe(line);
});

test("machines typed before and Tailscale hosts: state words, and one tip each way in", async () => {
  r.remoteHosts.mockResolvedValue({ ssh: [], machines: [{ name: "pi-lab", target: "pi@pi.local", state: "unreachable", set_up: true }],
    tailscale: [{ target: "gpu", address: "100.1.1.1", from: "tailscale", online: true }, { target: "old", address: "100.1.1.2", from: "tailscale", online: false }] });
  render(<ConnectMachine onClose={() => {}} onUse={() => {}} />);
  await flush();
  screen.getByText("Can’t reach");
  screen.getByRole("button", { name: "Actions for pi-lab" });
  const group = screen.getByRole("button", { name: /On Tailscale/ });
  expect(group).toHaveAccessibleDescription("On Tailscale: your private network, by name");
  expect(group.textContent).toContain("1 online");
  expect(screen.queryByRole("radio", { name: /gpu/ })).toBeNull();
  fireEvent.click(group);
  expect(group).toHaveAttribute("aria-expanded", "true");
  screen.getByRole("radio", { name: /gpu/ });
  screen.getByText("Offline");
  fireEvent.click(screen.getByRole("radio", { name: /old/ }));
  r.remoteTest.mockResolvedValue({ result: "unreachable", target: "old" });
  fireEvent.click(screen.getByRole("button", { name: "Install and connect" }));
  await flush();
  expect(r.remoteTest).toHaveBeenCalledWith("old");
});
