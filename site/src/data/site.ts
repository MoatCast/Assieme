export const base = import.meta.env.BASE_URL.replace(/\/?$/, '/');
export const links = {
  download: 'https://github.com/MoatCast/assieme/releases/download/v0.7.0/Assieme-0.7.0.dmg', // the file itself: change it with each release
  github: 'https://github.com/MoatCast/assieme',
  problem: 'https://github.com/MoatCast/assieme/issues',
  docs: `${base}docs/`,
  demo: `${base}demo/index.html?team=bookshop&demo`,
  firstTeam: `${base}docs/your-first-team/`,
  permissions: `${base}docs/permissions-and-privacy/`,
};

export const title = 'Coding agents you don’t have to watch';
export const intro =
  'Assieme is a Mac app that runs Claude Code, Codex and other coding agents as a team. It helps agents that get stuck and tells you when one needs an answer.';
// The words people search with, for the browser tab, search engines and AI agents
export const search = {
  title: 'Assieme: run and manage a team of coding agents on your Mac',
  description: 'A free, open-source Mac app to run and manage several AI coding agents as a team: Claude Code, Codex and others, each on its own git branch.',
};
export const features = [
  'Runs Claude Code, Codex, Antigravity, OpenCode and Grok Build agents in one window',
  'Gives each agent that edits its own git branch and copy of the project',
  'Shows which agent needs an answer',
  'Helps Claude Code and Codex agents that are stuck',
  'Runs your tests and shows what each agent did before you merge',
  'Pauses a team at a daily token limit',
];
export const needs = ['You need a Mac with Apple silicon and a coding agent.', 'Agents use your own sign-ins and plans.'];

// Both are Assieme 0.7.0: the size of its disk image, and the time measured on 25 December 2026. Its median was 3.9 ms back to
// back, 5.5 ms with other work on the Mac and 12.7 ms on a quiet Mac. The memory of the background service has no confirmed
// figure yet, so the page shows none.
export const figures = [
  { value: '<15 ms', text: 'to receive a signal when an agent starts, stops or asks (median)' },
  { value: '40 MB', text: 'to download' },
];

export const demoText = 'Five agents are working on a bookshop’s checkout. One has a question for you, and Assieme is helping another.';
export const demoSteps = ['Answer a question', 'See Assieme help an agent', 'Merge the result'];
export const clips = [
  { id: 'question', tab: 'A question', short: 'Question', text: 'builder-2 asks how discount codes should work. After an answer, it finishes the change.' },
  { id: 'stuck', tab: 'A stuck agent', short: 'Stuck agent', text: 'builder-1 made no progress for 10 minutes. Assieme asked it to try another way, and the tests pass.' },
  { id: 'review', tab: 'Review and merge', short: 'Review', text: 'Assieme runs the tests again. You read the changes and merge them into main.' },
  { id: 'team', tab: 'A new team', short: '', text: 'You describe the work, check the five agents and start them.' },
];

export const steps = [
  {
    title: 'Describe the task',
    text: 'Write what you want done. Start with a builder to write the code and a reviewer to check it, or let Assieme suggest a team like this one.',
    alt: 'The New team page in Assieme: a planner, two builders, a tester and a reviewer, each with its coding agent and its permissions.',
  },
  {
    title: 'The team works',
    text: 'Each agent that edits has its own copy of the project on its own git branch. Built-in team rules keep messages short and limit test runs.',
    alt: 'Assieme with five agents at work. builder-2 is open, with its terminal.',
  },
  {
    title: 'Assieme keeps it moving',
    text: 'It helps stuck agents, holds needless messages and brings you the questions that need an answer.',
    alt: 'Assieme is helping builder-1, which made no progress for 10 minutes. The card shows what Assieme did and when it checks again.',
  },
  {
    title: 'You review and merge',
    text: 'Assieme runs your tests and shows what each agent did. You decide when the work goes into your project.',
    alt: 'The review of builder-2’s discount codes: the tests pass, the changed files, and the button Merge into main.',
  },
];

// Rows of a short name and what it does
export const watching = [
  { title: 'No progress', text: 'After 10 minutes without a saved edit or a passing test, Assieme asks the agent to try another way.' },
  { title: 'Still stuck', text: 'If there is still no progress 10 minutes later, Assieme asks you what to do. It pauses the agent if it is silent or repeats the same command. An agent that is still working keeps running.' },
  { title: 'Full memory', text: 'An agent can hold only so much of its conversation. When an idle agent is over 75% full, Assieme has it summarise the conversation before its next task.' },
  { title: 'Needless messages', text: 'When one agent keeps waking another that has no new work, Assieme holds its routine messages for up to 20 minutes.' },
  { title: 'You decide', text: 'Stop a fix at any time, or set each kind of fix to ask you first or be off.' },
];
export const merging = [
  { title: 'Your tests', text: 'Assieme runs them itself on the agent’s last commit, in a separate copy of the project.' },
  { title: 'Findings', text: 'A finding is a problem an agent reports. Only another agent can confirm it, and you choose which ones become tasks.' },
  { title: 'Your own edits', text: 'If your folder has uncommitted edits, Assieme lists them and commits them once you agree, then merges.' },
  { title: 'Undo', text: 'One Undo reverses the merge and the commit of your own edits, for up to 24 hours. It ends sooner if the main branch has changed, the merge has been pushed or the agent has started again.' },
];
export const builtIn = [
  { title: 'Several teams side by side', text: 'Keep teams in folders, and open a team or an agent in its own window.' },
  { title: 'Daily token limits', text: 'Set one for a team or an agent. At the limit, the agents pause until midnight, or until you allow more tokens.' },
  { title: 'Back after a restart', text: 'After a restart of your Mac, one click returns Claude Code and Codex agents to their conversations.' },
  { title: 'Control from Claude Code or Codex', text: 'Add Assieme to either one in Settings, then start a team, follow it and merge its work from a session. Starting agents and merging ask you first, unless Claude Code is in auto mode.' },
  { title: 'Other machines', text: 'Run agents on a Linux server or a second Mac over SSH.' },
];

// The phone's chart of the same day as pictures/watch.webp. Places are on a line of 318: bars are [start, length, stuck],
// `got` is where work arrived and `helped` where Assieme helped.
export const chart: { name: string; state: string; bars: [number, number, boolean?][]; got?: number; helped: number[] }[] = [
  { name: 'planner', state: 'Working', bars: [[0, 210], [291, 27]], got: 283, helped: [222] },
  { name: 'builder-1', state: 'Working', bars: [[10, 99], [109, 84, true], [193, 125]], got: 4, helped: [188] },
  { name: 'builder-2', state: 'Working', bars: [[10, 308]], got: 4, helped: [] },
  { name: 'tester', state: 'Finished at 14:50', bars: [[13, 272]], got: 7, helped: [256] },
  { name: 'reviewer', state: 'Waiting for planner', bars: [], helped: [] },
  { name: 'Assieme', state: '3 fixed', bars: [], helped: [188, 222, 256] },
];
export const fixes = [
  { agent: 'builder-1', at: '14:39', text: 'It made no progress for 10 min, so it was asked to try another way' },
  { agent: 'planner', at: '14:43', text: 'Its memory was 82% full, so it was freed before its next task' },
  { agent: 'tester', at: '14:47', text: 'Its message to <code>planner</code> had no new work, so it was held until 14:50' },
];

export const agents = [
  { name: 'Claude Code', art: 'claude', left: -12 },
  { name: 'Codex', art: 'codex', left: 0 },
  { name: 'OpenCode', art: 'opencode', left: -33 },
  { name: 'Grok Build', art: 'cursor', left: -19 },
  { name: 'Antigravity', art: 'antigravity', left: -12 },
];

// The answers are HTML.
export const questions = [
  { q: 'What does it cost?', a: 'Assieme is free. Your agents use your own plans or API keys, so their work counts towards your plan or is charged to your API account. Assieme uses a small part of the same plan for its own jobs, such as suggesting answers to an agent’s question. Several agents use a plan faster than one: start with two, or set a daily token limit. Grok Build does not record its tokens, so a limit does not count them.' },
  { q: 'What can agents do while I am away?', a: `At the default level, Safe, an agent can edit and commit on its own branch and run tests. <code>git push</code> and common install and download commands are blocked. Claude Code and Codex decide on other commands in their own automatic mode; the other agents ask you. These limits prevent mistakes and are not a security boundary. <a class="link" href="${links.permissions}">Read about permissions</a>` },
  { q: 'Do all five agents get the same help?', a: 'All five get a terminal, their own branch, review and merge. Claude Code and Codex get the most: they run most commands without asking you, Assieme helps them when they are stuck and checks what they say, and they return to their conversations after a restart. OpenCode, Grok Build and Antigravity ask you more often.' },
  { q: 'Do my agents stop when I close the window?', a: 'No. They keep working and Assieme stays in the menu bar. Quitting stops them, so Assieme asks first. Their work is kept.' },
  { q: 'Where does my code go?', a: 'To the coding agents you run, to your git remote when you push, and to any assistant, model or computer you connect. Assieme also uses your Claude Code or Codex to suggest answers. It has no server, account or telemetry, and contacts GitHub to look for updates.' },
  { q: 'What does Assieme keep on my Mac?', a: 'A record of what was done, for 30 days, and logs of what Claude Code and Codex agents report: commands, errors and closing messages, used to spot a stuck agent. The logs stay on your Mac, up to 100 MB. You can clear both in Settings.' },
];
