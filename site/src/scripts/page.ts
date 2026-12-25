// Tabs, the four steps, and "Send to your Mac" on a phone.
for (const root of document.querySelectorAll<HTMLElement>('[data-tabs]')) {
  const tabs = [...root.querySelectorAll<HTMLButtonElement>('[role=tab]')];
  const open = (tab: HTMLButtonElement) => {
    for (const t of tabs) {
      const on = t === tab;
      t.ariaSelected = String(on);
      t.tabIndex = on ? 0 : -1;
      document.getElementById(t.getAttribute('aria-controls')!)!.hidden = !on;
    }
  };
  tabs.forEach((tab, i) => {
    tab.onclick = () => open(tab);
    tab.onkeydown = (e) => {
      const to = { ArrowRight: i + 1, ArrowLeft: i - 1, Home: 0, End: -1 }[e.key];
      if (to === undefined) return;
      e.preventDefault();
      const next = tabs.at(to % tabs.length)!;
      open(next);
      next.focus();
    };
  });
}

const steps = document.querySelector<HTMLElement>('[data-steps]')!;
const buttons = [...steps.querySelectorAll('button')], shots = steps.querySelectorAll('.shot');
buttons.forEach((b, i) => {
  b.onclick = () => buttons.forEach((other, n) => {
    other.ariaPressed = String(n === i);
    shots[n]!.classList.toggle('on', n === i);
  });
});

for (const key of document.querySelectorAll<HTMLButtonElement>('[data-send]')) {
  const label = key.querySelector('span')!, text = label.textContent!, note = key.closest('.words, .hero-words')!.querySelector('[data-note]')!, words = [...note.childNodes];
  let timer = 0;
  const say = (title: string, help?: string) => {
    label.textContent = title;
    key.classList.toggle('sent', !!help);
    if (help) note.textContent = help;
    clearTimeout(timer);
    timer = window.setTimeout(() => { label.textContent = text; key.classList.remove('sent'); note.replaceChildren(...words); }, 4000);
  };
  key.onclick = async () => {
    const url = document.querySelector<HTMLLinkElement>('link[rel=canonical]')!.href;
    try {
      if (navigator.share) return await navigator.share({ title: document.title, url });
      await navigator.clipboard.writeText(url);
      say('Link copied', 'Paste the link in a message to yourself and open it on your Mac.');
    } catch (e) {
      if ((e as Error).name !== 'AbortError') say('Link not copied'); // AbortError: the visitor closed the share menu
    }
  };
}

// The Homebrew command. Where the browser refuses the clipboard, the command is selected instead.
const copy = document.querySelector<HTMLButtonElement>('[data-copy]')!;
const command = copy.parentElement!.querySelector('code')!, said = copy.parentElement!.querySelector('[role=status]')!;
let copied = 0;
copy.onclick = async () => {
  try {
    await navigator.clipboard.writeText(command.textContent!);
  } catch {
    return getSelection()!.selectAllChildren(command);
  }
  copy.classList.add('sent');
  said.textContent = 'Copied';
  clearTimeout(copied);
  copied = window.setTimeout(() => { copy.classList.remove('sent'); said.textContent = ''; }, 2000);
};
