import { expect, test } from "vitest";
import { countLine, discardLine, sorted, taskDraft, unmergedFixes } from "./findingText";
import { at, check, finding, FOUR, task } from "./test/fixtures/findings";

const NOTES = "auth/login.py, line 42. High priority. The sign-in endpoint checks every password it receives and never slows down or locks "
  + "the account. Someone can try passwords until one works. Found by builder";

test("a task draft holds frame 7's title and notes, without the sentence that asks for a check", () => {
  expect(taskDraft(finding())).toEqual({
    finding: 1, title: "Fix: Sign-in accepts unlimited password attempts", fixer: "builder", confirmedBy: "reviewer",
    notes: `${NOTES}, confirmed by reviewer: “Sent 500 wrong passwords in a row. All 500 were checked.”`,
  });
});

test("without a confirmation the notes end after who found it", () => {
  expect(taskDraft(finding({ checks: [] }))).toMatchObject({ notes: `${NOTES}.`, confirmedBy: null });
  // a later "could not reproduce it" takes the confirmation back
  const taken = finding({ checks: [check(), check({ result: "not_reproduced", by: "tester" })] });
  expect(taskDraft(taken)).toMatchObject({ notes: `${NOTES}.`, confirmedBy: null });
});

test("with several confirmations the notes quote the first", () => {
  const two = finding({ checks: [check(), check({ by: "tester", evidence: "Same here.", at_ms: at(14, 30) })] });
  expect(taskDraft(two).notes).toBe(`${NOTES}, confirmed by reviewer: “Sent 500 wrong passwords in a row. All 500 were checked.”`);
});

test("the longest finding stays within the notes and title limits", () => {
  const long = finding({ title: "t".repeat(115), explanation: "e".repeat(500), checks: [check({ evidence: "v".repeat(300) })] });
  expect(taskDraft(long).notes.length).toBeLessThan(2000);
  expect(taskDraft(long).title).toHaveLength(120);
});

test("open findings come by priority then age, then fixed, then ignored", () => {
  const [a, b, c, d] = FOUR;
  const fixed = finding({ id: 5, state: "fixed" });
  const ignored = finding({ id: 6, state: "ignored" });
  expect(sorted([ignored, d, fixed, c, b, a]).map((f) => f.id)).toEqual([1, 2, 3, 4, 5, 6]);
});

test("the count line counts open findings only", () => {
  expect(countLine(FOUR)).toBe("4 findings · 2 high priority");
  expect(countLine([FOUR[2], finding({ id: 5, state: "fixed" }), finding({ id: 6, state: "ignored" })])).toBe("1 finding");
  expect(countLine([])).toBe("No findings");
});

const fix = (id: number, over = {}) => finding({ id, state: "fixed", task: task({ status: "done" }), ...over });

test("unmerged fixes are the fixed ones of those agents that are not on the main branch", () => {
  const all = [fix(1), fix(2, { task: task({ merged: true }) }), fix(3, { task: task({ role: "tester" }) }), fix(4, { task: null }),
    finding({ id: 5, task: task() })];
  expect(unmergedFixes(all, ["builder"]).map((f) => f.id)).toEqual([1]);
});

test("discarding says which findings open again", () => {
  const low = fix(3, { priority: "low" });
  expect(discardLine([])).toBe("");
  expect(discardLine([fix(1), fix(2)])).toBe("2 high priority findings are fixed in this work. They open again if you discard it.");
  expect(discardLine([fix(1)])).toBe("1 high priority finding is fixed in this work. It opens again if you discard it.");
  expect(discardLine([fix(1), fix(2), low])).toBe("3 findings are fixed in this work, 2 of them high priority. They open again if you discard it.");
  expect(discardLine([low])).toBe("1 finding is fixed in this work. It opens again if you discard it.");
});
