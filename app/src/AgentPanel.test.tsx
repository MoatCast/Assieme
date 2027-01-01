import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import type { AgentDetail, Pane } from "./bridge";
import { Q, fixRow, pane, waitingFor } from "./test/fixtures/window";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);
const term = vi.hoisted(() => ({ onElsewhere: undefined as undefined | ((elsewhere: boolean) => void), own: undefined as boolean | undefined, inputs: false }));
vi.mock("./Terminal", () => ({ default: (p: { onElsewhere?: (elsewhere: boolean) => void; own?: boolean }) => {
  term.onElsewhere = p.onElsewhere;
  term.own = p.own;
  return <div data-testid="xterm">{term.inputs && <><textarea aria-label="Terminal input" /><input aria-label="Find in the terminal" /></>}</div>;
} }));
vi.mock("./AgentDetail", async (orig) => ({ ...(await orig<object>()),
  default: ({ role }: { role: string }) => <div data-testid="agent-settings">{role} settings</div> }));
const preview = vi.hoisted(() => ({ current: null as null | { state: string; url: string } }));
const pv = vi.hoisted(() => ({ start: vi.fn(), stop: vi.fn(), sheet: null as null | string }));
vi.mock("./Preview", () => ({
  usePreviews: () => ({ of: () => preview.current, start: pv.start, stop: pv.stop, busy: false, sheet: pv.sheet }),
  host: (p: { url: string }) => p.url.replace(/^https?:\/\//, ""),
}));

import AgentPanel from "./AgentPanel";
import { unsent } from "./FixButtons";
import panelCss from "./AgentPanel.css?raw";
import uiCss from "./ui/ui.css?raw";
import { flush } from "./test/helpers";

const DETAIL = (over: Partial<AgentDetail> = {}): AgentDetail => ({
  role: "builder-3", cli: "claude", job: "writes the backoff test", state: "working", since_s: 60, detail: "", fix: null, reachable: true,
  command: null, memory: { pct: 40, amber: false }, recent: [{ at: "14:11", text: "Edited test_retry.py" }], wakers: [{ role: "planner", count: 2 }],
  empty_wakes: 0, ...over,
});

const show = async (p: Pane, over: Partial<Parameters<typeof AgentPanel>[0]> = {}) => {
  const props = { team: "shop", pane: p, fixes: [], failed: null, review: null, delivery: { deliver: vi.fn(), busy: false, done: null }, onReview: vi.fn(), onChanged: vi.fn(), onFullSize: vi.fn(), ...over };
  const r = render(<AgentPanel {...props} />);
  await flush();
  return { ...r, props };
};

const DID = { name: "What builder-3 and Assieme did" };
/** The one list of steps beside the terminal. */
const steps = () => screen.getByRole("list", { name: "History" });

const label = () => screen.getByTestId("card").querySelector(".ui-card-label .label")!.textContent;

beforeEach(() => {
  vi.resetAllMocks();
  unsent.clear();
  localStorage.setItem("assieme.history", "1"); // opened by the person; it is closed at first
  b.agentDetail.mockResolvedValue(DETAIL());
  b.agentWork.mockResolvedValue({ task: null, part: null, summary: null, finished_at: "14:20" });
  b.paneAct.mockResolvedValue({ ok: true, detail: "" });
  b.agentRestart.mockResolvedValue({ ok: true, detail: "" });
  b.agentRemove.mockResolvedValue({ ok: true, detail: "" });
  b.reviewerHeadline.mockRejectedValue(new Error("no method reviewer.headline")); // the headline's own tests are in FinishedCard.test.tsx
  preview.current = null;
  pv.sheet = null;
  term.inputs = false;
});

test.each([
  ["what it is for", null, "Writes the backoff test"],
  ["its board card, which replaces that", "Retry with backoff", "Retry with backoff"],
])("the header names the agent and %s", async (_, task, says) => {
  b.agentWork.mockResolvedValue({ task, part: null, summary: null, finished_at: null });
  await show(pane("builder-3"));
  expect(screen.getByRole("heading", { name: "builder-3" })).toBeInTheDocument();
  expect(screen.getByText(says)).toBeInTheDocument();
  expect(document.body.textContent).not.toContain("Claude Code"); // in Agent details
});

test("the subagents it started stand above what it did, each with its state and time", async () => {
  await show(pane("builder-3", { subagents: [
    { task: "Find every caller of `retry`", state: "running", seconds: 245 },
    { task: "Read the timeout rules", state: "silent", seconds: 720 },
    { task: "List the tests", state: "done", seconds: 20 },
  ] }));
  const list = screen.getByRole("heading", { name: "Subagents" }).closest("section")!;
  expect([...list.querySelectorAll(".ui-check")].map((r) => r.textContent)).toEqual([
    "In progress: Find every caller of retry 4 min", "Note: Read the timeout rules No output, 12 min", "Done: List the tests under 1 min"]);
  expect(list.nextElementSibling).toBe(steps());
  cleanup();
  await show(pane("builder-3"));
  expect(screen.queryByText("Subagents")).toBeNull();
});

test("an agent that waits for its turn says who runs and until when, and starts on a click", async () => {
  const queued = (over: object) => pane("builder-3", { state: "working", detail: "Waits to run the full tests",
    queued: { what: "test", label: "pytest", at: "14:40", behind: { role: "builder-1", what: "test", review: false }, ...over } });
  const said = () => screen.getByTestId("queued").textContent;
  b.queueStartNow.mockResolvedValue({ ok: true, detail: "" });
  const { props, rerender } = await show(queued({}));
  expect(said()).toBe("Waits to run the full tests.builder-1 runs them now. Starts by itself, at 14:40 at the latest.Start it now");
  fireEvent.click(screen.getByRole("button", { name: "Start it now" }));
  await flush();
  expect(b.queueStartNow).toHaveBeenCalledWith("shop", "builder-3");
  expect(props.onChanged).toHaveBeenCalled();
  expect(screen.queryByTestId("queued")).toBeNull(); // at once, not at the next look at the team
  rerender(<AgentPanel {...props} pane={pane("builder-3", { state: "working" })} />);
  const again = (over: object) => rerender(<AgentPanel {...props} pane={queued(over)} />);
  again({ what: "build", behind: { role: null, what: "test", review: false } });
  expect(said()).toContain("Waits to run a build.An agent of another team runs the full tests now.");
  again({ behind: { role: null, what: "test", review: true } });
  expect(said()).toContain("Assieme tests an agent’s work now.");
  b.queueStartNow.mockResolvedValue({ ok: false, detail: "It no longer waits." });
  fireEvent.click(screen.getByRole("button", { name: "Start it now" }));
  await flush();
  expect(screen.getByRole("alert")).toHaveTextContent("It no longer waits.");
  rerender(<AgentPanel {...props} pane={pane("builder-3", { state: "working" })} />);
  expect(screen.queryByTestId("queued")).toBeNull();
});

test("a question: since when it asks, the question, its answers and a reply link", async () => {
  await show(pane("planner", { state: "asking", since_s: 720, fix: Q("Ship the retry change behind a flag, or straight to main?") }));
  const card = screen.getByTestId("card");
  expect(label()).toBe("Asking you"); // no names of the agents that wait
  expect(within(card).getByText(/^Waiting for you since \d\d:\d\d$/).closest("[role=tooltip]")).not.toBeNull();
  expect(within(card).getByText("“Ship the retry change behind a flag, or straight to main?”")).toBeInTheDocument();
  const [one, two] = [within(card).getByRole("button", { name: "Behind a flag" }), within(card).getByRole("button", { name: "To main" })];
  expect(one.className).toContain("secondary"); // Paper: no answer is ivory unless the agent recommended it
  expect(two.className).toContain("secondary");
  expect(within(card).queryByText(/Recommended by the agent/)).toBeNull();
  expect(one.textContent).toBe("Behind a flag");
  expect(within(card).getByRole("button", { name: "Write a reply" }).className).toContain("ui-icon-button");
});

test("the agent's recommended answer is the one ivory key, named above the answers", async () => {
  const fix = Q("Ship the retry change behind a flag, or straight to main?")!;
  fix.buttons[1] = { ...fix.buttons[1], recommended: true };
  await show(pane("planner", { state: "asking", fix }));
  const card = screen.getByTestId("card");
  expect(card.querySelector(".card-rec")!.textContent).toBe("Recommended by the agent: To main");
  expect(within(card).getByRole("button", { name: "To main" }).className).toContain("primary");
  expect(within(card).getByRole("button", { name: "Behind a flag" }).className).toContain("secondary");
});

test("a question no Board card waits for holds up the agent's own task, by its title", async () => {
  b.agentWork.mockResolvedValue({ task: "Retry with backoff", doing: true, part: "10", summary: null, finished_at: null });
  await show(pane("codex-4", { state: "asking", since_s: 720, fix: Q("Go?") }));
  expect(label()).toBe("Holding up “Retry with backoff”");
});

test("a question doesn't hold up a task that is already finished", async () => {
  b.agentWork.mockResolvedValue({ task: "Retry with backoff", doing: false, part: "10", summary: null, finished_at: null });
  await show(pane("codex-4", { state: "asking", since_s: 720, fix: Q("Go?") }));
  expect(label()).toBe("Asking you");
});

test("Write a reply puts the cursor in this panel's terminal", async () => {
  await show(pane("planner", { state: "asking", fix: Q("Go?") }));
  fireEvent.click(screen.getByRole("button", { name: "Write a reply" }));
  expect(document.activeElement?.hasAttribute("data-terminal")).toBe(true);
});

test("Write a reply on a stuck card opens a focused field under it that sends the reply to the agent", async () => {
  b.agentHint.mockResolvedValue({ ok: true, detail: "", at: "14:36" });
  const stuck = { id: "s1", text: "Seems stuck", buttons: [{ id: "r", label: "Reply", kind: "reply" as const }] };
  const { props } = await show(pane("builder-3", { state: "stuck", fix: stuck }));
  fireEvent.click(within(screen.getByTestId("card")).getByRole("button", { name: "Write a reply" }));
  const field = screen.getByLabelText("A reply to builder-3");
  expect(document.activeElement).toBe(field);
  fireEvent.change(field, { target: { value: "Skip the flaky test" } });
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Send" })); });
  expect(b.agentHint).toHaveBeenCalledWith("shop", "builder-3", "Skip the flaky test");
  expect(props.onChanged).toHaveBeenCalled();
  expect(screen.getByRole("status").textContent).toBe("Sent your reply at 14:36. builder-3 is working again");
});

test("Write a reply while Assieme fixes a stuck agent opens the same field", async () => {
  b.agentHint.mockResolvedValue({ ok: true, detail: "", at: "14:40" });
  await show(pane("builder-3", { state: "stuck" }), { fixes: [fixRow("builder-3", "checking", "14:22")] });
  fireEvent.click(within(screen.getByTestId("card")).getByRole("button", { name: "Write a reply" }));
  const field = screen.getByLabelText("A reply to builder-3");
  expect(document.activeElement).toBe(field);
  fireEvent.change(field, { target: { value: "Run it alone" } });
  await act(async () => { fireEvent.keyDown(field, { key: "Enter" }); });
  expect(b.agentHint).toHaveBeenCalledWith("shop", "builder-3", "Run it alone");
  expect(screen.getByRole("status").textContent).toBe("Sent your reply at 14:40. builder-3 is working again");
});

const STUCK = { id: "s1", text: "Seems stuck", buttons: [{ id: "r", label: "Reply", kind: "reply" as const }] };
const writeReply = () => fireEvent.click(within(screen.getByTestId("card")).getByRole("button", { name: "Write a reply" }));
const replyField = () => screen.queryByLabelText("A reply to builder-3") as HTMLInputElement | null;

test("a still stuck agent takes another reply, and the sent line goes once it moves on", async () => {
  b.agentHint.mockResolvedValue({ ok: true, detail: "", at: "14:36" });
  const { rerender, props } = await show(pane("builder-3", { state: "stuck", fix: STUCK }));
  writeReply();
  fireEvent.change(replyField()!, { target: { value: "Skip it" } });
  await act(async () => { fireEvent.keyDown(replyField()!, { key: "Enter" }); });
  expect(screen.getByText(/Sent your reply at 14:36/)).toBeInTheDocument();
  writeReply();
  expect(replyField()!.value).toBe("");
  fireEvent.keyDown(replyField()!, { key: "Escape" });
  rerender(<AgentPanel {...props} pane={pane("builder-3", { state: "working" })} />);
  rerender(<AgentPanel {...props} pane={pane("builder-3", { state: "stuck", fix: STUCK })} />);
  expect(screen.queryByText(/Sent your reply/)).toBeNull();
});

test("a stuck agent Assieme can't reach gets no reply field", async () => {
  await show(pane("builder-3", { state: "stuck", fix: STUCK, reachable: false }));
  writeReply();
  expect(replyField()).toBeNull();
});

test("a reply being written stays when Assieme's card gives way to the stuck card", async () => {
  const { rerender, props } = await show(pane("builder-3", { state: "stuck" }), { fixes: [fixRow("builder-3", "checking", "14:22")] });
  writeReply();
  fireEvent.change(replyField()!, { target: { value: "Run it al" } });
  rerender(<AgentPanel {...props} pane={pane("builder-3", { state: "stuck", fix: STUCK })} fixes={[]} />);
  expect(replyField()?.value).toBe("Run it al");
});

test("after an answer the card says what was sent, until the agent moves on", async () => {
  const { rerender, props } = await show(pane("planner", { state: "asking", fix: Q("Go?") }));
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Behind a flag" })); });
  expect(b.paneAct).toHaveBeenCalledTimes(1);
  expect(b.paneAct).toHaveBeenCalledWith({ team: "shop", role: "planner", fix: "q-Go?", button: "b1" });
  expect(document.querySelector(".notice .notice-text")!.textContent).toMatch(/^Sent to planner at \d\d:\d\d: “Behind a flag”$/);
  expect(screen.queryByTestId("card")).toBeNull();
  rerender(<AgentPanel {...props} pane={pane("planner", { state: "working" })} />);
  expect(screen.queryByText(/Sent to planner/)).toBeNull();
});

test("an answer from the palette shows as sent, and an old one doesn't cover the next question", async () => {
  const answered = { role: "planner", label: "Behind a flag", held: null, nonce: 1 };
  const { rerender, props } = await show(pane("planner", { state: "asking", fix: Q("Go?") }), { answered: null });
  rerender(<AgentPanel {...props} answered={answered} />);
  expect(screen.getByRole("status").textContent).toMatch(/Sent to planner .*Behind a flag/);
  cleanup();
  await show(pane("planner", { state: "asking", fix: Q("Which file?") }), { answered });
  expect(screen.getByTestId("card")).toBeInTheDocument();
  expect(screen.queryByText(/Sent to planner/)).toBeNull();
});

test("a digit answers the question, once", async () => {
  await show(pane("planner", { state: "asking", fix: Q("Go?") }));
  await act(async () => { fireEvent.keyDown(window, { key: "2" }); });
  expect(b.paneAct).toHaveBeenCalledWith({ team: "shop", role: "planner", fix: "q-Go?", button: "b2" });
  await act(async () => { fireEvent.keyDown(window, { key: "1" }); });
  expect(b.paneAct).toHaveBeenCalledTimes(1);
});

test("Undo after an answer calls answerUndo while the answer is held, and is gone once it is not", async () => {
  const held = { id: "h1", role: "planner", text: "Behind a flag", at: "14:30", until: Date.now() + 60_000 };
  b.paneAct.mockResolvedValue({ ok: true, detail: "", held });
  b.answerUndo.mockResolvedValue({ ok: true, detail: "" });
  const { props } = await show(pane("planner", { state: "asking", fix: Q("Go?") }));
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Behind a flag" })); });
  expect(screen.getByRole("status").textContent).toContain("Sent to planner at 14:30: “Behind a flag”");
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Undo" })); });
  expect(b.answerUndo).toHaveBeenCalledWith("h1");
  expect(props.onChanged).toHaveBeenCalled();
  expect(screen.queryByText(/Sent to planner/)).toBeNull();
  cleanup();
  b.paneAct.mockResolvedValue({ ok: true, detail: "", held: { ...held, until: Date.now() - 1 } });
  await show(pane("planner", { state: "asking", fix: Q("Go?") }));
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Behind a flag" })); });
  expect(screen.queryByRole("button", { name: "Undo" })).toBeNull();
});

test("an answer that never arrived takes back “Sent to” once its hold ends, and the question returns with the reason", async () => {
  const why = "Your answer “Behind a flag” didn’t reach planner. Answer in its terminal.";
  const held = { id: "h1", role: "planner", text: "Behind a flag", at: "14:30", until: Date.now() + 60_000 };
  const failed = pane("planner", { state: "asking", fix: { ...Q("Go?")!, failed: why } });
  b.paneAct.mockResolvedValue({ ok: true, detail: "", held });
  const { rerender, props } = await show(pane("planner", { state: "asking", fix: Q("Go?") }));
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Behind a flag" })); });
  rerender(<AgentPanel {...props} pane={failed} />);
  expect(screen.getByText(/Sent to/)).toBeInTheDocument(); // still held: an earlier answer's reason
  cleanup();
  b.paneAct.mockResolvedValue({ ok: true, detail: "", held: { ...held, until: Date.now() - 1 } });
  const again = await show(pane("planner", { state: "asking", fix: Q("Go?") }));
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Behind a flag" })); });
  again.rerender(<AgentPanel {...again.props} pane={failed} />);
  expect(screen.queryByText(/Sent to/)).toBeNull();
  expect(screen.getByRole("alert")).toHaveTextContent(why);
  expect(screen.getByRole("button", { name: "Behind a flag" })).toBeEnabled();
});

const PAUSE = { id: "fixpause:shop/builder-3", text: "No progress for 10 min after Assieme asked it to try another way.",
  detail: "Before the fix: test_retry_backoff still fails. 38K tokens used on it.", buttons: [
    { id: "hint", label: "Give it a hint", kind: "reply" as const, recommended: true }, { id: "resume", label: "Resume without a hint", kind: "action" as const }],
  pause: { at: "14:32", of: "f1" }, ask: "assieme" as const };

test("paused after a fix: the measured failure, Give it a hint and Resume without a hint", async () => {
  await show(pane("builder-3", { state: "idle", fix: PAUSE, paused_by_fix: true }));
  const card = screen.getByTestId("card");
  expect(within(card).getByText("Paused by Assieme at 14:32: no progress after a suggestion")).toBeInTheDocument();
  expect(within(card).getByText(PAUSE.text)).toBeInTheDocument();
  expect(within(card).getByText(PAUSE.detail)).toBeInTheDocument();
  expect(within(card).getByRole("button", { name: "Give it a hint" }).className).toContain("primary");
  expect(within(card).getByRole("button", { name: "Resume without a hint" }).className).toContain("secondary");
  expect(within(card).queryByRole("button", { name: "Write a reply" })).toBeNull();
  await act(async () => { fireEvent.click(within(card).getByRole("button", { name: "Resume without a hint" })); });
  expect(b.paneAct).toHaveBeenCalledWith({ team: "shop", role: "builder-3", fix: "fixpause:shop/builder-3", button: "resume" });
});

test("the pause card names who paused it and what it saw", async () => {
  await show(pane("builder-3", { state: "idle", fix: PAUSE, paused_by_fix: true }));
  const c = screen.getByTestId("card");
  expect([label(), c.querySelector(".ui-card-question")?.textContent, c.querySelector(".card-sub")?.textContent]).toEqual(
    ["Paused by Assieme at 14:32: no progress after a suggestion", PAUSE.text, PAUSE.detail]);
  expect(within(c).getByRole("button", { name: "Resume without a hint" })).toBeInTheDocument();
});

const FULL = "its memory filled up 5 times, mostly with the output of `npm test`";

test("paused as its memory still fills up: Ask planner to split its task, Resume as it is", async () => {
  b.paneAct.mockResolvedValue({ ok: true, detail: "" });
  const fix = { id: PAUSE.id, text: `No progress for 25 min: ${FULL}.`, detail: "Its task may be too large. `planner` can send it in smaller parts.", ask: "assieme" as const,
    pause: { at: "14:37", of: "f1", memory: true }, buttons: [{ id: "split", label: "Ask planner to split its task", kind: "action" as const, recommended: true },
      { id: "resume", label: "Resume as it is", kind: "action" as const }] };
  await show(pane("builder-3", { state: "idle", fix, paused_by_fix: true }));
  const card = screen.getByTestId("card");
  expect(within(card).getByText("Paused by Assieme at 14:37: its memory still fills up")).toBeInTheDocument();
  const look = (name: string) => within(card).getByRole("button", { name }).className;
  expect(look("Ask planner to split its task")).toContain("ui-key-primary");
  expect(look("Resume as it is")).not.toContain("ui-key-");
  expect(within(card).queryByRole("button", { name: "Write a reply" })).toBeNull();
  await act(async () => { fireEvent.click(within(card).getByRole("button", { name: "Resume as it is" })); });
  expect(b.paneAct).toHaveBeenCalledWith({ team: "shop", role: "builder-3", fix: PAUSE.id, button: "resume" });
});

test("while Assieme helps an agent whose memory fills up, the steps say so", async () => {
  await show(pane("builder-3", { state: "stuck" }), { fixes: [fixRow("builder-3", "checking", "14:22", { title: "Asked builder-3 to read less at a time",
    check_until: "14:37", measured: { minutes: 10, what: `I${FULL.slice(1)}`, tokens: null, filling: 15 } })] });
  const card = screen.getByTestId("card");
  expect(card.querySelector(".ui-card-question")?.textContent).toBe("No progress for 10 min: its memory filled up 5 times, mostly with the output of npm test.");
  for (const t of ["Filling up since 14:07", "Asked it to read less at a time 14:22", "Checking until 14:37", "Fixed or Still filling up"])
    expect(card.textContent).toContain(t);
});

test("Give it a hint opens a field, sends the hint with agentHint and says it resumed", async () => {
  b.agentHint.mockResolvedValue({ ok: true, detail: "", at: "14:36" });
  const { props, rerender } = await show(pane("builder-3", { state: "idle", fix: PAUSE, paused_by_fix: true }));
  fireEvent.click(screen.getByRole("button", { name: "Give it a hint" }));
  const field = screen.getByLabelText("A hint for builder-3");
  expect((screen.getByRole("button", { name: "Send and resume" }) as HTMLButtonElement)).toBeDisabled();
  fireEvent.change(field, { target: { value: "Run the failing test alone first" } });
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Send and resume" })); });
  expect(b.agentHint).toHaveBeenCalledWith("shop", "builder-3", "Run the failing test alone first");
  expect(props.onChanged).toHaveBeenCalled();
  expect(screen.getByRole("status").textContent).toBe("Sent your hint at 14:36. builder-3 is working again");
  // A new question on the same agent is never hidden behind the hint's line.
  rerender(<AgentPanel {...props} pane={pane("builder-3", { state: "asking", fix: Q("Which file?") })} />);
  expect(screen.queryByText(/Sent your hint/)).toBeNull();
  expect(within(screen.getByTestId("card")).getByText("“Which file?”")).toBeInTheDocument();
});

test("a failed start: when, the reason, then Try again and Remove agent…", async () => {
  const { props } = await show(pane("builder-4", { state: "exited" }), { failed: { reason: "The folder is missing.", at: "14:30" } });
  const card = screen.getByTestId("card");
  expect(label()).toBe("Didn’t start at 14:30");
  expect(within(card).getByText("The folder is missing.")).toBeInTheDocument();
  expect(within(card).getByText("The rest of the team keeps working.")).toBeInTheDocument();
  await act(async () => { fireEvent.click(within(card).getByRole("button", { name: "Try again" })); });
  expect(b.agentRestart).toHaveBeenCalledWith("shop", "builder-4");
  fireEvent.click(within(card).getByRole("button", { name: "Remove agent…" }));
  expect(b.agentRemove).not.toHaveBeenCalled(); // it asks first
  expect(screen.getByRole("dialog", { name: "Remove builder-4 from the team?" }).textContent).toContain("Its copy and changes stay.");
  fireEvent.click(screen.getByRole("button", { name: "Keep it" }));
  fireEvent.click(within(card).getByRole("button", { name: "Remove agent…" }));
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Remove" })); });
  expect(b.agentRemove).toHaveBeenCalledWith("shop", "builder-4");
  expect(props.onChanged).toHaveBeenCalled();
});

test("a stopped agent says so, with Start again", async () => { // bug 18, Paper "After stopping planner"
  await show(pane("builder-4", { state: "exited" }));
  expect(screen.getByRole("status").textContent).toBe("builder-4 stopped. Start again");
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Start again" })); });
  expect(b.agentRestart).toHaveBeenCalledWith("shop", "builder-4");
  expect(b.teamBringBack).not.toHaveBeenCalled();
});

test("a stopped agent whose change is waiting still offers it for review, as after Undo of a merge (bug 59)", async () => {
  const { props } = await show(pane("builder-2", { state: "exited" }), { review: { team: "shop", project: "/p", role: "builder-2", branch: "b", ahead: 1 } });
  expect(screen.getByRole("button", { name: "Start again" })).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: /Review changes/ }));
  expect(props.onReview).toHaveBeenCalledWith("shop", "builder-2");
});

test("an agent that didn't come back has its own card, and only while it is away", async () => {
  const agent = { role: "builder-1", was: "working" as const, then: "carry_on" as const, unsaved: false, problem: { text: "gone", fresh: true, why: "conversation" as const } };
  const cut = { team: "shop", cause: "mac_restart" as const, live: 4, agents: [agent] };
  const { rerender, props } = await show(pane("builder-1", { state: "exited", live: false }), { cut });
  expect(label()).toBe("builder-1 didn’t come back after the restart");
  expect(screen.queryByRole("button", { name: "Start again" })).toBeNull();
  rerender(<AgentPanel {...props} review={waitingFor("builder-1", 2)} />); // its changes stay to review
  expect(screen.getAllByTestId("card")).toHaveLength(2);
  expect(screen.getByRole("button", { name: "Review changes" })).toBeInTheDocument();
  rerender(<AgentPanel {...props} pane={pane("builder-1")} />); // it runs again; the list of who is missing is read later
  expect(screen.queryByTestId("card")).toBeNull();
  rerender(<AgentPanel {...props} pane={pane("tester", { state: "exited", live: false })} />);
  expect(screen.queryByText(/didn’t come back/)).toBeNull();
});

test("a failed start for a missing sign-in offers Sign in to that agent, not Try again", async () => {
  await show(pane("builder-4", { state: "exited", agent: "codex" }), { failed: { reason: "Codex isn't signed in on this Mac.", at: null } });
  const card = screen.getByTestId("card");
  expect(label()).toBe("Didn’t start"); // an older service doesn't say when
  expect(within(card).getByRole("button", { name: "Sign in to Codex" })).toBeInTheDocument();
  expect(within(card).queryByRole("button", { name: "Try again" })).toBeNull();
  expect(card.textContent).toContain("Sign in, and builder-4 starts by itself. The rest of the team keeps working.");
});

test("signing in: a dashed ring while it waits for the browser, then what came of it, each with its mark", async () => {
  b.agentSignin.mockResolvedValue({ address: "https://sign.in" });
  const row = async (state: string) => {
    cleanup();
    b.signinOutcome.mockResolvedValue({ state, detail: "" });
    await show(pane("builder-4", { state: "exited", agent: "codex" }), { failed: { reason: "Codex isn’t signed in on this Mac.", at: "14:30" } });
    await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Sign in to Codex" })); });
    await flush();
    const r = document.querySelector(".card-result .ui-check")!;
    return [r.className.replace("ui-check ", ""), r.querySelector(".text")!.textContent];
  };
  expect(await row("waiting")).toEqual(["pending", "Waiting for you to finish in the browser. Open the sign-in page again"]);
  expect(await row("signed_in")).toEqual(["done", "Signed in. builder-4 is starting"]);
  expect(await row("timed_out")).toEqual(["failed", "No sign-in after 5 min. Try again"]);
  expect(await row("cancelled")).toEqual(["failed", "Sign-in was cancelled. Try again"]);
  expect(await row("no_plan")).toEqual(["failed", "This account’s plan doesn’t include Codex. Use another account"]);
});

test("while Assieme fixes it: a blue card with the steps, Stop the fix and no primary key", async () => {
  b.fixStop.mockResolvedValue({ ok: true, detail: "" });
  const { props } = await show(pane("builder-3", { state: "stuck" }),
    { fixes: [fixRow("builder-3", "checking", "14:22", { sent: "Try another way: run one test at a time." })] });
  const card = screen.getByTestId("card");
  expect(card.className).toContain("assieme");
  expect(within(card).getByText("Assieme is helping it. Started on its own at 14:22")).toBeInTheDocument();
  expect(within(card).getByText("No progress for 9 min: the same test failed 4 times.")).toBeInTheDocument();
  for (const t of ["No progress since 14:13", "Asked it to try another way 14:22", "Checking until 14:32", "Fixed or Still stuck"])
    expect(card.textContent).toContain(t);
  expect(card.querySelectorAll(".card-steps .ui-mark")).toHaveLength(2); // the two done steps carry the done mark, never a typed ✓
  expect(card.querySelector(".ui-key-primary")).toBeNull();
  fireEvent.click(within(card).getByRole("button", { name: "Show the message Assieme sent ›" }));
  expect(within(card).getByText("Try another way: run one test at a time.")).toBeInTheDocument();
  expect(within(card).getByRole("button", { name: "Write a reply" })).toBeInTheDocument();
  await act(async () => { fireEvent.click(within(card).getByRole("button", { name: "Stop the fix" })); });
  expect(b.fixStop).toHaveBeenCalledWith("shop", "builder-3");
  expect(props.onChanged).toHaveBeenCalled();
});

const cardLabel = () => document.querySelector(".finished .ui-card-label")!.textContent;

test("finished with work to review: Review changes and the preview controls", async () => {
  preview.current = { state: "running", url: "http://localhost:5173" };
  b.agentWork.mockResolvedValue({ task: null, part: null, summary: "Added backoff and its test.", finished_at: "14:20" });
  const { props } = await show(pane("tester", { state: "waiting", since_s: 540 }), { review: waitingFor("tester", 3) });
  const card = screen.getByTestId("card");
  expect(cardLabel()).toBe("tester finished at 14:20 · Preview running at localhost:5173");
  expect(card).toHaveClass("neutral");
  expect(within(card).getByText("3 changes to review")).toBeInTheDocument();
  expect(within(card).getByText("“Added backoff and its test.”")).toBeInTheDocument();
  fireEvent.click(within(card).getByRole("button", { name: "Review changes" }));
  expect(props.onReview).toHaveBeenCalledWith("shop", "tester");
  fireEvent.click(within(card).getByRole("button", { name: "Stop preview" }));
  expect(pv.stop).toHaveBeenCalledWith("shop", "tester");
  fireEvent.click(within(card).getByRole("button", { name: "Open preview" }));
  expect(b.openLink).toHaveBeenCalledWith("http://localhost:5173");
});

test("a stopped agent that the steward is settling did not finish", async () => {
  await show(pane("tester", { state: "idle", since_s: 540, settling: true }), { review: waitingFor("tester", 3) });
  expect(cardLabel()).toBe("tester stopped at 14:20");
});

test("finished without the agent's own words says how many changes are ready", async () => {
  await show(pane("tester", { state: "waiting", since_s: 540 }), { review: waitingFor("tester", 3) });
  expect(screen.getByText("3 changes to review")).toBeInTheDocument();
});

test("finished with a preview that did not start: a note that says so, and See why", async () => {
  preview.current = { state: "failed", url: "" };
  const { props } = await show(pane("tester", { state: "waiting", since_s: 540 }), { review: waitingFor("tester", 3) });
  const card = screen.getByTestId("card");
  expect(cardLabel()).toBe("tester finished at 14:20 · The preview didn’t start");
  expect(card).toHaveClass("note");
  expect(within(card).getAllByRole("button").map((k) => k.textContent)).toEqual(["Review changes", "See why"]);
  fireEvent.click(within(card).getByRole("button", { name: "See why" }));
  expect(props.onReview).toHaveBeenCalledWith("shop", "tester");
});

test("finished with no preview yet offers one", async () => {
  await show(pane("tester", { state: "waiting", since_s: 540 }), { review: waitingFor("tester", 1) });
  expect(cardLabel()).toBe("tester finished at 14:20");
  fireEvent.click(screen.getByRole("button", { name: "Start preview" }));
  expect(pv.start).toHaveBeenCalledWith("shop", "tester");
});

test("finished with no change to review: its closing summary, and no preview to start", async () => {
  b.agentWork.mockResolvedValue({ task: null, part: null, summary: "I tried 12 attacks. The code stopped all 12.", finished_at: "14:31" });
  await show(pane("reviewer", { state: "idle" }), { done: true });
  const card = screen.getByTestId("card");
  expect(cardLabel()).toBe("reviewer finished at 14:31");
  expect(within(card).getByText("I tried 12 attacks. The code stopped all 12.")).toBeInTheDocument();
  expect(within(card).queryByRole("button")).toBeNull();
});

test("finished with findings of its own that are open: View findings; with changes Review changes stays the key", async () => {
  b.agentWork.mockResolvedValue({ task: null, part: null, summary: "I found two problems.", finished_at: "14:24" });
  const onFindings = vi.fn();
  await show(pane("builder", { state: "idle" }), { done: true, onFindings });
  fireEvent.click(screen.getByRole("button", { name: "View findings" }));
  expect(onFindings).toHaveBeenCalled();
  cleanup();
  await show(pane("builder", { state: "idle" }), { done: true, onFindings, review: waitingFor("builder", 2) });
  expect(screen.getByRole("button", { name: "Review changes" })).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "View findings" })).toBeNull();
});

test("an agent that works, or waits for work from another, shows no finished card", async () => {
  b.agentWork.mockResolvedValue({ task: null, part: null, summary: "I found two problems.", finished_at: "14:24" });
  await show(pane("builder"), { onFindings: vi.fn() });
  expect(screen.queryByTestId("card")).toBeNull();
  cleanup();
  await show(pane("reviewer", { state: "idle" }), { done: false });
  expect(screen.queryByTestId("card")).toBeNull();
});

test("a preview's question or error shows on the panel it was started from", async () => {
  pv.sheet = "Couldn’t start the preview";
  await show(pane("tester", { state: "waiting", since_s: 540 }), { review: waitingFor("tester", 1) });
  expect(screen.getByText("Couldn’t start the preview")).toBeInTheDocument();
});

test("the history beside the terminal is closed until it is opened, and the choice holds for every agent", async () => {
  localStorage.clear();
  await show(pane("builder-3"), { fixes: [fixRow("builder-3", "fixed", "14:02")] });
  expect(screen.queryByRole("region", DID)).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Show history" }));
  expect(screen.getByRole("region", DID)).toHaveAttribute("tabindex", "0"); // the keyboard can scroll it
  cleanup();
  await show(pane("tester"));
  expect(screen.getByRole("region", { name: "What tester and Assieme did" })).toBeInTheDocument();
  act(() => term.onElsewhere!(true)); // its terminal shows in another window
  fireEvent.click(screen.getByRole("button", { name: "Hide history" }));
  expect(screen.queryByRole("region", { name: "What tester and Assieme did" })).toBeNull();
  cleanup();
  await show(pane("tester"));
  expect(screen.getByRole("button", { name: "Show history" })).toHaveAttribute("aria-expanded", "false");
  cleanup();
  for (const only of [{ full: true }, { alone: true }, { watchOnly: true }]) { // no room for it, or no history
    await show(pane("tester"), only);
    expect(screen.queryByRole("button", { name: "Show history" })).toBeNull();
    cleanup();
  }
});

test("what the agent and Assieme did is one list, newest first", async () => {
  b.agentDetail.mockResolvedValue(DETAIL({ recent: [{ at: "14:11", text: "Edited test_retry.py" }] }));
  await show(pane("builder-3"), { fixes: [fixRow("builder-3", "fixed", "13:41", { title: "Asked builder-3 to try another way" })] });
  const [edit, fix, ...more] = within(steps()).getAllByRole("listitem");
  expect(edit.textContent).toBe("Edited test_retry.py14:11");
  expect(fix.textContent).toBe("No progress for 9 min, so Assieme asked it to try another way13:41Fixed");
  expect(more).toEqual([]);
});

test("what the agent did fills in before agent.work answers, and says it is loading until then ", async () => {
  let detail: (d: AgentDetail) => void = () => {};
  b.agentDetail.mockReturnValue(new Promise<AgentDetail>((r) => { detail = r; }));
  b.agentWork.mockReturnValue(new Promise(() => {})); // never answers
  await show(pane("builder-3"));
  const did = screen.getByRole("region", DID);
  expect(within(did).getByText("Loading…")).toBeInTheDocument();
  await act(async () => detail(DETAIL()));
  expect(within(did).getByText("test_retry.py")).toBeInTheDocument();
  expect(within(did).queryByText("Loading…")).toBeNull();
});

test("••• › Agent details opens the agent's settings only", async () => {
  await show(pane("builder-3"));
  fireEvent.click(screen.getByRole("button", { name: "More for builder-3" }));
  fireEvent.click(screen.getByRole("menuitem", { name: "Agent details" }));
  expect(screen.getByTestId("agent-settings").textContent).toBe("builder-3 settings");
});

test("Stop agent in the ••• menu says it stopped, and offers it back once it has", async () => {
  b.agentStop.mockResolvedValue({ ok: true, detail: "" });
  b.teamBringBack.mockResolvedValue({ team: "shop" });
  const { rerender, props } = await show(pane("builder-3"));
  fireEvent.click(screen.getByRole("button", { name: "More for builder-3" }));
  fireEvent.click(screen.getByRole("menuitem", { name: /^Stop builder-3/ }));
  expect(b.agentStop).not.toHaveBeenCalled();
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Stop builder-3" })); });
  expect(b.agentStop).toHaveBeenCalledWith("shop", "builder-3");
  expect(screen.getByRole("status").textContent).toBe("builder-3 stopped.");
  rerender(<AgentPanel {...props} pane={pane("builder-3", { state: "exited", live: false, can_return: true })} />);
  expect(screen.getByRole("status").textContent).toBe("builder-3 stopped. Bring back"); // said once
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Bring back" })); });
  expect(b.teamBringBack).toHaveBeenCalledExactlyOnceWith("shop", "builder-3");
  expect(b.agentRestart).not.toHaveBeenCalled();
});

test("the ••• menu's stop sheet names the Board card that waits for the agent's question", async () => {
  await show(pane("planner", { state: "asking", fix: { id: "q", text: "Go?", buttons: [] }, holds: "Add retry metrics to the dashboard" }), { panes: [pane("planner"), pane("builder-1")] });
  fireEvent.click(screen.getByRole("button", { name: "More for planner" }));
  fireEvent.click(screen.getByRole("menuitem", { name: /^Stop planner/ }));
  expect(screen.getByRole("dialog", { name: "Stop planner?" }).textContent).toContain("Its copy and changes stay, ready to review. Its question stays until you bring planner back, and “Add retry metrics to the dashboard” is not handed out. The other agents keep working.");
});

test("a refused Bring back says why and can be tried again", async () => {
  b.teamBringBack.mockRejectedValue(new Error("planner's copy is gone."));
  await show(pane("planner", { state: "exited", live: false, can_return: true }));
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Bring back" })); });
  expect(screen.getByRole("alert").textContent).toBe("planner's copy is gone.");
  expect(screen.getByRole("button", { name: "Bring back" })).toBeEnabled();
});

test.each([
  ["stopped", "Done: builder-2 runs in Assieme, and its Terminal session has stopped"],
  ["starting", "In progress: builder-2 is still starting. Its Terminal session stops once it runs"],
  ["asks", "Needs you: builder-2 has a question for you first. Its Terminal session stops once you answer"],
  ["kept", "Note: builder-2 runs in Assieme. Its old session couldn’t be identified and may still run; close it yourself"],
  [undefined, "Done: builder-2 runs in Assieme. Assieme can now answer and fix it"], // an older service doesn't say
] as const)("bringing an outside agent in: its old session %s", async (old, said) => {
  let answer: (v: object) => void = () => {};
  b.agentBringIn.mockReturnValue(new Promise((r) => { answer = r; }));
  const onNotice = vi.fn();
  const { props, unmount } = await show(pane("builder", { reachable: false }), { watchOnly: true, onNotice });
  fireEvent.click(screen.getByRole("button", { name: "Bring it into Assieme" }));
  const card = screen.getByTestId("card");
  expect(card.textContent).toMatch(/Assieme starts a new builder in its own copy, with the same task, conversation and unsaved edits\. The Terminal session\s+stops once the new builder runs\./);
  expect(card.textContent).toContain("Starting builder in Assieme…");
  await act(async () => answer({ team: "shop", role: "builder-2", old }));
  expect(b.agentBringIn).toHaveBeenCalledExactlyOnceWith("builder");
  expect(card.querySelector(".ui-check")!.textContent).toBe(said);
  expect(props.onChanged).toHaveBeenCalled();
  expect(onNotice).not.toHaveBeenCalled();
  unmount(); // the new agent takes its row: only what is left to do is said on
  const left = old && old !== "stopped";
  expect(onNotice).toHaveBeenCalledTimes(left ? 1 : 0);
  if (!left) return;
  const notice = onNotice.mock.calls[0][0];
  expect(notice.props.ms).toBe(old === "kept" ? 0 : undefined); // only what the person has to do stays
  expect(render(notice).container.textContent).toContain(said.replace(/^[^:]+: /, ""));
});

test("an outside agent that can't be brought in says why, and Try again asks again", async () => {
  b.agentBringIn.mockRejectedValueOnce(new Error("The folder is in the middle of a merge.")).mockResolvedValue({ team: "shop", role: "builder", old: "stopped" });
  await show(pane("builder", { reachable: false }), { watchOnly: true });
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Bring it into Assieme" })); });
  expect(screen.getByTestId("card").textContent).toContain("Assieme couldn’t start its builder; the Terminal session still runs. Try again");
  expect(screen.getByTestId("card").textContent).toContain("The folder is in the middle of a merge.");
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Try again" })); });
  expect(screen.getByTestId("card").textContent).toContain("builder runs in Assieme, and its Terminal session has stopped");
});

test("Open full size hides the list, and Show the list brings it back", async () => {
  const { props, rerender } = await show(pane("builder-3"));
  fireEvent.click(screen.getByRole("button", { name: "Open full size" }));
  expect(props.onFullSize).toHaveBeenCalledWith(true);
  rerender(<AgentPanel {...props} full />);
  fireEvent.click(screen.getByRole("button", { name: "Show the list" }));
  expect(props.onFullSize).toHaveBeenLastCalledWith(false);
});

const STUCK_FIX = { id: "s-2", text: "Its test run is hung", buttons: [{ id: "rerun", label: "Tell it to stop and rerun", kind: "action" as const },
  { id: "r", label: "Reply", kind: "reply" as const }] };

test("a Needs you card gives its reason in one line, and Not a problem closes it as the owner's label", async () => {
  b.needsDismiss.mockResolvedValue({ ok: true, detail: "" });
  const { props } = await show(pane("builder-2", { state: "stuck", since_s: 720, detail: "Its test run has been silent for 12 min", fix: STUCK_FIX,
    why: "`cargo test --workspace` runs in the background with no output and no CPU since 14:20.", key: "stuck|1765460400" }));
  const card = screen.getByTestId("card");
  expect(label()).toBe("builder-2 looks stuck · 12 min");
  expect(within(card).getByText("Its test run has been silent for 12 min.")).toBeInTheDocument();
  const why = card.querySelector(".card-why")!;
  expect(why.textContent).toBe("Why: cargo test --workspace runs in the background with no output and no CPU since 14:20.");
  expect(why.querySelector("code")?.textContent).toBe("cargo test --workspace");
  expect(within(card).getByRole("button", { name: "Tell it to stop and rerun" })).toBeInTheDocument();
  await act(async () => { fireEvent.click(within(card).getByRole("button", { name: "Not a problem" })); });
  expect(b.needsDismiss).toHaveBeenCalledWith("shop", "builder-2", "stuck|1765460400");
  expect(props.onChanged).toHaveBeenCalled();
});

const CAUSE = "can’t build: the sandbox blocks Zig’s cache and temporary files";
const blocked = (role: string, cause = CAUSE) => pane(role, { agent: "codex", state: "stuck", since_s: 600, cause, key: `k-${role}`,
  fix: { id: `f-${role}`, text: "Refused", buttons: [{ id: `try-${role}`, label: "Ask it to try another way", kind: "action" }, { id: "r", label: "Reply", kind: "reply" }] } });

test("agents stopped by one cause share one card: one answer and one reply go to all of them", async () => {
  b.agentHint.mockResolvedValue({ ok: true, detail: "", at: "14:40" });
  b.needsDismiss.mockResolvedValue({ ok: true, detail: "" });
  const panes = [blocked("codex-1"), blocked("codex-2"), blocked("codex-3"), pane("builder")];
  await show(panes[0], { panes });
  const card = screen.getByTestId("card");
  expect(label()).toMatch(/^3 agents stopped for one reason · since \d\d:\d\d$/);
  expect(within(card).getByText("3 Codex agents can’t build: the sandbox blocks Zig’s cache and temporary files.")).toBeInTheDocument();
  expect(card.querySelector(".card-sub")!.textContent).toBe("codex-1, codex-2 and codex-3 each stopped the same way. One answer goes to all three.");
  await act(async () => { fireEvent.click(within(card).getByRole("button", { name: "Ask it to try another way" })); });
  expect(b.paneAct.mock.calls.map((c) => c[0])).toEqual(["codex-1", "codex-2", "codex-3"].map((r) => ({ team: "shop", role: r, fix: `f-${r}`, button: `try-${r}` })));
  expect(within(card).getByText(/Sent “Ask it to try another way” to all three/)).toBeInTheDocument();
  fireEvent.click(within(card).getByRole("button", { name: "Write one reply to all three" }));
  const field = within(card).getByRole("textbox");
  fireEvent.change(field, { target: { value: "Build outside the sandbox" } });
  await act(async () => { fireEvent.keyDown(field, { key: "Enter" }); });
  expect(b.agentHint.mock.calls).toEqual(["codex-1", "codex-2", "codex-3"].map((r) => ["shop", r, "Build outside the sandbox"]));
  expect(within(card).getByText("Sent your reply to all three at 14:40.")).toBeInTheDocument();
  await act(async () => { fireEvent.click(within(card).getByRole("button", { name: "Not a problem" })); });
  expect(b.needsDismiss.mock.calls).toEqual(["codex-1", "codex-2", "codex-3"].map((r) => ["shop", r, `k-${r}`]));
});

test("different causes, or a cause alone, keep their own cards", async () => {
  const panes = [blocked("codex-1"), blocked("codex-2", "can’t run `npm install`: no network")];
  await show(panes[0], { panes });
  expect(label()).toBe("codex-1 looks stuck · 10 min");
});

test("a plan near its limit names the agents on it and moves their work to Claude Code", async () => {
  localStorage.clear();
  b.teamMoveKind.mockResolvedValue({ ok: true, detail: "" });
  const resets = new Date(2026, 11, 11, 17, 0).getTime() / 1000;
  const panes = [pane("codex-1", { agent: "codex" }), pane("codex-2", { agent: "codex" }), pane("builder")];
  const limits = { codex: { used: 82, reached: false, resets_at: resets, per_hour: 24 } };
  const { props } = await show(panes[0], { panes, limits });
  const card = screen.getByTestId("usage");
  expect(within(card).getByText("Codex plan at 82% · resets at 17:00")).toBeInTheDocument();
  expect(within(card).getByText("2 agents on the Codex plan may stop mid-change.")).toBeInTheDocument();
  expect(card.querySelector(".card-sub")!.textContent).toBe("codex-1 and codex-2 use it. At today’s rate it runs out in about 45 min.");
  await act(async () => { fireEvent.click(within(card).getByRole("button", { name: "Move remaining work to Claude Code" })); });
  expect(b.teamMoveKind).toHaveBeenCalledWith("shop", "codex");
  expect(props.onChanged).toHaveBeenCalled();
  cleanup();
  await show(panes[0], { panes, limits });
  fireEvent.click(within(screen.getByTestId("usage")).getByRole("button", { name: "Keep going on Codex" }));
  expect(screen.queryByTestId("usage")).toBeNull();
  cleanup();
  await show(panes[2], { panes, limits }); // a Claude Code agent: not on that plan
  expect(screen.queryByTestId("usage")).toBeNull();
  cleanup();
  await show(panes[0], { panes, limits: { codex: { used: 100, reached: true, resets_at: resets + 1 } } });
  expect(screen.queryByTestId("usage")).toBeNull();
});

test("no field under the terminal: focusTell puts the cursor in the terminal, again on each change", async () => {
  term.inputs = true;
  const input = () => screen.getByLabelText("Terminal input");
  const r = await show(pane("builder-3"));
  expect(screen.queryByRole("textbox", { name: "Tell builder-3" })).toBeNull();
  expect(document.activeElement).not.toBe(input());
  r.rerender(<AgentPanel {...r.props} focusTell={1} />);
  expect(document.activeElement).toBe(input());
  input().blur();
  r.rerender(<AgentPanel {...r.props} focusTell={2} />);
  expect(document.activeElement).toBe(input());
  cleanup();
  await show(pane("builder-3"), { focusTell: 3 }); // chosen from the menu: the panel is new
  expect(document.activeElement).toBe(input());
});

test("focusTell opens an agent that asks at its question", async () => {
  await show(pane("builder-3", { state: "asking", fix: Q("Flag or main?") }), { focusTell: 1 });
  const focused = document.activeElement as HTMLElement;
  expect(focused).toBe(screen.getByTestId("card"));
  expect(focused.textContent).toContain("Flag or main?");
});

test("what it did sets the program in code and leaves named steps plain", async () => {
  b.agentDetail.mockResolvedValue(DETAIL({ recent: [{ at: "14:11", text: "Ran git 4 times" }, { at: "14:12", text: "Ran the tests: 708 passed" },
    { at: "14:13", text: "Committed" }] }));
  await show(pane("builder-3"));
  const did = steps();
  expect([...did.querySelectorAll("code")].map((c) => c.textContent)).toEqual(["git"]);
  expect(did.textContent).toContain("Ran git 4 times");
  expect(did.textContent).toContain("Ran the tests: 708 passed");
});

const HELD = "Held: goes in once the prompt is empty.";
const heldReply = { ok: true, detail: HELD, at: "14:36", waiting: true };
const WAITS = { notes: [{ from: "builder-1", text: "Tests pass", at: "14:02" }], brief: false };

test.each([false, true])("a message that waits has its bar under the terminal, in its frame (full size: %s)", async (full) => {
  const { container } = await show(pane("planner", { waiting: WAITS }), { full });
  const bar = screen.getByText("It goes in when you send or clear your text.");
  const frame = container.querySelector(".ui-terminal")!;
  expect(frame.contains(bar)).toBe(true);
  expect(screen.getByTestId("xterm").compareDocumentPosition(bar) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
});

test("what ⌘⇧M delivered shows under the terminal, also when no message waits any more; another agent's does not", async () => {
  const done = { team: "shop", role: "planner", busy: false, line: "Delivered at 14:32.", detail: "" };
  const { container, props, rerender } = await show(pane("planner"), { delivery: { deliver: vi.fn(), busy: false, done } });
  expect(container.querySelector(".ui-terminal")!.contains(screen.getByText("Delivered at 14:32."))).toBe(true);
  rerender(<AgentPanel {...props} pane={pane("tester")} />);
  await flush();
  expect(screen.queryByText("Delivered at 14:32.")).toBeNull();
});

test("no bar for an agent outside Assieme's terminals, or when no message waits", async () => {
  await show(pane("planner", { reachable: false, waiting: WAITS }), { watchOnly: true });
  expect(screen.queryByText(/It goes in when/)).toBeNull();
  cleanup();
  await show(pane("planner"));
  expect(screen.queryByText(/It goes in when/)).toBeNull();
});

test("a brief that waits for unsent text has the bar, and no line that it is still to come", async () => {
  await show(pane("planner", { state: "idle", briefed: false, brief_coming: true, waiting: { notes: [], brief: true } }));
  expect(screen.getByText(/first instructions are waiting/)).toBeInTheDocument();
  expect(screen.queryByText(/had its brief/)).toBeNull();
});

test("messages shown for one agent are closed on the next one", async () => {
  const { props, rerender } = await show(pane("planner", { waiting: WAITS }));
  fireEvent.click(screen.getByRole("button", { name: "Show message" }));
  expect(screen.getByText("Tests pass")).toBeInTheDocument();
  rerender(<AgentPanel {...props} pane={pane("tester", { waiting: WAITS })} />);
  await flush();
  expect(screen.getByRole("button", { name: "Show message" })).toHaveAttribute("aria-expanded", "false");
});

test("a hint behind unsent text says it is held, not that the agent works again", async () => {
  b.agentHint.mockResolvedValue(heldReply);
  await show(pane("builder-3", { state: "idle", fix: PAUSE, paused_by_fix: true }));
  fireEvent.click(screen.getByRole("button", { name: "Give it a hint" }));
  fireEvent.change(screen.getByLabelText("A hint for builder-3"), { target: { value: "Run it alone" } });
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Send and resume" })); });
  expect(screen.getByRole("status").textContent).toBe(HELD);
  expect(screen.queryByText(/working again/)).toBeNull();
});

test.each([["its card", []], ["Assieme's card", [fixRow("builder-3", "checking", "14:22")]]])("a reply on %s behind unsent text says it is held", async (_, fixes) => {
  b.agentHint.mockResolvedValue(heldReply);
  await show(pane("builder-3", { state: "stuck", since_s: 300, fix: STUCK_FIX }), { fixes });
  fireEvent.click(screen.getByRole("button", { name: "Write a reply" }));
  const field = screen.getByRole("textbox", { name: "A reply to builder-3" });
  fireEvent.change(field, { target: { value: "Go on" } });
  await act(async () => { fireEvent.keyDown(field, { key: "Enter" }); });
  expect(screen.getByRole("status").textContent).toBe(HELD);
  expect(screen.queryByText(/Sent your reply/)).toBeNull();
});

test("the header's flag marks the agent for follow-up, and shows its key", async () => {
  const toggle = vi.fn();
  const { rerender, props } = await show(pane("builder-3"), { mark: { on: false, toggle } });
  const flag = screen.getByRole("button", { name: "Mark builder-3 for follow-up" });
  expect(flag.getAttribute("aria-pressed")).toBe("false");
  act(() => flag.focus());
  expect(screen.getByRole("tooltip").textContent).toBe("Mark for follow-up ⌘⇧L");
  fireEvent.click(flag);
  expect(toggle).toHaveBeenCalledTimes(1);
  rerender(<AgentPanel {...props} mark={{ on: true, toggle }} />);
  expect(flag.getAttribute("aria-pressed")).toBe("true");
  act(() => { flag.blur(); flag.focus(); });
  expect(screen.getByRole("tooltip").textContent).toBe("Remove the mark ⌘⇧L");
});

test("while typing goes to the terminal its frame has the ring and the way out, and the digits", async () => {
  term.inputs = true;
  const { props, rerender } = await show(pane("planner", { state: "asking", fix: Q("Go?") }));
  const said = () => [document.querySelector(".ui-terminal")!.classList.contains("focused"), !!screen.queryByText("⌘L to leave the terminal")];
  expect(said()).toEqual([false, false]);
  const input = () => screen.getByLabelText("Terminal input");
  act(() => input().focus());
  expect(said()).toEqual([true, true]);
  fireEvent.keyDown(input(), { key: "1" });
  expect(b.paneAct).not.toHaveBeenCalled(); // the digit is the terminal's
  act(() => screen.getByLabelText("Find in the terminal").focus());
  expect(said()).toEqual([false, false]);
  act(() => input().focus());
  act(() => input().blur());
  expect(said()).toEqual([false, false]);
  act(() => input().focus());
  term.inputs = false; // the terminal goes with the focus in it: no blur is heard
  rerender(<AgentPanel {...props} pane={pane("tester", { state: "asking", fix: Q("Go?") })} />);
  await flush();
  expect(said()).toEqual([false, false]);
});

test("no full size and no way out for a terminal in another window, until it is back", async () => {
  term.inputs = true;
  await show(pane("planner"));
  act(() => screen.getByLabelText("Terminal input").focus());
  expect(screen.getByText(/⌘L to leave/)).toBeInTheDocument();
  act(() => term.onElsewhere!(true));
  expect(screen.queryByText(/⌘L to leave/)).toBeNull();
  expect(screen.queryByRole("button", { name: "Open full size" })).toBeNull();
  act(() => term.onElsewhere!(false));
  expect(screen.getByText(/⌘L to leave/)).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Open full size" })).toBeInTheDocument();
});

test("an outside agent's terminal opens full size too", async () => {
  const { props } = await show(pane("builder", { reachable: false }), { watchOnly: true });
  fireEvent.click(screen.getByRole("button", { name: "Open full size" }));
  expect(props.onFullSize).toHaveBeenCalledWith(true);
  cleanup();
  term.inputs = true;
  await show(pane("builder", { reachable: false }), { watchOnly: true });
  act(() => screen.getByLabelText("Terminal input").focus());
  expect(screen.queryByText(/⌘L to leave/)).toBeNull(); // it is read only
  cleanup();
  await show(pane("builder", { reachable: false }), { watchOnly: true, alone: true }); // its own window has no list to make room from
  expect(screen.queryByRole("button", { name: "Open full size" })).toBeNull();
});

test("New instruction passes the plan warning by", async () => {
  const fix = { id: "p", text: "Still no progress.", ask: "assieme" as const, pause: { at: "14:32", of: "f1" },
    buttons: [{ id: "resume", label: "Resume without a hint", kind: "action" as const }] };
  await show(pane("codex-1", { agent: "codex", state: "idle", fix }), { focusTell: 1, limits: { codex: { used: 86, resets_at: 1, reached: false } } as never });
  expect(screen.getAllByTestId("card").length + document.querySelectorAll(".panel-usage .ui-card").length).toBeGreaterThan(1);
  expect(document.activeElement!.textContent).toContain("Still no progress.");
});

test("in its own window the panel's head is the top bar, and the terminal is the panel", async () => {
  const toggle = vi.fn();
  term.inputs = true;
  await show(pane("planner"), { team: "checkout-service", alone: true, mark: { on: false, toggle } });
  const bar = screen.getByRole("heading", { name: "planner" }).closest(".panel-bar")!;
  fireEvent.click(within(bar as HTMLElement).getByRole("button", { name: "Mark planner for follow-up" }));
  expect(toggle).toHaveBeenCalledTimes(1);
  act(() => screen.getByRole("button", { name: "Mark planner for follow-up" }).focus());
  expect(screen.getByRole("tooltip").textContent).toBe("Mark for follow-up"); // ⌘⇧L is the team window's
  expect(bar).toHaveAttribute("data-tauri-drag-region");
  expect(within(bar as HTMLElement).getByText("checkout-service")).toBeInTheDocument();
  expect(within(bar as HTMLElement).getByRole("button", { name: "More for planner" })).toBeInTheDocument();
  expect(screen.queryByText("Writes the backoff test")).toBeNull();
  expect(screen.queryByRole("region", { name: "What planner and Assieme did" })).toBeNull();
  for (const name of ["Open full size", "Show history", "Hide history"]) expect(screen.queryByRole("button", { name })).toBeNull();
  act(() => screen.getByLabelText("Terminal input").focus());
  expect(document.querySelector(".ui-terminal")).toHaveClass("focused");
  expect(screen.queryByText(/⌘L to leave/)).toBeNull();
  expect(term.own).toBe(true);
});

test("in its own window, which has no list, the card says how long the agent waits", async () => {
  await show(pane("planner", { state: "asking", since_s: 720, fix: Q("Go?"), holds: "Add retry metrics" }), { alone: true });
  expect(label()).toBe("Asking you for 12 min, holding up “Add retry metrics”");
});

test("in its own window the whole top bar moves the window, not only the gaps between its parts", async () => {
  await show(pane("planner"), { team: "checkout-service", alone: true });
  const bar = screen.getByRole("heading", { name: "planner" }).closest(".panel-bar") as HTMLElement;
  // Tauri moves the window only when the pressed element itself carries the attribute; the team name fills the bar.
  for (const part of [within(bar).getByRole("heading", { name: "planner" }), within(bar).getByText("checkout-service"), bar.querySelector("img")!])
    expect(part).toHaveAttribute("data-tauri-drag-region");
});

test("a permission request: no numbers, no digit answers it, and Don't allow stands beside Allow once", async () => {
  const fix = { id: "perm", text: "Run `npm install`?", ask: "permission" as const, buttons: [
    { id: "allow", label: "Allow once", kind: "answer" as const }, { id: "deny", label: "Don’t allow", kind: "deny" as const },
    { id: "r", label: "Reply", kind: "reply" as const }] };
  await show(pane("builder-1", { state: "asking", fix, key: "k1" }));
  const card = screen.getByTestId("card");
  expect(within(card).getByRole("button", { name: "Allow once" }).textContent).toBe("Allow once");
  await act(async () => { fireEvent.keyDown(window, { key: "1" }); });
  expect(b.paneAct).not.toHaveBeenCalled();
  expect(within(card).queryByRole("button", { name: "Not a problem" })).toBeNull();
  const buttons = [...card.querySelectorAll(".ui-card-actions button")].map((x) => x.textContent || x.getAttribute("aria-label"));
  expect(buttons).toEqual(["Allow once", "Don’t allow", "Write a reply"]);
  await act(async () => { fireEvent.click(within(card).getByRole("button", { name: "Don’t allow" })); });
  expect(b.paneAct).toHaveBeenCalledWith({ team: "shop", role: "builder-1", fix: "perm", button: "deny" });
});

test("Assieme's own card answers no digit either", async () => {
  await show(pane("builder-3", { state: "stuck", fix: { ...PAUSE } }));
  await act(async () => { fireEvent.keyDown(window, { key: "1" }); fireEvent.keyDown(window, { key: "2" }); });
  expect(b.paneAct).not.toHaveBeenCalled();
  expect(b.agentHint).not.toHaveBeenCalled();
});

test("a digit typed in a field stays text: it answers no question", async () => {
  await show(pane("planner", { state: "asking", fix: Q("Go?") }));
  const field = document.body.appendChild(document.createElement("input"));
  field.focus();
  await act(async () => { fireEvent.keyDown(field, { key: "1" }); });
  expect(b.paneAct).not.toHaveBeenCalled();
});

test("the sent Notice: it waits while pointed at, and Escape closes it without bringing the question back", async () => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  try {
    await show(pane("planner", { state: "asking", fix: Q("Go?") }));
    await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Behind a flag" })); });
    const notice = document.querySelector(".notice")!;
    fireEvent.mouseEnter(notice);
    await act(async () => { vi.advanceTimersByTime(60_000); });
    expect(document.querySelector(".notice")).not.toBeNull(); // held while pointed at
    fireEvent.keyDown(notice, { key: "Escape" });
    expect(document.querySelector(".notice")).toBeNull();
    expect(screen.queryByTestId("card")).toBeNull(); // still answered
  } finally {
    vi.useRealTimers();
  }
});

test("in a narrow window the history takes the terminal's place, and keys wrap", async () => {
  const style = document.createElement("style");
  style.textContent = uiCss + panelCss;
  document.head.append(style);
  const win = document.body.appendChild(document.createElement("div"));
  win.className = "window";
  win.setAttribute("data-narrow", "");
  try {
    const props = { team: "shop", pane: pane("planner", { state: "asking", fix: Q("Go?") }), fixes: [fixRow("planner", "fixed", "14:02")], narrow: true,
      failed: null, review: null, delivery: { deliver: vi.fn(), busy: false, done: null }, onReview: vi.fn(), onChanged: vi.fn(), onFullSize: vi.fn() };
    const { rerender } = render(<AgentPanel {...props} />, { container: win });
    await flush();
    const terminal = screen.getByTestId("xterm");
    const place = document.querySelector<HTMLElement>(".panel-term")!;
    const inPlace = () => [getComputedStyle(place).display !== "none", !!screen.queryByRole("region", { name: "What planner and Assieme did" })];
    const openHistory = () => fireEvent.click(screen.getByRole("button", { name: "Show history" }));
    expect(inPlace()).toEqual([true, false]); // opens at its terminal, whatever was chosen in a wide window
    openHistory();
    expect(inPlace()).toEqual([false, true]);
    expect(screen.getByTestId("xterm")).toBe(terminal); // still the same one
    fireEvent.click(screen.getByRole("button", { name: "Hide history" }));
    expect(inPlace()).toEqual([true, false]);
    openHistory();
    fireEvent.click(screen.getByRole("button", { name: "Write a reply" })); // answered in the terminal
    expect(inPlace()).toEqual([true, false]);
    expect(document.activeElement).toBe(place);
    openHistory();
    rerender(<AgentPanel {...props} pane={pane("planner")} focusTell={1} />);
    expect(inPlace()).toEqual([true, false]);
    expect(document.activeElement).toBe(place);
    expect(localStorage.getItem("assieme.history")).toBe("1"); // the wide window's choice stays
    rerender(<AgentPanel {...props} />);
    expect(getComputedStyle(document.querySelector(".ui-card-actions")!).flexWrap).toBe("wrap");
    expect(getComputedStyle(document.querySelector(".ui-card-actions > .card-buttons")!).display).toBe("contents"); // its keys wrap in that row
  } finally {
    style.remove();
    win.remove();
  }
});

test("the budget pause: Allow N more, then Keep paused in ivory, no reply, no digits, and the card is where New instruction lands", async () => {
  const fix = { id: "budget:shop", text: "shop reached today’s limit of 2M tokens.", ask: "assieme" as const, budget: "*", limit: 2_000_000, detail: "Today: 2.1M", buttons: [
    { id: "allow", label: "Allow 1M more", kind: "budget" as const },
    { id: "keep", label: "Keep paused", kind: "keep" as const, recommended: true }] };
  await show(pane("builder-1", { state: "idle", fix, key: "k" }), { focusTell: 1 });
  const card = screen.getByTestId("card");
  expect(document.activeElement).toBe(card);
  const keys = within(card).getAllByRole("button");
  expect(keys.map((k) => k.textContent)).toEqual(["Allow 1M more", "Keep paused"]);
  expect(keys[0].className).not.toMatch(/primary/);
  expect(keys[1].className).toMatch(/primary/);
  expect(card.textContent).not.toContain("2.1M");
  expect(card.textContent).not.toContain("Recommended by the agent");
  await act(async () => { fireEvent.keyDown(window, { key: "1" }); });
  expect(b.paneAct).not.toHaveBeenCalled();
});

test("an agent that waits for a sign-in says so and offers it; one that waits for Docker only says so", async () => {
  const { rerender, props } = await show(pane("reviewer", { agent: "codex", address: "", live: false }), { waitsFor: { kind: "signin", agent: "codex" } });
  const card = screen.getByTestId("card");
  within(card).getByText("Waiting to start");
  within(card).getByText("Starts once Codex is signed in.");
  within(card).getByRole("button", { name: "Sign in to Codex" });
  within(card).getByRole("button", { name: "Remove agent…" });
  rerender(<AgentPanel {...props} waitsFor={{ kind: "docker" }} />);
  within(screen.getByTestId("card")).getByText("Starts once Docker is running and its container is built.");
  expect(screen.queryByRole("button", { name: /Sign in/ })).toBeNull();
});

test("a fix that asks first names Assieme, not a stuck agent, and shows the problem", async () => {
  await show(pane("dev", { state: "idle", since_s: 60, detail: "Finished", asks_fix: true, key: "idle|1",
    fix: { id: "f", text: "dev’s messages to lead bring no new work", buttons: [{ id: "hold", label: "Hold them", kind: "action" }] } }));
  const card = screen.getByTestId("card");
  within(card).getByText("Assieme asks before it fixes this");
  within(card).getByText("dev’s messages to lead bring no new work");
  within(card).getByRole("button", { name: /Hold them/ });
  within(card).getByRole("button", { name: "Not a problem" });
});

test("an unsent reply and an unsent hint are there again after another agent was open", async () => {
  const stuck = pane("builder-3", { state: "stuck", fix: STUCK });
  const paused = pane("builder-3", { state: "idle", fix: PAUSE, paused_by_fix: true });
  await show(stuck);
  writeReply();
  fireEvent.change(replyField()!, { target: { value: "Try the mock" } });
  cleanup();
  await show(pane("tester", { state: "stuck", fix: STUCK }));
  expect(screen.queryByLabelText(/^A reply to/)).toBeNull();
  cleanup();
  await show(stuck);
  expect(replyField()!.value).toBe("Try the mock");
  expect(replyField()).not.toHaveFocus(); // a Return meant for the list would send it
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  cleanup();
  await show(paused);
  fireEvent.click(screen.getByRole("button", { name: "Give it a hint" }));
  fireEvent.change(screen.getByLabelText("A hint for builder-3"), { target: { value: "Run it alone" } });
  cleanup();
  await show(pane("builder-3", { state: "asking", fix: Q("Which file?") })); // never over a question that came since
  expect(screen.queryByLabelText("A hint for builder-3")).toBeNull();
  cleanup();
  await show(paused);
  expect(screen.getByLabelText("A hint for builder-3")).toHaveValue("Run it alone");
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect(screen.getByRole("button", { name: "Give it a hint" })).toBeInTheDocument();
});

test.each(["kept", "asks", "refused"])("an outside agent whose card has gone before the answer: the notice still says it (%s)", async (how) => {
  let end = { ok: (_: object) => {}, no: (_: Error) => {} };
  b.agentBringIn.mockReturnValue(new Promise((ok, no) => { end = { ok, no }; }));
  const onNotice = vi.fn();
  const { unmount } = await show(pane("builder", { reachable: false }), { watchOnly: true, onNotice });
  fireEvent.click(screen.getByRole("button", { name: "Bring it into Assieme" }));
  unmount();
  expect(onNotice).not.toHaveBeenCalled();
  await act(async () => (how !== "refused" ? end.ok({ team: "shop", role: "builder-2", old: how }) : end.no(new Error("builder didn't start."))));
  expect(onNotice).toHaveBeenCalledTimes(1);
  expect(render(onNotice.mock.calls[0][0]).container.textContent).toContain(how === "kept"
    ? "builder-2 runs in Assieme. Its old session couldn’t be identified and may still run; close it yourself"
    : how === "asks" ? "builder-2 has a question for you first. Its Terminal session stops once you answer"
    : "Assieme couldn’t start its builder; the Terminal session still runs. builder didn't start.");
});

test("a stop that answers after the agent has exited is said once", async () => {
  let done = (_: object) => {};
  b.agentStop.mockReturnValue(new Promise((r) => { done = r; }));
  const { rerender, props } = await show(pane("builder-3"));
  fireEvent.click(screen.getByRole("button", { name: "More for builder-3" }));
  fireEvent.click(screen.getByRole("menuitem", { name: /^Stop builder-3/ }));
  fireEvent.click(screen.getByRole("button", { name: "Stop builder-3" }));
  rerender(<AgentPanel {...props} pane={pane("builder-3", { state: "exited", live: false, can_return: true })} />);
  await act(async () => done({ ok: true, detail: "" }));
  expect(screen.getAllByText(/stopped\./)).toHaveLength(1);
});

test("coming back to an outside agent that is being brought in shows it still starting, and asks the service only once", async () => {
  let done = (_: object) => {};
  b.agentBringIn.mockReturnValue(new Promise((r) => { done = r; }));
  const { unmount } = await show(pane("builder", { reachable: false }), { watchOnly: true });
  fireEvent.click(screen.getByRole("button", { name: "Bring it into Assieme" }));
  unmount();
  await show(pane("builder", { reachable: false }), { watchOnly: true });
  expect(screen.getByTestId("card").textContent).toContain("Starting builder in Assieme…");
  expect(screen.queryByRole("button", { name: "Bring it into Assieme" })).toBeNull();
  await act(async () => done({ team: "shop", role: "builder", old: "stopped" }));
  expect(screen.getByTestId("card").textContent).toContain("builder runs in Assieme, and its Terminal session has stopped");
  expect(b.agentBringIn).toHaveBeenCalledTimes(1);
});
