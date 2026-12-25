import { useEffect, useRef, useState } from "react";
import { Terminal as Xterm } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { WebglAddon } from "@xterm/addon-webgl";
import { CanvasAddon } from "@xterm/addon-canvas";
import "@xterm/xterm/css/xterm.css";
import "./Terminal.css";
import { ELSEWHERE, onFileDrop, onTerminalShown, openTerminal, readTerminal, terminalGo, type TerminalHandle } from "./bridge";
import { Key, TextAction } from "./ui";
import { linkHandler, linkProvider, shellPaths } from "./terminalLinks";
import TerminalFind from "./TerminalFind";

/** typing: open ready to type (focus and Reply) instead of watch-only. onText: what the agent prints, as text.
 *  own: this is the agent's own window, which takes its terminal from any other. onElsewhere: whether the terminal
 *  shows in another window instead, for the header around it. */
type Props = {
  session: string; address: string; typing?: boolean; onText?: (text: string) => void;
  own?: boolean; onElsewhere?: (elsewhere: boolean) => void;
};

const BACKOFF_MS = [1000, 2000, 4000, 8000, 16000, 30000];
const NOTE_MS = 6000;
const REPAINT_MS = 1000;
/** Lines kept above the screen; the bridge asks the core for as many (HISTORY in bridge.rs). */
const HISTORY = 10_000;
/** Empties the screen and the history: the next bytes bring both again. */
const CLEAR = "\x1b[?1049l\x1b[H\x1b[2J\x1b[3J";

/** One agent's terminal. `assieme` agents stream live (watch first, "Type here" to type); others are read-only. */
// The terminal's own palette lives in tokens.css (--color-ansi-*). Its ground and text are --color-terminal and
// --color-terminal-text. xterm takes colours, not CSS variables, so they are read when a terminal opens.
const ANSI = ["selectionBackground", "red", "green", "yellow", "blue", "magenta", "cyan", "brightBlack", "brightRed", "brightGreen", "brightYellow", "brightBlue", "brightMagenta", "brightCyan", "brightWhite"] as const;
function theme() {
  const css = getComputedStyle(document.documentElement);
  const read = (name: string) => css.getPropertyValue(name).trim();
  const ground = read("--color-terminal");
  const text = read("--color-terminal-text");
  const palette = Object.fromEntries(ANSI.map((k) => [k, read(`--color-ansi-${k.replace(/[A-Z]/g, (c) => "-" + c.toLowerCase())}`)]));
  return { ...palette, background: ground, cursorAccent: ground, black: ground, foreground: text, cursor: text, white: text };
}

export default function Terminal({ session, address, typing: startTyping = false, onText, own = false, onElsewhere }: Props) {
  const box = useRef<HTMLDivElement>(null);
  const outer = useRef<HTMLDivElement>(null);
  const said = useRef(onText);
  said.current = onText;
  const [typing, setTyping] = useState(startTyping);
  const [slowDrawing, setSlowDrawing] = useState(false);
  const [reconnecting, setReconnecting] = useState(false);
  const [finished, setFinished] = useState(false);
  const [unread, setUnread] = useState(false); // a read-only terminal whose output could not be read
  // Another window shows this terminal (Paper "More windows 4"); `showHere` takes it.
  const [elsewhere, setElsewhere] = useState(false);
  const elsewhereNow = useRef(false);
  elsewhereNow.current = elsewhere;
  const showHere = useRef(() => {});
  const toldElsewhere = useRef(onElsewhere);
  toldElsewhere.current = onElsewhere;
  const [note, setNote] = useState("");
  const [link, setLink] = useState(""); // where the link under the pointer goes: an agent's words can hide it
  const xterm = useRef<Xterm>(null);
  const [finding, setFinding] = useState<Xterm | null>(null); // the terminal ⌘F was pressed in
  const live = session === "assieme";
  const typingNow = useRef(startTyping);
  typingNow.current = typing;

  useEffect(() => toldElsewhere.current?.(elsewhere), [elsewhere]);

  useEffect(() => {
    if (!note) return;
    const gone = setTimeout(() => setNote(""), NOTE_MS);
    return () => clearTimeout(gone);
  }, [note]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!e.metaKey || e.ctrlKey || e.altKey || e.shiftKey || e.key.toLowerCase() !== "f") return;
      const sheet = document.querySelector("[aria-modal='true']");
      const all = [...(sheet ?? document).querySelectorAll(".terminal:not(.xterm)")];
      // the one being used; else the only one; else, among the tiles of All terminals, the one under the pointer
      const meant = all.find((t) => t.contains(document.activeElement)) ?? (all.length === 1 ? all[0] : all.find((t) => t.matches(":hover")));
      if (!meant || meant !== outer.current) return;
      e.preventDefault();
      e.stopPropagation();
      setFinding(xterm.current);
      meant.querySelector<HTMLInputElement>(".terminal-find input")?.select(); // open already: type the next words
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, []);

  useEffect(() => {
    const calls = { hint: setLink, say: setNote };
    const term = new Xterm({
      // --text-xs on --leading-code: WebKit makes Plex Mono 15 px tall at 12, and 15 × 1.2 = 18
      fontFamily: '"IBM Plex Mono", ui-monospace, monospace', fontSize: 12, lineHeight: 1.2, convertEol: false, theme: theme(),
      scrollback: HISTORY, linkHandler: linkHandler(calls),
      allowProposedApi: true, // find marks its matches through it
      screenReaderMode: true, // VoiceOver reads what the agent prints
    });
    xterm.current = term;
    if (live) term.registerLinkProvider(linkProvider(term, address, calls));
    // Shift-Return is a new line in the prompt, not Return: Esc then Return, which Claude Code, Codex and zsh all read so.
    // ⌘L leaves the terminal, which otherwise keeps Tab, Shift-Tab and Escape for the agent. (In the main window,
    // Window's own ⌘L takes it first and goes to the list.)
    term.attachCustomKeyEventHandler((e) => {
      if (e.key === "Enter" && e.shiftKey && !e.metaKey && !e.altKey && !e.ctrlKey && !e.isComposing) {
        e.preventDefault();
        if (e.type === "keydown") term.input("\x1b\r");
        return false;
      }
      if (e.type !== "keydown" || !e.metaKey || e.altKey || e.ctrlKey || e.shiftKey || e.key.toLowerCase() !== "l") return true;
      e.preventDefault();
      term.blur();
      outer.current?.focus();
      return false;
    });
    const decoder = new TextDecoder();
    let again = false; // a reconnect: its first bytes paint the history again
    const write = (b: Uint8Array) => {
      if (again) {
        term.write(CLEAR);
        // xterm takes the emptied history for the person scrolling up, and stops there.
        // shortcut: a fixed second, upgrade if a slow machine's history takes longer to arrive.
        setTimeout(() => !stopped && term.scrollToBottom(), REPAINT_MS);
      }
      again = false;
      term.write(b);
      said.current?.(decoder.decode(b, { stream: true }));
    };
    const fit = new FitAddon();
    term.loadAddon(fit);
    term.open(box.current!);
    // xterm has just heard it here for links; further out it would report it to the agent as a plain click, without the ⌘.
    box.current!.querySelector<HTMLElement>(".xterm-screen")!.addEventListener("mousedown", (e) => {
      if (!e.metaKey) return;
      e.preventDefault();
      e.stopPropagation();
    });
    const useCanvas = () => {
      term.loadAddon(new CanvasAddon());
      setSlowDrawing(true);
    };
    try {
      const webgl = new WebglAddon();
      webgl.onContextLoss(() => {
        webgl.dispose();
        useCanvas();
      });
      term.loadAddon(webgl);
    } catch {
      useCanvas();
    }
    try {
      fit.fit();
    } catch {
      /* not laid out yet */
    }

    let handle: TerminalHandle | null = null;
    let stopped = false;
    let attempt = 0;
    let retry: ReturnType<typeof setTimeout> | undefined;
    let mine = own; // held here: every open takes it, so after a lost connection it returns to this window
    let stream = 0; // the stream being opened or held; a stream let go ends unheard
    setElsewhere(false);
    setUnread(false);
    const input = term.onData((d) => {
      if (typingNow.current && handle) void handle.input(d);
    });

    const connect = async () => {
      const at = ++stream;
      try {
        // Never watch-only: only an attach that sizes the terminal lets the agent draw for this pane (it starts at 200 columns).
        const opened = await openTerminal(address, term.cols, term.rows, false, write, () => {
          if (stopped || at !== stream) return;
          void handle?.close(); // release the bridge's side of the lost stream
          handle = null;
          again = true;
          setReconnecting(true);
          retry = setTimeout(connect, BACKOFF_MS[Math.min(attempt++, BACKOFF_MS.length - 1)]);
        }, mine);
        if (stopped || at !== stream) return void opened.close();
        handle = opened;
        mine = true;
        attempt = 0;
        setReconnecting(false);
        setElsewhere(false);
        setFinished(false); // this one runs: the agent was started again at another address
      } catch (e) {
        if (stopped || at !== stream) return;
        if (String(e).includes(ELSEWHERE)) {
          again = true; // coming back clears the screen first, as a reconnect does
          setReconnecting(false);
          setElsewhere(true);
          return;
        }
        setElsewhere(false); // free, or failing: the other window no longer has it
        if (String(e).includes("finished")) {
          setReconnecting(false);
          setFinished(true); // nothing to reattach to: stop retrying
          // A pane opened after the agent quit still shows how it ended. One with history has more than this reads.
          if (term.buffer.active.baseY === 0) void readTerminal(session, address)
            .then(({ text }) => !stopped && term.write(CLEAR + text.replace(/\r?\n/g, "\r\n")))
            .catch(() => {});
          return;
        }
        setReconnecting(true);
        retry = setTimeout(connect, BACKOFF_MS[Math.min(attempt++, BACKOFF_MS.length - 1)]);
      }
    };
    const drops = live ? onFileDrop((paths, x, y) => {
      if (!box.current?.contains(document.elementFromPoint(x, y)) || !handle) return;
      if (address.includes("/")) return setNote("Files on this Mac can’t be dropped into an agent on another machine.");
      if (paths.some((p) => /\p{Cc}/u.test(p))) return setNote("That file’s name has characters a prompt can’t take.");
      setTyping(typingNow.current = true);
      term.paste(shellPaths(paths)); // never sent: the person adds words and presses Return
      term.focus();
    }) : null;
    // Another window took it: let go, and hear nothing more from the stream. Free: come back, if it was taken from here.
    const shown = live ? onTerminalShown(address, (where) => {
      if (stopped) return;
      if (where === "elsewhere") {
        stream++;
        clearTimeout(retry);
        void handle?.close();
        handle = null;
        mine = false;
        again = true;
        setReconnecting(false);
        setElsewhere(true);
      } else if (where === "free" && elsewhereNow.current) void connect(); // a lost connection's own free: its retry runs
    }) : null;
    showHere.current = () => {
      mine = true;
      void connect();
    };
    if (live) void connect();
    else void readTerminal(session, address).then(({ text }) => term.write(text.replace(/\r?\n/g, "\r\n")), () => !stopped && setUnread(true));

    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(() => {
      try {
        fit.fit();
        void handle?.resize(term.cols, term.rows);
      } catch {
        /* hidden */
      }
    });
    observer?.observe(box.current!);

    return () => {
      stopped = true;
      clearTimeout(retry);
      observer?.disconnect();
      input.dispose();
      void drops?.then((off) => off());
      void shown?.then((off) => off());
      void handle?.close();
      term.dispose();
      setLink("");
      setFinding(null);
    };
  }, [session, address, live, own]);

  return (
    <div className="terminal" ref={outer} tabIndex={-1} onMouseDown={(e) => {
      // a press on the edge is meant for the terminal, not for the frame around it
      if (!xterm.current || (e.target as Element).closest("button, input, .xterm, .terminal-elsewhere, .terminal-note")) return;
      e.preventDefault();
      xterm.current.focus();
    }}>
      <div className="terminal-bar">
        {live && !typing && !finished && (
          <button type="button" onClick={() => setTyping(true)}>
            Type here
          </button>
        )}
        {reconnecting && <span className="terminal-note">Reconnecting…</span>}
        {finished && <span className="terminal-note">This agent has finished.</span>}
        {unread && <span className="terminal-note" role="status">This terminal’s output could not be read.</span>}
        {note && <span className="terminal-note" role="status">{note}</span>}
        {slowDrawing && <span className="terminal-note">Fast drawing is off for this terminal.</span>}
      </div>
      <div className="terminal-view">
        <div ref={box} className="terminal-screen" />
        {finding && <TerminalFind term={finding} history={() => readTerminal(session, address)}
          onClose={() => { setFinding(null); finding.focus(); }} />}
        {link && <span className="terminal-link">⌘-click to open {link}</span>}
        {elsewhere && (
          <div className="terminal-elsewhere">
            <p>This terminal is open in another window.</p>
            <div>
              <Key onClick={() => void terminalGo(address).catch(() => {})}>Go to that window</Key>
              <TextAction onClick={() => showHere.current()}>Show it here</TextAction>
            </div>
          </div>
        )}
      </div>
    </div>
  );
}
