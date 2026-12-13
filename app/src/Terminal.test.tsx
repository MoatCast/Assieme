import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

const h = vi.hoisted(() => {
  const state = { webglFails: false };
  const xterms: InstanceType<typeof FakeXterm>[] = [];
  class FakeXterm {
    written: string[] = [];
    addons: unknown[] = [];
    dataHandler: (d: string) => void = () => {};
    cols = 100;
    rows = 30;
    options: { theme?: Record<string, string> };
    constructor(o: { theme?: Record<string, string> } = {}) {
      this.options = o;
      xterms.push(this);
    }
    open() {}
    loadAddon(a: unknown) {
      this.addons.push(a);
    }
    write(d: string | Uint8Array) {
      this.written.push(typeof d === "string" ? d : new TextDecoder().decode(d));
    }
    onData(f: (d: string) => void) {
      this.dataHandler = f;
      return { dispose() {} };
    }
    keyHandler: (e: KeyboardEvent) => boolean = () => true;
    attachCustomKeyEventHandler(f: (e: KeyboardEvent) => boolean) {
      this.keyHandler = f;
    }
    blurred = false;
    blur() {
      this.blurred = true;
    }
    dispose() {}
  }
  return { state, xterms, FakeXterm };
});
const xterms = h.xterms;
vi.mock("@xterm/xterm", () => ({ Terminal: h.FakeXterm }));
vi.mock("@xterm/addon-fit", () => ({ FitAddon: class { fit() {} } }));
vi.mock("@xterm/addon-canvas", () => ({ CanvasAddon: class { kind = "canvas"; } }));
vi.mock("@xterm/addon-webgl", () => ({
  WebglAddon: class {
    kind = "webgl";
    constructor() {
      if (h.state.webglFails) throw new Error("no webgl");
    }
    onContextLoss() {}
    dispose() {}
  },
}));

const handle = { input: vi.fn(), resize: vi.fn(), close: vi.fn() };
let lastOpen: { observe: boolean; onData: (b: Uint8Array) => void; onClose: (w: string) => void } | null = null;
const openTerminal = vi.fn(async (_a: string, _c: number, _r: number, observe: boolean, onData: (b: Uint8Array) => void, onClose: (w: string) => void) => {
  lastOpen = { observe, onData, onClose };
  return handle;
});
const readTerminal = vi.fn(async () => "herdr screen");
vi.mock("./bridge", () => ({
  openTerminal: (...a: Parameters<typeof openTerminal>) => openTerminal(...a),
  readTerminal: (...a: unknown[]) => readTerminal(...(a as [])),
}));

import Terminal from "./Terminal";
import { flush } from "./test/helpers";


beforeEach(() => {
  xterms.length = 0;
  h.state.webglFails = false;
  lastOpen = null;
  vi.clearAllMocks();
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

test("assieme session attaches and writes bytes", async () => {
  render(<Terminal session="assieme" address="t3" />);
  await flush();
  expect(openTerminal).toHaveBeenCalledTimes(1);
  expect(lastOpen!.observe).toBe(false); // it has to size the terminal, or the agent draws for 200 columns
  act(() => lastOpen!.onData(new TextEncoder().encode("hello")));
  expect(xterms[0].written.join("")).toContain("hello");
});

test("other session never attaches", async () => {
  render(<Terminal session="default" address="t1" />);
  await flush();
  expect(readTerminal).toHaveBeenCalledWith("default", "t1");
  expect(openTerminal).not.toHaveBeenCalled();
  expect(xterms[0].written.join("")).toContain("herdr screen");
  expect(screen.queryByText("Type here")).toBeNull();
});

test("falls back to canvas when webgl fails", async () => {
  h.state.webglFails = true;
  render(<Terminal session="assieme" address="t3" />);
  await flush();
  expect(xterms[0].addons.some((a) => (a as { kind?: string }).kind === "canvas")).toBe(true);
  expect(screen.getAllByText("Fast drawing is off for this terminal.")).toHaveLength(1);
});

test("closing the component closes the stream", async () => {
  const { unmount } = render(<Terminal session="assieme" address="t3" />);
  await flush();
  unmount();
  expect(handle.close).toHaveBeenCalled();
});

test("keys reach the agent only after Type here, on the same stream", async () => {
  render(<Terminal session="assieme" address="t3" />);
  await flush();
  act(() => xterms[xterms.length - 1].dataHandler("x"));
  expect(handle.input).not.toHaveBeenCalled();
  fireEvent.click(screen.getByText("Type here"));
  await flush();
  expect(openTerminal).toHaveBeenCalledTimes(1);
  act(() => xterms[xterms.length - 1].dataHandler("x"));
  expect(handle.input).toHaveBeenCalledWith("x");
});

test("reattaches after the stream closes", async () => {
  vi.useFakeTimers();
  render(<Terminal session="assieme" address="t3" />);
  await flush();
  act(() => lastOpen!.onClose("lost"));
  expect(screen.getByText("Reconnecting…")).toBeInTheDocument();
  await act(async () => {
    vi.advanceTimersByTime(1000);
  });
  expect(openTerminal).toHaveBeenCalledTimes(2);
});

test("a lost stream is released before reconnecting", async () => {
  vi.useFakeTimers();
  render(<Terminal session="assieme" address="t3" />);
  await flush();
  act(() => lastOpen!.onClose("lost"));
  expect(handle.close).toHaveBeenCalledTimes(1);
});

test("a finished agent stops retrying", async () => {
  vi.useFakeTimers();
  render(<Terminal session="assieme" address="t3" />);
  await flush();
  openTerminal.mockRejectedValueOnce("t3 has finished");
  act(() => lastOpen!.onClose("lost"));
  await act(async () => {
    vi.advanceTimersByTime(1000);
  });
  await flush();
  expect(screen.getByText("This agent has finished.")).toBeInTheDocument();
  expect(screen.queryByText("Reconnecting…")).toBeNull();
  await act(async () => {
    vi.advanceTimersByTime(60000);
  });
  expect(openTerminal).toHaveBeenCalledTimes(2);
});

test("an agent started again at another address no longer reads as finished", async () => {
  openTerminal.mockRejectedValueOnce("t3 has finished");
  const { rerender } = render(<Terminal session="assieme" address="t3" />);
  await flush();
  expect(screen.getByText("This agent has finished.")).toBeInTheDocument();
  rerender(<Terminal session="assieme" address="t4" />);
  await flush();
  expect(screen.queryByText("This agent has finished.")).toBeNull();
});

test("typing prop opens ready to type", async () => {
  render(<Terminal session="assieme" address="t1" typing />);
  await flush();
  expect(lastOpen!.observe).toBe(false);
  expect(screen.queryByText("Type here")).toBeNull();
});

test("a pane opened after its agent finished shows the last screen", async () => {
  openTerminal.mockRejectedValueOnce("t9 has finished");
  readTerminal.mockResolvedValueOnce("last words\nError: boom");
  render(<Terminal session="assieme" address="t9" />);
  await flush();
  await flush();
  expect(readTerminal).toHaveBeenCalledWith("assieme", "t9");
  expect(xterms[0].written.join("")).toContain("Error: boom");
  expect(screen.getByText("This agent has finished.")).toBeInTheDocument();
});

test("the terminal's ground and text come from the --color-terminal tokens", async () => {
  document.documentElement.style.setProperty("--color-terminal", "test-ground");
  document.documentElement.style.setProperty("--color-terminal-text", "test-text");
  render(<Terminal session="assieme" address="t3" />);
  await flush();
  const theme = xterms[0].options.theme!;
  expect([theme.background, theme.cursorAccent, theme.black]).toEqual(["test-ground", "test-ground", "test-ground"]);
  expect([theme.foreground, theme.cursor, theme.white]).toEqual(["test-text", "test-text", "test-text"]);
  document.documentElement.style.removeProperty("--color-terminal");
  document.documentElement.style.removeProperty("--color-terminal-text");
});

test("reads to VoiceOver, and ⌘L leaves the terminal while Escape still reaches the agent", async () => {
  render(<Terminal session="assieme" address="t1" typing />);
  await flush();
  const term = xterms[0];
  expect((term.options as { screenReaderMode?: boolean }).screenReaderMode).toBe(true);
  expect(screen.queryByText("⌘L leaves the terminal")).toBeNull(); // the frame header says it
  const key = (init: KeyboardEventInit) => new KeyboardEvent("keydown", init);
  expect(term.keyHandler(key({ key: "Escape" }))).toBe(true);
  expect(term.keyHandler(key({ key: "Tab" }))).toBe(true);
  expect(term.keyHandler(key({ key: "l", metaKey: true }))).toBe(false);
  expect(term.blurred).toBe(true);
  expect(document.activeElement?.className).toBe("terminal");
});

test("hands what the agent prints to onText", async () => {
  const onText = vi.fn();
  render(<Terminal session="assieme" address="t1" onText={onText} />);
  await flush();
  lastOpen!.onData(new TextEncoder().encode("code ABCD-1234"));
  expect(onText).toHaveBeenCalledWith("code ABCD-1234");
});
