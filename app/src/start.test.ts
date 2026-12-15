import { expect, test } from "vitest";
import { startOf } from "./start";

test("the menu bar panel's address", () => {
  expect(startOf("?menu")).toEqual({ menu: true, team: null, agent: null });
});

test("an empty address is a team window that picks its own team", () => {
  expect(startOf("")).toEqual({ menu: false, team: null, agent: null });
});

test("names come back from the address as they were", () => {
  expect(startOf("?team=a%26b+c&agent=x%231")).toEqual({ menu: false, team: "a&b c", agent: "x#1" });
});
