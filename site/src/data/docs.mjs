// The docs in reading order, for the sidebar and llms.txt. "docs" is the first page, What Assieme is.
const groups = {
  Start: ['', 'install', 'your-first-team', 'choose-a-team', 'bring-a-team-over', 'run-multiple-claude-code-agents'],
  'Work with a team': ['answer-agents', 'stuck-agents', 'findings', 'how-it-checks-claims', 'review-and-merge', 'several-teams'],
  'Set up': ['limits-and-schedules', 'permissions-and-privacy', 'other-machines', 'control-from-claude-code-or-codex'],
  Reference: ['commands', 'troubleshooting', 'privacy-policy'],
};
/** The address of a page from the docs' links to each other's files. @param {string} url */
export const docsAddress = (url) => url.replace(/^\.\/([\w-]+)\.md(?=#|$)/, (_, page) => `/docs/${page === 'what-assieme-is' ? '' : `${page}/`}`);
export const sidebar = Object.entries(groups).map(([label, pages]) => ({ label, items: pages.map((p) => (p ? `docs/${p}` : 'docs')) }));
