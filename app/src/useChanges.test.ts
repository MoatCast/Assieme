import { act, renderHook } from "@testing-library/react";
import { expect, test } from "vitest";
import useChanges from "./useChanges";

const SAVED = { name: "a", tools: ["github", "linear"], model: null as string | null };
const form = () => renderHook(({ saved }) => useChanges(saved), { initialProps: { saved: SAVED } });

test("an edit is a change; the saved value again is none, also for an equal list", () => {
  const { result } = form();
  expect([result.current.changed, result.current.value]).toEqual([false, SAVED]);
  act(() => result.current.set({ name: "b" }));
  expect([result.current.changed, result.current.changes, result.current.value.name]).toEqual([true, { name: "b" }, "b"]);
  act(() => result.current.set({ tools: ["github", "linear"] }));
  expect(result.current.changes).toEqual({ name: "b" });
  act(() => result.current.set({ name: "a" }));
  expect(result.current.changed).toBe(false);
});

test("a later answer updates what was not touched and keeps the edits, so a save that failed can be pressed again", () => {
  const { result, rerender } = form();
  act(() => result.current.set({ name: "b" }));
  rerender({ saved: { ...SAVED } });
  expect(result.current.changes).toEqual({ name: "b" });
  rerender({ saved: { ...SAVED, model: "opus" } });
  expect(result.current.value).toEqual({ ...SAVED, name: "b", model: "opus" });
  expect(result.current.changes).toEqual({ name: "b" });
});

test("once saved, an edit is over: a newer answer is shown, not the old edit", () => {
  const { result, rerender } = form();
  act(() => result.current.set({ name: "b" }));
  rerender({ saved: { ...SAVED, name: "b" } });
  expect(result.current.changed).toBe(false);
  rerender({ saved: { ...SAVED, name: "c" } });
  expect([result.current.value.name, result.current.changed]).toEqual(["c", false]);
});

test("reset goes back to what is saved; a field can be cleared", () => {
  const { result } = form();
  act(() => result.current.set({ name: "b" }));
  act(() => result.current.set({ tools: [] }));
  expect(result.current.changes).toEqual({ name: "b", tools: [] });
  act(() => result.current.reset());
  expect([result.current.value, result.current.changed]).toEqual([SAVED, false]);
});
