import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";

const heldSendNow = vi.fn();
vi.mock("./bridge", () => ({ activityUndo: vi.fn(), heldSendNow: (...a: unknown[]) => heldSendNow(...a) }));

import FixRow from "./FixRow";
import { fixRow } from "./windowFixtures";

afterEach(() => { cleanup(); heldSendNow.mockReset(); });

test("a fix row says the problem as measured, then what Assieme did", () => {
  render(<FixRow row={fixRow("builder-3", "checking", "14:22", { title: "Asked builder-3 to try another way" })} />);
  expect(screen.getByText("14:22")).toBeTruthy();
  expect(screen.getByText("builder-3").tagName).toBe("CODE");
  expect(screen.getByTestId("fix-text").textContent)
    .toBe("builder-3 made no progress for 9 min, the same test failed 4 times (38K tokens) → Assieme asked it to try another way");
});

test("the outcome sits under the sentence, with a mark as well as a colour", () => {
  const { rerender } = render(<FixRow row={fixRow("a", "checking", "14:22")} />);
  expect(screen.getByText("Checking").className).toContain("checking");
  rerender(<FixRow row={fixRow("a", "still_stuck", "14:22")} />);
  expect(screen.getByText("! Still stuck").className).toContain("still_stuck");
  rerender(<FixRow row={fixRow("a", "fixed", "14:22")} />);
  expect(screen.getByText("✓ Fixed").className).toContain("fixed");
});

test("a row with nothing measured shows its title", () => {
  render(<FixRow row={fixRow("tester", "fixed", "13:02", { title: "Freed up memory for tester", measured: null })} />);
  expect(screen.getByTestId("fix-text").textContent).toBe("Freed up memory for tester");
});

test("a held pair reads as one sentence", () => {
  const row = fixRow("reviewer", "fixed", "13:41", { action: "quiet", title: "Held reviewer's routine notes until builder-1 was free",
    measured: { minutes: null, what: "41 wake-ups an hour with no work", tokens: null } });
  render(<FixRow row={row} />);
  expect(screen.getByTestId("fix-text").textContent)
    .toBe("reviewer 41 wake-ups an hour with no work → Assieme held reviewer's routine notes until builder-1 was free");
});

test("Send now on a held-message row sends the held messages and says how many", async () => {
  heldSendNow.mockResolvedValue({ sent: 2 });
  const row = fixRow("reviewer", "fixed", "13:41", { action: "quiet", title: "Held reviewer's routine notes for builder-1", reason: "reviewer -> builder-1" });
  render(<FixRow row={row} team="shop" />);
  fireEvent.click(screen.getByRole("button", { name: "Send now" }));
  await waitFor(() => expect(screen.getByText("2 messages sent")).toBeTruthy());
  expect(heldSendNow).toHaveBeenCalledWith("shop", "builder-1");
  expect(screen.queryByRole("button", { name: "Send now" })).toBeNull();
});
