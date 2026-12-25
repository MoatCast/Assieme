import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, test, vi } from "vitest";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);
vi.mock("./Shell", () => ({ default: () => <div>first run</div> }));

import App from "./App";
import { flush } from "./test/helpers";


beforeEach(() => vi.clearAllMocks());

test("in place, the app opens with no question about its service", async () => {
  b.appMisplaced.mockResolvedValue(false);
  render(<App />);
  await flush();
  screen.getByText("first run");
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("run from Downloads or a disk image, it offers to move to Applications before the service installs", async () => {
  b.appMisplaced.mockResolvedValue(true);
  b.appMove.mockReturnValue(new Promise(() => {}));
  render(<App />);
  await flush();
  expect(screen.queryByText("first run")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Move to Applications" }));
  await flush();
  expect(b.appMove).toHaveBeenCalledTimes(1);
  expect((screen.getByRole("button", { name: "Moving…" }) as HTMLButtonElement)).toBeDisabled();
});

test("a failed move says how to do it by hand", async () => {
  b.appMisplaced.mockResolvedValue(true);
  b.appMove.mockRejectedValue("couldn't copy Assieme to /Applications");
  render(<App />);
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "Move to Applications" }));
  await flush();
  screen.getByText(/couldn't copy Assieme to \/Applications\. Drag Assieme to Applications in Finder/);
});

test("Quit Assieme leaves the app without stopping any agent", async () => {
  b.appMisplaced.mockResolvedValue(true);
  render(<App />);
  await flush();
  screen.getByRole("heading", { name: "Move Assieme to Applications" });
  fireEvent.click(screen.getByRole("button", { name: "Quit Assieme" }));
  expect(b.quitApp).toHaveBeenCalledWith(false);
});
