import "@testing-library/jest-dom/vitest";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { ProjectCheck } from "./bridge";

const b = vi.hoisted(() => ({ folderPreview: vi.fn(), folderSave: vi.fn() }));
vi.mock("./bridge", async (orig) => ({ ...(await orig<typeof import("./bridge")>()), ...b }));

import FolderNote, { useFolderSetup } from "./FolderSetup";

const flush = () => act(async () => {});
const PREVIEW = { files: 214, sample: ["index.html"], first: true, empty: false, left_out: [".env", "private-key.pem", "a", "b"] };
beforeEach(() => {
  vi.clearAllMocks();
  b.folderPreview.mockResolvedValue(PREVIEW);
  b.folderSave.mockResolvedValue({ ok: true });
});
afterEach(cleanup);

function Note({ check, error = "", calls }: { check: ProjectCheck | null; error?: string; calls: Record<string, () => void> }) {
  const setup = useFolderSetup("/Users/me/shop", undefined, !!check?.setup);
  return <FolderNote name="shop" check={check} error={error} setup={setup} onChoose={calls.choose} onInstallTools={calls.tools}
    onSaved={calls.saved} onContinueWithout={calls.without} />;
}
async function show(check: ProjectCheck | null, error = "") {
  const calls = { choose: vi.fn(), tools: vi.fn(), saved: vi.fn(), without: vi.fn() };
  render(<Note check={check} error={error} calls={calls} />);
  await flush();
  return calls;
}

test("a folder that needs nothing shows no note", async () => {
  const { container } = render(<Note check={{ ok: true }} calls={{}} />);
  await flush();
  expect(container).toBeEmptyDOMElement();
});

test("no saved version yet: the count, two left-out names, and Save and continue saves then reports", async () => {
  const calls = await show({ ok: false, setup: true });
  screen.getByText("has no saved version yet", { exact: false });
  screen.getByText(/214 files\./);
  screen.getByText(/and 2 more/);
  fireEvent.click(screen.getByRole("button", { name: "Save and continue" }));
  await flush();
  expect(b.folderSave).toHaveBeenCalledWith("/Users/me/shop");
  expect(calls.saved).toHaveBeenCalled();
});

test("an empty folder offers Start project; a failed save keeps git's words and Try again saves again", async () => {
  b.folderPreview.mockResolvedValue({ ...PREVIEW, empty: true });
  b.folderSave.mockRejectedValueOnce(new Error("fatal: unable to write new index file"));
  const calls = await show({ ok: false, setup: true });
  screen.getByText("This folder is empty.");
  fireEvent.click(screen.getByRole("button", { name: "Start project" }));
  await flush();
  screen.getByText("Setting up the folder didn’t work.");
  screen.getByText("fatal: unable to write new index file");
  fireEvent.click(screen.getByRole("button", { name: "Try again" }));
  await flush();
  expect(b.folderSave).toHaveBeenCalledTimes(2);
  expect(calls.saved).toHaveBeenCalledTimes(1);
});

test("unsaved files: Save N files or Continue without them", async () => {
  const calls = await show({ ok: true, uncommitted: 3 });
  fireEvent.click(screen.getByRole("button", { name: "Continue without them" }));
  expect(calls.without).toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Save 3 files" }));
  await flush();
  expect(calls.saved).toHaveBeenCalled();
});

test("too large, developer tools and a check error each have their one action", async () => {
  let calls = await show({ ok: false, too_large: true });
  fireEvent.click(screen.getByRole("button", { name: "Choose another folder" }));
  expect(calls.choose).toHaveBeenCalled();
  cleanup();
  calls = await show({ ok: false, tools: true });
  fireEvent.click(screen.getByRole("button", { name: "Install developer tools" }));
  expect(calls.tools).toHaveBeenCalled();
  cleanup();
  await show(null, "Couldn’t read that folder.");
  screen.getByText("Couldn’t read that folder.");
});
