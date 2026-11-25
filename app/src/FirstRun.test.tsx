import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { SetupStatus, Snapshot } from "./bridge";

const snapshot = vi.fn<() => Promise<Snapshot>>();
const setupStatus = vi.fn<() => Promise<SetupStatus>>();
const bringOverFind = vi.fn(() => Promise.resolve({ projects: [] as unknown[], unreadable: [], problems: [], looked_for: [] }));
const serviceInstalling = vi.fn(() => Promise.resolve(false));
vi.mock("./bridge", () => ({
  snapshot: () => snapshot(), setupStatus: () => setupStatus(), bringOverFind: () => bringOverFind(),
  serviceInstalling: () => serviceInstalling(),
}));
vi.mock("./ChangeGroups", () => ({ default: () => <div>change the groups sheet</div> }));
vi.mock("./NewTeam", () => ({
  default: ({ clis, draft, onClose, onStarted }: { clis: { codex: boolean }; draft?: { task: string } | null; onClose: () => void; onStarted?: () => void }) => (
    <div>
      <h2>New team screen</h2>
      {draft && <span>{`draft: ${draft.task}`}</span>}
      <span>{clis.codex ? "codex on" : "codex off"}</span>
      <button type="button" onClick={onClose}>close new team</button>
      <button type="button" onClick={() => { onStarted?.(); onClose(); }}>start the team</button>
    </div>
  ),
}));
vi.mock("./BringOver", () => ({
  TOOL_NAMES: { conductor: "Conductor", "vibe-kanban": "Vibe Kanban", "claude-squad": "Claude Squad", herdr: "herdr" },
  default: ({ onImported }: { onImported: (d: { id: string; task: string }) => void }) => (
    <button type="button" onClick={() => onImported({ id: "d1", task: "Add a cart" })}>pick a herdr team</button>
  ),
}));
vi.mock("./InstallSheet", () => ({
  default: ({ agent, start }: { agent: string; start: string }) => <div>{`sheet ${agent} at ${start}`}</div>,
}));
vi.mock("./Terminal", () => ({
  default: ({ session, address }: { session: string; address: string }) => (
    <div data-testid="terminal">{`${session}:${address}`}</div>
  ),
}));

import FirstRun from "./FirstRun";

const agent = (name: string, cwd: string, source = "claude-code", herdr_address: string | null = null) => ({
  agent: name, source, state: "idle", detail: "", seconds: 5, herdr: null, cwd, herdr_address,
});

const SNAP: Snapshot = {
  at: "2026-11-07T12:00:00Z",
  clis: { claude: true, codex: false, asm: true, hc: true, herdr: true },
  agents: [
    agent("planner", "/Users/me/code/checkout-service", "claude-code", "t4"),
    agent("builder", "/Users/me/code/checkout-service", "codex"),
    agent("writer", "/Users/me/code/docs-site"),
  ],
  alerts: [], queue: [], stalls: [],
  teams: [{ team: "demo", role: "coordinator", address: "t3", state: "live", status: "idle", briefed: true }],
  starting: [],
};

const flush = () => act(async () => {});
const NOT = { installed: false, signed_in: false };

beforeEach(() => {
  vi.useFakeTimers();
  snapshot.mockReset();
  setupStatus.mockReset();
  setupStatus.mockResolvedValue({ git: true, agents: { claude: NOT, codex: NOT } });
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

test("shows detected CLIs", async () => {
  snapshot.mockResolvedValue(SNAP);
  render(<FirstRun pollMs={5000} />);
  await flush();
  expect(within(screen.getByTestId("cli-claude")).getByText("2 agents")).toBeTruthy();
  expect(within(screen.getByTestId("cli-codex")).getByText("not found")).toBeTruthy();
});

test("groups agents by project folder", async () => {
  snapshot.mockResolvedValue(SNAP);
  render(<FirstRun pollMs={5000} />);
  await flush();
  const card = screen.getByTestId("project-checkout-service");
  expect(within(card).getByText("2 agents")).toBeTruthy();
  expect(within(card).getByText("planner")).toBeTruthy();
  expect(within(card).getByText("builder")).toBeTruthy();
  expect(within(screen.getByTestId("project-docs-site")).getByText("1 agent, working alone")).toBeTruthy();
});

test("herdr agent opens read-only", async () => {
  snapshot.mockResolvedValue(SNAP);
  render(<FirstRun pollMs={5000} />);
  await flush();
  fireEvent.click(screen.getByText("planner"));
  expect(screen.getByTestId("terminal").textContent).toBe("default:t4");
});

test("agent without a terminal is not clickable", async () => {
  snapshot.mockResolvedValue(SNAP);
  render(<FirstRun pollMs={5000} />);
  await flush();
  expect(screen.getByText("builder").closest("button")).toBeNull();
});

test("assieme team agent opens live", async () => {
  snapshot.mockResolvedValue(SNAP);
  render(<FirstRun pollMs={5000} />);
  await flush();
  fireEvent.click(within(screen.getByTestId("team-demo")).getByText("coordinator"));
  expect(screen.getByTestId("terminal").textContent).toBe("assieme:t3");
});

test("with no answer at all it doesn't claim to be looking", async () => {
  snapshot.mockRejectedValue(new Error("no brain"));
  render(<FirstRun pollMs={5000} onOpenTeam={() => {}} />);
  await flush();
  expect(screen.queryByText("Can’t reach Assieme’s service.")).toBeNull(); // a first miss retries once on its own
  await act(async () => { await vi.advanceTimersByTimeAsync(1000); });
  expect(screen.getByText("Can’t reach Assieme’s service.")).toBeTruthy();
  expect(screen.queryByText("Looking for your agents…")).toBeNull();
  expect(screen.queryByText("Open my team")).toBeNull();
});

test("offline with no snapshot shows only Offline: no herdr row, no side panel, no checklist", async () => {
  snapshot.mockRejectedValue(new Error("no brain"));
  render(<FirstRun pollMs={5000} />);
  await flush();
  await act(async () => { await vi.advanceTimersByTimeAsync(1000); }); // one quiet retry
  await act(async () => { await vi.advanceTimersByTimeAsync(15000); });
  screen.getByText("Assieme’s service isn’t running. Start it to continue. Any agents you have running keep going.");
  expect(screen.queryByTestId("cli-herdr")).toBeNull();
  expect(screen.queryByTestId("cli-claude")).toBeNull(); // no list of empty circles while nothing is known
  expect(screen.queryByText("Grouped into teams by project folder")).toBeNull();
  expect(screen.queryByText("New team screen")).toBeNull();
  expect(screen.queryByText(/Developer tools/)).toBeNull();
  expect(setupStatus).not.toHaveBeenCalled();
});

test("while the service installs it says so, with no offer to start it", async () => {
  snapshot.mockRejectedValue(new Error("no brain"));
  serviceInstalling.mockResolvedValue(true);
  render(<FirstRun pollMs={5000} />);
  await flush();
  await act(async () => { await vi.advanceTimersByTimeAsync(20000); });
  screen.getByText("Getting Assieme ready…");
  expect(screen.queryByText("Can’t reach Assieme’s service.")).toBeNull();
  expect(screen.queryByText("Start it")).toBeNull();
  serviceInstalling.mockResolvedValue(false);
});

test("reconnecting then recovers", async () => {
  snapshot.mockRejectedValueOnce(new Error("no brain")).mockRejectedValueOnce(new Error("no brain")).mockResolvedValue(SNAP);
  render(<FirstRun pollMs={5000} />);
  await flush();
  await act(async () => { await vi.advanceTimersByTimeAsync(1000); });
  expect(screen.getByText("Reconnecting…")).toBeTruthy();
  await act(async () => {
    vi.advanceTimersByTime(5000);
  });
  expect(screen.queryByText("Reconnecting…")).toBeNull();
  expect(screen.getByTestId("project-checkout-service")).toBeTruthy();
});

test("one snapshot call at a time", async () => {
  snapshot.mockReturnValue(new Promise(() => {}));
  render(<FirstRun pollMs={5000} />);
  await flush();
  await act(async () => {
    vi.advanceTimersByTime(20000);
  });
  expect(snapshot).toHaveBeenCalledTimes(1);
});

test("new team opens from the header and closes", async () => {
  snapshot.mockResolvedValue(SNAP);
  render(<FirstRun pollMs={5000} />);
  await flush();
  fireEvent.click(screen.getByText("New team"));
  expect(screen.getByText("New team screen")).toBeTruthy();
  expect(screen.getByText("codex off")).toBeTruthy();
  fireEvent.click(screen.getByText("close new team"));
  expect(screen.queryByText("New team screen")).toBeNull();
});

const STARTING = (over: Partial<Snapshot["starting"][number]>) => ({
  ...SNAP,
  starting: [{ team: "shop", project: "/Users/me/shop", done: false, error: null, roles: [
    { role: "builder", state: "starting", detail: "" },
    { role: "reviewer", state: "needs-you", detail: "codex wants you to review its hooks once: hc attach t2" },
  ], ...over }],
});

test("a starting team shows its roles", async () => {
  snapshot.mockResolvedValue(STARTING({}));
  render(<FirstRun pollMs={5000} />);
  await flush();
  const card = screen.getByTestId("starting-shop");
  expect(within(card).getByText("shop")).toBeTruthy();
  expect(within(card).getByText("builder")).toBeTruthy();
  expect(within(card).getByText("Starting…")).toBeTruthy();
  expect(within(card).getByText("Needs you")).toBeTruthy();
  expect(within(card).getByText(/review its hooks once/)).toBeTruthy();
});

test("a start error shows on the team", async () => {
  snapshot.mockResolvedValue(STARTING({ done: true, error: "boom" }));
  render(<FirstRun pollMs={5000} />);
  await flush();
  expect(within(screen.getByTestId("starting-shop")).getByText("Couldn't start: boom")).toBeTruthy();
});

test("done teams without errors fall back to the live list", async () => {
  snapshot.mockResolvedValue(STARTING({ done: true, roles: [
    { role: "builder", state: "running", detail: "" },
    { role: "reviewer", state: "already-running", detail: "" },
  ] }));
  render(<FirstRun pollMs={5000} />);
  await flush();
  expect(screen.queryByTestId("starting-shop")).toBeNull();
});

test("a finished start keeps roles that need you or quit", async () => {
  snapshot.mockResolvedValue(STARTING({ done: true, roles: [
    { role: "builder", state: "running", detail: "" },
    { role: "reviewer", state: "needs-you", detail: "codex wants you to review its hooks once: hc attach t2" },
  ] }));
  render(<FirstRun pollMs={5000} />);
  await flush();
  const card = screen.getByTestId("starting-shop");
  expect(within(card).getByText("Running")).toBeTruthy();
  expect(within(card).getByText(/review its hooks once/)).toBeTruthy();
});

test("Open my team and Change the groups", async () => {
  snapshot.mockResolvedValue(SNAP);
  const openTeam = vi.fn();
  render(<FirstRun pollMs={100000} onOpenTeam={openTeam} />);
  await act(async () => {});
  fireEvent.click(screen.getByRole("button", { name: "Open my team" }));
  expect(openTeam).toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Change the groups ›" }));
  expect(screen.getByText("change the groups sheet")).toBeTruthy();
});

test("a person's own group wins over the folder name", async () => {
  snapshot.mockResolvedValue({ ...SNAP, agents: [{ ...agent("a", "/x/one"), group: "mine" }, { ...agent("b", "/x/two"), group: "mine" }] });
  render(<FirstRun pollMs={100000} />);
  await act(async () => {});
  expect(within(screen.getByTestId("project-mine")).getByText("a")).toBeTruthy();
  expect(within(screen.getByTestId("project-mine")).getByText("b")).toBeTruthy();
});

test("an agent of a running team isn't found a second time by its folder", async () => {
  snapshot.mockResolvedValue({ ...SNAP, agents: [{ ...agent("kid", "/p/wt/kid"), group: "p" }, agent("solo", "/x/solo")],
    teams: [{ team: "p", role: "kid", address: "t2", state: "live", status: "idle", briefed: true, cwd: "/p/wt/kid" }] });
  render(<FirstRun pollMs={100000} />);
  await act(async () => {});
  expect(screen.queryByTestId("project-p")).toBeNull();
  expect(screen.getByTestId("team-p")).toBeTruthy();
  expect(screen.getByTestId("project-solo")).toBeTruthy();
});

test("before the service answers it doesn't claim anything is missing", async () => {
  snapshot.mockReturnValue(new Promise(() => {}));
  render(<FirstRun pollMs={1000} />);
  await flush();
  screen.getByText("Looking for your agents…");
  expect(screen.queryByText("No agents found yet.")).toBeNull();
  expect(screen.queryByText("not found")).toBeNull();
  expect(screen.getAllByText("checking…")).toHaveLength(2); // herdr has no row until it is found
});

test("once the service answers, what's missing is said", async () => {
  snapshot.mockResolvedValue({ ...SNAP, agents: [], clis: { claude: false, codex: false, asm: true, hc: false, herdr: false } });
  render(<FirstRun pollMs={1000} />);
  await flush();
  screen.getByText("No agents found yet.");
  expect(screen.getAllByText("not found")).toHaveLength(2);
});

const NEW_USER: Snapshot = { ...SNAP, agents: [], teams: [], starting: [], clis: { claude: false, codex: false, asm: true, hc: false, herdr: false } };

test("people with agents or a team keep the existing screen", async () => {
  for (const snap of [SNAP, { ...NEW_USER, agents: SNAP.agents }, { ...NEW_USER, teams: SNAP.teams }, { ...NEW_USER, starting: STARTING({}).starting }]) {
    snapshot.mockResolvedValue(snap);
    const { unmount } = render(<FirstRun pollMs={100000} />);
    await flush();
    expect(screen.queryByText("Let’s start your first team.")).toBeNull();
    expect(screen.getByText("Grouped into teams by project folder")).toBeTruthy();
    unmount();
  }
  expect(setupStatus).not.toHaveBeenCalled();
});

test("a new user goes straight into the steps, starting at what is missing", async () => {
  snapshot.mockResolvedValue(NEW_USER);
  const openTeam = vi.fn();
  render(<FirstRun pollMs={100000} onOpenTeam={openTeam} />);
  await flush();
  screen.getByText("New team screen");
  expect(screen.queryByText("Let’s start your first team.")).toBeNull();
  expect(screen.queryByText("Grouped into teams by project folder")).toBeNull();
  fireEvent.click(screen.getByText("start the team"));
  expect(openTeam).toHaveBeenCalledTimes(1);
});

test("the steps stay open, on the same step, when an agent turns up mid-setup", async () => {
  snapshot.mockResolvedValue(NEW_USER);
  render(<FirstRun pollMs={5000} onOpenTeam={() => {}} />);
  await flush();
  const steps = screen.getByText("New team screen");
  snapshot.mockResolvedValue({ ...NEW_USER, agents: SNAP.agents }); // signing in started a session
  await act(async () => { await vi.advanceTimersByTimeAsync(5000); });
  expect(screen.getByText("New team screen")).toBe(steps); // the same mounted steps, not new ones
  expect(screen.queryByText("Grouped into teams by project folder")).toBeNull();
  fireEvent.click(screen.getByText("close new team"));
  screen.getByText("Grouped into teams by project folder");
});

test("a new user who closes the steps sees the welcome screen, with New team", async () => {
  snapshot.mockResolvedValue(NEW_USER);
  const openTeam = vi.fn();
  render(<FirstRun pollMs={100000} onOpenTeam={openTeam} />);
  await flush();
  fireEvent.click(screen.getByText("close new team"));
  expect(openTeam).not.toHaveBeenCalled();
  screen.getByText("No agents found yet.");
  fireEvent.click(screen.getByRole("button", { name: "New team" }));
  screen.getByText("New team screen");
});

test("New team started from the older screen doesn't move away", async () => {
  snapshot.mockResolvedValue(SNAP);
  const openTeam = vi.fn();
  render(<FirstRun pollMs={100000} onOpenTeam={openTeam} />);
  await flush();
  fireEvent.click(screen.getByText("New team"));
  fireEvent.click(screen.getByText("start the team"));
  expect(openTeam).not.toHaveBeenCalled();
});

test("the herdr row shows only if herdr is installed", async () => {
  snapshot.mockResolvedValue({ ...SNAP, clis: { ...SNAP.clis, herdr: false } });
  const { unmount } = render(<FirstRun pollMs={100000} />);
  await flush();
  expect(screen.queryByTestId("cli-herdr")).toBeNull();
  unmount();
  snapshot.mockResolvedValue(SNAP);
  render(<FirstRun pollMs={100000} />);
  await flush();
  screen.getByTestId("cli-herdr");
});

test("First run no longer polls the setup status: the steps do", async () => {
  snapshot.mockResolvedValue(NEW_USER);
  render(<FirstRun pollMs={5000} />);
  await flush();
  await act(async () => { await vi.advanceTimersByTimeAsync(30000); });
  expect(setupStatus).not.toHaveBeenCalled();
});


test("Privacy opens Settings at Privacy", async () => {
  const onOpenSettings = vi.fn();
  snapshot.mockResolvedValue(SNAP);
  render(<FirstRun pollMs={100000} onOpenSettings={onOpenSettings} />);
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "Settings, Privacy" }));
  expect(onOpenSettings).toHaveBeenCalledWith("privacy");
});



test("moving from another tool: a row per tool found, and Bring your team over opens New team from the pick", async () => {
  bringOverFind.mockResolvedValueOnce({ projects: [
    { id: "conductor:/p/a", tool: "conductor", label: "a", summary: "", count: 2, running: null },
    { id: "conductor:/p/b", tool: "conductor", label: "b", summary: "", count: 1, running: null },
    { id: "other:/p/c", tool: "other", label: "c", summary: "", count: 1, running: null },
  ], unreadable: [], problems: [], looked_for: [] });
  snapshot.mockResolvedValue(SNAP);
  render(<FirstRun pollMs={5000} />);
  await flush();
  expect(within(screen.getByTestId("cli-conductor")).getByText("3 workspaces ·")).toBeTruthy();
  expect(screen.queryByTestId("cli-other")).toBeNull(); // unknown tools are in the sheet, not a row here
  fireEvent.click(within(screen.getByTestId("cli-conductor")).getByText("Bring your team over"));
  fireEvent.click(screen.getByText("pick a herdr team"));
  expect(screen.getByText("New team screen")).toBeTruthy();
});

test("moving from herdr: its row opens the same sheet", async () => {
  snapshot.mockResolvedValue(SNAP);
  render(<FirstRun pollMs={5000} />);
  await flush();
  fireEvent.click(within(screen.getByTestId("cli-herdr")).getByText("Bring your team over"));
  fireEvent.click(screen.getByText("pick a herdr team"));
  expect(screen.getByText("New team screen")).toBeTruthy();
  expect(screen.getByText("draft: Add a cart")).toBeTruthy();
});

test("found agents: the headline says they're ready", async () => {
  snapshot.mockResolvedValue(SNAP);
  render(<FirstRun pollMs={100000} />);
  await flush();
  screen.getByRole("heading", { name: "We found your agents. They’re ready." });
  expect(screen.queryByText(/nothing/)).toBeNull();
  screen.getByRole("button", { name: "Change the groups ›" });
});

test("tells the shell while setup covers it, so the Settings strip behind takes no Tab stop", async () => {
  snapshot.mockResolvedValue(NEW_USER);
  const onCovering = vi.fn();
  render(<FirstRun pollMs={5000} onCovering={onCovering} />);
  await flush();
  expect(onCovering).toHaveBeenLastCalledWith(true);
  fireEvent.click(screen.getByText("close new team"));
  expect(onCovering).toHaveBeenLastCalledWith(false);
});
