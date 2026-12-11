import { act, cleanup, render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import Musician from "./Musician";
import { MUSICIANS_KEY, savedMusicianMode, setMusicianMode } from "./musicianMode";

afterEach(() => {
  cleanup();
  localStorage.clear();
});

test("default is animated; a bad stored value is animated", () => {
  expect(savedMusicianMode()).toBe("animated");
  localStorage.setItem(MUSICIANS_KEY, "loud");
  expect(savedMusicianMode()).toBe("animated");
  localStorage.setItem(MUSICIANS_KEY, "off");
  expect(savedMusicianMode()).toBe("off");
});

test("still draws the play pose with no motion, and the hand for needs you", () => {
  setMusicianMode("still");
  render(<Musician instrument="violin" state="working" role="b" />);
  const img = screen.getByRole("img");
  expect(img.className).not.toContain("playing");
  expect(img.querySelector("img")!.getAttribute("src")).toContain("playing-0");
  cleanup();
  const { container } = render(<Musician instrument="violin" state="asking" role="b" />);
  expect(container.querySelector("img")!.getAttribute("src")).toContain("needs-you");
});

test("off draws the dot, keeps the words for screen readers, and no picture", () => {
  setMusicianMode("off");
  const { container } = render(<Musician instrument="violin" state="asking" role="builder-2" />);
  expect(container.querySelector("img, svg")).toBeNull();
  expect(container.querySelector(".dot")).toBeTruthy();
  expect(screen.getByRole("img", { name: "builder-2, violin, needs you" })).toBeInTheDocument();
});

test("a change in another window applies at once", () => {
  render(<Musician instrument="violin" state="working" role="b" />);
  expect(screen.getByRole("img").querySelector("img")).toBeInTheDocument();
  act(() => {
    localStorage.setItem(MUSICIANS_KEY, "off");
    window.dispatchEvent(new StorageEvent("storage", { key: MUSICIANS_KEY }));
  });
  expect(screen.getByRole("img").querySelector("img")).toBeNull();
});

test("a change in this window applies at once", () => {
  render(<Musician instrument="violin" state="working" role="b" />);
  act(() => setMusicianMode("still"));
  expect(screen.getByRole("img").className).not.toContain("playing");
});

test("Off colours the dot by state, and a place that had no dot shows none", () => { // final review
  setMusicianMode("off");
  const { container } = render(<Musician instrument="violin" state="stuck" role="b" />);
  expect(container.querySelector(".dot")?.className).toContain("state-stuck");
  cleanup();
  const none = render(<Musician instrument="violin" state="stuck" role="b" noDot />).container;
  expect(none.innerHTML).toBe("");
});
