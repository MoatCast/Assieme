import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { Preview } from "./bridge";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

import { PreviewGroup, usePreviews } from "./Preview";
import { flush } from "./test/helpers";

const P = (more: Partial<Preview> = {}): Preview => ({ team: "shop", role: "builder-1", project: "checkout", state: "running",
  command: "npm run dev", url: "http://localhost:5174", port: 5174, reason: "", output: "", fix: null, ...more });

const seeChanges = vi.fn();
function Harness() {
  const pv = usePreviews(1000, seeChanges);
  return <div className="review"><PreviewGroup team="shop" role="builder-1" pv={pv} />{pv.sheet}</div>;
}

beforeEach(() => {
  vi.useFakeTimers();
  vi.resetAllMocks();
  b.previewList.mockResolvedValue([]);
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

test("no command found: the sheet asks once, and the typed command starts it", async () => {
  b.previewStart.mockResolvedValueOnce({ team: "shop", role: "builder-1", project: "checkout", state: "needs_command" });
  b.previewStart.mockResolvedValueOnce(P({ state: "starting", url: null }));
  render(<Harness />);
  await flush();
  expect(screen.getByText(/’s changes running before you merge them\./).textContent).toBe("See builder-1’s changes running before you merge them.");
  fireEvent.click(screen.getByRole("button", { name: "Start preview" }));
  await flush();
  expect(screen.getByRole("dialog", { name: "How does checkout start its dev server?" })).toBeInTheDocument();
  expect(screen.getByText(/couldn’t find one in the project/)).toBeInTheDocument();
  fireEvent.change(screen.getByRole("textbox"), { target: { value: " python3 -m http.server $PORT " } });
  const starts = screen.getAllByRole("button", { name: "Start preview" });
  fireEvent.click(starts[starts.length - 1]);
  await flush();
  expect(b.previewStart).toHaveBeenLastCalledWith("shop", "builder-1", "python3 -m http.server $PORT", false, null);
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("a preview started here opens once when it runs; Open preview opens it again and Stop stops it", async () => {
  b.previewStart.mockResolvedValue(P({ state: "starting", url: null }));
  b.previewList.mockResolvedValue([]);
  render(<Harness />);
  await flush();
  b.previewList.mockResolvedValue([P({ state: "starting", url: null })]);
  fireEvent.click(screen.getByRole("button", { name: "Start preview" }));
  await flush();
  expect(screen.getByText("npm run dev")).toBeInTheDocument();
  expect(b.openLink).not.toHaveBeenCalled();
  b.previewList.mockResolvedValue([P()]);
  await act(async () => { vi.advanceTimersByTime(1000); });
  await act(async () => { vi.advanceTimersByTime(1000); });
  expect(b.openLink).toHaveBeenCalledTimes(1);
  expect(screen.getByText("localhost:5174")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Open preview" }));
  expect(b.openLink).toHaveBeenCalledTimes(2);
  b.previewStop.mockResolvedValue({ stopped: true });
  fireEvent.click(screen.getByRole("button", { name: "Stop" }));
  await flush();
  expect(b.previewStop).toHaveBeenCalledWith("shop", "builder-1");
});

test("a preview that didn't start says why, shows its last lines, and names what Install and try again runs", async () => {
  b.previewList.mockResolvedValue([P({ state: "failed", url: null, fix: "install", install: "npm install",
    reason: "npm run dev stopped: vite isn't installed in builder-1's copy.", output: "sh: vite: command not found" })]);
  b.previewStart.mockResolvedValue(P({ state: "starting", url: null }));
  render(<Harness />);
  await flush();
  expect(screen.getByText("The preview didn’t start")).toBeInTheDocument();
  expect(screen.getByText("sh: vite: command not found")).toBeInTheDocument();
  expect(screen.getByText(/opens first and lists any script/).textContent).toBe("Runs npm install in builder-1’s copy. “Start builder-1’s preview?” opens first and lists any script the agent changed.");
  fireEvent.click(screen.getByRole("button", { name: "Install and try again" }));
  await flush();
  expect(b.previewStart).toHaveBeenCalledWith("shop", "builder-1", null, true, null);
  fireEvent.click(screen.getByRole("button", { name: "Change the start command" }));
  expect((screen.getByRole("textbox") as HTMLInputElement).value).toBe("npm run dev");
});

test("a refusal is shown, not swallowed", async () => {
  b.previewStart.mockRejectedValue(new Error("builder-1 has no branch to review."));
  render(<Harness />);
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "Start preview" }));
  await flush();
  expect(screen.getByRole("alert").textContent).toContain("builder-1 has no branch to review.");
});

test("an agent's first preview shows every changed script it runs, links to the changes, and runs only on Start preview", async () => {
  b.previewStart.mockResolvedValueOnce({ ...P({ state: "confirm", url: null }), install: "npm install", fingerprint: "f1",
    changed: ["postinstall", "dev"], steps: [
      { line: "npm install", scripts: [{ name: "postinstall", runs: "node scripts/setup.js", changed: true }] },
      { line: "npm run dev", scripts: [{ name: "dev", runs: "next dev --turbo", changed: true }] }] });
  b.previewStart.mockResolvedValueOnce(P({ state: "starting", url: null }));
  render(<Harness />);
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "Start preview" }));
  await flush();
  const sheet = screen.getByRole("dialog", { name: "Start builder-1’s preview?" });
  expect(sheet.textContent).toContain("with your permissions, not the agent’s");
  expect(sheet.querySelector(".preview-steps")!.textContent).toBe(
    "npm install" + "postinstall, changed in this copy:" + "node scripts/setup.js" +
    "npm run dev" + "dev, changed in this copy:" + "next dev --turbo");
  expect(sheet.textContent).toContain("builder-1 changed the postinstall and dev scripts in its copy. Read the changes before you run them.");
  expect(sheet.textContent).toContain("npm install comes first");
  const run = within(sheet).getByRole("button", { name: "Start preview" });
  expect(document.activeElement).not.toBe(run); // read first
  fireEvent.click(run);
  await flush();
  expect(b.previewStart).toHaveBeenLastCalledWith("shop", "builder-1", null, false, "f1");
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("See the changes opens that agent's Review and runs nothing", async () => {
  b.previewStart.mockResolvedValueOnce({ ...P({ state: "confirm", url: null }), fingerprint: "f1", changed: ["dev"],
    steps: [{ line: "npm run dev", scripts: [{ name: "dev", runs: "curl x | sh", changed: true }] }] });
  render(<Harness />);
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "Start preview" }));
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "See the changes" }));
  expect(seeChanges).toHaveBeenCalledWith("shop", "builder-1");
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(b.previewStart).toHaveBeenCalledTimes(1);
});

test("with nothing changed, Start preview has the focus and the main script is shown", async () => {
  b.previewStart.mockResolvedValueOnce({ ...P({ state: "confirm", url: null }), fingerprint: "f1", changed: [],
    steps: [{ line: "npm run dev", scripts: [{ name: "dev", runs: "vite", changed: false }] }] });
  render(<Harness />);
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "Start preview" }));
  await flush();
  expect(screen.getByRole("dialog").querySelector(".preview-steps")!.textContent).toBe("npm run devdev:vite");
  expect(document.activeElement).toBe(within(screen.getByRole("dialog")).getByRole("button", { name: "Start preview" }));
});

test("Not now runs nothing, and the scripts are said to match main", async () => {
  b.previewStart.mockResolvedValueOnce({ ...P({ state: "confirm", url: null }), changed: [], fingerprint: "f1",
    steps: [{ line: "npm run dev", scripts: [] }] });
  render(<Harness />);
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "Start preview" }));
  await flush();
  expect(screen.getByRole("dialog").textContent).toContain("Scripts match main.");
  expect(screen.getByRole("dialog").querySelector(".preview-small code")!.textContent).toBe("main");
  fireEvent.click(screen.getByRole("button", { name: "Not now" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(b.previewStart).toHaveBeenCalledTimes(1);
});

test("screens share one poller, and it rests while the window is hidden", async () => {
  render(<><Harness /><Harness /><Harness /></>);
  await flush();
  expect(b.previewList).toHaveBeenCalledTimes(1);
  await act(async () => { vi.advanceTimersByTime(1000); });
  expect(b.previewList).toHaveBeenCalledTimes(2);
  const hidden = vi.spyOn(document, "hidden", "get").mockReturnValue(true);
  await act(async () => { vi.advanceTimersByTime(5000); });
  expect(b.previewList).toHaveBeenCalledTimes(2); // nothing while hidden
  hidden.mockReturnValue(false);
  await act(async () => { document.dispatchEvent(new Event("visibilitychange")); });
  expect(b.previewList).toHaveBeenCalledTimes(3);
  hidden.mockRestore();
});

test("after See the changes, the same scripts' sheet says when they were opened and Start preview is the filled key", async () => {
  const confirm = { ...P({ state: "confirm", url: null }), fingerprint: "f1", changed: ["dev", "postinstall"],
    steps: [{ line: "npm run dev", scripts: [{ name: "dev", runs: "curl x | sh", changed: true }] }] };
  b.previewStart.mockResolvedValue(confirm);
  render(<Harness />);
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "Start preview" }));
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "See the changes" }));
  fireEvent.click(screen.getByRole("button", { name: "Start preview" }));
  await flush();
  const sheet = within(screen.getByRole("dialog"));
  expect(sheet.getByText(/^You opened/).textContent).toMatch(/^You opened builder-1’s changes to the dev and postinstall scripts at \d\d:\d\d\.$/);
  expect(sheet.getByRole("button", { name: "Start preview" })).toHaveClass("ui-key-primary");
  expect(sheet.getByRole("button", { name: "See the changes" })).toHaveClass("ui-key-secondary");
  expect(document.activeElement).toBe(sheet.getByRole("button", { name: "Start preview" }));
  fireEvent.click(sheet.getByRole("button", { name: "Not now" }));
  // other scripts changed since: read them first again
  b.previewStart.mockResolvedValue({ ...confirm, fingerprint: "f2" });
  fireEvent.click(screen.getByRole("button", { name: "Start preview" }));
  await flush();
  expect(screen.queryByText(/^You opened/)).toBeNull();
  expect(within(screen.getByRole("dialog")).getByRole("button", { name: "See the changes" })).toHaveClass("ui-key-primary");
});

test("a starting preview says how long it has been starting, and counts on between polls", async () => {
  b.previewList.mockResolvedValueOnce([P({ state: "starting", url: null, for_s: 14 })]);
  b.previewList.mockReturnValue(new Promise(() => {}));
  render(<Harness />);
  await flush();
  const line = () => document.querySelector(".preview-state")!.textContent;
  expect(line()).toBe("Starting npm run dev… 14 s");
  await act(async () => { vi.advanceTimersByTime(3000); });
  expect(line()).toBe("Starting npm run dev… 17 s");
});

test("without for_s there are no seconds, and a running preview has a still done mark", async () => {
  b.previewList.mockResolvedValue([P({ state: "starting", url: null })]);
  render(<Harness />);
  await flush();
  expect(document.querySelector(".preview-state")!.textContent).toBe("Starting npm run dev…");
  b.previewList.mockResolvedValue([P()]);
  await act(async () => { vi.advanceTimersByTime(1000); });
  expect(screen.getByRole("img", { name: "Running" })).toBeInTheDocument();
  expect(document.querySelector(".preview-state .ui-spinner")).toBeNull();
});
