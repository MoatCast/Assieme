// The live demo loads only after a click on its picture. The app in the frame says which of the three steps it is at (demo/guide.ts).
type Step = 1 | 2 | 3 | 'end';

const dialog = document.querySelector<HTMLDialogElement>('dialog.demo')!;
const one = <T extends HTMLElement>(q: string) => dialog.querySelector<T>(q)!;
const wait = one('.wait'), end = one('.demo-end'), marks = [...dialog.querySelectorAll('.marks li')];
let frame: HTMLIFrameElement | null = null, timer = 0, since = 0, freed = false;
let step: Step | null = null;

function show(next: Step) {
  if (next !== step) since = Date.now();
  step = next;
  marks.forEach((mark, i) => {
    const done = next === 'end' || i + 1 < next;
    mark.className = done ? 'done' : i + 1 === next ? 'now' : '';
    mark.ariaCurrent = i + 1 === next ? 'step' : null;
  });
  const ended = next === 'end' && !freed && Date.now() - since >= 2500; // first the app shows the merge
  dialog.classList.toggle('ended', next === 'end');
  if (ended === end.hidden) {
    end.hidden = !ended;
    if (ended) end.focus();
  }
  frame?.contentDocument?.body?.toggleAttribute('data-ended', ended);
}

/** The app in the frame, once it has drawn itself. Offline, the browser puts its own error page there, which may not be read. */
function app() {
  try {
    const w = frame!.contentWindow as Window & { demo?: { step(): Step } };
    return w.document.getElementById('root')!.childElementCount ? w.demo : undefined;
  } catch { return undefined; }
}

function look() {
  const demo = app();
  if (demo) {
    frame!.classList.add('ready');
    wait.hidden = true;
    return show(demo.step());
  }
  if (Date.now() - since > 20_000) wait.textContent = 'The demo did not load. Check your connection, then choose “Restart the demo”.';
}

function start() {
  frame?.remove();
  freed = false;
  wait.textContent = 'Loading the demo';
  wait.hidden = false;
  show(1);
  since = Date.now();
  frame = Object.assign(document.createElement('iframe'), { src: dialog.dataset.address!, title: 'Assieme with an example team' });
  wait.after(frame);
  clearInterval(timer);
  timer = window.setInterval(look, 250);
}

document.querySelector<HTMLElement>('[data-demo]')!.onclick = () => { dialog.showModal(); start(); };
one('[data-again]').onclick = start;
one('[data-free]').onclick = () => { freed = true; look(); frame?.focus(); };
one('[data-close]').onclick = () => dialog.close();
dialog.onclose = () => { clearInterval(timer); frame?.remove(); frame = null; step = null; document.querySelector<HTMLElement>('[data-demo] button')!.focus(); };
