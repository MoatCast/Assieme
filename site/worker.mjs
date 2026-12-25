// Runs only for the clips. Cloudflare sends a file whole, and Safari may ask for a video in parts.
export default {
  async fetch(request, env) {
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
