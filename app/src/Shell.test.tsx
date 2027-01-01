import { act, fireEvent, render, renderHook, screen, within } from "@testing-library/react";
import { beforeEach, onTestFinished, expect, test, vi } from "vitest";
import type { Snapshot } from "./bridge";
import { b } from "./test/bridgeMock";

const snap = vi.hoisted(() => ({ current: null as Snapshot | null, report: null as ((s: Snapshot) => void) | null }));
const leave = vi.hoisted(() => ({ hold: false, held: null as (() => void) | null, to: null as object | null })); // the question has its own tests
vi.mock("./AgentDetail", () => ({ leaveDetails: (to: object, go: () => void) => { leave.to = to; if (leave.hold) leave.held = go; else go(); } }));
vi.mock("./FirstRun", async () => {
  const { useEffect } = await import("react");
  return {
    default: ({ onSnapshot, onOpenTeam, justStarted }: { onSnapshot?: (s: Snapshot) => void; onOpenTeam?: (t: string) => void; justStarted?: string | null }) => {
      useEffect(() => {
        snap.report = onSnapshot ?? null;
        if (snap.current) onSnapshot?.(snap.current);
      }, [onSnapshot]);
      return <div><span>first run screen</span>{justStarted && <span>asks for {justStarted}</span>}<button type="button" onClick={() => onOpenTeam?.("alpha")}>Open my team</button></div>;
    },
  };
});
vi.mock("./Window", () => ({
  default: ({ team, opening, cutOff, onCutOffStarted, open, boardKey, onNewTeam, onNewTask, onAddTasks, onOtherApps, onHelp, onMerged, onDiscarded, onWaiting, onBudget, readKey }: {
    onBudget: (b: object | null) => void; readKey: number;
    onWaiting: (w: object[]) => void; team: string | null; opening: string | null; cutOff: { team: string }[]; onCutOffStarted: (t: string) => void; open: { role: string | null; view: string | null } | null; boardKey: number;
    onNewTeam: () => void; onNewTask: () => void; onAddTasks: (d: object[], addAgent?: boolean) => void; onOtherApps: () => void; onHelp?: () => void; onMerged: (m: object, of: string) => void; onDiscarded: (t: string, r: object | undefined, of: string) => void;
  }) => (
    <div>
      <span>window for {team ?? "none"}</span>{opening && <span>opening {opening}</span>}<span>read {boardKey}</span>{open?.role && <span>selected {open.role}</span>}
      {cutOff.map((t) => <button type="button" key={t.team} onClick={() => onCutOffStarted(t.team)}>offer for {t.team}</button>)}
      <span data-testid="open-view">{open?.view ?? ""}</span>
      <button type="button" onClick={() => onWaiting([["payments-api", "tester"], ["alpha", "a"], ["payments-api", "builder"], ["beta", "b"], ["ml-pipeline", "x", "gpu-box"]].map(([team, role, machine]) => ({ team, role, machine })))}>read work to review</button>
      <span>read again {readKey}</span>
      <button type="button" onClick={() => onBudget({ limit: 8e6, allowed: 10e6, used: 4.2e6, at_limit: "pause", warn_at: 80, agents: [] })}>read the budget</button>
      <button type="button" onClick={() => onBudget({ limit: null, allowed: null, used: 4.2e6, at_limit: "pause", agents: [] })}>read a budget without a limit</button>
      <button type="button" onClick={onNewTeam}>empty new team</button>
      <button type="button" onClick={onNewTask}>board new task</button>
      <button type="button" onClick={onOtherApps}>other apps</button>
      <button type="button" onClick={onHelp}>help getting started</button>
      <button type="button" onClick={() => onAddTasks([{ finding: 1, title: "Fix: sign-in", notes: "", fixer: "b", confirmedBy: null }])}>add finding task</button>
      <button type="button" onClick={() => onAddTasks([{ finding: 1, title: "Fix: sign-in", notes: "", fixer: null, confirmedBy: null }], true)}>fix with a new agent</button>
      <button type="button" onClick={() => onMerged({ role: "builder-1", base: "main", problem: null, undo: "u1", undo_until: new Date(new Date().setHours(38, 32, 0, 0)).toISOString() }, team ?? "")}>merge</button>
      <button type="button" onClick={() => onMerged({ role: "builder-1", base: "main", problem: "Couldn't clean up its copy: locked", undo: "u2" }, team ?? "")}>merge, archive fails</button>
      <button type="button" onClick={() => onMerged({ role: "tester", base: "main", problem: null, undo: "u3", committed: ["retry.py"] }, team ?? "")}>merge, edits committed</button>
      <button type="button" onClick={() => onDiscarded("Discarded builder-1's work.", undefined, team ?? "")}>discard</button>
      <button type="button" onClick={() => onDiscarded("Discarded builder-1’s work. Undo stays in Activity until tomorrow, 14:32.", { role: "builder-1", problem: null, undo: "a7" }, team ?? "")}>discard, undo kept</button>
      <button type="button" onClick={() => onMerged({ role: "writer", base: "main", problem: null, undo: "u9", committed: ["a.md"] }, "stopped-team")}>merge a stopped team's work</button>
    </div>
  ),
}));
vi.mock("./Review", () => ({
  default: ({ team, role, onBack, onMerged, onDiscarded }: {
    team: string; role: string; onBack: () => void;
    onMerged: (m: object) => void; onDiscarded: (t: string) => void;
  }) => (
    <div>
      <span>review of {team}/{role}</span>
      <button type="button" onClick={onBack}>back</button>
      <button type="button" onClick={() => onMerged({ role, base: "main", problem: null, undo: "u1", undo_until: new Date(new Date().setHours(38, 32, 0, 0)).toISOString() })}>merge</button>
      <button type="button" onClick={() => onMerged({ role, base: "main", problem: "Couldn't clean up its copy: locked", undo: "u2" })}>merge, archive fails</button>
      <button type="button" onClick={() => onDiscarded("Discarded builder-1's work.")}>discard</button>
    </div>
  ),
}));
vi.mock("./ui", async (orig) => ({
  ...(await orig<typeof import("./ui")>()),
  Notice: ({ children, ms, onDone, action }: { children: React.ReactNode; ms: number; onDone: () => void; action?: React.ReactNode }) => (
    <div>
      <span data-testid="notice">{children}</span>{action}
      <button type="button" onClick={onDone}>notice ends after {ms}</button>
    </div>
  ),
}));
vi.mock("./ConnectMachine", () => ({ default: ({ onUse }: { onUse: (m: string) => void }) => <button type="button" onClick={() => onUse("gpu-box")}>start on gpu-box</button> }));
vi.mock("./NewTeam", () => ({ default: ({ draft, on, onClose, onStarted }: { draft?: { why: string } | null; on?: string | null; onClose: () => void; onStarted?: (t: string) => void }) => (
  <div><span>new team screen{draft ? `, drafted: ${draft.why}` : ""}{on ? ` on ${on}` : ""}</span><button type="button" onClick={onClose}>close new team</button>
    <button type="button" onClick={() => { onStarted?.("delta"); onClose(); }}>start delta</button></div>
) }));
vi.mock("./Settings", async () => { const { useState } = await import("react"); return { default: ({ onClose, section: first, onOpenTeam }: { onClose: () => void; section?: string; onOpenTeam: (t: string, r: string | null) => void }) => {
  const [section] = useState(first); // read once, as the real one does
  return <div><span>settings screen{section ? ` at ${section}` : ""}</span><button type="button" onClick={onClose}>close settings</button>
    <button type="button" onClick={() => onOpenTeam("gamma", "r")}>open nightly review</button></div>;
} }; });
vi.mock("./NewTask", () => ({
  default: ({ team, drafts, picked, onClose, onAddAgent }: { team: string; drafts?: { title: string }[]; picked?: string; onClose: (added: boolean, note?: string) => void; onAddAgent: (d: object[]) => void }) => (
    <div><span>new task for {team}{drafts?.length ? `: ${drafts.map((d) => d.title).join(",")}` : ""}{picked && <i> for {picked}</i>}</span>
      <button type="button" onClick={() => onClose(true, "b wasn't told.")}>task added</button>
      <button type="button" onClick={() => onClose(false)}>closed without a task</button>
      <button type="button" onClick={() => onAddAgent([{ finding: 1, title: "Fix: sign-in, my words", notes: "" }])}>add an agent for it</button></div>
  ),
}));
vi.mock("./AddAgent", () => ({ default: ({ team, roles, onClose }: { team: string; roles: string[]; onClose: (added: string[]) => void }) => (
  <div><span>add agent to {team}: {roles.join(",")}</span><button type="button" onClick={() => onClose(["builder-4"])}>agent added</button><button type="button" onClick={() => onClose([])}>no agent added</button></div>
) }));
vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import { useFindings } from "./Findings";
import Shell, { liveTeams, slotOf, untilText } from "./Shell";
import { flush } from "./test/helpers";

const row = (team: string, role: string, status = "idle", state = "live") =>
  ({ team, role, address: `${team}-${role}`, state, status, briefed: true });
const SNAP = (teams: ReturnType<typeof row>[], over: Partial<Snapshot> = {}): Snapshot => ({
  at: "", clis: { claude: true, codex: true, asm: true }, agents: [], alerts: [], queue: [], stalls: [],
  teams, starting: [], first_run_done: true, ...over,
});

const switcher = () => screen.getByRole("button", { name: /^Team: / });
const pick = (name: string) => {
  fireEvent.click(switcher());
  fireEvent.click(screen.getByRole("menuitemradio", { name: new RegExp(`^${name}`) }));
};
let opened: (r: { team: string; role: string | null; view: string | null }) => void = () => {};
let settingsAsked: (section?: "schedules") => void = () => {};
let newTeamAsked: () => void = () => {};
b.listTeams.mockResolvedValue({ teams: [], found_agents: [] });
b.stopTeam.mockResolvedValue({ stopped: 1 });
b.notificationsAsk.mockResolvedValue(true);
b.onOpen.mockImplementation(async (run: typeof opened) => { opened = run; return () => {}; });
b.onOpenSettings.mockImplementation(async (run: typeof settingsAsked) => { settingsAsked = run; return () => {}; });
b.onNewTeam.mockImplementation(async (run: () => void) => { newTeamAsked = run; return () => {}; });
b.onPalette.mockResolvedValue(() => {});
const file: Record<string, () => void> = {}; // the File menu's stop items
for (const item of ["onStopTeam", "onStopAll"] as const) b[item].mockImplementation(async (run: () => void) => { file[item] = run; return () => {}; });
b.stopMenu.mockResolvedValue(undefined);
b.windowShows.mockResolvedValue(undefined);
b.windowNew.mockResolvedValue(undefined);
b.windowIsCurrent.mockResolvedValue(false);
b.updateState.mockResolvedValue({ state: "idle" });
b.onUpdateState.mockResolvedValue(() => {});
const pressFile = (item: "onStopTeam" | "onStopAll") => act(() => file[item]());
beforeEach(() => {
  b.setSetting.mockReset();
  b.setSetting.mockResolvedValue({});
  b.getSettings.mockReset();
  b.getSettings.mockResolvedValue({ folders: [] });
  snap.current = SNAP([row("alpha", "a"), row("beta", "b", "blocked"), row("gamma", "c")]);
});

test("opens on First run until it's done, with no top bar", async () => {
  snap.current = SNAP([], { first_run_done: false });
  render(<Shell />);
  await flush();
  expect(screen.getByText("first run screen")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: /^Team: / })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Open my team" }));
  await flush();
  expect(b.setSetting).toHaveBeenCalledWith("first_run_done", true);
  expect(screen.getByText("window for none")).toBeInTheDocument();
});

test("opens on the window after that, on the neediest team", async () => {
  render(<Shell />);
  await flush();
  expect(screen.getByText("window for beta")).toBeInTheDocument();
});

test("no tabs: the window holds every view, and New task lives on the Board", async () => {
  render(<Shell />);
  await flush();
  expect(screen.queryByRole("tablist")).toBeNull();
  expect(screen.queryByRole("tab")).toBeNull();
  expect(screen.queryByRole("button", { name: "New task" })).toBeNull();
  expect(screen.getByRole("button", { name: "Add agent" })).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "board new task" }));
  expect(screen.getByText("new task for beta")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "task added" }));
  expect(screen.queryByText("new task for beta")).toBeNull();
  expect(screen.getByText("read 1")).toBeInTheDocument(); // the board reads again at once
  expect(screen.getByTestId("notice").textContent).toBe("b wasn't told.");
});

test("a task added reads the findings again at once, so its finding doesn't look as if it had none; closing without one doesn't", async () => {
  render(<Shell />);
  await flush();
  b.findingsList.mockResolvedValue({ findings: [], files_changed: null });
  renderHook(() => useFindings("beta"));
  await flush();
  const reads = b.findingsList.mock.calls.length;
  fireEvent.click(screen.getByRole("button", { name: "add finding task" }));
  fireEvent.click(screen.getByRole("button", { name: "closed without a task" }));
  await flush();
  expect(b.findingsList).toHaveBeenCalledTimes(reads);
  fireEvent.click(screen.getByRole("button", { name: "add finding task" }));
  fireEvent.click(screen.getByRole("button", { name: "task added" }));
  await flush();
  expect(b.findingsList).toHaveBeenCalledTimes(reads + 1);
});

test("findings fill the New task panel; it closes if the window moves to another team, and + Add agent takes its place", async () => {
  render(<Shell />);
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "add finding task" }));
  expect(screen.getByText("new task for beta: Fix: sign-in")).toBeInTheDocument();
  await act(async () => opened({ team: "alpha", role: "a", view: "terminals" }));
  expect(screen.queryByText(/new task for/)).toBeNull(); // beta's finding is not alpha's
  fireEvent.click(screen.getByRole("button", { name: "add finding task" }));
  fireEvent.click(screen.getByRole("button", { name: "add an agent for it" }));
  expect(screen.queryByText(/new task for/)).toBeNull();
  expect(screen.getByText("add agent to alpha: a")).toBeInTheDocument();
});

test("+ Add agent to fix it: the finding's task follows for the new agent, and not without one", async () => {
  render(<Shell />);
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "fix with a new agent" }));
  expect(screen.getByText(/^add agent to beta/)).toBeInTheDocument();
  expect(screen.queryByText(/^new task for/)).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "no agent added" }));
  expect(screen.queryByText(/^new task for/)).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "fix with a new agent" }));
  fireEvent.click(screen.getByRole("button", { name: "agent added" }));
  expect(screen.getByText(/^new task for/).textContent).toBe("new task for beta: Fix: sign-in for builder-4");
});

test("+ Add agent from a finding's task: the task comes back with the person's words, and the new agent chosen", async () => {
  render(<Shell />);
  await flush();
  const add = () => {
    fireEvent.click(screen.getByRole("button", { name: "add finding task" }));
    fireEvent.click(screen.getByRole("button", { name: "add an agent for it" }));
  };
  add();
  fireEvent.click(screen.getByRole("button", { name: "agent added" }));
  expect(screen.queryByText(/^add agent to/)).toBeNull();
  expect(screen.getByText(/^new task for/).textContent).toBe("new task for beta: Fix: sign-in, my words for builder-4");
  fireEvent.click(screen.getByRole("button", { name: "closed without a task" }));
  add();
  fireEvent.click(screen.getByRole("button", { name: "no agent added" }));
  expect(screen.getByText(/^new task for/).textContent).toBe("new task for beta: Fix: sign-in, my words");
  fireEvent.click(screen.getByRole("button", { name: "closed without a task" }));
  fireEvent.click(screen.getByRole("button", { name: "Add agent" })); // from the bar: no task follows
  fireEvent.click(screen.getByRole("button", { name: "agent added" }));
  expect(screen.queryByText(/^new task for/)).toBeNull();
});

test("after a team stops the window moves to one that keeps running, and offers the stopped one back", async () => {
  b.recentTeams.mockResolvedValue({ teams: [{ name: "beta", tasks_done: 1, bring_back: true }] });
  b.teamBringBack.mockReset().mockResolvedValue({ team: "beta" });
  render(<Shell />);
  await flush();
  const stopIt = async () => {
    pressFile("onStopTeam");
    fireEvent.click(screen.getByRole("button", { name: "Stop team" }));
    await flush();
  };
  await stopIt();
  expect(screen.getByText("window for alpha")).toBeInTheDocument();
  expect(screen.getByTestId("notice").textContent).toBe("beta stopped with 1 task done.");
  expect(screen.getByRole("button", { name: "notice ends after 0" })).toBeInTheDocument(); // it stays
  fireEvent.click(screen.getByRole("button", { name: "Bring back" }));
  await flush();
  expect(b.teamBringBack).toHaveBeenCalledExactlyOnceWith("beta");
  expect(screen.queryByTestId("notice")).toBeNull();
});

test("a team that can't come back says why, with the way back Assieme has", async () => {
  b.recentTeams.mockResolvedValue({ teams: [{ name: "beta", tasks_done: 1, bring_back: true }] });
  b.teamBringBack.mockReset().mockResolvedValue({ team: "beta", stays: { role: "b", problem: { text: "b's copy is on the branch side. Switch it back to own, then try again.", fresh: false, why: "branch", switch: { now: "side", own: "own", commits: 0 } } } });
  b.teamSwitchBack.mockResolvedValue({ team: "beta" });
  render(<Shell />);
  await flush();
  pressFile("onStopTeam");
  fireEvent.click(screen.getByRole("button", { name: "Stop team" }));
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "Bring back" }));
  await flush();
  expect(screen.getByTestId("notice").textContent).toBe("b can’t come back: its copy is on the branch side.");
  expect(screen.getByRole("button", { name: "notice ends after 0" })).toBeInTheDocument(); // it stays
  fireEvent.click(screen.getByRole("button", { name: "Switch it back" }));
  await flush();
  expect(b.teamSwitchBack).toHaveBeenCalledExactlyOnceWith("beta", "b");
  expect(screen.queryByTestId("notice")).toBeNull();
});

test("the offer shows with and without a running team, and a team brought back is shown once it starts", async () => {
  const cut = { cause: "quit" as const, live: 0, agents: [] };
  snap.current = SNAP([], { cut_off: [{ team: "delta", ...cut }] });
  render(<Shell />);
  await flush();
  expect(screen.getByText("window for none")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "offer for delta" })).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "New team" })).toBeInTheDocument(); // in the top bar: the offer has the main button
  act(() => snap.report!(SNAP([row("alpha", "a")], { cut_off: [{ team: "delta", ...cut }] })));
  expect(screen.getByText("window for alpha")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "New team" })).toBeNull();
  // with a team running, a team stopped in full is offered in the team menu (Paper "Team cut off")
  expect(screen.queryByRole("button", { name: "offer for delta" })).toBeNull();
  b.teamBringBack.mockResolvedValue({ team: "delta" });
  fireEvent.click(screen.getByRole("button", { name: "Team: alpha, delta stopped" }));
  expect(screen.getByRole("group", { name: "delta, Stopped" })).toBeInTheDocument();
  const back = screen.getByRole("menuitem", { name: /^Bring the team back/ });
  expect(back.textContent).toContain("0 agents go back to their conversations and edits.");
  expect(screen.getByRole("menuitem", { name: "Leave it stopped" })).toBeInTheDocument();
  fireEvent.click(back);
  await act(async () => {});
  expect(b.teamBringBack).toHaveBeenCalledWith("delta");
  act(() => snap.report!(SNAP([row("alpha", "a"), row("delta", "d")])));
  expect(screen.getByText("window for delta")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: /^offer for/ })).toBeNull();
  expect(switcher().textContent).toBe("delta");
});

test("a window that opens again on a team that was cut off shows its offer; one the person stopped stays", async () => {
  window.history.replaceState(null, "", "/?team=gamma");
  const ended = [row("gamma", "a", "idle", "exited")];
  const cut = (cause: "quit" | "stopped") => SNAP(ended, { cut_off: [{ team: "gamma", cause, live: 0, agents: [] }] });
  try {
    snap.current = cut("quit");
    render(<Shell />);
    await flush();
    expect(screen.getByText("window for none")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "offer for gamma" })).toBeInTheDocument();
    act(() => snap.report!(cut("stopped")));
    expect(screen.getByText("window for gamma")).toBeInTheDocument();
  } finally {
    window.history.replaceState(null, "", "/");
  }
});

test("Leave it stopped, in the team menu, leaves that team alone; stopped by a restart, its row says so", async () => {
  snap.current = SNAP([row("alpha", "a")], { cut_off: [{ team: "docs-site", cause: "mac_restart", live: 0, agents: [{ role: "b", was: "working", then: "carry_on", unsaved: true, problem: null }, { role: "c", was: "working", then: "carry_on", unsaved: false, problem: null }] }] });
  b.teamLeaveStopped.mockResolvedValue({});
  render(<Shell />);
  await flush();
  fireEvent.click(switcher());
  const group = screen.getByRole("group", { name: "docs-site, Stopped at restart" });
  expect(within(group).getAllByRole("menuitem").map((i) => i.textContent)).toEqual(["Bring the team back 2 agents go back to their conversations and edits.", "Start fresh", "Leave it stopped"]);
  fireEvent.click(within(group).getByRole("menuitem", { name: "Leave it stopped" }));
  await flush();
  expect(b.teamLeaveStopped).toHaveBeenCalledWith("docs-site");
  expect(b.teamBringBack).not.toHaveBeenCalledWith("docs-site");
  b.teamStartAgain.mockReset().mockResolvedValue({ team: "docs-site" });
  fireEvent.click(switcher());
  fireEvent.click(screen.getByRole("menuitem", { name: "Start fresh" }));
  await flush();
  expect(b.teamStartAgain).toHaveBeenCalledExactlyOnceWith("docs-site");
});

test("a team only partly back keeps its offer above the panel, not in the top bar", async () => {
  snap.current = SNAP([row("alpha", "a")], { cut_off: [{ team: "delta", cause: "quit", live: 1, agents: [] }] });
  render(<Shell />);
  await flush();
  expect(screen.getByRole("button", { name: "offer for delta" })).toBeInTheDocument();
  expect(switcher().textContent).toBe("alpha");
});

test("shows no offer from an older service", async () => { // its snapshot has no cut_off
  render(<Shell />);
  await flush();
  expect(screen.getByText("window for beta")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: /^offer for/ })).toBeNull();
});

test("a pick sticks while new teams appear, until that team stops", async () => {
  render(<Shell />);
  await flush();
  pick("gamma");
  expect(screen.getByText("window for gamma")).toBeInTheDocument();
  act(() => snap.report!(SNAP([row("alpha", "a", "blocked"), row("gamma", "c")])));
  expect(screen.getByText("window for gamma")).toBeInTheDocument();
  act(() => snap.report!(SNAP([row("alpha", "a", "blocked")])));
  expect(screen.getByText("window for alpha")).toBeInTheDocument();
});

test("a picked team whose agents have all finished stays shown, as stopped, until it goes", async () => {
  render(<Shell />);
  await flush();
  pick("gamma");
  act(() => snap.report!(SNAP([row("alpha", "a", "blocked"), row("gamma", "c", "idle", "finished")])));
  expect(screen.getByText("window for gamma")).toBeInTheDocument();
  act(() => snap.report!(SNAP([row("alpha", "a", "blocked")])));
  expect(screen.getByText("window for alpha")).toBeInTheDocument();
});

test("the This Mac menu lists found teams too, with what each is doing, then New team and Connect", async () => {
  snap.current = SNAP([row("alpha", "a", "blocked"), row("alpha", "b")], { found_teams: ["docs"] });
  render(<Shell />);
  await flush();
  fireEvent.click(switcher());
  const teams = screen.getAllByRole("menuitemradio");
  expect(teams.map(ticked)).toEqual(["✓alpha1 needs you", "docsOutside Assieme"]);
  expect(screen.getAllByRole("menuitem").map((i) => i.textContent)).toEqual(["Open in new window", "Open in new window", "Team brief…", "Add agent…", "Stop alpha…", "New team…⌘N", "Connect a machine…"]);
});

test("the team's own part: its name, Team brief, Add agent, Daily limits with today's use, and Stop", async () => {
  snap.current = SNAP([row("alpha", "a")], { found_teams: ["docs"] });
  b.briefGet.mockReturnValue(new Promise(() => {}));
  render(<Shell />);
  await flush();
  const own = (read?: string) => {
    if (read) fireEvent.click(screen.getByText(read));
    fireEvent.click(switcher());
    const rows = screen.getAllByRole("menuitem").map((i) => i.textContent).filter((t) => t !== "Open in new window");
    fireEvent.keyDown(document.activeElement!, { key: "Escape" });
    return rows;
  };
  expect(own("read the budget")).toEqual(["Team brief…", "Add agent…", "Daily limits…4.2M of 10M tokens", "Stop alpha…", "New team…⌘N", "Connect a machine…"]);
  expect(own("read a budget without a limit")[2]).toBe("Daily limits…4.2M tokens");
  fireEvent.click(switcher());
  expect([...document.querySelectorAll(".ui-menu-heading")].map((h) => h.textContent)).toEqual(["On This MacReady now", "alpha"]);
  fireEvent.click(screen.getByRole("menuitem", { name: "Team brief…" }));
  expect(await screen.findByRole("dialog", { name: "Team brief" })).toBeInTheDocument();
  fireEvent.keyDown(document.activeElement!, { key: "Escape" });
  pick("docs"); // Assieme only watches it: its limits are all there is to set
  expect(own("read the budget")).toEqual(["Daily limits…4.2M of 10M tokens", "New team…⌘N", "Connect a machine…"]);
});

test("Daily limits stays open, with what was typed, when the window moves to another team; Save goes to the team it was opened for", async () => {
  b.teamMap.mockResolvedValue({ team: "alpha", panes: [], done: [] });
  b.budgetSet.mockReset().mockResolvedValue({});
  render(<Shell />);
  await flush();
  pick("alpha");
  fireEvent.click(screen.getByText("read the budget"));
  fireEvent.click(switcher());
  fireEvent.click(screen.getByRole("menuitem", { name: /^Daily limits…/ }));
  await flush();
  expect(screen.getByText("window for alpha").closest(".shell-page")).toHaveAttribute("inert");
  fireEvent.click(screen.getByRole("button", { name: "The whole team 8M" }));
  fireEvent.click(screen.getByRole("menuitem", { name: "Other…" }));
  fireEvent.change(screen.getByRole("textbox", { name: /^The whole team/ }), { target: { value: "12" } });
  act(() => snap.report!(SNAP([row("beta", "b"), row("gamma", "c")]))); // alpha stopped
  expect(screen.queryByText("window for alpha")).toBeNull();
  fireEvent.click(screen.getByText("read a budget without a limit")); // the other team's, which warns at no share
  expect(screen.getByRole("button", { name: "Warn me at 80%" })).toBeInTheDocument(); // still the first team's numbers
  expect(screen.getByRole("textbox", { name: /^The whole team/ })).toHaveValue("12");
  expect(screen.getByText("read again 0")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  await flush();
  expect(b.budgetSet).toHaveBeenCalledWith("alpha", { "*": 12e6 }, "pause");
  expect(screen.queryByRole("dialog", { name: "Daily limits" })).toBeNull();
  expect(screen.getByText("read again 1")).toBeInTheDocument(); // the new limit shows at once
});

test("each team's hint: who needs you, then changes to review, then that it runs outside Assieme; else none", async () => {
  snap.current = SNAP([row("alpha", "a"), row("beta", "b"), row("gamma", "c")], { found_teams: ["docs", "notes"] });
  b.listTeams.mockResolvedValueOnce({ teams: [{ name: "alpha", agents: 1, need: 1, to_review: 2 }, { name: "beta", agents: 1, need: 0, to_review: 2 },
    { name: "gamma", agents: 1, need: 0, to_review: 0 }, { name: "docs", kind: "found", agents: 2, need: 0 }, { name: "notes", kind: "found", agents: 3, need: 1 }], found_agents: [] });
  render(<Shell />);
  await flush();
  fireEvent.click(switcher());
  expect(screen.getAllByRole("menuitemradio").map((x) => x.textContent)).toEqual(["alpha1 needs you", "beta2 changes to review", "gamma",
    "docsOutside Assieme", "notes1 needs you"]);
});

test("teams on another machine are grouped under it, after this Mac", async () => {
  snap.current = SNAP([{ ...row("ml", "x"), machine: "gpu-box", reachable: true } as ReturnType<typeof row>, row("alpha", "a")]);
  render(<Shell />);
  await flush();
  fireEvent.click(switcher());
  const groups = screen.getAllByRole("group");
  expect(groups.map((g) => g.getAttribute("aria-label"))).toEqual(["On This Mac", "On gpu-box"]);
  expect(groups[0].textContent).toContain("Ready now");
  expect(groups[1].textContent).toContain("Connected");
  expect(groups[1].textContent).toContain("Keeps working while this Mac sleeps");
});

test("Stop team asks first, from the window's menu or File's; keeping one agent running is the ivory key", async () => {
  const b = await import("./bridge") as unknown as { stopTeam: ReturnType<typeof vi.fn> };
  render(<Shell />);
  await flush();
  pressFile("onStopTeam");
  const sheet = screen.getByRole("dialog", { name: "Stop beta?" });
  expect(sheet.textContent).toContain("1 agent stops. Its work stays in its own copy, ready to review, and b’s question waits for you.");
  expect(screen.getByRole("button", { name: "Keep it running" }).className).toContain("primary");
  fireEvent.click(screen.getByRole("button", { name: "Keep it running" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  fireEvent.click(switcher());
  fireEvent.click(screen.getByRole("menuitem", { name: /Stop beta/ }));
  fireEvent.click(screen.getByRole("button", { name: "Stop team" }));
  await flush();
  expect(b.stopTeam).toHaveBeenCalledWith("beta");
});

test("File's stop items are greyed out until a team runs here, and under a sheet", async () => {
  snap.current = SNAP([]);
  const first = render(<Shell />);
  await flush();
  expect(b.stopMenu).toHaveBeenLastCalledWith(false, false);
  first.unmount();
  snap.current = SNAP([row("alpha", "a")]);
  render(<Shell />);
  await flush();
  expect(b.stopMenu).toHaveBeenLastCalledWith(true, true);
  pressFile("onStopTeam");
  expect(b.stopMenu).toHaveBeenLastCalledWith(false, false);
});

test("Stop All Teams… asks for every team on this Mac; one that can't be stopped stays on the sheet, with why", async () => {
  const listed = { teams: [{ name: "alpha", kind: "assieme", agents: 5, asking: ["planner"] }, { name: "beta", kind: "assieme", agents: 3, asking: [] },
    { name: "mine", kind: "found", agents: 2 }, { name: "ml", kind: "assieme", agents: 2, host: "gpu-box" }], found_agents: [] };
  b.listTeams.mockResolvedValueOnce(listed).mockResolvedValueOnce(listed); // the window's own poll, then the question
  b.stopTeam.mockImplementation((t: string) => (t === "alpha" ? Promise.reject(new Error("The service didn’t answer.")) : Promise.resolve({ stopped: 3 })));
  render(<Shell />);
  await flush();
  b.stopTeam.mockClear();
  pressFile("onStopAll");
  await flush();
  const sheet = screen.getByRole("dialog", { name: "Stop all teams on this Mac?" });
  expect(sheet.textContent).toContain("8 agents in alpha and beta stop. Their work and planner’s question are kept.");
  expect(sheet.textContent).toContain("ml keeps running on gpu-box.");
  expect(sheet.textContent).not.toContain("mine");
  expect(document.activeElement?.textContent).toBe("Keep them running");
  expect(b.stopTeam).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Stop all teams" }));
  await flush();
  expect(b.stopTeam.mock.calls).toEqual([["alpha"], ["beta"]]);
  expect(screen.getByRole("alert").textContent).toBe("alpha couldn’t be stopped. The service didn’t answer.");
  expect(sheet.textContent).toContain("5 agents in alpha stop.");
  b.stopTeam.mockReset().mockResolvedValue({ stopped: 5 });
  fireEvent.click(screen.getByRole("button", { name: "Try again" }));
  await flush();
  expect(b.stopTeam.mock.calls).toEqual([["alpha"]]);
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("who needs you comes from the service: a question it found counts though the terminal shows no prompt", async () => {
  snap.current = SNAP([row("alpha", "a"), row("beta", "b"), row("beta", "b2")]);
  b.listTeams.mockResolvedValueOnce({ teams: [{ name: "beta", need: 2, asking: ["b2"] }, { name: "alpha", need: 0, asking: [] }], found_agents: [] });
  render(<Shell />);
  await flush();
  pressFile("onStopTeam");
  expect(screen.getByRole("dialog", { name: "Stop beta?" }).textContent).toContain("2 agents stop. Their work stays in their own copies, ready to review, and b2’s question waits for you.");
  fireEvent.click(screen.getByRole("button", { name: "Keep them running" }));
  fireEvent.click(switcher());
  expect(screen.getByRole("menuitemradio", { name: /^beta/ }).textContent).toContain("2 need you"); // b is at its daily limit
});

test("the top bar is Add agent and the Settings gear; Team brief is in the team menu, and the musicians' mode in Settings", async () => {
  b.listTeams.mockResolvedValue({ teams: [], found_agents: [] });
  render(<Shell />);
  await flush();
  const bar = document.querySelector(".shell-actions")!;
  expect([...bar.querySelectorAll("button")].map((x) => x.textContent)).toEqual(["Add agent", ""]);
  expect(within(bar as HTMLElement).getByRole("button", { name: "Settings" })).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Team brief" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Appearance" })).toBeNull();
});

test("another team needs you: the switcher says so and its menu shows who; two teams are counted together", async () => {
  render(<Shell />);
  await flush();
  pick("alpha");
  expect(switcher().textContent).toBe("alphabeta needs you");
  fireEvent.click(screen.getByRole("button", { name: "Team: alpha, beta needs you" }));
  expect(screen.getAllByRole("menuitemradio").map(ticked)).toEqual(["✓alpha", "beta1 needs you", "gamma"]);
  fireEvent.keyDown(document.activeElement!, { key: "Escape" });
  act(() => snap.report!(SNAP([row("alpha", "a"), row("beta", "b", "blocked"), row("gamma", "c", "blocked"), row("gamma", "d", "blocked")])));
  expect(switcher().textContent).toBe("alpha2 teams need you");
  act(() => snap.report!(SNAP([row("alpha", "a"), row("beta", "b")])));
  expect(switcher().textContent).toBe("alpha");
});

test("one piece of news at a time: another team needs you, then a run that didn’t start, then a stopped team", () => {
  const cut = { team: "docs-site", cause: "quit" as const, live: 0, agents: [] };
  const failed = [{ name: "Update dependencies" }, { name: "Nightly review" }]; // newest first
  expect(slotOf(["ml-pipeline"], failed, [cut])).toEqual({ kind: "needs", text: "ml-pipeline needs you" });
  expect(slotOf(["ml-pipeline", "infra"], failed, [cut])?.text).toBe("2 teams need you");
  expect(slotOf([], failed, [cut])).toEqual({ kind: "failed", text: "Update dependencies didn’t start" });
  expect(slotOf([], [], [cut])).toEqual({ kind: "stopped", text: "docs-site stopped" });
  expect(slotOf([], [], [])).toBeNull();
});

test("a ready update stands beside the switcher, together with the news", async () => {
  b.updateState.mockResolvedValue({ state: "ready", version: "0.5.0" });
  onTestFinished(() => void b.updateState.mockResolvedValue({ state: "idle" }));
  render(<Shell />);
  await flush();
  pick("alpha");
  await flush(); // the notice reads the update state itself
  expect(switcher().textContent).toBe("alphabeta needs you");
  expect(screen.getByRole("button", { name: "Assieme 0.5.0 is ready" })).toBeInTheDocument();
});

test("the dot: another team has changes to review, said in words; news takes its place", async () => {
  snap.current = SNAP([row("alpha", "a"), row("docs-site", "b"), row("infra", "c")]);
  const teams = [{ name: "alpha", need: 0, to_review: 4 }, { name: "docs-site", need: 0, to_review: 2 }, { name: "infra", need: 0, to_review: 0 }];
  b.listTeams.mockResolvedValue({ teams, found_agents: [] });
  onTestFinished(() => void b.listTeams.mockResolvedValue({ teams: [], found_agents: [] }));
  const dot = () => switcher().querySelector(".dot");
  render(<Shell />);
  await flush();
  pick("alpha");
  expect(switcher().getAttribute("aria-label")).toBe("Team: alpha, docs-site has 2 changes to review");
  vi.useFakeTimers();
  onTestFinished(() => void vi.useRealTimers());
  const hovered = () => {
    fireEvent.pointerEnter(dot()!);
    act(() => void vi.advanceTimersByTime(300));
    const text = screen.getByRole("tooltip").textContent;
    fireEvent.pointerLeave(dot()!);
    act(() => void vi.advanceTimersByTime(100));
    return text;
  };
  expect(hovered()).toBe("docs-site has 2 changes to review");
  act(() => snap.report!(SNAP([row("alpha", "a"), row("docs-site", "b"), row("infra", "c")], { failed_schedules: [{ id: "s1", name: "Update dependencies" }] })));
  expect(dot()).toBeNull();
  expect(switcher().getAttribute("aria-label")).toBe("Team: alpha, Update dependencies didn’t start");
  pick("docs-site"); // alpha has changes of its own
  act(() => snap.report!(SNAP([row("alpha", "a"), row("docs-site", "b"), row("infra", "c")])));
  expect(hovered()).toBe("alpha has 4 changes to review");
});

test("a stopped team's changes to review: in the menu while another team runs, and its first review opens over that team", async () => {
  snap.current = SNAP([row("alpha", "a"), row("beta", "b")]);
  render(<Shell />);
  await flush();
  pick("alpha");
  fireEvent.click(switcher());
  expect(screen.queryByRole("group", { name: "Stopped" })).toBeNull(); // no heading without a team under it
  fireEvent.keyDown(document.activeElement!, { key: "Escape" });
  fireEvent.click(screen.getByText("read work to review"));
  expect(switcher().getAttribute("aria-label")).toBe("Team: alpha, payments-api, stopped, has 2 changes to review");
  expect(switcher().querySelector(".dot")).not.toBeNull();
  fireEvent.click(switcher());
  const item = within(screen.getByRole("group", { name: "Stopped" })).getAllByRole("menuitem"); // the teams that run are not in it
  expect(item.map((x) => x.textContent)).toEqual(["payments-api2 changes to review"]);
  leave.hold = true; // unsaved details ask first
  onTestFinished(() => { leave.hold = false; });
  fireEvent.click(item[0]);
  expect(leave.to).toEqual({ team: "payments-api", role: "tester", review: true });
  expect(screen.getByTestId("open-view").textContent).toBe("");
  act(() => leave.held!());
  expect(screen.getByText("window for alpha")).toBeInTheDocument();
  expect(screen.getByText("selected tester")).toBeInTheDocument();
  expect(screen.getByTestId("open-view").textContent).toBe("review");
  // it starts again: its row comes back among the teams that run
  act(() => snap.report!(SNAP([row("alpha", "a"), row("beta", "b")], { starting: [{ team: "payments-api", project: "/p", done: false, error: null, roles: [] }] as never })));
  fireEvent.click(switcher());
  expect(screen.queryByRole("group", { name: "Stopped" })).toBeNull();
  fireEvent.keyDown(document.activeElement!, { key: "Escape" });
  // cut off by a restart: it is offered back first, and not named twice
  act(() => snap.report!(SNAP([row("alpha", "a"), row("beta", "b")], { cut_off: [{ team: "payments-api", cause: "mac_restart", live: 0, agents: [] }] })));
  fireEvent.click(switcher());
  expect(screen.queryByRole("group", { name: "Stopped" })).toBeNull();
});

test("a team that stopped while it is shown, and a window without a team, show no Stopped group: their page lists the work", async () => {
  snap.current = SNAP([row("payments-api", "a"), row("alpha", "a"), row("beta", "b")]);
  render(<Shell />);
  await flush();
  pick("payments-api");
  fireEvent.click(screen.getByText("read work to review"));
  act(() => snap.report!(SNAP([{ ...row("payments-api", "a"), state: "exited" }, row("alpha", "a"), row("beta", "b")])));
  expect(screen.getByText("window for payments-api")).toBeInTheDocument();
  fireEvent.click(switcher());
  expect(screen.queryByRole("group", { name: "Stopped" })).toBeNull();
  fireEvent.keyDown(document.activeElement!, { key: "Escape" });
  act(() => snap.report!(SNAP([])));
  expect(screen.getByText("window for none")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "No team running" }));
  expect(screen.getByRole("menuitem", { name: /New team/ })).toBeInTheDocument();
  expect(screen.queryByRole("group", { name: "Stopped" })).toBeNull();
});

test("only a team on another machine names its machine", async () => {
  snap.current = SNAP([{ ...row("ml-pipeline", "x"), machine: "gpu-box", reachable: true } as ReturnType<typeof row>, row("alpha", "a")]);
  render(<Shell />);
  await flush();
  pick("ml-pipeline");
  expect(switcher().textContent).toBe("ml-pipelinegpu-box");
  expect(switcher().getAttribute("aria-label")).toBe("Team: ml-pipeline, gpu-box");
  pick("alpha");
  expect(switcher().textContent).toBe("alpha");
});

test("scheduled runs that didn’t start: the newest in the switcher, each in the menu, and a row opens Scheduled runs", async () => {
  snap.current = SNAP([row("alpha", "a")], { failed_schedules: [{ id: "s2", name: "Update dependencies" }, { id: "s1", name: "Nightly review" }] });
  render(<Shell />);
  await flush();
  expect(switcher().textContent).toBe("alphaUpdate dependencies didn’t start");
  fireEvent.click(switcher());
  fireEvent.click(screen.getByRole("menuitem", { name: "Nightly review didn’t start See why in Scheduled runs" }));
  expect(screen.getByText("settings screen at schedules")).toBeInTheDocument();
});

test("a notification about a run that didn’t start opens Scheduled runs, also while Settings is open on another page", async () => {
  render(<Shell />);
  await flush();
  act(() => settingsAsked("schedules"));
  expect(screen.getByText("settings screen at schedules")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "close settings" }));
  act(() => settingsAsked());
  expect(screen.getByText("settings screen")).toBeInTheDocument();
  act(() => settingsAsked("schedules"));
  expect(screen.getByText("settings screen at schedules")).toBeInTheDocument();
});

test("Undo ends at a time of day: tomorrow, 14:32", () => {
  const now = new Date(2026, 11, 21, 15, 0);
  expect(untilText(new Date(2026, 11, 22, 14, 32).toISOString(), now)).toBe("tomorrow, 14:32");
  expect(untilText(new Date(2026, 11, 21, 18, 5).toISOString(), now)).toBe("today, 18:05");
});

test("New team… in the team picker opens New team and keeps the team shown", async () => {
  snap.current = SNAP([row("alpha", "a")]);
  render(<Shell />);
  await flush();
  expect(switcher().closest("[inert]")).toBeNull();
  fireEvent.click(switcher());
  fireEvent.click(screen.getByRole("menuitem", { name: /New team/ }));
  expect(screen.getByText("new team screen")).toBeInTheDocument();
  expect(switcher().textContent).toContain("alpha");
  expect(switcher().closest("[inert]")).toBeTruthy(); // the window behind can't be reached
});

test("Start a team there opens New team on that machine, and the next New team is on this Mac again", async () => {
  snap.current = SNAP([row("alpha", "a")]);
  render(<Shell />);
  await flush();
  fireEvent.click(switcher());
  fireEvent.click(screen.getByRole("menuitem", { name: "Connect a machine…" }));
  fireEvent.click(screen.getByRole("button", { name: "start on gpu-box" }));
  expect(screen.getByText("new team screen on gpu-box")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "start on gpu-box" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "close new team" }));
  act(() => newTeamAsked());
  expect(screen.getByText("new team screen")).toBeInTheDocument();
});

test("New Team (⌘N) in the File menu opens New team", async () => {
  snap.current = SNAP([row("alpha", "a")]);
  render(<Shell />);
  await flush();
  act(() => newTeamAsked());
  expect(screen.getByText("new team screen")).toBeInTheDocument();
});

test("a team started in New team is shown once it is live, not before", async () => {
  snap.current = SNAP([row("alpha", "a")]);
  render(<Shell />);
  await flush();
  act(() => newTeamAsked());
  fireEvent.click(screen.getByText("start delta"));
  expect(b.setSetting).toHaveBeenCalledWith("first_run_done", true); // the next launch opens here, not on Welcome
  expect(screen.getByText("window for alpha")).toBeInTheDocument(); // not live yet: the window stays put
  expect(screen.getByText("asks for delta")).toBeInTheDocument(); // the poll in FirstRun runs now, not in up to 5 s
  act(() => snap.report!(SNAP([row("alpha", "a", "blocked"), row("delta", "builder")])));
  expect(screen.getByText("window for delta")).toBeInTheDocument();
});

test("the only team is opening until the service answers, never \"No team running\"", async () => {
  snap.current = SNAP([]);
  render(<Shell />);
  await flush();
  act(() => newTeamAsked());
  fireEvent.click(screen.getByText("start delta"));
  expect(screen.getByText("opening delta")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: /^Team: delta/ })).toBeInTheDocument();
  act(() => snap.report!(SNAP([]))); // the start is gone by then (it failed at once): no endless Opening
  expect(screen.queryByText("opening delta")).toBeNull();
  expect(screen.getByRole("button", { name: /^No team running/ })).toBeInTheDocument();
});

test("a started team shows as soon as its start is recorded, before its terminals exist", async () => {
  snap.current = SNAP([row("alpha", "a")]);
  render(<Shell />);
  await flush();
  act(() => newTeamAsked());
  fireEvent.click(screen.getByText("start delta"));
  act(() => snap.report!(SNAP([row("alpha", "a")], { starting: [{ team: "delta", project: "/p", done: false, error: null, roles: [] }] })));
  expect(screen.getByText("window for delta")).toBeInTheDocument();
});

test("found teams alone still open, and started teams come first", () => {
  expect(liveTeams(SNAP([], { found_teams: ["docs"] }))).toEqual({ names: ["docs"], neediest: "docs" });
  expect(liveTeams(SNAP([row("a", "x")], { found_teams: ["a", "docs"] })).names).toEqual(["a", "docs"]);
  // A scheduled run's team stays in the picker after its agents stop, so its Activity can still be read.
  expect(liveTeams(SNAP([row("a", "x")], { found_teams: ["docs"], scheduled_teams: ["nightly", "a"] })).names).toEqual(["a", "docs", "nightly"]);
});

test("Add agent is there for a team started in Assieme, not a found one", async () => {
  snap.current = SNAP([row("alpha", "a")], { found_teams: ["docs"] });
  render(<Shell />);
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "Add agent" }));
  expect(screen.getByText("add agent to alpha: a")).toBeInTheDocument();
  pick("docs");
  expect(screen.queryByRole("button", { name: "Add agent" })).toBeNull();
});

test("Settings opens from the gear and closes", async () => {
  render(<Shell />);
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "Settings" }));
  expect(screen.getByText("settings screen")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "close settings" }));
  expect(screen.queryByText("settings screen")).toBeNull();
});

test("Use Claude Code or Codex… opens Settings at the other apps", async () => {
  snap.current = SNAP([], { first_run_done: false });
  render(<Shell />);
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "Open my team" }));
  fireEvent.click(screen.getByRole("button", { name: "other apps" }));
  expect(screen.getByText("settings screen at apps")).toBeInTheDocument();
});

test("The gear opens Settings plain", async () => {
  snap.current = SNAP([], { first_run_done: false });
  render(<Shell />);
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "Open my team" }));
  fireEvent.click(screen.getByRole("button", { name: "Settings" }));
  expect(screen.getByText("settings screen")).toBeInTheDocument();
});

test("First run has its own Settings button, named so it can be found", async () => {
  snap.current = SNAP([], { first_run_done: false });
  render(<Shell />);
  await flush();
  expect(screen.getByText("first run screen")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Settings" }));
  expect(screen.getByText("settings screen")).toBeInTheDocument();
});

test("Settings… in the app menu opens Settings from any screen", async () => {
  snap.current = SNAP([], { first_run_done: false });
  render(<Shell />);
  await flush();
  act(() => settingsAsked());
  expect(screen.getByText("settings screen")).toBeInTheDocument();
});

test("no team at all still reaches the window", async () => {
  snap.current = SNAP([]);
  render(<Shell />);
  await flush();
  expect(screen.getByText("window for none")).toBeInTheDocument();
  expect(screen.getByText("No team running")).toBeInTheDocument(); // Paper "no team running"
  expect(document.querySelectorAll(".shell-actions button")).toHaveLength(1); // Settings only
  fireEvent.click(screen.getByRole("button", { name: "No team running" }));
  expect(screen.getAllByRole("menuitem").map((i) => i.textContent)).toEqual(["New team…⌘N", "Connect a machine…"]);
});

test("the empty window's New team button opens New team", async () => {
  snap.current = SNAP([]);
  render(<Shell />);
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "empty new team" }));
  expect(screen.getByText("new team screen")).toBeInTheDocument();
});

test("the team shown stays fixed while another team becomes neediest", async () => {
  snap.current = SNAP([row("alpha", "a"), row("beta", "b", "blocked")]);
  render(<Shell />);
  await flush();
  expect(screen.getByText("window for beta")).toBeInTheDocument();
  // Switching under the person would move focus, and typing, to another team's agent.
  act(() => snap.report!(SNAP([row("alpha", "a", "blocked"), row("alpha", "b", "blocked"), row("beta", "b", "blocked")])));
  expect(screen.getByText("window for beta")).toBeInTheDocument();
});

async function openReview() {
  render(<Shell />);
  await flush();
}

test("a merge returns to the window with the notice, and Undo reports back", async () => {
  b.reviewUndo.mockResolvedValue({ role: "builder-1", base: "main" });
  await openReview();
  fireEvent.click(screen.getByRole("button", { name: "merge" }));
  expect(screen.getByTestId("notice").textContent).toBe("Merged builder-1 into main. Undo stays in Activity until tomorrow, 14:32.");
  expect(screen.getByText("window for beta")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "notice ends after 10000" })).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Undo" }));
  await act(async () => {});
  expect(b.reviewUndo).toHaveBeenCalledWith("u1");
  expect(screen.getByTestId("notice").textContent).toBe("Undone. builder-1’s work is back, ready to review.");
});

test("a merge that committed the person's edits says that Undo reverses both, and which edits an undo kept", async () => {
  b.reviewUndo.mockResolvedValue({ role: "tester", base: "main", kept: ["retry.py"] });
  await openReview();
  fireEvent.click(screen.getByRole("button", { name: "merge, edits committed" }));
  expect(screen.getByTestId("notice").textContent).toBe("Committed your edits and merged tester into main. Undo reverses both.");
  expect([...screen.getByTestId("notice").querySelectorAll("code")].map((c) => c.textContent)).toEqual(["tester", "main"]);
  fireEvent.click(screen.getByRole("button", { name: "Undo" }));
  await act(async () => {});
  expect(screen.getByTestId("notice").textContent).toBe("Undone. tester’s work is back, ready to review. Your edits in retry.py are kept.");
});

test("an Undo that meets newer edits on the same lines says where, and does not say undone", async () => {
  b.reviewUndo.mockResolvedValue({ role: "tester", base: "main", clashes: [{ file: "retry.py", lines: [[41, 48]] }] });
  b.reviewShowLine.mockResolvedValue({});
  await openReview();
  fireEvent.click(screen.getByRole("button", { name: "merge, edits committed" }));
  fireEvent.click(screen.getByRole("button", { name: "Undo" }));
  await act(async () => {});
  expect(screen.getByRole("dialog", { name: "Not undone: your edits change the same lines" })).toBeInTheDocument();
  expect(screen.queryByTestId("notice")).toBeNull();
  expect(screen.getByRole("button", { name: "Show the lines" })).toHaveClass("ui-key-primary");
  fireEvent.click(screen.getByRole("button", { name: "Show the lines" }));
  await act(async () => {});
  expect(b.reviewShowLine).toHaveBeenCalledWith("beta", "retry.py", 41);
});

test("a refused Undo says why, and an archive problem is shown", async () => {
  b.reviewUndo.mockRejectedValue("main has moved on since the merge, so it can't be undone here.");
  await openReview();
  fireEvent.click(screen.getByRole("button", { name: "merge, archive fails" }));
  expect(screen.getByTestId("notice").textContent).toContain("Couldn't clean up its copy: locked");
  fireEvent.click(screen.getByRole("button", { name: "Undo" }));
  await act(async () => {});
  expect(screen.getByTestId("notice").textContent).toContain("moved on");
});

test("a discard returns with its notice, which goes by itself", async () => {
  await openReview();
  fireEvent.click(screen.getByRole("button", { name: "discard" }));
  expect(screen.getByTestId("notice").textContent).toBe("Discarded builder-1's work.");
  fireEvent.click(screen.getByRole("button", { name: "notice ends after 8000" }));
  expect(screen.queryByTestId("notice")).toBeNull();
});

test("a discard that keeps its undo row offers Undo, which brings the work back through Activity", async () => {
  b.activityUndo.mockResolvedValue({ ok: true, detail: "" });
  await openReview();
  fireEvent.click(screen.getByRole("button", { name: "discard, undo kept" }));
  expect(screen.getByTestId("notice").textContent).toBe("Discarded builder-1’s work. Undo stays in Activity until tomorrow, 14:32.");
  expect(screen.getByRole("button", { name: "notice ends after 10000" })).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Undo" }));
  await act(async () => {});
  expect(b.activityUndo).toHaveBeenCalledWith("a7");
  expect(screen.getByTestId("notice").textContent).toBe("Undone. builder-1’s work is back, ready to review.");
});

test("an assistant's draft opens in New team, once", async () => {
  b.windowIsCurrent.mockResolvedValue(true);
  b.takeDraft.mockReset();
  b.takeDraft.mockResolvedValue({ id: "d1", why: "small change" });
  snap.current = SNAP([], { draft: "d1" });
  render(<Shell />);
  await act(async () => {});
  expect(b.takeDraft).toHaveBeenCalledWith("d1");
  screen.getByText("new team screen, drafted: small change");
  b.takeDraft.mockResolvedValue(null); // the brain gave it away already
  fireEvent.click(screen.getByRole("button", { name: "close new team" }));
  await act(async () => {});
  expect(screen.queryByText(/new team screen/)).toBeNull();
});

test("a draft an assistant started from its session closes, and its team shows", async () => {
  b.windowIsCurrent.mockResolvedValue(true);
  b.takeDraft.mockReset();
  b.takeDraft.mockResolvedValue({ id: "d1", why: "small change", project: "/p/hand" });
  snap.current = SNAP([], { draft: "d1" });
  render(<Shell />);
  await act(async () => {});
  screen.getByText("new team screen, drafted: small change");
  b.takeDraft.mockResolvedValue(null);
  const start = (error: string | null) => ({ team: "hand", project: "/p/hand", done: !!error, error, roles: [] });
  // a start in that folder that failed leaves the draft to try again
  act(() => snap.report!(SNAP([], { starting: [start("no room")] })));
  await act(async () => {});
  screen.getByText("new team screen, drafted: small change");
  act(() => snap.report!(SNAP([row("hand", "a")], { starting: [start(null)] })));
  await act(async () => {});
  expect(screen.queryByText(/new team screen/)).toBeNull();
  expect(screen.getByText("window for hand")).toBeInTheDocument();
});

test("a link from the menu bar switches the team, then selects the agent or opens its review in the panel", async () => {
  render(<Shell />);
  await act(async () => {});
  expect(screen.getByText("window for beta")).toBeInTheDocument();
  await act(async () => opened({ team: "alpha", role: "a", view: "terminals" }));
  expect(screen.getByText("window for alpha")).toBeInTheDocument();
  expect(screen.getByText("selected a")).toBeInTheDocument();
  expect(screen.getByTestId("open-view").textContent).toBe("");
  await act(async () => opened({ team: "gamma", role: "c", view: "review" }));
  expect(screen.getByText("window for gamma")).toBeInTheDocument();
  expect(screen.getByTestId("open-view").textContent).toBe("review");
  expect(screen.queryByText(/^review of/)).toBeNull(); // no full-page review any more
});

test("Settings opens a scheduled run's review in the panel", async () => {
  render(<Shell />);
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "Settings" }));
  fireEvent.click(screen.getByRole("button", { name: "open nightly review" }));
  expect(screen.queryByText("settings screen")).toBeNull();
  expect(screen.getByText("selected r")).toBeInTheDocument();
  expect(screen.getByTestId("open-view").textContent).toBe("review");
});

test("notifications are asked for at Open my team, once; refused, the window offers macOS's settings", async () => {
  b.notificationsAsk.mockResolvedValue(false);
  snap.current = SNAP([], { first_run_done: false });
  render(<Shell />);
  await act(async () => {});
  expect(b.notificationsAsk).not.toHaveBeenCalled(); // not at launch
  fireEvent.click(screen.getByRole("button", { name: "Open my team" }));
  await act(async () => {});
  expect(b.notificationsAsk).toHaveBeenCalledTimes(1);
  screen.getByText("Notifications are off, so Assieme can’t tell you when an agent needs you.");
  fireEvent.click(screen.getByRole("button", { name: "Open notification settings" }));
  expect(b.notificationSettingsOpen).toHaveBeenCalled();
  b.notificationsAsk.mockResolvedValue(true);
});

test("a team opens in a new window", async () => {
  render(<Shell />);
  await flush();
  fireEvent.click(switcher());
  fireEvent.click(screen.getByRole("menuitem", { name: "Open gamma in new window" }));
  expect(b.windowNew).toHaveBeenCalledWith("gamma");
  expect(screen.getByText("window for beta")).toBeInTheDocument();
});

test("the window opens on the team in its address", async () => {
  window.history.replaceState(null, "", "/?team=gamma");
  try {
    render(<Shell />);
    await flush();
    expect(screen.getByText("window for gamma")).toBeInTheDocument();
    expect(b.windowShows).toHaveBeenLastCalledWith("gamma");
  } finally {
    window.history.replaceState(null, "", "/");
  }
});

test("a draft opens only in the window used last", async () => {
  b.takeDraft.mockReset();
  b.takeDraft.mockResolvedValue({ id: "d1", why: "small change" });
  b.windowIsCurrent.mockResolvedValue(false);
  snap.current = SNAP([], { draft: "d1" });
  render(<Shell />);
  await flush();
  expect(b.takeDraft).not.toHaveBeenCalled();
  b.windowIsCurrent.mockResolvedValue(true);
  act(() => snap.report!(SNAP([], { draft: "d1" })));
  await flush();
  expect(b.takeDraft).toHaveBeenCalledWith("d1");
});

test("a window keeps its team until the service answers", async () => {
  b.windowShows.mockClear();
  snap.current = null;
  render(<Shell />);
  await flush();
  expect(b.windowShows).not.toHaveBeenCalled();
  act(() => snap.report!(SNAP([row("alpha", "a")])));
  expect(b.windowShows).toHaveBeenLastCalledWith("alpha");
});

// Projects in folders (Paper "Projects in folders: the This Mac menu (16 Dec)")
const NW = (open = true, teams = ["alpha"]) => ({ folder: "Northwind", open, teams });
const withFolders = async (folders: object[]) => {
  b.getSettings.mockResolvedValue({ folders });
  render(<Shell />);
  await flush();
  fireEvent.click(switcher());
  await flush();
};
/** A row's text with "✓" for the tick its SVG draws when chosen. */
const ticked = (el: Element) => (el.getAttribute("aria-checked") === "true" ? "✓" : "") + el.textContent;
const menuRows = () => [...screen.getAllByRole("menu")[0].querySelectorAll<HTMLElement>(":scope [role^=menuitem]:not(.ui-menu-second)")]
  .filter((el) => !el.closest("[data-popover]")).map((el) => `${el.classList.contains("indent") ? "  " : ""}${ticked(el)}`);
const rowMenuOf = (name: RegExp, role = "menuitemradio") => {
  fireEvent.contextMenu(screen.getByRole(role, { name }));
  return screen.getAllByRole("menu")[1];
};
const openSubmenu = () => {
  fireEvent.click(screen.getByRole("menuitem", { name: "Move to folder" }));
  return screen.getAllByRole("menu")[2];
};

test("with no folders the menu is as before", async () => {
  await withFolders([]);
  expect(screen.getAllByRole("menuitemradio").map(ticked)).toEqual(["alpha", "✓beta1 needs you", "gamma"]);
  expect(screen.getByRole("menu").querySelectorAll("[aria-expanded]")).toHaveLength(0);
});

test("teams show inside an open folder and a closed folder shows its count and who needs you", async () => {
  snap.current = SNAP([row("alpha", "a"), row("beta", "b", "blocked"), row("gamma", "c"), row("delta", "d")]);
  await withFolders([NW(), { folder: "Side projects", open: false, teams: ["beta", "gamma", "delta"] }]);
  expect(menuRows()).toEqual(["Northwind", "  alpha", "Side projects3 teams · 1 needs you", "Team brief…", "Add agent…", "Stop beta…", "New team…⌘N", "Connect a machine…"]);
  expect(screen.getByRole("menuitem", { name: /^Northwind/ }).getAttribute("aria-expanded")).toBe("true");
});

test("a failed read keeps the last layout", async () => {
  await withFolders([NW()]);
  fireEvent.click(switcher());
  b.getSettings.mockRejectedValue(new Error("no answer"));
  fireEvent.click(switcher());
  await flush();
  expect(menuRows()[0]).toBe("Northwind");
});

test("the menu reads folders each time it opens", async () => {
  await withFolders([]);
  fireEvent.click(switcher());
  b.getSettings.mockResolvedValue({ folders: [NW(false)] });
  fireEvent.click(switcher());
  await flush();
  expect(menuRows().slice(0, 3)).toEqual(["Northwind1 team", "✓beta1 needs you", "gamma"]);
});

test("toggling a folder saves whether it is open", async () => {
  await withFolders([NW()]);
  fireEvent.click(screen.getByRole("menuitem", { name: /^Northwind/ }));
  await flush();
  expect(b.setSetting).toHaveBeenCalledWith("folders", [NW(false)]);
  expect(menuRows()[0]).toBe("Northwind1 team");
});

test("a team's row menu matches the frame", async () => {
  await withFolders([NW()]);
  let menu = rowMenuOf(/^alpha/);
  expect(menu.textContent).toBe("alphaOpen in new windowMove to folderRemove from folder");
  expect(within(menu).getByRole("menuitem", { name: "Move to folder" }).querySelector(".chevron")).not.toBeNull();
  expect(menu.querySelector("[role=separator]")).not.toBeNull();
  fireEvent.keyDown(document.activeElement!, { key: "Escape" });
  menu = rowMenuOf(/^gamma/);
  expect(menu.textContent).toBe("gammaOpen in new windowMove to folder");
  expect(within(menu).getByRole("menuitem", { name: "Move to folder" }).querySelector(".chevron")).not.toBeNull();
  fireEvent.click(screen.getByRole("menuitem", { name: "Open in new window" }));
  expect(b.windowNew).toHaveBeenCalledWith("gamma");
});

test("Move to folder moves a team and saves", async () => {
  await withFolders([NW()]);
  rowMenuOf(/^gamma/);
  const sub = openSubmenu();
  expect([...sub.querySelectorAll("[role^=menuitem]")].map((i) => i.textContent)).toEqual(["Northwind", "New folder…"]);
  fireEvent.click(screen.getByRole("menuitemradio", { name: "Northwind" }));
  await flush();
  expect(b.setSetting).toHaveBeenCalledWith("folders", [NW(true, ["alpha", "gamma"]), { team: "beta" }]);
  expect(screen.queryByRole("menu")).toBeNull();
});

test("Remove from folder puts the team after its folder", async () => {
  await withFolders([NW()]);
  rowMenuOf(/^alpha/);
  fireEvent.click(screen.getByRole("menuitem", { name: "Remove from folder" }));
  await flush();
  expect(b.setSetting).toHaveBeenCalledWith("folders", [{ team: "alpha" }, { team: "beta" }, { team: "gamma" }]);
});

test("New folder… asks for a name and refuses a duplicate", async () => {
  await withFolders([NW()]);
  rowMenuOf(/^beta/);
  openSubmenu();
  fireEvent.click(screen.getByRole("menuitem", { name: "New folder…" }));
  const field = screen.getByRole("textbox", { name: "Folder name" });
  fireEvent.change(field, { target: { value: " northwind " } });
  fireEvent.keyDown(field, { key: "Enter" });
  await flush();
  expect(screen.getByText("A folder with this name already exists.")).toBeInTheDocument();
  expect(b.setSetting).not.toHaveBeenCalled();
  fireEvent.change(field, { target: { value: " Clients " } });
  expect(screen.queryByText("A folder with this name already exists.")).toBeNull(); // typing clears the refusal
  fireEvent.keyDown(field, { key: "Enter" });
  await flush();
  expect(b.setSetting).toHaveBeenCalledWith("folders", [NW(), { folder: "Clients", open: true, teams: ["beta"] }, { team: "gamma" }]);
  expect(screen.queryByRole("menu")).toBeNull();
});

test("Rename folder… and Delete folder change the folder and save", async () => {
  await withFolders([NW()]);
  rowMenuOf(/^Northwind/, "menuitem");
  fireEvent.click(screen.getByRole("menuitem", { name: "Rename folder…" }));
  expect(screen.getAllByRole("menu")).toHaveLength(1);
  const field = screen.getByRole("textbox", { name: "Folder name" }) as HTMLInputElement;
  expect(field.value).toBe("Northwind");
  fireEvent.change(field, { target: { value: "Clients" } });
  fireEvent.keyDown(field, { key: "Enter" });
  await flush();
  expect(b.setSetting).toHaveBeenLastCalledWith("folders", [{ ...NW(), folder: "Clients" }]);
  await flush();
  expect(menuRows()[0]).toBe("Clients");
  rowMenuOf(/^Clients/, "menuitem");
  fireEvent.click(screen.getByRole("menuitem", { name: "Delete folder" }));
  await flush();
  expect(b.setSetting).toHaveBeenLastCalledWith("folders", [{ team: "alpha" }]);
});

test("a remote team's Move to folder lists only that machine's folders", async () => {
  const away = (team: string) => ({ ...row(team, "x"), machine: "gpu-box", reachable: true }) as ReturnType<typeof row>;
  snap.current = SNAP([row("alpha", "a"), away("ml"), away("ml2")]);
  await withFolders([NW(), { folder: "GPU", open: true, teams: ["ml"] }]);
  rowMenuOf(/^ml2/);
  const sub = openSubmenu();
  expect([...sub.querySelectorAll("[role^=menuitem]")].map((i) => i.textContent)).toEqual(["GPU", "New folder…"]);
});

test("two quick changes are saved in order", async () => {
  let answer: (v: object) => void = () => {};
  b.setSetting.mockImplementation(() => new Promise((r) => (answer = r)));
  await withFolders([NW()]);
  const folder = () => screen.getByRole("menuitem", { name: /^Northwind/ });
  fireEvent.click(folder());
  fireEvent.click(folder());
  await flush();
  expect(b.setSetting).toHaveBeenCalledTimes(1);
  await act(async () => answer({ folders: [NW(false)] }));
  expect(b.setSetting).toHaveBeenCalledTimes(2);
  expect(b.setSetting).toHaveBeenLastCalledWith("folders", [NW(true)]);
  expect(menuRows()[0]).toBe("Northwind"); // the first answer doesn't undo the second change
  await act(async () => answer({ folders: [NW(true)] }));
  expect(menuRows()[1]).toBe("  alpha");
});

test("a failed save shows a notice and reads the folders again", async () => {
  b.setSetting.mockRejectedValue(new Error("Assieme can't read its settings file."));
  await withFolders([NW()]);
  const reads = b.getSettings.mock.calls.length;
  fireEvent.click(screen.getByRole("menuitem", { name: /^Northwind/ }));
  await flush();
  expect(screen.getByTestId("notice").textContent).toBe("Assieme can't read its settings file.");
  expect(b.getSettings.mock.calls.length).toBe(reads + 1);
  expect(menuRows()[0]).toBe("Northwind");
});

// Reordering: Alt+arrow keys, and dragging a row (rows are 32 points tall, from the menu's top, in DOM order)
const rects = () => {
  const zero = { x: 0, y: 0, top: 0, left: 0, right: 0, bottom: 0, width: 0, height: 0, toJSON: () => ({}) };
  return vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
    if (this.matches(".ui-menu:not([data-popover]), .ui-menu-scroll")) return { ...zero, right: 360, bottom: 600, width: 360, height: 600 };
    const i = [...document.querySelectorAll("[data-reorder]")].indexOf(this);
    return i < 0 ? zero : { ...zero, top: i * 32, bottom: i * 32 + 32, right: 360, width: 360, height: 32, y: i * 32 };
  });
};
const rowOf = (name: RegExp) => screen.getByRole("menuitemradio", { name });
const press = (el: HTMLElement) => fireEvent.pointerDown(el, { clientX: 100, clientY: 10, button: 0, pointerId: 1 });
const list = () => document.querySelector<HTMLElement>("[data-reorder-list]")!;
const moveTo_ = (x: number, y: number) => fireEvent.pointerMove(list(), { clientX: x, clientY: y, pointerId: 1 });
const release = (x: number, y: number) => fireEvent.pointerUp(list(), { clientX: x, clientY: y, pointerId: 1 });

test("Alt+ArrowDown moves the focused team one place and saves", async () => {
  await withFolders([]);
  const alpha = rowOf(/^alpha/);
  alpha.focus();
  fireEvent.keyDown(alpha, { key: "ArrowDown", altKey: true });
  await flush();
  expect(b.setSetting).toHaveBeenCalledWith("folders", [{ team: "beta" }, { team: "alpha" }, { team: "gamma" }]);
  expect(document.activeElement).toBe(rowOf(/^alpha/));
  expect(screen.getAllByRole("menuitemradio").map((t) => t.textContent!.replace(/^✓/, "").replace(/\d.*/, ""))).toEqual(["beta", "alpha", "gamma"]);
});

test("Alt+ArrowUp on the first row does not save", async () => {
  await withFolders([]);
  const alpha = rowOf(/^alpha/);
  alpha.focus();
  fireEvent.keyDown(alpha, { key: "ArrowUp", altKey: true });
  await flush();
  expect(b.setSetting).not.toHaveBeenCalled();
  expect(document.activeElement).toBe(alpha);
});

test("a cancelled drag saves nothing", async () => {
  const spy = rects();
  await withFolders([]);
  press(rowOf(/^alpha/));
  moveTo_(100, 80); // over gamma
  expect(document.querySelector(".reorder-row.dragging")).not.toBeNull();
  fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
  expect(document.querySelector(".reorder-row.dragging")).toBeNull();
  release(100, 80);
  press(rowOf(/^alpha/));
  moveTo_(100, 80);
  release(500, 80); // outside the menu
  await flush();
  expect(b.setSetting).not.toHaveBeenCalled();
  expect(screen.getByRole("menu")).toBeInTheDocument();
  spy.mockRestore();
});

test("after a drag cancelled with Esc and released outside the list, the next click still selects a team", async () => {
  const spy = rects();
  await withFolders([]);
  press(rowOf(/^gamma/));
  moveTo_(100, 4);
  fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
  fireEvent.pointerUp(document.body, { pointerId: 1 });
  await act(() => new Promise((r) => setTimeout(r, 0)));
  fireEvent.click(rowOf(/^alpha/));
  await flush();
  expect(screen.getByText("window for alpha")).toBeInTheDocument();
  spy.mockRestore();
});

test("a drag finds rows where they are after the menu scrolls, and scrolls it near its edge", async () => {
  const spy = rects();
  await withFolders([]);
  const menu = document.querySelector<HTMLElement>(".ui-menu-scroll")!;
  let top = 0;
  Object.defineProperty(menu, "scrollTop", { configurable: true, get: () => top, set: (v: number) => (top = v) });
  Object.defineProperty(menu, "scrollHeight", { configurable: true, value: 900 }); // a menu taller than its 600 points
  Object.defineProperty(menu, "clientHeight", { configurable: true, value: 600 });
  press(rowOf(/^gamma/));
  moveTo_(100, 40);
  expect(document.querySelector(".reorder-row.drop-before")?.textContent).toContain("beta");
  top = 32; // the menu scrolled one row
  moveTo_(100, 40);
  expect(document.querySelector(".reorder-row.drop-before")?.textContent).toContain("gamma");
  moveTo_(100, 595); // near the menu's bottom edge
  expect(top).toBeGreaterThan(32);
  release(500, 8);
  spy.mockRestore();
});

test("a team held over the top of the first folder lands above it", async () => {
  const spy = rects();
  await withFolders([NW()]);
  press(rowOf(/^gamma/));
  moveTo_(100, 4); // the top quarter of Northwind, the first row
  expect(document.querySelector(".reorder-row.drop-before")?.textContent).toContain("Northwind");
  release(100, 4);
  await flush();
  expect(b.setSetting).toHaveBeenCalledWith("folders", [{ team: "gamma" }, NW(), { team: "beta" }]);
  spy.mockRestore();
});

test("an open folder's teams lift with it while it is dragged", async () => {
  const spy = rects();
  await withFolders([NW()]);
  press(screen.getByRole("menuitem", { name: /^Northwind/ }));
  moveTo_(100, 80);
  expect([...document.querySelectorAll<HTMLElement>(".reorder-row.dragging")].map((r) => r.dataset.reorder)).toEqual(["folder:Northwind", "team:alpha"]);
  release(500, 80);
  spy.mockRestore();
});

test("after a drop no row shows a hover highlight until the pointer moves", async () => {
  const spy = rects();
  await withFolders([]);
  press(rowOf(/^gamma/));
  moveTo_(100, 4);
  release(100, 4);
  expect(list().hasAttribute("data-settled")).toBe(true);
  moveTo_(100, 5);
  expect(list().hasAttribute("data-settled")).toBe(false);
  spy.mockRestore();
});

test("a drag into another machine's section is refused", async () => {
  const spy = rects();
  snap.current = SNAP([row("alpha", "a"), row("beta", "b"), { ...row("ml", "x"), machine: "gpu-box", reachable: true } as ReturnType<typeof row>]);
  await withFolders([]);
  press(rowOf(/^alpha/));
  moveTo_(100, 70); // over ml, the third row
  expect(document.querySelector(".drop-before, .drop-after, .drop-into")).toBeNull();
  release(100, 70);
  await flush();
  expect(b.setSetting).not.toHaveBeenCalled();
  spy.mockRestore();
});

test("a drag onto a folder moves the team into it, and the click that ends a drag keeps the menu open and selects no team", async () => {
  const spy = rects();
  await withFolders([NW()]);
  press(rowOf(/^gamma/));
  moveTo_(100, 16); // over Northwind, the first row
  expect(document.querySelector(".reorder-row.drop-into")?.textContent).toContain("Northwind");
  release(100, 16);
  fireEvent.click(rowOf(/^alpha/));
  await flush();
  expect(b.setSetting).toHaveBeenCalledWith("folders", [NW(true, ["alpha", "gamma"]), { team: "beta" }]);
  expect(screen.getByRole("menu")).toBeInTheDocument();
  expect(screen.getByText("window for beta")).toBeInTheDocument();
  spy.mockRestore();
});

test("a dragged row lifts in place, as the frame shows, so the row under the pointer stays in view", async () => {
  const spy = rects();
  await withFolders([NW()]);
  press(rowOf(/^gamma/));
  moveTo_(100, 16); // over Northwind, far from gamma's place
  expect(document.querySelector<HTMLElement>(".reorder-row.dragging")!.style.transform).toBe("translate(6px, -8px)");
  release(500, 16);
  spy.mockRestore();
});

test("dragging a team between rows shows where it lands and saves", async () => {
  const spy = rects();
  await withFolders([]);
  press(rowOf(/^gamma/));
  moveTo_(100, 4); // the top half of alpha
  expect(document.querySelector(".reorder-row.drop-before")?.textContent).toContain("alpha");
  moveTo_(100, 90); // the bottom half of gamma, the last row
  expect(document.querySelector(".reorder-row.drop-after")?.textContent).toContain("gamma");
  moveTo_(100, 4);
  release(100, 4);
  await flush();
  expect(b.setSetting).toHaveBeenCalledWith("folders", [{ team: "gamma" }, { team: "alpha" }, { team: "beta" }]);
  spy.mockRestore();
});

test("selecting text in the rename field does not drag the folder", async () => {
  const spy = rects();
  await withFolders([NW()]);
  rowMenuOf(/^Northwind/, "menuitem");
  fireEvent.click(screen.getByRole("menuitem", { name: "Rename folder…" }));
  const field = screen.getByRole("textbox", { name: "Folder name" });
  fireEvent.pointerDown(field, { clientX: 100, clientY: 10, button: 0, pointerId: 1 });
  moveTo_(100, 80);
  expect(document.querySelector(".reorder-row.dragging")).toBeNull();
  release(100, 80);
  await flush();
  expect(b.setSetting).not.toHaveBeenCalled();
  spy.mockRestore();
});

test("New folder… with the name of a folder hidden here moves the team into it", async () => {
  await withFolders([{ folder: "Work", open: true, teams: ["gone"] }]);
  rowMenuOf(/^beta/);
  openSubmenu();
  fireEvent.click(screen.getByRole("menuitem", { name: "New folder…" }));
  const field = screen.getByRole("textbox", { name: "Folder name" });
  fireEvent.change(field, { target: { value: "work" } });
  fireEvent.keyDown(field, { key: "Enter" });
  await flush();
  expect(b.setSetting).toHaveBeenCalledWith("folders", [{ folder: "Work", open: true, teams: ["gone", "beta"] }, { team: "alpha" }, { team: "gamma" }]);
});

test("no change is saved before the folders have been read once", async () => {
  b.getSettings.mockRejectedValue(new Error("no answer"));
  render(<Shell />);
  await flush();
  fireEvent.click(switcher());
  await flush();
  rowMenuOf(/^beta/);
  openSubmenu();
  fireEvent.click(screen.getByRole("menuitem", { name: "New folder…" }));
  const field = screen.getByRole("textbox", { name: "Folder name" });
  fireEvent.change(field, { target: { value: "Clients" } });
  const reads = b.getSettings.mock.calls.length;
  fireEvent.keyDown(field, { key: "Enter" });
  await flush();
  expect(b.setSetting).not.toHaveBeenCalled();
  expect(screen.getByTestId("notice").textContent).toBe("Assieme couldn’t read your folders, so it kept them as they are. Try again in a moment.");
  expect(b.getSettings.mock.calls.length).toBe(reads + 1);
});

test("Help › Getting started closes Settings, which would cover its card, and keeps an unfinished New team", async () => {
  render(<Shell />);
  await flush();
  act(() => settingsAsked());
  const help = () => fireEvent.click(screen.getByRole("button", { name: "help getting started" }));
  help();
  expect(screen.queryByText("settings screen")).toBeNull();
  act(() => newTeamAsked());
  help();
  expect(screen.getByText("new team screen")).toBeInTheDocument();
});

test("an undo acts on the team whose work it was, not on the one shown", async () => {
  b.reviewUndo.mockResolvedValue({ role: "writer", base: "main", clashes: [{ file: "a.md", lines: [[3, 4]] }] });
  b.reviewShowLine.mockResolvedValue({});
  await openReview();
  fireEvent.click(screen.getByRole("button", { name: "merge a stopped team's work" }));
  fireEvent.click(screen.getByRole("button", { name: "Undo" }));
  await act(async () => {});
  fireEvent.click(screen.getByRole("button", { name: "Show the lines" }));
  await act(async () => {});
  expect(b.reviewShowLine).toHaveBeenCalledWith("stopped-team", "a.md", 3);
});

test("an undone discard goes back to the team it was discarded from, also after another team was opened", async () => {
  b.activityUndo.mockResolvedValue({ clashes: [{ file: "a.md", lines: [[3, 4]] }] });
  b.reviewShowLine.mockReset().mockResolvedValue({});
  await openReview(); // beta
  fireEvent.click(screen.getByRole("button", { name: "discard, undo kept" }));
  pick("gamma");
  fireEvent.click(screen.getByRole("button", { name: "Undo" }));
  await act(async () => {});
  fireEvent.click(screen.getByRole("button", { name: "Show the lines" }));
  await act(async () => {});
  expect(b.reviewShowLine).toHaveBeenCalledWith("beta", "a.md", 3);
});

test("a merge refused after its review was left is said here, until it is closed", async () => {
  await openReview();
  act(() => { window.dispatchEvent(new CustomEvent("assieme-merge-refused", { detail: "`tester` was not merged. main has moved on." })); });
  expect(screen.getByTestId("notice").textContent).toBe("tester was not merged. main has moved on.");
});

test("a notification waits for the answer about unsaved changes", async () => {
  await openReview();
  leave.hold = true;
  onTestFinished(() => { leave.hold = false; leave.held = null; });
  act(() => opened({ team: "alpha", role: "a", view: null }));
  expect(screen.getByText("window for beta")).toBeInTheDocument();
  expect(leave.to).toEqual({ team: "alpha", role: "a", review: false });
  act(() => leave.held!());
  expect(screen.getByText("window for alpha")).toBeInTheDocument();
  expect(screen.getByText("selected a")).toBeInTheDocument();
});

/** Stops the team shown through its sheet; the window moves to another team that runs. */
async function stopBeta(bring_back = true) {
  b.recentTeams.mockResolvedValue({ teams: [{ name: "beta", bring_back, tasks_done: 0 }] });
  render(<Shell />);
  await flush();
  pressFile("onStopTeam");
  await flush();
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Stop team" })); });
  await flush();
}

test("a stopped team without its conversations is offered as Start fresh; refused, the notice stays, with the reason", async () => {
  b.teamStartAgain.mockReset().mockRejectedValue("The project folder isn’t there.");
  b.teamBringBack.mockReset();
  await stopBeta(false);
  fireEvent.click(screen.getByRole("button", { name: "Start fresh" }));
  await flush();
  expect(b.teamStartAgain).toHaveBeenCalledExactlyOnceWith("beta");
  expect(b.teamBringBack).not.toHaveBeenCalled();
  expect(screen.getAllByTestId("notice").map((n) => n.textContent)).toEqual(["beta stopped.", "The project folder isn’t there."]);
});

test("a schedule's team between its runs doesn't run: the stop sheet doesn't say it does, and the window doesn't move to it", async () => {
  snap.current = SNAP([row("beta", "b")], { scheduled_teams: ["nightly"] });
  render(<Shell />);
  await flush();
  pressFile("onStopTeam");
  await flush();
  expect(screen.getByRole("dialog").textContent).not.toContain("nightly");
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Stop team" })); });
  await flush();
  expect(screen.getByText("window for beta")).toBeInTheDocument();
  expect(screen.queryByTestId("notice")).toBeNull();
});

test("the notice of a stopped team goes once the team runs again", async () => {
  await stopBeta();
  expect(screen.getByTestId("notice").textContent).toBe("beta stopped.");
  const others = [row("alpha", "a"), row("gamma", "c")];
  act(() => snap.report!(SNAP(others)));
  expect(screen.getByTestId("notice").textContent).toBe("beta stopped.");
  act(() => snap.report!(SNAP([...others, row("beta", "b")])));
  expect(screen.queryByTestId("notice")).toBeNull();
});

test("after a stop the window waits for the answer about unsaved changes before it moves on", async () => {
  leave.hold = true;
  onTestFinished(() => { leave.hold = false; leave.held = null; });
  await stopBeta();
  expect(screen.getByText("window for beta")).toBeInTheDocument();
  expect(screen.queryByTestId("notice")).toBeNull(); // its own page says it
  await act(async () => leave.held!());
  expect(screen.getByText("window for alpha")).toBeInTheDocument();
});
