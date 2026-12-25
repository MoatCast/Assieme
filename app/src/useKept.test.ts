import { act, renderHook } from "@testing-library/react";
import { expect, test } from "vitest";
import { useKept } from "./useKept";

test("a screen that opens again has its last answer at once; another team's screen never does", () => {
  const first = renderHook(() => useKept<string>("board/shop"));
  expect(first.result.current[0]).toBeUndefined();
  act(() => first.result.current[1]("two tasks"));
  expect(first.result.current[0]).toBe("two tasks");
  first.unmount();
  const again = renderHook(({ key }) => useKept<string>(key), { initialProps: { key: "board/shop" } });
  expect(again.result.current[0]).toBe("two tasks");
  again.rerender({ key: "board/docs" });
  expect(again.result.current[0]).toBeUndefined();
});
