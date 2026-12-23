export const base = import.meta.env.BASE_URL.replace(/\/?$/, '/');
export const links = {
  download: 'https://github.com/MoatCast/assieme/releases/latest',
  github: 'https://github.com/MoatCast/assieme',
  problem: 'https://github.com/MoatCast/assieme/issues',
  docs: `${base}docs/`,
  demo: `${base}demo/index.html`,
  measured: `${base}docs/how-we-measured/`,
};

export const title = 'Coding agents you don’t have to watch';
export const intro =
  'Assieme watches them for you. It tells stuck agents to try another way, holds messages that would waste tokens and asks you when it needs an answer.';
export const needs = ['You need a Mac with Apple silicon and a coding agent.', 'Agents use your own sign-ins and plans.'];

// Measure all three again on the release the site launches with, the memory first: the build of 22 December 2026 used more.
export const figures = [
  { value: '~17 MB', text: 'of memory for the background service with no team running' },
  { value: '~5 ms', text: 'to receive a signal when an agent starts, stops or asks' },
  { value: '37 MB', text: 'to download, with no separate add-ons to install' },
];

export const incidents = [
  {
    title: 'Messages with no new work',
    text: 'A message wakes the agent that gets it, and that costs tokens. Assieme holds routine messages until the agent is already working, or for 20 minutes at most.',
  },
  { title: 'Agents blocked by one problem', text: 'All three appear on one card. You answer once, and all of them get your answer.' },
  {
    title: 'A command that has stalled',
    text: 'If a background command has no output and uses no processor time for 20 minutes, Assieme tells the agent to stop it and run it again.',
  },
];

// `at` is the second of the storm scene that each time starts at.
export const stuckTimes = [
  { time: '14:21', text: 'An agent gets stuck', at: 0 },
  { time: '14:22', text: 'Assieme writes to it', at: 3 },
  { time: '14:24', text: 'Assieme checks again', at: 5.4 },
  { time: '14:26', text: 'The agent is working again', at: 7.4 },
];

export const demoText = 'Five agents are adding discount codes to a bookshop. One gets stuck and one asks you a question.';
export const clips = [
  { id: 'stuck', tab: 'Help a stuck agent', short: 'Stuck agent', text: 'builder-1 ran the same failing command four times. Assieme asked it to try another way, and the tests pass.' },
  { id: 'question', tab: 'Answer a question', short: 'Question', text: 'builder-2 asks how discount codes should work. You click an answer and it finishes the change.' },
  { id: 'review', tab: 'Review and merge', short: 'Review', text: 'Assieme runs the tests again. You read the changes and merge them into main.' },
  { id: 'team', tab: 'Start a team', short: '', text: 'You describe the work, check the five agents and start them.' },
];

export const offer = [
  { agent: 'builder-1', was: 'Was working', will: 'Will carry on. Has uncommitted changes' },
  { agent: 'builder-2', was: 'Was asking you', will: 'Will ask again' },
  { agent: 'writer', was: 'Was waiting for work', will: 'Will wait' },
  { agent: 'builder-3', was: 'Was working', will: 'Will carry on' },
  { agent: 'tester', was: 'Was working', will: 'Will carry on' },
];

export const teams = [
  { title: 'Teams in folders', text: 'Make a folder for each client or project. A closed folder still shows how many agents need you.' },
  { title: 'A window for a team or an agent', text: 'Open a team in a new window, or drag an agent out of the list. An agent’s window has its questions and its terminal.' },
];

export const agents = [
  { name: 'Claude Code', art: 'claude', left: -12 },
  { name: 'Codex', art: 'codex', left: 0 },
  { name: 'OpenCode', art: 'opencode', left: -33 },
  { name: 'Cursor', art: 'cursor', left: -19 },
  { name: 'Antigravity', art: 'antigravity', left: -12 },
];

export const session = [
  { title: 'Without asking', text: 'Read terminals, send messages and answer agents' },
  { title: 'Asks you first', text: 'Start or stop agents, merge, and approve their requests' },
];

export const questions = [
  { q: 'What does it cost?', a: 'Assieme is free. Your agents run on your own plans or API keys, and their work counts towards those limits. You can set a daily token limit for a team or an agent.' },
  { q: 'Which agents does Assieme help when they get stuck?', a: 'Claude Code and Codex. OpenCode, Cursor and Antigravity can join the same team, with the same rules and their own branches, but Assieme does not detect when they are stuck.' },
  { q: 'Do my agents stop when I close the window?', a: 'No. They keep working and Assieme stays in the menu bar. Quitting stops them, so Assieme asks first. Their work is kept.' },
  { q: 'Can I undo a merge?', a: 'Yes, for 24 hours, unless the main branch has changed since or the merge has been pushed.' },
  { q: 'Where does my code go?', a: 'To the coding agents you run, to your git remote when you push, and to any assistant, model or computer you connect. Assieme also uses your Claude Code or Codex to suggest answers. It has no server, account or telemetry, and contacts GitHub to look for updates.' },
  { q: 'What does Assieme keep on my Mac?', a: 'A record of what your agents did, for 30 days, and logs of their commands and errors, used to spot a stuck agent. The logs stay on your Mac. You can clear the record in Settings.' },
];
