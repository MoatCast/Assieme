// The only module that talks to Tauri. Screens import this; switching to another shell rewrites only this file
// and the native bridge behind it.
import { Channel, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { ask, open, save } from "@tauri-apps/plugin-dialog";
import { openUrl } from "@tauri-apps/plugin-opener";
import { kindName } from "./kinds";

export type Agent = {
  agent: string;
  source: string;
  state: string;
  detail: string;
  seconds: number | null;
  herdr: string | null;
  cwd: string | null;
  herdr_address: string | null;
  group?: string;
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
  clis: Partial<Record<AgentKind, boolean>> & { asm: boolean; hc: boolean; herdr: boolean };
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
};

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
  rules?: Rule[];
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
};

/** Step 32: one skill, plugin, extension or MCP server an agent kind has installed. Names only, never its settings. */
export type ToolItem = { id: string; type: "server" | "plugin" | "skill" | "extension"; name: string; description: string;
  locked: boolean; why: string };
export type ToolChoice = { tools_off: string[]; tools_new: boolean };

export type Level = "safe" | "read-only" | "trusted";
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
/** One rule of a practice group: `text` is what agents are told. Its `id` is its switch's key. */
export type PracticeRule = { id: string; title: string; detail: string; note?: string; text: string };
export type PracticeGroup = { id: string; title: string; summary: string; detail: string; rules: PracticeRule[] };
/** A preset for bigger teams: off unless its key is true. */
export type BiggerPreset = { id: string; title: string; summary: string; detail: string };
export type Practices = { groups: PracticeGroup[]; basics: { title: string; detail: string }[]; bigger: BiggerPreset[] };
export type Starting = {
  team: string;
  project: string;
  done: boolean;
  error: string | null;
  roles: { role: string; state: string; detail: string }[];
};
/** A team brought over from another tool (step 30) also carries its scripts, the ones the person said yes to, its
 *  task cards and where it came from. */
export type TeamForm = {
  project: string; task: string; roles: RoleDraft[]; practices: Record<string, boolean>;
  scripts?: Partial<Record<ScriptKind, string>>; allow_scripts?: ScriptKind[];
  cards?: { title: string; status: string; role: string | null }[]; origin?: { tool: string; label: string };
};
export type ScriptKind = "setup" | "run" | "archive";
export type Suggestion = { roles: RoleDraft[]; why: string };
/** One kind of thing an import from herdr couldn't carry over, and the agents it is about. */
export type ImportNote = { text: string; agents: string[] };
/** from "herdr" or "bringover": an import, with what didn't carry over and, for a team still running in the other
 *  tool, its name (herdr) or the sentence to show (bringover). tool and label: where a brought-over team came from. */
export type TeamDraft = TeamForm & {
  id: string; why: string; from?: "herdr" | "bringover"; notes?: ImportNote[]; running?: string | null;
  tool?: string; label?: string;
};
export type HerdrTeam = { id: string; label: string; where: string; agents: number; running: boolean };
/** Step 30: one row of "Bring your team over": a project from one tool. */
export type BringOverProject = { id: string; tool: string; label: string; summary: string; count: number; running: string | null };
export type BringOverFound = { projects: BringOverProject[]; unreadable: string[]; problems: string[]; looked_for: string[] };
export type BringOverWorkspaces = {
  label: string; tool: string;
  rows: { name: string; branch: string; ticked: boolean; becomes: string; note: string }[];
  scripts: { which: ScriptKind; line: string; becomes: string }[];
};

export type TerminalHandle = {
  input(text: string): Promise<unknown>;
  resize(cols: number, rows: number): Promise<unknown>;
  close(): Promise<unknown>;
};

const brain = <T>(method: string, params: object = {}) => invoke<T>("brain_call", { method, params });

export const snapshot = () => brain<Snapshot>("brain.snapshot");
/** Hands over the draft and removes it from the brain: it opens once. */
export const takeDraft = (id: string) => brain<TeamDraft | null>("draft.take", { id });
/** setup, tools and too_large say which kind of problem `reason` is; uncommitted counts what Save them first would commit. */
/** running_team: a team already running in this project; New team can't start another beside it. */
export type ProjectCheck = { ok: boolean; reason?: string; setup?: boolean; tools?: boolean; too_large?: boolean; uncommitted?: number;
  running_team?: string | null };
export const checkProject = (path: string) => brain<ProjectCheck>("project.check", { path });
export const teamPresets = () =>
  brain<{ presets: Preset[]; practices: Practices; last: Preset | null; models: ModelOptions; practice_defaults?: Record<string, boolean>;
    kinds?: Record<string, KindInfo>; permissions?: PermissionTable; recent?: string[] }>("team.presets");
/** Start creates a git worktree per agent before it answers, which can take a while on a large repository. */
export const startTeam = (form: TeamForm) =>
  invoke<{ team: string }>("brain_call", { method: "team.start", params: form, timeoutS: 120 });
/** Help me choose runs the person's own agent, so it may take minutes. */
export const suggestTeam = (a: { project: string; size: string; review: string; budget: string; task?: string }) =>
  invoke<Suggestion>("brain_call", { method: "team.suggest", params: a, timeoutS: 180 });

/** Improve this brief: the person's own agent rewrites it, read-only in the project. Nothing is saved. */
export const improveBrief = (project: string, role: RoleDraft) =>
  invoke<{ brief: string }>("brain_call", { method: "team.improve_brief", params: { project, role }, timeoutS: 180 });
/** Add a rule: plain words to a rule on the program run, shown before it is added. Nothing is saved. */
export const ruleDraft = (project: string, words: string) =>
  invoke<Rule>("brain_call", { method: "team.rule_draft", params: { project, words }, timeoutS: 130 });

/** herdr teams on this Mac that can be imported, and one of them (or `script:<path>`) as a New team draft. */
/** unreadable: herdr is running but couldn't be read, in words; null when it was read or isn't running. */
export const herdrFind = () => brain<{ teams: HerdrTeam[]; unreadable?: string | null }>("herdr.find");
export const herdrImport = (source: string) => brain<TeamDraft>("herdr.import", { source });
/** Step 30: agent work from other tools on this Mac; `folder` is a project the person chose. */
export const bringOverFind = (folder?: string) =>
  invoke<BringOverFound>("brain_call", { method: "bringover.find", params: folder ? { folder } : {}, timeoutS: 60 });
export const bringOverWorkspaces = (id: string) => brain<BringOverWorkspaces>("bringover.workspaces", { id });
export const bringOverImport = (id: string, ticked: string[]) => brain<TeamDraft>("bringover.import", { id, ticked });

/** The app's own dialog: `window.confirm` shows nothing in its web view, so it would replace without asking. */
export const confirmDiscard = () =>
  ask("Discard this new team?", { title: "New team", kind: "warning", okLabel: "Discard", cancelLabel: "Keep setting up" });
/** The quit question is drawn in the panel's own window: `open` makes the window sheet-sized, false hides the panel. */
export const quitSheet = (open: boolean) => invoke<void>("quit_sheet", { open });
/** The team of each agent running on this Mac. */
export const quitCheck = () => invoke<string[]>("quit_check");
/** Quit the app; `stop` also stops the agents on this Mac and Assieme's background service. */
export const quitApp = (stop: boolean) => invoke<void>("quit", { stop });
export const confirmReplace = () =>
  ask("Replace the agents you've edited?", { title: "New team", kind: "warning", okLabel: "Replace", cancelLabel: "Keep them" });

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

const FIELD = /^(project|roles|role:\d+|start|suggest): ([\s\S]*)$/;

/** The brain's New team errors read "<field>: <message>"; anything else belongs above the Start button. */
export function fieldOf(error: unknown): { field: string; message: string } {
  const text = error instanceof Error ? error.message : String(error);
  const m = FIELD.exec(text);
  return m ? { field: m[1], message: m[2] } : { field: "start", message: text };
}

/** Attach to a terminal in the `assieme` session; other sessions are read-only (`readTerminal`). */
export async function openTerminal(
  address: string,
  cols: number,
  rows: number,
  observe: boolean,
  onData: (bytes: Uint8Array) => void,
  onClose: (reason: string) => void,
): Promise<TerminalHandle> {
  const data = new Channel<ArrayBuffer>();
  data.onmessage = (b) => onData(new Uint8Array(b));
  const closed = new Channel<string>();
  closed.onmessage = onClose;
  const id = await invoke<number>("terminal_open", { address, cols, rows, observe, onData: data, onClose: closed });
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

export const readTerminal = (session: string, address: string) =>
  invoke<string>("terminal_read", { session, address });

export type PaneButton = { id: string; label: string; kind: "menu" | "answer" | "action" | "reply" | "budget" };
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
  paused_by_fix?: boolean;
  /** false for a team agent that hasn't had its brief yet; absent for an agent outside a team. */
  briefed?: boolean;
  /** With briefed false: Assieme sends the brief once the agent is ready. Without it, a restart does. */
  brief_coming?: boolean;
  /** `budget` is set on a pause at a daily limit: its scope ("*" is the whole team), who is paused, and the line under the question. */
  /** Needs you: the reason in one line, from evidence ("`cargo test` runs in the background with no output since 14:20."). */
  why?: string;
  /** What several agents stopped by one cause share ("can't run `zig build`: …"): one card for them all. */
  cause?: string | null;
  /** This problem, for Not a problem; a new problem has a new key. */
  key?: string;
  fix: { id: string; text: string; buttons: PaneButton[]; budget?: string; who?: string; detail?: string; pause?: { at: string; of: string; reason?: "nudge" | "high_tokens" | "keeps_acting" } } | null;
};
export type TeamView = { team: string; panes: Pane[]; strip: { role: string; text: string }[] };

export const teamView = (team: string) => brain<TeamView>("team.view", { team });
export const paneAct = (a: { team: string; role: string; fix: string; button: string }) =>
  brain<{ ok: boolean; detail: string; held?: HeldAnswer }>("pane.act", a);

export type MenuButton = { id: string; label: string; kind: PaneButton["kind"] };
export type MenuItem = { role: string; state: Pane["state"]; since_s: number | null; text: string; says: string; fix: string | null; buttons: MenuButton[] };
export type MenuTeam = { name: string; where: string; need: number; items: MenuItem[]; review?: number }; // review: changes ready to review
export type MenuState = { count: number; teams: MenuTeam[]; spend_tokens: number | null; auto_fixes: number; paused_until: string | null;
  limits?: Record<string, Limit> };
/** A plan's limit: `used` in percent (null when the logs give none), `resets_at` in epoch seconds. */
export type Limit = { used: number | null; reached: boolean; resets_at: number | null; per_hour?: number | null };
/** Not a problem: closes this Needs you entry and saves the owner's label. */
export const needsDismiss = (team: string, role: string, key: string) => brain<Done>("needs.dismiss", { team, role, key });
/** Moves the remaining work of a team's agents of one kind to Claude Code, each in its own copy. */
export const teamMoveKind = (team: string, from: AgentKind) => brain<Done>("team.move_kind", { team, from });

export const menuState = () => brain<MenuState>("menu.state");
export const notificationsPause = () => brain<MenuState>("notifications.pause");
export const notificationsResume = () => brain<MenuState>("notifications.resume");
export const menuFit = (height: number) => invoke<void>("menu_fit", { height });
export const notificationsOff = () => invoke<boolean>("notifications_off");
export const notificationSettingsOpen = () => invoke<void>("notification_settings_open");
export const onMenuOpened = (run: () => void) => listen("menu-opened", run);
/** A quit from the Dock or the app switcher: the panel asks first, as Quit Assieme… does. */
export const onQuitAsk = (run: () => void) => listen("quit-ask", () => run());
export const onMenuState = (run: (m: MenuState | null) => void) => listen<MenuState | null>("menu-state", (e) => run(e.payload));

export type OpenRequest = { team: string; role: string | null; view: "terminals" | "review" | null };
/** Bring the main window forward, on this agent if one is given. Closes the menu bar panel. */
export const windowOpen = (a: Partial<OpenRequest> = {}) => invoke<void>("window_open", a);
/** Light or dark window chrome; "system" follows the Mac. */
/** The menu bar panel closes itself (Escape). */
export const menuHide = () => getCurrentWindow().hide();
export const windowTheme = async (t: "light" | "dark" | "system") => getCurrentWindow().setTheme(t === "system" ? null : t);
/** The menu bar or a notification asks the main window to show an agent. */
/** Settings… (⌘,) in the app menu. */
export const onOpenSettings = (run: () => void) => listen("assieme-settings", () => run());
/** New Team (⌘N) in the File menu. */
export const onNewTeam = (run: () => void) => listen("assieme-new-team", () => run());
/** Command line tools: the `assieme` launcher on PATH. "moved": installed for an app that has since moved. */
export type CliStatus = { state: "missing" | "installed" | "moved"; path: string | null };
export const cliStatus = () => invoke<CliStatus>("cli_status");
export const cliInstall = () => invoke<CliStatus>("cli_install");
export const cliRemove = () => invoke<CliStatus>("cli_remove");
/** Command Palette (⌘K) in the View menu. */
export const onPalette = (run: () => void) => listen("assieme-palette", () => run());
export const onOpen = (run: (r: OpenRequest) => void) => listen<OpenRequest>("assieme-open", (e) => run(e.payload));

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
  measured: { minutes: number | null; what: string; tokens: number | null } | null;
  problem: string | null;
  /** The words a nudge sent (the panel's "Show the message Assieme sent"). */
  sent?: string | null;
  /** A held-notes row: the agent the notes are held for (the one Send now releases). */
  held_for?: string | null;
  team?: string | null;
  kind?: ActivityKind;
};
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
};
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
  brain<TeamMap>("budget.set", { team, limits, at_limit });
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
  recent: { at: string; text: string }[];
  wakers: { role: string; count: number }[];
  empty_wakes: number;
};
export type Settings = {
  fixes: Record<"nudge" | "compact" | "tell" | "quiet", FixMode>;
  fixes_notice: boolean;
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
  defaults?: TeamDefaults;
  /** "ladder" (the current rules) or "today" (the earlier rule), for suggestions to agents and for notifications. */
  ladder?: { nudges: "ladder" | "today"; attention: "ladder" | "today" };
  /** The two pause rules, off until the person turns them on. */
  pause_rules?: { high_tokens: boolean; keeps_acting: boolean };
};
/** The pause rules' shadow evidence: counts only. `ready` once a rule has `target` checks with at most 1 in 10 wrong. */
export type LadderStatus = { bound: number; after_blocked: number; target: number;
  rules: Record<"high_tokens" | "keeps_acting", { scored: number; ready: boolean }> };
export const ladderStatus = () => brain<LadderStatus>("ladder.status");
export type QuietPair = { from_cwd: string; to_cwd: string; label: string; saved: number | null };
export type TeamListing = { name: string; kind: "assieme" | "found"; agents: number } & TeamListingMore;
export type FoundAgent = { name: string; cwd: string; group: string };

// 60 s, not the usual 20: under heavy builds an answer has taken 32 s, and the window must still get it
export const teamMap = (team: string) => invoke<TeamMap>("brain_call", { method: "team.map", params: { team }, timeoutS: 60 });
export const agentDetail = (team: string, role: string) => brain<AgentDetail | null>("agent.detail", { team, role });
export const toolsFind = (kind: AgentKind, project: string | null, own_copy = true) =>
  brain<{ items: ToolItem[]; notices: string[] }>("tools.find", { kind, project, own_copy });
export const toolsSuggest = (role_kind: string | null, kind: AgentKind, project: string | null, own_copy = true) =>
  brain<string[]>("tools.suggest", { role_kind, kind, project, own_copy });
export const agentSetTools = (team: string, role: string, choice: ToolChoice) =>
  brain<{ ok: boolean; id: string }>("agent.set_tools", { team, role, ...choice });
export type AgentTools = { items: ToolItem[]; notices: string[]; value: ToolChoice; suggested: string[];
  role_kind: string | null; agent: AgentKind };
/** Step 31: each role's instrument and colours (runtime/crates/assieme-brain/src/musicians.rs); {} for a team with no saved folder. */
/** chosen_for: why the rule picked the instrument ("the third builder"), null once the person picked another. */
export type Band = Record<string, { musician: import("./instruments").Instrument; palette: 0 | 1; chosen_for?: string | null }>;
export const teamBand = (team: string) => brain<Band>("team.band", { team });
export const agentSetMusician = (team: string, role: string, musician: string) =>
  brain<{ ok: true }>("agent.set_musician", { team, role, musician });
export const agentTools = (team: string, role: string) => brain<AgentTools>("agent.tools", { team, role });
export const agentRemove = (team: string, role: string) => brain<{ ok: boolean; detail: string }>("agent.remove", { team, role });
export const agentRestart =(team: string, role: string) => brain<{ ok: boolean; detail: string }>("agent.restart", { team, role });
export const tipApply = (team: string, tip: string) => brain<{ ok: boolean; detail: string }>("tip.apply", { team, tip });
/** Creating a worktree can take a while on a large repository. */
export const addAgent = (team: string, role: Partial<RoleDraft> & { kind: string }) =>
  invoke<{ team: string }>("brain_call", { method: "team.add_agent", params: { team, role }, timeoutS: 120 });
export type TeamBriefData = { goal: string; rules: string; rule_count?: number | null; decisions: { id: string; q: string; a: string; role: string; by: "you" | "agent"; ms: number }[] };
export const briefGet = (team: string) => brain<TeamBriefData>("brief.get", { team });
export const briefSave = (team: string, goal: string, rules: string) => brain<TeamBriefData>("brief.save", { team, goal, rules });
export const briefRemove = (team: string, id: string) => brain<TeamBriefData>("brief.remove", { team, id });
export const runFound = (team: string, on: boolean) => brain<{ ok: boolean }>("team.run_found", { team, on });
export const stopTeam = (team: string) => brain<{ stopped: number }>("team.stop", { team });
export const listTeams = () => brain<{ teams: TeamListing[]; found_agents: FoundAgent[] }>("teams.list");
export const activityList = (team: string | null, filter: "all" | "you" | "auto") =>
  brain<{ rows: ActivityRow[] }>("activity.list", { team, filter });
/** Improve this team: Apply findings give rules with the agents' next turn; Review ones change nothing. `draft` is the
 *  herdr source that opens the same agents in New team; `copy` the rules to paste for an agent Assieme can't reach. */
export type Finding = { id: string; kind: "apply" | "review"; title: string; detail: string; restart: boolean; copy: string | null; draft: string | null; to: string[] };
export type Improvement = { team: string; found: boolean; findings: Finding[]; in_place: string[] };
export const teamImprove = (team: string) => invoke<Improvement>("brain_call", { method: "team.improve", params: { team }, timeoutS: 60 });
export const teamImproveApply = (team: string, ids: string[]) =>
  brain<{ ok: boolean; applied: { id: string; entry: string }[] }>("team.improve_apply", { team, ids });
export const activityUndo = (id: string) => brain<{ ok: boolean; detail: string }>("activity.undo", { id });
export const getSettings = () => brain<Settings>("settings.get");
export const setSetting = (key: string, value: unknown) => brain<Settings>("settings.set", { key, value });
export const quietPairs = (team: string | null) =>
  brain<{ pairs: QuietPair[]; agents: { role: string; cwd: string }[]; held: number }>("quiet.pairs", { team });
export const quietSet = (a: { from_cwd: string; to_cwd: string; label: string; on: boolean }) =>
  brain<{ ok: boolean }>("quiet.set", a);
export const setGroups = (groups: Record<string, string>) => brain<Settings>("groups.set", { groups });

/** A tests check may carry the command Assieme ran ("just check"), its counts, and `ask` when no command was found. */
export type ReviewCheck = { id: string; state: "ok" | "bad" | "warn" | "running" | "none"; text: string; detail: string;
  command?: string; passed?: number; failed?: number; ask?: boolean };
export type ReviewNote = { id: string; author: string; file: string; line: number; text: string };
export type ReviewData = {
  team: string;
  role: string;
  project: string;
  base: string;
  branch: string;
  tip: string;
  ahead: number;
  files: { path: string; add: number; del: number; binary: boolean; missing: boolean }[];
  diff: string;
  too_big: boolean;
  checks: ReviewCheck[];
  notes: ReviewNote[];
  agent: { live: boolean; working: boolean; address: string | null };
};
/** The brain's evidence note on a finished agent (runtime/crates/assieme-brain/src/reviewer/note.rs). `state` and the
 *  facts' `state` are fixed keys the panel maps to its copy; `step` and `at` are filled where `row` is. */
export type Mark = "matches" | "mismatch" | "cannot_tell";
/** `command`: the first word of the cited call's command ("pytest"), null when the row is not a call. */
export type Cite = { row: number | null; file: string | null; line: number | null; step?: number; at?: string | null;
  command?: string | null };
/** A test command Assieme can run without a shell, in `dir` of the agent's copy. */
export type TestCommand = { dir: string; argv: string[] };
/** `working_tree` and `shared_files` come only in a note from git alone; `with` names the other agent. */
export type Fact = { kind: "tests" | "outside_edits" | "skip_markers" | "working_tree" | "shared_files"; mark: Mark; state: string;
  more: number; text: { files: string[] }; cites: Cite[]; passed?: number; total?: number; run?: TestCommand; with?: string };
export type ClaimKind = "tests_pass" | "tests_added" | "builds" | "committed" | "file_changed" | "removed" | "lint_passes"
  | "working_tree_clean";
export type CheckedClaim = { claim: { kind: ClaimKind; sentence: number; path?: string | null }; mark: Mark; row: number | null;
  step?: number; at?: string | null; sentence_text: string };
export type ReviewerNote = {
  state: "ready" | "working" | "not_found" | "in_container" | "moved";
  session: { started: string | null } | null;
  facts: Fact[];
  claims: CheckedClaim[] | null;
  claims_state: "pending" | "ready" | "off" | "choose" | "skipped";
  reason: "cap" | "plan_limit" | "failed" | "unreachable" | "invalid" | null;
  source: string | null;
  /** The Claude plan's daily limit of checks. */
  cap: number;
  /** A `not_found` note: why the steps are missing, and since when ("13:02") for `no_log`. */
  missing?: { why: "no_log" | "no_edits" | "copy_gone"; since: string | null };
};
/** The finished card's first line, from the evidence (reviewer/note.rs `headline`). */
export type Headline = { tip: string; committed: string; uncommitted: boolean; lint: boolean;
  tests: { by: "assieme" | "agent"; state: "passed" | "failed"; passed: number | null; total: number | null } | null };
export const reviewerHeadline = (team: string, role: string) => brain<Headline>("reviewer.headline", { team, role });
export type ReviewerSource = { kind: "claude" } | { kind: "server"; base: string; model: string } | { kind: "paired"; model: string };
/** `{}` when the row is not a call. */
export type ReviewerStep = { title?: string; command?: string; at?: string | null; output?: string };
/** `retry` asks again after a check that failed or found the model server not answering. */
export const reviewerNote = (team: string, role: string, tip: string, retry = false) =>
  brain<ReviewerNote>("reviewer.note", { team, role, tip, retry });
export const reviewerStep = (team: string, role: string, tip: string, row: number) =>
  brain<ReviewerStep>("reviewer.step", { team, role, tip, row });
export const reviewerWrong = (team: string, role: string, tip: string, line: Fact["kind"] | ClaimKind, mark: Mark, row: number | null) =>
  brain<Record<string, never>>("reviewer.wrong", { team, role, tip, line, mark, row });
/** Probes model servers on this Mac and the paired computer, so it can take a few seconds. */
export const reviewerSources = () => slow<{ sources: ReviewerSource[] }>("reviewer.sources", {}, 30);
/** `{kind: "none"}` turns claim checks off. */
export const reviewerChoose = (source: ReviewerSource | { kind: "none" }) => brain<{ source: ReviewerSource }>("reviewer.choose", { source });
export const reviewerLater = () => brain<Record<string, never>>("reviewer.later", {});
/** `at`: the last commit's time in Unix seconds; `files`: the branch's files; `tests`: Assieme's run of its tip, if any. */
export type ReviewWaiting = { team: string; project: string; role: string; branch: string; ahead: number; tip?: string; at?: number;
  files?: string[]; tests?: { state: "ok" | "bad"; passed: number | null; failed: number | null } | null };
export type MergeResult = { role: string; base: string; problem: string | null; undo: string; preview_stopped?: boolean;
  /** "Set them aside and merge": the git stash that holds the person's own changes. */
  stash?: string };

const slow = <T>(method: string, params: object, timeoutS: number) => invoke<T>("brain_call", { method, params, timeoutS });

export const reviewWaiting = () => brain<ReviewWaiting[]>("review.waiting");
/** `retest` tries a failed or impossible test run again; the screen asks for it when it opens. */
export const reviewGet = (team: string, role: string, retest = false) => slow<ReviewData>("review.get", { team, role, retest, run_tests: true }, 60);
export const reviewMerge = (team: string, role: string, tip: string, force: boolean) =>
  slow<MergeResult>("review.merge", { team, role, tip, force }, 60);
export const reviewUndo = (id: string) => slow<{ role: string; base: string }>("review.undo", { id }, 60);
export const reviewDiscard = (team: string, role: string, tip: string) =>
  slow<{ role: string; problem: string | null }>("review.discard", { team, role, tip }, 60);
/** Pushes the branch first, so it may take minutes on a slow connection. */
export const reviewPullRequest = (team: string, role: string) =>
  slow<{ url: string | null; detail?: string }>("review.pull_request", { team, role }, 260);
/** A stopped agent starts again first, which takes up to a minute. */
export const reviewAsk = (team: string, role: string, text: string) =>
  slow<{ restarted: boolean }>("review.ask", { team, role, text }, 90);
export const reviewNote = (team: string, role: string, note: string, action: "fix" | "ignore") =>
  slow<{ ok: boolean }>("review.note", { team, role, note, action }, 90);
/** The team's chosen test command, or the one its agents ran most today to offer. */
export const reviewTestCommand = (team: string) =>
  brain<{ set: TestCommand | null; suggest: (TestCommand & { command: string; runs: number }) | null }>("review.test_command", { team });
export const reviewSetTestCommand = (team: string, command: string) =>
  brain<{ set: TestCommand }>("review.set_test_command", { team, command });
/** "Run the tests now": the agent's own test command on a checkout of its last commit. */
export const reviewRunTests = (team: string, role: string, run: TestCommand) =>
  brain<ReviewCheck>("review.run_tests", { team, role, dir: run.dir, argv: run.argv });
export const reviewEditor = (team: string, role: string, file: string, line?: number) =>
  brain<{ ok: boolean }>("review.open_editor", { team, role, file, line });
export const openLink = (url: string) => openUrl(url);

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
  fix?: "install" | "retry" | "command" | null;
  /** The install command "Install and try again" runs, named on screen because it downloads. */
  install?: string | null;
  /** For `confirm`: each command with the package scripts it runs (their content, and whether the branch changed them),
   *  the names of the changed ones, and what to send back to run it. */
  steps?: { line: string; scripts: { name: string; runs: string; changed: boolean }[] }[];
  changed?: string[];
  fingerprint?: string;
};
export const previewList = () => brain<Preview[]>("preview.list");
export const previewStart = (team: string, role: string, command: string | null = null, install = false,
  confirm: string | null = null) => slow<Preview>("preview.start", { team, role, command, install, confirm }, 60);
export const previewStop = (team: string, role: string) => slow<{ stopped: boolean }>("preview.stop", { team, role }, 30);

export type BoardStatus = "todo" | "doing" | "review" | "done";
export type BoardCard = {
  id: string;
  title: string;
  role: string | null;
  status: BoardStatus;
  /** "you", or the agent that made the card. */
  by: string;
  note: string;
  needs_you: boolean;
  moved_s: number;
  /** Doing: what its agent is up to right now. */
  agent?: Pick<Pane, "role" | "state" | "since_s" | "detail" | "fix" | "reachable"> | null;
  /** Review: what the brain knows about its agent's branch; null when there is none. */
  branch?: { ahead: number; files: number; add: number; del: number; tests: Pick<ReviewCheck, "state" | "text"> | null; notes: string[] } | null;
};
export type BoardData = { team: string; title: string; cards: BoardCard[]; spend: TeamMap["spend"]; spend_ready?: boolean };
/** A Review card reads its branch from git, which can be slow on a large repository. */
export const boardGet = (team: string) => slow<BoardData>("board.get", { team }, 60);
export const boardAdd = (team: string, title: string, role: string | null) =>
  brain<{ card: BoardCard; told: boolean }>("board.add", { team, title, role });
export const boardMove = (team: string, id: string, status: BoardStatus) => brain<BoardCard>("board.move", { team, id, status });
export const boardRemove = (team: string, id: string) => brain<{ ok: boolean }>("board.remove", { team, id });

/** Step 18a: Assieme in each app, as that app expects (a plugin, or the Claude app's connector). */
export type AssistantApp = { app: "claude-code" | "claude-app" | "codex"; label: string; kind: string; available: boolean;
  installed: boolean; problem?: string | null };
export type Assistants = { apps: AssistantApp[] };
/** These run each app's own command, which can take several seconds apiece. */
export const assistantsStatus = () => invoke<Assistants>("brain_call", { method: "assistants.status", params: {}, timeoutS: 60 });
export const assistantsInstall = (app: AssistantApp["app"]) =>
  invoke<Assistants>("brain_call", { method: "assistants.install", params: { app }, timeoutS: 180 });
export const assistantsRemove = (app: AssistantApp["app"]) =>
  invoke<Assistants>("brain_call", { method: "assistants.remove", params: { app }, timeoutS: 120 });
export const serviceRunning = () => invoke<boolean>("service_running");
export const serviceInstall = () => invoke<void>("service_install");
export const serviceInstalling = () => invoke<boolean>("service_installing");
export const appMisplaced = () => invoke<boolean>("app_misplaced");
export const appMove = () => invoke<void>("app_move");
export const notificationsAsk = () => invoke<boolean>("notifications_ask");

export type SetupStatus = { git: boolean; agents: Partial<Record<AgentKind, { installed: boolean; signed_in: boolean; connected?: boolean }>> };
export type SetupCommands = Record<AgentKind, { name: string; install: string; signin: string; status: string }>;
// The brain answers status in about 5 s, under the 20 s default call timeout.
export const setupStatus = () => brain<SetupStatus>("setup.status");
export const setupCommands = () => brain<SetupCommands>("setup.commands");
export const installTools = () => brain<{ ok: boolean }>("setup.install_tools");
export const installAgent = (agent: AgentKind) => brain<{ address: string }>("setup.install_agent", { agent });
export const signinAgent = (agent: AgentKind) => brain<{ address: string }>("setup.signin_agent", { agent });
export const terminalState = (address: string) => brain<"running" | "finished">("setup.terminal_state", { address });
export const installStop = (address: string) => brain<{ ok: boolean }>("setup.install_stop", { address });
/** Installs Assieme's plugin into Antigravity, in a setup terminal; only after the person clicks Connect. */
export const connectAntigravity = () => brain<{ address: string }>("setup.connect_antigravity");
/** The container tool on this Mac, whether it runs, and whether this kind's container is built. */
export type ContainerState = { tool: "docker" | "container" | null; running: boolean; image_ready: boolean };
export const containerStatus = (agent: AgentKind) => brain<ContainerState>("container.status", { agent });
export const containerBuild = (agent: AgentKind) => brain<{ address: string }>("container.build", { agent });
export const containerOpen = () => brain<{ ok: boolean }>("container.open");
/** Listing and saving walk the whole folder, so they get the long timeout. */
export type FolderPreview = { files: number; sample: string[]; left_out: string[]; empty: boolean; first: boolean };
export const folderPreview = (path: string) => slow<FolderPreview>("setup.folder_preview", { project: path }, 120);
export const folderSave = (path: string) => slow<{ ok: boolean }>("setup.folder_save", { project: path }, 120);
export const folderCreate = (path: string) => slow<{ path: string }>("setup.folder_create", { path }, 120);

/** Scheduled runs (Paper "v2 — Settings: scheduled runs"). `every` is a day or week time, or every n hours. */
export type Every = { kind: "day"; at: string } | { kind: "week"; day: number; at: string } | { kind: "hours" | "minutes"; n: number };
export type Schedule = {
  id: string; name: string; team: string; project: string; project_name: string; preset: string; preset_label: string; who: string;
  task: string; every: Every; when: string; paused: boolean; state: "running" | "paused" | "waiting";
  result: "running" | "started" | "finished" | "ended" | "stopped" | "failed" | null; line: string; note: string | null;
  next: string; review_role: string | null;
};
export type ScheduleTeam = { id: string; label: string; who: string };
export type ScheduleForm = { id?: string; name: string; project: string; preset: string; task: string; every: Every };
/** `teams` also lists the team choices, which reads every preset: ask for it when a sheet opens, not on every poll. */
export const scheduleList = (teams = false) => brain<{ schedules: Schedule[]; teams?: ScheduleTeam[] }>("schedule.list", { teams });
/** Saving checks the folder and the team, so it can take a moment on a large project. */
export const scheduleSave = (form: ScheduleForm) =>
  invoke<Schedule[]>("brain_call", { method: "schedule.save", params: form, timeoutS: 60 });
export const schedulePause = (id: string, paused: boolean) => brain<Schedule[]>("schedule.pause", { id, paused });
export const scheduleRemove = (id: string) => brain<Schedule[]>("schedule.remove", { id });
export const scheduleStop = (id: string) => brain<Schedule[]>("schedule.stop", { id });
/** Try again now starts the team, which creates its worktrees first. */
export const scheduleRunNow = (id: string) =>
  invoke<Schedule[]>("brain_call", { method: "schedule.run_now", params: { id }, timeoutS: 120 });

// ---- Wave 1 contract (UI rebuild, 28 Nov 2026): the actions the redesigned screens need. All are served now; an
// older background service answers "no method" for them, which `isNotAvailableYet` recognises.

/** The one error an action the service doesn't serve yet gives. */
export class NotAvailableYet extends Error {
  constructor(readonly action: string) {
    super("This action isn't available yet. Update Assieme to use it.");
    this.name = "NotAvailableYet";
  }
}
/** Also true for an older service that answers "no method" for a new action. */
export const isNotAvailableYet = (e: unknown): boolean =>
  e instanceof NotAvailableYet || /^(no method |Not ported yet: )/.test(e instanceof Error ? e.message : String(e));

/** Ok/detail, as most changes answer. */
export type Done = { ok: boolean; detail: string };

// B1 Agents
/** Stop one agent: its copy and changes stay, ready to review; its question closes. */
export const agentStop = (team: string, role: string) => brain<Done>("agent.stop", { team, role });
/** Stop Assieme's fix on this agent; the agent is left as it is. */
export const fixStop = (team: string, role: string) => brain<Done>("fix.stop", { team, role });
/** An answer sent from the panel is held 5 s before it reaches the agent; `until` is epoch ms. */
export type HeldAnswer = { id: string; role: string; text: string; at: string; until: number };
/** pane.act on an answer button also returns `held`; Undo calls this before `until`. */
export const answerUndo = (id: string) => brain<Done>("answer.undo", { id });
/** Give a paused agent a hint in the person's words and resume it. `at` is HH:MM. */
export const agentHint = (team: string, role: string, text: string) => slow<Done & { at: string }>("agent.hint", { team, role, text }, 40);
/** Sign in for an agent that failed to start; it starts by itself once signed in. Poll `signinOutcome(address)`. */
export const agentSignin = (team: string, role: string) => brain<{ address: string }>("agent.signin", { team, role });
/** Bring an agent started outside Assieme in: a new agent in its own copy, same task and conversation. */
export const agentBringIn = (name: string) => slow<{ team: string; role: string }>("agent.bring_in", { name }, 120);
/** What the agent works on (its board card and part) and, once finished, its own summary. */
export type AgentWork = { task: string | null; part: string | null; summary: string | null; finished_at: string | null };
export const agentWork = (team: string, role: string) => brain<AgentWork>("agent.work", { team, role });

// B2 Teams and messages
/** Start a stopped team again with its saved agents; `task` replaces its task when given. */
export const teamStartAgain = (team: string, task = "") => slow<{ team: string }>("team.start_again", { team, task }, 120);
/** `task` is null when the team has no goal in its brief. */
export type RecentTeam = { name: string; project: string; task: string | null; stopped_at: string; minutes: number; tasks_done: number };
export const recentTeams = () => brain<{ teams: RecentTeam[] }>("teams.recent");
/** Clear history: the teams leave Recent teams; their copies, branches and changes stay. */
export const clearRecentTeams = () => brain<{ teams: RecentTeam[] }>("teams.clear_recent");
/** The This Mac menu and menu bar: teams grouped by machine; `machine` null is this Mac. */
export type MachineTeams = {
  machine: string | null; label: string; reachable: boolean;
  teams: { name: string; running: boolean; agents: number; need: number }[];
};
export async function teamsByMachine(): Promise<{ machines: MachineTeams[] }> {
  const [{ teams }, others, recent] = await Promise.all([
    listTeams(), brain<import("./remote").Machine[]>("remote.machines"), recentTeams().catch(() => ({ teams: [] as RecentTeam[] })),
  ]);
  const row = (t: TeamListing & { machine?: string }) => ({ name: t.name, running: true, agents: t.agents, need: t.need ?? 0 });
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
/** Fuller rows for `listTeams` (filled in B2; absent from an older service). */
export type TeamListingMore = { need?: number; host?: string | null; roles?: string[]; asking?: string[] };
/** Deliver the messages held for a busy agent now instead of on its next pause. */
export const heldSendNow = (team: string, role: string) => slow<{ sent: number }>("held.send_now", { team, role }, 70);
/** "Today, agent by agent": busy and waiting spans per agent; `to` null while it lasts. Times are ISO. */
export type Span = { from: string; to: string | null; state: "busy" | "waiting" };
export const teamTimeline = (team: string) => brain<{ roles: { role: string; spans: Span[] }[] }>("team.timeline", { team });
/** The team's task text, for the overview's task line. */
export const teamTask = async (team: string) => ({ task: (await briefGet(team)).goal });
/** Activity rows gain `kind`; a "finished" row's summary comes from `agentWork` (the log keeps no agent words). */
export type ActivityKind = "fix" | "answer" | "finished";

// B3 Board, Review, Limits
/** Give it to…: null takes the card back to nobody. */
export const boardAssign = (team: string, id: string, role: string | null) => slow<BoardCard & { told: boolean }>("board.assign", { team, id, role }, 40);
export const boardEdit = (team: string, id: string, change: { title?: string; note?: string }) => brain<BoardCard>("board.edit", { team, id, ...change });
/** New task with notes. */
export const boardAddWithNote = (team: string, title: string, role: string | null, note: string) =>
  slow<{ card: BoardCard; told: boolean }>("board.add", { team, title, role, note }, 40);
/** Undo the person's last change to a card, within 30 s (the toast's Undo); a card taken out of Done is told. */
export const boardUndo = (team: string, id: string) => slow<BoardCard & { told: boolean }>("board.undo", { team, id }, 40);
/** Move, and when moved to Done by the person, tell its agent; `told` says whether it was told. */
export const boardMoveTell = (team: string, id: string, status: BoardStatus) => slow<BoardCard & { told: boolean }>("board.move", { team, id, status }, 40);
/** Set the project folder's unsaved changes aside (git stash), then merge. `stash` names what was set aside, absent
 *  when there was none. */
export const reviewSetAsideAndMerge = (team: string, role: string, tip: string, force = false) =>
  slow<MergeResult & { stash?: string }>("review.merge", { team, role, tip, force, stash: true }, 60);
/** The three views a check links to: a unified diff and the files it touches. */
export type ReviewView = { title: string; files: string[]; diff: string };
export const reviewConflicts = (team: string, role: string) => slow<ReviewView>("review.conflicts", { team, role }, 60);
export const reviewCompare = (team: string, role: string, other: string) => slow<ReviewView>("review.compare", { team, role, other }, 60);
export const reviewUnsaved = (team: string, role: string) => slow<ReviewView>("review.unsaved", { team, role }, 60);
/** "Tell me at 80 %": null turns the warning off. */
export const budgetWarnAt = (team: string, percent: number | null) => brain<TeamMap>("budget.warn_at", { team, percent });
/** "Allow 1M more" for today only: `scope` is "*" (the team) or an agent. */
export const budgetAllowMore = (team: string, scope: string, tokens: number) => brain<TeamMap>("budget.allow_more", { team, scope, tokens });

// B4 Setup and Settings
/** A sign-in terminal's outcome, from the tool's own status command. */
export type SigninOutcome = {
  state: "waiting" | "signed_in" | "cancelled" | "timed_out" | "no_plan" | "failed";
  email: string | null; detail: string;
};
export const signinOutcome = (agent: AgentKind, address: string) => brain<SigninOutcome>("setup.signin_outcome", { agent, address });
/** The background service while it sets up or after it failed: steps, its last log lines. */
export type ServiceDetails = { state: "setting_up" | "running" | "stopped" | "failed"; reason: string | null; steps: string[]; log: string };
export const serviceDetails = () => invoke<ServiceDetails>("service_details");
/** Text for Copy diagnostics: versions, service state and recent log, no file contents. */
export const diagnostics = () => invoke<string>("diagnostics");
/** Change a draft team in the person's own words (5c); may ask up to two questions back. */
export type DraftEdit = { roles: RoleDraft[]; why: string; questions: string[] };
/** Runs the person's own agent, so it may take minutes. */
/** `agent`: "claude" or "codex" makes the change; left out, the first one installed does. */
export const draftEdit = (form: TeamForm, words: string, agent?: string) =>
  slow<DraftEdit>("team.edit_draft", { project: form.project, task: form.task, roles: form.roles, words, ...(agent ? { agent } : {}) }, 180);
/** "From this project's Board": open cards left by earlier teams in this project. */
export const projectBoard = (project: string) => brain<{ cards: { id: string; title: string; team: string }[] }>("board.for_project", { project });
/** Keep the Mac awake while a team runs. */
export const keepAwake = (on: boolean) => setSetting("keep_awake", on);
/** Ready check: Apple's developer tools, coding agents, projects. */
export type ReadyRow = { id: "tools" | "agents" | "projects"; state: "ok" | "bad" | "warn"; text: string; detail: string;
  /** agents: the kind to Sign in to, when one is installed but not signed in. */
  signin?: AgentKind | null };
export async function readyCheck(): Promise<{ rows: ReadyRow[] }> {
  const [st, presets] = await Promise.all([setupStatus(), teamPresets().catch(() => null)]);
  const kinds = Object.entries(st.agents) as [AgentKind, { installed: boolean; signed_in: boolean }][];
  const ready = kinds.filter(([, a]) => a.installed && a.signed_in).map(([k]) => kindName(k));
  const signin = kinds.find(([, a]) => a.installed && !a.signed_in)?.[0] ?? null;
  const projects = presets?.recent ?? [];
  return { rows: [
    st.git ? { id: "tools", state: "ok", text: "Apple’s developer tools installed", detail: "" }
      : { id: "tools", state: "bad", text: "Apple’s developer tools", detail: "Required" },
    ready.length ? { id: "agents", state: "ok", text: `${ready.join(", ")} ready`, detail: "", signin }
      : { id: "agents", state: signin ? "warn" : "bad", text: signin ? `Sign in to ${kindName(signin)}` : "A coding agent",
          detail: "Required", signin },
    projects.length ? { id: "projects", state: "ok", text: `${projects.length} project${projects.length > 1 ? "s" : ""}`, detail: "" }
      : { id: "projects", state: "warn", text: "A project", detail: "Chosen with the task" },
  ] };
}
/** Settings › Teams: what a new team starts with. */
export type TeamDefaults = { agent: AgentKind | null; model: string | null; level: Level | null; container: boolean };
export const setTeamDefaults = (d: TeamDefaults) => setSetting("defaults", d);
/** Fix modes gain Off (settings.set "fixes.<kind>" to "off"). */
export type FixMode = "ask" | "auto" | "off";
/** Due schedules start only while the app is open; a run missed meanwhile starts once. The app itself calls this
 *  at start and every minute (src-tauri), so screens need not. */
export const scheduleTick = () => brain<{ ok: boolean }>("schedule.tick");
/** Add agent with its first task and tools in one call. */
export const addAgentWith = (team: string, role: Partial<RoleDraft> & { kind: string }, task: string | null, tools: ToolChoice | null) =>
  slow<{ team: string }>("team.add_agent", { team, role: { ...role, ...tools }, task }, 120);
