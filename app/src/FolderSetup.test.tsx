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

const tipOf = (el: Element) => document.getElementById(el.getAttribute("aria-describedby")!)!.textContent;

const PREVIEW = { files: 214, sample: ["index.html"], first: true, empty: false, left_out: [".env", "private-key.pem", "a", "b"],
  private: [".env", "private-key.pem"] };
beforeEach(() => {
  vi.clearAllMocks();
  b.folderPreview.mockResolvedValue(PREVIEW);
  b.folderSave.mockResolvedValue({ ok: true });
});

function Note({ check, error = "", calls }: { check: ProjectCheck | null; error?: string; calls: { choose?: () => void; tools?: () => void; saved?: () => void; add?: (t: string) => void } }) {
  const setup = useFolderSetup("/Users/me/shop", undefined, !!check?.setup || !!check?.uncommitted || !!check?.private);
  const [files, setFiles] = useState<FileChoice>({ include: true, without: [], private: [] });
  return <FolderNote onAddAgent={calls.add} check={check} error={error} setup={setup} onChoose={calls.choose!} onInstallTools={calls.tools!}
    onSaved={calls.saved!} files={files} onFiles={setFiles} />;
}
async function show(check: ProjectCheck | null, error = "", add?: (t: string) => void) {
  const calls = { choose: vi.fn(), tools: vi.fn(), saved: vi.fn(), add };
  render(<Note check={check} error={error} calls={calls} />);
  await flush();
  return calls;
}

test("a folder that needs nothing shows no note", async () => {
  const { container } = render(<Note check={{ ok: true }} calls={{}} />);
  await flush();
  expect(container).toBeEmptyDOMElement();
});

test("no saved version yet: one line with what is left out, and Save and continue saves then reports", async () => {
  const calls = await show({ ok: false, setup: true });
  screen.getByText("No saved version yet. 2 private files left out.");
  expect(tipOf(button("Save and continue"))).toBe("Saves 214 files on the branch assieme/start. Your files stay as they are.");
  expect(screen.queryByText(/Left out:/)).toBeNull();
  fireEvent.click(button("Show files"));
  expect(screen.getByRole("region", { name: "Files in the first version" }).textContent).toBe("index.html\nand 213 more");
  screen.getByText("Left out: .env, private-key.pem, a, b");
  fireEvent.click(button("Save and continue"));
  await flush();
  expect(b.folderSave).toHaveBeenCalledWith("/Users/me/shop");
  expect(calls.saved).toHaveBeenCalledWith(true);
});

test("an older service names no private files, so the line stops at the first sentence", async () => {
  b.folderPreview.mockResolvedValue({ ...PREVIEW, private: undefined });
  await show({ ok: false, setup: true });
  screen.getByText("No saved version yet.");
});

test("an empty folder offers Start project; a failed save keeps git's words and Try again saves again", async () => {
  b.folderPreview.mockResolvedValue({ ...PREVIEW, empty: true });
  b.folderSave.mockRejectedValueOnce(new Error("fatal: unable to write new index file"));
  const calls = await show({ ok: false, setup: true });
  expect(screen.getByRole("status").textContent).toBe("This folder is empty");
  fireEvent.click(button("Start project"));
  await flush();
  expect(screen.getByRole("alert").textContent).toBe("Setting up the folder didn’t work");
  expect(screen.queryByText(/unable to write/)).toBeNull();
  fireEvent.click(button("Show details"));
  expect(screen.getByRole("region", { name: "Details" }).textContent).toBe("fatal: unable to write new index file");
  fireEvent.click(button("Try again"));
  await flush();
  expect(b.folderSave).toHaveBeenCalledTimes(2);
  expect(calls.saved).toHaveBeenCalledTimes(1);
});

const UNSAVED = { ...PREVIEW, first: false, files: 3, sample: ["src/limits.py", "src/login.py", "tests/test_login.py"], left_out: [".env"], private: [".env"] };
const box = (name: string) => {
  const el = screen.getByRole("checkbox", { name }) as HTMLButtonElement;
  return { el, checked: el.getAttribute("aria-checked") };
};
/** The one box that includes the unsaved files or leaves them out: its words and how it is ticked. */
const main = () => {
  const el = screen.getAllByRole("checkbox")[0];
  return [el.closest("label")!.textContent, el.getAttribute("aria-checked")];
};
const press = () => fireEvent.click(screen.getAllByRole("checkbox")[0]);

test("unsaved files are included without stopping, and can be shown or left out", async () => {
  b.folderPreview.mockResolvedValue(UNSAVED);
  await show({ ok: true, uncommitted: 3 });
  expect(main()).toEqual(["Include 3 unsaved files", "true"]);
  expect(screen.queryByRole("alert")).toBeNull();
  fireEvent.click(button("Show files"));
  expect(box("src/login.py").checked).toBe("true");
  expect(box(".env (looks private)").checked).toBe("false");
  fireEvent.click(box(".env (looks private)").el); // the person's own choice
  expect(box(".env (looks private)").checked).toBe("true");
  expect(main()).toEqual(["Include 4 unsaved files", "true"]);
  fireEvent.click(box(".env (looks private)").el);
  screen.getByText("Saved on the branch assieme/start. Your branch and files stay as they are.");
  fireEvent.click(button("Hide files"));
  expect(screen.getAllByRole("checkbox")).toHaveLength(1);
  press();
  expect(main()).toEqual(["Include 3 unsaved files", "false"]);
  expect(screen.queryByRole("button", { name: "Show files" })).toBeNull();
  press();
  expect(main()).toEqual(["Include 3 unsaved files", "true"]);
  expect(b.folderSave).not.toHaveBeenCalled(); // Start saves them
});

test("with one of three left out the box is mixed, and a press includes all three", async () => {
  b.folderPreview.mockResolvedValue(UNSAVED);
  await show({ ok: true, uncommitted: 3 });
  fireEvent.click(button("Show files"));
  fireEvent.click(box("src/login.py").el);
  expect(main()).toEqual(["Include 2 of 3 unsaved files", "mixed"]);
  press();
  expect(main()).toEqual(["Include 3 unsaved files", "true"]);
  expect(box("src/login.py").checked).toBe("true");
});

test("a private file that is the only unsaved one is named, left out, and can be included", async () => {
  b.folderPreview.mockResolvedValue({ ...UNSAVED, files: 0, sample: [], empty: true });
  await show({ ok: true, private: 1 });
  expect(main()).toEqual(["Include .env (looks private)", "false"]);
  expect(tipOf(screen.getByRole("checkbox"))).toBe("Agents get a copy. It is never saved in git.");
  expect(screen.queryByRole("button", { name: /files/ })).toBeNull();
  press();
  expect(main()[1]).toBe("true");
  press();
  expect(main()[1]).toBe("false");
});

test("several private files are chosen one by one, or all with one box", async () => {
  b.folderPreview.mockResolvedValue({ ...UNSAVED, files: 0, sample: [], empty: true, private: [".env", "a.pem", "secrets"] });
  await show({ ok: true, private: 3 });
  expect(main()).toEqual(["Include 3 files (look private)", "false"]);
  fireEvent.click(button("Show files"));
  fireEvent.click(box("a.pem (looks private)").el);
  expect([".env", "a.pem", "secrets"].map((n) => box(`${n} (looks private)`).checked)).toEqual(["false", "true", "false"]);
  expect(main()[1]).toBe("mixed");
  press();
  expect([".env", "a.pem", "secrets"].map((n) => box(`${n} (looks private)`).checked)).toEqual(["true", "true", "true"]);
  press();
  expect(main()[1]).toBe("false");
  fireEvent.click(button("Hide files"));
  expect(screen.getAllByRole("checkbox")).toHaveLength(1);
});

test("a private file gone since the check leaves no note", async () => {
  b.folderPreview.mockResolvedValue({ ...UNSAVED, files: 0, sample: [], empty: true, left_out: [], private: [] });
  await show({ ok: true, private: 1 });
  expect(screen.queryByRole("status")).toBeNull();
});

test("the number follows the files that are ticked, also down to one and none", async () => {
  b.folderPreview.mockResolvedValue({ ...UNSAVED, files: 2, sample: ["a.py", "b.py"], private: [] });
  await show({ ok: true, uncommitted: 2 });
  fireEvent.click(button("Show files"));
  fireEvent.click(box("a.py").el);
  expect(main()).toEqual(["Include 1 of 2 unsaved files", "mixed"]);
  fireEvent.click(box("b.py").el);
  expect(main()).toEqual(["Include 2 unsaved files", "false"]);
  press();
  expect(main()).toEqual(["Include 2 unsaved files", "true"]);
  expect(box("a.py").checked).toBe("true");
});

test("a project with no saved version of its own keeps its files: there is none to start from without them", async () => {
  b.folderPreview.mockResolvedValue({ ...UNSAVED, first: true });
  await show({ ok: true, uncommitted: 3 });
  expect(screen.getByRole("checkbox")).toBeDisabled();
  fireEvent.click(button("Show files"));
  fireEvent.click(box("src/limits.py").el);
  fireEvent.click(box("src/login.py").el);
  expect(box("tests/test_login.py").el).toBeDisabled(); // the last one: a first version needs a file
  expect(main()).toEqual(["Include 1 of 3 unsaved files", "mixed"]);
  fireEvent.click(box("src/login.py").el);
  expect(box("tests/test_login.py").el).toBeEnabled();
});

test("an older service on another machine saves every file, so none can be left out there", async () => {
  b.folderPreview.mockResolvedValue({ ...UNSAVED, private: undefined });
  await show({ ok: true, uncommitted: 3 });
  expect(main()).toEqual(["Include 3 unsaved files", "true"]);
  expect(screen.getByRole("checkbox")).toBeDisabled();
  fireEvent.click(button("Show files"));
  screen.getByText("src/login.py");
  expect(screen.getAllByRole("checkbox")).toHaveLength(1);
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
  fireEvent.click(button("Show details"));
  screen.getByText("Listing this folder took too long.");
  fireEvent.click(button("Try again"));
  await flush();
  expect(main()).toEqual(["Include 3 unsaved files", "true"]);
  expect(b.folderSave).not.toHaveBeenCalled();
});

test("too large, developer tools and a check error each have their one key", async () => {
  let calls = await show({ ok: false, too_large: true });
  screen.getByText("This folder is too large to copy for each agent");
  fireEvent.click(button("Choose another folder"));
  expect(calls.choose).toHaveBeenCalled();
  cleanup();
  calls = await show({ ok: false, tools: true });
  screen.getByText("Apple’s developer tools are needed");
  fireEvent.click(button("Install"));
  expect(calls.tools).toHaveBeenCalled();
  cleanup();
  await show(null, "Couldn’t read that folder.");
  screen.getByText("Couldn’t read that folder.");
});

test("a team already running offers Add agent, and says the other way on pointing at it", async () => {
  const add = vi.fn();
  await show({ ok: true, running_team: "shop" }, "", add);
  expect(screen.getByRole("alert").textContent).toContain("A team already runs in this project");
  expect(tipOf(button("Add an agent"))).toBe("Or stop the running team first, from the team menu");
  fireEvent.click(button("Add an agent"));
  expect(add).toHaveBeenCalledWith("shop");
  cleanup();
  const calls = await show({ ok: true, running_team: "shop" });
  fireEvent.click(button("Choose another folder"));
  expect(calls.choose).toHaveBeenCalled();
});
