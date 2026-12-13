import type { ILink, ILinkHandler, ILinkProvider, Terminal } from "@xterm/xterm";
import { openLink, terminalHasFiles, terminalOpenFile } from "./bridge";
import { errorText } from "./format";

/** hint: where the link under the pointer goes, "" when the pointer leaves it. say: why one didn't open. */
export type LinkCalls = { hint: (text: string) => void; say: (text: string) => void };

// @xterm/addon-web-links joins only the lines xterm wrapped itself, so a link in history the core painted again (one
// hard line a row) would open cut off. Hence this provider.
const URLS = /https?:\/\/[^\s"'`<>{}|\\^*─-▟]+/gi;
// A run of characters that can name a file, and its line: `:42`, `:42:7`, `:42-50`, `#L42`. The brain says which are files.
const PATHS = /([^\s"'`<>{}|:,;*?=#─-▟]+)(?:(?::|#L)(\d+)(?:[:-]L?\d+)?)?/g;
const MAX_ROWS = 40;
const FILES_WAIT_MS = 500;

/** The text around a row, rows that continue each other joined, and the cell of each character (from 1, as xterm counts).
 *  shortcut: an unrelated line right after one that fills the last column is joined too; upgrade if an agent prints that. */
export function textAround(term: Pick<Terminal, "buffer" | "cols">, row: number) {
  const buffer = term.buffer.active;
  const filled = (y: number, x: number) => !!buffer.getLine(y)?.getCell(x)?.getChars().trim();
  const continues = (y: number) => !!buffer.getLine(y)?.isWrapped || (filled(y - 1, term.cols - 1) && filled(y, 0));
  let first = row;
  let last = row;
  while (row - first < MAX_ROWS && continues(first)) first--;
  while (last - row < MAX_ROWS && continues(last + 1)) last++;
  let text = "";
  const at: { x: number; y: number }[] = [];
  for (let y = first; y <= last; y++) {
    const line = buffer.getLine(y);
    for (let x = 0; line && x < term.cols; x++) {
      const cell = line.getCell(x);
      if (!cell?.getWidth()) continue; // the second half of a wide character
      const chars = cell.getChars() || " ";
      for (let i = 0; i < chars.length; i++) at.push({ x: x + 1, y: y + 1 });
      text += chars;
    }
  }
  return { text, at };
}

/** A link without the brackets around it and the punctuation after it: "(src/a.ts)." but not "app/[id]/page.ts". */
function bare(word: string): [skip: number, text: string] {
  let text = word;
  let skip = 0;
  for (const [open, close] of ["()", "[]"]) {
    text = text.replace(/[.,:;!?]+$/, "");
    const extra = text.split(open).length - text.split(close).length;
    if (extra > 0 && text.startsWith(open)) { text = text.slice(1); skip++; }
    if (extra < 0 && text.endsWith(close)) text = text.slice(0, -1);
    if (text.startsWith(open) && text.endsWith(close)) { text = text.slice(1, -1); skip++; }
  }
  return [skip, text.replace(/[.,:;!?]+$/, "")];
}

async function web(url: string, { say }: LinkCalls) {
  try {
    if (!["http:", "https:"].includes(new URL(url).protocol)) return;
    await openLink(url);
  } catch (e) {
    say(`Couldn’t open the link: ${errorText(e)}`);
  }
}

/** Links an agent printed with their own address (OSC 8). xterm already leaves out any that isn't http or https. */
export const linkHandler = (calls: LinkCalls): ILinkHandler => ({
  activate: (e, url) => void (e.metaKey && web(url, calls)),
  hover: (_, url) => calls.hint(url),
  leave: () => calls.hint(""),
});

/** Web addresses and the agent's own files in plain output. One provider for both: xterm shows no link of a row until
 *  every provider answered, so the wait for the brain is limited here. */
export function linkProvider(term: Terminal, address: string, calls: LinkCalls): ILinkProvider {
  return {
    provideLinks(row, done) {
      const { text, at } = textAround(term, row - 1);
      const onRow = (from: number, length: number) => at[from].y <= row && at[from + length - 1].y >= row;
      const link = (from: number, shown: string, open: () => void): ILink => ({
        range: { start: at[from], end: at[from + shown.length - 1] }, text: shown,
        activate: (e) => { if (e.metaKey) open(); },
        hover: () => calls.hint(shown), leave: () => calls.hint(""),
      });
      const urls = [...text.matchAll(URLS)].flatMap((m) => {
        const url = bare(m[0])[1];
        return URL.canParse(url) && onRow(m.index, url.length) ? [link(m.index, url, () => void web(url, calls))] : [];
      });
      const files = [...text.replace(URLS, (u) => " ".repeat(u.length)).matchAll(PATHS)].flatMap((m) => {
        const [skip, path] = bare(m[1]);
        if (!/\/|\.[a-z]\w*$/i.test(path) || !onRow(m.index, m[0].length)) return [];
        const line = m[2] ? Number(m[2]) : undefined;
        // the link is the path and its line, without a bracket or full stop around them
        const shown = m[1].length === skip + path.length ? m[0].slice(skip) : path;
        const open = () => void terminalOpenFile(address, path, line).catch((e) => calls.say(errorText(e)));
        return [{ path, link: link(m.index + skip, shown, open) }];
      }).slice(0, 50);
      if (!files.length || address.includes("/")) return done(urls); // another machine's files aren't on this Mac
      const none = new Promise<null>((r) => setTimeout(() => r(null), FILES_WAIT_MS));
      void Promise.race([terminalHasFiles(address, files.map((f) => f.path)), none])
        .catch(() => null)
        .then((r) => done([...urls, ...files.filter((_, i) => r?.found[i]).map((f) => f.link)]));
    },
  };
}

/** Paths as Terminal.app puts them in a prompt: a backslash before anything a shell would read. */
export const shellPaths = (paths: string[]) =>
  paths.map((p) => p.replace(/[^\p{L}\p{M}\p{N}_\-./,:@%+=~]/gu, "\\$&") + " ").join("");
