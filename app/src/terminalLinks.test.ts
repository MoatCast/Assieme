import { Terminal, type ILink } from "@xterm/xterm";
import { beforeEach, expect, test, vi } from "vitest";
import { b } from "./test/bridgeMock";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);
import { linkHandler, linkProvider, shellPaths } from "./terminalLinks";

const calls = { hint: vi.fn(), say: vi.fn() };
const FILES = ["src/foo.ts", "/repo/a.ts", "app/[id]/page.ts", "Makefile"];
beforeEach(() => {
  vi.clearAllMocks();
  b.terminalHasFiles.mockImplementation(async (_: string, paths: string[]) => ({ found: paths.map((p) => FILES.includes(p)) }));
  b.terminalOpenFile.mockResolvedValue({ ok: true });
  b.openLink.mockResolvedValue(undefined);
});

/** The links of a row (from 1) of a real xterm that was sent `text`. */
async function linksOf(text: string, { cols = 80, row = 1, address = "t1" } = {}) {
  const term = new Terminal({ cols, rows: 10, allowProposedApi: true });
  await new Promise<void>((done) => term.write(text, done));
  return new Promise<ILink[]>((done) => linkProvider(term, address, calls).provideLinks(row, (l) => done(l ?? [])));
}
const click = (l: ILink, metaKey = true) => l.activate({ metaKey } as MouseEvent, l.text);

test("⌘-click opens a link that wraps over several rows, whole, from any of its rows", async () => {
  const url = `https://example.com/${"part/".repeat(20)}end?a=1&b=2`;
  for (const [text, row] of [[`see ${url} now`, 1], [`see ${url} now`, 3]] as const) {
    const [link] = await linksOf(text, { cols: 40, row });
    expect(link.text).toBe(url);
    expect(link.range).toEqual({ start: { x: 5, y: 1 }, end: { x: (4 + url.length - 1) % 40 + 1, y: Math.ceil((4 + url.length) / 40) } });
    click(link, false);
    expect(b.openLink).not.toHaveBeenCalled(); // a plain click belongs to the agent
    click(link);
    expect(b.openLink).toHaveBeenCalledWith(url);
    b.openLink.mockClear();
  }
});

test("a link in painted history is joined where a row is full to the edge, and only there", async () => {
  // the core paints history one hard line a row
  expect((await linksOf("https://example.com/\r\nabcdef/end\r\nnext", { cols: 20 }))[0].text).toBe("https://example.com/abcdef/end");
  expect((await linksOf("https://example.com\r\nnext", { cols: 20 }))[0].text).toBe("https://example.com");
});

test.each([
  ["(see https://a.dev/x).", "https://a.dev/x"],
  ["https://en.wikipedia.org/wiki/Rust_(language),", "https://en.wikipedia.org/wiki/Rust_(language)"],
  ["[docs](https://a.dev/x)", "https://a.dev/x"],
  ["│ https://a.dev/x │", "https://a.dev/x"],
])("the link in %s", async (text, url) => {
  expect((await linksOf(text)).map((l) => l.text)).toEqual([url]);
});

test.each(["file:///etc/passwd", "javascript:alert(1)", "ssh://host", "vscode://file/x", "https://"])("%s is no link", async (text) => {
  expect(await linksOf(text)).toEqual([]);
});

test.each([
  ["at src/foo.ts:42:7", "src/foo.ts:42:7", "src/foo.ts", 42],
  ["(src/foo.ts:42-50).", "src/foo.ts:42-50", "src/foo.ts", 42],
  ["src/foo.ts#L9", "src/foo.ts#L9", "src/foo.ts", 9],
  ["edited src/foo.ts.", "src/foo.ts", "src/foo.ts", undefined],
  ["日本 /repo/a.ts", "/repo/a.ts", "/repo/a.ts", undefined],
  ["app/[id]/page.ts:3", "app/[id]/page.ts:3", "app/[id]/page.ts", 3],
])("a file in %s opens at its line", async (text, shown, path, line) => {
  const [link, ...more] = await linksOf(text);
  expect([link.text, more.length]).toEqual([shown, 0]);
  click(link, false);
  expect(b.terminalOpenFile).not.toHaveBeenCalled();
  click(link);
  expect(b.terminalOpenFile).toHaveBeenCalledWith("t1", path, line);
});

test("a wide character before a path doesn't move its link", async () => {
  expect((await linksOf("日本 /repo/a.ts"))[0].range).toEqual({ start: { x: 6, y: 1 }, end: { x: 15, y: 1 } });
});

test("a path that isn't a file there, or is on another machine, is no link", async () => {
  expect(await linksOf("src/missing.ts:3 and/or 1.5 v0.4")).toEqual([]);
  expect(await linksOf("src/foo.ts", { address: "box/t1" })).toEqual([]);
});

test("a brain that doesn't answer doesn't hold back web links", async () => {
  b.terminalHasFiles.mockReturnValue(new Promise(() => {}));
  expect((await linksOf("src/foo.ts https://a.dev")).map((l) => l.text)).toEqual(["https://a.dev"]);
});

test("a file that doesn't open says why", async () => {
  b.terminalOpenFile.mockRejectedValue(new Error("Couldn't open an editor: no"));
  click((await linksOf("src/foo.ts"))[0]);
  await vi.waitFor(() => expect(calls.say).toHaveBeenCalledWith("Couldn't open an editor: no"));
});

test("an agent's own link needs ⌘, opens only http and https, and shows its real address", () => {
  const h = linkHandler(calls);
  const range = { start: { x: 1, y: 1 }, end: { x: 2, y: 1 } };
  h.hover!({} as MouseEvent, "https://real.dev", range);
  expect(calls.hint).toHaveBeenCalledWith("https://real.dev");
  h.activate({ metaKey: false } as MouseEvent, "https://real.dev", range);
  h.activate({ metaKey: true } as MouseEvent, "file:///etc/passwd", range);
  expect(b.openLink).not.toHaveBeenCalled();
  h.activate({ metaKey: true } as MouseEvent, "https://real.dev", range);
  expect(b.openLink).toHaveBeenCalledWith("https://real.dev");
});

test("dropped paths are escaped as Terminal.app escapes them", () => {
  expect(shellPaths(["/a/My Pic (1).png", "/b/é&$x.txt"])).toBe("/a/My\\ Pic\\ \\(1\\).png /b/é\\&\\$x.txt ");
});
