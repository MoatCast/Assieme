import { expect, test } from "vitest";
import type { RoleDraft } from "./bridge";
import { fill, linesLine, ownLines, sameLines, setLine, tidy, unfill, yours } from "./agentLines";
import { levelAt, teamLevel } from "./PermissionsEditor";

const WORDS: [string, string][] = [["{ask}", "ask `planner` with message_agent"], ["{reviewer}", "`reviewer`"], ["`{lead}`", "`planner`"],
  ["`{base}`", "`main`"], ["{merger}", "the person"], ["{approves}", "approves"]];
const OWN = { lines: [{ id: "tests", text: "Stop, then ask `planner` with message_agent." }, { id: "report", text: "Tell `planner` when done." }], words: WORDS };

test("names in the person's text are kept as placeholders, so the text fits another team; plain words stay", () => {
  const typed = "Stop, then ask `planner` with message_agent. Tell `planner` once it approves, not the person.";
  const kept = unfill(typed, WORDS);
  expect(kept).toBe("Stop, then {ask}. Tell `{lead}` once it approves, not the person.");
  expect(fill(kept, WORDS)).toBe(typed);
});

test("a changed line is kept by its id, and one that says Assieme's words again is no change", () => {
  const lines = setLine({}, "report", "Tell `planner` twice.", OWN);
  expect(lines).toEqual({ changed: { report: "Tell `{lead}` twice." }, added: [] });
  expect(setLine(lines, "report", "Tell `planner` when done.", OWN)).toEqual({ changed: {}, added: [] });
  // a space typed at its end stays while the line is edited, and is no change once it is left
  const spaced = setLine({}, "report", "Tell `planner` when done. ", OWN);
  expect(spaced.changed).toEqual({ report: "Tell `{lead}` when done. " });
  expect(tidy({ ...spaced, added: ["", "x"] }, OWN)).toEqual({ changed: {}, added: ["x"] });
});

test("lines that change nothing are the same as none", () => {
  expect(sameLines({ changed: {}, added: ["  "] }, undefined)).toBe(true);
  expect(sameLines({ changed: { a: "" } }, null)).toBe(false);
  expect(sameLines({ changed: { a: "1", b: "2" } }, { changed: { b: "2", a: "1" }, added: [] })).toBe(true);
  expect(ownLines({ changed: {}, added: [" "] })).toBeNull();
});

test("the counts say what the person changed", () => {
  expect(yours(null)).toBe("");
  expect(yours({ added: ["x"] })).toBe("1 line added by you");
  expect(yours({ changed: { a: "x", b: "" }, added: ["x", "y"] })).toBe("1 line changed, 2 added and 1 deleted by you");
  expect(linesLine(OWN, null)).toBe("How it works: 2 lines from Assieme.");
  // a changed line this agent doesn't get at its level is not counted
  expect(linesLine(OWN, { changed: { report: "x", push: "y" }, added: ["z"] })).toBe("How it works: 1 line from Assieme, 1 changed and 1 added by you.");
});

const r = (name: string, extra: Partial<RoleDraft> = {}): RoleDraft =>
  ({ name, agent: "claude", job: "", checkout: "branch", parent: null, brief: "", ...extra });
const TEAM = [r("planner", { checkout: "read-only" }), r("builder", { parent: "planner", level: "safe" }), r("reviewer", { checkout: "read-only", parent: "planner" })];
const at = (level: "safe" | "trusted" | "full") => TEAM.map((x) => ({ ...x, level: levelAt(level, x, TEAM) }));

test("a level for the team goes to the agents that edit; the lead of a team gets Full control, a reviewer stays Read only", () => {
  expect(at("trusted").map((x) => x.level)).toEqual(["read-only", "trusted", "read-only"]);
  expect(at("full").map((x) => x.level)).toEqual(["full", "full", "read-only"]);
});

test("the team has a level only while every agent has what that level gives it", () => {
  expect(teamLevel(TEAM)).toBe("safe");
  expect(teamLevel(at("full"))).toBe("full");
  expect(teamLevel(TEAM.map((x) => (x.name === "builder" ? { ...x, level: "full" as const } : x)))).toBeNull();
});
