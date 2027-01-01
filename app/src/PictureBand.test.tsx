import { act, render } from "@testing-library/react";
import { expect, test } from "vitest";
import PictureBand, { places } from "./PictureBand";
import { setMusicianMode } from "./musicianMode";

test("places people in filling order, and no more than fit", () => {
  expect(places("add", 1)).toEqual([{ left: 190, top: 76 }]);
  expect(places("add", 5).map((p) => p.left)).toEqual([10, 100, 190, 280, 370]);
  expect(places("add", 2).map((p) => p.left)).toEqual([145, 235]);
  expect(places("add", 9)).toHaveLength(5);
  expect(places("brief", 1)).toEqual([{ left: 156, top: 56 }]);
  expect(places("brief", 12)).toHaveLength(8);
});

test("draws the back row first, and no one with Musicians off", () => {
  const { container } = render(<PictureBand at="brief" people={["violin", "cello", "piano"]} />);
  const tops = [...container.querySelectorAll("img")].map((i) => parseInt(i.style.top));
  expect(tops).toEqual([24, 56, 56]);
  act(() => setMusicianMode("off"));
  expect(container.querySelector("img")).toBeNull();
  act(() => setMusicianMode("animated"));
});
