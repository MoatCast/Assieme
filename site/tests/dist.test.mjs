// Checks of the built page: npm test builds first.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { existsSync, readFileSync, readdirSync } from 'node:fs';

const dist = new URL('../dist/', import.meta.url).pathname;
const html = readFileSync(`${dist}index.html`, 'utf8');
const css = readdirSync(`${dist}_astro`).filter((f) => f.endsWith('.css')).map((f) => readFileSync(`${dist}_astro/${f}`, 'utf8')).join('\n');
const text = html.replace(/<(script|style)[\s\S]*?<\/\1>/g, '').replace(/<[^>]+>/g, ' ').replace(/\s+/g, ' ');

test('sections in the order of the drawing', () => {
  assert.deepEqual([...html.matchAll(/<h2[^>]*>(.*?)<\/h2>/gs)].map((m) => m[1].replace(/<[^>]+>/g, '').trim()), [
    'Try Assieme in your browser', 'See how Assieme helps a team', 'From one task to merged work', 'Assieme watches the team while it works',
    'Check the work before you merge', 'Also built in', 'Built in Rust', 'Common questions', 'Start with two agents', 'The demo is finished']);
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
test('every file the page names is there, under the base address', () => {
  const files = new Set([...(html + css).matchAll(/\/assieme\/([\w./@-]+\.\w+)/g)].map((m) => m[1]));
  assert.ok(files.size > 40);
  files.delete('llms.txt'); // comes with the docs
  for (const f of files) assert.ok(existsSync(dist + f), f);
});
test('every picture says what it shows or is marked as decoration', () => {
  for (const [img] of html.matchAll(/<img[^>]*>/g)) assert.match(img, / alt(=|\s|>)/, img);
});
test('figures: no memory figure until one is confirmed', () => {
  assert.match(text, /40 MB/);
  assert.doesNotMatch(text, /\d+ MB of memory/);
});
test('the demo waits for its click', () => {
  assert.doesNotMatch(html, /<iframe/);
  assert.match(html, /data-address="\/assieme\/demo\/index\.html\?team=bookshop&(amp;|#38;)?demo"/);
  assert.ok(existsSync(`${dist}demo/index.html`));
});
