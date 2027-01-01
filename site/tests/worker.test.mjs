// What runs on Cloudflare: the clips, whole or in the parts Safari asks for, and the messages from the contact page.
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

/** Posts a message as the contact page does. Gives the answer and what was emailed. */
async function post(fields, { headers = {}, ...bindings } = {}) {
  const mail = [];
  const answer = await worker.fetch(new Request('https://assieme.dev/contact/send', {
    method: 'POST', body: new URLSearchParams({ topic: 'Idea', message: 'Hello', email: '', extra: '', ...fields }), headers: { origin: 'https://assieme.dev', ...headers },
  }), { MESSAGES: { limit: async () => ({ success: true }) }, EMAIL: { send: async (m) => mail.push(m) }, ...bindings });
  return { status: answer.status, to: answer.headers.get('location'), mail };
}
test('a message is emailed, and a reply goes to its writer', async () => {
  const { status, mail } = await post({ message: ' One\r\ntwo ', email: 'ana@example.com' });
  assert.equal(status, 200);
  assert.deepEqual(mail, [{
    from: { email: 'website@assieme.dev', name: 'Assieme website' }, to: 'assieme.dev@outlook.com', subject: 'Idea from the contact page',
    text: 'One\ntwo\n\n--\nReply to ana@example.com\n', replyTo: 'ana@example.com',
  }]);
  assert.ok(!('replyTo' in (await post({})).mail[0]));
});
test('a message that is not right is refused and not emailed', async () => {
  for (const [fields, options, want] of [
    [{ message: ' \n ' }, {}, 400], [{ message: 'x'.repeat(20_001) }, {}, 400], [{ topic: 'Prize' }, {}, 400], [{ extra: 'x' }, {}, 400],
    [{ email: 'ana' }, {}, 400], [{ email: 'ana@example.com\nBcc: all@example.com' }, {}, 400], [{ email: 'a@example.com,b@example.com' }, {}, 400],
    [{}, { headers: { origin: 'https://example.com' } }, 403],
    [{}, { MESSAGES: { limit: async () => ({ success: false }) } }, 429],
  ]) {
    const { status, mail } = await post(fields, options);
    assert.deepEqual([status, mail.length], [want, 0], JSON.stringify([fields, options]).slice(0, 90));
  }
  assert.equal((await post({ message: 'a\r\n'.repeat(9_999) + 'ab' })).status, 200, 'a line break counts once');
});
test('a browser without JavaScript returns to the page, also when the email fails', async () => {
  const headers = { accept: 'text/html,*/*' };
  assert.deepEqual((({ status, to }) => [status, to])(await post({}, { headers })), [303, '/contact/#sent']);
  const said = console.error; console.error = () => {};
  const failed = await post({}, { headers, EMAIL: { send: async () => { throw Error('down'); } } });
  console.error = said;
  assert.deepEqual([failed.status, failed.to], [303, '/contact/#failed']);
});

test('a count of a visit is stored, and one that is not right is refused', async () => {
  const good = { view: '0b5f92d7-05a4-41c0-b58c-d70f1a1173a6', path: '/', phone: false, seconds: 42, depth: 60, left: 'task', parts: { opening: 30, task: 12 }, clicks: ['download'] };
  const count = async (body, { origin = 'https://assieme.dev', success = true } = {}) => {
    const points = [];
    const { status } = await worker.fetch(new Request('https://assieme.dev/visit', { method: 'POST', body: typeof body === 'string' ? body : JSON.stringify(body), headers: { origin } }),
      { VISIT_LIMIT: { limit: async () => ({ success }) }, VISITS: { writeDataPoint: (p) => points.push(p) } });
    return [status, points];
  };
  const indexes = [good.view];
  assert.deepEqual(await count(good), [204, [
    { indexes, blobs: ['/', 'page', 'task', 'computer'], doubles: [42, 60] },
    { indexes, blobs: ['/', 'part', 'opening', 'computer'], doubles: [30] },
    { indexes, blobs: ['/', 'part', 'task', 'computer'], doubles: [12] },
    { indexes, blobs: ['/', 'click', 'download', 'computer'], doubles: [] },
  ]]);
  for (const wrong of ['', 'null', '{', { ...good, view: 'me' }, { ...good, path: 'https://example.com' }, { ...good, seconds: -1 }, { ...good, seconds: '9' }, { ...good, depth: 101 }, { ...good, left: 'A b' },
    { ...good, parts: { 'A b': 1 } }, { ...good, parts: { task: null } }, { ...good, clicks: 'download' }, { ...good, clicks: [1] }, { ...good, more: 'x'.repeat(2_000) }]) {
    assert.deepEqual(await count(wrong), [400, []], JSON.stringify(wrong).slice(0, 90));
  }
  assert.deepEqual(await count(good, { origin: 'https://example.com' }), [403, []]);
  assert.deepEqual(await count(good, { success: false }), [429, []]);
});
