import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import FixButtons, { LATE_MS, TellField } from "./FixButtons";
import type { Pane } from "./bridge";

const reply = { id: "r", label: "Reply", kind: "reply" as const };
const answers = [{ id: "b1", label: "Yes, rerun it", kind: "answer" as const }, { id: "b2", label: "No, keep it", kind: "answer" as const }];
const fixWith = (buttons: NonNullable<Pane["fix"]>["buttons"]): Pick<Pane, "role" | "fix" | "reachable"> =>
  ({ role: "builder", reachable: true, fix: { id: "q1", text: "Rerun?", buttons } });
const draw = (p: ReturnType<typeof fixWith>) => <FixButtons team="shop" pane={p} onChanged={() => {}} onOpenTerminal={() => {}} />;

beforeEach(() => { vi.useFakeTimers(); b.paneAct.mockResolvedValue({ ok: true, detail: "" }); });
afterEach(() => { vi.useRealTimers(); vi.resetAllMocks(); });

test("answers that arrive after the card go after Write a reply and send nothing for a moment (bug 68)", async () => {
  const { rerender } = render(draw(fixWith([reply])));
  const write = screen.getByRole("button", { name: "Write a reply" });
  rerender(draw(fixWith([reply, ...answers])));
  const yes = screen.getByRole("button", { name: /Yes, rerun it/ });
  expect(write.compareDocumentPosition(yes) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy(); // Write a reply has not moved
  await act(async () => { fireEvent.click(yes); fireEvent.keyDown(window, { key: "1" }); });
  expect(b.paneAct).not.toHaveBeenCalled();
  await act(async () => { vi.advanceTimersByTime(LATE_MS + 10); });
  await act(async () => { fireEvent.click(yes); });
  expect(b.paneAct).toHaveBeenCalledWith({ team: "shop", role: "builder", fix: "q1", button: "b1" });
});

test("a question that replaces another one takes no answer for a moment: the key was meant for the last one", async () => {
  const ask = (id: string, text: string, buttons = [...answers, reply]) => ({ ...fixWith(buttons), fix: { id, text, buttons } });
  const { rerender } = render(draw(ask("q1", "Rerun?")));
  rerender(draw(ask("q2", "Delete the old table?")));
  const yes = screen.getByRole("button", { name: /Yes, rerun it/ });
  await act(async () => { fireEvent.keyDown(window, { key: "1" }); fireEvent.click(yes); });
  expect(b.paneAct).not.toHaveBeenCalled();
  await act(async () => { vi.advanceTimersByTime(LATE_MS + 10); });
  await act(async () => { fireEvent.keyDown(window, { key: "1" }); });
  expect(b.paneAct.mock.calls).toEqual([[{ team: "shop", role: "builder", fix: "q2", button: "b1" }]]);
  // the next question comes without answers, which follow under a new id: after Write a reply, as on a first card
  rerender(draw(ask("q3", "Which port?", [reply])));
  const write = screen.getByRole("button", { name: "Write a reply" });
  await act(async () => { vi.advanceTimersByTime(LATE_MS + 10); });
  rerender(draw(ask("q3+", "Which port?")));
  const late = screen.getByRole("button", { name: /Yes, rerun it/ });
  expect(write.compareDocumentPosition(late) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  expect(late).toBeDisabled();
});

test("Don’t allow takes the digits off a card, also when the kind of question isn't known", async () => {
  render(draw(fixWith([answers[0], reply, { id: "deny", label: "Don’t allow", kind: "deny" }])));
  await act(async () => { fireEvent.keyDown(window, { key: "1" }); fireEvent.keyDown(window, { key: "2" }); });
  expect(b.paneAct).not.toHaveBeenCalled();
});

test("answers that came with the card answer at once, and sit before Write a reply", async () => {
  render(draw(fixWith([...answers, reply])));
  const yes = screen.getByRole("button", { name: /Yes, rerun it/ });
  expect(yes.compareDocumentPosition(screen.getByRole("button", { name: "Write a reply" })) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  await act(async () => { fireEvent.click(yes); });
  expect(b.paneAct).toHaveBeenCalledTimes(1);
});

test("an answer that never arrived says why, and can be given again", async () => {
  const asks = fixWith([...answers, reply]);
  const { rerender } = render(draw(asks));
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: /Yes, rerun it/ })); });
  expect(screen.getByRole("button", { name: /Yes, rerun it/ })).toBeDisabled();
  rerender(draw({ ...asks, fix: { ...asks.fix!, failed: "Your answer didn’t reach builder." } }));
  expect(screen.getByRole("alert")).toHaveTextContent("Your answer didn’t reach builder.");
  await act(async () => { fireEvent.click(screen.getByRole("button", { name: /No, keep it/ })); });
  expect(b.paneAct).toHaveBeenLastCalledWith({ team: "shop", role: "builder", fix: "q1", button: "b2" });
});

test("the Tell field says Sending… at once, then where it was sent (bug 54)", async () => {
  let done!: (v: unknown) => void;
  b.agentHint.mockReturnValue(new Promise((r) => { done = r; }));
  render(<TellField team="shop" role="codex-1" />);
  const field = screen.getByRole("textbox", { name: "Tell codex-1" });
  fireEvent.change(field, { target: { value: "Go on" } });
  await act(async () => { fireEvent.keyDown(field, { key: "Enter" }); });
  expect(screen.getByText("Sending…")).toBeInTheDocument();
  expect(field).toBeDisabled();
  await act(async () => { done({ ok: true, detail: "", at: "20:27" }); });
  expect(screen.queryByText("Sending…")).toBeNull();
  expect(screen.getByText("Sent your reply at 20:27.")).toBeInTheDocument();
});

const HELD = "Held: goes in once the prompt is empty.";
const heldReply = { ok: true, detail: HELD, at: "20:27", waiting: true };

test("the Tell field says a message is held, not sent, until it has gone in", async () => {
  b.agentHint.mockResolvedValue(heldReply);
  const { rerender } = render(<TellField team="shop" role="codex-1" />);
  const field = screen.getByRole("textbox", { name: "Tell codex-1" });
  fireEvent.change(field, { target: { value: "Go on" } });
  await act(async () => { fireEvent.keyDown(field, { key: "Enter" }); });
  expect(field).toHaveValue("");
  expect(screen.getByRole("status").textContent).toBe(HELD);
  expect(screen.queryByText(/Sent your reply/)).toBeNull();
  rerender(<TellField team="shop" role="codex-1" waiting />); // the next poll has it
  expect(screen.getByRole("status").textContent).toBe(HELD);
  rerender(<TellField team="shop" role="codex-1" />);
  expect(screen.queryByRole("status")).toBeNull();
});

test("a nudge behind unsent text says it is held, once", async () => {
  b.paneAct.mockResolvedValue({ ok: true, detail: HELD, waiting: true });
  const nudge = { id: "n", label: "Ask it to try another way", kind: "action" as const };
  const { rerender } = render(draw(fixWith([nudge, reply])));
  const button = screen.getByRole("button", { name: /Ask it to try another way/ });
  await act(async () => { fireEvent.click(button); });
  expect(screen.getByRole("status").textContent).toBe(HELD);
  expect(screen.queryByRole("alert")).toBeNull();
  expect(button).toBeDisabled();
  rerender(draw({ ...fixWith([nudge, reply]), fix: { id: "q2", text: "Another", buttons: [nudge, reply] } }));
  expect(screen.queryByText(HELD)).toBeNull(); // another problem: the line was about the last one
});

test("a permission request: two brown keys side by side, then the reply, and no number", async () => {
  const p = fixWith([{ id: "allow", label: "Allow once", kind: "answer", recommended: true }, reply, { id: "deny", label: "Don’t allow", kind: "deny" }]);
  render(draw({ ...p, fix: { ...p.fix!, ask: "permission" } }));
  const keys = screen.getAllByRole("button");
  expect(keys.map((x) => x.textContent)).toEqual(["Allow once", "Don’t allow", "Write a reply"]);
  expect(keys[1].className).toBe(keys[0].className);
  expect(keys[0].className).not.toContain("primary");
  await act(async () => { fireEvent.keyDown(window, { key: "1" }); fireEvent.keyDown(window, { key: "2" }); });
  expect(b.paneAct).not.toHaveBeenCalled();
  await act(async () => { fireEvent.click(keys[1]); });
  expect(b.paneAct).toHaveBeenCalledWith({ team: "shop", role: "builder", fix: "q1", button: "deny" });
});
