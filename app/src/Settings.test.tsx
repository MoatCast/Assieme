import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import ChangeGroups from "./ChangeGroups";
import Settings from "./Settings";
import { choicesWith } from "./settings/Fixes";
import { Row, WINDOW_ICON } from "./settings/parts";
import { teamLine } from "./settings/Teams";
import type { TeamListing } from "./bridge";
import { flush } from "./test/helpers";

const VALUES = {
  fixes: { nudge: "ask", compact: "auto", quiet: "ask" }, fixes_notice: false, practices: {}, notify: { needs_you: true, stalls: true, finished: true },
  show_commands: false, groups: {}, first_run_done: true,
};
const open = async (section?: string) => {
  const calls = { close: vi.fn() };
  render(<Settings team="shop" onClose={calls.close} />);
  await flush();
  if (section) {
    fireEvent.click(screen.getByRole("button", { name: section }));
    await flush();
  }
  return calls;
};

beforeEach(() => {
  vi.resetAllMocks();
  b.getSettings.mockResolvedValue(VALUES);
  b.setSetting.mockImplementation(async (k: string, v: unknown) => ({ ...VALUES, fixes: { ...VALUES.fixes, [k.split(".")[1]]: v } }));
  b.quietPairs.mockResolvedValue({ pairs: [], agents: [{ role: "a", cwd: "/w/a" }, { role: "b", cwd: "/w/b" }], held: 0 });
  b.quietSet.mockResolvedValue({ ok: true });
  b.listTeams.mockResolvedValue({ teams: [], found_agents: [] });
  b.serviceRunning.mockResolvedValue(true);
  b.updateState.mockResolvedValue({ state: "latest", version: null, current: "0.4.0", checked_at: "2026-12-21T14:02:00" });
  b.onUpdateState.mockResolvedValue(() => {});
  b.assistantsStatus.mockResolvedValue({ apps: [] });
  b.cliStatus.mockResolvedValue({ state: "missing", path: null });
  b.teamPresets.mockResolvedValue({ practices: {
    groups: [{ id: "messages", title: "Fewer, cheaper messages", summary: "Short notes.", detail: "Every message wakes it.",
      rules: ["1", "2", "3"].map((x) => ({ id: `r${x}`, title: `Rule ${x}`, detail: "d", note: x === "1" ? "Learned from a real team." : undefined, text: "t" })) }],
    bigger: [{ id: "steward", title: "Steward agent", summary: "s", detail: "d" }, { id: "research-pairs", title: "Research pairs", summary: "r", detail: "d" }],
  } });
});

test("opened at apps, it shows General with focus on Use Assieme from other apps", async () => {
  render(<Settings team="shop" section="apps" onClose={vi.fn()} />);
  await flush();
  expect(screen.getByRole("button", { name: "General" }).getAttribute("aria-current")).toBe("true");
  expect(document.activeElement).toBe(screen.getByRole("group", { name: "Use Assieme from other apps" }));
});

test("it can open straight at a section", async () => {
  render(<Settings team="shop" section="privacy" onClose={vi.fn()} />);
  await flush();
  expect(screen.getByRole("button", { name: "Privacy" }).getAttribute("aria-current")).toBe("true");
  expect(screen.getByText(/has no server of its own/)).toBeInTheDocument();
});

test("seven sections, and the sheet has no max width of its own", async () => {
  await open();
  for (const s of ["General", "Fixes", "Team rules", "Notifications", "Teams", "Scheduled runs", "Privacy"]) expect(screen.getByRole("button", { name: s })).toBeTruthy();
  expect(document.querySelector(".settings-sheet")!.className).toBe("settings-sheet");
});

test("a row's explanation is behind its question mark", () => {
  render(<><Row title="Ready" help={["a"]} /><Row title="Steady" /></>);
  expect(screen.getByRole("button", { name: "About Ready" })).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "About Steady" })).toBeNull();
});

test("Back and Escape close", async () => {
  const calls = await open();
  fireEvent.click(screen.getByRole("button", { name: /^Back/ }));
  fireEvent.keyDown(window, { key: "Escape" });
  expect(calls.close).toHaveBeenCalledTimes(2);
});

test("General: running, then stopped with Start it", async () => {
  await open();
  expect(screen.queryByText("Background service")).toBeNull(); // no row while it runs
  expect(screen.queryByText("Running")).toBeNull();
  expect(screen.queryByRole("button", { name: "Start it" })).toBeNull();
  expect(screen.queryByText("First run")).toBeNull(); // the row is gone from Settings
  cleanup();
  b.serviceRunning.mockResolvedValue(false);
  b.serviceInstall.mockResolvedValue(undefined);
  await open();
  expect(screen.getByText("The background service is stopped.")).toBeInTheDocument();
  expect(screen.getByText(/no fixes or notifications reach you/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Start it" }));
  await flush();
  expect(b.serviceInstall).toHaveBeenCalled();
});

test("General: Command line tools Install, then Installed with Remove", async () => {
  b.cliInstall.mockResolvedValue({ state: "installed", path: "/Users/me/.local/bin/assieme" });
  b.cliRemove.mockResolvedValue({ state: "missing", path: null });
  await open();
  expect(screen.getByText("For scripts and one-off commands.")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Install" }));
  await flush();
  expect(screen.getByText("Installed")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "More for the command line tools" }));
  fireEvent.click(screen.getByRole("menuitem", { name: "Remove" }));
  await flush();
  expect(b.cliRemove).toHaveBeenCalled();
  expect(screen.getByRole("button", { name: "Install" })).toBeInTheDocument();
});

test("General: a launcher for a moved app offers Reinstall; a refusal is shown", async () => {
  b.cliStatus.mockResolvedValue({ state: "moved", path: "/usr/local/bin/assieme" });
  b.cliInstall.mockRejectedValue("/Users/me/.local/bin/assieme already exists and was not written by Assieme.");
  await open();
  fireEvent.click(screen.getByRole("button", { name: "Reinstall" }));
  await flush();
  expect(screen.getByText(/not written by Assieme/)).toBeInTheDocument();
});

test("General: Keep this Mac awake saves through keepAwake, and a refusal shows", async () => {
  b.keepAwake.mockResolvedValue({ ...VALUES, keep_awake: true });
  await open();
  const toggle = screen.getByRole("switch", { name: "Keep this Mac awake while agents run" });
  expect(toggle.getAttribute("aria-checked")).toBe("false");
  fireEvent.click(toggle);
  await flush();
  expect(b.keepAwake).toHaveBeenCalledWith(true);
  expect(screen.getByRole("switch", { name: "Keep this Mac awake while agents run" }).getAttribute("aria-checked")).toBe("true");
  b.keepAwake.mockRejectedValue(new Error("Keeping the Mac awake isn’t available yet."));
  fireEvent.click(screen.getByRole("switch", { name: "Keep this Mac awake while agents run" }));
  await flush();
  expect(screen.getByText("Keeping the Mac awake isn’t available yet.")).toBeInTheDocument();
});

test("General: Daily limit saves with the other defaults for new teams kept", async () => {
  const defaults = { agent: "codex" as const, model: "gpt-5", level: null, container: false, daily_limit: 3_000_000 };
  b.getSettings.mockResolvedValue({ ...(await b.getSettings()), defaults });
  b.setTeamDefaults.mockImplementation(async (d) => ({ ...(await b.getSettings()), defaults: d }));
  await open();
  fireEvent.click(screen.getByRole("button", { name: /^Daily limit for each new team/ }));
  expect(screen.getByRole("menuitemradio", { name: "3,000,000 tokens" })).toBeInTheDocument(); // a saved amount stays in the list
  fireEvent.click(screen.getByRole("menuitemradio", { name: "25M tokens" }));
  await flush();
  expect(b.setTeamDefaults).toHaveBeenLastCalledWith({ ...defaults, daily_limit: 25_000_000 });
  fireEvent.click(screen.getByRole("button", { name: /^Daily limit for each new team/ }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: "No limit" }));
  await flush();
  expect(b.setTeamDefaults).toHaveBeenLastCalledWith({ ...defaults, daily_limit: null });
});

test("General: Run ready check lists what it found", async () => {
  b.setupStatus.mockResolvedValue({ git: true, agents: { codex: { installed: true, signed_in: false } } });
  b.teamPresets.mockResolvedValue({ presets: [], recent: [] });
  await open();
  fireEvent.click(screen.getByRole("button", { name: "Check again" }));
  await flush();
  screen.getByText("Apple’s developer tools installed");
  screen.getByText("Sign in to Codex");
});

const pick = async (title: string, mode: string) => {
  fireEvent.click(screen.getByRole("button", { name: new RegExp(`^${title} (Automatic|Ask first|Off)$`) }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: new RegExp(`^${mode}`) }));
  await flush();
};

test("a fix's menu names its mode, and choosing one saves it", async () => {
  await open("Fixes");
  expect(screen.getAllByRole("button", { name: /Ask first$/ }).length).toBe(2);
  expect(screen.getByRole("button", { name: "Memory full Automatic" })).toBeInTheDocument();
  await pick("No progress", "Automatic");
  expect(b.setSetting).toHaveBeenCalledWith("fixes.nudge", "auto");
  await pick("No progress", "Off");
  expect(b.setSetting).toHaveBeenLastCalledWith("fixes.nudge", "off");
});

test("Fixes lists three fixes, and the menu says what each one does", async () => {
  b.getSettings.mockResolvedValue({ ...VALUES, fixes: { nudge: "auto", compact: "off", quiet: "auto" } });
  await open("Fixes");
  expect(screen.getAllByRole("button", { name: /Automatic$/ }).length).toBe(2);
  expect(screen.getByRole("button", { name: "Memory full Off" })).toBeInTheDocument();
  for (const t of ["No progress", "Memory full", "Messages with no new work"]) expect(screen.getAllByText(t).length).toBeGreaterThan(0);
  fireEvent.click(screen.getByRole("button", { name: /^No progress (Automatic|Ask first|Off)$/ }));
  screen.getByText("Assieme asks you before it acts");
  screen.getByText("Assieme does not act; it lists the problem in Activity");
  expect(screen.getByText("Assieme fixes these on its own. If a fix doesn’t work, it pauses the agent and asks you.")).toBeInTheDocument();
});

test("pairs: Remove, and Add a pair from this team's agents", async () => {
  b.quietPairs.mockResolvedValue({ pairs: [{ from_cwd: "/w/a", to_cwd: "/w/b", label: "a to b", saved: 0.04, team: "docs" }], agents: [{ role: "a", cwd: "/w/a" }, { role: "b", cwd: "/w/b" }], held: 0 });
  await open("Fixes");
  expect(b.quietPairs).toHaveBeenCalledWith("shop");
  expect(screen.getByText("a")).toBeInTheDocument();
  expect(screen.getByText("b")).toBeInTheDocument();
  expect(screen.getByText("docs")).toBeInTheDocument(); // "In docs": the pair's own team, not the window's
  expect(screen.getByText("Saved about 4% today")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Remove a to b" }));
  await flush();
  expect(b.quietSet).toHaveBeenCalledWith({ from_cwd: "/w/a", to_cwd: "/w/b", label: "a to b", on: false });
  fireEvent.click(screen.getByRole("button", { name: "Add a pair…" }));
  fireEvent.click(screen.getByRole("button", { name: /^From / }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: "b" }));
  fireEvent.click(screen.getByRole("button", { name: /^To / }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: "a" }));
  fireEvent.click(screen.getByRole("button", { name: "Add" }));
  await flush();
  expect(b.quietSet).toHaveBeenLastCalledWith({ from_cwd: "/w/b", to_cwd: "/w/a", label: "b to a", on: true });
});

test("Add a pair needs a team in Assieme", async () => {
  b.quietPairs.mockResolvedValue({ pairs: [], agents: [], held: 0 });
  await open("Fixes");
  screen.getByText("Start a team in Assieme to add a pair");
  expect(screen.queryByRole("button", { name: "Add a pair…" })).toBeNull();
});

test("team rules: what new teams may do, and the presets for bigger teams", async () => {
  await open("Team rules");
  screen.getByText("At every level, no agent can raise its own permissions or approve a request in your place.");
  const levels = screen.getByRole("radiogroup", { name: "What new teams may do" });
  const [safe, trusted, full] = within(levels).getAllByRole("radio");
  expect(safe).toBeChecked();
  expect(safe).toHaveTextContent("Default");
  expect([safe, trusted, full].map((r) => within(r).queryAllByText("Not allowed:").length)).toEqual([3, 2, 0]);
  const defaults = { agent: null, model: null, level: "trusted" as const, container: false };
  b.setSetting.mockResolvedValue({ ...VALUES, defaults: { ...defaults, agent: "codex", daily_limit: 5e6 } });
  fireEvent.keyDown(safe, { key: "ArrowRight" });
  await flush();
  expect(b.setSetting).toHaveBeenCalledWith("defaults", defaults);
  expect(trusted).toBeChecked();
  b.setSetting.mockResolvedValue({ ...VALUES, defaults: { ...defaults, level: "full" } });
  fireEvent.click(full);
  await flush();
  expect(b.setSetting).toHaveBeenLastCalledWith("defaults", { ...defaults, agent: "codex", daily_limit: 5e6, level: "full" });
  screen.getByText("These add agents to the next team you start.");
  fireEvent.click(screen.getByRole("switch", { name: "Research pairs" }));
  await flush();
  expect(b.setSetting).toHaveBeenCalledWith("practices.research-pairs", true);
});

test("team rules: a role's own line is saved once, as its panel closes, and Assieme's text can be put back", async () => {
  b.rulesLines.mockResolvedValue({ builder: { lines: [{ id: "report-line", text: "Tell `planner` when done." }], words: [["`{lead}`", "`planner`"]] } });
  await open("Team rules");
  expect(screen.getAllByText("Assieme’s text")).toHaveLength(4);
  const tile = screen.getByRole("button", { name: "Instructions for new builders" });
  fireEvent.click(tile);
  await flush();
  screen.getByText("Running builders get a change at their next task.");
  expect(screen.queryByRole("button", { name: /^Put back Assieme’s text/ })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Add a line" }));
  fireEvent.change(screen.getByLabelText("Your line"), { target: { value: "Write in English. " } });
  expect(b.setSetting).not.toHaveBeenCalled();
  const lines = { changed: {}, added: ["Write in English."] };
  b.setSetting.mockResolvedValue({ ...VALUES, lines: { builder: lines } });
  fireEvent.click(screen.getByRole("button", { name: "Done" }));
  await flush();
  expect(b.setSetting.mock.calls).toEqual([["lines.builder", lines]]);
  expect(tile).toHaveAccessibleDescription(expect.stringContaining("1 line added"));
  b.setSetting.mockResolvedValue(VALUES);
  fireEvent.click(tile);
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "Put back Assieme’s text" }));
  fireEvent.click(screen.getByRole("button", { name: "Done" }));
  await flush();
  expect(b.setSetting).toHaveBeenLastCalledWith("lines.builder", null);
  expect(screen.getAllByText("Assieme’s text")).toHaveLength(4);
});

test("Improve this team says so when no team started outside Assieme is running", async () => {
  b.getSettings.mockResolvedValue({ ...VALUES, show_found_teams: true });
  await open("Team rules");
  fireEvent.click(screen.getByRole("button", { name: "Improve a team…" }));
  await flush();
  expect(screen.getByRole("dialog", { name: "No teams outside Assieme" })).toBeInTheDocument();
  screen.getByText("A team appears here while its agents run.");
});

test("notifications: what each switch covers", async () => {
  b.getSettings.mockResolvedValue({ ...VALUES, thresholds: { quiet_minutes: 15, memory_full: 0.75 } });
  await open("Notifications");
  screen.getByText("Routine progress and fixes that worked never notify.");
  screen.getByRole("switch", { name: "When you are needed" });
  const needed = screen.getByText("Questions, permissions, plans, stopped agents and runs that didn’t start.");
  expect(needed.tabIndex).toBe(0);
  expect(needed).toHaveAccessibleDescription("Also no progress for 15 minutes, unless Assieme fixes that on its own.");
  screen.getByText("Agents wait on each other and none is moving.");
  screen.getByText("An agent’s work is ready to review.");
  expect(screen.queryByText("Mac notifications are off for Assieme.")).toBeNull();
});

test("notifications: the line about macOS shows only while they are off", async () => {
  b.notificationsOff.mockResolvedValue(true);
  b.notificationSettingsOpen.mockResolvedValue(undefined);
  await open("Notifications");
  screen.getByText("Mac notifications are off for Assieme.");
  fireEvent.click(screen.getByRole("button", { name: "Turn on" }));
  expect(b.notificationSettingsOpen).toHaveBeenCalled();
  b.notificationsOff.mockResolvedValue(false);
  fireEvent(window, new Event("focus"));
  await flush();
  expect(screen.queryByText("Mac notifications are off for Assieme.")).toBeNull();
});

const LM = { kind: "server", base: "http://localhost:1234", model: "qwen" };
const claims = () => screen.getByRole("button", { name: /^Check what agents say / });
const source = (name: string) => screen.getByRole("menuitemradio", { name });

test("Privacy: Check what agents say saves Off, and keeps a saved source that isn't running", async () => {
  b.getSettings.mockResolvedValue({ ...VALUES, reviewer: { source: LM, plan_cap: 20 } });
  b.reviewerSources.mockResolvedValue({ sources: [{ kind: "claude" }] });
  b.reviewerChoose.mockResolvedValue({ source: { kind: "none" } });
  await open("Privacy");
  expect(b.reviewerSources).toHaveBeenCalledWith("");
  expect(claims()).toHaveTextContent("LM Studio on this Mac");
  fireEvent.click(claims());
  source("LM Studio on this Mac");
  source("Your Claude plan");
  expect(b.reviewerChoose).not.toHaveBeenCalled();
  fireEvent.click(source("Off"));
  await flush();
  expect(b.reviewerChoose).toHaveBeenCalledWith("", { kind: "none" });
  expect(claims()).toHaveTextContent("Off");
});

test("Privacy: the saved source shows while the servers are still being asked; a refusal keeps it", async () => {
  b.getSettings.mockResolvedValue({ ...VALUES, reviewer: { source: LM, plan_cap: 20 } });
  b.reviewerSources.mockReturnValue(new Promise(() => {}));
  b.reviewerChoose.mockRejectedValue(new Error("Assieme couldn’t save that."));
  await open("Privacy");
  expect(claims()).toHaveTextContent("LM Studio on this Mac");
  fireEvent.click(claims());
  fireEvent.click(source("Off"));
  await flush();
  screen.getByText("Assieme couldn’t save that.");
  expect(claims()).toHaveTextContent("LM Studio on this Mac");
});

test("Privacy: two models on one server are two choices, and the one clicked is saved", async () => {
  const other = { ...LM, model: "llama" };
  b.reviewerSources.mockResolvedValue({ sources: [LM, other] });
  b.reviewerChoose.mockResolvedValue({ source: other });
  await open("Privacy");
  fireEvent.click(claims());
  source("LM Studio on this Mac qwen · no cost");
  fireEvent.click(source("LM Studio on this Mac llama · no cost"));
  await flush();
  expect(b.reviewerChoose).toHaveBeenCalledWith("", other);
});

test("Privacy: pairing a computer checks it first, then asks which of its models to use", async () => {
  b.reviewerSources.mockResolvedValue({ sources: [{ kind: "claude" }] });
  b.reviewerPair.mockRejectedValueOnce(new Error("The computer refused the key."));
  b.reviewerPair.mockResolvedValue({ models: ["qwen", "gemma"], warning: "This connection is not encrypted." });
  await open("Privacy");
  fireEvent.click(claims());
  fireEvent.click(screen.getByRole("menuitem", { name: "Pair a computer…" }));
  await flush();
  const pair = () => screen.getByRole("button", { name: "Pair" });
  expect(screen.getByLabelText("Address")).toHaveFocus();
  fireEvent.change(screen.getByLabelText("Address"), { target: { value: "192.168.1.20:1234" } });
  expect(pair()).toBeDisabled(); // no key yet
  expect(screen.getByLabelText("Key")).toHaveAttribute("type", "password");
  fireEvent.change(screen.getByLabelText("Key"), { target: { value: "secret" } });
  fireEvent.click(pair());
  await flush();
  screen.getByText("The computer refused the key.");
  fireEvent.keyDown(screen.getByLabelText("Key"), { key: "Enter" });
  await flush();
  screen.getByText("This connection is not encrypted.");
  expect(b.reviewerPair).toHaveBeenLastCalledWith("192.168.1.20:1234", "secret"); // no model: it only looked
  fireEvent.click(screen.getByRole("button", { name: /^Model that checks what agents say/ }));
  fireEvent.click(source("gemma"));
  fireEvent.click(screen.getByRole("button", { name: "Use this model" }));
  await flush();
  expect(b.reviewerPair).toHaveBeenLastCalledWith("192.168.1.20:1234", "secret", "gemma");
  expect(screen.queryByText("Choose a model")).toBeNull();
  expect(claims()).toHaveTextContent("Your paired computer");
});

test("Privacy: Delete logs asks, and the ivory key keeps them", async () => {
  b.logsClear.mockResolvedValue({ ok: true });
  await open("Privacy");
  const ask = () => screen.getByRole("dialog", { name: "Delete agent logs?" });
  fireEvent.click(screen.getByRole("button", { name: "Delete agent logs…" }));
  expect(within(ask()).getByRole("button", { name: "Keep them" })).toHaveFocus();
  expect(ask()).toHaveTextContent("It can’t be undone. The logs Claude Code and Codex save themselves stay.");
  fireEvent.click(within(ask()).getByRole("button", { name: "Keep them" }));
  expect(b.logsClear).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Delete agent logs…" }));
  fireEvent.click(within(ask()).getByRole("button", { name: "Delete logs" }));
  await flush();
  expect(b.logsClear).toHaveBeenCalledOnce();
  expect(screen.queryByRole("dialog", { name: "Delete agent logs?" })).toBeNull();
});

test.each([
  [3, "3 actions can still be undone. Each one stays in Activity until its Undo ends."],
  [1, "1 action can still be undone. It stays in Activity until its Undo ends."],
  [0, null],
])("Privacy: the clear question says how many actions can still be undone (%i)", async (n, line) => {
  const row = (label?: string) => ({ undo: label ? { label } : null });
  b.activityList.mockResolvedValue({ rows: [...Array.from({ length: n }, () => row("Undo")), row("Stop"), row()] });
  await open("Privacy");
  fireEvent.click(screen.getByRole("button", { name: "Clear activity…" }));
  await flush();
  const ask = screen.getByRole("dialog", { name: "Clear activity?" });
  expect(b.activityList).toHaveBeenCalledWith(null, "all");
  expect(ask).toHaveTextContent("This removes the entries in Activity for good: which agent did what, why, and the answers you gave.");
  if (line) expect(within(ask).getByText((_, el) => el?.textContent === line)).toBeInTheDocument();
  else expect(ask).not.toHaveTextContent("still be undone");
});

test("notifications: all three switches work", async () => {
  await open("Notifications");
  fireEvent.click(screen.getByRole("switch", { name: "When a team stalls" }));
  await flush();
  expect(b.setSetting).toHaveBeenCalledWith("notify.stalls", false);
  fireEvent.click(screen.getByRole("switch", { name: "When work finishes" }));
  await flush();
  expect(b.setSetting).toHaveBeenCalledWith("notify.finished", false);
});

test("Stop asks the window's own question; Keep them running changes nothing", async () => {
  b.listTeams.mockResolvedValue({ teams: [{ name: "shop", kind: "assieme", agents: 6, need: 1, roles: ["planner", "builder"] }, { name: "docs", kind: "found", agents: 2 },
    { name: "ml", kind: "assieme", agents: 2, host: "gpu-box" }], found_agents: [] });
  b.stopTeam.mockResolvedValue({ stopped: 6 });
  await open("Teams");
  expect(screen.getByText("1 needs you")).toBeInTheDocument();
  expect(screen.getByText("Started outside Assieme. Stop it in its terminal.")).toBeInTheDocument();
  expect(screen.getAllByRole("img").length).toBe(2); // one musician for each of shop's two roles
  expect(screen.queryByRole("button", { name: "More for docs" })).toBeNull();
  expect(screen.getAllByRole("button", { name: /^More for (shop|ml)$/ })).toHaveLength(2); // a team on another machine too: team.stop reaches it
  const stop = () => {
    fireEvent.click(screen.getByRole("button", { name: "More for shop" }));
    fireEvent.click(screen.getByRole("menuitem", { name: /^Stop team…/ }));
  };
  stop();
  fireEvent.click(screen.getByRole("button", { name: "Keep them running" }));
  expect(b.stopTeam).not.toHaveBeenCalled();
  stop();
  expect(screen.getByRole("dialog", { name: "Stop shop?" }).textContent).toContain("6 agents stop. Their work stays in their own copies, ready to review. docs keeps running on this Mac.");
  fireEvent.click(screen.getByRole("button", { name: "Stop team" }));
  await flush();
  expect(b.stopTeam).toHaveBeenCalledWith("shop");
  expect(b.listTeams).toHaveBeenCalledTimes(2);
});

test("Teams: a team that doesn't exit can be force stopped from Settings", async () => {
  b.listTeams.mockResolvedValue({ teams: [{ name: "shop", kind: "assieme", agents: 2 }], found_agents: [] });
  b.stopTeam.mockResolvedValueOnce({ running: ["builder"] });
  await open("Teams");
  fireEvent.click(screen.getByRole("button", { name: "More for shop" }));
  fireEvent.click(screen.getByRole("menuitem", { name: /^Stop team…/ }));
  fireEvent.click(screen.getByRole("button", { name: "Stop team" }));
  await flush();
  screen.getByRole("button", { name: "Force stop" });
});

test("Teams: each team's line says the most useful fact known about it", () => {
  const team = (more: Partial<TeamListing>) => ({ name: "t", kind: "assieme" as const, agents: 6, ...more });
  for (const [t, said] of [
    [team({ kind: "found", host: "gpu-box", need: 1 }), "Started outside Assieme. Stop it in its terminal."],
    [team({ agents: 2, host: "gpu-box", need: 1 }), "2 agents on gpu-box"],
    [team({ need: 1, working: ["a"] }), "6 agents, 1 needs you"],
    [team({ need: 2 }), "6 agents, 2 need you"],
    [team({ agents: 2, working: [] }), "2 agents, none working"],
    [team({ working: ["a", "b"] }), "6 agents, 2 working"],
    [team({}), "6 agents"],
  ] as const) {
    const { container, unmount } = render(<p>{teamLine(t)}</p>);
    expect(container.textContent).toBe(said);
    unmount();
  }
});

test("Teams: Defaults for new teams, and Change… saves through setTeamDefaults", async () => {
  b.setTeamDefaults.mockResolvedValue({ ...VALUES, defaults: { agent: "codex", model: "gpt-5", level: null, container: false } });
  await open("Teams");
  screen.getByText("Defaults for new teams");
  screen.getByText("Claude Code chooses the model.");
  fireEvent.click(screen.getByRole("button", { name: "Change model…" }));
  expect(screen.queryByRole("button", { name: "Change permissions…" })).toBeNull(); // Team rules has it
  expect(screen.queryByRole("button", { name: "Change tools…" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Coding agent Claude Code" }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: "Codex" }));
  fireEvent.change(screen.getByLabelText("Model"), { target: { value: "gpt-5" } });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  await flush();
  expect(b.setTeamDefaults).toHaveBeenCalledWith({ agent: "codex", model: "gpt-5", level: null, container: false });
  screen.getByText("Codex, gpt-5.");
});

test("Teams: any coding agent can be the default, and another one starts without the last one's model", async () => {
  const defaults = { agent: "gemini", model: "gemini-pro", level: null, container: false };
  b.getSettings.mockResolvedValue({ ...VALUES, defaults });
  b.setTeamDefaults.mockResolvedValue({ ...VALUES, defaults });
  await open("Teams");
  screen.getByText("Gemini CLI, gemini-pro.");
  fireEvent.click(screen.getByRole("button", { name: "Change model…" }));
  const pick = (from: string, to: string) => {
    fireEvent.click(screen.getByRole("button", { name: `Coding agent ${from}` }));
    fireEvent.click(screen.getByRole("menuitemradio", { name: to }));
  };
  pick("Gemini CLI", "Gemini CLI");
  expect(screen.getByLabelText("Model")).toHaveValue("gemini-pro");
  pick("Gemini CLI", "OpenCode");
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  await flush();
  expect(b.setTeamDefaults).toHaveBeenCalledWith({ ...defaults, agent: "opencode", model: null });
});

test("privacy: the switch, and plain words about what's kept", async () => {
  await open("Privacy");
  fireEvent.click(screen.getByRole("switch", { name: "Show commands in full" }));
  await flush();
  expect(b.setSetting).toHaveBeenCalledWith("show_commands", true);
  expect(screen.getByText(/has no server of its own/)).toBeInTheDocument();
  screen.getByText("What was done, your answers and task titles. Not what agents said.");
  expect(screen.queryByText(/Everything stays/)).toBeNull();
  // the logs behind stuck agents do hold what agents said
  screen.getByText("Commands, errors and closing messages of Claude Code and Codex agents.");
  screen.getByText("Up to 100 MB");
});

test("a failed change shows, and the switch stays as it was", async () => {
  b.setSetting.mockRejectedValue(new Error("no such setting"));
  await open("Privacy");
  fireEvent.click(screen.getByRole("switch", { name: "Show commands in full" }));
  await flush();
  expect(screen.getByText(/no such setting/)).toBeInTheDocument();
  expect(screen.getByRole("switch", { name: "Show commands in full" }).getAttribute("aria-checked")).toBe("false");
});

const FOUND = { teams: [], found_agents: [
  { name: "planner", cwd: "/w/one", group: "checkout" }, { name: "writer", cwd: "/w/two", group: "docs" },
] };

test("Change the groups: lists found agents, and Save keeps other choices", async () => {
  b.listTeams.mockResolvedValue(FOUND);
  b.getSettings.mockResolvedValue({ ...VALUES, groups: { "/w/old": "kept" } });
  b.setGroups.mockResolvedValue(VALUES);
  const close = vi.fn();
  render(<ChangeGroups onClose={close} />);
  await flush();
  fireEvent.click(screen.getByRole("button", { name: /^Group for writer/ }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: "checkout" }));
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  await flush();
  expect(b.setGroups).toHaveBeenCalledWith({ "/w/old": "kept", "/w/two": "checkout" });
  expect(close).toHaveBeenCalled();
});

test("Change the groups: New group is a menu option that asks for a name", async () => {
  b.listTeams.mockResolvedValue(FOUND);
  b.getSettings.mockResolvedValue(VALUES);
  b.setGroups.mockResolvedValue(VALUES);
  render(<ChangeGroups onClose={vi.fn()} />);
  await flush();
  fireEvent.click(screen.getByRole("button", { name: /^Group for writer/ }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: "+ New group" }));
  const name = screen.getByLabelText("New group for writer");
  fireEvent.change(name, { target: { value: "mine" } });
  fireEvent.keyDown(name, { key: "Enter" });
  expect(screen.getByRole("button", { name: /^Group for writer/ })).toHaveTextContent("mine");
  fireEvent.click(screen.getByRole("button", { name: /^Group for planner/ }));
  screen.getByRole("menuitemradio", { name: "mine" });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  await flush();
  expect(b.setGroups).toHaveBeenCalledWith({ "/w/two": "mine" });
});

test("Change the groups: Cancel changes nothing, and an empty list says so", async () => {
  const close = vi.fn();
  render(<ChangeGroups onClose={close} />);
  await flush();
  expect(screen.getByText(/No agents started outside Assieme/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect(close).toHaveBeenCalled();
  expect(b.setGroups).not.toHaveBeenCalled();
});

const APPS = (installed: { code?: boolean; app?: boolean; codex?: boolean } = {}, extra: Partial<Record<string, string>> = {}) => ({
  apps: [
    { app: "claude-code", label: "Claude Code", kind: "plugin", available: true, installed: !!installed.code, problem: extra["claude-code"] },
    { app: "claude-app", label: "The Claude app", kind: "connector", available: true, installed: !!installed.app, problem: extra["claude-app"] },
    { app: "codex", label: "Codex in the ChatGPT app", kind: "plugin", available: true, installed: !!installed.codex, problem: extra.codex },
  ],
});

test("Use Assieme from other apps lists each app", async () => {
  b.assistantsStatus.mockResolvedValue(APPS({ code: true, app: true }));
  await open();
  screen.getByText("Use Assieme from other apps");
  screen.getByText("Spending, merging and permanent changes ask you first, unless Claude Code is in auto mode.");
  screen.getByText("Claude Code");
  screen.getByText("The Claude app");
  screen.getByText("Codex in the ChatGPT app");
  expect(screen.getAllByText("Plugin")).toHaveLength(2);
  screen.getByText("Connector");
  expect(screen.getAllByText("Installed")).toHaveLength(2);
  expect(screen.getAllByRole("button", { name: /^More for (Claude Code|The Claude app)$/ })).toHaveLength(2);
  screen.getByRole("button", { name: "Install Assieme in Codex in the ChatGPT app" });
  screen.getByText("Continue a session while this Mac is awake and online.");
});

test("Install and Remove act on one app", async () => {
  b.assistantsStatus.mockResolvedValue(APPS());
  b.assistantsInstall.mockResolvedValue(APPS({ codex: true }));
  b.assistantsRemove.mockResolvedValue(APPS());
  await open();
  fireEvent.click(screen.getByRole("button", { name: "Install Assieme in Codex in the ChatGPT app" }));
  await flush();
  expect(b.assistantsInstall).toHaveBeenCalledWith("codex");
  screen.getByText("Installed");
  const remove = () => {
    fireEvent.click(screen.getByRole("button", { name: "More for Codex in the ChatGPT app" }));
    fireEvent.click(screen.getByRole("menuitem", { name: /^Remove…/ }));
    screen.getByRole("dialog", { name: "Remove Assieme from Codex in the ChatGPT app?" });
  };
  remove();
  fireEvent.click(screen.getByRole("button", { name: "Keep it" }));
  expect(b.assistantsRemove).not.toHaveBeenCalled();
  remove();
  fireEvent.click(screen.getByRole("button", { name: "Remove" }));
  await flush();
  expect(b.assistantsRemove).toHaveBeenCalledWith("codex");
  expect(screen.queryByText("Installed")).toBeNull();
});

test("an older version offers Install again", async () => {
  const older = APPS({ code: true });
  older.apps[0] = { ...older.apps[0], outdated: true } as (typeof older.apps)[0];
  b.assistantsStatus.mockResolvedValue(older);
  b.assistantsInstall.mockResolvedValue(APPS({ code: true }));
  await open();
  screen.getByText("Installed");
  screen.getByRole("button", { name: "More for Claude Code" });
  fireEvent.click(screen.getByRole("button", { name: "Install Assieme in Claude Code again" }));
  await flush();
  expect(b.assistantsInstall).toHaveBeenCalledWith("claude-code");
  expect(screen.queryByRole("button", { name: "Install Assieme in Claude Code again" })).toBeNull();
});

test("The Claude and ChatGPT apps show their own icon, and a plain window without it", async () => {
  b.assistantsStatus.mockResolvedValue(APPS({ code: true }));
  b.appIcon.mockImplementation(async (app) => (app === "claude-app" ? "blob:claude" : null));
  await open();
  const row = (name: string) => screen.getByText(name).closest(".set-row")!;
  expect(row("The Claude app").querySelector("img")!.getAttribute("src")).toBe("blob:claude");
  expect(row("Codex in the ChatGPT app").querySelector("img")).toBeNull();
  expect(row("Codex in the ChatGPT app").querySelector(".set-icon path")!.getAttribute("d")).toBe(WINDOW_ICON);
  expect(b.appIcon).not.toHaveBeenCalledWith("claude-code");
});

test("A problem shows under its app; the others are unaffected", async () => {
  b.assistantsStatus.mockResolvedValue(APPS({ code: true }, { "claude-app": "Finish in the Claude app’s install window." }));
  await open();
  screen.getByText("Finish in the Claude app’s install window.");
  screen.getByRole("button", { name: "More for Claude Code" });
});

test("An app that isn't on this Mac has no button", async () => {
  b.assistantsStatus.mockResolvedValue({ apps: [
    { app: "claude-code", label: "Claude Code", kind: "plugin", available: true, installed: false },
    { app: "claude-app", label: "The Claude app", kind: "connector", available: false, installed: false },
    { app: "codex", label: "Codex in the ChatGPT app", kind: "plugin", available: false, installed: false },
  ] });
  await open();
  expect(screen.getAllByText("Not on this Mac")).toHaveLength(2);
  expect(screen.getAllByRole("button", { name: /^Install Assieme/ })).toHaveLength(1);
});

test("How it works opens the phone guide, and Done closes it", async () => {
  b.assistantsStatus.mockResolvedValue(APPS({ code: true }));
  await open();
  fireEvent.click(screen.getByRole("button", { name: "How it works…" }));
  screen.getByRole("dialog", { name: "Use your session from your phone" });
  fireEvent.click(screen.getByRole("button", { name: "Done" }));
  expect(screen.queryByRole("dialog", { name: "Use your session from your phone" })).toBeNull();
});

test("Privacy says what assistants can read and how long reports and drafts stay", async () => {
  await open("Privacy");
  screen.getByText("What a blocked agent reported, and teams drafted in another app.");
  screen.getByText("They can read your agents’ terminals when asked, and send it where they send your work.");
});

test.each([
  [{ kind: "claude" }, "An agent’s last message goes to your Claude plan."],
  [{ kind: "paired", model: "qwen" }, "An agent’s last message goes to qwen on the computer you paired."],
  [{ kind: "none" }, null],
  [LM, null],
])("Privacy: What leaves this Mac has a claim check row only while a message does leave (%j)", async (source, line) => {
  b.getSettings.mockResolvedValue({ ...VALUES, reviewer: { source, plan_cap: 20 } });
  await open("Privacy");
  const leaves = screen.getByRole("region", { name: "What leaves this Mac" });
  if (!line) return void expect(within(leaves).queryByText("Check what agents say")).toBeNull();
  expect(leaves.textContent).toContain(`Check what agents say${line}`);
});

test("A service older than the app is said in plain words, with the fix", async () => {
  b.assistantsStatus.mockRejectedValueOnce("no method 'assistants.status'");
  b.assistantsStatus.mockResolvedValue(APPS());
  b.serviceInstall.mockResolvedValue(undefined);
  await open();
  screen.getByText(/background service is out of date/);
  expect(screen.queryByText(/no method/)).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Update it" }));
  await flush();
  expect(b.serviceInstall).toHaveBeenCalledOnce();
  screen.getByRole("button", { name: "Install Assieme in Claude Code" });
  expect(screen.queryByRole("button", { name: "Update it" })).toBeNull();
});

test("A failed update says why and can be tried again", async () => {
  b.assistantsStatus.mockRejectedValue("no method 'assistants.status'");
  b.serviceInstall.mockRejectedValue("launchctl failed");
  await open();
  fireEvent.click(screen.getByRole("button", { name: "Update it" }));
  await flush();
  screen.getByText("launchctl failed");
  screen.getByRole("button", { name: "Update it" });
});

test("Scheduled runs opens a run's team from Settings", async () => {
  b.scheduleList.mockResolvedValue({ schedules: [{ id: "s1", name: "Nightly", team: "nightly", project: "/p", project_name: "p", preset: "one-agent",
    preset_label: "One agent", who: "Claude Code, its default model", task: "t", every: { kind: "day", at: "02:00" }, when: "Every day at 02:00",
    paused: false, state: "running", result: "running", line: "Running now.", note: null, next: "", review_role: null }], teams: [] });
  const onOpenTeam = vi.fn();
  render(<Settings team="shop" section="schedules" onClose={vi.fn()} onOpenTeam={onOpenTeam} />);
  await flush();
  expect(screen.getByRole("heading", { name: "Scheduled runs" })).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Open" }));
  expect(onOpenTeam).toHaveBeenCalledWith("nightly", null);
});

test("Fixes: when a fix starts is chosen from a menu", async () => {
  await open("Fixes");
  fireEvent.click(screen.getByRole("button", { name: /^No progress after / }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: "After 15 min" }));
  await flush();
  expect(b.setSetting).toHaveBeenCalledWith("thresholds.quiet_minutes", 15);
  fireEvent.click(screen.getByRole("button", { name: /^Memory full at / }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: "At 80%" }));
  await flush();
  expect(b.setSetting).toHaveBeenLastCalledWith("thresholds.memory_full", 0.8);
});

test("Fixes: a saved value that is not listed stays in its menu", () => {
  expect(choicesWith([5, 10, 15], 12)).toEqual([5, 10, 12, 15]);
  expect(choicesWith([5, 10, 15], 10)).toEqual([5, 10, 15]);
});

test("Fixes: Memory full that is off shows no percentage", async () => {
  b.getSettings.mockResolvedValue({ ...VALUES, fixes: { ...VALUES.fixes, compact: "off" } });
  await open("Fixes");
  expect(screen.queryByRole("button", { name: /^Memory full at / })).toBeNull();
  expect(screen.getByRole("button", { name: /^No progress after / })).toBeInTheDocument();
});

test("a failed pair change shows why", async () => {
  b.quietPairs.mockResolvedValue({ pairs: [{ from_cwd: "/w/a", to_cwd: "/w/b", label: "a to b", saved: null }], agents: [], held: 0 });
  b.quietSet.mockRejectedValue("Could not save the pair.");
  await open("Fixes");
  fireEvent.click(screen.getByRole("button", { name: "Remove a to b" }));
  await flush();
  expect(screen.getByText("Could not save the pair.")).toBeInTheDocument();
});

test("the phone guide's Keep awake switch moves General's switch too", async () => {
  b.assistantsStatus.mockResolvedValue(APPS({ code: true }));
  b.keepAwake.mockResolvedValue({ ...VALUES, keep_awake: true });
  await open();
  fireEvent.click(screen.getByRole("button", { name: "How it works…" }));
  await flush();
  const name = "Keep this Mac awake while agents run";
  fireEvent.click(within(screen.getByRole("dialog", { name: "Use your session from your phone" })).getByRole("switch", { name }));
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "Done" }));
  expect(screen.getByRole("switch", { name }).getAttribute("aria-checked")).toBe("true");
});

test("Team rules: how many full tests and builds run at once, one at a time until changed", async () => {
  await open("Team rules");
  const row = screen.getByRole("radiogroup", { name: "Full tests and builds" });
  expect(within(row).getByRole("radio", { name: "One at a time" })).toBeChecked();
  b.setSetting.mockResolvedValue({ ...VALUES, heavy_jobs: 0 });
  fireEvent.click(within(row).getByRole("radio", { name: "No limit" }));
  await flush();
  expect(b.setSetting).toHaveBeenCalledWith("heavy_jobs", 0);
  expect(within(row).getByRole("radio", { name: "No limit" })).toBeChecked();
});

test("Teams: agents started outside Assieme are hidden until the switch is on, and the list reloads", async () => {
  b.setSetting.mockImplementation(async (k: string, v: unknown) => ({ ...VALUES, [k]: v }));
  await open("Teams");
  expect(screen.queryByRole("button", { name: "Change the groups" })).toBeNull();
  fireEvent.click(screen.getByRole("switch", { name: "Show them as teams" }));
  await flush();
  expect(b.setSetting).toHaveBeenCalledWith("show_found_teams", true);
  expect(b.listTeams).toHaveBeenCalledTimes(2);
  expect(screen.getByRole("button", { name: "Change the groups" })).toBeInTheDocument();
});

test("Fixes: freeing memory says what it can lose, and there is no Troubleshooting", async () => {
  await open("Fixes");
  screen.getByText("Sums up an idle agent’s conversation. Small details can be lost.");
  expect(screen.queryByRole("button", { name: /Troubleshooting/ })).toBeNull();
  expect(screen.queryByRole("radiogroup", { name: "Suggestions" })).toBeNull();
});

test("General: the musicians are three pictures that set the mode, with no Look row", async () => {
  const { savedMusicianMode, setMusicianMode } = await import("./musicianMode");
  setMusicianMode("animated");
  await open();
  expect(screen.queryByText("Look")).toBeNull();
  expect(screen.queryByRole("radio", { name: "Dark" })).toBeNull();
  const musicians = screen.getByRole("radiogroup", { name: "Musicians" });
  const radio = (name: string) => within(musicians).getByRole("radio", { name });
  expect(radio("Animated").getAttribute("aria-checked")).toBe("true");
  expect([radio("Animated").tabIndex, radio("Still").tabIndex]).toEqual([0, -1]); // one Tab stop
  fireEvent.click(radio("Still"));
  expect(savedMusicianMode()).toBe("still");
  expect(radio("Still").getAttribute("aria-checked")).toBe("true");
  fireEvent.keyDown(radio("Still"), { key: "ArrowRight" });
  expect(savedMusicianMode()).toBe("off");
  expect(document.activeElement).toBe(radio("Off"));
  expect(radio("Off").querySelector(".musician")).toBeNull();
  expect(radio("Still").querySelectorAll(".musician")).toHaveLength(2);
  setMusicianMode("animated");
});

test("General: the version row says when it checked, asks for a check, and opens What's new", async () => {
  const opened = vi.fn();
  window.addEventListener("assieme-whats-new-open", opened);
  b.updateCheck.mockResolvedValue({ state: "checking", version: null, current: "0.4.0", checked_at: null });
  await open();
  screen.getByText("Assieme 0.4.0");
  screen.getByText(/^Checked at \d\d:\d\d\. Updates download by themselves\.$/);
  expect(screen.queryByRole("button", { name: "Restart to update" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Check for updates" }));
  expect(b.updateCheck).toHaveBeenCalledOnce();
  fireEvent.click(screen.getByRole("button", { name: "More for Assieme" }));
  fireEvent.click(screen.getByRole("menuitem", { name: "What’s new" }));
  expect(opened).toHaveBeenCalledOnce();
  window.removeEventListener("assieme-whats-new-open", opened);
});

test("General: Report a problem in the version row opens a new issue on GitHub", async () => {
  await open();
  fireEvent.click(screen.getByRole("button", { name: "More for Assieme" }));
  fireEvent.click(screen.getByRole("menuitem", { name: "Report a problem" }));
  expect(b.openLink).toHaveBeenCalledWith("https://github.com/MoatCast/assieme/issues/new/choose");
});

test("General: the version row while checking, and when an update is ready", async () => {
  b.updateState.mockResolvedValue({ state: "checking", version: null, current: "0.4.0", checked_at: null });
  await open();
  screen.getByText("Checking for updates…");
  expect(screen.getByRole("button", { name: "Check for updates" })).toBeDisabled();
  cleanup();
  b.updateState.mockResolvedValue({ state: "ready", version: "0.5.0", current: "0.4.0", checked_at: "2026-12-21T14:02:00" });
  b.updateRestart.mockResolvedValue(undefined);
  await open();
  screen.getByText("0.5.0 is downloaded. Your agents keep running while Assieme restarts.");
  expect(screen.queryByRole("button", { name: "Check for updates" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Restart to update" }));
  expect(b.updateRestart).toHaveBeenCalledOnce();
});

test("General: no other check while an update is coming down", async () => {
  b.updateState.mockResolvedValue({ state: "downloading", version: "0.5.0", current: "0.4.0", checked_at: null });
  await open();
  screen.getByText("Downloading 0.5.0…");
  expect(screen.getByRole("button", { name: "Check for updates" })).toBeDisabled();
});

test("Fixes: no progress waits 10 minutes unless the settings say otherwise", async () => {
  await open("Fixes");
  expect(screen.getByRole("button", { name: "No progress after After 10 min" })).toBeInTheDocument();
  cleanup();
  b.getSettings.mockResolvedValue({ ...VALUES, thresholds: { quiet_minutes: 25, memory_full: 0.75 } });
  await open("Notifications");
  screen.getByText("Also no progress for 25 minutes, unless Assieme fixes that on its own.");
});

test("Team rules: a Waiting line counts the agents that have not got the latest change", async () => {
  b.getSettings.mockResolvedValue({ ...VALUES, practices_pending: 4 });
  await open("Team rules");
  screen.getByText("Waiting: 4 agents get your latest change at their next task");
  cleanup();
  b.getSettings.mockResolvedValue({ ...VALUES, practices_pending: 0 });
  await open("Team rules");
  expect(screen.queryByText(/^Waiting:/)).toBeNull();
});

test("Privacy: Clear activity asks first; Keep it leaves it, Clear activity clears it", async () => {
  b.activityClear.mockResolvedValue({ ok: true });
  await open("Privacy");
  screen.getByText("30 days");
  fireEvent.click(screen.getByRole("button", { name: "Clear activity…" }));
  const ask = screen.getByRole("dialog", { name: "Clear activity?" });
  fireEvent.click(within(ask).getByRole("button", { name: "Keep it" }));
  expect(b.activityClear).not.toHaveBeenCalled();
  expect(screen.queryByRole("dialog", { name: "Clear activity?" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Clear activity…" }));
  fireEvent.click(within(screen.getByRole("dialog", { name: "Clear activity?" })).getByRole("button", { name: "Clear activity" }));
  await flush();
  expect(b.activityClear).toHaveBeenCalledOnce();
  expect(screen.queryByRole("dialog", { name: "Clear activity?" })).toBeNull();
});
