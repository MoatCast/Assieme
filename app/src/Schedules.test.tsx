import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import Schedules, { dayWords, nextRun } from "./Schedules";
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

beforeEach(() => vi.resetAllMocks());

test("an empty page shows examples and a New schedule button", async () => {
  await open([]);
  expect(screen.getByText("No schedules yet")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "New schedule" })).toBeInTheDocument();
  screen.getByText(/Runs start while Assieme is open, also when only its menu bar item shows/);
});

test("a row names the agents and models that will run", async () => {
  await open([row({})]);
  screen.getByText((_, el) => el?.tagName === "DIV" && el.textContent === "shop, every day at 02:00, one agent: Claude Code, its default model");
});

test("a running run offers Open and Stop run, and shows a skipped time", async () => {
  const onOpen = await open([row({ state: "running", result: "running", line: "Running now, started 12:00.", note: "Skipped 18:00: the last run was still going." })]);
  expect(screen.getByText("Skipped 18:00: the last run was still going.")).toBeInTheDocument();
  await click("Open");
  expect(onOpen).toHaveBeenCalledWith("nightly-tests", null);
  b.scheduleStop.mockResolvedValue([row({ result: "stopped" })]);
  await click("Stop run…");
  await click("Keep it running");
  expect(b.scheduleStop).not.toHaveBeenCalled();
  await click("Stop run…");
  fireEvent.click(within(screen.getByRole("dialog", { name: "Stop the run of Nightly tests?" })).getByRole("button", { name: "Stop run" }));
  await flush();
  expect(b.scheduleStop).toHaveBeenCalledWith("s1");
});

test("a finished run opens its branch in Review", async () => {
  const onOpen = await open([row({ result: "finished", review_role: "nightly-tests-builder" })]);
  await click("Review");
  expect(onOpen).toHaveBeenCalledWith("nightly-tests", "nightly-tests-builder");
});

test("a run that couldn't start can try again now, and says why if it can't", async () => {
  await open([row({ result: "failed", line: "Couldn’t start today at 02:00: the folder is gone." })]);
  b.scheduleRunNow.mockRejectedValue(new Error("run: It is running now."));
  await click("Try again now");
  expect(b.scheduleRunNow).toHaveBeenCalledWith("s1");
  expect(screen.getByText("It is running now.")).toBeInTheDocument();
});

test("pause and resume", async () => {
  await open([row({ paused: true, state: "paused", line: "Paused. It won’t start until you resume it." })]);
  expect(screen.queryByRole("button", { name: "Pause" })).toBeNull();
  b.schedulePause.mockResolvedValue([row({})]);
  await click("Resume");
  expect(b.schedulePause).toHaveBeenCalledWith("s1", false);
});

test("a new weekly schedule is saved with its day and time", async () => {
  await open([]);
  await click("New schedule");
  b.pickFolder.mockResolvedValue("/Users/x/shop");
  b.checkProject.mockResolvedValue({ ok: true });
  fireEvent.change(screen.getByPlaceholderText("Name this schedule"), { target: { value: "Deps" } });
  await click("Choose…");
  fireEvent.change(screen.getByPlaceholderText("Describe the task for each run"), { target: { value: "Update the dependencies." } });
  fireEvent.click(screen.getByRole("button", { name: /^Saved team / }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: /^cheap \(saved\)/ }));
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
  expect(screen.getByRole("button", { name: "Daily limit 2M tokens" })).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: /^Uses / }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: "Claude Code, Opus" }));
  fireEvent.click(screen.getByRole("button", { name: /^Permissions / }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: "Read only" }));
  fireEvent.click(screen.getByRole("button", { name: /^Daily limit / }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: "No limit" }));
  b.scheduleSave.mockResolvedValue([row({ name: "Tests" })]);
  await click("Save");
  expect(b.scheduleSave).toHaveBeenCalledWith({ name: "Tests", project: "/Users/x/shop", preset: "", task: "Run the tests.", every: { kind: "day", at: "02:00" },
    inline: { role: "builder", agent: "claude", model: "opus", level: "read-only", daily_limit: null } });
});

test("editing an inline schedule shows its own agent, permissions and limit", async () => {
  await open([row({ preset: "", inline: { role: "builder", agent: "codex", model: null, level: "trusted", daily_limit: 5000000 } })]);
  await click("Edit");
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

test("Remove asks first, and Keep it or Escape keeps the schedule", async () => {
  await open([row({})]);
  await click("Edit");
  expect(screen.getByRole("dialog", { name: "Edit schedule" })).toBeInTheDocument();
  b.scheduleRemove.mockResolvedValue([]);
  await click("Remove schedule");
  expect(b.scheduleRemove).not.toHaveBeenCalled();
  await click("Keep it");
  expect(screen.queryByRole("dialog", { name: "Remove Nightly tests?" })).toBeNull();
  await click("Remove schedule");
  fireEvent.keyDown(screen.getByRole("dialog", { name: "Remove Nightly tests?" }), { key: "Escape" });
  await flush();
  expect(screen.queryByRole("dialog", { name: "Remove Nightly tests?" })).toBeNull();
  expect(screen.getByRole("dialog", { name: "Edit schedule" })).toBeInTheDocument(); // Escape closed only the question
  await click("Remove schedule");
  fireEvent.click(within(screen.getByRole("dialog", { name: "Remove Nightly tests?" })).getByRole("button", { name: "Remove schedule" }));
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
  await click("Edit");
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

test("the team line names the agents that run: the schedule's own agent, or the chosen saved team's", async () => {
  await open([row({ preset: "", inline: { role: "reviewer", agent: "claude", model: null, level: "read-only", daily_limit: null } })]);
  await click("Edit");
  const line = () => document.querySelector(".team-agent")!.textContent;
  expect(line()).toBe("reviewerOne agent");
  expect(screen.queryByRole("button", { name: /^Team / })).toBeNull();
  b.scheduleSave.mockRejectedValue(new Error("run: The service is away."));
  await click("Save");
  expect(b.scheduleSave.mock.calls[0][0].inline.role).toBe("reviewer"); // an edit elsewhere never makes it a builder
  fireEvent.click(screen.getByRole("button", { name: /^Saved team / }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: /^cheap \(saved\)/ }));
  expect(line()).toBe("cheap (saved): Claude Code, Haiku");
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

test("with a saved team chosen, the one-agent menus are gone, and are back without it", async () => {
  await open([row({ preset: "saved:cheap", preset_label: "cheap (saved)", who: "Claude Code, Haiku" })]);
  await click("Edit");
  const menus = () => screen.queryAllByRole("button", { name: /^(Uses|Permissions|Daily limit) / });
  expect(menus()).toHaveLength(0);
  fireEvent.click(screen.getByRole("button", { name: /^Saved team / }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: "Choose…" }));
  expect(menus()).toHaveLength(3);
});

test("a schedule saved with the older one-agent preset keeps it and gets no daily limit unless its agent is changed", async () => {
  await open([row({})]);
  await click("Edit");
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
