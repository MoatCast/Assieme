import { act, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { pane } from "./test/fixtures/window";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import { GroupCard } from "./NeedsCards";

const HELD = "Held: goes in once the prompt is empty.";
const stuck = (role: string) => pane(role, { state: "stuck", cause: "can’t build: no network", fix: { id: `f-${role}`, text: "Refused",
  buttons: [{ id: `try-${role}`, label: "Ask it to try another way", kind: "action" }, { id: "r", label: "Reply", kind: "reply" }] } });

beforeEach(() => vi.resetAllMocks());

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
