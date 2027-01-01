// The only module that talks to Tauri. Screens import this; switching to another shell rewrites only this file
// and the native bridge behind it.
import { Channel, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { open, save } from "@tauri-apps/plugin-dialog";
import { openUrl } from "@tauri-apps/plugin-opener";
import { errorText } from "./format";

// ---- Calling the brain, and its errors
/** Calls a method of the brain. `timeoutS` waits longer than the default for a slow one. */
export const call = <T>(method: string, params: object = {}, timeoutS?: number) =>
  invoke<T>("brain_call", { method, params, ...(timeoutS ? { timeoutS } : {}) });

/** The brain can be older than the app, on a connected machine or before the service restarts: it answers "no method" for
 *  an action it lacks. */
export const isNotAvailableYet = (e: unknown): boolean => /^(no method |Not ported yet: )/.test(errorText(e));

/** Ok/detail, as most changes answer. */
/** `waiting`: the message waits for the person's unsent text in the agent's prompt; `detail` says so. */
export type Done = { ok: boolean; detail: string; waiting?: boolean };

const FIELD = /^(project|roles|role:\d+|start|suggest): ([\s\S]*)$/;

/** The brain's New team errors read "<field>: <message>"; anything else belongs above the Start button. */
export function fieldOf(error: unknown): { field: string; message: string } {
  const text = errorText(error);
  const m = FIELD.exec(text);
  return m ? { field: m[1], message: m[2] } : { field: "start", message: text };
}

// ---- This Mac: what runs on it
export type Agent = {
  agent: string;
  source: string;
  state: string;
  detail: string;
  seconds: number | null;
  herdr: string | null;
  cwd: string | null;
  herdr_address: string | null;
};

export type TeamRow = {
  team: string;
  role: string | null;
  address: string;
  state: string;
  status: string | null;
  briefed: boolean;
  cwd?: string | null;
  /** A team on another machine (step 15); reachable is false while its line is down. */
  machine?: string;
  reachable?: boolean;
};

export type Snapshot = {
  at: string;
  /** An older service names only Claude Code and Codex. */
  clis: Partial<Record<AgentKind, boolean>> & { asm: boolean };
  agents: Agent[];
  alerts: unknown[];
  queue: unknown[];
  stalls: unknown[];
  teams: TeamRow[];
  starting: Starting[];
  found_teams?: string[];
  /** Teams of scheduled runs: kept in the team picker after their agents stop. */
  scheduled_teams?: string[];
  first_run_done?: boolean;
  limits?: Record<string, Limit>;
  /** An assistant's draft waiting to open in New team. */
  draft?: string | null;
  /** Teams cut off with agents running, the last active first; absent from an older service. */
  cut_off?: CutOffTeam[];
  /** Schedules that failed since the person last looked at them, newest first. */
  failed_schedules?: { id: string; name: string }[];
};
/** An agent that was running when its team was cut off; `problem`: why it can't return, `fresh` if it can start anew, `why` its
 *  kind, and `switch` for a copy left on another branch: the one it is on ("" for none), the agent's own, and the commits there. */
export type CutOffAgent = { role: string; was: "working" | "asking" | "waiting" | "paused"; then: "carry_on" | "wait" | "brief";
  unsaved: boolean; problem: { text: string; fresh: boolean;
    why?: "conversation" | "branch" | "copy" | "start"; switch?: { now: string; own: string; commits: number } | null } | null };
/** `live`: how many of the team's agents run. `stopped`: the person stopped the team, and an agent could not return. */
export type CutOffTeam = { team: string; cause: "mac_restart" | "quit" | "unexpected" | "stopped"; live: number; agents: CutOffAgent[] };
export type Starting = {
  team: string;
  project: string;
  done: boolean;
  error: string | null;
  /** Why the team didn't start, with the steps Assieme took (B3); absent while it starts or for an older service. */
  cause?: StartCause | null;
  roles: { role: string; state: string; detail: string }[];
  /** When the start ended, epoch seconds. */
  done_at?: number | null;
};
/** "Didn't start at 14:30": `at` is ISO. `project_missing`: the project folder isn't there ("Choose the folder…" calls
 *  `teamSetProject`); `other`: `error` says why. */
export type StartCause = { kind: "project_missing" | "other"; at: string; steps: StartStep[] };
/** "Checked that Claude Code and Codex are signed in" (done), "Looked for ~/code/checkout-service: not found" (failed),
 *  "Did not make the agents' copies; the team starts when the folder is found" (pending). */
export type StartStep = { state: "done" | "failed" | "pending"; text: string };

export const snapshot = () => call<Snapshot>("brain.snapshot");
export type TeamListing = { name: string; kind: "assieme" | "found"; agents: number } & TeamListingMore;
/** Fuller rows for `listTeams` (filled in B2; absent from an older service). */
export type TeamListingMore = { need?: number; host?: string | null; roles?: string[]; asking?: string[];
  /** Its changes to review, one for each agent with commits main doesn't have. */
  to_review?: number;
  /** The roles working now. */
  working?: string[] };
export type FoundAgent = { name: string; cwd: string; group: string };
export const listTeams = () => call<{ teams: TeamListing[]; found_agents: FoundAgent[] }>("teams.list");
/** `task` is null when the team has no goal in its brief. */
export type RecentTeam = { name: string; project: string; task: string | null; stopped_at: string; minutes: number; tasks_done: number;
  /** Its agents can return to their conversations. */
  bring_back?: boolean;
  /** The agents that asked a question when it stopped. */
  asks?: string[];
  /** Problems Assieme fixed in its last run. */
  fixed?: number };
export const recentTeams = () => call<{ teams: RecentTeam[] }>("teams.recent");
/** Clear history: the teams leave Recent teams; their copies, branches and changes stay. */
export const clearRecentTeams = () => call<{ teams: RecentTeam[] }>("teams.clear_recent");
/** The This Mac menu and menu bar: teams grouped by machine; `machine` null is this Mac. */
export type MachineTeams = {
  machine: string | null; label: string; reachable: boolean;
  teams: { name: string; running: boolean; agents: number; need: number;
    /** How many agents work now. */
    working?: number }[];
};
export async function teamsByMachine(): Promise<{ machines: MachineTeams[] }> {
  const [{ teams }, others, recent] = await Promise.all([
    listTeams(), call<import("./remote").Machine[]>("remote.machines"), recentTeams().catch(() => ({ teams: [] as RecentTeam[] })),
  ]);
  const row = (t: TeamListing & { machine?: string }): MachineTeams["teams"][number] => ({ name: t.name, running: true, agents: t.agents, need: t.need ?? 0,
    working: t.working?.length });
  const here = teams.filter((t) => t.kind === "assieme" && !(t as { machine?: string }).machine).map(row);
  here.push(...recent.teams.filter((r) => !here.some((t) => t.name === r.name)).map((r) => ({ name: r.name, running: false, agents: 0, need: 0 })));
  return {
    machines: [
      { machine: null, label: "This Mac", reachable: true, teams: here },
      ...others.map((m) => ({
        machine: m.name, label: m.name, reachable: m.state === "connected",
        teams: teams.filter((t) => (t as { machine?: string }).machine === m.name).map(row),
      })),
    ],
  };
}
export const runFound = (team: string, on: boolean) => call<{ ok: boolean }>("team.run_found", { team, on });
/** Bring an agent started outside Assieme in: a new agent in its own copy, same task, conversation and unsaved edits. Its old
 *  session stops once the new agent runs; `old` says whether it did, or stops later: the new agent is still `starting`, or
 *  `asks` something first. It is absent from an older service. */
export const agentBringIn = (name: string) =>
  call<{ team: string; role: string; old?: "stopped" | "starting" | "asks" | "kept" }>("agent.bring_in", { name, stop_old: true }, 180);
/** "Bring notes into Assieme?" (B3): every agent of a team found on this Mac starts again in Assieme, each in its own
 *  copy with the instructions for its role, and each old session stops once its new agent runs. */
export const teamBringIn = (team: string) =>
  call<{ team: string; agents: number }>("team.bring_in", { team, stop_old: true }, 180);

/** Recent folders and git repositories in the home folder (B3), newest first; `last_used` ISO, null when never used
 *  with Assieme. The Ready check, the project menu (4c) and Task (4e). */
export type ProjectEntry = { path: string; name: string; git: boolean; last_used: string | null };
export const projectsList = () => call<{ projects: ProjectEntry[] }>("projects.list", {}, 30);

/** Tokens used today by every Assieme team on this Mac, against the default daily limit (B3): "Daily limit reached: 2M
 *  of 2M tokens used today." before a team exists. `limit` null: no default limit. */
export type UsageToday = { used: number; limit: number | null; reached: boolean };
export const usageToday = () => call<UsageToday>("usage.today");

// ---- New team: its form and what it offers
export type AgentKind = "claude" | "codex" | "gemini" | "opencode" | "cursor" | "antigravity";
/** One agent in the New team form, in the brain's shape. */
export type RoleDraft = {
  name: string;
  musician?: string | null; // step 31: set when saved; New team shows the rule's choice before that
  agent: AgentKind;
  job: string;
  checkout: "branch" | "read-only";
  parent: string | null;
  brief: string;
  /** null: the agent's own default, as in the person's terminal. */
  model?: string | null;
  effort?: string | null;
  /** planner, builder, reviewer or tester; null for a custom role. */
  kind?: string | null;
  /** Paths in the project only this agent edits. */
  owns?: string[];
  /** null: starts as agents did before levels existed (a team saved earlier). */
  level?: Level | null;
  /** At Full control only: it may read the folders with passwords and keys. */
  secrets?: boolean;
  rules?: Rule[];
  /** The person's own changes to how it works; absent: Assieme's lines as they are. */
  lines?: Lines | null;
  /** Runs in a container that sees only its own copy. */
  container?: boolean;
  /** That container may use this kind's sign-in from the Mac. */
  share_signin?: boolean;
  /** Brought over (step 30): the other tool's folder it keeps working in, its branch, and the conversation to resume. */
  worktree?: string;
  branch?: string;
  resume?: string;
  /** Step 32: skill, plugin, extension and server ids turned off for this agent; whether new ones are on. */
  tools_off?: string[];
  tools_new?: boolean;
  tools_known?: string[];
  /** B3: the agent waits for this, and the runtime starts it by itself once it is met, also with the app closed.
   *  "Start 3 agents" counts only roles without it. */
  wait_for?: WaitFor | null;
};
/** What a waiting agent waits for: its coding agent signed in, or Docker Desktop installed. */
export type WaitFor = { kind: "signin"; agent: AgentKind } | { kind: "docker" };

/** What the person changed in the lines Assieme writes in an agent's instructions. `changed`: by the line's id, "" for one they deleted.
 *  `added`: their own lines, after Assieme's. Both hold "{ask}", "`{lead}`" and the like for the names of the team. */
export type Lines = { changed?: Record<string, string>; added?: string[] };
/** The lines Assieme writes for one agent, and what each of the words above stands for in its team. */
export type AgentLines = { lines: { id: string; text: string; title?: string }[]; words: [string, string][] };
/** By the agent's name: for a team on a form, or for an agent of a running team with `change` applied to it. */
export const rulesLines = (of: { roles: RoleDraft[]; practices: Record<string, boolean>; project: string } | { team: string; role: string; change: RoleChange }) =>
  call<Record<string, AgentLines>>("rules.lines", of);

/** "full": Full control, which also decides, merges and pushes without asking. */
export type Level = "safe" | "read-only" | "trusted" | "full";
/** A rule on the program run: its first words, matched as a prefix. `words` is how the person wrote it. */
export type Rule = { decision: "block" | "allow"; program: string[]; words: string };
export type KindInfo = { brief: string; job: string; checkout: "branch" | "read-only" };
export type PermissionLevel = { id: Level; title: string; about: string; summary: string; allowed: string[]; blocked: string[] };
export type PermissionTable = { levels: PermissionLevel[]; items: Record<string, { words: string; note: string; notes?: Partial<Record<AgentKind, string>> }> };

/** `about`: the coding agent's own line for the model, when it gives one (Codex: "Fast and affordable model for easier tasks"). */
export type ModelChoice = { id: string; label: string; efforts: string[]; about?: string };
/** Per CLI: the models offered and the efforts offered when the model is left at Default. */
export type ModelOptions = Record<AgentKind, { models: ModelChoice[]; efforts: string[] }>;

export type Preset = { id: string; label: string; roles: RoleDraft[] };
/** One rule of a practice group. Its `id` is its switch's key. What agents are told depends on their role and level. */
export type PracticeRule = { id: string; title: string; detail: string; note?: string };
export type PracticeGroup = { id: string; title: string; summary: string; detail: string; rules: PracticeRule[] };
/** A preset for bigger teams: off unless its key is true. */
export type BiggerPreset = { id: string; title: string; summary: string; detail: string };
export type Practices = { groups: PracticeGroup[]; bigger: BiggerPreset[] };
export type ScriptKind = "setup" | "run" | "archive";
/** A team brought over from another tool (step 30) also carries its scripts, the ones the person said yes to, its
 *  task cards and where it came from. */
export type TeamForm = {
  project: string; task: string; roles: RoleDraft[]; practices: Record<string, boolean>;
  scripts?: Partial<Record<ScriptKind, string>>; allow_scripts?: ScriptKind[];
  cards?: { title: string; status: string; role: string | null }[]; origin?: { tool: string; label: string };
  /** Rename team; without it the service names the team after the project. */
  name?: string;
  /** Private files the person ticked, such as `.env`: copied into each agent's copy, never saved in git. */
  private_files?: string[];
};
/** setup, tools and too_large say which kind of problem `reason` is; uncommitted counts the unsaved files, also those saved for an earlier team;
 *  private those that look private, such as `.env`, and are left out unless ticked (absent from an older service). */
/** running_team: a team already running in this project; New team can't start another beside it. */
export type ProjectCheck = { ok: boolean; reason?: string; setup?: boolean; tools?: boolean; too_large?: boolean; uncommitted?: number;
  private?: number; running_team?: string | null };
export const checkProject = (path: string) => call<ProjectCheck>("project.check", { path });
/** The last team started on this Mac (5e "planner, 2 builders, reviewer: checkout-service, yesterday"): its project and
 *  when it started, ISO (B3; absent from an older service). */
export type LastPreset = Preset & { project?: string; at?: string };
export const teamPresets = () =>
  call<{ presets: Preset[]; practices: Practices; last: LastPreset | null; models: ModelOptions; practice_defaults?: Record<string, boolean>;
    kinds?: Record<string, KindInfo>; permissions?: PermissionTable; recent?: string[] }>("team.presets");
/** Start creates a git worktree per agent before it answers, which can take a while on a large repository. */
export const startTeam = (form: TeamForm) =>
  call<{ team: string }>("team.start", form, 120);
export type Suggestion = { roles: RoleDraft[]; why: string };
/** Help me choose runs the person's own agent, so it may take minutes. */
export const suggestTeam = (a: { project: string; size: string; review: string; budget: string; task?: string }) =>
  call<Suggestion>("team.suggest", a, 180);

/** Improve this brief: the person's own agent rewrites it, read-only in the project. Nothing is saved. */
export const improveBrief = (project: string, role: RoleDraft) =>
  call<{ brief: string }>("team.improve_brief", { project, role }, 180);
/** Add a rule: plain words to a rule on the program run, shown before it is added. Nothing is saved. */
export const ruleDraft = (project: string, words: string) =>
  call<Rule>("team.rule_draft", { project, words }, 130);
/** Change a draft team in the person's own words (5c); may ask up to two questions back. */
export type DraftEdit = { roles: RoleDraft[]; why: string; questions: string[] };
/** Runs the person's own agent, so it may take minutes. `agent`: "claude" or "codex" makes the change; left out, the first one installed does. */
export const draftEdit = (form: TeamForm, words: string, agent?: string) =>
  call<DraftEdit>("team.edit_draft", { project: form.project, task: form.task, roles: form.roles, words, ...(agent ? { agent } : {}) }, 180);
/** "From this project's Board": open cards left by earlier teams in this project. */
export const projectBoard = (project: string) => call<{ cards: { id: string; title: string; team: string }[] }>("board.for_project", { project });

export async function pickScript(): Promise<string | null> {
  const p = await open({ directory: false, multiple: false, title: "Choose a launch script" });
  return typeof p === "string" ? p : null;
}

export async function pickFolder(): Promise<string | null> {
  const p = await open({ directory: true, multiple: false });
  return typeof p === "string" ? p : null;
}

/** The save dialog names a folder that doesn't exist yet; folderCreate makes it. */
export async function pickNewFolder(): Promise<string | null> {
  return (await save({ title: "New folder", defaultPath: "New project" })) ?? null;
}

// ---- New team: drafts and teams from other tools
/** One kind of thing an import from herdr couldn't carry over, and the agents it is about. */
export type ImportNote = { text: string; agents: string[] };
/** from "herdr" or "bringover": an import, with what didn't carry over and, for a team still running in the other
 *  tool, its name (herdr) or the sentence to show (bringover). tool and label: where a brought-over team came from. */
export type TeamDraft = TeamForm & {
  id: string; why: string; from?: "herdr" | "bringover"; notes?: ImportNote[]; running?: string | null;
  tool?: string; label?: string;
  /** B3: agents that can't be brought over, and why ("Gemini CLI memory can’t carry over"). */
  left_out?: { name: string; why: string }[];
  /** B3: agents that worked in one shared folder in the other tool; each gets a fresh copy. */
  shared?: string[];
  /** B3: agents whose name changes on the way ("`lead` becomes `planner`"). */
  renamed?: { from: string; to: string }[];
};
/** Hands over the draft and removes it from the brain: it opens once. */
export const takeDraft = (id: string) => call<TeamDraft | null>("draft.take", { id });
export type HerdrTeam = { id: string; label: string; where: string; agents: number; running: boolean };

/** herdr teams on this Mac that can be imported, and one of them (or `script:<path>`) as a New team draft. */
export const herdrFind = () => call<{ teams: HerdrTeam[] }>("herdr.find");
export const herdrImport = (source: string) => call<TeamDraft>("herdr.import", { source });
/** Step 30: one row of "Bring your team over": a project from one tool. */
/** `last_used`: when the person last worked in it in that tool, ISO (B3; "Recommended: used most recently, today"). */
export type BringOverProject = { id: string; tool: string; label: string; summary: string; count: number; running: string | null;
  last_used?: string | null;
  /** herdr only: where its team was found. */
  where?: string | null };
export type BringOverFound = { projects: BringOverProject[]; unreadable: string[]; problems: string[]; looked_for: string[] };
export type BringOverWorkspaces = {
  label: string; tool: string;
  /** `kind` null: a coding agent Assieme doesn't know. */
  rows: { name: string; branch: string; ticked: boolean; kind?: AgentKind | null; model?: string | null; work?: string; resumes?: boolean; in_place?: boolean }[];
  /** `text`: the script's content for "Show script" (B3); `ticked` false for a cleanup script ("Off until you read it"). */
  scripts: { which: ScriptKind; line: string; becomes: string; text?: string | null; ticked?: boolean }[];
};
/** Step 30: agent work from other tools on this Mac; `folder` is a project the person chose. */
export const bringOverFind = (folder?: string) =>
  call<BringOverFound>("bringover.find", folder ? { folder } : {}, 60);
export const bringOverWorkspaces = (id: string) => call<BringOverWorkspaces>("bringover.workspaces", { id });
export const bringOverImport = (id: string, ticked: string[]) => call<TeamDraft>("bringover.import", { id, ticked });

// ---- Terminals
export type TerminalHandle = {
  input(text: string): Promise<unknown>;
  resize(cols: number, rows: number): Promise<unknown>;
  close(): Promise<unknown>;
};

/** The error `terminal_open` gives for a terminal another window shows (`ELSEWHERE` in lib.rs). */
export const ELSEWHERE = "open in another window";

/** Attach to a terminal in the `assieme` session; other sessions are read-only (`readTerminal`). A terminal shows in
 *  one window at a time: another window's open is refused with `ELSEWHERE`, unless `take` moves it here. */
export async function openTerminal(
  address: string,
  cols: number,
  rows: number,
  observe: boolean,
  onData: (bytes: Uint8Array) => void,
  onClose: (reason: string) => void,
  take = false,
): Promise<TerminalHandle> {
  const data = new Channel<ArrayBuffer>();
  data.onmessage = (b) => onData(new Uint8Array(b));
  const closed = new Channel<string>();
  closed.onmessage = onClose;
  const id = await invoke<number>("terminal_open", { address, cols, rows, observe, take, onData: data, onClose: closed });
  // Tauri runs each async command as its own task, so two calls in flight can reach the terminal in either order
  // (typing under load arrived scrambled). One call at a time, never joined: Esc sent with the next key reads as Alt+key.
  let sending: Promise<unknown> = Promise.resolve();
  const input = (text: string) =>
    (sending = sending
      .catch(() => {})
      .then(() => invoke("terminal_input", { id, data: Array.from(new TextEncoder().encode(text)) })));
  return {
    input,
    resize: (c, r) => invoke("terminal_resize", { id, cols: c, rows: r }),
    close: () => invoke("terminal_close", { id }),
  };
}

/** Where this terminal shows now, whenever it changes: in this window, in another one, or in none. */
export const onTerminalShown = (address: string, run: (where: "here" | "elsewhere" | "free") => void) =>
  listen<{ address: string; by: string | null }>("terminal-shown", ({ payload }) => {
    if (payload.address !== address) return;
    run(payload.by === null ? "free" : payload.by === getCurrentWebviewWindow().label ? "here" : "elsewhere");
  });
/** Brings forward the window showing this terminal. */
export const terminalGo = (address: string) => invoke<void>("terminal_go", { address });

/** `how` is "stitched" for a full-screen agent whose history was read by scrolling it: only while it waits, at most 1,000
 *  lines, and `complete` is false when older ones are missing. */
export const readTerminal = (session: string, address: string) =>
  address.startsWith("log:") // started outside Assieme: its terminal is another app's, its log is read instead
    ? call<{ text: string; how?: string; complete?: boolean }>("agent.log_screen", { address })
    : invoke<{ text: string; how?: string; complete?: boolean }>("terminal_read", { session, address });
/** Which of the paths in a terminal's output are files in that agent's copy or project. */
export const terminalHasFiles = (terminal: string, paths: string[]) =>
  call<{ found: boolean[] }>("terminal.has_files", { terminal, paths });
/** Open one of them in the person's editor. */
export const terminalOpenFile = (terminal: string, path: string, line?: number) =>
  call<{ ok: boolean }>("terminal.open_file", { terminal, path, line });
/** Files dropped from Finder on this window, and where in the page. Tauri calls the position physical, but on the Mac it
 *  is in points; a zoomed page (⌘+) has fewer of its own. (WebKit answers 0 for `outerWidth` here.) */
export const onFileDrop = (run: (paths: string[], x: number, y: number) => void) =>
  getCurrentWindow().onDragDropEvent(async ({ payload: p }) => {
    if (p.type !== "drop" || !p.paths.length) return;
    const points = (await getCurrentWindow().scaleFactor()) / window.devicePixelRatio;
    run(p.paths, p.position.x * points, p.position.y * points);
  });

// ---- A team
/** `deny` (B3): "Don't allow" on a permission or sandbox request. `recommended`: the agent marked this answer
 *  recommended, so its key is ivory with "Recommended by the agent: …" above. */
export type PaneButton = { id: string; label: string; kind: "menu" | "answer" | "action" | "reply" | "budget" | "deny" | "keep";
  recommended?: boolean };
/** What a card asks (B3): only an agent's ordinary `question` answers to digit keys. Absent from an older service:
 *  treat it as `question`. */
export type FixAsk = "question" | "permission" | "sandbox" | "assieme";
/** "job" is a command the project lists as heavy. */
type Heavy = "test" | "build" | "job";
export type Queued = { what: Heavy; label: string; at: string;
  /** What runs now: `role` is null for an agent of another team, and `review` is Assieme's own test run. */
  behind: { role: string | null; what: Heavy; review: boolean } | null };
/** `silent`: it runs, with no output for long. `seconds`: how long it has run, or ran. */
export type Subagent = { task: string; state: "running" | "silent" | "done"; seconds: number };
export type Pane = {
  role: string;
  agent: AgentKind;
  address: string;
  session?: string;
  reachable?: boolean;
  command?: string | null;
  /** at-limit: its plan's limit is reached, and it waits for the reset (never Needs you). */
  state: "asking" | "stuck" | "waiting" | "working" | "at-limit" | "idle" | "exited";
  since_s: number | null;
  detail: string;
  live: boolean;
  /** It runs the older Cursor CLI, which records no tokens. */
  uncounted?: boolean;
  /** The Board card that waits for the person: its title. */
  holds?: string;
  /** A reviewer: the agent whose changes it is reading. */
  reading?: string;
  /** The subagents it started, while any of them runs; absent when none does. */
  subagents?: Subagent[];
  /** It stopped and told the steward, which works on it or asks the person about it. */
  settling?: boolean;
  /** It waits for its turn to run the full tests or a build; `at` is when it starts at the latest. */
  queued?: Queued;
  /** Stopped, and its conversation can be picked up again. */
  can_return?: boolean;
  paused_by_fix?: boolean;
  /** Its coding agent asks for a sign-in, in its terminal. */
  signed_out?: boolean;
  /** A fix set to Ask first (Settings › Fixes) for an agent that works or rests: it needs the person's answer. */
  asks_fix?: boolean;
  /** Whether it can change files; null for an agent Assieme didn't start. */
  edits?: boolean | null;
  /** Its role template, such as "planner" or "builder"; null when it has none. */
  kind?: string | null;
  /** false for a team agent that hasn't had its brief yet; absent for an agent outside a team. */
  briefed?: boolean;
  /** With briefed false: Assieme sends the brief once the agent is ready. Without it, a restart does. */
  brief_coming?: boolean;
  /** Messages, or its brief, that wait for the person's unsent text, oldest first; absent when none does. */
  waiting?: { notes: { from: string; text: string; at: string }[]; brief: boolean };
  /** `budget` is set on a pause at a daily limit: its scope ("*" is the whole team), who is paused, and the line under the question. */
  /** Needs you: the reason in one line, from evidence ("`cargo test` runs in the background with no output since 14:20."). */
  why?: string;
  /** What several agents stopped by one cause share ("can't run `zig build`: …"): one card for them all. */
  cause?: string | null;
  /** This problem, for Not a problem; a new problem has a new key. */
  key?: string;
  /** What it asks is a permission request, or a menu Assieme can't place: never dismissed. */
  asks_permission?: boolean;
  /** The person closed its question or problem without an answer: an idle one hasn't finished. */
  dismissed?: boolean;
  fix: { id: string; text: string; buttons: PaneButton[]; budget?: string; /** The person keeps it paused until midnight. */ kept?: boolean; who?: string; detail?: string; pause?: { at: string; of: string; /** Its memory still fills up after Assieme’s help. */ memory?: boolean };
    ask?: FixAsk;
    /** Why the person's last answer to it never arrived, once its hold ended. */
    failed?: string | null;
    /** On a pause at a daily limit: that limit, in tokens a day. */
    limit?: number;
    /** What still fails after Assieme's fix. */
    why?: string } | null;
};
export type TeamView = { team: string; panes: Pane[]; strip: { role: string; text: string }[] };

export const teamView = (team: string) => call<TeamView>("team.view", { team });

export type MapNode = { role: string; state: Pane["state"]; since_s: number | null; agent: AgentKind; parent: string | null; group: string | null; paused?: boolean };
export type MapEdge = { from: string; to: string; wakes: number; empty: number; noisy: { per_hour: number } | null };
export type MapGroup = {
  name: string;
  roles: string[];
  states: Record<string, Pane["state"]>;
  need_you: number;
  edges: { to: string; wakes: number; noisy: { per_hour: number } | null }[];
};
export type Tip = { id: string; from: string; to: string; share: number };
export type TeamMap = {
  team: string;
  found: boolean;
  /** Found teams only: the person let Assieme apply automatic fixes there. */
  run_by_assieme?: boolean;
  stopped: boolean;
  /** Its machine can't be reached: this is the last view from there (step 15). */
  unreachable?: import("./remote").Machine;
  title: string;
  subtitle: string;
  panes: Pane[];
  strip: { role: string; text: string }[];
  nodes: MapNode[];
  edges: MapEdge[];
  waits: { from: string; to: string }[];
  groups: MapGroup[] | null;
  tips: Tip[];
  done: ActivityRow[];
  /** Today's automatic fixes by outcome (the list's heading and Team overview). */
  fixes_today?: { fixed: number; checking: number };
  /** A stopped team's last run, for the list's heading; null while it runs. */
  run?: { minutes: number; fixed: number; tasks_done: number; stopped_at: string } | null;
  /** The list's views: the board's open tasks and the time of the last Activity row. */
  open_tasks?: number;
  /** The board's tasks without the team's own first card, which `open_tasks` does count: done, in Review, and all. Absent when
   *  there are no others. `todo`: the titles still in To do; an older brain sends none. */
  tasks?: { done: number; review: number; total: number; todo?: string[] };
  /** The team's own task, its first card, is one of `open_tasks`. */
  own_task_open?: boolean;
  /** Minutes since the running team's first agent started; null once it stopped. */
  running_min?: number | null;
  /** When the running team's first agent started, epoch ms; null once it stopped. */
  started_ms?: number | null;
  last_at?: string | null;
  /** The day of `last_at`, YYYY-MM-DD in the Mac's time zone. */
  last_day?: string | null;
  spend: { tokens: number; waste_share: number } | null;
  /** Plan limits by agent kind, per account; a kind with no data in its logs is left out. */
  limits?: Record<string, Limit>;
  /** Each agent's share of the team's tokens today, in percent. */
  shares?: Record<string, number>;
  spend_ready?: boolean;
  /** Daily limits, in tokens. Null for agents found on this Mac: they get none. */
  budget?: Budget | null;
  /** B3: agents that wait to start by themselves ("Once Codex is signed in, reviewer starts by itself."). */
  waiting?: { role: string; for: WaitFor }[];
};

// 60 s, not the usual 20: under heavy builds an answer has taken 32 s, and the window must still get it
export const teamMap = (team: string) => call<TeamMap>("team.map", { team }, 60);
/** "Today, agent by agent": busy and waiting spans per agent; `to` null while it lasts. Times are ISO. */
export type Span = { from: string; to: string | null; state: "busy" | "waiting" };
/** Work handed over: the message led to work, and `at` (ISO) is when that work started. */
export type Handover = { from: string; to: string; at: string };
/** `step`: the agent's place in the order work moves, from 1. */
export type Timeline = { roles: { role: string; spans: Span[]; step: number }[]; handovers: Handover[]; ready?: boolean };
export const teamTimeline = (team: string) => call<Timeline>("team.timeline", { team });
/** Step 31: each role's instrument and colours (runtime/crates/assieme-brain/src/musicians.rs); {} for a team with no saved folder. */
/** chosen_for: why the rule picked the instrument ("the third builder"), null once the person picked another. */
export type Band = Record<string, { musician: import("./instruments").Instrument; palette: 0 | 1; chosen_for?: string | null }>;
export const teamBand = (team: string) => call<Band>("team.band", { team });
/** The team's task text, for the overview's task line. */
export const teamTask = async (team: string) => ({ task: (await briefGet(team)).goal });
/** B2: waits up to 10 s for the agents to exit, then reports the ones still running ("builder-3 didn't exit within 10
 *  seconds"); `force` ends them without saving their last step. Remote teams: see B2's report. */
export type StopResult = { stopped: number; running?: string[] };
export const stopTeam = (team: string, force = false) =>
  call<StopResult>("team.stop", force ? { team, force } : { team });
/** "Choose the folder…" for a team that didn't start because its project folder is missing (B3). */
export const teamSetProject = (team: string, project: string) =>
  call<{ team: string }>("team.set_project", { team, project }, 120);

/** Start a stopped team again with its saved agents; `task` replaces its task when given. */
export const teamStartAgain = (team: string, task = "") => call<{ team: string }>("team.start_again", { team, task }, 120);
/** The agents of a stopped or cut-off team return to their conversations, or only `role`; also Try again for one that couldn't.
 *  After a restart or crash, an agent the person had stopped stays stopped unless `role` names it. */
/** `stays`: no agent of it can come back, and why the first can't. */
export type Stays = { role: string; problem: NonNullable<CutOffAgent["problem"]> };
export const teamBringBack = (team: string, role?: string) => call<{ team: string; stays?: Stays | null }>("team.bring_back", { team, role }, 120);
/** One agent that can't return starts in a new conversation. */
export const agentStartFresh = (team: string, role: string) => call<{ team: string }>("agent.start_fresh", { team, role }, 120);
/** An agent's copy goes back to the agent's own branch with its unsaved edits, and the agent returns to its conversation. */
export const teamSwitchBack = (team: string, role: string) => call<{ team: string }>("team.switch_back", { team, role }, 120);
/** Takes the offer away, for the whole team or one agent; no copy, branch or file changes. */
export const teamLeaveStopped = (team: string, role: string | null = null) => call<unknown>("team.leave_stopped", { team, role });
/** Moves the remaining work of a team's agents of one kind to Claude Code, each in its own copy. */
export const teamMoveKind = (team: string, from: AgentKind) => call<Done>("team.move_kind", { team, from });
/** Add agent with its first task and tools in one call. `note`: it was added, but its task isn't on the board, and why. */
export const addAgentWith = (team: string, role: Partial<RoleDraft> & { kind: string }, task: string | null, tools: ToolChoice | null) =>
  call<{ team: string; note?: string }>("team.add_agent", { team, role: { ...role, ...tools }, task }, 120);
/** Improve this team. `restart`: bringing the team into Assieme fixes it; `copy`: the rules to send or paste. `action` (B4):
 *  the row's key, labelled by its consequence ("Bring into Assieme…", "Review the rule", "Add stop rules"). */
export type Finding = { id: string; title: string; detail: string; restart: boolean; copy: string | null; to: string[]; action: string;
  /** What the row shows in short beside `detail`: whose face, one line (names in backticks), the line once applied, marks and what they count. */
  agent?: string; agents?: string[]; short?: string; after?: string; marks?: { kind: "refused" | "failed" | "messages"; count: number; total?: number }; evidence?: string };
export type Improvement = { team: string; found: boolean; findings: Finding[]; in_place: string[] };
export const teamImprove = (team: string) => call<Improvement>("team.improve", { team }, 60);
/** What "Deliver now, keep my text" and Send now did: how many messages went in and when, where the person's unsent text is now (null: it was not
 *  moved), and what keeps the messages that still wait. */
export type SentNow = { sent: number; at: string; text: "back" | "history" | "away" | null; detail: string };
/** Deliver what is held for an agent now, with the person's unsent text set aside. */
export const heldSendNow = (team: string, role: string) => call<SentNow>("held.send_now", { team, role }, 70);

// ---- One agent
export const paneAct = (a: { team: string; role: string; fix: string; button: string }) =>
  call<Done & { held?: HeldAnswer }>("pane.act", a);
/** An answer sent from the panel is held 5 s before it reaches the agent; `until` is epoch ms. */
export type HeldAnswer = { id: string; role: string; text: string; at: string; until: number };
/** pane.act on an answer button also returns `held`; Undo calls this before `until`. */
export const answerUndo = (id: string) => call<Done>("answer.undo", { id });
/** Not a problem: closes this Needs you entry and saves the owner's label. A dismissed `question` saves none. */
export const needsDismiss = (team: string, role: string, key: string, question = false) =>
  call<Done>("needs.dismiss", { team, role, key, ...(question && { question }) });
export type AgentDetail = {
  role: string;
  cli: AgentKind;
  job: string;
  state: Pane["state"];
  since_s: number | null;
  detail: string;
  fix: Pane["fix"];
  reachable: boolean;
  command: string | null;
  memory: { pct: number; amber: boolean } | null;
  recent: { at: string; text: string;
    /** When it was. An older brain sends none. */
    ms?: number;
    /** The tasks it gave out in this step. */
    parts?: { role: string; text: string }[] }[];
  wakers: { role: string; count: number }[];
  empty_wakes: number;
  /** The settings the person can change, as they are now. */
  brief?: string;
  level?: string | null;
  secrets?: boolean;
  rules?: Rule[];
  lines?: Lines | null;
  model?: string | null;
  effort?: string | null;
  project?: string;
  /** "read-only": it has no branch, so it can't be let edit. Read only. */
  checkout?: "branch" | "read-only";
  /** Files only this agent edits, as its saved role has them. Read only. */
  owns?: string[];
  /** A change that waits for the agent: whether it restarts, and whether in a new conversation. */
  pending?: { restart: boolean; new_conversation: boolean } | null;
};
export const agentDetail = (team: string, role: string) => call<AgentDetail | null>("agent.detail", { team, role });
/** What the agent works on (its board card and part) and, once finished, its own summary. */
/** `doing`: the task is in Doing, not one it finished that is still in Review. */
export type AgentWork = { task: string | null; doing?: boolean; part: string | null; summary: string | null; finished_at: string | null };
export const agentWork = (team: string, role: string) => call<AgentWork>("agent.work", { team, role });
/** Give a paused agent a hint in the person's words and resume it. `at` is HH:MM. */
export const agentHint = (team: string, role: string, text: string) => call<Done & { at: string }>("agent.hint", { team, role, text }, 40);

/** Stop one agent: its copy, changes, conversation and question stay until `teamBringBack` names it. */
export const agentStop = (team: string, role: string) => call<Done>("agent.stop", { team, role });
/** "Start it now": the full tests or build this agent waits to run start beside the ones that run. */
export const queueStartNow = (team: string, role: string) => call<Done>("queue.start_now", { team, role });
export const agentRestart = (team: string, role: string) => call<Done>("agent.restart", { team, role });
/** Only what the person changed. */
export type RoleChange = Partial<{ brief: string; level: string; secrets: boolean; rules: Rule[]; lines: Lines | null; agent: AgentKind; model: string | null;
  effort: string | null; tools_off: string[]; tools_new: boolean; musician: string }>;
/** Changes an agent of a team; `when`: now, at its next task, or at its next start. */
export const agentSetRole = (team: string, role: string, change: RoleChange) =>
  call<{ ok: boolean; id: string; when: "now" | "next_task" | "next_start"; new_conversation: boolean }>(
    "agent.set_role", { team, role, ...change });
export const agentRemove = (team: string, role: string) => call<Done>("agent.remove", { team, role });
/** Sign in for an agent that failed to start; it starts by itself once signed in. Poll `signinOutcome(address)`. */
export const agentSignin = (team: string, role: string) => call<{ address: string }>("agent.signin", { team, role });
/** Stop Assieme's fix on this agent; the agent is left as it is. */
export const fixStop = (team: string, role: string) => call<Done>("fix.stop", { team, role });

// ---- Skills and servers (step 32)
/** Step 32: one skill, plugin, extension or MCP server an agent kind has installed. Names only, never its settings. */
export type ToolItem = { id: string; type: "server" | "plugin" | "skill" | "extension"; name: string; description: string;
  locked: boolean; why: string };
export type ToolChoice = { tools_off: string[]; tools_new: boolean };
export const toolsFind = (kind: AgentKind, project: string | null, own_copy = true) =>
  call<{ items: ToolItem[]; notices: string[] }>("tools.find", { kind, project, own_copy });
export const toolsSuggest = (role_kind: string | null, kind: AgentKind, project: string | null, own_copy = true) =>
  call<string[]>("tools.suggest", { role_kind, kind, project, own_copy });
export type AgentTools = { items: ToolItem[]; notices: string[]; value: ToolChoice; suggested: string[];
  role_kind: string | null; agent: AgentKind };
export const agentTools = (team: string, role: string) => call<AgentTools>("agent.tools", { team, role });

// ---- Team brief
/** `options` (B4): the answers the decision offered, for its inline Dropdown; absent when it had none. */
export type TeamBriefData = { goal: string; rules: string;
  decisions: { id: string; q: string; a: string; role: string; by: "you" | "agent"; ms: number; options?: string[] }[] };
export const briefGet = (team: string) => call<TeamBriefData>("brief.get", { team });
export const briefSave = (team: string, goal: string, rules: string) => call<TeamBriefData>("brief.save", { team, goal, rules });
export const briefRemove = (team: string, id: string) => call<TeamBriefData>("brief.remove", { team, id });
/** Change a decision's answer from its Dropdown (B4). */
export const briefAnswer = (team: string, id: string, answer: string) => call<TeamBriefData>("brief.answer", { team, id, answer });

// ---- Activity
/** Activity rows gain `kind`; a "finished" row's summary comes from `agentWork` (the log keeps no agent words). */
/** B1 adds "merge" and "discard": their rows carry Undo until `undo_until`. */
export type ActivityKind = "fix" | "answer" | "finished" | "merge" | "discard" | "push" | "decision" | "finding";
export type ActivityRow = {
  id: string | null;
  at: string;
  day: string;
  title: string;
  reason: string;
  by: string;
  ok: boolean;
  action: string;
  undo: { label: string; confirm?: string } | null;
  agent: string | null;
  /** stopped: the person stopped the fix while it was being checked. */
  outcome: "checking" | "fixed" | "still_stuck" | "stopped" | null;
  outcome_at: string | null;
  check_until: string | null;
  measured: { minutes: number | null; what: string; tokens: number | null;
    /** How full the agent's memory was, in percent. */
    memory_pct?: number;
    /** Its memory keeps filling up: since how many minutes. */
    filling?: number | null } | null;
  problem: string | null;
  /** The words a nudge sent (the panel's "Show the message Assieme sent"). */
  sent?: string | null;
  /** A held-notes row: the agent the notes are held for (the one Send now releases). */
  held_for?: string | null;
  /** A held-notes row: who sent them. */
  from?: string;
  /** A held-notes row: when they were delivered ("13:58"); null while they are still held. */
  held_until?: string | null;
  /** A held-notes row: whether a message is held now. The hold goes on after a delivery, so this can be true again. */
  waiting?: boolean;
  /** A merge row: "Remove it from main…" is offered (its Undo has ended and its team runs). */
  remove?: boolean;
  /** A merge row: the agent removing it in its own copy, until that work is merged, discarded or the agent removed. */
  removing?: string | null;
  /** A `start_copies` row: how many agents. A `start_rules` row: how many agents got their instructions. */
  count?: number;
  team?: string | null;
  kind?: ActivityKind;
  /** B2: Undo stays until this time, ISO ("Undo until 14:28 tomorrow."). Null with `undo` set: until the agent reads it
   *  (an answer). */
  undo_until?: string | null;
  /** B2: why Undo has ended, the words after "Undo has ended: " ("builder-1 read it at 11:41.", "2 later merges change
   *  the same files."); null while Undo is open or the row never had one. */
  undo_ended?: string | null;
  /** The task a merge, discard or finished row is about. */
  task?: string;
  /** How many files a merge or discard changed. */
  files?: number;
  /** The file, when it was one. */
  file?: string;
  /** The branch of a merge or push. */
  base?: string;
  /** The agent that merged or decided, when it was not the person. */
  actor?: string;
  /** A push: "GitHub" when origin is on github.com, else "origin". */
  host?: string;
  /** A merge without tests: why. */
  no_tests?: string;
  /** The person's answer. */
  said?: string;
  /** What was decided, from the team brief. */
  decision?: string;
  finding?: { title: string; priority: Priority; file: string; line: number; result: "confirmed" | "not_reproduced" | "fixed" | "not_fixed" };
};
/** "agent": rows by agents (By agents); `agent` narrows to one agent ("Show activity for"), null for all agents (B2). */
export type ActivityFilter = "all" | "you" | "auto" | "agent";
export const activityList = (team: string | null, filter: ActivityFilter, agent: string | null = null) =>
  call<{ rows: ActivityRow[] }>("activity.list", agent ? { team, filter, agent } : { team, filter });
/** Undoes a fix, an answer the agent hasn't read, a merge or a discard (B1, B2). A merge's undo answers as `reviewUndo`. */
export const activityUndo = (id: string) => call<Done & UndoEdits>("activity.undo", { id }, 60);
/** Privacy › "Clear activity…" (B2): removes every row. */
export const activityClear = () => call<{ ok: boolean }>("activity.clear");
export const logsClear = () => call<{ ok: boolean }>("logs.clear");

// ---- Limits
/** A plan's limit: `used` in percent (null when the logs give none), `resets_at` in epoch seconds. */
export type Limit = { used: number | null; reached: boolean; resets_at: number | null; per_hour?: number | null };
export type Budget = {
  limit: number | null;
  allowed: number | null;
  used: number;
  at_limit: "pause" | "tell";
  /** Tell the person when the team reaches this share of its limit; null: off. */
  warn_at?: number | null;
  agents: { role: string; used: number; limit: number | null }[];
};
/** `limits` maps "*" (the whole team) or an agent's name to tokens a day; leave one out for no limit. */
export const budgetSet = (team: string, limits: Record<string, number>, at_limit: Budget["at_limit"]) =>
  call<TeamMap>("budget.set", { team, limits, at_limit });
/** "Tell me at 80 %": null turns the warning off. */
export const budgetWarnAt = (team: string, percent: number | null) => call<TeamMap>("budget.warn_at", { team, percent });

// ---- Review
/** A tests check may carry the command Assieme ran ("just check"), its counts, and `ask` when no command was found. */
export type ReviewCheck = { id: string; state: "ok" | "bad" | "warn" | "running" | "none"; text: string; detail: string;
  command?: string; passed?: number; failed?: number; ask?: boolean;
  /** Missing when the test program printed no count. */
  skipped?: number;
  /** The run ended well, but no test passed or failed in it: its state stays "ok", so it can merge, and it is no pass. */
  none_ran?: boolean;
  /** A run was stopped, or one failed and others did not run: "bad". */
  unfinished?: boolean;
  /** Beside `unfinished`: no folder's run failed (format.ts `didNotFinish`). Missing when one did, or from an older service. */
  none_failed?: boolean;
  /** The first failing test. */
  named?: string;
  /** When the run ended on this Mac ("14:31"). */
  at?: string;
  /** The branch it merges into, when that has commits the agent's copy lacks: the tests ran on the two together. */
  with?: string };
export type ReviewNote = { id: string; author: string; file: string; line: number; text: string };
export type ReviewData = {
  team: string;
  role: string;
  project: string;
  base: string;
  branch: string;
  tip: string;
  ahead: number;
  /** `test_changed`: a test that was there lost lines. */
  files: { path: string; add: number; del: number; binary: boolean; missing: boolean; test_changed?: boolean }[];
  diff: string;
  too_big: boolean;
  /** Git could not make the diff, so `diff` is empty and `files` may be: not a branch without changes. */
  unread?: boolean;
  checks: ReviewCheck[];
  notes: ReviewNote[];
  agent: { live: boolean; working: boolean; address: string | null };
  /** B1: whether the tests that fail also fail on main, by running them there: the ones the agent said so of, else the
   *  ones that failed. Null when neither is known. Merge stays off while it is `pending`. */
  claim_check?: ClaimCheck | null;
  /** B1: the project folder's uncommitted edits (and untracked files the merge would write). Merge stays on, and asks
   *  to commit them first. Edits saved for the team and unchanged since are not among them: the merge commits those first. */
  uncommitted?: string[];
  /** Those of `uncommitted` git ignores: Merge refuses them. */
  ignored?: string[];
  /** Files with edits the person saved for the team and has not committed on the base: a pull request publishes them. */
  saved?: string[];
  /** The agent works in a container: a discard can't keep its unsaved edits. */
  container?: boolean;
  /** Files the merge would conflict in. */
  conflicts?: string[];
  /** What to do about the agent's uncommitted edits. `ask`: it runs, or is in a container; `commit`: it has stopped;
   *  `resolving` and `finish`: an unfinished merge, while it works and while it doesn't. Null does not mean clean: the
   *  `uncommitted` check decides whether Merge is off. */
  unsaved?: "ask" | "commit" | "finish" | "resolving" | null;
  /** The other branch its copy is on now; null on its own. */
  copy_on?: string | null;
  /** The reviewer that reads this change now. */
  reading?: string | null;
};
/** "Assieme is running test_retry_jitter on main": `tests` names them; `failing` counts the ones that fail on the branch.
 *  `covers`: proven that every test that failed on the branch is one of `tests` and fails on main too, so the card may
 *  merge. `others`: how many failed on the branch besides them, null when not known. `both`: how many of those that
 *  failed on the branch the agent named and are known to fail on main too. `same`: a mismatch whose one failed test is
 *  the one the agent named. When it named none, `tests` are the failed ones that fail on main too, and `same` says that
 *  none does. */
export type ClaimCheck = { state: "pending" | "matches" | "mismatch" | "cannot_tell"; tests: string[]; failing: number;
  covers?: boolean; others?: number | null; both?: number | null; same?: boolean };
/** `at`: the last commit's time in Unix seconds; `files`: the branch's files; `tests`: Assieme's run of its tip, if any,
 *  with `tested` as in `Headline` and `none_ran`, `unfinished` and `none_failed` as in `ReviewCheck`. */
export type ReviewWaiting = { machine?: string; team: string; project: string; role: string; branch: string; ahead: number; tip?: string; at?: number;
  files?: string[]; tests?: { state: "ok" | "bad"; passed: number | null; failed: number | null; on?: string;
    tested?: "together" | "earlier" | "conflict" | null; none_ran?: boolean | null; unfinished?: boolean | null; none_failed?: boolean | null } | null };
/** `undo_until` (B1): ISO, "You can undo it until tomorrow, 14:32." `committed`: the person's own edits the merge
 *  committed first; Undo reverses both. */
export type MergeResult = { role: string; base: string; problem: string | null; undo: string; preview_stopped?: boolean;
  undo_until?: string | null; committed?: string[] };
/** Lines of a file that both the person's uncommitted edits and the agent's work change; none for an image or a deletion. */
export type Clash = { file: string; lines: [number, number][] };
/** An undo of a merge: `kept`, the files whose newer edits it left in place, or `clashes`, which stopped it. */
export type UndoEdits = { kept?: string[]; clashes?: Clash[] };
/** B1: discard keeps the branch 24 h; `undo` is the Activity row that brings it back until `undo_until` (ISO). */
export type DiscardResult = { role: string; problem: string | null; unsaved?: string | null; undo?: string | null; undo_until?: string | null };

export const reviewWaiting = () => call<ReviewWaiting[]>("review.waiting");
/** `retest` tries a failed or impossible test run again; the screen asks for it when it opens. */
export const reviewGet = (team: string, role: string, retest = false) => call<ReviewData>("review.get", { team, role, retest, run_tests: true }, 60);
/** `commitEdits`: exactly the files `reviewFolderEdits` lists, committed on the base before the merge. Without
 *  them a merge that finds edits is refused. The project's own checks may take 15 minutes for the commit and again for the
 *  merge, after another agent's merge that takes as long: this waits a little longer than the service does. */
export const reviewMerge = (team: string, role: string, tip: string, force: boolean, commitEdits?: string[]) =>
  call<MergeResult>("review.merge", { team, role, tip, force, ...(commitEdits ? { commit_edits: commitEdits } : {}) }, 5530);
/** Where a merge with `commitEdits` is, and for how many seconds: `checks` only in a project with commit hooks, `merge`
 *  once the edits are committed, no step while another merge runs first. Null when none runs. */
export type MergeStep = { step: "checks" | "commit" | "merge" | null; seconds: number };
export const reviewMergeStep = (team: string, role: string) => call<MergeStep | null>("review.merge_step", { team, role });
/** Ends that merge before the edits are committed; refused after. `changed`: the files a check had changed by then. */
export const reviewMergeStop = (team: string, role: string) => call<{ changed: string[] }>("review.merge_stop", { team, role }, 30);
export const reviewUndo = (id: string) => call<{ role: string; base: string } & UndoEdits>("review.undo", { id }, 60);
export const reviewDiscard = (team: string, role: string, tip: string) =>
  call<DiscardResult>("review.discard", { team, role, tip }, 60);
/** The project folder's uncommitted edits, read right before a merge, which commits them first when the person agrees
 *  (`commitEdits`). `ignored`: those of `files` git ignores, which a merge never takes, also not with `commitEdits`.
 *  `clashes`: the lines of the others that the agent changed too. */
export const reviewFolderEdits = (team: string, role: string) =>
  call<{ files: string[]; ignored: string[]; clashes: Clash[] }>("review.folder_edits", { team, role });
/** Commits the edits a stopped agent left in its copy, for the person to review; `tip` is the new commit. */
export const reviewCommitUnsaved = (team: string, role: string, tip: string) =>
  call<{ tip: string }>("review.commit_unsaved", { team, role, tip }, 60);
/** Opens a file of the project folder in the person's editor. */
export const reviewShowLine = (team: string, path: string, line: number) => call<unknown>("review.show_line", { team, path, line });
/** Pushes the branch first, so it may take minutes on a slow connection. `base_pushed`: the branch the work started
 *  from, when origin lacked it and it was pushed too. Refused without `includeSaved` when it publishes `saved` files. */
export const reviewPullRequest = (team: string, role: string, tip: string, includeSaved = false) =>
  call<{ url: string | null; detail?: string; base?: string; base_pushed?: string | null }>("review.pull_request", { team, role, tip, include_saved: includeSaved }, 260);
/** A stopped agent starts again first, which takes up to a minute. */
export const reviewAsk = (team: string, role: string, text: string) =>
  call<{ restarted: boolean; waiting?: boolean }>("review.ask", { team, role, text }, 90);
/** Starts the merge of its base in the agent's copy and asks the agent to resolve the conflicts. `mine`: with the
 *  person's own uncommitted edits, which stay as they are. */
export const reviewResolve = (team: string, role: string, mine = false) =>
  call<{ restarted: boolean; waiting?: boolean }>("review.ask", { team, role, conflicts: true, ...(mine ? { mine } : {}) }, 90);
export const reviewNote = (team: string, role: string, note: string, action: "fix" | "ignore") =>
  call<{ ok: boolean; waiting?: boolean }>("review.note", { team, role, note, action }, 90);
/** The three views a check links to: a unified diff and the files it touches. */
export type ReviewView = { title: string; files: string[]; diff: string };
export const reviewConflicts = (team: string, role: string) => call<ReviewView>("review.conflicts", { team, role }, 60);
export const reviewCompare = (team: string, role: string, other: string) => call<ReviewView>("review.compare", { team, role, other }, 60);
export const reviewUnsaved = (team: string, role: string) => call<ReviewView>("review.unsaved", { team, role }, 60);
/** A test command Assieme can run without a shell, in `dir` of the agent's copy. */
export type TestCommand = { dir: string; argv: string[] };
/** The team's chosen test command, or the one its agents ran most today to offer. */
export const reviewTestCommand = (team: string) =>
  call<{ set: TestCommand | null; suggest: (TestCommand & { command: string; runs: number }) | null }>("review.test_command", { team });
export const reviewSetTestCommand = (team: string, command: string) =>
  call<{ set: TestCommand }>("review.set_test_command", { team, command });
/** "Run the tests now": the agent's own test command on its last commit, as it merges. */
export const reviewRunTests = (team: string, role: string, run: TestCommand) =>
  call<ReviewCheck>("review.run_tests", { team, role, dir: run.dir, argv: run.argv });
export const reviewEditor = (team: string, role: string, file: string, line?: number) =>
  call<{ ok: boolean }>("review.open_editor", { team, role, file, line });
/** Starts an agent that removes a merge whose Undo has ended (`ActivityRow.remove`). `role`: the new agent. */
export const reviewRemove = (id: string) => call<{ role: string }>("review.remove", { id }, 120);
export const openLink = (url: string) => openUrl(url);

// ---- The evidence note
/** The brain's evidence note on a finished agent (runtime/crates/assieme-brain/src/reviewer/note.rs). `state` and the
 *  facts' `state` are fixed keys the panel maps to its copy; `step` and `at` are filled where `row` is. */
export type Mark = "matches" | "mismatch" | "cannot_tell";
/** `command`: the first word of the cited call's command ("pytest"), null when the row is not a call. */
export type Cite = { row: number | null; file: string | null; line: number | null; step?: number; at?: string | null;
  command?: string | null };
/** `working_tree` and `shared_files` come only in a note from git alone; `with` names the other agent. */
export type Fact = { kind: "tests" | "outside_edits" | "skip_markers" | "working_tree" | "shared_files"; mark: Mark; state: string;
  more: number; text: { files: string[] }; cites: Cite[]; passed?: number; total?: number; run?: TestCommand; with?: string;
  /** The person marked it as wrong. */
  wrong?: boolean };
/** The agent's "already failing on main" claim is not one of these: `ClaimCheck` (B1) carries it. */
export type ClaimKind = "tests_pass" | "tests_added" | "builds" | "committed" | "file_changed" | "removed" | "lint_passes"
  | "working_tree_clean";
export type CheckedClaim = { claim: { kind: ClaimKind; sentence: number; path?: string | null }; mark: Mark; row: number | null;
  step?: number; at?: string | null; sentence_text: string; wrong?: boolean };
export type ReviewerNote = {
  state: "ready" | "working" | "not_found" | "in_container" | "moved";
  session: { started: string | null } | null;
  facts: Fact[];
  claims: CheckedClaim[] | null;
  claims_state: "pending" | "ready" | "off" | "choose" | "skipped";
  /** The team's machine when it isn't this Mac: "this Mac" in `source` is that machine. */
  machine?: string;
  reason: "cap" | "plan_limit" | "failed" | "unreachable" | "invalid" | null;
  source: string | null;
  /** The Claude plan's daily limit of checks. */
  cap: number;
  /** A `not_found` note: why the steps are missing, and since when ("13:02") for `no_log`. */
  missing?: { why: "no_log" | "no_edits" | "copy_gone"; since: string | null };
  /** The agent's closing message: its row, and when it was sent (null when its log has no time for it). */
  message?: { row: number; at: string | null } | null;
};
/** The finished card's first line, from the evidence (reviewer/note.rs `headline`). */
/** `claim_check` (B1): the same check as `ReviewData.claim_check`, for the finished card. */
export type Headline = { tip: string; committed: string; uncommitted: boolean; lint: boolean;
  tests: { by: "assieme" | "agent"; state: "passed" | "failed"; passed: number | null; total: number | null;
    /** As in `ReviewCheck`: the branch the tests ran together with. */
    with?: string;
    /** Missing when the test program printed no count. */
    skipped?: number;
    /** As in `ReviewCheck`. */
    none_ran?: boolean;
    none_failed?: boolean;
    tested?: "together" | "earlier" | "conflict" } | null;
  /** `tests` is null because Assieme could not run them, as without a test command: no result will come by itself. */
  not_run?: boolean;
  claim_check?: ClaimCheck | null;
  /** The starting branch, or a full commit id when that branch is gone. */
  base?: string;
  /** What Assieme could not check, in order; missing from an older service. */
  unchecked?: ("tests" | "combined" | "skipped" | "changes")[] };
export const reviewerHeadline = (team: string, role: string) => call<Headline>("reviewer.headline", { team, role });
export type ReviewerSource = { kind: "claude" } | { kind: "server"; base: string; model: string } | { kind: "paired"; model: string };
/** The agent's message, whole, for a row that is one (`title: "message"`); `{}` for any other row that is not a call. */
export type ReviewerStep = { title?: string; command?: string; at?: string | null; output?: string };
/** `retry` asks again after a check that failed or found the model server not answering. */
export const reviewerNote = (team: string, role: string, tip: string, retry = false) =>
  call<ReviewerNote>("reviewer.note", { team, role, tip, retry });
export const reviewerStep = (team: string, role: string, tip: string, row: number) =>
  call<ReviewerStep>("reviewer.step", { team, role, tip, row });
export const reviewerWrong = (team: string, role: string, tip: string, line: Fact["kind"] | ClaimKind, mark: Mark, row: number | null, undo = false) =>
  call<Record<string, never>>("reviewer.wrong", { team, role, tip, line, mark, row, ...(undo ? { undo } : {}) });
// The team says whose service answers: a team on another machine is checked there, with that machine's own choice.
/** Probes model servers on that machine and the paired computer, so it can take a few seconds. */
export const reviewerSources = (team: string) => call<{ sources: ReviewerSource[] }>("reviewer.sources", { team }, 30);
/** `{kind: "none"}` turns claim checks off. */
export const reviewerChoose = (team: string, source: ReviewerSource | { kind: "none" }) =>
  call<{ source: ReviewerSource }>("reviewer.choose", { team, source });
/** Asks a computer's model server for its models. With `model` it also saves the pairing on this Mac and uses that model. */
export const reviewerPair = (address: string, key: string, model?: string) =>
  call<{ models: string[]; warning: string | null }>("reviewer.pair", { address, key, ...(model ? { model } : {}) }, 30);
export const reviewerLater = (team: string) => call<Record<string, never>>("reviewer.later", { team });

// ---- Previews
/** One agent's live preview: its dev server in its worktree. `needs_command` asks the person how the project starts. */
export type Preview = {
  team: string;
  role: string;
  project: string;
  state: "starting" | "running" | "failed" | "needs_command" | "confirm";
  command?: string;
  url?: string | null;
  port?: number | null;
  reason?: string;
  output?: string;
  /** Seconds since it began to start. */
  for_s?: number;
  fix?: "install" | "retry" | "command" | null;
  /** The install command "Install and try again" runs, named on screen because it downloads. */
  install?: string | null;
  /** For `confirm`: each command with the package scripts it runs (their content, and whether the branch changed them),
   *  the names of the changed ones, and what to send back to run it. */
  steps?: { line: string; scripts: { name: string; runs: string; changed: boolean }[] }[];
  changed?: string[];
  fingerprint?: string;
};
export const previewList = () => call<Preview[]>("preview.list");
export const previewStart = (team: string, role: string, command: string | null = null, install = false,
  confirm: string | null = null) => call<Preview>("preview.start", { team, role, command, install, confirm }, 60);
export const previewStop = (team: string, role: string) => call<{ stopped: boolean }>("preview.stop", { team, role }, 30);

// ---- Board
export type BoardStatus = "todo" | "doing" | "review" | "done";
export type BoardCard = {
  id: string;
  title: string;
  role: string | null;
  status: BoardStatus;
  /** "you", or the agent that made the card. */
  by: string;
  /** The notes of whoever made the card. */
  note: string;
  /** The latest line from its agent, or from Assieme. */
  said: string;
  needs_you: boolean;
  /** The team's own first task. */
  own?: boolean;
  /** Finished and taken off the board; it still counts as done. */
  cleared?: boolean;
  moved_s: number;
  /** Doing: what its agent is up to right now. */
  agent?: Pick<Pane, "role" | "state" | "since_s" | "detail" | "fix" | "reachable"> & Partial<Pick<Pane, "key" | "asks_permission">> | null;
  /** Review: what the brain knows about its agent's branch; null when there is none. */
  branch?: { ahead: number; files: number; add: number; del: number; tests: Pick<ReviewCheck, "state" | "text" | "passed" | "failed"> | null; notes: string[] } | null;
};
export type BoardData = { team: string; title: string; cards: BoardCard[]; spend: TeamMap["spend"]; spend_ready?: boolean };
/** A Review card reads its branch from git, which can be slow on a large repository. */
export const boardGet = (team: string) => call<BoardData>("board.get", { team }, 60);
/** What happened when the Board told an agent. The middle four are held and arrive later: once the person sends or
 *  clears their text, answers its question, or lets it carry on, or once it has its brief. "nobody": the change tells
 *  no agent. */
export type Told = "now" | "unsent_text" | "question" | "paused" | "brief" | "no_brief" | "not_running" | "nobody";
/** New task; with notes the brain tells the agent, which can take longer. `finding`: the one this task fixes. */
export const boardAdd = (team: string, title: string, role: string | null, note?: string, finding?: number) =>
  call<{ card: BoardCard; told: Told }>("board.add",
    { team, title, role, ...(note && { note }), ...(finding !== undefined && { finding }) }, note ? 40 : undefined);

/** Give it to…: null takes the card back to nobody. */
export const boardAssign = (team: string, id: string, role: string | null) => call<BoardCard & { told: Told }>("board.assign", { team, id, role }, 40);
export const boardEdit = (team: string, id: string, change: { title?: string; note?: string }) => call<BoardCard>("board.edit", { team, id, ...change });
/** Move, and when moved to Done by the person, tell its agent; `told` says what happened. */
export const boardMoveTell = (team: string, id: string, status: BoardStatus) => call<BoardCard & { told: Told }>("board.move", { team, id, status }, 40);
/** Undo the person's last change to a card, within 30 s (the toast's Undo); a card taken out of Done is told. */
export const boardUndo = (team: string, id: string) => call<BoardCard & { told: Told }>("board.undo", { team, id }, 40);
/** B1: its agent is told and stops the task ("builder-1 stops this task. Its edits stay in its copy."); `told` says so. */
export const boardRemove = (team: string, id: string) => call<{ ok: boolean; told: Told }>("board.remove", { team, id }, 40);

// ---- Findings
export type Priority = "high" | "medium" | "low";
export type CheckResult = "confirmed" | "not_reproduced" | "fixed" | "not_fixed";
export type FindingCheck = { by: string; result: CheckResult; evidence: string; at_ms: number };
/** The Board card that fixes a finding. */
export type FindingTask = {
  id: string; status: BoardStatus; role: string | null; told: Told; told_ms: number | null;
  /** When it entered Review or Done. */
  finished_ms: number | null;
  /** When the person moved it to Done, which closes the finding. */
  closed_ms: number | null;
  /** The fix reached the main branch. */
  merged?: boolean;
  /** When the person discarded the fix, which opens the finding again. */
  discarded_ms?: number | null;
};
/** A problem an agent reported. Its texts are the agents' own: show them as text only. Not the rows of
 *  "Improve this team", which are `Finding`. */
export type TeamFinding = {
  id: number; title: string; priority: Priority; file: string; line: number; explanation: string;
  code: { from: number; lines: string[] } | null;
  by: string;
  /** A running agent whose copy has the file, for "Open in editor": the finder first. */
  address: string | null;
  at_ms: number; checks: FindingCheck[]; task: FindingTask | null; state: "open" | "fixed" | "ignored";
  /** Open and without a task: the running agent to fix it; null when none can edit files. */
  fixer: string | null;
};
/** `files_changed` is null while an agent works, and when a copy can't be read. */
export type FindingsData = { findings: TeamFinding[]; files_changed: boolean | null };
/** The command an agent ran before its check. */
export type FindingStep = { step: number; at: string; program: string; title: string; command: string; output: string };
/** A finding as the New task panel starts with it, on its `fixer`. */
export type TaskDraft = { finding: number; title: string; notes: string; fixer: string | null; confirmedBy: string | null };
export const findingsList = (team: string) => call<FindingsData>("findings.list", { team }, 60);
/** `on` false is Undo. */
export const findingIgnore = (team: string, id: number, on: boolean) => call<{ ok: boolean }>("findings.ignore", { team, id, on });
/** `check` is the check's place in `checks`; null when no step was recorded for it. */
export const findingStep = (team: string, id: number, check: number) => call<FindingStep | null>("findings.step", { team, id, check });

// ---- Scheduled runs
/** Scheduled runs (Paper "v2 — Settings: scheduled runs"). `every` is a day or week time, or every n hours. */
export type Every = { kind: "day"; at: string } | { kind: "week"; day: number; at: string } | { kind: "hours" | "minutes"; n: number };
export type Schedule = {
  id: string; name: string; team: string; project: string; project_name: string; preset: string; preset_label: string; who: string;
  task: string; every: Every; when: string; paused: boolean; state: "running" | "paused" | "waiting";
  result: "running" | "started" | "finished" | "ended" | "stopped" | "failed" | null; line: string; note: string | null;
  next: string; review_role: string | null;
  /** B3: the inline one-agent team, when the run uses one instead of a saved team. */
  inline?: InlineTeam | null;
  /** The running team is paused at a daily limit. */
  limit?: boolean;
};
export type ScheduleTeam = { id: string; label: string; who: string };
/** B3: an inline one-agent team (`preset` ""): builder, its coding agent, model (null: default), level and daily limit
 *  in tokens (null: none). */
export type InlineTeam = { role: string; agent: AgentKind; model: string | null; level: Level; daily_limit: number | null;
  /** Its runs work in a container, as new teams do (Settings › Teams). */
  container?: boolean };
export type ScheduleForm = { id?: string; name: string; project: string; preset: string; task: string; every: Every; inline?: InlineTeam | null };
/** `teams` also lists the team choices, which reads every preset: ask for it when a sheet opens, not on every poll. */
export const scheduleList = (teams = false) => call<{ schedules: Schedule[]; teams?: ScheduleTeam[] }>("schedule.list", { teams });
/** Saving checks the folder and the team, so it can take a moment on a large project. */
export const scheduleSave = (form: ScheduleForm) =>
  call<Schedule[]>("schedule.save", form, 60);
export const schedulePause = (id: string, paused: boolean) => call<Schedule[]>("schedule.pause", { id, paused });
export const scheduleRemove = (id: string) => call<Schedule[]>("schedule.remove", { id });
/** The person looked at the failed runs: the mark goes away. */
export const scheduleSeen = () => call<{ ok: boolean }>("schedule.seen");
export const scheduleStop = (id: string) => call<Schedule[]>("schedule.stop", { id });
/** Try again now starts the team, which creates its worktrees first. */
export const scheduleRunNow = (id: string) =>
  call<Schedule[]>("schedule.run_now", { id }, 120);

// ---- Setup
export type SetupStatus = { git: boolean; agents: Partial<Record<AgentKind, { installed: boolean; signed_in: boolean; connected?: boolean; connect_command?: string }>> };
export type SetupCommands = Record<AgentKind, { name: string; install: string; signin: string; status: string }>;
// The brain answers status in about 5 s, under the 20 s default call timeout.
export const setupStatus = () => call<SetupStatus>("setup.status");
export const setupCommands = () => call<SetupCommands>("setup.commands");
export const installTools = () => call<{ ok: boolean }>("setup.install_tools");
export const installAgent = (agent: AgentKind) => call<{ address: string }>("setup.install_agent", { agent });
export const signinAgent = (agent: AgentKind) => call<{ address: string }>("setup.signin_agent", { agent });

/** A sign-in terminal's outcome, from the tool's own status command. */
export type SigninOutcome = {
  state: "waiting" | "signed_in" | "cancelled" | "timed_out" | "no_plan" | "failed";
  email: string | null; detail: string;
};
export const signinOutcome = (agent: AgentKind, address: string) => call<SigninOutcome>("setup.signin_outcome", { agent, address });
export const terminalState = (address: string) => call<"running" | "finished">("setup.terminal_state", { address });
export const installStop = (address: string) => call<{ ok: boolean }>("setup.install_stop", { address });
/** B4: "Downloading Claude Code 38 of 61 MB, about 30 s left". `done`/`total` in bytes, null until known; `eta_s` null
 *  when it can't tell. */
export type InstallProgress = { done: number | null; total: number | null; eta_s: number | null };
export const installProgress = (address: string) => call<InstallProgress>("setup.install_progress", { address });
/** Installs Assieme's plugin into Antigravity, in a setup terminal; only after the person clicks Connect. */
export const connectAntigravity = () => call<{ address: string }>("setup.connect_antigravity");
/** The container tool on this Mac, whether it runs, and whether this kind's container is built. */
export type ContainerState = { tool: "docker" | "container" | null; running: boolean; image_ready: boolean };
export const containerStatus = (agent: AgentKind) => call<ContainerState>("container.status", { agent });
export const containerBuild = (agent: AgentKind) => call<{ address: string }>("container.build", { agent });
export const containerOpen = () => call<{ ok: boolean }>("container.open");
/** Listing and saving walk the whole folder, so they get the long timeout. */
export type FolderPreview = { files: number; sample: string[]; left_out: string[]; empty: boolean; first: boolean;
  /** The entries of `left_out` that look private, such as `.env`; absent from an older service. */
  private?: string[] };
export const folderPreview = (path: string) => call<FolderPreview>("setup.folder_preview", { project: path }, 120);
/** B3: commits on the branch `assieme/start`, never the current one; `team.start` bases the copies on it. `branch` names
 *  it, absent from an older service. `without`: unsaved files left out of it. `leaveOut`: all of them, so new copies
 *  start from the last saved version. */
export type FolderSaveHow = { without?: string[]; leaveOut?: boolean };
export const saveParams = ({ without, leaveOut }: FolderSaveHow = {}) => ({ ...(without && { without }), ...(leaveOut && { leave_out: true }) });
export const folderSave = (path: string, how?: FolderSaveHow) =>
  call<{ ok: boolean; branch?: string }>("setup.folder_save", { project: path, ...saveParams(how) }, 120);
export const folderCreate = (path: string) => call<{ path: string }>("setup.folder_create", { path }, 120);

// ---- Settings
/** Fix modes gain Off (settings.set "fixes.<kind>" to "off"). */
export type FixMode = "ask" | "auto" | "off";
export type Settings = {
  fixes: Record<"nudge" | "compact" | "quiet", FixMode>;
  /** True until the person closes the notice about automatic fixes; absent from an older service. */
  fixes_notice?: boolean;
  practices: Record<string, boolean>;
  notify: { needs_you: boolean; stalls: boolean; finished: boolean };
  show_commands: boolean;
  /** Claude Code and Codex sessions started outside Assieme show as teams (Settings › Teams). */
  show_found_teams?: boolean;
  groups: Record<string, string>;
  first_run_done: boolean;
  /** What the fixes act on: minutes of quiet (5–120), and memory full as a share (0.5–0.95). */
  thresholds?: { quiet_minutes: number; memory_full: number };
  keep_awake?: boolean;
  /** Full test runs and builds at once on this Mac; 0 is no limit, absent is one. */
  heavy_jobs?: 0 | 1 | 2;
  defaults?: TeamDefaults;
  /** The person's own lines for new agents of each role; a role without them gets Assieme's. */
  lines?: Record<string, Lines>;
  /** "ladder" (the current rules) or "today" (the earlier rule), for suggestions to agents and for notifications. */
  ladder?: { nudges: "ladder" | "today"; attention: "ladder" | "today" };
  /** The This Mac menu's order: loose teams and folders of teams, each folder open or closed. Absent until set. */
  folders?: FolderEntry[];
  /** B3: agents still to get the latest change of their instructions, at their next task ("Waiting: 4 agents get your latest change"). */
  practices_pending?: number;
  /** B4, Getting started: the ticked rows, in the order they were ticked. The runtime ticks "steer" itself when a team is
   *  steered from Claude Code; the app ticks the rest with `setSetting("getting_started_done", …)`. */
  getting_started_done?: GettingStartedStep[];
  /** B4: Hide; Help › Getting started sets it back to false. */
  getting_started_hidden?: boolean;
  /** Who checks agents' claims, the Claude plan's checks a day, and until when the question stays away. */
  reviewer?: { source: ReviewerSource | { kind: "none" }; plan_cap: number; not_now_until?: string };
};
export type GettingStartedStep = "first_team" | "review" | "board" | "rules" | "steer" | "agent_window" | "folders";
export type FolderEntry = { team: string } | { folder: string; open: boolean; teams: string[] };
export const getSettings = () => call<Settings>("settings.get");
export const setSetting = (key: string, value: unknown) => call<Settings>("settings.set", { key, value });
/** Keep the Mac awake while a team runs. */
export const keepAwake = (on: boolean) => setSetting("keep_awake", on);
/** Settings › Teams: what a new team starts with. */
/** `daily_limit` (B3): tokens a day for each new team, applied by `team.start`; null: none. */
export type TeamDefaults = { agent: AgentKind | null; model: string | null; level: Level | null; container: boolean;
  daily_limit?: number | null };
export const setTeamDefaults = (d: TeamDefaults) => setSetting("defaults", d);
/** `team`: the pair's own team; null when no team Assieme knows works there. */
export type QuietPair = { from_cwd: string; to_cwd: string; label: string; saved: number | null; team?: string | null };
export const quietPairs = (team: string | null) =>
  call<{ pairs: QuietPair[]; agents: { role: string; cwd: string }[]; held: number }>("quiet.pairs", { team });
export const quietSet = (a: { from_cwd: string; to_cwd: string; label: string; on: boolean }) =>
  call<{ ok: boolean }>("quiet.set", a);
export const setGroups = (groups: Record<string, string>) => call<Settings>("groups.set", { groups });

/** Step 18a: Assieme in each app, as that app expects (a plugin, or the Claude app's connector). */
export type AssistantApp = { app: "claude-code" | "claude-app" | "codex"; label: string; kind: string; available: boolean;
  installed: boolean; outdated?: boolean; problem?: string | null };
export type Assistants = { apps: AssistantApp[] };
/** These run each app's own command, which can take several seconds apiece. */
export const assistantsStatus = () => call<Assistants>("assistants.status", {}, 60);
export const assistantsInstall = (app: AssistantApp["app"]) =>
  call<Assistants>("assistants.install", { app }, 180);
export const assistantsRemove = (app: AssistantApp["app"]) =>
  call<Assistants>("assistants.remove", { app }, 120);
const icons = new Map<string, Promise<string | null>>();
/** The installed app's own icon, as an object URL; null when the app is not on this Mac. Asked once for each app. */
export const appIcon = (app: AssistantApp["app"]) => {
  const known = icons.get(app);
  if (known) return known;
  const asked = invoke<ArrayBuffer>("app_icon", { app })
    .then((png) => (png.byteLength ? URL.createObjectURL(new Blob([png], { type: "image/png" })) : null), () => null);
  icons.set(app, asked);
  return asked;
};
/** Command line tools: the `assieme` launcher on PATH. "moved": installed for an app that has since moved. */
export type CliStatus = { state: "missing" | "installed" | "moved"; path: string | null };
export const cliStatus = () => invoke<CliStatus>("cli_status");
export const cliInstall = () => invoke<CliStatus>("cli_install");
export const cliRemove = () => invoke<CliStatus>("cli_remove");

// ---- The app, its windows and the menu bar
export type MenuButton = { id: string; label: string; kind: PaneButton["kind"]; recommended?: boolean };
export type MenuItem = { role: string; state: Pane["state"]; since_s: number | null; text: string; says: string; fix: string | null; buttons: MenuButton[]; failed?: string | null };
export type MenuTeam = { name: string; where: string; need: number; items: MenuItem[]; review?: number; // review: agents with a change to review
  /** How many agents work now. */
  working?: number };
export type MenuState = { count: number; teams: MenuTeam[]; spend_tokens: number | null; auto_fixes: number; paused_until: string | null;
  limits?: Record<string, Limit> };

export const menuState = () => call<MenuState>("menu.state");
export const onMenuState = (run: (m: MenuState | null) => void) => listen<MenuState | null>("menu-state", (e) => run(e.payload));
export const onMenuOpened = (run: () => void) => listen("menu-opened", run);
export const menuFit = (height: number) => invoke<void>("menu_fit", { height });
/** The menu bar panel closes itself (Escape). */
export const menuHide = () => getCurrentWindow().hide();

/** An app event meant for this window alone: `listen` would also hear what is sent to every other window. */
const mine: typeof listen = (event, run) => getCurrentWebviewWindow().listen(event, run);

export type OpenRequest = { team: string; role: string | null; view: "terminals" | "review" | null };
/** Bring the main window forward, on this agent if one is given. Closes the menu bar panel. */
export const windowOpen = (a: Partial<OpenRequest> = {}) => invoke<void>("window_open", a);
/** Another team window, on this team, or the one Assieme would pick at launch (File › New Window). */
export const windowNew = (team?: string) => invoke<void>("window_new", { team: team ?? null });
/** This window now shows this team: its title follows, and notifications for the team come here. */
export const windowShows = (team: string | null) => invoke<void>("window_shows", { team });
/** Brings forward this agent's own window, or opens one. */
export const agentWindow = (team: string, role: string) => invoke<void>("agent_window", { team, role });
/** During a drag out of the list: opens or shows the agent's window and puts it under the pointer. One call at a time. */
export const agentDrag = (team: string, role: string) => invoke<void>("agent_drag", { team, role });
/** The drag ends: `keep` brings its window forward; otherwise a window it made goes, and one it moved goes back. */
export const agentDrop = (keep: boolean) => invoke<void>("agent_drop", { keep });
/** Closes the window this page is in. */
export const windowClose = () => getCurrentWindow().close();
/** While this listens, ⌘W and the close button only ask: the window stays until `windowDestroy`. */
export const onWindowClose = (run: () => void) => mine("tauri://close-requested", () => run());
export const windowDestroy = () => getCurrentWindow().destroy();
/** True for the team window used last: an assistant's draft opens there only. */
export const windowIsCurrent = () => invoke<boolean>("window_is_current");
/** The menu bar or a notification asks a window to show an agent. */
export const onOpen = (run: (r: OpenRequest) => void) => mine<OpenRequest>("assieme-open", (e) => run(e.payload));
/** Settings… (⌘,) in the app menu. */
export const onOpenSettings = (run: (section?: "schedules") => void) =>
  mine("assieme-settings", (e) => run(e.payload === "schedules" ? e.payload : undefined));
/** New Team (⌘N) in the File menu. */
export const onNewTeam = (run: () => void) => mine("assieme-new-team", () => run());
/** This page listens for the events above: a session's request to open a view can come to it now. */
export const pageReady = () => invoke<void>("page_ready");
/** Command Palette (⌘K) in the View menu. */
export const onPalette = (run: () => void) => mine("assieme-palette", () => run());
/** Stop Team… (⌘.) and Stop All Teams… in the File menu; `stopMenu` says which of them can be chosen now. */
export const onStopTeam = (run: () => void) => mine("assieme-stop-team", () => run());
export const onStopAll = (run: () => void) => mine("assieme-stop-all", () => run());
export const stopMenu = (team: boolean, all: boolean) => invoke<void>("stop_menu", { team, all });
export const notificationsPause = () => call<MenuState>("notifications.pause");
export const notificationsResume = () => call<MenuState>("notifications.resume");
export const notificationsOff = () => invoke<boolean>("notifications_off");
export const notificationsAsk = () => invoke<boolean>("notifications_ask");
export const notificationSettingsOpen = () => invoke<void>("notification_settings_open");
export const loginItemsOpen = () => invoke<void>("login_items_open");

/** The quit question is drawn in the panel's own window: `open` makes the window sheet-sized, false hides the panel. */
export const quitSheet = (open: boolean, beside = false) => invoke<void>("quit_sheet", { open, beside });
/** The team of each agent running on this Mac. */
export const quitCheck = () => invoke<string[]>("quit_check");
/** Quit the app; `stop` also stops the agents on this Mac and Assieme's background service. */
export const quitApp = (stop: boolean) => invoke<void>("quit", { stop });
/** A quit from the Dock or the app switcher: the panel asks first, as Quit Assieme… does. */
export const onQuitAsk = (run: () => void) => listen("quit-ask", () => run());

// ---- The background service
export const serviceRunning = () => invoke<boolean>("service_running");
export const serviceInstall = () => invoke<void>("service_install");
export const serviceInstalling = () => invoke<boolean>("service_installing");
/** The background service while it sets up or after it failed: steps, its last log lines. */
/** `cause` (B4): "login_items_off" when macOS turned Assieme off in System Settings › General › Login Items. */
export type ServiceDetails = { state: "setting_up" | "running" | "stopped" | "failed"; reason: string | null; steps: string[]; log: string;
  cause?: "login_items_off" | null };
export const serviceDetails = () => invoke<ServiceDetails>("service_details");
/** Text for Copy diagnostics: versions, service state and recent log, no file contents. */
export const diagnostics = () => invoke<string>("diagnostics");
export const appMisplaced = () => invoke<boolean>("app_misplaced");
export const appMove = () => invoke<void>("app_move");

// ---- Remote machines (B4; the older machine calls are in remote.ts)
/** `remote.test` with result `new_host_key` or `host_key_changed` also carries the host's key (B4): "ED25519 key
 *  fingerprint" and its SHA256 line, and the address it answered on ("build-server (10.0.4.12)"). */
export type HostKey = { type: string; fingerprint: string; address: string | null };
export const remoteTestKey = (target: string) =>
  call<import("./remote").TestResult & { key?: HostKey | null }>("remote.test", { target }, 60);
/** "Trust and connect": saves the key in ~/.ssh/known_hosts, only if it still matches `fingerprint`. */
export const remoteTrustHost = (target: string, fingerprint: string) =>
  call<{ ok: boolean }>("remote.trust_host", { target, fingerprint }, 30);
/** "Installing Assieme's background service · 40%": the remote install's progress. */
export const remoteInstallProgress = (target: string) => call<InstallProgress>("remote.install_progress", { target });
/** "Stop and remove the install": stops a remote install and removes what it put in ~/.local/bin there. */
export const remoteInstallStop = (target: string) => call<{ ok: boolean }>("remote.install_stop", { target }, 60);

// ---- Updates (Tauri commands and menu events; the Updates session implements them in lib.rs)
/** One update state for the app: found, downloaded quietly, installed at restart or quit. `version` is the new one,
 *  `current` this app's; `checked_at` ISO. */
export type UpdateState = {
  state: "idle" | "checking" | "downloading" | "ready" | "latest" | "failed";
  version: string | null; current: string; checked_at: string | null; error?: string | null;
};
export const updateState = () => invoke<UpdateState>("update_state");
/** Check for updates…: answers with the state once the check (and a quiet download) has begun. */
export const updateCheck = () => invoke<UpdateState>("update_check");
/** Restart to update: installs the downloaded update and restarts Assieme; agents keep running. */
export const updateRestart = () => invoke<void>("update_restart");
/** Every change of the update state, in every window. */
export const onUpdateState = (run: (s: UpdateState) => void) => listen<UpdateState>("update-state", (e) => run(e.payload));
/** What's new: GitHub releases of MoatCast/assieme, newest first; `date` ISO; `notes` markdown; `installed` marks the
 *  running version. */
export type Release = { version: string; date: string; notes: string; installed: boolean };
export const releaseNotes = () => invoke<{ releases: Release[] }>("release_notes");
/** Assieme › What's New in Assieme and Help › What's New. */
export const onWhatsNew = (run: () => void) => mine("assieme-whats-new", () => run());
/** Help › Getting started: shows the Getting started card again. */
export const onGettingStarted = (run: () => void) => mine("assieme-getting-started", () => run());
