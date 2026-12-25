import { satteri } from '@astrojs/markdown-satteri';
import starlight from '@astrojs/starlight';
import { defineConfig } from 'astro/config';
import { sidebar } from './src/data/docs.mjs';
import { share } from './src/data/share.mjs';

// The one place that knows the address. With a domain: site 'https://the.domain', base '/'.
const site = 'https://moatcast.github.io';
const base = '/assieme';

// The docs link to each other's files and show GIFs. The links become addresses, and each GIF its still, which
// components/docs/Content.astro sets in motion. A GIF that changes needs a new still in assets/stills.
const pages = {
  name: 'docs-pages',
  link(node, ctx) {
    const url = node.url.replace(/^\.\/([\w-]+)\.md(?=#|$)/, (_, page) => `${base.replace(/\/$/, '')}/docs/${page === 'what-assieme-is' ? '' : `${page}/`}`);
    if (url !== node.url) ctx.setProperty(node, 'url', url);
  },
  image(node, ctx) {
    const url = node.url.replace(/^.*\/([\w-]+)\.gif$/, '../../../assets/stills/$1-still.webp');
    if (url !== node.url) ctx.setProperty(node, 'url', url);
  },
};

export default defineConfig({
  site,
  base,
  trailingSlash: 'always',
  prefetch: false,
  devToolbar: { enabled: false },
  markdown: { processor: satteri({ mdastPlugins: [pages] }) },
  integrations: [
    starlight({
      title: 'Assieme',
      description: 'How to use Assieme, a Mac app that runs a team of coding agents.',
      logo: { src: './src/assets/sprites/logo.png', alt: '' },
      favicon: '/favicon.png',
      social: [{ icon: 'github', label: 'GitHub', href: 'https://github.com/MoatCast/assieme' }],
      sidebar,
      customCss: ['../app/src/tokens.css', './src/styles/docs.css'],
      disable404Route: true, // src/pages/404.astro
      head: [{ tag: 'meta', attrs: { name: 'theme-color', content: '#17130F' } },
        ...Object.entries(share(`${site}${base.replace(/\/?$/, '/')}`)).map(([property, content]) => ({ tag: 'meta', attrs: { property, content } }))],
      expressiveCode: { themes: ['starlight-dark'], useStarlightUiThemeColors: true, defaultProps: { frame: 'none' } },
      components: {
        MarkdownContent: './src/components/docs/Content.astro',
        ThemeProvider: './src/components/docs/None.astro', // dark only, so there is no theme to choose
        ThemeSelect: './src/components/docs/None.astro',
      },
    }),
  ],
  // The colours and fonts come from the app, one folder up. Pictures stay files, so they load only when shown.
  vite: { server: { fs: { allow: ['..'] } }, build: { assetsInlineLimit: 0 } },
});
