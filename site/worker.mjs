// Runs for messages from the contact page, for the counts of visits and for the clips; wrangler.jsonc names their addresses.
const TOPICS = ['Problem', 'Idea', 'Question', 'Other']; // as in src/pages/contact.astro
const PARTS = ['opening', 'try', 'see', 'demo', 'task', 'watch', 'check', 'also', 'rust', 'questions', 'ending']; // of the start page. A change moves the columns: give wrangler.jsonc a new dataset name and change visits.sql
const CLICKS = ['download', 'homebrew', 'send', 'demo', 'clip']; // as in src/scripts/visit.ts
const ADDRESS = /^[^\s@<>"(),:;[\]\\]+@[^\s@<>"(),:;[\]\\]+\.[^\s@<>"(),:;[\]\\]+$/;

/** Emails a message from the contact page. Answers with the HTTP status. */
async function send(request, env) {
  if (request.headers.get('origin') !== new URL(request.url).origin) return 403; // only from this site's own page
  if (Number(request.headers.get('content-length')) > 300_000) return 413;
  const form = await request.formData().catch(() => new FormData());
  const field = (name) => String(form.get(name) ?? '').replaceAll('\r\n', '\n').trim();
  const [topic, message, email] = ['topic', 'message', 'email'].map(field);
  if (field('extra')) return 400; // hidden on the page, so only a program fills it in
  if (!TOPICS.includes(topic) || !message || message.length > 20_000 || email.length > 254 || (email && !ADDRESS.test(email))) return 400;
  // shortcut: one limit per visitor and Cloudflare location, add Turnstile if spam still arrives
  if (!(await env.MESSAGES.limit({ key: request.headers.get('cf-connecting-ip') ?? '' })).success) return 429;
  try {
    await env.EMAIL.send({
      from: { email: 'website@assieme.dev', name: 'Assieme website' },
      to: 'assieme.dev@outlook.com',
      subject: `${topic} from the contact page`,
      text: `${message}\n\n--\n${email ? `Reply to ${email}` : 'No address for a reply'}\n`,
      ...(email && { replyTo: email }),
    });
    return 200;
  } catch (error) {
    console.error('A message was not sent:', error.code ?? error.message); // never the message itself
    return 502;
  }
}

/** Stores how a page was read, as src/scripts/visit.ts sends it. Answers with the HTTP status. */
async function visit(request, env) {
  if (request.headers.get('origin') !== new URL(request.url).origin) return 403;
  if (!(await env.VISIT_LIMIT.limit({ key: request.headers.get('cf-connecting-ip') ?? '' })).success) return 429;
  const text = await request.text();
  let v;
  try { v = text.length < 2_000 && JSON.parse(text); } catch { /* refused below */ }
  const number = (x, most) => Number.isInteger(x) && x >= 0 && x <= most;
  if (!v || !/^[0-9a-f-]{36}$/.test(v.view) || !/^\/[\w./-]{0,120}$/.test(v.path) || !number(v.seconds, 86_400) || !number(v.depth, 100) || !['', ...PARTS].includes(v.left)) return 400;
  const parts = Object.entries(v.parts ?? {});
  if (!parts.every(([part, seconds]) => PARTS.includes(part) && number(seconds, 86_400))) return 400;
  if (!Array.isArray(v.clicks) || !v.clicks.every((click) => CLICKS.includes(click))) return 400;
  // One row with a key of its own: of several rows with the same key, Cloudflare keeps only some. The columns: visits.sql
  env.VISITS.writeDataPoint({
    indexes: [crypto.randomUUID()],
    blobs: [v.path, v.phone ? 'phone' : 'computer', v.left, v.view],
    doubles: [v.seconds, v.depth, ...PARTS.map((part) => v.parts?.[part] ?? -1), ...CLICKS.map((click) => Number(v.clicks.includes(click)))],
  });
  return 204;
}

export default {
  async fetch(request, env) {
    if (request.method === 'POST' && new URL(request.url).pathname === '/visit') return new Response(null, { status: await visit(request, env) });
    if (request.method === 'POST' && new URL(request.url).pathname === '/contact/send') {
      const status = await send(request, env);
      if (!request.headers.get('accept')?.includes('text/html')) return new Response(null, { status });
      return new Response(null, { status: 303, headers: { location: `/contact/#${status === 200 ? 'sent' : 'failed'}` } }); // a browser without JavaScript
    }
    // Cloudflare sends a file whole, and Safari may ask for a video in parts.
    const whole = await env.ASSETS.fetch(new Request(request.url, { method: request.method }));
    const headers = new Headers(whole.headers);
    headers.set('accept-ranges', 'bytes');
    const part = /^bytes=(\d+)-(\d*)$/.exec(request.headers.get('range') ?? '');
    if (!part || request.method !== 'GET' || whole.status !== 200) return new Response(whole.body, { status: whole.status, headers });
    const file = await whole.arrayBuffer();
    const from = Number(part[1]);
    const to = Math.min(part[2] ? Number(part[2]) : Infinity, file.byteLength - 1);
    headers.delete('content-length');
    if (from > to) {
      headers.set('content-range', `bytes */${file.byteLength}`);
      return new Response(null, { status: 416, headers });
    }
    headers.set('content-range', `bytes ${from}-${to}/${file.byteLength}`);
    return new Response(file.slice(from, to + 1), { status: 206, headers });
  },
};
