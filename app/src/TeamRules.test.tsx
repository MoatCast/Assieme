import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { afterEach, expect, test, vi } from "vitest";
import { PRACTICES } from "./practicesFixture";
import TeamRules, { rulesOn } from "./TeamRules";

afterEach(cleanup);
function Harness({ onDone, seen }: { onDone: () => void; seen: (v: Record<string, boolean>) => void }) {
  const [v, setV] = useState<Record<string, boolean>>({});
  return <TeamRules practices={PRACTICES} value={v} onChange={(x) => { setV(x); seen(x); }} onDone={onDone} />;
}

test("rulesOn counts a rule while it and its group are on", () => {
  expect(rulesOn(PRACTICES, {})).toBe(10);
  expect(rulesOn(PRACTICES, { messages: false, "safety-a": false })).toBe(7);
});

test("one group open at a time, each switch changes this team, Discard changes puts back what was there", () => {
  const onDone = vi.fn();
  const seen = vi.fn();
  render(<Harness onDone={onDone} seen={seen} />);
  screen.getByText("The 10 rules you can change, in five groups. 5 more are always on. Changes here apply to this team only. Defaults for new teams are in Settings › Team rules.");
  screen.getByText("messages rule a");
  fireEvent.click(screen.getByRole("button", { name: /Safe by default/ }));
  screen.getByText("safety rule a");
  expect(screen.queryByText("messages rule a")).toBeNull();
  fireEvent.click(screen.getByRole("switch", { name: "safety rule a" }));
  expect(seen).toHaveBeenLastCalledWith({ "safety-a": false });
  fireEvent.click(screen.getByRole("button", { name: "Discard changes" }));
  expect(seen).toHaveBeenLastCalledWith({});
  expect(onDone).toHaveBeenCalled();
});

test("a rule's switch is off-limits while its group is off; the always-on list is numbered", () => {
  render(<Harness onDone={() => {}} seen={() => {}} />);
  fireEvent.click(screen.getByRole("switch", { name: "Fewer, smaller messages" }));
  expect((screen.getByRole("switch", { name: "messages rule a" }) as HTMLButtonElement).disabled).toBe(true);
  screen.getByText("Basic 5");
  screen.getByText("5.");
});
