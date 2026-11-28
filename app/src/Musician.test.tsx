import { act, cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, test, vi } from "vitest";
import Musician, { FRAME_MS, musicianLabel, poseFor } from "./Musician";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

const fills = (el: Element) => [...el.querySelectorAll("rect")].map((r) => r.getAttribute("fill"));

test("each state draws its pose", () => {
  expect(poseFor("working")).toBe("play");
  expect(poseFor("asking")).toBe("hand");
  expect(poseFor("stuck")).toBe("hand");
  expect(poseFor("idle")).toBe("rest");
  expect(poseFor("waiting")).toBe("rest");
  expect(poseFor("exited")).toBe("grey");
  render(<Musician instrument="violin" state="working" role="builder-1" size={2} />);
  expect(screen.getByRole("img").querySelectorAll("g")).toHaveLength(2); // two frames to swap
});

test("an unknown state rests", () => { // Review Focus 4
  expect(poseFor("thinking-hard")).toBe("rest");
  render(<Musician instrument="cello" state="thinking-hard" role="b" size={2} />);
  expect(screen.getByRole("img").querySelectorAll("g")).toHaveLength(1);
});

test("label names role, instrument and state", () => { // Review Focus 5
  render(<Musician instrument="violin" state="asking" role="builder-2" size={2} />);
  expect(screen.getByRole("img", { name: "builder-2, violin, needs you" })).toBeTruthy();
  expect(musicianLabel("reviewer", "reviewer", "working")).toBe("reviewer, score, working");
  expect(musicianLabel("t", "timpani", "exited")).toBe("t, timpani, stopped");
});

test("only whole sizes, crisp edges", () => {
  render(<Musician instrument="bass" state="idle" role="b" size={3} />);
  const svg = screen.getByRole("img").querySelector("svg")!;
  expect([svg.getAttribute("width"), svg.getAttribute("height")]).toEqual(["48", "54"]);
  expect(svg.getAttribute("shape-rendering")).toBe("crispEdges");
});

test("no motion when reduced", () => {
  vi.stubGlobal("matchMedia", (q: string) => ({ matches: q.includes("reduce"), addEventListener() {}, removeEventListener() {} }));
  render(<Musician instrument="violin" state="working" role="b" size={2} />);
  const img = screen.getByRole("img");
  expect(img.className).not.toContain("playing");
  expect(img.querySelectorAll("g")).toHaveLength(1);
});

test("plays when motion is allowed", () => {
  render(<Musician instrument="violin" state="working" role="b" size={2} />);
  expect(screen.getByRole("img").className).toContain("playing");
});

test("coral only on the hand pose", () => {
  for (const state of ["working", "idle", "exited"]) {
    const { container } = render(<Musician instrument="piano" state={state} role="p" size={2} />);
    expect(fills(container).some((f) => f?.includes("needs-you"))).toBe(false);
    cleanup();
  }
  const { container } = render(<Musician instrument="piano" state="asking" role="p" size={2} />);
  expect(fills(container).some((f) => f?.includes("needs-you"))).toBe(true);
});

test("grey draws every pixel in one colour; the second palette swaps clothes and trim", () => {
  const { container } = render(<Musician instrument="cello" state="exited" role="c" size={2} />);
  expect(new Set(fills(container))).toEqual(new Set(["var(--quiet-musician-grey)"]));
  cleanup();
  const one = render(<Musician instrument="violin" state="idle" role="v" size={2} />).container;
  const m = fills(one).filter((f) => f === "var(--quiet-musician-m)").length;
  cleanup();
  const two = render(<Musician instrument="violin" state="idle" role="v" palette={1} size={2} />).container;
  expect(fills(two).filter((f) => f === "var(--quiet-musician-c)").length).toBe(m);
});

test("one rect per run of the same colour", () => {
  const { container } = render(<Musician instrument="timpani" state="idle" role="t" size={2} />);
  // TIMPANI rest row "WWWWWW.WWWWWW.." draws two rects, not twelve
  expect(container.querySelectorAll('rect[width="6"]').length).toBeGreaterThanOrEqual(2);
});

describe("the PixelLab sprites", () => {
  const src = (c: Element) => c.querySelector("img")!.getAttribute("src")!;

  test("rest, needs you, stopped and playing use their own files; piano is the pianist", () => {
    const one = render(<Musician instrument="piano" state="idle" role="p" />).container;
    expect(src(one)).toContain("pianist/resting");
    cleanup();
    const hand = render(<Musician instrument="violin" state="asking" role="v" />).container;
    expect(src(hand)).toContain("violin/needs-you");
    cleanup();
    const stopped = render(<Musician instrument="cello" state="exited" role="c" />).container;
    expect(src(stopped)).toContain("cello/stopped");
    expect(stopped.querySelector(".musician")!.className).toContain("stopped");
    cleanup();
    const play = render(<Musician instrument="bass" state="working" role="b" />).container;
    expect(src(play)).toContain("bass/playing-0");
  });

  test("whole-number scale: 40 x 52 a step; needs you is 56 x 66 with the slot at (8, 14)", () => {
    const { container } = render(<Musician instrument="violin" state="stuck" role="v" scale={2} />);
    const box = container.querySelector<HTMLElement>(".musician")!;
    expect([box.style.width, box.style.height]).toEqual(["80px", "104px"]);
    const img = container.querySelector("img")!;
    expect([img.getAttribute("width"), img.getAttribute("height"), img.style.left, img.style.top]).toEqual(["112", "132", "-16px", "-28px"]);
    expect(screen.getByRole("img", { name: "v, violin, needs you" })).toBeTruthy();
  });

  test("playing steps through the loop together, forward and back", () => {
    vi.useFakeTimers();
    vi.spyOn(document, "hasFocus").mockReturnValue(true);
    const { container } = render(<><Musician instrument="violin" state="working" role="a" /><Musician instrument="cello" state="working" role="b" /></>);
    const frames = () => [...container.querySelectorAll("img")].map((i) => i.getAttribute("src")!.match(/playing-(\d)/)![1]);
    const seen = [frames()[0]];
    for (let i = 0; i < 10; i++) {
      act(() => vi.advanceTimersByTime(FRAME_MS));
      const [a, b] = frames();
      expect(a).toBe(b);
      seen.push(a);
    }
    expect(seen.join("")).toBe("01234543210");
    vi.useRealTimers();
  });

  test("a musician that is not drawn (hidden, or scrolled away) takes no part in the clock", () => {
    vi.useFakeTimers();
    vi.spyOn(document, "hasFocus").mockReturnValue(true);
    const seen: { cb: (e: { isIntersecting: boolean }[]) => void; el: Element }[] = [];
    vi.stubGlobal("IntersectionObserver", class {
      constructor(private cb: (e: { isIntersecting: boolean }[]) => void) {}
      observe(el: Element) { seen.push({ cb: this.cb, el }); }
      disconnect() {}
    });
    const { container } = render(<div hidden><Musician instrument="violin" state="working" role="a" /></div>);
    const src = () => container.querySelector("img")!.getAttribute("src")!;
    act(() => seen[0].cb([{ isIntersecting: false }]));
    act(() => vi.advanceTimersByTime(FRAME_MS * 3));
    expect(src()).toContain("playing-0");
    act(() => seen[0].cb([{ isIntersecting: true }])); // shown again: it joins the band
    act(() => vi.advanceTimersByTime(FRAME_MS));
    expect(src()).not.toContain("playing-0");
    vi.useRealTimers();
  });

  test("still when the window is not in front", () => {
    vi.useFakeTimers();
    vi.spyOn(document, "hasFocus").mockReturnValue(false);
    const { container } = render(<Musician instrument="violin" state="working" role="a" />);
    act(() => vi.advanceTimersByTime(FRAME_MS * 3));
    expect(container.querySelector("img")!.getAttribute("src")).toContain("playing-0");
    vi.useRealTimers();
  });
});
