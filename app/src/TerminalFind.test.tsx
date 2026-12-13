import { act, fireEvent, render, screen } from "@testing-library/react";
import type { Terminal } from "@xterm/xterm";
import { beforeEach, expect, test, vi } from "vitest";

const h = vi.hoisted(() => {
  const searches: FakeSearch[] = [];
  const views: FakeView[] = [];
  class FakeSearch {
    on: unknown = null;
    report: (r: { resultIndex: number; resultCount: number }) => void = () => {};
    findPrevious = vi.fn();
    findNext = vi.fn();
    dispose = vi.fn();
    onDidChangeResults(f: FakeSearch["report"]) { this.report = f; }
    constructor() { searches.push(this); }
  }
  class FakeView {
    text = "";
    options = {};
    open() {}
    clearSelection() {}
    attachCustomKeyEventHandler() {}
    dispose = vi.fn();
    loadAddon(a: FakeSearch) { a.on = this; }
    write(t: string, done: () => void) { this.text += t; done(); }
    constructor() { views.push(this); }
  }
  return { searches, views, FakeSearch, FakeView };
});
vi.mock("@xterm/addon-search", () => ({ SearchAddon: h.FakeSearch }));
vi.mock("@xterm/xterm", () => ({ Terminal: h.FakeView }));

import TerminalFind from "./TerminalFind";
import { flush } from "./test/helpers";

beforeEach(() => { h.searches.length = 0; h.views.length = 0; });

const open = (type: "normal" | "alternate", read: { text: string; how?: string; complete?: boolean } = { text: "" }) => {
  const agent = { options: {}, buffer: { active: { type } }, clearSelection: vi.fn(), loadAddon(a: { on: unknown }) { a.on = agent; } };
  const history = vi.fn(async () => read);
  const onClose = vi.fn();
  const r = render(<TerminalFind term={agent as unknown as Terminal} history={history} onClose={onClose} />);
  return { ...r, agent, history, onClose, input: screen.getByLabelText("Find in this terminal") };
};
const latest = () => h.searches[h.searches.length - 1];
const results = (resultIndex: number, resultCount: number) => act(() => latest().report({ resultIndex, resultCount }));

test("Return goes to the previous match, Shift-Return to the next, Escape closes; the arrows need a match", () => {
  const { input, onClose, history } = open("normal");
  expect(input).toHaveFocus();
  expect(history).not.toHaveBeenCalled(); // a shell's history is in the terminal already
  expect(screen.getByRole("status")).toHaveTextContent(/^$/);
  fireEvent.change(input, { target: { value: "backoff" } });
  const search = latest();
  expect(search.findPrevious).toHaveBeenLastCalledWith("backoff", expect.anything());
  results(-1, 0);
  expect(screen.getByRole("status")).toHaveTextContent(/^No matches$/);
  expect(screen.getByLabelText("Previous match")).toBeDisabled();
  results(1, 3);
  expect(screen.getByRole("status")).toHaveTextContent(/^2 of 3$/);
  results(-1, 1000); // the addon marks no more than this
  expect(screen.getByRole("status")).toHaveTextContent("1,000+ matches");
  search.findPrevious.mockClear();
  fireEvent.keyDown(input, { key: "Enter" });
  fireEvent.click(screen.getByLabelText("Previous match"));
  expect(search.findPrevious).toHaveBeenCalledTimes(2);
  fireEvent.keyDown(input, { key: "Enter", shiftKey: true });
  fireEvent.click(screen.getByLabelText("Next match"));
  expect(search.findNext).toHaveBeenCalledTimes(2);
  fireEvent.keyDown(input, { key: "Escape" });
  expect(onClose).toHaveBeenCalledTimes(1);
});

test("a waiting agent's history is read once, shown as text and searched with the words typed meanwhile", async () => {
  const { input, history, agent, unmount } = open("alternate", { text: "old\nnew", how: "stitched", complete: false });
  fireEvent.change(input, { target: { value: "old" } });
  results(0, 1);
  expect(latest().on).toBe(agent);
  expect(screen.getByRole("status")).toHaveTextContent("1 of 1 on screen");
  await flush();
  expect(history).toHaveBeenCalledTimes(1);
  expect(h.views[0].text).toContain("Older output is not included.\r\nold\r\nnew");
  expect(latest().on).toBe(h.views[0]);
  expect(latest().findPrevious).toHaveBeenCalledWith("old", expect.anything());
  results(0, 1);
  expect(screen.getByRole("status")).toHaveTextContent(/^1 of 1$/);
  unmount();
  expect(h.views[0].dispose).toHaveBeenCalled();
});

test("while the agent works only its screen is searched, and the count says so", async () => {
  const { input, agent } = open("alternate", { text: "screen", how: "screen", complete: false });
  await flush();
  fireEvent.change(input, { target: { value: "x" } });
  results(-1, 0);
  expect(h.views).toHaveLength(0);
  expect(latest().on).toBe(agent);
  expect(screen.getByRole("status")).toHaveTextContent("No matches on screen");
});
