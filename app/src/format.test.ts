import { expect, test } from "vitest";
import { taskTitle } from "./format";

test("a task's title is its first sentence", () => {
  expect(taskTitle("Rebuild the checkout page. Keep the old one behind a flag.")).toBe("Rebuild the checkout page");
  expect(taskTitle("Read the whole repo for these problems: races, leaks and dead code")).toBe("Read the whole repo for these problems");
  expect(taskTitle("# Retry backoff\n\nFor every payment")).toBe("Retry backoff");
  expect(taskTitle("Fix: login fails on retry.py. Then test it")).toBe("Fix: login fails on retry.py"); // a short opening goes on; a file's dot is no end
  expect(taskTitle("Why is sign-in slow? Find out")).toBe("Why is sign-in slow?");
  expect(taskTitle("Add a tool, e.g. a linter, to CI")).toBe("Add a tool, e.g. a linter, to CI");
  expect(taskTitle("")).toBe("");
});
