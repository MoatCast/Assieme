import { fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { expect, test, vi } from "vitest";
import { PRACTICES } from "./test/fixtures/practices";
import TeamRules, { rulesOn } from "./TeamRules";

function Harness({ onDone, seen }: { onDone: (kept: boolean) => void; seen: (v: Record<string, boolean>) => void }) {
  const [v, setV] = useState<Record<string, boolean>>({});
  return <TeamRules practices={PRACTICES} value={v} onChange={(x) => { setV(x); seen(x); }} onDone={onDone} />;
}

test("rulesOn counts a rule while it and its group are on", () => {
  expect(rulesOn(PRACTICES, {})).toBe(10);
  expect(rulesOn(PRACTICES, { messages: false, "safety-a": false })).toBe(7);
});

test("one group open at a time, each switch changes this team, Discard rule changes puts back what was there", () => {
  const onDone = vi.fn();
  const seen = vi.fn();
  render(<Harness onDone={onDone} seen={seen} />);
  screen.getByText("The 10 rules you can change, in five groups. 5 more are always on. Changes here apply to this team only. Defaults for new teams are in Settings › Team rules.");
  screen.getByText("messages rule a");
  fireEvent.click(screen.getByRole("button", { name: "Safe by default Show 2 rules" }));
  screen.getByText("safety rule a");
  expect(screen.queryByText("messages rule a")).toBeNull();
  fireEvent.click(screen.getByRole("switch", { name: "safety rule a" }));
  expect(seen).toHaveBeenLastCalledWith({ "safety-a": false });
  fireEvent.click(screen.getByRole("button", { name: "Discard rule changes" }));
  expect(seen).toHaveBeenLastCalledWith({});
  expect(onDone).toHaveBeenCalledWith(false);
});

test.each(["Done", "‹ Back to team"])("%s keeps the changes", (exit) => {
  const onDone = vi.fn();
  const seen = vi.fn();
  render(<Harness onDone={onDone} seen={seen} />);
  fireEvent.click(screen.getByRole("switch", { name: "messages rule a" }));
  fireEvent.click(screen.getByRole("button", { name: exit }));
  expect(seen).toHaveBeenCalledTimes(1);
  expect(onDone).toHaveBeenCalledWith(true);
});

test("a rule's switch is off-limits while its group is off; the always-on list is numbered", () => {
  render(<Harness onDone={() => {}} seen={() => {}} />);
  fireEvent.click(screen.getByRole("switch", { name: "Fewer, cheaper messages" }));
  expect((screen.getByRole("switch", { name: "messages rule a" }) as HTMLButtonElement)).toBeDisabled();
  screen.getByText("Basic 5");
  screen.getByText("5.");
});

test("Escape drops the rule changes, as Discard rule changes does", () => {
  const onDone = vi.fn();
  const seen = vi.fn();
  render(<Harness onDone={onDone} seen={seen} />);
  fireEvent.click(screen.getByRole("switch", { name: "messages rule a" }));
  fireEvent.keyDown(screen.getByRole("switch", { name: "messages rule a" }), { key: "Escape" });
  expect(seen).toHaveBeenLastCalledWith({});
  expect(onDone).toHaveBeenCalledWith(false);
});
