// The repository's install.md, for AI agents: at /install.md, and as a skill in the place where agents look for skills
// (github.com/cloudflare/agent-skills-discovery-rfc).
import { createHash } from 'node:crypto';
import install from '../../../install.md?raw';

const name = 'install-assieme';
const description =
  'Installs Assieme, a free Mac app to run and manage a team of coding agents, and its plugin for Claude Code or Codex. Use when the person asks to install or set up Assieme.';

export { install };
export const skill = `---\nname: ${name}\ndescription: ${description}\n---\n\n${install}`;
export const index = {
  $schema: 'https://schemas.agentskills.io/discovery/0.2.0/schema.json',
  skills: [{ name, type: 'skill-md', description, url: `${name}/SKILL.md`, digest: `sha256:${createHash('sha256').update(skill).digest('hex')}` }],
};
