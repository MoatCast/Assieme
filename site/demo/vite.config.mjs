// The live demo: the app's own interface from ../../app/src, with story.ts in place of the Mac. Built with the app's
// packages (run `npm ci` in app/ first) into public/demo, from where Astro serves it.
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
const here = (path) => fileURLToPath(new URL(path, import.meta.url));
const { default: react } = await import(createRequire(here('../../app/package.json')).resolve('@vitejs/plugin-react'));

export default {
  root: here('.'),
  base: './',
  publicDir: here('../../app/public'),
  plugins: [react()],
  resolve: { alias: { '@app': here('../../app/src'), '@app-package': here('../../app/package.json'), '@mocks': here('../../app/node_modules/@tauri-apps/api/mocks.js') } },
  build: { outDir: here('../public/demo'), emptyOutDir: true, chunkSizeWarningLimit: 3000 },
};
