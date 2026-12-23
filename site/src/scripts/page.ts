// Tabs, and "Send to your Mac" on a phone.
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

for (const key of document.querySelectorAll<HTMLButtonElement>('[data-send]')) {
  const label = key.querySelector('span')!, text = label.textContent!;
  const say = (words: string) => { label.textContent = words; setTimeout(() => (label.textContent = text), 4000); };
  key.onclick = async () => {
    const url = document.querySelector<HTMLLinkElement>('link[rel=canonical]')!.href;
    try {
      if (navigator.share) return await navigator.share({ title: document.title, url });
      await navigator.clipboard.writeText(url);
      say('Link copied');
    } catch (e) {
      if ((e as Error).name !== 'AbortError') say('Link not copied'); // AbortError: the visitor closed the share menu
    }
  };
}
