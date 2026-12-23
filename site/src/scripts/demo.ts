// The live demo loads only after "Start the demo". The frame's own story says which step it is at (demo/story.ts).
type Step = 'helping' | 'asking' | 'finishing' | 'review' | 'merged';
const NUMBER: Record<Step, number> = { helping: 1, asking: 2, finishing: 3, review: 3, merged: 3 };

const dialog = document.querySelector<HTMLDialogElement>('dialog.demo')!;
const one = <T extends HTMLElement>(q: string) => dialog.querySelector<T>(q)!;
const wait = one('.wait'), end = one('.demo-end'), bars = [...dialog.querySelectorAll<HTMLElement>('.steps i')];
let frame: HTMLIFrameElement | null = null, timer = 0, since = 0, step: Step | null = null;

function show(next: Step) {
  if (next !== step) since = Date.now();
  step = next;
  const n = NUMBER[step], yours = step === 'asking' || step === 'review';
  bars.forEach((bar, i) => { bar.className = i + 1 < n || step === 'merged' ? 'done' : i + 1 === n && yours ? 'yours' : ''; });
  one('[data-step]').textContent = String(n);
  for (const t of dialog.querySelectorAll<HTMLElement>('[data-title]')) t.hidden = t.dataset.title !== step;
  dialog.classList.toggle('merged', step === 'merged');
  const ended = step === 'merged' && Date.now() - since >= 2500; // first the app shows the merge
  if (ended === end.hidden) {
    end.hidden = !ended;
    if (ended) end.scrollIntoView({ block: 'nearest' });
  }
  frame?.contentDocument?.body?.toggleAttribute('data-ended', ended);
}

function look() {
  const demo = (frame?.contentWindow as (Window & { demo?: { step(): Step } }) | null)?.demo;
  if (demo) return show(demo.step());
  if (Date.now() - since > 20_000) wait.textContent = 'The demo did not load. Check your connection, then choose “Start again”.';
}

function start() {
  frame?.remove();
  wait.textContent = 'Loading the demo';
  show('helping');
  since = Date.now();
  frame = Object.assign(document.createElement('iframe'), { src: dialog.dataset.address!, title: 'Assieme with an example team' });
  wait.after(frame);
  clearInterval(timer);
  timer = window.setInterval(look, 250);
}

document.querySelector<HTMLElement>('[data-demo]')!.onclick = () => { dialog.showModal(); start(); };
for (const b of dialog.querySelectorAll<HTMLElement>('[data-again]')) b.onclick = start;
one('[data-close]').onclick = () => dialog.close();
dialog.onclose = () => { clearInterval(timer); frame?.remove(); frame = null; step = null; };
