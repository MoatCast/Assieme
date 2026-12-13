import { expect, test, vi } from "vitest";

vi.mock("./bridge", async () => (await import("./test/bridgeMock")).bridgeMock);
vi.mock("./Terminal", () => ({ default: () => null }));

import { signinHints } from "./InstallFlow";

test("signinHints finds the last link and a one-time code through the terminal's colours", () => {
  const out = "\x1b[1mVisit\x1b[0m https://old.example/a\r\nthen \x1b[36mhttps://auth.example.test/device?x=1\x1b[0m\r\nEnter code \x1b[1mWDJB-MJHT7\x1b[0m";
  expect(signinHints(out)).toEqual({ url: "https://auth.example.test/device?x=1", code: "WDJB-MJHT7" });
  expect(signinHints("Welcome to CLAUDE-CODE")).toEqual({ url: undefined, code: undefined }); // words with no digit aren't codes
});

test("signinHints joins a link the agent wrapped over several lines, but not the text after a complete link", () => {
  const wrapped = "Open this link:\r\n  https://auth.example.test/oauth?client=ab\r\n  c&redirect=https%3A%2F%2Fx.test%2Fcb&stat\r\n  e=42\r\n\r\nPaste code here";
  expect(signinHints(wrapped).url).toBe("https://auth.example.test/oauth?client=abc&redirect=https%3A%2F%2Fx.test%2Fcb&state=42");
  expect(signinHints("https://auth.example.test/device\r\nthen press Enter").url).toBe("https://auth.example.test/device");
});
