import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import { heldFor, SendNow } from "./FixRow";
import { fixRow } from "./test/fixtures/window";

afterEach(() => { b.heldSendNow.mockReset(); });

test("Send now says what keeps the messages, and can be tried again", async () => {
  b.heldSendNow.mockResolvedValue({ sent: 0, at: "14:32", text: null, detail: "Answer `builder-1`'s question first." });
  render(<SendNow team="shop" role="builder-1" waiting />);
  fireEvent.click(screen.getByRole("button", { name: "Send now" }));
  await waitFor(() => expect(screen.getByRole("status").textContent).toBe("Answer builder-1's question first."));
  expect(screen.getByRole("button", { name: "Send now" })).toBeEnabled();
});

test("Send now on a held-message row sends the held messages and says how many", async () => {
  b.heldSendNow.mockResolvedValue({ sent: 2 });
  render(<SendNow team="shop" role="builder-1" waiting />);
  fireEvent.click(screen.getByRole("button", { name: "Send now" }));
  await waitFor(() => expect(screen.getByText("2 messages sent")).toBeTruthy());
  expect(b.heldSendNow).toHaveBeenCalledWith("shop", "builder-1");
  expect(screen.queryByRole("button", { name: "Send now" })).toBeNull();
});

test("Send now shows only while a message waits, and what it sent stays readable after", async () => {
  b.heldSendNow.mockResolvedValue({ sent: 1 });
  const keys = (waiting: boolean) => <SendNow team="shop" role="builder-1" waiting={waiting} />;
  const { rerender } = render(keys(false));
  expect(screen.queryByRole("button", { name: "Send now" })).toBeNull();
  rerender(keys(true));
  fireEvent.click(screen.getByRole("button", { name: "Send now" }));
  await waitFor(() => expect(screen.getByText("1 message sent")).toBeTruthy());
  rerender(keys(false));
  expect(screen.getByText("1 message sent")).toBeTruthy();
});

test("a held row belongs to its receiver, never to another agent whose page is open", () => {
  // as the brain sends it: both names in `agent`, no arrow in the title or reason
  const row = fixRow("reviewer to builder-1", "fixed", "13:41", { action: "quiet", from: "reviewer", held_for: "builder-1",
    title: "Held reviewer's routine notes until builder-1 was free", reason: "3% of today's tokens went on these wake-ups." });
  expect([heldFor(row, "builder-1"), heldFor(row, "tester")]).toEqual(["builder-1", "builder-1"]);
  // an older row names both with an arrow
  expect(heldFor(fixRow("reviewer", "fixed", "13:41", { action: "quiet", reason: "reviewer -> builder-1" }), "tester")).toBe("builder-1");
});
