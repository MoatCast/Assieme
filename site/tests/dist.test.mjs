// Checks of the built page: npm test builds first.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { sidebar } from '../src/data/docs.mjs';

const dist = new URL('../dist/', import.meta.url).pathname;
const html = readFileSync(`${dist}index.html`, 'utf8');
const css = readdirSync(`${dist}_astro`).filter((f) => f.endsWith('.css')).map((f) => readFileSync(`${dist}_astro/${f}`, 'utf8')).join('\n');
const text = html.replace(/<(script|style)[\s\S]*?<\/\1>/g, '').replace(/<[^>]+>/g, ' ').replace(/\s+/g, ' ');

test('sections in the order of the drawing', () => {
  assert.deepEqual([...html.matchAll(/<h2[^>]*>(.*?)<\/h2>/gs)].map((m) => m[1].replace(/<[^>]+>/g, '').trim()), [
    'Try Assieme in your browser', 'See how Assieme helps a team', 'One app, from task to merged work', 'Assieme watches the team and steps in',
    'Check the work before you merge', 'Run several teams side by side', 'Built in Rust', 'Common questions', 'Start with a builder and a reviewer', 'The demo is finished']);
});
test('no private paths or loose words', () => {
  for (const word of ['/Users/', 'TODO']) assert.ok(!html.includes(word), word);
  assert.doesNotMatch(text, /\b(some|any|every|no)?things?\b/i);
});
test('no tracking, and no request to another site', () => {
  assert.doesNotMatch(html + css, /google-analytics|gtag\(|plausible|posthog|document\.cookie/);
  assert.doesNotMatch(html, /<(script|img|video|source|iframe)[^>]+(src|srcset)="https?:/);
  assert.doesNotMatch(css, /url\(["']?https?:/);
});
test('Cloudflare may not add its own analytics script to a page', () => assert.match(readFileSync(dist + '_headers', 'utf8'), /^\/\*\n  Cache-Control: [^\n]*no-transform$/m));
test('every file the page names is there', () => {
  const files = new Set([...(html + css).matchAll(/(?<=["'(=\s,])\/([\w@-][\w./@-]*\.\w+)/g)].map((m) => m[1]));
  assert.ok(files.size > 40);
  for (const f of files) assert.ok(existsSync(dist + f), f);
});
test('every picture says what it shows or is marked as decoration', () => {
  for (const [img] of html.matchAll(/<img[^>]*>/g)) assert.match(img, / alt(=|\s|>)/, img);
});
test('figures: only the measured ones, and the memory names what it covers', () => {
  const figures = /<div class="figures">(.*?)<\/ul>/s.exec(html)[1];
  assert.deepEqual([...figures.matchAll(/<b>(.*?)<\/b>/g)].map((m) => m[1].replace('&lt;', '<')), ['<15 ms', '~28 MB', '40 MB']);
  assert.match(text, /~28 MB of memory for the background service when idle/);
});
test('the Homebrew command is on the page, and answers stay closed until a click', () => {
  assert.match(html, /<code>brew install --cask moatcast\/assieme\/assieme<\/code>/);
  assert.equal([...html.matchAll(/<details>\s*<summary>\s*<h3>/g)].length, 6);
  assert.doesNotMatch(html, /<details[^>]*\sopen/);
});
test('the demo waits for its click', () => {
  assert.doesNotMatch(html, /<iframe/);
  assert.match(html, /data-address="\/demo\/index\.html\?team=bookshop&(amp;|#38;)?demo"/);
  assert.ok(existsSync(`${dist}demo/index.html`));
});

// Every built page, the docs and 404.html included. The demo is the app's own build.
const pages = Object.fromEntries(readdirSync(dist, { recursive: true })
  .filter((f) => f.endsWith('.html') && !f.startsWith('demo')).map((f) => [f, readFileSync(dist + f, 'utf8')]));
const docs = sidebar.flatMap((g) => g.items);

test('the 19 docs pages are built, listed in llms.txt and searchable', () => {
  const list = readFileSync(`${dist}llms.txt`, 'utf8');
  assert.equal(docs.length, 19);
  assert.equal(Object.keys(pages).filter((f) => f.startsWith('docs/')).length, 19);
  for (const id of docs) {
    assert.match(pages[`${id}/index.html`], /<main[^>]*data-pagefind-body/, id);
    assert.ok(list.includes(`https://assieme.dev/${id}/): `), id);
  }
  assert.ok(existsSync(`${dist}pagefind/pagefind.js`));
});
test('every link inside the site, and every heading it names, is there', () => {
  let links = 0;
  for (const [file, page] of Object.entries(pages)) {
    for (const [, href] of page.matchAll(/<a\b[^>]*?\shref="([^"]*)"/g)) {
      const url = new URL(href.replaceAll('&#38;', '&').replaceAll('&amp;', '&'), `https://assieme.dev/${file.replace(/index\.html$/, '')}`);
      if (url.host !== 'assieme.dev') continue;
      links++;
      const to = url.pathname.slice(1), target = to === '' || to.endsWith('/') ? `${to}index.html` : to;
      assert.ok(existsSync(dist + target), `${file}: ${href}`);
      if (url.hash) assert.ok(pages[target].includes(` id="${decodeURIComponent(url.hash.slice(1))}"`), `${file}: ${href}`);
    }
  }
  assert.ok(links > 500, `${links} links`);
});
test('docs: no private paths, no request to another site, no picture without words', () => {
  for (const [file, page] of Object.entries(pages)) {
    assert.doesNotMatch(page, /\/Users\/|href="\.[^"]*\.md[#"]/, file);
    assert.doesNotMatch(page, /<(script|img|video|source|iframe)[^>]+(src|srcset)="https?:/, file);
    assert.doesNotMatch(page, /<link[^>]+rel="(stylesheet|preload|preconnect)"[^>]+href="https?:/, file);
    if (file.startsWith('docs/')) for (const [img] of page.split('sl-markdown-content')[1].matchAll(/<img[^>]*>/g)) assert.match(img, / alt="[^"]{20,}"/, file);
  }
});
test('every page with a header has the Contact us button', () => {
  for (const [file, page] of Object.entries(pages)) if (file !== '404.html') assert.match(page.split('</header>')[0].split('</nav>')[0], /<a class="(key second|contact)" href="\/contact\/"[^>]*>Contact us<\/a>/, file);
});
test('the landing page loads no part of the docs', () => {
  const sheets = [...html.matchAll(/<link[^>]+rel="stylesheet"[^>]+href="\/([^"]+)"/g)].map((m) => readFileSync(dist + m[1], 'utf8'));
  assert.ok(sheets.length);
  assert.doesNotMatch(html + sheets.join(''), /starlight|--sl-/);
});
test('Download is always the newest release’s disk image', () => {
  const keys = [...html.matchAll(/<a\b[^>]*class="key large[^"]*"[^>]*href="([^"]+)"/g)].map((m) => m[1]);
  assert.ok(keys.length >= 3);
  for (const href of keys) assert.equal(href, 'https://github.com/MoatCast/assieme/releases/latest/download/Assieme.dmg');
});
test('every page names the picture for shared links', () => {
  const png = readFileSync(`${dist}share.png`);
  assert.deepEqual([png.readUInt32BE(16), png.readUInt32BE(20)], [1200, 630]);
  for (const [file, page] of Object.entries(pages)) {
    for (const [name, value] of [['og:image', 'https://assieme.dev/share.png'], ['og:image:width', '1200'], ['og:image:height', '630'], ['og:image:alt', 'Coding agents']]) {
      const tags = [...page.matchAll(new RegExp(`<meta property="${name}" content="([^"]*)"`, 'g'))];
      assert.equal(tags.length, 1, `${file}: ${name}`);
      assert.ok(tags[0][1].startsWith(value), `${file}: ${name}`);
    }
    assert.equal(page.match(/<meta name="twitter:card" content="summary_large_image"/g)?.length, 1, file);
  }
});
test('the licences of the packages and fonts in the page and the demo are published', () => {
  const licences = readFileSync(`${dist}licences.txt`, 'utf8');
  for (const name of ['react', 'react-dom', 'scheduler', '@xterm/xterm', 'react-diff-view']) {
    const { version } = JSON.parse(readFileSync(new URL(`../../app/node_modules/${name}/package.json`, import.meta.url), 'utf8'));
    assert.ok(licences.includes(`\n${name} ${version}\n`), `${name} ${version}`);
  }
  for (const font of ['Instrument Sans', 'IBM Plex Mono']) assert.ok(licences.includes(`\n${font} (font)\n`), font);
});
test('AI agents: each page has a Markdown version, and the start page states the app’s facts', () => {
  for (const id of ['', ...docs]) {
    const folder = id ? `${id}/` : '', md = readFileSync(`${dist}${folder}index.md`, 'utf8');
    assert.match(md, /^# .+\n\n> .+\n/, id);
    assert.doesNotMatch(md, /\]\(\.|\.gif|undefined/, id);
    assert.ok(pages[`${folder}index.html`].includes(`type="text/markdown" href="/${folder}index.md"`), id);
  }
  assert.equal(readFileSync(`${dist}index.md`, 'utf8'), readFileSync(`${dist}llms.txt`, 'utf8'));
  const app = JSON.parse(/<script type="application\/ld\+json">(.*?)<\/script>/s.exec(html)[1]);
  assert.ok(app.downloadUrl.endsWith('/latest/download/Assieme.dmg'));
  assert.ok(html.includes('"@type":"WebSite","name":"Assieme"'));
});
test('the IndexNow key has its file', () => {
  const key = /const key = '(\w+)'/.exec(readFileSync(new URL('../scripts/indexnow.mjs', import.meta.url), 'utf8'))[1];
  assert.equal(readFileSync(`${dist}${key}.txt`, 'utf8'), key);
});
test('AI agents: the install instructions are the repository’s, and their skill matches its digest', () => {
  const install = readFileSync(new URL('../../install.md', import.meta.url), 'utf8');
  assert.equal(readFileSync(`${dist}install.md`, 'utf8'), install);
  const llms = readFileSync(`${dist}llms.txt`, 'utf8');
  assert.ok(llms.includes('https://assieme.dev/install.md'));
  for (const command of ['plugin install assieme --marketplace MoatCast/assieme', 'codex plugin marketplace add MoatCast/assieme', 'codex plugin add assieme@assieme'])
    for (const text of [install, llms]) assert.ok(text.includes(command), command);
  const folder = `${dist}.well-known/agent-skills/`;
  const [entry] = JSON.parse(readFileSync(`${folder}index.json`, 'utf8')).skills;
  const skill = readFileSync(folder + entry.url, 'utf8');
  assert.equal(entry.digest, `sha256:${createHash('sha256').update(skill).digest('hex')}`);
  assert.ok(skill.startsWith(`---\nname: ${entry.name}\ndescription: ${entry.description}\n---\n`) && skill.endsWith(install));
});
