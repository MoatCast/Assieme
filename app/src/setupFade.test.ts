import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { fadeIn, fadeOut, turnPage } from "./setupFade";

let still = false;
beforeEach(() => {
  vi.useFakeTimers();
  still = false;
  vi.stubGlobal("matchMedia", () => ({ matches: still }));
  Element.prototype.animate = vi.fn(() => ({ cancel() {} })) as never;
  document.body.innerHTML = `<div class="evening"><div class="setup-page"><div class="evening-stage"></div><div class="setup-body"><textarea></textarea>
    <div data-role="builder"><img src="violin.png"></div></div></div></div>
    <button data-entry="agent:builder"><span class="row-face"><img src="violin.png"></span></button>`;
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockReturnValue({ left: 1, top: 2, width: 40, height: 52 } as DOMRect);
});
afterEach(() => { vi.useRealTimers(); vi.restoreAllMocks(); vi.unstubAllGlobals(); delete (Element.prototype as Partial<Element>).animate; document.body.innerHTML = ""; });

const ghost = () => document.querySelector<HTMLElement>(".setup-ghost");

test("Start leaves a picture of the page over the window, turns it brown, moves the players to the list, and takes it all away", () => {
  document.querySelector("textarea")!.value = "Fix the tests";
  fadeOut("start");
  expect(ghost()!.querySelector("textarea")!.value).toBe("Fix the tests");
  expect(ghost()!.querySelector<HTMLElement>(".setup-page")!.inert).toBe(true);
  vi.advanceTimersByTime(10);
  expect(ghost()!.classList.contains("evening")).toBe(false);
  const face = document.querySelector<HTMLElement>(".row-face")!;
  vi.advanceTimersByTime(2200);
  expect(document.querySelectorAll(".setup-flyer")).toHaveLength(1);
  expect(face.style.visibility).toBe("hidden");
  vi.advanceTimersByTime(500);
  expect(ghost()!.style.pointerEvents).toBe("none"); // the window shows through: a click is the window's
  vi.advanceTimersByTime(1500);
  expect(ghost()).toBeNull();
  expect(document.querySelectorAll(".setup-flyer")).toHaveLength(0);
  expect(face.style.visibility).toBe("");
});

test("New team comes in brown, then the evening falls; with Reduce Motion both changes are instant", () => {
  const root = document.querySelector<HTMLElement>(".evening")!;
  fadeIn(root);
  expect(root.classList.contains("evening")).toBe(false);
  vi.advanceTimersByTime(3000);
  expect(root.classList.contains("evening")).toBe(true);
  still = true;
  fadeIn(root);
  fadeOut("cancel");
  expect(root.classList.contains("evening")).toBe(true);
  expect(ghost()).toBeNull();
});

test("turning a page leaves only the old words, fading over the new page's stage; with Reduce Motion it is instant", () => {
  const root = document.querySelector<HTMLElement>(".evening")!;
  turnPage(root);
  expect(ghost()!.classList.contains("turns")).toBe(true);
  expect(ghost()!.querySelector("textarea")).not.toBeNull();
  expect(ghost()!.querySelector(".evening-stage")).toBeNull();
  vi.advanceTimersByTime(200);
  expect(ghost()).toBeNull();
  still = true;
  turnPage(root);
  expect(ghost()).toBeNull();
});
