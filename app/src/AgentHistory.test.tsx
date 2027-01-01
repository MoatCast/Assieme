import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import type { ActivityRow, AgentDetail, Pane } from "./bridge";
import { dayKey } from "./format";
import { b } from "./test/bridgeMock";
import { fixRow, pane, Q } from "./test/fixtures/window";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import AgentHistory, { historySteps } from "./AgentHistory";

const NOW = new Date(`${dayKey()}T14:31:00`).getTime();
const today = (time: string) => new Date(`${dayKey()}T${time}`).getTime();
const since = (time: string) => (NOW - today(time)) / 1000;
const steps = (recent: AgentDetail["recent"], fixes: ActivityRow[] = [], p: Pane = pane("builder-3")) => historySteps({ recent, fixes, pane: p, now: NOW });
const fix = (over: Partial<ActivityRow>, outcome: ActivityRow["outcome"] = null) => fixRow("builder-3", outcome, "13:41", over);
const held = (over: Partial<ActivityRow>) => fix({ action: "quiet", agent: "reviewer", from: "reviewer", measured: null,
  title: "Held reviewer's routine notes until builder-3 was free", reason: "reviewer -> builder-3", ...over });
const show = (fixes: ActivityRow[], onChanged = vi.fn()) => {
  render(<AgentHistory team="shop" pane={pane("builder-3")} recent={[]} fixes={fixes} onChanged={onChanged} />);
  return onChanged;
};

beforeEach(() => { b.heldSendNow.mockReset(); b.activityUndo.mockReset(); });

test("the agent's steps, Assieme's and the question that waits are one list, newest first", () => {
  const asks = pane("builder-3", { state: "asking", fix: Q("Flag or main?"), since_s: since("14:19") });
  const list = steps([{ at: "14:11", text: "Committed" }], [fix({}, "fixed")], asks);
  expect(list.map((s) => s.mark)).toEqual(["you", "agent", "assieme"]);
  expect([list[0].text, list[0].time]).toEqual(["Asked you: Flag or main?", "14:19"]);
  expect(steps([], [], { ...asks, state: "working" })).toEqual([]);
});

test("a step of yesterday stands after a fix of this morning; without `ms` it counts as today", () => {
  const morning = [fixRow("builder-3", "fixed", "09:00")];
  const marks = (ms?: number) => steps([{ at: "23:50", text: "Committed", ms }], morning).map((s) => s.mark);
  expect(marks(today("23:50") - 24 * 3600_000)).toEqual(["assieme", "agent"]);
  expect(marks()).toEqual(["agent", "assieme"]);
});

test("in one minute the question leads, then Assieme, then the agent", () => {
  const list = steps([{ at: "13:41", text: "Committed", ms: today("13:41") + 50_000 }], [fix({}, "fixed")],
    pane("builder-3", { state: "asking", fix: Q("Flag or main?"), since_s: since("13:41") }));
  expect(list.map((s) => s.mark)).toEqual(["you", "assieme", "agent"]);
});

test.each([
  ["Ran git 4 times", "Ran `git` 4 times"], ["Ran pytest, failed", "Ran `pytest`, failed"], ["Edited test_retry.py", "Edited `test_retry.py`"],
  ["Took a note from planner", "Took a note from `planner`"], ["Ran the tests: 708 passed", "Ran the tests: 708 passed"], ["Committed", "Committed"],
])("%s is set as %s", (text, set) => {
  expect(steps([{ at: "14:11", text }])[0].text).toBe(set);
});

test.each<[string, ActivityRow, string, string]>([
  ["a nudge", fix({}, "checking"), "No progress for 9 min, so Assieme asked it to try another way", "checking"],
  ["a nudge without minutes", fix({ measured: null }, "still_stuck"), "No progress, so Assieme asked it to try another way", "stuck"],
  ["a hint", fix({ measured: null }), "Assieme gave it a hint before its next step", "none"],
  ["a memory that keeps filling up", fix({ measured: { minutes: 9, what: "", tokens: null, filling: 14 } }, "fixed"),
    "Memory kept filling up, so Assieme asked it to read less at a time", "fixed"],
  ["a full memory", fix({ action: "compact", measured: { minutes: 1, what: "", tokens: null, memory_pct: 88 } }, "fixed"), "Memory was 88% full, so Assieme freed it", "none"],
  ["a full memory, not freed yet", fix({ action: "compact", measured: null }, "checking"), "Memory was full, so Assieme freed it", "checking"],
  ["a message that was held", held({ held_until: "13:58" }), "`reviewer`’s message had no new work, so Assieme held it until 13:58", "none"],
  ["a message still held", held({ from: undefined, held_until: null }), "`reviewer`’s message had no new work, so Assieme is holding it", "none"],
  ["a hold with no message waiting", held({ held_until: null, waiting: false }), "Held reviewer's routine notes until builder-3 was free", "none"],
  ["a warning", fix({ action: "tell", reason: "Two agents ran the full tests" }, "stopped"), "Two agents ran the full tests", "stopped"],
  ["a warning without a reason", fix({ action: "tell", title: "Asked builder-3 to wait" }), "Asked `builder-3` to wait", "none"],
  ["another action", fix({ action: "split", title: "Asked planner to split builder-3's task" }), "Asked planner to split `builder-3`'s task", "none"],
  ["the person's own", fix({ by: "you", title: "You gave builder-3 a hint" }, "fixed"), "You gave `builder-3` a hint", "fixed"],
  ["a fix that did not arrive", fix({ action: "compact", ok: false, title: "Freed up memory for builder-3", reason: "It didn't work: no answer" }),
    "Freed up memory for `builder-3`. It didn't work: no answer", "none"],
])("%s", (_, row, text, state) => {
  const [step] = steps([], [row]);
  expect([step.text, step.state]).toEqual([text, state]);
});

test("a step that gave out tasks names each agent and its task", () => {
  render(<AgentHistory team="shop" pane={pane("planner")} fixes={[]} onChanged={vi.fn()}
    recent={[{ at: "14:11", ms: NOW, text: "Gave out 2 tasks", parts: [{ role: "builder-1", text: "Backoff code" }, { role: "reviewer", text: "<b>Check</b> it" }] }]} />);
  const step = screen.getByRole("listitem");
  expect([...step.querySelectorAll(".step-part")].map((p) => p.textContent)).toEqual(["builder-1 Backoff code", "reviewer <b>Check</b> it"]);
  expect(within(step).getByText("builder-1").tagName).toBe("CODE");
});

test("each state has its word, and a mark unless it was stopped", () => {
  show((["checking", "fixed", "still_stuck", "stopped"] as const).map((o, i) => fixRow("builder-3", o, `13:0${i}`)));
  for (const [word, marked] of [["Checking", true], ["Fixed", true], ["Still stuck", true], ["Stopped", false]] as const)
    expect(!!screen.getByText(word).querySelector(".ui-mark")).toBe(marked);
});

test("a list without steps says so, and one that loads says that", () => {
  const { rerender } = render(<AgentHistory team="shop" pane={pane("builder-3")} fixes={[]} onChanged={vi.fn()} />);
  expect(screen.getByText("Loading…")).toBeInTheDocument();
  rerender(<AgentHistory team="shop" pane={pane("builder-3")} fixes={[]} recent={[]} onChanged={vi.fn()} />);
  expect(screen.getByText("No actions yet.")).toBeInTheDocument();
  rerender(<AgentHistory team="shop" pane={pane("builder-3")} fixes={[fix({}, "fixed")]} onChanged={vi.fn()} />);
  expect(screen.queryByText("Loading…")).toBeNull();
});

test("Send now sends the message that waits, under its step", async () => {
  b.heldSendNow.mockResolvedValue({ sent: 1 });
  const changed = show([held({ held_until: null, waiting: true })]);
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Send now" })); });
  expect(b.heldSendNow).toHaveBeenCalledWith("shop", "builder-3");
  expect(screen.getByRole("status").textContent).toBe("1 message sent");
  expect(changed).toHaveBeenCalled();
});

test("Stop ends Assieme's fix; why it could not is said under the step, whose sentence stays", async () => {
  b.activityUndo.mockResolvedValue({ ok: false, detail: "`builder-3` has stopped." });
  const changed = show([held({ id: "h1", held_until: "13:58", undo: { label: "Stop" } })]);
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Stop" })); });
  expect(b.activityUndo).toHaveBeenCalledWith("h1");
  expect(screen.getByRole("status").textContent).toBe("builder-3 has stopped.");
  expect(screen.getByText(/message had no new work/)).toBeInTheDocument();
  expect(changed).toHaveBeenCalled();
});
