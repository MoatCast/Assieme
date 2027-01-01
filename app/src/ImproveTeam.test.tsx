import { fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import ImproveTeam from "./ImproveTeam";
import { flush } from "./test/helpers";

const finding = (id: string, extra = {}) =>
  ({ id, title: `${id} title`, detail: `${id} detail`, restart: false, copy: null, to: ["a"], action: "Review", ...extra });
const found = (name: string, agents = 2) => ({ name, kind: "found", agents });

/** "Choose a team to improve": a whole row is the key. */
const choose = (name: string) => screen.getByRole("button", { name: new RegExp(`^${name},`) });

beforeEach(() => {
  vi.resetAllMocks();
  b.teamBand.mockResolvedValue({});
  b.listTeams.mockResolvedValue({ teams: [found("shop"), { name: "mine", kind: "assieme", agents: 3 }], found_agents: [["builder", "shop"], ["writer", "docs"], ["reviewer", "shop"]].map(([name, group]) => ({ name, group, cwd: "/p" })) });
  b.teamImprove.mockResolvedValue({
    team: "shop", found: true, in_place: ["safe permissions"],
    findings: [finding("practices", { action: "Add the instructions…" }), finding("folder:a", { restart: true })],
  });
});

async function show() {
  render(<ImproveTeam onClose={vi.fn()} outside onValues={vi.fn()} />);
  await flush();
  await flush();
}

test("one team started outside Assieme opens straight away", async () => {
  await show();
  expect(b.teamImprove).toHaveBeenCalledWith("shop");
  screen.getByRole("dialog", { name: "Improve shop" });
  screen.getByText("Started outside Assieme. 2 suggestions.");
});

test("the suggestion that restarts the team is drawn apart; the others show their short line, marks and count", async () => {
  b.teamImprove.mockResolvedValue({ team: "shop", found: true, in_place: [], findings: [
    finding("refused:a:rm", { title: "A command keeps being refused", action: "Review the rule", agent: "a", short: "`a` tried `rm -rf x`",
      marks: { kind: "refused", count: 6 }, evidence: "6 times, blocked by a rule", detail: "a tried `rm -rf x` 6 times." }),
    finding("messages:a", { agent: "a", short: "`a` could send `b` fewer, cheaper ones", after: "`a` now sends `b` fewer, cheaper ones",
      marks: { kind: "messages", count: 3, total: 14 }, evidence: "11 of 14 today, 18% of tokens" }),
    finding("folder:builder", { title: "Agents share one copy", restart: true, action: "Bring into Assieme…", agents: ["builder", "reviewer"],
      short: "`builder` and `reviewer` can edit the same files." })] });
  await show();
  const main = document.querySelector(".improve-main")!;
  expect(main.textContent).toContain("Agents share one copy");
  expect(main.textContent).toContain("builder and reviewer can edit the same files.");
  expect(main.querySelectorAll(".ui-face")).toHaveLength(4); // two now in one box, two apart in Assieme
  screen.getByText("Bring into Assieme: their conversations and unsaved edits come along");
  const [refused, messages] = [...document.querySelectorAll(".improve-row")];
  expect(refused.querySelectorAll(".improve-marks > *")).toHaveLength(6);
  expect(refused.textContent).toContain("6 times, blocked by a rule");
  expect(messages.querySelectorAll(".improve-square")).toHaveLength(14);
  expect(messages.querySelectorAll(".improve-square.on")).toHaveLength(3);
  // the full reason opens from Review the rule
  expect(refused.textContent).not.toContain("6 times.");
  const review = screen.getByRole("button", { name: "Review the rule" });
  fireEvent.click(review);
  expect(review).toHaveAttribute("aria-expanded", "true");
  expect(refused.textContent).toContain("a tried rm -rf x 6 times.");
  expect(refused.textContent).toContain("Assieme leaves your rules and briefs as they are. Change them where the agent reads them; it picks them up at its next start.");
});

test("a row's key is labelled with the action the runtime sends; its × hides the row", async () => {
  b.teamImprove.mockResolvedValue({ team: "shop", found: true, in_place: [],
    findings: [finding("practices", { action: "Add the Mac rules" }), finding("other")] });
  await show();
  screen.getByRole("button", { name: "Add the Mac rules" });
  fireEvent.click(screen.getAllByRole("button", { name: "Hide this suggestion" })[0]);
  expect(screen.queryByText("practices title")).toBeNull();
  screen.getByText("other title");
});

test("a restart fix asks before bringing the team in, and Return keeps the agents as they are", async () => {
  await show();
  fireEvent.click(screen.getByRole("button", { name: "Review" }));
  const sheet = screen.getByRole("dialog", { name: "Bring shop into Assieme?" });
  expect(sheet.textContent).toContain("Both restart, each in its own copy. Their conversations and unsaved edits come along, and the old sessions stop.");
  expect(screen.queryByRole("switch")).toBeNull();
  const keep = screen.getByRole("button", { name: "Keep them as they are" });
  expect(keep).toHaveFocus();
  expect(document.body.textContent).not.toContain("This cannot be undone.");
  fireEvent.keyDown(keep, { key: "Enter" });
  fireEvent.click(keep);
  expect(screen.queryByRole("dialog", { name: "Bring shop into Assieme?" })).toBeNull();
  expect(b.teamBringIn).not.toHaveBeenCalled();
});

test("Escape in the Bring-in sheet keeps the agents, and Return on Bring in does too", async () => {
  await show();
  fireEvent.click(screen.getByRole("button", { name: "Review" }));
  fireEvent.keyDown(screen.getByRole("dialog", { name: "Bring shop into Assieme?" }), { key: "Escape" });
  expect(screen.queryByRole("dialog", { name: "Bring shop into Assieme?" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Review" }));
  fireEvent.keyDown(screen.getByRole("dialog", { name: "Bring shop into Assieme?" }).querySelector(".improve-confirm")!, { key: "Enter" });
  expect(screen.queryByRole("dialog", { name: "Bring shop into Assieme?" })).toBeNull();
  expect(b.teamBringIn).not.toHaveBeenCalled();
});

test("a lone agent is spoken of as one", async () => {
  b.listTeams.mockResolvedValue({ teams: [found("shop", 1)], found_agents: [{ name: "builder", group: "shop", cwd: "/p" }] });
  await show();
  fireEvent.click(screen.getByRole("button", { name: "Review" }));
  expect(screen.getByRole("dialog", { name: "Bring shop into Assieme?" }).textContent).toContain("It restarts in its own copy. Its conversation and unsaved edits come along, and the old session stops.");
  screen.getByRole("button", { name: "Bring 1 agent in" });
  screen.getByRole("button", { name: "Keep it as it is" });
});

test("the whole team comes in at once: every row that needs a restart is done", async () => {
  b.teamBringIn.mockResolvedValue({ team: "shop", agents: 2 });
  b.teamImprove.mockResolvedValue({ team: "shop", found: true, in_place: [],
    findings: ["folder:a", "folder:b"].map((id) => finding(id, { restart: true, action: "Bring into Assieme…" })) });
  await show();
  fireEvent.click(screen.getAllByRole("button", { name: "Bring into Assieme…" })[0]);
  fireEvent.click(screen.getByRole("button", { name: "Bring 2 agents in" }));
  await flush();
  expect(screen.getAllByText("Applied")).toHaveLength(2);
  expect(screen.queryByRole("button", { name: "Bring into Assieme…" })).toBeNull();
});

test("Bring in asks the service once for the whole team", async () => {
  b.teamBringIn.mockResolvedValue({ team: "shop", agents: 2 });
  await show();
  fireEvent.click(screen.getByRole("button", { name: "Review" }));
  fireEvent.click(screen.getByRole("button", { name: "Bring 2 agents in" }));
  await flush();
  expect(b.teamBringIn).toHaveBeenCalledExactlyOnceWith("shop");
  screen.getByText("Applied");
});

test("a refused bring-in says why and keeps the sheet open", async () => {
  b.teamBringIn.mockRejectedValue(new Error("shop is already in Assieme."));
  await show();
  fireEvent.click(screen.getByRole("button", { name: "Review" }));
  fireEvent.click(screen.getByRole("button", { name: "Bring 2 agents in" }));
  await flush();
  screen.getByRole("alert");
  screen.getByRole("dialog", { name: "Bring shop into Assieme?" });
});

test("rules for an agent Assieme can't reach: the first three, all of them on request, then Copy", async () => {
  const writeText = vi.fn().mockResolvedValue(undefined);
  Object.assign(navigator, { clipboard: { writeText } });
  const copy = "assieme: your owner added these.\n- Rule one\n- Rule two\n- Rule three\n- Rule four";
  b.teamImprove.mockResolvedValue({ team: "shop", found: true, in_place: [],
    findings: [finding("practices", { copy, to: ["reviewer"], action: "Add the instructions…" })] });
  await show();
  fireEvent.click(screen.getByRole("button", { name: "Add the instructions…" }));
  const sheet = screen.getByRole("dialog", { name: "reviewer lacks Assieme’s instructions" });
  expect(sheet.textContent).toContain("Paste them to reviewer as its next message.");
  expect(screen.queryByText(/Rule four/)).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Show all 4 lines" }));
  expect(document.body.textContent).toContain("- Rule four");
  fireEvent.click(screen.getByRole("button", { name: "Copy the lines" }));
  await flush();
  expect(writeText).toHaveBeenCalledWith(copy);
  screen.getByText("Applied");
  expect(screen.queryByRole("dialog", { name: /Assieme’s instructions/ })).toBeNull();
});

test("rules that answer one suggestion keep its title", async () => {
  b.teamImprove.mockResolvedValue({ team: "shop", found: true, in_place: [],
    findings: [finding("stopping:a", { title: "No stop rules", copy: "Rules:\n- Rule one", to: ["a", "b"], action: "Add stop rules" })] });
  await show();
  screen.getByText("Add stop rules: it asks you after five fixes, from its next task");
  fireEvent.click(screen.getByRole("button", { name: "Add stop rules" }));
  expect(screen.getByRole("dialog", { name: "No stop rules" }).textContent).toContain("Paste it to a and b as their next message.");
});

test("several teams: choose one first", async () => {
  b.listTeams.mockResolvedValue({ teams: [found("shop"), found("docs", 1)], found_agents: [["builder", "shop"], ["reviewer", "shop"], ["writer", "docs"]].map(([name, group]) => ({ name, group, cwd: "/p" })) });
  await show();
  expect(b.teamImprove).not.toHaveBeenCalled();
  screen.getByRole("button", { name: "docs, 1 agent" });
  expect(within(choose("shop")).getAllByRole("img", { hidden: true }).map((i) => i.getAttribute("aria-label")!.split(/\W/)[0])).toEqual(["builder", "reviewer"]);
  screen.getByRole("button", { name: "Close" });
  fireEvent.click(choose("docs"));
  await flush();
  expect(b.teamImprove).toHaveBeenCalledWith("docs");
});

test("nothing to improve", async () => {
  b.teamImprove.mockResolvedValue({ team: "shop", found: true, in_place: ["team practices"], findings: [] });
  await show();
  screen.getByRole("dialog", { name: "shop needs no changes" });
  screen.getByText("It matches the recommended setup.");
  screen.getByRole("button", { name: "Done" });
});

test("no team outside Assieme", async () => {
  b.listTeams.mockResolvedValue({ teams: [], found_agents: [] });
  await show();
  screen.getByRole("dialog", { name: "No teams outside Assieme" });
  screen.getByText("A team appears here while its agents run.");
});

test("with agents started outside Assieme hidden, it says so and can show them", async () => {
  const values = { show_found_teams: true };
  const onValues = vi.fn();
  const sheet = (outside: boolean) => <ImproveTeam onClose={vi.fn()} outside={outside} onValues={onValues} />;
  b.listTeams.mockResolvedValueOnce({ teams: [], found_agents: [] });
  b.setSetting.mockRejectedValueOnce(new Error("The settings file could not be written.")).mockResolvedValue(values);
  const { rerender } = render(sheet(false));
  onValues.mockImplementation(() => rerender(sheet(true))); // as Settings does with the new values
  await flush();
  expect(document.body.textContent).not.toContain("No teams outside Assieme");
  const on = () => fireEvent.click(screen.getByRole("button", { name: "Turn it on" }));
  on();
  await flush();
  expect(screen.getByRole("alert").textContent).toBe("The settings file could not be written.");
  on();
  await flush();
  await flush();
  expect(b.setSetting).toHaveBeenLastCalledWith("show_found_teams", true);
  expect(onValues).toHaveBeenCalledWith(values);
  expect(b.teamImprove).toHaveBeenCalledWith("shop");
});

test("an applied row counts in the line above, and has no Undo", async () => {
  b.teamImprove.mockResolvedValue({ team: "shop", found: true, in_place: [],
    findings: [finding("practices", { copy: "Team rules:\n- Rule one", to: ["reviewer"], action: "Add the instructions…" }), finding("other")] });
  Object.assign(navigator, { clipboard: { writeText: vi.fn().mockResolvedValue(undefined) } });
  await show();
  fireEvent.click(screen.getByRole("button", { name: "Add the instructions…" }));
  fireEvent.click(screen.getByRole("button", { name: "Copy the line" }));
  await flush();
  screen.getByText("Started outside Assieme. 2 suggestions, 1 applied.");
  screen.getByText("Applied");
  expect(screen.queryByRole("button", { name: "Undo" })).toBeNull();
  expect(document.body.textContent).not.toContain("can be undone");
});

test("a team checked again after the improvements says none is left", async () => {
  b.teamBringIn.mockResolvedValue({ team: "shop", agents: 2 });
  await show();
  fireEvent.click(screen.getByRole("button", { name: "Review" }));
  b.teamImprove.mockResolvedValue({ team: "shop", found: false, in_place: [], findings: [] });
  fireEvent.click(screen.getByRole("button", { name: "Bring 2 agents in" }));
  await flush();
  screen.getByRole("dialog", { name: "shop needs no changes" });
});
