import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

const b = vi.hoisted(() => ({
  teamPresets: vi.fn(), checkProject: vi.fn(), startTeam: vi.fn(), confirmReplace: vi.fn(), pickFolder: vi.fn(),
  setupCommands: vi.fn(), terminalState: vi.fn(), installStop: vi.fn(),
}));
vi.mock("./bridge", async (orig) => ({ ...(await orig<typeof import("./bridge")>()), ...b }));
const r = vi.hoisted(() => ({
  remoteHosts: vi.fn(), remoteMachines: vi.fn(), remoteCheck: vi.fn(), remoteTest: vi.fn(), remoteSetup: vi.fn(),
  remoteJob: vi.fn(), remoteConnect: vi.fn(), remoteTerminal: vi.fn(), remoteRepos: vi.fn(),
  checkProjectOn: vi.fn(), startTeamOn: vi.fn(), installAgentOn: vi.fn(), signinAgentOn: vi.fn(), setupStatusOn: vi.fn(),
}));
vi.mock("./remote", async (orig) => ({ ...(await orig<typeof import("./remote")>()), ...r }));
vi.mock("./Terminal", () => ({ default: () => <div /> }));

import ConnectMachine from "./ConnectMachine";
import { PRACTICES } from "./practicesFixture";
import Unreachable, { awayTitle } from "./Unreachable";

const flush = async () => { await act(async () => {}); if (vi.isFakeTimers()) vi.setSystemTime(new Date(Date.now() + 400)); };
const ROLE = { name: "builder", agent: "codex" as const, job: "builds", checkout: "branch" as const, parent: null, brief: "You build." };
const PRESETS = [{ id: "one-agent", label: "One agent", roles: [ROLE] }];
const MODELS = { claude: { models: [], efforts: [] }, codex: { models: [], efforts: [] } };
const GPU = { name: "gpu-box", target: "gpu-box", state: "connected" as const };
const READY = { ...GPU, ready: true, outdated: false, git: true,
  agents: { claude: { installed: true, signed_in: true }, codex: { installed: false, signed_in: false } } };

beforeEach(() => {
  vi.clearAllMocks();
  b.teamPresets.mockResolvedValue({ presets: PRESETS, practices: PRACTICES, last: null, models: MODELS });
  b.setupCommands.mockResolvedValue({ claude: { name: "Claude Code", install: "x", signin: "y", status: "z" }, codex: { name: "Codex", install: "x", signin: "y", status: "z" } });
  r.remoteMachines.mockResolvedValue([GPU]);
  r.remoteCheck.mockResolvedValue(READY);
  r.remoteRepos.mockResolvedValue(["~/checkout-service"]);
  r.checkProjectOn.mockResolvedValue({ ok: true });
  r.startTeamOn.mockResolvedValue({ team: "checkout-service" });
  r.remoteHosts.mockResolvedValue({ ssh: [{ target: "gpu-box", address: "dev@10.0.4.12", from: "ssh" }, { target: "devbox", address: "dev:2222", from: "ssh" }], tailscale: [],
    machines: [{ name: "devbox", target: "devbox", state: "connected", set_up: true }] });
});
afterEach(cleanup);




// The Connect a machine sheet's own tests live in ConnectMachine.test.tsx.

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

test("the team view while its machine is away: reconnecting, or a login in Terminal", async () => {
  const line = { name: "gpu-box", target: "gpu-box", state: "unreachable" as const, since_ms: Date.UTC(2026, 10, 13, 14, 2) };
  expect(awayTitle(line).title).toBe("Can’t reach gpu-box");
  expect(awayTitle(line).subtitle).toMatch(/^Since \d\d:\d\d\. Assieme keeps trying and reconnects as soon as gpu-box is back\. Answers and other changes wait until then\.$/);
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
