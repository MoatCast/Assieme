import { act, cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, test, vi } from "vitest";
import Musician, { FRAME_MS, musicianLabel, playingFrames, poseFor } from "./Musician";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

test("each state draws its pose", () => {
  expect(poseFor("working")).toBe("play");
  expect(poseFor("asking")).toBe("hand");
  expect(poseFor("stuck")).toBe("hand");
  expect(poseFor("idle")).toBe("rest");
  expect(poseFor("waiting")).toBe("rest");
  expect(poseFor("exited")).toBe("grey");
});

test("an unknown state rests", () => { // Review Focus 4
  expect(poseFor("thinking-hard")).toBe("rest");
  render(<Musician instrument="cello" state="thinking-hard" role="b" />);
  expect(screen.getByRole("img").querySelector("img")!.getAttribute("src")).toContain("cello/resting");
});

test("label names role, instrument and state", () => { // Review Focus 5
  render(<Musician instrument="violin" state="asking" role="builder-2" />);
  expect(screen.getByRole("img", { name: "builder-2, violin, needs you" })).toBeInTheDocument();
  expect(musicianLabel("reviewer", "reviewer", "working")).toBe("reviewer, score, working");
  expect(musicianLabel("t", "timpani", "exited")).toBe("t, timpani, stopped");
});

test("no motion when reduced", () => {
  vi.stubGlobal("matchMedia", (q: string) => ({ matches: q.includes("reduce"), addEventListener() {}, removeEventListener() {} }));
  render(<Musician instrument="violin" state="working" role="b" />);
  expect(screen.getByRole("img").className).not.toContain("playing");
});

test("plays when motion is allowed", () => {
  render(<Musician instrument="violin" state="working" role="b" />);
  expect(screen.getByRole("img").className).toContain("playing");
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

  test("40 x 52; needs you is 56 x 66 with the slot at (8, 14)", () => {
    const { container } = render(<Musician instrument="violin" state="stuck" role="v" />);
    const box = container.querySelector<HTMLElement>(".musician")!;
    expect([box.style.width, box.style.height]).toEqual(["40px", "52px"]);
    const img = container.querySelector("img")!;
    expect([img.getAttribute("width"), img.getAttribute("height"), img.style.left, img.style.top]).toEqual(["56", "66", "-8px", "-14px"]);
    expect(screen.getByRole("img", { name: "v, violin, needs you" })).toBeInTheDocument();
  });

  test("the band changes pose together, each picture through its own number of frames", () => {
    vi.useFakeTimers();
    vi.spyOn(document, "hasFocus").mockReturnValue(true);
    const { container } = render(<><Musician instrument="violin" state="working" role="a" /><Musician instrument="bass" state="asking" role="b" /></>);
    const frames = () => [...container.querySelectorAll("img")].map((i) => i.getAttribute("src")!.match(/(?:playing|needs-you)(?:-(\d))?\.png/)![1] ?? "0");
    const seen = [frames()];
    for (let i = 0; i < 10; i++) {
      act(() => vi.advanceTimersByTime(FRAME_MS));
      seen.push(frames());
    }
    expect(seen.map(([violin]) => violin).join("")).toBe("01234567012");
    expect(seen.map(([, bubble]) => bubble).join("")).toBe("01221001221");
    vi.useRealTimers();
  });

  test("every musician has eight playing frames", () => {
    for (const name of ["pianist", "reviewer", "violin", "cello", "bass", "timpani", "flute", "clarinet", "trumpet", "harp", "horn", "tuba"])
      expect(playingFrames(name), name).toBe(8);
  });

  test("needs you keeps the figure still while its bubble rises 2 px and settles, on the band's clock", () => {
    vi.useFakeTimers();
    vi.spyOn(document, "hasFocus").mockReturnValue(true);
    const { container } = render(<Musician instrument="violin" state="asking" role="a" />);
    const bob = () => container.querySelector("img")!.getAttribute("src")!.match(/needs-you(?:-(\d))?\.png/)![1] ?? "0";
    const seen = [bob()];
    for (let i = 0; i < 10; i++) {
      act(() => vi.advanceTimersByTime(FRAME_MS));
      seen.push(bob());
    }
    expect("012210".repeat(3)).toContain(seen.join(""));  // the cycle, from wherever the shared clock stands
    vi.useRealTimers();
  });

  test("a resting musician breathes on the band's clock: shoulders down a pixel under a still head, then back", () => {
    vi.useFakeTimers();
    vi.spyOn(document, "hasFocus").mockReturnValue(true);
    const { container } = render(<Musician instrument="cello" state="idle" role="a" />);
    const breath = () => (container.querySelector("img")!.getAttribute("src")!.includes("resting-1") ? "1" : "0");
    const seen = [breath()];
    for (let i = 0; i < 10; i++) {
      act(() => vi.advanceTimersByTime(FRAME_MS));
      seen.push(breath());
    }
    expect("000111".repeat(3)).toContain(seen.join(""));  // the cycle, from wherever the shared clock stands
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

test("`mode` draws that mode in place of the person's setting", () => {
  localStorage.setItem("assieme.musicians", "off");
  render(<Musician instrument="violin" state="working" role="b" mode="still" />);
  expect(screen.getByRole("img").querySelector("img")!.getAttribute("src")).toContain("violin/playing-0");
  expect(screen.getByRole("img").className).not.toContain("playing");
  localStorage.clear();
});
