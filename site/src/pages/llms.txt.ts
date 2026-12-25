// The docs as a plain list for language models: the title, address and description of each page.
import type { APIRoute } from 'astro';
import { getEntry } from 'astro:content';
import { base, intro } from '../data/site';
import { sidebar } from '../data/docs.mjs';

export const GET: APIRoute = async ({ site }) => {
  const groups = await Promise.all(sidebar.map(async ({ label, items }) => {
    const pages = await Promise.all(items.map(async (id) => ({ id, ...(await getEntry('docs', id))!.data })));
    return `## ${label}\n\n${pages.map((p) => `- [${p.title}](${new URL(`${base}${p.id}/`, site)}): ${p.description}`).join('\n')}\n`;
  }));
  return new Response(`# Assieme\n\n> ${intro}\n\n${groups.join('\n')}`);
};
