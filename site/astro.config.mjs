import { satteri } from '@astrojs/markdown-satteri';
import starlight from '@astrojs/starlight';
import { defineConfig } from 'astro/config';
import { docsAddress, sidebar } from './src/data/docs.mjs';
import { share } from './src/data/share.mjs';

const site = 'https://assieme.dev'; // the one place that knows the address

// The docs link to each other's files and show GIFs. The links become addresses, and each GIF its still, which
// components/docs/Content.astro sets in motion. A GIF that changes needs a new still in assets/stills.
const pages = {
  name: 'docs-pages',
  link(node, ctx) {
    const url = docsAddress(node.url);
    if (url !== node.url) ctx.setProperty(node, 'url', url);
  },
  image(node, ctx) {
    const url = node.url.replace(/^.*\/([\w-]+)\.gif$/, '../../../assets/stills/$1-still.webp');
    if (url !== node.url) ctx.setProperty(node, 'url', url);
  },
};

export default defineConfig({
  site,
  trailingSlash: 'always',
  prefetch: false,
  devToolbar: { enabled: false },
  markdown: { processor: satteri({ mdastPlugins: [pages] }) },
  integrations: [
    starlight({
      title: 'Assieme',
      description: 'How to use Assieme, a Mac app that runs a team of coding agents.',
      logo: { src: './src/assets/sprites/name.png', replacesTitle: true },
      favicon: '/favicon.png',
      social: [{ icon: 'github', label: 'GitHub', href: 'https://github.com/MoatCast/assieme' }],
      sidebar,
      routeMiddleware: './src/markdown-link.ts',
      customCss: ['../app/src/tokens.css', './src/styles/docs.css'],
      disable404Route: true, // src/pages/404.astro
      head: [{ tag: 'meta', attrs: { name: 'theme-color', content: '#17130F' } },
        ...Object.entries(share(`${site}/`)).map(([property, content]) => ({ tag: 'meta', attrs: { property, content } }))],
      expressiveCode: { themes: ['starlight-dark'], useStarlightUiThemeColors: true, defaultProps: { frame: 'none' } },
      components: {
        MarkdownContent: './src/components/docs/Content.astro',
        SocialIcons: './src/components/docs/SocialIcons.astro', // with the Contact us button
        ThemeProvider: './src/components/docs/None.astro', // dark only, so there is no theme to choose
        ThemeSelect: './src/components/docs/None.astro',
      },
    }),
  ],
  // The colours and fonts come from the app, one folder up. Pictures stay files, so they load only when shown.
  vite: { server: { fs: { allow: ['..'] } }, build: { assetsInlineLimit: 0 } },
});
