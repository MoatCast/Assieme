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
import RemoteMachine, { WhereStep } from "./RemoteMachine";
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

test("a machine check that fails is asked again, not left on Checking…", async () => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  r.remoteCheck.mockRejectedValueOnce(new Error("Can't reach gpu-box: timed out")).mockResolvedValue(READY);
  render(<RemoteMachine machine="gpu-box" onMachine={() => {}} onAgents={() => {}} pollMs={50} />);
  await flush();
  await act(async () => { await vi.advanceTimersByTimeAsync(60); });
  await flush();
  expect(r.remoteCheck).toHaveBeenCalledTimes(2);
  screen.getByText("Claude Code signed in");
  vi.useRealTimers();
});

test("every kind of agent on the machine is passed on, not only Claude Code and Codex", async () => {
  const onAgents = vi.fn();
  r.remoteCheck.mockResolvedValue({ ...READY, agents: { ...READY.agents, gemini: { installed: true, signed_in: true } } });
  render(<RemoteMachine machine="gpu-box" onMachine={() => {}} onAgents={onAgents} />);
  await flush();
  expect(onAgents).toHaveBeenLastCalledWith({ claude: true, codex: false, gemini: true });
});


const WHERE = { steps: ["where", "project", "task", "team", "start"] as const, at: "where" as const, answers: {}, onGo: () => {} };
function where(machine: string | null, there: Record<string, boolean> | null = null) {
  const h = { onMachine: vi.fn(), onAgents: vi.fn(), onNext: vi.fn(), onCancel: vi.fn() };
  render(<WhereStep panel={{ ...WHERE, steps: [...WHERE.steps] }} machine={machine} there={there} {...h} />);
  return h;
}
const later = () => vi.setSystemTime(new Date(Date.now() + 400));

test("Where offers This Mac and each machine as push buttons, never radios", async () => {
  where(null);
  await flush();
  screen.getByRole("heading", { name: "Where should the agents run?" });
  screen.getByText("Choosing This Mac moves to the next step.");
  expect(screen.getByRole("button", { name: /This Mac/ }).getAttribute("aria-pressed")).toBe("true");
  screen.getByRole("button", { name: /gpu-box/ });
  screen.getByRole("button", { name: "Connect a machine…" });
  expect(screen.queryByRole("radio")).toBeNull();
});

test("This Mac moves on by itself", async () => {
  vi.useFakeTimers({ toFake: ["Date"] });
  const h = where(null);
  await flush();
  later();
  fireEvent.click(screen.getByRole("button", { name: /This Mac/ }));
  expect(h.onMachine).toHaveBeenCalledWith(null);
  expect(h.onNext).toHaveBeenCalledTimes(1);
  vi.useRealTimers();
});

test("a remote machine waits for Continue until its agents are ready", async () => {
  vi.useFakeTimers({ toFake: ["Date"] });
  const h = where(null);
  await flush();
  later();
  fireEvent.click(screen.getByRole("button", { name: /gpu-box/ }));
  expect(h.onMachine).toHaveBeenCalledWith("gpu-box");
  expect(h.onNext).not.toHaveBeenCalled();
  cleanup();
  vi.useRealTimers();
  const g = where("gpu-box", null);
  await flush();
  expect((screen.getByRole("button", { name: "Continue" }) as HTMLButtonElement).disabled).toBe(true);
  screen.getByText("Claude Code signed in");
  cleanup();
  const k = where("gpu-box", { claude: true });
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "Continue" }));
  expect(k.onNext).toHaveBeenCalled();
  expect(g.onNext).not.toHaveBeenCalled();
});




test("a machine that can't be reached says so, Continue waits, and Try now dials it", async () => {
  r.remoteCheck.mockResolvedValue({ ...GPU, state: "unreachable", since_ms: Date.UTC(2026, 10, 13, 14, 2), ready: false });
  r.remoteConnect.mockResolvedValue(GPU);
  where("gpu-box");
  await flush();
  screen.getByText(/Can’t reach gpu-box since .*Its agents keep working there\./);
  expect((screen.getByRole("button", { name: "Continue" }) as HTMLButtonElement).disabled).toBe(true);
  fireEvent.click(screen.getByRole("button", { name: "Try now" }));
  await flush();
  expect(r.remoteConnect).toHaveBeenCalledWith("gpu-box");
});

test("an agent installed there but signed out isn't ready: Sign in is offered and Continue waits", async () => {
  r.remoteCheck.mockResolvedValue({ ...READY, agents: { claude: { installed: true, signed_in: false }, codex: { installed: false, signed_in: false } } });
  const h = where("gpu-box");
  await flush();
  screen.getByRole("button", { name: "Sign in to Claude Code" });
  expect(h.onAgents).toHaveBeenLastCalledWith({ claude: false, codex: false });
  expect((screen.getByRole("button", { name: "Continue" }) as HTMLButtonElement).disabled).toBe(true);
});


