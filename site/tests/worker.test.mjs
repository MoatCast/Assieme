// The clips on Cloudflare: whole, or in the parts Safari asks for.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import worker from '../worker.mjs';

const env = { ASSETS: { fetch: async (q) => (q.url.endsWith('/clip.mp4') ? new Response('0123456789', { headers: { 'content-type': 'video/mp4', 'content-length': '10' } }) : new Response('no', { status: 404 })) } };
const ask = (range, name = 'clip.mp4') => worker.fetch(new Request(`https://assieme.dev/_astro/${name}`, { headers: range ? { range } : {} }), env);

test('a clip is sent whole, or in the part asked for', async () => {
  for (const [range, status, body, said] of [
    [null, 200, '0123456789', null],
    ['bytes=0-1', 206, '01', 'bytes 0-1/10'],
    ['bytes=4-', 206, '456789', 'bytes 4-9/10'],
    ['bytes=8-99', 206, '89', 'bytes 8-9/10'],
    ['bytes=10-', 416, '', 'bytes */10'],
    ['bytes=-3', 200, '0123456789', null], // not used by Safari: the whole file is a valid answer
  ]) {
    const a = await ask(range);
    assert.deepEqual([a.status, await a.text(), a.headers.get('content-range')], [status, body, said], String(range));
    assert.equal(a.headers.get('content-type'), 'video/mp4');
    assert.equal(a.headers.get('accept-ranges'), 'bytes');
  }
});
test('a clip that is not there stays a 404', async () => assert.equal((await ask('bytes=0-1', 'none.mp4')).status, 404));
