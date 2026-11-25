import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

const appMisplaced = vi.fn<() => Promise<boolean>>();
const appMove = vi.fn<() => Promise<void>>();
vi.mock("./bridge", () => ({ appMisplaced: () => appMisplaced(), appMove: () => appMove() }));
vi.mock("./Shell", () => ({ default: () => <div>first run</div> }));

import App from "./App";

const flush = () => act(async () => {});

beforeEach(() => vi.clearAllMocks());
afterEach(cleanup);

test("in place, the app opens with no question about its service", async () => {
  appMisplaced.mockResolvedValue(false);
  render(<App />);
  await flush();
  screen.getByText("first run");
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("run from Downloads or a disk image, it offers to move to Applications before the service installs", async () => {
  appMisplaced.mockResolvedValue(true);
  appMove.mockReturnValue(new Promise(() => {}));
  render(<App />);
  await flush();
  expect(screen.queryByText("first run")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Move to Applications" }));
  await flush();
  expect(appMove).toHaveBeenCalledTimes(1);
  expect((screen.getByRole("button", { name: "Moving…" }) as HTMLButtonElement).disabled).toBe(true);
});

test("a failed move says how to do it by hand", async () => {
  appMisplaced.mockResolvedValue(true);
  appMove.mockRejectedValue("couldn't copy Assieme to /Applications");
  render(<App />);
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "Move to Applications" }));
  await flush();
  screen.getByText(/couldn't copy Assieme to \/Applications\. Drag Assieme to Applications in Finder/);
});
