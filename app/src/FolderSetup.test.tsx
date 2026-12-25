import { cleanup, fireEvent, render, renderHook, screen } from "@testing-library/react";
import { useState } from "react";
import { beforeEach, expect, test, vi } from "vitest";
import type { ProjectCheck } from "./bridge";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

const rm = vi.hoisted(() => ({ folderPreviewOn: vi.fn() }));
vi.mock("./remote", async (orig) => ({ ...(await orig<typeof import("./remote")>()), ...rm }));

import FolderNote, { useFolderSetup } from "./FolderSetup";
import type { FileChoice } from "./newTeamHooks";
import { button, flush } from "./test/helpers";

const PREVIEW = { files: 214, sample: ["index.html"], first: true, empty: false, left_out: [".env", "private-key.pem", "a", "b"] };
beforeEach(() => {
  vi.clearAllMocks();
  b.folderPreview.mockResolvedValue(PREVIEW);
  b.folderSave.mockResolvedValue({ ok: true });
});

function Note({ check, error = "", calls }: { check: ProjectCheck | null; error?: string; calls: Record<string, () => void> }) {
  const setup = useFolderSetup("/Users/me/shop", undefined, !!check?.setup || !!check?.uncommitted || !!check?.private);
  const [files, setFiles] = useState<FileChoice>({ include: true, without: [], private: [] });
  return <FolderNote name="shop" check={check} error={error} setup={setup} onChoose={calls.choose} onInstallTools={calls.tools}
    onSaved={calls.saved} files={files} onFiles={setFiles} />;
}
async function show(check: ProjectCheck | null, error = "") {
  const calls = { choose: vi.fn(), tools: vi.fn(), saved: vi.fn() };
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
  expect(calls.saved).toHaveBeenCalledWith(true);
});

test("an empty folder offers Start project; a failed save keeps git's words and Try again saves again", async () => {
  b.folderPreview.mockResolvedValue({ ...PREVIEW, empty: true });
  b.folderSave.mockRejectedValueOnce(new Error("fatal: unable to write new index file"));
  const calls = await show({ ok: false, setup: true });
  expect(screen.getByRole("status").textContent).toContain("This folder is emptyAssieme starts a project in it, so agents have somewhere to work.");
  fireEvent.click(screen.getByRole("button", { name: "Start project" }));
  await flush();
  expect(screen.getByRole("alert").textContent).toContain(
    "Setting up the folder didn’t workYour files stay as they are.\nDetails: fatal: unable to write new index file");
  fireEvent.click(screen.getByRole("button", { name: "Try again" }));
  await flush();
  expect(b.folderSave).toHaveBeenCalledTimes(2);
  expect(calls.saved).toHaveBeenCalledTimes(1);
});

const UNSAVED = { ...PREVIEW, first: false, files: 3, sample: ["src/limits.py", "src/login.py", "tests/test_login.py"], left_out: [".env"], private: [".env"] };
const box = (name: string) => {
  const el = screen.getByRole("checkbox", { name }) as HTMLButtonElement;
  return { el, checked: el.getAttribute("aria-checked") === "true" };
};

test("unsaved files are included without stopping, and can be shown or left out", async () => {
  b.folderPreview.mockResolvedValue(UNSAVED);
  await show({ ok: true, uncommitted: 3 });
  screen.getByText("3 unsaved files are included,");
  expect(screen.getByRole("status").textContent).toBe("3 unsaved files are included, so agents see your latest work.");
  expect(screen.queryByRole("alert")).toBeNull();
  fireEvent.click(button("Show files"));
  expect(box("src/login.py").checked).toBe(true);
  expect(box(".env").checked).toBe(false);
  screen.getByText("Left out: looks private");
  fireEvent.click(box(".env").el); // the person's own choice
  expect(box(".env").checked).toBe(true);
  screen.getByText("4 unsaved files are included,");
  expect(screen.queryByText("Left out: looks private")).toBeNull();
  fireEvent.click(box(".env").el);
  expect(document.body.textContent).toMatch(/Saved on a separate branch, assieme\/start\. Your branch and files stay as they are\./);
  fireEvent.click(button("Hide files"));
  expect(screen.queryByRole("checkbox")).toBeNull();
  fireEvent.click(button("Leave them out"));
  screen.getByText("3 unsaved files are left out.");
  expect(screen.getByRole("status").textContent).toBe("3 unsaved files are left out. Agents start from the last saved version.");
  fireEvent.click(button("Include them"));
  screen.getByText("3 unsaved files are included,");
  expect(b.folderSave).not.toHaveBeenCalled(); // Start saves them
});

const status = () => screen.getByRole("status").textContent;
test("a private file that is the only unsaved one is named, and can be included", async () => {
  b.folderPreview.mockResolvedValue({ ...UNSAVED, files: 0, sample: [], empty: true });
  await show({ ok: true, private: 1 });
  expect(status()).toBe(".env is left out because it looks private.");
  fireEvent.click(button("Include it"));
  expect(status()).toBe(".env is included. Agents get a copy, never saved in git.");
  fireEvent.click(button("Leave it out"));
  expect(status()).toBe(".env is left out because it looks private.");
});

test("several private files are chosen one by one", async () => {
  b.folderPreview.mockResolvedValue({ ...UNSAVED, files: 0, sample: [], empty: true, private: [".env", "a.pem", "secrets"] });
  await show({ ok: true, private: 3 });
  expect(status()).toBe("3 files are left out because they look private.");
  expect(screen.queryByRole("button", { name: /Include/ })).toBeNull();
  fireEvent.click(button("Show files"));
  fireEvent.click(box("a.pem").el);
  expect([box(".env").checked, box("a.pem").checked, box("secrets").checked]).toEqual([false, true, false]);
  expect(status()).toBe("1 of 3 private files is included. Agents get a copy, never saved in git.");
  fireEvent.click(box(".env").el);
  expect(status()).toBe("2 of 3 private files are included. Agents get a copy, never saved in git.");
  fireEvent.click(button("Hide files"));
  expect(screen.queryByRole("checkbox")).toBeNull();
});

test("a private file gone since the check leaves no note", async () => {
  b.folderPreview.mockResolvedValue({ ...UNSAVED, files: 0, sample: [], empty: true, left_out: [], private: [] });
  await show({ ok: true, private: 1 });
  expect(screen.queryByRole("status")).toBeNull();
});

test("the number is the files that are ticked, also down to one and none", async () => {
  b.folderPreview.mockResolvedValue({ ...UNSAVED, files: 2, sample: ["a.py", "b.py"], private: [] });
  await show({ ok: true, uncommitted: 2 });
  fireEvent.click(button("Show files"));
  fireEvent.click(box("a.py").el);
  screen.getByText("1 unsaved file is included,");
  fireEvent.click(box("b.py").el);
  screen.getByText("2 unsaved files are left out.");
  fireEvent.click(button("Include them"));
  screen.getByText("2 unsaved files are included,");
  expect(box("a.py").checked).toBe(true);
});

test("a project with no saved version of its own keeps its files: there is none to start from without them", async () => {
  b.folderPreview.mockResolvedValue({ ...UNSAVED, first: true });
  await show({ ok: true, uncommitted: 3 });
  expect(screen.queryByRole("button", { name: "Leave them out" })).toBeNull();
  fireEvent.click(button("Show files"));
  fireEvent.click(box("src/limits.py").el);
  fireEvent.click(box("src/login.py").el);
  expect(box("tests/test_login.py").el).toBeDisabled(); // the last one: a first version needs a file
  fireEvent.click(box("src/login.py").el);
  expect(box("tests/test_login.py").el).toBeEnabled();
});

test("an older service on another machine saves every file, so none can be left out there", async () => {
  b.folderPreview.mockResolvedValue({ ...UNSAVED, private: undefined });
  await show({ ok: true, uncommitted: 3 });
  screen.getByText("3 unsaved files are included,");
  expect(screen.queryByRole("button", { name: "Leave them out" })).toBeNull();
  fireEvent.click(button("Show files"));
  screen.getByText("src/login.py");
  expect(screen.queryByRole("checkbox")).toBeNull();
});

test("a list from one machine never shows for the same folder on another", async () => {
  let slow: (p: object) => void = () => {};
  rm.folderPreviewOn.mockReturnValueOnce(new Promise((ok) => { slow = ok; })).mockResolvedValue({ ...UNSAVED, files: 1 });
  const { result, rerender } = renderHook(({ on }) => useFolderSetup("~/shop", on, "unsaved"), { initialProps: { on: "gpu-box" } });
  rerender({ on: "studio" });
  await flush();
  slow(UNSAVED);
  await flush();
  expect(result.current.preview?.files).toBe(1);
});

test("when the unsaved files can't be listed, Try again lists them again", async () => {
  b.folderPreview.mockRejectedValueOnce(new Error("Listing this folder took too long.")).mockResolvedValue(UNSAVED);
  await show({ ok: true, uncommitted: 3 });
  screen.getByText(/Details: Listing this folder took too long\./);
  fireEvent.click(button("Try again"));
  await flush();
  screen.getByText("3 unsaved files are included,");
  expect(b.folderSave).not.toHaveBeenCalled();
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
