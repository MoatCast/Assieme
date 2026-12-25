// The built page in the Chrome on this computer: what the scripts do. CHROME names another Chromium.
import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { existsSync, mkdtempSync, readFileSync, rmSync, statSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { extname } from 'node:path';

const program = process.env.CHROME ?? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome';
const skip = !existsSync(program) && 'Chrome is not installed';
const dist = new URL('../dist', import.meta.url).pathname;
const TYPES = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.webp': 'image/webp', '.png': 'image/png', '.gif': 'image/gif', '.mp4': 'video/mp4', '.woff2': 'font/woff2' };
const profile = mkdtempSync(`${tmpdir()}/assieme-site-`);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let server, chrome, root, address;

before(async () => {
  if (skip) return;
  server = createServer((q, a) => {
    let file = dist + new URL(q.url, 'http://x').pathname.replace(/^\/assieme/, '');
    if (file.endsWith('/')) file += 'index.html';
    if (!existsSync(file) || !statSync(file).isFile()) return a.writeHead(404).end();
    a.writeHead(200, { 'content-type': TYPES[extname(file)] ?? 'application/octet-stream' }).end(readFileSync(file));
  }).listen(0, '127.0.0.1');
  await once(server, 'listening');
  root = `http://127.0.0.1:${server.address().port}/assieme/`;
  chrome = spawn(program, ['--headless=new', '--remote-debugging-port=0', `--user-data-dir=${profile}`, '--no-first-run', '--mute-audio', 'about:blank'], { stdio: ['ignore', 'ignore', 'pipe'] });
  let said = '';
  for await (const part of chrome.stderr) if ((address = (said += part).match(/ws:\/\/([^/\s]+)\/\S+/)?.[1])) break;
});
after(async () => {
  if (skip) return;
  server.close(); server.closeAllConnections();
  chrome.kill();
  await once(chrome, 'exit');
  rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
});

/** A new tab: js runs in the page, until waits for an expression to be true. */
async function open({ width = 1280, height = 800, calm = false, touch = false, first = '' } = {}) {
  const tab = await (await fetch(`http://${address}/json/new?about:blank`, { method: 'PUT' })).json();
  const socket = new WebSocket(tab.webSocketDebuggerUrl), waiting = new Map();
  await new Promise((r) => (socket.onopen = r));
  socket.onmessage = ({ data }) => { const d = JSON.parse(data); waiting.get(d.id)?.(d); };
  let id = 0;
  const send = (method, params = {}) => new Promise((r) => { waiting.set(++id, r); socket.send(JSON.stringify({ id, method, params })); });
  const js = async (expression) => {
    const { result } = await send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
    if (result.exceptionDetails) throw Error(result.exceptionDetails.exception.description);
    return result.result.value;
  };
  const until = async (expression) => {
    for (let i = 0; i < 150; i++, await sleep(100)) if (await js(`(() => { try { return !!(${expression}); } catch { return false; } })()`)) return;
    assert.fail(`never true: ${expression}`);
  };
  const press = async (key, code, text) => { for (const type of ['keyDown', 'keyUp']) await send('Input.dispatchKeyEvent', { type, key, code: key, windowsVirtualKeyCode: code, text: type === 'keyDown' ? text : undefined }); };
  await send('Page.enable');
  await send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: calm ? 'reduce' : 'no-preference' }] });
  await send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: touch });
  if (touch) await send('Emulation.setTouchEmulationEnabled', { enabled: true });
  if (first) await send('Page.addScriptToEvaluateOnNewDocument', { source: first });
  await send('Page.navigate', { url: root });
  await until(`document.readyState === 'complete' && location.href.startsWith('${root}')`);
  return { js, until, press, close: () => send('Page.close') };
}

const APP = `document.querySelector('.demo iframe').contentDocument`;
const label = (title) => `!${APP}.querySelector('.guide').hidden && ${APP}.querySelector('.guide-label b').textContent === '${title}'`;
const start = `document.querySelector('[data-demo] button').click()`;

test('the demo shows the app when it is drawn, reads the question out and explains the wait', { skip }, async () => {
  const page = await open();
  await page.js(start);
  assert.equal(await page.js(`getComputedStyle(document.querySelector('.demo iframe')).visibility + ' ' + document.querySelector('.demo .wait').hidden`), 'hidden false');
  await page.until(label('Click one of these answers'));
  await page.until(`document.querySelector('.demo .wait').hidden && getComputedStyle(document.querySelector('.demo iframe')).visibility === 'visible'`);
  assert.match(await page.js(`${APP}.querySelector('.guide-label p').textContent`), /^builder-2 asks: Should a discount code work in capitals and small letters alike\?/);
  await page.press('Enter', 13, '\r');
  await page.until(label('Your answer is on its way'));
  assert.equal(await page.js(`${APP}.querySelector('.guide-label p').textContent`), 'builder-2 reads it in 5 seconds.');
  assert.equal(await page.js(`[...${APP}.querySelectorAll('.guide-ring, .guide-label button')].every((e) => e.hidden)`), true);
  assert.equal(await page.js(`getComputedStyle(${APP}.querySelector('.xterm-screen')).visibility`), 'hidden');
  await page.until(label('Click builder-1'));
  await page.press('Enter', 13, '\r');
  await page.until(label('Assieme stepped in on its own'));
  assert.equal(await page.js(`getComputedStyle(${APP}.querySelector('.xterm-screen')).visibility`), 'visible');
  await page.press('Enter', 13, '\r');
  await page.until(label('Both builders are finishing their work'));
  assert.equal(await page.js(`${APP}.querySelector('.guide-label p').textContent`), 'The next step opens when they are done.');
  await page.until(label('Click Review changes'));
  await page.close();
});
test('Escape closes the demo from inside the app', { skip }, async () => {
  const page = await open();
  await page.js(start);
  await page.until(label('Click one of these answers'));
  assert.equal(await page.js(`document.activeElement.tagName`), 'IFRAME');
  await page.press('Escape', 27);
  await page.until(`!document.querySelector('.demo').open && !document.querySelector('.demo iframe')`);
  assert.equal(await page.js(`document.activeElement.closest('[data-demo]') !== null`), true);
  await page.close();
});
test('a demo that does not load says so, where it can be read', { skip }, async () => {
  for (const address of ['none.html', 'http://127.0.0.1:1/']) { // a missing page, and the browser's own error page
    const page = await open({ first: 'if (top === self) { const now = Date.now; let more = 0; Date.now = () => now() + more; window.later = () => { more = 21000; }; }' });
    await page.js(`document.querySelector('.demo').dataset.address = '${address}'; ${start}`);
    await sleep(600);
    assert.equal(await page.js(`document.querySelector('.demo .wait').innerText`), 'Loading the demo');
    await page.js('later()');
    await page.until(`document.querySelector('.demo .wait').innerText.startsWith('The demo did not load.')`);
    assert.equal(await page.js(`(() => { const w = document.querySelector('.demo .wait'), r = w.getBoundingClientRect(); return document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2) === w; })()`), true, address);
    await page.close();
  }
});
test('a clip shows its first picture before it plays by itself, else the still that says more', { skip }, async () => {
  const posters = `['stuck', 'review', 'team'].map((c) => document.querySelector('[data-clip=' + c + ']').poster.split('/').pop().split('.')[0]).join()`;
  for (const [calm, want] of [[false, 'stuck-start,review-start,team-start'], [true, 'stuck,review,team']]) {
    const page = await open({ calm });
    await page.js(`document.querySelector('.wide-try').scrollIntoView()`);
    await page.until(`document.querySelector('[data-clip=stuck]').poster`);
    assert.equal(await page.js(posters), want);
    assert.equal(await page.js(`document.querySelector('[data-clip=phone-stuck]').poster`), '', 'no phone poster on a computer');
    await page.close();
  }
});
test('Send to your Mac is for phones: a small window with a mouse keeps Download', { skip }, async () => {
  const keys = `[...document.querySelectorAll('.hero .key.large, .ending .key.large')].filter((e) => e.offsetParent).map((e) => e.innerText.trim()).join()`;
  for (const [touch, want] of [[false, 'Download for Mac,Download for Mac'], [true, 'Send to your Mac,Send to your Mac']]) {
    const page = await open({ width: 720, touch });
    assert.equal(await page.js(keys), want);
    await page.close();
  }
});
