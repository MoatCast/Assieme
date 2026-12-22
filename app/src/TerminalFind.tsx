import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { Terminal as Xterm } from "@xterm/xterm";
import { SearchAddon } from "@xterm/addon-search";
import type { readTerminal } from "./bridge";
import { IconButton } from "./ui";

const Icon = ({ d }: { d: string }) => <svg width="12" height="12" viewBox="0 0 12 12" aria-hidden="true"><path d={d} /></svg>;

/** ⌘F in one terminal. A full-screen agent keeps its history to itself: it is read once, and shown here as text over the
 *  agent's own screen until the bar closes. The core refuses that read while the agent works; then the screen is searched. */
export default function TerminalFind({ term, history, onClose }:
  { term: Xterm; history: () => ReturnType<typeof readTerminal>; onClose: () => void }) {
  const [words, setWords] = useState("");
  const [found, setFound] = useState({ resultIndex: -1, resultCount: 0 });
  const [past, setPast] = useState("");
  const [searched, setSearched] = useState(term);
  const pastBox = useRef<HTMLDivElement>(null);
  const search = useRef<SearchAddon>(null);
  const [fullScreen] = useState(() => term.buffer.active.type === "alternate");

  useEffect(() => {
    if (!fullScreen) return;
    let stopped = false;
    void history().then((r) => {
      if (!stopped && r.how === "stitched") setPast((r.complete === false ? "Older output is not included.\n" : "") + r.text);
    }).catch(() => {}); // the screen is still searched
    return () => { stopped = true; };
  }, []);

  useEffect(() => {
    if (!past) return;
    const { theme, fontFamily, fontSize, lineHeight, scrollback } = term.options;
    // shortcut: keeps the width it opens with, upgrade if people resize the window while they search.
    const view = new Xterm({ theme, fontFamily, fontSize, lineHeight, scrollback, cols: term.cols, rows: term.rows,
      disableStdin: true, allowProposedApi: true, screenReaderMode: true });
    view.open(pastBox.current!);
    view.attachCustomKeyEventHandler((e) => {
      if (e.type === "keydown" && e.key === "Escape") onClose(); // a click on the text moves the keyboard there
      return true;
    });
    view.write("\x1b[?25l" + past.replace(/\r?\n/g, "\r\n"), () => setSearched(view));
    return () => view.dispose();
  }, [past, term]);

  const find = (text: string, next = false) => {
    const css = getComputedStyle(document.documentElement);
    const [match, edge] = ["--color-key-secondary", "--color-key"].map((name) => css.getPropertyValue(name).trim());
    search.current?.[next ? "findNext" : "findPrevious"](text, { decorations: {
      matchBackground: match, matchOverviewRuler: match, activeMatchBackground: match, activeMatchBorder: edge, activeMatchColorOverviewRuler: edge } });
  };

  useEffect(() => {
    const addon = new SearchAddon();
    searched.loadAddon(addon);
    addon.onDidChangeResults(setFound);
    search.current = addon;
    find(words);
    return () => addon.dispose();
  }, [searched]);

  const type = (text: string) => {
    setWords(text);
    searched.clearSelection(); // new words start from the newest output again
    find(text);
  };
  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === "Escape") onClose();
    else if (e.key === "Enter" && !e.nativeEvent.isComposing && e.target instanceof HTMLInputElement) find(words, e.shiftKey);
    else return;
    e.stopPropagation();
  };

  const { resultIndex: at, resultCount: count } = found;
  const where = fullScreen && searched === term ? " on screen" : "";
  return (
    <>
      {past && <div ref={pastBox} className="terminal-screen terminal-past" />}
      <div className="terminal-find" role="search" onKeyDown={onKeyDown}>
        <input autoFocus aria-label="Find in this terminal" value={words} autoCorrect="off" autoCapitalize="off" spellCheck={false}
          onChange={(e) => type(e.target.value)} />
        <span role="status">{!words ? "" : !count ? `No matches${where}`
          : at < 0 ? `${count.toLocaleString("en-US")}+ matches` : `${at + 1} of ${count}${where}`}</span>
        <button type="button" aria-label="Previous match" disabled={!words || !count} onClick={() => find(words)}><Icon d="M2.5 7.5 L6 4 L9.5 7.5" /></button>
        <button type="button" aria-label="Next match" disabled={!words || !count} onClick={() => find(words, true)}><Icon d="M2.5 4.5 L6 8 L9.5 4.5" /></button>
        <IconButton icon="close" aria-label="Close find" onClick={onClose} />
      </div>
    </>
  );
}
