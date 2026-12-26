import { act, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { lightSeat } from "./eveningShow";
import { setMusicianMode } from "./musicianMode";
import SetupStage from "./SetupStage";
import type { SetupScene } from "./setupScene";

let drawn: string[] = [];
let placed: Record<string, string> = {};
let media = "";
const pen = new Proxy({} as Record<string, unknown>, { get: (o, k: string) => o[k] ??= k === "drawImage" ? (img: HTMLImageElement, ...at: number[]) => { if (img.src) { drawn.push(img.src); placed[/([\w-]+)\.png/.exec(img.src)?.[1] ?? ""] = at.join(); } } : () => {}, set: () => true });

beforeEach(() => {
  vi.useFakeTimers();
  drawn = [];
  media = "";
  vi.stubGlobal("matchMedia", (query: string) => ({ matches: !!media && query.includes(media), addEventListener() {}, removeEventListener() {} }));
  vi.spyOn(document, "hasFocus").mockReturnValue(true);
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(pen as never);
  vi.spyOn(HTMLImageElement.prototype, "complete", "get").mockReturnValue(true);
  vi.spyOn(HTMLImageElement.prototype, "naturalWidth", "get").mockReturnValue(40);
});
afterEach(() => { vi.useRealTimers(); vi.restoreAllMocks(); vi.unstubAllGlobals(); setMusicianMode("animated"); });

const pass = (ms: number) => act(() => { vi.advanceTimersByTime(ms); });
/** What the last picture is made of. */
const now = (ms = 50) => { drawn = []; pass(ms); return drawn.join(" "); };
const seats = [{ role: "builder", instrument: "violin" }, { role: "reviewer", instrument: "reviewer", blocked: "needs a sign-in" }];

test("an agent that can't start is an empty chair with its case, never the musician", () => {
  render(<SetupStage scene={{ at: "team", seats }} />);
  expect(now()).toMatch(/musicians\/violin/);
  expect(now()).toMatch(/chair.*case-tiny/);
  expect(now()).not.toMatch(/musicians\/reviewer/);
});

test("coming from Task, the light finds each player in turn and names it", () => {
  const task = render(<SetupStage scene={{ at: "task" }} />);
  pass(200);
  task.unmount();
  render(<SetupStage scene={{ at: "team", seats }} />);
  expect(screen.queryByText("builder")).toBeNull();
  pass(700);
  screen.getByText("builder");
  pass(1000);
  expect(screen.getByText("reviewer").parentElement!.textContent).toBe("reviewer needs a sign-in");
  pass(1000);
  expect(screen.queryByText("reviewer")).toBeNull();
  act(() => lightSeat("builder")); // its row is under the pointer
  pass(50);
  screen.getByText("builder");
  expect(now()).toMatch(/violin\/playing-/);
});

test("the next page's stage goes on from Task's: nothing jumps or vanishes at Continue", () => {
  const task = render(<SetupStage scene={{ at: "task", later: true }} />);
  pass(6000); // the cat is in its place, asleep
  expect(now()).toMatch(/score-stack.*cat-asleep|cat-asleep.*score-stack/);
  const was = placed;
  task.unmount();
  placed = {};
  render(<SetupStage scene={{ at: "team", seats }} />);
  const first = now();
  for (const part of ["score-stack", "cat-(asleep|up-0)", "stagehand/(idle|check-watch)-"]) expect(first).toMatch(new RegExp(part));
  const [x, y] = placed["cloud-mac"].split(",").map(Number), [oldX, oldY] = was["cloud-mac"].split(",").map(Number);
  expect(Math.abs(x - oldX)).toBeLessThanOrEqual(1);
  expect(Math.abs(y - oldY)).toBeLessThanOrEqual(3); // the sky starts to rise
  pass(400);
  const later = now();
  expect(later).not.toMatch(/score-stack|cat-asleep/);
  expect(later).toMatch(/evening\/cat-up-\d/); // it gets up before it walks
  expect(later).toMatch(/evening\/pull-\d/);
  expect(now(500)).toMatch(/evening\/cat-\d/);
});

test("the conductor opens on Task, turns pages while Help me choose reads, and gives the downbeat at Start", () => {
  const { rerender } = render(<SetupStage scene={{ at: "task" }} />);
  expect(now()).toMatch(/conductor\/score-open/);
  rerender(<SetupStage scene={{ at: "task", reading: true }} />);
  expect(now()).toMatch(/conductor\/turn-page-/);
  rerender(<SetupStage scene={{ at: "team", seats }} />);
  expect(now()).toMatch(/conductor\/score-open/);
  rerender(<SetupStage scene={{ at: "start", seats }} />);
  expect(now()).toMatch(/conductor\/downbeat-/);
});

test("a coding agent that turns up walks in; one whose sign-in stopped waits in the wings with its case", () => {
  const scene = (state: "ready" | "cancelled" | "installing"): SetupScene => ({ at: "ready", tools: [{ kind: "claude", state: "ready" }, { kind: "codex", state }] });
  const { rerender } = render(<SetupStage scene={scene("installing")} />);
  expect(now()).not.toMatch(/setup-stage\/codex/);
  pass(3000);
  rerender(<SetupStage scene={scene("ready")} />);
  expect(now()).toMatch(/codex\/walk-/);
  pass(3000);
  expect(now()).not.toMatch(/codex\/walk-/);
  rerender(<SetupStage scene={scene("cancelled")} />);
  expect(now()).toMatch(/codex\/close-case-6/);
});

test("the stage rests while the window is behind others", () => {
  vi.spyOn(document, "hasFocus").mockReturnValue(false);
  render(<SetupStage scene={{ at: "task" }} />);
  expect(now(3000)).toBe("");
  vi.spyOn(document, "hasFocus").mockReturnValue(true);
  act(() => { window.dispatchEvent(new Event("focus")); });
  expect(now()).not.toBe("");
});

test("Reduce Motion draws the finished page once; Musicians off and the narrow window draw no stage", () => {
  media = "reduced-motion";
  const still = render(<SetupStage scene={{ at: "team", seats }} />);
  expect(drawn.join(" ")).toMatch(/violin\/resting/);
  expect(now(3000)).toBe("");
  still.unmount();
  media = "max-width: 1023px";
  expect(render(<SetupStage scene={{ at: "task" }} />).container.innerHTML).toBe("");
  media = "";
  setMusicianMode("off");
  expect(render(<SetupStage scene={{ at: "task" }} />).container.innerHTML).toBe("");
});

test("the service screens keep their backstage", () => {
  const { container } = render(<SetupStage step="service" tools={{}} />);
  expect(container.querySelector(".setup-backdrop")?.getAttribute("src")).toContain("backstage-lit");
});

test("all scenery is asked for with the first stage, so no part of it is missing when it is first drawn", async () => {
  vi.resetModules(); // the pictures are kept between stages
  const asked: string[] = [];
  vi.spyOn(HTMLImageElement.prototype, "src", "set").mockImplementation((src) => { asked.push(src); });
  const { Show } = await import("./eveningShow");
  new Show(document.createElement("canvas"), { at: "task" }, false);
  for (const part of ["pull-0", "pull-7", "cat-7", "beam", "note", "pool-full"]) expect(asked.join(" "), part).toContain(`evening/${part}.png`);
});
