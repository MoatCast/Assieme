import { beforeEach, expect, test, vi } from "vitest";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...a: unknown[]) => invoke(...a),
  Channel: class {
    onmessage: (m: unknown) => void = () => {};
  },
}));

const dialogOpen = vi.fn();
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: (...a: unknown[]) => dialogOpen(...a) }));

type Drag = { payload: { type: string; paths?: string[]; position?: { x: number; y: number } } };
const page = vi.hoisted(() => ({ drag: (_: unknown): unknown => undefined }));
vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({
    scaleFactor: async () => 2,
    onDragDropEvent: async (f: (e: unknown) => unknown) => { page.drag = f; return () => {}; },
  }),
}));

const own = vi.hoisted(() => vi.fn(async () => () => {}));
const any = vi.hoisted(() => vi.fn(async () => () => {}));
vi.mock("@tauri-apps/api/webviewWindow", () => ({ getCurrentWebviewWindow: () => ({ label: "main", listen: own }) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: any }));

import * as bridge from "./bridge";

beforeEach(() => {
  invoke.mockReset();
});

test("snapshot passes method name", async () => {
  invoke.mockResolvedValue({ teams: [] });
  await bridge.snapshot();
  expect(invoke).toHaveBeenCalledWith("brain_call", { method: "brain.snapshot", params: {} });
});

test("openTerminal streams bytes and routes input, resize and close to its id", async () => {
  invoke.mockResolvedValueOnce(7);
  const got: Uint8Array[] = [];
  const h = await bridge.openTerminal("t3", 100, 30, true, (b) => got.push(b), () => {});
  const args = invoke.mock.calls[0][1];
  expect(invoke.mock.calls[0][0]).toBe("terminal_open");
  expect([args.address, args.cols, args.rows, args.observe]).toEqual(["t3", 100, 30, true]);
  args.onData.onmessage(new Uint8Array([104, 105]).buffer);
  expect(Array.from(got[0])).toEqual([104, 105]);
  await h.input("hi");
  expect(invoke).toHaveBeenLastCalledWith("terminal_input", { id: 7, data: [104, 105] });
  await h.resize(120, 40);
  expect(invoke).toHaveBeenLastCalledWith("terminal_resize", { id: 7, cols: 120, rows: 40 });
  await h.close();
  expect(invoke).toHaveBeenLastCalledWith("terminal_close", { id: 7 });
});

test("typed input is sent one call at a time, in order, each keystroke on its own", async () => {
  invoke.mockResolvedValueOnce(7);
  const h = await bridge.openTerminal("t3", 100, 30, false, () => {}, () => {});
  const calls: { data: number[]; done: () => void }[] = [];
  invoke.mockImplementation((_cmd: string, a?: { data: number[] }) => new Promise<void>((done) => calls.push({ data: a?.data ?? [], done })));
  const sent = [h.input("h")];
  await vi.waitFor(() => expect(calls).toHaveLength(1));
  sent.push(h.input("\x1b"), h.input("i")); // Esc, then a letter: sent together they read as Alt+i
  await new Promise((r) => setTimeout(r, 10));
  expect(calls).toHaveLength(1); // the rest wait: two calls in flight can reach the terminal in either order
  for (let n = 0; n < 3; n++) {
    await vi.waitFor(() => expect(calls.length).toBeGreaterThan(n));
    calls[n].done();
  }
  await Promise.all(sent);
  expect(calls.map((c) => new TextDecoder().decode(new Uint8Array(c.data)))).toEqual(["h", "\x1b", "i"]);
});

test("readTerminal names the session", async () => {
  invoke.mockResolvedValue({ text: "text" });
  expect(await bridge.readTerminal("default", "t1")).toEqual({ text: "text" });
  expect(invoke).toHaveBeenCalledWith("terminal_read", { session: "default", address: "t1" });
});

test("the last screen of an agent started outside Assieme is read from its log", async () => {
  invoke.mockResolvedValue({ text: "> Add a search" });
  expect(await bridge.readTerminal("default", "log:app")).toEqual({ text: "> Add a search" });
  expect(invoke).toHaveBeenCalledWith("brain_call", { method: "agent.log_screen", params: { address: "log:app" } });
});

test("suggestTeam waits up to 3 minutes; other calls keep the default", async () => {
  invoke.mockResolvedValue({ roles: [], why: "" });
  const a = { project: "/p", size: "feature", review: "every", budget: "lean" };
  await bridge.suggestTeam(a);
  expect(invoke).toHaveBeenLastCalledWith("brain_call", { method: "team.suggest", params: a, timeoutS: 180 });
  const form = { project: "/p", task: "t", roles: [], practices: {} };
  await bridge.startTeam(form);
  expect(invoke).toHaveBeenLastCalledWith("brain_call", { method: "team.start", params: form, timeoutS: 120 });
  await bridge.checkProject("/p");
  expect(invoke).toHaveBeenLastCalledWith("brain_call", { method: "project.check", params: { path: "/p" } });
  await bridge.teamPresets();
  expect(invoke).toHaveBeenLastCalledWith("brain_call", { method: "team.presets", params: {} });
});

test("pickFolder asks for one folder", async () => {
  dialogOpen.mockResolvedValue("/Users/me/shop");
  expect(await bridge.pickFolder()).toBe("/Users/me/shop");
  expect(dialogOpen).toHaveBeenCalledWith({ directory: true, multiple: false });
  dialogOpen.mockResolvedValue(null);
  expect(await bridge.pickFolder()).toBeNull();
});

test("fieldOf splits the brain's field from its message", () => {
  expect(bridge.fieldOf("role:1: Names use x")).toEqual({ field: "role:1", message: "Names use x" });
  expect(bridge.fieldOf("project: Not git")).toEqual({ field: "project", message: "Not git" });
  expect(bridge.fieldOf("suggest: Couldn't")).toEqual({ field: "suggest", message: "Couldn't" });
  expect(bridge.fieldOf("no method 'x'")).toEqual({ field: "start", message: "no method 'x'" });
  expect(bridge.fieldOf(new Error("roles: Add at least one agent."))).toEqual({ field: "roles", message: "Add at least one agent." });
});

test("teamView and paneAct call the brain", async () => {
  invoke.mockResolvedValue({ team: "shop", panes: [], strip: [] });
  await bridge.teamView("shop");
  expect(invoke).toHaveBeenLastCalledWith("brain_call", { method: "team.view", params: { team: "shop" } });
  const a = { team: "shop", role: "planner", fix: "f1", button: "b2" };
  await bridge.paneAct(a);
  expect(invoke).toHaveBeenLastCalledWith("brain_call", { method: "pane.act", params: a });
});

test("setup calls use the brain's method names and arguments", async () => {
  invoke.mockResolvedValue({});
  const calls: [() => unknown, string, object][] = [
    [() => bridge.setupStatus(), "setup.status", {}], [() => bridge.setupCommands(), "setup.commands", {}],
    [() => bridge.installTools(), "setup.install_tools", {}],
    [() => bridge.installAgent("codex"), "setup.install_agent", { agent: "codex" }],
    [() => bridge.signinAgent("claude"), "setup.signin_agent", { agent: "claude" }],
    [() => bridge.terminalState("t9"), "setup.terminal_state", { address: "t9" }],
    [() => bridge.terminalHasFiles("t9", ["a.ts"]), "terminal.has_files", { terminal: "t9", paths: ["a.ts"] }],
    [() => bridge.terminalOpenFile("t9", "a.ts", 4), "terminal.open_file", { terminal: "t9", path: "a.ts", line: 4 }],
    [() => bridge.installStop("t9"), "setup.install_stop", { address: "t9" }],
  ];
  for (const [call, method, params] of calls) {
    await call();
    expect(invoke).toHaveBeenLastCalledWith("brain_call", { method, params });
  }
});

test("the new brain calls use the brain's method names", async () => {
  const { activityList, agentDetail, listTeams, quietPairs, quietSet, setGroups, setSetting, stopTeam, teamMap, getSettings } = bridge;
  invoke.mockResolvedValue({});
  const calls: [() => unknown, string, object][] = [
    [() => agentDetail("t", "r"), "agent.detail", { team: "t", role: "r" }],
    [() => stopTeam("t"), "team.stop", { team: "t" }],
    [() => listTeams(), "teams.list", {}], [() => activityList("t", "you"), "activity.list", { team: "t", filter: "you" }],
    [() => getSettings(), "settings.get", {}],
    [() => setSetting("k", 1), "settings.set", { key: "k", value: 1 }], [() => quietPairs("t"), "quiet.pairs", { team: "t" }],
    [() => quietSet({ from_cwd: "a", to_cwd: "b", label: "l", on: true }), "quiet.set", { from_cwd: "a", to_cwd: "b", label: "l", on: true }],
    [() => setGroups({ a: "b" }), "groups.set", { groups: { a: "b" } }],
  ];
  for (const [call, method, params] of calls) {
    await call();
    expect(invoke).toHaveBeenLastCalledWith("brain_call", { method, params });
  }
  await teamMap("t"); // waits longer: a busy Mac has taken 32 s to answer
  expect(invoke).toHaveBeenLastCalledWith("brain_call", { method: "team.map", params: { team: "t" }, timeoutS: 60 });
});

test("one call reaches the brain, and a task with notes waits longer for it", async () => {
  invoke.mockResolvedValue({});
  await bridge.boardAdd("t", "Fix it", null);
  expect(invoke).toHaveBeenLastCalledWith("brain_call", { method: "board.add", params: { team: "t", title: "Fix it", role: null } });
  await bridge.boardAdd("t", "Fix it", "b", "see x.py");
  expect(invoke).toHaveBeenLastCalledWith("brain_call", { method: "board.add", params: { team: "t", title: "Fix it", role: "b", note: "see x.py" }, timeoutS: 40 });
  await bridge.boardAdd("t", "Fix: it", "b", "see x.py", 3);
  expect(invoke).toHaveBeenLastCalledWith("brain_call", { method: "board.add", params: { team: "t", title: "Fix: it", role: "b", note: "see x.py", finding: 3 }, timeoutS: 40 });
});

test("the findings calls use the brain's method names", async () => {
  invoke.mockResolvedValue({});
  const calls: [() => unknown, string, object, number?][] = [
    [() => bridge.findingsList("t"), "findings.list", { team: "t" }, 60], // reads the agents' copies from git, as the Board does
    [() => bridge.findingIgnore("t", 2, true), "findings.ignore", { team: "t", id: 2, on: true }],
    [() => bridge.findingStep("t", 2, 0), "findings.step", { team: "t", id: 2, check: 0 }],
  ];
  for (const [call, method, params, timeoutS] of calls) {
    await call();
    expect(invoke).toHaveBeenLastCalledWith("brain_call", { method, params, ...(timeoutS ? { timeoutS } : {}) });
  }
});

test("an action the background service lacks is recognised, as the plain text the bridge rejects with or as an Error", () => {
  expect(bridge.isNotAvailableYet("no method team.timeline")).toBe(true);
  expect(bridge.isNotAvailableYet(new Error("Not ported yet: team.timeline"))).toBe(true);
  expect(bridge.isNotAvailableYet("cannot reach the socket")).toBe(false);
});

test("the wave 1 calls use the brain's method names", async () => {
  invoke.mockResolvedValue({});
  const calls: [() => unknown, string, object][] = [
    [() => bridge.agentStop("t", "r"), "agent.stop", { team: "t", role: "r" }],
    [() => bridge.queueStartNow("t", "r"), "queue.start_now", { team: "t", role: "r" }],
    [() => bridge.fixStop("t", "r"), "fix.stop", { team: "t", role: "r" }],
    [() => bridge.answerUndo("held-1"), "answer.undo", { id: "held-1" }],
    [() => bridge.agentSignin("t", "r"), "agent.signin", { team: "t", role: "r" }],
    [() => bridge.agentWork("t", "r"), "agent.work", { team: "t", role: "r" }],
    [() => bridge.signinOutcome("codex", "a1"), "setup.signin_outcome", { agent: "codex", address: "a1" }],
  ];
  for (const [call, method, params] of calls) {
    await call();
    expect(invoke).toHaveBeenLastCalledWith("brain_call", { method, params });
  }
  await bridge.agentHint("t", "r", "x");
  expect(invoke).toHaveBeenLastCalledWith("brain_call", { method: "agent.hint", params: { team: "t", role: "r", text: "x" }, timeoutS: 40 });
});

test("isNotAvailableYet also knows an older service's answer, and nothing else", () => {
  expect(bridge.isNotAvailableYet(new Error("no method 'fix.stop'"))).toBe(true);
  expect(bridge.isNotAvailableYet("Not ported yet: fix.stop.")).toBe(true);
  expect(bridge.isNotAvailableYet(new Error("Couldn't reach the agent."))).toBe(false);
});

test("the 21 Dec contract uses the brain's method names", async () => {
  invoke.mockResolvedValue({});
  const calls: [() => unknown, string, object, number?][] = [
    [() => bridge.stopTeam("t", true), "team.stop", { team: "t", force: true }],
    [() => bridge.activityList("t", "agent", "b"), "activity.list", { team: "t", filter: "agent", agent: "b" }],
    [() => bridge.briefAnswer("t", "d1", "Main"), "brief.answer", { team: "t", id: "d1", answer: "Main" }],
    [() => bridge.teamBringIn("notes"), "team.bring_in", { team: "notes", stop_old: true }, 180],
    [() => bridge.reviewFolderEdits("t", "r"), "review.folder_edits", { team: "t", role: "r" }],
    [() => bridge.remoteTrustHost("box", "SHA256:x"), "remote.trust_host", { target: "box", fingerprint: "SHA256:x" }, 30],
    [() => bridge.installProgress("a1"), "setup.install_progress", { address: "a1" }],
    [() => bridge.agentBringIn("t5"), "agent.bring_in", { name: "t5", stop_old: true }, 180],
    [() => bridge.logsClear(), "logs.clear", {}],
    [() => bridge.scheduleSeen(), "schedule.seen", {}],
    [() => bridge.reviewerPair("192.0.2.1:1234", "k"), "reviewer.pair", { address: "192.0.2.1:1234", key: "k" }, 30],
    [() => bridge.reviewerPair("192.0.2.1:1234", "k", "qwen"), "reviewer.pair", { address: "192.0.2.1:1234", key: "k", model: "qwen" }, 30],
    [() => bridge.reviewerWrong("t", "r", "abc", "tests_pass", "matches", 80), "reviewer.wrong",
      { team: "t", role: "r", tip: "abc", line: "tests_pass", mark: "matches", row: 80 }],
    [() => bridge.reviewerWrong("t", "r", "abc", "tests_pass", "matches", 80, true), "reviewer.wrong",
      { team: "t", role: "r", tip: "abc", line: "tests_pass", mark: "matches", row: 80, undo: true }],
  ];
  for (const [call, method, params, timeoutS] of calls) {
    await call();
    expect(invoke).toHaveBeenLastCalledWith("brain_call", { method, params, ...(timeoutS ? { timeoutS } : {}) });
  }
});

test("teamsByMachine groups running teams by machine and adds this Mac's stopped ones", async () => {
  invoke.mockImplementation((_cmd: string, a?: { method: string }) => Promise.resolve(({
    "teams.list": { teams: [
      { name: "shop", kind: "assieme", agents: 3, need: 1 },
      { name: "docs", kind: "assieme", agents: 2, machine: "build-server", reachable: true },
      { name: "mine", kind: "found", agents: 1 },
    ], found_agents: [] },
    "remote.machines": [{ name: "build-server", target: "b", state: "connected" }],
    "teams.recent": { teams: [{ name: "old", project: "/p", task: "", stopped_at: "14:20", minutes: 5, tasks_done: 1 }] },
  } as Record<string, unknown>)[a?.method ?? ""]));
  const { machines } = await bridge.teamsByMachine();
  expect(machines).toEqual([
    { machine: null, label: "This Mac", reachable: true, teams: [
      { name: "shop", running: true, agents: 3, need: 1 }, { name: "old", running: false, agents: 0, need: 0 }] },
    { machine: "build-server", label: "build-server", reachable: true, teams: [{ name: "docs", running: true, agents: 2, need: 0 }] },
  ]);
});

test("the setup and settings calls use the brain's method names", async () => {
  invoke.mockResolvedValue({});
  const role = { name: "b", kind: "builder" };
  const calls: [() => unknown, string, object][] = [
    [() => bridge.projectBoard("/p"), "board.for_project", { project: "/p" }],
    [() => bridge.keepAwake(true), "settings.set", { key: "keep_awake", value: true }],
    [() => bridge.budgetWarnAt("t", 80), "budget.warn_at", { team: "t", percent: 80 }],
  ];
  for (const [call, method, params] of calls) {
    await call();
    expect(invoke).toHaveBeenLastCalledWith("brain_call", { method, params });
  }
  await bridge.addAgentWith("t", role, "Fix it", { tools_off: ["x"], tools_new: false });
  expect(invoke).toHaveBeenLastCalledWith("brain_call", { method: "team.add_agent",
    params: { team: "t", role: { ...role, tools_off: ["x"], tools_new: false }, task: "Fix it" }, timeoutS: 120 });
  await bridge.diagnostics();
  expect(invoke).toHaveBeenLastCalledWith("diagnostics");
  await bridge.loginItemsOpen();
  expect(invoke).toHaveBeenLastCalledWith("login_items_open");
});

test("a drop is reported in the page's own points, zoomed or not, and only once it lands", async () => {
  const run = vi.fn();
  await bridge.onFileDrop(run);
  const drag = (type: string) => page.drag({ payload: { type, paths: ["/a.png"], position: { x: 300, y: 150 } } } satisfies Drag);
  vi.stubGlobal("devicePixelRatio", 2);
  await drag("enter");
  await drag("over");
  expect(run).not.toHaveBeenCalled();
  await drag("drop");
  expect(run).toHaveBeenLastCalledWith(["/a.png"], 300, 150);
  vi.stubGlobal("devicePixelRatio", 3); // ⌘+ to 150%
  await drag("drop");
  expect(run).toHaveBeenLastCalledWith(["/a.png"], 200, 100);
  vi.unstubAllGlobals();
});

test("menu commands reach one window", async () => {
  const each = [bridge.onOpen, bridge.onOpenSettings, bridge.onNewTeam, bridge.onPalette, bridge.onStopTeam, bridge.onStopAll];
  for (const on of each) await on(() => {});
  expect(own.mock.calls.map((c) => (c as unknown[])[0])).toEqual(["assieme-open", "assieme-settings", "assieme-new-team", "assieme-palette", "assieme-stop-team", "assieme-stop-all"]);
  expect(any).not.toHaveBeenCalled();
});

test("Settings opens at Scheduled runs only when asked", async () => {
  const run = vi.fn();
  await bridge.onOpenSettings(run);
  const press = (own.mock.calls[own.mock.calls.length - 1] as unknown as [string, (e: { payload: unknown }) => void])[1];
  press({ payload: "schedules" });
  expect(run).toHaveBeenLastCalledWith("schedules");
  for (const payload of [null, "general"]) {
    press({ payload });
    expect(run).toHaveBeenLastCalledWith(undefined);
  }
});

test("a role change sends only what changed", async () => {
  invoke.mockResolvedValue({ ok: true, id: "c1", when: "now", new_conversation: false });
  await bridge.agentSetRole("shop", "planner", { level: "safe" });
  expect(invoke).toHaveBeenLastCalledWith("brain_call", { method: "agent.set_role", params: { team: "shop", role: "planner", level: "safe" } });
});

test("a team comes back whole, or one agent of it", async () => {
  invoke.mockResolvedValue({ team: "shop" });
  const sent = () => JSON.parse(JSON.stringify(invoke.mock.calls[invoke.mock.calls.length - 1][1])).params;
  await bridge.teamBringBack("shop");
  expect(sent()).toEqual({ team: "shop" });
  await bridge.teamBringBack("shop", "planner");
  expect(sent()).toEqual({ team: "shop", role: "planner" });
  await bridge.teamSwitchBack("shop", "builder-1");
  expect(invoke).toHaveBeenLastCalledWith("brain_call", { method: "team.switch_back", params: { team: "shop", role: "builder-1" }, timeoutS: 120 });
});

test("a terminal is taken only when asked, and its window hears where it shows", async () => {
  invoke.mockResolvedValue(7);
  await bridge.openTerminal("t3", 100, 30, false, () => {}, () => {});
  expect(invoke.mock.calls[0][1]).toMatchObject({ address: "t3", take: false });
  await bridge.openTerminal("t3", 100, 30, false, () => {}, () => {}, true);
  expect(invoke.mock.calls[1][1]).toMatchObject({ take: true });
  await bridge.terminalGo("t3");
  expect(invoke).toHaveBeenLastCalledWith("terminal_go", { address: "t3" });

  const heard: string[] = [];
  await bridge.onTerminalShown("t3", (where) => heard.push(where));
  const [name, run] = any.mock.calls[any.mock.calls.length - 1] as unknown as [string, (e: { payload: { address: string; by: string | null } }) => void];
  expect(name).toBe("terminal-shown");
  run({ payload: { address: "t3", by: "main" } });
  run({ payload: { address: "t3", by: "agent-1" } });
  run({ payload: { address: "t3", by: null } });
  run({ payload: { address: "t4", by: "agent-1" } });
  expect(heard).toEqual(["here", "elsewhere", "free"]);
});

test("saving a folder names the files left out, or leaves all of them out", async () => {
  invoke.mockResolvedValue({ ok: true });
  const sent = () => invoke.mock.lastCall![1];
  await bridge.folderSave("/p");
  expect(sent()).toMatchObject({ method: "setup.folder_save", params: { project: "/p" } });
  await bridge.folderSave("/p", { without: ["a.py"] });
  expect(sent().params).toEqual({ project: "/p", without: ["a.py"] });
  await bridge.folderSave("/p", { leaveOut: true });
  expect(sent().params).toEqual({ project: "/p", leave_out: true });
});

test("the calls that commit, merge and undo wait as long as the service may take", async () => {
  invoke.mockResolvedValue({});
  const calls: [() => unknown, string, object, number | undefined][] = [
    [() => bridge.reviewMerge("t", "r", "abc", false), "review.merge", { team: "t", role: "r", tip: "abc", force: false }, 5530],
    [() => bridge.reviewMerge("t", "r", "abc", true, ["a.py"]), "review.merge", { team: "t", role: "r", tip: "abc", force: true, commit_edits: ["a.py"] }, 5530],
    [() => bridge.reviewMergeStep("t", "r"), "review.merge_step", { team: "t", role: "r" }, undefined],
    [() => bridge.reviewMergeStop("t", "r"), "review.merge_stop", { team: "t", role: "r" }, 30],
    [() => bridge.reviewResolve("t", "r"), "review.ask", { team: "t", role: "r", conflicts: true }, 90],
    [() => bridge.reviewResolve("t", "r", true), "review.ask", { team: "t", role: "r", conflicts: true, mine: true }, 90],
    [() => bridge.reviewCommitUnsaved("t", "r", "abc"), "review.commit_unsaved", { team: "t", role: "r", tip: "abc" }, 60],
    [() => bridge.reviewShowLine("t", "a.py", 41), "review.show_line", { team: "t", path: "a.py", line: 41 }, undefined],
    [() => bridge.activityUndo("i"), "activity.undo", { id: "i" }, 60],
  ];
  for (const [call, method, params, timeoutS] of calls) {
    await call();
    expect(invoke).toHaveBeenLastCalledWith("brain_call", { method, params, ...(timeoutS ? { timeoutS } : {}) });
  }
});
