import { fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import ImproveTeam from "./ImproveTeam";
import { flush } from "./test/helpers";

const finding = (id: string, extra = {}) =>
  ({ id, title: `${id} title`, detail: `${id} detail`, restart: false, copy: null, to: ["a"], action: "Review", ...extra });
const found = (name: string, agents = 2) => ({ name, kind: "found", agents });

beforeEach(() => {
  vi.resetAllMocks();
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

test("one team started outside Assieme opens straight away, with what is in place", async () => {
  await show();
  expect(b.teamImprove).toHaveBeenCalledWith("shop");
  expect(document.body.textContent).toContain("shop was started outside Assieme.");
  expect(document.body.textContent).toContain("found 2 improvements. Each applies at the agent’s next task unless its row says otherwise.");
  screen.getByText("Already in place: safe permissions.");
});

test("a row's key is labelled with the action the runtime sends; Hide dismisses the row", async () => {
  b.teamImprove.mockResolvedValue({ team: "shop", found: true, in_place: [],
    findings: [finding("practices", { action: "Add the Mac rules" }), finding("other")] });
  await show();
  screen.getByRole("button", { name: "Add the Mac rules" });
  fireEvent.click(screen.getAllByRole("button", { name: "Hide" })[0]);
  expect(screen.queryByText("practices title")).toBeNull();
  screen.getByText("other title");
});

test("a restart fix asks before bringing the team in, and Return keeps the agents as they are", async () => {
  await show();
  fireEvent.click(screen.getByRole("button", { name: "Review" }));
  const sheet = screen.getByRole("dialog", { name: "Bring shop into Assieme?" });
  expect(sheet.textContent).toContain("builder and reviewer move into Assieme, each in its own copy and with the instructions for its role. Their conversations and unsaved edits come along."
    + "Each old session stops once its new agent runs. If Assieme can’t tell which session is the old one, it leaves it running and tells you.");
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
  expect(screen.getByRole("dialog", { name: "Bring shop into Assieme?" }).textContent).toContain("builder moves into Assieme, in its own copy and with the instructions for its role. Its conversation and unsaved edits come along."
    + "The old session stops once the new agent runs. If Assieme can’t tell which session it is, it leaves it running and tells you.");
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
  expect(screen.getAllByText("Brought in")).toHaveLength(2);
  expect(screen.queryByRole("button", { name: "Bring into Assieme…" })).toBeNull();
});

test("Bring in asks the service once for the whole team", async () => {
  b.teamBringIn.mockResolvedValue({ team: "shop", agents: 2 });
  await show();
  fireEvent.click(screen.getByRole("button", { name: "Review" }));
  fireEvent.click(screen.getByRole("button", { name: "Bring 2 agents in" }));
  await flush();
  expect(b.teamBringIn).toHaveBeenCalledExactlyOnceWith("shop");
  screen.getByText("Brought in");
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
  screen.getByRole("dialog", { name: /An agent lacks Assieme’s instructions/ });
  expect(document.body.textContent).toContain("Copy the 4 lines and paste them to reviewer as its next message. The first three:");
  expect(screen.queryByText(/Rule four/)).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Show all 4 lines" }));
  expect(document.body.textContent).toContain("- Rule four");
  fireEvent.click(screen.getByRole("button", { name: "Copy the lines" }));
  await flush();
  expect(writeText).toHaveBeenCalledWith(copy);
  screen.getByText("Copied");
  expect(screen.queryByRole("dialog", { name: /Assieme’s instructions/ })).toBeNull();
});

test("several teams: choose one first", async () => {
  b.listTeams.mockResolvedValue({ teams: [found("shop"), found("docs", 1)], found_agents: [["builder", "shop"], ["reviewer", "shop"], ["writer", "docs"]].map(([name, group]) => ({ name, group, cwd: "/p" })) });
  await show();
  expect(b.teamImprove).not.toHaveBeenCalled();
  screen.getByText("1 agent");
  const row = screen.getByText("shop").closest<HTMLElement>(".improve-team")!;
  expect(within(row).getAllByRole("img").map((i) => i.getAttribute("aria-label")!.split(/\W/)[0])).toEqual(["builder", "reviewer"]);
  screen.getByRole("button", { name: "Close" });
  fireEvent.click(screen.getAllByRole("button", { name: "Check this team" })[1]);
  await flush();
  expect(b.teamImprove).toHaveBeenCalledWith("docs");
});

test("nothing to improve", async () => {
  b.teamImprove.mockResolvedValue({ team: "shop", found: true, in_place: ["team practices"], findings: [] });
  await show();
  screen.getByRole("dialog", { name: "No improvements to suggest for shop" });
  screen.getByText("This team already matches the recommended setup.");
  screen.getByText("Already in place: team practices.");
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
  expect(document.body.textContent).not.toContain("No teams started outside Assieme are running");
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
  expect(document.body.textContent).toContain("found 2 improvements; 1 is applied. Each applies");
  screen.getByText("Copied");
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
  screen.getByRole("dialog", { name: "No improvements to suggest for shop" });
  screen.getByText("Checked after applying improvements.");
});
