import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { b } from "./test/bridgeMock";

const pushed = vi.hoisted(() => ({ run: (_: unknown) => {}, quit: () => {}, update: (_: unknown) => {} }));
const core = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...a: unknown[]) => core.invoke(...a) })); // update_whats_new

import MenuBar, { QuitText, teamHint, windowHeight } from "./MenuBar";
import { kept } from "./StopTeamSheet";
import type { MenuTeam } from "./bridge";
import { flush } from "./test/helpers";

const update = async (over: object) => { await act(async () => { pushed.update({ ...UPDATE, ...over }); }); };

const ASKING = {
  role: "planner", state: "asking", since_s: 5, text: "Behind a flag, or to main?", says: "", fix: "f1",
  buttons: [{ id: "a", label: "Behind a flag", kind: "answer" }, { id: "r", label: "Reply", kind: "reply" }],
};
const STUCK = { role: "builder-3", state: "stuck", since_s: 1080, text: "", says: "seems stuck", fix: "f2", buttons: [{ id: "t", label: "Try another way", kind: "action" }] };
const STATE = {
  count: 2, spend_tokens: 4200000, auto_fixes: 1, paused_until: null,
  teams: [{ name: "checkout-service", where: "This Mac", need: 2, items: [ASKING, STUCK] }, { name: "docs-site", where: "This Mac", need: 0, items: [] }],
};

const UPDATE = { state: "idle", current: "0.4.0", version: null, checked_at: null };

beforeEach(() => {
  vi.clearAllMocks();
  for (const f of [b.menuHide, b.menuFit, b.notificationSettingsOpen, b.quitApp, b.serviceInstall, b.quitSheet]) f.mockResolvedValue(undefined);
  b.notificationsOff.mockResolvedValue(false);
  b.activityList.mockResolvedValue({ rows: [] });
  b.teamsByMachine.mockResolvedValue({ machines: [] });
  b.onMenuOpened.mockResolvedValue(() => {});
  b.onQuitAsk.mockImplementation(async (run: () => void) => { pushed.quit = run; return () => {}; });
  b.updateState.mockResolvedValue(UPDATE);
  b.onUpdateState.mockImplementation(async (run: (s: unknown) => void) => { pushed.update = run; return () => {}; });
  b.updateCheck.mockResolvedValue(UPDATE);
  b.updateRestart.mockResolvedValue(undefined);
  core.invoke.mockResolvedValue(undefined);
  b.onMenuState.mockImplementation(async (run: (m: unknown) => void) => { pushed.run = run; return () => {}; });
  b.menuState.mockResolvedValue(STATE);
  b.paneAct.mockResolvedValue({ ok: true, detail: "" });
});

/** The three dots, and one of their rows. */
const more = () => fireEvent.click(screen.getByRole("button", { name: "More" }));
const pick = (name: string) => { more(); fireEvent.click(screen.getByRole("menuitem", { name })); };
const button = (name: string) => screen.getByRole("button", { name });
/** What a control says on pointing and on focus. */
const said = (el: Element) => document.getElementById(el.getAttribute("aria-describedby")!)!.textContent;

test.each<[Parameters<typeof teamHint>[0], string]>([
  [{ review: 2, working: 6 }, "2 to review"],
  [{ review: 0, working: 6, agents: 8 }, "6 working"],
  [{ working: 0, agents: 2 }, "none working"],
  [{ agents: 2, where: "This Mac" }, "2 agents"],
  [{ agents: 1, where: "gpu-box" }, "1 agent on `gpu-box`"],
  [{}, "all quiet"],
])("a team’s row says %j", (team, hint) => expect(teamHint(team)).toBe(hint));

test("shows what needs you, every team, and today's spend", async () => {
  render(<MenuBar />);
  await flush();
  expect(screen.getByText("2 need you")).toBeInTheDocument();
  expect(screen.getByText(/“Behind a flag, or to main\?”/)).toBeInTheDocument();
  expect(screen.getByText(/seems stuck/)).toBeInTheDocument();
  expect(screen.getByText("docs-site")).toBeInTheDocument();
  expect(screen.getByText("4.2M tokens today")).not.toHaveAttribute("tabindex"); // no fix today: no hover text
  expect(b.menuFit).toHaveBeenCalled();
});

test("a team with nobody waiting but changes ready to review says so instead of all quiet", async () => {
  b.menuState.mockResolvedValue({ ...STATE, count: 0, teams: [{ name: "flow-demo", where: "This Mac", need: 0, items: [], review: 7 },
    { name: "docs-site", where: "This Mac", need: 0, items: [], review: 0 }] });
  render(<MenuBar />);
  await flush();
  expect(screen.getByRole("menuitem", { name: /^flow-demo\s*7 to review$/ })).toBeInTheDocument();
  expect(screen.getByRole("menuitem", { name: /^docs-site\s*all quiet$/ })).toBeInTheDocument();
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

test("there is no Reply key; an agent that only takes a reply gets Open", async () => {
  b.menuState.mockResolvedValue({ ...STATE, teams: [{ name: "checkout-service", where: "This Mac", need: 1, items: [{ ...ASKING, buttons: [ASKING.buttons[1]] }] }] });
  render(<MenuBar />);
  await flush();
  expect(screen.queryByRole("button", { name: "Reply" })).toBeNull();
  expect(screen.queryByText(/needs? you$/)).toBeNull(); // the count shows from two up
  fireEvent.click(button("Open"));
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

test("the bell pauses notifications, and a second click resumes them", async () => {
  b.notificationsPause.mockResolvedValue({ ...STATE, paused_until: "15:21" });
  b.notificationsResume.mockResolvedValue(STATE);
  render(<MenuBar />);
  await flush();
  fireEvent.click(button("Pause notifications for 1 hour"));
  await flush();
  screen.getByText("Paused until 15:21");
  expect(screen.queryByText("4.2M tokens today")).toBeNull();
  fireEvent.click(button("Resume notifications"));
  await flush();
  expect(b.notificationsResume).toHaveBeenCalled();
  screen.getByText("4.2M tokens today");
  button("Pause notifications for 1 hour");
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
  expect(screen.getByText("No team is running")).toBeInTheDocument();
  expect(screen.getByText("No tokens used today")).toBeInTheDocument();
  cleanup();
  b.menuState.mockRejectedValue(new Error("gone"));
  render(<MenuBar />);
  await flush();
  expect(screen.getByText("Background service stopped")).toBeInTheDocument();
  expect(screen.getByText("Agents keep running, without fixes or notifications")).toBeInTheDocument();
  expect(screen.getByText("Open Assieme")).toBeInTheDocument();
  expect(screen.queryByText(/tokens/)).toBeNull();
  expect(button("Resume notifications")).toHaveAttribute("aria-disabled", "true");
  fireEvent.click(button("Start"));
  await flush();
  expect(b.serviceInstall).toHaveBeenCalled();
});

test("the brain's regular poll keeps the panel fresh while it's hidden", async () => {
  render(<MenuBar />);
  await flush();
  await act(async () => pushed.run({ ...STATE, count: 0, teams: [{ name: "fresh", where: "This Mac", need: 0, items: [] }] }));
  expect(screen.getByText("fresh")).toBeInTheDocument();
});

test("notifications turned off say so, with the fix", async () => {
  b.notificationsOff.mockResolvedValue(true);
  render(<MenuBar />);
  await flush();
  expect(screen.getByText("Mac notifications are off")).toBeInTheDocument();
  expect(button("Resume notifications")).toHaveAttribute("aria-disabled", "true");
  fireEvent.click(button("Resume notifications"));
  expect(b.notificationsResume).not.toHaveBeenCalled();
  fireEvent.click(screen.getByText("Turn on"));
  expect(b.notificationSettingsOpen).toHaveBeenCalled();
  b.notificationsOff.mockResolvedValue(false);
});

test("faces: the opened menu shows each agent's musician", async () => { // step 31
  render(<MenuBar />);
  await flush();
  expect(screen.getByRole("img", { name: "planner, piano, needs you" })).toBeInTheDocument();
  expect(screen.getByRole("img", { name: "builder-3, bass, needs you" })).toBeInTheDocument();
});

test("quitting with no agents running quits at once and stops the service", async () => {
  b.quitCheck.mockResolvedValue([]);
  render(<MenuBar />);
  await flush();
  pick("Quit Assieme…");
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
  expect(document.querySelector(".mb-panel")).toBeNull(); // only the question: no one had the panel open
  expect(screen.getByText("Stop agents and quit?")).toBeInTheDocument();
  expect(b.quitApp).not.toHaveBeenCalled();
});

test("quitting while agents run asks on a drawn sheet; Don't quit leaves them running, and only the other key stops them", async () => {
  b.quitCheck.mockResolvedValue(["docs-site", "docs-site"]);
  render(<MenuBar />);
  await flush();
  pick("Quit Assieme…");
  await flush();
  expect(b.quitSheet).toHaveBeenCalledWith(true, true);
  expect(document.querySelector(".mb-panel")).toHaveAttribute("inert"); // the panel stays, beside the question
  expect(screen.getByText("Stop agents and quit?")).toBeInTheDocument();
  expect(b.quitApp).not.toHaveBeenCalled();
  expect(document.activeElement?.textContent).toBe("Don’t quit"); // the safe key has focus, so a slip never stops them
  fireEvent.click(screen.getByRole("button", { name: "Don’t quit" }));
  await flush();
  expect(b.quitSheet).toHaveBeenLastCalledWith(false);
  expect(b.quitApp).not.toHaveBeenCalled();
  expect(screen.queryByText("Stop agents and quit?")).toBeNull();
  pick("Quit Assieme…");
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "Stop agents and quit" }));
  await flush();
  expect(b.quitApp.mock.calls).toEqual([[true]]);
});

test("Escape on the quit sheet keeps the agents running", async () => {
  b.quitCheck.mockResolvedValue(["docs-site"]);
  render(<MenuBar />);
  await flush();
  pick("Quit Assieme…");
  await flush();
  (document.activeElement as HTMLElement | null)?.blur(); // focus outside the sheet: Escape still answers it
  fireEvent.keyDown(window, { key: "Escape" });
  await flush();
  expect(b.quitApp).not.toHaveBeenCalled();
  expect(screen.queryByText("Stop agents and quit?")).toBeNull();
});

test("a quit that fails keeps the question open and says why, and the keys wait while it runs", async () => {
  b.quitCheck.mockResolvedValue(["docs-site"]);
  let fail: (e: Error) => void = () => {};
  b.quitApp.mockReturnValue(new Promise((_, no) => { fail = no; }));
  render(<MenuBar />);
  await flush();
  pick("Quit Assieme…");
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "Stop agents and quit" }));
  fireEvent.click(screen.getByRole("button", { name: "Stop agents and quit" }));
  expect(b.quitApp).toHaveBeenCalledTimes(1);
  expect((screen.getByRole("button", { name: "Don’t quit" }) as HTMLButtonElement)).toBeDisabled();
  await act(async () => fail(new Error("The service didn’t stop.")));
  expect(screen.getByRole("dialog", { name: "Stop agents and quit?" })).toBeInTheDocument();
  expect(screen.getByRole("alert").textContent).toBe("The service didn’t stop.");
  expect(b.quitSheet).toHaveBeenLastCalledWith(true, true); // closing the sheet hides the panel, and the reason with it
  fireEvent.click(screen.getByRole("button", { name: "Don’t quit" }));
  expect(b.quitSheet).toHaveBeenLastCalledWith(false);
  pick("Quit Assieme…");
  await flush();
  expect(screen.queryByRole("alert")).toBeNull();
});

test("a quit that can’t tell whether agents run offers Quit anyway, which leaves them and the service alone", async () => {
  b.quitCheck.mockRejectedValue(new Error("Assieme’s service isn’t answering."));
  render(<MenuBar />);
  await flush();
  await act(async () => { pushed.quit(); });
  await flush();
  expect(screen.getByRole("alert").textContent).toBe("Assieme’s service isn’t answering. If you quit anyway, any running agents keep running.");
  expect(b.quitApp).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Quit anyway" }));
  await flush();
  expect(b.quitApp.mock.calls).toEqual([[false]]);
});

test("a quit that can’t tell shows Quit anyway in place of an open sheet", async () => {
  b.quitCheck.mockResolvedValueOnce(["docs-site"]).mockRejectedValue(new Error("Assieme’s service isn’t answering."));
  render(<MenuBar />);
  await flush();
  pick("Quit Assieme…");
  await flush();
  screen.getByRole("dialog", { name: "Stop agents and quit?" });
  await act(async () => { pushed.quit(); });
  await flush();
  expect(screen.queryByRole("dialog")).toBeNull();
  screen.getByRole("button", { name: "Quit anyway" });
});

test("a quit that can’t stop the service with no agents running offers Quit anyway", async () => {
  b.quitCheck.mockResolvedValue([]);
  b.quitApp.mockRejectedValueOnce(new Error("launchctl failed."));
  render(<MenuBar />);
  await flush();
  await act(async () => { pushed.quit(); });
  await flush();
  expect(screen.getByRole("alert").textContent).toContain("launchctl failed.");
  fireEvent.click(screen.getByRole("button", { name: "Quit anyway" }));
  await flush();
  expect(b.quitApp.mock.calls).toEqual([[true], [false]]);
});

test("the quit text names the agents here, the teams that keep running elsewhere and the open question", () => {
  const teams = [{ name: "ml-pipeline", where: "gpu-box", need: 0, items: [] }, ...STATE.teams] as MenuTeam[];
  const { container } = render(<QuitText agents={["checkout-service", "checkout-service", "docs-site"]} teams={teams} />);
  expect(container.textContent).toBe(
    "3 agents in checkout-service and docs-site stop. Their work and planner’s question are kept." +
    "ml-pipeline keeps running on gpu-box. Scheduled runs wait until you open Assieme again.");
});

test("the quit text of one agent, with no team elsewhere and nothing asked", () => {
  const { container } = render(<QuitText agents={["docs-site"]} teams={[]} />);
  expect(container.textContent).toBe("1 agent in docs-site stops. Its work is kept.Scheduled runs wait until you open Assieme again.");
});

test.each<[number, string[], string]>([
  [3, [], "Their work is kept."],
  [3, ["planner"], "Their work and planner’s question are kept."],
  [3, ["planner", "tester"], "Their work and 2 questions are kept."],
  [1, ["planner"], "Its work and planner’s question are kept."],
])("what a stop keeps (%i agents, asking %j)", (agents, asking, text) => {
  expect(render(<p>{kept(agents, asking)}</p>).container.textContent).toBe(text);
});

test("what Assieme is checking, a paused agent and a team on another machine each have their row", async () => {
  const today = new Date().toLocaleDateString("sv");
  b.activityList.mockResolvedValue({ rows: [
    { id: "1", day: today, outcome: "checking", agent: "builder-3", team: "checkout-service" }, { id: "2", day: today, outcome: "fixed", agent: "tester" }, { id: "3", day: today, outcome: "fixed", agent: "tester" }, { id: "4", day: "2026-01-01", outcome: "fixed", agent: "tester" },
  ] });
  b.teamsByMachine.mockResolvedValue({ machines: [{ machine: "gpu", label: "gpu-box", reachable: true, teams: [{ name: "ml-pipeline", running: true, agents: 2, need: 0 }] }] });
  b.menuState.mockResolvedValue({ ...STATE, count: 1, teams: [{ name: "checkout-service", where: "This Mac", need: 1, items: [
    { role: "builder-1", state: "idle", since_s: 60, text: "", says: "", fix: "f3", buttons: [{ id: "hint", label: "Give it a hint", kind: "reply" }] }] }] });
  render(<MenuBar />);
  await flush();
  expect(screen.getByText("Assieme is helping it")).toBeInTheDocument();
  expect(screen.queryByText("This Mac")).toBeNull(); // named only for another machine
  button("Give it a hint");
  const spent = screen.getByText("4.2M tokens today");
  expect(spent).toHaveAttribute("tabindex", "0");
  expect(said(spent)).toBe("Assieme fixed 2 problems today");
  fireEvent.click(screen.getByRole("menuitem", { name: /^ml-pipeline\s*2 agents on gpu-box$/ }));
  expect(b.windowOpen).toHaveBeenCalledWith({ team: "ml-pipeline" });
});

const HERE = { machine: null, label: "This Mac", reachable: true, teams: [
  { name: "checkout-service", running: true, agents: 2, need: 1 }, { name: "docs-site", running: true, agents: 1, need: 0 }, { name: "old", running: false, agents: 0, need: 0 }] };
const LISTED = { teams: [{ name: "checkout-service", kind: "assieme", agents: 2, asking: ["planner"] }, { name: "docs-site", kind: "assieme", agents: 1, asking: [] },
  { name: "ml-pipeline", kind: "assieme", agents: 2, machine: "gpu-box", host: "gpu-box" }], found_agents: [] };

test("Stop team asks with the window's own question, and only its Stop team key stops the team", async () => { // bug 70
  b.teamsByMachine.mockResolvedValue({ machines: [HERE] });
  b.listTeams.mockResolvedValue(LISTED);
  b.stopTeam.mockResolvedValue({ stopped: 2 });
  render(<MenuBar />);
  await flush();
  pick("Stop team"); // one row per team in its submenu, each asks first
  expect(screen.getAllByRole("menuitem", { name: /^(checkout-service|docs-site)$/ }).map((x) => x.textContent)).toEqual(["checkout-service", "docs-site"]);
  fireEvent.click(screen.getByRole("menuitem", { name: "checkout-service" }));
  await flush();
  expect(b.quitSheet).toHaveBeenCalledWith(true, true);
  expect(document.querySelector(".mb-panel")).toHaveAttribute("inert");
  expect(screen.getByRole("dialog", { name: "Stop checkout-service?" }).textContent).toContain(
    "2 agents stop. Their work stays in their own copies, ready to review, and planner’s question waits for you. docs-site keeps running on this Mac.");
  expect(document.activeElement?.textContent).toBe("Keep them running");
  fireEvent.click(screen.getByRole("button", { name: "Keep them running" }));
  await flush();
  expect(b.quitSheet).toHaveBeenLastCalledWith(false);
  expect(b.stopTeam).not.toHaveBeenCalled();
  pick("Stop team");
  fireEvent.click(screen.getByRole("menuitem", { name: "checkout-service" }));
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "Stop team" }));
  await flush();
  expect(b.stopTeam.mock.calls).toEqual([["checkout-service"]]);
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("a stop that fails says why on the sheet, and Escape keeps the team running", async () => {
  b.teamsByMachine.mockResolvedValue({ machines: [HERE] });
  b.listTeams.mockResolvedValue(LISTED);
  b.stopTeam.mockRejectedValue(new Error("The service didn’t answer."));
  render(<MenuBar />);
  await flush();
  pick("Stop team");
  fireEvent.click(screen.getByRole("menuitem", { name: "docs-site" }));
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "Stop team" }));
  await flush();
  expect(screen.getByRole("alert").textContent).toBe("The service didn’t answer.");
  (document.activeElement as HTMLElement | null)?.blur();
  fireEvent.keyDown(window, { key: "Escape" });
  await flush();
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(b.menuHide).not.toHaveBeenCalled();
});

test("Stop all teams shows with two teams on this Mac, and stops both without quitting", async () => {
  b.teamsByMachine.mockResolvedValue({ machines: [{ ...HERE, teams: HERE.teams.slice(1) }] });
  const one = render(<MenuBar />);
  await flush();
  more();
  expect(screen.queryByRole("menuitem", { name: "Stop all teams…" })).toBeNull();
  one.unmount();
  b.teamsByMachine.mockResolvedValue({ machines: [HERE] });
  b.listTeams.mockResolvedValue(LISTED);
  b.stopTeam.mockResolvedValue({ stopped: 1 });
  render(<MenuBar />);
  await flush();
  pick("Stop all teams…");
  await flush();
  expect(b.quitSheet).toHaveBeenLastCalledWith(true, true);
  expect(document.querySelector(".mb-panel")).toHaveAttribute("inert");
  expect(screen.getByRole("dialog", { name: "Stop all teams on this Mac?" }).textContent).toContain("3 agents in checkout-service and docs-site stop. Their work and planner’s question are kept.");
  expect(screen.getByRole("dialog", { name: "Stop all teams on this Mac?" }).textContent).toContain("ml-pipeline keeps running on gpu-box.");
  fireEvent.click(screen.getByRole("button", { name: "Stop all teams" }));
  await flush();
  expect(b.stopTeam.mock.calls).toEqual([["checkout-service"], ["docs-site"]]);
  expect(b.quitSheet).toHaveBeenLastCalledWith(false);
  expect(b.quitApp).not.toHaveBeenCalled();
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("a fix behind unsent text says it is held, not as an error", async () => {
  const HELD = "Held: goes in once the prompt is empty.";
  b.paneAct.mockResolvedValueOnce({ ok: true, detail: HELD, waiting: true });
  render(<MenuBar />);
  await flush();
  fireEvent.click(screen.getByText("Try another way"));
  await flush();
  expect(screen.getByRole("status").textContent).toBe(HELD);
  expect(screen.queryByRole("alert")).toBeNull();
  fireEvent.click(screen.getByText("Behind a flag"));
  await flush();
  expect(screen.queryByText(HELD)).toBeNull();
});

test("Check for updates… answers in place: checking, the latest, and no connection", async () => {
  render(<MenuBar />);
  await flush();
  pick("Check for updates…"); // the menu stays open, so the answer is seen
  expect(b.updateCheck).toHaveBeenCalledTimes(1);
  await update({ state: "checking" });
  expect(screen.getByRole("menuitem", { name: "Checking for updates…" })).toBeDisabled();
  await update({ state: "latest", checked_at: "2026-12-21T14:31:00Z" });
  expect(screen.getByRole("menuitem", { name: /^Check for updates…\s*0\.4\.0 is the latest$/ })).toBeInTheDocument();
  await update({ state: "failed", error: "offline" });
  expect(screen.getByRole("menuitem", { name: /^Check for updates…\s*Couldn’t reach GitHub$/ })).toBeInTheDocument();
  await update({ state: "downloading", version: "0.5.0" });
  expect(screen.getByRole("menuitem", { name: "Downloading 0.5.0…" })).toBeDisabled();
  expect(screen.queryByText("Assieme 0.5.0 is ready")).toBeNull();
});

test("an earlier answer is not shown until the person asks again", async () => {
  b.updateState.mockResolvedValue({ ...UPDATE, state: "latest" });
  render(<MenuBar />);
  await flush();
  more();
  expect(screen.getByRole("menuitem", { name: "Check for updates…" })).toBeInTheDocument();
  expect(screen.queryByText("0.4.0 is the latest")).toBeNull();
});

test("a downloaded update takes the top row with Restart to update; What’s new takes the check row’s place", async () => {
  b.updateState.mockResolvedValue({ ...UPDATE, state: "ready", version: "0.5.0" });
  render(<MenuBar />);
  await flush();
  expect(screen.getByText("Assieme 0.5.0 is ready")).toBeInTheDocument();
  expect(screen.getByText("Agents keep running")).toBeInTheDocument();
  more();
  expect(screen.queryByRole("menuitem", { name: "Check for updates…" })).toBeNull();
  fireEvent.click(screen.getByRole("menuitem", { name: "What’s new in 0.5.0" }));
  await flush();
  expect(core.invoke).toHaveBeenCalledWith("update_whats_new");
  expect(b.menuHide).toHaveBeenCalled();
  fireEvent.click(button("Restart to update"));
  expect(b.updateRestart).toHaveBeenCalledTimes(1);
});

test("an answer sent from the panel says so and can be undone until the agent reads it", async () => {
  b.paneAct.mockResolvedValueOnce({ ok: true, detail: "", held: { id: "h1", role: "planner", text: "Behind a flag", at: "14:31", until: Date.now() + 5000 } });
  b.answerUndo.mockResolvedValue({ ok: true, detail: "" });
  render(<MenuBar />);
  await flush();
  fireEvent.click(screen.getByText("Behind a flag"));
  await flush();
  const sent = document.querySelector(".mb-sent")!;
  expect(sent.textContent).toContain("Sent to planner: “Behind a flag”");
  expect(said(button("Undo"))).toBe("Until planner reads it");
  expect([...sent.querySelectorAll("code, .mb-code")].map((c) => c.textContent)).toEqual(["planner"]);
  fireEvent.click(screen.getByRole("button", { name: "Undo" }));
  await flush();
  expect(b.answerUndo).toHaveBeenCalledWith("h1");
  expect(document.querySelector(".mb-sent")).toBeNull();
});

test("a team whose agent doesn’t exit within 10 seconds says so, and Force stop ends it", async () => {
  b.teamsByMachine.mockResolvedValue({ machines: [HERE] });
  b.listTeams.mockResolvedValue(LISTED);
  b.stopTeam.mockResolvedValueOnce({ stopped: 1, running: ["builder-3"] }).mockResolvedValueOnce({ stopped: 1 });
  render(<MenuBar />);
  await flush();
  pick("Stop team");
  fireEvent.click(screen.getByRole("menuitem", { name: "checkout-service" }));
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "Stop team" }));
  await flush();
  const sheet = screen.getByRole("dialog", { name: "One team didn’t stop" });
  expect(sheet.textContent).toContain("checkout-service is still running. Force stop loses builder-3’s last step.");
  expect(b.stopTeam.mock.calls).toEqual([["checkout-service"]]);
  fireEvent.click(screen.getByRole("button", { name: "Force stop" }));
  await flush();
  expect(b.stopTeam.mock.calls).toEqual([["checkout-service"], ["checkout-service", true]]);
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("while the teams stop, Stop all teams says how long it can take; two agents that didn’t exit are both named", async () => {
  let stop!: (r: { stopped: number; running?: string[] }) => void;
  b.teamsByMachine.mockResolvedValue({ machines: [HERE] });
  b.listTeams.mockResolvedValue({ ...LISTED, teams: LISTED.teams.slice(0, 1) });
  b.stopTeam.mockReturnValue(new Promise((r) => { stop = r; }));
  render(<MenuBar />);
  await flush();
  pick("Stop all teams…");
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "Stop all teams" }));
  expect(screen.getByRole("status")).toHaveTextContent("Stopping. An agent that is working gets up to 10 seconds to exit.");
  stop({ stopped: 0, running: ["builder-3", "tester"] });
  await flush();
  expect(screen.queryByRole("status")).toBeNull();
  expect(screen.getByRole("dialog", { name: "One team didn’t stop" }).textContent).toContain("Force stop loses the last steps of builder-3 and tester.");
});

test("Keep it running leaves a team that didn’t stop as it is", async () => {
  b.teamsByMachine.mockResolvedValue({ machines: [HERE] });
  b.listTeams.mockResolvedValue(LISTED);
  b.stopTeam.mockResolvedValue({ stopped: 0, running: ["builder-3"] });
  render(<MenuBar />);
  await flush();
  pick("Stop team");
  fireEvent.click(screen.getByRole("menuitem", { name: "checkout-service" }));
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "Stop team" }));
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "Keep it running" }));
  await flush();
  expect(b.stopTeam).toHaveBeenCalledTimes(1);
  expect(b.quitSheet).toHaveBeenLastCalledWith(false);
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("Stop all teams with one team that didn’t stop names what stopped and what runs, and Force stop touches only that team", async () => {
  b.teamsByMachine.mockResolvedValue({ machines: [HERE] });
  b.listTeams.mockResolvedValue(LISTED);
  b.stopTeam.mockImplementation(async (team: string, force?: boolean) => (team === "checkout-service" && !force ? { stopped: 1, running: ["builder-3"] } : { stopped: 1 }));
  render(<MenuBar />);
  await flush();
  pick("Stop all teams…");
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "Stop all teams" }));
  await flush();
  const sheet = screen.getByRole("dialog", { name: "One team didn’t stop" });
  expect(sheet.textContent).toContain("docs-site stopped");
  expect(sheet.textContent).not.toContain("stays in its copies");
  expect(sheet.textContent).toContain("checkout-service is still running. Force stop loses builder-3’s last step.");
  fireEvent.click(screen.getByRole("button", { name: "Force stop" }));
  await flush();
  expect(b.stopTeam.mock.calls).toEqual([["checkout-service"], ["docs-site"], ["checkout-service", true]]);
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(b.quitApp).not.toHaveBeenCalled();
});

/** What Tab visits, in order: buttons and anything with tabindex 0, not the items a menu moves between with arrows. */
const tabOrder = () => [...document.querySelectorAll<HTMLElement>("button, [tabindex]")].filter((e) => e.tabIndex >= 0 && !(e as HTMLButtonElement).disabled);

const tabNames = () => tabOrder().map((e) => e.getAttribute("aria-label") ?? e.textContent);
const FOOT = ["Open Assieme", "Pause notifications for 1 hour", "More"];

test("with no card and no team, focus starts on Open Assieme; Tab reaches the bell and the three dots", async () => {
  b.menuState.mockResolvedValue({ ...STATE, count: 0, teams: [] });
  render(<MenuBar />);
  await flush();
  expect(document.activeElement).toBe(button("Open Assieme"));
  expect(tabNames()).toEqual(FOOT);
  more();
  expect(document.activeElement).toBe(screen.getByRole("menuitem", { name: "Check for updates…" }));
  fireEvent.keyDown(document.activeElement!, { key: "ArrowDown" });
  expect(document.activeElement).toBe(screen.getByRole("menuitem", { name: "Quit Assieme…" }));
  fireEvent.keyDown(document.activeElement!, { key: "Escape" }); // the menu first
  expect(screen.queryByRole("menu")).toBeNull();
  expect(b.menuHide).not.toHaveBeenCalled();
  fireEvent.keyDown(document.activeElement!, { key: "Escape" });
  expect(b.menuHide).toHaveBeenCalled();
});

test("without a card key, focus starts on the first team row, and the arrows walk the teams", async () => {
  b.menuState.mockResolvedValue({ ...STATE, count: 0, teams: [STATE.teams[1], { ...STATE.teams[1], name: "ml-pipeline" }] });
  render(<MenuBar />);
  await flush();
  const row = (name: string) => screen.getByRole("menuitem", { name: new RegExp(`^${name}`) });
  expect(document.activeElement).toBe(row("docs-site"));
  fireEvent.keyDown(document.activeElement!, { key: "ArrowDown" });
  expect(document.activeElement).toBe(row("ml-pipeline"));
  fireEvent.keyDown(document.activeElement!, { key: "ArrowDown" });
  expect(document.activeElement).toBe(row("docs-site"));
});

test("with a question card, Tab reaches the card's keys, the teams and the footer, and focus is not taken", async () => {
  render(<MenuBar />);
  await flush();
  expect(document.activeElement).toBe(document.body);
  expect(tabNames()).toEqual(["Behind a flag", "Try another way", expect.stringContaining("docs-site"), ...FOOT]);
});

test("only menu items sit inside a menu: cards, keys and notes stay ordinary content", async () => {
  b.notificationsOff.mockResolvedValue(true);
  render(<MenuBar />);
  await flush();
  const menus = screen.getAllByRole("menu");
  expect(menus.length).toBeGreaterThan(0);
  for (const m of menus) expect(m.querySelectorAll("button:not([role^='menuitem'])")).toHaveLength(0);
  expect(screen.getByRole("button", { name: "Turn on" }).closest("[role='menu']")).toBeNull();
});

test("an agent paused as its memory fills up reads as paused too, with its own answers", async () => {
  b.menuState.mockResolvedValue({ ...STATE, teams: [{ ...STATE.teams[0], items: [
    { role: "builder-3", state: "idle", since_s: 60, text: "Its memory filled up 5 times.", says: "", fix: "f3",
      buttons: [{ id: "split", label: "Ask planner to split its task", kind: "action" }, { id: "resume", label: "Resume as it is", kind: "action" }] }] }] });
  render(<MenuBar />);
  await flush();
  expect(document.querySelector(".mb-card")!.textContent).toMatch(/builder-3 paused at .*Ask planner to split its taskResume as it is$/);
});

test("an agent paused after a failed fix says what still fails above Give it a hint", async () => {
  b.menuState.mockResolvedValue({ ...STATE, count: 1, teams: [{ name: "checkout-service", where: "gpu-box", need: 1, items: [
    { role: "builder-3", state: "idle", since_s: 60, text: "`test_retry_backoff` still fails.", says: "", fix: "f3", buttons: [{ id: "hint", label: "Give it a hint", kind: "reply" }] }] }] });
  render(<MenuBar />);
  await flush();
  const card = document.querySelector(".mb-card")!;
  expect(card.textContent).toContain("test_retry_backoff still fails.Give it a hint");
  expect(card.textContent).not.toContain("›");
  expect(screen.getByText("gpu-box")).toBeInTheDocument();
});

test("the window leaves the menus room above the three dots", () => {
  expect([windowHeight(100, 1), windowHeight(224, 1), windowHeight(900, 2), windowHeight(100, 12)]).toEqual([292, 272, 688, 456]);
});

test("a press on the window’s see-through part closes the panel; one on a team row does not", async () => {
  render(<MenuBar />);
  await flush();
  fireEvent.mouseDown(screen.getByRole("menuitem", { name: /^docs-site/ }));
  expect(b.menuHide).not.toHaveBeenCalled();
  fireEvent.mouseDown(document.documentElement);
  expect(b.menuHide).toHaveBeenCalled();
});

test("a press outside the question closes it; while a stop is pending neither that nor Escape does", async () => {
  b.teamsByMachine.mockResolvedValue({ machines: [HERE] });
  b.listTeams.mockResolvedValue(LISTED);
  b.stopTeam.mockReturnValue(new Promise(() => {}));
  render(<MenuBar />);
  await flush();
  const ask = async () => { pick("Stop team"); fireEvent.click(screen.getByRole("menuitem", { name: "checkout-service" })); await flush(); };
  const outside = () => fireEvent.mouseDown(document.querySelector(".ui-scrim")!);
  await ask();
  outside();
  expect(b.quitSheet).toHaveBeenLastCalledWith(false);
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(document.querySelector(".mb-panel")).not.toHaveAttribute("inert");
  await ask();
  vi.mocked(b.quitSheet).mockClear();
  fireEvent.click(button("Stop team"));
  outside();
  fireEvent.mouseDown(document.documentElement);
  fireEvent.keyDown(window, { key: "Escape" });
  fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" }); // nor from inside the question
  screen.getByRole("dialog");
  expect(b.quitSheet).not.toHaveBeenCalled();
  expect(b.menuHide).not.toHaveBeenCalled();
});
