import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

const pushed = vi.hoisted(() => ({ run: (_: unknown) => {}, quit: () => {} }));
const b = vi.hoisted(() => ({
  menuState: vi.fn(), menuHide: vi.fn(() => Promise.resolve()), paneAct: vi.fn(), windowOpen: vi.fn(), menuFit: vi.fn(() => Promise.resolve()),
  notificationsOff: vi.fn(() => Promise.resolve(false)), notificationSettingsOpen: vi.fn(() => Promise.resolve()),
  notificationsPause: vi.fn(), notificationsResume: vi.fn(),
  quitCheck: vi.fn(), quitApp: vi.fn(() => Promise.resolve()), serviceInstall: vi.fn(() => Promise.resolve()), quitSheet: vi.fn(() => Promise.resolve()),
  activityList: vi.fn((..._: unknown[]) => Promise.resolve({ rows: [] as unknown[] })),
  teamsByMachine: vi.fn(() => Promise.resolve({ machines: [] as unknown[] })),
  onMenuOpened: vi.fn(() => Promise.resolve(() => {})),
  onQuitAsk: vi.fn((run: () => void) => { pushed.quit = run; return Promise.resolve(() => {}); }),
  onMenuState: vi.fn((run: (m: unknown) => void) => { pushed.run = run; return Promise.resolve(() => {}); }),
}));
vi.mock("./bridge", () => b);
vi.mock("./Terminals", () => ({ ago: (s: number | null) => (s ? `${Math.round(s / 60)}m` : "") }));
vi.mock("./Team", () => ({ tokens: (n: number) => `${n / 1e6}M` }));

import MenuBar, { QuitText } from "./MenuBar";
import type { MenuTeam } from "./bridge";

const ASKING = {
  role: "planner", state: "asking", since_s: 5, text: "Behind a flag, or to main?", says: "", fix: "f1",
  buttons: [{ id: "a", label: "Behind a flag", kind: "answer" }, { id: "r", label: "Reply", kind: "reply" }],
};
const STUCK = { role: "builder-3", state: "stuck", since_s: 1080, text: "", says: "seems stuck", fix: "f2", buttons: [{ id: "t", label: "Try another way", kind: "action" }] };
const STATE = {
  count: 2, spend_tokens: 4200000, auto_fixes: 1, paused_until: null,
  teams: [{ name: "checkout-service", where: "This Mac", need: 2, items: [ASKING, STUCK] }, { name: "docs-site", where: "This Mac", need: 0, items: [] }],
};
const flush = () => act(async () => {});

beforeEach(() => {
  vi.clearAllMocks();
  b.menuState.mockResolvedValue(STATE);
  b.paneAct.mockResolvedValue({ ok: true, detail: "" });
});
afterEach(cleanup);

test("shows what needs you, every team, and today's spend", async () => {
  render(<MenuBar />);
  await flush();
  expect(screen.getByText("2 need you")).toBeTruthy();
  expect(screen.getByText(/“Behind a flag, or to main\?”/)).toBeTruthy();
  expect(screen.getByText(/seems stuck/)).toBeTruthy();
  expect(screen.getByText("docs-site")).toBeTruthy();
  expect(screen.getByText("Today: 4.2M tokens")).toBeTruthy();
  expect(b.menuFit).toHaveBeenCalled();
});

test("a team with nobody waiting but changes ready to review says so instead of all quiet", async () => {
  b.menuState.mockResolvedValue({ ...STATE, count: 0, teams: [{ name: "flow-demo", where: "This Mac", need: 0, items: [], review: 1 },
    { name: "docs-site", where: "This Mac", need: 0, items: [], review: 0 }] });
  render(<MenuBar />);
  await flush();
  expect(screen.getByText(/: 1 change to review/)).toBeTruthy();
  expect(screen.getByText(/: all quiet/)).toBeTruthy();
});

test("Escape closes the panel", async () => {
  render(<MenuBar />);
  await flush();
  fireEvent.keyDown(window, { key: "Escape" });
  expect(b.menuHide).toHaveBeenCalled();
});

test("an answer goes to the agent right here, and the panel refreshes", async () => {
  render(<MenuBar />);
  await flush();
  fireEvent.click(screen.getByText("Behind a flag"));
  await flush();
  expect(b.paneAct).toHaveBeenCalledWith({ team: "checkout-service", role: "planner", fix: "f1", button: "a" });
  expect(b.menuState).toHaveBeenCalledTimes(2);
  expect(b.windowOpen).not.toHaveBeenCalled();
});

test("a fix goes through the same call", async () => {
  render(<MenuBar />);
  await flush();
  fireEvent.click(screen.getByText("Try another way"));
  await flush();
  expect(b.paneAct).toHaveBeenCalledWith({ team: "checkout-service", role: "builder-3", fix: "f2", button: "t" });
});

test("Reply opens the app on that agent", async () => {
  render(<MenuBar />);
  await flush();
  fireEvent.click(screen.getByText("Reply"));
  await flush();
  expect(b.paneAct).not.toHaveBeenCalled();
  expect(b.windowOpen).toHaveBeenCalledWith({ team: "checkout-service", role: "planner", view: "terminals" });
});

test("a question that changed says so", async () => {
  b.paneAct.mockResolvedValue({ ok: false, detail: "This question changed. Take a look." });
  render(<MenuBar />);
  await flush();
  fireEvent.click(screen.getByText("Behind a flag"));
  await flush();
  expect(screen.getByRole("alert").textContent).toBe("This question changed. Take a look.");
});

test("pause, then resume", async () => {
  b.notificationsPause.mockResolvedValue({ ...STATE, paused_until: "15:21" });
  b.notificationsResume.mockResolvedValue(STATE);
  render(<MenuBar />);
  await flush();
  fireEvent.click(screen.getByText("Pause notifications for 1 hour"));
  await flush();
  expect(screen.getByText(/Paused until 15:21\./)).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Resume" }));
  await flush();
  expect(b.notificationsResume).toHaveBeenCalled();
  expect(screen.getByText("Pause notifications for 1 hour")).toBeTruthy();
});

test("an agent it can only watch still offers Open", async () => {
  b.menuState.mockResolvedValue({ ...STATE, teams: [{ name: "t", where: "This Mac", need: 1, items: [{ ...STUCK, buttons: [], fix: null }] }] });
  render(<MenuBar />);
  await flush();
  fireEvent.click(screen.getByText("Open"));
  await flush();
  expect(b.windowOpen).toHaveBeenCalledWith({ team: "t", role: "builder-3", view: "terminals" });
});

test("no teams, and no service, both still offer the way in", async () => {
  b.menuState.mockResolvedValue({ ...STATE, count: 0, teams: [], spend_tokens: 0, auto_fixes: 0 });
  render(<MenuBar />);
  await flush();
  expect(screen.getByText("No team is running")).toBeTruthy();
  expect(screen.getByText("No tokens used yet today")).toBeTruthy();
  cleanup();
  b.menuState.mockRejectedValue(new Error("gone"));
  render(<MenuBar />);
  await flush();
  expect(screen.getByText("Assieme’s background service isn’t running.")).toBeTruthy();
  expect(screen.getByText("Open Assieme")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Start the service" }));
  await flush();
  expect(b.serviceInstall).toHaveBeenCalled();
});

test("the brain's regular poll keeps the panel fresh while it's hidden", async () => {
  render(<MenuBar />);
  await flush();
  await act(async () => pushed.run({ ...STATE, count: 0, teams: [{ name: "fresh", where: "This Mac", need: 0, items: [] }] }));
  expect(screen.getByText("fresh")).toBeTruthy();
});

test("notifications turned off say so, with the fix", async () => {
  b.notificationsOff.mockResolvedValue(true);
  render(<MenuBar />);
  await flush();
  expect(screen.getByText("Mac notifications are off for Assieme.")).toBeTruthy();
  fireEvent.click(screen.getByText("Turn on"));
  expect(b.notificationSettingsOpen).toHaveBeenCalled();
  b.notificationsOff.mockResolvedValue(false);
});

test("faces: the opened menu shows each agent's musician", async () => { // step 31
  render(<MenuBar />);
  await flush();
  expect(screen.getByRole("img", { name: "planner, piano, needs you" })).toBeTruthy();
  expect(screen.getByRole("img", { name: "builder-3, bass, needs you" })).toBeTruthy();
});

test("quitting with no agents running quits at once and stops the service", async () => {
  b.quitCheck.mockResolvedValue([]);
  render(<MenuBar />);
  await flush();
  fireEvent.click(screen.getByText("Quit Assieme…"));
  await flush();
  expect(b.quitApp.mock.calls).toEqual([[true]]);
  expect(b.quitSheet).not.toHaveBeenCalled();
});

test("a quit from the Dock while agents run asks the same question, and stops nothing until the person chooses", async () => {
  b.quitCheck.mockResolvedValue(["trilion", "trilion", "trilion"]);
  render(<MenuBar />);
  await flush();
  await act(async () => { pushed.quit(); });
  await flush();
  expect(b.quitSheet).toHaveBeenCalledWith(true);
  expect(screen.getByText("Stop agents and quit?")).toBeTruthy();
  expect(b.quitApp).not.toHaveBeenCalled();
});

test("quitting while agents run asks on a drawn sheet; Don't quit leaves them running, and only the other key stops them", async () => {
  b.quitCheck.mockResolvedValue(["docs-site", "docs-site"]);
  render(<MenuBar />);
  await flush();
  fireEvent.click(screen.getByText("Quit Assieme…"));
  await flush();
  expect(b.quitSheet).toHaveBeenCalledWith(true);
  expect(screen.getByText("Stop agents and quit?")).toBeTruthy();
  expect(b.quitApp).not.toHaveBeenCalled();
  expect(document.activeElement?.textContent).toBe("Don’t quit"); // the safe key has focus, so a slip never stops them
  fireEvent.click(screen.getByRole("button", { name: "Don’t quit" }));
  await flush();
  expect(b.quitSheet).toHaveBeenLastCalledWith(false);
  expect(b.quitApp).not.toHaveBeenCalled();
  expect(screen.queryByText("Stop agents and quit?")).toBeNull();
  fireEvent.click(screen.getByText("Quit Assieme…"));
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "Stop agents and quit" }));
  await flush();
  expect(b.quitApp.mock.calls).toEqual([[true]]);
});

test("Escape on the quit sheet keeps the agents running", async () => {
  b.quitCheck.mockResolvedValue(["docs-site"]);
  render(<MenuBar />);
  await flush();
  fireEvent.click(screen.getByText("Quit Assieme…"));
  await flush();
  (document.activeElement as HTMLElement | null)?.blur(); // focus outside the sheet: Escape still answers it
  fireEvent.keyDown(window, { key: "Escape" });
  await flush();
  expect(b.quitApp).not.toHaveBeenCalled();
  expect(screen.queryByText("Stop agents and quit?")).toBeNull();
});

test("a quit that fails closes the sheet and says why, and the keys wait while it runs", async () => {
  b.quitCheck.mockResolvedValue(["docs-site"]);
  let fail: (e: Error) => void = () => {};
  b.quitApp.mockReturnValue(new Promise((_, no) => { fail = no; }));
  render(<MenuBar />);
  await flush();
  fireEvent.click(screen.getByText("Quit Assieme…"));
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "Stop agents and quit" }));
  fireEvent.click(screen.getByRole("button", { name: "Stop agents and quit" }));
  expect(b.quitApp).toHaveBeenCalledTimes(1);
  expect((screen.getByRole("button", { name: "Don’t quit" }) as HTMLButtonElement).disabled).toBe(true);
  await act(async () => fail(new Error("The service didn’t stop.")));
  expect(b.quitSheet).toHaveBeenLastCalledWith(false);
  expect(screen.queryByText("Stop agents and quit?")).toBeNull();
});

test("the quit text names the agents here, the teams that keep running elsewhere and the open question", () => {
  const teams = [{ name: "ml-pipeline", where: "gpu-box", need: 0, items: [] }, ...STATE.teams] as MenuTeam[];
  const { container } = render(<QuitText agents={["checkout-service", "checkout-service", "docs-site"]} teams={teams} />);
  expect(container.textContent).toBe(
    "3 agents in checkout-service and docs-site are running on this Mac. Quitting stops them and Assieme’s background service. Their work stays in their copies." +
    "ml-pipeline keeps running on gpu-box." +
    "planner’s question stays open for you. Scheduled runs wait until you open Assieme again.");
});

test("what Assieme is checking, a paused agent and a team on another machine each have their row", async () => {
  const today = new Date().toLocaleDateString("sv");
  b.activityList.mockResolvedValue({ rows: [
    { id: "1", day: today, outcome: "checking", agent: "builder-3", team: "checkout-service" }, { id: "2", day: today, outcome: "fixed", agent: "tester" }, { id: "3", day: today, outcome: "fixed", agent: "tester" },
  ] });
  b.teamsByMachine.mockResolvedValue({ machines: [{ machine: "gpu", label: "gpu-box", reachable: true, teams: [{ name: "ml-pipeline", running: true, agents: 2, need: 0 }] }] });
  b.menuState.mockResolvedValue({ ...STATE, count: 1, teams: [{ name: "checkout-service", where: "This Mac", need: 1, items: [
    { role: "builder-1", state: "idle", since_s: 60, text: "", says: "", fix: "f3", buttons: [{ id: "hint", label: "Give it a hint", kind: "reply" }] }] }] });
  render(<MenuBar />);
  await flush();
  expect(screen.getByText("◌ Assieme is checking")).toBeTruthy();
  expect(screen.getByText("Give it a hint ›")).toBeTruthy();
  expect(screen.getByText(/2 agents working/)).toBeTruthy();
  expect(screen.getByText("Today: 4.2M tokens, Assieme fixed 2 problems")).toBeTruthy();
});
