// Leads the visitor through the demo's five clicks: a ring around the control to click, a label with the reason, and the
// rest of the app dimmed and out of reach. The page around the demo reads `step` for its bar.
import { story, type Click } from "./story";

type Step = Click | "merge";
type Guide = { title: string; text: string; go?: string; width: number; side: "below" | "right" | "above"; targets: () => HTMLElement[]; bright: string; then?: () => void };

const all = (q: string) => [...document.querySelectorAll<HTMLElement>(q)];
const keys = (text: RegExp, within = "#root") => all(`${within} button`).filter((b) => text.test(b.textContent!));
const row = (role: string) => all(".list-row.agent").filter((r) => r.textContent!.includes(role));

const GUIDE: Record<Exclude<Step, "end">, Guide> = {
  answer: { title: "Click one of these answers", text: `<span class="heard"><code>builder-2</code> asks: ${story.question} </span><code>builder-2</code> needs your decision before it can go on.`, // the question itself is out of reach of a screen reader
    width: 500, side: "below", bright: ".ui-card", targets: () => keys(/Yes, both work|No, exact match/) },
  open: { title: "Click <code>builder-1</code>", text: "<code>builder-2</code> has your answer and is working again. <code>builder-1</code> stopped making progress, and Assieme is already helping it.",
    width: 600, side: "right", bright: ".list-row.agent", targets: () => row("builder-1"), then: story.open },
  continue: { title: "Assieme stepped in on its own", text: "It asked <code>builder-1</code> to try another way. The agent then found the real cause, a test in the wrong time zone. Click Continue.", go: "Continue",
    width: 420, side: "right", bright: ".window-panel", targets: () => [go], then: () => { story.go(); row("builder-2")[0]?.click(); } },
  review: { title: "Click Review changes", text: "<code>builder-1</code> fixed its test and finished. <code>builder-2</code> used your answer, and 42 tests passed.",
    width: 400, side: "below", bright: ".ui-card", targets: () => keys(/^Review changes$/) },
  merge: { title: "Click Merge into main", text: "This adds the discount codes to the project. The reviewer’s 3 findings are in other files and stay on the list. You can undo a merge until tomorrow.",
    width: 400, side: "above", bright: ".window-panel", targets: () => keys(/^Merge into main$/, ".review-foot") },
};

// The same label while the team works and no control waits for a click.
const WAITS: Partial<Record<Step, [title: string, text: string]>> = {
  answer: ["Your answer is on its way", "<code>builder-2</code> reads it in 5 seconds."],
  continue: ["Both builders are finishing their work", "The next step opens when they are done."],
};

const calm = () => matchMedia("(prefers-reduced-motion: reduce)").matches;
const box = document.createElement("div");
box.className = "guide";
box.innerHTML = `<div class="guide-dim"></div><div class="guide-ring"></div><div class="guide-line"></div>
  <div class="guide-label" id="guide-label" aria-live="polite"><b></b><p></p><button type="button">Continue</button><i></i></div>`;
const [dim, ring, line, label] = box.children as unknown as HTMLElement[];
const go = label.querySelector("button")!, tip = label.querySelector("i")!;
const say = (title: string, text: string) => { label.querySelector("b")!.innerHTML = title; label.querySelector("p")!.innerHTML = text; };
let shown: Step | null = null, clicked: Step | null = null, waiting: Step | null = null, ended = false;

const step = (): Step | null => {
  const s = story.next();
  return s === "review" && GUIDE.merge.targets().length ? "merge" : s;
};
(window as any).demo = { missing: story.missing, step: () => (ended ? "end" : story.next() === "answer" ? 1 : story.next() === "review" ? 3 : 2) };

/** Everything but the targets and what holds them is out of reach, for the pointer, the keyboard and a screen reader. */
function reach(targets: HTMLElement[]) {
  const keep = new Set<Element>();
  for (const t of targets) for (let e: Element | null = t; e && e !== document.body; e = e.parentElement) keep.add(e);
  const visit = (e: Element) => { for (const c of e.children) if (!keep.has(c)) c.toggleAttribute("inert", true); else if (!targets.includes(c as HTMLElement)) visit(c); };
  for (const e of all("#root [inert], #root[inert]")) if (keep.has(e)) e.removeAttribute("inert");
  const root = document.getElementById("root")!;
  if (keep.has(root)) visit(root); else root.toggleAttribute("inert", true);
}
/** Hides the terminal's words while the label would cut through them, in the steps where nobody has to read them. */
function clear() {
  const l = label.getBoundingClientRect(), over = !box.hidden && (waiting || shown === "open" || shown === "review");
  for (const screen of all(".xterm-screen")) {
    const r = screen.getBoundingClientRect();
    screen.toggleAttribute("data-under", !!over && r.left < l.right && r.right > l.left && r.top < l.bottom && r.bottom > l.top);
  }
}
function free() {
  for (const e of all("[data-under]")) e.removeAttribute("data-under");
  for (const e of all("[inert]")) e.removeAttribute("inert");
  for (const e of all("[data-dim]")) e.removeAttribute("data-dim");
}

function place(g: Guide, targets: HTMLElement[]) {
  const W = innerWidth, H = innerHeight, own = targets[0] === go;
  const bright = own ? all(g.bright) : [targets[0].closest<HTMLElement>(g.bright)!];
  const holes = [...bright, ...all(".notice")].filter(Boolean);
  dim.style.clipPath = `path(evenodd, "M0 0H${W}V${H}H0z${holes.map((e) => {
    const r = e.getBoundingClientRect(), c = parseFloat(getComputedStyle(e).borderTopLeftRadius) || 8, a = `a${c} ${c} 0 0 1`;
    return `M${r.x + c} ${r.y}h${r.width - 2 * c}${a} ${c} ${c}v${r.height - 2 * c}${a} ${-c} ${c}h${2 * c - r.width}${a} ${-c} ${-c}v${2 * c - r.height}${a} ${c} ${-c}z`;
  }).join("")}")`;
  const dimmed = new Set(holes.flatMap((h) => [...h.querySelectorAll<HTMLElement>("button, a, summary, input, [role=button]")]).filter((c) => !targets.includes(c)));
  for (const e of all("[data-dim]")) if (!dimmed.has(e)) e.removeAttribute("data-dim");
  for (const e of dimmed) e.toggleAttribute("data-dim", true);

  const words = own ? document.querySelector(".agent-panel .xterm")?.getBoundingClientRect() ?? new DOMRect(W / 2 - 340, H / 2) : null; // the agent's last words
  label.style.width = `${words ? Math.min(g.width, W - 16 - words.x - 320) : g.width}px`;
  const h = label.offsetHeight, put = (e: HTMLElement, x: number, y: number, w?: number, tall?: number) => {
    Object.assign(e.style, { left: `${x}px`, top: `${y}px`, ...(w === undefined ? {} : { width: `${w}px`, height: `${tall}px` }) });
  };
  ring.hidden = own;
  line.hidden = g.side !== "above";
  label.dataset.side = g.side;
  if (words) {
    put(label, words.x + 320, Math.max(16, Math.min(words.y + 50, H - h - 36)));
    return put(tip, -13, 81);
  }
  const rs = targets.map((t) => t.getBoundingClientRect());
  const x = Math.min(...rs.map((r) => r.left)) - 4, y = Math.min(...rs.map((r) => r.top)) - 4;
  const right = Math.max(...rs.map((r) => r.right)) + 4, bottom = Math.max(...rs.map((r) => r.bottom)) + 4;
  put(ring, x, y, right - x, bottom - y);
  if (g.side === "below") { put(label, x - 5, bottom + 25); put(tip, 60, -13); }
  if (g.side === "right") { put(label, right + 22, y - 12); put(tip, -13, (y + bottom) / 2 - y + 12 - 14); }
  if (g.side === "above") {
    const top = document.querySelector(".review-foot")!.getBoundingClientRect().top + 8, middle = (y + bottom) / 2;
    put(label, right + 13 - g.width, top - h);
    put(line, right + 3, top - 18, 10, middle - top + 20);
  }
}

function tick() {
  const next = step();
  if (next === "end") {
    ended = true;
    clearInterval(timer);
    box.remove();
    document.body.toggleAttribute("data-keys", true);
    for (const e of BLOCKED) removeEventListener(e, guard, true);
    return free();
  }
  const g = next && next !== clicked ? GUIDE[next] : null, targets = g?.targets() ?? [];
  const wait = !targets.length && clicked ? WAITS[clicked] : undefined;
  box.hidden = !targets.length && !wait;
  if (!g || !targets.length) {
    shown = null;
    if (wait && waiting !== clicked) { // the label stays where it was
      waiting = clicked;
      say(...wait);
      go.hidden = tip.hidden = ring.hidden = line.hidden = true;
      dim.style.clipPath = "none";
      if (!calm()) label.animate({ opacity: [0, 1] }, 120);
    }
    clear();
    return reach([]);
  }
  waiting = null;
  tip.hidden = false;
  if (next !== shown) {
    say(g.title, g.text);
    go.hidden = !g.go;
  }
  reach(targets);
  if (next !== shown) {
    shown = next;
    targets[0].setAttribute("aria-describedby", label.id);
    targets[0].scrollIntoView({ block: "nearest" });
    targets[0].focus({ preventScroll: true });
  }
  place(g, targets);
  clear();
}

/** The visitor chose the target. */
function chosen() {
  if (clicked === shown) return;
  clicked = shown;
  const { then } = GUIDE[shown as keyof typeof GUIDE];
  setTimeout(() => { then?.(); tick(); }); // after the app's own answer to the click
}

/** A click anywhere else leaves the demo at its step and points at the target again. */
function guard(e: Event) {
  if (!e.isTrusted) return; // the demo's own click on builder-2
  const targets = shown ? GUIDE[shown as keyof typeof GUIDE].targets() : [], hit = targets.some((t) => t.contains(e.target as Node));
  if (e instanceof KeyboardEvent) {
    document.body.toggleAttribute("data-keys", true);
    if (hit && (e.key === "Enter" || e.key === " ")) { if (shown === "open") chosen(); } // the app opens an agent on the key itself
    else if (e.key !== "Tab") e.stopImmediatePropagation(); // the browser's own keys still work
    if (e.key === "Escape") frameElement?.closest("dialog")?.close();
  } else if (hit) {
    if (e.type === "click") chosen();
  } else {
    e.preventDefault();
    e.stopImmediatePropagation();
    if (e.type !== "click" || box.hidden) return;
    for (const x of [ring, label]) x.animate(calm() ? { outline: ["3px solid #F5CF4E", "3px solid #F5CF4E"] } : { scale: [1, 1.04, 1] }, calm() ? 1000 : 360);
  }
}

const BLOCKED = ["pointerdown", "mousedown", "pointerup", "mouseup", "click", "dblclick", "contextmenu", "keydown"];
let timer = 0;
export function guide() {
  box.hidden = true; // until it has words and a place
  document.body.append(box);
  for (const e of BLOCKED) addEventListener(e, guard, true);
  addEventListener("resize", tick);
  timer = window.setInterval(tick, 100);
}
