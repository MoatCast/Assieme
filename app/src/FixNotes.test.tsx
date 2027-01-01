import { act, fireEvent, render, screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { FixNotes, HelpedLine } from "./FixNotes";
import css from "./FixNotes.css?raw";
import { latest, type FixNote } from "./teamView";
import { button } from "./test/helpers";

const at = (hm: string) => new Date(`2026-12-23T${hm}:00`).getTime();
const note = (role: string, hm: string, over: Partial<FixNote> = {}): FixNote => ({ id: `${role}-${hm}`, kind: "fix", role, at: at(hm),
  text: "Its message to `planner` had no new work, so it was held until 13:58", result: "fixed", ...over });
const show = (all: FixNote[], over: Partial<Parameters<typeof FixNotes>[0]> = {}) => {
  const props = { ...latest(all), onActivity: vi.fn(), onOpenFixes: vi.fn(), ...over };
  return { ...props, ...render(<FixNotes {...props} />) };
};
const names = () => screen.getAllByRole("listitem").map((x) => x.querySelector(".who")!.textContent);

test("five fixes show the latest three, and the link counts them all", () => {
  const { onActivity } = show(["12:31", "13:02", "14:05", "14:14", "14:22"].map((hm, i) => note(`a${i}`, hm)));
  expect(names()).toEqual(["a2 14:05", "a3 14:14", "a4 14:22"]);
  fireEvent.click(button("See all 5 in Activity ›"));
  expect(onActivity).toHaveBeenCalled();
});

test("three fixes have a link without a count, and the way to the fixes' settings", () => {
  const { onOpenFixes } = show(["13:02", "13:41", "14:22"].map((hm, i) => note(`a${i}`, hm)));
  expect(button("See all in Activity ›")).toBeInTheDocument();
  fireEvent.click(button("Automatic fixes: on ›"));
  expect(onOpenFixes).toHaveBeenCalled();
});

test("the result is a mark with its word; a hint has none", () => {
  show([note("a", "13:02"), note("b", "14:22", { result: "checking", until: "14:32" }), note("c", "14:25", { result: "stuck" })]);
  expect(screen.getAllByRole("listitem").map((x) => x.querySelector(".fix-result")!.textContent)).toEqual(["Fixed", "Checking until 14:32", "Still stuck"]);
  show([note("d", "14:30", { result: null })]);
  expect(screen.getByText("d").closest("li")!.querySelector(".fix-result")).toBeNull();
});

test("a name in a note is code, and the whole text is in its tooltip", () => {
  show([note("reviewer", "13:41")]);
  expect(screen.getByText("planner").tagName).toBe("CODE");
  vi.useFakeTimers();
  try {
    fireEvent.pointerEnter(document.querySelector(".why")!);
    act(() => void vi.advanceTimersByTime(300));
    expect(screen.getByRole("tooltip").textContent).toBe("Its message to planner had no new work, so it was held until 13:58");
  } finally { vi.useRealTimers(); }
});

test("lines lead from the dots to the notes; without places there are none", () => {
  const { container, unmount } = show([note("a", "13:02"), note("b", "13:41")], { xs: [295, null], trackWidth: 556 });
  expect(container.querySelectorAll("svg.fix-note-lines path")).toHaveLength(1);
  unmount();
  expect(show([note("a", "13:02")]).container.querySelector("svg.fix-note-lines")).toBeNull();
});

test("Assieme's line is one button that keeps its name, open or closed; without anything to open it is plain words", () => {
  const onOpen = vi.fn();
  const words = "Assieme helped 3 times today";
  const { rerender, container } = render(<HelpedLine words={words} open={false} onOpen={onOpen} />);
  const line = button(words);
  expect(line).toHaveAttribute("aria-expanded", "false");
  fireEvent.click(line);
  expect(onOpen).toHaveBeenLastCalledWith(true);
  rerender(<HelpedLine words={words} open row onOpen={onOpen} />);
  expect(button(words)).toBe(line);
  expect(line.textContent).toBe("Assieme");
  expect(line).toHaveAttribute("aria-expanded", "true");
  fireEvent.click(line);
  expect(onOpen).toHaveBeenLastCalledWith(false);
  rerender(<HelpedLine words={words} open={false} />);
  expect(screen.queryByRole("button")).toBeNull();
  expect(container.textContent).toBe(words);
});

test("one below the other, the notes come first and the links after them", () => {
  const { container } = show([note("a", "13:02"), note("b", "13:41")], { stacked: true });
  expect([...container.querySelector(".fix-notes")!.children].map((x) => x.className || x.tagName)).toEqual(["UL", "fix-links"]);
  expect(names()).toEqual(["b 13:41", "a 13:02"]);
});

test("the block keeps its height while a fix is checked and when it ends", () => expect(css).toMatch(/\.fix-notes \{[^}]*height: 109px/));
