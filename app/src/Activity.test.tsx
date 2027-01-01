import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import type { ActivityRow } from "./bridge";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import Activity, { wordsOf } from "./Activity";

const today = (() => { const d = new Date(); return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`; })();
const row = (id: string, over: Partial<ActivityRow> = {}): ActivityRow =>
  ({ id, at: "14:02", day: today, title: `Row ${id}`, reason: `Because ${id}`, by: "you", ok: true, action: "x", undo: null, agent: null, outcome: null, outcome_at: null, check_until: null, measured: null, problem: null, ...over });
const open = async (rows: ActivityRow[]) => {
  b.activityList.mockResolvedValue({ rows });
  render(<Activity team="shop" pollMs={100000} />);
  await act(async () => {});
};

/** Opens a row and gives its details. */
const details = (id: string) => {
  const words = screen.getByTestId(`row-${id}`).querySelector("button.activity-words")!;
  if (words.getAttribute("aria-expanded") === "false") fireEvent.click(words);
  return document.getElementById(words.getAttribute("aria-controls")!)!;
};
const line = (id: string) => screen.getByTestId(`row-${id}`).querySelector(".line")!;
const choose = async (name: string) => {
  fireEvent.click(screen.getByRole("button", { name: "Activity filter" }));
  fireEvent.click(screen.getByRole("menuitemradio", { name }));
  await act(async () => {});
};

beforeEach(() => { vi.resetAllMocks(); b.listTeams.mockResolvedValue({ teams: [], found_agents: [] }); });

test("one filter asks the brain", async () => {
  await open([]);
  expect(b.activityList).toHaveBeenLastCalledWith("shop", "all", null);
  for (const [name, filter] of [["You", "you"], ["Assieme", "auto"], ["All agents", "agent"], ["Everyone", "all"]]) {
    await choose(name);
    expect(b.activityList).toHaveBeenLastCalledWith("shop", filter, null);
  }
});

test("rows are grouped by day", async () => {
  await open([row("1"), row("2", { day: "2026-01-02" })]);
  expect(screen.getByText("Today")).toBeInTheDocument();
  expect(screen.getByText("2 Jan")).toBeInTheDocument(); // an earlier day reads as the sidebar writes it
  expect(screen.queryByText("Because 1")).toBeNull(); // why is a click away
  expect(details("1")).toHaveTextContent(/^Because 1$/);
});

test("names in a title without an agent are in the code face", async () => {
  await open([row("1", { title: "`.env` stays in the old folder of `builder`" })]);
  expect(screen.getByText(".env").tagName).toBe("CODE");
  expect(line("1")).toHaveTextContent(".env stays in the old folder of builder");
});

test("the button says what the brain says, and rows without one have none", async () => {
  await open([row("1", { undo: { label: "Undo" } }), row("2", { undo: { label: "Stop" } }), row("3")]);
  expect(screen.getByRole("button", { name: "Undo" })).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Stop" })).toBeInTheDocument();
  expect(screen.getByTestId("row-3").querySelector(".activity-end button")).toBeNull(); // its words open its details
});

test("a refused Undo shows its message on the row", async () => {
  b.activityUndo.mockResolvedValue({ ok: false, detail: "This was already undone." });
  await open([row("1", { undo: { label: "Undo" } })]);
  fireEvent.click(screen.getByRole("button", { name: "Undo" }));
  await act(async () => {});
  expect(b.activityUndo).toHaveBeenCalledWith("1");
  expect(screen.getByText("This was already undone.")).toBeInTheDocument();
});

test("Undo refreshes the list, and its button waits while pending", async () => {
  let done: (v: unknown) => void = () => {};
  b.activityUndo.mockReturnValue(new Promise((r) => { done = r; }));
  await open([row("1", { undo: { label: "Undo" } })]);
  const before = b.activityList.mock.calls.length;
  fireEvent.click(screen.getByRole("button", { name: "Undo" }));
  await act(async () => {});
  expect((screen.getByRole("button", { name: "Undo" }) as HTMLButtonElement)).toBeDisabled();
  fireEvent.click(screen.getByRole("button", { name: "Undo" }));
  expect(b.activityUndo).toHaveBeenCalledTimes(1);
  await act(async () => { done({ ok: true, detail: "" }); });
  expect(b.activityList.mock.calls.length).toBeGreaterThan(before);
});

test("an empty list says so", async () => {
  await open([]);
  expect(screen.getByText("No activity yet.")).toBeInTheDocument();
});

test("Stop on an added agent asks first, and Keep it running changes nothing", async () => {
  b.activityUndo.mockResolvedValue({ ok: true, detail: "" });
  await open([row("1", { undo: { label: "Stop", confirm: "This ends `builder-1` and its current work. Its branch and files stay." } })]);
  fireEvent.click(screen.getByRole("button", { name: "Stop" }));
  const asks = screen.getByTestId("row-1").querySelector(".activity-text > .activity-sub")!; // the question stands in the row
  expect(asks.textContent).toBe("This ends builder-1 and its current work. Its branch and files stay.");
  expect(asks.querySelector("code")!.textContent).toBe("builder-1");
  expect(b.activityUndo).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Keep it running" }));
  expect(b.activityUndo).not.toHaveBeenCalled();
  expect(screen.queryByText(/and its current work/)).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Stop" }));
  fireEvent.click(screen.getByRole("button", { name: "Stop it" }));
  await act(async () => {});
  expect(b.activityUndo).toHaveBeenCalledWith("1");
});

test("Assieme's fixes name the agent and the problem, with their outcome as icon and words", async () => {
  await open([row("f", { by: "auto", action: "nudge", agent: "builder-3", title: "Asked builder-3 to try another way", outcome: "still_stuck",
    measured: { minutes: 9, what: "the same test failed 4 times", tokens: null } })]);
  const end = screen.getByText("Still stuck");
  expect(end.querySelector("svg")).not.toBeNull();
  expect(screen.getByTestId("row-f").querySelector(".activity-who")).toHaveTextContent("builder-3");
  expect(line("f")).toHaveTextContent("No progress for 9 min Assieme asked it to try another way");
  expect(details("f")).toHaveTextContent(/^The same test failed 4 times\.$/);
});

test("Send now on a held row sends the held messages and says how many", async () => {
  b.heldSendNow.mockResolvedValue({ sent: 12 });
  await open([row("q", { by: "auto", action: "quiet", agent: "reviewer", held_for: "planner", waiting: true, outcome: "fixed", undo: { label: "Stop" } })]);
  fireEvent.click(screen.getByRole("button", { name: "Deliver now, keep my text" }));
  await act(async () => {});
  expect(b.heldSendNow).toHaveBeenCalledWith("shop", "planner");
  expect(screen.getByText("12 held messages sent.")).toBeInTheDocument();
});

test("Send now on a held row says what keeps the messages", async () => {
  b.heldSendNow.mockResolvedValue({ sent: 0, at: "14:32", text: null, detail: "Answer `planner`'s question first." });
  await open([row("q", { by: "auto", action: "quiet", agent: "reviewer", held_for: "planner", waiting: true, outcome: "fixed", undo: { label: "Stop" } })]);
  fireEvent.click(screen.getByRole("button", { name: "Deliver now, keep my text" }));
  await act(async () => {});
  expect(document.body.textContent).toContain("Answer planner's question first.");
  expect(document.body.textContent).not.toContain("0 held messages");
});

test("a held row whose messages were delivered offers no Deliver now", async () => {
  await open([row("q", { by: "auto", action: "quiet", agent: "reviewer", held_for: "planner", held_until: "13:58", waiting: false, outcome: "fixed", undo: { label: "Stop" } })]);
  expect(screen.getByRole("button", { name: /Stop/ })).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Deliver now, keep my text" })).toBeNull();
});

test("a refusal that arrives as plain text, as the app's bridge sends it, is shown as it is", async () => {
  b.heldSendNow.mockRejectedValue("no method held.send_now");
  await open([row("1", { action: "quiet", by: "auto", agent: "planner", held_for: "planner", waiting: true })]);
  fireEvent.click(screen.getByRole("button", { name: "Deliver now, keep my text" }));
  await act(async () => {});
  expect(screen.getByText("no method held.send_now")).toBeInTheDocument();
});

test("a checking fix shows its end time", async () => {
  await open([row("a", { by: "auto", action: "nudge", agent: "builder-3", outcome: "checking", check_until: "14:32" })]);
  expect(screen.getByText("Checking until 14:32")).toBeInTheDocument();
});

test("the filter lists every role of the team, and the choice goes to the service", async () => {
  b.listTeams.mockResolvedValue({ teams: [{ name: "shop", kind: "assieme", agents: 3, roles: ["planner", "builder-1", "builder-3"] }], found_agents: [] });
  // builder-1 alone has a row, yet the menu still offers planner and builder-3
  b.activityList.mockImplementation(async (_t: string, _f: string, agent: string | null) =>
    ({ rows: agent === "builder-1" ? [row("b", { agent: "builder-1", title: "You answered builder-1" })] : [row("b", { agent: "builder-1", title: "You answered builder-1" }), row("p", { agent: "planner", title: "You answered planner" })] }));
  render(<Activity team="shop" pollMs={100000} />);
  await act(async () => {});
  fireEvent.click(screen.getByRole("button", { name: "Activity filter" }));
  screen.getByText("About one agent");
  expect(screen.getAllByRole("menuitemradio").map((x) => x.textContent)).toEqual(["Everyone", "You", "Assieme", "All agents", "planner", "builder-1", "builder-3"]);
  expect(screen.getByRole("menuitemradio", { name: "Everyone" })).toHaveAttribute("aria-checked", "true");
  fireEvent.click(screen.getByRole("menuitemradio", { name: "builder-1" }));
  await act(async () => {});
  expect(b.activityList).toHaveBeenLastCalledWith("shop", "all", "builder-1");
  expect(screen.queryByTestId("row-p")).toBeNull();
  expect(screen.getByTestId("row-b")).toBeInTheDocument();
});

test("the chosen agent stays when the window draws again", async () => {
  b.activityList.mockResolvedValue({ rows: [] });
  const { rerender } = render(<Activity team="shop" pollMs={100000} roles={["planner"]} />);
  await act(async () => {});
  await choose("planner");
  rerender(<Activity team="shop" pollMs={100000} roles={["planner"]} />);
  await act(async () => {});
  expect(screen.getByRole("button", { name: "Activity filter" })).toHaveTextContent("planner");
});

test("an agent that left the team, or has a name of the person's own, keeps its name, face and place in the filter", async () => {
  b.activityList.mockImplementation(async (_t: string, _f: string, agent: string | null) =>
    ({ rows: [row("a", { agent: "alice" }), row("o", { agent: "builder-9" })].filter((r) => !agent || r.agent === agent) }));
  render(<Activity team="shop" pollMs={100000} roles={["planner"]} />);
  await act(async () => {});
  for (const [id, name] of [["a", "alice"], ["o", "builder-9"]]) {
    expect(screen.getByTestId(`row-${id}`).querySelector(".activity-who code")).toHaveTextContent(name);
    expect((screen.getByTestId(`row-${id}`).querySelector(".ui-face") as HTMLElement).style.backgroundImage).toContain("url(");
  }
  await choose("alice");
  expect(b.activityList).toHaveBeenLastCalledWith("shop", "all", "alice");
  fireEvent.click(screen.getByRole("button", { name: "Activity filter" }));
  expect(screen.getAllByRole("menuitemradio").slice(4).map((x) => x.textContent)).toEqual(["planner", "alice", "builder-9"]); // also those without a row now
});

/** 14:28 on the day `plus` days from today, as the ISO time the service sends. */
const at = (plus: number, hour = 14, minute = 28) => { const d = new Date(); d.setDate(d.getDate() + plus); d.setHours(hour, minute, 0, 0); return d.toISOString(); };

test("a merge or discard says until when Undo stays, as the Mac's clock reads", async () => {
  await open([
    row("m", { kind: "merge", reason: "", files: 4, undo: { label: "Undo" }, undo_until: at(1) }),
    row("d", { kind: "discard", reason: "Its copy was removed.", undo: { label: "Undo" }, undo_until: at(0, 23, 59) }),
    row("a", { kind: "merge", reason: "Tests pass, 212 of 212.", files: 1, base: "main", actor: "planner", agent: "dev", undo: { label: "Undo" }, undo_until: at(1) }),
  ]);
  const undo = (id: string) => within(screen.getByTestId(`row-${id}`)).getByRole("button", { name: "Undo" });
  expect(undo("m")).toHaveAccessibleDescription("Until 14:28 tomorrow");
  expect(undo("a")).toHaveAccessibleDescription("Until 14:28 tomorrow, or until it is pushed");
  expect(details("m").textContent).toBe("4 files changed. Undo until 14:28 tomorrow.");
  expect(details("d").textContent).toBe("Assieme keeps its copy’s branch, so Undo brings the changes back to review. Its copy was removed. Undo until 23:59 today.");
  expect(details("a").textContent).toBe("Tests pass, 212 of 212. 1 file changed. Undo until 14:28 tomorrow, or until it is pushed.");
});

test("an answer the agent has not read keeps its Undo until the agent reads it", async () => {
  const answer = (over: Partial<ActivityRow>) => row("a", { kind: "answer", agent: "reviewer", said: "Check the retry limit too", reason: "", ...over });
  await open([answer({ undo: { label: "Undo" }, undo_until: null })]);
  expect(line("a")).toHaveTextContent("“Check the retry limit too” your answer");
  expect(screen.getByText("Not read yet")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Undo" })).toHaveAccessibleDescription("Until reviewer reads it");
  expect(details("a").textContent).toBe("Waiting until reviewer finishes its current step. Undo until reviewer reads it.");
  expect([...details("a").querySelectorAll("code")].map((c) => c.textContent)).toEqual(["reviewer", "reviewer"]);
  b.activityList.mockResolvedValue({ rows: [answer({ undo_ended: "reviewer read it at 11:41." })] });
  await choose("You");
  expect(screen.queryByText("Not read yet")).toBeNull();
  expect(details("a").textContent).toBe("Undo has ended: reviewer read it at 11:41.");
});

test("a row whose Undo has ended says why and has no button", async () => {
  await open([
    row("r", { kind: "answer", agent: "builder-1", reason: "Saved to the team brief as a decision.", undo_ended: "builder-1 read it at 11:41." }),
    row("m", { kind: "merge", reason: "4 files changed.", undo_ended: "2 later merges change the same files." }),
  ]);
  expect(screen.getByText("Undo has ended: 2 later merges change the same files.")).toBeInTheDocument(); // without a click
  expect(details("m").textContent).toBe("4 files changed.");
  expect(details("r").textContent).toBe("Saved to the team brief as a decision. Undo has ended: builder-1 read it at 11:41.");
  expect(screen.queryByRole("button", { name: "Undo" })).toBeNull();
});

test("an added agent says how long Stop stays, and the branch of a merge reads as code", async () => {
  const until = new Date(); until.setHours(23, 59, 0, 0);
  await open([row("1", { action: "add_agent", agent: "builder-1", title: "You added builder-1", reason: "You added it to this team.", undo: { label: "Stop" }, undo_until: until.toISOString() }),
    row("2", { action: "merge", agent: "builder", title: "You merged builder's work into main" }),
    row("3", { action: "answer", agent: "builder", title: "You answered builder: “Merge it into main”" })]);
  expect(line("1")).toHaveTextContent("New agent added by you");
  expect(details("1").textContent).toBe("You can stop it here until 23:59 today.");
  expect(screen.getByRole("button", { name: "Stop" })).toHaveAccessibleDescription("You can stop it here until 23:59 today");
  expect([...line("2").querySelectorAll("code")].map((c) => c.textContent)).toEqual(["builder", "main"]);
  expect([...line("3").querySelectorAll("code")].map((c) => c.textContent)).toEqual(["builder"]);
});

const MERGED = (over: Partial<ActivityRow> = {}) => row("m", { kind: "merge", action: "merge", agent: "tester", team: "shop",
  title: "You merged tester's “Flaky test cleanup” into main", reason: "Its copy was cleaned up.",
  undo_ended: "2 later merges change the same files.", remove: true, removing: null, ...over });

test("a merge whose Undo has ended asks first, then an agent removes it and the row follows", async () => {
  await open([MERGED()]);
  fireEvent.click(screen.getByRole("button", { name: "Remove it from main…" }));
  const sheet = screen.getByRole("dialog");
  expect(sheet.querySelector("h2")!.textContent).toBe("Remove “Flaky test cleanup” from main?");
  expect(sheet.textContent).toContain("Later merges changed the same files, so an agent has to take this change out and keep the later work. It works in its own copy and uses tokens from the team’s daily limit. You review and merge the result.");
  expect(b.reviewRemove).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Remove it from main…" }));
  b.reviewRemove.mockResolvedValue({ role: "builder-4" });
  b.activityList.mockResolvedValue({ rows: [MERGED({ remove: false, removing: "builder-4" })] });
  fireEvent.click(screen.getByRole("button", { name: "Start an agent to remove it" }));
  await act(async () => {});
  expect(b.reviewRemove).toHaveBeenCalledWith("m");
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.getByTestId("row-m").textContent).toContain("builder-4 is removing it in its own copy. You review the result before it reaches main.");
  expect(screen.getByTestId("row-m").textContent).not.toContain("Undo has ended");
  fireEvent.click(screen.getByRole("button", { name: "Open builder-4" }));
  expect(b.windowOpen).toHaveBeenCalledWith({ team: "shop", role: "builder-4", view: "terminals" });
});

test("a refused removal stays on the sheet with why, and the sheet names the reason Undo ended", async () => {
  b.reviewRemove.mockRejectedValue("Your project folder is on `fix-login`, which doesn't have this merge. Switch it to `main`, then try again.");
  await open([MERGED({ undo_ended: "this merge has already been pushed.", title: "You merged tester's work into main" })]);
  fireEvent.click(screen.getByRole("button", { name: "Remove it from main…" }));
  const sheet = screen.getByRole("dialog");
  expect(sheet.querySelector("h2")!.textContent).toBe("Remove tester’s work from main?");
  expect(sheet.textContent).toContain("This merge has already been pushed, so an agent has to take this change out");
  fireEvent.click(screen.getByRole("button", { name: "Start an agent to remove it" }));
  await act(async () => {});
  expect(screen.getByRole("alert").textContent).toBe("Your project folder is on fix-login, which doesn't have this merge. Switch it to main, then try again.");
  expect(screen.getByRole("button", { name: "Start an agent to remove it" })).toBeEnabled();
});

test("a team that isn’t running gets no removal to start", async () => {
  await open([MERGED({ remove: false })]);
  expect(screen.queryByRole("button", { name: /^Remove it from/ })).toBeNull();
});

test("an Undo that newer edits stop opens the sheet and doesn't say it was undone", async () => {
  b.activityUndo.mockResolvedValue({ ok: false, detail: "Not undone.", clashes: [{ file: "retry.py", lines: [[41, 48]] }] });
  b.reviewShowLine.mockResolvedValue({});
  await open([MERGED({ undo: { label: "Undo" }, undo_ended: null, remove: false })]);
  fireEvent.click(screen.getByRole("button", { name: "Undo" }));
  await act(async () => {});
  screen.getByRole("dialog", { name: "Not undone: your edits change the same lines" });
  expect(document.body.textContent).not.toContain("Undone.");
  fireEvent.click(screen.getByRole("button", { name: "Show the lines" }));
  await act(async () => {});
  expect(b.reviewShowLine).toHaveBeenCalledWith("shop", "retry.py", 41);
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("an undone merge says the work is back, and which edits were kept, as the window does", async () => {
  b.activityUndo.mockResolvedValue({ ok: true, detail: "", kept: ["retry.py"] });
  await open([MERGED({ undo: { label: "Undo" }, undo_ended: null, remove: false })]);
  fireEvent.click(screen.getByRole("button", { name: "Undo" }));
  await act(async () => {});
  expect(screen.getByTestId("row-m").textContent).toContain("Undone. tester’s work is back, ready to review. Your edits in retry.py are kept.");
});

test("what an agent with Full control did names it, and a decision opens the team brief", async () => {
  b.briefGet.mockResolvedValue({ goal: "", rules: "", decisions: [{ id: "d", q: "Which retry limit?", a: "Five: the server gives up after six.", role: "planner", by: "agent", ms: 1 }] });
  const agent = { by: "agent" as const, reason: "" };
  await open([
    row("1", { ...agent, kind: "merge", agent: "dev", title: "planner merged dev's work into main", base: "main", actor: "planner", undo_ended: "later merges change the same files.", remove: true }),
    row("2", { ...agent, kind: "merge", agent: "dev", title: "dev merged its work into trunk", base: "trunk", actor: "dev", undo_ended: "later merges change the same files.", remove: true }),
    row("3", { ...agent, kind: "push", agent: "planner", title: "planner pushed main to origin", reason: "1 commit.", base: "main", host: "GitHub" }),
    row("4", { ...agent, kind: "decision", agent: "planner", title: "planner decided without asking you", decision: "Five: the server gives up after six." }),
    row("5", { ...agent, kind: "merge", action: "not_merged", agent: "dev", title: "planner did not merge dev's work into main", reason: "Its tests fail." }),
  ]);
  expect(["1", "2", "3", "4", "5"].map((id) => line(id).textContent)).toEqual(["Its work merged into main by planner", "Its work merged into trunk by dev",
    "main pushed to GitHub", "Five: the server gives up after six. decided without asking you", "planner did not merge dev's work into main"]);
  const names = (id: string) => [...screen.getByTestId(`row-${id}`).querySelectorAll(".activity-who code, .line code")].map((c) => c.textContent);
  expect(["1", "2", "3", "4", "5"].map(names)).toEqual([["dev", "main", "planner"], ["dev", "trunk", "dev"], ["planner", "main"], ["planner"], ["dev", "planner", "dev", "main"]]);
  expect(details("3").textContent).toBe("1 commit. A push can’t be undone from Assieme. Undo has ended for the merges in it.");
  expect(details("4").textContent).toBe("It has Full control. The reason is in its report.");
  expect(details("5").textContent).toBe("Its tests fail.");
  fireEvent.click(screen.getByRole("button", { name: "Remove it from trunk…" }));
  expect(screen.getByRole("dialog")).toHaveTextContent("Remove dev’s work from trunk?");
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  fireEvent.click(screen.getByRole("button", { name: "Read why" }));
  await act(async () => {});
  expect(b.briefGet).toHaveBeenCalledWith("shop");
  screen.getByText("Which retry limit?");
});

/** A row in words, as text. */
const words = (over: Partial<ActivityRow>) => {
  const { who, what, how, always, details: more } = wordsOf(row("w", { reason: "", ...over }));
  const text = (node: React.ReactNode) => { const { container, unmount } = render(<>{node}</>); const t = container.textContent!; unmount(); return t; };
  return [who?.name, text(what), text(how), text(always?.text), text(more)];
};

test("each kind of row in words", () => {
  const auto = { by: "auto", agent: "builder-3" }, m = { minutes: null, what: "", tokens: null };
  const finding = { title: "Retries never stop during a long outage", priority: "medium" as const, file: "payments/retry.py", line: 41 };
  for (const [result, how] of [["confirmed", "finding confirmed"], ["not_reproduced", "finding not reproduced"], ["fixed", "fix confirmed"], ["not_fixed", "fix did not work"]] as const)
    expect(words({ kind: "finding", by: "agent", agent: "reviewer", finding: { ...finding, result } })).toEqual(["reviewer", finding.title, how, "", "Medium, payments/retry.py, line 41"]);
  expect(words({ ...auto, action: "nudge", title: "Told builder-3 to stop and rerun", measured: { ...m, minutes: 10, what: "No saved edit or passing test" } }))
    .toEqual(["builder-3", "No progress for 10 min", "Assieme told it to stop and rerun", "", "No saved edit or passing test."]);
  expect(words({ ...auto, action: "compact", measured: { ...m, memory_pct: 88 }, reason: "Its memory is almost full." })).toEqual(["builder-3", "Memory 88% full", "Assieme freed it", "", "Its memory is almost full."]);
  expect(words({ kind: "finished", by: "agent", agent: "tester", task: "Tests for retry" })).toEqual(["tester", "Tests for retry", "finished", "", ""]);
  expect(words({ kind: "merge", agent: "builder-1", task: "Retry limit", base: "main", files: 4, reason: "Its copy was cleaned up." }))
    .toEqual(["builder-1", "Retry limit", "merged into main by you", "", "Its copy was cleaned up. 4 files changed."]);
  expect(words({ kind: "discard", agent: "builder-2", file: "checkout.ts", files: 1 })).toEqual(["builder-2", "checkout.ts", "changes discarded by you", "", ""]);
  expect(words({ kind: "discard", agent: "builder-2", files: 3 })[1]).toBe("3 files");
  const held = { by: "auto", action: "quiet", agent: "reviewer to planner", from: "reviewer", held_for: "planner" };
  expect(words({ ...held, waiting: true, held_until: "13:58" })).toEqual(["reviewer", "Message to planner", "no new work in it, so Assieme is holding it", "", ""]);
  expect(words({ ...held, waiting: false, held_until: "13:58" })[2]).toBe("no new work in it, so Assieme held it until 13:58");
});

// The service writes the row when it starts holding messages between two agents, not for one message.
const HELD = { by: "auto", action: "quiet", agent: "reviewer to planner", from: "reviewer", held_for: "planner", outcome: "fixed" as const,
  title: "Held reviewer's routine notes until planner was free", reason: "38% of today's tokens went on these wake-ups." };

test("a held row that holds no message doesn't say that it does", async () => {
  expect(words({ ...HELD, waiting: false, held_until: null })).toEqual(["reviewer", HELD.title, "", "", HELD.reason]);
  await open([row("none", { ...HELD, waiting: false, held_until: null }), row("now", { ...HELD, waiting: true }), row("sent", { ...HELD, waiting: false, held_until: "13:58" })]);
  for (const id of ["none", "now"]) expect(screen.getByTestId(`row-${id}`)).not.toHaveTextContent("Fixed");
  expect(screen.getByTestId("row-sent")).toHaveTextContent("Fixed"); // alone: a row that held no message is no help that worked
});

test("a merge without tests says so once", () => {
  const none = "No tests ran: this project has no test command.";
  const merge = { kind: "merge" as const, agent: "dev", base: "main", files: 2, no_tests: none };
  expect(words({ ...merge, reason: none, actor: "planner" }).slice(3)).toEqual([none, "2 files changed."]);
  expect(words({ ...merge, reason: "Its copy was cleaned up.", undo_ended: "24 hours have passed." }).slice(3))
    .toEqual(["Undo has ended: 24 hours have passed.", "Its copy was cleaned up. 2 files changed. " + none]);
});

test("a row without the new facts shows its title, without the name beside it", () => {
  expect(words({ kind: "finished", by: "agent", agent: "tester", title: "tester finished “Tests for retry”" })).toEqual(["tester", "Finished “Tests for retry”", "", "", ""]);
  expect(words({ agent: "dev", title: "You gave dev a hint", reason: "“Use the cache”" })).toEqual(["dev", "You gave dev a hint", "", "", "“Use the cache”"]);
  // what is changed here is no agent
  for (const over of [{ action: "fix_mode", agent: "nudge" }, { action: "budget_set", agent: "shop", team: "shop" }, { action: "schedule_set", agent: "Nightly", team: "shop" }])
    expect(words({ ...over, title: "You changed the setting" }).slice(0, 2)).toEqual(["You", "Changed the setting"]);
  expect(words({ by: "auto", title: "Started 2 agents" }).slice(0, 2)).toEqual(["Assieme", "Started 2 agents"]);
});

test("a failed row says what went wrong without a click", () => {
  expect(words({ kind: "answer", agent: "dev", ok: false, said: "Yes", reason: "It didn't work: Its question changed." })).toEqual(["dev", "“Yes”", "your answer", "It didn't work: Its question changed.", ""]);
});

test("a row opens from its words or from the rest of it, and one without details has no arrow", async () => {
  await open([row("1"), row("2", { reason: "" })]);
  const first = screen.getByTestId("row-1"), button = first.querySelector("button.activity-words")!;
  fireEvent.click(first.querySelector(".activity-at")!);
  expect(button).toHaveAttribute("aria-expanded", "true");
  fireEvent.click(button);
  expect(button).toHaveAttribute("aria-expanded", "false");
  expect(screen.getByTestId("row-2").querySelector("button, .chevron")).toBeNull();
});

const help = (id: string, over: Partial<ActivityRow> = {}) => row(id, { by: "auto", action: "nudge", agent: "builder-3", outcome: "fixed", measured: { minutes: 10, what: "", tokens: 85_000 }, ...over });

test("help that worked is one line per day from two on, and Show opens it", async () => {
  await open([help("1"), row("y"), help("2"), help("c", { outcome: "checking", check_until: "14:32" }), help("w", { action: "quiet", from: "a", held_for: "b", waiting: true })]);
  const fold = screen.getByTestId(`helped-${today}`);
  expect(fold).toHaveTextContent("Helped 2 more times");
  expect(fold).not.toHaveTextContent("token");
  expect(screen.queryByTestId("row-1")).toBeNull();
  for (const id of ["y", "c", "w"]) screen.getByTestId(`row-${id}`); // still being checked, or still waiting
  const show = within(fold).getByRole("button", { name: "Show" });
  expect(show).toHaveAttribute("aria-expanded", "false");
  fireEvent.click(show);
  expect([...document.querySelectorAll(".activity-row")].slice(-3).map((r) => r.getAttribute("data-testid"))).toEqual([`helped-${today}`, "row-1", "row-2"]);
  fireEvent.click(within(fold).getByRole("button", { name: "Hide" }));
  expect(screen.queryByTestId("row-2")).toBeNull();
});

test("one fix keeps its row, and without other help the line leaves out more", async () => {
  await open([help("1"), help("2", { day: "2026-01-02" }), help("3", { day: "2026-01-02", measured: null }), help("4", { day: "2026-01-02", measured: null })]);
  expect(within(screen.getByTestId("row-1")).getByText("Fixed")).toBeInTheDocument();
  expect(screen.getByTestId("helped-2026-01-02")).toHaveTextContent("Helped 3 times");
});

test("the tokens of a fix are what the agent used before it, never a saving", () => {
  const measured = { minutes: 10, what: "the same test failed 4 times", tokens: 85_000 };
  for (const action of ["nudge", "compact", "tell"]) expect(words({ by: "auto", action, agent: "dev", measured })[4]).toBe("The same test failed 4 times. 85K tokens used on it.");
});
