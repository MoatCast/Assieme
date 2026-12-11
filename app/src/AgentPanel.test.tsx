import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { AgentDetail, Pane } from "./bridge";
import { Q, fixRow, pane, waitingFor } from "./windowFixtures";

const b = vi.hoisted(() => ({ agentDetail: vi.fn(), agentWork: vi.fn(), paneAct: vi.fn(), agentRestart: vi.fn(), agentRemove: vi.fn(), agentStop: vi.fn(),
  agentHint: vi.fn(), fixStop: vi.fn(), answerUndo: vi.fn(), agentSignin: vi.fn(), signinOutcome: vi.fn(), agentBringIn: vi.fn(), heldSendNow: vi.fn(),
  openLink: vi.fn(), activityUndo: vi.fn() }));
vi.mock("./bridge", () => b);
vi.mock("./Terminal", () => ({ default: () => <div data-testid="xterm" /> }));
vi.mock("./AgentDetail", async (orig) => ({ ...(await orig<object>()),
  default: ({ role }: { role: string }) => <div data-testid="agent-settings">{role} settings</div> }));
const preview = vi.hoisted(() => ({ current: null as null | { state: string; url: string } }));
const pv = vi.hoisted(() => ({ start: vi.fn(), stop: vi.fn() }));
vi.mock("./Preview", () => ({
  usePreviews: () => ({ of: () => preview.current, start: pv.start, stop: pv.stop, busy: false, sheet: null }),
  host: (p: { url: string }) => p.url.replace(/^https?:\/\//, ""),
}));

import AgentPanel from "./AgentPanel";

const DETAIL = (over: Partial<AgentDetail> = {}): AgentDetail => ({
  role: "builder-3", cli: "claude", job: "writes the backoff test", state: "working", since_s: 60, detail: "", fix: null, reachable: true,
  command: null, memory: { pct: 40, amber: false }, recent: [{ at: "14:11", text: "Edited test_retry.py" }], wakers: [{ role: "planner", count: 2 }],
  empty_wakes: 0, ...over,
});

const flush = () => act(async () => {});
const show = async (p: Pane, over: Partial<Parameters<typeof AgentPanel>[0]> = {}) => {
  const props = { team: "shop", pane: p, fixes: [], waiters: [], failed: null, review: null, onReview: vi.fn(), onChanged: vi.fn(), onFullSize: vi.fn(), ...over };
  const r = render(<AgentPanel {...props} />);
  await flush();
  return { ...r, props };
};

beforeEach(() => {
  vi.resetAllMocks();
  b.agentDetail.mockResolvedValue(DETAIL());
  b.agentWork.mockResolvedValue({ task: null, part: null, summary: null, finished_at: "14:20" });
  b.paneAct.mockResolvedValue({ ok: true, detail: "" });
  b.agentRestart.mockResolvedValue({ ok: true, detail: "" });
  b.agentRemove.mockResolvedValue({ ok: true, detail: "" });
  preview.current = null;
});
afterEach(cleanup);

test("the header names the agent, its kind and its job; its board card replaces the job", async () => {
  await show(pane("builder-3"));
  expect(screen.getByRole("heading", { name: "builder-3" })).toBeTruthy();
  expect(screen.getByText("Claude Code: writes the backoff test")).toBeTruthy();
  cleanup();
  b.agentWork.mockResolvedValue({ task: "Retry with backoff", part: null, summary: null, finished_at: null });
  await show(pane("builder-3"));
  expect(screen.getByText("Claude Code: Retry with backoff")).toBeTruthy();
});

test("a question: who waits, the question, numbered answers and a reply link", async () => {
  await show(pane("planner", { state: "asking", since_s: 720, fix: Q("Ship the retry change behind a flag, or straight to main?") }),
    { waiters: ["builder-1", "reviewer"] });
  const card = screen.getByTestId("card");
  expect(within(card).getByText("Asking you for 12 min, holding up builder-1 and reviewer")).toBeTruthy();
  expect(within(card).getByText("“Ship the retry change behind a flag, or straight to main?”")).toBeTruthy();
  const [one, two] = [within(card).getByRole("button", { name: "Behind a flag" }), within(card).getByRole("button", { name: "To main" })];
  expect(one.className).toContain("primary");
  expect(two.className).toContain("secondary");
  expect(one.textContent).toBe("1Behind a flag");
  expect(within(card).getByRole("button", { name: "Write a reply" }).className).toContain("ui-text-action");
});

test("holding up names the agents waiting, else the board card's title, never its id", async () => {
  b.agentWork.mockResolvedValue({ task: "Retry with backoff", part: "10", summary: null, finished_at: null });
  await show(pane("codex-4", { state: "asking", since_s: 720, fix: Q("Go?") }));
  expect(within(screen.getByTestId("card")).getByText("Asking you for 12 min, holding up Retry with backoff")).toBeTruthy();
  cleanup();
  await show(pane("codex-4", { state: "asking", since_s: 720, fix: Q("Go?") }), { waiters: ["builder-1"] });
  expect(within(screen.getByTestId("card")).getByText("Asking you for 12 min, holding up builder-1")).toBeTruthy();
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
  expect(screen.getByRole("status").textContent).toBe("✓ Sent your reply at 14:36.");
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
  expect(screen.getByRole("status").textContent).toBe("✓ Sent your reply at 14:40.");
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
  expect(screen.getByText(/Sent your reply at 14:36/)).toBeTruthy();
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
  expect(screen.getByRole("status").textContent).toMatch(/^✓ Sent to planner at \d\d:\d\d: “Behind a flag”$/);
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
  expect(screen.getByTestId("card")).toBeTruthy();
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
  expect(screen.getByRole("status").textContent).toContain("✓ Sent to planner at 14:30: “Behind a flag”");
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

const PAUSE = { id: "fixpause:shop/builder-3", text: "No progress for 10 min after Assieme asked it to try another way.",
  detail: "Before the fix: test_retry_backoff still fails. 38K tokens used on it.", buttons: [
    { id: "hint", label: "Give it a hint", kind: "reply" as const }, { id: "resume", label: "Resume without a hint", kind: "action" as const }],
  pause: { at: "14:32", of: "f1" } };

test("paused after a fix: the measured failure, Give it a hint and Resume without a hint", async () => {
  await show(pane("builder-3", { state: "idle", fix: PAUSE, paused_by_fix: true }));
  const card = screen.getByTestId("card");
  expect(within(card).getByText("Paused by Assieme at 14:32: no progress after a suggestion")).toBeTruthy();
  expect(within(card).getByText(PAUSE.text)).toBeTruthy();
  expect(within(card).getByText(PAUSE.detail)).toBeTruthy();
  expect(within(card).getByRole("button", { name: "Give it a hint" }).className).toContain("primary");
  expect(within(card).getByRole("button", { name: "Resume without a hint" }).className).toContain("secondary");
  expect(within(card).queryByRole("button", { name: "Write a reply" })).toBeNull();
  await act(async () => { fireEvent.click(within(card).getByRole("button", { name: "Resume without a hint" })); });
  expect(b.paneAct).toHaveBeenCalledWith({ team: "shop", role: "builder-3", fix: "fixpause:shop/builder-3", button: "resume" });
});

test("the pause card names its rule and measurement", async () => {
  const card = async (reason: "nudge" | "high_tokens" | "keeps_acting", text: string, detail: string) => {
    const fix = { ...PAUSE, text, detail, pause: { at: "14:32", of: "f1", reason } };
    const { unmount } = await show(pane("builder-3", { state: "idle", fix, paused_by_fix: true }));
    const c = screen.getByTestId("card");
    const got = [c.querySelector(".card-who > span:last-child")?.textContent, c.querySelector(".card-big")?.textContent, c.querySelector(".card-sub")?.textContent];
    expect(within(c).getByRole("button", { name: "Resume without a hint" })).toBeTruthy();
    unmount();
    return got;
  };
  expect(await card("nudge", PAUSE.text, PAUSE.detail)).toEqual(
    ["Paused by Assieme at 14:32: no progress after a suggestion", PAUSE.text, PAUSE.detail]);
  const tokens = "Used 412k tokens over its last 20 steps, 3.4 times this repository’s usual rate.";
  const lost = "No progress was lost. Resume lets builder-3 carry on as it was; a hint tells it what to change first.";
  expect(await card("high_tokens", tokens, lost)).toEqual(["Paused by the High token use rule at 14:32", tokens, lost]);
  const blocked = "5 more commands after `npm install` failed: no network access.";
  const own = "builder-3 cannot fix this on its own. Give it a hint once the network is back, or resume it to let it try another way.";
  const [who, big] = await card("keeps_acting", blocked, own);
  expect(who).toBe("Paused by the Keeps acting when blocked rule at 14:32");
  expect(big).toBe("5 more commands after npm install failed: no network access.");
});

test("Give it a hint opens a field, sends the hint with agentHint and says it resumed", async () => {
  b.agentHint.mockResolvedValue({ ok: true, detail: "", at: "14:36" });
  const { props, rerender } = await show(pane("builder-3", { state: "idle", fix: PAUSE, paused_by_fix: true }));
  fireEvent.click(screen.getByRole("button", { name: "Give it a hint" }));
  const field = screen.getByLabelText("A hint for builder-3");
  expect((screen.getByRole("button", { name: "Send and resume" }) as HTMLButtonElement).disabled).toBe(true);
  fireEvent.change(field, { target: { value: "Run the failing test alone first" } });
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Send and resume" })); });
  expect(b.agentHint).toHaveBeenCalledWith("shop", "builder-3", "Run the failing test alone first");
  expect(props.onChanged).toHaveBeenCalled();
  expect(screen.getByRole("status").textContent).toBe("✓ Sent your hint at 14:36. builder-3 is working again");
  // A new question on the same agent is never hidden behind the hint's line.
  rerender(<AgentPanel {...props} pane={pane("builder-3", { state: "asking", fix: Q("Which file?") })} />);
  expect(screen.queryByText(/Sent your hint/)).toBeNull();
  expect(within(screen.getByTestId("card")).getByText("“Which file?”")).toBeTruthy();
});

test("a failed start: the reason, then Try again and Remove agent", async () => {
  const { props } = await show(pane("builder-4", { state: "exited" }), { failed: { reason: "The folder is missing." } });
  const card = screen.getByTestId("card");
  expect(within(card).getByText("Didn’t start")).toBeTruthy();
  expect(within(card).getByText("The folder is missing.")).toBeTruthy();
  expect(within(card).getByText("The rest of the team keeps working.")).toBeTruthy();
  await act(async () => { fireEvent.click(within(card).getByRole("button", { name: "Try again" })); });
  expect(b.agentRestart).toHaveBeenCalledWith("shop", "builder-4");
  fireEvent.click(within(card).getByRole("button", { name: "Remove agent" }));
  expect(b.agentRemove).not.toHaveBeenCalled(); // it asks first
  expect(screen.getByRole("dialog", { name: "Remove builder-4 from the team?" }).textContent).toContain("Its copy and changes stay.");
  fireEvent.click(screen.getByRole("button", { name: "Keep it" }));
  fireEvent.click(within(card).getByRole("button", { name: "Remove agent" }));
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Remove" })); });
  expect(b.agentRemove).toHaveBeenCalledWith("shop", "builder-4");
  expect(props.onChanged).toHaveBeenCalled();
});

test("a stopped agent says so, with Start again", async () => { // bug 18, Paper "After stopping planner"
  await show(pane("builder-4", { state: "exited" }));
  expect(screen.getByRole("status").textContent).toBe("builder-4 stopped. Start again");
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Start again" })); });
  expect(b.agentRestart).toHaveBeenCalledWith("shop", "builder-4");
});

test("a failed start for a missing sign-in offers Sign in to that agent, not Try again", async () => {
  await show(pane("builder-4", { state: "exited", agent: "codex" }), { failed: { reason: "Codex isn't signed in on this Mac." } });
  const card = screen.getByTestId("card");
  expect(within(card).getByRole("button", { name: "Sign in to Codex" })).toBeTruthy();
  expect(within(card).queryByRole("button", { name: "Try again" })).toBeNull();
  expect(card.textContent).toContain("Sign in, and builder-4 starts by itself. The rest of the team keeps working.");
});

test("while Assieme fixes it: a blue card with the steps, Stop the fix and no primary key", async () => {
  b.fixStop.mockResolvedValue({ ok: true, detail: "" });
  const { props } = await show(pane("builder-3", { state: "stuck" }),
    { fixes: [fixRow("builder-3", "checking", "14:22", { sent: "Try another way: run one test at a time." })] });
  const card = screen.getByTestId("card");
  expect(card.className).toContain("assieme");
  expect(within(card).getByText("Assieme is on it. Started on its own at 14:22")).toBeTruthy();
  expect(within(card).getByText("No progress for 9 min: the same test failed 4 times.")).toBeTruthy();
  for (const t of ["✓ No progress since 14:13", "✓ Asked it to try another way 14:22", "Checking until 14:32", "Fixed or Still stuck"])
    expect(card.textContent).toContain(t);
  expect(card.querySelector(".ui-key-primary")).toBeNull();
  fireEvent.click(within(card).getByRole("button", { name: "Show the message Assieme sent ›" }));
  expect(within(card).getByText("Try another way: run one test at a time.")).toBeTruthy();
  expect(within(card).getByRole("button", { name: "Write a reply" })).toBeTruthy();
  await act(async () => { fireEvent.click(within(card).getByRole("button", { name: "Stop the fix" })); });
  expect(b.fixStop).toHaveBeenCalledWith("shop", "builder-3");
  expect(props.onChanged).toHaveBeenCalled();
});

test("finished with work to review: Review changes and the preview controls", async () => {
  preview.current = { state: "running", url: "http://localhost:5173" };
  b.agentWork.mockResolvedValue({ task: null, part: null, summary: "Added backoff and its test.", finished_at: "14:20" });
  const { props } = await show(pane("tester", { state: "waiting", since_s: 540 }), { review: waitingFor("tester", 3) });
  const card = screen.getByTestId("card");
  expect(within(card).getByText("tester finished at 14:20 · Preview running at localhost:5173")).toBeTruthy();
  expect(within(card).getByText("Added backoff and its test.")).toBeTruthy();
  fireEvent.click(within(card).getByRole("button", { name: "Review changes" }));
  expect(props.onReview).toHaveBeenCalledWith("shop", "tester");
  fireEvent.click(within(card).getByRole("button", { name: "Stop preview" }));
  expect(pv.stop).toHaveBeenCalledWith("shop", "tester");
  fireEvent.click(within(card).getByRole("button", { name: "Open preview" }));
  expect(b.openLink).toHaveBeenCalledWith("http://localhost:5173");
});

test("finished without the agent's own words says how many changes are ready", async () => {
  await show(pane("tester", { state: "waiting", since_s: 540 }), { review: waitingFor("tester", 3) });
  expect(screen.getByText("3 changes are ready to review.")).toBeTruthy();
});

test("finished with no preview yet offers one", async () => {
  await show(pane("tester", { state: "waiting", since_s: 540 }), { review: waitingFor("tester", 1) });
  expect(screen.getByText("tester finished at 14:20")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Start preview" }));
  expect(pv.start).toHaveBeenCalledWith("shop", "tester");
});

test("what the agent did never lists Assieme's actions; Assieme's are under their own title", async () => {
  b.agentDetail.mockResolvedValue(DETAIL({ recent: [{ at: "14:11", text: "Edited test_retry.py" }] }));
  await show(pane("builder-3"), { fixes: [fixRow("builder-3", "fixed", "13:41", { title: "Asked builder-3 to try another way" })] });
  const did = screen.getByTestId("agent-did");
  expect(within(did).getByText("What builder-3 did")).toBeTruthy();
  expect(within(did).queryByText(/Assieme|try another way/)).toBeNull();
  const assieme = screen.getByTestId("assieme-did");
  expect(within(assieme).getByText("What Assieme did")).toBeTruthy();
  expect(within(assieme).getByText("✓ Fixed")).toBeTruthy();
});

test("what the agent did fills in before agent.work answers, and says it is loading until then (bug 49)", async () => {
  let detail: (d: AgentDetail) => void = () => {};
  b.agentDetail.mockReturnValue(new Promise<AgentDetail>((r) => { detail = r; }));
  b.agentWork.mockReturnValue(new Promise(() => {})); // never answers
  await show(pane("builder-3"));
  const did = screen.getByTestId("agent-did");
  expect(within(did).getByText("Loading…")).toBeTruthy();
  await act(async () => detail(DETAIL()));
  expect(within(did).getByText("test_retry.py")).toBeTruthy();
  expect(within(did).queryByText("Loading…")).toBeNull();
});

test("••• › Agent details opens the agent's settings only", async () => {
  await show(pane("builder-3"));
  fireEvent.click(screen.getByRole("button", { name: "More for builder-3" }));
  fireEvent.click(screen.getByRole("menuitem", { name: "Agent details" }));
  expect(screen.getByTestId("agent-settings").textContent).toBe("builder-3 settings");
});

test("Stop agent in the ••• menu says it stopped and offers Start again", async () => {
  b.agentStop.mockResolvedValue({ ok: true, detail: "" });
  await show(pane("builder-3"));
  fireEvent.click(screen.getByRole("button", { name: "More for builder-3" }));
  fireEvent.click(screen.getByRole("menuitem", { name: /^Stop builder-3/ }));
  expect(b.agentStop).not.toHaveBeenCalled();
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Stop builder-3" })); });
  expect(b.agentStop).toHaveBeenCalledWith("shop", "builder-3");
  expect(screen.getByRole("status").textContent).toContain("builder-3 stopped.");
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Start again" })); });
  expect(b.agentRestart).toHaveBeenCalledWith("shop", "builder-3");
});

test("Open full size hides the list", async () => {
  const { props } = await show(pane("builder-3"));
  fireEvent.click(screen.getByRole("button", { name: "Open full size ↗" }));
  expect(props.onFullSize).toHaveBeenCalledWith(true);
});
