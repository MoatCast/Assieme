import { defineConfig } from 'astro/config';

// The one place that knows the address. With a domain: site 'https://the.domain', base '/'.
const site = 'https://moatcast.github.io';
const base = '/assieme';

export default defineConfig({
  site,
  base,
  trailingSlash: 'always',
  devToolbar: { enabled: false },
  // The colours and fonts come from the app, one folder up. Pictures stay files, so they load only when shown.
  vite: { server: { fs: { allow: ['..'] } }, build: { assetsInlineLimit: 0 } },
});
