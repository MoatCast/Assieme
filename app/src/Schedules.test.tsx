import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { b } from "./test/bridgeMock";

import type { Every, Schedule } from "./bridge";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import Schedules, { about, dayWords, nextRun, tile } from "./Schedules";
import { flush } from "./test/helpers";

const TEAMS = [{ id: "one-agent", label: "One agent", who: "Claude Code, its default model" },
  { id: "saved:cheap", label: "cheap (saved)", who: "Claude Code, Haiku" }];
const row = (over: object) => ({
  id: "s1", name: "Nightly tests", team: "nightly-tests", project: "/Users/x/shop", project_name: "shop", preset: "one-agent",
  preset_label: "One agent", who: "Claude Code, its default model", task: "Run the tests.", every: { kind: "day", at: "02:00" },
  when: "Every day at 02:00", paused: false, state: "waiting", result: null, line: "Next: tomorrow at 02:00.", note: null,
  next: "2026-11-12T01:00:00Z", review_role: null, ...over,
});
const open = async (rows: object[]) => {
  b.scheduleList.mockResolvedValue({ schedules: rows, teams: TEAMS });
  const onOpen = vi.fn();
  render(<Schedules onOpen={onOpen} />);
  await flush();
  return onOpen;
};
const click = async (name: string) => {
  fireEvent.click(screen.getByRole("button", { name }));
  await flush();
};
/** A row's ··· menu, then one of its rows. */
const menu = async (item: string | RegExp, name = "Nightly tests") => {
  await click(`More for ${name}`);
  fireEvent.click(screen.getByRole("menuitem", { name: item }));
  await flush();
};
/** In an open panel: Saved team, then "cheap". */
const chooseSaved = () => {
  fireEvent.click(screen.getByRole("radio", { name: "Saved team" }));
  fireEvent.click(screen.getByRole("button", { name: /^Saved team (Choose|cheap)/ }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: /^cheap/ }));
};

beforeEach(() => vi.resetAllMocks());

test("an empty page shows examples and a New schedule button", async () => {
  await open([]);
  expect(screen.getByText("No schedules yet")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "New schedule" })).toBeInTheDocument();
  screen.getByText(/Runs start while Assieme is open, also when only its menu bar item shows/);
});

test("the page says that a run with Full control merges by itself", async () => {
  await open([row({})]);
  screen.getByText("Each run works in its own copy and waits in Review.");
  screen.getByRole("button", { name: "About Scheduled runs" });
  screen.getByText("With Full control, a run merges and pushes its own work without asking you.");
  screen.getByText("A run missed while Assieme was closed or the Mac slept starts once when it is back.");
});

test("a row is a time, a name with its project, and one line; who runs it is said on pointing", async () => {
  await open([row({})]);
  const text = screen.getByText("Nightly tests").closest<HTMLElement>(".set-text")!;
  expect(text.textContent).toBe("Nightly tests in shopNext: tomorrow at 02:00.");
  expect(text).toHaveAttribute("tabindex", "0");
  expect(document.getElementById(text.getAttribute("aria-describedby")!)!.textContent).toContain("One agent: Claude Code, its default model.");
});

test.each<[Every, string, string]>([
  [{ kind: "day", at: "02:00" }, "02:00", "Every day"],
  [{ kind: "week", day: 0, at: "07:00" }, "07:00", "Mondays"],
  [{ kind: "hours", n: 6 }, "6 hours", "Every"],
  [{ kind: "hours", n: 1 }, "1 hour", "Every"],
  [{ kind: "minutes", n: 30 }, "30 min", "Every"],
])("the tile of %j", (every, big, small) => expect(tile(every)).toEqual({ big, small }));

test("what a row says on pointing: the team, the next run while it isn’t paused, and a skipped one", () => {
  const now = new Date(2026, 10, 11, 17, 0);
  const s = row({ preset_label: "ml-pipeline (saved)", who: "Claude Code, Sonnet and Opus", next: new Date(2026, 10, 11, 18, 0).toISOString() }) as Schedule;
  expect(about(s, now)).toEqual(["Saved team `ml-pipeline`: Claude Code, Sonnet and Opus.", "Next run today at 18:00."]);
  expect(about({ ...s, state: "running", note: "The run yesterday at 18:00 was skipped because the last run was still going." }, now).slice(1)).toEqual([
    "Next run today at 18:00. This run ends when its agents say they are done.",
    "The run yesterday at 18:00 was skipped because the last run was still going.",
  ]);
  expect(about({ ...s, paused: true }, now)).toHaveLength(1);
});

test("a running run offers Open, and Stop run in its menu", async () => {
  const onOpen = await open([row({ state: "running", result: "running", line: "Running since 12:00" })]);
  expect(screen.getByText("Running since 12:00")).toHaveClass("sched-line", "running");
  await click("Open");
  expect(onOpen).toHaveBeenCalledWith("nightly-tests", null);
  b.scheduleStop.mockResolvedValue([row({ result: "stopped" })]);
  await menu("Stop run…");
  await click("Keep it running");
  expect(b.scheduleStop).not.toHaveBeenCalled();
  await menu("Stop run…");
  fireEvent.click(within(screen.getByRole("dialog", { name: "Stop the run of Nightly tests?" })).getByRole("button", { name: "Stop run" }));
  await flush();
  expect(b.scheduleStop).toHaveBeenCalledWith("s1");
});

test("a run held at its limit says so in the note colour and still opens", async () => {
  const line = "Reached its limit today. It goes on after midnight.";
  await open([row({ state: "running", result: "running", limit: true, line })]);
  expect(screen.getByText(line)).toHaveClass("sched-line", "warn");
  screen.getByRole("button", { name: "Open" });
});

test("a finished run opens its branch in Review", async () => {
  const onOpen = await open([row({ result: "finished", review_role: "nightly-tests-builder" })]);
  await click("Review");
  expect(onOpen).toHaveBeenCalledWith("nightly-tests", "nightly-tests-builder");
});

test("a run that couldn't start can try again now, and says why if it can't", async () => {
  await open([row({ result: "failed", line: "Didn’t start today at 02:00: the folder is gone." })]);
  b.scheduleRunNow.mockRejectedValue(new Error("run: It is running now."));
  await click("Try again now");
  expect(b.scheduleRunNow).toHaveBeenCalledWith("s1");
  expect(screen.getByText("It is running now.")).toBeInTheDocument();
});

test("pause and resume", async () => {
  await open([row({ paused: true, state: "paused", line: "Paused" })]);
  await click("More for Nightly tests");
  expect(screen.queryByRole("menuitem", { name: /^Pause schedule/ })).toBeNull();
  await click("More for Nightly tests"); // close it again
  b.schedulePause.mockResolvedValue([row({})]);
  await click("Resume");
  expect(b.schedulePause).toHaveBeenCalledWith("s1", false);
  await menu(/^Pause schedule/);
  expect(b.schedulePause).toHaveBeenLastCalledWith("s1", true);
});

test("a new weekly schedule is saved with its day and time", async () => {
  await open([]);
  await click("New schedule");
  b.pickFolder.mockResolvedValue("/Users/x/shop");
  b.checkProject.mockResolvedValue({ ok: true });
  fireEvent.change(screen.getByPlaceholderText("Name this schedule"), { target: { value: "Deps" } });
  await click("Choose…");
  fireEvent.change(screen.getByPlaceholderText("Describe the task for each run"), { target: { value: "Update the dependencies." } });
  chooseSaved();
  fireEvent.click(screen.getByRole("radio", { name: "Weekly" }));
  fireEvent.click(screen.getByRole("button", { name: /^Day / }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: "Wednesday" }));
  fireEvent.change(screen.getByRole("textbox", { name: "Time" }), { target: { value: "07:30" } });
  b.scheduleSave.mockResolvedValue([row({ name: "Deps" })]);
  await click("Save");
  expect(b.scheduleSave).toHaveBeenCalledWith({ name: "Deps", project: "/Users/x/shop", preset: "saved:cheap", task: "Update the dependencies.",
    every: { kind: "week", day: 2, at: "07:30" } });
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("a new schedule runs one agent set up in the sheet, as an inline team", async () => {
  b.teamPresets.mockResolvedValue({ models: { claude: { models: [{ id: "opus", label: "Opus", efforts: [] }], efforts: [] }, codex: { models: [], efforts: [] } } });
  await open([]);
  await click("New schedule");
  b.pickFolder.mockResolvedValue("/Users/x/shop");
  b.checkProject.mockResolvedValue({ ok: true });
  fireEvent.change(screen.getByPlaceholderText("Name this schedule"), { target: { value: "Tests" } });
  await click("Choose…");
  fireEvent.change(screen.getByPlaceholderText("Describe the task for each run"), { target: { value: "Run the tests." } });
  screen.getByText("builder");
  expect(screen.getByRole("button", { name: "Uses Claude Code, default model" })).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Daily limit No limit" })).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: /^Uses / }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: "Claude Code, Opus" }));
  fireEvent.click(screen.getByRole("button", { name: /^Permissions / }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: "Read only" }));
  b.scheduleSave.mockResolvedValue([row({ name: "Tests" })]);
  await click("Save");
  expect(b.scheduleSave).toHaveBeenCalledWith({ name: "Tests", project: "/Users/x/shop", preset: "", task: "Run the tests.", every: { kind: "day", at: "02:00" },
    inline: { role: "builder", agent: "claude", model: "opus", level: "read-only", daily_limit: null } });
});

test("editing an inline schedule shows its own agent, permissions and limit", async () => {
  await open([row({ preset: "", inline: { role: "builder", agent: "codex", model: null, level: "trusted", daily_limit: 5000000 } })]);
  await menu("Edit…");
  screen.getByRole("button", { name: "Uses Codex, default model" });
  screen.getByRole("button", { name: "Permissions Trusted" });
  screen.getByRole("button", { name: "Daily limit 5M tokens" });
});

test("a folder that needs setting up says so, and a refusal shows by its field", async () => {
  await open([]);
  await click("New schedule");
  b.pickFolder.mockResolvedValue("/Users/x/plain");
  b.checkProject.mockResolvedValue({ ok: false, reason: "This folder has no saved version yet.", setup: true });
  await click("Choose…");
  expect(screen.getByText("This folder has no saved version yet.")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Set up this folder" })).toBeInTheDocument();
  fireEvent.change(screen.getByPlaceholderText("Name this schedule"), { target: { value: "n" } });
  fireEvent.change(screen.getByPlaceholderText("Describe the task for each run"), { target: { value: "t" } });
  fireEvent.click(screen.getByRole("radio", { name: "Every few hours" }));
  b.scheduleSave.mockRejectedValue(new Error("project: This folder has no saved version yet. Set it up first."));
  await click("Save");
  expect(b.scheduleSave.mock.calls[0][0].every).toEqual({ kind: "hours", n: 6 });
  expect(screen.getByText("This folder has no saved version yet. Set it up first.")).toBeInTheDocument();
});

test("Delete asks first, and the default key, Escape and Keep it all keep the schedule", async () => {
  await open([row({ name: "Lint fixes" })]);
  await menu("Edit…", "Lint fixes");
  expect(screen.queryByText(/Runs start while Assieme is open, menu bar included/)).toBeNull();
  const ask = () => screen.getByRole("dialog", { name: "Delete “Lint fixes”?" });
  b.scheduleRemove.mockResolvedValue([]);
  await click("Delete schedule…");
  expect(within(ask()).getByRole("button", { name: "Keep it" })).toHaveFocus(); // Return keeps it
  expect(ask()).toHaveTextContent("It won’t run again. A run going now carries on, and what its runs committed stays in Review.");
  await click("Keep it");
  await click("Delete schedule…");
  fireEvent.keyDown(ask(), { key: "Escape" });
  await flush();
  expect(screen.getByRole("dialog", { name: "Edit schedule" })).toBeInTheDocument(); // Escape closed only the question
  expect(b.scheduleRemove).not.toHaveBeenCalled();
  await click("Delete schedule…");
  fireEvent.click(within(ask()).getByRole("button", { name: "Delete schedule" }));
  await flush();
  expect(b.scheduleRemove).toHaveBeenCalledWith("s1");
  expect(screen.getByText("No schedules yet")).toBeInTheDocument();
});

test("the team choices load when the page or a sheet opens, not on every poll", async () => {
  vi.useFakeTimers();
  try {
    b.scheduleList.mockResolvedValue({ schedules: [], teams: TEAMS });
    render(<Schedules onOpen={vi.fn()} />);
    await act(async () => {});
    expect(b.scheduleList).toHaveBeenLastCalledWith(true);
    await act(async () => { vi.advanceTimersByTime(5000); });
    expect(b.scheduleList).toHaveBeenLastCalledWith();
    fireEvent.click(screen.getByRole("button", { name: "New schedule" }));
    await act(async () => {});
    expect(b.scheduleList).toHaveBeenLastCalledWith(true);
  } finally {
    vi.useRealTimers();
  }
});

test("next run in words", () => {
  const now = new Date(2026, 10, 11, 17, 0); // a Wednesday
  expect(dayWords(nextRun({ kind: "day", at: "02:00" }, now), now)).toBe("tomorrow at 02:00");
  expect(dayWords(nextRun({ kind: "day", at: "18:00" }, now), now)).toBe("today at 18:00");
  expect(dayWords(nextRun({ kind: "week", day: 0, at: "07:00" }, now), now)).toBe("Monday at 07:00");
  expect(dayWords(nextRun({ kind: "hours", n: 6 }, now), now)).toBe("today at 23:00");
});

test("Escape closes only the sheet", async () => {
  await open([]);
  const outer = vi.fn();
  window.addEventListener("keydown", outer);
  await click("New schedule");
  fireEvent.keyDown(screen.getByRole("dialog", { name: "New schedule" }), { key: "Escape" });
  await flush();
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(outer).not.toHaveBeenCalled();
  window.removeEventListener("keydown", outer);
});

test("a click beside the panel closes it only while its form is unchanged", async () => {
  await open([]);
  const beside = () => fireEvent.click(document.querySelector(".ui-side-scrim")!);
  await click("New schedule");
  beside();
  expect(screen.queryByRole("dialog")).toBeNull();
  await click("New schedule");
  fireEvent.change(screen.getByLabelText("What to do"), { target: { value: "Run the tests." } });
  beside();
  expect(screen.getByLabelText("What to do")).toHaveValue("Run the tests.");
  await click("Cancel");
  await click("New schedule");
  fireEvent.click(screen.getByRole("radio", { name: "Weekly" })); // a choice counts as much as typed text
  beside();
  expect(screen.getByRole("dialog", { name: "New schedule" })).toBeInTheDocument();
});

test("a schedule that repeats in minutes keeps its repeat when its name is edited, and the minutes can be changed", async () => {
  await open([row({ every: { kind: "minutes", n: 30 }, when: "Every 30 minutes" })]);
  await menu("Edit…");
  expect(screen.getByRole("radio", { name: "Every few minutes" })).toHaveAttribute("aria-checked", "true");
  expect(screen.getByRole("textbox", { name: "Minutes" })).toHaveValue("30");
  fireEvent.change(screen.getByPlaceholderText("Name this schedule"), { target: { value: "Half-hourly tests" } });
  b.scheduleSave.mockRejectedValueOnce(new Error("every: Choose between 5 and 1440 minutes.")).mockResolvedValue([row({})]);
  await click("Save");
  expect(b.scheduleSave.mock.calls[0][0]).toMatchObject({ name: "Half-hourly tests", every: { kind: "minutes", n: 30 } });
  fireEvent.change(screen.getByRole("textbox", { name: "Minutes" }), { target: { value: "45" } });
  await click("Save");
  expect(b.scheduleSave.mock.calls[1][0].every).toEqual({ kind: "minutes", n: 45 });
});

test("the schedule's own agent keeps its name when the panel is saved", async () => {
  await open([row({ preset: "", inline: { role: "reviewer", agent: "claude", model: null, level: "read-only", daily_limit: null } })]);
  await menu("Edit…");
  expect(document.querySelector(".team-agent")!.textContent).toBe("reviewer");
  b.scheduleSave.mockRejectedValue(new Error("run: The service is away."));
  await click("Save");
  expect(b.scheduleSave.mock.calls[0][0].inline.role).toBe("reviewer"); // an edit elsewhere never makes it a builder
});

test("One agent and Saved team are one choice; switching back keeps the agent's settings", async () => {
  await open([row({ preset: "", inline: { role: "builder", agent: "codex", model: null, level: "trusted", daily_limit: null } })]);
  await menu("Edit…");
  const menus = () => screen.queryAllByRole("button", { name: /^(Uses|Permissions|Daily limit) / });
  const save = () => screen.getByRole("button", { name: "Save" });
  fireEvent.click(screen.getByRole("radio", { name: "Saved team" }));
  expect(menus()).toHaveLength(0);
  expect(save()).toBeDisabled(); // no team chosen yet
  chooseSaved();
  screen.getByRole("button", { name: "Saved team cheap" });
  screen.getByText("Its agents, models, permissions and daily limits apply to every run.");
  expect(save()).toBeEnabled();
  fireEvent.click(screen.getByRole("radio", { name: "One agent" }));
  expect(menus()).toHaveLength(3);
  screen.getByRole("button", { name: "Permissions Trusted" });
  b.scheduleSave.mockRejectedValue(new Error("run: The service is away."));
  await click("Save");
  expect(b.scheduleSave.mock.calls[0][0]).toMatchObject({ preset: "", inline: { agent: "codex", level: "trusted", daily_limit: null } });
});

test("without any saved team, Saved team is disabled and says why", async () => {
  b.scheduleList.mockResolvedValue({ schedules: [], teams: [TEAMS[0], { id: "full", label: "Full team", who: "" }] });
  render(<Schedules onOpen={vi.fn()} />);
  await flush();
  await click("New schedule");
  const saved = screen.getByRole("radio", { name: "Saved team" });
  expect(saved).toHaveAttribute("aria-disabled", "true"); // it takes focus to say why
  expect(document.getElementById(saved.getAttribute("aria-describedby")!)!.textContent).toBe("You have no saved team yet");
  fireEvent.click(saved);
  expect(saved).toHaveAttribute("aria-checked", "false");
});

test("before the teams have loaded, Saved team doesn’t say there is none", async () => {
  b.scheduleList.mockReturnValue(new Promise(() => {}));
  render(<Schedules onOpen={vi.fn()} />);
  await flush();
  await click("New schedule");
  expect(screen.queryByText("You have no saved team yet")).toBeNull();
});

test("opening the page marks the runs that didn't start as seen, once", async () => {
  vi.useFakeTimers();
  try {
    b.scheduleList.mockResolvedValue({ schedules: [], teams: TEAMS });
    b.scheduleSeen.mockResolvedValue({ ok: true });
    render(<Schedules onOpen={vi.fn()} />);
    await act(async () => {});
    await act(async () => { vi.advanceTimersByTime(15000); });
    expect(b.scheduleSeen).toHaveBeenCalledTimes(1);
  } finally {
    vi.useRealTimers();
  }
});

test("a list that couldn't be read says so only until the service answers; a refused button press stays", async () => {
  vi.useFakeTimers();
  try {
    const poll = () => act(async () => { vi.advanceTimersByTime(5000); });
    b.scheduleList.mockResolvedValue({ schedules: [row({ result: "failed" })], teams: TEAMS });
    render(<Schedules onOpen={vi.fn()} />);
    await act(async () => {});
    b.scheduleList.mockRejectedValueOnce(new Error("The service is away."));
    await poll();
    screen.getByText("The service is away.");
    await poll();
    expect(screen.queryByText("The service is away.")).toBeNull();
    b.scheduleRunNow.mockRejectedValue(new Error("run: It is running now."));
    fireEvent.click(screen.getByRole("button", { name: "Try again now" }));
    await act(async () => {});
    await poll();
    screen.getByText("It is running now.");
  } finally {
    vi.useRealTimers();
  }
});

test("a schedule saved with the older one-agent preset keeps it and gets no daily limit unless its agent is changed", async () => {
  await open([row({})]);
  await menu("Edit…");
  expect(screen.getByRole("button", { name: "Daily limit No limit" })).toBeInTheDocument();
  fireEvent.change(screen.getByPlaceholderText("Name this schedule"), { target: { value: "Tests at night" } });
  b.scheduleSave.mockRejectedValue(new Error("run: The service is away."));
  await click("Save");
  expect(b.scheduleSave.mock.calls[0][0]).toEqual({ id: "s1", name: "Tests at night", project: "/Users/x/shop", preset: "one-agent", task: "Run the tests.",
    every: { kind: "day", at: "02:00" } });
  fireEvent.click(screen.getByRole("button", { name: /^Permissions / }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: "Read only" }));
  await click("Save");
  expect(b.scheduleSave.mock.calls[1][0]).toMatchObject({ preset: "",
    inline: { role: "builder", agent: "claude", model: null, level: "read-only", daily_limit: null } });
});

test("a new schedule's agent starts from the defaults for new teams; a saved one keeps its own", async () => {
  b.getSettings.mockResolvedValue({ defaults: { agent: "codex", model: "gpt-5.5", level: "trusted", container: true, daily_limit: 5000000 } });
  await open([row({ preset: "", inline: { role: "builder", agent: "claude", model: null, level: "safe", daily_limit: null } })]);
  await click("New schedule");
  screen.getByRole("button", { name: "Uses codex, gpt-5.5" });
  screen.getByRole("button", { name: "Permissions Trusted" });
  screen.getByRole("button", { name: "Daily limit 5M tokens" });
  screen.getByText(/^It runs in a container/);
  fireEvent.click(document.querySelector(".ui-side-scrim")!);
  expect(screen.queryByRole("dialog")).toBeNull(); // the person has changed no field
  await menu("Edit…");
  screen.getByRole("button", { name: "Uses Claude Code, default model" });
  screen.getByRole("button", { name: "Permissions Safe" });
});
