import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import FixRow, { heldFor } from "./FixRow";
import { fixRow } from "./test/fixtures/window";

afterEach(() => { b.heldSendNow.mockReset(); });

test("a fix row says the problem as measured, then what Assieme did", () => {
  render(<FixRow row={fixRow("builder-3", "checking", "14:22", { title: "Asked builder-3 to try another way" })} />);
  expect(screen.getByText("14:22")).toBeInTheDocument();
  expect(screen.getByText("builder-3").tagName).toBe("CODE");
  expect(screen.getByTestId("fix-text").textContent)
    .toBe("builder-3 made no progress for 9 min, the same test failed 4 times (38K tokens) → Assieme asked it to try another way");
});

test("the outcome sits under the sentence, with a mark as well as a colour", () => {
  const { rerender } = render(<FixRow row={fixRow("a", "checking", "14:22")} />);
  expect(screen.getByText("Checking").className).toContain("checking");
  rerender(<FixRow row={fixRow("a", "still_stuck", "14:22")} />);
  expect(screen.getByText("Still stuck").className).toContain("still_stuck");
  expect(screen.getByText("Still stuck").querySelector(".ui-mark")).not.toBeNull();
  rerender(<FixRow row={fixRow("a", "fixed", "14:22")} />);
  expect(screen.getByText("Fixed").className).toContain("fixed");
  expect(screen.getByText("Fixed").querySelector(".ui-mark")).not.toBeNull();
});

test("the agent is named once when the measurement names it too", () => {
  const measured = { ...fixRow("a", "fixed", "13:02").measured!, what: "a is going in circles: `Bash: date` failed 3 times", minutes: null, tokens: null };
  render(<FixRow row={fixRow("a", "fixed", "13:02", { action: "tell", title: "Asked a to wait for another agent's heavy job", measured })} />);
  expect(screen.getByTestId("fix-text").textContent).toMatch(/^a is going in circles: Bash: date failed 3 times → /);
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

test("Send now says what keeps the messages, and can be tried again", async () => {
  b.heldSendNow.mockResolvedValue({ sent: 0, at: "14:32", text: null, detail: "Answer `builder-1`'s question first." });
  const row = fixRow("reviewer", "fixed", "13:41", { action: "quiet", title: "Held reviewer's routine notes for builder-1", reason: "reviewer -> builder-1", waiting: true });
  render(<FixRow row={row} team="shop" />);
  fireEvent.click(screen.getByRole("button", { name: "Send now" }));
  await waitFor(() => expect(screen.getByRole("status").textContent).toBe("Answer builder-1's question first."));
  expect(screen.getByRole("button", { name: "Send now" })).toBeEnabled();
});

test("Send now on a held-message row sends the held messages and says how many", async () => {
  b.heldSendNow.mockResolvedValue({ sent: 2 });
  const row = fixRow("reviewer", "fixed", "13:41", { action: "quiet", title: "Held reviewer's routine notes for builder-1", reason: "reviewer -> builder-1", waiting: true });
  render(<FixRow row={row} team="shop" />);
  fireEvent.click(screen.getByRole("button", { name: "Send now" }));
  await waitFor(() => expect(screen.getByText("2 messages sent")).toBeTruthy());
  expect(b.heldSendNow).toHaveBeenCalledWith("shop", "builder-1");
  expect(screen.queryByRole("button", { name: "Send now" })).toBeNull();
});

test("Send now shows only while a message waits, and what it sent stays readable after", async () => {
  b.heldSendNow.mockResolvedValue({ sent: 1 });
  const row = (waiting: boolean) => fixRow("reviewer", "fixed", "13:41", { action: "quiet", title: "Held reviewer's routine notes for builder-1", reason: "reviewer -> builder-1", waiting });
  const { rerender } = render(<FixRow row={row(false)} team="shop" />);
  expect(screen.queryByRole("button", { name: "Send now" })).toBeNull();
  rerender(<FixRow row={row(true)} team="shop" />);
  fireEvent.click(screen.getByRole("button", { name: "Send now" }));
  await waitFor(() => expect(screen.getByText("1 message sent")).toBeTruthy());
  rerender(<FixRow row={row(false)} team="shop" />);
  expect(screen.getByText("1 message sent")).toBeTruthy();
});

test("a held row belongs to its receiver, never to another agent whose page is open", () => {
  // as the brain sends it: both names in `agent`, no arrow in the title or reason
  const row = fixRow("reviewer to builder-1", "fixed", "13:41", { action: "quiet", from: "reviewer", held_for: "builder-1",
    title: "Held reviewer's routine notes until builder-1 was free", reason: "3% of today's tokens went on these wake-ups." });
  expect([heldFor(row, "builder-1"), heldFor(row, "tester")]).toEqual(["builder-1", "builder-1"]);
});
