import { act, cleanup, fireEvent, render, renderHook, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { Pane } from "./bridge";
import { MAP, Q, pane, starting, waitingFor } from "./test/fixtures/window";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);
type Props = { team: string; pane: Pane; alone?: boolean; failed: { reason: string; at: string | null } | null; waitsFor?: unknown; done?: boolean; queue?: unknown; mark?: { on: boolean; toggle: () => void }; onReview: (t: string, r: string) => void; onNotice?: (n: React.ReactNode) => void };
const seen = vi.hoisted(() => ({ props: null as Props | null }));
vi.mock("./AgentPanel", () => ({ default: (p: Props) => {
  seen.props = p;
  return <><p>{p.pane.fix?.text}</p><div data-testid="xterm" />
    <button type="button" onClick={() => p.onReview(p.team, p.pane.role)}>Review changes</button></>;
} }));

import AgentWindow from "./AgentWindow";
import { useMarks } from "./marks";
import { flush } from "./test/helpers";

const open = async () => {
  render(<AgentWindow team="checkout-service" agent="planner" />);
  await flush();
};

beforeEach(() => {
  vi.resetAllMocks();
  seen.props = null;
  b.reviewWaiting.mockResolvedValue([]);
  b.snapshot.mockResolvedValue({ starting: [] });
  b.windowOpen.mockResolvedValue(undefined);
  b.windowClose.mockResolvedValue(undefined);
});
afterEach(cleanup);

test("shows the agent's question and terminal", async () => {
  b.teamMap.mockResolvedValue(MAP({ team: "checkout-service", panes: [pane("planner", { state: "asking", fix: Q("Behind a flag, or to main?") })] }));
  await open();
  expect(screen.getByText("Behind a flag, or to main?")).toBeInTheDocument();
  expect(screen.getByTestId("xterm")).toBeInTheDocument();
  expect(seen.props!.alone).toBe(true);
  expect(seen.props!.queue).toBeUndefined();
});

test("the follow-up mark is the team's own: set here, it shows in the list, and the other way round", async () => {
  localStorage.clear();
  b.teamMap.mockResolvedValue(MAP({ team: "checkout-service", panes: [pane("planner")] }));
  const list = renderHook(() => useMarks("checkout-service"));
  await open();
  expect(seen.props!.mark!.on).toBe(false);
  act(() => seen.props!.mark!.toggle());
  expect(list.result.current.on).toEqual(["planner"]);
  expect(seen.props!.mark!.on).toBe(true);
  act(() => list.result.current.toggle("planner"));
  expect(seen.props!.mark!.on).toBe(false);
});

test("Review changes opens in a team window", async () => {
  b.teamMap.mockResolvedValue(MAP({ team: "checkout-service", panes: [pane("planner")] }));
  b.reviewWaiting.mockResolvedValue([waitingFor("planner", 2, "checkout-service")]);
  await open();
  fireEvent.click(screen.getByRole("button", { name: "Review changes" }));
  expect(b.windowOpen).toHaveBeenCalledWith({ team: "checkout-service", role: "planner", view: "review" });
});

test("an agent that left its team", async () => {
  let answer: (m: ReturnType<typeof MAP>) => void = () => {};
  b.teamMap.mockReturnValue(new Promise((r) => { answer = r; }));
  render(<AgentWindow team="checkout-service" agent="planner" />);
  await flush();
  expect(screen.getByText("Opening planner…")).toBeInTheDocument();
  expect(screen.queryByText(/is no longer in/)).toBeNull();
  await act(async () => answer(MAP({ team: "checkout-service", panes: [pane("builder-1")] })));
  await flush();
  expect(screen.getByText((_, e) => e?.tagName === "P" && e.textContent === "planner is no longer in checkout-service.")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Close window" }));
  expect(b.windowClose).toHaveBeenCalled();
});

test("an agent that didn't start says why", async () => {
  b.teamMap.mockResolvedValue(MAP({ team: "checkout-service", panes: [] }));
  b.snapshot.mockResolvedValue({ starting: [starting([{ role: "planner", state: "failed", detail: "The folder is missing." }], { team: "checkout-service", done: true })] });
  await open();
  await flush();
  expect(screen.queryByText(/is no longer in/)).toBeNull();
  expect(seen.props!.failed).toEqual({ reason: "The folder is missing.", at: null });
});

test("the service is away", async () => {
  b.teamMap.mockRejectedValue(new Error("cannot reach /x/brain.sock: refused"));
  await open();
  expect(screen.getByText("Reconnecting…")).toBeInTheDocument(); // Offline, before it offers the fix
});

test("a team whose data can't be read says why instead of opening without end", async () => {
  b.teamMap.mockRejectedValue(new Error("The team file is damaged."));
  await open();
  expect(screen.getByRole("alert").textContent).toBe("planner could not be opened: The team file is damaged.");
});

test("an agent that waits for a sign-in gets its Waiting to start card, for the coding agent it waits for", async () => {
  b.teamMap.mockResolvedValue(MAP({ team: "checkout-service", panes: [pane("builder-1")], waiting: [{ role: "planner", for: { kind: "signin", agent: "codex" } }] }));
  await open();
  expect(screen.queryByText(/is no longer in/)).toBeNull();
  expect(seen.props!.waitsFor).toEqual({ kind: "signin", agent: "codex" });
  expect(seen.props!.pane.agent).toBe("codex"); // its Sign in key signs in to this one
});

test("an agent that finished without a change counts as done, and one that works doesn't", async () => {
  b.teamMap.mockResolvedValue(MAP({ team: "checkout-service", panes: [pane("planner", { state: "idle" })] }));
  await open();
  expect(seen.props!.done).toBe(true);
  cleanup();
  b.teamMap.mockResolvedValue(MAP({ team: "checkout-service", panes: [pane("planner")] }));
  await open();
  expect(seen.props!.done).toBe(false);
});

test("a team whose machine is away says so above the agent, as in its team's window", async () => {
  b.teamMap.mockResolvedValue(MAP({ team: "checkout-service", panes: [pane("planner")], unreachable: { name: "Mac mini", target: "mini", state: "unreachable" } }));
  await open();
  expect(screen.getByText("Reconnecting to Mac mini…")).toBeInTheDocument();
  expect(seen.props!.pane.role).toBe("planner");
  fireEvent.click(screen.getByRole("button", { name: "Try now" }));
  await flush();
  expect(b.teamMap).toHaveBeenCalledTimes(2); // read again at once
});

test("what an agent's card leaves to say shows in this window too", async () => {
  b.teamMap.mockResolvedValue(MAP({ team: "checkout-service", panes: [pane("planner")] }));
  await open();
  act(() => seen.props!.onNotice!(<p>Its old session may still run</p>));
  expect(screen.getByText("Its old session may still run")).toBeInTheDocument();
});
