// How a page is read: for how long, how far down, which part of the start page, and which main keys are clicked.
// components/Analytics.astro starts this, only when the visit may be counted. worker.mjs stores it; visits.sql reads it.
const CLICKS = {
  download: 'a[href$=".dmg"]',
  homebrew: '[data-copy]',
  send: '[data-send]',
  demo: '[data-demo]',
  clip: '[data-tabs] [role=tab]:not(#tab-demo)',
};
const IDLE = 60_000; // a page left open on the screen stops counting after a minute

export function measure() {
  const view = crypto.randomUUID(); // one page view, not a visitor: kept nowhere, so a page hidden twice counts once
  const parts = [...document.querySelectorAll<HTMLElement>('header.hero, main > section[aria-labelledby]')]
    .map((box) => ({ box, name: box.getAttribute('aria-labelledby')?.replace(/-h$/, '') ?? 'opening' }));
  const demo = document.querySelector<HTMLDialogElement>('dialog.demo');
  const reached: Record<string, number> = {}, clicks = new Set<string>(); // reached: the seconds on each part
  let seconds = 0, depth = 0, now = '', active = Date.now();

  const look = () => {
    depth = Math.max(depth, Math.min(100, Math.round((100 * (scrollY + innerHeight)) / document.documentElement.scrollHeight)));
    if (demo?.open) { reached[now = 'demo'] ??= 0; return; }
    let most = 0;
    for (const { box, name } of parts) {
      const { top, bottom, height } = box.getBoundingClientRect();
      if (!height) continue; // the section for the other screen size
      if (top < innerHeight * 0.75) reached[name] ??= 0;
      const shown = Math.min(bottom, innerHeight) - Math.max(top, 0);
      if (shown > most) { most = shown; now = name; }
    }
  };

  for (const type of ['pointermove', 'pointerdown', 'keydown', 'scroll']) addEventListener(type, () => { active = Date.now(); }, { passive: true });
  addEventListener('scroll', look, { passive: true });
  addEventListener('click', ({ target }) => {
    for (const [name, keys] of Object.entries(CLICKS)) if ((target as Element).closest(keys)) clicks.add(name);
  }, true);
  setInterval(() => {
    if (document.visibilityState !== 'visible' || (!demo?.open && Date.now() - active > IDLE)) return;
    look();
    seconds++;
    if (now) reached[now]!++;
  }, 1000);
  // A phone may never say that a page was closed, so each time it is hidden sends the whole count so far.
  document.addEventListener('visibilitychange', () => {
    if (document.visibilityState !== 'hidden') return;
    look();
    navigator.sendBeacon('/visit', JSON.stringify({ view, path: location.pathname, phone: innerWidth < 768, seconds, depth, left: now, parts: reached, clicks: [...clicks] }));
  });
  look();
}
