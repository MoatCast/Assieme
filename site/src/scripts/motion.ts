// The moving scenes, the clips and the "Pause motion" key. Without this script the stills and posters show.
const FPS = 10, STRIP = 22; // each strip holds 22 frames, one above the other
const PACE = 2 / 3; // of the drawn speed: a player changes pose every 300 ms, as in the app
const strips = import.meta.glob<string>('../assets/scenes/*-[0-9][0-9].webp', { eager: true, query: '?url', import: 'default' });
const films = import.meta.glob<string>('../assets/clips/*.mp4', { eager: true, query: '?url', import: 'default' });

// The length of each scene, and the second its still shows. A scene starts at its still, so the picture never jumps.
const TIMES: Record<string, [seconds: number, still: number]> = {
  opening: [22, 11.1], end: [24, 1], 'phone-opening': [22, 11.1], 'phone-end': [24, 1],
};

const key = document.querySelector<HTMLButtonElement>('[data-motion]')!;
const phone = matchMedia('(max-width: 767px)');
const demo = document.querySelector('dialog')!; // the scenes behind it rest while it is open
let playing = !matchMedia('(prefers-reduced-motion: reduce)').matches;

class Scene {
  t = 0;
  seen = false;
  onframe?: (t: number) => void;
  private name = '';
  private canvas?: HTMLCanvasElement;
  private loaded = new Map<number, HTMLImageElement>();
  private drawn = -1;

  constructor(public el: HTMLElement) {
    this.choose();
    phone.addEventListener('change', () => this.choose());
    new IntersectionObserver((e) => { this.seen = e.at(-1)!.isIntersecting; run(); }, { rootMargin: '200px' }).observe(el);
  }

  /** The wide or the phone version, back at its still. */
  private choose() {
    const { wide, phone: narrow } = this.el.dataset;
    this.name = phone.matches && narrow ? `phone-${narrow}` : wide ?? '';
    this.canvas?.remove();
    this.canvas = undefined;
    this.loaded.clear();
    this.drawn = -1;
    this.t = TIMES[this.name]?.[1] ?? 0;
  }

  private strip(n: number) {
    let img = this.loaded.get(n);
    if (!img) {
      img = new Image();
      img.src = strips[`../assets/scenes/${this.name}-${String(n).padStart(2, '0')}.webp`]!;
      img.decode().then(() => this.step(0), () => {}); // a strip that fails to load leaves the last picture on screen
      this.loaded.set(n, img);
    }
    return img.complete && img.naturalWidth ? img : null;
  }

  /** Moves the clock and draws. The clock waits while a strip loads. */
  step(seconds: number) {
    const time = TIMES[this.name];
    if (!time) return;
    const t = (this.t + seconds) % time[0], frame = Math.floor(t * FPS + 1e-6), n = Math.floor(frame / STRIP);
    const img = this.strip(n);
    if (seconds) this.strip((n + 1) % Math.ceil((time[0] * FPS) / STRIP));
    if (!img) return;
    this.t = t;
    if (frame === this.drawn) return;
    const w = img.naturalWidth, h = Number(this.el.style.getPropertyValue(this.name.startsWith('phone-') ? '--p-h' : '--w-h'));
    if (!this.canvas) {
      this.canvas = Object.assign(document.createElement('canvas'), { width: w, height: h });
      this.canvas.setAttribute('aria-hidden', 'true'); // the still under it carries the description
      this.el.append(this.canvas);
    }
    this.canvas.getContext('2d')!.drawImage(img, 0, (frame % STRIP) * h, w, h, 0, 0, w, h);
    this.drawn = frame;
    this.onframe?.(t);
  }
}

let waiting = 0, last = 0;
function run() {
  if (waiting || !playing || !scenes.some((s) => s.seen)) return;
  last = performance.now();
  waiting = requestAnimationFrame(tick);
}
function tick(now: number) {
  waiting = 0;
  if (!playing) return;
  const passed = Math.min(0.2, Math.max(0, (now - last) / 1000));
  last = now;
  if (!demo.open) for (const s of scenes) if (s.seen) s.step(passed * PACE);
  if (scenes.some((s) => s.seen)) waiting = requestAnimationFrame(tick);
}

const scenes: Scene[] = [];
for (const el of document.querySelectorAll<HTMLElement>('.scene')) scenes.push(new Scene(el));

// The name tags of the opening show between two times.
const tags = [...document.querySelectorAll<HTMLElement>('[data-tag]')].map((el) => ({ el, at: el.dataset.tag!.split('-').map(Number) as [number, number] }));
const opening = scenes.find((s) => s.el.closest('.hero'))!;
opening.onframe = (t) => { for (const { el, at } of tags) el.hidden = t < at[0] || t >= at[1]; };

// Clips: the file loads when its tab is open, near the screen and allowed to move. Each has its own key, and a click on the picture does the same.
class Clip {
  on = playing;
  private seen = false;
  private near = false;
  private key: HTMLButtonElement;
  constructor(private video: HTMLVideoElement) {
    this.key = video.parentElement!.querySelector<HTMLButtonElement>('[data-play]')!;
    const foot = this.key.closest<HTMLElement>('.foot')!;
    let at = 0;
    video.ontimeupdate = () => { // the line on the foot shows how far the clip has come
      const now = video.currentTime / video.duration || 0;
      foot.toggleAttribute('data-again', now < at);
      foot.style.setProperty('--at', String(at = now));
    };
    this.key.onclick = video.onclick = () => this.set(!this.on);
    new IntersectionObserver((e) => { this.seen = e.at(-1)!.isIntersecting; this.update(); }, { threshold: 0.25 }).observe(video);
    new IntersectionObserver((e) => { this.near ||= e.at(-1)!.isIntersecting; this.picture(); }, { rootMargin: '600px' }).observe(video.closest('section')!);
    this.label();
  }
  set(on: boolean) { this.on = on; this.label(); this.picture(); this.update(); }
  /** Before it plays: its first picture if it starts by itself, so it does not jump back, else the still that says more. */
  private picture() {
    const { start, still } = this.video.dataset;
    if (this.near && !this.video.currentTime) this.video.poster = (this.on && start) || still!;
  }
  private label() {
    const text = this.on ? 'Pause' : 'Play', span = this.key.querySelector('span');
    this.key.classList.toggle('paused', !this.on);
    if (span) span.textContent = text; else this.key.ariaLabel = text;
  }
  private update() {
    if (!this.on || !this.seen) return this.video.pause();
    if (!this.video.src) this.video.src = films[`../assets/clips/${this.video.dataset.clip}.mp4`]!;
    if (this.video.error) this.video.load(); // the file did not arrive before
    this.video.play().catch((e) => { if (e.name !== 'AbortError') { this.on = false; this.label(); } }); // it cannot play, or the browser saves power: the key says Play
  }
}
const clips = [...document.querySelectorAll<HTMLVideoElement>('video[data-clip]')].map((v) => new Clip(v));

function label() {
  key.classList.toggle('paused', !playing);
  key.querySelector('span')!.textContent = playing ? 'Pause motion' : 'Play motion';
}
key.onclick = () => {
  playing = !playing;
  label();
  for (const c of clips) c.set(playing);
  run();
};
label();
run();
