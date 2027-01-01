import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import type { CutOffAgent, CutOffTeam, Pane } from "./bridge";
import { Q, fixRow, pane } from "./test/fixtures/window";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import { LATE_MS, unsent } from "./FixButtons";
import { GroupCard, NeedsCard, ReturnCard, returnReason } from "./NeedsCards";

const HELD = "Held: goes in once the prompt is empty.";
const stuck = (role: string) => pane(role, { state: "stuck", cause: "can’t build: no network", fix: { id: `f-${role}`, text: "Refused",
  buttons: [{ id: `try-${role}`, label: "Ask it to try another way", kind: "action" }, { id: "r", label: "Reply", kind: "reply" }] } });

beforeEach(() => { vi.resetAllMocks(); unsent.clear(); });

test("one answer to a group: one held agent is enough to say it is held", async () => {
  b.paneAct.mockResolvedValueOnce({ ok: true, detail: "" }).mockResolvedValueOnce({ ok: true, detail: HELD, waiting: true });
  render(<GroupCard team="shop" group={[stuck("codex-1"), stuck("codex-2")]} onChanged={vi.fn()} />);
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: /Ask it to try another way/ })); });
  expect(screen.getByRole("status").textContent).toBe(HELD);
  expect(screen.queryByText(/Sent “/)).toBeNull();
  expect(screen.queryByRole("button", { name: /Ask it to try another way/ })).toBeNull(); // pressed once
});

test("one reply to a group: one held agent is enough to say it is held", async () => {
  b.agentHint.mockResolvedValueOnce({ ok: true, detail: "", at: "14:40" }).mockResolvedValueOnce({ ok: true, detail: HELD, at: "14:40", waiting: true });
  render(<GroupCard team="shop" group={[stuck("codex-1"), stuck("codex-2")]} onChanged={vi.fn()} />);
  fireEvent.click(screen.getByRole("button", { name: "Write one reply to both" }));
  fireEvent.change(screen.getByRole("textbox"), { target: { value: "Go on" } });
  await act(async () => { fireEvent.keyDown(screen.getByRole("textbox"), { key: "Enter" }); });
  expect(screen.getByRole("status").textContent).toBe(HELD);
  expect(screen.queryByText(/Sent your reply/)).toBeNull();
});

test("an unsent reply to a group is there again after another agent was open, for that team and those agents only", async () => {
  b.agentHint.mockResolvedValue({ ok: true, detail: "", at: "14:40" });
  const card = (roles: string[], team = "shop") => <GroupCard team={team} group={roles.map(stuck)} onChanged={vi.fn()} />;
  const visit = (roles: string[], team?: string) => { cleanup(); return render(card(roles, team)); };
  const field = () => screen.queryByRole("textbox");
  const { rerender } = visit(["codex-1", "codex-2", "codex-4"]);
  rerender(card(["codex-1", "codex-2"])); // the words belong to the agents there when the reply is written
  fireEvent.click(screen.getByRole("button", { name: "Write one reply to both" }));
  fireEvent.change(field()!, { target: { value: "Use the mirror" } });
  rerender(card(["codex-1", "codex-2", "codex-3"]));
  expect(field()).toHaveValue("Use the mirror"); // another agent joining never empties the field
  visit(["codex-1", "codex-2"], "website");
  expect(field()).toBeNull();
  visit(["codex-1", "codex-3"]);
  expect(field()).toBeNull();
  visit(["codex-2", "codex-1"]); // the same agents, opened from the other one
  expect(field()).toHaveValue("Use the mirror");
  expect(field()).not.toHaveFocus(); // a Return meant for the list would send it
  await act(async () => { fireEvent.keyDown(field()!, { key: "Enter" }); });
  expect(b.agentHint.mock.calls).toEqual([["shop", "codex-2", "Use the mirror"], ["shop", "codex-1", "Use the mirror"]]);
  visit(["codex-1", "codex-2"]);
  expect(field()).toBeNull();
});

type Props = Parameters<typeof NeedsCard>[0];
const props = (over: Partial<Props> & { pane: Pane }): Props => ({ team: "shop", panes: over.panes ?? [over.pane], fixes: [], place: "agent",
  onTerminal: vi.fn(), onChanged: vi.fn(), onSent: vi.fn(), onHinted: vi.fn(), onNote: vi.fn(), ...over });
const card = (over: Partial<Props> & { pane: Pane }) => {
  const r = render(<NeedsCard {...props(over)} />);
  return { ...r, rerender: (next: Partial<Props> & { pane: Pane }) => r.rerender(<NeedsCard {...props(next)} />) };
};
const label = () => screen.getByTestId("card").querySelector(".ui-card-label .label")!.textContent;
const buttons = () => within(screen.getByTestId("card")).queryAllByRole("button").map((x) => x.textContent || x.getAttribute("aria-label"));
const digit = (key: string) => act(async () => { fireEvent.keyDown(window, { key }); });
const asking = ({ role = "planner", ...over }: Partial<Pane>) => pane(role, { state: "asking", fix: Q("Flag or main?"), key: `k-${role}`, ...over });
const atLimit = (role: string, budget: string) => pane(role, { state: "idle", key: `k-${role}`, fix: { id: `budget:${budget}`, budget, limit: 3_000_000, ask: "assieme",
  text: `\`${role}\` reached its 3M limit for today.`, detail: "Today: 3.1M", buttons: [{ id: "allow", label: "Allow 1M more", kind: "budget" },
    { id: "keep", label: budget === "*" ? "Keep paused" : "Keep it paused until midnight", kind: "keep", recommended: true }] } });

test.each([
  ["team", "planner asks, holding up “Add retry metrics to the dashboard”", "planner asks"],
  ["agent", "Holding up “Add retry metrics to the dashboard”", "Asking you"],
  ["window", "Asking you for 12 min, holding up “Add retry metrics to the dashboard”", "Asking you for 12 min"],
] as const)("the label names the card that waits (%s); how long it waits is on its hover text, or in an own window in words", (place, held, alone) => {
  vi.useFakeTimers({ now: new Date(2026, 11, 23, 14, 31), toFake: ["Date"] });
  try {
    const p = asking({ since_s: 720, holds: "Add retry metrics to the dashboard" });
    const { rerender } = card({ pane: p, place, doing: "Its own task" });
    const since = () => {
      const el = screen.getByTestId("card").querySelector<HTMLElement>(".ui-card-label .label")!;
      act(() => el.focus());
      const tip = screen.queryByRole("tooltip")?.textContent ?? null;
      act(() => el.blur());
      return tip;
    };
    expect(label()).toBe(held);
    expect(since()).toBe(place === "window" ? null : "Waiting for you since 14:19");
    rerender({ pane: asking({ since_s: 720 }), place });
    expect(label()).toBe(alone);
    rerender({ pane: asking({ since_s: null }), place, doing: "Split the retry work" });
    expect(label()).toBe({ team: "planner asks, holding", agent: "Holding", window: "Asking you, holding" }[place] + " up “Split the retry work”");
    expect(since()).toBeNull();
  } finally { vi.useRealTimers(); }
});

test("an agent that needs no card has none", () => {
  const { container } = card({ pane: pane("builder-1") });
  expect(container).toBeEmptyDOMElement();
});

test("a limit is yellow and offers more first", () => {
  card({ pane: atLimit("builder-1", "builder-1") });
  expect(screen.getByTestId("card")).toHaveClass("note");
  expect(label()).toBe("Paused at its daily limit");
  expect(screen.getByTestId("card").querySelector(".ui-card-question")!.textContent).toBe("builder-1 reached its 3M limit for today.");
  expect(screen.queryByText(/3\.1M/)).toBeNull();
  expect(buttons()).toEqual(["Allow 1M more", "Keep it paused until midnight"]);
});

test("the whole team at its limit is one card", async () => {
  const p = atLimit("planner", "*");
  card({ pane: p, panes: [p, ...["a", "b", "c", "d", "e"].map((r) => atLimit(r, "*")), pane("gone", { live: false, state: "exited" })], place: "team" });
  expect(label()).toBe("Team paused at its daily limit");
  expect(screen.getByText("All 6 agents are paused until midnight")).toBeInTheDocument();
  expect(buttons()).toEqual(["Allow 1M more", "Keep paused"]);
  await digit("1");
  expect(b.paneAct).not.toHaveBeenCalled();
});

test("only the agents that are paused are counted, and two are both", () => {
  const p = atLimit("planner", "*");
  const said = () => screen.getByTestId("card").querySelector(".ui-card-question")!.textContent;
  const { rerender } = card({ pane: p, panes: [p, atLimit("a", "*"), asking({ role: "b" })] });
  expect(said()).toBe("2 agents are paused until midnight");
  rerender({ pane: p, panes: [p, atLimit("a", "*")] });
  expect(said()).toBe("Both agents are paused until midnight");
  rerender({ pane: p, panes: [p, pane("a")] });
  expect(said()).toBe("planner is paused until midnight");
});

test.each(["*", "planner"])("a pause that outlived its limit (%s) says why it still asks, not that it lasts until midnight", (scope) => {
  const p = atLimit("planner", scope);
  card({ pane: { ...p, fix: { ...p.fix!, limit: undefined, text: "Carry on?", detail: "It was paused at its limit, which no longer applies. Messages to it wait until you decide." } } });
  expect(screen.getByTestId("card").querySelector(".ui-card-question")!.textContent).toBe("Carry on?");
  expect(screen.getByText(/which no longer applies/)).toBeInTheDocument();
  expect(screen.queryByText(/until midnight$/, { selector: ".ui-card-question" })).toBeNull();
});

test("Next stands on every card that asks", () => {
  const end = <button type="button">Next: tester ›</button>;
  const { rerender } = card({ pane: asking({}), end });
  const next = () => expect(screen.getByRole("button", { name: "Next: tester ›" })).toBeInTheDocument();
  next();
  for (const p of [atLimit("planner", "planner"), atLimit("planner", "*")]) { rerender({ pane: p, end }); next(); }
  rerender({ pane: stuck("a"), panes: [stuck("a"), stuck("b")], end });
  next();
});

test("a group takes no digit where another question owns them, and is new for another cause", async () => {
  b.paneAct.mockResolvedValue({ ok: true, detail: "" });
  const two = (cause: string) => { const g = ["a", "b"].map((r) => ({ ...stuck(r), cause })); return { pane: g[0], panes: g }; };
  const { rerender } = card({ ...two("no network"), keys: false });
  await digit("1");
  expect(b.paneAct).not.toHaveBeenCalled();
  rerender(two("no network"));
  await digit("1");
  expect(b.paneAct).toHaveBeenCalledTimes(2);
  expect(screen.getByText(/^Sent “/)).toBeInTheDocument();
  rerender(two("no disk space"));
  expect(screen.queryByText(/^Sent “/)).toBeNull();
});

test("a card that takes another one's place answers after a moment, also one for a group", async () => {
  vi.useFakeTimers();
  try {
    b.paneAct.mockResolvedValue({ ok: true, detail: "" });
    const group = ["a", "b"].map(stuck);
    const { rerender } = card({ pane: asking({ role: "a" }) });
    rerender({ pane: group[0], panes: group });
    await digit("1");
    rerender({ pane: asking({ role: "tester", fix: { ...Q("Rerun?")!, id: "other" } }) });
    await digit("1");
    expect(b.paneAct).not.toHaveBeenCalled();
    await act(async () => { vi.advanceTimersByTime(LATE_MS + 10); });
    await digit("1");
    expect(b.paneAct.mock.calls.map((c) => c[0].fix)).toEqual(["other"]);
  } finally {
    vi.useRealTimers();
  }
});

test("a stuck agent's minutes go up without a pause, and the press sends the fix of that minute; its next problem pauses", async () => {
  b.paneAct.mockResolvedValue({ ok: false, detail: "" });
  const silent = (min: number, key = "stuck|1", late = true) => pane("dev", { state: "stuck", cause: null, key, fix: { id: `f-${key}-${min}-${late}`, text: `dev is stuck: silent ${min} min`, ask: "assieme",
    buttons: [{ id: "r", label: "Reply", kind: "reply" }, ...(late ? [{ id: "try", label: "Ask it to try another way", kind: "action" as const }] : [])] } });
  const go = () => screen.getByRole("button", { name: "Ask it to try another way" });
  const { rerender } = card({ pane: silent(12) });
  rerender({ pane: silent(13) });
  expect(go()).toBeEnabled();
  await act(async () => { fireEvent.click(go()); });
  expect(b.paneAct.mock.calls).toEqual([[{ team: "shop", role: "dev", fix: "f-stuck|1-13-true", button: "try" }]]);
  rerender({ pane: silent(1, "stuck|2") });
  expect(go()).toBeDisabled();
  // its button comes after the card: a pause then, and none (nor another order) at the next minute
  vi.useFakeTimers();
  try {
    cleanup();
    const later = card({ pane: silent(12, "stuck|1", false) });
    later.rerender({ pane: silent(12) });
    expect(go()).toBeDisabled();
    await act(async () => { vi.advanceTimersByTime(LATE_MS + 10); });
    later.rerender({ pane: silent(13) });
    expect(go()).toBeEnabled();
    expect(buttons()).toEqual(["Write a reply", "Ask it to try another way", "Not a problem"]);
  } finally {
    vi.useRealTimers();
  }
});

test("what was said on an agent's question stays off its limit card, and off its namesake in another team", async () => {
  b.paneAct.mockResolvedValue({ ok: false, detail: "planner has moved on." });
  const { rerender } = card({ pane: asking({}) });
  await digit("1");
  expect(screen.getByRole("alert")).toBeInTheDocument();
  rerender({ pane: atLimit("planner", "planner") });
  expect(screen.queryByRole("alert")).toBeNull();
  rerender({ pane: asking({}) });
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Behind a flag" })); });
  rerender({ pane: asking({}), team: "other" });
  expect(screen.queryByRole("alert")).toBeNull();
  const helped = { pane: { ...stuck("a"), cause: null }, fixes: [{ ...fixRow("a", "checking", "14:22"), sent: "Try another way" }] };
  rerender(helped);
  fireEvent.click(screen.getByRole("button", { name: /Show the message/ }));
  rerender({ ...helped, team: "other" });
  expect(screen.getByRole("button", { name: /Show the message/ })).toBeInTheDocument();
});

test("a permission request recommends no answer, and a pause that needs you isn't covered by Assieme's card", () => {
  const { rerender } = card({ pane: asking({ fix: { ...Q("Run it?")!, ask: "permission", buttons: [{ id: "y", label: "Allow once", kind: "menu", recommended: true }] } }) });
  expect(screen.queryByText(/Recommended by the agent/)).toBeNull();
  rerender({ pane: { ...stuck("a"), fix: { ...stuck("a").fix!, pause: { at: "14:32", of: "f1" } } }, fixes: [fixRow("a", "checking", "14:22")] });
  expect(screen.getByTestId("card")).toHaveClass("needs");
  expect(label()).toContain("Paused by Assieme at 14:32");
});

test("a question can be dismissed, a permission request can't; Not a problem is on a stuck agent's card", async () => {
  b.needsDismiss.mockResolvedValue({ ok: true, detail: "" });
  const { rerender } = card({ pane: asking({}) });
  expect(buttons()).toEqual(["Behind a flag", "To main", "Write a reply", "Dismiss"]);
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Dismiss" })); });
  expect(b.needsDismiss).toHaveBeenCalledWith("shop", "planner", "k-planner", true);
  expect(b.paneAct).not.toHaveBeenCalled();
  rerender({ pane: asking({ fix: { ...Q("Run it?")!, ask: "permission" } }) });
  expect(screen.queryByRole("button", { name: "Dismiss" })).toBeNull();
  rerender({ pane: asking({ asks_permission: true }) }); // new hooks to review, or a menu that Assieme can't place
  expect(screen.queryByRole("button", { name: "Dismiss" })).toBeNull();
  rerender({ pane: { ...stuck("builder-2"), cause: null, key: "k" } });
  expect(buttons()).toEqual(["Ask it to try another way", "Write a reply", "Not a problem"]);
});

test("a pause asks for a hint first, then offers to resume without one", () => {
  card({ pane: pane("builder-3", { state: "idle", fix: { id: "p", text: "Still no progress.", ask: "assieme", pause: { at: "14:32", of: "f1" },
    buttons: [{ id: "hint", label: "Give it a hint", kind: "reply" }, { id: "resume", label: "Resume without a hint", kind: "action" }] } }) });
  expect(buttons()).toEqual(["Give it a hint", "Resume without a hint"]);
  expect(screen.getByRole("button", { name: "Give it a hint" }).className).toContain("ui-key-primary");
  expect(screen.getByRole("button", { name: "Resume without a hint" }).className).not.toContain("primary");
});

test("one agent's answer, note and open hint stay off the next agent's card", async () => {
  b.paneAct.mockResolvedValue({ ok: false, detail: "planner has moved on." });
  const { rerender } = card({ pane: asking({ fix: { ...Q("Flag or main?")!, id: "same" } }), place: "team" });
  await digit("1");
  expect(screen.getByRole("alert").textContent).toBe("planner has moved on.");
  b.paneAct.mockResolvedValue({ ok: true, detail: "" });
  rerender({ pane: asking({ role: "tester", fix: { ...Q("Rerun?")!, id: "same" } }), place: "team" });
  expect(screen.queryByRole("alert")).toBeNull();
  await digit("2");
  expect(b.paneAct).toHaveBeenLastCalledWith({ team: "shop", role: "tester", fix: "same", button: "b2" });
});

test("keys={false}: no digit answers, a click does", async () => {
  card({ pane: asking({}), keys: false });
  await digit("1");
  expect(b.paneAct).not.toHaveBeenCalled();
  b.paneAct.mockResolvedValue({ ok: true, detail: "" });
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Behind a flag" })); });
  expect(b.paneAct).toHaveBeenCalledTimes(1);
});

test("Assieme's card comes before the agent's own fix while it checks", () => {
  card({ pane: { ...stuck("builder-3"), cause: null }, fixes: [fixRow("builder-3", "checking", "14:22")] });
  expect(screen.getByTestId("card")).toHaveClass("assieme");
  expect(label()).toBe("Assieme is helping it. Started on its own at 14:22");
});

test("an agent Assieme is checking on keeps its own question, apart from a group", () => {
  const [a, b2] = ["a", "b"].map((role) => asking({ role, cause: "can’t build: no network" }));
  const { rerender } = card({ pane: a, panes: [a, b2] });
  expect(label()).toMatch(/^2 agents stopped/);
  rerender({ pane: a, panes: [a, b2], fixes: [fixRow("a", "checking", "14:22")] });
  expect(label()).toMatch(/^Asking you/);
});

test("a sandbox request of four agents: two equal keys without numbers, and Don’t allow answers for all four", async () => {
  b.paneAct.mockResolvedValue({ ok: true, detail: "" });
  const roles = ["codex-1", "codex-2", "codex-3", "codex-5"];
  const group = roles.map((r) => pane(r, { agent: "codex", state: "stuck", key: `k-${r}`, cause: "can’t build: the sandbox blocks Zig’s cache", fix: { id: `f-${r}`, text: "Sandbox", ask: "sandbox",
    buttons: [{ id: "allow", label: "Let all four build outside the sandbox for this task", kind: "answer", recommended: true }, { id: "deny", label: "Don’t allow", kind: "deny" }, { id: "r", label: "Reply", kind: "reply" }] } }));
  card({ pane: group[0], panes: group });
  expect(buttons()).toEqual(["Let all four build outside the sandbox for this task", "Don’t allow", "Write one reply to all four"]);
  const [allow, deny] = within(screen.getByTestId("card")).getAllByRole("button");
  expect(allow.className).toBe(deny.className);
  expect(allow.className).not.toContain("primary");
  await digit("1");
  await digit("2");
  expect(b.paneAct).not.toHaveBeenCalled();
  await act(async () => { fireEvent.click(deny); });
  expect(b.paneAct.mock.calls.map((c) => c[0])).toEqual(roles.map((r) => ({ team: "shop", role: r, fix: `f-${r}`, button: "deny" })));
});

const PROBLEM: Record<string, NonNullable<CutOffAgent["problem"]>> = {
  conversation: { text: "reviewer’s conversation was not found.", fresh: true, why: "conversation" },
  branch: { text: "builder-1’s copy is on the branch fix-login.", fresh: false, why: "branch", switch: { now: "fix-login", own: "assieme/checkout-service/builder-1", commits: 0 } },
  start: { text: "codex isn’t installed on this Mac.", fresh: false, why: "start" },
};
const gone = (role: string, problem: CutOffAgent["problem"]): CutOffAgent => ({ role, was: "working", then: "carry_on", unsaved: true, problem });
const back = (agent: CutOffAgent, over: { cause?: CutOffTeam["cause"]; onNote?: (t: string) => void; onChanged?: () => void } = {}) => {
  cleanup();
  render(<ReturnCard cut={{ team: "shop", cause: over.cause ?? "mac_restart", live: 4, agents: [agent] }} agent={agent} onChanged={over.onChanged ?? vi.fn()} onNote={over.onNote ?? vi.fn()} />);
};
const press = (name: string) => act(async () => { fireEvent.click(screen.getByRole("button", { name })); });
const question = () => screen.getByTestId("card").querySelector(".ui-card-question")!.textContent;
const detail = () => screen.getByTestId("card").querySelector(".card-sub")?.textContent;

test("an agent whose conversation is gone: start it fresh, or leave it stopped", async () => {
  const onChanged = vi.fn();
  back(gone("reviewer", PROBLEM.conversation), { onChanged });
  expect(screen.getByTestId("card")).toHaveClass("needs");
  expect(label()).toBe("reviewer didn’t come back after the restart");
  expect(question()).toBe("Its conversation was not found.");
  expect(detail()).toBeUndefined();
  expect(buttons()).toEqual(["Start it fresh", "Leave it stopped"]);
  expect(screen.getByRole("button", { name: "Start it fresh" }).className).toContain("primary");
  await press("Start it fresh");
  expect(b.agentStartFresh).toHaveBeenCalledWith("shop", "reviewer");
  await press("Leave it stopped");
  expect(b.teamLeaveStopped).toHaveBeenCalledWith("shop", "reviewer");
  expect(onChanged).toHaveBeenCalledTimes(2);
});

test("an agent whose copy is on another branch: switch it back, with its edits and the commits that stay", async () => {
  back(gone("builder-1", PROBLEM.branch));
  expect(label()).toBe("builder-1 didn’t come back after the restart");
  expect(question()).toBe("Its copy is on the branch fix-login.");
  expect(detail()).toBe("Assieme can switch it back to assieme/checkout-service/builder-1 and start it. Its unsaved edits are kept.");
  expect(buttons()).toEqual(["Switch it back", "Leave it stopped"]);
  await press("Switch it back");
  expect(b.teamSwitchBack).toHaveBeenCalledWith("shop", "builder-1");
  const on = (now: string, commits: number) => gone("builder-1", { ...PROBLEM.branch, switch: { ...PROBLEM.branch.switch!, now, commits } });
  back(on("fix-login", 2));
  expect(detail()).toMatch(/ Its 2 commits stay on fix-login\.$/);
  back(on("fix-login", 1));
  expect(detail()).toMatch(/ Its 1 commit stays on fix-login\.$/);
  back(on("", 2));
  expect(question()).toBe("Its copy is on no branch.");
  expect(detail()).toMatch(/Its unsaved edits are kept\.$/);
});

test("any other problem says its sentence and tries again, for this agent only; a refusal is said", async () => {
  const onNote = vi.fn();
  b.teamBringBack.mockRejectedValue(new Error("codex isn’t installed"));
  back(gone("builder-1", PROBLEM.start), { onNote });
  expect(question()).toBe("codex isn’t installed on this Mac.");
  expect(buttons()).toEqual(["Try again", "Leave it stopped"]);
  await press("Try again");
  expect(b.teamBringBack).toHaveBeenCalledWith("shop", "builder-1");
  expect(onNote).toHaveBeenLastCalledWith("codex isn’t installed");
  expect(screen.getByRole("button", { name: "Try again" })).toBeEnabled();
});

test("no second start while one runs", async () => {
  b.agentStartFresh.mockReturnValue(new Promise(() => {}));
  back(gone("reviewer", PROBLEM.conversation));
  await press("Start it fresh");
  expect(screen.getByText(/Starting/).textContent).toBe("Starting reviewer fresh…");
  for (const x of screen.getAllByRole("button")) expect(x).toBeDisabled();
});

test("no start while Leave it stopped runs, and one agent's progress stays off the next one's card", async () => {
  b.teamLeaveStopped.mockReturnValue(new Promise(() => {}));
  back(gone("reviewer", PROBLEM.conversation));
  await press("Leave it stopped");
  for (const x of screen.getAllByRole("button")) expect(x).toBeDisabled();
  cleanup();
  b.agentStartFresh.mockReturnValue(new Promise(() => {}));
  const of = (role: string) => <ReturnCard cut={{ team: "shop", cause: "mac_restart", live: 4, agents: [] }} agent={gone(role, PROBLEM.conversation)} onChanged={vi.fn()} onNote={vi.fn()} />;
  const { rerender } = render(of("reviewer"));
  await press("Start it fresh");
  rerender(of("tester"));
  expect(screen.queryByText(/^Starting/)).toBeNull();
  expect(screen.getByRole("button", { name: "Start it fresh" })).toBeEnabled();
});

test.each(["quit", "stopped", "unexpected"] as const)("after %s it didn’t come back, with no restart named", (cause) => {
  back(gone("reviewer", PROBLEM.conversation), { cause });
  expect(label()).toBe("reviewer didn’t come back");
});

test("returnReason: the list's few words", () => {
  expect(returnReason(gone("a", PROBLEM.conversation))).toBe("Its conversation was not found");
  expect(returnReason(gone("a", PROBLEM.branch))).toBe("Its copy is on another branch");
  expect(returnReason(gone("a", PROBLEM.start))).toBe("codex isn’t installed on this Mac.");
});

test("on Team overview a pause names its agent; in the agent's own panel it doesn't", () => {
  const paused = pane("builder-3", { state: "idle", paused_by_fix: true, fix: { ...Q("Still no progress.")!, pause: { at: "14:32", of: "f1" } } });
  const { rerender } = card({ pane: paused, place: "team" });
  expect(label()).toBe("builder-3 was paused by Assieme at 14:32: no progress after a suggestion");
  rerender({ pane: paused, place: "agent" });
  expect(label()).toBe("Paused by Assieme at 14:32: no progress after a suggestion");
});
