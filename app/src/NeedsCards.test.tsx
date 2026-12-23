import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { pane } from "./test/fixtures/window";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import { unsent } from "./FixButtons";
import { GroupCard } from "./NeedsCards";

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
