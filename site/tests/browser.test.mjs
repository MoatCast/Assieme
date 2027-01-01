// The built page in the Chrome on this computer: what the scripts do. CHROME names another Chromium.
import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { existsSync, mkdtempSync, readFileSync, rmSync, statSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { extname } from 'node:path';
import worker from '../worker.mjs';

const program = process.env.CHROME ?? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome';
const skip = !existsSync(program) && 'Chrome is not installed';
const dist = new URL('../dist', import.meta.url).pathname;
const TYPES = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.webp': 'image/webp', '.png': 'image/png', '.gif': 'image/gif', '.mp4': 'video/mp4', '.woff2': 'font/woff2' };
const profile = mkdtempSync(`${tmpdir()}/assieme-site-`);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let server, chrome, root, address, mail = [], points = [], down = false, country = 'PT'; // points: the counts of visits; down: emails fail

before(async () => {
  if (skip) return;
  server = createServer(async (q, a) => {
    if (q.method === 'POST') {
      const answer = await worker.fetch(new Request(new URL(q.url, root), { method: 'POST', headers: q.headers, body: Buffer.concat(await q.toArray()) }),
        { MESSAGES: { limit: async () => ({ success: true }) }, VISIT_LIMIT: { limit: async () => ({ success: true }) }, VISITS: { writeDataPoint: (p) => points.push(p) }, EMAIL: { send: async (m) => { if (down) throw Error('down'); mail.push(m); } } });
      return a.writeHead(answer.status, Object.fromEntries(answer.headers)).end();
    }
    if (q.url === '/cdn-cgi/trace') return country ? a.end(`ip=::1\nloc=${country}\ntls=off\n`) : a.writeHead(404).end(); // Cloudflare's own address
    let file = dist + new URL(q.url, 'http://x').pathname;
    if (file.endsWith('/')) file += 'index.html';
    if (!existsSync(file) || !statSync(file).isFile()) return a.writeHead(404).end();
    a.writeHead(200, { 'content-type': TYPES[extname(file)] ?? 'application/octet-stream' }).end(readFileSync(file));
  }).listen(0, '127.0.0.1');
  await once(server, 'listening');
  root = `http://127.0.0.1:${server.address().port}/`;
  chrome = spawn(program, ['--headless=new', '--remote-debugging-port=0', `--user-data-dir=${profile}`, '--no-first-run', '--mute-audio', '--host-resolver-rules=MAP *.cloudflareinsights.com ~NOTFOUND', 'about:blank'], { stdio: ['ignore', 'ignore', 'pipe'] });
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
async function open({ width = 1280, height = 800, calm = false, touch = false, first = '', path = '', scripts = true } = {}) {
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
  if (!scripts) await send('Emulation.setScriptExecutionDisabled', { value: true });
  await send('Page.navigate', { url: root + path });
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

const seen = (selector) => `(document.querySelector('${selector}').offsetParent !== null)`;
test('the contact page checks a message, keeps it when sending fails, and sends it', { skip }, async () => {
  const page = await open({ path: 'contact/' });
  const click = `document.querySelector('#write button').click()`;
  await page.js(click);
  assert.equal(await page.js(`document.activeElement.id + ' ' + ${seen('#message-error')}`), 'message true');
  await page.js(`document.querySelector('[value=Idea]').click(); message.value = 'More songs'; email.value = 'ana'; ${click}`);
  assert.equal(await page.js(`document.activeElement.id + ' ' + ${seen('#email-error')} + ' ' + ${seen('#message-error')} + ' ' + message.placeholder.slice(0, 27)`), 'email true false What would you like Assieme');
  const said = console.error; console.error = () => {}; down = true;
  await page.js(`email.value = 'ana@example.com'; ${click}`);
  await page.until(seen('#failed'));
  console.error = said; down = false;
  assert.equal(await page.js(`message.value + ' ' + ${seen('.note')}`), 'More songs false');
  await page.js(click);
  await page.until(`${seen('#sent')} && document.activeElement.id === 'sent' && !${seen('#write')}`);
  assert.deepEqual(mail.map((m) => [m.subject, m.replyTo]), [['Idea from the contact page', 'ana@example.com']]);
  await page.js(`document.querySelector('#sent a').click()`);
  await page.until(`${seen('#write')} && message.value === '' && !${seen('#failed')}`);
  await page.close();
});
test('the contact form works without JavaScript', { skip }, async () => {
  mail = [];
  const page = await open({ path: 'contact/', scripts: false });
  await page.js(`message.value = 'Plain'; document.querySelector('#write button').click()`);
  await page.until(`location.hash === '#sent' && ${seen('#sent')} && !${seen('#write')}`);
  assert.equal(mail[0].subject, 'Problem from the contact page');
  await page.close();
});

test('visitors from Europe are counted only after Allow, others unless they decline', { skip }, async () => {
  const counted = `!!document.querySelector('script[data-cf-beacon]')`, asked = `!document.querySelector('#analytics').hidden`;
  const state = async (path, until) => {
    const page = await open({ path });
    await page.until(until);
    return page;
  };
  const press = (value) => `document.querySelector('#analytics [value=${value}]').click()`;
  for (country of ['PT', 'GB', '']) { // without an answer about the country, ask
    const page = await state('', asked);
    assert.equal(await page.js(counted), false, country);
    await page.close();
  }
  country = 'PT';
  let page = await state('docs/', asked);
  assert.equal(await page.js(`[...document.querySelectorAll('#analytics button')].every((b) => { const r = b.getBoundingClientRect(); return [r.left + 4, r.right - 4].every((x) => document.elementFromPoint(x, r.y + r.height / 2) === b); })`), true, 'the side menu covers no answer');
  await page.js(press('no'));
  assert.equal(await page.js(`${counted} + ' ' + ${asked}`), 'false false');
  await page.close();
  page = await open();
  await sleep(500);
  assert.equal(await page.js(`${counted} + ' ' + ${asked}`), 'false false', 'the answer is kept');
  await page.close();

  page = await open({ path: 'docs/privacy-policy/' });
  await page.js(`document.querySelector('a[href="#analytics"]').click()`);
  await page.until(`${asked} && document.activeElement.value === 'yes'`);
  await page.js(press('yes'));
  assert.equal(await page.js(`${counted} + ' ' + ${asked} + ' ' + location.hash`), 'true false ');
  await page.js(`localStorage.clear()`);
  await page.close();

  country = 'US';
  page = await state('', counted);
  assert.equal(await page.js(asked), false);
  await page.js(`localStorage.setItem('analytics', 'no')`);
  await page.close();
  page = await open();
  await sleep(500);
  assert.equal(await page.js(counted), false, 'declined outside Europe');
  await page.js(`localStorage.clear()`);
  await page.close();
  country = 'PT';
});

test('how a page is read is counted: time, depth, parts and clicks, and only when it may be', { skip }, async () => {
  const hide = (to) => `Object.defineProperty(document, 'visibilityState', { value: '${to}', configurable: true }); document.dispatchEvent(new Event('visibilitychange'))`;
  const PARTS = ['opening', 'try', 'see', 'demo', 'task', 'watch', 'check', 'also', 'rust', 'questions', 'ending'];
  const row = () => { const { blobs: [path, device, left, view], doubles: [seconds, depth, ...rest] } = points.at(-1); return { path, device, left, view, seconds, depth, parts: Object.fromEntries(PARTS.map((p, i) => [p, rest[i]]).filter(([, s]) => s >= 0)), clicks: rest.slice(11) }; };
  const arrived = async (n) => { for (let i = 0; i < 50 && points.length < n; i++) await sleep(50); };
  points = [];
  let page = await open(); // in Portugal, without an answer
  await page.until(`!document.querySelector('#analytics').hidden`);
  await page.js(hide('hidden'));
  await sleep(300);
  assert.deepEqual(points, []);
  await page.close();

  country = 'US';
  for (const [width, parts] of [[1280, ['opening', 'try', 'task', 'watch', 'check', 'also', 'rust', 'questions', 'ending']], [390, ['opening', 'see', 'task', 'watch', 'check', 'also', 'rust', 'questions', 'ending']]]) {
    points = [];
    page = await open({ width, calm: true });
    await page.until(`document.querySelector('script[data-cf-beacon]')`);
    await sleep(2300);
    await page.js(`document.querySelector('[data-copy]').click(); ${hide('hidden')}`);
    await arrived(1);
    const first = row();
    assert.deepEqual([first.path, first.device, first.left, first.clicks], ['/', width < 768 ? 'phone' : 'computer', 'opening', [0, 1, 0, 0, 0]]);
    assert.ok(first.seconds >= 1 && first.seconds <= 4 && first.depth < 40, JSON.stringify(first));
    assert.equal(first.parts.opening, first.seconds);
    assert.ok(!('ending' in first.parts));
    await page.js(`${hide('visible')}; scrollTo({ top: 1e6, behavior: 'instant' })`);
    await sleep(300);
    points = [];
    await page.js(hide('hidden'));
    await arrived(1);
    const last = row();
    assert.deepEqual([last.left, last.depth, last.view], ['ending', 100, first.view]);
    assert.deepEqual(Object.keys(last.parts), parts);
    await page.js(`navigator.sendBeacon = () => true`); // closing sends the count again, into the next page's
    await page.close();
  }

  points = [];
  page = await open({ path: 'docs/install/' });
  await page.until(`document.querySelector('script[data-cf-beacon]')`);
  await page.js(hide('hidden'));
  await arrived(1);
  assert.deepEqual([points.length, row().path, row().left, row().parts], [1, '/docs/install/', '', {}]);
  await page.close();
  country = 'PT';
});
