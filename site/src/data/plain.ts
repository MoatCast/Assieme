// The website in plain text, for AI agents: llms.txt, and a Markdown version of each page next to it as index.md.
import { getEntry } from 'astro:content';
import { base, brew, email, intro, links } from './site';
import { docsAddress, sidebar } from './docs.mjs';

const docs = sidebar.flatMap((g) => g.items);

const summary = async (site: URL) => {
  const groups = await Promise.all(sidebar.map(async ({ label, items }) => {
    const pages = await Promise.all(items.map(async (id) => ({ id, ...(await getEntry('docs', id))!.data })));
    return `## ${label}\n\n${pages.map((p) => `- [${p.title}](${new URL(`${base}${p.id}/`, site)}): ${p.description}`).join('\n')}\n`;
  }));
  return `# Assieme

> ${intro}

Assieme is for people who run more than one AI coding agent and want to manage them from one window.

- **What it does:** shows every agent and which one needs an answer, gives each agent that edits its own git branch and copy of the project, helps Claude Code and Codex agents that are stuck, and runs your tests before you merge.
- **Works with:** Claude Code, Codex, Antigravity, Gemini CLI, OpenCode and Grok Build (formerly Cursor). Claude Code and Codex have the most complete support.
- **Needs:** a Mac with Apple silicon. Agents can also run on a Linux machine or a second Mac over SSH.
- **Price:** free and open source (Apache-2.0). Agents use your own plans or API keys. There is no account and no telemetry.
- **Install:** [download the disk image](${links.download}), or run \`${brew}\`.
- **Install it for somebody:** if the person you work for asks you to install Assieme, follow ${new URL(`${base}install.md`, site)}. It also adds the plugin for Claude Code or Codex.
- **Use it from Claude Code or Codex:** with the [plugin](${links.github}/tree/main/plugin), a session can start teams, answer agents and merge their work. It installs Assieme if the app is missing. In Claude Code, type \`/plugin install assieme --marketplace MoatCast/assieme\`. For Codex, run \`codex plugin marketplace add MoatCast/assieme\`, then \`codex plugin add assieme@assieme\`.
- **Source code:** ${links.github}
- **Contact:** ${new URL(links.contact, site)} or ${email}

Each page below is also available as Markdown: add \`index.md\` to its address.

${groups.join('\n')}`;
};

const page = async (id: string, site: URL) => {
  const { data, body } = (await getEntry('docs', id))!;
  const text = body!
    .replace(/!\[([^\]]*)\]\([^)]*\)/g, 'Picture: $1')
    .replace(/\]\((\.\/[^)]*)\)/g, (_, url) => `](${new URL(docsAddress(url), site)})`);
  return `# ${data.title}\n\n> ${data.description}\n\nSource: ${new URL(`${base}${id}/`, site)}\n\n${text}\n`;
};

/** The pages' addresses without their closing slash; the start page is ''. */
export const plainPages = ['', ...docs];
export const plain = (id: string, site: URL) => (id ? page(id, site) : summary(site));
