import type { AgentKind } from "./bridge";
import { ART, art, catSpot, chairSpots, inWings, lifted, poolOf, seated, seatSpots, toolSpots, WINGS, type Spot } from "./eveningScene";
import { FRAME_MS, playingFrames } from "./Musician";
import LAMPS from "./eveningLamps.gen.json";
import { box, framesOf, PLAYER, type EveningScene, type ToolOnStage } from "./setupScene";

/** Draws the evening stage on a canvas, 20 times a second: the approved motion of
 *  docs/paper-assets/setup-evening/preview.html. Every length is in art px, every time in ms. */

const FILES = { ...import.meta.glob<string>("./assets/evening/*.png", { eager: true, query: "?url", import: "default" }),
  ...import.meta.glob<string>("./assets/setup-stage/{props,conductor,stagehand,claude-code,codex,gemini-cli,opencode,cursor,antigravity}/*.png", { eager: true, query: "?url", import: "default" }),
  ...import.meta.glob<string>("./assets/musicians/*/{resting,playing-?}.png", { eager: true, query: "?url", import: "default" }) };
/** "set/moon", "props/stand", "band/violin", "band/violin/playing-2" → its file. */
export function fileOf(key: string): string | undefined {
  const [kind, name, pose] = key.split("/");
  return FILES[kind === "set" ? `./assets/evening/${name}.png` : kind === "band" ? `./assets/musicians/${name}/${pose ?? "resting"}.png` : `./assets/setup-stage/${key}.png`];
}
const pictures = new Map<string, HTMLImageElement>();
function picture(key: string): HTMLImageElement | null {
  let img = pictures.get(key);
  if (!img) {
    pictures.set(key, img = Object.assign(new Image(), { onload: () => shows.forEach((s) => s.loaded()), src: fileOf(key) ?? "" }));
    const motion = /^(.+)-\d+$/.exec(key)?.[1];
    if (motion && !key.startsWith("set/")) framesOf(motion).forEach(picture);  // the whole motion, before it plays
  }
  return img.complete && img.naturalWidth ? img : null;
}
const STEPS = ["mac", "task", "team"];  // the night scenery comes in the colours of each step
const SET = ["inks", "rope", "sky-day", "hills-day", "floor-day", "cloud-day", "moon", "pool-arrive",
  ...STEPS.flatMap((step) => [`hills-${step}`, `floor-${step}`, `cloud-${step}`])];
/** The set first, then the rest of the scenery: a picture asked for only as it is drawn leaves a gap, and the stagehand flickers. */
const SCENERY = new Set([...SET, ...Object.keys(FILES).flatMap((f) => /evening\/(.+)\.png$/.exec(f)?.[1] ?? [])]);
/** Whether the painted set is loaded. Welcome asks early, so the sunset starts at once. */
export const setReady = () => SET.filter((k) => !picture(`set/${k}`)).length === 0;

const TICK = 50, SUNSET = 2600, NEVER = -1e6, SHORT = 500;
const CAT_UP = 7, CAT_UP_MS = 630;  // the cat's pictures between asleep and standing
const clamp = (v: number) => Math.max(0, Math.min(1, v));
const lerp = (a: number, b: number, v: number) => a + (b - a) * clamp(v);
export const ease = (v: number) => { const c = clamp(v); return c * c * (3 - 2 * c); };
const steps = (v: number, n = 12) => Math.round(v * n) / n;  // few steps of light, as the art has few colours
const INK = { star: 0, shooting: 1, lamp: 2, dim: 4 };
const STARS = [[272, 40], [288, 18], [300, 96], [312, 60], [330, 12], [418, 28], [430, 88], [440, 54], [452, 16], [466, 72], [472, 34], [422, 118], [284, 128], [462, 110]];
/** Welcome's band, which leaves as the sun goes down. */
const WELCOME: [string, number, number][] = [["flute", 80, 250], ["clarinet", 182, 250], ["bass", 211, 250], ["trumpet", 310, 250], ["reviewer", 54, 269],
  ["violin", 134, 271], ["cello", 197, 272], ["pianist", 262, 271], ["timpani", 342, 270]];
const ROPE_X = 450;            // the stagehand's rope, clear of Cancel
const WALK = 96, WALK_MS = (WALK / 4) * 90;  // three walk cycles, 4 px a step, so the feet end together
const TUNING = 16 * FRAME_MS, TUNE_ROUND = 24 * FRAME_MS;  // two loops of eight pictures, then one loop of quiet
const CUE_FIRST = 600, CUE_MS = 1000;
const cueStep = (n: number) => Math.min(520, 3120 / n);  // a large team is introduced in the same time as a team of six

/** Who the light is on: the name tag over the player. */
export type Tag = { role: string; x: number; y: number; waits?: string };
type Note = { x: number; y: number; born: number; sway: number; dx?: number; toConductor?: boolean };

/** What the page before left, so the next page's stage goes on from it (each page mounts its own stage). */
let before: { at: EveningScene["at"] | "welcome"; time: number; cat?: number; tools?: ToolOnStage[]; pool?: string; up?: boolean;
  clock?: number; notes?: Note[]; books?: boolean; rise?: number } | null = null;
export const leaveWelcome = () => { before = { at: "welcome", time: performance.now() }; };

const hasBooks = (s: EveningScene) => s.at === "task" && !!s.later;

const shows = new Map<HTMLCanvasElement, Show>();
export const showOn = (canvas: HTMLCanvasElement) => shows.get(canvas);
const front = () => [...shows.values()].pop();
/** Notes over the conductor: the person types, or takes a suggestion. */
export const playNotes = (n: number) => front()?.play(n);
/** The light goes to one agent's player while its row is under the pointer. */
export const lightSeat = (role: string | null) => front()?.focus(role);

export class Show {
  /** What the page before was; "" when this stage starts by itself. */
  from: EveningScene["at"] | "welcome" | "" = "";
  onTag: (tag: Tag | null) => void = () => {};
  private t = 0;               // ms on this page
  private clock = Math.random() * 1000; // ms in all; both stand still while the window is behind others
  private timer: ReturnType<typeof setInterval> | 0 = 0;
  private last = 0;
  private came = new Map<AgentKind, number>();  // when each coding agent starts to walk in
  private tools: ToolOnStage[] = [];            // Ready check's, to walk out on the next page
  private tuneAt = -1;
  private joined = new Map<string, { sign: string; at: number }>();
  private focused: string | null = null;
  private startAt = -1;
  private turnAt = -1;
  private notes: Note[] = [];
  private cat: number;
  private pool = "";
  private wasUp = false;
  private books = false;       // the page before had the pile of scores
  private rise = 0;            // the cat: 0 asleep, 1 on its feet
  private tag = "";
  private shown = new Map<string, string>();
  private pen: CanvasRenderingContext2D | null = null;
  private tone = 0;            // the scenery's colour: 0 This Mac, 1 Task, 2 Team
  private scratch = Object.assign(document.createElement("canvas"), { width: 128, height: 128 });

  constructor(private canvas: HTMLCanvasElement, private scene: EveningScene, public still: boolean) {
    SCENERY.forEach((k) => picture(`set/${k}`));
    this.cat = catSpot(scene);
    this.wasUp = lifted(scene);
    if (before && performance.now() - before.time < SHORT) {
      this.from = before.at;
      this.cat = before.cat ?? (before.at === "welcome" ? -44 : this.cat);
      this.tools = before.tools ?? [];
      this.pool = before.pool ?? "";
      this.wasUp = !!before.up;
      this.clock = before.clock ?? this.clock;  // the cloud, the moon and the stars go on from where they were
      this.notes = before.notes ?? [];
      this.books = !!before.books;
      this.rise = before.rise ?? (before.at === "welcome" ? 1 : 0);
    }
    shows.set(canvas, this);
    this.arrivals(true);
  }

  update(scene: EveningScene) {
    const old = this.scene, place = (s: EveningScene) => (s.at === "start" ? "team" : s.at);
    this.scene = scene;
    if (place(old) !== place(scene)) {
      this.keep(old);
      Object.assign(this, { from: old.at, t: 0, pool: poolOf(old), wasUp: lifted(old), books: hasBooks(old), turnAt: -1 });
      this.came.clear();
      this.joined.clear();
      this.arrivals(true);
    } else this.arrivals(false);
    if (scene.at === "start") { if (this.startAt < 0) this.startAt = this.t; } else this.startAt = -1;
    if (!this.timer) this.paint();
  }
  /** Runs the clock, or stands still on what is drawn. */
  run(on: boolean) {
    if (this.timer) clearInterval(this.timer);
    this.timer = 0;
    this.last = performance.now();
    if (on) this.timer = setInterval(() => this.tick(), TICK);
    this.paint();
  }
  /** A picture came in: a stage that stands still is drawn again. */
  loaded() { if (!this.timer) this.paint(); }
  stop() {
    if (this.timer) clearInterval(this.timer);
    this.timer = 0;
    shows.delete(this.canvas);
    if (this.t) before =  // not a moment old: React's development check, which mounts a page twice
      { at: this.scene.at, time: performance.now(), cat: this.cat, tools: this.tools, pool: poolOf(this.scene), up: lifted(this.scene),
        clock: this.clock, notes: this.notes, books: hasBooks(this.scene), rise: this.rise };
  }
  /** The same moment on another canvas: the picture of a page that fades away plays on. */
  copyTo(canvas: HTMLCanvasElement): () => void {
    const twin: Show = Object.assign(Object.create(Show.prototype) as Show, this, { canvas, pen: null, timer: 0, notes: [...this.notes], onTag: () => {}, findTone: () => this.tone });
    twin.run(!this.still);
    return () => { if (twin.timer) clearInterval(twin.timer); };
  }
  get arrivesFromOtherHeight() { return this.from !== "" && this.from !== "welcome" && this.wasUp !== lifted(this.scene); }
  /** ms since Start was pressed. */
  get sinceStart() { return this.startAt < 0 ? 0 : this.t - this.startAt; }
  play(n: number) {
    if (this.scene.at !== "task") return;
    if (n > 1) this.turnAt = this.t;
    for (let i = 0; i < n; i++) this.note(384 + i * 8 + Math.random() * 4, 215 - i * 5, { dx: -14 + i * 14 + Math.random() * 8 });
  }
  focus(role: string | null) { this.focused = role; if (!this.timer) this.paint(); }

  private keep(scene: EveningScene) { if (scene.at === "ready") this.tools = scene.tools; }
  /** Notes who is new: each coding agent's walk-in, and each seat that joined or changed. */
  private arrivals(first: boolean) {
    const s = this.scene;
    if (s.at === "ready") {
      const base = this.from === "welcome" ? SUNSET - 900 : NEVER;
      const batch = first || (this.came.size === 0 && this.t < SUNSET);
      const here = s.tools.filter((tool) => tool.state !== "installing" && !inWings(tool));
      for (const kind of this.came.keys()) if (!here.some((tool) => tool.kind === kind)) this.came.delete(kind);
      here.forEach((tool, i) => { if (!this.came.has(tool.kind)) this.came.set(tool.kind, batch ? Math.max(base + i * 1200, base > 0 ? this.t : NEVER) : this.t); });
      const all = s.tools.length > 1 && s.tools.every((tool) => tool.state === "ready");
      if (!all) this.tuneAt = -1;
      else if (this.tuneAt < 0) this.tuneAt = Math.max(this.t, ...this.came.values()) + WALK_MS + 600;
      this.tools = s.tools;
    }
    if (s.at === "team") {
      const now = new Map(s.seats.map((x) => [x.role, `${x.instrument}:${x.blocked ?? ""}`]));
      const fresh = [...now].filter(([role, sign]) => this.joined.get(role)?.sign !== sign);
      const at = first || fresh.length > 2 ? NEVER : this.t;
      this.joined = new Map([...now].map(([role, sign]) => { const old = this.joined.get(role); return [role, { sign, at: old?.sign === sign ? old.at : at }]; }));
    }
  }
  private note(x: number, y: number, more: Partial<Note> = {}) {
    if (!this.still && this.notes.length < 24) this.notes.push({ x, y, born: this.clock, sway: Math.random() * 6, ...more });
  }
  /** True once every `ms`, from `at` on. */
  private every(ms: number, at = 0) { return this.t >= at && Math.floor((this.t - at) / ms) !== Math.floor((this.t - at - TICK) / ms); }

  private tick() {
    const now = performance.now(), d = Math.min(TICK * 2, now - this.last);  // a busy moment slows the stage, it doesn't jump
    this.last = now;
    if (!setReady()) return this.paint();
    this.t += d;
    this.clock += d;
    const gap = catSpot(this.scene) - this.cat;
    const walks = Math.abs(gap) >= 3;
    if (walks && this.rise >= 1) this.cat += Math.sign(gap) * d * 0.034;
    else this.rise = clamp(this.rise + (walks ? d : -d) / CAT_UP_MS);
    this.sounds();
    this.paint();
  }
  /** The stagehand pulls the sky up on his rope, for a page that stands higher than the one before. */
  private get raises() { return !this.still && lifted(this.scene) && this.from !== "" && !this.wasUp; }
  private get introduces() { return this.from === "task" || this.from === "bring" || this.from === "becomes"; }
  private cue(i: number, n: number) { return this.introduces ? CUE_FIRST + i * cueStep(n) : NEVER; }

  /** The notes, and the page the conductor turns by himself. */
  private sounds() {
    const s = this.scene, { t } = this;
    if (s.at === "ready" && this.tuneAt >= 0) toolSpots(s.tools.length).slice(0, 2).forEach((p, i) => {
      const at = this.tuneAt + 1350 + i * 1600;
      if (t > at && (t - at) % TUNE_ROUND < TUNING && this.every(640, at)) this.note(p.x + 12, p.y - 52);
    });
    if ((s.at === "task" || s.at === "team") && this.every(9000, 5000)) this.turnAt = t;
    if ((s.at !== "team" && s.at !== "start") || (s.at === "team" && s.imported)) return;
    seated(s.seats).forEach((p, i) => {
      if (p.blocked) return;
      const { x, y, flip } = p.spot, at = this.cue(i, s.seats.length), up = y - 46;
      if (s.at === "start") { if (t - this.startAt > 1050 && this.every(520, this.startAt + i * 130)) this.note(x, up, { toConductor: true }); }
      else if ([100, 420, 740].some((m) => t >= at + m && t - TICK < at + m) || (this.focused === p.role && this.every(420, i * 90)))
        this.note(x + (flip ? -6 : 6), up, { dx: flip ? -14 : 14 });
    });
  }

  /** The page's colours blend to the next step's in CSS (Setup.css, "Evening"); the scenery keeps to the same moment. A
   *  stage that stands still has the step's own colour. */
  private findTone() {
    const step = this.canvas.closest<HTMLElement>("[data-colours]")?.dataset.colours, own = step === "team" ? 2 : step === "task" ? 1 : 0;
    return this.timer ? Number(getComputedStyle(this.canvas).getPropertyValue("--tone") || own) : own;
  }
  /** Scenery after sunset, in the colour of the step, or between two while they blend. */
  private night(name: string, x: number, y: number, alpha: number) {
    const at = Math.floor(this.tone);
    this.lay(`${name}-${STEPS[at]}`, x, y, alpha);
    if (this.tone > at) this.lay(`${name}-${STEPS[at + 1]}`, x, y, alpha * (this.tone - at));
  }
  private lay(key: string, x = 0, y = 0, alpha = 1) {
    const img = picture(`set/${key}`), pen = this.pen!;
    if (!img || alpha <= 0) return;
    pen.globalAlpha = steps(alpha);
    pen.drawImage(img, Math.round(x), Math.round(y));
    pen.globalAlpha = 1;
  }
  private ink(ink: number, x: number, y: number, w = 1, h = 1) {
    const img = picture("set/inks");
    if (img) this.pen!.drawImage(img, ink, 0, 1, 1, x, y, w, h);
  }
  private rope(x: number, to: number, shift = 0) {
    const img = picture("set/rope"), h = Math.min(300, Math.round(to));
    if (img && h > 0) this.pen!.drawImage(img, 0, shift, 2, h, x, 0, 2, h);
  }
  /** One figure with its feet at x, y. light: 1 is full, less is dimmed towards the dark. */
  private put(wanted: string, x: number, y: number, light = 1, flip = false, alpha = 1) {
    const who = wanted.split("/", wanted.startsWith("band") ? 2 : 1).join("/");
    if (picture(wanted) && who !== "props") this.shown.set(who, wanted);
    const key = picture(wanted) ? wanted : this.shown.get(who) ?? wanted;  // keeps the last pose while the next one loads
    const img = picture(key), b = box(key.replace(/\/playing-\d$/, "")), pen = this.pen!, s = this.scratch.getContext("2d");
    if (!img || !b || !s || alpha <= 0) return;
    const [w, , , , , bottom, ax] = b;
    s.clearRect(0, 0, 128, 128);
    s.save();
    if (flip) { s.translate(w, 0); s.scale(-1, 1); }
    s.drawImage(img, 0, 0);
    s.restore();
    const inks = light < 1 && picture("set/inks");
    if (inks) {
      s.globalCompositeOperation = "source-atop";
      s.globalAlpha = 1 - steps(light);
      s.drawImage(inks, INK.dim, 0, 1, 1, 0, 0, 128, 128);
      s.globalCompositeOperation = "source-over";
      s.globalAlpha = 1;
    }
    pen.globalAlpha = steps(alpha, 6);
    pen.drawImage(this.scratch, Math.round(x - (flip ? w - ax : ax)), y - bottom);
    pen.globalAlpha = 1;
  }

  private sky(T: number, up: number) {
    const pen = this.pen!, { clock, still } = this, sunset = this.from === "welcome" && this.scene.at === "ready" && !still;
    const day = sunset ? 1 - ease(T / 2100) : 0, down = sunset ? ease((T - 100) / 2000) : 1;
    pen.clearRect(0, 0, ...ART);
    this.lay("sky-day", 0, 0, day ** 1.4);
    STARS.forEach(([x, y], i) => {
      const clear = x < 330 || x === 440 || x === 466 || x === 472 ? 1 - up : 1;  // clear of the words and the card's edge
      const v = clear * (1 - day) * (still ? 0.8 : 0.45 + 0.45 * Math.sin(clock / 700 + i * 2.3));
      if (v <= 0.15) return;
      pen.globalAlpha = steps(v, 5);
      this.ink(INK.star, x, y);
      if (i % 4 === 1 && v > 0.6) { pen.globalAlpha = 0.35; this.ink(INK.star, x - 1, y, 3, 1); this.ink(INK.star, x, y - 1, 1, 3); }
      pen.globalAlpha = 1;
    });
    const f = (clock % 17000 - 9000) / 600;
    if (!still && !sunset && f > 0 && f < 1) for (let i = 0; i < 9; i++) {
      pen.globalAlpha = (1 - i / 9) * (1 - f) * 0.9;
      this.ink(INK.shooting, Math.round(330 + f * 90 - i * 2), Math.round(14 + f * 34 - i * 0.75), 2, 1);
    }
    pen.globalAlpha = 1;
    if (sunset && down < 1) {
      const y = Math.round(77 + down * 170);
      this.rope(340, y - 38);
      this.rope(384, y - 38);
      this.lay(`sun-${Math.floor(clock / 250) % 8}`, 298, y - 64);
    }
    const moon = sunset ? ease((T - 1000) / 1700) : 1 - up;
    if (moon > 0) {
      const x = 344 + (still ? 0 : Math.round(1.6 * Math.sin(clock / 1500))), y = Math.round(26 - 125 * (1 - moon));
      this.rope(x + 25, y + 7);
      this.rope(x + 60, y + 7);
      this.lay("moon", x, y);
    }
    const cy = sunset ? lerp(37, 66, (T - 600) / 2000) : 66 - 140 * up;
    if (cy > -70) {
      const x = Math.round(lerp(sunset ? 276 : 252, 252, T / 2000) + (still ? 0 : 5 * Math.sin(clock / 3500)));
      const y = Math.round(cy + (still ? 0 : 1.4 * Math.sin(clock / 1100)));
      this.rope(x + 23, y + 1);
      this.rope(x + 103, y + 1);
      if (day > 0) this.lay("cloud-day", x, y);
      this.night("cloud", x, y, 1 - day);
    }
    const rise = Math.round(-37 * (1 - down));
    if (day > 0) this.lay("hills-day", 0, rise);
    this.night("hills", 0, rise, 1 - day);
    LAMPS.forEach((group, i) => {
      if ((sunset && T < 1000 + i * 85) || (!still && (i * 7 + Math.floor(clock / 2600 + i * 0.37)) % 23 === 0)) return;
      for (const [x, y] of group) this.ink(INK.lamp, x, y + rise);
    });
    if (day > 0) this.lay("floor-day");
    this.night("floor", 0, 0, 1 - day);
  }

  private paint() {
    const s = this.scene, { still, from, clock, t } = this;
    this.pen ??= setReady() ? this.canvas.getContext("2d") : null;
    if (!this.pen) {  // the set is still loading
      if (!this.timer) [...pictures.values()].filter((i) => !i.complete).slice(0, 1).forEach((i) => i.addEventListener("load", () => this.paint(), { once: true }));
      return;
    }
    this.tone = this.findTone();
    const pen = this.pen, T = still ? 1e6 : t, sunset = from === "welcome" && s.at === "ready" && !still, isUp = lifted(s);
    this.sky(T, isUp ? (this.wasUp || !from ? 1 : ease(T / 700)) : this.wasUp ? 1 - ease(T / 900) : 0);
    const on = sunset ? (T < SUNSET - 500 ? 0 : T < SUNSET - 420 ? 0.6 : T < SUNSET - 300 ? 0.15 : 1) : from ? clamp(T / 450) : 1;
    const pool = poolOf(s);
    if (this.pool && on < 1) this.lay(`pool-${this.pool}`, 0, 0, 1 - on);
    this.lay(`pool-${pool}`, 0, 0, on);

    const cast: [number, () => void][] = [];
    const add = (z: number, key: string, x: number, y: number, light = 1, flip = false, alpha = 1) => cast.push([z, () => this.put(key, x, y, light, flip, alpha)]);
    const loop = (motion: string, ms: number, at = 0) => { const f = framesOf(motion); return f[Math.floor(Math.max(0, T - at) / ms) % f.length]; };
    const once = (motion: string, ms: number, at: number) => { const f = framesOf(motion); return f[Math.min(f.length - 1, Math.max(0, Math.floor((T - at) / ms)))]; };
    /** Stands, shifts his weight, and looks at the watch now and then. */
    const waits = (who: string, idle: string, every: number, off: number) => {
      const u = (clock + off) % every;
      return u < 2400 ? `${who}/check-watch-${Math.floor(u / 150)}` : loop(`${who}/${idle}`, 900);
    };
    const chair = (p: Spot, light = 0.6) => add(p.z ?? p.y, "props/chair", p.x, p.y, light, p.flip);
    const lit = sunset ? lerp(0.45, 1, on) : 1;

    add(246, s.at === "kept" ? "props/podium-covered" : "props/podium", 400, 269, sunset ? Math.min(1, lerp(1, 0.5, T / 900) + on * 0.5) : 1);
    if (sunset && T < 1100) {
      const k = lerp(1, 0.15, T / 800), a = 1 - clamp((T - 500) / 600);
      for (const [n, x, y] of WELCOME) add(y, `band/${n}`, x, y, k, false, a);
      add(247, "conductor/score-shut", 402, 247, k, true, a);
    }
    if ((s.at === "ready" || s.at === "discard") && (!sunset || T > 900)) add(247, "props/stand", 402, 247, lit, false, sunset ? (T - 900) / 500 : 1);
    if (s.at === "ready") this.ready(s.tools, T, add, { loop, once, waits });
    if (s.at === "task" && from === "ready" && T < 1500) {
      const spots = toolSpots(this.tools.length);  // the coding agents leave the stage to the conductor
      this.tools.forEach((tool, i) => { const p = spots[i], y = p.y; add(y, loop(`${PLAYER[tool.kind]}/walk`, 90), p.x - T / 22, y, lerp(1, 0.2, T / 1000), true, 1 - clamp((T - 600) / 700)); });
    }
    if (s.at === "task" || s.at === "team" || s.at === "start") {
      const fresh = s.at === "task" && from !== "team" && from !== "task" && from !== "start" && from !== "kept" && from !== "";
      const pose = s.at === "start" ? (still ? "conductor/downbeat-3" : loop("conductor/downbeat", 150, this.startAt))
        : s.at === "task" && s.reading && !still ? loop("conductor/turn-page", 150)
        : fresh && T < 2050 ? (T < 700 ? "conductor/score-shut" : once("conductor/open-score", 150, 700))
        : this.turnAt >= 0 && t - this.turnAt < 1600 && !still ? once("conductor/turn-page", 100, this.turnAt) : "conductor/score-open";
      add(247, pose, 402, 247, fresh ? lerp(0.3, 1, (T - 250) / 500) : 1, true, fresh ? (T - 150) / 350 : 1);
    }
    if (hasBooks(s)) add(270, "props/score-stack", 350, 270);
    else if (this.books && T < 300) add(270, "props/score-stack", 350, 270, 1, false, 1 - T / 300);
    if (s.at === "team" && s.imported) seatSpots(s.seats.length).forEach((p) => chair(p));
    else if (s.at === "team" || s.at === "start") this.band(s, T, add);
    else this.tell(null);
    if (s.at === "becomes") chairSpots(s.chairs).forEach((p) => chair(p));
    if (s.at === "discard") seatSpots(s.seats.length).forEach((p) => add(p.z ?? p.y, "props/dust-sheet", p.x, p.y + 1));
    if (s.at === "bring" || s.at === "becomes") {
      const near = s.at === "bring" ? [310, 262, 346, 268] : s.chairs > 3 ? [290, 258, 310, 268] : [286, 258, 306, 268];
      add(near[1], still ? "codex/stand-case" : waits("codex", "wait", 9000, 4200), near[0], near[1]);
      add(near[3], still ? "claude-code/stand-case" : waits("claude-code", "wait", 11000, 0), near[2], near[3]);
    }
    this.stagehand(T, cast, add, waits, sunset);
    cast.push([this.catY(this.cat) + 1, () => this.drawCat()]);
    cast.sort((a, b) => a[0] - b[0]).forEach(([, draw]) => draw());
    if (sunset && T < 900) this.lay("side-curtain", 376 + 110 * ease(T / 900), -42);  // Welcome's side curtain draws back

    this.notes = this.notes.filter((n) => clock - n.born < (n.toConductor ? 2000 : 1700));
    for (const n of this.notes) {
      const u = (clock - n.born) / (n.toConductor ? 2000 : 1700);
      const x = n.toConductor ? lerp(n.x, 394, u) : n.x + 5 * Math.sin(u * 5 + n.sway) + (n.dx ?? 0) * u;
      const y = n.toConductor ? lerp(n.y, 205, u) - 26 * Math.sin(Math.PI * u) : n.y - 46 * u;
      this.lay("note", x - 5, y - 7, steps(Math.min(1, u * 6, (1 - u) * 4), 3));
    }
    pen.globalAlpha = 1;
  }

  private ready(tools: ToolOnStage[], T: number, add: (z: number, key: string, x: number, y: number, light?: number, flip?: boolean, alpha?: number) => void,
    play: { loop: (m: string, ms: number, at?: number) => string; once: (m: string, ms: number, at: number) => string; waits: (who: string, idle: string, every: number, off: number) => string }) {
    const SIDE: Partial<Record<ToolOnStage["state"], string>> = { "not-in-plan": "turn-away-1", cancelled: "close-case-6", "timed-out": "check-watch-4", failed: "sit-case" };
    const here = tools.filter((tool) => tool.state !== "installing" && PLAYER[tool.kind]), spots = toolSpots(here.length);
    here.forEach((tool, i) => {
      const who = PLAYER[tool.kind], p = inWings(tool) ? WINGS : spots[i];
      if (inWings(tool)) return add(p.y, `${who}/${SIDE[tool.state] ?? "stand-case"}`, p.x, p.y, 1, p.flip);
      const light = tool.state === "waiting" ? 0.72 : 1;
      if (this.still) return add(p.y, `${who}/stand-case`, p.x, p.y, light);
      const go = T - (this.came.get(tool.kind) ?? NEVER);
      if (go < 0) return;
      const x = lerp(p.x - WALK, p.x, go / WALK_MS), tune = this.tuneAt < 0 ? -1 : T - this.tuneAt - i * 1600;
      const pose = go < WALK_MS ? play.loop(`${who}/walk`, 90, T - go)
        : tune < 0 ? play.waits(who, "wait", 11000 - i * 700, i * 4200)
        : tune < 1350 ? play.once(`${who}/open-case`, 150, T - tune)
        : (tune - 1350) % TUNE_ROUND < TUNING ? play.loop(`${who}/tune`, FRAME_MS, T - tune + 1350) : `${who}/tune-0`;
      add(p.y, pose, x, p.y, lerp(0.4, light, go / WALK_MS), false, go / 300);
    });
  }

  /** The team in its seats. On the way in the light finds each player in turn; then the row under the pointer has it. */
  private band(s: Extract<EveningScene, { at: "team" | "start" }>, T: number, add: (z: number, key: string, x: number, y: number, light?: number, flip?: boolean, alpha?: number) => void) {
    const { t, clock, still } = this, playing = s.at === "start" && t - this.startAt > 1050;
    let tag: Tag | null = null;
    seated(s.seats).forEach((p, i) => {
      const { x, y, flip, z = y } = p.spot, u = T - this.cue(i, s.seats.length), now = !still && u > 0 && u < CUE_MS && s.at === "team";
      const mine = this.focused === p.role && s.at === "team", light = u < 0 ? 0.28 : this.focused === null || mine || s.at === "start" ? 1 : 0.5;
      if (mine || (now && this.focused === null)) tag = { role: p.role, x, y: y - (p.blocked ? 60 : 56), waits: p.blocked };
      if (now || mine) {
        const beam = picture("set/beam"), pen = this.pen!;
        if (beam) { pen.globalAlpha = steps(mine ? 1 : Math.min(1, u / 120, (CUE_MS - u) / 300), 6); pen.drawImage(beam, 0, 0, 68, y, x - 34, 0, 68, y); pen.globalAlpha = 1; }
      }
      if (p.blocked) {  // an empty chair with the closed case on it
        const k = now || mine ? 1 : Math.min(0.6, light);
        add(z, "props/chair", x, y, k, flip);
        return add(z + 1, "props/case-tiny", x + 1, y - 14, k);
      }
      const since = t - (this.joined.get(p.role)?.at ?? NEVER), art_ = art(p.instrument);
      if (!still && since < 400 && Math.floor(since / 100) % 2 === 0) return;
      const moves = !still && (now || mine || playing || since < 1600);
      const room = !this.raises ? 1 : clamp(flip ? (T - 700) / 400 : T / 300);  // the stagehand stands there until the sky is up
      add(z, moves ? `band/${art_}/playing-${(Math.floor(clock / FRAME_MS) + i * 2) % playingFrames(art_)}` : `band/${art_}`, x, y, light, flip, room);
    });
    this.tell(tag);
  }
  private tell(tag: Tag | null) {
    const said = tag ? `${tag.role}|${tag.x}|${tag.y}|${tag.waits ?? ""}` : "";
    if (said !== this.tag) { this.tag = said; this.onTag(tag); }
  }

  private stagehand(T: number, cast: [number, () => void][], add: (z: number, key: string, x: number, y: number, light?: number, flip?: boolean, alpha?: number) => void,
    waits: (who: string, idle: string, every: number, off: number) => string, sunset: boolean) {
    const s = this.scene, { still, clock } = this;
    if (s.at === "kept") return add(268, "stagehand/pull-sheet-0", 462, 268, 1, true);
    if (s.at === "bring") {  // brings the chairs from the wing
      const x = still ? 452 : lerp(484, 452, T / 1200), f = framesOf("stagehand/carry-chairs");
      return add(268, x > 452 ? f[1 + Math.floor(T / 150) % (f.length - 1)] : f[0], x, 268, 1, true);
    }
    const hauls = sunset ? T < 2800 : this.raises && T < 1100;
    if (hauls) {  // the sky goes up or down on his rope
      const takes = sunset ? 1 : clamp(T / 200), a = sunset ? 1 : takes - clamp((T - 700) / 400);
      if (takes < 1) add(268, waits("stagehand", "idle", 13000, 3000), 447, 268, 1, true, 1 - takes);  // the rope comes down to him first
      cast.push([268, () => { this.pen!.globalAlpha = steps(a); this.rope(ROPE_X, 198 * takes, Math.floor(clock / 60) % 5); this.pen!.globalAlpha = 1; this.lay(`pull-${Math.floor(clock / 125) % 8}`, 413, 196, a); }]);
      return;
    }
    const by = s.at === "ready" ? !s.tools.some(inWings) : s.at === "task" || s.at === "discard" || (s.at === "becomes" && s.chairs <= 3);
    if (!by) return;
    const free = sunset ? ease((T - 2800) / 500) : 1;
    if (free < 1) cast.push([1, () => this.rope(ROPE_X, 225 * (1 - free))]);
    add(268, still ? "stagehand/idle-0" : waits("stagehand", "idle", 13000, 3000), 447, 268, 1, true);
  }

  /** The cat walks along the front of the floor, and further back where the podium stands. */
  private catY(x: number) { return 270 + Math.round(8 * ease((x - 70) / 20) * ease((372 - x) / 20)); }
  private drawCat() {
    const x = this.still ? catSpot(this.scene) : this.cat, gap = catSpot(this.scene) - x, y = this.catY(x), pen = this.pen!;
    if (this.still || this.rise <= 0) return this.lay("cat-asleep", x - 24, y - 28);
    if (this.rise < 1) return this.lay(`cat-up-${Math.floor(this.rise * CAT_UP)}`, x - 24, y - 29);
    const img = picture(`set/cat-${Math.floor(this.clock / 110) % 8}`);
    if (!img) return;
    pen.save();
    if (gap < 0) { pen.translate(Math.round(x) * 2, 0); pen.scale(-1, 1); }
    pen.drawImage(img, Math.round(x) - 24, y - 29);
    pen.restore();
  }
}
