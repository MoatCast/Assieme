import { act, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { MUSICIANS_KEY } from "./musicianMode";
import Welcome from "./Welcome";

const draw = vi.fn();
let media = "";

beforeEach(() => {
  vi.useFakeTimers();
  media = "";
  draw.mockClear();
  vi.stubGlobal("matchMedia", (query: string) => ({ matches: !!media && query.includes(media), addEventListener() {}, removeEventListener() {} }));
  vi.spyOn(document, "hasFocus").mockReturnValue(true);
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue({ drawImage: draw } as never);
  vi.spyOn(HTMLImageElement.prototype, "complete", "get").mockReturnValue(true);
  vi.spyOn(HTMLImageElement.prototype, "naturalWidth", "get").mockReturnValue(480);
});
afterEach(() => { vi.useRealTimers(); vi.restoreAllMocks(); vi.unstubAllGlobals(); localStorage.clear(); });

const pass = (ms: number) => act(() => { vi.advanceTimersByTime(ms); });
const still = (c: HTMLElement) => c.querySelector<HTMLImageElement>(".welcome-scene img")?.getAttribute("src");

test("the scene moves, and rests while the window is behind others", () => {
  render(<Welcome onContinue={() => {}} />);
  pass(300);
  expect(draw.mock.calls.map((c) => c[2])).toEqual([2 * 331, 3 * 331]); // the frames after the still, in strip 5
  vi.spyOn(document, "hasFocus").mockReturnValue(false);
  act(() => { window.dispatchEvent(new Event("blur")); });
  pass(3000);
  expect(draw).toHaveBeenCalledTimes(2);
});

test("the tag shows only while the planner has a hand up, and the scene starts over after its last frame", () => {
  render(<Welcome onContinue={() => {}} />);
  screen.getByText("needs you");
  pass(44 * 150);
  expect(screen.queryByText("needs you")).toBeNull();
  pass(65 * 150); // frame 220 is frame 0 again
  expect(draw.mock.lastCall![2]).toBe(0);
  pass(110 * 150);
  screen.getByText("needs you");
});

test("Reduce Motion and still musicians keep the still, and musicians off leave the page without a scene", () => {
  media = "reduced-motion";
  const { container, unmount } = render(<Welcome onContinue={() => {}} />);
  pass(3000);
  expect(draw).not.toHaveBeenCalled();
  expect(still(container)).toContain("/opening-still");
  screen.getByText("needs you");
  unmount();
  localStorage.setItem(MUSICIANS_KEY, "off");
  expect(still(render(<Welcome onContinue={() => {}} />).container)).toBeUndefined();
});

test("a narrow window gets the phone scene", () => {
  media = "aspect-ratio";
  expect(still(render(<Welcome onContinue={() => {}} />).container)).toContain("phone-opening-still");
});
