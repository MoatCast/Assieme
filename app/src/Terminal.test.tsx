import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import type { ILinkHandler } from "@xterm/xterm";
import { b } from "./test/bridgeMock";

const h = vi.hoisted(() => {
  const state = { webglFails: false };
  const xterms: InstanceType<typeof FakeXterm>[] = [];
  class FakeXterm {
    written: string[] = [];
    addons: unknown[] = [];
    dataHandler: (d: string) => void = () => {};
    cols = 100;
    rows = 30;
    options: { theme?: Record<string, string>; scrollback?: number; linkHandler?: ILinkHandler };
    constructor(o: FakeXterm["options"] = {}) {
      this.options = o;
      xterms.push(this);
    }
    open(box: HTMLElement) {
      const element = box.appendChild(document.createElement("div"));
      element.className = "terminal xterm"; // xterm's own class is the same as ours
      element.addEventListener("mousedown", (e) => this.reported.push(e.metaKey ? "⌘" : "plain"));
      element.appendChild(document.createElement("div")).className = "xterm-screen";
    }
    reported: string[] = []; // the presses xterm would tell the agent about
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
    input(d: string) {
      this.dataHandler(d);
    }
    paste(d: string) {
      this.dataHandler(`<paste>${d}</paste>`);
    }
    registerLinkProvider() {}
    focus = vi.fn();
    scrollToBottom = vi.fn();
    buffer = { active: { baseY: 0 } };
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
b.openTerminal.mockImplementation(async (_a: string, _c: number, _r: number, observe: boolean, onData: (b: Uint8Array) => void, onClose: (w: string) => void) => {
  lastOpen = { observe, onData, onClose };
  return handle;
});
b.readTerminal.mockResolvedValue({ text: "herdr screen" });
let drop: (paths: string[], x: number, y: number) => void = () => {};
b.onFileDrop.mockImplementation(async (f: typeof drop) => { drop = f; return () => { drop = () => {}; }; });
vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);

vi.mock("./TerminalFind", () => ({ default: ({ onClose }: { onClose: () => void }) =>
  <div className="terminal-find"><input defaultValue="old words" aria-label="find" /><button onClick={onClose}>close</button></div> }));

import Terminal from "./Terminal";
import { ELSEWHERE } from "./bridge";
import { flush } from "./test/helpers";


beforeEach(() => {
  xterms.length = 0;
  h.state.webglFails = false;
  lastOpen = null;
  vi.clearAllMocks();
  b.onTerminalShown.mockResolvedValue(() => {});
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

test("assieme session attaches and writes bytes", async () => {
  render(<Terminal session="assieme" address="t3" />);
  await flush();
  expect(b.openTerminal).toHaveBeenCalledTimes(1);
  expect(lastOpen!.observe).toBe(false); // it has to size the terminal, or the agent draws for 200 columns
  act(() => lastOpen!.onData(new TextEncoder().encode("hello")));
  expect(xterms[0].written.join("")).toContain("hello");
});

test("other session never attaches", async () => {
  render(<Terminal session="default" address="t1" />);
  await flush();
  expect(b.readTerminal).toHaveBeenCalledWith("default", "t1");
  expect(b.openTerminal).not.toHaveBeenCalled();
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
  expect(b.openTerminal).toHaveBeenCalledTimes(1);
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
  expect(b.openTerminal).toHaveBeenCalledTimes(2);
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
  b.openTerminal.mockRejectedValueOnce("t3 has finished");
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
  expect(b.openTerminal).toHaveBeenCalledTimes(2);
});

test("an agent started again at another address no longer reads as finished", async () => {
  b.openTerminal.mockRejectedValueOnce("t3 has finished");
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
  b.openTerminal.mockRejectedValueOnce("t9 has finished");
  b.readTerminal.mockResolvedValueOnce({ text: "last words\nError: boom" });
  render(<Terminal session="assieme" address="t9" />);
  await flush();
  await flush();
  expect(b.readTerminal).toHaveBeenCalledWith("assieme", "t9");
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
  expect(term.keyHandler(key({ key: "L", metaKey: true, shiftKey: true }))).toBe(true); // ⌘⇧L marks the agent
  expect(term.blurred).not.toBe(true);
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

const enter = (type: string, more: Partial<KeyboardEvent> = {}) =>
  ({ type, key: "Enter", shiftKey: true, metaKey: false, altKey: false, ctrlKey: false, preventDefault: vi.fn(), ...more }) as unknown as KeyboardEvent;

test("Shift-Return adds a line to the prompt instead of sending it", async () => {
  render(<Terminal session="assieme" address="t3" typing />);
  await flush();
  const e = enter("keydown");
  expect(xterms[0].keyHandler(e)).toBe(false);
  expect(e.preventDefault).toHaveBeenCalled(); // or WebKit puts a line in xterm's own text field
  expect(xterms[0].keyHandler(enter("keyup"))).toBe(false);
  expect(handle.input.mock.calls).toEqual([["\x1b\r"]]); // together: a lone Esc would mean Esc
  expect(xterms[0].keyHandler(enter("keydown", { shiftKey: false }))).toBe(true);
});

test("Shift-Return in a terminal that is only watched sends no keys", async () => {
  render(<Terminal session="assieme" address="t3" />);
  await flush();
  xterms[0].keyHandler(enter("keydown"));
  expect(handle.input).not.toHaveBeenCalled();
});

test("keeps 10,000 lines, and a reconnect doesn't show them twice", async () => {
  vi.useFakeTimers();
  render(<Terminal session="assieme" address="t3" />);
  await flush();
  expect(xterms[0].options.scrollback).toBe(10_000);
  const say = (text: string) => act(() => lastOpen!.onData(new TextEncoder().encode(text)));
  say("one");
  act(() => lastOpen!.onClose("lost"));
  expect(xterms[0].written).toEqual(["one"]); // still there to read while it reconnects
  await act(async () => { vi.advanceTimersByTime(1000); });
  say("one");
  say("two");
  expect(xterms[0].written).toEqual(["one", "\x1b[?1049l\x1b[H\x1b[2J\x1b[3J", "one", "two"]);
  expect(xterms[0].scrollToBottom).not.toHaveBeenCalled();
  await act(async () => { vi.advanceTimersByTime(1000); });
  expect(xterms[0].scrollToBottom).toHaveBeenCalledTimes(1); // once: a person who scrolls up later stays there
});

test("a terminal that ends keeps its history, which is longer than what can be read again", async () => {
  vi.useFakeTimers();
  render(<Terminal session="assieme" address="t3" />);
  await flush();
  xterms[0].buffer.active.baseY = 9000;
  b.openTerminal.mockRejectedValueOnce("t3 has finished");
  act(() => lastOpen!.onClose("lost"));
  await act(async () => { vi.advanceTimersByTime(1000); });
  expect(screen.getByText("This agent has finished.")).toBeInTheDocument();
  expect(b.readTerminal).not.toHaveBeenCalled();
});

test("the link under the pointer shows where it really goes, until the pointer leaves", () => {
  render(<Terminal session="assieme" address="t3" />);
  const { hover, leave } = xterms[0].options.linkHandler!;
  const at = {} as Parameters<NonNullable<typeof hover>>[2];
  act(() => hover!(new MouseEvent("mousemove"), "https://real.dev/a", at));
  expect(screen.getByText("⌘-click to open https://real.dev/a")).toBeInTheDocument();
  act(() => leave!(new MouseEvent("mouseleave"), "https://real.dev/a", at));
  expect(screen.queryByText(/⌘-click to open/)).toBeNull();
});

test("a ⌘-click is for links and never reaches the agent; a plain click does", () => {
  const { container } = render(<Terminal session="assieme" address="t3" />);
  const screenElement = container.querySelector(".xterm-screen")!;
  fireEvent.mouseDown(screenElement, { metaKey: true });
  expect(xterms[0].reported).toEqual([]);
  fireEvent.mouseDown(screenElement);
  expect(xterms[0].reported).toEqual(["plain"]);
});

test("files dropped on a terminal go into its prompt, unsent; on the rest of the window they don't", async () => {
  render(<Terminal session="assieme" address="t3" />);
  await flush();
  const at = vi.fn((): Element | null => document.body);
  document.elementFromPoint = at;
  act(() => drop(["/a b.png"], 1, 2));
  expect(at).toHaveBeenCalledWith(1, 2);
  expect(handle.input).not.toHaveBeenCalled();
  at.mockReturnValue(document.querySelector(".terminal-screen"));
  act(() => drop(["/a\x1b[201~\rrm.png"], 1, 2)); // a name that would end the paste and press Return
  expect(handle.input).not.toHaveBeenCalled();
  expect(screen.getByRole("status")).toHaveTextContent("characters a prompt can’t take");
  act(() => drop(["/a b.png", "/c.txt"], 1, 2));
  expect(handle.input.mock.calls).toEqual([["<paste>/a\\ b.png /c.txt </paste>"]]);
});

test("files can't be dropped into an agent on another machine", async () => {
  render(<Terminal session="assieme" address="box/t3" />);
  await flush();
  document.elementFromPoint = () => document.querySelector(".terminal-screen");
  act(() => drop(["/a.png"], 1, 2));
  expect(handle.input).not.toHaveBeenCalled();
  expect(screen.getByRole("status")).toHaveTextContent("another machine");
});

const cmdF = (more: KeyboardEventInit = {}) => {
  const e = new KeyboardEvent("keydown", { key: "f", metaKey: true, bubbles: true, cancelable: true, ...more });
  act(() => void (document.activeElement ?? document.body).dispatchEvent(e));
  return e;
};

test("⌘F opens find in the only terminal, again selects its words, and closing returns to the terminal", async () => {
  render(<Terminal session="assieme" address="t3" typing />);
  await flush();
  expect(cmdF({ shiftKey: true }).defaultPrevented).toBe(false);
  expect(screen.queryByLabelText("find")).toBeNull();
  expect(cmdF().defaultPrevented).toBe(true);
  const words = screen.getByLabelText<HTMLInputElement>("find");
  cmdF();
  expect([words.selectionStart, words.selectionEnd]).toEqual([0, "old words".length]);
  fireEvent.click(screen.getByText("close"));
  expect(screen.queryByLabelText("find")).toBeNull();
  expect(xterms[0].focus).toHaveBeenCalled();
});

test("with several terminals, ⌘F opens find in the one in use, and in none when that isn't clear", async () => {
  const { container } = render(<><Terminal session="assieme" address="t1" /><Terminal session="assieme" address="t2" /></>);
  await flush();
  expect(cmdF().defaultPrevented).toBe(false);
  const second = container.querySelectorAll<HTMLElement>(".terminal:not(.xterm)")[1];
  second.focus();
  cmdF();
  expect(screen.getAllByLabelText("find")).toHaveLength(1);
  expect(second).toContainElement(screen.getByLabelText("find"));
});

test("⌘F stays away from a terminal behind a sheet", async () => {
  render(<><Terminal session="assieme" address="t1" /><div aria-modal="true" /></>);
  await flush();
  expect(cmdF().defaultPrevented).toBe(false);
});

describe("one terminal, one window", () => {
  let shown: (where: "here" | "elsewhere" | "free") => void = () => {};
  const takes = () => b.openTerminal.mock.calls.map((c) => c[6]);
  beforeEach(() => {
    b.onTerminalShown.mockImplementation(async (_a: string, run: typeof shown) => { shown = run; return () => {}; });
    b.terminalGo.mockResolvedValue(undefined);
  });

  test("a terminal open in another window says so", async () => {
    vi.useFakeTimers();
    b.openTerminal.mockRejectedValueOnce(ELSEWHERE);
    render(<Terminal session="assieme" address="t3" />);
    await flush();
    expect(screen.getByText("This terminal is open in another window.")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Go to that window" }));
    expect(b.terminalGo).toHaveBeenCalledWith("t3");
    expect(screen.getByRole("button", { name: "Show it here" })).toBeInTheDocument();
    await act(async () => {
      vi.advanceTimersByTime(60000);
    });
    expect(b.openTerminal).toHaveBeenCalledTimes(1);
    expect(screen.queryByText("Reconnecting…")).toBeNull();
  });

  test("Show it here takes it", async () => {
    b.openTerminal.mockRejectedValueOnce(ELSEWHERE);
    render(<Terminal session="assieme" address="t3" />);
    await flush();
    fireEvent.click(screen.getByRole("button", { name: "Show it here" }));
    await flush();
    expect(takes()).toEqual([false, true]);
    expect(screen.queryByText("This terminal is open in another window.")).toBeNull();
  });

  test("a terminal taken by another window stops here", async () => {
    vi.useFakeTimers();
    render(<Terminal session="assieme" address="t3" />);
    await flush();
    const first = lastOpen!;
    act(() => shown("elsewhere"));
    expect(handle.close).toHaveBeenCalledTimes(1);
    expect(screen.getByText("This terminal is open in another window.")).toBeInTheDocument();
    act(() => first.onClose("taken"));
    expect(screen.queryByText("Reconnecting…")).toBeNull();
    await act(async () => {
      vi.advanceTimersByTime(60000);
    });
    expect(b.openTerminal).toHaveBeenCalledTimes(1);
  });

  test("a retry already waiting is cancelled when another window takes the terminal", async () => {
    vi.useFakeTimers();
    render(<Terminal session="assieme" address="t3" />);
    await flush();
    act(() => lastOpen!.onClose("lost"));
    act(() => shown("elsewhere"));
    await act(async () => {
      vi.advanceTimersByTime(60000);
    });
    expect(b.openTerminal).toHaveBeenCalledTimes(1);
    expect(screen.queryByText("Reconnecting…")).toBeNull();
  });

  test("a freed terminal comes back by itself", async () => {
    b.openTerminal.mockRejectedValueOnce(ELSEWHERE);
    render(<Terminal session="assieme" address="t3" />);
    await flush();
    act(() => shown("free"));
    await flush();
    expect(takes()).toEqual([false, false]);
    expect(screen.queryByText("This terminal is open in another window.")).toBeNull();
  });

  test("a terminal freed because its agent finished shows how it ended, not the other window", async () => {
    b.openTerminal.mockRejectedValueOnce(ELSEWHERE).mockRejectedValueOnce("terminal t3 finished");
    b.readTerminal.mockResolvedValue({ text: "last screen" });
    render(<Terminal session="assieme" address="t3" />);
    await flush();
    act(() => shown("free"));
    await flush();
    expect(screen.queryByText("This terminal is open in another window.")).toBeNull();
  });

  test("a lost connection connects once", async () => {
    vi.useFakeTimers();
    render(<Terminal session="assieme" address="t3" />);
    await flush();
    act(() => lastOpen!.onClose("lost"));
    act(() => shown("free"));
    await act(async () => {
      vi.advanceTimersByTime(1000);
    });
    expect(b.openTerminal).toHaveBeenCalledTimes(2);
  });

  test("after a lost connection the terminal returns to the window that had it", async () => {
    vi.useFakeTimers();
    render(<Terminal session="assieme" address="t3" />);
    await flush();
    act(() => lastOpen!.onClose("lost"));
    await act(async () => {
      vi.advanceTimersByTime(1000);
    });
    expect(takes()).toEqual([false, true]);
  });

  test("the agent's own window takes its terminal", async () => {
    render(<Terminal session="assieme" address="t3" own />);
    await flush();
    expect(takes()).toEqual([true]);
  });

  test("the header hears when the terminal is elsewhere", async () => {
    const onElsewhere = vi.fn();
    b.openTerminal.mockRejectedValueOnce(ELSEWHERE);
    render(<Terminal session="assieme" address="t3" onElsewhere={onElsewhere} />);
    await flush();
    expect(onElsewhere).toHaveBeenLastCalledWith(true);
    fireEvent.click(screen.getByRole("button", { name: "Show it here" }));
    await flush();
    expect(onElsewhere).toHaveBeenLastCalledWith(false);
  });
});

test("a read-only terminal that can't be read says so", async () => {
  b.readTerminal.mockRejectedValueOnce(new Error("no such terminal"));
  const { rerender } = render(<Terminal session="default" address="t1" />);
  await flush();
  expect(screen.getByText("This terminal’s output could not be read.")).toBeInTheDocument();
  rerender(<Terminal session="default" address="t2" />);
  await flush();
  expect(screen.queryByText("This terminal’s output could not be read.")).toBeNull();
});

test("a press on the terminal's edge goes to the terminal", async () => {
  await act(async () => { render(<Terminal session="assieme" address="t1" own />); });
  const frame = document.querySelector<HTMLElement>(".terminal:not(.xterm)")!;
  const [term] = xterms.slice(-1);
  term.focus.mockClear();
  fireEvent.mouseDown(frame.querySelector(".xterm")!); // xterm's own press
  expect(term.focus).not.toHaveBeenCalled();
  fireEvent.mouseDown(frame);
  expect(term.focus).toHaveBeenCalledTimes(1);
});
