// Tells Bing and the other IndexNow search engines which pages changed. Runs after each deploy. The key is public by design.
import { readFileSync } from 'node:fs';

const key = 'b35bc944a8c98a779c79487a83c6f8ed'; // also the name and content of its file in public/
const map = readFileSync(new URL('../dist/sitemap-0.xml', import.meta.url), 'utf8');
const urlList = [...map.matchAll(/<loc>(.*?)<\/loc>/g)].map((m) => m[1]);
const { status } = await fetch('https://api.indexnow.org/indexnow', {
  method: 'POST',
  headers: { 'content-type': 'application/json; charset=utf-8' },
  body: JSON.stringify({ host: new URL(urlList[0]).host, key, urlList }),
});
console.log(`IndexNow: ${urlList.length} pages sent, answer ${status}`);
if (status >= 300) process.exitCode = 1;
