import { showOn } from "./eveningShow";
import { motionOn } from "./motion";

/** The fades between setup and the main window: the evening turns brown while the stage goes dark, and only then does the
 *  next screen come in. All in ms: from, to. */
const CUE = {
  start: { light: [0, 2600], out: [2000, 2800], move: [2100, 3650], in: [2500, 3800], end: 3900 },
  cancel: { light: [0, 1500], out: [600, 1200], move: null, in: [1100, 1900], end: 1900 },
  open: { page: 450, light: [450, 2650], in: [500, 1200], end: 2650 },
} as const;
const PLAYS_MS = 1400;  // the band plays this long after Start before the light goes
const STAGGER = 70;

const parts = (page: Element) => {
  const stage = page.querySelector(".evening-stage");
  return { stage, rest: [...page.children].filter((c) => !c.contains(stage)) };
};
const fade = (el: Element | null, from: number, to: number, [a, b]: readonly [number, number], wait = 0) =>
  el?.animate({ opacity: [from, to] }, { delay: wait + a, duration: b - a, fill: "both", easing: "ease-in-out" });

/** A picture of a setup page, laid over the window. */
function pictureOf(page: HTMLElement) {
  const copy = page.cloneNode(true) as HTMLElement;
  copy.inert = true;
  copy.querySelectorAll(".evening-tag").forEach((e) => e.remove());
  copy.querySelectorAll("[data-cue]").forEach((e) => e.removeAttribute("data-cue"));
  const ghost = Object.assign(document.createElement("div"), { className: "setup-ghost evening" });
  ghost.setAttribute("aria-hidden", "true");
  ghost.append(copy);
  document.body.append(ghost);
  // A copy lacks what the page got since it was drawn: typed words, scrolled lists, the canvas.
  const was = [page, ...page.querySelectorAll<HTMLElement>("*:not(.evening-tag, .evening-tag *)")];
  [copy, ...copy.querySelectorAll<HTMLElement>("*")].forEach((e, i) => {
    const o = was[i];
    if (o?.scrollTop) e.scrollTop = o.scrollTop;
    if (o && "value" in o && (e.tagName === "TEXTAREA" || e.tagName === "INPUT")) (e as HTMLInputElement).value = String(o.value);
  });
  return { ghost, copy };
}

/** Call just before a setup page closes for the main window. The window is there at once; a picture of the page stays over
 *  it and fades, so nothing waits for the motion. */
export function fadeOut(kind: "start" | "cancel") {
  const page = [...document.querySelectorAll<HTMLElement>(".evening .setup-page:not(.setup-ghost *)")].filter((p) => !p.closest("[hidden]")).pop();
  if (!page || !motionOn()) return;
  const cue = CUE[kind];
  const { ghost, copy } = pictureOf(page);
  copy.dataset.fading = "";
  copy.style.setProperty("--fade", `${cue.light[1] - cue.light[0]}ms`);
  const canvas = page.querySelector("canvas"), show = canvas && showOn(canvas);
  const stopShow = show?.copyTo(copy.querySelector("canvas")!);
  const wait = kind === "start" && show ? Math.max(0, PLAYS_MS - show.sinceStart) : 0;
  const { stage, rest } = parts(copy);
  fade(stage, 1, 0, cue.light, wait);
  rest.forEach((e) => fade(e, 1, 0, cue.out, wait));
  fade(ghost, 1, 0, cue.in, wait);
  const at = (ms: number, act: () => void) => setTimeout(act, wait + ms);
  at(cue.light[0], () => ghost.classList.remove("evening"));
  let landed = () => {};
  if (cue.move) at(cue.move[0], () => { landed = flyPlayers(copy, cue.move[1] - cue.move[0]); });
  at(cue.in[0], () => { ghost.style.pointerEvents = "none"; });
  at(cue.end, () => { stopShow?.(); landed(); ghost.remove(); });
}

/** Each player goes from its row on Team and start to its row in the window's agent list. */
function flyPlayers(copy: HTMLElement, ms: number): () => void {
  const rows = [...copy.querySelectorAll<HTMLElement>("[data-role]")];
  const undo = rows.flatMap((row, i) => {
    const from = row.querySelector("img");
    const face = [...document.querySelectorAll<HTMLElement>("[data-entry]")].find((e) => e.dataset.entry === `agent:${row.dataset.role}`)?.querySelector<HTMLElement>(".row-face");
    const to = face?.querySelector("img");
    if (!from || !face || !to) return [];  // not listed yet: this one fades with its row
    const [a, b] = [from, to].map((e) => e.getBoundingClientRect());
    if (!b.width) return [];
    const flyer = Object.assign(new Image(), { src: from.src, className: "setup-flyer", alt: "" });
    document.body.append(flyer);
    const box = (r: DOMRect) => ({ left: `${r.left}px`, top: `${r.top}px`, width: `${r.width}px`, height: `${r.height}px` });
    const delay = Math.min(i * STAGGER, ms / 3);
    flyer.animate([box(a), box(b)], { delay, duration: ms - ms / 3, fill: "both", easing: "ease-in-out" });
    from.style.visibility = "hidden";
    face.style.visibility = "hidden";
    return [() => { face.style.visibility = ""; flyer.remove(); }];
  });
  return () => undo.forEach((f) => f());
}

/** Call once New team is drawn over the main window: it comes in brown, then the light turns to evening. */
export function fadeIn(root: HTMLElement) {
  const page = root.querySelector<HTMLElement>(".setup-page");
  if (!page || !motionOn()) return;
  const cue = CUE.open, { stage, rest } = parts(page);
  root.classList.remove("evening");
  root.style.setProperty("--fade", `${cue.light[1] - cue.light[0]}ms`);
  const all = [fade(page, 0, 1, [0, cue.page]), fade(stage, 0, 1, cue.light), ...rest.map((e) => fade(e, 0, 1, cue.in))];
  setTimeout(() => root.classList.add("evening"), cue.page);
  setTimeout(() => { root.style.removeProperty("--fade"); all.forEach((a) => a?.cancel()); }, cue.end);
}

/** Call just before New team turns to another of its pages: the old words fade away over the new page's stage. */
export function turnPage(root: HTMLElement | null) {
  const page = root?.querySelector<HTMLElement>(".setup-page");
  if (!page || !motionOn()) return;
  const { ghost, copy } = pictureOf(page);
  ghost.classList.add("turns");
  parts(copy).stage?.closest(".setup-page > *")?.remove();
  copy.querySelector<HTMLElement>(".setup-bar")?.style.setProperty("visibility", "hidden");  // the new page has the same bar
  fade(ghost, 1, 0, [0, 180]);
  setTimeout(() => ghost.remove(), 180);
}
